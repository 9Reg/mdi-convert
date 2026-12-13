//! The document's own fonts (tag 37680; MDI-FORMAT §4 "The document's fonts", §15; spec 0001 §3a,
//! "Embedded fonts"; §8's rows "Document's fonts" and "Tag 37680's OLE2"): the one stream of
//! zlib-packed entries, each an Embedded OpenType font (S70) and the LOGFONT that names its face.
//!
//! Every byte is hostile. A fault never refuses a page: it makes a face [`Missing`], with the rule
//! it broke, and the text of that face is drawn from a substitute and reported.

use std::collections::HashMap;
use std::ops::Range;

use flate2::{Decompress, FlushDecompress, Status};

use super::NotFound;
use super::sfnt::{self, Origin};
use crate::ole2::{Ole2, Ole2Kind, Stream};

/// The stream's own bytes (spec 0001 §8): 7 MiB.
const MAX_STREAM: u64 = 7 << 20;
/// The inflated entries: 64 MiB.
const MAX_INFLATED: u64 = 64 << 20;
/// Entries read from a stream.
const MAX_ENTRIES: usize = 65_536;
/// One font: 4 MiB.
const MAX_FONT: usize = 4 << 20;
/// Bytes of the stream's start that find it (MDI-FORMAT §4): five words are not needed, three are.
const PEEK: u64 = 28;
/// Where the entries start in the stream; an offset in an entry counts from the stream's start,
/// which is this many bytes before the inflated data.
const HEADER: usize = 24;
/// An entry: font length, font offset, next entry, EMF offset, EMF length.
const ENTRY_WORDS: usize = 20;
/// The EMR_EXTCREATEFONTINDIRECTW's LOGFONTW is 12 bytes in, its FaceName 28 bytes into that, 32
/// UTF-16 units of 2 bytes.
const FACE_AT: usize = 12 + 28;
const FACE_BYTES: usize = 64;
/// EOT: magic at 34, the version this is read for, and the flags.
const EOT_MAGIC: u16 = 0x504C;
const EOT_VERSION: u32 = 0x0002_0002;
const EOT_COMPRESSED: u32 = 0x4;
const EOT_XOR: u32 = 0x1000_0000;
/// The EOT header up to FamilyNameSize.
const EOT_FIXED: usize = 82;

/// Why a face of the document is not there: the rule broken. No text of the file is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Missing {
    /// The compound file or its stream has a fault (MDI-FORMAT §15).
    Container(Ole2Kind),
    /// No stream starts as the fonts' stream does.
    NoStream,
    /// More than one stream does.
    Ambiguous,
    /// The stream is over 7 MiB, or says it inflates to over 64 MiB, or the font is over 4 MiB.
    TooLarge,
    /// The stream's first 24 bytes are not 1, 1, length, 24, 0xFFFFFFFF, 0.
    StreamHeader,
    /// The zlib stream is not valid, or is not all the rest of the stream, or does not inflate to
    /// exactly the length that the stream gives.
    Zlib,
    /// An entry's offsets or lengths are outside the data or do not meet.
    Entry,
    /// No entry has this face name.
    NotThere,
    /// The EOT's size is not the entry's length, or the header's strings do not end where the font
    /// data starts.
    EotSize,
    /// The EOT's version is not 0x00020002.
    EotVersion,
    /// The EOT's magic number is not 0x504C.
    EotMagic,
    /// The EOT is compressed (flag 4, MicroType Express): not read.
    EotCompressed,
    /// The unmasked font's directory is not one this program reads.
    Sfnt(NotFound),
}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let words = match self {
            Missing::Container(_) => "fonts' compound file",
            Missing::NoStream => "no fonts stream",
            Missing::Ambiguous => "more than one fonts stream",
            Missing::TooLarge => "fonts over a cap",
            Missing::StreamHeader => "fonts stream header",
            Missing::Zlib => "fonts zlib stream",
            Missing::Entry => "damaged font entry",
            Missing::NotThere => "no font of the name",
            Missing::EotSize => "EOT size",
            Missing::EotVersion => "EOT version",
            Missing::EotMagic => "EOT magic number",
            Missing::EotCompressed => "EOT compressed",
            Missing::Sfnt(_) => "font directory",
        };
        f.write_str(words)
    }
}

impl std::error::Error for Missing {}

/// One entry of the chain: its face name if its LOGFONT could be read, and where its EOT is in the
/// inflated data, or why it cannot be used.
#[derive(Debug)]
struct Entry {
    name: Option<Vec<u16>>,
    eot: Result<Range<usize>, Missing>,
}

/// The fonts of a document: its inflated entries, read once, and the faces they name.
#[derive(Debug)]
pub struct Embedded {
    data: Vec<u8>,
    entries: Vec<Entry>,
    /// Each face name to its first entry in the chain: a name is found by the map, not by a scan of
    /// the entries (spec 0001 §8, "The charge rule").
    first: HashMap<Vec<u16>, usize>,
}

fn le32(d: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    Some(u32::from_le_bytes(d.get(at..end)?.try_into().ok()?))
}

fn le16(d: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    Some(u16::from_le_bytes(d.get(at..end)?.try_into().ok()?))
}

/// An offset of a stream word as an index into the inflated data (the stream is `HEADER` bytes
/// longer at its start).
fn inflated_at(word: u32) -> Option<usize> {
    usize::try_from(word).ok()?.checked_sub(HEADER)
}

/// The face name of a LOGFONTW's 32 units: up to the first NUL.
fn face_name(emf: &[u8]) -> Option<Vec<u16>> {
    let raw = emf.get(FACE_AT..FACE_AT.checked_add(FACE_BYTES)?)?;
    Some(
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect(),
    )
}

/// A zlib stream that is all of `packed` and inflates to exactly `raw` bytes.
fn inflate(packed: &[u8], raw: usize) -> Result<Vec<u8>, Missing> {
    // One byte more, so that a stream longer than `raw` shows in `made`.
    let mut out = vec![0; raw.saturating_add(1)];
    let mut z = Decompress::new(true);
    let status = z
        .decompress(packed, &mut out, FlushDecompress::Finish)
        .map_err(|_| Missing::Zlib)?;
    if status != Status::StreamEnd
        || z.total_out() != raw as u64
        || z.total_in() != packed.len() as u64
    {
        return Err(Missing::Zlib);
    }
    out.truncate(raw);
    Ok(out)
}

impl Embedded {
    /// The fonts of tag 37680's bytes `tag`: opens the compound file, finds the stream and reads it.
    ///
    /// # Errors
    ///
    /// [`Missing`], for every face of the document.
    pub fn open(tag: &[u8]) -> Result<Embedded, Missing> {
        let mut ole = Ole2::open(tag).map_err(|e| Missing::Container(e.kind))?;
        Embedded::read(&mut ole)
    }

    /// The fonts of an opened compound file: the one stream whose first 28 bytes hold u32 1, u32 1 and,
    /// at 12, u32 24 (found by content, as its name is not trusted), read and unpacked.
    ///
    /// # Errors
    ///
    /// [`Missing`], for every face of the document.
    pub fn read(ole: &mut Ole2<'_>) -> Result<Embedded, Missing> {
        let mut found: Option<Stream> = None;
        for s in ole.streams() {
            let peek = ole.peek(s, PEEK).map_err(|e| Missing::Container(e.kind))?;
            let Some(p) = peek else { continue };
            if le32(p, 0) == Some(1) && le32(p, 4) == Some(1) && le32(p, 12) == Some(HEADER as u32)
            {
                if found.is_some() {
                    return Err(Missing::Ambiguous);
                }
                found = Some(*s);
            }
        }
        let stream = found.ok_or(Missing::NoStream)?;
        if stream.size > MAX_STREAM {
            return Err(Missing::TooLarge);
        }
        let bytes = ole.read(&stream).map_err(|e| Missing::Container(e.kind))?;
        Embedded::from_stream(&bytes)
    }

    /// The fonts of the stream's `bytes`: its 24 byte header and the zlib stream.
    fn from_stream(bytes: &[u8]) -> Result<Embedded, Missing> {
        let words = (0..6).map(|i| le32(bytes, 4 * i));
        let want = [
            Some(1),
            Some(1),
            None,
            Some(HEADER as u32),
            Some(u32::MAX),
            Some(0),
        ];
        for (got, want) in words.zip(want) {
            match (got, want) {
                (None, _) => return Err(Missing::StreamHeader),
                (Some(g), Some(w)) if g != w => return Err(Missing::StreamHeader),
                _ => {}
            }
        }
        let raw = le32(bytes, 8).ok_or(Missing::StreamHeader)?;
        if u64::from(raw) > MAX_INFLATED {
            return Err(Missing::TooLarge);
        }
        let packed = bytes.get(HEADER..).ok_or(Missing::StreamHeader)?;
        let data = inflate(packed, usize::try_from(raw).map_err(|_| Missing::TooLarge)?)?;
        let entries = chain(&data);
        let mut first = HashMap::new();
        for (i, entry) in entries.iter().enumerate() {
            if let Some(name) = &entry.name {
                first.entry(name.clone()).or_insert(i);
            }
        }
        Ok(Embedded {
            data,
            entries,
            first,
        })
    }

    /// How many entries the chain gave, damaged ones included.
    #[must_use]
    pub fn entries(&self) -> usize {
        self.entries.len()
    }

    /// The face names of the entries whose LOGFONT could be read, in the order of the chain: UTF-16 up
    /// to the first NUL.
    pub fn names(&self) -> impl Iterator<Item = &[u16]> {
        self.entries.iter().filter_map(|e| e.name.as_deref())
    }

    /// The face name of entry `entry` of the chain, if its LOGFONT could be read.
    #[must_use]
    pub fn name(&self, entry: usize) -> Option<&[u16]> {
        self.entries.get(entry)?.name.as_deref()
    }

    /// Whether an entry is named `face` (UTF-16, up to its first NUL; compared unit for unit), as
    /// [`Embedded::find`] looks it up, without reading its font.
    #[must_use]
    pub fn has(&self, face: &[u16]) -> bool {
        let face = face.split(|&u| u == 0).next().unwrap_or_default();
        self.first.contains_key(face)
    }

    /// The TrueType font of the face named `face` (UTF-16, up to its first NUL; compared unit for
    /// unit): the first entry of that name, its EOT checked, unmasked, and its sfnt directory
    /// checked. Entries of a face differ only in height and hold the same font (MDI-FORMAT §4).
    ///
    /// # Errors
    ///
    /// [`Missing::NotThere`] for no entry of the name, else the rule that the first one breaks.
    pub fn find(&self, face: &[u16]) -> Result<Vec<u8>, Missing> {
        let face = face.split(|&u| u == 0).next().unwrap_or_default();
        let entry = *self.first.get(face).ok_or(Missing::NotThere)?;
        self.font(entry)
    }

    /// The TrueType font of entry `entry` of the chain (0 first), checked as [`Embedded::find`]
    /// checks the first entry of a name. A conversion uses `find`; this reads every entry, as the
    /// media test does.
    ///
    /// # Errors
    ///
    /// [`Missing::NotThere`] for an entry past the chain, else the rule that the entry breaks.
    pub fn font(&self, entry: usize) -> Result<Vec<u8>, Missing> {
        let entry = self.entries.get(entry).ok_or(Missing::NotThere)?;
        let range = entry.eot.clone()?;
        let eot = self.data.get(range).ok_or(Missing::Entry)?;
        let font = unwrap_eot(eot)?;
        sfnt::directory(&font, 0, Origin::Embedded).map_err(Missing::Sfnt)?;
        Ok(font)
    }
}

/// The chain of entries of the inflated `data`: each is read for its face name and where its font is.
/// The chain goes on while the next offset is sound; at the first that is not, it ends.
fn chain(data: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < data.len() && out.len() < MAX_ENTRIES {
        let (entry, next) = one(data, at);
        out.push(entry);
        match next {
            Some(n) if n > at => at = n,
            _ => break,
        }
    }
    out
}

/// The entry at `at` and the offset of the next, if it is sound: past this entry's header, no further
/// than the end of the data, and equal to the end of its font.
fn one(data: &[u8], at: usize) -> (Entry, Option<usize>) {
    let words = |k: usize| le32(data, at.checked_add(4 * k)?);
    let (Some(len), Some(font_at), Some(next), Some(emf_at), Some(emf_len)) =
        (words(0), words(1), words(2), words(3), words(4))
    else {
        return (damaged(None), None);
    };
    let font = inflated_at(font_at)
        .filter(|&f| f >= at.saturating_add(ENTRY_WORDS))
        .zip(usize::try_from(len).ok())
        .and_then(|(f, n)| Some(f..f.checked_add(n)?))
        .filter(|r| r.end <= data.len());
    // The LOGFONT, read first of the two so a face is named though its font is not sound: after the
    // entry's words and before the font.
    let before = font.as_ref().map_or(data.len(), |f| f.start);
    let name = inflated_at(emf_at)
        .filter(|&e| e >= at.saturating_add(ENTRY_WORDS))
        .zip(usize::try_from(emf_len).ok())
        .and_then(|(e, n)| data.get(e..e.checked_add(n).filter(|&end| end <= before)?))
        .and_then(face_name);
    let next = inflated_at(next).filter(|&n| n <= data.len());
    let sound = match (&font, next) {
        (Some(f), Some(n)) if f.end == n => Some(n),
        _ => None,
    };
    let eot = match font {
        Some(f) if sound.is_some() && name.is_some() => Ok(f),
        _ => Err(Missing::Entry),
    };
    (Entry { name, eot }, sound)
}

fn damaged(name: Option<Vec<u16>>) -> Entry {
    Entry {
        name,
        eot: Err(Missing::Entry),
    }
}

/// The TrueType font in an EOT of version 0x00020002 (S70), unmasked: little-endian, magic 0x504C at
/// 34, EOTSize the whole length, flag 4 (compressed) not read, flag 0x10000000 every byte XOR 0x50.
/// The header's strings (family, style, version, full name, root string, signature, EUDC font) are
/// skipped; the font data is what is left, and must be FontDataSize bytes to the end.
fn unwrap_eot(eot: &[u8]) -> Result<Vec<u8>, Missing> {
    let size = le32(eot, 0).ok_or(Missing::EotSize)?;
    if usize::try_from(size) != Ok(eot.len()) {
        return Err(Missing::EotSize);
    }
    if le32(eot, 8) != Some(EOT_VERSION) {
        return Err(Missing::EotVersion);
    }
    if le16(eot, 34) != Some(EOT_MAGIC) {
        return Err(Missing::EotMagic);
    }
    let flags = le32(eot, 12).ok_or(Missing::EotSize)?;
    if flags & EOT_COMPRESSED != 0 {
        return Err(Missing::EotCompressed);
    }
    let data_size =
        usize::try_from(le32(eot, 4).ok_or(Missing::EotSize)?).map_err(|_| Missing::EotSize)?;
    if data_size > MAX_FONT {
        return Err(Missing::TooLarge);
    }
    let start = strings_end(eot).ok_or(Missing::EotSize)?;
    if start.checked_add(data_size) != Some(eot.len()) {
        return Err(Missing::EotSize);
    }
    let font = eot.get(start..).ok_or(Missing::EotSize)?;
    Ok(if flags & EOT_XOR != 0 {
        font.iter().map(|b| b ^ 0x50).collect()
    } else {
        font.to_vec()
    })
}

/// Where the font data starts in a version 0x00020002 EOT: after the fixed 82 bytes, four strings each
/// of a u16 size and a u16 padding after it, the root string (u16 size, padding before it), its
/// checksum and the EUDC code page (u32 each), a u16 padding, the signature and the EUDC font.
fn strings_end(eot: &[u8]) -> Option<usize> {
    let mut at = EOT_FIXED;
    // FamilyName, StyleName, VersionName, FullName, each then a u16 padding; then RootString.
    for _ in 0..5 {
        let n = usize::from(le16(eot, at)?);
        at = at.checked_add(2)?.checked_add(n)?;
        if at > eot.len() {
            return None;
        }
        // The padding before the next size, in every case but after the RootString.
        at = at.checked_add(2)?;
    }
    // After RootString comes its checksum, not a padding: take the padding back.
    at = at.checked_sub(2)?;
    // RootStringCheckSum, EUDCCodePage, Padding6.
    at = at.checked_add(4 + 4 + 2)?;
    let signature = usize::from(le16(eot, at)?);
    at = at.checked_add(2)?.checked_add(signature)?;
    // EUDCFlags, EUDCFontSize, EUDCFontData.
    let eudc = usize::try_from(le32(eot, at.checked_add(4)?)?).ok()?;
    at = at.checked_add(8)?.checked_add(eudc)?;
    (at <= eot.len()).then_some(at)
}

//! The sfnt container (S85 `otff`): big-endian reads, the face of a collection, the table directory
//! as it came, and the layout every font this program hands to krilla is written in (spec 0001 §3d).

use super::NotFound;

/// The `u16` at `off`, big-endian.
pub(super) fn be16(data: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    Some(u16::from_be_bytes(data.get(off..end)?.try_into().ok()?))
}

/// The `i16` at `off`, big-endian.
pub(super) fn be16i(data: &[u8], off: usize) -> Option<i16> {
    be16(data, off).map(|v| i16::from_be_bytes(v.to_be_bytes()))
}

/// The `u32` at `off`, big-endian.
pub(super) fn be32(data: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    Some(u32::from_be_bytes(data.get(off..end)?.try_into().ok()?))
}

/// `len` bytes at `off`, or `None` when any of them is outside `data`.
pub(super) fn bytes(data: &[u8], off: usize, len: usize) -> Option<&[u8]> {
    data.get(off..off.checked_add(len)?)
}

/// A table tag.
pub(super) type Tag = [u8; 4];

/// Where table `tag` is in a plain font (not a collection) laid out by [`layout`]: its offset and
/// length, read from the font's own table directory and inside the font; `None` when it has no
/// such table or the directory is short.
pub(super) fn table_place(font: &[u8], tag: &Tag) -> Option<(usize, usize)> {
    let n = be16(font, 4)?;
    (0..usize::from(n)).find_map(|i| {
        let at = 12 + 16 * i;
        if bytes(font, at, 4)? != tag {
            return None;
        }
        let off = usize::try_from(be32(font, at + 8)?).ok()?;
        let len = usize::try_from(be32(font, at + 12)?).ok()?;
        bytes(font, off, len).map(|_| (off, len))
    })
}

/// The tables taken as they are into the rebuilt font (spec 0001 §3d), in byte order of the tags.
pub(super) const TAKEN: [Tag; 11] = [
    *b"OS/2", *b"cvt ", *b"fpgm", *b"glyf", *b"head", *b"hhea", *b"hmtx", *b"loca", *b"maxp",
    *b"post", *b"prep",
];

/// The tables the directory check looks at: the taken ones, and `name` and `cmap`.
pub(super) const LOOKED_AT: [Tag; 13] = [
    *b"OS/2", *b"cvt ", *b"fpgm", *b"glyf", *b"head", *b"hhea", *b"hmtx", *b"loca", *b"maxp",
    *b"post", *b"prep", *b"name", *b"cmap",
];

/// sfnt version 1.0 (TrueType outlines).
const TRUETYPE: u32 = 0x0001_0000;
/// sfnt version `true` (old Apple TrueType).
const TRUE: u32 = u32::from_be_bytes(*b"true");
/// sfnt version `OTTO` (CFF outlines).
const OTTO: u32 = u32::from_be_bytes(*b"OTTO");
/// A collection's header tag.
const TTCF: u32 = u32::from_be_bytes(*b"ttcf");

/// At most this many faces in a collection (spec 0001 §8, "Font search").
pub(super) const MAX_COLLECTION_FACES: u32 = 256;

/// What a font's tables may be, by where it comes from (spec 0001 §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A font of the document's own (tag 37680): 4 MiB and 64 sfnt tables.
    Embedded,
    /// A font file on the machine, of `--font-dir`, bundled, or made by this program: 64 MiB of the
    /// tables it gives.
    File,
}

impl Origin {
    /// The most bytes of the tables a face may give (those taken, `name` and `cmap`).
    pub(super) fn max_table_bytes(self) -> u64 {
        match self {
            Origin::Embedded => 4 << 20,
            Origin::File => 64 << 20,
        }
    }

    /// The most entries of its directory.
    fn max_tables(self) -> u16 {
        match self {
            Origin::Embedded => 64,
            Origin::File => u16::MAX,
        }
    }
}

/// The tables of one face that the directory check looked at, each inside the file and there once.
#[derive(Debug, Default)]
pub(super) struct Directory<'a> {
    tables: Vec<(Tag, &'a [u8])>,
}

impl<'a> Directory<'a> {
    /// The table of `tag`, if the face has it.
    pub(super) fn get(&self, tag: &Tag) -> Option<&'a [u8]> {
        self.tables.iter().find(|(t, _)| t == tag).map(|(_, d)| *d)
    }
}

/// The faces of the collection whose header starts `header` (`ttcf`, major version 1 or 2, 1 to
/// [`MAX_COLLECTION_FACES`] faces); `None` for a plain font. Used on a whole file and on the
/// search's first 12 bytes alike.
///
/// # Errors
///
/// [`NotFound::Directory`] under 4 bytes; [`NotFound::Collection`] for any other header.
pub(super) fn collection_faces(header: &[u8]) -> Result<Option<u32>, NotFound> {
    let tag = be32(header, 0).ok_or(NotFound::Directory)?;
    if tag != TTCF {
        return Ok(None);
    }
    let major = be16(header, 4).ok_or(NotFound::Collection)?;
    let faces = be32(header, 8).ok_or(NotFound::Collection)?;
    if !(1..=2).contains(&major) || faces == 0 || faces > MAX_COLLECTION_FACES {
        return Err(NotFound::Collection);
    }
    Ok(Some(faces))
}

/// Whether sfnt version `version` is of TrueType outlines (00010000 or `true`): else
/// [`NotFound::Cff`] for `OTTO`, [`NotFound::NotTrueType`] for any other.
///
/// # Errors
///
/// As above.
pub(super) fn truetype_version(version: u32) -> Result<(), NotFound> {
    match version {
        TRUETYPE | TRUE => Ok(()),
        OTTO => Err(NotFound::Cff),
        _ => Err(NotFound::NotTrueType),
    }
}

/// Whether table tag `tag` is a CFF one (`CFF `, `CFF2`): the face is not TrueType outlines.
pub(super) fn is_cff(tag: &[u8]) -> bool {
    tag == b"CFF " || tag == b"CFF2"
}

/// Whether a face whose table tags `has` answers for has TrueType outlines (`glyf` and `loca`).
pub(super) fn has_outlines(mut has: impl FnMut(&Tag) -> bool) -> bool {
    has(b"glyf") && has(b"loca")
}

/// Where the directory of face `index` starts: 0 for a plain font (index 0 only), else from the
/// collection's header.
fn face_offset(file: &[u8], index: u32) -> Result<usize, NotFound> {
    let Some(faces) = collection_faces(file)? else {
        return if index == 0 {
            Ok(0)
        } else {
            Err(NotFound::Collection)
        };
    };
    if index >= faces {
        return Err(NotFound::Collection);
    }
    let at = 12usize
        .checked_add(usize::try_from(index).map_err(|_| NotFound::Collection)? * 4)
        .ok_or(NotFound::Collection)?;
    let off = be32(file, at).ok_or(NotFound::Collection)?;
    usize::try_from(off).map_err(|_| NotFound::Collection)
}

/// The directory check (spec 0001 §3d, check 1's first row), on the file as it came: the face is
/// TrueType (version 00010000 or `true`, with `glyf` and `loca`, no `CFF ` or `CFF2`); each table
/// looked at is inside the file and there once. A table not looked at is read for its tag only.
pub(super) fn directory(
    file: &[u8],
    index: u32,
    origin: Origin,
) -> Result<Directory<'_>, NotFound> {
    let at = face_offset(file, index)?;
    truetype_version(be32(file, at).ok_or(NotFound::Directory)?)?;
    let count =
        be16(file, at.checked_add(4).ok_or(NotFound::Directory)?).ok_or(NotFound::Directory)?;
    if count > origin.max_tables() {
        return Err(NotFound::TooLarge);
    }
    let mut dir = Directory::default();
    let mut sum = 0u64;
    for i in 0..usize::from(count) {
        let entry = i
            .checked_mul(16)
            .and_then(|e| e.checked_add(at)?.checked_add(12))
            .ok_or(NotFound::Directory)?;
        let tag: Tag = bytes(file, entry, 4)
            .and_then(|t| t.try_into().ok())
            .ok_or(NotFound::Directory)?;
        if is_cff(&tag) {
            return Err(NotFound::Cff);
        }
        if !LOOKED_AT.contains(&tag) {
            continue;
        }
        let off = be32(file, entry + 8).ok_or(NotFound::Directory)?;
        let len = be32(file, entry + 12).ok_or(NotFound::Directory)?;
        let data =
            crate::bytes::slice(file, u64::from(off), u64::from(len)).ok_or(NotFound::Directory)?;
        if dir.get(&tag).is_some() {
            return Err(NotFound::Directory);
        }
        sum = sum.saturating_add(u64::from(len));
        if sum > origin.max_table_bytes() {
            return Err(NotFound::TooLarge);
        }
        dir.tables.push((tag, data));
    }
    if !has_outlines(|tag| dir.get(tag).is_some()) {
        return Err(NotFound::NotTrueType);
    }
    Ok(dir)
}

/// A table's checksum: the sum of its `u32`, the last one zero padded (S85).
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        for (to, from) in word.iter_mut().zip(chunk) {
            *to = *from;
        }
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// A font of `tables` in the layout of spec 0001 §3d: version 00010000, the table count n, then
/// 16 × 2^e, e and 16 n − 16 × 2^e with e = ⌊log2 n⌋; 16 bytes a table (tag, checksum, offset,
/// length) in byte order of the tags; each table on 4 bytes, zero padded. `None` when the tables are
/// not in that order, or the font would not fit its offsets.
pub(super) fn layout(tables: &[(Tag, &[u8])]) -> Option<Vec<u8>> {
    let n = u16::try_from(tables.len()).ok().filter(|&n| n > 0)?;
    if tables.windows(2).any(|w| matches!(w, [a, b] if a.0 >= b.0)) {
        return None;
    }
    let e = n.ilog2();
    let range = 16u16.checked_mul(1 << e)?;
    let shift = n.checked_mul(16)?.checked_sub(range)?;
    let head = 12 + 16 * usize::from(n);
    let mut size = head;
    for (_, data) in tables {
        size = size.checked_add(data.len().checked_next_multiple_of(4)?)?;
    }
    u32::try_from(size).ok()?;
    let mut out = Vec::with_capacity(size);
    out.extend(TRUETYPE.to_be_bytes());
    for v in [n, range, u16::try_from(e).ok()?, shift] {
        out.extend(v.to_be_bytes());
    }
    let mut at = head;
    for (tag, data) in tables {
        out.extend(tag);
        out.extend(checksum(data).to_be_bytes());
        out.extend(u32::try_from(at).ok()?.to_be_bytes());
        out.extend(u32::try_from(data.len()).ok()?.to_be_bytes());
        at = at.checked_add(data.len().checked_next_multiple_of(4)?)?;
    }
    for (_, data) in tables {
        out.extend_from_slice(data);
        out.resize(out.len().checked_next_multiple_of(4)?, 0);
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    #[test]
    fn the_layout_of_one_to_twelve_tables_has_the_binary_search_fields_of_the_spec() {
        let data = [1u8, 2, 3];
        let tags: Vec<Tag> = (0..12u8).map(|i| [b'a' + i, b' ', b' ', b' ']).collect();
        for n in 1..=12usize {
            let tables: Vec<(Tag, &[u8])> = tags[..n].iter().map(|t| (*t, &data[..])).collect();
            let font = layout(&tables).unwrap();
            let e = (n as f64).log2().floor() as u16;
            assert_eq!(be16(&font, 4), Some(n as u16));
            assert_eq!(be16(&font, 6), Some(16 << e));
            assert_eq!(be16(&font, 8), Some(e));
            assert_eq!(be16(&font, 10), Some(16 * n as u16 - (16 << e)));
            assert_eq!(font.len(), 12 + 16 * n + 4 * n);
            // The checksum of 01 02 03 00.
            assert_eq!(be32(&font, 16), Some(0x0102_0300));
        }
    }

    #[test]
    fn tables_out_of_tag_order_are_not_laid_out() {
        let d = [0u8; 4];
        assert!(layout(&[(*b"loca", &d), (*b"glyf", &d)]).is_none());
        assert!(layout(&[(*b"glyf", &d), (*b"glyf", &d)]).is_none());
        assert!(layout(&[]).is_none());
    }
}

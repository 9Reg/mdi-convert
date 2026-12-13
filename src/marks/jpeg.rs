//! A picture mark's JPEG (MDI-FORMAT §13.7; spec 0001 §3b "Marks", §8, §9): checked by our own
//! pre-scan, then decoded by `zune-jpeg` to 8-bit RGB, or a named reason it is left out. Nothing
//! here scales or draws.
//!
//! Two steps, so that the writer charges before anything is allocated:
//!
//! 1. [`read_header`] walks the bytes once and allocates nothing. It reads the frame (size,
//!    components, sampling), counts the scans outside entropy data and the segments, reads the
//!    first Exif APP1's orientation, and checks §8's caps: [`MAX_SIDE`] a side, [`MAX_SCANS`],
//!    [`MAX_SEGMENTS`], [`MAX_HUFFMAN_TABLES`], [`MAX_SCAN_WORK`], [`MAX_OUTPUT_BYTES`] of output, and
//!    2 × the padded samples of all
//!    components + the crate's buffers + the output ≤ [`MAX_WORKING_BYTES`] (the coefficients
//!    `zune-jpeg` holds as `i16` for a progressive file, or a baseline one whose first scan lacks a
//!    component; its rows, its copies of APPn segments and its own blocks,
//!    [`Header::buffer_bytes`]). It needs a
//!    start (`ff d8`), one frame of 8 bits (`SOF0`, `SOF1` or `SOF2`) before the first scan, and an
//!    end (`ff d9`); bytes after the end are not read. It finds each marker where the crate finds
//!    it (`next_marker`), so the scans it counts and the frame it reads are the crate's.
//! 2. The writer charges [`Header::working_bytes`] (the page's JPEG room, 768 MiB) and
//!    [`Header::output_bytes`] (decoded picture bytes, 2 GiB a file) and then calls [`decode`]:
//!    `zune-jpeg` with the same caps on its `DecoderOptions` and strict mode on. After its
//!    `decode_headers`, what it read is checked against the header before the output is reserved
//!    (`try_reserve_exact`) and decoded into: the size, the components (of the frame and of its
//!    colour), the output's bytes, the frame's kind (`SOF2` or not) and largest sampling factors
//!    (the crate gives no component's own), and the colour (RGB-coded or not).
//!
//! A cap passed is [`Fault::Work`]; anything the pre-scan or the decoder cannot read is
//! [`Fault::Jpeg`]; each with a detail in words, never bytes of the file. The decoder runs under
//! `catch_unwind` with the panic hook quiet (as a font's proof, spec 0001 §3d): a panic in it is
//! `jpeg` *(Claude's call: the crate is not ours, and a crash would lose the whole file)*.
//!
//! **The pixels** are the decoder's RGB as decoded: its YCbCr to RGB (or an Adobe RGB file's
//! samples), no colour profile applied. A grey JPEG is its sample in all three channels, a
//! 4-component one the crate's CMYK (or YCCK) to RGB *(Claude's call: spec 0001 §3b draws "not a
//! 3-component JPEG" and says not how)*.
//!
//! **Unkeyed** ([`Header::unkeyed`]): an Exif orientation other than 1 (a damaged Exif too; no Exif,
//! or an Exif without the tag, is drawn as 1 is), not 3 components, 3 components coded as RGB (no
//! YCbCr to RGB; the key is YCbCr), or chroma subsampled (the
//! crate's upsampling; the key is 1 × 1, *(Claude's call)*). The fourth rule of §3b, fewer pixels
//! than its box in either direction, is the writer's: only it knows the box in page pixels.

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, SampleRatios};

use super::Fault;
use crate::font::quietly;

const MIB: u64 = 1 << 20;

/// Spec 0001 §8, "A mark's picture (JPEG)": 20 000 pixels a side.
pub const MAX_SIDE: u32 = 20_000;
/// Spec 0001 §8: 100 scans, counted by the pre-scan whatever the frame.
pub const MAX_SCANS: u32 = 100;
/// Spec 0001 §8: 1 024 marker segments (every marker with a length, scans included), so that no
/// walk `zune-jpeg` makes over the segments it has read (its extended-XMP reassembly after every
/// header marker) can grow past a few milliseconds.
pub const MAX_SEGMENTS: u32 = 1024;
/// Spec 0001 §8: 1 024 Huffman tables, counted inside every DHT segment of the file: the crate
/// builds each table it reads, so tables of one code packed into the segments ran 2.13 s.
pub const MAX_HUFFMAN_TABLES: u32 = 1024;
/// Spec 0001 §8: the scans' work, [`Header::scan_work`]. Zero bits cost nothing in the file, so
/// without it 100 progressive scans over a large frame ran 57.7 s from about 2 KB; at the cap the
/// slowest shapes measured about 5 s, and libjpeg's progressive scripts (at most 892 410 000) pass.
pub const MAX_SCAN_WORK: u64 = 901_800_000;
/// What a scan costs the crate for every block it visits besides its coefficients (a refill, a
/// Huffman decode, the DC or end-of-block step), in coefficients *(Claude's call: measured, spec
/// 0001 §9)*.
pub const SCAN_BLOCK_COST: u64 = 1;
/// Spec 0001 §8: the output, 3 bytes a pixel, at most 256 MiB.
pub const MAX_OUTPUT_BYTES: u64 = 256 * MIB;
/// Spec 0001 §8: 2 × the padded samples of all components + the output, at most 768 MiB.
pub const MAX_WORKING_BYTES: u64 = 768 * MIB;

/// Why a picture is left out: the report's fault and the rule met, in words.
pub type Miss = (Fault, &'static str);

const NO_START: Miss = (Fault::Jpeg, "no start marker");
const CUT: Miss = (Fault::Jpeg, "cut short");
const BETWEEN: Miss = (Fault::Jpeg, "bytes between segments");
const OUT_OF_PLACE: Miss = (Fault::Jpeg, "a marker out of place");
const SEGMENT: Miss = (Fault::Jpeg, "a segment length past the end");
const PROCESS: Miss = (
    Fault::Jpeg,
    "a process not drawn (lossless, hierarchical, arithmetic or a line count)",
);
const RESERVED: Miss = (Fault::Jpeg, "a reserved marker");
const LATE_COLOUR: Miss = (Fault::Jpeg, "a colour transform after a scan");
const TWO_FRAMES: Miss = (Fault::Jpeg, "two frames");
const FRAME: Miss = (Fault::Jpeg, "a frame header not of its length");
const PRECISION: Miss = (Fault::Jpeg, "not 8 bits a sample");
const EMPTY: Miss = (Fault::Jpeg, "a side of 0");
const COMPONENTS: Miss = (Fault::Jpeg, "not 1 to 4 components");
const SAMPLING: Miss = (Fault::Jpeg, "a sampling factor not 1 to 4");
const SCAN_FIRST: Miss = (Fault::Jpeg, "a scan before the frame");
const NO_SCAN: Miss = (Fault::Jpeg, "no frame or no scan");
const SCAN_CUT: Miss = (Fault::Jpeg, "scan data with no end");
const HEADERS: Miss = (Fault::Jpeg, "its headers do not decode");
const OTHER_SIZE: Miss = (Fault::Jpeg, "the decoder reads another size");
const OTHER_FRAME: Miss = (Fault::Jpeg, "the decoder reads another frame");
const OTHER_COLOUR: Miss = (Fault::Jpeg, "the decoder reads another colour");
const DOES_NOT_DECODE: Miss = (Fault::Jpeg, "it does not decode");
const DECODER_PANIC: Miss = (Fault::Jpeg, "the decoder stopped");
const SIDE: Miss = (Fault::Work, "a side over 20 000 pixels");
const SCANS: Miss = (Fault::Work, "over 100 scans");
const SEGMENTS: Miss = (Fault::Work, "over 1 024 segments");
const TABLES: Miss = (Fault::Work, "over 1 024 Huffman tables");
const SCAN_WORK: Miss = (Fault::Work, "its scans' work over 901 800 000");
const HUFFMAN: Miss = (
    Fault::Jpeg,
    "a Huffman table segment not of its tables' length",
);
const OUTPUT: Miss = (Fault::Work, "its pixels over 256 MiB");
const WORKING: Miss = (Fault::Work, "its coefficients and pixels over 768 MiB");
const MEMORY: Miss = (Fault::Work, "no memory for its pixels");

/// The orientation of the first Exif APP1 (tag 0x0112 of IFD0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// No Exif APP1, or one without the tag: drawn as stored, as 1 is.
    Absent,
    /// The tag's value (1 is the one seen).
    Value(u16),
    /// An Exif APP1 whose TIFF header, IFD0 or tag cannot be read within its segment.
    Damaged,
}

/// Why a decoded picture is drawn by a rule no key has checked (spec 0001 §3b); the writer adds its
/// box (fewer pixels than the box either way).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unkeyed {
    /// An Exif orientation other than 1, or a damaged Exif: drawn as stored, not turned.
    Orientation,
    /// Not 3 components.
    Components,
    /// Three components coded as RGB ([`Header::rgb`]): no YCbCr to RGB, a path the key (YCbCr)
    /// has not checked.
    Colour,
    /// A component sampled less than another: the decoder's upsampling.
    Subsampled,
}

impl Unkeyed {
    /// The rule's name, in words.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Unkeyed::Orientation => "orientation",
            Unkeyed::Components => "components",
            Unkeyed::Colour => "colour",
            Unkeyed::Subsampled => "subsampled",
        }
    }
}

/// What the pre-scan read: everything the writer charges and reports before the decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Pixels a row, 1 to [`MAX_SIDE`].
    pub width: u32,
    /// Rows, 1 to [`MAX_SIDE`].
    pub height: u32,
    /// Components of the frame, 1 to 4.
    pub components: u8,
    /// `SOF2`.
    pub progressive: bool,
    /// Scans (`SOS` outside entropy data), 1 to [`MAX_SCANS`].
    pub scans: u32,
    /// The scans' work, up to [`MAX_SCAN_WORK`]: over every scan, the blocks it covers (each of its
    /// components' blocks padded to whole MCUs) × ([`SCAN_BLOCK_COST`] + the coefficients it codes
    /// a block: Se − Ss + 1 in a progressive scan, so a DC scan 1; 64 in a baseline one, or when
    /// Ss or Se is out of order). A scan header the crate would refuse counts every block of the frame.
    pub scan_work: u64,
    /// A component's sampling factors are not the largest ones.
    pub subsampled: bool,
    /// The largest horizontal and vertical sampling factors of the frame, 1 to 4 each.
    pub sampling: (u8, u8),
    /// Three components coded as RGB (an Adobe APP14 colour transform 0, or component ids `R`,
    /// `G`, `B`): the decoder copies them, with no YCbCr to RGB.
    pub rgb: bool,
    /// The first Exif APP1's orientation.
    pub orientation: Orientation,
    /// The samples of all components, each padded to whole MCUs (what `zune-jpeg` holds
    /// coefficients for).
    pub padded_samples: u64,
    /// What `zune-jpeg` holds besides the coefficients and the output, in bytes: its rows of
    /// samples (`i16`) and upsampling scratch, its copies of the APPn segments and what it keeps
    /// for each, and its own small blocks; an upper bound with 1 MiB margin for zune's resize.
    pub buffer_bytes: u64,
}

impl Header {
    /// The decoded pixels' bytes: width × height × 3.
    #[must_use]
    pub fn output_bytes(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * 3
    }

    /// The decode's room by §8: 2 × the padded samples + the crate's buffers + the output.
    #[must_use]
    pub fn working_bytes(&self) -> u64 {
        self.padded_samples
            .saturating_mul(2)
            .saturating_add(self.buffer_bytes)
            .saturating_add(self.output_bytes())
    }

    /// The first reason, in the order of [`Unkeyed`], this picture is drawn by a rule no key has
    /// checked; `None` when it is not. The box is the writer's to check.
    #[must_use]
    pub fn unkeyed(&self) -> Option<Unkeyed> {
        if !matches!(
            self.orientation,
            Orientation::Absent | Orientation::Value(1)
        ) {
            Some(Unkeyed::Orientation)
        } else if self.components != 3 {
            Some(Unkeyed::Components)
        } else if self.rgb {
            Some(Unkeyed::Colour)
        } else if self.subsampled {
            Some(Unkeyed::Subsampled)
        } else {
            None
        }
    }

    /// §8's caps on a header (the pre-scan's checks, again in [`decode`]).
    fn within_caps(&self) -> Result<(), Miss> {
        if self.width > MAX_SIDE || self.height > MAX_SIDE {
            return Err(SIDE);
        }
        if self.output_bytes() > MAX_OUTPUT_BYTES {
            return Err(OUTPUT);
        }
        if self.working_bytes() > MAX_WORKING_BYTES {
            return Err(WORKING);
        }
        Ok(())
    }
}

/// The frame as the pre-scan reads it.
struct Frame {
    width: u32,
    height: u32,
    components: u8,
    progressive: bool,
    subsampled: bool,
    sampling: (u8, u8),
    /// Three components of ids `R`, `G`, `B`.
    rgb_ids: bool,
    padded_samples: u64,
    /// The crate's rows of samples and upsampling scratch, in bytes.
    row_bytes: u64,
    /// Each component's id and its blocks padded to whole MCUs, in frame order.
    blocks: [(u8, u64); 4],
    /// Of the first `components` of `blocks`.
    all_blocks: u64,
}

impl Frame {
    /// A scan's work (see [`Header::scan_work`]) from its `SOS` payload.
    fn scan_work(&self, sos: &[u8]) -> u64 {
        let ns = usize::from(sos.first().copied().unwrap_or(0));
        let ids = sos.get(1..).unwrap_or(&[]).iter().step_by(2).take(ns);
        let used = self
            .blocks
            .get(..usize::from(self.components))
            .unwrap_or(&[]);
        let mut blocks = 0u64;
        let mut known = (1..=4).contains(&ns) && sos.len() == 1 + 2 * ns + 3;
        for &id in ids {
            match used.iter().find(|c| c.0 == id) {
                Some(c) => blocks = blocks.saturating_add(c.1),
                None => known = false,
            }
        }
        if !known {
            blocks = self.all_blocks;
        }
        let (ss, se) = (sos.get(1 + 2 * ns), sos.get(2 + 2 * ns));
        let per_block = match (ss, se) {
            (Some(&ss), Some(&se)) if self.progressive && ss <= se && se <= 63 => {
                u64::from(se - ss) + 1
            }
            _ => 64,
        };
        blocks.saturating_mul(SCAN_BLOCK_COST + per_block)
    }
}

/// The Huffman tables of a DHT payload, walked as the crate walks them (`parse_huffman`): each
/// a class (0 or 1) and index (0 to 3) byte, 16 counts and as many codes as they sum to (at most
/// 256), until the payload ends exactly; anything else is the crate's error, so `jpeg`.
fn huffman_tables(p: &[u8]) -> Result<u32, Miss> {
    let (mut at, mut tables) = (0usize, 0u32);
    while at < p.len() {
        let (info, counts) = (
            p.get(at).ok_or(HUFFMAN)?,
            p.get(at + 1..at + 17).ok_or(HUFFMAN)?,
        );
        // The crate refuses a class over 1, an index of 4 or more and over 256 codes.
        if info >> 4 > 1 || info & 15 >= 4 {
            return Err(HUFFMAN);
        }
        let codes: usize = counts.iter().map(|&c| usize::from(c)).sum();
        if codes > 256 {
            return Err(HUFFMAN);
        }
        at = at + 17 + codes;
        if at > p.len() {
            return Err(HUFFMAN);
        }
        tables += 1;
    }
    Ok(tables)
}

/// What the crate may hold of the APPn segments: each payload up to three times (its own copy,
/// the extended XMP it reassembles, and the copy `info()` hands back) *(Claude's call: an upper
/// bound, not measured)*.
const APP_COPIES: u64 = 3;
/// Added to [`Header::buffer_bytes`]: the crate's resize of an upsampling buffer holds the old one
/// and the new together, and tiny ICC chunks cost it more than their payload.
const BUFFER_MARGIN: u64 = 1 << 20;

/// What the crate holds for each APPn segment besides its bytes: an entry in a growing list (an
/// ICC chunk's is 32 bytes; old and new list together while it grows) and a heap block
/// *(Claude's call: measured, 1 019 ICC chunks of 1 byte peaked 3.8 KB past their 3 copies,
/// `tests/jpeg_memory.rs`)*.
const APP_SEGMENT_BYTES: u64 = 128;

/// The crate's own small blocks, whatever the frame (its tables, components, scan state): measured
/// at most 224 bytes past the rest of the formula, on a 1 × 1 picture (`tests/jpeg_memory.rs`)
/// *(Claude's call: more, never less)*.
const DECODER_BYTES: u64 = 64 * 1024;

/// Reads and checks the JPEG without decoding it (step 1 above). Allocates nothing.
///
/// # Errors
/// [`Fault::Work`] past a cap of §8, [`Fault::Jpeg`] when the bytes are not a JPEG of the
/// shape read here.
pub fn read_header(jpeg: &[u8]) -> Result<Header, Miss> {
    if jpeg.get(..2) != Some(&[0xFF, 0xD8][..]) {
        return Err(NO_START);
    }
    let mut pos = 2usize;
    let mut frame: Option<Frame> = None;
    let mut scans = 0u32;
    let mut segments = 0u32;
    let mut orientation = Orientation::Absent;
    let mut exif_seen = false;
    let mut transform: Option<u8> = None;
    // The APPn segments' charge: their payloads APP_COPIES times and APP_SEGMENT_BYTES each.
    let mut app_bytes = 0u64;
    let mut tables = 0u32;
    let mut scan_work = 0u64;
    loop {
        let marker = next_marker(jpeg, &mut pos)?;
        match marker {
            0xD9 => break,
            0x01 | 0xD0..=0xD8 => return Err(OUT_OF_PLACE),
            0x02..=0xBF | 0xF0..=0xFD => return Err(RESERVED),
            _ => {}
        }
        segments += 1;
        if segments > MAX_SEGMENTS {
            return Err(SEGMENTS);
        }
        let (payload, end) = segment(jpeg, pos)?;
        if (0xE0..=0xEF).contains(&marker) {
            app_bytes = app_bytes
                .saturating_add(payload.len() as u64 * APP_COPIES)
                .saturating_add(APP_SEGMENT_BYTES);
        }
        match marker {
            0xC0..=0xC2 => {
                if frame.is_some() {
                    return Err(TWO_FRAMES);
                }
                frame = Some(read_frame(payload, marker == 0xC2)?);
            }
            0xC3 | 0xC5..=0xCF | 0xDC | 0xDE | 0xDF => return Err(PROCESS),
            // The crate reads an Adobe transform wherever it meets one; after a scan it would change
            // the colour of a picture half decoded.
            0xEE if scans > 0 => return Err(LATE_COLOUR),
            // The crate's reading (`parse_app14`): "Adobe" and at least 12 bytes, the transform at
            // 11; the last one before the scan holds. A shorter one is the crate's error.
            0xEE => {
                if payload.starts_with(b"Adobe") {
                    transform = payload.get(11).copied();
                }
            }
            0xC4 => {
                tables = tables.saturating_add(huffman_tables(payload)?);
                if tables > MAX_HUFFMAN_TABLES {
                    return Err(TABLES);
                }
            }
            0xDA => {
                let Some(f) = frame.as_ref() else {
                    return Err(SCAN_FIRST);
                };
                scans += 1;
                if scans > MAX_SCANS {
                    return Err(SCANS);
                }
                scan_work = scan_work.saturating_add(f.scan_work(payload));
                if scan_work > MAX_SCAN_WORK {
                    return Err(SCAN_WORK);
                }
                pos = skip_entropy(jpeg, end)?;
                continue;
            }
            0xE1 if !exif_seen => {
                if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                    exif_seen = true;
                    orientation = exif_orientation(tiff);
                }
            }
            _ => {}
        }
        pos = end;
    }
    let Some(frame) = frame else {
        return Err(NO_SCAN);
    };
    if scans == 0 {
        return Err(NO_SCAN);
    }
    let header = Header {
        width: frame.width,
        height: frame.height,
        components: frame.components,
        progressive: frame.progressive,
        scans,
        scan_work,
        subsampled: frame.subsampled,
        sampling: frame.sampling,
        // As the crate reads the colour (`decode_headers`, `setup_component_params`): ids R, G, B
        // at the first scan, or an Adobe transform 0 (its CMYK, made RGB for 3 components).
        rgb: frame.components == 3 && (frame.rgb_ids || transform == Some(0)),
        orientation,
        padded_samples: frame.padded_samples,
        buffer_bytes: frame
            .row_bytes
            .saturating_add(app_bytes)
            .saturating_add(DECODER_BYTES)
            .saturating_add(BUFFER_MARGIN),
    };
    header.within_caps()?;
    Ok(header)
}

/// At `pos` an `ff`, then any run of `ff` and `00` ending in `ff`, then the marker: returns it,
/// `pos` past it.
///
/// This is where `zune-jpeg` 0.5.15 finds the marker too, in each of its three readers: its header
/// loop and its search between scans (`get_marker`) both pass `ff ff` and `ff 00` before a marker
/// and take the first byte other than `ff` or `00` as one when an `ff` is right before it; its
/// scan data reader takes `ff 00` as a stuffed byte, which [`skip_entropy`] passes before this is
/// called. A byte other than `ff` where a marker should start, or a `00` right before the marker
/// byte, is refused: the crate would pass over it and read on, where we would not *(Claude's call)*.
fn next_marker(jpeg: &[u8], pos: &mut usize) -> Result<u8, Miss> {
    match jpeg.get(*pos) {
        Some(0xFF) => {}
        Some(_) => return Err(BETWEEN),
        None => return Err(CUT),
    }
    let mut at = *pos;
    let mut last = 0xFF;
    loop {
        at = at.checked_add(1).ok_or(CUT)?;
        match jpeg.get(at) {
            Some(&b @ (0xFF | 0x00)) => last = b,
            Some(_) if last != 0xFF => return Err(BETWEEN),
            Some(&m) => {
                *pos = at.checked_add(1).ok_or(CUT)?;
                return Ok(m);
            }
            None => return Err(CUT),
        }
    }
}

/// The segment whose length is at `pos`: its payload (after the length) and the offset past it.
fn segment(jpeg: &[u8], pos: usize) -> Result<(&[u8], usize), Miss> {
    let len = be16(jpeg, pos).ok_or(CUT)?;
    if len < 2 {
        return Err(SEGMENT);
    }
    let end = pos.checked_add(usize::from(len)).ok_or(SEGMENT)?;
    let payload = jpeg.get(pos + 2..end).ok_or(SEGMENT)?;
    Ok((payload, end))
}

/// The entropy data from `start`: skips stuffed `ff 00`, restart markers and fill bytes, and
/// returns the offset of the `ff` of the next marker.
fn skip_entropy(jpeg: &[u8], start: usize) -> Result<usize, Miss> {
    let mut at = start;
    loop {
        let rest = jpeg.get(at..).ok_or(SCAN_CUT)?;
        let ff = rest.iter().position(|&b| b == 0xFF).ok_or(SCAN_CUT)?;
        let ff = at.checked_add(ff).ok_or(SCAN_CUT)?;
        let next = ff.checked_add(1).ok_or(SCAN_CUT)?;
        match jpeg.get(next) {
            Some(0x00 | 0xD0..=0xD7) => at = next.checked_add(1).ok_or(SCAN_CUT)?,
            // A fill byte: the marker's `ff` is the last of the run.
            Some(0xFF) => at = next,
            Some(_) => return Ok(ff),
            None => return Err(SCAN_CUT),
        }
    }
}

/// A `SOF0`, `SOF1` or `SOF2` payload: size, components and their sampling, §8's sides.
fn read_frame(p: &[u8], progressive: bool) -> Result<Frame, Miss> {
    let precision = *p.first().ok_or(FRAME)?;
    let height = be16(p, 1).ok_or(FRAME)?;
    let width = be16(p, 3).ok_or(FRAME)?;
    let n = *p.get(5).ok_or(FRAME)?;
    if p.len() != 6 + 3 * usize::from(n) {
        return Err(FRAME);
    }
    if precision != 8 {
        return Err(PRECISION);
    }
    if !(1..=4).contains(&n) {
        return Err(COMPONENTS);
    }
    if width == 0 || height == 0 {
        return Err(EMPTY);
    }
    let (width, height) = (u32::from(width), u32::from(height));
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(SIDE);
    }
    let mut factors = [(1u64, 1u64); 4];
    for (i, slot) in factors.iter_mut().take(usize::from(n)).enumerate() {
        let hv = *p.get(7 + 3 * i).ok_or(FRAME)?;
        let (h, v) = (hv >> 4, hv & 0x0F);
        // The crate refuses a horizontal factor that is not a power of two (`components.rs`,
        // `Components::from`) and has no rule on the vertical one, so 3 is read only down.
        if !matches!(h, 1 | 2 | 4) || !(1..=4).contains(&v) {
            return Err(SAMPLING);
        }
        *slot = (u64::from(h), u64::from(v));
    }
    let used = factors.get(..usize::from(n)).ok_or(FRAME)?;
    let h_max = used.iter().map(|f| f.0).max().unwrap_or(1);
    let v_max = used.iter().map(|f| f.1).max().unwrap_or(1);
    // MCUs across and down at the largest factors (zune-jpeg's mcu_x, mcu_y; with all factors 1,
    // its non-interleaved ⌈W / 8⌉ and ⌈H / 8⌉, the same numbers).
    let mcu_x = u64::from(width).div_ceil(8 * h_max);
    let mcu_y = u64::from(height).div_ceil(8 * v_max);
    let padded_samples = used
        .iter()
        .map(|&(h, v)| mcu_x * 8 * h * mcu_y * 8 * v)
        .sum();
    // The crate's rows, `i16` each, a component c of stride S = h × mcu_x × 8 and upsampling
    // ratio r = (h_max / h) × (v_max / v): its MCU row of samples (8 v rows, `mcu.rs`,
    // `mcu_prog.rs`), the rows kept for upsampling (`row`, `row_up`, the first destination: v
    // each, and v r), its upsampled rows (16 r, `components.rs` `setup_upsample_scanline`, and
    // `worker.rs` resizing it) and the rest of v rows the workers use: S (18 v + v r + 16 r); and
    // one upsampler scratch of 8 rows of the widest stride. Counted for every frame, upsampled or
    // not *(Claude's call: more, never less)*.
    let strides = used.iter().map(|&(h, v)| {
        let stride = h * mcu_x * 8;
        let r = (h_max / h) * (v_max / v);
        (stride, stride * (18 * v + v * r + 16 * r))
    });
    let widest = strides.clone().map(|s| s.0).max().unwrap_or(0);
    let row_samples: u64 = strides.map(|s| s.1).sum::<u64>() + 8 * widest;
    let mut blocks = [(0u8, 0u64); 4];
    for (i, (slot, &(h, v))) in blocks.iter_mut().zip(used).enumerate() {
        *slot = (*p.get(6 + 3 * i).ok_or(FRAME)?, mcu_x * h * mcu_y * v);
    }
    Ok(Frame {
        blocks,
        all_blocks: padded_samples / 64,
        width,
        height,
        components: n,
        progressive,
        subsampled: used.iter().any(|&f| f != (h_max, v_max)),
        // 1 to 4 each, checked above.
        sampling: (h_max as u8, v_max as u8),
        rgb_ids: n == 3 && (0..3).all(|i| p.get(6 + 3 * i).copied() == b"RGB".get(i).copied()),
        padded_samples,
        row_bytes: row_samples * 2,
    })
}

/// IFD0's orientation in an Exif APP1's TIFF bytes; every offset is checked inside them.
fn exif_orientation(tiff: &[u8]) -> Orientation {
    exif_value(tiff).unwrap_or(Orientation::Damaged)
}

fn exif_value(tiff: &[u8]) -> Option<Orientation> {
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(o..o.checked_add(2)?)?.try_into().ok()?;
        Some(if big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let b: [u8; 4] = tiff.get(o..o.checked_add(4)?)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let entries = u16_at(ifd)?;
    for i in 0..usize::from(entries) {
        let entry = ifd.checked_add(2)?.checked_add(i.checked_mul(12)?)?;
        if u16_at(entry)? == 0x0112 {
            let (kind, count) = (u16_at(entry + 2)?, u32_at(entry + 4)?);
            if kind != 3 || count != 1 {
                return None;
            }
            return Some(Orientation::Value(u16_at(entry + 8)?));
        }
    }
    Some(Orientation::Absent)
}

/// A big-endian u16 at `at`.
fn be16(data: &[u8], at: usize) -> Option<u16> {
    let b: [u8; 2] = data.get(at..at.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_be_bytes(b))
}

/// Decodes the JPEG that [`read_header`] read into `header` (step 2 above): width × height × 3
/// bytes, row by row, RGB. The caller has charged [`Header::working_bytes`] and
/// [`Header::output_bytes`].
///
/// # Errors
/// [`Fault::Work`] past a cap or with no memory for the pixels; [`Fault::Jpeg`] when the decoder
/// fails, stops, or reads another size than the header.
///
/// **What strict mode catches, measured** (zune-jpeg 0.5.15): a file cut short, with no end
/// marker, is `jpeg` twice over, by [`read_header`] and by the decoder (at the end of its input it
/// stops with an error in strict mode; non-strict fills the rest with grey). Scan data cut short
/// and FOLLOWED by a marker (an end marker put after the cut, another scan) is not caught: at a
/// marker the crate reads zero bits for what is missing, strict or not, and the picture decodes,
/// as any damaged entropy data does. Giving it the bytes without the end marker caught most such
/// cuts of a baseline file but broke every progressive one (it needs the end marker) and risks a
/// valid baseline file whose last MCU row is shorter than the crate's read-ahead; so it is given
/// the bytes as they are *(Claude's call)*.
pub fn decode(jpeg: &[u8], header: &Header) -> Result<Vec<u8>, Miss> {
    header.within_caps()?;
    let size = usize::try_from(header.output_bytes()).map_err(|_| OUTPUT)?;
    quietly(|| decode_checked(jpeg, header, size)).unwrap_or(Err(DECODER_PANIC))
}

/// The options §9 names: §8's sides and scans, strict, RGB out.
fn options() -> DecoderOptions {
    let side = MAX_SIDE as usize;
    DecoderOptions::default()
        .set_max_width(side)
        .set_max_height(side)
        .jpeg_set_max_scans(MAX_SCANS as usize)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::RGB)
}

fn decode_checked(jpeg: &[u8], header: &Header, size: usize) -> Result<Vec<u8>, Miss> {
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options());
    decoder.decode_headers().map_err(|_| HEADERS)?;
    let (info, colour) = decoder
        .info()
        .zip(decoder.input_colorspace())
        .ok_or(HEADERS)?;
    // The crate makes a 3-component CMYK (an Adobe transform 0) RGB when it decodes
    // (`setup_component_params`); either is copied with no YCbCr to RGB.
    let (colour_components, rgb) = match colour {
        ColorSpace::RGB => (3, true),
        ColorSpace::CMYK if info.components == 3 => (3, true),
        c => (c.num_components(), false),
    };
    let (w, h) = (header.width as usize, header.height as usize);
    if decoder.dimensions() != Some((w, h))
        || info.components != header.components
        || colour_components != usize::from(header.components)
        || decoder.output_buffer_size() != Some(size)
    {
        return Err(OTHER_SIZE);
    }
    // The frame's kind and its largest sampling factors: the crate gives no component's own
    // factors (its components are not public in 0.5.15), only the largest pair, as `sample_ratio`.
    if info.sof.is_progressive() != header.progressive
        || info.sample_ratio != sample_ratio(header.sampling)
    {
        return Err(OTHER_FRAME);
    }
    if rgb != header.rgb {
        return Err(OTHER_COLOUR);
    }
    let mut out = output_buffer(size)?;
    decoder.decode_into(&mut out).map_err(|_| DOES_NOT_DECODE)?;
    Ok(out)
}

/// The crate's name for the largest sampling factors (`headers.rs`, `parse_start_of_frame`).
fn sample_ratio((h, v): (u8, u8)) -> SampleRatios {
    match (h, v) {
        (1, 1) => SampleRatios::None,
        (1, 2) => SampleRatios::V,
        (2, 1) => SampleRatios::H,
        (2, 2) => SampleRatios::HV,
        (h, v) => SampleRatios::Generic(usize::from(h), usize::from(v)),
    }
}

/// `size` zero bytes, reserved first: no memory is [`MEMORY`], never an abort.
fn output_buffer(size: usize) -> Result<Vec<u8>, Miss> {
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| MEMORY)?;
    out.resize(size, 0);
    Ok(out)
}

//! The PNG writer of `render` (spec 0001 §4.2): signature, `IHDR` (8 bits, colour type 2 = RGB, no
//! interlace), `sRGB` (rendering intent 0: the PDF tags its RGB as sRGB), `IDAT` chunks of at most 1 MiB
//! and `IEND`. No text, time or other chunk: nothing of the page, the file or the machine.
//!
//! Rows come in one at a time and are filtered by the PDF writer's choice of filter
//! ([`crate::png_filter`]) and deflated at once, so no whole picture is held. The output is reserved
//! once, at the bound of what the deflate stream can come to.

use crate::png_filter::Filter;
use flate2::{Compress, Compression, FlushCompress, Status};

/// The most pixels of a side (spec 0001 §8: the render output cap).
pub const MAX_SIDE: u32 = 20_000;
/// The most pixels of a picture (spec 0001 §8).
pub const MAX_PIXELS: u64 = 120_000_000;
/// The deflate level: the PNG lives only for check C4 (spec 0001 §3b: level 6 takes 31.9 s on 120 Mpx).
pub const LEVEL: u32 = 1;
/// The most bytes of one `IDAT` chunk's data.
const CHUNK_MAX: usize = 1 << 20;
/// Bytes the deflate stream is cut into by the compressor's output buffer.
const SCRATCH: usize = 1 << 16;
/// The eight bytes every PNG starts with.
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Signature, `IHDR` (12 + 13), `sRGB` (12 + 1) and `IEND` (12).
const FIXED: u64 = 8 + 25 + 13 + 12;

/// Why a PNG could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngError {
    /// A side of 0 or over 20,000 pixels, or over 120 Mpx.
    Size,
    /// The output could not be reserved.
    Memory,
    /// A fault of the caller or of the compressor: a row of the wrong length, a row too many or too
    /// few.
    Bug(&'static str),
}

/// The compressor and the output: what `row` and `finish` write to, apart from the filter so that both
/// can be borrowed at once.
struct Sink {
    z: Compress,
    out: Vec<u8>,
    scratch: Vec<u8>,
    /// Where the open `IDAT` chunk starts in `out`, and the data bytes it holds.
    chunk_start: usize,
    chunk_len: usize,
}

/// A PNG being written, row by row.
pub struct PngWriter {
    height: u32,
    rows: u32,
    row_bytes: usize,
    filter: Filter,
    sink: Sink,
}

/// The most bytes of a PNG of `width` x `height` that is wanted of the buffer: the stored size of the
/// filtered rows, the stored blocks' five bytes each 65,535, zlib's six, twelve a chunk, the fixed
/// parts, and 1/128 of the rows besides: miniz at level 1 makes noise 0.084% longer than stored
/// (measured), which the stored size alone does not hold. A stream that passed it would only grow the
/// vector. `None` on overflow.
pub fn bound(width: u32, height: u32) -> Option<u64> {
    let raw = u64::from(height).checked_mul(1 + 3 * u64::from(width))?;
    let z = raw
        .checked_add(raw / 128)?
        .checked_add(5 * raw.div_ceil(65_535).max(1))?
        .checked_add(6)?;
    let chunks = z.div_ceil(CHUNK_MAX as u64).max(1);
    z.checked_add(12 * chunks)?.checked_add(FIXED)
}

impl PngWriter {
    /// A writer of a picture of `width` x `height` pixels, at [`LEVEL`].
    pub fn new(width: u32, height: u32) -> Result<PngWriter, PngError> {
        PngWriter::with_level(width, height, LEVEL)
    }

    /// As [`PngWriter::new`] at the deflate level given (0 to 9), for the measure of the level.
    pub fn with_level(width: u32, height: u32, level: u32) -> Result<PngWriter, PngError> {
        if width == 0
            || height == 0
            || width > MAX_SIDE
            || height > MAX_SIDE
            || u64::from(width) * u64::from(height) > MAX_PIXELS
        {
            return Err(PngError::Size);
        }
        let reserve = bound(width, height)
            .and_then(|b| usize::try_from(b).ok())
            .ok_or(PngError::Size)?;
        let mut out = Vec::new();
        out.try_reserve_exact(reserve)
            .map_err(|_| PngError::Memory)?;
        let mut scratch = Vec::new();
        scratch
            .try_reserve_exact(SCRATCH)
            .map_err(|_| PngError::Memory)?;
        scratch.resize(SCRATCH, 0);
        let row_bytes = usize::try_from(3 * u64::from(width)).map_err(|_| PngError::Size)?;
        out.extend_from_slice(&SIGNATURE);
        let mut ihdr = [0u8; 13];
        ihdr[..4].copy_from_slice(&width.to_be_bytes());
        ihdr[4..8].copy_from_slice(&height.to_be_bytes());
        // 8 bits, colour type 2 (RGB), compression 0, filter method 0, no interlace.
        ihdr[8..].copy_from_slice(&[8, 2, 0, 0, 0]);
        write_chunk(&mut out, *b"IHDR", &ihdr);
        write_chunk(&mut out, *b"sRGB", &[0]);
        let mut sink = Sink {
            z: Compress::new(Compression::new(level.min(9)), true),
            out,
            scratch,
            chunk_start: 0,
            chunk_len: 0,
        };
        sink.open_chunk();
        Ok(PngWriter {
            height,
            rows: 0,
            row_bytes,
            filter: Filter::new(row_bytes, 3),
            sink,
        })
    }

    /// The next row, from the top: `3 x width` bytes of R, G, B.
    pub fn row(&mut self, samples: &[u8]) -> Result<(), PngError> {
        if samples.len() != self.row_bytes {
            return Err(PngError::Bug("a row's length is not the picture's"));
        }
        if self.rows >= self.height {
            return Err(PngError::Bug("a row past the picture's height"));
        }
        self.rows += 1;
        let filtered = self.filter.row(samples);
        self.sink.feed(filtered, FlushCompress::None)
    }

    /// The finished PNG. The picture must have all its rows.
    pub fn finish(mut self) -> Result<Vec<u8>, PngError> {
        if self.rows != self.height {
            return Err(PngError::Bug("the picture has fewer rows than its height"));
        }
        self.sink.feed(&[], FlushCompress::Finish)?;
        self.sink.close_chunk();
        write_chunk(&mut self.sink.out, *b"IEND", &[]);
        Ok(self.sink.out)
    }
}

impl Sink {
    /// Deflates all of `input` with `flush`, putting what comes out into `IDAT` chunks. With `Finish`,
    /// until the stream ends.
    fn feed(&mut self, input: &[u8], flush: FlushCompress) -> Result<(), PngError> {
        let mut rest = input;
        loop {
            let (in_before, out_before) = (self.z.total_in(), self.z.total_out());
            let status = self
                .z
                .compress(rest, &mut self.scratch, flush)
                .map_err(|_| PngError::Bug("the compressor failed"))?;
            let used = usize::try_from(self.z.total_in() - in_before)
                .map_err(|_| PngError::Bug("the compressor's count"))?;
            let made = usize::try_from(self.z.total_out() - out_before)
                .map_err(|_| PngError::Bug("the compressor's count"))?;
            rest = rest.get(used..).unwrap_or_default();
            let mut at = 0;
            while at < made {
                if self.chunk_len >= CHUNK_MAX {
                    self.close_chunk();
                    self.open_chunk();
                }
                let take = (made - at).min(CHUNK_MAX - self.chunk_len);
                let part = self.scratch.get(at..at + take).unwrap_or_default();
                self.out.extend_from_slice(part);
                self.chunk_len += take;
                at += take;
            }
            if flush == FlushCompress::Finish {
                if status == Status::StreamEnd {
                    return Ok(());
                }
            } else if rest.is_empty() && made < self.scratch.len() {
                return Ok(());
            }
            if used == 0 && made == 0 {
                return Err(PngError::Bug("the compressor made no progress"));
            }
        }
    }

    fn open_chunk(&mut self) {
        self.chunk_start = self.out.len();
        self.out.extend_from_slice(&[0, 0, 0, 0]);
        self.out.extend_from_slice(b"IDAT");
        self.chunk_len = 0;
    }

    /// Patches the open chunk's length and appends its CRC.
    fn close_chunk(&mut self) {
        let length = u32::try_from(self.chunk_len).unwrap_or(u32::MAX);
        if let Some(to) = self
            .out
            .get_mut(self.chunk_start..self.chunk_start.saturating_add(4))
        {
            to.copy_from_slice(&length.to_be_bytes());
        }
        let crc = crc32(
            self.out
                .get(self.chunk_start.saturating_add(4)..)
                .unwrap_or_default(),
        );
        self.out.extend_from_slice(&crc.to_be_bytes());
    }
}

/// A whole chunk: length, type, data, CRC of type and data.
fn write_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let length = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&length.to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(out.get(start..).unwrap_or_default());
    out.extend_from_slice(&crc.to_be_bytes());
}

#[allow(clippy::indexing_slicing)] // a const loop under 256
/// The 256 entries of the CRC-32 of PNG §5.5 (polynomial 0xEDB88320, reflected).
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

/// The CRC-32 of `bytes` (PNG §5.5).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = u32::MAX;
    for &b in bytes {
        let index = usize::from((c as u8) ^ b);
        c = CRC_TABLE.get(index).copied().unwrap_or_default() ^ (c >> 8);
    }
    !c
}

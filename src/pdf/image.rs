//! Pictures as the PDF stores them (spec 0001 §3b): one zlib stream each, deflated here and not by
//! krilla, so that its bytes are in the [`Budget`] as they come out.
//!
//! - 8-bit RGB and grey: each row is a PNG filter's number and the filtered samples (PNG §9, the PDF's
//!   `/Predictor` 15). [`crate::png_filter`] chooses the filter.
//! - 1 bit: rows as they are, 1 = white, the bits after the last pixel 0, no predictor.
//!
//! The rows are pulled from the picture one by one and only the deflated stream is kept, in a buffer
//! made once at the size the stream cannot pass ([`longest`]): it never grows, and is handed over
//! without a copy. The same samples give the same bytes on every target.

use std::fmt;

use flate2::{Compress, Compression, FlushCompress, Status};

use super::budget::{Budget, OverCap};
use crate::limits;
use crate::png_filter::Filter;
use crate::raster::{Bitmap, Colour, PtcPage};
use crate::refusal::Refusal;

/// The deflate level (spec 0001 §3b has the measurement).
const LEVEL: u32 = 6;

/// Bytes asked of the deflater at a time, charged and then kept.
const CHUNK: usize = 64 << 10;

/// What a picture's samples are, and how its stream is to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// Three 8-bit samples a pixel, red, green, blue, with PNG predictors: `/Predictor` 15,
    /// `/Colors` 3, `/BitsPerComponent` 8, `/Columns` the width.
    Rgb8,
    /// One 8-bit sample a pixel, 0 black, with PNG predictors: as `Rgb8`, `/Colors` 1.
    Grey8,
    /// One bit a pixel, 1 = white, high bit first, no predictor; a row is `(width + 7) / 8` bytes and
    /// the bits after its last pixel are 0.
    Bilevel,
}

impl ImageFormat {
    /// Bytes of one row of samples.
    pub(crate) fn row_bytes(self, width: u32) -> usize {
        let width = width as usize;
        match self {
            ImageFormat::Rgb8 => width.saturating_mul(3),
            ImageFormat::Grey8 => width,
            ImageFormat::Bilevel => width.div_ceil(8),
        }
    }
}

/// A picture's deflated stream, ready for the PDF. `Debug` shows its size, never a byte.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageStream {
    width: u32,
    height: u32,
    format: ImageFormat,
    bytes: Vec<u8>,
}

impl ImageStream {
    /// Pixels across.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Pixels down.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// What the samples are.
    #[must_use]
    pub fn format(&self) -> ImageFormat {
        self.format
    }

    /// The zlib stream, whole (`/FlateDecode`).
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The zlib stream, handed over without a copy.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl fmt::Debug for ImageStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ImageStream({} x {}, {:?}, {} bytes)",
            self.width,
            self.height,
            self.format,
            self.bytes.len()
        )
    }
}

/// Why a picture has no stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// The decoder refused a row.
    Refused(Refusal),
    /// The stream would take the PDF's bytes past their cap.
    OverCap(OverCap),
    /// A bug of this program, which no input reaches (exit 1, spec 0001 §7).
    Bug(&'static str),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::Refused(refusal) => refusal.fmt(f),
            EncodeError::OverCap(over) => over.fmt(f),
            EncodeError::Bug(what) => write!(f, "bug: {what}"),
        }
    }
}

impl std::error::Error for EncodeError {}

impl From<Refusal> for EncodeError {
    fn from(refusal: Refusal) -> EncodeError {
        EncodeError::Refused(refusal)
    }
}

impl From<OverCap> for EncodeError {
    fn from(over: OverCap) -> EncodeError {
        EncodeError::OverCap(over)
    }
}

/// Encodes a bilevel page, its ink (1 in a [`Bitmap`]) 0 and its paper 1.
///
/// `on_row` is given each row of samples as the PDF has them, before the next is encoded; the report's
/// `pixels_sha256` is over them. The stream's bytes are charged to `budget`; the picture's own cost
/// ([`Object::Picture`](super::Object::Picture)) is the caller's to charge.
///
/// # Errors
///
/// [`EncodeError::OverCap`], at the first bytes out of the deflater that do not fit: no further row is
/// read. `budget` is then as it was, and the rows given to `on_row` are the caller's to discard.
pub fn encode_bitmap(
    bitmap: &Bitmap,
    budget: &mut Budget,
    mut on_row: impl FnMut(&[u8]),
) -> Result<ImageStream, EncodeError> {
    let mut encoder = Encoder::new(
        ImageFormat::Bilevel,
        bitmap.width(),
        bitmap.height(),
        budget,
    );
    let pad = (8 - bitmap.width() % 8) % 8;
    let mut samples = Vec::with_capacity(bitmap.stride());
    for row in bitmap.data().chunks_exact(bitmap.stride().max(1)) {
        samples.clear();
        samples.extend(row.iter().map(|ink| !ink));
        if let Some(last) = samples.last_mut() {
            *last &= 0xFF << pad;
        }
        on_row(&samples);
        encoder.row(&samples)?;
    }
    encoder.finish(budget)
}

/// Encodes a 34720 page that no row has been taken from yet, its rows pulled as they are encoded: the
/// page is never whole in memory. `on_row` and `budget` are as in [`encode_bitmap`].
///
/// # Errors
///
/// [`EncodeError::Refused`] with what [`PtcPage::next_rows`] refused, and [`EncodeError::OverCap`] as in
/// [`encode_bitmap`]; either way `budget` is as it was. [`EncodeError::Bug`] when rows had been taken
/// before.
pub fn encode_ptc(
    mut picture: PtcPage<'_>,
    budget: &mut Budget,
    mut on_row: impl FnMut(&[u8]),
) -> Result<ImageStream, EncodeError> {
    let format = match picture.colour() {
        Colour::Rgb => ImageFormat::Rgb8,
        Colour::Grey => ImageFormat::Grey8,
    };
    let stride = picture.stride().max(1);
    let mut encoder = Encoder::new(format, picture.width(), picture.height(), budget);
    while let Some(rows) = picture.next_rows()? {
        for samples in rows.chunks_exact(stride) {
            on_row(samples);
            encoder.row(samples)?;
        }
    }
    encoder.finish(budget)
}

/// The part of a picture that is encoded: columns `x .. x + width`, rows `top .. top + height`
/// counted from the picture's top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub x: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Encodes a `width` x `height` picture in `format` whose row `i` (0 the top) `row` writes into the
/// buffer it is given (cleared by it). `budget` is as in [`encode_bitmap`].
///
/// # Errors
///
/// What `row` returns, and [`EncodeError::OverCap`] as in [`encode_bitmap`]; `budget` is then as it
/// was.
pub(crate) fn encode_rows(
    format: ImageFormat,
    width: u32,
    height: u32,
    budget: &mut Budget,
    mut row: impl FnMut(u32, &mut Vec<u8>) -> Result<(), EncodeError>,
) -> Result<ImageStream, EncodeError> {
    let mut encoder = Encoder::new(format, width, height, budget);
    let mut samples = Vec::with_capacity(format.row_bytes(width));
    for i in 0..height {
        row(i, &mut samples)?;
        encoder.row(&samples)?;
    }
    encoder.finish(budget)
}

/// Encodes `part` of an RGB 34720 picture that no row has been taken from yet (record 123 of a
/// vector page): its rows pulled until the part's last, the rest never decoded.
///
/// # Errors
///
/// As [`encode_ptc`]; [`EncodeError::Bug`] for a grey picture or a part not inside it.
pub(crate) fn encode_ptc_part(
    mut picture: PtcPage<'_>,
    part: Part,
    budget: &mut Budget,
) -> Result<ImageStream, EncodeError> {
    const OUTSIDE: EncodeError = EncodeError::Bug("a part outside its picture");
    if picture.colour() != Colour::Rgb {
        return Err(EncodeError::Bug("a grey picture of a vector page"));
    }
    let inside = |at: u32, n: u32, side: u32| u64::from(at) + u64::from(n) <= u64::from(side);
    if !inside(part.x, part.width, picture.width())
        || !inside(part.top, part.height, picture.height())
    {
        return Err(OUTSIDE);
    }
    let stride = picture.stride().max(1);
    // Within the picture's row: x and width are inside it.
    let columns = part.x as usize * 3..(part.x as usize + part.width as usize) * 3;
    let end = part.top + part.height;
    let mut encoder = Encoder::new(ImageFormat::Rgb8, part.width, part.height, budget);
    let mut at = 0u32;
    while at < end {
        let Some(rows) = picture.next_rows()? else {
            return Err(OUTSIDE);
        };
        for samples in rows.chunks_exact(stride) {
            if (part.top..end).contains(&at) {
                encoder.row(samples.get(columns.clone()).ok_or(OUTSIDE)?)?;
            }
            at += 1;
        }
    }
    encoder.finish(budget)
}

/// The length no stream of `raw` bytes passes: what does not compress is stored, 5 bytes more each 31
/// KiB, and 1/512 is ten times that. miniz_oxide ends a block there when its estimate says it did not
/// shrink. By that estimate a block can run on, to its 64 KiB code buffer, and is then not stored; but a
/// longer block is one whose matches saved over 1%, more than its header costs, so it is never longer
/// than its input by more than a few bytes.
fn longest(raw: u64) -> u64 {
    raw.saturating_add(raw / 512).saturating_add(1024)
}

/// One picture on its way to its stream.
struct Encoder {
    width: u32,
    height: u32,
    format: ImageFormat,
    rows: u32,
    filter: Option<Filter>,
    sink: Sink,
}

impl Encoder {
    fn new(format: ImageFormat, width: u32, height: u32, budget: &Budget) -> Encoder {
        let row = format.row_bytes(width);
        let filter = match format {
            ImageFormat::Rgb8 => Some(Filter::new(row, 3)),
            ImageFormat::Grey8 => Some(Filter::new(row, 1)),
            ImageFormat::Bilevel => None,
        };
        let raw = (row as u64 + u64::from(filter.is_some())).saturating_mul(u64::from(height));
        Encoder {
            width,
            height,
            format,
            rows: 0,
            filter,
            sink: Sink::new(raw, budget),
        }
    }

    /// Encodes the next row of samples.
    fn row(&mut self, samples: &[u8]) -> Result<(), EncodeError> {
        if samples.len() != self.format.row_bytes(self.width) {
            return Err(EncodeError::Bug("a row's length is not the picture's"));
        }
        self.rows = self.rows.saturating_add(1);
        let row = match &mut self.filter {
            Some(filter) => filter.row(samples),
            None => samples,
        };
        self.sink.put(row, FlushCompress::None)
    }

    /// Ends the stream and charges it to `budget`.
    fn finish(mut self, budget: &mut Budget) -> Result<ImageStream, EncodeError> {
        if self.rows != self.height {
            return Err(EncodeError::Bug("the rows are not the picture's height"));
        }
        self.sink.put(&[], FlushCompress::Finish)?;
        let Sink {
            mut bytes, sums, ..
        } = self.sink;
        bytes.shrink_to_fit();
        *budget = sums;
        Ok(ImageStream {
            width: self.width,
            height: self.height,
            format: self.format,
            bytes,
        })
    }
}

/// The deflater and what has come out of it. It charges its own copy of the budget, which becomes the
/// caller's in [`Encoder::finish`]: a picture that fails has charged nothing.
struct Sink {
    deflate: Compress,
    chunk: Vec<u8>,
    bytes: Vec<u8>,
    sums: Budget,
}

impl Sink {
    /// For `raw` bytes, its buffer made at once: not touched before it is written.
    fn new(raw: u64, budget: &Budget) -> Sink {
        let room = limits::MAX_PDF_BYTES.saturating_sub(budget.pdf_bytes());
        // The caps hold a picture's size and the room far under a 64-bit `usize`.
        let capacity = usize::try_from(longest(raw).min(room)).unwrap_or(0);
        Sink {
            deflate: Compress::new(Compression::new(LEVEL), true),
            chunk: vec![0; CHUNK],
            bytes: Vec::with_capacity(capacity),
            sums: budget.clone(),
        }
    }

    /// Deflates `input`, to the stream's end with `Finish`; each chunk that comes out is charged and
    /// then kept.
    fn put(&mut self, mut input: &[u8], flush: FlushCompress) -> Result<(), EncodeError> {
        const FAULT: EncodeError = EncodeError::Bug("the deflater failed");
        let ends = matches!(flush, FlushCompress::Finish);
        loop {
            let (read, written) = (self.deflate.total_in(), self.deflate.total_out());
            let status = self
                .deflate
                .compress(input, &mut self.chunk, flush)
                .map_err(|_| FAULT)?;
            // Both are at most the length of the slice they are counted in.
            let read = (self.deflate.total_in() - read) as usize;
            let written = self.deflate.total_out() - written;
            self.sums.charge_bytes(written)?;
            let out = self.chunk.get(..written as usize).ok_or(FAULT)?;
            self.bytes.extend_from_slice(out);
            input = input.get(read..).ok_or(FAULT)?;
            if matches!(status, Status::StreamEnd) || (!ends && input.is_empty()) {
                return Ok(());
            }
            if read == 0 && written == 0 {
                return Err(FAULT);
            }
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

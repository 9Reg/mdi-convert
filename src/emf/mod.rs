//! The vector pages (code 34719, MDI-FORMAT §2 and §3): the strip, checked and inflated, and the
//! EMF in it as a checked, typed list of records. Nothing here draws.
//!
//! A [`Reader`] holds what a file's vector pages share: the totals of spec 0001 §8 (inflated bytes,
//! records, points). [`Reader::inflate`] checks the strip header and inflates the stream;
//! [`Reader::records`] checks the EMF header and walks the records one at a time.
//!
//! What spec 0001 §7 refuses (`strip-header`, `zlib`, `not-emf`, `too-large`) is a [`Refusal`];
//! the caller adds the page number. Any other fault of a record (a type outside the supported set,
//! a size its fields contradict, a value outside `[MS-EMF]`'s, a handle not live, a save, restore or
//! path bracket out of order, a cap of one record) makes it [`Record::Unsupported`]: skipped and
//! reported, never a refusal (MDI-FORMAT §3). Nothing here panics on any input.
//!
//! ```no_run
//! # fn f(page: &mdi_convert::container::Page<'_>) -> Result<(), mdi_convert::refusal::Refusal> {
//! use mdi_convert::emf::{Reader, Record};
//!
//! let mut reader = Reader::new();
//! let strip = reader.inflate(page)?;
//! let mut records = reader.records(strip.emf())?;
//! println!("{} x {}", records.header().device.cx, records.header().device.cy);
//! while let Some(record) = records.next_record()? {
//!     if let Record::Unsupported(u) = record {
//!         // Reported: u.kind, u.size, u.why.
//!     }
//! }
//! # Ok(())
//! # }
//! ```

mod record;
mod strip;
mod walk;

pub use record::{
    BitmapParts, Blt, ColorRef, Compressed, Dib, Embedded, ExtPen, Handle, Header, LogBrush,
    LogFont, LogPen, Point, Points16, PolyDraw16, PolyPolygon16, Record, Rect, Region, Size,
    SmallTextOut, StretchDiBits, TextOut, Unsupported, Why, XForm,
};
pub use strip::{Strip, StripHeader, Turn};
pub use walk::{Records, SUPPORTED};

use crate::container::Page;
use crate::limits;
use crate::refusal::{Code, Refusal};

/// The file's totals of spec 0001 §8, charged before the work is done.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Totals {
    /// Inflated EMF bytes of all pages.
    pub(crate) inflated: u64,
    /// Records of all pages.
    pub(crate) records: u64,
    /// Points of all pages.
    pub(crate) points: u64,
}

/// The reader of one file's vector pages. Nothing is allocated before a page is asked for.
#[derive(Debug, Default)]
pub struct Reader {
    totals: Totals,
}

impl Reader {
    /// A reader with nothing charged yet.
    #[must_use]
    pub fn new() -> Reader {
        Reader::default()
    }

    /// Checks the strip header of a 34719 page and inflates its stream (`page.kind` is
    /// [`PageKind::Vector`](crate::container::PageKind::Vector): the caller routes by kind). The
    /// inflated length is in the file's total before anything is inflated.
    ///
    /// # Errors
    ///
    /// `strip-header`, `zlib` or `too-large` (no page number: the caller adds it).
    pub fn inflate(&mut self, page: &Page<'_>) -> Result<Strip, Refusal> {
        self.inflate_strip(page.strip)
    }

    /// [`Reader::inflate`] of the strip's bytes alone.
    ///
    /// # Errors
    ///
    /// As [`Reader::inflate`].
    pub fn inflate_strip(&mut self, strip: &[u8]) -> Result<Strip, Refusal> {
        let header = strip::read_header(strip)?;
        let total = self
            .totals
            .inflated
            .saturating_add(u64::from(header.length));
        if total > limits::MAX_FILE_EMF_BYTES {
            return Err(Refusal::new(
                Code::TooLarge,
                format!(
                    "inflated EMF of the file {total} bytes, at most {}",
                    limits::MAX_FILE_EMF_BYTES
                ),
            ));
        }
        self.totals.inflated = total;
        strip::read(strip)
    }

    /// Checks the EMF header of an inflated page and returns the walk of its records.
    ///
    /// # Errors
    ///
    /// `not-emf` when the header is not one of MDI-FORMAT §2 (no page number: the caller adds it).
    pub fn records<'r, 'a>(&'r mut self, emf: &'a [u8]) -> Result<Records<'r, 'a>, Refusal> {
        Records::new(emf, &mut self.totals)
    }
}

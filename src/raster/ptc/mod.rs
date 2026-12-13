//! The decoder of code 34720, `PTC` (MDI-FORMAT §10).
//!
//! - [`layout`]: the header, the band table, the tiles and substreams.
//! - [`coder`]: one substream's two segments, as a list of values.
//! - [`band`]: those values placed in a band's planes, the transform's input.
//! - [`transform`]: the bands' values to pixels.
//!
//! [`PtcPage`] joins them: it asks the transform for rows, and the transform asks it for bands.

mod band;
mod coder;
mod layout;
mod transform;

use std::fmt;

use crate::container::Page;
use crate::limits;
use crate::refusal::{Code, Refusal};
use layout::Header;
use transform::{Pixels, Shape};

/// What a pixel of a picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    /// One 8-bit sample, 0 black.
    Grey,
    /// Three 8-bit samples: red, green, blue.
    Rgb,
}

impl Colour {
    /// Samples, and bytes, of a pixel: 1 or 3.
    #[must_use]
    pub fn samples(self) -> usize {
        match self {
            Colour::Grey => 1,
            Colour::Rgb => 3,
        }
    }
}

/// A 34720 page whose header has passed, from [`decode_ptc`](super::decode_ptc): its size, and its
/// rows from the top, each decoded when it is asked for.
///
/// `Debug` shows the size and the colour, never the pixels.
pub struct PtcPage<'a> {
    header: Header<'a>,
    pixels: Pixels,
}

impl PtcPage<'_> {
    /// Pixels across.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.header.width()
    }

    /// Pixels down.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.header.height()
    }

    /// Grey or RGB.
    #[must_use]
    pub fn colour(&self) -> Colour {
        if self.header.components() == 3 {
            Colour::Rgb
        } else {
            Colour::Grey
        }
    }

    /// Bytes of one row: the width times the samples of a pixel.
    #[must_use]
    pub fn stride(&self) -> usize {
        self.width() as usize * self.colour().samples()
    }

    /// The next rows of the image, from its top: one to sixteen whole rows of
    /// [`stride`](PtcPage::stride) bytes, with nothing between them. `None` after the last row, and
    /// after an error.
    ///
    /// The strip's bands are decoded from the last, the image's top, to the first, so a fault is met
    /// after the rows above it have been given.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] with the code of spec 0001 §7 (`ptc-layout` or `ptc-coder`; no page number: the
    /// caller adds it). **The page is refused: the rows already given are the caller's to discard.**
    /// No row comes after it.
    pub fn next_rows(&mut self) -> Result<Option<&[u8]>, Refusal> {
        let header = &self.header;
        self.pixels
            .next_rows(|b, bands| band::decode_band(header, b, bands))
    }
}

impl fmt::Debug for PtcPage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "PtcPage({} x {}, {:?})",
            self.width(),
            self.height(),
            self.colour()
        )
    }
}

/// Reads and checks a page's header, then allocates its window. See
/// [`decode_ptc`](super::decode_ptc).
///
/// What [`Shape`] and the transform's arithmetic need is held here: the size by §8's caps, the three
/// quantisers and W = 1 with three components by [`Header::read`]; the values' 2^22 and the DCs'
/// 2^26 by [`band::Band`]'s source.
pub(super) fn decode<'a>(page: &Page<'a>) -> Result<PtcPage<'a>, Refusal> {
    if let Some(what) = limits::picture_size_error(page.width, page.height) {
        return Err(Refusal::new(Code::TooLarge, format!("picture page {what}")));
    }
    let header = Header::read(page)?;
    let shape = Shape {
        width: header.width() as usize,
        height: header.height() as usize,
        colour: header.components() == 3,
        // One of three, all under 2^20.
        step: header.quantiser() as i32,
        bands: header.bands(),
        across: header.across(),
    };
    Ok(PtcPage {
        header,
        pixels: Pixels::new(shape),
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
pub(crate) mod tests;

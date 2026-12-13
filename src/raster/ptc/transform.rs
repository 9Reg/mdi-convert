//! Code 34720 from the coded values to the pixels: the transform, the upsampling and the colour
//! (MDI-FORMAT §10, "Pixels"), in integers, exact.
//!
//! The page is never whole in memory (spec 0001 §8, "Memory of a 34720 page"). Band 0 is the
//! image's bottom, and the image is written from its top, so the bands are asked for from the last
//! to the first. Three bands meet in a row of pixels: the one the source fills, the one above it,
//! whose coded values wait for level 2, and the one above that, of which a row of blocks is left at
//! each level (`plane`).
//!
//! Memory at §8's caps, 20 000 pixels across and three components. For the luma, w = 20 000 samples
//! across: two bands of coded values, 2 x 64 w bytes; level 1, 13 rows of `i64`, 104 w; level 2, 17
//! rows of w / 4, 34 w; 16 rows of values, 64 w: 330 w = 6 600 000. The two chromas together are as
//! much. The upsampled rows are 240 016 and the pixels, 16 rows of 3 bytes each, 960 000. In all
//! **14 400 016 bytes**, under the 64 MiB of §8's window. A page's height changes nothing. (A test
//! holds it: `tests/page.rs`. A band's decoding takes under 64 KiB more while it runs, its list of
//! substreams and one substream's values.)

mod colour;
mod pass;
mod plane;

use super::band::Band;
use crate::refusal::Refusal;
use colour::Upsampler;
use plane::{BAND_ROWS, Plane};

/// What the header of a 34720 strip says of its picture, checked by its reader.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shape {
    /// Pixels across, 1 to 20 000; with three components at least 2.
    pub(super) width: usize,
    /// Pixels down, 1 to 20 000.
    pub(super) height: usize,
    /// Three components (RGB) rather than one (grey).
    pub(super) colour: bool,
    /// The quantiser step, the header's u32 at 48: one of three, all under 2^20.
    pub(super) step: i32,
    /// Bands, 16 rows each: at least the height.
    pub(super) bands: usize,
    /// Macroblocks across the luma's plane, an even number: 16 pixels each, at least the width. A
    /// chroma plane has half.
    pub(super) across: usize,
}

impl Shape {
    /// Macroblocks across each component's plane.
    fn macroblocks(&self) -> Vec<usize> {
        if self.colour {
            vec![self.across, self.across / 2, self.across / 2]
        } else {
            vec![self.across]
        }
    }
}

/// The pixels of a page, from its top, made as its bands are read.
pub(super) struct Pixels {
    /// Bands not asked for yet.
    bands_left: usize,
    /// The last band's lower rows, which need no band more, are not made yet.
    unfinished: bool,
    /// Rows at the top of the plane that are above the image, not passed over yet.
    spare_rows: usize,
    width: usize,
    /// One band of each component, for the source to fill.
    bands: Vec<Band>,
    planes: Vec<Plane>,
    co: Upsampler,
    cg: Upsampler,
    pixels: Vec<u8>,
}

impl Pixels {
    /// The pixels of a picture. This allocates the window, so the header and the strip's length are
    /// checked before (spec 0001 §8, "Pixels before memory").
    pub(super) fn new(shape: Shape) -> Pixels {
        let across = shape.macroblocks();
        let bands_left = shape.bands;
        let planes: Vec<Plane> = across.iter().map(|m| Plane::new(*m, shape.step)).collect();
        // A grey page has no chroma to draw.
        let chroma_width = if shape.colour { shape.width } else { 0 };
        Pixels {
            bands_left,
            unfinished: true,
            spare_rows: bands_left * BAND_ROWS - shape.height,
            width: shape.width,
            bands: across.iter().map(|m| Band::new(*m)).collect(),
            pixels: Vec::with_capacity(shape.width * planes.len() * BAND_ROWS),
            planes,
            co: Upsampler::new(chroma_width),
            cg: Upsampler::new(chroma_width),
        }
    }

    /// The next rows of the image, one to sixteen of them, from its top: 8-bit RGB, or 8-bit grey
    /// with one component, whole rows one after another with nothing between. `None` after the
    /// last.
    ///
    /// `source` sets every coded value of a band's components: Y, Co and Cg, or Y alone. Over the
    /// calls for a page it is asked for each band once, from the last to the first.
    ///
    /// # Errors
    ///
    /// The source's. The rows given before it are the image's; none come after it.
    pub(super) fn next_rows(
        &mut self,
        mut source: impl FnMut(usize, &mut [Band]) -> Result<(), Refusal>,
    ) -> Result<Option<&[u8]>, Refusal> {
        self.pixels.clear();
        while self.pixels.is_empty() {
            if let Some(band) = self.bands_left.checked_sub(1) {
                if let Err(refusal) = source(band, &mut self.bands) {
                    self.bands_left = 0;
                    self.unfinished = false;
                    return Err(refusal);
                }
                for (plane, band) in self.planes.iter_mut().zip(&mut self.bands) {
                    plane.push(band);
                }
                self.bands_left = band;
            } else if self.unfinished {
                for plane in &mut self.planes {
                    plane.finish();
                }
                self.unfinished = false;
            } else {
                return Ok(None);
            }
            self.draw();
        }
        Ok(Some(&self.pixels))
    }

    /// Bytes allocated.
    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        let bands: usize = self.bands.iter().map(|b| 4 * b.values.capacity()).sum();
        let planes: usize = self.planes.iter().map(Plane::allocated).sum();
        bands + planes + self.co.allocated() + self.cg.allocated() + self.pixels.capacity()
    }

    /// Draws the rows the planes have completed, without those above the image.
    fn draw(&mut self) {
        let Some((luma, chroma)) = self.planes.split_first() else {
            return;
        };
        let rows = luma.rows().count();
        let spare = self.spare_rows.min(rows);
        self.spare_rows -= spare;
        let row_bytes = self.width * self.planes.len();
        self.pixels.resize((rows - spare) * row_bytes, 0);
        let to = self.pixels.chunks_exact_mut(row_bytes);
        let luma = luma.rows().skip(spare);
        if let [co, cg] = chroma {
            let chroma = co.rows().zip(cg.rows()).skip(spare);
            for ((to, y), (co, cg)) in to.zip(luma).zip(chroma) {
                colour::rgb_row(y, self.co.upsample(co), self.cg.upsample(cg), to);
            }
        } else {
            for (to, y) in to.zip(luma) {
                colour::grey_row(y, to);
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
pub(super) mod tests;

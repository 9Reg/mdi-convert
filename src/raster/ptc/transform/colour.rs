//! A 34720 page's component values to pixels, a row at a time (MDI-FORMAT §10, "Pixels", steps 5
//! and 6, and "One component").
//!
//! Values are in 1/256 pixel around 0 and at most 2^28 in magnitude
//! ([`limits::PTC_COMPONENT_LIMIT`]), so that a sum of four fits an
//! `i32`.

use crate::limits;

// Three times one value, and another, and 2: the largest sum here.
const _: () = assert!(limits::PTC_COMPONENT_LIMIT <= (i32::MAX - 2) / 4);

/// A chroma row of half the width to the pixels it is drawn on, through a row of its own.
#[derive(Debug)]
pub(super) struct Upsampler {
    /// The chroma row cut to the image, each end's value once more beyond it.
    padded: Vec<i32>,
    row: Vec<i32>,
}

impl Upsampler {
    /// For an image of `width` pixels.
    pub(super) fn new(width: usize) -> Upsampler {
        Upsampler {
            padded: Vec::with_capacity(width / 2 + 2),
            row: vec![0; width],
        }
    }

    /// Bytes allocated.
    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        4 * (self.padded.capacity() + self.row.capacity())
    }

    /// The row's value at every pixel. `chroma` has at least half the image's width; what is over
    /// is cut. An image one pixel wide has no chroma column: 0.
    pub(super) fn upsample(&mut self, chroma: &[i32]) -> &[i32] {
        let columns = self.row.len() / 2;
        let cut = chroma.get(..columns).unwrap_or(chroma);
        self.padded.clear();
        self.padded.extend(cut.first());
        self.padded.extend(cut);
        self.padded.extend(cut.last());

        let before = self.padded.iter();
        let here = self.padded.iter().skip(1);
        let after = self.padded.iter().skip(2);
        let (pairs, odd) = self.row.as_chunks_mut::<2>();
        for ((([left, right], b), h), a) in pairs.iter_mut().zip(before).zip(here).zip(after) {
            let here = 3 * h + 2;
            *left = (here + b) >> 2;
            *right = (here + a) >> 2;
        }
        if let (Some(last), Some(value)) = (odd.first_mut(), self.padded.last()) {
            *last = *value;
        }
        &self.row
    }
}

/// Sets a row of 8-bit RGB, three bytes a pixel.
pub(super) fn rgb_row(y: &[i32], co: &[i32], cg: &[i32], to: &mut [u8]) {
    let (pixels, _) = to.as_chunks_mut::<3>();
    for (((pixel, y), co), cg) in pixels.iter_mut().zip(y).zip(co).zip(cg) {
        let red_and_blue = y - cg;
        *pixel = [
            level(red_and_blue + co),
            level(y + cg),
            level(red_and_blue - co),
        ];
    }
}

/// Sets a row of 8-bit grey, a byte a pixel.
pub(super) fn grey_row(y: &[i32], to: &mut [u8]) {
    for (pixel, y) in to.iter_mut().zip(y) {
        *pixel = level(*y);
    }
}

/// The 8-bit level of a value in 1/256 pixel around 0.
fn level(value: i32) -> u8 {
    // In range by the clamp.
    ((value >> 8) + 128).clamp(0, 255) as u8
}

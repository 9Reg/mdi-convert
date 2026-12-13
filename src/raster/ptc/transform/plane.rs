//! One component of a 34720 page: its coefficients to its values in 1/256 pixel (MDI-FORMAT §10,
//! "Pixels", steps 1 to 4), through a window, from the plane's last band to its first.
//!
//! The pass along the columns makes the last two rows of a row of blocks, and the first two of the
//! one above, as soon as it has both. Level 2's rows are the (0, 0) coefficients of level 1's rows
//! of blocks, so a band's coefficients complete two rows of blocks of the band above and two of its
//! own. So the plane holds one band of coefficients that waits for level 2 beside the one the caller
//! fills, and one row of blocks at each level.

use std::slice::ChunksExact;

use super::Band;
use super::pass::{Columns, Rows, along_row};
use crate::limits;

/// Rows of a band, and of the values a band completes at most.
pub(super) const BAND_ROWS: usize = 16;
/// Samples across a macroblock.
const MACROBLOCK: usize = 16;
/// Samples down, and across, a block.
const BLOCK: usize = 4;

/// The windowed transform of one component.
#[derive(Debug)]
pub(super) struct Plane {
    /// Samples across, a multiple of [`MACROBLOCK`].
    width: usize,
    level2: Level2,
    level1: Level1,
    /// The band above the one that comes next: the HP values of its two low rows of blocks wait for
    /// level 2. Zeros before the first band.
    waiting: Band,
    /// Values in 1/256 pixel, whole rows, highest plane row first.
    values: Vec<i32>,
}

impl Plane {
    /// A plane of `macroblocks` across. `step` is the header's quantiser step.
    pub(super) fn new(macroblocks: usize, step: i32) -> Plane {
        let width = macroblocks * MACROBLOCK;
        Plane {
            width,
            level2: Level2::new(width / BLOCK, step),
            level1: Level1::new(width, step),
            waiting: Band::new(macroblocks),
            values: Vec::with_capacity(width * BAND_ROWS),
        }
    }

    /// Takes the next lower band, and leaves another in its place to be written over.
    /// [`rows`](Plane::rows) then gives the rows it completes: 6 for the first band, 16 for each
    /// later one.
    pub(super) fn push(&mut self, band: &mut Band) {
        self.values.clear();
        let mut low = self.level2.push(block_rows_of_low(band, self.width));
        // Level 2's rows are those of the rows of blocks in turn, highest first: the two of the
        // band above that waited (none at the first band), then this band's two high ones.
        if low.len() == BLOCK {
            let waited = block_rows(&self.waiting, self.width).take(2).rev();
            for (blocks, low) in waited.zip(low.by_ref()) {
                self.level1.push(low, blocks, &mut self.values);
            }
        }
        let own = block_rows(band, self.width).skip(2).rev();
        for (blocks, low) in own.zip(low) {
            self.level1.push(low, blocks, &mut self.values);
        }
        std::mem::swap(&mut self.waiting, band);
    }

    /// After band 0: [`rows`](Plane::rows) then gives the last 10 rows.
    pub(super) fn finish(&mut self) {
        self.values.clear();
        let waited = block_rows(&self.waiting, self.width).take(2).rev();
        for (blocks, low) in waited.zip(self.level2.finish()) {
            self.level1.push(low, blocks, &mut self.values);
        }
        self.level1.finish(&mut self.values);
    }

    /// Bytes allocated.
    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        let (two, one) = (&self.level2, &self.level1);
        let blocks = two.blocks.allocated() + one.blocks.allocated();
        let columns = two.columns.allocated() + one.columns.allocated();
        let rows = two.coefficients.capacity() + two.rounded.capacity() + one.samples.capacity();
        blocks + columns + 8 * rows + 4 * (self.waiting.values.capacity() + self.values.capacity())
    }

    /// The rows the last call completed, highest plane row first.
    pub(super) fn rows(&self) -> impl Iterator<Item = &[i32]> {
        self.values.chunks_exact(self.width)
    }
}

/// A band's rows of blocks, lowest first.
fn block_rows(band: &Band, width: usize) -> ChunksExact<'_, i32> {
    band.values.chunks_exact(width * BLOCK)
}

/// The rows of a band that hold its DC and LP values, every fourth column of them, lowest first.
fn block_rows_of_low(band: &Band, width: usize) -> impl Iterator<Item = &[i32]> {
    band.values.chunks_exact(width).step_by(BLOCK)
}

/// Level 2: the DC and LP values of a plane to the (0, 0) coefficients of level 1.
#[derive(Debug)]
struct Level2 {
    /// The step of the DC and LP values.
    step: i32,
    coefficients: Vec<i64>,
    /// A row of blocks, after the pass along the rows.
    blocks: Rows,
    columns: Columns,
    /// Rows of rounded samples, highest first.
    rounded: Vec<i64>,
}

impl Level2 {
    /// For `width` level-2 coefficients across.
    fn new(width: usize, header_step: i32) -> Level2 {
        Level2 {
            // At most 16/100 of an i32.
            step: ((i64::from(header_step) * 16 + 50) / 100) as i32,
            coefficients: vec![0; width],
            blocks: Rows::new(width),
            columns: Columns::new(width),
            rounded: Vec::with_capacity(width * BLOCK),
        }
    }

    /// Takes the next lower band's rows that hold DC and LP values; gives the rows they complete,
    /// highest first: two at the first band, four at each later one.
    fn push<'a>(&mut self, rows: impl Iterator<Item = &'a [i32]>) -> ChunksExact<'_, i64> {
        for (row, to) in rows.zip(self.blocks.rows_mut()) {
            for (c, v) in self.coefficients.iter_mut().zip(row.iter().step_by(BLOCK)) {
                *c = dequantised(*v, self.step);
            }
            along_row(&self.coefficients, to);
        }
        round(self.columns.push(&mut self.blocks), &mut self.rounded);
        self.rows()
    }

    /// The plane's last two rows to come, highest first.
    fn finish(&mut self) -> ChunksExact<'_, i64> {
        round(self.columns.finish(), &mut self.rounded);
        self.rows()
    }

    fn rows(&self) -> ChunksExact<'_, i64> {
        self.rounded.chunks_exact(self.coefficients.len())
    }
}

/// Level 2's rows of samples, rounded.
fn round<'a>(rows: impl Iterator<Item = &'a [i64]>, rounded: &mut Vec<i64>) {
    rounded.clear();
    for row in rows {
        rounded.extend(row.iter().map(|v| sixteenth(*v)));
    }
}

/// Level 1: the HP values of a plane, and level 2's samples, to the component's values.
#[derive(Debug)]
struct Level1 {
    /// The step of the HP values.
    step: i32,
    blocks: Rows,
    columns: Columns,
    /// A row of samples, before they are rounded.
    samples: Vec<i64>,
}

impl Level1 {
    fn new(width: usize, step: i32) -> Level1 {
        Level1 {
            step,
            blocks: Rows::new(width),
            columns: Columns::new(width),
            samples: vec![0; width],
        }
    }

    /// Takes the next lower row of blocks: its coded values of a band, and its row of level 2, which
    /// goes in the place of each block's (0, 0). Adds the rows it completes to `values`, highest
    /// first: two at the first row of blocks, four at each later one.
    fn push(&mut self, low: &[i64], blocks: &[i32], values: &mut Vec<i32>) {
        for (row, to) in blocks
            .chunks_exact(self.samples.len())
            .zip(self.blocks.rows_mut())
        {
            for (c, v) in to.iter_mut().zip(row) {
                *c = dequantised(*v, self.step);
            }
        }
        let [first, ..] = self.blocks.rows_mut();
        for (corner, v) in first.iter_mut().step_by(BLOCK).zip(low) {
            *corner = *v;
        }
        for row in self.columns.push(&mut self.blocks) {
            add_row(row, &mut self.samples, values);
        }
    }

    /// Adds the plane's last two rows to come.
    fn finish(&mut self, values: &mut Vec<i32>) {
        for row in self.columns.finish() {
            add_row(row, &mut self.samples, values);
        }
    }
}

/// The pass along a row of level 1; its samples as values in 1/256 pixel.
fn add_row(row: &[i64], samples: &mut [i64], values: &mut Vec<i32>) {
    along_row(row, samples);
    values.extend(samples.iter().map(|v| value(*v)));
}

/// A level-2 sample over 16, to nearest, ties up.
pub(super) fn sixteenth(sample: i64) -> i64 {
    (sample + 8) >> 4
}

/// The value in 1/256 pixel of a level-1 sample: over 2^11, to nearest, ties up, saturated.
pub(super) fn value(sample: i64) -> i32 {
    const LIMIT: i64 = limits::PTC_COMPONENT_LIMIT as i64;
    // In range by the clamp.
    ((sample + 1024) >> 11).clamp(-LIMIT, LIMIT) as i32
}

/// A coded value times its step: no overflow, whatever the two are.
fn dequantised(value: i32, step: i32) -> i64 {
    i64::from(value) * i64::from(step)
}

//! The pass of code 34720's transform along one axis (MDI-FORMAT §10, "One pass"). Every pass is
//! this one: both levels, both axes.
//!
//! A pass takes blocks of four coefficients and gives as many samples. The four samples around the
//! joint of two neighbouring blocks come from those two blocks ([`joint`]); the two outermost
//! samples at each end of the plane come from the end block alone ([`low_end`], [`high_end`]).
//!
//! Everything is an `i64`, which cannot overflow: under §8's caps all values stay under 2^60 (spec
//! 0001 §8, "34720 arithmetic is 64-bit"). 32 bits would not do: a page at the caps reaches 2^50.

use std::iter;

/// Four coefficients of a block, or four samples, along one axis.
pub(super) type Four = [i64; 4];

/// h(x): half, ties up.
fn half(x: i64) -> i64 {
    (x + 1) >> 1
}

/// The samples around the joint of two neighbouring blocks: the last two of the low one, then the
/// first two of the high one. `low` is the one of the lower plane column (or plane row).
pub(super) fn joint(low: Four, high: Four) -> Four {
    let [l0, l1, l2, l3] = low;
    let [r0, r1, r2, r3] = high;
    let u = r0 + r1 + half(r3);
    let v = l0 - l1 - half(l3);
    let t = r2 + r3 - half(r1);
    let s = l2 - l3 + half(l1);
    let sum = u + v;
    let x0 = 2 * sum + half(sum);
    let x1 = u - v;
    let x2 = t + s;
    let x3 = t - s;
    let a = x0 + 2 * x2;
    let b = x0 - 2 * x2;
    let c = 2 * x1 + x3;
    let d = x1 - 2 * x3;
    [a - c, b - d, b + d, a + c]
}

/// The plane's first two samples, from its first block.
pub(super) fn low_end(first: Four) -> [i64; 2] {
    let [c0, c1, c2, c3] = first;
    end(c0 + c1 + half(c3), c2 + c3 - half(c1))
}

/// The plane's last two samples, from its last block.
pub(super) fn high_end(last: Four) -> [i64; 2] {
    let [c0, c1, c2, c3] = last;
    end(c0 - c1 - half(c3), c2 - c3 + half(c1))
}

fn end(u: i64, t: i64) -> [i64; 2] {
    [5 * u + 4 * t, 5 * u - 4 * t]
}

/// One pass along a row. `samples` is as long as `coefficients`, a multiple of 4.
pub(super) fn along_row(coefficients: &[i64], samples: &mut [i64]) {
    let (blocks, _) = coefficients.as_chunks::<4>();
    let (Some(first), Some(last)) = (blocks.first(), blocks.last()) else {
        return;
    };
    let Some((start, rest)) = samples.split_first_chunk_mut::<2>() else {
        return;
    };
    *start = low_end(*first);
    // The joints' samples are the fours that begin two samples into a block.
    let (joints, rest) = rest.as_chunks_mut::<4>();
    for ((four, low), high) in joints.iter_mut().zip(blocks).zip(blocks.iter().skip(1)) {
        *four = joint(*low, *high);
    }
    if let Some(end) = rest.first_chunk_mut::<2>() {
        *end = high_end(*last);
    }
}

/// Four rows one above another, the lowest plane row first: a row of blocks along the columns, or
/// four rows of samples.
#[derive(Debug)]
pub(super) struct Rows([Vec<i64>; 4]);

impl Rows {
    /// Rows of `width` zeros.
    pub(super) fn new(width: usize) -> Rows {
        Rows(std::array::from_fn(|_| vec![0; width]))
    }

    /// Bytes allocated.
    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        self.0.iter().map(|row| 8 * row.capacity()).sum()
    }

    pub(super) fn rows_mut(&mut self) -> &mut [Vec<i64>; 4] {
        &mut self.0
    }

    /// The four values of each column, left to right.
    fn columns(&self) -> impl Iterator<Item = Four> {
        let [a, b, c, d] = &self.0;
        iter::zip(iter::zip(a, b), iter::zip(c, d)).map(|((a, b), (c, d))| [*a, *b, *c, *d])
    }

    /// Sets the first `N` rows, a column at a time, left to right.
    fn set_columns<const N: usize>(&mut self, columns: impl Iterator<Item = [i64; N]>) {
        let [a, b, c, d] = &mut self.0;
        let rows = iter::zip(iter::zip(a, b), iter::zip(c, d));
        for (((a, b), (c, d)), column) in rows.zip(columns) {
            for (to, v) in [a, b, c, d].into_iter().zip(column) {
                *to = v;
            }
        }
    }
}

/// One pass along the columns, the rows of blocks given from the highest to the lowest: the plane's
/// last row of blocks first.
#[derive(Debug)]
pub(super) struct Columns {
    /// The last row of blocks given, or nothing yet.
    above: Rows,
    started: bool,
    samples: Rows,
}

impl Columns {
    /// For blocks of `width` columns in all.
    pub(super) fn new(width: usize) -> Columns {
        Columns {
            above: Rows::new(width),
            started: false,
            samples: Rows::new(width),
        }
    }

    /// Bytes allocated.
    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        self.above.allocated() + self.samples.allocated()
    }

    /// Takes the next row of blocks (and leaves another in its place, to be written over) and gives
    /// the rows of samples it completes, **highest first**: the plane's last two at the first call,
    /// four at each later one.
    pub(super) fn push(&mut self, blocks: &mut Rows) -> impl Iterator<Item = &[i64]> {
        let count = if self.started {
            let pairs = iter::zip(blocks.columns(), self.above.columns());
            self.samples
                .set_columns(pairs.map(|(low, high)| joint(low, high)));
            4
        } else {
            self.samples.set_columns(blocks.columns().map(high_end));
            2
        };
        self.started = true;
        std::mem::swap(&mut self.above, blocks);
        self.highest_first(count)
    }

    /// The plane's first two rows, highest first, from the last row of blocks given.
    pub(super) fn finish(&mut self) -> impl Iterator<Item = &[i64]> {
        self.samples.set_columns(self.above.columns().map(low_end));
        self.highest_first(2)
    }

    /// The first `count` rows of samples, the last of them first.
    fn highest_first(&self, count: usize) -> impl Iterator<Item = &[i64]> {
        let Rows(rows) = &self.samples;
        rows.iter().take(count).rev().map(Vec::as_slice)
    }
}

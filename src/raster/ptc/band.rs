//! Code 34720: a band's coefficients in the planes' own layout, the transform's input (MDI-FORMAT
//! §10, "Layout of the coefficients").
//!
//! A band is 16 plane rows. [`Band`] holds one component's: `16 × 16 × macroblocks across` raw
//! coded values, not yet multiplied by their quantiser. Plane row 0 is the lowest row (the image's
//! bottom for band 0), column 0 the leftmost. Each macroblock is 16 × 16 values, four 4 × 4 blocks
//! across and down: the HP value at position (x, y) of the block (bx, by) is at column
//! `16 mb + 4 bx + x`, row `4 by + y`, and position (0, 0) of each block holds the level-2 value,
//! the macroblock's DC or LP coefficient at position (bx, by) of its own 4 × 4 (the DC is the
//! running sum). A chroma plane has half the macroblocks across; the values a stream does not code
//! (a chroma HP value with y over 1, and everything past `count`) are 0.
//!
//! [`decode_band`] decodes any band, in any order: no state passes between bands.

use super::coder;
use super::layout::{BAND_ROWS, Header, Substream};
use crate::refusal::Refusal;

/// The 4 × 4 positions (x, y) of the LP values j = 1 ..= 15, in coding order.
const LP: [(usize, usize); 15] = [
    (1, 0),
    (0, 1),
    (1, 1),
    (2, 0),
    (2, 1),
    (0, 2),
    (1, 2),
    (3, 0),
    (3, 1),
    (2, 2),
    (0, 3),
    (1, 3),
    (3, 2),
    (2, 3),
    (3, 3),
];

/// A macroblock's 4 × 4 blocks along the Hilbert curve: (column, row) of block r = 0 ..= 15.
const HILBERT: [(usize, usize); 16] = [
    (0, 0),
    (1, 0),
    (1, 1),
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 3),
    (1, 2),
    (2, 2),
    (2, 3),
    (3, 3),
    (3, 2),
    (3, 1),
    (2, 1),
    (2, 0),
    (3, 0),
];

/// The HP positions (y × 4 + x) of a 4 × 4 block, in the four groups they are coded in, luma.
const HP_LUMA: [&[usize]; 4] = [
    &[1, 4, 5],
    &[2, 6, 8, 9],
    &[3, 7, 10, 12, 13],
    &[11, 14, 15],
];
/// The same for chroma: only y ≤ 1 is coded.
const HP_CHROMA: [&[usize]; 4] = [&[1, 4, 5], &[2, 6], &[3, 7], &[]];

/// One component's coefficients of one band.
///
/// A value is at most 2^22 in magnitude ([`coder::decode`] caps its unary part and its `kr`), and a
/// DC, a sum of at most 16 of them (the macroblocks of a 256-wide tile), at most 2^26: the
/// transform's 64 bits hold with these (spec 0001 §8).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Band {
    /// 16 rows of `columns` values, row 0 first (the lowest plane row).
    pub values: Vec<i32>,
    /// 16 × macroblocks across.
    pub columns: usize,
}

impl Band {
    /// A band of zeros.
    pub(crate) fn new(macroblocks: usize) -> Band {
        let columns = macroblocks * 16;
        Band {
            values: vec![0; columns * BAND_ROWS as usize],
            columns,
        }
    }

    fn set(&mut self, row: usize, column: usize, v: i32) {
        if let Some(x) = self.values.get_mut(row * self.columns + column) {
            *x = v;
        }
    }
}

/// Decodes band `b` of the page into `bands`: one [`Band`] a component, luma first, of
/// [`Header::across`] macroblocks or, chroma, half as many. All their values are written over; after a
/// refusal they are unspecified.
///
/// # Errors
///
/// `ptc-layout` for a band, tile or substream that does not fit, `ptc-coder` for a coder fault
/// (see [`Header::substreams`] and [`coder::decode`]); the detail names the field and the value.
pub(crate) fn decode_band(
    header: &Header<'_>,
    b: usize,
    bands: &mut [Band],
) -> Result<(), Refusal> {
    for band in &mut *bands {
        band.values.fill(0);
    }
    let subs = header.substreams(b)?;
    let mut symbols = Vec::new();
    for sub in &subs {
        coder::decode(sub.bits, sub.count, sub.m, &mut symbols)?;
        if let Some(plane) = bands.get_mut(sub.component) {
            place(sub, &symbols, plane);
        }
    }
    Ok(())
}

/// Puts a substream's values, in coding order, where they stand in its plane.
fn place(sub: &Substream<'_>, symbols: &[i32], plane: &mut Band) {
    let m = sub.m;
    let at = |i: usize| symbols.get(i).copied().unwrap_or(0);
    let dc_only = sub.count <= m;
    // The DCs are differences from the macroblock to the left. At most 16 of at most 2^22.
    let mut dc = 0i32;
    for k in 0..m {
        dc += at(k);
        let column = 16 * (sub.first + k);
        if !dc_only || k < sub.count {
            plane.set(0, column, dc);
        }
        if !dc_only {
            for (j, &(x, y)) in LP.iter().enumerate() {
                plane.set(4 * y, column + 4 * x, at(m * (j + 1) + k));
            }
        }
    }
    let mut next = 16 * m;
    let groups = if sub.component == 0 {
        &HP_LUMA
    } else {
        &HP_CHROMA
    };
    'groups: for group in groups {
        for block in 0..16 * m {
            let (bx, by) = HILBERT.get(block % 16).copied().unwrap_or_default();
            let column = 16 * (sub.first + block / 16) + 4 * bx;
            for &position in *group {
                if next >= sub.count {
                    break 'groups;
                }
                plane.set(4 * by + position / 4, column + position % 4, at(next));
                next += 1;
            }
        }
    }
}

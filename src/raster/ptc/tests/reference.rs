//! Where each coded value stands, from the spec's words, written by symbol index (the decoder goes
//! by position): the tests' expected planes. Plus the random streams. All values invented.
#![allow(dead_code)]

use super::enc::{Geometry, Sub, strip, substream, tile};
use crate::enc::Rng;
use crate::raster::ptc::band::Band;

/// LP positions (x, y), j = 1 ..= 15 (spec: "(1,0) (0,1) (1,1) (2,0) ...").
pub const LP: [(usize, usize); 15] = [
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

/// The Hilbert order of a macroblock's 4 × 4 blocks, (column, row).
pub const HILBERT: [(usize, usize); 16] = [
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

/// The HP positions of one group of the four: LP order cut into 3, 4, 5, 3; chroma keeps y <= 1.
pub fn group(a: usize, chroma: bool) -> Vec<(usize, usize)> {
    let (from, len) = [(0, 3), (3, 4), (7, 5), (12, 3)][a];
    LP[from..from + len]
        .iter()
        .copied()
        .filter(|&(_, y)| !chroma || y <= 1)
        .collect()
}

/// The most values a substream of `m` macroblocks holds.
pub fn full(chroma: bool, m: usize) -> usize {
    m * if chroma { 128 } else { 256 }
}

/// Puts `symbols` (the coded values of a substream of `m` macroblocks, standing from macroblock
/// column `first`) in `plane`.
pub fn place(symbols: &[i32], m: usize, first: usize, chroma: bool, plane: &mut Band) {
    let columns = plane.columns;
    let mut set = |row: usize, col: usize, v: i32| plane.values[row * columns + col] = v;
    let count = symbols.len();
    let dc_only = count <= m;
    let mut dc = 0;
    for (k, &v) in symbols
        .iter()
        .enumerate()
        .take(if dc_only { count } else { m })
    {
        dc += v;
        set(0, 16 * (first + k), dc);
    }
    for (h, &v) in symbols.iter().enumerate().skip(m) {
        if h < 16 * m {
            let (j, k) = (h / m, h % m);
            let (x, y) = LP[j - 1];
            set(4 * y, 16 * (first + k) + 4 * x, v);
            continue;
        }
        let mut u = h - 16 * m;
        for a in 0..4 {
            let g = group(a, chroma);
            let span = 16 * m * g.len();
            if u >= span {
                u -= span;
                continue;
            }
            let (block, z) = (u / g.len(), u % g.len());
            let (bx, by) = HILBERT[block % 16];
            let (x, y) = g[z];
            set(4 * by + y, 16 * (first + block / 16) + 4 * bx + x, v);
            break;
        }
    }
}

/// A random list of coded values of a substream of `m` macroblocks: `count` of every shape (0, a
/// DC-only stream, one segment, a second segment, the full count), a density and a size of values
/// a stream picks, the last value not 0 (in a DC-only stream the DC sum at the end is not 0).
pub fn random_symbols(rng: &mut Rng, m: usize, chroma: bool) -> Vec<i32> {
    let full = full(chroma, m);
    let count = match rng.below(9) {
        0 => 0,
        1 | 2 => 1 + rng.below(m as u64) as usize,
        3 => m,
        4 => 16 * m,
        5 => full,
        6 => 16 * m + 1 + rng.below((full - 16 * m) as u64) as usize,
        _ => 1 + rng.below(full as u64) as usize,
    };
    let (num, den) = [(1, 1), (1, 2), (1, 8), (1, 64), (9, 10)][rng.below(5) as usize];
    let scale = [1, 3, 40, 4000][rng.below(4) as usize];
    let mut s: Vec<i32> = (0..count)
        .map(|_| {
            if rng.chance(num, den) {
                let v = 1 + (rng.below(scale) as i32) / (1 + rng.below(3) as i32);
                if rng.chance(1, 2) { -v } else { v }
            } else {
                0
            }
        })
        .collect();
    if let Some(at) = count.checked_sub(1) {
        if count <= m {
            // The sum at the end is not 0.
            let sum: i64 = s.iter().map(|&v| i64::from(v)).sum();
            if sum == 0 {
                s[at] += 1;
            }
        } else if s[at] == 0 {
            s[at] = 1 + rng.below(scale) as i32;
        }
    }
    s
}

/// A strip of the substreams `symbols(m, chroma)` gives, band by band from 0, tile by tile, the
/// components in order; and the planes it must decode to, band by band.
pub fn strip_of(
    w: u32,
    h: u32,
    comps: u16,
    quantiser: u32,
    mut symbols: impl FnMut(usize, bool) -> Vec<i32>,
) -> (Vec<u8>, Vec<Vec<Band>>) {
    let g = Geometry::new(w as usize, h as usize);
    let (mut bands, mut want) = (vec![], vec![]);
    for _ in 0..g.bands {
        let mut planes = empty_bands(&g, comps as usize);
        let mut tiles = vec![];
        for (t, &m) in g.m.iter().enumerate() {
            let mut subs = vec![];
            for (c, plane) in planes.iter_mut().enumerate() {
                let (m, first) = if c == 0 {
                    (m, g.first(t))
                } else {
                    (m / 2, g.first(t) / 2)
                };
                let symbols = symbols(m, c > 0);
                place(&symbols, m, first, c > 0, plane);
                subs.push(Sub {
                    count: symbols.len() as u16,
                    bits: substream(&symbols, m).0,
                });
            }
            tiles.extend(tile(&subs));
        }
        bands.push(tiles);
        want.push(planes);
    }
    (strip(w, h, comps, quantiser, &bands), want)
}

/// All-zero bands for `comps` components of the geometry's width.
pub fn empty_bands(g: &Geometry, comps: usize) -> Vec<Band> {
    (0..comps)
        .map(|c| {
            let columns = 16 * if c == 0 { g.across() } else { g.across() / 2 };
            Band {
                values: vec![0; 16 * columns],
                columns,
            }
        })
        .collect()
}

//! Made-up 34720 pages of noise. For a crate with `common`, `enc` and `ptc_enc` at its root.
#![allow(dead_code)]

use crate::common::{Entry, PageSpec};
use crate::enc::Rng;
use crate::ptc_enc::{Geometry, Sub, strip, substream, tile};

/// How dense the noise is: coefficients that are not 0 (of 4), and the largest.
pub type Noise = (u64, u64);

/// One band of noise.
pub fn band(rng: &mut Rng, geometry: &Geometry, comps: u16, noise: Noise) -> Vec<u8> {
    let (dense, most) = noise;
    let mut sub = |m: usize| {
        let mut symbols: Vec<i32> = (0..16 * m)
            .map(|_| {
                if rng.chance(dense, 4) {
                    rng.below(2 * most + 1) as i32 - most as i32
                } else {
                    0
                }
            })
            .collect();
        symbols[16 * m - 1] = 9;
        Sub {
            count: symbols.len() as u16,
            bits: substream(&symbols, m).0,
        }
    };
    let mut band = vec![];
    for &m in &geometry.m {
        let subs: Vec<Sub> = (0..comps)
            .map(|c| sub(if c == 0 { m } else { m / 2 }))
            .collect();
        band.extend(tile(&subs));
    }
    band
}

/// A 34720 page of these bands, of three components or one.
pub fn of_bands(w: u32, h: u32, comps: u16, bands: &[Vec<u8>]) -> PageSpec {
    let mut spec = PageSpec::new(34720, w, h, 0);
    spec.strip = strip(w, h, comps, 0xd567, bands);
    if comps == 3 {
        return spec;
    }
    spec.set(Entry::shorts(258, &[8]))
        .set(Entry::short(277, 1))
        .set(Entry::short(262, 1))
}

/// A 34720 page of noise, of three components or one.
pub fn ptc_page(seed: u64, w: u32, h: u32, comps: u16) -> PageSpec {
    let mut rng = Rng::new(seed);
    let geometry = Geometry::new(w as usize, h as usize);
    let bands: Vec<Vec<u8>> = (0..geometry.bands)
        .map(|_| band(&mut rng, &geometry, comps, (1, 40)))
        .collect();
    of_bands(w, h, comps, &bands)
}

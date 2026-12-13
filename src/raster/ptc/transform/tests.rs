//! The windowed transform (MDI-FORMAT §10, "Pixels") against the whole plane at once, at the caps,
//! and on fixed vectors. No real data: every coefficient is invented.

mod colour;
mod pass;
pub(in crate::raster::ptc) mod reference;

use super::plane::{Plane, sixteenth, value};
use super::{Band, Pixels, Shape};
use crate::enc::{Rng, fnv};
use crate::limits;
use crate::refusal::{Code, Refusal};

/// The three steps a header may have (MDI-FORMAT §10).
const STEPS: [i32; 3] = [0xd567, 0x4cd36, 0x8ed91];
/// The largest a coded value may be, and a DC (a sum of at most 16 values).
const MAX_VALUE: i32 = 1 << 22;
const MAX_DC: i32 = 1 << 26;

/// A page's coded values.
pub(in crate::raster::ptc) struct Page {
    pub(in crate::raster::ptc) shape: Shape,
    /// Component by component, band 0 first: a [`Band`]'s values.
    pub(in crate::raster::ptc) bands: Vec<Vec<Vec<i32>>>,
}

/// Where a coded value is.
#[derive(Clone, Copy)]
struct At {
    component: usize,
    band: usize,
    column: usize,
    row: usize,
}

impl At {
    /// Whether it is a DC, position (0, 0) of a macroblock.
    fn is_dc(self) -> bool {
        self.column.is_multiple_of(16) && self.row.is_multiple_of(16)
    }

    /// The largest the value here may be.
    fn cap(self) -> i32 {
        if self.is_dc() { MAX_DC } else { MAX_VALUE }
    }
}

impl Page {
    fn from_fn(shape: Shape, mut value: impl FnMut(At) -> i32) -> Page {
        // Luma macroblocks: ⌈W / 16⌉ up to an even number. Bands: 2⌈H / 32⌉.
        let luma = shape.width.div_ceil(32) * 2;
        let across = if shape.colour {
            vec![luma, luma / 2, luma / 2]
        } else {
            vec![luma]
        };
        let bands = shape.height.div_ceil(32) * 2;
        let mut page = Vec::new();
        for (component, macroblocks) in across.into_iter().enumerate() {
            let width = 16 * macroblocks;
            let band = |band| {
                let at = |i| At {
                    component,
                    band,
                    column: i % width,
                    row: i / width,
                };
                (0..16 * width).map(|i| value(at(i))).collect()
            };
            page.push((0..bands).map(band).collect());
        }
        Page { shape, bands: page }
    }

    /// The window's pixels. The bands are asked for from the last, each once; each chunk is whole
    /// rows, one to sixteen.
    fn pixels(&self) -> Vec<u8> {
        let count = self.bands[0].len();
        let mut asked = Vec::new();
        let mut source = |band: usize, bands: &mut [Band]| {
            asked.push(band);
            assert_eq!(bands.len(), self.bands.len());
            for (to, from) in bands.iter_mut().zip(&self.bands) {
                to.values.copy_from_slice(&from[band]);
            }
            Ok(())
        };
        let mut pixels = Pixels::new(self.shape);
        let row = self.shape.width * self.bands.len();
        let mut out = Vec::new();
        while let Some(rows) = pixels.next_rows(&mut source).unwrap() {
            assert!(rows.len() % row == 0 && (1..=16).contains(&(rows.len() / row)));
            out.extend_from_slice(rows);
        }
        assert!(pixels.next_rows(&mut source).unwrap().is_none());
        assert_eq!(asked, (0..count).rev().collect::<Vec<_>>());
        assert_eq!(out.len(), row * self.shape.height);
        out
    }

    /// The window is the whole plane's, pixel for pixel.
    fn check(&self, what: &str) {
        assert!(
            self.pixels() == reference::pixels(self),
            "{what}: {:?}",
            self.shape
        );
    }
}

pub(in crate::raster::ptc) fn shape(width: usize, height: usize, colour: bool, step: i32) -> Shape {
    Shape {
        width,
        height,
        colour,
        step,
        // The height up to a multiple of 32, and luma macroblocks, the width up to one of 32.
        bands: height.div_ceil(32) * 2,
        across: width.div_ceil(32) * 2,
    }
}

/// A random value of up to `bits` bits.
fn random(rng: &mut Rng, bits: u32) -> i32 {
    let bits = rng.below(u64::from(bits) + 1);
    let magnitude = (rng.next_u64() >> 20 & ((1 << bits) - 1)) as i32;
    if rng.chance(1, 2) {
        -magnitude
    } else {
        magnitude
    }
}

/// Random coefficients whose pixels are in the range more often than not.
fn random_page(shape: Shape, seed: u64) -> Page {
    let mut rng = Rng::new(seed);
    // Steps are 6 to 64 times the finest: the values shrink as they grow.
    let hp = if shape.step < 0x10000 { 5 } else { 3 };
    Page::from_fn(shape, |at| {
        if at.is_dc() {
            random(&mut rng, hp + 5)
        } else if at.column % 4 == 0 && at.row % 4 == 0 {
            random(&mut rng, hp + 1)
        } else if rng.chance(1, 3) {
            random(&mut rng, hp)
        } else {
            0
        }
    })
}

// ---------------------------------------------------------------------------------------------
// The window against the whole plane

const WIDTHS: [usize; 17] = [
    2, 3, 4, 15, 16, 17, 31, 32, 33, 63, 64, 65, 255, 256, 257, 300, 511,
];
const HEIGHTS: [usize; 13] = [1, 2, 15, 16, 17, 31, 32, 33, 63, 64, 65, 130, 200];

#[test]
fn the_window_is_the_whole_plane_at_every_size() {
    let mut seed = 0;
    for width in WIDTHS {
        for height in HEIGHTS {
            for colour in [true, false] {
                seed += 1;
                let step = STEPS[seed as usize % 3];
                random_page(shape(width, height, colour, step), seed).check("random");
            }
        }
    }
}

#[test]
fn the_window_is_the_whole_plane_at_every_quantiser() {
    let mut seed = 1000;
    for step in STEPS {
        for (width, height) in [(64, 48), (257, 33), (1001, 130)] {
            for colour in [true, false] {
                seed += 1;
                random_page(shape(width, height, colour, step), seed).check("random");
            }
        }
    }
}

#[test]
fn a_grey_page_one_pixel_wide() {
    for height in [1, 16, 33] {
        random_page(shape(1, height, false, STEPS[1]), height as u64).check("random");
    }
}

#[test]
fn the_window_is_the_whole_plane_on_large_values() {
    // Past the range of a pixel, and of 32 bits, on the way: what saturates, saturates alike.
    for (seed, step) in STEPS.into_iter().enumerate() {
        for (bits, dc_bits) in [(10, 14), (16, 20), (22, 26)] {
            for (width, height) in [(2, 1), (65, 33), (256, 64)] {
                let mut rng = Rng::new(seed as u64 + u64::from(bits));
                let page = Page::from_fn(shape(width, height, true, step), |at| {
                    let bits = if at.is_dc() { dc_bits } else { bits };
                    random(&mut rng, bits)
                });
                page.check("large");
            }
        }
    }
}

#[test]
fn each_component_goes_to_its_own_place() {
    for component in 0..3 {
        let mut rng = Rng::new(component as u64);
        let page = Page::from_fn(shape(70, 40, true, STEPS[0]), |at| {
            if at.component == component {
                random(&mut rng, 7)
            } else {
                0
            }
        });
        page.check("one component");
    }
}

#[test]
fn one_coefficient_at_every_position_of_a_macroblock() {
    // In the plane's low left macroblock, in its top right one, and in one between.
    for (row, column) in (0..256).map(|i| (i / 16, i % 16)) {
        for (band, macroblock) in [(0, 0), (1, 1), (3, 3)] {
            let page = Page::from_fn(shape(64, 64, false, STEPS[1]), |at| {
                let here =
                    at.band == band && at.row == row && at.column == 16 * macroblock + column;
                if here { 3 } else { 0 }
            });
            page.check("one coefficient");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Levels worked out by hand

#[test]
fn a_sample_of_each_level_is_rounded_to_nearest_with_ties_up() {
    for (v, to) in [
        (7, 0),
        (8, 1),
        (23, 1),
        (24, 2),
        (-8, 0),
        (-9, -1),
        (-24, -1),
        (-25, -2),
    ] {
        assert_eq!(sixteenth(v), to, "{v}");
    }
    for (v, to) in [
        (1023, 0),
        (1024, 1),
        (-1024, 0),
        (-1025, -1),
        (3071, 1),
        (3072, 2),
    ] {
        assert_eq!(value(v), to, "{v}");
    }
}

#[test]
fn a_value_is_saturated_on_both_sides() {
    // 2^28 in 1/256 pixel is 2^39 before the rounding by 2^11.
    let limit = 1 << 28;
    for (v, to) in [
        ((1 << 39) - 2048, limit - 1),
        (1 << 39, limit),
        ((1 << 39) + 2048, limit),
        (1 << 60, limit),
        (2048 - (1 << 39), 1 - limit),
        (-(1 << 39), -limit),
        (-(1 << 39) - 2048, -limit),
        (-(1 << 60), -limit),
    ] {
        assert_eq!(value(v), to, "{v}");
    }
}

#[test]
fn a_page_of_zeros_is_middle_grey() {
    let page = Page::from_fn(shape(40, 20, true, STEPS[2]), |_| 0);
    assert!(page.pixels().iter().all(|v| *v == 128));
}

#[test]
fn a_flat_page_has_the_level_of_its_dc() {
    // A pass makes a flat c0 a flat 5 c0 (s = 2 c0, X0 = 4 c0 + h(2 c0) = 5 c0), so a level 25 c0.
    // Step 0xd567 = 54631: q = (874096 + 50) / 100 = 8741. Level 2: (25 x 8741 v + 8) >> 4; the
    // value: (25 x that + 1024) >> 11; the level: (value >> 8) + 128.
    for (dc, level) in [
        (0, 128),
        // 218525 -> 13658; 341450 -> 167.
        (1, 128),
        // 437050 -> 27316; 682900 -> 333.
        (2, 129),
        // -655575 -> -40973; -1024325 -> -500.
        (-3, 126),
        // 43705000 -> 2731563; 68289075 -> 33345, past 255.
        (200, 255),
        // 8741000 -> 546313; 13657825 -> 6669.
        (40, 154),
    ] {
        for (width, height) in [(2, 1), (33, 17), (300, 70)] {
            for colour in [false, true] {
                let page = Page::from_fn(shape(width, height, colour, STEPS[0]), |at| {
                    if at.component == 0 && at.is_dc() {
                        dc
                    } else {
                        0
                    }
                });
                assert!(
                    page.pixels().iter().all(|v| i32::from(*v) == level),
                    "{dc} {width} {height} {colour}"
                );
            }
        }
    }
}

#[test]
fn a_flat_page_s_colour_has_the_signs_of_the_three_components() {
    // Step 0x4cd36 = 314678: q = (5034848 + 50) / 100 = 50348. Co = 2: 2517400 -> 157338 (157337.5
    // + 0.5); 3933450 -> 1920.6 + 0.5 -> 1921. Y = 1: 1258700 -> 78669; 1966725 -> 960.8 -> 960
    // (960.3 + 0.5). Cg = -1: -1258700 -> -78669 (-78668.75 + 0.5, floored); -1966725 -> -960
    // (-960.3 + 0.5, floored). R = 960 + 1921 + 960 = 3841 -> 15 -> 143; G = 0 -> 128;
    // B = 960 - 1921 + 960 = -1 -> 127.
    let page = Page::from_fn(shape(35, 18, true, STEPS[1]), |at| match at.component {
        _ if !at.is_dc() => 0,
        0 => 1,
        1 => 2,
        _ => -1,
    });
    assert!(page.pixels().chunks(3).all(|p| p == [143, 128, 127]));
}

// ---------------------------------------------------------------------------------------------
// The caps

/// The signs that make one sample of component 0 as large as the caps allow, every coefficient at
/// its cap: each coefficient's sign is that of what it alone adds to the sample.
fn worst_page(shape: Shape, row: usize, column: usize, sign: i32) -> Page {
    let mut signs = Vec::new();
    Page::from_fn(shape, |of| {
        // One value of 2^12 at a time, small enough not to saturate.
        let alone = Page::from_fn(shape, |at| {
            let here = (at.component, at.band, at.row, at.column)
                == (of.component, of.band, of.row, of.column);
            if here { 1 << 12 } else { 0 }
        });
        let adds = reference::planes(&alone).values[0][row][column];
        signs.push(if adds < 0 { -sign } else { sign });
        0
    });
    let mut signs = signs.into_iter();
    Page::from_fn(shape, |at| signs.next().unwrap() * at.cap())
}

#[test]
fn the_largest_samples_the_caps_allow_fit() {
    // A joint of both levels and both axes, the plane's corner, and a row of the last band; overflow
    // checks are on in a test.
    let shape = shape(32, 32, false, STEPS[2]);
    for (row, column) in [(16, 16), (15, 18), (0, 0), (31, 31), (17, 3)] {
        for sign in [1, -1] {
            let page = worst_page(shape, row, column, sign);
            let planes = reference::planes(&page);
            let limit = i128::from(limits::PTC_COMPONENT_LIMIT);
            assert_eq!(
                planes.values[0][row][column],
                i128::from(sign) * limit,
                "the sample is saturated"
            );
            // Spec 0001 §8: the levels stay under 2^60; here at least 2^48 is reached.
            assert!(
                (1 << 48..1 << 60).contains(&planes.largest),
                "{}",
                planes.largest
            );
            page.check("worst");
        }
    }
}

#[test]
fn magnitudes_at_the_caps_in_every_position() {
    for step in STEPS {
        for (width, height, colour) in [(2, 1, true), (65, 33, true), (257, 64, false)] {
            let shape = shape(width, height, colour, step);
            Page::from_fn(shape, At::cap).check("all highest");
            Page::from_fn(shape, |at| -at.cap()).check("all lowest");
            let mut rng = Rng::new(step as u64 + width as u64);
            for _ in 0..4 {
                let page = Page::from_fn(shape, |at| {
                    if rng.chance(1, 2) {
                        at.cap()
                    } else {
                        -at.cap()
                    }
                });
                page.check("signs");
            }
        }
    }
}

#[test]
fn a_value_is_saturated_before_it_is_used() {
    // Every coefficient at its cap: samples past 2^28 in 1/256 pixel, on both sides.
    let page = Page::from_fn(shape(32, 32, false, STEPS[2]), At::cap);
    let mut plane = Plane::new(2, STEPS[2]);
    let mut most = (0, 0);
    let mut note = |plane: &Plane| {
        for v in plane.rows().flatten() {
            most = (most.0.min(*v), most.1.max(*v));
        }
    };
    for band in page.bands[0].iter().rev() {
        plane.push(&mut Band {
            values: band.clone(),
            columns: 32,
        });
        note(&plane);
    }
    plane.finish();
    note(&plane);
    assert_eq!(most, (-(1 << 28), 1 << 28));
}

// ---------------------------------------------------------------------------------------------
// The rows as they come, and a source that fails

#[test]
fn a_plane_gives_six_rows_then_sixteen_a_band_then_ten() {
    let mut plane = Plane::new(3, STEPS[0]);
    let mut rows = Vec::new();
    for _ in 0..4 {
        plane.push(&mut Band::new(3));
        rows.push(plane.rows().count());
    }
    plane.finish();
    rows.push(plane.rows().count());
    assert_eq!(rows, [6, 16, 16, 16, 10]);
}

#[test]
fn the_source_s_refusal_is_returned_and_nothing_after_it() {
    let mut asked = 0;
    let shape = shape(40, 100, true, STEPS[0]);
    let mut source = |band: usize, _: &mut [Band]| {
        asked += 1;
        if band == 5 {
            return Err(Refusal::new(Code::PtcCoder, "made up"));
        }
        Ok(())
    };
    let mut pixels = Pixels::new(shape);
    // 8 bands, 28 rows of them spare. Bands 7 and 6 complete 22 rows, none of the image.
    let refusal = pixels.next_rows(&mut source).unwrap_err();
    assert_eq!(refusal.code, Code::PtcCoder);
    assert!(pixels.next_rows(&mut source).unwrap().is_none());
    assert_eq!(asked, 3);
}

// ---------------------------------------------------------------------------------------------
// Vectors

/// Coefficients by a formula, so that another program can make them. The HP and LP values are what
/// is over `floor`.
fn vector_page(shape: Shape) -> Page {
    let (dc_times, floor) = if shape.step == STEPS[0] {
        (3, 12)
    } else {
        (1, 17)
    };
    Page::from_fn(shape, |at| {
        let i = at.column as i64 * 7919
            + at.row as i64 * 104_729
            + at.band as i64 * 1_299_709
            + at.component as i64 * 15_485_863;
        let v = (i * i % 1_000_003 % 41) as i32 - 20;
        if at.is_dc() {
            dc_times * v
        } else if at.component > 0 && at.row % 4 > 1 {
            // Not coded in a chroma.
            0
        } else if v.abs() > floor {
            v - floor * v.signum()
        } else {
            0
        }
    })
}

/// (Width, height, colour, step, the pixels' FNV-1a hash).
const VECTORS: [(usize, usize, bool, i32, u64); 4] = [
    (257, 65, true, 0xd567, 8_030_408_603_978_781_954),
    (130, 33, true, 0x4cd36, 15_007_596_148_258_531_862),
    (63, 49, true, 0x8ed91, 5_922_723_984_421_963_555),
    (97, 40, false, 0xd567, 17_848_856_472_190_053_817),
];

#[test]
fn made_up_pages_have_the_pixels_of_the_c_reference() {
    // The hashes were not taken from this decoder: `probes/ptc-34720/ptcfull.h`, whose transform is
    // keyed against Microsoft's converter, was given the same coefficients once.
    for (width, height, colour, step, hash) in VECTORS {
        let page = vector_page(shape(width, height, colour, step));
        assert_eq!(fnv(&page.pixels()), hash, "{width} x {height}");
    }
}

#[test]
fn the_vectors_have_levels_of_every_kind() {
    // At least a quarter of each page's bytes is neither end of the range, and a colour page has both.
    for (width, height, colour, step, _) in VECTORS {
        let pixels = vector_page(shape(width, height, colour, step)).pixels();
        let between = pixels.iter().filter(|v| (1..255).contains(*v)).count();
        assert!(between * 4 > pixels.len(), "{width} x {height}: {between}");
        let both = pixels.contains(&0) && pixels.contains(&255);
        assert!(both || !colour, "{width} x {height}");
    }
}

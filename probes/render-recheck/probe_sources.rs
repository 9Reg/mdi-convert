//! Probes of a pattern cell's and a picture's source (mdi-68 F4: re-check B N3, N4). Not built:
//! include it in `tests/render_vector.rs` with `probe_floor.rs` (its `report` and helpers) as
//! `#[path = "../probes/render-recheck/probe_floor.rs"] mod probe_floor;` and
//! `#[path = "../probes/render-recheck/probe_sources.rs"] mod probe_sources;`, then run each test
//! `--ignored --nocapture --test-threads 1`, release.
#![allow(clippy::all, unused)]
use super::probe_floor::{LETTER, masked, poly, pt, report};
use super::*;
use std::time::Instant;

/// 1, 72 and 300 dpi of a letter page.
const SIZES: [(u32, u32); 3] = [(9, 11), (612, 792), (2550, 3300)];
/// The re-check's output (9214 x 13018, its total 20 G).
const BIG: (u32, u32) = (9214, 13018);
/// The most items a case makes.
const MOST_ITEMS: usize = 3_000_000;

fn lettered(mut page: draw::Page) -> draw::Page {
    (page.width_pt, page.height_pt) = LETTER;
    page
}

/// `make(n)` drawn with `n` the most that stays under the page's total (from the units of one more
/// item), so its time over the units it used is read straight: the units of a refused page are
/// not known, and its last item's are charged but not drawn.
fn to_total(name: &str, w: u32, h: u32, emf: &[u8], make: impl Fn(usize) -> draw::Page) {
    let p1 = lettered(make(1));
    let total = vector::meter_of(&p1, w, h).total();
    // From one item to two: a mask's build, made with the first, is not counted.
    let u1 = vector::draw(&p1, emf, w, h, 72).map_or(total, |d| d.used);
    let u2 = vector::draw(&lettered(make(2)), emf, w, h, 72).map_or(total, |d| d.used);
    let per = u2.saturating_sub(u1).max(1);
    let n = (((total - u1.min(total)) as f64 * 0.98 / per as f64).floor() as usize + 1).clamp(1, MOST_ITEMS);
    report(&format!("{name} x{n} ({per} units each)"), make(n), emf, w, h);
}

fn big_tile(emf: &mut Vec<u8>, side: u32) -> Box<draw::Tile> {
    let table = vec![Rgb { r: 255, g: 0, b: 0 }, Rgb { r: 0, g: 0, b: 255 }];
    let stride = (side as usize).div_ceil(32) * 4;
    let cell = push_dib(emf, (side, side), true, stride, draw::Pixels::Indexed { bits: 1, table }, |y| {
        (0..stride).map(|i| (y as u8).wrapping_mul(37) ^ (i as u8).wrapping_mul(91)).collect()
    });
    Box::new(draw::Tile { cell, origin: pt(0.0, 0.0) })
}

fn cell(emf: &mut Vec<u8>, side: u32) -> Box<draw::Tile> {
    if side == 3 { tile(emf, pt(0.0, 0.0)) } else { big_tile(emf, side) }
}

fn pattern(t: &draw::Tile) -> Paint {
    Paint::Pattern(Box::new(t.clone()), Rule::NonZero)
}

/// A 1.5 px triangle, the `i`th of a grid over the output.
fn tiny(i: usize, w: u32, h: u32, p: Paint) -> Shape {
    let cols = ((w as usize).saturating_sub(2) / 2).max(1);
    let rows = ((h as usize).saturating_sub(2) / 2).max(1);
    let (x, y) = (0.2 + (i % cols) as f64 * 2.0, 0.2 + ((i / cols) % rows) as f64 * 2.0);
    Shape { path: poly(&[(x, y), (x + 1.5, y), (x + 1.5, y + 1.5)], true), paint: p }
}

/// A half-pixel high sliver across the output, in row `i` modulo its height.
fn sliver(i: usize, w: u32, h: u32, p: Paint) -> Shape {
    let y = (i % h as usize) as f64;
    Shape { path: poly(&[(0.0, y + 0.25), (w as f64, y + 0.25), (w as f64, y + 0.75), (0.0, y + 0.75)], true), paint: p }
}

fn whole(w: u32, h: u32, p: Paint) -> Shape {
    Shape { path: poly(&[(0.0, 0.0), (w as f64, 0.0), (w as f64, h as f64), (0.0, h as f64)], true), paint: p }
}

fn diamond(w: u32, h: u32, p: Paint) -> Shape {
    let (w, h) = (w as f64, h as f64);
    Shape { path: poly(&[(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)], true), paint: p }
}

fn shapes_page(shapes: Vec<Shape>, w: u32, h: u32) -> draw::Page {
    page_of(shapes, w as f64, h as f64)
}

fn pictures_page(n: usize, picture: &draw::Picture, w: u32, h: u32) -> draw::Page {
    let mut page = page_of(vec![], w as f64, h as f64);
    page.drawings = (0..n)
        .map(|_| Drawing { record: 81, clip: 0, shapes: vec![], picture: Some(Box::new(picture.clone())), texts: vec![] })
        .collect();
    page
}

/// A `side`² DIB source of `px`.
fn dib(emf: &mut Vec<u8>, side: u32, px: draw::Pixels) -> draw::Source {
    let bits = match &px {
        draw::Pixels::Bgr24 => 24,
        draw::Pixels::Bgrx32 => 32,
        draw::Pixels::Indexed { bits, .. } => *bits as usize,
    };
    let stride = (side as usize * bits).div_ceil(32) * 4;
    push_dib(emf, (side, side), true, stride, px, |y| {
        (0..stride).map(|i| (y as u8).wrapping_mul(37) ^ (i as u8).wrapping_mul(91)).collect()
    })
}

fn mono() -> draw::Pixels {
    draw::Pixels::Indexed { bits: 1, table: vec![Rgb { r: 0, g: 0, b: 0 }, Rgb { r: 255, g: 255, b: 255 }] }
}

fn grey8() -> draw::Pixels {
    draw::Pixels::Indexed { bits: 8, table: (0..256).map(|v| Rgb { r: v as u8, g: 0, b: 0 }).collect() }
}

/// A record 123 source of a `w` x `h` strip, whole.
fn strip_source(emf: &mut Vec<u8>, w: u32, h: u32) -> draw::Source {
    noisy_strip(emf, w, h, (1, 40))
}

/// A record 123 source of a `w` x `h` strip of `noise` (coefficients not 0 of 4, the largest).
fn noisy_strip(emf: &mut Vec<u8>, w: u32, h: u32, noise: ptc_page::Noise) -> draw::Source {
    let mut rng = enc::Rng::new(7);
    let geometry = ptc_enc::Geometry::new(w as usize, h as usize);
    let bands: Vec<Vec<u8>> = (0..geometry.bands).map(|_| ptc_page::band(&mut rng, &geometry, 3, noise)).collect();
    let strip = ptc_page::of_bands(w, h, 3, &bands).strip;
    let start = emf.len();
    emf.extend_from_slice(&strip);
    draw::Source {
        width: w,
        height: h,
        top_down: false,
        crop: draw::Crop { x: 0, y: 0, w, h },
        bits: draw::Bits::Strip { span: draw::Span { start, len: strip.len() } },
    }
}

/// Time a source pixel costs, decoded alone (the box 2 x 2): `n` pictures on 612 x 792.
#[test]
#[ignore]
fn source_decode_cost() {
    let (w, h) = (612u32, 792u32);
    let cases: Vec<(&str, u32, Option<draw::Pixels>, draw::How)> = vec![
        ("24 bpp image", 4096, Some(draw::Pixels::Bgr24), draw::How::Image),
        ("32 bpp image", 4096, Some(draw::Pixels::Bgrx32), draw::How::Image),
        ("32 bpp alpha", 4096, Some(draw::Pixels::Bgrx32), draw::How::Alpha),
        ("8 bpp image", 4096, Some(grey8()), draw::How::Image),
        ("4 bpp image", 4096, Some(draw::Pixels::Indexed { bits: 4, table: (0..16).map(|v| Rgb { r: v as u8 * 16, g: 0, b: 0 }).collect() }), draw::How::Image),
        ("1 bpp image", 4096, Some(mono()), draw::How::Image),
        ("1 bpp stencil", 4096, Some(mono()), draw::How::Stencil { on: Rgb { r: 0, g: 0, b: 0 }, paint: Rgb { r: 9, g: 9, b: 9 } }),
        ("1 bpp multiply", 4096, Some(mono()), draw::How::Multiply),
        ("strip 2048 noise 1/4 to 40", 2048, None, draw::How::Image),
        ("strip 2048 noise 4/4 to 40", 2048, Some(draw::Pixels::Indexed { bits: 0, table: vec![] }), draw::How::Image),
        ("strip 2048 noise 4/4 to 4000", 2048, Some(draw::Pixels::Indexed { bits: 0, table: vec![Rgb { r: 0, g: 0, b: 0 }] }), draw::How::Image),
    ];
    for (name, side, px, how) in cases {
        let mut emf = vec![];
        let source = match px {
            Some(draw::Pixels::Indexed { bits: 0, table }) => {
                noisy_strip(&mut emf, side, side, if table.is_empty() { (4, 40) } else { (4, 4000) })
            }
            Some(px) => dib(&mut emf, side, px),
            None => strip_source(&mut emf, side, side),
        };
        let picture = draw::Picture { source, how, place: [2.0, 0.0, 0.0, 2.0, 10.0, 10.0], area: [0, 0, 1, 1] };
        let pixels = side as f64 * side as f64;
        let n = 20;
        let mut best = f64::MAX;
        for _ in 0..3 {
            let page = lettered(pictures_page(n, &picture, w, h));
            let t = Instant::now();
            let r = vector::draw(&page, &emf, w, h, 72);
            let s = t.elapsed().as_secs_f64();
            if let Err(e) = r {
                println!("PROBE decode {name}: {e:?}");
                break;
            }
            best = best.min(s);
        }
        println!("PROBE decode {name} {side}^2: {:.2} ns a source pixel", best * 1e9 / (n as f64 * pixels));
    }
}

/// N3: a source decoded at each use.
#[test]
#[ignore]
fn n3_reuse_letter() {
    n3_reuse(&SIZES);
}

#[test]
#[ignore]
fn n3_reuse_big() {
    n3_reuse(&[BIG]);
}

fn n3_reuse(sizes: &[(u32, u32)]) {
    for &(w, h) in sizes {
        for side in [64u32, 1024] {
            let mut emf = vec![];
            let t = cell(&mut emf, side);
            to_total(&format!("tiny pattern fills, cell {side}"), w, h, &emf, |n| {
                shapes_page((0..n).map(|i| tiny(i, w, h, pattern(&t))).collect(), w, h)
            });
        }
        let mut emf = vec![];
        let t = cell(&mut emf, 1024);
        to_total("slivers, cell 1024", w, h, &emf, |n| {
            shapes_page((0..n).map(|i| sliver(i, w, h, pattern(&t))).collect(), w, h)
        });
        to_total("slivers, cell 1024, masked", w, h, &emf, |n| {
            masked(shapes_page((0..n).map(|i| sliver(i, w, h, pattern(&t))).collect(), w, h), w, h)
        });
        for (name, px) in [("24 bpp", draw::Pixels::Bgr24), ("1 bpp", mono()), ("8 bpp", grey8())] {
            let mut emf = vec![];
            let source = dib(&mut emf, 4096, px);
            let picture = draw::Picture { source, how: draw::How::Image, place: [2.0, 0.0, 0.0, 2.0, 1.0, 1.0], area: [0, 0, 1, 1] };
            to_total(&format!("pictures 4096^2 {name} into 2 x 2"), w, h, &emf, |n| pictures_page(n, &picture, w, h));
        }
        let mut emf = vec![];
        let source = strip_source(&mut emf, 2048, 2048);
        let picture = draw::Picture { source, how: draw::How::Image, place: [2.0, 0.0, 0.0, 2.0, 1.0, 1.0], area: [0, 0, 1, 1] };
        to_total("record 123 strips 2048^2 into 2 x 2", w, h, &emf, |n| pictures_page(n, &picture, w, h));
    }
}

/// N4: the brush and the picture under a mask, as slivers, turned.
#[test]
#[ignore]
fn n4_brush_letter() {
    n4_brush(&SIZES);
}

#[test]
#[ignore]
fn n4_brush_big() {
    n4_brush(&[BIG]);
}

fn n4_brush(sizes: &[(u32, u32)]) {
    for &(w, h) in sizes {
        for side in [3u32, 64, 1024] {
            let mut emf = vec![];
            let t = cell(&mut emf, side);
            to_total(&format!("whole-page pattern, cell {side}"), w, h, &emf, |n| {
                shapes_page((0..n).map(|_| whole(w, h, pattern(&t))).collect(), w, h)
            });
            to_total(&format!("whole-page pattern, cell {side}, masked"), w, h, &emf, |n| {
                masked(shapes_page((0..n).map(|_| whole(w, h, pattern(&t))).collect(), w, h), w, h)
            });
            to_total(&format!("whole-page pattern, cell {side}, turned"), h, w, &emf, |n| {
                let mut p = shapes_page((0..n).map(|_| whole(w, h, pattern(&t))).collect(), w, h);
                p.matrix = [0.0, 1.0, -1.0, 0.0, h as f32, 0.0];
                p
            });
            to_total(&format!("diamonds, cell {side}, masked"), w, h, &emf, |n| {
                masked(shapes_page((0..n).map(|_| diamond(w, h, pattern(&t))).collect(), w, h), w, h)
            });
            to_total(&format!("slivers, cell {side}"), w, h, &emf, |n| {
                shapes_page((0..n).map(|i| sliver(i, w, h, pattern(&t))).collect(), w, h)
            });
            to_total(&format!("slivers, cell {side}, masked"), w, h, &emf, |n| {
                masked(shapes_page((0..n).map(|i| sliver(i, w, h, pattern(&t))).collect(), w, h), w, h)
            });
        }
        let (fw, fh) = (w as f32, h as f32);
        for (side, how) in [(8u32, draw::How::Image), (4096, draw::How::Image), (4096, draw::How::Multiply)] {
            let mut emf = vec![];
            let source = dib(&mut emf, side, draw::Pixels::Bgr24);
            for (turn, place) in [
                ("straight", [fw, 0.0, 0.0, fh, 0.0, 0.0]),
                ("rot90", [0.0, fh, -fw, 0.0, fw, 0.0]),
                ("rot45", [fw * 0.87, fw * 0.87, -fw * 0.87, fw * 0.87, fw * 0.5, -fh * 0.37]),
            ] {
                let picture = draw::Picture { source: source.clone(), how: how.clone(), place, area: [0, 0, 1, 1] };
                to_total(&format!("picture {side} {how:?} {turn}"), w, h, &emf, |n| pictures_page(n, &picture, w, h));
                to_total(&format!("picture {side} {how:?} {turn}, masked"), w, h, &emf, |n| {
                    masked(pictures_page(n, &picture, w, h), w, h)
                });
            }
        }
    }
}

/// N4's cases past 0.5 ns a unit after N3's fix (F4 step 2), at 1, 72, 300 dpi and 9214 x 13018.
#[test]
#[ignore]
fn n4_focus() {
    let mut all = SIZES.to_vec();
    all.push(BIG);
    for (w, h) in all {
        let mut emf = vec![];
        let three = cell(&mut emf, 3);
        let big = cell(&mut emf, 64);
        for (name, t) in [("3", &three), ("64", &big)] {
            to_total(&format!("whole-page pattern, cell {name}, masked"), w, h, &emf, |n| {
                masked(shapes_page((0..n).map(|_| whole(w, h, pattern(t))).collect(), w, h), w, h)
            });
            to_total(&format!("diamonds, cell {name}, masked"), w, h, &emf, |n| {
                masked(shapes_page((0..n).map(|_| diamond(w, h, pattern(t))).collect(), w, h), w, h)
            });
            to_total(&format!("slivers, cell {name}"), w, h, &emf, |n| {
                shapes_page((0..n).map(|i| sliver(i, w, h, pattern(t))).collect(), w, h)
            });
            to_total(&format!("slivers, cell {name}, masked"), w, h, &emf, |n| {
                masked(shapes_page((0..n).map(|i| sliver(i, w, h, pattern(t))).collect(), w, h), w, h)
            });
        }
        let (fw, fh) = (w as f32, h as f32);
        for (side, how) in [(8u32, draw::How::Image), (4096, draw::How::Image), (4096, draw::How::Multiply)] {
            let mut emf = vec![];
            let source = dib(&mut emf, side, draw::Pixels::Bgr24);
            for (turn, place) in [("straight", [fw, 0.0, 0.0, fh, 0.0, 0.0]), ("rot90", [0.0, fh, -fw, 0.0, fw, 0.0])] {
                let picture = draw::Picture { source: source.clone(), how: how.clone(), place, area: [0, 0, 1, 1] };
                to_total(&format!("picture {side} {how:?} {turn}, masked"), w, h, &emf, |n| {
                    masked(pictures_page(n, &picture, w, h), w, h)
                });
            }
        }
    }
}

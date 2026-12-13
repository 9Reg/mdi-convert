//! Probes of the 300 dpi floor (mdi-68 F2, step 3; not built: include it in `tests/render_vector.rs`
//! as `#[path = "../probes/render-recheck/probe_floor.rs"] mod probe_floor;` and run each test
//! `--ignored --nocapture --test-threads 1`, release).
#![allow(clippy::all, unused)]
use super::*;
use std::time::Instant;

/// A letter page: 612 x 792 points, 2550 x 3300 at 300 dpi, 4,308,480,000 units.
pub const LETTER: (f64, f64) = (612.0, 792.0);

/// `page` drawn to `w` x `h` (coordinates are output pixels: identity at 72), its points set to a
/// letter page's so its total is floored to the 300 dpi letter's.
pub fn report(name: &str, mut page: draw::Page, emf: &[u8], w: u32, h: u32) {
    (page.width_pt, page.height_pt) = LETTER;
    let total = vector::meter_of(&page, w, h).total();
    let t = Instant::now();
    let r = vector::draw(&page, emf, w, h, 72);
    let s = t.elapsed().as_secs_f64();
    let bound = total as f64 * 0.5e-9;
    match r {
        Ok(d) => println!(
            "PROBE {w}x{h} {name}: used {} ({:.3} of {total}) slow {} in {s:.3} s, {:.3} ns/unit, {:.2} of the 0.5 ns bound",
            d.used,
            d.used as f64 / total as f64,
            d.slow,
            s * 1e9 / d.used as f64,
            s / bound
        ),
        Err(e) => println!("PROBE {w}x{h} {name}: {e:?} in {s:.3} s, {:.2} of the 0.5 ns bound", s / bound),
    }
}

pub fn pt(x: f64, y: f64) -> Pt {
    Pt { x: x as f32, y: y as f32 }
}

pub fn poly(pts: &[(f64, f64)], close: bool) -> Path {
    let mut segs = Vec::with_capacity(pts.len() + 1);
    for (i, &(x, y)) in pts.iter().enumerate() {
        segs.push(if i == 0 { Segment::MoveTo(pt(x, y)) } else { Segment::LineTo(pt(x, y)) });
    }
    if close {
        segs.push(Segment::Close);
    }
    Path(segs)
}

pub fn grey() -> Paint {
    Paint::Fill(Rgb { r: 9, g: 9, b: 9 }, Rule::NonZero)
}

pub fn stroke(width: f32, join: draw::Join, limit: f32) -> Paint {
    Paint::Stroke(Stroke {
        color: Rgb { r: 0, g: 0, b: 0 },
        width,
        cap: draw::Cap::Butt,
        join,
        miter_limit: limit,
        dash: None,
    })
}

pub fn masked(mut page: draw::Page, w: u32, h: u32) -> draw::Page {
    let (w, h) = (w as f64, h as f64);
    page.pieces = vec![draw::Piece {
        path: poly(&[(0.3, 0.3), (w - 0.3, 0.3), (w - 0.3, h - 0.3), (0.3, h - 0.3)], true),
        rule: Rule::NonZero,
    }];
    page.clips = vec![Clip { rect: None, pieces: vec![0] }];
    page
}

pub fn tris(n: usize, s: f64, w: u32, h: u32) -> Vec<Shape> {
    let cols = ((w as f64 - 1.0) / (s + 0.5)).floor().max(1.0) as usize;
    let rows = ((h as f64 - 1.0) / (s + 0.5)).floor().max(1.0) as usize;
    (0..n)
        .map(|i| {
            let x = 0.2 + (i % cols) as f64 * (s + 0.5);
            let y = 0.2 + ((i / cols) % rows) as f64 * (s + 0.5);
            Shape { path: poly(&[(x, y), (x + s, y + 0.4 * s), (x + 0.2 * s, y + s)], true), paint: grey() }
        })
        .collect()
}

pub fn zz(n: usize, x0: f64, y0: f64, w: f64, h: f64, cross: bool) -> Path {
    let pts: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let f = i as f64 / n as f64 * w;
            let x = if cross && i % 2 == 1 { w - f } else { f };
            (x0 + x, y0 + if i % 2 == 0 { 0.0 } else { h })
        })
        .collect();
    poly(&pts, true)
}

pub fn arial(chars: &[u16]) -> (Vec<draw::PageFont>, Vec<draw::Glyph>) {
    let mut f = font(1, "Arial");
    put32(&mut f, 12, (-800i32) as u32);
    let mut t = text_out(chars, None, 0);
    put32(&mut t, 36, 400);
    put32(&mut t, 40, 1600);
    let page = list(&[f, word(SELECT, 1), word(18, 1), t], Turn::None);
    let text = page.drawings.iter().flat_map(|d| d.texts.iter()).next().unwrap().clone();
    (page.fonts.clone(), text.glyphs)
}

/// 1 and 72 dpi of a letter page; `[(2550, 3300)]` for the 300 dpi reference.
pub const SIZES: [(u32, u32); 3] = [(9, 11), (612, 792), (2550, 3300)];

#[test]
#[ignore]
fn floor_fills() {
    for (w, h) in SIZES {
        report("empty", page_of(vec![], w as f64, h as f64), &[], w, h);
        for s in [0.5, 1.0, 3.0] {
            let page = page_of(tris(3_000_000, s, w, h), w as f64, h as f64);
            report(&format!("3M triangles side {s}"), page.clone(), &[], w, h);
            report(&format!("3M triangles side {s} masked"), masked(page, w, h), &[], w, h);
        }
        // in the margin, off the output: points and scan only
        let shapes: Vec<Shape> = (0..3_000_000)
            .map(|i| {
                let y = (i % (h as usize).max(2)) as f64;
                Shape { path: poly(&[(-500.0, y), (-499.0, y + 0.4), (-499.8, y + 1.0)], true), paint: grey() }
            })
            .collect();
        report("3M triangles in the margin", page_of(shapes, w as f64, h as f64), &[], w, h);
    }
}

#[test]
#[ignore]
fn floor_paths() {
    for (w, h) in SIZES {
        let (fw, fh) = (w as f64, h as f64);
        for (n, cross, copies) in [(256usize, true, 4000usize), (1024, true, 400), (4096, true, 40), (65_536, true, 4), (4096, false, 400), (65_536, false, 40)] {
            let shapes = (0..copies)
                .map(|_| Shape { path: zz(n, 0.2, 0.2, fw - 0.4, fh - 0.4, cross), paint: grey() })
                .collect();
            report(&format!("zig-zag N {n} cross {cross} x{copies} whole page"), page_of(shapes, fw, fh), &[], w, h);
        }
        for (k, pw, ph, cross) in [(64usize, 4.0f64, 2.0f64, true), (64, 8.0, 8.0, false), (300, 8.0, 4.0, true), (798, 8.0, 4.0, true)] {
            let n = 20_000_000 / k;
            let (pw, ph) = (pw.min(fw - 1.0), ph.min(fh - 1.0));
            let shapes = (0..n)
                .map(|i| {
                    let x = 0.3 + (i % 3) as f64 * 0.5;
                    let y = 0.3 + (i % 5) as f64 * 0.5;
                    Shape { path: zz(k, x, y, pw, ph, cross), paint: grey() }
                })
                .collect();
            report(&format!("{n} paths of {k} lines {pw}x{ph} cross {cross}"), page_of(shapes, fw, fh), &[], w, h);
        }
    }
}

#[test]
#[ignore]
fn floor_strokes() {
    for (w, h) in SIZES {
        let (fw, fh) = (w as f64, h as f64);
        // a sine across the page, many copies
        let pts: Vec<(f64, f64)> = (0..10_000)
            .map(|i| {
                let t = i as f64 / 10_000.0;
                (0.5 + t * (fw - 1.0), fh / 2.0 + fh / 3.0 * (t * 200.0 * std::f64::consts::TAU).sin())
            })
            .collect();
        for (jn, j) in [("miter10", draw::Join::Miter), ("round", draw::Join::Round)] {
            let shapes = (0..2000).map(|_| Shape { path: poly(&pts, false), paint: stroke(1.0, j, 10.0) }).collect();
            report(&format!("sine 10,000 pen 1 {jn} x2000"), page_of(shapes, fw, fh), &[], w, h);
        }
        // review B5's mitred zig-zag: 0.125 px apart, limit 4000, the page's height
        for n in [256usize, 1024, 4096] {
            let pts: Vec<(f64, f64)> = (0..n).map(|i| (0.5 + (i as f64 * 0.125) % (fw - 1.0), if i % 2 == 0 { 0.5 } else { fh - 0.5 })).collect();
            let shapes = (0..20_000_000 / n).map(|_| Shape { path: poly(&pts, false), paint: stroke(1.0, draw::Join::Miter, 4000.0) }).collect();
            report(&format!("mitred zig-zag {n} limit 4000 x{}", 20_000_000 / n), page_of(shapes, fw, fh), &[], w, h);
        }
        // dashed short strokes
        let dash = Paint::Stroke(Stroke {
            color: Rgb { r: 0, g: 0, b: 0 },
            width: 1.0,
            cap: draw::Cap::Butt,
            join: draw::Join::Miter,
            miter_limit: 10.0,
            dash: Some(vec![0.01, 0.01]),
        });
        let shapes = (0..1_000_000).map(|_| Shape { path: poly(&[(0.5, 0.5), (fw - 0.5, fh - 0.5)], false), paint: dash.clone() }).collect();
        report("1M dashed diagonals 0.01 on 0.01", page_of(shapes, fw, fh), &[], w, h);
    }
}

#[test]
#[ignore]
fn floor_glyphs() {
    let chars: Vec<u16> = "g@SOBW&%8e".encode_utf16().collect();
    let (fonts, glyphs) = arial(&chars);
    for (w, h) in SIZES {
        let (fw, fh) = (w as f64, h as f64);
        for size in [1.0f32, 4.0, 12.0] {
            let mut page = page_of(vec![], fw, fh);
            let mut texts = vec![];
            for r in 0..62usize {
                let gl: Vec<draw::Glyph> = (0..16_383usize)
                    .map(|i| draw::Glyph { advance: if (i % 16) == 15 { -15.0 * size * 0.7 } else { size * 0.7 }, ..glyphs[i % glyphs.len()] })
                    .collect();
                texts.push(draw::Text {
                    font: 0,
                    color: Rgb { r: 0, g: 0, b: 0 },
                    size,
                    origin: pt(0.5, (size as f64 + (r as f64 * 1.3)) % fh.max(1.0)),
                    axes: None,
                    glyphs: gl,
                });
            }
            page.fonts = fonts.clone();
            page.drawings[0].texts = texts;
            report(&format!("1M glyphs size {size}"), page.clone(), &[], w, h);
            report(&format!("1M glyphs size {size} masked"), masked(page, w, h), &[], w, h);
        }
    }
}

#[test]
#[ignore]
fn floor_masks() {
    for (w, h) in SIZES {
        let (fw, fh) = (w as f64, h as f64);
        // two clips of one piece each, a drawing under each in turn: a build each drawing
        let piece = |x: f64| poly(&[(x, 0.3), (fw - 0.3, 0.5), (0.5, fh - 0.3)], true);
        for k in [1usize, 25] {
            let pieces: Vec<Path> = (0..2 * k).map(|i| piece(0.3 + (i % 2) as f64 * 0.2)).collect();
            let clips = vec![(0..k).collect::<Vec<_>>(), (k..2 * k).collect()];
            let drawings: Vec<usize> = (0..2_000_000 / k).map(|i| i % 2).collect();
            let mut page = masked_page(pieces, clips, &drawings, fw, fh);
            for d in &mut page.drawings {
                d.shapes = vec![Shape { path: poly(&[(0.5, 0.5), (1.0, 0.5), (0.5, 1.0)], true), paint: grey() }];
            }
            report(&format!("builds of {k} pieces in turn, {} drawings", drawings.len()), page, &[], w, h);
        }
    }
}

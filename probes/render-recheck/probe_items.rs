//! F3 (mdi-68, N1): each item's whole cost through `vector::draw`, against its units, on outputs
//! where its pixels cost nothing. Not built: add `#[path = "../probes/render-recheck/probe_floor.rs"]
//! mod probe_floor;` and `#[path = "../probes/render-recheck/probe_items.rs"] mod probe_items;` to
//! `tests/render_vector.rs` of a scratch copy and run `--release -- probe_items --ignored --nocapture
//! --test-threads 1`.
#![allow(clippy::all, unused)]
use super::probe_floor::{arial, grey, masked, poly, pt, stroke, tris, LETTER};
use super::*;
use std::time::Instant;

/// `page` (its points a letter page's) drawn to `w` x `h`; prints ns an item and units an item.
fn per_item(name: &str, mut page: draw::Page, emf: &[u8], w: u32, h: u32, n: usize) {
    (page.width_pt, page.height_pt) = LETTER;
    let total = vector::meter_of(&page, w, h).total();
    let t = Instant::now();
    let r = vector::draw(&page, emf, w, h, 72);
    let s = t.elapsed().as_secs_f64();
    match r {
        Ok(d) => println!(
            "ITEM {w}x{h} {name}: {:.0} ns an item, {:.0} units an item, {:.3} ns a unit ({:.3} of the total, {s:.2} s)",
            s * 1e9 / n as f64,
            d.used as f64 / n as f64,
            s * 1e9 / d.used as f64,
            d.used as f64 / total as f64
        ),
        Err(e) => println!("ITEM {w}x{h} {name}: {e:?} in {s:.2} s"),
    }
}

const OUT: [(u32, u32); 3] = [(9, 11), (2550, 3300), (9214, 13018)];

#[test]
#[ignore]
fn probe_items() {
    let n = 200_000;
    for (w, h) in OUT {
        let (fw, fh) = (w as f64, h as f64);
        let page = page_of(tris(n, 0.5, w, h), fw, fh);
        per_item("triangle 0.5", page.clone(), &[], w, h, n);
        per_item("triangle 0.5 masked", masked(page, w, h), &[], w, h, n);
        let margin: Vec<Shape> = (0..n)
            .map(|i| {
                let y = (i % (h as usize).max(2)) as f64;
                Shape { path: poly(&[(-500.0, y), (-499.0, y + 0.4), (-499.8, y + 1.0)], true), paint: grey() }
            })
            .collect();
        per_item("triangle in the margin", page_of(margin, fw, fh), &[], w, h, n);
        let lines: Vec<Shape> = (0..n)
            .map(|i| {
                let x = 0.3 + (i % (w as usize - 1).max(1)) as f64;
                Shape { path: poly(&[(x, 0.5), (x + 0.5, 0.8)], false), paint: stroke(1.0, draw::Join::Miter, 10.0) }
            })
            .collect();
        per_item("2-point stroke pen 1", page_of(lines, fw, fh), &[], w, h, n);
        let lines: Vec<Shape> = (0..n)
            .map(|i| {
                let x = 0.3 + (i % (w as usize - 1).max(1)) as f64;
                Shape { path: poly(&[(x, 0.5), (x + 0.5, 0.8)], false), paint: stroke(1.0, draw::Join::Round, 10.0) }
            })
            .collect();
        per_item("2-point stroke pen 1 round", page_of(lines, fw, fh), &[], w, h, n);
        for (c, size) in [(".", 1.0f32), (".", 12.0), ("g", 12.0), ("@", 12.0)] {
            let chars: Vec<u16> = c.encode_utf16().collect();
            let (fonts, glyphs) = arial(&chars);
            let mut page = page_of(vec![], fw, fh);
            let runs = n / 10_000;
            page.drawings[0].texts = (0..runs)
                .map(|r| draw::Text {
                    font: 0,
                    color: Rgb { r: 0, g: 0, b: 0 },
                    size,
                    origin: pt(0.5, (size as f64 + r as f64) % fh.max(1.0)),
                    axes: None,
                    glyphs: (0..10_000)
                        .map(|i| draw::Glyph { advance: if i % 8 == 7 { -7.0 * size * 0.7 } else { size * 0.7 }, ..glyphs[0] })
                        .collect(),
                })
                .collect();
            page.fonts = fonts;
            per_item(&format!("glyph '{c}' {size} px"), page.clone(), &[], w, h, n);
            per_item(&format!("glyph '{c}' {size} px masked"), masked(page, w, h), &[], w, h, n);
        }
        for k in [1usize, 25] {
            let piece = |x: f64| poly(&[(x, 0.3), (fw - 0.3, 0.5), (0.5, fh - 0.3)], true);
            let pieces: Vec<Path> = (0..2 * k).map(|i| piece(0.3 + (i % 2) as f64 * 0.2)).collect();
            let clips = vec![(0..k).collect::<Vec<_>>(), (k..2 * k).collect()];
            let builds = n / k;
            let drawings: Vec<usize> = (0..builds).map(|i| i % 2).collect();
            let mut page = masked_page(pieces, clips, &drawings, fw, fh);
            for d in &mut page.drawings {
                d.shapes = vec![Shape { path: poly(&[(0.5, 0.5), (1.0, 0.5), (0.5, 1.0)], true), paint: grey() }];
            }
            per_item(&format!("build of {k} pieces (an item a build)"), page, &[], w, h, builds);
        }
    }
}

/// The parts apart: a path never drawn, a glyph never drawn, a cut, a build whose drawing draws nothing.
#[test]
#[ignore]
fn probe_parts() {
    let n = 200_000;
    for (w, h) in [(9u32, 11u32), (9214, 13018)] {
        let (fw, fh) = (w as f64, h as f64);
        let off = |i: usize| Shape { path: poly(&[(-500.0, (i % 7) as f64), (-499.0, 0.4), (-499.8, 1.0)], true), paint: grey() };
        per_item("triangle in the margin", page_of((0..n).map(off).collect(), fw, fh), &[], w, h, n);
        // a triangle across the output's left edge, under a clip rectangle: cut, then filled
        let across: Vec<Shape> = (0..n)
            .map(|i| {
                let y = 0.3 + (i % (h as usize - 1).max(1)) as f64;
                Shape { path: poly(&[(-0.5, y), (0.8, y + 0.3), (0.1, y + 0.6)], true), paint: grey() }
            })
            .collect();
        let mut page = page_of(across, fw, fh);
        page.clips = vec![Clip { rect: Some([0, 0, w as i64, h as i64]), pieces: vec![] }];
        per_item("triangle cut by a clip rectangle", page, &[], w, h, n);
        for c in [".", "g", "@"] {
            for (size, x) in [(12.0f32, -500.0f64), (12.0, 0.5)] {
                let chars: Vec<u16> = c.encode_utf16().collect();
                let (fonts, glyphs) = arial(&chars);
                let mut page = page_of(vec![], fw, fh);
                page.drawings[0].texts = (0..n / 10_000)
                    .map(|r| draw::Text {
                        font: 0,
                        color: Rgb { r: 0, g: 0, b: 0 },
                        size,
                        origin: pt(x, size as f64),
                        axes: None,
                        glyphs: (0..10_000).map(|_| draw::Glyph { advance: 0.0, ..glyphs[0] }).collect(),
                    })
                    .collect();
                page.fonts = fonts;
                if x > 0.0 {
                    page.clips = vec![Clip { rect: Some([0, 0, 6, 6]), pieces: vec![] }];
                    per_item(&format!("glyph '{c}' {size} px cut by a 6 x 6 clip rectangle"), page, &[], w, h, n);
                } else {
                    per_item(&format!("glyph '{c}' {size} px in the margin"), page, &[], w, h, n);
                }
            }
        }
        for k in [1usize, 25] {
            let piece = |x: f64| poly(&[(x, 0.3), (fw - 0.3, 0.5), (0.5, fh - 0.3)], true);
            let pieces: Vec<Path> = (0..2 * k).map(|i| piece(0.3 + (i % 2) as f64 * 0.2)).collect();
            let clips = vec![(0..k).collect::<Vec<_>>(), (k..2 * k).collect()];
            let builds = n / k;
            let drawings: Vec<usize> = (0..builds).map(|i| i % 2).collect();
            let mut page = masked_page(pieces, clips, &drawings, fw, fh);
            for d in &mut page.drawings {
                d.shapes = vec![off(0)];
            }
            per_item(&format!("build of {k} pieces, its drawing in the margin"), page, &[], w, h, builds);
            // pieces in the margin: read, not filled
            let pieces: Vec<Path> = (0..2 * k).map(|i| poly(&[(-600.0 + i as f64 * 0.01, 0.3), (-500.0, 0.5), (-550.0, fh - 0.3)], true)).collect();
            let clips = vec![(0..k).collect::<Vec<_>>(), (k..2 * k).collect()];
            let mut page = masked_page(pieces, clips, &drawings, fw, fh);
            for d in &mut page.drawings {
                d.shapes = vec![off(0)];
            }
            per_item(&format!("build of {k} pieces in the margin"), page, &[], w, h, builds);
        }
    }
}

/// A cut's cost a point walked: paths mostly outside a clip rectangle, lines or cubics.
#[test]
#[ignore]
fn probe_cut() {
    for (w, h) in [(9u32, 11u32), (2550, 3300)] {
        let (fw, fh) = (w as f64, h as f64);
        for (k, copies) in [(16usize, 50_000usize), (10_000, 100)] {
            // lines: a zig-zag from x = fw - 1 out to fw + 40, rows within the output
            let lines = |i: usize| {
                let pts: Vec<(f64, f64)> = (0..k).map(|j| (fw - 1.0 + 40.0 * j as f64 / k as f64, 0.5 + ((i + j) % 2) as f64 * (fh - 1.0))).collect();
                Shape { path: poly(&pts, true), paint: grey() }
            };
            let mut page = page_of((0..copies).map(lines).collect(), fw, fh);
            page.clips = vec![Clip { rect: Some([0, 0, w as i64, h as i64]), pieces: vec![] }];
            per_item(&format!("{k}-point zig-zag mostly past a clip rectangle (an item a point)"), page, &[], w, h, k * copies);
            // the same wholly past it
            let past = |i: usize| {
                let pts: Vec<(f64, f64)> = (0..k).map(|j| (fw + 1.0 + 40.0 * j as f64 / k as f64, 0.5 + ((i + j) % 2) as f64 * (fh - 1.0))).collect();
                Shape { path: poly(&pts, true), paint: grey() }
            };
            let mut page = page_of((0..copies).map(past).collect(), fw, fh);
            page.clips = vec![Clip { rect: Some([0, 0, w as i64, h as i64]), pieces: vec![] }];
            per_item(&format!("{k}-point zig-zag wholly past a clip rectangle (an item a point)"), page, &[], w, h, k * copies);
            // cubics: each a wide S, 3 points stored
            let cubics = |i: usize| {
                let mut segs = vec![Segment::MoveTo(pt(fw - 1.0, 0.5))];
                for j in 0..k / 3 {
                    let x = fw - 1.0 + 40.0 * j as f64 / (k / 3) as f64;
                    segs.push(Segment::CubicTo(pt(x + 5.0, fh), pt(x - 5.0, 0.0), pt(x + 0.1, 0.5 + ((i + j) % 2) as f64 * (fh - 1.0))));
                }
                segs.push(Segment::Close);
                Shape { path: Path(segs), paint: grey() }
            };
            let mut page = page_of((0..copies).map(cubics).collect(), fw, fh);
            page.clips = vec![Clip { rect: Some([0, 0, w as i64, h as i64]), pieces: vec![] }];
            per_item(&format!("{}-cubic path mostly past a clip rectangle (an item a cubic)", k / 3), page, &[], w, h, (k / 3) * copies);
        }
    }
}

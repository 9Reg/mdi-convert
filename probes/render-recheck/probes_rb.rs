//! Scratch probes for the mdi-68 re-check of review B. Not committed.
#![allow(clippy::all, unused)]
use super::*;
use std::time::Instant;

const W: u32 = 9214;
const H: u32 = 13018;

fn report(name: &str, page: &draw::Page, emf: &[u8], w: u32, h: u32) {
    let t = Instant::now();
    let r = vector::draw(page, emf, w, h, 72);
    let s = t.elapsed().as_secs_f64();
    match r {
        Ok(d) => println!(
            "PROBE {name}: used {} ({:.3} of total) slow {} in {:.3} s, {:.3} ns/unit",
            d.used,
            d.used as f64 / ((w as u64 * h as u64 * 512).min(20_000_000_000)) as f64,
            d.slow,
            s,
            s * 1e9 / d.used as f64
        ),
        Err(e) => println!("PROBE {name}: {e:?} in {s:.3} s"),
    }
}

fn pt(x: f64, y: f64) -> Pt {
    Pt { x: x as f32, y: y as f32 }
}

fn poly(pts: &[(f64, f64)], close: bool) -> Path {
    let mut segs = Vec::with_capacity(pts.len() + 1);
    for (i, &(x, y)) in pts.iter().enumerate() {
        segs.push(if i == 0 { Segment::MoveTo(pt(x, y)) } else { Segment::LineTo(pt(x, y)) });
    }
    if close {
        segs.push(Segment::Close);
    }
    Path(segs)
}

fn sized(shapes: Vec<Shape>, w: u32, h: u32) -> draw::Page {
    page_of(shapes, w as f64, h as f64)
}

/// One piece covering the page but a 1 px frame, and every drawing under it.
fn masked(mut page: draw::Page, w: u32, h: u32) -> draw::Page {
    page.pieces = vec![draw::Piece {
        path: poly(&[(1.0, 1.0), (w as f64 - 1.0, 1.0), (w as f64 - 1.0, h as f64 - 1.0), (1.0, h as f64 - 1.0)], true),
        rule: Rule::NonZero,
    }];
    page.clips = vec![Clip { rect: None, pieces: vec![0] }];
    page
}

fn grey() -> Paint {
    Paint::Fill(Rgb { r: 9, g: 9, b: 9 }, Rule::NonZero)
}

#[test]
#[ignore]
fn probe_fixed() {
    for (w, h) in [(W, H), (20_000, 6_000), (10_954, 10_954)] {
        report(&format!("empty {w}x{h}"), &sized(vec![], w, h), &[], w, h);
        // one 1x1 fill under a mask: the mask's allocation and one build
        let one = Shape { path: poly(&[(5.0, 5.0), (6.0, 5.0), (6.0, 6.0)], true), paint: grey() };
        report(&format!("one masked fill {w}x{h}"), &masked(sized(vec![one], w, h), w, h), &[], w, h);
    }
}

/// `n` small triangles of side `s` spread over the page.
fn tris(n: usize, s: f64, w: u32, h: u32) -> Vec<Shape> {
    let cols = ((w as f64 - 4.0) / (s + 2.0)).floor().max(1.0) as usize;
    (0..n)
        .map(|i| {
            let x = 2.0 + (i % cols) as f64 * (s + 2.0) + 0.3;
            let y = 2.0 + ((i / cols) as f64 * (s + 2.0)) % (h as f64 - s - 4.0) + 0.3;
            Shape { path: poly(&[(x, y), (x + s, y + 0.4 * s), (x + 0.2 * s, y + s)], true), paint: grey() }
        })
        .collect()
}

#[test]
#[ignore]
fn probe_tiny_paths() {
    for s in [0.5, 1.0, 3.0, 8.0, 30.0] {
        let page = sized(tris(333_333, s, W, H), W, H);
        report(&format!("333k triangles side {s}"), &page, &[], W, H);
        report(&format!("333k triangles side {s} masked"), &masked(page, W, H), &[], W, H);
    }
    // the same on a small page (fixed cost of the page small, tiles 1)
    let (w, h) = (2550, 3300);
    let page = sized(tris(333_333, 1.0, w, h), w, h);
    report("333k triangles side 1 on 2550x3300", &page, &[], w, h);
}

/// A closed zig-zag of `n` points within [x0, x0+w] x [y0, y0+h]; `cross` mirrors every second
/// point so all edges going down cross each other (and all going up).
fn zz(n: usize, x0: f64, y0: f64, w: f64, h: f64, cross: bool) -> Path {
    let pts: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let f = i as f64 / n as f64 * w;
            let x = if cross && i % 2 == 1 { w - f } else { f };
            (x0 + x, y0 + if i % 2 == 0 { 0.0 } else { h })
        })
        .collect();
    poly(&pts, true)
}

#[test]
#[ignore]
fn probe_short_paths() {
    // many paths each under 800 lines (per = 400), short and narrow
    for (k, pw, ph, cross) in [
        (64usize, 40.0, 20.0, false),
        (300, 40.0, 20.0, false),
        (300, 40.0, 20.0, true),
        (798, 40.0, 4.0, true),
        (798, 8.0, 4.0, true),
        (798, 400.0, 2.0, true),
    ] {
        let n = 1_000_000 / k;
        let cols = (W as f64 / (pw + 2.0)) as usize;
        let shapes = (0..n)
            .map(|i| {
                let x = 1.0 + (i % cols) as f64 * (pw + 2.0);
                let y = 1.0 + ((i / cols) as f64 * (ph + 2.0)) % (H as f64 - ph - 2.0);
                Shape { path: zz(k, x, y, pw, ph, cross), paint: grey() }
            })
            .collect();
        report(&format!("{n} paths of {k} lines {pw}x{ph} cross {cross}"), &sized(shapes, W, H), &[], W, H);
    }
}

#[test]
#[ignore]
fn probe_cross() {
    // one path of N mutually crossing edges in a box w x h; several copies
    for (n, w, h, copies) in [
        (65_536usize, 100.0, 4.0, 1usize),
        (65_536, 16.0, 40.0, 1),
        (65_536, 9000.0, 1.0, 1),
        (16_384, 50.0, 10.0, 1),
        (16_384, 9000.0, 3.0, 1),
        (4_096, 200.0, 20.0, 1),
        (65_536, 8.0, 3.0, 15),
        (65_536, 100.0, 4.0, 15),
    ] {
        let shapes = (0..copies)
            .map(|c| Shape { path: zz(n, 10.0, 10.0 + c as f64 * (h + 3.0), w, h, true), paint: grey() })
            .collect();
        report(&format!("cross N {n} box {w}x{h} x{copies}"), &sized(shapes, W, H), &[], W, H);
        let shapes = (0..copies)
            .map(|c| Shape { path: zz(n, 10.0, 10.0 + c as f64 * (h + 3.0), w, h, false), paint: grey() })
            .collect();
        report(&format!("zig N {n} box {w}x{h} x{copies}"), &sized(shapes, W, H), &[], W, H);
    }
}

/// A stroke of `width`, mitred at `limit`.
fn stroke(width: f32, join: draw::Join, limit: f32) -> Paint {
    Paint::Stroke(Stroke {
        color: Rgb { r: 0, g: 0, b: 0 },
        width,
        cap: draw::Cap::Butt,
        join,
        miter_limit: limit,
        dash: None,
    })
}

#[test]
#[ignore]
fn probe_real_strokes() {
    let (w, h) = (W, H);
    // (a) a plotted curve across the page: n points, sine of amplitude a, p periods
    for (n, a, p, pen) in [(2_000usize, 2000.0, 10.0, 3.0f32), (10_000, 50.0, 200.0, 3.0), (65_000, 3000.0, 30.0, 4.0)] {
        let pts: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                (100.0 + t * 9000.0, 6500.0 + a * (t * p * std::f64::consts::TAU).sin())
            })
            .collect();
        for (jn, j) in [("miter10", draw::Join::Miter), ("round", draw::Join::Round)] {
            let page = sized(vec![Shape { path: poly(&pts, false), paint: stroke(pen, j, 10.0) }], w, h);
            report(&format!("sine n {n} amp {a} periods {p} pen {pen} {jn}"), &page, &[], w, h);
        }
        // as a filled polygon too
        let page = sized(vec![Shape { path: poly(&pts, true), paint: grey() }], w, h);
        report(&format!("sine n {n} amp {a} periods {p} filled"), &page, &[], w, h);
    }
    // (b) a spring: zig-zag 30 px high, 8 px apart, 60 deg turns, pen 6, miter 10
    for n in [200usize, 2_000, 20_000] {
        let pts: Vec<(f64, f64)> = (0..n)
            .map(|i| (100.0 + (i as f64 * 8.0) % 9000.0, 100.0 + 40.0 * ((i as f64 * 8.0) / 9000.0).floor() + if i % 2 == 0 { 0.0 } else { 30.0 }))
            .collect();
        let page = sized(vec![Shape { path: poly(&pts, false), paint: stroke(6.0, draw::Join::Miter, 10.0) }], w, h);
        report(&format!("spring n {n} pen 6 miter10"), &page, &[], w, h);
    }
    // (c) a map-like border: random-walk closed polygon of n points around a circle of radius 4000
    for n in [10_000usize, 65_536] {
        let mut seed = 12345u64;
        let pts: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let j = ((seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 40.0;
                let t = i as f64 / n as f64 * std::f64::consts::TAU;
                (4600.0 + (4000.0 + j) * t.cos(), 6500.0 + (4000.0 + j) * t.sin())
            })
            .collect();
        let page = sized(vec![Shape { path: poly(&pts, true), paint: grey() }], w, h);
        report(&format!("border n {n} filled"), &page, &[], w, h);
        let page = sized(vec![Shape { path: poly(&pts, true), paint: stroke(4.0, draw::Join::Miter, 10.0) }], w, h);
        report(&format!("border n {n} stroked miter10"), &page, &[], w, h);
    }
    // the same at 300 dpi letter
    let (w, h) = (2550u32, 3300u32);
    let pts: Vec<(f64, f64)> = (0..10_000)
        .map(|i| {
            let t = i as f64 / 10_000.0;
            (50.0 + t * 2400.0, 1650.0 + 600.0 * (t * 20.0 * std::f64::consts::TAU).sin())
        })
        .collect();
    let page = sized(vec![Shape { path: poly(&pts, false), paint: stroke(3.0, draw::Join::Miter, 10.0) }], w, h);
    report("letter sine n 10000 amp 600 periods 20 pen 3 miter10", &page, &[], w, h);
}

/// A run's glyph ids from the bundled Arial for `chars`, and the page fonts.
fn arial(chars: &[u16]) -> (Vec<draw::PageFont>, Vec<draw::Glyph>) {
    let mut f = font(1, "Arial");
    put32(&mut f, 12, (-800i32) as u32);
    let mut t = text_out(chars, None, 0);
    put32(&mut t, 36, 400);
    put32(&mut t, 40, 1600);
    let page = list(&[f, word(SELECT, 1), word(18, 1), t], Turn::None);
    let text = page.drawings.iter().flat_map(|d| d.texts.iter()).next().unwrap().clone();
    (page.fonts.clone(), text.glyphs)
}

#[test]
#[ignore]
fn probe_glyphs() {
    let chars: Vec<u16> = "g@SOBW&%8e".encode_utf16().collect();
    let (fonts, glyphs) = arial(&chars);
    println!("glyphs {:?}", glyphs.iter().map(|g| g.id).collect::<Vec<_>>());
    for (size, runs) in [(1.0f32, 60usize), (4.0, 60), (12.0, 60), (40.0, 20), (150.0, 2)] {
        let mut page = sized(vec![], W, H);
        let line = size as f64 * 1.3 + 1.0;
        let per_line = ((W as f64 - 20.0) / (size as f64 * 0.7)) as usize;
        let mut texts = vec![];
        for r in 0..runs {
            let gl: Vec<draw::Glyph> = (0..16_383usize.min(per_line * 40))
                .map(|i| draw::Glyph { advance: size * 0.7, ..glyphs[i % glyphs.len()] })
                .collect();
            texts.push(draw::Text {
                font: 0,
                color: Rgb { r: 0, g: 0, b: 0 },
                size,
                origin: pt(10.0, 10.0 + size as f64 + (r as f64 * line) % (H as f64 - 2.0 * size as f64 - 20.0)),
                axes: None,
                glyphs: gl,
            });
        }
        page.fonts = fonts.clone();
        page.drawings[0].texts = texts;
        report(&format!("glyphs size {size} runs {runs}"), &page, &[], W, H);
        report(&format!("glyphs size {size} runs {runs} masked"), &masked(page, W, H), &[], W, H);
    }
}

fn big_tile(emf: &mut Vec<u8>, side: u32) -> Box<draw::Tile> {
    let table = vec![Rgb { r: 255, g: 0, b: 0 }, Rgb { r: 0, g: 0, b: 255 }];
    let stride = (side as usize).div_ceil(32) * 4;
    let cell = push_dib(emf, (side, side), true, stride, draw::Pixels::Indexed { bits: 1, table }, |y| {
        (0..stride).map(|i| (y as u8).wrapping_mul(37) ^ (i as u8).wrapping_mul(91)).collect()
    });
    Box::new(draw::Tile { cell, origin: pt(0.0, 0.0) })
}

#[test]
#[ignore]
fn probe_patterns() {
    let whole = |p: Paint| Shape { path: poly(&[(0.0, 0.0), (W as f64, 0.0), (W as f64, H as f64), (0.0, H as f64)], true), paint: p };
    for side in [3u32, 64, 1024] {
        let mut emf = vec![];
        let t = if side == 3 { tile(&mut emf, pt(0.0, 0.0)) } else { big_tile(&mut emf, side) };
        let page = sized(vec![whole(Paint::Pattern(t.clone(), Rule::NonZero)), whole(Paint::Pattern(t.clone(), Rule::NonZero))], W, H);
        report(&format!("pattern cell {side} two whole-page"), &page, &emf, W, H);
        report(&format!("pattern cell {side} two whole-page masked"), &masked(page.clone(), W, H), &emf, W, H);
        // quarter turn: page matrix turned, output swapped
        let mut turned = page.clone();
        turned.matrix = [0.0, 1.0, -1.0, 0.0, H as f32, 0.0];
        report(&format!("pattern cell {side} two whole-page turned"), &turned, &emf, H, W);
        // tilted figure: a big diamond (partial pixels along its edges)
        let dia = Shape { path: poly(&[(W as f64 / 2.0, 0.0), (W as f64, H as f64 / 2.0), (W as f64 / 2.0, H as f64), (0.0, H as f64 / 2.0)], true), paint: Paint::Pattern(t.clone(), Rule::NonZero) };
        report(&format!("pattern cell {side} 4 diamonds masked"), &masked(sized(vec![dia.clone(), dia.clone(), dia.clone(), dia], W, H), W, H), &emf, W, H);
        // many thin slivers: every row its own half-pixel high sliver (all partly covered)
        let slivers: Vec<Shape> = (0..H).map(|y| Shape { path: poly(&[(0.0, y as f64 + 0.25), (W as f64, y as f64 + 0.25), (W as f64, y as f64 + 0.75), (0.0, y as f64 + 0.75)], true), paint: Paint::Pattern(t.clone(), Rule::NonZero) }).collect();
        report(&format!("pattern cell {side} slivers masked"), &masked(sized(slivers.clone(), W, H), W, H), &emf, W, H);
        report(&format!("pattern cell {side} slivers"), &sized(slivers, W, H), &emf, W, H);
    }
}

#[test]
#[ignore]
fn probe_pictures() {
    for (side, how) in [(8u32, draw::How::Image), (4096, draw::How::Image), (4096, draw::How::Multiply)] {
        let mut emf = vec![];
        let stride = (side as usize * 3).div_ceil(4) * 4;
        let src = push_dib(&mut emf, (side, side), true, stride, draw::Pixels::Bgr24, |y| {
            (0..stride).map(|i| (y as u8).wrapping_mul(37) ^ (i as u8).wrapping_mul(91)).collect()
        });
        for (name, place) in [
            ("straight", [W as f32, 0.0, 0.0, H as f32, 0.0, 0.0]),
            // rotated 90 degrees inside the page: source rows run down the page
            ("rot90", [0.0, H as f32, -(W as f32), 0.0, W as f32, 0.0]),
            // rotated 45 degrees, scaled to cover the page
            ("rot45", [8000.0, 8000.0, -8000.0, 8000.0, 4600.0, -4800.0]),
        ] {
            let picture = draw::Picture { source: src.clone(), how: how.clone(), place, area: [0, 0, 1, 1] };
            for masked_too in [false, true] {
                let mut page = sized(vec![], W, H);
                page.drawings = (0..2)
                    .map(|_| Drawing { record: 81, clip: 0, shapes: vec![], picture: Some(Box::new(picture.clone())), texts: vec![] })
                    .collect();
                let page = if masked_too { masked(page, W, H) } else { page };
                report(&format!("picture {side} {how:?} {name} x2 masked {masked_too}"), &page, &emf, W, H);
            }
        }
    }
}

#[test]
#[ignore]
fn probe_offpage() {
    // 333,333 triangles in the left margin (off the output, inside MARGIN): only their points charged
    for (w, h) in [(W, H), (2550u32, 3300u32), (8000, 8000)] {
        let shapes: Vec<Shape> = (0..333_333)
            .map(|i| {
                let y = (i % (h as usize - 10)) as f64;
                Shape { path: poly(&[(-500.0, y), (-499.0, y + 0.4), (-499.8, y + 1.0)], true), paint: grey() }
            })
            .collect();
        report(&format!("333k triangles in the margin {w}x{h}"), &sized(shapes, w, h), &[], w, h);
    }
}

fn dots_page(ch: &str, size: f32, glyphs_total: usize, offpage: bool, w: u32, h: u32) -> draw::Page {
    let chars: Vec<u16> = ch.encode_utf16().collect();
    let (fonts, glyphs) = arial(&chars);
    let mut page = sized(vec![], w, h);
    page.fonts = fonts;
    let runs = glyphs_total.div_ceil(16_383);
    let adv = size * 0.7 + 0.5;
    let per_row = ((w as f32 - 20.0) / adv) as usize;
    let mut texts = vec![];
    for r in 0..runs {
        let n = 16_383.min(glyphs_total - r * 16_383);
        // a run wraps nowhere: lay each run along its own row, as many rows as fit
        let gl: Vec<draw::Glyph> = (0..n).map(|i| draw::Glyph { advance: adv, ..glyphs[i % glyphs.len()] }).collect();
        let y = 10.0 + size as f64 + ((r * 3) as f64 * (size as f64 + 2.0)) % (h as f64 - 2.0 * size as f64 - 20.0);
        let x = if offpage { -1000.0 + (r % 50) as f64 } else { 10.0 };
        let _ = per_row;
        texts.push(draw::Text { font: 0, color: Rgb { r: 0, g: 0, b: 0 }, size, origin: pt(x, y), axes: None, glyphs: gl });
    }
    page.drawings[0].texts = texts;
    page
}

#[test]
#[ignore]
fn probe_dots() {
    let (fonts, glyphs) = arial(&".lI-".encode_utf16().collect::<Vec<_>>());
    println!("ids {:?}", glyphs.iter().map(|g| g.id).collect::<Vec<_>>());
    for (ch, size, n) in [(".", 1.0f32, 1_000_000usize), (".", 4.0, 1_000_000), ("l", 4.0, 1_000_000), ("-", 2.0, 1_000_000)] {
        let page = dots_page(ch, size, n, false, W, H);
        report(&format!("{n} '{ch}' glyphs size {size} on page"), &page, &[], W, H);
        report(&format!("{n} '{ch}' glyphs size {size} on page masked"), &masked(page, W, H), &[], W, H);
    }
    // a run along the row runs off the right of the page: 16,383 glyphs * adv; keep the advance tiny
    let page = dots_page(".", 1.0, 1_000_000, true, W, H);
    report("1M '.' size 1 runs starting in the left margin", &page, &[], W, H);
    let page = dots_page(".", 1.0, 1_000_000, false, 2550, 3300);
    report("1M '.' size 1 on 2550x3300", &page, &[], 2550, 3300);
}

#[test]
#[ignore]
fn probe_decode() {
    // the cell or the source decoded at each use, charged 1 a pixel; the box tiny
    let small = |p: Paint, i: usize| Shape { path: poly(&[(10.0 + (i % 4000) as f64 * 2.0, 10.0 + (i / 4000) as f64 * 3.0), (11.5 + (i % 4000) as f64 * 2.0, 10.0 + (i / 4000) as f64 * 3.0), (11.5 + (i % 4000) as f64 * 2.0, 11.5 + (i / 4000) as f64 * 3.0)], true), paint: p };
    for side in [64u32, 1024] {
        let mut emf = vec![];
        let t = big_tile(&mut emf, side);
        let n = 2000;
        let shapes = (0..n).map(|i| small(Paint::Pattern(t.clone(), Rule::NonZero), i)).collect();
        report(&format!("{n} tiny pattern fills, cell {side}"), &sized(shapes, W, H), &emf, W, H);
    }
    for (side, px, name) in [(4096u32, draw::Pixels::Bgr24, "24bpp"), (4096, draw::Pixels::Indexed { bits: 1, table: vec![Rgb { r: 0, g: 0, b: 0 }, Rgb { r: 255, g: 255, b: 255 }] }, "1bpp"), (4096, draw::Pixels::Indexed { bits: 8, table: (0..256).map(|v| Rgb { r: v as u8, g: 0, b: 0 }).collect() }, "8bpp")] {
        let mut emf = vec![];
        let bits = match &px { draw::Pixels::Bgr24 => 24, draw::Pixels::Indexed { bits, .. } => *bits as usize, _ => 32 };
        let stride = (side as usize * bits).div_ceil(32) * 4;
        let src = push_dib(&mut emf, (side, side), true, stride, px, |y| (0..stride).map(|i| (y as u8).wrapping_mul(37) ^ (i as u8).wrapping_mul(91)).collect());
        let picture = draw::Picture { source: src, how: draw::How::Image, place: [2.0, 0.0, 0.0, 2.0, 10.0, 10.0], area: [0, 0, 1, 1] };
        let mut page = sized(vec![], W, H);
        let n = 60;
        page.drawings = (0..n).map(|_| Drawing { record: 81, clip: 0, shapes: vec![], picture: Some(Box::new(picture.clone())), texts: vec![] }).collect();
        report(&format!("{n} pictures {side}^2 {name} into 2x2"), &page, &emf, W, H);
    }
}

//! F3 (mdi-68, N1): tiny-skia's fixed cost per call, apart from its per-pixel cost. Not built: copy
//! it to `tests/probe_fixed.rs` of a scratch copy of the tree and run
//! `cargo test --release --test probe_fixed -- --ignored --nocapture --test-threads 1`.
#![allow(clippy::all, unused)]
use std::hint::black_box;
use std::time::Instant;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, PathStroker, Pixmap, Stroke,
    Transform,
};

const SIZES: [(u32, u32); 5] = [(9, 11), (612, 792), (2550, 3300), (8191, 8191), (9214, 13018)];

fn tri(x: f32, y: f32, s: f32) -> Path {
    let mut b = PathBuilder::new();
    b.move_to(x, y);
    b.line_to(x + s, y + 0.4 * s);
    b.line_to(x + 0.2 * s, y + s);
    b.close();
    b.finish().unwrap()
}

/// A closed polygon of `n` points within a 1 x 1 px box at (x, y): its per-point cost.
fn tiny_poly(x: f32, y: f32, n: usize) -> Path {
    let mut b = PathBuilder::new();
    for i in 0..n {
        let t = i as f32 / n as f32 * std::f32::consts::TAU;
        let (px, py) = (x + 0.5 + 0.45 * t.cos(), y + 0.5 + 0.45 * t.sin());
        if i == 0 {
            b.move_to(px, py)
        } else {
            b.line_to(px, py)
        }
    }
    b.close();
    b.finish().unwrap()
}

fn paint() -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(9, 9, 9, 255);
    p.anti_alias = true;
    p
}

fn ns(n: usize, f: impl FnMut(usize)) -> f64 {
    let mut f = f;
    for i in 0..n / 10 {
        f(i);
    }
    let t = Instant::now();
    for i in 0..n {
        f(i);
    }
    t.elapsed().as_secs_f64() * 1e9 / n as f64
}

#[test]
#[ignore]
fn fixed_costs() {
    // A non-identity transform, as `render` uses (device to output): the path is cloned and mapped.
    let scale = Transform::from_row(0.5, 0.0, 0.0, 0.5, 0.0, 0.0);
    for (w, h) in SIZES {
        let mut pm = Pixmap::new(w, h).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        let mut mask = Mask::new(w, h).unwrap();
        mask.fill_path(&tri(0.0, 0.0, w as f32 * 4.0), FillRule::Winding, true, Transform::identity());
        let p = paint();
        let n = 200_000;
        let cols = (w as usize - 1).max(1);
        let rows = (h as usize - 1).max(1);
        let at = |i: usize| (0.2 + (i % cols) as f32, 0.2 + ((i / cols) % rows) as f32);
        let paths: Vec<Path> = (0..4096).map(|i| { let (x, y) = at(i * 7); tri(x, y, 0.5) }).collect();
        let dpaths: Vec<Path> = (0..4096).map(|i| { let (x, y) = at(i * 7); tri(2.0 * x, 2.0 * y, 1.0) }).collect();
        let fill = ns(n, |i| pm.fill_path(&paths[i % 4096], &p, FillRule::Winding, Transform::identity(), None));
        let fill_t = ns(n, |i| pm.fill_path(&dpaths[i % 4096], &p, FillRule::Winding, scale, None));
        let fill_m = ns(n, |i| pm.fill_path(&paths[i % 4096], &p, FillRule::Winding, Transform::identity(), Some(&mask)));
        let margin: Vec<Path> = (0..4096).map(|i| tri(-500.0, (i % rows) as f32, 1.0)).collect();
        let off = ns(n, |i| pm.fill_path(&margin[i % 4096], &p, FillRule::Winding, Transform::identity(), None));
        let mut m2 = Mask::new(w, h).unwrap();
        let mfill = ns(n, |i| m2.fill_path(&paths[i % 4096], FillRule::Winding, true, Transform::identity()));
        // per point: a 1 px polygon of 1,000 points against one of 3
        let big: Vec<Path> = (0..64).map(|i| { let (x, y) = at(i * 7); tiny_poly(x, y, 1000) }).collect();
        let fill_1k = ns(n / 20, |i| pm.fill_path(&big[i % 64], &p, FillRule::Winding, Transform::identity(), None));
        let mfill_1k = ns(n / 20, |i| m2.fill_path(&big[i % 64], FillRule::Winding, true, Transform::identity()));
        // a 2-point stroke, pen 1: the stroker, then its outline filled
        let lines: Vec<Path> = (0..4096)
            .map(|i| {
                let (x, y) = at(i * 7);
                let mut b = PathBuilder::new();
                b.move_to(x, y);
                b.line_to(x + 0.5, y + 0.3);
                b.finish().unwrap()
            })
            .collect();
        let st = Stroke { width: 1.0, line_cap: LineCap::Butt, line_join: LineJoin::Miter, miter_limit: 10.0, dash: None };
        let stroke_only = ns(n, |i| { black_box(lines[i % 4096].stroke(&st, 1.0)); });
        let stroke_fill = ns(n, |i| {
            if let Some(o) = lines[i % 4096].stroke(&st, 1.0) {
                pm.fill_path(&o, &p, FillRule::Winding, Transform::identity(), None);
            }
        });
        let clone = ns(n, |i| { black_box(paths[i % 4096].clone()); });
        println!(
            "FIXED {w}x{h}: fill {fill:.0} ns, fill under a transform {fill_t:.0}, masked {fill_m:.0}, in the margin {off:.0}, \
             mask fill {mfill:.0}; 1,000-point 1 px polygon fill {fill_1k:.0} ({:.2} ns a point over the triangle), mask {mfill_1k:.0} ({:.2}); \
             2-point stroke: stroker {stroke_only:.0}, stroker + fill {stroke_fill:.0}; path clone {clone:.0}",
            (fill_1k - fill) / 997.0,
            (mfill_1k - mfill) / 997.0,
        );
    }
}

/// Our own work a point, apart from tiny-skia's fill: the list's path to tiny-skia's, the walk,
/// the cut (a 10,000-point zig-zag wholly right of a 9 x 11 box, so the cut leaves nothing).
#[test]
#[ignore]
fn own_work_a_point() {
    use mdi_convert::draw::{Path as LPath, Pt, Segment};
    use mdi_convert::render::cut::{self, Affine};
    use mdi_convert::render::vector::tiny_path;
    let k = 10_000;
    let segs: Vec<Segment> = (0..k)
        .map(|j| {
            let p = Pt { x: 10.0 + 40.0 * j as f32 / k as f32, y: 0.5 + (j % 2) as f32 * 10.0 };
            if j == 0 { Segment::MoveTo(p) } else { Segment::LineTo(p) }
        })
        .chain([Segment::Close])
        .collect();
    let lp = LPath(segs);
    let id = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let tp = tiny_path(&lp).unwrap().unwrap();
    let a = ns(200, |_| { black_box(tiny_path(black_box(&lp)).unwrap()); }) / k as f64;
    let b = ns(200, |_| { black_box(cut::walked(black_box(&tp), id)); }) / k as f64;
    let c = ns(200, |_| { black_box(cut::cut(black_box(&tp), id, [0.0, 0.0, 9.0, 11.0]).unwrap()); }) / k as f64;
    let d = ns(200, |_| { black_box(tp.bounds()); black_box(lp.extent()); }) / k as f64;
    println!("OWN a point: tiny_path {a:.2} ns, walked {b:.2}, cut (nothing left) {c:.2}, bounds + extent {d:.2}");
}

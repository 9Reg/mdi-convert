//! `render` of a picture page with a real marks tag (spec 0001 §4.2, mdi-65 S3): a tag of stroke,
//! note and picture nodes, made by the tests' encoders, through `render::render` end to end. At the
//! page's own dpi the marks are on the page's own pixels where §13 puts them; at another dpi the
//! page with its marks is averaged (S1's average), not drawn again at that dpi. No real data.

mod common;
mod enc;
#[path = "common/png_read.rs"]
mod png_read;

use common::{Entry, PageSpec, build_tiff};
use enc::marks::{
    HIGHLIGHTER, NodeXml, PEN, isf, jpeg_bytes, note_bytes, rect, scale, segment, stroke_tags,
    tag_of_xml,
};
use enc::{Img, g4};
use mdi_convert::marks::jpeg;
use mdi_convert::render::scale::{Enlarge, Scaler};
use mdi_convert::render::{RenderOptions, Rendered, render};
use png_read::decode_checked;

const W: usize = 200;

fn sized(w: usize, h: usize, dpi: [u32; 2], nodes: &[NodeXml]) -> Vec<u8> {
    eprintln!("XML {} bytes, {} nodes", segment(nodes).len(), nodes.len());
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&Img::new(w, h)).0;
    let page = page
        .set(Entry::rational(282, dpi[0], 1))
        .set(Entry::rational(283, dpi[1], 1))
        .add(Entry::bytes(37686, 7, &tag_of_xml(&segment(nodes))));
    build_tiff(&[page]).bytes
}

fn png(file: &[u8], dpi: u32) -> png_read::Decoded {
    let options = RenderOptions { page: 1, dpi, search: None };
    match render(file, options).expect("no bug") {
        Rendered::Png(bytes) => decode_checked(&bytes),
        other => panic!("not a PNG: {other:?}"),
    }
}

fn timed(label: &str, file: &[u8], blank: &png_read::Decoded) -> f64 {
    let start = std::time::Instant::now();
    let p = png(file, 300);
    let took = start.elapsed().as_secs_f64();
    eprintln!("PROBE {label}: {took:.3} s, drawn {} (file {} bytes)", p.rows != blank.rows, file.len());
    took
}

/// px to HIMETRIC at 300 dpi.
fn hm(px: i64) -> i64 {
    px * 2540 / 300
}

/// A U: down the left edge, under the page, up the right edge: two thin lines on the page.
fn u_stroke(attrs: &[(u64, u64)], w: i64, h: i64) -> NodeXml {
    let below = hm(h) + 20_000;
    let xs = [hm(1), hm(1), hm(w - 2), hm(w - 2)];
    let ys = [0, below, below, 0];
    NodeXml::ink(&isf(&stroke_tags(attrs, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
}

/// One vertical line at the left only (the same charge a line, a narrow span).
fn i_stroke(attrs: &[(u64, u64)], h: i64) -> NodeXml {
    let below = hm(h) + 20_000;
    let xs = [hm(1), hm(1)];
    let ys = [0, below];
    NodeXml::ink(&isf(&stroke_tags(attrs, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
}

fn env(name: &str, d: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

#[test]
fn probe_wide_spans() {
    let (w, h) = (env("PW", 20000), env("PH", 6000));
    let n = env("PN", 300);
    let blank = png(&sized(w, h, [300, 300], &[]), 300);
    for (name, attrs) in [("highlighter", &HIGHLIGHTER[..])] {
        let us: Vec<NodeXml> = (0..n).map(|_| u_stroke(attrs, w as i64, h as i64)).collect();
        let is: Vec<NodeXml> = (0..2 * n).map(|_| i_stroke(attrs, h as i64)).collect();
        timed(&format!("{name} {w}x{h} {n} U strokes"), &sized(w, h, [300, 300], &us), &blank);
        timed(&format!("{name} {w}x{h} {} I strokes", 2 * n), &sized(w, h, [300, 300], &is), &blank);
    }
}

/// One point on the page at the far right, then `n` points zigzagging down the page at x
/// HIMETRIC (off it to the left).
fn zig(attrs: &[(u64, u64)], n: usize, x: i64, w: i64, h: i64) -> NodeXml {
    let mut xs = vec![hm(w - 5)];
    let mut ys = vec![hm(h / 2)];
    for i in 0..n {
        xs.push(x);
        ys.push(if i % 2 == 0 { 0 } else { hm(h) });
    }
    NodeXml::ink(&isf(&stroke_tags(attrs, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
}

#[test]
fn probe_looks() {
    let (w, h) = (env("PW", 2550), env("PH", 3300));
    let n = env("PN", 100_000);
    let blank = png(&sized(w, h, [300, 300], &[]), 300);
    for (name, attrs) in [("highlighter", &HIGHLIGHTER[..]), ("pen", &PEN[..])] {
        timed(&format!("{name} {w}x{h} zig 1"), &sized(w, h, [300, 300], &[zig(attrs, 1, -5000, w as i64, h as i64)]), &blank);
        timed(&format!("{name} {w}x{h} zig {n}"), &sized(w, h, [300, 300], &[zig(attrs, n, -5000, w as i64, h as i64)]), &blank);
    }
}

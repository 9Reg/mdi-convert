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
const H: usize = 160;
const BASELINE: &[u8] = include_bytes!("data/jpeg/baseline.jpg");
const WHITE: [u8; 3] = [255; 3];

/// The nodes: a note, a picture, a highlighter, a pen. Boxes in 1/1000 inch.
fn nodes() -> Vec<NodeXml> {
    let mut note = NodeXml::note(&note_bytes(0x0000_80ff, 255, b""));
    note.bounds = rect(100, 100, 200, 200);
    note.hosted = note.bounds.clone();
    let mut picture = NodeXml::picture(BASELINE);
    picture.bounds = rect(500, 100, 160, 107);
    picture.hosted = picture.bounds.clone();
    let highlighter = NodeXml::ink(&isf(&stroke_tags(
        &HIGHLIGHTER,
        [1.0, 1.0, 0.0, 0.0],
        &[100, 500],
        &[1000, 1000],
        5,
    )));
    let pen = NodeXml::ink(&isf(&stroke_tags(
        &PEN,
        [1.0, 1.0, 0.0, 0.0],
        &[800],
        &[1100],
        5,
    )));
    vec![note, picture, highlighter, pen]
}

/// A paper page of `W` x `H` at `dpi` across and down with the marks tag of `nodes`.
fn file(dpi: [u32; 2], nodes: &[NodeXml]) -> Vec<u8> {
    sized(W, H, dpi, nodes)
}

/// A paper page of `w` x `h` pixels, as [`file`].
fn sized(w: usize, h: usize, dpi: [u32; 2], nodes: &[NodeXml]) -> Vec<u8> {
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&Img::new(w, h)).0;
    let page = page
        .set(Entry::rational(282, dpi[0], 1))
        .set(Entry::rational(283, dpi[1], 1))
        .add(Entry::bytes(37686, 7, &tag_of_xml(&segment(nodes))));
    build_tiff(&[page]).bytes
}

fn png(file: &[u8], dpi: u32) -> png_read::Decoded {
    let options = RenderOptions {
        page: 1,
        dpi,
        search: None,
    };
    match render(file, options).expect("no bug") {
        Rendered::Png(bytes) => decode_checked(&bytes),
        other => panic!("not a PNG: {other:?}"),
    }
}

fn at(p: &png_read::Decoded, x: usize, y: usize) -> [u8; 3] {
    let i = (y * p.width + x) * 3;
    [p.rows[i], p.rows[i + 1], p.rows[i + 2]]
}

/// The nearest sample of §13.7 for target `q` of `n`, from `big` (an enlarged axis).
fn nearest(q: usize, n: usize, big: usize) -> usize {
    (2 * q + 1) * big / (2 * n)
}

#[test]
fn at_the_pages_own_dpi_each_mark_is_on_the_pages_own_pixels() {
    let page = png(&file([300, 300], &nodes()), 300);
    assert_eq!((page.width, page.height), (W, H));
    assert_eq!(page.kinds_text(), "IHDR sRGB IDAT IEND");
    // The note: 100 to 300 thousandths is pixels 30 to 90, opaque (opacity 255): its colour.
    for y in 0..H {
        for x in 0..W {
            let inside = (30..90).contains(&x) && (30..90).contains(&y);
            if inside {
                assert_eq!(at(&page, x, y), [255, 128, 0], "note ({x}, {y})");
            }
        }
    }
    // The picture: 500 to 660 by 100 to 207 is 150 to 198 by 30 to 62 (48 x 32 from 24 x 16, so
    // enlarged: the nearest sample).
    let header = jpeg::read_header(BASELINE).unwrap();
    let rgb = jpeg::decode(BASELINE, &header).unwrap();
    for y in 0..32 {
        for x in 0..48 {
            let at_src = (nearest(y, 32, 16) * 24 + nearest(x, 48, 24)) * 3;
            assert_eq!(
                at(&page, 150 + x, 30 + y),
                rgb[at_src..at_src + 3],
                "picture ({x}, {y})"
            );
        }
    }
    // The highlighter, yellow (red and green kept, blue 0) over paper: its two tips are columns 11
    // and 59, rows 108 to 127, and the hull between.
    assert_eq!(at(&page, 11, 118), [255, 255, 0]);
    assert_eq!(at(&page, 30, 108), [255, 255, 0]);
    assert_eq!(at(&page, 59, 127), [255, 255, 0]);
    for (x, y) in [(10, 118), (60, 118), (30, 107), (30, 128)] {
        assert_eq!(at(&page, x, y), WHITE, "outside the highlighter ({x}, {y})");
    }
    // The pen, 15 HIMETRIC (1.8 pixels) about (94.99, 130.42): touched, red over paper.
    let [r, g, b] = at(&page, 94, 130);
    assert!(r == 255 && g < 255 && g == b, "{r} {g} {b}");
    // Nothing else is touched: every other pixel is paper.
    for y in 0..H {
        for x in 0..W {
            let marked = ((30..90).contains(&x) && (30..90).contains(&y))
                || ((150..198).contains(&x) && (30..62).contains(&y))
                || ((11..60).contains(&x) && (108..128).contains(&y))
                || ((93..97).contains(&x) && (128..133).contains(&y));
            if !marked {
                assert_eq!(at(&page, x, y), WHITE, "paper ({x}, {y})");
            }
        }
    }
}

/// S1's average of `rgb` (`w` x `h`) to `ow` x `oh`.
fn averaged(w: usize, h: usize, rgb: &[u8], ow: usize, oh: usize) -> Vec<u8> {
    let mut s = Scaler::new(w as u32, h as u32, ow as u32, oh as u32, Enlarge::Average).unwrap();
    let mut out = Vec::new();
    for row in rgb.chunks_exact(3 * w) {
        if s.rows_left() == 0 {
            break;
        }
        s.push_row(row).unwrap();
        while let Some(r) = s.next_row() {
            out.extend_from_slice(r);
        }
    }
    assert_eq!(out.len(), 3 * ow * oh);
    out
}

#[test]
fn at_another_dpi_the_marked_page_is_averaged_not_drawn_again() {
    let bytes = file([300, 300], &nodes());
    let own = png(&bytes, 300);
    for dpi in [150, 100, 299, 450, 600] {
        let got = png(&bytes, dpi);
        let (ow, oh) = (
            (W as f64 * f64::from(dpi) / 300.0).round() as usize,
            (H as f64 * f64::from(dpi) / 300.0).round() as usize,
        );
        assert_eq!((got.width, got.height), (ow, oh), "at {dpi}");
        assert_eq!(got.rows, averaged(W, H, &own.rows, ow, oh), "at {dpi}");
    }
}

#[test]
fn a_pen_is_an_ellipse_where_the_across_and_down_dpi_differ() {
    // One pen dot (15 HIMETRIC) at 1200 dpi across and 600 down: 7.1 pixels across and 3.5 down on
    // the page's own pixels, about (47.7, 23.9); rendered at 1200 dpi the rows are doubled. A circle
    // at 1200 both ways, for the control.
    let dot = |dpi: [u32; 2]| {
        let pen = NodeXml::ink(&isf(&stroke_tags(
            &PEN,
            [1.0, 1.0, 0.0, 0.0],
            &[100],
            &[100],
            5,
        )));
        let page = png(&sized(100, 100, dpi, &[pen]), 1200);
        let (mut left, mut right, mut top, mut bottom) = (usize::MAX, 0, usize::MAX, 0);
        for y in 0..page.height {
            for x in 0..page.width {
                if at(&page, x, y) != WHITE {
                    left = left.min(x);
                    right = right.max(x);
                    top = top.min(y);
                    bottom = bottom.max(y);
                }
            }
        }
        (page.height, right - left + 1, bottom - top + 1)
    };
    let (rows, across, down) = dot([1200, 600]);
    assert_eq!(rows, 200);
    assert!((7..=9).contains(&across), "{across} across");
    // 3.5 pixels down, doubled by the enlargement (an average adds up to a row at each edge).
    assert!((6..=10).contains(&down), "{down} down");
    let (rows, across, down) = dot([1200, 1200]);
    assert_eq!(rows, 100);
    assert!((7..=9).contains(&across), "{across} across");
    assert!((7..=9).contains(&down), "{down} down");
}

#[test]
fn a_picture_that_does_not_read_is_left_out_and_the_page_still_renders() {
    let mut bad = NodeXml::picture(&jpeg_bytes());
    bad.bounds = rect(500, 100, 160, 107);
    bad.hosted = bad.bounds.clone();
    let note = nodes().remove(0);
    let page = png(&file([300, 300], &[bad, note]), 300);
    assert_eq!(at(&page, 160, 40), WHITE);
    assert_eq!(at(&page, 40, 40), [255, 128, 0]);
}

/// A pen stroke: one point on the page at (1000, 1000) HIMETRIC, then `n` points at `x` zigzagging
/// from the top of a page `h` pixels high at 300 dpi to its bottom (review A, MAJOR 4).
fn zigzag(n: usize, x: i64, h: usize) -> NodeXml {
    zigzag_of(&PEN, n, x, h)
}

/// [`zigzag`] with the tool of `attrs`.
fn zigzag_of(attrs: &[(u64, u64)], n: usize, x: i64, h: usize) -> NodeXml {
    let bottom = h as i64 * 2540 / 300;
    let mut xs = vec![1000i64];
    let mut ys = vec![1000i64];
    for i in 0..n {
        xs.push(x);
        ys.push(if i % 2 == 0 { 0 } else { bottom });
    }
    NodeXml::ink(&isf(&stroke_tags(attrs, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
}

#[test]
fn a_stroke_s_segments_off_the_page_sideways_are_not_walked_row_by_row() {
    // 100,000 segments from the top to the bottom of a 3300-row page, all left of it: walked in
    // every band's rows they took about 30 s (release); skipped, they draw what one segment draws.
    let (w, h) = (400, 3300);
    let one = png(&sized(w, h, [300, 300], &[zigzag(1, -5000, h)]), 300);
    let start = std::time::Instant::now();
    let many = png(&sized(w, h, [300, 300], &[zigzag(100_000, -5000, h)]), 300);
    let took = start.elapsed().as_secs_f64();
    assert!(one.rows != png(&sized(w, h, [300, 300], &[]), 300).rows);
    assert!(many.rows == one.rows);
    assert!(took < 10.0, "{took:.2} s");
}

#[test]
fn a_pen_segment_a_pixel_off_the_page_is_charged_the_rows_its_bands_walk() {
    // At x = -15 HIMETRIC the pen's box ends at column 0 (no pixel on the page: the footprint
    // charges it nothing) but a pixel wider it reaches column 0, so its rows are walked: each is
    // charged its wider box on the page, about 3,300 px. 10,000 of them pass the page's 16 x cap
    // (21,120,000), and the stroke is left out; 2 do not.
    let (w, h) = (400, 3300);
    let blank = png(&sized(w, h, [300, 300], &[]), 300);
    let few = png(&sized(w, h, [300, 300], &[zigzag(2, -15, h)]), 300);
    let many = png(&sized(w, h, [300, 300], &[zigzag(10_000, -15, h)]), 300);
    assert!(few.rows != blank.rows);
    assert!(many.rows == blank.rows);
}

#[test]
fn a_stroke_is_charged_each_segment_once_a_band() {
    // A 30 x 30 page's cap is 14,400: a stroke from (6, 6) px of 7,000 segments, all but its first
    // far off the page, is charged its first segment's pixels at the pen's 192 (about 11,000) and
    // 7,000 looks in its one band, and left out; one of 100 is drawn.
    let stroke = |n: usize| {
        let (mut xs, mut ys) = (vec![50i64], vec![50i64]);
        for i in 0..n {
            xs.push(-5000);
            ys.push(if i % 2 == 0 { 0 } else { 170 });
        }
        NodeXml::ink(&isf(&stroke_tags(&PEN, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
    };
    let blank = png(&sized(30, 30, [300, 300], &[]), 300);
    let few = png(&sized(30, 30, [300, 300], &[stroke(100)]), 300);
    let many = png(&sized(30, 30, [300, 300], &[stroke(7_000)]), 300);
    assert!(few.rows != blank.rows);
    assert!(many.rows == blank.rows);
}

#[test]
fn a_glyph_is_charged_its_outline_s_box_on_the_page_where_its_em_square_is_off_it() {
    // Notes of one "g" scaled 200 x: the em square (7,500 px) ends just above the page, the g's
    // tail hangs on it (review A, MAJOR 3). Charged by the box with more pixels before the cut, each
    // was 0 px; by the more pixels after it, its tail's box on the page (the g's ink starts some
    // 480 px in, so about 830,000 of the page's 1,020,000), so 40 pass the 16 x cap (16,320,000)
    // and the pen after them is left out.
    let (w, h) = (2550, 400);
    let note = || {
        let mut n = NodeXml::note(&note_bytes(0x0000_ffff, 0, b"{\\rtf1 g}"));
        n.hosted = rect(0, 0, 1000, 400);
        n.transform = Some(scale("200", "-6000", "200", "-25028"));
        n
    };
    let pen = NodeXml::ink(&isf(&stroke_tags(
        &PEN,
        [1.0, 1.0, 0.0, 0.0],
        &[500, 2000],
        &[2000, 2000],
        5,
    )));
    let notes: Vec<NodeXml> = (0..40).map(|_| note()).collect();
    let mut with_pen = notes.clone();
    with_pen.push(pen.clone());
    let inked = png(&sized(w, h, [300, 300], &notes[..1]), 300);
    let blank = png(&sized(w, h, [300, 300], &[]), 300);
    assert!(inked.rows != blank.rows, "the tail is on the page");
    assert!(png(&sized(w, h, [300, 300], &[pen]), 300).rows != blank.rows);
    let notes_only = png(&sized(w, h, [300, 300], &notes), 300);
    assert!(png(&sized(w, h, [300, 300], &with_pen), 300).rows == notes_only.rows);
}

/// A stroke at 300 dpi through `xs`, `ys` in pixels (HIMETRIC rounded down).
fn px_stroke(attrs: &[(u64, u64)], xs: &[i64], ys: &[i64]) -> NodeXml {
    let hm = |v: &i64| v * 2540 / 300;
    let xs: Vec<i64> = xs.iter().map(hm).collect();
    let ys: Vec<i64> = ys.iter().map(hm).collect();
    NodeXml::ink(&isf(&stroke_tags(attrs, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
}

#[test]
// Its 4 s limit is a release figure (the regression it guards took 8-10 s in release); a debug build
// takes 14-22 s for the fixed code. It runs under `cargo test --release` with no flag.
#[cfg_attr(
    debug_assertions,
    ignore = "a release-build time limit: run it with --release"
)]
fn a_stroke_s_compose_walks_the_pixels_it_set_not_the_span_between_them() {
    // A U: down column 1, along below the page (off it), up column w - 2. On the page it is two
    // thin lines a page apart, charged as two lines; composed row by row over each row's span it
    // walked the whole page a stroke (mdi-68, NEW MAJOR A: 1,000 highlighters 8.1 s, a pen 9.8 s,
    // release). Composed by the pixels set, it draws what its two lines draw, in their time.
    let (w, h) = (2550i64, 3300i64);
    let below = h + 2400;
    for (tool, attrs, n) in [
        ("highlighter", &HIGHLIGHTER[..], 2_000),
        ("pen", &PEN[..], 500),
    ] {
        let u = px_stroke(attrs, &[1, 1, w - 2, w - 2], &[0, below, below, 0]);
        let left = px_stroke(attrs, &[1, 1], &[0, below]);
        let right = px_stroke(attrs, &[w - 2, w - 2], &[below, 0]);
        let us: Vec<NodeXml> = (0..n).map(|_| u.clone()).collect();
        let lines: Vec<NodeXml> = (0..n).flat_map(|_| [left.clone(), right.clone()]).collect();
        let size = (w as usize, h as usize);
        let start = std::time::Instant::now();
        let drawn = png(&sized(size.0, size.1, [300, 300], &us), 300);
        let took = start.elapsed().as_secs_f64();
        let blank = png(&sized(size.0, size.1, [300, 300], &[]), 300);
        assert!(drawn.rows != blank.rows, "{tool}: the U is drawn");
        assert!(
            drawn.rows == png(&sized(size.0, size.1, [300, 300], &lines), 300).rows,
            "{tool}: the U draws its two lines"
        );
        assert!(took < 4.0, "{tool}: {took:.2} s");
    }
}

#[test]
fn a_highlighter_s_segments_off_the_page_sideways_are_not_walked_row_by_row() {
    // The highlighter's skip of a segment whose hull misses the band's columns (mdi-68, NEW
    // MINOR B): 200,000 segments from the top of a 3300-row page to its bottom, all left of it,
    // each filled row by row in the band without it (100,000 took 7.85 s, release); skipped, they
    // draw what one segment draws.
    let (w, h) = (400, 3300);
    let one = png(
        &sized(w, h, [300, 300], &[zigzag_of(&HIGHLIGHTER, 1, -5000, h)]),
        300,
    );
    let start = std::time::Instant::now();
    let many = png(
        &sized(
            w,
            h,
            [300, 300],
            &[zigzag_of(&HIGHLIGHTER, 200_000, -5000, h)],
        ),
        300,
    );
    let took = start.elapsed().as_secs_f64();
    assert!(one.rows != png(&sized(w, h, [300, 300], &[]), 300).rows);
    assert!(many.rows == one.rows);
    assert!(took < 5.0, "{took:.2} s");
}

#[test]
fn a_pen_s_pixels_are_charged_192_each() {
    // A pen's pixel costs about 80 to 95 ns where it runs down the page (mdi-68; 9Reg's ruling of
    // 2026-12-11), so each is charged 192. On a 400 x 3300 page (cap 21,120,000) a pen of 1,000
    // segments top to bottom at column 100 is charged about 9.9 M at 1 a pixel, under the cap, but
    // about 1.9 G at 192, so it is left out; 5 of them (about 9.5 M) are drawn.
    let (w, h) = (400, 3300);
    let pen = |n: usize| {
        let x = 100 * 2540 / 300;
        let bottom = h as i64 * 2540 / 300;
        let xs = vec![x; n + 1];
        let ys: Vec<i64> = (0..=n as i64).map(|i| (i % 2) * bottom).collect();
        NodeXml::ink(&isf(&stroke_tags(&PEN, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
    };
    let blank = png(&sized(w, h, [300, 300], &[]), 300);
    let few = png(&sized(w, h, [300, 300], &[pen(5)]), 300);
    let many = png(&sized(w, h, [300, 300], &[pen(1_000)]), 300);
    assert!(few.rows != blank.rows);
    assert!(many.rows == blank.rows);
}

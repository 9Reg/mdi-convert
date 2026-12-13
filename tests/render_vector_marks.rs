//! `render` of a vector page with a marks tag (spec 0001 §4.2, mdi-65 S6): made-up EMF records and a
//! made-up tag of stroke, note and picture nodes through `render::render` end to end. The marks are
//! drawn over the drawing by MDI-FORMAT §13's pixel rules at the output's dpi, where the PDF puts
//! them; a page whose marks draw nothing is the page without marks, byte for byte. No real data.

mod common;
mod enc;
#[path = "common/png_read.rs"]
mod png_read;

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{Emf, at, create_brush, polypolygon16, put32, strip, word};
use enc::marks::{
    HIGHLIGHTER, NodeXml, PEN, isf, jpeg_bytes, note_bytes, rect, scale, segment, stroke_tags,
    tag_of_xml,
};
use enc::{Img, g4};
use mdi_convert::marks::jpeg;
use mdi_convert::render::{RenderOptions, Rendered, render};
use png_read::decode_checked;

const SELECT: u32 = 37;
const NULL_PEN: u32 = 0x8000_0008;
/// The vector page: 600 x 400 device pixels at 300 dpi, so 144 x 96 points; at 150 dpi 300 x 200.
const DEVICE: [u32; 2] = [600, 400];
const OUT: [usize; 2] = [300, 200];
const BASELINE: &[u8] = include_bytes!("data/jpeg/baseline.jpg");
const WHITE: [u8; 3] = [255; 3];
const BLUE: [u8; 3] = [0, 0, 255];

/// A blue box of output pixels 200..260 x 100..160 at 150 dpi (device 400..520 x 200..320).
fn blue_box() -> Vec<Vec<u8>> {
    vec![
        create_brush(1, 0, 0x00FF_0000, 0),
        word(SELECT, 1),
        word(SELECT, NULL_PEN),
        polypolygon16(&[&[(400, 200), (520, 200), (520, 320), (400, 320)]]),
    ]
}

/// The nodes: an opaque note, a picture at its own size at 150 dpi (24 x 16 pixels), a highlighter,
/// a pen. Boxes in 1/1000 inch, points in HIMETRIC.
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

/// A highlighter across the blue box at output row 130 (150 dpi), from column 180 to 280.
fn across_the_box() -> NodeXml {
    let (x0, x1, y) = (180 * 2540 / 150, 280 * 2540 / 150, 130 * 2540 / 150);
    NodeXml::ink(&isf(&stroke_tags(
        &HIGHLIGHTER,
        [1.0, 1.0, 0.0, 0.0],
        &[x0, x1],
        &[y, y],
        5,
    )))
}

/// A one-page vector file of `records`, with the marks tag of `nodes` when given.
fn vector_file(records: &[Vec<u8>], nodes: Option<&[NodeXml]>) -> Vec<u8> {
    let mut emf = Emf::of(records).bytes();
    put32(&mut emf, at::DEVICE, DEVICE[0]);
    put32(&mut emf, at::DEVICE + 4, DEVICE[1]);
    let mut p = PageSpec::new(34719, DEVICE[0], DEVICE[1], 0).dpi(300, 300);
    p.strip = strip(&emf);
    if let Some(nodes) = nodes {
        p = p.add(Entry::bytes(37686, 7, &tag_of_xml(&segment(nodes))));
    }
    build_tiff(&[p]).bytes
}

/// A paper picture page of the output's pixels at 150 dpi with the marks tag of `nodes`.
fn paper_file(nodes: &[NodeXml]) -> Vec<u8> {
    let mut page = PageSpec::new(4, OUT[0] as u32, OUT[1] as u32, 0);
    page.strip = g4::encode(&Img::new(OUT[0], OUT[1])).0;
    let page = page
        .dpi(150, 150)
        .add(Entry::bytes(37686, 7, &tag_of_xml(&segment(nodes))));
    build_tiff(&[page]).bytes
}

fn png_bytes(file: &[u8], dpi: u32) -> Vec<u8> {
    let options = RenderOptions {
        page: 1,
        dpi,
        search: None,
    };
    match render(file, options).expect("no bug") {
        Rendered::Png(bytes) => bytes,
        other => panic!("not a PNG: {other:?}"),
    }
}

fn png(file: &[u8], dpi: u32) -> png_read::Decoded {
    decode_checked(&png_bytes(file, dpi))
}

fn at_px(p: &png_read::Decoded, x: usize, y: usize) -> [u8; 3] {
    let i = (y * p.width + x) * 3;
    [p.rows[i], p.rows[i + 1], p.rows[i + 2]]
}

fn in_box(x: usize, y: usize) -> bool {
    (200..260).contains(&x) && (100..160).contains(&y)
}

#[test]
fn a_vector_pages_marks_are_the_paper_pages_marks_at_the_same_dpi_over_its_drawing() {
    let page = png(&vector_file(&blue_box(), Some(&nodes())), 150);
    let paper = png(&paper_file(&nodes()), 150);
    assert_eq!((page.width, page.height), (OUT[0], OUT[1]));
    assert_eq!(page.kinds_text(), "IHDR sRGB IDAT IEND");
    // The note: 100 to 300 thousandths at 150 dpi is pixels 15 to 45, its colour.
    for y in 15..45 {
        for x in 15..45 {
            assert_eq!(at_px(&page, x, y), [255, 128, 0], "note ({x}, {y})");
        }
    }
    // The picture: 500 to 660 by 100 to 207 is 75 to 99 by 15 to 31, the JPEG's own 24 x 16.
    let header = jpeg::read_header(BASELINE).unwrap();
    let rgb = jpeg::decode(BASELINE, &header).unwrap();
    for y in 0..16 {
        for x in 0..24 {
            let i = (y * 24 + x) * 3;
            assert_eq!(
                at_px(&page, 75 + x, 15 + y),
                rgb[i..i + 3],
                "picture ({x}, {y})"
            );
        }
    }
    // Every pixel off the drawing is the paper page's, marks included; the drawing is blue.
    for y in 0..OUT[1] {
        for x in 0..OUT[0] {
            if in_box(x, y) {
                assert_eq!(at_px(&page, x, y), BLUE, "drawing ({x}, {y})");
            } else if !(199..261).contains(&x) || !(99..161).contains(&y) {
                assert_eq!(at_px(&page, x, y), at_px(&paper, x, y), "({x}, {y})");
            }
        }
    }
    // The highlighter and the pen drew something (the paper page holds them).
    let touched = (0..OUT[1])
        .flat_map(|y| (0..OUT[0]).map(move |x| (x, y)))
        .filter(|&(x, y)| !in_box(x, y) && at_px(&paper, x, y) != WHITE)
        .count();
    assert!(touched > 30 * 30 + 24 * 16, "{touched}");
}

#[test]
fn a_highlighter_goes_over_the_drawing_by_its_and() {
    let page = png(&vector_file(&blue_box(), Some(&[across_the_box()])), 150);
    // Yellow AND blue is black on the box; over paper, yellow.
    assert_eq!(at_px(&page, 230, 130), [0, 0, 0]);
    assert_eq!(at_px(&page, 190, 130), [255, 255, 0]);
    // Under and above the tip (175 HIMETRIC at 150 dpi, about 10 pixels): the drawing, the paper.
    assert_eq!(at_px(&page, 230, 115), BLUE);
    assert_eq!(at_px(&page, 190, 145), WHITE);
}

#[test]
fn the_marks_are_drawn_at_the_outputs_dpi_not_scaled_after() {
    // The note's box 100 to 300 thousandths: at 75 dpi pixels 8 to 23 (7.5 and 22.5 up), at 300 dpi
    // 30 to 90; its edges sharp at each.
    for (dpi, l, r) in [(75, 8, 23), (300, 30, 90)] {
        let page = png(&vector_file(&blue_box(), Some(&nodes()[..1])), dpi);
        for x in l - 2..r + 2 {
            let want = if (l..r).contains(&x) {
                [255, 128, 0]
            } else {
                WHITE
            };
            assert_eq!(at_px(&page, x, (l + r) / 2), want, "{dpi} dpi, column {x}");
        }
    }
}

#[test]
fn marks_that_draw_nothing_leave_the_page_byte_for_byte_as_without_marks() {
    let mut clear = NodeXml::note(&note_bytes(0x0000_80ff, 0, b""));
    clear.bounds = rect(100, 100, 2000, 1000);
    clear.hosted = clear.bounds.clone();
    // A stroke wholly off the page: no segment kept.
    let off = NodeXml::ink(&isf(&stroke_tags(
        &PEN,
        [1.0, 1.0, 0.0, 0.0],
        &[-50_000],
        &[-50_000],
        5,
    )));
    for dpi in [72, 150, 300] {
        let without = png_bytes(&vector_file(&blue_box(), None), dpi);
        let with = png_bytes(
            &vector_file(&blue_box(), Some(&[clear.clone(), off.clone()])),
            dpi,
        );
        assert_eq!(with, without, "{dpi} dpi");
    }
}

#[test]
fn a_picture_mark_that_does_not_read_is_left_out_and_the_page_still_renders() {
    let mut picture = NodeXml::picture(&jpeg_bytes());
    picture.bounds = rect(500, 100, 160, 107);
    picture.hosted = picture.bounds.clone();
    let page = png(&vector_file(&blue_box(), Some(&[picture])), 150);
    assert_eq!(at_px(&page, 80, 20), WHITE);
    assert_eq!(at_px(&page, 230, 130), BLUE);
}

/// A note of `rtf` at opacity 0 in a box 1.4 x 0.6 inch, under `transform` when given.
fn text_node(rtf: &[u8], transform: Option<String>) -> NodeXml {
    let mut note = NodeXml::note(&note_bytes(0, 0, rtf));
    note.bounds = rect(100, 100, 1400, 600);
    note.hosted = note.bounds.clone();
    note.transform = transform;
    note
}

#[test]
fn a_notes_text_is_drawn_alike_on_a_vector_page_and_a_picture_page() {
    // White under both: the text's pixels at 150 dpi, wrapped to two lines, are the same.
    let nodes = [text_node(br"{\rtf1 Hello there, notes\par again}", None)];
    let vector = png(&vector_file(&[], Some(&nodes)), 150);
    let paper = png(&paper_file(&nodes), 150);
    assert_eq!((vector.width, vector.height), (paper.width, paper.height));
    let inked: Vec<(usize, usize)> = (0..OUT[1])
        .flat_map(|y| (0..OUT[0]).map(move |x| (x, y)))
        .filter(|&(x, y)| at_px(&vector, x, y) != WHITE)
        .collect();
    assert!(inked.len() > 100, "{} pixels of ink", inked.len());
    // Inside the box's columns (15 + 4.5 px of margin to 225) and below its top (15 px).
    assert!(
        inked
            .iter()
            .all(|&(x, y)| (19..226).contains(&x) && y >= 15)
    );
    assert_eq!(vector.rows, paper.rows);
}

#[test]
fn a_note_whose_text_draws_nothing_leaves_the_page_byte_for_byte() {
    // Hidden by a scale of 0, and a text of no character, both over an invisible fill.
    let nodes = [
        text_node(br"{\rtf1 Hidden}", Some(scale("0", "0", "1", "0"))),
        text_node(br"{\rtf1 \par}", None),
    ];
    let bare = png_bytes(&vector_file(&blue_box(), None), 150);
    assert_eq!(
        png_bytes(&vector_file(&blue_box(), Some(&nodes)), 150),
        bare
    );
}

/// A blank vector page of `device` pixels at 300 dpi with the marks tag of `nodes`.
fn blank_vector(device: [u32; 2], nodes: &[NodeXml]) -> Vec<u8> {
    let mut emf = Emf::of(&[]).bytes();
    put32(&mut emf, at::DEVICE, device[0]);
    put32(&mut emf, at::DEVICE + 4, device[1]);
    let mut p = PageSpec::new(34719, device[0], device[1], 0).dpi(300, 300);
    p.strip = strip(&emf);
    p = p.add(Entry::bytes(37686, 7, &tag_of_xml(&segment(nodes))));
    build_tiff(&[p]).bytes
}

/// A pen from `(x0, y0)` to `(x1, y1)`, in pixels at 300 dpi, with `n` segments back and forth.
fn pen_line(n: usize, [x0, y0]: [i64; 2], [x1, y1]: [i64; 2]) -> NodeXml {
    let h = |p: i64| p * 2540 / 300;
    let xs: Vec<i64> = (0..=n)
        .map(|i| h(if i % 2 == 0 { x0 } else { x1 }))
        .collect();
    let ys: Vec<i64> = (0..=n)
        .map(|i| h(if i % 2 == 0 { y0 } else { y1 }))
        .collect();
    NodeXml::ink(&isf(&stroke_tags(&PEN, [1.0, 1.0, 0.0, 0.0], &xs, &ys, 7)))
}

#[test]
fn a_pen_drawn_at_300_dpi_is_drawn_at_100_dpi() {
    // Eight pens across the page (600 x 400 at 300 dpi): about 600 x 3 pixels each at 300 dpi,
    // charged 192 a pixel in render's time, within 16 x the page's pixels. At 100 dpi each is
    // still a pixel or two wide, 200 x 2: past 16 x the page's 100 dpi pixels, under 16 x its
    // 300 dpi pixels, the floor of render's marks time (mdi-68 final review, MAJOR 1).
    let pens: Vec<NodeXml> = (0..8)
        .map(|i| pen_line(1, [0, 20 + 45 * i], [599, 20 + 45 * i]))
        .collect();
    let file = blank_vector(DEVICE, &pens);
    let blank = blank_vector(DEVICE, &[]);
    for dpi in [300, 100] {
        let page = png(&file, dpi);
        let white = png(&blank, dpi);
        let k = dpi as usize;
        for i in 0..8 {
            // The rows about the pen's: its centre may fall between two.
            let y = (20 + 45 * i) * k / 300;
            let red = (0..page.width)
                .filter(|&x| (y - 1..=y + 1).any(|y| at_px(&page, x, y) != WHITE))
                .count();
            assert!(red > page.width / 2, "{dpi} dpi, pen {i}: {red} pixels");
        }
        assert!(page.rows != white.rows);
    }
}

#[test]
fn a_hostile_pen_below_300_dpi_takes_no_longer_than_at_300() {
    // Pens zigzagging the height of a letter page, 1,000 segments each, many more than render's
    // marks time admits at 300 dpi. Below 300 dpi the time's cap is the page's at 300 dpi
    // (mdi-68 final review, MAJOR 1), so the pens drawn there take no longer than at 300.
    let device = [2550, 3300];
    let pens: Vec<NodeXml> = (0..200)
        .map(|i| pen_line(1_000, [10 + 12 * i, 0], [10 + 12 * i, 3299]))
        .collect();
    let file = blank_vector(device, &pens);
    let time = |dpi: u32| {
        let start = std::time::Instant::now();
        png_bytes(&file, dpi);
        start.elapsed().as_secs_f64()
    };
    let at300 = time(300);
    for dpi in [72, 1] {
        let took = time(dpi);
        eprintln!("hostile pens: 300 dpi {at300:.3} s, {dpi} dpi {took:.3} s");
        assert!(
            took <= at300 * 1.5 + 0.05,
            "{dpi} dpi {took:.3} s, 300 dpi {at300:.3} s"
        );
    }
}

//! The map from device to output pixels, and the boxes under it.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;

#[test]
fn the_map_is_the_matrix_times_dpi_over_72() {
    let m = output_map([0.5, 0.0, 0.0, 0.25, 3.0, 4.0], 144).unwrap();
    assert_eq!(m.0, [1.0, 0.0, 0.0, 0.5, 6.0, 8.0]);
}

#[test]
fn a_page_below_300_dpi_keeps_its_300_dpi_total_and_above_it_its_own() {
    // A letter page, 612 x 792 points: 2550 x 3300 pixels at 300 dpi, 4,308,480,000 units.
    let page = draw::Page {
        width_pt: 612.0,
        height_pt: 792.0,
        ..draw::Page::default()
    };
    let at_300 = 2550 * 3300 * 512;
    for dpi in [1, 36, 72, 150, 299, 300] {
        let (w, h) = (
            crate::render::vector_side(612.0, dpi),
            crate::render::vector_side(792.0, dpi),
        );
        let m = meter_of(&page, w as u32, h as u32);
        assert_eq!(m.total(), at_300, "{dpi} dpi");
    }
    // At 72 dpi alone it would be 612 x 792 x 512 = 248,168,448.
    assert_eq!(Meter::new(612 * 792).total(), 248_168_448);
    // Above 300 dpi the asked total: 5100 x 6600 at 600.
    assert_eq!(meter_of(&page, 5100, 6600).total(), 5100 * 6600 * 512);
    assert_eq!(meter_of(&page, 2551, 3300).total(), 2551 * 3300 * 512);
    // Still at most 20 Gpx, and a side that is not a number floors at 1 pixel.
    assert_eq!(
        meter_of(&page, 20_000, 6_000).total(),
        crate::render::charge::MOST
    );
    let huge = draw::Page {
        width_pt: f64::INFINITY,
        height_pt: f64::NAN,
        ..draw::Page::default()
    };
    assert_eq!(meter_of(&huge, 1, 1).total(), crate::render::charge::MOST);
    let none = draw::Page {
        width_pt: f64::NAN,
        height_pt: 0.0,
        ..draw::Page::default()
    };
    assert_eq!(meter_of(&none, 1, 1).total(), 512);
}

#[test]
fn a_box_goes_to_its_output_pixels_on_each_turn() {
    // Device 100 x 200 onto 100 x 200 points at 72 dpi: the four matrices `draw_page` makes.
    let turns = [
        ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [10.0, 20.0, 30.0, 60.0]),
        (
            [0.0, 1.0, -1.0, 0.0, 200.0, 0.0],
            [140.0, 10.0, 180.0, 30.0],
        ),
        (
            [-1.0, 0.0, 0.0, -1.0, 100.0, 200.0],
            [70.0, 140.0, 90.0, 180.0],
        ),
        ([0.0, -1.0, 1.0, 0.0, 0.0, 100.0], [20.0, 70.0, 60.0, 90.0]),
    ];
    for (matrix, want) in turns {
        let map = output_map(matrix, 72).unwrap();
        assert_eq!(map_box(map, [10.0, 20.0, 30.0, 60.0]), want, "{matrix:?}");
    }
}

#[test]
fn a_map_that_is_not_a_quarter_turn_or_not_finite_is_a_bug() {
    for m in [
        [1.0, 0.5, 0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 1.0, f32::INFINITY, 0.0],
        [f32::MAX, 0.0, 0.0, 1.0, 0.0, 0.0],
    ] {
        assert!(
            matches!(output_map(m, 2400), Err(VectorError::Bug(_))),
            "{m:?}"
        );
    }
}

#[test]
fn a_path_number_past_1e6_or_not_finite_is_a_bug() {
    for v in [1_000_001.0, f32::NAN, f32::NEG_INFINITY] {
        let p = draw::Path(vec![
            Segment::MoveTo(draw::Pt { x: 0.0, y: 0.0 }),
            Segment::LineTo(draw::Pt { x: v, y: 1.0 }),
        ]);
        assert_eq!(tiny_path(&p).err(), Some(BROKEN), "{v}");
    }
    let one = draw::Path(vec![Segment::MoveTo(draw::Pt { x: 1.0, y: 1.0 })]);
    assert!(tiny_path(&one).unwrap().is_none());
}

// Text runs (mdi-65 S6).

use crate::draw::{FontKey, Glyph, PageFont, Pt, Text};
use crate::enc::emf as enc;
use crate::enc::font::with_table;
use crate::font::{Faces, face_font};

/// A page `side` points square, identity at 72 dpi (a device pixel is an output pixel), holding one
/// drawing of `texts` in `fonts`.
fn text_page(fonts: Vec<PageFont>, texts: Vec<Text>, side: f64) -> draw::Page {
    draw::Page {
        width_pt: side,
        height_pt: side,
        device: [side as i32, side as i32],
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        clips: vec![draw::Clip::default()],
        drawings: vec![draw::Drawing {
            record: 84,
            clip: 0,
            shapes: vec![],
            picture: None,
            texts,
        }],
        fonts,
        ..draw::Page::default()
    }
}

/// The list of an EMF that writes `text` in Arial (its bundled substitute).
fn arial_list(text: &str) -> draw::Page {
    let units: Vec<u16> = text.encode_utf16().collect();
    let emf = enc::emf_of(&[
        enc::font(1, "Arial"),
        enc::word(37, 1),
        enc::text_out(&units, None, 0),
    ]);
    let mut reader = crate::emf::Reader::new();
    let mut walk = reader.records(&emf).unwrap();
    let sheet = draw::Sheet {
        pixels: [1000, 1000],
        width_pt: 1000.0,
        height_pt: 1000.0,
    };
    draw::draw_page(&mut walk, crate::emf::Turn::None, sheet).unwrap()
}

/// The one run of `page` and its font.
fn the_run(page: &draw::Page) -> (Text, PageFont) {
    let text = page
        .drawings
        .iter()
        .flat_map(|d| d.texts.iter())
        .next()
        .unwrap()
        .clone();
    let font = page.fonts[text.font].clone();
    (text, font)
}

/// A glyph's box in font units from its `glyf` header, read here with no font library: `head`'s
/// `indexToLocFormat`, `loca`, then xMin, yMin, xMax, yMax.
fn glyf_box(font: &[u8], glyph: u16) -> [i16; 4] {
    let be16 = |b: &[u8], at: usize| u16::from_be_bytes([b[at], b[at + 1]]);
    let be32 = |b: &[u8], at: usize| u32::from_be_bytes(b[at..at + 4].try_into().unwrap());
    let table = |tag: &[u8; 4]| {
        (0..usize::from(be16(font, 4)))
            .map(|i| 12 + 16 * i)
            .find(|&at| &font[at..at + 4] == tag)
            .map(|at| be32(font, at + 8) as usize)
            .unwrap()
    };
    let (head, loca, glyf) = (table(b"head"), table(b"loca"), table(b"glyf"));
    let g = usize::from(glyph);
    let at = if be16(font, head + 50) == 0 {
        2 * usize::from(be16(font, loca + 2 * g))
    } else {
        be32(font, loca + 4 * g) as usize
    };
    let h = glyf + at;
    [2, 4, 6, 8].map(|o| be16(font, h + o) as i16)
}

/// The pixels with any ink (not white) of a `side` square page: `[left, top, right, bottom]`, right
/// and bottom out.
fn ink(drawn: &Drawn, side: u32) -> [u32; 4] {
    let mut b = [u32::MAX, u32::MAX, 0, 0];
    let mut row = Vec::new();
    for y in 0..side {
        drawn.rgb_row(y, &mut row);
        for x in 0..side {
            if row[3 * x as usize..3 * x as usize + 3] != [255, 255, 255] {
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    b
}

fn near(got: [u32; 4], want: [f64; 4]) {
    let want = [
        want[0].floor(),
        want[1].floor(),
        want[2].ceil(),
        want[3].ceil(),
    ];
    for (g, w) in got.iter().zip(want) {
        assert!((f64::from(*g) - w).abs() <= 1.0, "{got:?} against {want:?}");
    }
}

#[test]
fn a_bundled_glyph_s_ink_is_its_glyf_box_scaled_at_its_pen() {
    let (mut text, font) = the_run(&arial_list("I"));
    assert!(matches!(font.key, FontKey::Named(_)));
    text.font = 0;
    text.size = 200.0;
    text.origin = Pt { x: 100.0, y: 250.0 };
    text.axes = None;
    let id = text.glyphs[0].id;
    let [x0, y0, x1, y1] = glyf_box(font.font.bytes(), id).map(f64::from);
    let s = 200.0 / f64::from(font.font.units_per_em());
    let page = text_page(vec![font], vec![text], 300.0);
    let drawn = draw(&page, &[], 300, 300, 72).unwrap();
    let got = ink(&drawn, 300);
    near(
        got,
        [
            100.0 + x0 * s,
            250.0 - y1 * s,
            100.0 + x1 * s,
            250.0 - y0 * s,
        ],
    );
    // The stem is solid black in its middle.
    let mut row = Vec::new();
    drawn.rgb_row((got[1] + got[3]) / 2, &mut row);
    let mid = 3 * ((got[0] + got[2]) / 2) as usize;
    assert_eq!(row[mid..mid + 3], [0, 0, 0]);
}

#[test]
fn a_run_with_axes_goes_along_its_turned_baseline_glyph_by_glyph() {
    let (mut text, font) = the_run(&arial_list("II"));
    text.font = 0;
    text.size = 100.0;
    text.origin = Pt { x: 200.0, y: 50.0 };
    // A quarter turn: the run's x is down the page, its y (down) to the left.
    text.axes = Some([0.0, 1.0, -1.0, 0.0]);
    let advance = 120.0;
    for g in &mut text.glyphs {
        g.advance = advance as f32;
    }
    let [x0, y0, x1, y1] = glyf_box(font.font.bytes(), text.glyphs[0].id).map(f64::from);
    let s = 100.0 / f64::from(font.font.units_per_em());
    let page = text_page(vec![font], vec![text], 400.0);
    let drawn = draw(&page, &[], 400, 400, 72).unwrap();
    // Font (x, y) goes to (200 + y s, 50 + pen + x s): the two glyphs' boxes, one under the other.
    near(
        ink(&drawn, 400),
        [
            200.0 + y0 * s,
            50.0 + x0 * s,
            200.0 + y1 * s,
            50.0 + advance + x1 * s,
        ],
    );
    let mut row = Vec::new();
    let gap = (50.0 + x1 * s + advance + x0 * s) / 2.0;
    drawn.rgb_row(gap as u32, &mut row);
    assert!(row.iter().all(|&v| v == 255), "white between the glyphs");
}

#[test]
fn a_blank_font_s_run_draws_nothing_and_a_missing_glyph_is_its_frame() {
    // U+4E00 is not in Arial's substitute: the frame, a shape, and the character in a blank font.
    let page = arial_list("\u{4E00}");
    let blank = page.drawings.iter().flat_map(|d| d.texts.iter()).count();
    assert_eq!(blank, 1);
    let run = page
        .drawings
        .iter()
        .flat_map(|d| d.texts.iter())
        .next()
        .unwrap();
    assert!(matches!(page.fonts[run.font].key, FontKey::Blank(_)));
    let drawn = draw(&page, &[], 1000, 1000, 72).unwrap();
    let mut no_text = page.clone();
    for d in &mut no_text.drawings {
        d.texts.clear();
    }
    let alone = draw(&no_text, &[], 1000, 1000, 72).unwrap();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut inked = false;
    for y in 0..1000 {
        drawn.rgb_row(y, &mut a);
        alone.rgb_row(y, &mut b);
        assert_eq!(a, b, "row {y}");
        inked |= a.iter().any(|&v| v != 255);
    }
    assert!(inked, "the frame is drawn");
}

/// A font of 8 glyphs whose glyph 1 is one contour of `points` points on the curve, a zigzag of
/// 256 points right by 1, then 256 left, y always 0.
fn heavy_font(points: u16) -> PageFont {
    let mut glyph = Vec::new();
    for v in [1i16, 0, 0, 255, 0, (points - 1) as i16, 0] {
        glyph.extend(v.to_be_bytes());
    }
    // On the curve, x a byte (+1 or -1), y the same as the last, repeated: a pair of bytes a block.
    let (mut left, mut right, mut xs) = (u32::from(points), true, Vec::new());
    while left > 0 {
        let n = left.min(256);
        glyph.extend([if right { 0x3B } else { 0x2B }, (n - 1) as u8]);
        xs.extend(std::iter::repeat_n(1u8, n as usize));
        left -= n;
        right = !right;
    }
    glyph.extend(xs);
    if glyph.len() % 2 == 1 {
        glyph.push(0);
    }
    let half = (glyph.len() / 2) as u16;
    let mut loca = Vec::new();
    for g in 0..9u16 {
        loca.extend((if g <= 1 { 0 } else { half }).to_be_bytes());
    }
    let bytes = with_table(&face_font(&[(0xF041, 1)]), b"glyf", &glyph);
    let bytes = with_table(&bytes, b"loca", &loca);
    let mut faces = Faces::of_fonts(vec![(vec![0x48], bytes)]);
    let id = faces.face(&[0x48]).unwrap();
    PageFont {
        key: FontKey::Embedded(id),
        font: faces.loaded(id).unwrap().font.clone(),
    }
}

/// A run of `n` glyphs 1 of `font`, 1 px an em, at (5, 5), advancing 0.
fn heavy_run(n: usize) -> Text {
    Text {
        font: 0,
        color: Rgb { r: 0, g: 0, b: 0 },
        size: 1.0,
        origin: Pt { x: 5.0, y: 5.0 },
        axes: None,
        glyphs: vec![
            Glyph {
                id: 1,
                text: 'A',
                advance: 0.0,
            };
            n
        ],
    }
}

/// A font of 8 glyphs whose glyph 1 is one contour of `points` (even) points on the curve, from
/// (0, 2j) to (1000, 998 - 2j) and on to (0, 2j + 2): each line from the left crosses every other.
fn crossing_font(points: u16) -> PageFont {
    let mut glyph = Vec::new();
    for v in [1i16, 0, 0, 1000, 998, (points - 1) as i16, 0] {
        glyph.extend(v.to_be_bytes());
    }
    let mut left = points;
    while left > 0 {
        let n = left.min(256);
        glyph.extend([0x09, (n - 1) as u8]); // on the curve, repeated; two bytes a coordinate
        left -= n;
    }
    let pts: Vec<[i16; 2]> = (0..points as i16)
        .map(|k| {
            let j = k / 2;
            if k % 2 == 0 {
                [0, 2 * j]
            } else {
                [1000, 998 - 2 * j]
            }
        })
        .collect();
    for axis in 0..2 {
        let mut last = 0i16;
        for p in &pts {
            glyph.extend((p[axis] - last).to_be_bytes());
            last = p[axis];
        }
    }
    if glyph.len() % 2 == 1 {
        glyph.push(0);
    }
    let half = (glyph.len() / 2) as u16;
    let mut loca = Vec::new();
    for g in 0..9u16 {
        loca.extend((if g <= 1 { 0 } else { half }).to_be_bytes());
    }
    let bytes = with_table(&face_font(&[(0xF041, 1)]), b"glyf", &glyph);
    let bytes = with_table(&bytes, b"loca", &loca);
    let mut faces = Faces::of_fonts(vec![(vec![0x48], bytes)]);
    let id = faces.face(&[0x48]).unwrap();
    PageFont {
        key: FontKey::Embedded(id),
        font: faces.loaded(id).unwrap().font.clone(),
    }
}

#[test]
fn an_embedded_glyph_s_crossing_lines_are_charged_as_a_shape_s() {
    // mdi-68 F2: an embedded face's outlines are the file's (§3d proves its tables, not their
    // geometry), so a glyph pays the pairs of its edges that can cross like any fill.
    let points = 2000u16;
    let mut run = heavy_run(1);
    run.size = 4.0; // 1,000 units to 4 px: every line's box meets every other's
    run.origin = Pt { x: 10.0, y: 10.0 };
    let page = text_page(vec![crossing_font(points)], vec![run], 1000.0);
    let drawn = draw(&page, &[], 1000, 1000, 72).unwrap();
    // The 1,000 lines from the left alone cross pairwise. Without the crossings the glyph is
    // charged 16 a point, its pixels and its edge-rows (2,000 lines live in 4 rows and starting,
    // 400 each): 5.6 M, about a third of this.
    let lefts = u64::from(points / 2);
    let crossings = crate::render::charge::CROSS * lefts * (lefts - 1) / 2;
    assert!(drawn.used >= crossings, "{} < {crossings}", drawn.used);
    assert!(drawn.used < 1000 * 1000 * 512);
}

/// The most points skrifa 0.42.1 draws of a glyph: 65,535 with its 4 phantom points.
const SKRIFA_POINTS: u16 = 65_531;

#[test]
fn a_heavy_glyph_listed_a_million_times_is_too_large_in_time_of_the_charge() {
    let font = heavy_font(SKRIFA_POINTS);
    let mut page = text_page(vec![font], vec![heavy_run(16_383); 62], 100.0);
    // 24 points a side: 100 pixels at 300 dpi, so the page's floor (§8) is this output's own total.
    (page.width_pt, page.height_pt) = (24.0, 24.0);
    let listed: usize = page.drawings[0].texts.iter().map(|t| t.glyphs.len()).sum();
    assert!(listed > 1_000_000);
    // 100 x 100 pixels: 5,120,000 units, 2,104,529 a draw of the glyph: the third is over.
    let start = std::time::Instant::now();
    let got = draw(&page, &[], 100, 100, 72);
    assert!(matches!(got, Err(VectorError::TooLarge(_))));
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    // Two fit, and each is charged GLYPH, GLYPH_POINT a point, its one-pixel em box and a fill (F3).
    let mut page = text_page(page.fonts.clone(), vec![heavy_run(2)], 100.0);
    (page.width_pt, page.height_pt) = (24.0, 24.0);
    let drawn = draw(&page, &[], 100, 100, 72).unwrap();
    let each = u64::from(SKRIFA_POINTS) * crate::render::charge::GLYPH_POINT
        + crate::render::charge::GLYPH
        + 1
        // Its outline's box reaches within a pixel of the output, so it is filled: one tile's FILL.
        + crate::render::charge::FILL;
    assert_eq!(each, 2_104_529);
    assert_eq!(drawn.used, 2 * each);
    let mut page = text_page(page.fonts.clone(), vec![heavy_run(3)], 100.0);
    (page.width_pt, page.height_pt) = (24.0, 24.0);
    assert!(matches!(
        draw(&page, &[], 100, 100, 72),
        Err(VectorError::TooLarge(_))
    ));
}

#[test]
fn a_glyph_drawn_pays_glyph_and_glyph_point_a_point_filled_or_not() {
    // mdi-68 F3: skrifa reads a glyph's outline again at each draw. A run of 1 px glyphs whose em
    // squares and outlines lie left of the output (never filled, no pixels): GLYPH and GLYPH_POINT
    // a point of the outline, each glyph.
    use crate::render::charge::{GLYPH, GLYPH_POINT};
    let used = |points: u16, n: usize| {
        let mut run = heavy_run(n);
        run.origin = Pt { x: -50.0, y: 50.0 };
        let page = text_page(vec![heavy_font(points)], vec![run], 100.0);
        draw(&page, &[], 100, 100, 72).unwrap().used
    };
    assert_eq!(used(100, 1), GLYPH + 100 * GLYPH_POINT);
    assert_eq!(used(100, 1), 4736);
    assert_eq!(used(100, 3), 3 * used(100, 1));
    // 100 points more: 3,200 more.
    assert_eq!(used(200, 1) - used(100, 1), 100 * GLYPH_POINT);
    assert_eq!(used(200, 1) - used(100, 1), 3200);
}

#[test]
fn a_glyph_skrifa_will_not_draw_is_drawn_as_nothing() {
    // 65,535 points pass the check of §3d, but not skrifa's limit with its phantom points.
    let font = heavy_font(u16::MAX);
    let mut run = heavy_run(1);
    run.size = 50.0;
    let page = text_page(vec![font], vec![run; 1000], 100.0);
    let drawn = draw(&page, &[], 100, 100, 72).unwrap();
    assert_eq!(ink(&drawn, 100), [u32::MAX, u32::MAX, 0, 0]);
    assert_eq!(drawn.used, 0);
}

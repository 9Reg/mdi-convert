//! `render` of vector pages (spec 0001 §4.2, mdi-65 S4, S5): made-up EMF records through `draw_page` and
//! `render::vector::draw`, and whole made-up files through `render`. Every number is invented. The
//! sheet is chosen so that a device pixel is exactly 1/8 of an output pixel at 72 dpi and every edge
//! of a test shape falls on a whole output pixel, so the pixels are exact.

mod common;
mod enc;
#[path = "common/png_read.rs"]
mod png_read;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;

use common::{PageSpec, build_tiff};
use enc::emf::{
    Emf, at, boxed, create_brush, ext_pen, file, font, poly16, polypolygon16, put32, strip,
    text_out, with32, word,
};
use mdi_convert::draw::{
    self, Clip, Drawing, Paint, Path, Pt, Rgb, Rule, Segment, Shape, Sheet, Stroke,
};
use mdi_convert::emf::{Reader, Turn};
use mdi_convert::refusal::Code;
use mdi_convert::render::charge::{
    BUILD, CUT_POINT, FILL, PATH, PIECE_POINT, POINT, SHADED_PIXEL_WEIGHT, SHADER,
    SLOW_PIXEL_WEIGHT, SOURCE_PIXEL, STRIP_PIXEL, tiles,
};
use mdi_convert::render::vector::{self, VectorError, tiny_path};
use mdi_convert::render::{RenderOptions, Rendered, render};
use tiny_skia::PathSegment;

const SELECT: u32 = 37;
const SETPOLYFILLMODE: u32 = 19;
const INTERSECTCLIPRECT: u32 = 30;
const POLYGON16: u32 = 86;
const POLYLINE16: u32 = 87;
const POLYBEZIER16: u32 = 85;
const NULL_PEN: u32 = 0x8000_0008;
const TURNS: [Turn; 4] = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];

/// Device 2480 x 3504: 310 x 438 points, so 1/8 point a device pixel; at 72 dpi 310 x 438 pixels.
const DEVICE: [u32; 2] = [2480, 3504];
const OUT: [u32; 2] = [310, 438];

/// The EMF of `records` with the device set to [`DEVICE`].
fn emf(records: &[Vec<u8>]) -> Vec<u8> {
    let mut v = Emf::of(records).bytes();
    put32(&mut v, at::DEVICE, DEVICE[0]);
    put32(&mut v, at::DEVICE + 4, DEVICE[1]);
    v
}

fn sheet(turn: Turn) -> Sheet {
    let [w, h] = OUT.map(f64::from);
    match turn {
        Turn::Quarter | Turn::ThreeQuarters => Sheet {
            pixels: [DEVICE[1], DEVICE[0]],
            width_pt: h,
            height_pt: w,
        },
        _ => Sheet {
            pixels: DEVICE,
            width_pt: w,
            height_pt: h,
        },
    }
}

fn list(records: &[Vec<u8>], turn: Turn) -> draw::Page {
    list_and_emf(records, turn).0
}

/// The list of `records` on `turn`, and the EMF its pictures name their samples in.
fn list_and_emf(records: &[Vec<u8>], turn: Turn) -> (draw::Page, Vec<u8>) {
    let emf = emf(records);
    let page = {
        let mut reader = Reader::new();
        let mut walk = reader.records(&emf).unwrap();
        draw::draw_page(&mut walk, turn, sheet(turn)).unwrap()
    };
    (page, emf)
}

/// The output's size on `turn`.
fn out(turn: Turn) -> [u32; 2] {
    match turn {
        Turn::Quarter | Turn::ThreeQuarters => [OUT[1], OUT[0]],
        _ => OUT,
    }
}

/// The RGB pixels of `records` drawn at 72 dpi on `turn`.
fn pixels(records: &[Vec<u8>], turn: Turn) -> Vec<u8> {
    let (page, emf) = list_and_emf(records, turn);
    let [w, h] = out(turn);
    let drawn = vector::draw(&page, &emf, w, h, 72).unwrap();
    let mut all = Vec::new();
    let mut row = Vec::new();
    for y in 0..h {
        drawn.rgb_row(y, &mut row);
        all.extend_from_slice(&row);
    }
    all
}

/// The output pixel of the unturned output pixel `(x, y)` (its top left corner's pixel) on `turn`.
fn turned(turn: Turn, x: u32, y: u32) -> (u32, u32) {
    let [w, h] = OUT;
    match turn {
        Turn::None => (x, y),
        Turn::Quarter => (h - 1 - y, x),
        Turn::Half => (w - 1 - x, h - 1 - y),
        Turn::ThreeQuarters => (y, w - 1 - x),
    }
}

fn at_px(rgb: &[u8], turn: Turn, x: u32, y: u32) -> [u8; 3] {
    let (tx, ty) = turned(turn, x, y);
    let w = out(turn)[0];
    let i = 3 * (ty * w + tx) as usize;
    [rgb[i], rgb[i + 1], rgb[i + 2]]
}

/// Every pixel is `inside(x, y)`'s colour, unturned coordinates.
fn assert_exact(rgb: &[u8], turn: Turn, colour: [u8; 3], inside: impl Fn(u32, u32) -> bool) {
    let mut wrong = 0;
    for y in 0..OUT[1] {
        for x in 0..OUT[0] {
            let want = if inside(x, y) { colour } else { WHITE };
            if at_px(rgb, turn, x, y) != want {
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0, "{turn:?}");
}

const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// A solid red brush and the null pen.
fn red_fill() -> Vec<Vec<u8>> {
    vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        word(SELECT, 1),
        word(SELECT, NULL_PEN),
    ]
}

/// A square of device pixels `[l, t, r, b]` as a polygon.
fn square(l: i16, t: i16, r: i16, b: i16) -> Vec<(i16, i16)> {
    vec![(l, t), (r, t), (r, b), (l, b)]
}

#[test]
fn a_box_lands_on_its_exact_pixels_on_each_turn() {
    let mut recs = red_fill();
    // POLYPOLYGON16: a null-pen POLYGON16 also gets an outline of one device pixel in the brush's
    // colour (the list's meaning), which at 1/8 is not on whole pixels.
    recs.push(polypolygon16(&[&square(80, 80, 160, 240)]));
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        assert_exact(&rgb, turn, RED, |x, y| {
            (10..20).contains(&x) && (10..30).contains(&y)
        });
    }
}

#[test]
fn even_odd_leaves_the_inner_square_white_and_nonzero_fills_it() {
    let outer = square(80, 80, 240, 240);
    let inner = square(120, 120, 200, 200);
    for (mode, hole) in [(1, true), (2, false)] {
        let mut recs = red_fill();
        recs.push(word(SETPOLYFILLMODE, mode));
        recs.push(polypolygon16(&[&outer, &inner]));
        let rgb = pixels(&recs, Turn::None);
        assert_exact(&rgb, Turn::None, RED, |x, y| {
            let o = (10..30).contains(&x) && (10..30).contains(&y);
            let i = (15..25).contains(&x) && (15..25).contains(&y);
            o && !(hole && i)
        });
    }
}

/// A geometric solid blue pen of 16 device pixels (2 output) with `style`'s cap and join.
fn pen(style: u32) -> Vec<Vec<u8>> {
    let p = ext_pen(3, 0x0001_0000 | style, &[]);
    let p = with32(p, 32, 16);
    let p = with32(p, 40, 0x00FF_0000);
    vec![p, word(SELECT, 3)]
}

const ROUND: u32 = 0;
const SQUARE: u32 = 0x100;
const FLAT: u32 = 0x200;
const BEVEL: u32 = 0x1000;
const MITER: u32 = 0x2000;

#[test]
fn each_cap_ends_the_line_as_its_rule_says() {
    // From output (10, 25) to (50, 25), 2 pixels wide: rows 24 and 25.
    for (cap, first, last) in [(FLAT, 10, 49), (SQUARE, 9, 50)] {
        let mut recs = pen(cap | MITER);
        recs.push(poly16(POLYLINE16, &[(80, 200), (400, 200)]));
        let rgb = pixels(&recs, Turn::None);
        assert_exact(&rgb, Turn::None, BLUE, |x, y| {
            (first..=last).contains(&x) && (24..26).contains(&y)
        });
    }
    // A round cap covers part of the pixel past each end.
    let mut recs = pen(ROUND | MITER);
    recs.push(poly16(POLYLINE16, &[(80, 200), (400, 200)]));
    let rgb = pixels(&recs, Turn::None);
    assert_eq!(at_px(&rgb, Turn::None, 20, 24), BLUE);
    for x in [9, 50] {
        let p = at_px(&rgb, Turn::None, x, 24);
        assert!(p != BLUE && p != WHITE, "{x}: {p:?}");
    }
}

#[test]
fn each_join_fills_the_outer_corner_as_its_rule_says() {
    // Right, then down; the outer corner's pixel is (30, 9).
    let corner = |join: u32| {
        let mut recs = pen(FLAT | join);
        recs.push(poly16(POLYLINE16, &[(80, 80), (240, 80), (240, 240)]));
        at_px(&pixels(&recs, Turn::None), Turn::None, 30, 9)
    };
    let (miter, round, bevel) = (corner(MITER), corner(ROUND), corner(BEVEL));
    assert_eq!(miter, BLUE);
    // Blue over white: red is white's share. A bevel leaves half the pixel, a round join less.
    assert!(
        round[0] > 0 && round[0] < bevel[0] && bevel[0] < 255,
        "{round:?} {bevel:?}"
    );
}

#[test]
fn a_clip_rectangle_cuts_a_fill_to_its_pixels() {
    let mut recs = red_fill();
    recs.push(boxed(INTERSECTCLIPRECT, [96, 96, 128, 128]));
    recs.push(poly16(POLYGON16, &square(0, 0, 800, 800)));
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        assert_exact(&rgb, turn, RED, |x, y| {
            (12..16).contains(&x) && (12..16).contains(&y)
        });
    }
}

#[test]
fn a_clip_rectangle_cuts_a_stroke_to_its_pixels() {
    let mut recs = pen(FLAT | MITER);
    recs.push(boxed(INTERSECTCLIPRECT, [160, 0, 240, 800]));
    recs.push(poly16(POLYLINE16, &[(80, 200), (400, 200)]));
    let rgb = pixels(&recs, Turn::None);
    assert_exact(&rgb, Turn::None, BLUE, |x, y| {
        (20..30).contains(&x) && (24..26).contains(&y)
    });
}

#[test]
fn an_empty_clip_rectangle_draws_nothing() {
    let mut recs = red_fill();
    recs.push(boxed(INTERSECTCLIPRECT, [96, 96, 96, 128]));
    recs.push(poly16(POLYGON16, &square(0, 0, 800, 800)));
    let rgb = pixels(&recs, Turn::None);
    assert_exact(&rgb, Turn::None, RED, |_, _| false);
}

#[test]
fn a_dashed_line_is_drawn_dash_by_dash() {
    // A geometric flat-capped pen of 16 device px (2 output px), dashes of 48 on, 32 off (6 and 4
    // output px): along x = 10 .. 50 output px, on 10..16, 20..26, 30..36, 40..46.
    let mut recs = vec![
        with32(ext_pen(4, 0x0001_0207, &[48, 32]), 32, 16),
        word(SELECT, 4),
    ];
    recs.push(poly16(POLYLINE16, &[(80, 200), (400, 200)]));
    let rgb = pixels(&recs, Turn::None);
    let ink = [3, 2, 1];
    assert_exact(&rgb, Turn::None, ink, |x, y| {
        (24..26).contains(&y) && (10..50).contains(&x) && (x - 10) % 10 < 6
    });
}

// ---------------------------------------------------------------- masks (clip pieces)

const EXCLUDECLIPRECT: u32 = 29;
const SAVEDC: u32 = 33;

/// Inside the square `[l, t, r, b]` of output pixels.
fn within(x: u32, y: u32, l: u32, t: u32, r: u32, b: u32) -> bool {
    (l..r).contains(&x) && (t..b).contains(&y)
}

#[test]
fn a_region_of_two_boxes_lets_the_fill_through_only_inside_them_on_each_turn() {
    let mut recs = red_fill();
    recs.push(enc::emf::clip_rgn(
        5,
        &[[0, 0, 80, 80], [160, 160, 240, 240]],
    ));
    recs.push(poly16(POLYGON16, &square(0, 0, 800, 800)));
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        assert_exact(&rgb, turn, RED, |x, y| {
            within(x, y, 0, 0, 10, 10) || within(x, y, 20, 20, 30, 30)
        });
    }
}

#[test]
fn two_pieces_meet_and_an_excluded_box_is_a_hole() {
    let mut recs = red_fill();
    recs.push(enc::emf::clip_rgn(
        5,
        &[[0, 0, 160, 160], [400, 400, 480, 480]],
    ));
    recs.push(boxed(EXCLUDECLIPRECT, [40, 40, 80, 80]));
    recs.push(poly16(POLYGON16, &square(0, 0, 800, 800)));
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        assert_exact(&rgb, turn, RED, |x, y| {
            (within(x, y, 0, 0, 20, 20) && !within(x, y, 5, 5, 10, 10))
                || within(x, y, 50, 50, 60, 60)
        });
    }
}

#[test]
fn a_restore_brings_back_the_older_pieces_and_the_mask_is_built_again() {
    // Red under the region less a hole; after the restore, blue under the region alone: the hole
    // is blue too, so the mask was built again.
    let mut recs = red_fill();
    recs.push(create_brush(2, 0, 0x00FF_0000, 0));
    recs.push(enc::emf::clip_rgn(
        5,
        &[[0, 0, 160, 160], [400, 400, 480, 480]],
    ));
    recs.push(enc::emf::bare(SAVEDC));
    recs.push(boxed(EXCLUDECLIPRECT, [40, 40, 80, 80]));
    recs.push(poly16(POLYGON16, &square(0, 0, 800, 800)));
    recs.push(enc::emf::restore_dc(-1));
    recs.push(word(SELECT, 2));
    recs.push(poly16(POLYGON16, &square(0, 0, 800, 800)));
    let rgb = pixels(&recs, Turn::Quarter);
    assert_exact(&rgb, Turn::Quarter, BLUE, |x, y| {
        within(x, y, 0, 0, 20, 20) || within(x, y, 50, 50, 60, 60)
    });
}

#[test]
fn a_stroke_and_a_dashed_line_are_drawn_through_the_mask() {
    let mut recs = vec![
        with32(ext_pen(4, 0x0001_0207, &[48, 32]), 32, 16),
        word(SELECT, 4),
        enc::emf::clip_rgn(5, &[[0, 0, 200, 800], [600, 0, 640, 8]]),
    ];
    recs.push(poly16(POLYLINE16, &[(80, 200), (400, 200)]));
    let rgb = pixels(&recs, Turn::None);
    // The dashes at 10..16 and 20..25 (cut at the piece's edge, x = 25).
    assert_exact(&rgb, Turn::None, [3, 2, 1], |x, y| {
        (24..26).contains(&y) && (10..25).contains(&x) && (x - 10) % 10 < 6
    });
}

/// A page of `drawings`, each a square of grey 9 over the whole page under clip `clips[i]`, identity
/// matrix at 72 dpi.
fn masked_page(
    pieces: Vec<Path>,
    clips: Vec<Vec<usize>>,
    drawings: &[usize],
    w: f64,
    h: f64,
) -> draw::Page {
    let whole = Path(vec![
        Segment::MoveTo(Pt { x: 0.0, y: 0.0 }),
        Segment::LineTo(Pt {
            x: w as f32,
            y: 0.0,
        }),
        Segment::LineTo(Pt {
            x: w as f32,
            y: h as f32,
        }),
        Segment::LineTo(Pt {
            x: 0.0,
            y: h as f32,
        }),
        Segment::Close,
    ]);
    let mut page = page_of(vec![], w, h);
    page.pieces = pieces
        .into_iter()
        .map(|path| draw::Piece {
            path,
            rule: Rule::NonZero,
        })
        .collect();
    page.clips = clips
        .into_iter()
        .map(|pieces| Clip { rect: None, pieces })
        .collect();
    page.drawings = drawings
        .iter()
        .map(|&clip| Drawing {
            record: 86,
            clip,
            shapes: vec![fill(whole.clone())],
            picture: None,
            texts: vec![],
        })
        .collect();
    page
}

#[test]
fn a_build_is_charged_at_its_edge_and_one_point_past_is_too_large() {
    // 4 x 4: 8192 units. A piece off the page in the margin: the build's BUILD (512), the piece
    // read, PATH (512) and PIECE_POINT a point (48), no pixels; its box grown by a pixel misses the
    // output, so it is not filled (no FILL); an empty mask, so the drawing's square is not charged.
    // 1024 + 48 n <= 8192: n = 149 is 8176 (the largest that fits), 150 is 8224.
    for (n, fits) in [(149, true), (150, false)] {
        let page = masked_page(
            vec![off_page_figure(n)],
            vec![vec![0]],
            &[0, 0, 0],
            4.0,
            4.0,
        );
        match vector::draw(&page, &[], 4, 4, 72) {
            Ok(drawn) => {
                assert!(fits);
                // Built once for the three drawings.
                assert_eq!(drawn.used, BUILD + PATH + 149 * PIECE_POINT);
                assert_eq!(drawn.used, 8176);
            }
            Err(e) => {
                assert!(!fits);
                assert!(matches!(e, VectorError::TooLarge(_)));
            }
        }
    }
}

#[test]
fn going_back_and_forth_between_two_sets_builds_each_time_charged() {
    // Two sets of one piece of 21 points in the margin (never filled): a build is BUILD (512), the
    // piece read, PATH (512), and 21 points at PIECE_POINT (1008), 2032 units; four fit in 8192
    // (8128), a fifth (10,160) does not.
    let pieces = vec![off_page_figure(21), off_page_figure(21)];
    let clips = vec![vec![0], vec![1]];
    let page = masked_page(pieces.clone(), clips.clone(), &[0, 1, 0, 1], 4.0, 4.0);
    let build = BUILD + PATH + 21 * PIECE_POINT;
    assert_eq!(build, 2032);
    assert_eq!(vector::draw(&page, &[], 4, 4, 72).unwrap().used, 4 * build);
    let page = masked_page(pieces, clips, &[0, 1, 0, 1, 0], 4.0, 4.0);
    assert!(matches!(
        vector::draw(&page, &[], 4, 4, 72),
        Err(VectorError::TooLarge(_))
    ));
}

#[test]
fn a_piece_past_the_margin_is_cut_and_charged_twice_and_draws_its_pixels() {
    // A triangle from x = -5000 to the page's right edge: 3 points walked twice, its box on the
    // page 4 x 4; then the square, 4 points and 16 pixels. On the page the triangle is the part
    // above the line from (-5000, 0) to (4, 4), under 1/1250 px from y = 4 there: row 0 is filled.
    let tri = Path(vec![
        Segment::MoveTo(Pt { x: -5000.0, y: 0.0 }),
        Segment::LineTo(Pt { x: 4.0, y: 0.0 }),
        Segment::LineTo(Pt { x: 4.0, y: 4.0 }),
        Segment::Close,
    ]);
    let page = masked_page(vec![tri.clone()], vec![vec![0]], &[0], 4.0, 4.0);
    // Drawn on 16 x 16 (the same map), so the scans fit in its total. The cut triangle, (-1024, 0)
    // to (4, 0) to (4, 4) to (-1024, 3.2) and back: 14 edge-rows at 400 (row 0: 3 legs live and
    // 3 lines beginning; rows 1 and 2: 2 live; row 3: 3 live, 1 beginning), and its pairs at 32,
    // the three lines leaving the output in x weighing 3 and the one on it 1: row 0's 7 with
    // themselves, 28, then row 3's 3 against the 4 live and with themselves, 18: 46; fewer, the
    // swaps on its 16 sub-scanlines, 2 lines live on each (the right side, and the left or the
    // lower slope):
    // 16. The square: 14 edge-rows (10 legs live in rows 0 to 4, 4 lines beginning) and 9 pairs
    // (row 0's 3 with themselves, 6; the bottom with the two sides live a row past their last,
    // and itself, 3), fewer than its sides' 16 swaps. Each: its 5 rows' 20 sub-scanlines at 2.
    let drawn = vector::draw(&page, &[], 16, 16, 72).unwrap();
    // The build (mdi-68 F3): BUILD; the triangle read, PATH and 3 points at PIECE_POINT; cut,
    // PATH and 3 points at CUT_POINT; its box's 16 pixels; the cut filled into the mask, FILL (one
    // tile), then its scan. The square: read, PATH and 4 points at POINT, FILL, its 16 pixels
    // through the mask at the slow weight, then its scan.
    assert_eq!(
        drawn.used,
        BUILD
            + PATH
            + 3 * PIECE_POINT
            + PATH
            + 3 * CUT_POINT
            + 16
            + FILL
            + 20 * 2
            + 14 * 400
            + 16 * 32
            + PATH
            + 4 * POINT
            + FILL
            + 16 * SLOW_PIXEL_WEIGHT
            + 20 * 2
            + 14 * 400
            + 9 * 32
    );
    // 1968 for the build's reads and cut, 16, 2 x 6000, 6152 and 5928 of scans, 576 and 1024.
    assert_eq!(drawn.used, 27_664);
    let mut row = Vec::new();
    drawn.rgb_row(0, &mut row);
    assert_eq!(&row[..3], &[9, 9, 9]);
}

/// A figure of `n` points zigzagging over `[8, 8] .. [8 + 200, ...]`, rows of 200.
fn zigzag(n: usize, at: f32) -> Path {
    let mut segs = vec![Segment::MoveTo(Pt { x: at, y: at })];
    for i in 1..n {
        segs.push(Segment::LineTo(Pt {
            x: at + (i % 200) as f32,
            y: at + (i / 200) as f32 + (i % 2) as f32,
        }));
    }
    segs.push(Segment::Close);
    Path(segs)
}

#[test]
fn twenty_five_pieces_of_40000_points_restored_and_drawn_in_turn_are_too_large_in_time() {
    // 25 pieces then 24 (a RESTOREDC), 10,000 drawings in turn: each build walks 960,000 or
    // 1,000,000 points (15.4 or 16 M units); 300 x 300 has 46 M, so the third build is refused
    // before its work, not after 10,000 of them.
    let pieces: Vec<Path> = (0..25).map(|k| zigzag(40_000, 8.0 + k as f32)).collect();
    let clips = vec![(0..25).collect(), (0..24).collect()];
    let turns: Vec<usize> = (0..10_000).map(|i| i % 2).collect();
    let page = masked_page(pieces, clips, &turns, 300.0, 300.0);
    let start = std::time::Instant::now();
    assert!(matches!(
        vector::draw(&page, &[], 300, 300, 72),
        Err(VectorError::TooLarge(_))
    ));
    // Two builds' work, not 10,000 (generous for a debug build on a shared machine).
    assert!(start.elapsed().as_secs() < 120);
}

#[test]
fn a_piece_of_one_point_draws_nothing_and_one_of_no_area_clips_all_away() {
    let dot = Path(vec![Segment::MoveTo(Pt { x: 1.0, y: 1.0 })]);
    let flat = Path(vec![
        Segment::MoveTo(Pt { x: 0.0, y: 1.0 }),
        Segment::LineTo(Pt { x: 4.0, y: 1.0 }),
    ]);
    // Drawn on 8 x 8 (32,768 units; the page is the top left 4 x 4, the rest white paper): on
    // 4 x 4 (8192) the build, the line's fill into the mask (FILL, 6000) and the square's read and
    // FILL (mdi-68 F3) do not fit.
    for piece in [dot, flat] {
        let page = masked_page(vec![piece], vec![vec![0]], &[0], 4.0, 4.0);
        let drawn = vector::draw(&page, &[], 8, 8, 72).unwrap();
        let mut row = Vec::new();
        for y in 0..8 {
            drawn.rgb_row(y, &mut row);
            assert!(row.iter().all(|&v| v == 255));
        }
    }
}

#[test]
fn pieces_the_list_does_not_make_are_a_bug_never_a_panic() {
    let sq = || {
        Path(vec![
            Segment::MoveTo(Pt { x: 0.0, y: 0.0 }),
            Segment::LineTo(Pt { x: 2.0, y: 0.0 }),
            Segment::LineTo(Pt { x: 2.0, y: 2.0 }),
            Segment::LineTo(Pt { x: 0.0, y: 2.0 }),
            Segment::Close,
        ])
    };
    // An index out of range; 26 pieces; a number past 1e6.
    let page = masked_page(vec![sq()], vec![vec![1]], &[0], 4.0, 4.0);
    assert!(matches!(
        vector::draw(&page, &[], 4, 4, 72),
        Err(VectorError::Bug(_))
    ));
    let page = masked_page(vec![sq()], vec![vec![0; 26]], &[0], 4.0, 4.0);
    assert!(matches!(
        vector::draw(&page, &[], 4, 4, 72),
        Err(VectorError::Bug(_))
    ));
    let far = Path(vec![
        Segment::MoveTo(Pt { x: 0.0, y: 0.0 }),
        Segment::LineTo(Pt { x: 1.5e6, y: 0.0 }),
        Segment::LineTo(Pt { x: 0.0, y: 2.0 }),
        Segment::Close,
    ]);
    let page = masked_page(vec![far], vec![vec![0]], &[0], 4.0, 4.0);
    assert!(matches!(
        vector::draw(&page, &[], 4, 4, 72),
        Err(VectorError::Bug(_))
    ));
    // Numbers at 1e6 both ways, at 600 dpi: cut, drawn, never a bug.
    let wide = Path(vec![
        Segment::MoveTo(Pt { x: -1e6, y: -1e6 }),
        Segment::LineTo(Pt { x: 1e6, y: -1e6 }),
        Segment::LineTo(Pt { x: 1e6, y: 1e6 }),
        Segment::LineTo(Pt { x: -1e6, y: 1e6 }),
        Segment::Close,
    ]);
    let page = masked_page(vec![wide, sq()], vec![vec![0, 1]], &[0], 4.0, 4.0);
    let drawn = vector::draw(&page, &[], 33, 33, 600).unwrap();
    let mut row = Vec::new();
    drawn.rgb_row(0, &mut row);
    // The second piece's 2 x 2 device px are 16.7 output px at 600 dpi.
    assert_eq!(&row[..3], &[9, 9, 9]);
    assert_eq!(&row[3 * 20..3 * 21], &[255, 255, 255]);
}

// ---------------------------------------------------------------- the shared PathBuilder (D1)

/// Every segment of `path` comes out of tiny-skia's path unchanged (f32 equality).
fn round_trips(path: &Path) -> bool {
    let Some(built) = tiny_path(path).unwrap() else {
        return path
            .0
            .iter()
            .filter(|s| !matches!(s, Segment::Close))
            .count()
            < 2;
    };
    let p = |q: &Pt| tiny_skia::Point::from_xy(q.x, q.y);
    let got: Vec<PathSegment> = built.segments().collect();
    let want: Vec<PathSegment> = path
        .0
        .iter()
        .map(|s| match s {
            Segment::MoveTo(a) => PathSegment::MoveTo(p(a)),
            Segment::LineTo(a) => PathSegment::LineTo(p(a)),
            Segment::CubicTo(a, b, c) => PathSegment::CubicTo(p(a), p(b), p(c)),
            Segment::Close => PathSegment::Close,
        })
        .collect();
    got == want
}

#[test]
fn every_segment_of_the_lists_paths_comes_out_of_the_path_builder_unchanged() {
    let tri: &[(i16, i16)] = &[(100, 100), (400, 120), (250, 500)];
    let recs = vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        word(SELECT, 1),
        boxed(43, [50, 50, 300, 200]),
        boxed(42, [400, 400, 900, 700]),
        boxed(44, [10, 10, 300, 300]),
        poly16(POLYGON16, tri),
        poly16(
            POLYLINE16,
            &[(10, 900), (1000, 950), (1001, 950), (1001, 950)],
        ),
        poly16(
            POLYBEZIER16,
            &[(10, 1000), (200, 1100), (400, 900), (600, 1000)],
        ),
        polypolygon16(&[tri, &square(500, 500, 700, 700), &square(1, 1, 2, 2)]),
        boxed(INTERSECTCLIPRECT, [0, 0, 2000, 2000]),
        enc::emf::clip_rgn(5, &[[0, 0, 80, 80], [160, 160, 240, 240]]),
        poly16(POLYGON16, tri),
    ];
    let mut paths = 0;
    for turn in TURNS {
        let page = list(&recs, turn);
        for d in &page.drawings {
            for s in &d.shapes {
                assert!(round_trips(&s.path), "{:?}", s.path);
                paths += 1;
            }
        }
        for piece in &page.pieces {
            assert!(round_trips(&piece.path), "{:?}", piece.path);
            paths += 1;
        }
    }
    assert!(paths >= 4 * 9, "{paths}");
}

#[test]
fn made_up_paths_of_the_lists_shape_round_trip() {
    let pt = |x: f32, y: f32| Pt { x, y };
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        // Up to 1e6 either way, to 1/1000, as the list holds them.
        ((state % 2_000_000_001) as f32 - 1e9) / 1000.0
    };
    for _ in 0..2000 {
        let mut segs = Vec::new();
        let figures = 1 + (next().abs() as usize) % 4;
        for _ in 0..figures {
            segs.push(Segment::MoveTo(pt(next(), next())));
            for _ in 0..1 + (next().abs() as usize) % 6 {
                if next() > 0.0 {
                    segs.push(Segment::LineTo(pt(next(), next())));
                } else {
                    segs.push(Segment::CubicTo(
                        pt(next(), next()),
                        pt(next(), next()),
                        pt(next(), next()),
                    ));
                }
            }
            if next() > 0.0 {
                segs.push(Segment::Close);
            }
        }
        let path = Path(segs);
        assert!(round_trips(&path), "{path:?}");
    }
}

#[test]
fn the_builders_two_rewrites_are_what_the_guard_would_catch() {
    // tiny-skia-path 0.12.0 `path_builder.rs:131-160`: a MoveTo after a MoveTo replaces it, and a
    // line after a Close starts with a MoveTo of its own. Neither shape is one the list makes (the
    // tests above); if it ever were, the round trip fails, in the PDF and here alike.
    let pt = |x: f32, y: f32| Pt { x, y };
    let two_moves = Path(vec![
        Segment::MoveTo(pt(0.0, 0.0)),
        Segment::MoveTo(pt(5.0, 5.0)),
        Segment::LineTo(pt(9.0, 1.0)),
    ]);
    assert!(!round_trips(&two_moves));
    let line_after_close = Path(vec![
        Segment::MoveTo(pt(0.0, 0.0)),
        Segment::LineTo(pt(9.0, 1.0)),
        Segment::Close,
        Segment::LineTo(pt(3.0, 7.0)),
    ]);
    assert!(!round_trips(&line_after_close));
}

// ---------------------------------------------------------------- limits

/// A page of one drawing of `shapes`, identity matrix at 72 dpi. Its size in points is `w` x `h`
/// pixels at 300 dpi, so that its total's floor (spec 0001 §8, the same page at 300 dpi) is the
/// total of its `w` x `h` output at 72 dpi, which these tests pin.
fn page_of(shapes: Vec<Shape>, w: f64, h: f64) -> draw::Page {
    draw::Page {
        width_pt: w * 72.0 / 300.0,
        height_pt: h * 72.0 / 300.0,
        device: [w as i32, h as i32],
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        clips: vec![Clip::default()],
        drawings: vec![Drawing {
            record: 86,
            clip: 0,
            shapes,
            picture: None,
            texts: vec![],
        }],
        ..draw::Page::default()
    }
}

/// A closed figure of `n` points, all at x in [-60, -3] (in the margin, off the page).
fn off_page_figure(n: usize) -> Path {
    let mut segs = vec![Segment::MoveTo(Pt { x: -3.0, y: 0.0 })];
    for i in 1..n {
        segs.push(Segment::LineTo(Pt {
            x: -3.0 - (i % 57) as f32,
            y: (i / 57) as f32,
        }));
    }
    segs.push(Segment::Close);
    Path(segs)
}

fn fill(path: Path) -> Shape {
    Shape {
        path,
        paint: Paint::Fill(Rgb { r: 9, g: 9, b: 9 }, Rule::NonZero),
    }
}

#[test]
fn the_work_total_itself_draws_and_one_point_past_is_too_large() {
    // 4 x 4 pixels: 8192 units. The path read, PATH (512), and 480 points at POINT (7680): 8192.
    // Its box grown by a pixel misses the output (x <= -3): not filled, no FILL, no pixels (F3).
    let page = page_of(vec![fill(off_page_figure(480))], 4.0, 4.0);
    let drawn = vector::draw(&page, &[], 4, 4, 72).unwrap();
    assert_eq!(drawn.used, PATH + 480 * POINT);
    assert_eq!(drawn.used, 8192);
    let page = page_of(vec![fill(off_page_figure(481))], 4.0, 4.0);
    assert!(matches!(
        vector::draw(&page, &[], 4, 4, 72),
        Err(VectorError::TooLarge(_))
    ));
}

#[test]
fn a_shape_past_the_margin_is_charged_again_for_its_cut() {
    // Two points walked, then again for the cut; the box on the page: 2 x 1 pixels.
    let line = Path(vec![
        Segment::MoveTo(Pt { x: -5000.0, y: 1.0 }),
        Segment::LineTo(Pt { x: 2.0, y: 1.0 }),
        Segment::LineTo(Pt { x: 2.0, y: 2.0 }),
        Segment::Close,
    ]);
    // Drawn on 8 x 8 (32,768 units; on 4 x 4, 8192, the cut's FILL and scan do not fit). The path
    // read, PATH and 3 points at POINT; cut, PATH and 3 points at CUT_POINT; the cut filled, FILL
    // (one tile) (mdi-68 F3).
    let page = page_of(vec![fill(line)], 8.0, 8.0);
    let drawn = vector::draw(&page, &[], 8, 8, 72).unwrap();
    // And the cut's scan, (-1024, 1) to (2, 1) to (2, 2) to (-1024, 1.8) and back, all in row 1:
    // its box's 2 rows' 8 sub-scanlines at 2; 8 edge-rows at 400 (4 legs live, 4 lines beginning);
    // its pairs at 32: the three lines leaving the output in x weigh 3 and the one on it 1, 10
    // with themselves, 55 pairs; but 2 lines are live on each of the 4 sub-scanlines whose centres
    // (1.125 to 1.875) they hold, 4 swaps at most; 2 pixels maybe partly covered at 63 more.
    assert_eq!(
        drawn.used,
        PATH + 3 * POINT + PATH + 3 * CUT_POINT + FILL + 2 + 8 * 2 + 8 * 400 + 4 * 32 + 2 * 63
    );
    // 560, 800, 6000 and 3472.
    assert_eq!(drawn.used, 10_832);
}

#[test]
fn a_line_of_2_31_pixels_through_the_page_is_cut_and_drawn() {
    // x stretched 2500 times: the line runs from -2.5e9 to 2.5e9 output pixels, past i32 both ways.
    let mut page = page_of(
        vec![Shape {
            path: Path(vec![
                Segment::MoveTo(Pt {
                    x: -1_000_000.0,
                    y: 10.5,
                }),
                Segment::LineTo(Pt {
                    x: 1_000_000.0,
                    y: 10.5,
                }),
            ]),
            paint: Paint::Stroke(Stroke {
                color: Rgb { r: 0, g: 0, b: 255 },
                width: 1.0,
                cap: draw::Cap::Butt,
                join: draw::Join::Miter,
                miter_limit: 10.0,
                dash: None,
            }),
        }],
        40.0,
        20.0,
    );
    page.matrix = [2500.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let drawn = vector::draw(&page, &[], 40, 20, 72).unwrap();
    let mut row = Vec::new();
    for y in 0..20 {
        drawn.rgb_row(y, &mut row);
        let want: &[u8] = if y == 10 { &BLUE } else { &WHITE };
        assert!(row.chunks(3).all(|p| p == want), "row {y}");
    }
}

/// A stroke of `width`, `miter_limit` and `dash` along a 10 px line (one point at `x`).
fn line_stroke(x: f32, width: f32, miter_limit: f32, dash: Option<Vec<f32>>) -> Shape {
    Shape {
        path: Path(vec![
            Segment::MoveTo(Pt { x: 1.0, y: 5.0 }),
            Segment::LineTo(Pt { x, y: 5.0 }),
        ]),
        paint: Paint::Stroke(Stroke {
            color: Rgb { r: 0, g: 0, b: 0 },
            width,
            cap: draw::Cap::Butt,
            join: draw::Join::Miter,
            miter_limit,
            dash,
        }),
    }
}

#[test]
fn a_stroke_or_clip_the_list_does_not_make_is_a_bug_dashed_or_not() {
    let bug = |page: &draw::Page| {
        matches!(
            vector::draw(page, &[], 20, 20, 72),
            Err(VectorError::Bug(_))
        )
    };
    let dash = || Some(vec![3.0, 1.0]);
    // As the list makes them: no bug, solid and dashed (pen and dash entries at 1e6, miter at 1).
    for shape in [
        line_stroke(11.0, 2.0, 1.0, None),
        line_stroke(11.0, 2.0, 1.0, dash()),
        line_stroke(11.0, 1e6, 1e6, Some(vec![1e6, 1.0])),
    ] {
        assert!(!bug(&page_of(vec![shape], 20.0, 20.0)));
    }
    // One number past what the list makes, each with and without a dash (mdi-65 review B6).
    for d in [None, dash()] {
        for shape in [
            line_stroke(1e30, 2.0, 10.0, d.clone()),
            line_stroke(3e9, 2.0, 10.0, d.clone()),
            line_stroke(11.0, 3e9, 10.0, d.clone()),
            line_stroke(11.0, 1e30, 10.0, d.clone()),
            line_stroke(11.0, 0.0, 10.0, d.clone()),
            line_stroke(11.0, 2.0, -1e30, d.clone()),
            line_stroke(11.0, 2.0, 0.5, d.clone()),
            line_stroke(11.0, 2.0, f32::NAN, d.clone()),
        ] {
            assert!(bug(&page_of(vec![shape], 20.0, 20.0)), "{d:?}");
        }
    }
    for entries in [
        vec![1e30, 1.0],
        vec![3e9, 1.0],
        vec![1.0, f32::INFINITY],
        vec![-1.0, 2.0],
    ] {
        let shape = line_stroke(11.0, 2.0, 10.0, Some(entries));
        assert!(bug(&page_of(vec![shape], 20.0, 20.0)));
    }
    // An empty clip rectangle still has its piece indices read.
    let mut page = page_of(vec![line_stroke(11.0, 2.0, 10.0, None)], 20.0, 20.0);
    page.clips = vec![Clip {
        rect: Some([5, 5, 5, 5]),
        pieces: vec![99],
    }];
    assert!(bug(&page));
}

// ---------------------------------------------------------------- whole files

/// A one-page file of `records`: 2480 x 3504 pixels at 576 dpi, so 310 x 438 points.
fn mdi(records: &[Vec<u8>]) -> Vec<u8> {
    let mut p = PageSpec::new(34719, DEVICE[0], DEVICE[1], 0).dpi(576, 576);
    p.strip = strip(&emf(records));
    build_tiff(&[p]).bytes
}

fn run(file: &[u8], dpi: u32) -> Rendered {
    render(
        file,
        RenderOptions {
            page: 1,
            dpi,
            search: None,
        },
    )
    .expect("no bug")
}

#[test]
fn a_whole_file_renders_the_lists_pixels() {
    let mut recs = red_fill();
    // POLYPOLYGON16: a null-pen POLYGON16 also gets an outline of one device pixel in the brush's
    // colour (the list's meaning), which at 1/8 is not on whole pixels.
    recs.push(polypolygon16(&[&square(80, 80, 160, 240)]));
    let Rendered::Png(png) = run(&mdi(&recs), 72) else {
        panic!("not a PNG");
    };
    let got = png_read::decode(&png).unwrap();
    assert_eq!((got.width, got.height), (OUT[0] as usize, OUT[1] as usize));
    assert_exact(&got.rows, Turn::None, RED, |x, y| {
        (10..20).contains(&x) && (10..30).contains(&y)
    });
}

#[test]
fn a_whole_file_past_its_work_is_too_large_with_no_png() {
    // A page of 32 x 48 device pixels at 576 dpi: 4 x 6 points, 17 x 25 pixels at 300 dpi, so its
    // total at 1 and 2 dpi (a pixel's 512 alone) is floored at 300 dpi's, 217,600 units (§8). A
    // null brush and the default pen: one stroke of n points costs 16 n, its outline's box and its
    // scan: a square of 4 points draws at both (at 512 units its outline alone, 36 edge-rows at
    // 400, was over), 13,601 points are too large.
    let file = |n: usize| -> Vec<u8> {
        let corners = [(0i16, 0i16), (8, 0), (8, 8), (0, 8)];
        let pts: Vec<(i16, i16)> = (0..n).map(|i| corners[i % 4]).collect();
        let records = [
            create_brush(1, 1, 0, 0),
            word(SELECT, 1),
            poly16(POLYGON16, &pts),
        ];
        let mut emf = Emf::of(&records).bytes();
        put32(&mut emf, at::DEVICE, 32);
        put32(&mut emf, at::DEVICE + 4, 48);
        let mut p = PageSpec::new(34719, 32, 48, 0).dpi(576, 576);
        p.strip = strip(&emf);
        build_tiff(&[p]).bytes
    };
    for dpi in [1, 2] {
        assert!(matches!(run(&file(4), dpi), Rendered::Png(_)), "{dpi} dpi");
        match run(&file(13_601), dpi) {
            Rendered::Refused(r) => assert_eq!((r.code, r.page), (Code::TooLarge, Some(1))),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn hostile_numbers_never_reach_a_bug() {
    let big = [1e30f32, 0.0, 0.0, 1e30, 1e30, -1e30];
    let tiny = [1e-30f32, 0.0, 0.0, 1e-30, 0.0, 0.0];
    let skew = [1.0f32, 1e6, -1e6, 1.0, 0.0, 0.0];
    let extreme: Vec<(i16, i16)> = vec![(i16::MIN, i16::MIN), (i16::MAX, i16::MIN), (0, i16::MAX)];
    for m in [big, tiny, skew] {
        let mut recs = red_fill();
        recs.push(enc::emf::set_world(m));
        recs.push(poly16(POLYGON16, &extreme));
        recs.push(poly16(POLYLINE16, &extreme));
        recs.push(poly16(
            POLYBEZIER16,
            &[(0, 0), (i16::MAX, 0), (0, i16::MAX), (i16::MIN, 0)],
        ));
        for dpi in [1, 72, 600] {
            match run(&mdi(&recs), dpi) {
                Rendered::Png(_) => {}
                Rendered::Refused(r) => assert_eq!(r.code, Code::TooLarge, "{m:?} {dpi}"),
                other => panic!("{other:?}"),
            }
        }
    }
    // A file whose strip is not an EMF: its refusal, as the conversion gives it.
    let bad = file(&[0u8; 200]);
    assert!(matches!(run(&bad, 72), Rendered::Refused(_)));
}

// ---------------------------------------------------------------- pictures (S5)

const SRCCOPY: u32 = 0x00CC_0020;

/// Record 81 of `bmp` drawn into the device box `dest` (`[x, y, w, h]`) from the source `src`
/// (`[x, y, w, h]`, `y` from the bottom of a bottom-up DIB).
fn stretched(b: &enc::emf::Bmp, dest: [i32; 4], src: [i32; 4]) -> Vec<u8> {
    let mut r = enc::emf::stretch_dibits(SRCCOPY, Some(b));
    place_81(&mut r, 0, dest, src);
    r
}

/// Writes `dest` and `src` into the 81 at `at` in `r`.
fn place_81(r: &mut [u8], at: usize, dest: [i32; 4], src: [i32; 4]) {
    for (i, v) in [(24, dest[0]), (28, dest[1]), (72, dest[2]), (76, dest[3])] {
        put32(r, at + i, v as u32);
    }
    for (i, v) in [(32, src[0]), (36, src[1]), (40, src[2]), (44, src[3])] {
        put32(r, at + i, v as u32);
    }
}

/// The colour of `bmp(w, h, 24)`'s image pixel `(x, y)`, `y` from the top of the bottom-up DIB.
fn bmp24_at(b: &enc::emf::Bmp, w: u32, h: u32, x: u32, y: u32) -> [u8; 3] {
    let stride = (w as usize * 3).div_ceil(4) * 4;
    let i = (h - 1 - y) as usize * stride + 3 * x as usize;
    [b.bits[i + 2], b.bits[i + 1], b.bits[i]]
}

/// Every pixel against `want(x, y)` (unturned coordinates).
fn assert_each(rgb: &[u8], turn: Turn, want: impl Fn(u32, u32) -> [u8; 3]) {
    let mut wrong = vec![];
    for y in 0..OUT[1] {
        for x in 0..OUT[0] {
            if at_px(rgb, turn, x, y) != want(x, y) && wrong.len() < 5 {
                wrong.push((x, y, at_px(rgb, turn, x, y), want(x, y)));
            }
        }
    }
    assert!(wrong.is_empty(), "{turn:?} {wrong:?}");
}

#[test]
fn a_picture_lands_on_its_exact_pixels_on_each_turn_rows_bottom_up() {
    // 4 x 4 at 24 bpp into 160 x 160 device px at 80, 80: 20 x 20 output px at 10, 10, 5 a sample.
    let b = enc::emf::bmp(4, 4, 24);
    let recs = vec![stretched(&b, [80, 80, 160, 160], [0, 0, 4, 4])];
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        assert_each(&rgb, turn, |x, y| {
            if within(x, y, 10, 10, 30, 30) {
                bmp24_at(&b, 4, 4, (x - 10) / 5, (y - 10) / 5)
            } else {
                WHITE
            }
        });
    }
}

#[test]
fn a_cropped_source_draws_only_its_part_y_from_the_bottom() {
    // Columns 1 .. 3, stored rows 1 .. 3 from the bottom: image rows 1 .. 3 from the top.
    let b = enc::emf::bmp(4, 4, 24);
    let recs = vec![stretched(&b, [80, 80, 160, 160], [1, 1, 2, 2])];
    let rgb = pixels(&recs, Turn::None);
    assert_each(&rgb, Turn::None, |x, y| {
        if within(x, y, 10, 10, 30, 30) {
            bmp24_at(&b, 4, 4, 1 + (x - 10) / 10, 1 + (y - 10) / 10)
        } else {
            WHITE
        }
    });
}

#[test]
fn a_picture_under_a_clip_region_is_drawn_only_inside_it() {
    let b = enc::emf::bmp(4, 4, 24);
    let recs = vec![
        enc::emf::clip_rgn(5, &[[120, 120, 200, 200]]),
        stretched(&b, [80, 80, 160, 160], [0, 0, 4, 4]),
    ];
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        assert_each(&rgb, turn, |x, y| {
            if within(x, y, 15, 15, 25, 25) {
                bmp24_at(&b, 4, 4, (x - 10) / 5, (y - 10) / 5)
            } else {
                WHITE
            }
        });
    }
}

/// A 34720 strip of `w` x `h` and its decoded pixels, rows top first: the picture page of it
/// rendered at its own dpi.
fn strip_and_pixels(seed: u64, w: u32, h: u32) -> (Vec<u8>, Vec<u8>) {
    let spec = ptc_page::ptc_page(seed, w, h, 3);
    let strip = spec.strip.clone();
    let file = build_tiff(&[spec.dpi(72, 72)]).bytes;
    let Rendered::Png(png) = run(&file, 72) else {
        panic!("the strip does not decode");
    };
    (strip, png_read::decode(&png).unwrap().rows)
}

/// Record 123 of `strip` (`w` x `h`) into `dest` from `src`, as `place_81` places it.
fn record_123(strip: &[u8], dest: [i32; 4], src: [i32; 4]) -> Vec<u8> {
    let mut r = enc::emf::compressed(81, 48, strip);
    // The embedded 81 follows the record's header and its six words.
    place_81(&mut r, 32, dest, src);
    r
}

#[test]
fn record_123_is_its_strip_decoded_and_cropped_from_the_bottom() {
    // 4 x 8; the source is 4 x 4 at y 2 from the bottom: image rows 2 .. 6 from the top.
    let (strip, decoded) = strip_and_pixels(5, 4, 8);
    let recs = vec![record_123(&strip, [80, 80, 160, 160], [0, 2, 4, 4])];
    let (page, emf) = list_and_emf(&recs, Turn::None);
    let drawn = vector::draw(&page, &emf, OUT[0], OUT[1], 72).unwrap();
    assert_eq!(drawn.left_out, 0);
    // Four points, the box's 400 pixels at the slow weight, and the rows decoded down to the
    // crop's last, 4 x 6, at STRIP_PIXEL (mdi-68 F4).
    // And the box's scan: its 21 rows' 84 sub-scanlines at 2; 46 edge-rows at 400 (its sides
    // live in 20 rows each, its top and bottom in one each, 4 lines beginning) and 9 pairs at 32
    // (the top and the sides with themselves, 6; the bottom with the sides, live a row past their
    // last, and itself, 3), fewer than the sides' swaps on their 80 sub-scanlines (1 each).
    assert_eq!(
        drawn.used,
        PATH + 4 * POINT
            + 400 * SHADED_PIXEL_WEIGHT
            + SHADER
            + 4 * 6 * STRIP_PIXEL
            + FILL
            + 84 * 2
            + 46 * 400
            + 9 * 32
    );
    // The box's path read (PATH) and its fill's FILL, one tile (mdi-68 F3): 44,544 + 6512; its
    // 24 strip pixels at 48, not 1 (F4): 1,128 more; the box at the shaded weight (6,400 more)
    // and SHADER, one tile (6000; F4).
    assert_eq!(drawn.used, 64_584);
    let mut rgb = Vec::new();
    let mut row = Vec::new();
    for y in 0..OUT[1] {
        drawn.rgb_row(y, &mut row);
        rgb.extend_from_slice(&row);
    }
    assert_each(&rgb, Turn::None, |x, y| {
        if within(x, y, 10, 10, 30, 30) {
            let (ix, iy) = ((x - 10) / 5, 2 + (y - 10) / 5);
            let i = 3 * (iy * 4 + ix) as usize;
            [decoded[i], decoded[i + 1], decoded[i + 2]]
        } else {
            WHITE
        }
    });
}

#[test]
fn a_strip_that_does_not_decode_is_left_out_and_the_page_renders() {
    let (strip, _) = strip_and_pixels(3, 4, 4);
    for bad in [
        strip[..strip.len() - 1].to_vec(),
        // The header kept, the bands noise.
        strip[..86]
            .iter()
            .copied()
            .chain((0..400u32).map(|i| (i * 97 % 251) as u8))
            .collect(),
    ] {
        let recs = vec![record_123(&bad, [80, 80, 160, 160], [0, 0, 4, 4])];
        let (page, emf) = list_and_emf(&recs, Turn::None);
        let drawn = vector::draw(&page, &emf, OUT[0], OUT[1], 72).unwrap();
        assert_eq!(drawn.left_out, 1);
        let mut row = Vec::new();
        for y in 0..OUT[1] {
            drawn.rgb_row(y, &mut row);
            assert!(row.iter().all(|&v| v == 255));
        }
        assert!(matches!(run(&mdi(&recs), 72), Rendered::Png(_)));
    }
}

/// A hand-made page of `size` x `size` device px (= output px at 72 dpi) with one drawing: `shapes`
/// then `picture`, under clip 0 (`clip`).
fn picture_page(size: f64, clip: Clip, shapes: Vec<Shape>, picture: draw::Picture) -> draw::Page {
    let mut page = page_of(shapes, size, size);
    page.clips = vec![clip];
    page.drawings[0].picture = Some(Box::new(picture));
    page
}

/// A DIB source of `w` x `h` appended to `emf`: each stored row `row(y)` (`y` from the top),
/// padded to `stride`.
fn push_dib(
    emf: &mut Vec<u8>,
    (w, h): (u32, u32),
    top_down: bool,
    stride: usize,
    pixels: draw::Pixels,
    row: impl Fn(u32) -> Vec<u8>,
) -> draw::Source {
    let start = emf.len();
    for r in 0..h {
        let y = if top_down { r } else { h - 1 - r };
        let mut bytes = row(y);
        bytes.resize(stride, 0);
        emf.extend(bytes);
    }
    draw::Source {
        width: w,
        height: h,
        top_down,
        crop: draw::Crop { x: 0, y: 0, w, h },
        bits: draw::Bits::Dib {
            span: draw::Span {
                start,
                len: emf.len() - start,
            },
            stride,
            pixels,
        },
    }
}

/// A 4 x 4 24 bpp source of `colour(x, y)`.
fn rgb_source(emf: &mut Vec<u8>, top_down: bool) -> draw::Source {
    push_dib(emf, (4, 4), top_down, 12, draw::Pixels::Bgr24, |y| {
        (0..4)
            .flat_map(|x| {
                let [r, g, b] = colour(x, y);
                [b, g, r]
            })
            .collect()
    })
}

fn colour(x: u32, y: u32) -> [u8; 3] {
    [
        (10 + 60 * x) as u8,
        (20 + 50 * y) as u8,
        (200 - 20 * x - 30 * y) as u8,
    ]
}

/// The picture of `source` painted `how` into the box of `side` at `(l, t)`.
fn pic(source: draw::Source, how: draw::How, l: f32, t: f32, side: f32) -> draw::Picture {
    draw::Picture {
        source,
        how,
        place: [side, 0.0, 0.0, side, l, t],
        area: [0, 0, 1, 1],
    }
}

/// The RGB of `page` drawn at 72 dpi, `size` a side.
fn drawn_rgb(page: &draw::Page, emf: &[u8], size: u32) -> Vec<u8> {
    let drawn = vector::draw(page, emf, size, size, 72).unwrap();
    let mut all = Vec::new();
    let mut row = Vec::new();
    for y in 0..size {
        drawn.rgb_row(y, &mut row);
        all.extend_from_slice(&row);
    }
    all
}

fn px(rgb: &[u8], size: u32, x: u32, y: u32) -> [u8; 3] {
    let i = 3 * (y * size + x) as usize;
    [rgb[i], rgb[i + 1], rgb[i + 2]]
}

/// A black fill of the device box `[l, t, r, b]`.
fn black_box(l: f32, t: f32, r: f32, b: f32) -> Shape {
    Shape {
        path: Path(vec![
            Segment::MoveTo(Pt { x: l, y: t }),
            Segment::LineTo(Pt { x: r, y: t }),
            Segment::LineTo(Pt { x: r, y: b }),
            Segment::LineTo(Pt { x: l, y: b }),
            Segment::Close,
        ]),
        paint: Paint::Fill(Rgb { r: 0, g: 0, b: 0 }, Rule::NonZero),
    }
}

#[test]
fn image_and_multiply_are_their_colours_multiply_over_what_is_under() {
    // 4 x 4 into 8 x 8 at 2, 3 on a 16 page; a black box under its left half (x < 6).
    for (how, top_down) in [
        (draw::How::Image, true),
        (draw::How::Image, false),
        (draw::How::Multiply, true),
    ] {
        let mut emf = vec![];
        let source = rgb_source(&mut emf, top_down);
        let multiply = how == draw::How::Multiply;
        let page = picture_page(
            16.0,
            Clip::default(),
            vec![black_box(0.0, 0.0, 6.0, 16.0)],
            pic(source, how, 2.0, 3.0, 8.0),
        );
        let rgb = drawn_rgb(&page, &emf, 16);
        for y in 0..16 {
            for x in 0..16 {
                let under = if x < 6 { [0, 0, 0] } else { WHITE };
                let want = if within(x, y, 2, 3, 10, 11) {
                    let c = colour((x - 2) / 2, (y - 3) / 2);
                    if multiply && x < 6 { [0, 0, 0] } else { c }
                } else {
                    under
                };
                assert_eq!(px(&rgb, 16, x, y), want, "{x} {y} multiply {multiply}");
            }
        }
    }
}

#[test]
fn a_stencil_paints_where_its_pixel_is_on_and_leaves_the_rest() {
    // 1 bpp, 9 x 2 (a row past one byte): bit 1 where x + y is odd; table 0 black, 1 white.
    let white = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    let black = Rgb { r: 0, g: 0, b: 0 };
    let paint = Rgb { r: 0, g: 0, b: 255 };
    for top_down in [true, false] {
        let mut emf = vec![];
        let pixels = draw::Pixels::Indexed {
            bits: 1,
            table: vec![black, white],
        };
        let source = push_dib(&mut emf, (9, 2), top_down, 4, pixels, |y| {
            let mut row = vec![0u8; 2];
            for x in 0..9u32 {
                if (x + y) % 2 == 1 {
                    row[(x / 8) as usize] |= 0x80 >> (x % 8);
                }
            }
            row
        });
        let page = picture_page(
            20.0,
            Clip::default(),
            vec![black_box(0.0, 0.0, 20.0, 1.0)],
            draw::Picture {
                source,
                how: draw::How::Stencil { on: black, paint },
                place: [9.0, 0.0, 0.0, 2.0, 0.0, 0.0],
                area: [0, 0, 9, 2],
            },
        );
        let rgb = drawn_rgb(&page, &emf, 20);
        for y in 0..20 {
            for x in 0..20 {
                let under = if y < 1 { [0, 0, 0] } else { WHITE };
                let want = if x < 9 && y < 2 && (x + y) % 2 == 0 {
                    BLUE
                } else {
                    under
                };
                assert_eq!(px(&rgb, 20, x, y), want, "{x} {y} {top_down}");
            }
        }
    }
}

#[test]
fn alphablend_is_its_premultiplied_pixels_over_what_is_under_a_channel_clamped() {
    // One row of 32 bpp: (B, G, R, A) stored. Over white and over black.
    let stored: [[u8; 4]; 5] = [
        [10, 20, 30, 255],
        [0, 0, 0, 0],
        [64, 32, 0, 128],
        // A channel over its alpha is taken as the alpha.
        [200, 100, 50, 100],
        [9, 9, 9, 0],
    ];
    for under_black in [false, true] {
        let mut emf = vec![];
        let source = push_dib(&mut emf, (5, 1), true, 20, draw::Pixels::Bgrx32, |_| {
            stored.concat()
        });
        let shapes = if under_black {
            vec![black_box(0.0, 0.0, 5.0, 1.0)]
        } else {
            vec![]
        };
        let page = picture_page(
            5.0,
            Clip::default(),
            shapes,
            draw::Picture {
                source,
                how: draw::How::Alpha,
                place: [5.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                area: [0, 0, 5, 1],
            },
        );
        // Drawn on 8 x 8 (32,768 units; the page is the top left 5 x 5): on 5 x 5 (12,800) the
        // black box's and the picture's FILL, 6000 each (mdi-68 F3), and the rest do not fit.
        let rgb = drawn_rgb(&page, &emf, 8);
        let d = if under_black { 0 } else { 255 };
        let over = |p: u8, a: u8| -> u8 {
            let p = p.min(a);
            (u32::from(p) + (d * (255 - u32::from(a)) + 127) / 255) as u8
        };
        for (x, &[b, g, r, a]) in stored.iter().enumerate() {
            assert_eq!(
                px(&rgb, 8, x as u32, 0),
                [over(r, a), over(g, a), over(b, a)],
                "{x} {under_black}"
            );
        }
    }
}

#[test]
fn a_picture_cut_to_its_clip_rectangle_keeps_its_samples_in_place() {
    let mut emf = vec![];
    let source = rgb_source(&mut emf, true);
    let clip = Clip {
        rect: Some([4, 4, 8, 16]),
        pieces: vec![],
    };
    let page = picture_page(
        16.0,
        clip,
        vec![],
        pic(source, draw::How::Image, 2.0, 3.0, 8.0),
    );
    let rgb = drawn_rgb(&page, &emf, 16);
    for y in 0..16 {
        for x in 0..16 {
            let want = if within(x, y, 4, 4, 8, 11) {
                colour((x - 2) / 2, (y - 3) / 2)
            } else {
                WHITE
            };
            assert_eq!(px(&rgb, 16, x, y), want, "{x} {y}");
        }
    }
}

#[test]
fn a_picture_past_the_margin_is_cut_and_its_samples_stay_in_place() {
    // 2 x 2 samples of 2000 px from -1992: sample 0 covers x and y < 8 of the page.
    let mut emf = vec![];
    let source = push_dib(&mut emf, (2, 2), true, 8, draw::Pixels::Bgr24, |y| {
        (0..2)
            .flat_map(|x| {
                let [r, g, b] = colour(x, y);
                [b, g, r]
            })
            .collect()
    });
    let page = picture_page(
        16.0,
        Clip::default(),
        vec![],
        pic(source, draw::How::Image, -1992.0, -1992.0, 4000.0),
    );
    let drawn = vector::draw(&page, &emf, 16, 16, 72).unwrap();
    // The box read, PATH and its 4 points at POINT, then cut, PATH and 4 at CUT_POINT; the cut
    // filled, FILL (one tile) (mdi-68 F3); its 256 pixels at the slow weight, 4 samples
    // at SOURCE_PIXEL (F4),
    // the cut box's scan: its 16 rows' 64 sub-scanlines at 2; 38 edge-rows at 400 (its sides live
    // in 16 rows each, its top and bottom in one each, 4 lines beginning); its four lines all
    // leave the output in x (weight 3), 69 pairs sharing rows, but the sides' swaps on the 64
    // sub-scanlines (2 live: 1 each) are fewer, 64 at 32, and no more than twice the count's
    // 4 x 256, so the boxes are not counted.
    assert_eq!(
        drawn.used,
        PATH + 4 * POINT
            + PATH
            + 4 * CUT_POINT
            + FILL
            + 256 * SHADED_PIXEL_WEIGHT
            + SHADER
            + 4 * SOURCE_PIXEL
            + 64 * 2
            + 38 * 400
            + 64 * 32
    );
    // 576 + 896 + 6000 + 20,480 + 6000 + 80 + 17,376 (the shaded weight and SHADER, F4).
    assert_eq!(drawn.used, 51_408);
    let rgb = drawn_rgb(&page, &emf, 16);
    for y in 0..16 {
        for x in 0..16 {
            assert_eq!(px(&rgb, 16, x, y), colour(x / 8, y / 8), "{x} {y}");
        }
    }
}

#[test]
fn a_pictures_samples_are_charged_at_their_edge_and_one_past_is_too_large() {
    // 8 x 8: 32,768 units (on 4 x 4, 8192, the box's FILL leaves too little to test). The box is
    // the page: read, PATH and 4 points at POINT (576), 64 pixels at the slow weight (4096), its
    // fill's FILL, one tile (6000, mdi-68 F3), and its scan, 32 sub-scanlines at 2, 22 edge-rows at
    // 400 (the sides in 8 rows each, the top and bottom in one each, 4 lines beginning) and 9 pairs
    // at 32 (9152): 19,824; the box at the shaded weight (80, 1024 more) and SHADER, one tile
    // (6000; mdi-68 F4): 26,848, then SOURCE_PIXEL, 20, a sample: 296 samples fit (5,920 units),
    // 297 do not.
    for (w, fits) in [(296u32, true), (297, false)] {
        let mut emf = vec![];
        let stride = (w as usize * 3).div_ceil(4) * 4;
        let source = push_dib(&mut emf, (w, 1), true, stride, draw::Pixels::Bgr24, |_| {
            vec![7; 3 * w as usize]
        });
        let mut picture = pic(source, draw::How::Image, 0.0, 0.0, 8.0);
        picture.place = [8.0, 0.0, 0.0, 8.0, 0.0, 0.0];
        let page = picture_page(8.0, Clip::default(), vec![], picture);
        match vector::draw(&page, &emf, 8, 8, 72) {
            Ok(drawn) => {
                assert!(fits);
                assert_eq!(
                    drawn.used,
                    PATH + 4 * POINT
                        + 64 * SHADED_PIXEL_WEIGHT
                        + SHADER
                        + FILL
                        + 32 * 2
                        + 22 * 400
                        + 9 * 32
                        + u64::from(w) * SOURCE_PIXEL
                );
                assert_eq!(drawn.used, 32_768);
            }
            Err(e) => {
                assert!(!fits);
                assert!(matches!(e, VectorError::TooLarge(_)));
            }
        }
    }
}

#[test]
fn pictures_the_list_does_not_make_are_a_bug_and_a_huge_stencil_too_large_never_a_panic() {
    let mut emf = vec![];
    let good = rgb_source(&mut emf, true);
    let bug = |picture: draw::Picture, emf: &[u8]| {
        let page = picture_page(16.0, Clip::default(), vec![], picture);
        assert!(
            matches!(
                vector::draw(&page, emf, 16, 16, 72),
                Err(VectorError::Bug(_))
            ),
            "not a bug"
        );
    };
    for place in [
        [f32::NAN, 0.0, 0.0, 8.0, 0.0, 0.0],
        [8.0, 0.0, 0.0, f32::INFINITY, 0.0, 0.0],
        [2e6, 0.0, 0.0, 8.0, 0.0, 0.0],
        [8.0, 8.0, 8.0, 8.0, 0.0, 0.0],
        [0.0; 6],
    ] {
        let mut p = pic(good.clone(), draw::How::Image, 0.0, 0.0, 8.0);
        p.place = place;
        bug(p, &emf);
    }
    // A crop outside the picture, or of no size.
    for crop in [
        draw::Crop {
            x: 3,
            y: 0,
            w: 2,
            h: 4,
        },
        draw::Crop {
            x: 0,
            y: 0,
            w: 0,
            h: 4,
        },
        draw::Crop {
            x: 0,
            y: u32::MAX,
            w: 4,
            h: 4,
        },
    ] {
        bug(
            pic(good.clone().cropped(crop), draw::How::Image, 0.0, 0.0, 8.0),
            &emf,
        );
    }
    // Bits outside the EMF.
    bug(
        pic(good.clone(), draw::How::Image, 0.0, 0.0, 8.0),
        &emf[..10],
    );
    // A strip as anything but an image, and a strip outside the EMF.
    let strip = draw::Source {
        bits: draw::Bits::Strip {
            span: draw::Span { start: 0, len: 48 },
        },
        ..good.clone()
    };
    bug(pic(strip.clone(), draw::How::Multiply, 0.0, 0.0, 8.0), &emf);
    bug(pic(strip, draw::How::Image, 0.0, 0.0, 8.0), &[]);
    // A stencil of 10,000 x 10,000, past the pixels render holds: too large before a row is read.
    let black = Rgb { r: 0, g: 0, b: 0 };
    let huge = draw::Source {
        width: 10_000,
        height: 10_000,
        top_down: true,
        crop: draw::Crop {
            x: 0,
            y: 0,
            w: 10_000,
            h: 10_000,
        },
        bits: draw::Bits::Dib {
            span: draw::Span { start: 0, len: 0 },
            stride: 1252,
            pixels: draw::Pixels::Indexed {
                bits: 1,
                table: vec![black, black],
            },
        },
    };
    let stencil = draw::How::Stencil {
        on: black,
        paint: black,
    };
    let page = picture_page(
        1000.0,
        Clip::default(),
        vec![],
        pic(huge, stencil, 0.0, 0.0, 8.0),
    );
    assert!(matches!(
        vector::draw(&page, &[], 1000, 1000, 72),
        Err(VectorError::TooLarge(_))
    ));
}

// ---------------------------------------------------------------- pattern brushes

const SETTEXTCOLOR: u32 = 24;
const SETBKCOLOR: u32 = 25;

/// A pattern brush of a 16 x 16 top-down cell, red (text colour, entry 0) and blue (background,
/// entry 1) in 8 x 8 quarters, red top left, selected with the null pen.
fn checker_brush() -> Vec<Vec<u8>> {
    let mut b = enc::emf::bmp(16, -16, 1);
    for (y, row) in b.bits.chunks_mut(4).enumerate() {
        let left = if y < 8 { 0x00 } else { 0xFF };
        row.copy_from_slice(&[left, !left, 0, 0]);
    }
    vec![
        word(SETTEXTCOLOR, 0x0000_00FF),
        word(SETBKCOLOR, 0x00FF_0000),
        enc::emf::mono_brush(1, &b),
        word(SELECT, 1),
        word(SELECT, NULL_PEN),
    ]
}

/// The checker at unturned output pixel `(x, y)`: a cell's 8 device pixels are one output pixel.
fn checker(x: u32, y: u32) -> [u8; 3] {
    if (x + y).is_multiple_of(2) { RED } else { BLUE }
}

#[test]
fn a_pattern_fill_is_its_cell_repeated_from_the_device_origin_on_each_turn() {
    // Inside the box, then far past the margin on both sides (cut, the pattern moved by hand).
    for (poly, (l, r)) in [
        (square(8, 8, 808, 408), (1, 101)),
        (square(-32000, 8, 32000, 408), (0, OUT[0])),
    ] {
        let mut recs = checker_brush();
        recs.push(poly16(POLYGON16, &poly));
        for turn in TURNS {
            let rgb = pixels(&recs, turn);
            let mut wrong = 0;
            for y in 0..OUT[1] {
                for x in 0..OUT[0] {
                    let want = if within(x, y, l, 1, r, 51) {
                        checker(x, y)
                    } else {
                        WHITE
                    };
                    if at_px(&rgb, turn, x, y) != want {
                        wrong += 1;
                    }
                }
            }
            assert_eq!(wrong, 0, "{turn:?} {l}..{r}");
        }
    }
}

/// A 3 x 2 1 bpp cell, red at 0 and blue at 1, rows `101` and `010`, at `origin`.
fn tile(emf: &mut Vec<u8>, origin: Pt) -> Box<draw::Tile> {
    let table = vec![Rgb { r: 255, g: 0, b: 0 }, Rgb { r: 0, g: 0, b: 255 }];
    let cell = push_dib(
        emf,
        (3, 2),
        true,
        4,
        draw::Pixels::Indexed { bits: 1, table },
        |y| vec![if y == 0 { 0b1010_0000 } else { 0b0100_0000 }],
    );
    Box::new(draw::Tile { cell, origin })
}

/// The cell of [`tile`] at origin `(ox, oy)` at device pixel `(x, y)`.
fn cell_at(x: u32, y: u32, ox: u32, oy: u32) -> [u8; 3] {
    let (i, j) = ((x + 3 - ox) % 3, (y + 2 - oy) % 2);
    if (i + j).is_multiple_of(2) { BLUE } else { RED }
}

/// A fill of the device box `[l, t, r, b]` with `paint`; a second box `hole` inside it, of the same
/// turning, when given.
fn painted(l: f32, t: f32, r: f32, b: f32, hole: Option<[f32; 4]>, paint: Paint) -> Shape {
    let mut path = black_box(l, t, r, b).path;
    if let Some([l, t, r, b]) = hole {
        path.0.extend(black_box(l, t, r, b).path.0);
    }
    Shape { path, paint }
}

#[test]
fn a_pattern_starts_at_its_origin_and_keeps_its_rule() {
    let mut emf = vec![];
    for rule in [Rule::NonZero, Rule::EvenOdd] {
        let t = tile(&mut emf, Pt { x: 2.0, y: 1.0 });
        let shape = painted(
            1.0,
            2.0,
            15.0,
            13.0,
            Some([5.0, 5.0, 9.0, 9.0]),
            Paint::Pattern(t, rule),
        );
        let page = page_of(vec![shape], 16.0, 16.0);
        let rgb = drawn_rgb(&page, &emf, 16);
        for y in 0..16 {
            for x in 0..16 {
                let hole = rule == Rule::EvenOdd && within(x, y, 5, 5, 9, 9);
                let want = if within(x, y, 1, 2, 15, 13) && !hole {
                    cell_at(x, y, 2, 1)
                } else {
                    WHITE
                };
                assert_eq!(px(&rgb, 16, x, y), want, "{rule:?} {x} {y}");
            }
        }
    }
}

#[test]
fn a_pattern_charges_its_cell_at_each_use_and_a_fill_does_not() {
    let mut emf = vec![];
    let t = tile(&mut emf, Pt { x: 0.0, y: 0.0 });
    let used = |paints: Vec<Paint>| {
        let shapes = paints
            .into_iter()
            .map(|p| painted(1.0, 1.0, 9.0, 9.0, None, p))
            .collect();
        vector::draw(&page_of(shapes, 16.0, 16.0), &emf, 16, 16, 72)
            .unwrap()
            .used
    };
    let red = Rgb { r: 255, g: 0, b: 0 };
    let solid = used(vec![Paint::Fill(red, Rule::NonZero)]);
    let one = used(vec![Paint::Pattern(t.clone(), Rule::NonZero)]);
    let two = used(vec![
        Paint::Pattern(t.clone(), Rule::NonZero),
        Paint::Pattern(t, Rule::NonZero),
    ]);
    // The box's 64 pixels at the slow weight, as the solid fill's 8 x 8 box all charged as maybe
    // partly covered (§8), and the cell's 6 pixels decoded at each use at SOURCE_PIXEL (mdi-68 F4).
    // The box at the shaded weight, 16 more a pixel, and SHADER, one tile (F4, N4).
    assert_eq!(
        one,
        solid + 64 * (SHADED_PIXEL_WEIGHT - SLOW_PIXEL_WEIGHT) + SHADER + 6 * SOURCE_PIXEL
    );
    assert_eq!(one, solid + 7_144);
    assert_eq!(two, 2 * one);
}

#[test]
fn a_large_cell_reused_is_charged_its_decode_at_each_fill() {
    // mdi-68 re-check B N3: the cell is decoded again for each fill (up to 8.8 ns a pixel), so a
    // 1024 x 1024 brush under 1 px fills is charged its 1,048,576 pixels at SOURCE_PIXEL each time,
    // not 1 (19,000 such fills reached the 20 G cap in about 140 s). On 400 x 400 (81,920,000
    // units) three fit, a fourth does not; at 1 a cell pixel about 78 did.
    let side = 1024u32;
    let mut emf = vec![];
    let table = vec![Rgb { r: 255, g: 0, b: 0 }, Rgb { r: 0, g: 0, b: 255 }];
    let cell = push_dib(
        &mut emf,
        (side, side),
        true,
        128,
        draw::Pixels::Indexed { bits: 1, table },
        |y| vec![y as u8; 128],
    );
    let brush = Box::new(draw::Tile {
        cell,
        origin: Pt { x: 0.0, y: 0.0 },
    });
    let page = |paint: Paint, n: usize| {
        let shapes = (0..n)
            .map(|i| {
                let x = 1.0 + 2.0 * i as f32;
                painted(x, 1.0, x + 1.0, 2.0, None, paint.clone())
            })
            .collect();
        page_of(shapes, 400.0, 400.0)
    };
    let brushed = |n| {
        vector::draw(
            &page(Paint::Pattern(brush.clone(), Rule::NonZero), n),
            &emf,
            400,
            400,
            72,
        )
    };
    let solid = vector::draw(
        &page(Paint::Fill(Rgb { r: 9, g: 9, b: 9 }, Rule::NonZero), 1),
        &emf,
        400,
        400,
        72,
    )
    .unwrap()
    .used;
    let one = brushed(1).unwrap().used;
    // And the 1 px box at the shaded weight, 16 more, and SHADER (F4, N4).
    assert_eq!(
        one - solid,
        u64::from(side * side) * SOURCE_PIXEL + SHADED_PIXEL_WEIGHT - SLOW_PIXEL_WEIGHT + SHADER
    );
    assert_eq!(one - solid, 20_977_536);
    let three = brushed(3).unwrap().used;
    assert!(three > 3 * 20_971_520);
    assert!(matches!(brushed(4), Err(VectorError::TooLarge(_))));
}

#[test]
fn tiles_the_list_does_not_make_are_a_bug_never_a_panic() {
    let mut emf = vec![];
    let good = tile(&mut emf, Pt { x: 0.0, y: 0.0 });
    let bug = |t: Box<draw::Tile>, emf: &[u8]| {
        let page = page_of(
            vec![painted(
                1.0,
                1.0,
                9.0,
                9.0,
                None,
                Paint::Pattern(t, Rule::NonZero),
            )],
            16.0,
            16.0,
        );
        assert!(
            matches!(
                vector::draw(&page, emf, 16, 16, 72),
                Err(VectorError::Bug(_))
            ),
            "not a bug"
        );
    };
    for origin in [
        Pt {
            x: f32::NAN,
            y: 0.0,
        },
        Pt { x: 3.0, y: 0.0 },
        Pt { x: 0.0, y: -1.0 },
        Pt {
            x: 0.0,
            y: f32::INFINITY,
        },
    ] {
        bug(
            Box::new(draw::Tile {
                origin,
                ..*good.clone()
            }),
            &emf,
        );
    }
    // A side of 0 or past 1024, a crop of part of the cell, a strip, bits outside the EMF.
    let mut cells = vec![];
    for (w, h) in [(0, 2), (3, 0), (1025, 2), (3, 1025)] {
        cells.push(draw::Source {
            width: w,
            height: h,
            crop: draw::Crop { x: 0, y: 0, w, h },
            ..good.cell.clone()
        });
    }
    cells.push(good.cell.clone().cropped(draw::Crop {
        x: 1,
        y: 0,
        w: 2,
        h: 2,
    }));
    cells.push(draw::Source {
        bits: draw::Bits::Strip {
            span: draw::Span { start: 0, len: 4 },
        },
        ..good.cell.clone()
    });
    for cell in cells {
        bug(
            Box::new(draw::Tile {
                cell,
                ..*good.clone()
            }),
            &emf,
        );
    }
    bug(good.clone(), &emf[..2]);
}

// ---------------------------------------------------------------- the SRCINVERT trio's polygon

/// The trio's picture of [`rgb_source`] stretched over the 16 x 16 page, under `polygon` (even-odd).
fn trio(emf: &mut Vec<u8>, polygon: Path) -> draw::Picture {
    let how = draw::How::Invert {
        polygon,
        rule: Rule::EvenOdd,
    };
    pic(rgb_source(emf, true), how, 0.0, 0.0, 16.0)
}

/// The page of `picture` under clip 0 of `pieces` (device boxes), the drawing `times` times.
fn trio_page(picture: draw::Picture, pieces: &[[f32; 4]], times: usize) -> draw::Page {
    let clip = Clip {
        rect: None,
        pieces: (0..pieces.len()).collect(),
    };
    let mut page = picture_page(16.0, clip, vec![], picture);
    page.pieces = pieces
        .iter()
        .map(|&[l, t, r, b]| draw::Piece {
            path: black_box(l, t, r, b).path,
            rule: Rule::NonZero,
        })
        .collect();
    let one = page.drawings[0].clone();
    page.drawings = vec![one; times];
    page
}

#[test]
fn the_trios_picture_is_drawn_only_inside_its_polygon_and_its_pieces() {
    // Alone, then met with one piece; the polygon a box with an even-odd hole.
    for (pieces, (l, r)) in [(vec![], (4, 12)), (vec![[0.0, 0.0, 8.0, 16.0]], (4, 8))] {
        let mut emf = vec![];
        let mut polygon = black_box(4.0, 4.0, 12.0, 10.0).path;
        polygon.0.extend(black_box(5.0, 5.0, 7.0, 7.0).path.0);
        let page = trio_page(trio(&mut emf, polygon), &pieces, 1);
        let rgb = drawn_rgb(&page, &emf, 16);
        for y in 0..16 {
            for x in 0..16 {
                let want = if within(x, y, l, 4, r, 10) && !within(x, y, 5, 5, 7, 7) {
                    colour(x / 4, y / 4)
                } else {
                    WHITE
                };
                assert_eq!(px(&rgb, 16, x, y), want, "{l}..{r}: {x} {y}");
            }
        }
    }
}

#[test]
fn a_trio_builds_its_mask_each_time_and_is_never_held() {
    let mut emf = vec![];
    let picture = trio(&mut emf, black_box(4.0, 4.0, 12.0, 10.0).path);
    // Drawn on 32 x 32 (524,288 units; the page is the top left 16 x 16): on 16 x 16 (131,072)
    // two trios do not fit, each paying a build and three fills' FILL (mdi-68 F3).
    let used = |times| {
        let page = trio_page(picture.clone(), &[[0.0, 0.0, 8.0, 16.0]], times);
        vector::draw(&page, &emf, 32, 32, 72).unwrap().used
    };
    assert_eq!(used(2), 2 * used(1));
    // A plain drawing under the same pieces after a trio builds again, without the polygon.
    let mut page = trio_page(picture, &[[0.0, 0.0, 8.0, 16.0]], 1);
    let mut plain = page.drawings[0].clone();
    plain.picture = None;
    plain.shapes = vec![black_box(0.0, 0.0, 16.0, 16.0)];
    page.drawings.push(plain);
    let rgb = drawn_rgb(&page, &emf, 32);
    for y in 0..32 {
        for x in 0..32 {
            let want = if x < 8 && y < 16 { [0, 0, 0] } else { WHITE };
            assert_eq!(px(&rgb, 32, x, y), want, "{x} {y}");
        }
    }
}

#[test]
fn a_trios_polygon_the_list_does_not_make_is_a_bug_never_a_panic() {
    let mut emf = vec![];
    for polygon in [
        Path(vec![]),
        Path(vec![Segment::MoveTo(Pt { x: 1.0, y: 1.0 })]),
        Path(vec![
            Segment::MoveTo(Pt { x: 1.0, y: 1.0 }),
            Segment::LineTo(Pt {
                x: f32::NAN,
                y: 1.0,
            }),
        ]),
    ] {
        let page = trio_page(trio(&mut emf, polygon), &[], 1);
        assert!(
            matches!(
                vector::draw(&page, &emf, 16, 16, 72),
                Err(VectorError::Bug(_))
            ),
            "not a bug"
        );
    }
}

// Text runs (S6).

/// "HI" in Arial (its bundled substitute), 800 device px an em (100 output px).
fn big_text() -> Vec<Vec<u8>> {
    let mut f = font(1, "Arial");
    put32(&mut f, 12, (-800i32) as u32);
    let mut t = text_out(&[0x48, 0x49], None, 0);
    // The reference point at (400, 1600) device px.
    put32(&mut t, 36, 400);
    put32(&mut t, 40, 1600);
    vec![f, word(SELECT, 1), t]
}

#[test]
fn a_text_run_lands_on_the_same_pixels_on_each_turn() {
    let recs = big_text();
    let flat = pixels(&recs, Turn::None);
    let inked = flat.chunks(3).filter(|p| *p != WHITE).count();
    assert!(inked > 1000, "{inked}");
    for turn in TURNS {
        let rgb = pixels(&recs, turn);
        let mut off = 0;
        for y in 0..OUT[1] {
            for x in 0..OUT[0] {
                let (a, b) = (at_px(&rgb, turn, x, y), at_px(&flat, Turn::None, x, y));
                if a.iter().zip(b).any(|(p, q)| p.abs_diff(q) > 32) {
                    off += 1;
                }
            }
        }
        assert_eq!(off, 0, "{turn:?}");
    }
}

#[test]
fn a_text_run_is_cut_by_its_clip_rectangle() {
    let mut recs = big_text();
    // Clip to the left half of the H: device x 400 to 480 (output 50 to 60).
    recs.insert(0, boxed(INTERSECTCLIPRECT, [0, 0, 480, 3504]));
    let rgb = pixels(&recs, Turn::None);
    let full = pixels(&big_text(), Turn::None);
    let mut inked = 0;
    for y in 0..OUT[1] {
        for x in 0..OUT[0] {
            let (a, b) = (
                at_px(&rgb, Turn::None, x, y),
                at_px(&full, Turn::None, x, y),
            );
            if x >= 60 {
                assert_eq!(a, WHITE, "({x}, {y})");
            } else {
                assert_eq!(a, b, "({x}, {y})");
                inked += usize::from(a != WHITE);
            }
        }
    }
    assert!(inked > 100, "{inked}");
}

// ------------------------------------------- the slow weight (9Reg's ruling of 2026-12-11)

/// The units and the slow pixels of `records` drawn at 72 dpi, unturned.
fn charged(records: &[Vec<u8>]) -> (u64, u64) {
    let (page, emf) = list_and_emf(records, Turn::None);
    let drawn = vector::draw(&page, &emf, OUT[0], OUT[1], 72).unwrap();
    (drawn.used, drawn.slow)
}

/// The units and slow pixels one more `draw` adds after `head`.
fn one_more(head: &[Vec<u8>], draw: &[u8]) -> (u64, u64) {
    let mut once = head.to_vec();
    once.push(draw.to_vec());
    let mut twice = once.clone();
    twice.push(draw.to_vec());
    let (a, sa) = charged(&once);
    let (b, sb) = charged(&twice);
    (b - a, sb - sa)
}

/// The device square 0..800 (100 x 100 output pixels) as a fill.
fn box_fill() -> Vec<u8> {
    polypolygon16(&[&square(0, 0, 800, 800)])
}

/// The pixels of the 100 x 100 square a plain fill charges at 64 as maybe partly covered (§8):
/// the columns its lines span (200), its edge-rows (100 + 100 + 4) and 101 for each of its 4
/// lines. A box at 64 already (masked, pattern, picture) is not charged them again.
const SQUARE_PARTIAL: u64 = 200 + 204 + 4 * 101;

/// A plain fill of the device square: its points, its 10,000 pixels at 1, its scan.
fn plain_fill_units() -> u64 {
    let (units, slow) = one_more(&red_fill(), &box_fill());
    assert_eq!(slow, 0);
    units
}

#[test]
fn a_fill_through_a_mask_is_charged_64_times_a_plain_fill_of_the_same_area() {
    assert_eq!(SLOW_PIXEL_WEIGHT, 64);
    let plain = plain_fill_units();
    let mut head = red_fill();
    head.push(enc::emf::clip_rgn(
        5,
        &[[0, 0, 800, 800], [1600, 1600, 1680, 1680]],
    ));
    let (masked, slow) = one_more(&head, &box_fill());
    assert_eq!(slow, 10_000);
    assert_eq!(
        masked - plain,
        (SLOW_PIXEL_WEIGHT - 1) * (10_000 - SQUARE_PARTIAL)
    );
}

#[test]
fn a_pattern_fill_is_charged_80_times_a_plain_fill_of_the_same_area() {
    let plain = plain_fill_units();
    // The checker's cell, 16 x 16, is decoded and charged at each use, at SOURCE_PIXEL (F4).
    let (patterned, slow) = one_more(&checker_brush(), &box_fill());
    assert_eq!(slow, 10_000);
    assert_eq!(
        patterned - plain,
        (SHADED_PIXEL_WEIGHT - 1) * 10_000 - (SLOW_PIXEL_WEIGHT - 1) * SQUARE_PARTIAL
            + SHADER
            + 16 * 16 * SOURCE_PIXEL
    );
}

#[test]
fn a_picture_is_charged_80_times_a_plain_fill_of_the_same_area() {
    let plain = plain_fill_units();
    // Its 8 x 8 source pixels are decoded and charged at SOURCE_PIXEL (F4).
    let b = enc::emf::bmp(8, 8, 24);
    let picture = stretched(&b, [0, 0, 800, 800], [0, 0, 8, 8]);
    let (units, slow) = one_more(&[], &picture);
    assert_eq!(slow, 10_000);
    assert_eq!(
        units - plain,
        (SHADED_PIXEL_WEIGHT - 1) * 10_000 - (SLOW_PIXEL_WEIGHT - 1) * SQUARE_PARTIAL
            + SHADER
            + 8 * 8 * SOURCE_PIXEL
    );
}

/// A page of `w` x `h` output pixels whose one mask piece is a triangle over the whole page and
/// whose drawings are `fills` fills of the whole page through it.
fn masked_fills(fills: usize, w: f64, h: f64) -> draw::Page {
    let tri = Path(vec![
        Segment::MoveTo(Pt { x: 0.0, y: 0.0 }),
        Segment::LineTo(Pt {
            x: 2.0 * w as f32,
            y: 0.0,
        }),
        Segment::LineTo(Pt {
            x: 0.0,
            y: 2.0 * h as f32,
        }),
        Segment::Close,
    ]);
    masked_page(vec![tri], vec![vec![0]], &vec![0; fills], w, h)
}

#[test]
fn masked_fills_just_under_the_total_draw_and_one_more_is_too_large() {
    // 40 x 40: 819,200 units. The mask: BUILD, the piece read, PATH and 3 points at PIECE_POINT,
    // its box's 1600 pixels, its fill into the mask, FILL (one tile, mdi-68 F3), and its
    // scan: 160 sub-scanlines at 2, 84 edge-rows at 400 (the top live in row 0, the slope and
    // the left side in all 40, the 3 lines beginning in row 0), and 28 pairs at 32 (all three
    // begin in row 0; the top and the slope leave the output in x and weigh 3: 7 with
    // themselves), under the 160 swaps of its 2 lines live on each sub-scanline (43,584 in all).
    // Each fill: read, PATH and 4 points at POINT (576), 1600 pixels at 64, FILL, and its scan:
    // 160 sub-scanlines, 86 edge-rows (the sides in 40 rows, the top and bottom in one each,
    // 4 lines beginning) and 9 pairs (143,984 in all): five fit (763,504), a sixth (907,488) does
    // not.
    let drawn = vector::draw(&masked_fills(5, 40.0, 40.0), &[], 40, 40, 72).unwrap();
    assert_eq!(
        drawn.used,
        BUILD
            + PATH
            + 3 * PIECE_POINT
            + 1600
            + FILL
            + 160 * 2
            + 84 * 400
            + 28 * 32
            + 5 * (PATH
                + 4 * POINT
                + 1600 * SLOW_PIXEL_WEIGHT
                + FILL
                + 160 * 2
                + 86 * 400
                + 9 * 32)
    );
    assert_eq!(drawn.used, 763_504);
    assert_eq!(drawn.slow, 5 * 1600);
    assert!(matches!(
        vector::draw(&masked_fills(6, 40.0, 40.0), &[], 40, 40, 72),
        Err(VectorError::TooLarge(_))
    ));
}

#[test]
fn a_thousand_masked_whole_page_fills_are_too_large_after_seven_drawn() {
    // 2000 x 2000: 2,048,000,000 units; the mask's box 4,000,000; each fill 4,000,000 pixels at 64
    // (256,000,000) and its points: the eighth fill's charge is past the total before it is drawn,
    // so seven are drawn, where the weight 1 let about 510 through (some 50 s of tiny-skia's masked
    // pipeline in release, against about 1 s).
    let start = std::time::Instant::now();
    assert!(matches!(
        vector::draw(&masked_fills(1000, 2000.0, 2000.0), &[], 2000, 2000, 72),
        Err(VectorError::TooLarge(_))
    ));
    println!(
        "1000 masked fills at 2000 x 2000: too-large in {:.2} s",
        start.elapsed().as_secs_f64()
    );
    let under = vector::draw(&masked_fills(7, 2000.0, 2000.0), &[], 2000, 2000, 72).unwrap();
    assert_eq!(under.slow, 7 * 4_000_000);
}

// ------------------------------------------- strokes, dashes and glyphs through a mask (review B2, B7)

/// A geometric pen 16 device px wide, flat ends: solid, or dashed (48, 32).
fn geometric_pen(dashed: bool) -> Vec<Vec<u8>> {
    let p = if dashed {
        with32(ext_pen(4, 0x0001_0207, &[48, 32]), 32, 16)
    } else {
        with32(ext_pen(4, 0x0001_0200, &[]), 32, 16)
    };
    vec![p, word(SELECT, 4)]
}

#[test]
fn a_stroke_a_dashed_stroke_and_a_glyph_through_a_mask_are_charged_at_the_slow_weight() {
    let line = poly16(POLYLINE16, &[(80, 200), (1200, 900)]);
    let text = big_text();
    let cases = [
        ("stroke", geometric_pen(false), line.clone()),
        ("dashed", geometric_pen(true), line),
        ("glyph", text[..2].to_vec(), text[2].clone()),
        // Background mode transparent (record 18 at 1): no background box, the glyphs alone.
        (
            "glyph alone",
            [text[..2].to_vec(), vec![word(18, 1)]].concat(),
            text[2].clone(),
        ),
    ];
    for (name, head, draw) in cases {
        let (plain, plain_slow) = one_more(&head, &draw);
        let mut masked_head = head.clone();
        masked_head.push(enc::emf::clip_rgn(
            5,
            &[[0, 0, 2000, 2000], [2400, 3000, 2480, 3080]],
        ));
        let (masked, slow) = one_more(&masked_head, &draw);
        assert_eq!(plain_slow, 0, "{name}");
        // Every box drawn through the mask is at 64: well past the plain one's partial pixels.
        assert!(slow > 100, "{name}: {slow}");
        assert!(masked > plain, "{name}: {masked} {plain}");
    }
}

/// A page of one dashed stroke (entries `dash`) along `path`, 10 x 10 output pixels.
fn dashed_page(path: Path, dash: Vec<f32>) -> draw::Page {
    let stroke = Stroke {
        color: Rgb { r: 0, g: 0, b: 0 },
        width: 1.0,
        cap: draw::Cap::Butt,
        join: draw::Join::Bevel,
        miter_limit: 10.0,
        dash: Some(dash),
    };
    page_of(
        vec![Shape {
            path,
            paint: Paint::Stroke(stroke),
        }],
        10.0,
        10.0,
    )
}

#[test]
fn a_dashed_line_outside_the_box_is_charged_16_and_its_phase_steps_for_each_line() {
    // 9 lines far below the page (past its margin): each 16, and 2 x 2 entries + 2 for the steps.
    let mut segs = vec![Segment::MoveTo(Pt { x: 0.0, y: 5000.0 })];
    for i in 1..10 {
        segs.push(Segment::LineTo(Pt {
            x: 7.0 * i as f32,
            y: 5000.0 + (i % 2) as f32,
        }));
    }
    let drawn = vector::draw(&dashed_page(Path(segs), vec![3.0, 2.0]), &[], 10, 10, 72).unwrap();
    assert_eq!(drawn.used, 9 * (16 + 2 * 2 + 2));
}

#[test]
fn a_dashed_curve_is_charged_16_for_each_line_it_is_cut_into() {
    let ctrl = [
        [0.0, 5000.0],
        [400.0, 6000.0],
        [800.0, 4000.0],
        [1200.0, 5000.0],
    ];
    let lines = mdi_convert::render::cut::curve_lines(&ctrl).min(256);
    assert!(lines > 50, "{lines}");
    let p = |q: [f64; 2]| Pt {
        x: q[0] as f32,
        y: q[1] as f32,
    };
    let path = Path(vec![
        Segment::MoveTo(p(ctrl[0])),
        Segment::CubicTo(p(ctrl[1]), p(ctrl[2]), p(ctrl[3])),
    ]);
    let drawn = vector::draw(&dashed_page(path, vec![3.0, 2.0]), &[], 10, 10, 72).unwrap();
    assert_eq!(drawn.used, lines * (16 + 2 * 2 + 2));
}

// ------------------------------------------- the scan converter's edge-rows (review B1)

/// A closed zig-zag of `n` points between y = 0 and y = `h`, x stepping across `w`.
fn zig_zag(n: usize, w: f32, h: f32) -> Path {
    let mut segs = Vec::new();
    for i in 0..n {
        let x = i as f32 / n as f32 * w;
        let y = if i % 2 == 0 { 0.0 } else { h };
        let pt = Pt { x, y };
        segs.push(if i == 0 {
            Segment::MoveTo(pt)
        } else {
            Segment::LineTo(pt)
        });
    }
    segs.push(Segment::Close);
    Path(segs)
}

/// The scan's charge of `path` (identity map) on a `w` × `h` output, by part.
fn scan_of(path: &draw::Path, w: u32, h: u32) -> mdi_convert::render::charge::Scan {
    use mdi_convert::render::charge::{Meter, ScanBuf, charge_scan};
    use mdi_convert::render::cut::{Affine, pieces};
    let id = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let path = tiny_path(path).unwrap().unwrap();
    let r = path.bounds();
    let area = [r.left(), r.top(), r.right(), r.bottom()].map(f64::from);
    let mut meter = Meter::new(u64::MAX);
    charge_scan(
        &mut meter,
        &mut ScanBuf::default(),
        |f| pieces(&path, id, f),
        area,
        w,
        h,
    )
    .unwrap()
}

/// A path through `pts`, closed when `close`.
fn polyline(pts: &[(f32, f32)], close: bool) -> draw::Path {
    let mut segs: Vec<Segment> = pts
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            let pt = Pt { x, y };
            if i == 0 {
                Segment::MoveTo(pt)
            } else {
                Segment::LineTo(pt)
            }
        })
        .collect();
    if close {
        segs.push(Segment::Close);
    }
    draw::Path(segs)
}

/// A closed zig-zag of `n` points in a box `w` × `h` at (`x0`, `y0`); when `cross`, each second
/// point mirrored in x, so the lines going down cross each other and so do those going up.
fn crossing(n: usize, x0: f32, y0: f32, w: f32, h: f32, cross: bool) -> draw::Path {
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let f = i as f32 / n as f32 * w;
            let x = if cross && i % 2 == 1 { w - f } else { f };
            (x0 + x, y0 + if i % 2 == 0 { 0.0 } else { h })
        })
        .collect();
    polyline(&pts, true)
}

#[test]
fn a_zig_zag_is_charged_by_the_rows_its_edges_span() {
    use mdi_convert::render::charge::{CROSS, EDGE_ROW, STEP, TILE};
    use mdi_convert::render::cut::{Affine, edges};
    let id = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    // 64 points: 63 lines and the closing one (from the last point, at y = 100, back to the
    // first), each across the 100 rows; plus one row a line.
    let path = tiny_path(&zig_zag(64, 100.0, 100.0)).unwrap().unwrap();
    let e = edges(&path, id, 200, 200);
    assert_eq!(e.lines, 64);
    assert_eq!(e.rows, 64 * 100 + 64);
    // Under the page's 200 rows, only the rows within it count.
    let tall = tiny_path(&zig_zag(64, 100.0, 1000.0)).unwrap().unwrap();
    assert_eq!(edges(&tall, id, 200, 200).rows, 64 * 200 + 64);
    // The scan: each line's rows 0 .. 100 and the row it begins in, at 400 units while the
    // live lines are few; its pairs share rows.
    let s = scan_of(&zig_zag(64, 100.0, 100.0), 200, 200);
    assert_eq!(s.rows, (64 * 100 + 64) * EDGE_ROW);
    assert_eq!(s.items, 64);
    assert_eq!(s.pairs_rows, 64 * 65 / 2);
    assert_eq!(s.tiles, 1);
    let s = scan_of(&zig_zag(64, 100.0, 1000.0), 200, 200);
    assert_eq!(s.rows, (64 * 200 + 64) * EDGE_ROW);
    // Past 800 lines live in a row, half of them an edge-row, at most twice the box's width.
    let wide = scan_of(&zig_zag(4000, 5000.0, 10.0), 9000, 100);
    assert_eq!(wide.rows, (4000 * 10 + 4000) * 2000);
    let narrow = scan_of(&zig_zag(4000, 500.0, 10.0), 9000, 100);
    assert_eq!(narrow.rows, (4000 * 10 + 4000) * 1000);
    // Once more for each tile column past 8,191 px, the pairs too; the sub-scanlines once.
    let s = scan_of(
        &zig_zag(64, 100.0, 100.0),
        u32::try_from(TILE).unwrap() + 1,
        200,
    );
    assert_eq!(s.tiles, 2);
    assert_eq!(
        s.units(),
        (s.rows + s.pairs() * CROSS) * 2 + 64 * 256 * 2 + s.steps * STEP
    );
    // Drawn: the two zig-zags of the same points differ by their edge-rows' units.
    let used = |path: Path| {
        vector::draw(&page_of(vec![fill(path)], 200.0, 200.0), &[], 200, 200, 72)
            .unwrap()
            .used
    };
    let (short, long) = (
        used(zig_zag(64, 100.0, 50.0)),
        used(zig_zag(64, 100.0, 100.0)),
    );
    assert!(long - short >= 64 * 50 * EDGE_ROW, "{short} {long}");
}

#[test]
fn edges_that_cross_in_a_short_box_are_charged_for_each_pair_that_can_cross() {
    // mdi-68 re-check B, N2: tiny-skia walks an edge back one place for each edge it crosses, and
    // no box width bounds that. 2,048 points mirrored in a 100 x 4 box: about 2048^2 / 4 crossings.
    use mdi_convert::render::charge::{CROSS, EDGE_ROW};
    let n: u64 = 2048;
    let cross = scan_of(&crossing(2048, 10.0, 10.0, 100.0, 4.0, true), 200, 200);
    assert_eq!(cross.items, n);
    let pairs = cross.pairs_box.unwrap();
    assert!(pairs >= n * n / 4, "{pairs}");
    assert!(cross.units() >= cross.rows + n * n / 4 * CROSS);
    // Drawn, the page is charged them: the old charge, its edge-rows at 400 (half the lines
    // capped at twice the box's width, 202), was about 5e6 units here.
    let page = page_of(
        vec![fill(crossing(2048, 10.0, 10.0, 100.0, 4.0, true))],
        1000.0,
        1000.0,
    );
    let used = vector::draw(&page, &[], 1000, 1000, 72).unwrap().used;
    assert!(used >= n * n / 4 * CROSS, "{used}");
    // The same points not mirrored cross nothing; each line's box meets only its neighbours'.
    let zig = scan_of(&crossing(2048, 10.0, 10.0, 100.0, 4.0, false), 200, 200);
    assert!(zig.pairs() * 8 < pairs, "{} {pairs}", zig.pairs());
    assert!(zig.units() * 4 < cross.units());
    // 65,536 points in 100 x 4 px (review B: 14 s, 1.3 % of a 120 Mpx page's units) are past the
    // total of a 2000 x 2000 page before anything is drawn.
    let start = std::time::Instant::now();
    let page = page_of(
        vec![fill(crossing(65_536, 10.0, 10.0, 100.0, 4.0, true))],
        2000.0,
        2000.0,
    );
    assert!(matches!(
        vector::draw(&page, &[], 2000, 2000, 72),
        Err(VectorError::TooLarge(_))
    ));
    assert!(start.elapsed().as_secs_f64() < 5.0);
    // A small path's pairs are counted from its rows: no count of boxes.
    let tri = scan_of(
        &polyline(&[(0.0, 0.0), (50.0, 0.0), (0.0, 50.0)], true),
        100,
        100,
    );
    assert_eq!(tri.pairs_box, None);
    assert_eq!(tri.rows, (2 * 50 + 1 + 3) * EDGE_ROW);
}

#[test]
fn a_long_path_whose_lines_do_not_share_rows_or_boxes_is_charged_400_an_edge_row() {
    // mdi-68 re-check B, N5: a plotted curve, a border or a spring. The old charge took half of all
    // the lines as live in every row.
    use mdi_convert::render::charge::{CROSS, EDGE_ROW};
    use mdi_convert::render::cut::{Affine, edges};
    // A curve plotted down the page, 4,000 points 2 px apart, 3000 px wide: 2 to 3 lines a row.
    let pts: Vec<(f32, f32)> = (0..4000)
        .map(|i| (1500.0 + 1400.0 * (i as f32 / 300.0).sin(), i as f32 * 2.0))
        .collect();
    let s = scan_of(&polyline(&pts, false), 3100, 8100);
    let path = tiny_path(&polyline(&pts, false)).unwrap().unwrap();
    let e = edges(&path, Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]), 3100, 8100);
    // Each edge-row at 400 (integer rows: at most one more a line than `edges` counts) ...
    assert!(
        s.rows <= (e.rows + e.lines) * EDGE_ROW,
        "{} {}",
        s.rows,
        e.rows
    );
    // ... where the old took half the lines, 2000, an edge-row.
    assert!(s.units() * 4 < e.rows * 2000, "{}", s.units());
    // A spring: 2,000 points 4 px apart, 30 px high, every line in the same 31 rows.
    let pts: Vec<(f32, f32)> = (0..2000)
        .map(|i| (i as f32 * 4.0, if i % 2 == 0 { 0.0 } else { 30.0 }))
        .collect();
    let s = scan_of(&polyline(&pts, false), 8100, 100);
    assert_eq!(s.items, 2000);
    let pairs = s.pairs_box.unwrap();
    // Each line's box meets its two neighbours' and its own; the closing line across the box
    // meets all.
    assert!(pairs < 8 * 2000, "{pairs}");
    assert!(s.pairs_rows > 1_000_000);
    assert!(s.units() < s.rows + 2000 * 256 + 8 * 2000 * CROSS);
}

#[test]
fn a_zig_zag_far_past_the_total_is_too_large_before_it_is_drawn() {
    // 65,536 edges over 2000 x 2000: about 1.3e8 edge-rows at 4000 units, against 2.048e9; filled,
    // it would take minutes (mdi-65 review B1: 4.2 us an edge-row at this many edges).
    let start = std::time::Instant::now();
    let page = page_of(vec![fill(zig_zag(65_536, 2000.0, 2000.0))], 2000.0, 2000.0);
    assert!(matches!(
        vector::draw(&page, &[], 2000, 2000, 72),
        Err(VectorError::TooLarge(_))
    ));
    let s = start.elapsed().as_secs_f64();
    assert!(s < 1.0, "{s}");
}

// The fixed charges of mdi-68 F3 (spec 0001 §8): each test fails with its constant set to 0.

/// A closed polygon of `points`.
fn polygon(points: &[(f32, f32)]) -> Path {
    let mut segs: Vec<Segment> = points
        .iter()
        .map(|&(x, y)| Segment::LineTo(Pt { x, y }))
        .collect();
    if let Some(Segment::LineTo(p)) = segs.first().cloned() {
        segs[0] = Segment::MoveTo(p);
    }
    segs.push(Segment::Close);
    Path(segs)
}

/// A figure of `n` points, all at x in [-5000, -3000] (past the margin: cut to nothing).
fn past_margin_figure(n: usize) -> Path {
    let mut segs = vec![Segment::MoveTo(Pt { x: -5000.0, y: 0.0 })];
    for i in 1..n {
        segs.push(Segment::LineTo(Pt {
            x: -5000.0 + (i % 57) as f32 * 30.0,
            y: (i / 57) as f32 + (i % 2) as f32,
        }));
    }
    segs.push(Segment::Close);
    Path(segs)
}

#[test]
fn a_fill_drawn_pays_fill_for_each_of_tiny_skias_tiles() {
    // A triangle under one pixel at the top left corner, drawn on outputs that differ in their
    // tiles (8191 px a side at most): FILL for each.
    let tri = polygon(&[(0.0, 0.0), (0.5, 0.0), (0.0, 0.5)]);
    let used = |w: u32, h: u32| {
        let page = page_of(vec![fill(tri.clone())], f64::from(w), f64::from(h));
        vector::draw(&page, &[], w, h, 72).unwrap().used
    };
    // 16 x 16 at the least: a smaller output's total (512 a pixel) is under one FILL.
    let one = used(16, 16);
    assert!(one >= PATH + 3 * POINT + FILL);
    // Tiles down the output: the scan's charge is the same (its edges are charged again for each
    // column of tiles they cross, not each row), so only FILL differs.
    for (w, h, n) in [
        (16, 8191, 1),
        (16, 8192, 2),
        (16, 16_382, 2),
        (16, 16_383, 3),
    ] {
        assert_eq!(tiles(w, h), n);
        assert_eq!(used(w, h) - one, (n - 1) * FILL, "{w} x {h}");
        assert_eq!(used(w, h) - one, (n - 1) * 6000, "{w} x {h}");
    }
    // Across, FILL and the triangle's scan again for its second column.
    assert!(used(8192, 16) - one > 6000);
    // The page review B N1 timed: four tiles, 4 x 6000 for each fill.
    assert_eq!(tiles(9214, 13_018), 4);
}

#[test]
fn a_fill_wholly_in_the_margin_is_not_filled_and_pays_no_fill() {
    // The triangle's box grown by a pixel ends at x = -0.01: it misses the output, so it is not
    // filled; the shape pays its path read, PATH and 3 points at POINT, and nothing more.
    let out = polygon(&[(-1.5, 2.0), (-1.01, 2.0), (-1.01, 3.0)]);
    // Grown by a pixel, this one reaches x = 0.5: filled (tiny-skia draws nothing of it either),
    // and it pays FILL; its own box misses the output, so no scan.
    let near = polygon(&[(-0.9, 2.0), (-0.5, 2.0), (-0.5, 3.0)]);
    let white = vector::draw(&page_of(vec![], 8.0, 8.0), &[], 8, 8, 72).unwrap();
    for (tri, units) in [(out, PATH + 3 * POINT), (near, PATH + 3 * POINT + FILL)] {
        let page = page_of(vec![fill(tri.clone())], 8.0, 8.0);
        let drawn = vector::draw(&page, &[], 8, 8, 72).unwrap();
        assert_eq!(drawn.used, units);
        // The same pixels as the page without it, and as tiny-skia's own fill of it.
        let mut skia = tiny_skia::Pixmap::new(8, 8).unwrap();
        skia.fill(tiny_skia::Color::WHITE);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(9, 9, 9, 255);
        paint.anti_alias = true;
        let path = tiny_path(&tri).unwrap().unwrap();
        skia.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for y in 0..8 {
            drawn.rgb_row(y, &mut a);
            white.rgb_row(y, &mut b);
            assert_eq!(a, b, "row {y}");
            let row: Vec<u8> = skia.data()[y as usize * 32..(y as usize + 1) * 32]
                .chunks(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            assert_eq!(a, row, "row {y}");
        }
    }
    assert_eq!(PATH + 3 * POINT, 560);
    assert_eq!(PATH + 3 * POINT + FILL, 6560);
}

#[test]
fn a_shape_read_pays_path_apart_from_its_points() {
    // Triangles in the margin (never filled): each PATH (512) and 3 points at POINT (48).
    let tri = || fill(polygon(&[(-10.0, 0.0), (-5.0, 0.0), (-5.0, 3.0)]));
    let one = vector::draw(&page_of(vec![tri()], 4.0, 4.0), &[], 4, 4, 72)
        .unwrap()
        .used;
    let two = vector::draw(&page_of(vec![tri(), tri()], 4.0, 4.0), &[], 4, 4, 72)
        .unwrap()
        .used;
    assert_eq!(one, 560);
    assert_eq!(two - one, PATH + 3 * POINT);
}

#[test]
fn a_cut_pays_path_and_cut_point_a_point_it_walks() {
    // A figure past the margin: read (PATH, POINT a point), then cut to the page grown by the
    // margin (PATH, CUT_POINT a point), which leaves nothing to fill.
    let used = |n: usize| {
        let page = page_of(vec![fill(past_margin_figure(n))], 4.0, 4.0);
        vector::draw(&page, &[], 4, 4, 72).unwrap().used
    };
    assert_eq!(used(3), PATH + 3 * POINT + PATH + 3 * CUT_POINT);
    assert_eq!(used(3), 1360);
    // 10 points more: 10 x (16 + 96).
    assert_eq!(used(13) - used(3), 10 * (POINT + CUT_POINT));
    assert_eq!(used(13) - used(3), 1120);
}

#[test]
fn a_mask_build_pays_build_each_time_and_piece_point_a_point_of_each_piece() {
    // Pieces in the margin (never filled, an empty mask: the drawings' squares are not charged).
    let fig = |n| off_page_figure(n);
    let draw_used = |page: &draw::Page| vector::draw(page, &[], 4, 4, 72).unwrap().used;
    // One build of 10 points: BUILD, PATH, 10 x PIECE_POINT.
    let one = draw_used(&masked_page(vec![fig(10)], vec![vec![0]], &[0], 4.0, 4.0));
    assert_eq!(one, BUILD + PATH + 10 * PIECE_POINT);
    assert_eq!(one, 1504);
    // Two pieces in one set, one build, against the two in two sets, two builds: one BUILD more.
    let together = draw_used(&masked_page(
        vec![fig(10), fig(10)],
        vec![vec![0, 1]],
        &[0],
        4.0,
        4.0,
    ));
    let apart = draw_used(&masked_page(
        vec![fig(10), fig(10)],
        vec![vec![0], vec![1]],
        &[0, 1],
        4.0,
        4.0,
    ));
    assert_eq!(apart - together, BUILD);
    // Back and forth, three builds: each reads its piece again, 10 points more each 480 more.
    let thrice = |n| {
        draw_used(&masked_page(
            vec![fig(n), fig(n)],
            vec![vec![0], vec![1]],
            &[0, 1, 0],
            4.0,
            4.0,
        ))
    };
    assert_eq!(thrice(20) - thrice(10), 3 * 10 * PIECE_POINT);
    assert_eq!(thrice(20) - thrice(10), 1440);
}

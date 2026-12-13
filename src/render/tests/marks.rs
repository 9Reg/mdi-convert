//! S3's tests: the marks over a picture page (MDI-FORMAT §13.4 to 13.6), on made-up pages and marks,
//! pixel-exact against numbers worked by hand from §13's words; the order, and the page's 16 × cap.

use crate::font::Faces;
use crate::marks::area::Sheet;
use crate::marks::layout;
use crate::marks::{Mark, Note, Rect, Scale, Stroke, Tool};
use crate::render::marks::{Canvas, Fate, MarkError};

/// The marks drawn with no document fonts (a note's text, if any, in the bundled face).
fn draw(c: &mut Canvas, marks: &[Mark], s: Sheet, drawn: u64) -> Result<Vec<Fate>, MarkError> {
    crate::render::marks::draw(c, marks, s, drawn, 0, &mut Faces::open(None))
}

fn page(w: usize, h: usize, v: u8) -> Canvas {
    let mut c = Canvas::new(w as u32, h as u32).unwrap();
    c.rgb.resize(w * h * 3, v);
    c
}

fn sheet(c: &Canvas, dpi: f64) -> Sheet {
    Sheet {
        width: c.width as i64,
        height: c.height as i64,
        dpi_x: dpi,
        dpi_y: dpi,
    }
}

fn at(c: &Canvas, x: usize, y: usize) -> [u8; 3] {
    let i = (y * c.width + x) * 3;
    [c.rgb[i], c.rgb[i + 1], c.rgb[i + 2]]
}

fn rect() -> Rect {
    Rect {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    }
}

fn stroke(tool: Tool, colour: u32, points: &[[f64; 2]]) -> Mark {
    let (width, height) = match tool {
        Tool::Highlighter => (3, 175),
        Tool::Pen => (15, 15),
    };
    Mark::Stroke(Stroke {
        tool,
        colour,
        width,
        height,
        points: points.to_vec(),
        bounds: rect(),
    })
}

fn note(fill: u32, opacity: u8, [x, y, width, height]: [i32; 4]) -> Mark {
    let bounds = Rect {
        x,
        y,
        width,
        height,
    };
    Mark::Note(Note {
        bounds,
        hosted: bounds,
        transform: None,
        fill,
        opacity,
        rtf: Vec::new(),
    })
}

/// r(a) of §13.5, as its words say.
fn r(a: u32) -> u32 {
    (2 * a + 255) / 510
}

const YELLOW: u32 = 0x0000_ffff;
const RED: u32 = 0x0000_00ff;

#[test]
fn a_highlighter_point_is_its_tip_rectangle_anded_with_the_page() {
    // 254 dpi: w = max(1, 0.3) = 1, h = 17.5. Left, right = 10, 11; top = floor(20 - 8.75 + 0.5064)
    // = 11, bottom = floor(29.2564) = 29.
    let mut c = page(30, 40, 0x80);
    let s = sheet(&c, 254.0);
    let fates = draw(
        &mut c,
        &[stroke(Tool::Highlighter, YELLOW, &[[10.0, 20.0]])],
        s,
        0,
    )
    .unwrap();
    assert_eq!(fates, [Fate::Drawn]);
    for y in 0..40 {
        for x in 0..30 {
            let inside = x == 10 && (11..29).contains(&y);
            let want = if inside { [0x80, 0x80, 0] } else { [0x80; 3] };
            assert_eq!(at(&c, x, y), want, "({x}, {y})");
        }
    }
}

#[test]
fn the_highlighter_rows_take_e() {
    // y - 8.75 + 0.5 = 10.995: without e the top is row 10, with e = 0.0064 row 11.
    let mut c = page(30, 40, 255);
    let s = sheet(&c, 254.0);
    draw(
        &mut c,
        &[stroke(Tool::Highlighter, 0, &[[10.0, 19.245]])],
        s,
        0,
    )
    .unwrap();
    assert_eq!(at(&c, 10, 10), [255; 3]);
    assert_eq!(at(&c, 10, 11), [0; 3]);
    assert_eq!(at(&c, 10, 27), [0; 3]);
    assert_eq!(at(&c, 10, 28), [255; 3]);
}

#[test]
fn a_highlighter_segment_is_the_hull_of_its_two_tips() {
    // Tips [10, 11, 11, 29] and [20, 21, 21, 39]: the right edge (11, 11)-(21, 21) is R = r for
    // rows 11..21, then 21; the left edge x = 10, then (10, 29)-(20, 39): L = r - 19 from row 29.
    let mut c = page(30, 45, 255);
    let s = sheet(&c, 254.0);
    draw(
        &mut c,
        &[stroke(Tool::Highlighter, 0, &[[10.0, 20.0], [20.0, 30.0]])],
        s,
        0,
    )
    .unwrap();
    for y in 0..45i64 {
        let (l, r) = if !(11..39).contains(&y) {
            (0, 0)
        } else {
            (
                if y < 29 { 10 } else { y - 19 },
                if y < 21 { y } else { 21 },
            )
        };
        for x in 0..30i64 {
            let want = if (l..r).contains(&x) {
                [0; 3]
            } else {
                [255; 3]
            };
            assert_eq!(at(&c, x as usize, y as usize), want, "({x}, {y})");
        }
    }
}

#[test]
fn a_highlighter_colour_not_of_0_and_255_is_left_out() {
    let mut c = page(30, 40, 200);
    let s = sheet(&c, 254.0);
    let fates = draw(
        &mut c,
        &[stroke(Tool::Highlighter, 0x0080ff, &[[10.0, 20.0]])],
        s,
        0,
    )
    .unwrap();
    assert_eq!(fates, [Fate::LeftOut]);
    assert!(c.rgb.iter().all(|&v| v == 200));
}

#[test]
fn a_pen_dot_is_solid_inside_untouched_outside_and_r_composited_between() {
    // 2540 dpi: d = 15 px, r = 7.5, about (20.5, 20.5). The pixel (20, 20) lies wholly inside: 32
    // samples, alpha 255, the colour. (5, 5) is far out. A pixel cut by the edge has 0 < c < 32,
    // and its value is r(colour × a) + r(page × (255 − a)) for a = ⌊(510 c + 32) / 64⌋ of some c.
    // 100 rows, not 41: the page's cap holds the disc's box at a pen's weight of 192.
    let mut c = page(41, 100, 100);
    let s = sheet(&c, 2540.0);
    let fates = draw(&mut c, &[stroke(Tool::Pen, RED, &[[20.0, 20.0]])], s, 0).unwrap();
    assert_eq!(fates, [Fate::Drawn]);
    assert_eq!(at(&c, 20, 20), [255, 0, 0]);
    assert_eq!(at(&c, 5, 5), [100; 3]);
    let alphas: Vec<u32> = (0..=32).map(|n| (510 * n + 32) / 64).collect();
    let mut partial = 0;
    for y in 0..41 {
        for x in 0..41 {
            let p = at(&c, x, y);
            if p == [100; 3] || p == [255, 0, 0] {
                continue;
            }
            partial += 1;
            let ok = alphas.iter().any(|&a| {
                [
                    r(255 * a) + r(100 * (255 - a)),
                    r(100 * (255 - a)),
                    r(100 * (255 - a)),
                ] == [u32::from(p[0]), u32::from(p[1]), u32::from(p[2])]
            });
            assert!(ok, "({x}, {y}) {p:?}");
        }
    }
    assert!(partial > 0);
    // The disc reaches 7.5 px from its centre and no further: row 20 is touched from column 13 to 28.
    assert_eq!(at(&c, 12, 20), [100; 3]);
    assert_eq!(at(&c, 29, 20), [100; 3]);
    assert_ne!(at(&c, 13, 20), [100; 3]);
}

#[test]
fn a_pen_coverage_of_half_a_pixel_is_16_samples() {
    // A horizontal pen segment from x = 0 to 40 at y = 9.5 (moved: 10.0), d = 15 at 2540 dpi: its
    // quadrilateral spans y = 2.5 .. 17.5 exactly (1/16 px), so row 2 has its lower 2 sample rows in
    // (y = 2.5, 2.75): c = 16, alpha 128; row 17 its upper 2 (17.0, 17.25): the same.
    // 400 rows, not 20: the page's cap holds the segment's boxes at a pen's weight of 192.
    let mut c = page(60, 400, 255);
    let s = sheet(&c, 2540.0);
    draw(
        &mut c,
        &[stroke(Tool::Pen, 0, &[[10.0, 9.5], [40.0, 9.5]])],
        s,
        0,
    )
    .unwrap();
    let a = (510 * 16 + 32) / 64;
    assert_eq!(a, 128);
    let v = r(255 * (255 - a)) as u8;
    assert_eq!(at(&c, 25, 2), [v; 3]);
    assert_eq!(at(&c, 25, 17), [v; 3]);
    assert_eq!(at(&c, 25, 1), [255; 3]);
    assert_eq!(at(&c, 25, 10), [0; 3]);
    assert_eq!(at(&c, 25, 18), [255; 3]);
}

#[test]
fn note_fills_at_0_127_128_and_255() {
    // 1000 dpi: BoundingRect in pixels. Page 200; yellow over it.
    for opacity in [0u8, 127, 128, 255] {
        let mut c = page(10, 10, 200);
        let s = sheet(&c, 1000.0);
        let fates = draw(&mut c, &[note(YELLOW, opacity, [2, 3, 4, 5])], s, 0).unwrap();
        let o = u32::from(opacity);
        let in_box = |ch: u32| (r(ch * o) + r(200 * (255 - o))) as u8;
        for y in 0..10 {
            for x in 0..10 {
                let inside = (2..6).contains(&x) && (3..8).contains(&y);
                let want = if inside {
                    [in_box(255), in_box(255), in_box(0)]
                } else {
                    [200; 3]
                };
                assert_eq!(at(&c, x, y), want, "{opacity} ({x}, {y})");
            }
        }
        let fate = if opacity == 0 {
            Fate::Nothing
        } else {
            Fate::Drawn
        };
        assert_eq!(fates, [fate]);
    }
    // By hand at 128: r(255 x 128) = 128, r(200 x 127) = 100.
    let mut c = page(10, 10, 200);
    let s = sheet(&c, 1000.0);
    draw(&mut c, &[note(YELLOW, 128, [0, 0, 1, 1])], s, 0).unwrap();
    assert_eq!(at(&c, 0, 0), [228, 228, 100]);
}

#[test]
fn marks_are_drawn_in_document_order() {
    // A white fill then a black highlighter: black; the other way: white.
    let marks = [
        note(0xff_ffff, 255, [0, 0, 100, 160]),
        stroke(Tool::Highlighter, 0, &[[7.0, 20.0]]),
    ];
    let mut c = page(30, 40, 50);
    let s = sheet(&c, 254.0);
    draw(&mut c, &marks, s, 0).unwrap();
    assert_eq!(at(&c, 7, 20), [0; 3]);
    let mut c = page(30, 40, 50);
    let reversed = [marks[1].clone(), marks[0].clone()];
    draw(&mut c, &reversed, s, 0).unwrap();
    assert_eq!(at(&c, 7, 20), [255; 3]);
}

#[test]
fn past_16_times_the_page_s_pixels_the_mark_and_the_page_s_rest_are_left_out() {
    // A 4 x 4 page: 256 drawn pixels. Sixteen whole-page fills reach it; the 17th passes it, and a
    // 1-pixel fill after it is left out too. Off the page is nothing, even past the cap.
    let mut marks: Vec<Mark> = (0..16).map(|_| note(0, 255, [0, 0, 4, 4])).collect();
    marks.push(note(0xff_ffff, 255, [0, 0, 4, 4]));
    marks.push(note(0xff_ffff, 255, [0, 0, 1, 1]));
    marks.push(note(0xff_ffff, 255, [10, 10, 1, 1]));
    let mut c = page(4, 4, 99);
    let s = sheet(&c, 1000.0);
    let fates = draw(&mut c, &marks, s, 0).unwrap();
    assert!(fates[..16].iter().all(|f| *f == Fate::Drawn));
    assert_eq!(fates[16..], [Fate::LeftOut, Fate::LeftOut, Fate::Nothing]);
    assert!(c.rgb.iter().all(|&v| v == 0));
    // A BLCT page's shapes go first: with 250 drawn, the first fill (16) passes.
    let mut c = page(4, 4, 99);
    let fates = draw(&mut c, &marks[..1], s, 250).unwrap();
    assert_eq!(fates, [Fate::LeftOut]);
}

#[test]
fn a_mark_off_the_page_draws_nothing_and_is_no_fault() {
    let mut c = page(10, 10, 7);
    let s = sheet(&c, 254.0);
    let marks = [
        stroke(Tool::Pen, 0, &[[-100.0, -100.0], [-90.0, -100.0]]),
        stroke(Tool::Highlighter, 0x0080ff, &[[500.0, 500.0]]),
    ];
    assert_eq!(
        draw(&mut c, &marks, s, 0).unwrap(),
        [Fate::Nothing, Fate::Nothing]
    );
    assert!(c.rgb.iter().all(|&v| v == 7));
}

// S6 item 3: a note's text over its fill, in the bundled face (no document fonts, no search).

/// A note at `[x, y, width, height]` units, its text the RTF `rtf`, under `transform`.
fn text_note(rtf: &[u8], opacity: u8, b: [i32; 4], transform: Option<Scale>) -> Mark {
    let Mark::Note(mut n) = note(YELLOW, opacity, b) else {
        unreachable!()
    };
    n.rtf = rtf.to_vec();
    n.transform = transform;
    Mark::Note(n)
}

/// The box of the pixels not white, `[left, top, right, bottom)`.
fn ink(c: &Canvas) -> Option<[usize; 4]> {
    let mut b: Option<[usize; 4]> = None;
    for y in 0..c.height {
        for x in 0..c.width {
            if at(c, x, y) != [255; 3] {
                b = Some(match b {
                    None => [x, y, x + 1, y + 1],
                    Some([l, t, r, bo]) => [l.min(x), t.min(y), r.max(x + 1), bo.max(y + 1)],
                });
            }
        }
    }
    b
}

/// The lines the writer lays `text` out in, in the bundled face, in a box `width` units wide.
fn lines_of(text: &str, width: i32) -> (Vec<layout::Glyph>, Vec<layout::Line>) {
    let face = crate::draw::note_face(&mut Faces::open(None)).unwrap();
    let m = layout::measure(text, &face.font, face.letters).unwrap();
    let lines = layout::wrap(&m.glyphs, f64::from(width) - 2.0 * layout::SIDE).unwrap();
    (m.glyphs, lines)
}

#[test]
fn a_notes_text_lands_inside_its_text_box_at_two_dpi_over_an_invisible_fill() {
    let b = [100, 100, 1500, 400];
    let (_, lines) = lines_of("Hello", b[2]);
    let hosted = Rect {
        x: b[0],
        y: b[1],
        width: b[2],
        height: b[3],
    };
    let [l, t, r, bo] = layout::text_box(&lines, hosted).unwrap();
    for dpi in [100.0, 300.0] {
        let side = (2.0 * dpi) as usize;
        let mut c = page(side, side / 2, 255);
        let s = sheet(&c, dpi);
        let fates = draw(&mut c, &[text_note(br"{\rtf1 Hello}", 0, b, None)], s, 0).unwrap();
        assert_eq!(fates, [Fate::Drawn]);
        let px = |u: f64| u * dpi / 1000.0;
        let got = ink(&c).expect("the text has ink");
        assert!(got[0] as f64 >= px(l) - 1.0 && (got[0] as f64) < px(l) + 0.15 * px(125.0));
        assert!(got[1] as f64 >= px(t) - 1.0 && got[3] as f64 <= px(bo) + 1.0);
        assert!(got[2] as f64 <= px(r) + 1.0 && got[2] as f64 > px(r) - 0.15 * px(125.0));
        // Black at full coverage somewhere: the text is opaque.
        assert!(c.rgb.chunks_exact(3).any(|p| p == [0, 0, 0]));
    }
}

#[test]
fn a_notes_text_on_a_page_of_two_dpis_goes_by_each_axis_s_own() {
    let b = [100, 100, 1500, 400];
    let (_, lines) = lines_of("Hello", b[2]);
    let hosted = Rect {
        x: b[0],
        y: b[1],
        width: b[2],
        height: b[3],
    };
    let [l, t, r, bo] = layout::text_box(&lines, hosted).unwrap();
    let (dx, dy) = (100.0, 300.0);
    let mut c = page(200, 600, 255);
    let s = Sheet {
        width: 200,
        height: 600,
        dpi_x: dx,
        dpi_y: dy,
    };
    let fates = draw(&mut c, &[text_note(br"{\rtf1 Hello}", 0, b, None)], s, 0).unwrap();
    assert_eq!(fates, [Fate::Drawn]);
    let got = ink(&c).expect("the text has ink");
    let (px, py) = (|u: f64| u * dx / 1000.0, |u: f64| u * dy / 1000.0);
    assert!(got[0] as f64 >= px(l) - 1.0 && (got[0] as f64) < px(l) + 0.15 * px(125.0));
    assert!(got[2] as f64 <= px(r) + 1.0 && got[2] as f64 > px(r) - 0.15 * px(125.0));
    assert!(got[1] as f64 >= py(t) - 1.0 && got[3] as f64 <= py(bo) + 1.0);
}

#[test]
fn a_wrapped_note_runs_past_its_box_unclipped_one_band_of_ink_a_line() {
    let b = [0, 0, 500, 151];
    let text = "aaaa bbbb cccc dddd";
    let (_, lines) = lines_of(text, b[2]);
    assert!(lines.len() >= 3, "{} lines", lines.len());
    let dpi = 200.0;
    let mut c = page(200, 200, 255);
    let s = sheet(&c, dpi);
    let rtf = format!("{{\\rtf1 {text}}}");
    draw(&mut c, &[text_note(rtf.as_bytes(), 0, b, None)], s, 0).unwrap();
    let px = |u: f64| u * dpi / 1000.0;
    let row_inked = |y: usize| (0..c.width).any(|x| at(&c, x, y) != [255; 3]);
    for k in 0..lines.len() {
        let base = layout::baseline(
            Rect {
                x: 0,
                y: 0,
                width: 500,
                height: 151,
            },
            k,
        );
        let (top, bottom) = (px(base - 125.0) as usize, px(base + 26.0).ceil() as usize);
        assert!((top..bottom).any(row_inked), "line {k}");
    }
    let last = layout::baseline(
        Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 151,
        },
        lines.len() - 1,
    );
    assert!(!(px(last + 26.0).ceil() as usize + 1..c.height).any(row_inked));
    // Past the box's bottom (row 30), unclipped.
    assert!((px(151.0) as usize + 1..c.height).any(row_inked));
}

#[test]
fn a_scale_of_0_hides_the_text_and_breaks_alone_leave_the_fills_outcome() {
    let b = [0, 0, 1000, 400];
    let zero = Scale {
        sx: 0.0,
        dx: 0.0,
        sy: 1.0,
        dy: 0.0,
    };
    let mut c = page(100, 100, 255);
    let s = sheet(&c, 100.0);
    let marks = [
        text_note(br"{\rtf1 Hidden}", 255, b, Some(zero)),
        text_note(br"{\rtf1 \par\par}", 0, b, None),
        text_note(br"{\rtf1 \par}", 0, [0, 0, 1000, 0], None),
    ];
    let fates = draw(&mut c, &marks, s, 0).unwrap();
    assert_eq!(fates, [Fate::Nothing, Fate::Nothing, Fate::Nothing]);
    // The hidden note's fill is painted (100 x 40 px), its text not.
    let (fill, rest) = c.rgb.split_at(100 * 40 * 3);
    assert!(fill.chunks_exact(3).all(|p| p == [255, 255, 0]));
    assert!(rest.iter().all(|&v| v == 255));
    // A number out of range leaves the text out, no panic.
    let far = Scale {
        sx: 1e7,
        dx: 0.0,
        sy: 1.0,
        dy: 0.0,
    };
    let mut c = page(100, 100, 255);
    let fates = draw(&mut c, &[text_note(br"{\rtf1 x}", 0, b, Some(far))], s, 0).unwrap();
    assert_eq!(fates, [Fate::LeftOut]);
    assert!(c.rgb.iter().all(|&v| v == 255));
}

#[test]
fn a_missing_glyph_is_its_hollow_frame() {
    // At 1000 dpi a unit is a pixel: pen 30, baseline 125; the outer box 36.25..86.25 across,
    // 37.5..125 down; the inner 42.5..80, 43.75..118.75.
    let mut c = page(200, 200, 255);
    let s = sheet(&c, 1000.0);
    let fates = draw(
        &mut c,
        &[text_note(br"{\rtf1 \u19968?}", 0, [0, 0, 1000, 400], None)],
        s,
        0,
    )
    .unwrap();
    assert_eq!(fates, [Fate::Drawn]);
    assert_eq!(at(&c, 39, 80), [0, 0, 0]);
    assert_eq!(at(&c, 83, 80), [0, 0, 0]);
    assert_eq!(at(&c, 60, 40), [0, 0, 0]);
    assert_eq!(at(&c, 60, 80), [255; 3]);
    assert_eq!(at(&c, 20, 80), [255; 3]);
    assert_eq!(ink(&c), Some([36, 37, 87, 125]));
}

#[test]
fn a_texts_points_are_charged_before_it_is_drawn_and_past_the_work_it_is_left_out() {
    // A 4 x 4 page: 8192 units of work. Three letters fit; thirty pass, are left out whole, and the
    // page's later marks with them.
    let b = [0, 0, 100_000, 400];
    let s = Sheet {
        width: 4,
        height: 4,
        dpi_x: 10.0,
        dpi_y: 10.0,
    };
    let mut c = page(4, 4, 255);
    let fates = draw(&mut c, &[text_note(br"{\rtf1 aaa}", 0, b, None)], s, 0).unwrap();
    assert_eq!(fates, [Fate::Drawn]);
    let mut c = page(4, 4, 255);
    let many = format!("{{\\rtf1 {}}}", "a".repeat(30));
    let marks = [
        text_note(many.as_bytes(), 0, b, None),
        note(0, 255, [0, 0, 100, 100]),
    ];
    let fates = draw(&mut c, &marks, s, 0).unwrap();
    assert_eq!(fates, [Fate::LeftOut, Fate::LeftOut]);
    assert!(c.rgb.iter().all(|&v| v == 255));
}

#[test]
fn past_the_pages_50_000_characters_this_and_every_later_notes_text_is_left_out() {
    let b = [0, 0, 1000, 400];
    let big = format!("{{\\rtf1 {}}}", "a".repeat(50_000));
    let marks = [
        text_note(br"{\rtf1 ab}", 0, b, None),
        text_note(big.as_bytes(), 0, b, None),
        text_note(br"{\rtf1 c}", 0, b, None),
    ];
    let mut c = page(100, 100, 255);
    let s = sheet(&c, 100.0);
    let fates = draw(&mut c, &marks, s, 0).unwrap();
    assert_eq!(fates, [Fate::Drawn, Fate::LeftOut, Fate::LeftOut]);
}

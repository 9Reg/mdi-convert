//! The same outcome in both renderers: a made-up page with marks of every outcome, through render's
//! `draw` and through the PDF writer (`Writer::add_marked_page`), and each mark's outcome is the
//! same. Both decide by `marks::area`; this shows neither drifts from it.

use std::time::{Duration, UNIX_EPOCH};

use crate::common::{Entry, PageSpec, build_tiff};
use crate::container::Document;
use crate::date::Moment;
use crate::enc::marks::jpeg_bytes;
use crate::enc::{Img, Rng, g4};
use crate::font::Faces;
use crate::marks::area::Sheet;
use crate::marks::{Mark, Note, Picture, Rect, Scale, Stroke, Tool};
use crate::pdf::{Budget, Info, Outcome, Writer};
use crate::raster::Decoder;
use crate::render::marks::{Canvas, Fate, draw};

const BASELINE: &[u8] = include_bytes!("../../../tests/data/jpeg/baseline.jpg");
const YELLOW: u32 = 0x0000_ffff;
const RED: u32 = 0x0000_00ff;
/// 100 x 100 pixels at 300 dpi: the cap is 16 x 10,000.
const SIDE: usize = 100;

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
        bounds: Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    })
}

fn box_of([l, t, r, b]: [i32; 4]) -> Rect {
    Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    }
}

fn note(opacity: u8, edges: [i32; 4], transform: Option<Scale>) -> Mark {
    let bounds = box_of(edges);
    Mark::Note(Note {
        bounds,
        hosted: bounds,
        transform,
        fill: 0x00ff_0000,
        opacity,
        rtf: vec![],
    })
}

fn picture(jpeg: &[u8], edges: [i32; 4]) -> Mark {
    let bounds = box_of(edges);
    Mark::Picture(Picture {
        bounds,
        hosted: bounds,
        transform: None,
        jpeg: jpeg.to_vec(),
    })
}

/// What render did with each mark, and what the PDF writer's outcome for it was, on one page.
fn both(marks: &[Mark]) -> (Vec<Fate>, Vec<Outcome>) {
    both_at(marks, SIDE, 300, true)
}

/// [`both`] on a page of `side` x `side` pixels at `dpi`; render's marks time floored at the same
/// page's pixels at 300 dpi when `floored`, not at all when not.
fn both_at(marks: &[Mark], side: usize, dpi: u32, floored: bool) -> (Vec<Fate>, Vec<Outcome>) {
    let mut c = Canvas::new(side as u32, side as u32).unwrap();
    c.rgb.resize(side * side * 3, 255);
    let sheet = Sheet {
        width: side as i64,
        height: side as i64,
        dpi_x: f64::from(dpi),
        dpi_y: f64::from(dpi),
    };
    let side_at_300 = (side as f64 * 300.0 / f64::from(dpi)).round() as u64;
    let floor = if floored {
        side_at_300 * side_at_300
    } else {
        0
    };
    let fates = draw(
        &mut c,
        marks,
        sheet,
        0,
        floor,
        &mut crate::font::Faces::open(None),
    )
    .unwrap();

    let img = Img::random(&mut Rng::new(7), side, side, 1, 4);
    let mut page = PageSpec::new(4, side as u32, side as u32, 0);
    page.strip = g4::encode(&img).0;
    let page = page
        .set(Entry::rational(282, dpi, 1))
        .set(Entry::rational(283, dpi, 1));
    let file = build_tiff(&[page]).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let info = Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    };
    let writer = Writer::new(&info, Budget::new()).unwrap();
    let (_, facts, _) = writer
        .add_marked_page(&doc.pages[0], &mut decoder, &mut faces, |_| (), || marks)
        .unwrap();
    (fates, facts.iter().map(|f| f.outcome).collect())
}

/// The fate the writer's outcome names.
fn fate_of(o: Outcome) -> Fate {
    match o {
        Outcome::Drawn => Fate::Drawn,
        Outcome::Nothing => Fate::Nothing,
        Outcome::LeftOut { .. } => Fate::LeftOut,
        Outcome::Unread => Fate::Unread,
    }
}

#[test]
fn drawn_nothing_and_faulty_marks_have_the_same_outcome_in_both() {
    let marks = [
        // Drawn.
        stroke(Tool::Pen, RED, &[[20.0, 20.0], [40.0, 30.0]]),
        stroke(Tool::Highlighter, YELLOW, &[[10.0, 50.0], [60.0, 50.0]]),
        note(255, [0, 0, 100, 100], None),
        picture(BASELINE, [100, 200, 180, 253]),
        // Nothing: off the page, no opacity, a picture off the page or of no width.
        stroke(Tool::Pen, RED, &[[-100.0, -100.0], [-90.0, -100.0]]),
        stroke(Tool::Highlighter, 0x0000_80ff, &[[500.0, 500.0]]),
        note(0, [0, 0, 100, 100], None),
        picture(BASELINE, [5000, 5000, 5100, 5100]),
        picture(BASELINE, [10, 10, 10, 20]),
        // Left out by a fault: a colour, numbers, a JPEG that does not read.
        stroke(Tool::Highlighter, 0x0000_80ff, &[[10.0, 50.0]]),
        stroke(Tool::Highlighter, YELLOW, &[[f64::NAN, 10.0], [20.0, 12.0]]),
        stroke(Tool::Pen, RED, &[[10.0, 10.0], [f64::INFINITY, 40.0]]),
        picture(&jpeg_bytes(), [100, 200, 180, 253]),
    ];
    let (fates, outcomes) = both(&marks);
    assert_eq!(fates.len(), marks.len());
    let want = [Fate::Drawn; 4]
        .into_iter()
        .chain([Fate::Nothing; 5])
        .chain([Fate::LeftOut; 4])
        .collect::<Vec<_>>();
    assert_eq!(fates, want);
    assert_eq!(outcomes.into_iter().map(fate_of).collect::<Vec<_>>(), want);
}

#[test]
fn a_cap_passed_leaves_out_the_same_marks_in_both() {
    // 16 notes over the whole page reach the cap; the 17th, a highlighter, a picture and a pen pass
    // it; a note of opacity 0 draws nothing, past the cap or not.
    let whole = note(255, [0, 0, 2000, 2000], None);
    let mut marks = vec![whole.clone(); 16];
    marks.push(whole);
    marks.push(stroke(Tool::Highlighter, YELLOW, &[[10.0, 10.0]]));
    marks.push(note(0, [0, 0, 100, 100], None));
    marks.push(picture(BASELINE, [100, 200, 180, 253]));
    marks.push(stroke(Tool::Pen, RED, &[[5.0, 5.0], [9.0, 9.0]]));
    let (fates, outcomes) = both(&marks);
    let mut want = vec![Fate::Drawn; 16];
    want.extend([Fate::LeftOut, Fate::LeftOut, Fate::Nothing]);
    want.extend([Fate::LeftOut, Fate::LeftOut]);
    assert_eq!(fates, want);
    assert_eq!(outcomes.into_iter().map(fate_of).collect::<Vec<_>>(), want);
}

#[test]
fn a_note_a_scale_of_0_hides_is_nothing_in_render_and_in_the_pdf() {
    // The outcome of a note is its text's, and a scale of 0 hides the text: `Nothing` in both, the
    // fill painted (S6 item 3 draws the text and gives render the text's fate).
    let hidden = Some(Scale {
        sx: 0.0,
        dx: 0.0,
        sy: 0.0,
        dy: 0.0,
    });
    let marks = [note(255, [10, 10, 100, 100], hidden)];
    let (fates, outcomes) = both(&marks);
    assert_eq!(outcomes, [Outcome::Nothing]);
    assert_eq!(fates, [Fate::Nothing]);
}

/// Five pen strokes across a page of `side` pixels at `dpi`, the page of `SIDE` pixels at 300 dpi:
/// at 300 dpi its rows 10, 30, .. 90 (mdi-68 final review, MAJOR 1).
fn five_pens(dpi: u32) -> (usize, Vec<Mark>) {
    let k = f64::from(dpi) / 300.0;
    let side = (SIDE as f64 * k).round() as usize;
    let pens = (0..5)
        .map(|i| {
            let y = f64::from(10 + 20 * i) * k;
            stroke(Tool::Pen, RED, &[[0.0, y], [(SIDE - 1) as f64 * k, y]])
        })
        .collect();
    (side, pens)
}

#[test]
fn at_300_dpi_render_may_leave_out_a_pen_the_pdf_draws() {
    // A pen's pixel is charged 192 in render's time (9Reg's ruling of 2026-12-11), not in the PDF:
    // near the cap render leaves out pens the PDF draws, and only those.
    let (side, pens) = five_pens(300);
    let (fates, outcomes) = both_at(&pens, side, 300, true);
    let fates_of: Vec<Fate> = outcomes.into_iter().map(fate_of).collect();
    assert_eq!(fates_of, [Fate::Drawn; 5]);
    let mut want = vec![Fate::Drawn; 2];
    want.extend([Fate::LeftOut; 3]);
    assert_eq!(fates, want);
}

#[test]
fn below_300_dpi_render_s_marks_time_is_floored_at_the_page_s_300_dpi_pixels() {
    // The same page and pens at a lower dpi: a pen's footprint does not shrink with the dpi
    // squared (a pixel or two wide at the least), so its weighted time against the page's 16 x
    // pixels at that dpi leaves pens out; against 16 x its pixels at 300 dpi none (mdi-68 final
    // review, MAJOR 1). Drawn in the PDF at every dpi.
    for dpi in [150, 100, 72] {
        let (side, pens) = five_pens(dpi);
        let (fates, outcomes) = both_at(&pens, side, dpi, true);
        let fates_of: Vec<Fate> = outcomes.into_iter().map(fate_of).collect();
        assert_eq!(fates_of, [Fate::Drawn; 5], "{dpi} dpi");
        assert_eq!(fates, [Fate::Drawn; 5], "{dpi} dpi");
        let (unfloored, _) = both_at(&pens, side, dpi, false);
        assert!(
            unfloored.contains(&Fate::LeftOut),
            "{dpi} dpi, no floor: {unfloored:?}"
        );
    }
}

#[test]
fn below_300_dpi_the_floor_draws_nothing_the_pdf_leaves_out() {
    // The floor is render's time only: 17 notes over the whole page pass the shared cap of 16 x
    // the page's pixels at its own dpi, in render as in the PDF, at 100 dpi as at 300.
    let whole = note(255, [0, 0, 2000, 2000], None);
    let marks = vec![whole; 17];
    for dpi in [300, 100] {
        let side = SIDE * dpi as usize / 300;
        let (fates, outcomes) = both_at(&marks, side, dpi, true);
        let mut want = vec![Fate::Drawn; 16];
        want.push(Fate::LeftOut);
        assert_eq!(fates, want, "{dpi} dpi");
        assert_eq!(outcomes.into_iter().map(fate_of).collect::<Vec<_>>(), want);
    }
}

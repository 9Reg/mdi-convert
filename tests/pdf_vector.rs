//! Vector pages into the PDF: made-up EMF records through `draw_page` and
//! `Writer::add_vector_page`, and the PDF read back by the tests' own reader. No real data: every
//! number is invented.

mod common;
mod enc;
#[path = "common/pdf.rs"]
mod reader;

use std::time::{Duration, UNIX_EPOCH};

use enc::emf::{boxed, create_brush, create_pen, emf_of, ext_pen, poly16, word};
use mdi_convert::date::Moment;
use mdi_convert::draw::{
    self, Clip, Drawing, Paint, Path, Piece, Pt, Rgb, Rule, Segment, Shape, Sheet, Stroke,
};
use mdi_convert::emf::{Reader, Turn};
use mdi_convert::pdf::{Budget, Cap, Info, WriteError, Writer};
use reader::{Pdf, inflate};

fn info() -> Info<'static> {
    Info {
        created: None,
        // 2026-11-25 09:08:07 UTC.
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    }
}

const TURNS: [Turn; 4] = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];

/// The header's device is 2480 × 3508 (A4 at 300 dpi); the sheet as turned.
fn sheet(turn: Turn) -> Sheet {
    let (w, h) = (595.0, 842.0);
    match turn {
        Turn::Quarter | Turn::ThreeQuarters => Sheet {
            pixels: [3508, 2480],
            width_pt: h,
            height_pt: w,
        },
        _ => Sheet {
            pixels: [2480, 3508],
            width_pt: w,
            height_pt: h,
        },
    }
}

fn page_of(records: &[Vec<u8>], turn: Turn) -> draw::Page {
    let emf = emf_of(records);
    let mut reader = Reader::new();
    let mut walk = reader.records(&emf).unwrap();
    draw::draw_page(&mut walk, turn, sheet(turn)).unwrap()
}

fn pdf_of(pages: Vec<draw::Page>) -> Vec<u8> {
    let mut writer = Writer::new(&info(), Budget::new()).unwrap();
    for page in pages {
        writer = writer.add_vector_page(page, &[]).unwrap().0;
    }
    writer.finish().unwrap()
}

/// Each page's content, inflated.
fn contents(pdf: &[u8]) -> Vec<String> {
    let pdf = Pdf::parse(pdf.to_vec());
    pdf.pages()
        .iter()
        .map(|p| String::from_utf8(inflate(&pdf.content_of(p).stream)).unwrap())
        .collect()
}

/// A content stream's words: krilla writes no space before a name or an array.
fn words(content: &str) -> Vec<String> {
    content
        .replace('/', " /")
        .replace('[', " [ ")
        .replace(']', " ] ")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// How many times an operator stands in a content stream.
fn ops(content: &str, op: &str) -> usize {
    words(content).iter().filter(|w| *w == op).count()
}

const SELECT: u32 = 37;
const RECTANGLE: u32 = 43;
const ELLIPSE: u32 = 42;
const EXCLUDECLIPRECT: u32 = 29;
const INTERSECTCLIPRECT: u32 = 30;
const POLYBEZIER16: u32 = 85;
const POLYGON16: u32 = 86;
const POLYLINE16: u32 = 87;

/// One record of each shape kind: a box, an ellipse, a polygon, a line, curves, a dashed line, a
/// style-6 box, a polygon with the null pen (and its outline).
fn every_shape() -> Vec<Vec<u8>> {
    let tri: &[(i16, i16)] = &[(100, 100), (400, 120), (250, 500)];
    vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        create_pen(2, 0, 1, 0x0000_FF00),
        word(SELECT, 1),
        word(SELECT, 2),
        boxed(RECTANGLE, [50, 50, 300, 200]),
        boxed(ELLIPSE, [400, 400, 900, 700]),
        poly16(POLYGON16, tri),
        poly16(POLYLINE16, &[(10, 900), (1000, 950)]),
        poly16(
            POLYBEZIER16,
            &[(10, 1000), (200, 1100), (400, 900), (600, 1000)],
        ),
        ext_pen(3, 0x0001_0207, &[6, 3]),
        word(SELECT, 3),
        poly16(POLYLINE16, &[(10, 1200), (1000, 1250)]),
        create_pen(4, 6, 9, 0x0000_0000),
        word(SELECT, 4),
        boxed(RECTANGLE, [1100, 100, 1500, 400]),
        word(SELECT, 0x8000_0008), // the null pen
        poly16(POLYGON16, tri),
    ]
}

#[test]
fn every_shape_kind_is_written_under_every_turn() {
    let pages: Vec<draw::Page> = TURNS.iter().map(|t| page_of(&every_shape(), *t)).collect();
    for page in &pages {
        assert!(page.facts.unsupported.is_empty(), "{:?}", page.facts);
        assert_eq!(page.facts.drawn, 8, "{:?}", page.facts);
    }
    let sheets: Vec<([f32; 6], f64)> = pages.iter().map(|p| (p.matrix, p.height_pt)).collect();
    let pdf = pdf_of(pages);
    let all = contents(&pdf);
    assert_eq!(all.len(), 4);
    for (content, (m, height)) in all.iter().zip(sheets) {
        // krilla writes the matrix in force before each path: the page's `cm`, then its own flip
        // of y (PDF's y up): [a, -b, c, -d, e, height - f].
        let words = words(content);
        let at = words.iter().position(|w| *w == "cm").unwrap();
        let cm: Vec<f32> = words[at - 6..at]
            .iter()
            .map(|w| w.parse().unwrap())
            .collect();
        let want = [m[0], -m[1], m[2], -m[3], m[4], height as f32 - m[5]];
        assert_eq!(cm.len(), 6, "{content}");
        for (got, want) in cm.iter().zip(want) {
            assert!((got - want).abs() < 1e-2, "cm {cm:?} {want:?}");
        }
        assert_eq!(ops(content, "W") + ops(content, "W*"), 0);
        assert_eq!(ops(content, "q"), ops(content, "Q"));
        // Curves: the ellipse and the Béziers.
        assert!(ops(content, "c") >= 5, "{content}");
        // One dashed line, its phase 0.
        assert_eq!(ops(content, "d"), 1, "{content}");
        assert!(content.contains("[6 3]0 d"), "{content}");
        // Fills and strokes: some of each.
        assert!(ops(content, "f") + ops(content, "B") + ops(content, "f*") > 0);
        assert!(ops(content, "S") + ops(content, "B") > 0);
    }
}

/// A box drawn under `pieces` excluded boxes (each one even-odd piece) and one intersected box
/// (the rectangle).
fn under_pieces(pieces: usize) -> Vec<Vec<u8>> {
    let mut rs = vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        word(SELECT, 1),
        boxed(INTERSECTCLIPRECT, [0, 0, 2000, 3000]),
    ];
    for i in 0..pieces as i32 {
        rs.push(boxed(EXCLUDECLIPRECT, [10 * i, 10, 10 * i + 5, 15]));
    }
    rs.push(boxed(RECTANGLE, [0, 0, 1000, 1000]));
    rs
}

#[test]
fn a_drawing_is_written_under_its_rectangle_and_0_1_and_25_pieces() {
    for turn in TURNS {
        let counts = [0, 1, 25];
        let pages: Vec<draw::Page> = counts
            .iter()
            .map(|n| page_of(&under_pieces(*n), turn))
            .collect();
        for (page, n) in pages.iter().zip(counts) {
            assert_eq!(page.facts.drawn, 1);
            assert_eq!(page.pieces.len(), n);
        }
        for (content, n) in contents(&pdf_of(pages)).iter().zip(counts) {
            // The rectangle (non-zero) and each piece (even-odd).
            assert_eq!(ops(content, "W"), 1, "{content}");
            assert_eq!(ops(content, "W*"), n, "{content}");
            assert_eq!(ops(content, "q"), ops(content, "Q"));
        }
    }
}

#[test]
fn a_26th_piece_draws_nothing_and_writes_no_clip() {
    let page = page_of(&under_pieces(26), Turn::None);
    assert_eq!(page.facts.drawn, 0);
    assert_eq!(page.facts.unsupported_count(RECTANGLE), 1);
    let content = &contents(&pdf_of(vec![page]))[0];
    assert_eq!(ops(content, "W") + ops(content, "W*"), 0, "{content}");
}

// ---- pages made by hand: what the writer does with a list `draw_page` never makes ----

fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

fn square(at: f32) -> Path {
    Path(vec![
        Segment::MoveTo(pt(at, at)),
        Segment::LineTo(pt(at + 10.0, at)),
        Segment::LineTo(pt(at + 10.0, at + 10.0)),
        Segment::Close,
    ])
}

fn red() -> Paint {
    Paint::Fill(Rgb { r: 255, g: 0, b: 0 }, Rule::NonZero)
}

fn hand_page(clips: Vec<Clip>, pieces: Vec<Piece>, shapes: Vec<Shape>) -> draw::Page {
    draw::Page {
        width_pt: 100.0,
        height_pt: 100.0,
        device: [100, 100],
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        pieces,
        clips,
        drawings: vec![Drawing {
            record: 43,
            clip: 0,
            shapes,
            picture: None,
            texts: Vec::new(),
        }],
        numbers: 100,
        runs: 10,
        ..draw::Page::default()
    }
}

fn shape(paint: Paint) -> Shape {
    Shape {
        path: square(5.0),
        paint,
    }
}

fn add(page: draw::Page) -> Result<Writer, WriteError> {
    Writer::new(&info(), Budget::new())
        .unwrap()
        .add_vector_page(page, &[])
        .map(|(w, _)| w)
}

#[test]
fn an_empty_rectangle_or_a_piece_of_no_area_leaves_the_drawing_out() {
    let empty = Clip {
        rect: Some([10, 10, 10, 20]),
        pieces: vec![],
    };
    let flat = Piece {
        path: Path(vec![Segment::MoveTo(pt(1.0, 1.0))]),
        rule: Rule::NonZero,
    };
    let pieced = Clip {
        rect: None,
        pieces: vec![0],
    };
    for (clip, pieces) in [(empty, vec![]), (pieced, vec![flat])] {
        let pdf = add(hand_page(vec![clip], pieces, vec![shape(red())]))
            .unwrap()
            .finish()
            .unwrap();
        let content = &contents(&pdf)[0];
        assert_eq!(ops(content, "f") + ops(content, "W"), 0, "{content}");
    }
}

#[test]
fn a_piece_of_two_points_and_no_area_is_written_as_a_clip() {
    // review-draw-clip-writer F3: krilla refuses only a piece of fewer than two points; a line is
    // taken, written as a clip, and the drawing under it is written (it shows nothing).
    let line = Piece {
        path: Path(vec![
            Segment::MoveTo(pt(1.0, 1.0)),
            Segment::LineTo(pt(50.0, 1.0)),
        ]),
        rule: Rule::NonZero,
    };
    let clip = Clip {
        rect: None,
        pieces: vec![0],
    };
    let pdf = add(hand_page(vec![clip], vec![line], vec![shape(red())]))
        .unwrap()
        .finish()
        .unwrap();
    let content = &contents(&pdf)[0];
    assert_eq!(ops(content, "W"), 1, "{content}");
    assert_eq!(ops(content, "f"), 1, "{content}");
}

#[test]
fn a_piece_no_clip_names_is_never_built() {
    // review-draw-clip-writer F4: only the pieces a clip names are built. A piece no clip names
    // (here one that would be a bug, a NaN) is dropped unlooked-at; the named one is written.
    let nan = Piece {
        path: Path(vec![
            Segment::MoveTo(pt(f32::NAN, 0.0)),
            Segment::LineTo(pt(1.0, 1.0)),
            Segment::LineTo(pt(1.0, 5.0)),
        ]),
        rule: Rule::NonZero,
    };
    let named = Piece {
        path: square(1.0),
        rule: Rule::EvenOdd,
    };
    let clip = Clip {
        rect: None,
        pieces: vec![1],
    };
    let pdf = add(hand_page(vec![clip], vec![nan, named], vec![shape(red())]))
        .unwrap()
        .finish()
        .unwrap();
    let content = &contents(&pdf)[0];
    assert_eq!(ops(content, "W*"), 1, "{content}");
    assert_eq!(ops(content, "f"), 1, "{content}");
}

#[test]
fn a_list_draw_page_never_makes_is_a_bug() {
    let whole = || vec![Clip::default()];
    let solid = |dash: Option<Vec<f32>>, width: f32| {
        Paint::Stroke(Stroke {
            color: Rgb::default(),
            width,
            cap: draw::Cap::Butt,
            join: draw::Join::Miter,
            miter_limit: 10.0,
            dash,
        })
    };
    let nan = Shape {
        path: Path(vec![
            Segment::MoveTo(pt(f32::NAN, 0.0)),
            Segment::LineTo(pt(1.0, 1.0)),
        ]),
        paint: red(),
    };
    let far = Shape {
        path: Path(vec![
            Segment::MoveTo(pt(0.0, 0.0)),
            Segment::LineTo(pt(2e6, 1.0)),
        ]),
        paint: red(),
    };
    let over = Clip {
        rect: None,
        pieces: vec![0; 26],
    };
    let a_piece = || Piece {
        path: square(1.0),
        rule: Rule::EvenOdd,
    };
    let cases = vec![
        hand_page(vec![], vec![], vec![shape(red())]),
        hand_page(
            vec![Clip {
                rect: None,
                pieces: vec![1],
            }],
            vec![a_piece()],
            vec![shape(red())],
        ),
        hand_page(vec![over], vec![a_piece()], vec![shape(red())]),
        hand_page(whole(), vec![], vec![nan]),
        hand_page(whole(), vec![], vec![far]),
        hand_page(
            whole(),
            vec![],
            vec![shape(solid(Some(vec![0.0, 0.0]), 1.0))],
        ),
        hand_page(
            whole(),
            vec![],
            vec![shape(solid(Some(vec![-1.0, 2.0]), 1.0))],
        ),
        hand_page(whole(), vec![], vec![shape(solid(None, 0.0))]),
        hand_page(
            vec![Clip {
                rect: Some([0, 0, 2_000_000, 5]),
                pieces: vec![],
            }],
            vec![],
            vec![shape(red())],
        ),
    ];
    for (i, page) in cases.into_iter().enumerate() {
        assert!(
            matches!(add(page), Err(WriteError::Bug(_))),
            "case {i} is a bug"
        );
    }
    let mut bad_cm = hand_page(whole(), vec![], vec![shape(red())]);
    bad_cm.matrix[4] = f32::INFINITY;
    assert!(matches!(add(bad_cm), Err(WriteError::Bug(_))));
    // review-draw-clip-writer F1: a `cm` of determinant 0.
    let mut flat_cm = hand_page(whole(), vec![], vec![shape(red())]);
    flat_cm.matrix[0] = 0.0;
    assert!(matches!(add(flat_cm), Err(WriteError::Bug(_))));
}

#[test]
fn the_page_and_its_content_are_charged_first() {
    let mut page = hand_page(vec![Clip::default()], vec![], vec![shape(red())]);
    page.numbers = u64::MAX / 2;
    match add(page) {
        Err(WriteError::OverCap { page, over }) => {
            assert_eq!(page, Some(1));
            assert_eq!(over.cap, Cap::PdfBytes);
        }
        other => panic!("not over the cap: {:?}", other.map(|_| ())),
    }
}

#[test]
fn a_miter_limit_of_0_writes_as_1() {
    // review-draw-tests MAJOR 3: a miter limit under 1 would be a broken list, the writer's bug.
    let page = page_of(
        &[word(58, 0), poly16(POLYLINE16, &[(10, 10), (100, 10)])],
        Turn::None,
    );
    assert_eq!(page.facts.drawn, 1);
    let content = &contents(&pdf_of(vec![page]))[0];
    assert_eq!(ops(content, "S"), 1, "{content}");
}

#[test]
fn a_dash_and_a_fill_with_a_stroke_on_one_page_read_back() {
    let dashed = Paint::Stroke(Stroke {
        color: Rgb { r: 0, g: 0, b: 255 },
        width: 2.0,
        cap: draw::Cap::Round,
        join: draw::Join::Round,
        miter_limit: 1.0,
        dash: Some(vec![4.0, 2.0, 1.0, 2.0]),
    });
    let pdf = add(hand_page(
        vec![Clip::default()],
        vec![],
        vec![shape(red()), shape(dashed)],
    ))
    .unwrap()
    .finish()
    .unwrap();
    let content = &contents(&pdf)[0];
    assert!(content.contains("[4 2 1 2]0 d"), "{content}");
    assert!(content.contains("1 J 1 j"), "{content}");
    assert!(content.contains("0 0 1 SCN 2 w"), "{content}");
    assert_eq!(ops(content, "f"), 1, "{content}");
    assert_eq!(ops(content, "S"), 1, "{content}");
}

/// The SRCINVERT trio (spec 0001 §3a) of a 4 × 4 picture on (100, 200) to (108, 208), after
/// `before` (clip records).
fn trio_after(before: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    const SRCINVERT: u32 = 0x0066_0046;
    let invert = || enc::emf::stretch_dibits(SRCINVERT, Some(&enc::emf::bmp(4, 4, 24)));
    let mut rs = before;
    rs.extend([
        word(SELECT, 0x8000_0004),
        word(SELECT, 0x8000_0008),
        word(20, 9),
        invert(),
        poly16(POLYGON16, &[(100, 200), (108, 200), (104, 208)]),
        invert(),
    ]);
    rs
}

#[test]
fn the_trio_is_an_image_under_its_polygon_after_25_pieces() {
    for pieces in [0, 25] {
        let mut clips = under_pieces(pieces);
        clips.pop(); // The rectangle drawn: only the clip records.
        let records = trio_after(clips);
        let emf = emf_of(&records);
        let mut reader = Reader::new();
        let mut walk = reader.records(&emf).unwrap();
        let page = draw::draw_page(&mut walk, Turn::None, sheet(Turn::None)).unwrap();
        assert_eq!((page.facts.drawn, page.drawings.len()), (3, 1));
        let writer = Writer::new(&info(), Budget::new()).unwrap();
        let (writer, left_out) = writer.add_vector_page(page, &emf).unwrap();
        assert!(left_out.is_empty());
        let pdf = writer.finish().unwrap();
        let content = &contents(&pdf)[0];
        // The rectangle (non-zero), each piece and the polygon (even-odd, the fill mode at
        // start), then the image.
        assert_eq!(ops(content, "W"), 1, "{content}");
        assert_eq!(ops(content, "W*"), pieces + 1, "{content}");
        assert_eq!(ops(content, "Do"), 1, "{content}");
        assert_eq!(ops(content, "q"), ops(content, "Q"));
        assert!(content.rfind("W*").unwrap() < content.find("Do").unwrap());
    }
}

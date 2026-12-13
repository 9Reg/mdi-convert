//! A picture mark charged, decoded and built before a page (spec 0001 §3b "Marks", §3c, §8), on
//! the made-up JPEGs of `tests/data/jpeg` (24 × 16).

use super::super::{Grid, MarkFact, Totals, Writing, prepare};
use super::*;
use crate::font::Faces;
use crate::marks::{Mark, Note, Rect, Stroke as Ink, Tool};
use crate::pdf::budget::Budget;
use crate::pdf::fonts::Fonts;
use crate::raster::Drawn;

const GRID: Grid = Grid {
    width: 1000,
    height: 1000,
    dpi_x: 300.0,
    dpi_y: 300.0,
};

/// 1000 × 1000 pixels at 300 dpi across and 150 down.
const TALL_DPI: Grid = Grid {
    dpi_y: 150.0,
    ..GRID
};

/// [`prepare`] on [`GRID`], content from `content`, with fonts and faces of its own.
fn prep(
    marks: &[Mark],
    content: u64,
    budget: &mut Budget,
    totals: &mut Totals,
    multiply: &mut bool,
) -> (Vec<Ready>, Vec<MarkFact>) {
    prep_on(GRID, marks, content, budget, totals, multiply)
}

/// [`prep`] on `grid`.
fn prep_on(
    grid: Grid,
    marks: &[Mark],
    content: u64,
    budget: &mut Budget,
    totals: &mut Totals,
    multiply: &mut bool,
) -> (Vec<Ready>, Vec<MarkFact>) {
    prepare(
        marks,
        grid,
        content,
        Writing {
            budget,
            totals,
            multiply,
            fonts: &mut Fonts::default(),
            faces: &mut Faces::default(),
        },
    )
    .unwrap()
}

const BASELINE: &[u8] = include_bytes!("../../../../tests/data/jpeg/baseline.jpg");
const SUBSAMPLED: &[u8] = include_bytes!("../../../../tests/data/jpeg/subsampled.jpg");
const GREY: &[u8] = include_bytes!("../../../../tests/data/jpeg/grey.jpg");
const CMYK: &[u8] = include_bytes!("../../../../tests/data/jpeg/cmyk.jpg");
const ORIENTATION_6: &[u8] = include_bytes!("../../../../tests/data/jpeg/orientation6.jpg");

/// The made-up JPEG's RGB: 24 × 16 × 3.
const OUTPUT: u64 = 24 * 16 * 3;
/// Its source pixels, charged as drawn beside its box's.
const SOURCE: u64 = 24 * 16;
/// The box of 80 × 53 thousandths of an inch at 300 dpi: 24 × 16 pixels, its own size.
const FIT: Rect = Rect {
    x: 0,
    y: 0,
    width: 80,
    height: 53,
};

fn at(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn picture(jpeg: &[u8], bounds: Rect) -> Mark {
    Mark::Picture(Picture {
        bounds,
        hosted: bounds,
        transform: None,
        jpeg: jpeg.to_vec(),
    })
}

/// The marks of a new page on [`GRID`] (1000 × 1000 at 300 dpi), content from 0.
fn page(marks: &[Mark], budget: &mut Budget, totals: &mut Totals) -> (Vec<Ready>, Vec<MarkFact>) {
    totals.start_page();
    prep(marks, 0, budget, totals, &mut false)
}

fn outcome(facts: &[MarkFact]) -> Outcome {
    facts.first().map(|f| f.outcome).unwrap()
}

fn work(detail: &'static str) -> Outcome {
    Outcome::LeftOut {
        fault: Fault::Work,
        detail,
    }
}

/// The PDF objects of `n` pictures.
fn objects(n: u64) -> u64 {
    let mut budget = Budget::new();
    budget
        .charge_objects(crate::pdf::budget::Object::Picture, n)
        .unwrap();
    budget.objects()
}

/// What one fitting picture adds to a new budget's PDF bytes (its stream, object and content).
fn one_picture_bytes() -> u64 {
    let mut budget = Budget::new();
    page(
        &[picture(BASELINE, FIT)],
        &mut budget,
        &mut Totals::default(),
    );
    budget.pdf_bytes()
}

#[test]
fn a_picture_in_its_box_is_drawn_keyed_and_charged() {
    let (mut budget, mut totals) = (Budget::new(), Totals::default());
    let (ready, facts) = page(&[picture(BASELINE, FIT)], &mut budget, &mut totals);
    assert_eq!(outcome(&facts), Outcome::Drawn);
    assert_eq!(facts[0].area, Some([0, 0, 24, 16]));
    assert_eq!(facts[0].unkeyed, None);
    let [Ready::Picture { size, at, .. }] = ready.as_slice() else {
        panic!("one picture built");
    };
    // 24 × 16 pixels at 300 dpi: 5.76 × 3.84 points, at the page's top left.
    assert!((size.width() - 5.76).abs() < 1e-4 && (size.height() - 3.84).abs() < 1e-4);
    assert_eq!((at.tx(), at.ty()), (0.0, 0.0));
    assert_eq!(totals.pictures, OUTPUT);
    assert_eq!(totals.drawn.page, 24 * 16 + SOURCE);
    assert_eq!(budget.objects(), objects(1), "one picture object");
    assert!(budget.pdf_bytes() > 0);
}

/// The one picture built of `ready`: where its `cm` moves it and its size, in points.
fn placed(ready: &[Ready]) -> ((f32, f32), (f32, f32)) {
    let [Ready::Picture { size, at, .. }] = ready else {
        panic!("one picture built");
    };
    ((at.tx(), at.ty()), (size.width(), size.height()))
}

fn near(got: (f32, f32), want: (f32, f32)) {
    assert!(
        (got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4,
        "{got:?} is not {want:?}"
    );
}

#[test]
fn a_picture_is_placed_at_its_box_s_top_left_in_points() {
    // 100, 200 to 180, 253 thousandths at 300 dpi: pixels 30, 60 to 54, 76.
    let (ready, facts) = page(
        &[picture(BASELINE, at(100, 200, 80, 53))],
        &mut Budget::new(),
        &mut Totals::default(),
    );
    assert_eq!(facts[0].area, Some([30, 60, 54, 76]));
    let (at, size) = placed(&ready);
    // 30 × 72 / 300 and 60 × 72 / 300 points, y down from the page's top.
    near(at, (7.2, 14.4));
    near(size, (5.76, 3.84));
}

#[test]
fn a_picture_s_box_and_place_follow_each_axis_s_own_dpi() {
    // 100, 300 to 180, 407 thousandths at 300 dpi across, 150 down: pixels 30, 45 to 54, 61
    // (407 × 0.15 = 61.05).
    let (ready, facts) = prep_on(
        TALL_DPI,
        &[picture(BASELINE, at(100, 300, 80, 107))],
        0,
        &mut Budget::new(),
        &mut Totals::default(),
        &mut false,
    );
    assert_eq!(outcome(&facts), Outcome::Drawn);
    assert_eq!(facts[0].area, Some([30, 45, 54, 61]));
    // 24 × 16 px of its own size: keyed.
    assert_eq!(facts[0].unkeyed, None);
    let (at, size) = placed(&ready);
    // Across × 72 / 300, down × 72 / 150.
    near(at, (7.2, 21.6));
    near(size, (5.76, 7.68));
}

#[test]
fn a_box_at_the_page_s_edge_is_drawn_and_charged_its_pixels_on_the_page() {
    // 990, 990 thousandths of an inch is 297 px: 3 × 3 of the box on the page.
    let mut totals = Totals::default();
    let (ready, facts) = page(
        &[picture(BASELINE, at(3323, 3323, 80, 53))],
        &mut Budget::new(),
        &mut totals,
    );
    assert_eq!(outcome(&facts), Outcome::Drawn);
    assert_eq!(facts[0].area, Some([997, 997, 1021, 1013]));
    assert_eq!(ready.len(), 1);
    assert_eq!(totals.drawn.page, 3 * 3 + SOURCE);
}

#[test]
fn a_box_off_the_page_or_of_no_pixel_draws_nothing_and_decodes_nothing() {
    let marks = [
        picture(BASELINE, at(3400, 0, 80, 53)),
        picture(BASELINE, at(0, 0, 0, 53)),
        picture(BASELINE, at(0, 0, 80, 0)),
        // 1 thousandth at 300 dpi: 0.3 px, both edges round to 0.
        picture(BASELINE, at(0, 0, 1, 1)),
        // Not a JPEG, never read.
        picture(b"no jpeg", at(0, 0, 0, 0)),
    ];
    let (mut budget, mut totals) = (Budget::new(), Totals::default());
    let (ready, facts) = page(&marks, &mut budget, &mut totals);
    assert!(ready.is_empty());
    assert!(facts.iter().all(|f| f.outcome == Outcome::Nothing));
    assert_eq!(
        (budget, totals.pictures, totals.drawn.page),
        (Budget::new(), 0, 0)
    );
}

/// BASELINE with its components' ids `R`, `G`, `B` (frame and scan): the decoder copies them as
/// RGB.
fn rgb_coded() -> Vec<u8> {
    rgb_coded_of(BASELINE)
}

/// `jpeg` with its components' ids `R`, `G`, `B` (frame and scan).
fn rgb_coded_of(jpeg: &[u8]) -> Vec<u8> {
    let mut b = jpeg.to_vec();
    let sof = b.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    let sos = b.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    for (i, id) in b"RGB".iter().enumerate() {
        b[sof + 10 + 3 * i] = *id;
        b[sos + 5 + 2 * i] = *id;
    }
    b
}

#[test]
fn each_rule_no_key_has_checked_is_named_and_drawn() {
    let marks = [
        picture(ORIENTATION_6, FIT),
        picture(GREY, FIT),
        picture(CMYK, FIT),
        picture(&rgb_coded(), FIT),
        picture(SUBSAMPLED, FIT),
        // Both: the colour is checked before the sampling (0001 §3c), so it is named first.
        picture(&rgb_coded_of(SUBSAMPLED), FIT),
        // 25 × 16 px: one column more than the picture's.
        picture(BASELINE, at(0, 0, 84, 53)),
        // 24 × 17 px.
        picture(BASELINE, at(0, 0, 80, 57)),
        // 23 × 15 px: smaller is keyed (§13.7's scaling).
        picture(BASELINE, at(0, 0, 76, 50)),
    ];
    let (ready, facts) = page(&marks, &mut Budget::new(), &mut Totals::default());
    assert_eq!(ready.len(), 9);
    assert!(facts.iter().all(|f| f.outcome == Outcome::Drawn));
    let rules: Vec<_> = facts
        .iter()
        .map(|f| f.unkeyed.map(MarkUnkeyed::name))
        .collect();
    assert_eq!(
        rules,
        [
            Some("picture-orientation"),
            Some("picture-components"),
            Some("picture-components"),
            Some("picture-colour"),
            Some("picture-subsampled"),
            Some("picture-colour"),
            Some("picture-enlarged"),
            Some("picture-enlarged"),
            None,
        ]
    );
}

#[test]
fn a_jpeg_fault_is_named_and_costs_nothing() {
    let cut = &BASELINE[..BASELINE.len() - 2];
    let (mut budget, mut totals) = (Budget::new(), Totals::default());
    let (ready, facts) = page(
        &[picture(cut, FIT), picture(BASELINE, FIT)],
        &mut budget,
        &mut totals,
    );
    assert!(matches!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Jpeg,
            ..
        }
    ));
    assert_eq!(facts[0].area, Some([0, 0, 24, 16]));
    // Not a cap: the page's next mark is drawn, and only it is charged.
    assert_eq!(facts[1].outcome, Outcome::Drawn);
    assert_eq!(ready.len(), 1);
    assert_eq!(totals.pictures, OUTPUT);
    assert_eq!(totals.drawn.page, 24 * 16 + SOURCE);
}

/// The first `ff db` segment's table number made 15: the pre-scan does not read quantization
/// tables, the decoder does.
fn broken_table() -> Vec<u8> {
    let mut jpeg = BASELINE.to_vec();
    let dqt = jpeg.windows(2).position(|w| w == [0xff, 0xdb]).unwrap();
    jpeg[dqt + 4] = 0x0f;
    jpeg
}

#[test]
fn a_picture_the_decoder_refuses_is_jpeg_and_counts_its_decoded_bytes_only() {
    let jpeg = broken_table();
    assert!(jpeg::read_header(&jpeg).is_ok());
    let (mut budget, mut totals) = (Budget::new(), Totals::default());
    let (ready, facts) = page(&[picture(&jpeg, FIT)], &mut budget, &mut totals);
    assert!(ready.is_empty());
    assert!(matches!(
        outcome(&facts),
        Outcome::LeftOut {
            fault: Fault::Jpeg,
            ..
        }
    ));
    // 0001 §3c: added once all checks pass, decoded or not (Claude's call); nothing else is added.
    assert_eq!(totals.pictures, OUTPUT);
    assert_eq!((budget, totals.drawn.page), (Budget::new(), 0));
}

#[test]
fn the_file_s_decoded_pictures_pass_at_2_gib_and_one_byte_past_are_work() {
    let cap = limits::MAX_FILE_MARK_PICTURE_BYTES;
    assert_eq!(cap, 2 << 30);
    for (used, drawn) in [(cap - OUTPUT, true), (cap - OUTPUT + 1, false)] {
        let mut totals = Totals {
            pictures: used,
            ..Totals::default()
        };
        let mut budget = Budget::new();
        let marks = [picture(BASELINE, FIT), stroke()];
        let (ready, facts) = page(&marks, &mut budget, &mut totals);
        if drawn {
            assert_eq!(outcome(&facts), Outcome::Drawn);
            assert_eq!(totals.pictures, cap);
        } else {
            assert_eq!(outcome(&facts), work(FILE_PICTURES.1));
            // That picture only: the page's stroke is drawn, nothing of the picture is added.
            assert_eq!(facts[1].outcome, Outcome::Drawn);
            assert!(matches!(ready.as_slice(), [Ready::Stroke { .. }]));
            assert_eq!(totals.pictures, used);
        }
    }
}

/// [`BASELINE`] whose frame says `side` × `side` pixels: its header reads, its scan does not
/// fill it.
fn claiming(side: u16) -> Vec<u8> {
    let mut jpeg = BASELINE.to_vec();
    let sof = jpeg.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
    let [hi, lo] = side.to_be_bytes();
    jpeg[sof + 5..sof + 9].copy_from_slice(&[hi, lo, hi, lo]);
    jpeg
}

#[test]
fn past_the_file_s_decoded_pictures_a_later_picture_that_fits_is_drawn() {
    let big = claiming(2000);
    let header = jpeg::read_header(&big).unwrap();
    assert_eq!(header.output_bytes(), 2000 * 2000 * 3);
    let cap = limits::MAX_FILE_MARK_PICTURE_BYTES;
    // Room for one picture of 24 × 16, not for one of 2000 × 2000.
    let mut totals = Totals {
        pictures: cap - OUTPUT,
        ..Totals::default()
    };
    let marks = [picture(&big, FIT), stroke(), picture(BASELINE, FIT)];
    let (ready, facts) = page(&marks, &mut Budget::new(), &mut totals);
    assert_eq!(
        [facts[0].outcome, facts[1].outcome, facts[2].outcome],
        [work(FILE_PICTURES.1), Outcome::Drawn, Outcome::Drawn]
    );
    assert!(matches!(
        ready.as_slice(),
        [Ready::Stroke { .. }, Ready::Picture { .. }]
    ));
    assert_eq!(totals.pictures, cap);
    // The next page: past it again, and its stroke drawn.
    let (_, facts) = page(
        &[picture(&big, FIT), stroke()],
        &mut Budget::new(),
        &mut totals,
    );
    assert_eq!(
        [facts[0].outcome, facts[1].outcome],
        [work(FILE_PICTURES.1), Outcome::Drawn]
    );
}

/// A pen stroke inside the page.
fn stroke() -> Mark {
    Mark::Stroke(Ink {
        tool: Tool::Pen,
        colour: 0,
        width: 15,
        height: 15,
        points: vec![[100.0, 100.0], [200.0, 120.0]],
        bounds: at(0, 0, 0, 0),
    })
}

#[test]
fn the_page_s_drawn_pixels_pass_at_the_cap_and_one_past_are_work() {
    let cap = limits::MAX_DRAWN_PER_PAGE_PIXEL * 1000 * 1000;
    let cost = 24 * 16 + SOURCE;
    for (used, drawn) in [(cap - cost, true), (cap - cost + 1, false)] {
        let mut totals = Totals {
            drawn: Drawn {
                page: used,
                file: used,
            },
            ..Totals::default()
        };
        let mut budget = Budget::new();
        let (_, facts) = prep(
            &[picture(BASELINE, FIT)],
            0,
            &mut budget,
            &mut totals,
            &mut false,
        );
        if drawn {
            assert_eq!(outcome(&facts), Outcome::Drawn);
            assert_eq!(totals.drawn.page, cap);
        } else {
            assert_eq!(outcome(&facts), work(super::super::PAGE_PIXELS.1));
            assert_eq!((totals.drawn.page, totals.pictures), (used, 0));
            assert_eq!(budget, Budget::new());
        }
    }
}

#[test]
fn the_page_s_content_passes_at_64_mib_and_one_byte_past_is_work() {
    // 12 numbers (its `cm` and the image's) at 20 bytes and one run of 100: no colour or width.
    let cost = 12 * 20 + 100;
    let cap = limits::MAX_PAGE_CONTENT_BYTES;
    for (used, drawn) in [(cap - cost, true), (cap - cost + 1, false)] {
        let (mut budget, mut totals) = (Budget::new(), Totals::default());
        let (_, facts) = prep(
            &[picture(BASELINE, FIT)],
            used,
            &mut budget,
            &mut totals,
            &mut false,
        );
        if drawn {
            assert_eq!(outcome(&facts), Outcome::Drawn);
        } else {
            assert_eq!(outcome(&facts), work(super::super::CONTENT.1));
            assert_eq!((totals.pictures, totals.drawn.page), (0, 0));
            assert_eq!(budget, Budget::new());
        }
    }
}

#[test]
fn the_pdf_s_bytes_pass_at_the_cap_and_one_past_are_work() {
    let cost = one_picture_bytes();
    let cap = limits::MAX_PDF_BYTES;
    for (used, drawn) in [(cap - cost, true), (cap - cost + 1, false)] {
        let mut budget = Budget::new();
        budget.charge_bytes(used).unwrap();
        let before = budget.clone();
        let mut totals = Totals::default();
        let marks = [picture(BASELINE, FIT), stroke()];
        let (ready, facts) = page(&marks, &mut budget, &mut totals);
        if drawn {
            assert_eq!(outcome(&facts), Outcome::Drawn);
            assert_eq!(budget.pdf_bytes(), cap);
        } else {
            assert_eq!(outcome(&facts), work(PDF.1));
            // A cap of the PDF: the page's rest is left out with it, though the stroke would fit.
            assert_eq!(facts[1].outcome, work(PDF.1));
            assert!(ready.is_empty());
            // Its stream passed the PDF's bytes: decoded (its bytes count), nothing else added.
            assert_eq!(budget, before);
            assert_eq!((totals.pictures, totals.drawn.page), (OUTPUT, 0));
        }
    }
}

#[test]
fn past_the_pdf_s_objects_the_picture_and_the_page_s_rest_are_work() {
    // The object memory filled to one picture's less 1 byte: no picture more fits, a stroke does.
    let [each, ..] = limits::PICTURE_COST;
    let mut budget = Budget::new();
    budget
        .charge_objects(
            crate::pdf::budget::Object::Picture,
            limits::MAX_OBJECT_BYTES / each,
        )
        .unwrap();
    assert!(
        budget
            .clone()
            .charge_objects(crate::pdf::budget::Object::Picture, 1)
            .is_err()
    );
    assert!(budget.clone().charge_bytes(1 << 20).is_ok());
    let before = budget.clone();
    let mut totals = Totals::default();
    let marks = [picture(BASELINE, FIT), stroke()];
    let (ready, facts) = page(&marks, &mut budget, &mut totals);
    assert_eq!(
        [facts[0].outcome, facts[1].outcome],
        [work(PDF.1), work(PDF.1)]
    );
    assert!(ready.is_empty());
    // Refused before the decode: nothing is added.
    assert_eq!(budget, before);
    assert_eq!((totals.pictures, totals.drawn.page), (0, 0));
}

#[test]
fn an_encoder_bug_ends_the_run_and_only_the_pdf_s_cap_stops_the_page() {
    let over = Budget::new().charge_bytes(u64::MAX).unwrap_err();
    assert_eq!(of_encode(EncodeError::OverCap(over)), Ok((PDF, true)));
    let refused = crate::refusal::Refusal::new(crate::refusal::Code::TooLarge, "a stream");
    assert_eq!(
        of_encode(EncodeError::Refused(refused)),
        Ok((STREAM, false))
    );
    assert_eq!(
        of_encode(STREAM_BUG),
        Err("a picture's row past its pixels")
    );
}

#[test]
fn the_room_never_refuses_what_the_pre_scan_passes() {
    // The largest decode the pre-scan passes: output at 256 MiB, coefficients and the crate's
    // buffers to 768 MiB.
    let side = 9459_u32;
    let output = u64::from(side) * u64::from(side) * 3;
    let buffers = 4 << 20;
    let header = Header {
        width: side,
        height: side,
        components: 3,
        progressive: true,
        scans: 1,
        scan_work: 0,
        subsampled: false,
        sampling: (1, 1),
        rgb: false,
        orientation: jpeg::Orientation::Absent,
        padded_samples: (jpeg::MAX_WORKING_BYTES - output - buffers) / 2,
        buffer_bytes: buffers,
    };
    assert!(header.output_bytes() <= jpeg::MAX_OUTPUT_BYTES);
    assert!(header.working_bytes() <= jpeg::MAX_WORKING_BYTES);
    assert!(jpeg::MAX_WORKING_BYTES - header.working_bytes() < 2);
    assert!(room_bytes(&header) <= jpeg::MAX_WORKING_BYTES);
    // Its RGB beside its deflated stream: under the room by the coefficients' share.
    let grey = Header {
        components: 1,
        padded_samples: u64::from(side) * u64::from(side),
        buffer_bytes: 0,
        ..header
    };
    assert!(room_bytes(&grey) > grey.working_bytes());
    assert!(room_bytes(&grey) <= jpeg::MAX_WORKING_BYTES);
}

#[test]
fn the_room_s_bound_holds_at_the_most_rows_the_pre_scan_passes() {
    // The bound the room check (never true) relies on: an RGB the pre-scan passes (≤ 256 MiB)
    // beside its stream (its rows with a filter byte each, 1/512 and 1 KiB more) is under the
    // room, at the most rows a JPEG has (65,535) and the widest such RGB.
    let height = u32::from(u16::MAX);
    let width = u32::try_from(jpeg::MAX_OUTPUT_BYTES / 3 / u64::from(height)).unwrap();
    let header = Header {
        width,
        height,
        components: 1,
        progressive: false,
        scans: 1,
        scan_work: 0,
        subsampled: false,
        sampling: (1, 1),
        rgb: false,
        orientation: jpeg::Orientation::Absent,
        padded_samples: 0,
        buffer_bytes: 0,
    };
    assert!(header.output_bytes() <= jpeg::MAX_OUTPUT_BYTES);
    assert!(jpeg::MAX_OUTPUT_BYTES - header.output_bytes() < 3 * u64::from(height));
    let rows = header.output_bytes() + u64::from(height);
    assert_eq!(
        room_bytes(&header),
        header.output_bytes() + rows + rows / 512 + 1024
    );
    assert!(room_bytes(&header) <= jpeg::MAX_WORKING_BYTES);
    // With the room to spare of more than 250 MiB.
    assert!(jpeg::MAX_WORKING_BYTES - room_bytes(&header) > 250 << 20);
}

#[test]
fn two_pictures_on_a_page_each_have_the_room_and_add_to_the_file_s_bytes() {
    let (mut budget, mut totals) = (Budget::new(), Totals::default());
    let marks = [
        picture(BASELINE, FIT),
        picture(SUBSAMPLED, at(400, 400, 80, 53)),
    ];
    let (ready, facts) = page(&marks, &mut budget, &mut totals);
    assert_eq!(ready.len(), 2);
    assert!(facts.iter().all(|f| f.outcome == Outcome::Drawn));
    assert_eq!(totals.pictures, 2 * OUTPUT);
    assert_eq!(budget.objects(), objects(2));
}

#[test]
fn a_picture_is_built_in_document_order_among_other_marks() {
    let note = Mark::Note(Note {
        bounds: FIT,
        hosted: FIT,
        transform: None,
        fill: 0x0000_FFFF,
        opacity: 255,
        rtf: Vec::new(),
    });
    let marks = [stroke(), picture(BASELINE, FIT), note, picture(GREY, FIT)];
    let (ready, facts) = page(&marks, &mut Budget::new(), &mut Totals::default());
    assert!(facts.iter().all(|f| f.outcome == Outcome::Drawn));
    let kinds: Vec<_> = ready
        .iter()
        .map(|r| match r {
            Ready::Stroke { .. } => "stroke",
            Ready::Picture { .. } => "picture",
            Ready::Fill { .. } => "fill",
            Ready::Note { .. } => "note",
        })
        .collect();
    assert_eq!(kinds, ["stroke", "picture", "fill", "picture"]);
}

#[test]
fn a_cap_passed_by_an_earlier_mark_leaves_a_picture_out_before_it_is_read() {
    let mut totals = Totals {
        drawn: Drawn {
            page: 0,
            file: limits::MAX_FILE_DRAWN_PIXELS,
        },
        ..Totals::default()
    };
    let mut budget = Budget::new();
    let marks = [stroke(), picture(b"no jpeg", FIT)];
    let (ready, facts) = page(&marks, &mut budget, &mut totals);
    assert!(ready.is_empty());
    let file = work(super::super::FILE_PIXELS.1);
    assert_eq!([facts[0].outcome, facts[1].outcome], [file, file]);
}

#[test]
fn a_picture_s_bug_ends_the_run_and_is_not_a_picture_left_out() {
    super::super::force_picture_bug(true);
    let mut totals = Totals::default();
    totals.start_page();
    let result = prepare(
        &[stroke(), picture(BASELINE, FIT), stroke()],
        GRID,
        0,
        Writing {
            budget: &mut Budget::new(),
            totals: &mut totals,
            multiply: &mut false,
            fonts: &mut Fonts::default(),
            faces: &mut Faces::default(),
        },
    );
    super::super::force_picture_bug(false);
    assert_eq!(result.map(|_| ()), Err("a picture's row past its pixels"));
}

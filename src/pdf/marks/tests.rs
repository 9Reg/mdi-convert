//! The marks charged and built before a page (spec 0001 §3b "Marks", §8), on made-up marks.

use super::*;
use crate::marks::{Kind, Picture, Unsupported};
use crate::raster::Decoder;

const GRID: Grid = Grid {
    width: 1000,
    height: 1000,
    dpi_x: 300.0,
    dpi_y: 300.0,
};
const R0: Rect = Rect {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
};

fn stroke(tool: Tool, colour: u32, points: &[[f64; 2]]) -> Mark {
    let (width, height) = match tool {
        Tool::Highlighter => (3, 175),
        Tool::Pen => (15, 15),
    };
    Mark::Stroke(Ink {
        tool,
        colour,
        width,
        height,
        points: points.to_vec(),
        bounds: R0,
    })
}

/// A note of `side` thousandths of an inch a side at the top left.
fn note(side: i32, opacity: u8) -> Mark {
    let bounds = Rect {
        x: 0,
        y: 0,
        width: side,
        height: side,
    };
    Mark::Note(Note {
        bounds,
        hosted: bounds,
        transform: None,
        fill: 0x0000_FFFF,
        opacity,
        rtf: Vec::new(),
    })
}

/// The marks of a new page.
fn run(marks: &[Mark], budget: &mut Budget, totals: &mut Totals) -> (Vec<Ready>, Vec<MarkFact>) {
    let mut multiply = false;
    totals.start_page();
    prep(marks, 0, budget, totals, &mut multiply)
}

/// [`prepare`] on [`GRID`], with fonts and faces of its own.
fn prep(
    marks: &[Mark],
    content: u64,
    budget: &mut Budget,
    totals: &mut Totals,
    multiply: &mut bool,
) -> (Vec<Ready>, Vec<MarkFact>) {
    prepare(
        marks,
        GRID,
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

/// Totals with the file's drawn pixels at `file`.
fn file_at(file: u64) -> Totals {
    Totals {
        drawn: Drawn { page: 0, file },
        ..Totals::default()
    }
}

fn outcomes(facts: &[MarkFact]) -> Vec<Outcome> {
    facts.iter().map(|f| f.outcome).collect()
}

#[test]
fn each_kind_of_mark_has_its_outcome_in_order() {
    let marks = [
        stroke(
            Tool::Highlighter,
            0x0000_FFFF,
            &[[10.0, 10.0], [50.0, 12.0]],
        ),
        stroke(Tool::Highlighter, 0x0000_80FF, &[[10.0, 10.0]]),
        stroke(Tool::Pen, 0, &[[10.0, 10.0], [20.0, 30.0]]),
        stroke(Tool::Pen, 0, &[[10.0, 10.0]]),
        note(1000, 0),
        note(1000, 128),
        note(1000, 255),
        note(1000, 100),
        Mark::Picture(Picture {
            bounds: R0,
            hosted: R0,
            transform: None,
            jpeg: Vec::new(),
        }),
        Mark::Unsupported(Unsupported {
            kind: Some(Kind::Ink),
            fault: Fault::Isf,
            detail: "made up",
            bounds: None,
        }),
    ];
    let mut budget = Budget::new();
    let (ready, facts) = run(&marks, &mut budget, &mut Totals::default());
    assert_eq!(
        outcomes(&facts),
        [
            Outcome::Drawn,
            Outcome::LeftOut {
                fault: Fault::Colour,
                detail: COLOUR.1
            },
            Outcome::Drawn,
            Outcome::Drawn,
            Outcome::Nothing,
            Outcome::Drawn,
            Outcome::Drawn,
            Outcome::Drawn,
            Outcome::Nothing,
            Outcome::Unread,
        ]
    );
    // Only the fill of opacity 100 is drawn by a rule no key has checked.
    let unkeyed: Vec<_> = facts.iter().map(|f| f.unkeyed).collect();
    let mut expected = vec![None; 10];
    expected[7] = Some(MarkUnkeyed::TextFill);
    assert_eq!(unkeyed, expected);
    // Drawn: the highlighter (in Multiply), the pen's line, the pen's dot as a disc, three fills.
    assert_eq!(ready.len(), 6);
    assert!(matches!(ready[0], Ready::Fill { multiply: true, .. }));
    assert!(matches!(ready[1], Ready::Stroke { .. }));
    assert!(matches!(
        ready[2],
        Ready::Fill {
            multiply: false,
            ..
        }
    ));
    // A note's box: 1000 thousandths at 300 dpi is 300 px.
    assert_eq!(facts[4].area, Some([0, 0, 300, 300]));
    // States: Multiply, opacity 128 and opacity 100, each once.
    assert_eq!(budget.objects(), 3 * 2);
}

#[test]
fn the_page_s_drawn_pixels_stop_at_16_times_its_pixels() {
    // A note over the whole page (1000 px of 1000 at 300 dpi: 3334 thousandths) costs its pixels.
    let marks = vec![note(3334, 255); 18];
    let mut totals = Totals::default();
    let (ready, facts) = run(&marks, &mut Budget::new(), &mut totals);
    assert_eq!(ready.len(), 16);
    for fact in &facts[16..] {
        assert_eq!(
            fact.outcome,
            Outcome::LeftOut {
                fault: Fault::Work,
                detail: PAGE_PIXELS.1
            }
        );
    }
    assert_eq!(totals.drawn.page, 16_000_000);
    // A later page starts afresh.
    let (ready, _) = run(&marks[..1], &mut Budget::new(), &mut totals);
    assert_eq!(ready.len(), 1);
}

#[test]
fn past_the_file_s_drawn_pixels_every_later_mark_is_work() {
    let mut totals = file_at(limits::MAX_FILE_DRAWN_PIXELS - 1_000_000);
    let marks = vec![note(3334, 255); 2];
    let (ready, facts) = run(&marks, &mut Budget::new(), &mut totals);
    assert_eq!(ready.len(), 1);
    assert!(totals.over);
    let work = Outcome::LeftOut {
        fault: Fault::Work,
        detail: FILE_PIXELS.1,
    };
    assert_eq!(facts[1].outcome, work);
    let (ready, facts) = run(&marks[..1], &mut Budget::new(), &mut totals);
    assert!(ready.is_empty());
    assert_eq!(facts[0].outcome, work);
}

#[test]
fn a_mark_past_the_pdf_s_bytes_is_work_not_a_refusal() {
    let mut budget = Budget::new();
    budget.charge_bytes(limits::MAX_PDF_BYTES - 100).unwrap();
    let (ready, facts) = run(&[note(1000, 255)], &mut budget, &mut Totals::default());
    assert!(ready.is_empty());
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: PDF.1
        }
    );
    assert_eq!(budget.pdf_bytes(), limits::MAX_PDF_BYTES - 100);
}

#[test]
fn ink_off_the_page_is_nothing_and_far_ink_on_it_is_coordinates() {
    let off = stroke(Tool::Pen, 0, &[[-500.0, -500.0], [-400.0, -450.0]]);
    // At 300 dpi 1e6 points are 4 166 667 px: a segment from the page to past it.
    let far = stroke(Tool::Highlighter, 0, &[[10.0, 10.0], [10.0, 5_000_000.0]]);
    let (ready, facts) = run(&[off, far], &mut Budget::new(), &mut Totals::default());
    assert!(ready.is_empty());
    assert_eq!(facts[0].outcome, Outcome::Nothing);
    assert_eq!(
        facts[1].outcome,
        Outcome::LeftOut {
            fault: Fault::Coordinates,
            detail: COORDINATES.1
        }
    );
}

#[test]
fn the_marks_share_the_page_s_64_mib_with_its_drawing() {
    // A drawing that used all but 100 bytes of the page's content: a note (26 + 4 numbers and a
    // run, 700 bytes) is past it, `work`, and charges nothing; the drawing's own bytes are not
    // charged again.
    let mut budget = Budget::new();
    let mut totals = Totals::default();
    let mut multiply = false;
    totals.start_page();
    let (ready, facts) = prep(
        &[note(1000, 255)],
        limits::MAX_PAGE_CONTENT_BYTES - 100,
        &mut budget,
        &mut totals,
        &mut multiply,
    );
    assert!(ready.is_empty());
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: CONTENT.1
        }
    );
    assert_eq!(budget, Budget::new());
    // With room for it, the note is drawn.
    let (ready, facts) = prep(
        &[note(1000, 255)],
        limits::MAX_PAGE_CONTENT_BYTES - 700,
        &mut budget,
        &mut totals,
        &mut multiply,
    );
    assert_eq!((ready.len(), facts[0].outcome), (1, Outcome::Drawn));
}

#[test]
fn a_built_mark_s_slot_is_within_the_spec_s_memory_row() {
    // Spec 0001 §8, the marks' row: the built marks' slots, 100 000 at 192 bytes at most (measured
    // 192 with krilla 0.8.2).
    assert!(
        std::mem::size_of::<Ready>() <= 192,
        "{}",
        std::mem::size_of::<Ready>()
    );
}

#[test]
fn a_mark_not_drawn_keeps_no_charge() {
    // Each passes the caps and fails as it is built: a vertex past 1e6 points.
    let far = [[10.0, 10.0], [10.0, 5_000_000.0]];
    let marks = [
        stroke(Tool::Highlighter, 0x0000_FFFF, &far),
        stroke(Tool::Pen, 0, &far),
    ];
    let mut budget = Budget::new();
    let mut totals = Totals::default();
    let mut multiply = false;
    let (ready, facts) = prep(&marks, 0, &mut budget, &mut totals, &mut multiply);
    assert!(ready.is_empty());
    for fact in &facts {
        assert_eq!(
            fact.outcome,
            Outcome::LeftOut {
                fault: Fault::Coordinates,
                detail: COORDINATES.1
            }
        );
    }
    assert_eq!(budget, Budget::new(), "no content, no state");
    assert_eq!(totals.drawn, Drawn::default(), "no drawn pixels");
    assert!(!multiply, "Multiply's state not charged");

    // A note whose content passes the PDF's bytes: its pixels and its opacity's state stay out.
    let mut budget = Budget::new();
    budget.charge_bytes(limits::MAX_PDF_BYTES - 100).unwrap();
    let before = budget.clone();
    let mut totals = Totals::default();
    let (_, facts) = run(&[note(1000, 128)], &mut budget, &mut totals);
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: PDF.1
        }
    );
    assert_eq!((budget, totals.drawn), (before, Drawn::default()));
    assert!(!totals.opacities[128]);

    // A note whose opacity's state passes the PDF's bytes: its content and pixels stay out too.
    let mut budget = Budget::new();
    let content = Content {
        numbers: SHAPE_NUMBERS + MARK_NUMBERS,
        glyphs: 0,
        runs: 1,
    };
    let room = content.bytes() + limits::STATE_COST[1] - 1;
    budget.charge_bytes(limits::MAX_PDF_BYTES - room).unwrap();
    let before = budget.clone();
    let (ready, facts) = run(
        &[note(1000, 128), note(1000, 255)],
        &mut budget,
        &mut totals,
    );
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: PDF.1
        }
    );
    // The page's rest is left out with it.
    assert_eq!(facts[1].outcome, facts[0].outcome);
    assert!(ready.is_empty());
    assert_eq!((budget, totals.drawn), (before, Drawn::default()));
}

#[test]
fn a_mark_past_the_file_s_and_the_page_s_pixels_is_the_file_s_and_closes_the_file() {
    // 20 corner-to-corner segments of a highlighter on a page of 1000 x 1000: about 20 M px, past
    // the page's 16 M and, 10 from it, the file's.
    let mut points = vec![];
    for _ in 0..10 {
        points.push([0.0, 0.0]);
        points.push([999.0, 999.0]);
    }
    let mut totals = file_at(limits::MAX_FILE_DRAWN_PIXELS - 10);
    let (ready, facts) = run(
        &[stroke(Tool::Highlighter, 0x0000_FFFF, &points)],
        &mut Budget::new(),
        &mut totals,
    );
    let work = Outcome::LeftOut {
        fault: Fault::Work,
        detail: FILE_PIXELS.1,
    };
    assert!(ready.is_empty());
    assert_eq!(facts[0].outcome, work);
    assert!(totals.over);
    // A small note on the next page is left out too.
    let (ready, facts) = run(&[note(10, 255)], &mut Budget::new(), &mut totals);
    assert!(ready.is_empty());
    assert_eq!(facts[0].outcome, work);
}

#[test]
fn a_highlighter_with_no_pixel_on_the_page_is_nothing_whatever_its_colour() {
    let odd = 0x0080_00FF;
    let marks = [
        stroke(Tool::Highlighter, odd, &[[-500.0, -500.0]]),
        stroke(
            Tool::Highlighter,
            odd,
            &[[-500.0, -500.0], [-400.0, -450.0]],
        ),
        stroke(Tool::Highlighter, odd, &[[10.0, 10.0]]),
    ];
    let mut budget = Budget::new();
    let (ready, facts) = run(&marks, &mut budget, &mut Totals::default());
    assert!(ready.is_empty());
    assert_eq!(
        outcomes(&facts),
        [
            Outcome::Nothing,
            Outcome::Nothing,
            Outcome::LeftOut {
                fault: Fault::Colour,
                detail: COLOUR.1
            },
        ]
    );
    assert_eq!(budget, Budget::new(), "nothing charged");
}

#[test]
fn the_marks_go_on_from_the_drawn_pixels_of_the_page_before_them() {
    // A page whose `BLCT` shapes drew 15 500 000 of its 16 000 000: a note over it (1 000 000) is
    // past the page's, a small one is not.
    let mut totals = file_at(15_500_000);
    totals.drawn.page = 15_500_000;
    let mut multiply = false;
    let marks = [note(3334, 255), note(100, 255)];
    let (ready, facts) = prep(&marks, 0, &mut Budget::new(), &mut totals, &mut multiply);
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: PAGE_PIXELS.1
        }
    );
    // The page's rest is left out with it.
    assert_eq!(facts[1].outcome, facts[0].outcome);
    assert!(ready.is_empty());
}

/// The writer of a one-page `BLCT` file, its page drawn with no marks: the page's shapes' pixels.
fn blct_shapes() -> u64 {
    let d = crate::enc::blct::good();
    let built = crate::enc::blct::file(&[(d.strip(), 24, 16)], Some(&d.ole2()));
    let doc = built.doc();
    let (writer, _, _) = blct_writer(Drawn::default())
        .add_marked_page(
            &doc.pages[0],
            &mut Decoder::new(&doc),
            &mut Faces::default(),
            |_| (),
            Vec::<Mark>::new,
        )
        .unwrap();
    assert_eq!(writer.marks.drawn.page, writer.marks.drawn.file);
    writer.marks.drawn.page
}

fn blct_writer(drawn: Drawn) -> super::super::Writer {
    let info = super::super::Info {
        created: None,
        moment: crate::date::Moment::from(std::time::UNIX_EPOCH),
        creator: None,
    };
    let mut writer = super::super::Writer::new(&info, Budget::new()).unwrap();
    writer.marks.drawn = drawn;
    writer
}

#[test]
fn a_blct_page_s_shapes_and_its_marks_share_one_total_a_page_and_a_file() {
    let shapes = blct_shapes();
    assert!(shapes > 0);
    let d = crate::enc::blct::good();
    let built = crate::enc::blct::file(&[(d.strip(), 24, 16)], Some(&d.ole2()));
    let doc = built.doc();
    let page = &doc.pages[0];
    // The page: 24 x 16 = 384 px, its cap 6144. A note over it is 384 more each.
    let whole = note(1_000_000, 255);
    let fit = usize::try_from((6144 - shapes) / 384).unwrap();
    let marks = vec![whole; fit + 1];
    let (writer, facts, _) = blct_writer(Drawn::default())
        .add_marked_page(
            page,
            &mut Decoder::new(&doc),
            &mut Faces::default(),
            |_| (),
            || &marks,
        )
        .unwrap();
    assert_eq!(outcomes(&facts[..fit]), vec![Outcome::Drawn; fit]);
    assert_eq!(
        facts[fit].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: PAGE_PIXELS.1
        }
    );
    let page_total = shapes + 384 * fit as u64;
    assert_eq!(
        writer.marks.drawn,
        Drawn {
            page: page_total,
            file: page_total
        }
    );

    // The file: the shapes fit to its cap exactly, and the marks after them are left out.
    let cap = limits::MAX_FILE_DRAWN_PIXELS;
    let (writer, facts, _) = blct_writer(Drawn {
        page: 0,
        file: cap - shapes,
    })
    .add_marked_page(
        page,
        &mut Decoder::new(&doc),
        &mut Faces::default(),
        |_| (),
        || &marks[..1],
    )
    .unwrap();
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: FILE_PIXELS.1
        }
    );
    assert_eq!(writer.marks.drawn.file, cap);
    // One fewer, and the shapes themselves pass it: `BLCT`'s total is a refusal (§8, "Work").
    let refused = blct_writer(Drawn {
        page: 0,
        file: cap - shapes + 1,
    })
    .add_marked_page(
        page,
        &mut Decoder::new(&doc),
        &mut Faces::default(),
        |_| (),
        Vec::<Mark>::new,
    );
    assert!(refused.is_err());
}

#[test]
fn numbers_for_krilla_are_finite_in_range_and_tiny_ones_are_0() {
    assert_eq!(points(1e6), Some(1e6));
    assert_eq!(points(-1e6 - 1.0), None);
    assert_eq!(points(f64::NAN), None);
    assert_eq!(points(5e-7), Some(0.0));
    assert_eq!(points(0.25), Some(0.25));
    assert!(disc((1.0, 1.0), 0.2).is_some());
    assert!(disc((999_999.9, 0.0), 0.2).is_none());
}

#[test]
fn past_a_cap_ink_nobody_can_see_is_still_nothing() {
    let off = [[-500.0, -500.0]];
    let unseen = [
        stroke(Tool::Highlighter, 0x0000_FFFF, &off),
        stroke(Tool::Pen, 0x0000_00FF, &off),
        note(1000, 0),
    ];
    // The file's drawn pixels one from its cap: a one-inch note passes it, and stops the file.
    let mut totals = file_at(limits::MAX_FILE_DRAWN_PIXELS - 1);
    let mut marks = vec![note(1000, 255)];
    marks.extend(unseen.iter().cloned());
    let (_, facts) = run(&marks, &mut Budget::new(), &mut totals);
    assert!(totals.over);
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: FILE_PIXELS.1
        }
    );
    assert_eq!(outcomes(&facts[1..]), vec![Outcome::Nothing; 3]);
    // The next page, its only marks the unseen ones: no fault, so nothing for C1.
    let (ready, facts) = run(&unseen, &mut Budget::new(), &mut totals);
    assert!(ready.is_empty());
    assert_eq!(outcomes(&facts), vec![Outcome::Nothing; 3]);
}

/// The RTF of the shape seen (MDI-FORMAT §13.6) around `text`, made up.
fn rtf(text: &str) -> Vec<u8> {
    format!(
        "{{\\rtf1\\ansi\\ansicpg1252\\deff0{{\\fonttbl{{\\f0\\fnil\\fcharset0 Tahoma;}}}}\
         \\viewkind4\\uc1\\pard\\lang1033\\f0\\fs18 {text}\\par\r\n}}"
    )
    .into_bytes()
}

/// A note of `side` thousandths of an inch a side at `opacity`, with `text`.
fn note_with(side: i32, opacity: u8, text: &str) -> Mark {
    let Mark::Note(mut n) = note(side, opacity) else {
        panic!("a note")
    };
    n.rtf = rtf(text);
    Mark::Note(n)
}

#[test]
fn a_notes_text_is_drawn_after_its_fill_even_at_opacity_0() {
    let marks = [
        note_with(1000, 0, "made up words"),
        note_with(1000, 128, "more"),
    ];
    let mut budget = Budget::new();
    let mut totals = Totals::default();
    let (ready, facts) = run(&marks, &mut budget, &mut totals);
    // Opacity 0: no fill, the text; 128: the fill and the text, one slot each.
    assert_eq!(ready.len(), 2);
    assert!(matches!(&ready[0], Ready::Note { fill: None, .. }));
    assert!(matches!(&ready[1], Ready::Note { fill: Some(_), .. }));
    assert_eq!(outcomes(&facts), [Outcome::Drawn, Outcome::Drawn]);
    let fact = facts[0].note.as_ref().unwrap();
    assert!(fact.drawn());
    assert_eq!(fact.text.as_deref(), Some("made up words\n"));
    assert_eq!((fact.lines, fact.missing, fact.reasons.len()), (1, 0, 0));
    assert_eq!(fact.overflow, Some(layout::Overflow::None));
    assert!(fact.font.is_some());
    // Its characters (14 and 5, the breaks included) are on the page's total.
    let charged = totals.notes;
    totals.notes.start_page();
    assert_ne!(charged, totals.notes);
    // Its glyphs and font are charged: more than the fill's alone.
    let mut fill_only = Budget::new();
    let _ = run(&[note(1000, 128)], &mut fill_only, &mut Totals::default());
    assert!(budget.object_bytes() > fill_only.object_bytes());
}

#[test]
fn a_note_s_text_left_out_keeps_its_fill_and_says_why() {
    // The file's characters are full: the text is `work`, the fill stays drawn.
    let mut totals = Totals::default();
    let mut big = Totals::default();
    for _ in 0..limits::MAX_FILE_NOTE_CHARS / limits::MAX_PAGE_NOTE_CHARS {
        big.notes.start_page();
        let mut text = crate::marks::rtf::read(&[]);
        text.chars = usize::try_from(limits::MAX_PAGE_NOTE_CHARS).unwrap();
        let charge = big.notes.check(&text).unwrap();
        big.notes.commit(charge);
    }
    totals.notes = big.notes;
    let (ready, facts) = run(
        &[note_with(1000, 255, "x")],
        &mut Budget::new(),
        &mut totals,
    );
    assert_eq!(ready.len(), 1);
    assert!(matches!(&ready[0], Ready::Fill { .. }));
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: note_text::FILE_CHARS.1
        }
    );
    let fact = facts[0].note.as_ref().unwrap();
    assert!(!fact.drawn() && fact.text.is_none());
}

#[test]
fn an_unkeyed_fill_painted_is_unkeyed_whatever_becomes_of_its_text() {
    // Opacity 64: text drawn, text past the page's characters, a fill left out.
    let past = "i".repeat(usize::try_from(limits::MAX_PAGE_NOTE_CHARS).unwrap());
    let mut totals = Totals::default();
    let (ready, facts) = run(
        &[note_with(1000, 64, "x"), note_with(1000, 64, &past)],
        &mut Budget::new(),
        &mut totals,
    );
    assert_eq!(ready.len(), 2);
    assert!(
        matches!(&ready[1], Ready::Fill { .. }),
        "the fill is painted"
    );
    assert_eq!(
        outcomes(&facts),
        [
            Outcome::Drawn,
            Outcome::LeftOut {
                fault: Fault::Work,
                detail: note_text::PAGE_CHARS.1
            }
        ]
    );
    assert!(
        facts
            .iter()
            .all(|f| f.unkeyed == Some(MarkUnkeyed::TextFill))
    );
    // A fill not painted is not unkeyed: opacity 64 off the page's pixels, and opacity 0.
    let mut marks = vec![note(3334, 255); 17];
    marks.push(note_with(1000, 64, "x"));
    marks.push(note_with(1000, 0, "x"));
    let (_, facts) = run(&marks, &mut Budget::new(), &mut Totals::default());
    assert!(matches!(facts[17].outcome, Outcome::LeftOut { .. }));
    assert!(facts.iter().all(|f| f.unkeyed.is_none()));
}

#[test]
fn a_note_s_fact_text_not_had_leaves_no_charge() {
    let mut fill_only = Budget::new();
    let _ = run(&[note(1000, 128)], &mut fill_only, &mut Totals::default());
    let (mut budget, mut totals) = (Budget::new(), Totals::default());
    super::no_memory::fail_shown();
    let (ready, facts) = run(
        &[note_with(1000, 128, "made up words")],
        &mut budget,
        &mut totals,
    );
    // The text is left out for memory before its characters, content, fonts or glyphs are added:
    // the fill alone is drawn and charged.
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: MEMORY.0,
            detail: MEMORY.1
        }
    );
    assert!(matches!(ready.as_slice(), [Ready::Fill { .. }]));
    assert_eq!(totals.notes, Totals::default().notes);
    assert_eq!(budget, fill_only);
}

#[test]
fn a_scaled_note_s_text_is_under_its_transform_and_a_scale_of_0_draws_nothing() {
    let scaled = |sx: f64| {
        let Mark::Note(mut n) = note_with(1000, 0, "abc") else {
            panic!("a note")
        };
        n.transform = Some(crate::marks::Scale {
            sx,
            dx: 10.0,
            sy: 0.5,
            dy: 0.0,
        });
        Mark::Note(n)
    };
    let (ready, facts) = run(&[scaled(0.581)], &mut Budget::new(), &mut Totals::default());
    assert_eq!(ready.len(), 1);
    assert_eq!(facts[0].outcome, Outcome::Drawn);
    let mut totals = Totals::default();
    let (ready, facts) = run(&[scaled(1e-9)], &mut Budget::new(), &mut totals);
    assert!(ready.is_empty());
    assert_eq!(facts[0].outcome, Outcome::Nothing);
    let fact = facts[0].note.as_ref().unwrap();
    assert!(!fact.drawn() && fact.left_out.is_none());
    // Hidden, it reports nothing as drawn, as a text left out does, and charges nothing.
    assert_eq!(
        (fact.overflow, fact.lines, fact.missing, fact.no_unicode),
        (None, 0, 0, 0)
    );
    assert!(fact.font.is_none() && fact.text.is_none() && !fact.embedded_missing);
    assert_eq!(totals.notes, Totals::default().notes);
}

/// A note at opacity 0 with `text`, its hosted box at `x` (units), under `scale`.
fn placed(x: i32, text: &str, scale: Option<crate::marks::Scale>) -> Mark {
    let Mark::Note(mut n) = note_with(1000, 0, text) else {
        panic!("a note")
    };
    n.hosted.x = x;
    n.transform = scale;
    Mark::Note(n)
}

#[test]
fn a_line_s_end_spaces_are_held_to_the_range_through_the_transform() {
    let coordinates = Outcome::LeftOut {
        fault: Fault::Coordinates,
        detail: COORDINATES.1,
    };
    let wide = |sx: f64| {
        Some(crate::marks::Scale {
            sx,
            dx: 0.0,
            sy: 1.0,
            dy: 0.0,
        })
    };
    // The lines start at 0 (hosted x -30): 40 000 spaces under sx 1e6, and "a" and the spaces under
    // sx 1000, put their pens far past 1e6 points, though nothing past the "a" shows.
    let spaces = " ".repeat(40_000);
    for mark in [
        placed(-30, &spaces, wide(1e6)),
        placed(-30, &format!("a{spaces}"), wide(1000.0)),
    ] {
        let mut totals = Totals::default();
        let (ready, facts) = run(&[mark], &mut Budget::new(), &mut totals);
        assert!(ready.is_empty());
        assert_eq!(facts[0].outcome, coordinates);
        assert_eq!(totals.notes, Totals::default().notes);
    }
    // Untransformed, far right: the "a" is in range, its spaces' pens are not. Refused when counted,
    // before the content: with the page's content full, `coordinates`, not `work`.
    let far = placed(13_800_000, &format!("a{spaces}"), None);
    note_draw::spent::take();
    let (mut budget, mut totals, mut multiply) = (Budget::new(), Totals::default(), false);
    totals.start_page();
    let content = limits::MAX_PAGE_CONTENT_BYTES;
    let (ready, facts) = prep(&[far], content, &mut budget, &mut totals, &mut multiply);
    assert!(ready.is_empty());
    assert_eq!(facts[0].outcome, coordinates);
    assert_eq!(note_draw::spent::take(), 0);
    // The same "a" alone is drawn: only the spaces were out of range.
    let (ready, facts) = run(
        &[placed(13_800_000, "a", None)],
        &mut Budget::new(),
        &mut Totals::default(),
    );
    assert_eq!((ready.len(), facts[0].outcome), (1, Outcome::Drawn));
}

#[test]
fn a_note_s_outcome_is_its_text_s_whatever_its_fill() {
    let hidden = |opacity: u8| {
        let Mark::Note(mut n) = note_with(1000, opacity, "abc") else {
            panic!("a note")
        };
        n.transform = Some(crate::marks::Scale {
            sx: 0.0,
            dx: 0.0,
            sy: 1.0,
            dy: 0.0,
        });
        Mark::Note(n)
    };
    // Hidden by a scale of 0 under a painted fill: not drawn, no fault; the fill is painted, and at
    // opacity 64 is `text-fill`.
    let (ready, facts) = run(
        &[hidden(255), hidden(64)],
        &mut Budget::new(),
        &mut Totals::default(),
    );
    assert!(matches!(
        ready.as_slice(),
        [Ready::Fill { .. }, Ready::Fill { .. }]
    ));
    assert_eq!(outcomes(&facts), [Outcome::Nothing; 2]);
    assert!(facts.iter().all(|f| !f.note.as_ref().unwrap().drawn()));
    assert_eq!(
        (facts[0].unkeyed, facts[1].unkeyed),
        (None, Some(MarkUnkeyed::TextFill))
    );
    // A text drawn is `Drawn` at any opacity; a text of no character is its fill's.
    let (_, facts) = run(
        &[
            note_with(1000, 0, "x"),
            note_with(1000, 64, "x"),
            note_with(1000, 0, ""),
            note_with(1000, 255, ""),
        ],
        &mut Budget::new(),
        &mut Totals::default(),
    );
    assert_eq!(
        outcomes(&facts),
        [
            Outcome::Drawn,
            Outcome::Drawn,
            Outcome::Nothing,
            Outcome::Drawn
        ]
    );
}

/// A note at opacity 0 whose text alternates a found and a missing glyph (U+E000, private use),
/// `pairs` times: every glyph its own run (review of the notes' drawing, findings 1 and 3).
fn alternating(pairs: usize) -> Mark {
    note_with(1000, 0, &"a\\u57344?".repeat(pairs))
}

#[test]
fn a_note_s_text_past_the_page_s_content_is_refused_before_a_run_is_built() {
    note_draw::spent::take();
    let marks = [alternating(20_000)];
    // The page's content 1 MB from its 64 MiB: the text's 40 000 runs pass it.
    let content = limits::MAX_PAGE_CONTENT_BYTES - 1_000_000;
    let (mut budget, mut totals, mut multiply) = (Budget::new(), Totals::default(), false);
    totals.start_page();
    let (ready, facts) = prep(&marks, content, &mut budget, &mut totals, &mut multiply);
    assert!(ready.is_empty());
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: CONTENT.1
        }
    );
    assert_eq!(note_draw::spent::take(), 0);
    assert_eq!(totals.notes, Totals::default().notes);
    // With room, the same text is built: one run a glyph, as counted.
    let (ready, _) = run(&marks, &mut Budget::new(), &mut Totals::default());
    assert_eq!(note_draw::spent::take(), 40_000);
    let Some(Ready::Note { text, .. }) = ready.first() else {
        panic!("a note's text")
    };
    assert_eq!(text.runs().len(), 40_000);
    assert_eq!(text.content().runs, 40_001);
}

#[test]
fn a_page_already_stopped_builds_no_later_note_s_text() {
    note_draw::spent::take();
    // 17 fills over the whole page: the 17th passes its 16 × pixels and stops the page.
    let mut marks = vec![note(3334, 255); 17];
    marks.push(alternating(20_000));
    marks.push(note_with(1000, 0, "\\par\\par"));
    let (_, facts) = run(&marks, &mut Budget::new(), &mut Totals::default());
    let page = Outcome::LeftOut {
        fault: Fault::Work,
        detail: PAGE_PIXELS.1,
    };
    assert_eq!(facts[16].outcome, page);
    assert_eq!(facts[17].outcome, page);
    assert_eq!(note_draw::spent::take(), 0);
    // A text of breaks only draws nothing: no fault over ink nobody sees.
    assert_eq!(facts[18].outcome, Outcome::Nothing);
}

#[test]
fn a_picture_s_bug_ends_a_picture_page_with_a_bug_not_a_left_out_picture() {
    let d = crate::enc::blct::good();
    let built = crate::enc::blct::file(&[(d.strip(), 24, 16)], Some(&d.ole2()));
    let doc = built.doc();
    let bounds = Rect {
        width: 80,
        height: 53,
        ..R0
    };
    let marks = vec![Mark::Picture(Picture {
        bounds,
        hosted: bounds,
        transform: None,
        jpeg: include_bytes!("../../../tests/data/jpeg/baseline.jpg").to_vec(),
    })];
    let run = || {
        blct_writer(Drawn::default()).add_marked_page(
            &doc.pages[0],
            &mut Decoder::new(&doc),
            &mut Faces::default(),
            |_| (),
            || &marks,
        )
    };
    // Unforced, the picture is drawn: the seam is what makes the bug.
    let (_, facts, _) = run().unwrap();
    assert_eq!(outcomes(&facts), [Outcome::Drawn]);
    super::force_picture_bug(true);
    let forced = run();
    super::force_picture_bug(false);
    assert!(matches!(forced, Err(crate::pdf::WriteError::Bug(_))));
}

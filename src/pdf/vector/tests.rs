//! A vector page's marks: read, charged and drawn after the walk (spec 0001 §3b "Marks", §8).

use std::cell::Cell;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::date::Moment;
use crate::draw::{Sheet, draw_page};
use crate::emf::{Reader, Turn};
use crate::enc::emf as enc;
use crate::limits;
use crate::marks::{Note, Rect};
use crate::pdf::budget::Budget;
use crate::pdf::document::Info;
use crate::pdf::marks::Outcome;

const GRID: Grid = Grid {
    width: 2480,
    height: 3508,
    dpi_x: 300.0,
    dpi_y: 300.0,
};

/// A page with one SRCCOPY picture, and its EMF.
fn picture_page() -> (draw::Page, Vec<u8>) {
    let emf = enc::emf_of(&[enc::stretch_dibits(enc::COPY, Some(&enc::bmp(4, 4, 8)))]);
    let mut reader = Reader::new();
    let mut walk = reader.records(&emf).unwrap();
    let sheet = Sheet {
        pixels: [2480, 3508],
        width_pt: 595.2,
        height_pt: 841.92,
    };
    let page = draw_page(&mut walk, Turn::None, sheet).unwrap();
    (page, emf)
}

fn writer(budget: Budget) -> Writer {
    let info = Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    };
    Writer::new(&info, budget).unwrap()
}

/// An opaque note of 1 x 1 inch: 30 numbers and a run, 700 bytes by the estimate.
fn note() -> Mark {
    let bounds = Rect {
        x: 100,
        y: 100,
        width: 1000,
        height: 1000,
    };
    Mark::Note(Note {
        bounds,
        hosted: bounds,
        transform: None,
        fill: 0x00FF_0000,
        opacity: 255,
        rtf: vec![],
    })
}

/// The PDF bytes a new writer has charged once the picture page, without marks, is written.
fn bytes_of_the_page() -> u64 {
    let (page, emf) = picture_page();
    let (writer, left_out) = writer(Budget::new()).add_vector_page(page, &emf).unwrap();
    assert!(left_out.is_empty());
    writer.budget.pdf_bytes()
}

/// A budget with the PDF bytes the page needs left, less `short`.
fn budget_short(short: u64) -> Budget {
    let mut budget = Budget::new();
    budget
        .charge_bytes(limits::MAX_PDF_BYTES - bytes_of_the_page() + short)
        .unwrap();
    budget
}

/// The EMF as the writer gets it, telling when it is dropped.
struct Watched<'a> {
    emf: Vec<u8>,
    dropped: &'a Cell<bool>,
}

impl AsRef<[u8]> for Watched<'_> {
    fn as_ref(&self) -> &[u8] {
        &self.emf
    }
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        self.dropped.set(true);
    }
}

#[test]
fn the_emf_is_freed_before_the_marks_are_read() {
    let (page, emf) = picture_page();
    let dropped = Cell::new(false);
    let freed_when_read = Cell::new(None);
    let watched = Watched {
        emf,
        dropped: &dropped,
    };
    let read = || {
        freed_when_read.set(Some(dropped.get()));
        vec![note()]
    };
    let (_, left_out, marked) = writer(Budget::new())
        .vector_page(page, watched, Some((GRID, &mut Faces::default(), read)))
        .unwrap();
    assert!(left_out.is_empty(), "the picture was drawn from it");
    assert_eq!(freed_when_read.get(), Some(true));
    let (facts, marks) = marked.unwrap();
    assert_eq!((facts[0].outcome, marks.len()), (Outcome::Drawn, 1));
}

#[test]
fn a_page_at_the_pdf_s_cap_leaves_out_its_marks_not_the_page() {
    // Room for the page and its picture, not for the note as well: the picture is charged first,
    // so the note is `work` and the page is written (§8 "PDF output").
    let (page, emf) = picture_page();
    let (writer, left_out, facts, _) = writer(budget_short(0))
        .add_marked_vector_page(page, emf, GRID, &mut Faces::default(), || vec![note()])
        .unwrap();
    assert!(left_out.is_empty());
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: crate::marks::Fault::Work,
            detail: "a cap of the PDF (spec 0001 §8)"
        }
    );
    assert_eq!(writer.budget.pdf_bytes(), limits::MAX_PDF_BYTES);
    assert_eq!(writer.pages, 1, "the page is in the PDF");
    writer.finish().unwrap();
}

#[test]
fn a_picture_that_stops_the_pdf_leaves_the_marks_unread() {
    // One byte short of the page: the picture, the last charge, stops the PDF; the marks are not
    // read, and the page is refused after its `finish`.
    let (page, emf) = picture_page();
    let mut read = false;
    let mut faces = Faces::default();
    let result =
        writer(budget_short(1)).add_marked_vector_page(page, emf, GRID, &mut faces, || {
            read = true;
            vec![note()]
        });
    assert!(matches!(result, Err(WriteError::OverCap { .. })));
    assert!(!read);
}

#[test]
fn the_drawing_s_content_leaves_the_marks_less_of_the_page_s_64_mib() {
    // A drawing whose estimate is 100 bytes short of the page's content: the note (700) is `work`,
    // and the page is written.
    let (mut page, emf) = picture_page();
    let words = (limits::MAX_PAGE_CONTENT_BYTES - 100) / limits::CONTENT_WORD_BYTES;
    page.numbers = words - page.glyphs - page.runs * 5;
    let (_, left_out, facts, _) = writer(Budget::new())
        .add_marked_vector_page(page, emf, GRID, &mut Faces::default(), || vec![note()])
        .unwrap();
    assert!(left_out.is_empty());
    assert_eq!(
        facts[0].outcome,
        Outcome::LeftOut {
            fault: crate::marks::Fault::Work,
            detail: "the page content (64 MiB)"
        }
    );
}

#[test]
fn a_note_s_face_is_loaded_and_proved_inside_the_open_page_and_the_page_is_written() {
    // The document's Tahoma is asked for first by the note (spec 0001 §3c): its directory check,
    // rebuild, check 1 and proof run after the walk, inside the open page (§3d; the proof is a
    // second krilla document under `catch_unwind`, nothing pushed on this page). 'A' is code F0DF
    // by the mirror rule.
    let (page, emf) = picture_page();
    let tahoma: Vec<u16> = "Tahoma".encode_utf16().collect();
    let mut faces = Faces::of_fonts(vec![(tahoma, crate::font::face_font(&[(0xF0DF, 1)]))]);
    let Mark::Note(mut text) = note() else {
        unreachable!("a note")
    };
    text.rtf = b"{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}\
        \\viewkind4\\uc1\\pard\\lang1033\\f0\\fs18 A\\par\r\n}"
        .to_vec();
    assert_eq!(faces.loaded_count(), 0);
    let (writer, left_out, facts, _) = writer(Budget::new())
        .add_marked_vector_page(page, emf, GRID, &mut faces, || vec![Mark::Note(text)])
        .unwrap();
    assert!(left_out.is_empty());
    assert_eq!(faces.loaded_count(), 1, "loaded and proved for the note");
    let fact = facts[0].note.as_ref().unwrap();
    assert!(fact.drawn());
    assert_eq!(
        fact.font.as_ref().map(|f| f.found),
        Some(crate::draw::Found::Embedded)
    );
    assert_eq!(writer.pages, 1);
    writer.finish().unwrap();
}

#[test]
fn a_picture_s_bug_ends_a_vector_page_with_a_bug_after_the_page_is_finished() {
    let bounds = Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 53,
    };
    let marks = vec![Mark::Picture(crate::marks::Picture {
        bounds,
        hosted: bounds,
        transform: None,
        jpeg: include_bytes!("../../../tests/data/jpeg/baseline.jpg").to_vec(),
    })];
    let run = |marks: &Vec<Mark>| {
        let (page, emf) = picture_page();
        writer(Budget::new())
            .add_marked_vector_page(page, emf, GRID, &mut Faces::default(), || marks.clone())
    };
    // Unforced, the picture is drawn: the seam is what makes the bug.
    let (_, _, facts, _) = run(&marks).unwrap();
    assert_eq!(facts[0].outcome, Outcome::Drawn);
    crate::pdf::marks::force_picture_bug(true);
    let forced = run(&marks);
    crate::pdf::marks::force_picture_bug(false);
    // Returned, not panicked: krilla's half-done-page panic is not met.
    assert!(matches!(forced, Err(WriteError::Bug(_))));
}

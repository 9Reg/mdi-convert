//! The grouping of a page's facts, on made-up facts only.

use super::*;
use crate::draw::{Entry, Found, Later};
use crate::marks::{Fault, Marks, Unread, Unsupported};
use crate::pdf::{MarkUnkeyed, NoteFact};

fn type_entry(record_type: Option<u32>, count: u64, area: Option<Area>) -> TypeEntry {
    TypeEntry {
        record_type,
        count,
        area,
    }
}

fn kind_entry(kind: &str, count: Option<u64>, area: Option<Area>) -> KindEntry {
    KindEntry {
        kind: kind.to_owned(),
        count,
        area,
    }
}

#[test]
fn left_out_records_of_one_type_merge_into_the_drawing_s_entry() {
    let facts = Facts {
        unsupported: vec![Entry {
            kind: Some(123),
            count: 2,
            area: Some([10, 10, 20, 20]),
        }],
        ..Facts::default()
    };
    let left_out = [
        LeftOut {
            record: 123,
            area: [0, 15, 12, 30],
        },
        LeftOut {
            record: 123,
            area: [5, 5, 8, 8],
        },
        LeftOut {
            record: 43,
            area: [1, 2, 3, 4],
        },
    ];
    assert_eq!(
        vector_unsupported(&facts, &left_out),
        vec![
            type_entry(Some(123), 4, Some([0, 5, 20, 30])),
            type_entry(Some(43), 1, Some([1, 2, 3, 4])),
        ]
    );
}

#[test]
fn types_over_128_share_null_and_a_later_record_has_no_box() {
    let facts = Facts {
        unsupported: vec![Entry {
            kind: None,
            count: 1,
            area: Some([0, 0, 5, 5]),
        }],
        not_drawn_yet: vec![(300, Later::Pattern, 2), (42, Later::Pattern, 3)],
        ..Facts::default()
    };
    let left_out = [LeftOut {
        record: 200,
        area: [4, 4, 9, 9],
    }];
    assert_eq!(
        vector_unsupported(&facts, &left_out),
        vec![
            type_entry(None, 4, Some([0, 0, 9, 9])),
            type_entry(Some(42), 3, None),
        ]
    );
    // Nothing unsupported: the page is covered.
    assert!(vector_unsupported(&Facts::default(), &[]).is_empty());
}

#[test]
fn a_vector_page_s_unkeyed_is_the_drawing_s_by_name() {
    let facts = Facts {
        unkeyed: vec![Entry {
            kind: Unkeyed::Dash,
            count: 7,
            area: None,
        }],
        ..Facts::default()
    };
    assert_eq!(
        vector_unkeyed(&facts),
        vec![kind_entry("dash", Some(7), None)]
    );
}

fn unsupported(fault: Fault) -> Mark {
    Mark::Unsupported(Unsupported {
        kind: None,
        fault,
        detail: "made up",
        bounds: None,
    })
}

fn fact(outcome: Outcome, area: Option<Area>) -> MarkFact {
    MarkFact {
        outcome,
        area,
        note: None,
        unkeyed: None,
    }
}

fn left_out(fault: Fault, area: Option<Area>) -> MarkFact {
    fact(
        Outcome::LeftOut {
            fault,
            detail: "made up",
        },
        area,
    )
}

fn note(text: Option<&str>, font: Option<FontUse>) -> NoteFact {
    NoteFact {
        text: text.map(str::to_owned),
        left_out: None,
        overflow: text.map(|_| Overflow::Box),
        reasons: vec![],
        lines: u64::from(text.is_some()),
        missing: 2,
        no_unicode: 3,
        font,
        embedded_missing: false,
    }
}

/// A read tag of `facts.len()` marks (their kind is not read here) and `past_cap` more.
fn read(facts: &[MarkFact], faults: &[(usize, Fault)], past_cap: u64) -> PageMarks {
    let mut list: Vec<Mark> = facts.iter().map(|_| unsupported(Fault::Work)).collect();
    for &(at, fault) in faults {
        list[at] = unsupported(fault);
    }
    PageMarks::Read(Marks { list, past_cap })
}

#[test]
fn a_page_without_the_tag_has_no_marks_and_a_tag_not_read_one_fault() {
    assert_eq!(marks_report(&PageMarks::Absent, &[]), Ok(None));
    let tag = PageMarks::Unread(Unread {
        fault: Fault::Zlib,
        detail: "made up",
    });
    assert_eq!(
        marks_report(&tag, &[]),
        Ok(Some(MarksReport {
            count: None,
            drawn: 0,
            unkeyed: vec![],
            unsupported: vec![kind_entry("zlib", None, None)],
            notes: vec![],
        }))
    );
}

#[test]
fn faults_group_by_name_and_nodes_past_the_cap_are_work_without_a_box() {
    let facts = [
        fact(Outcome::Drawn, Some([0, 0, 4, 4])),
        left_out(Fault::Colour, Some([10, 10, 20, 20])),
        fact(Outcome::Unread, Some([30, 0, 40, 5])),
        left_out(Fault::Colour, Some([5, 15, 12, 25])),
        fact(Outcome::Nothing, Some([1, 1, 2, 2])),
        left_out(Fault::Work, Some([50, 50, 60, 60])),
    ];
    let tag = read(&facts, &[(2, Fault::Isf)], 3);
    let got = marks_report(&tag, &facts).unwrap().unwrap();
    assert_eq!(got.count, Some(9));
    assert_eq!(got.drawn, 1);
    assert!(got.unkeyed.is_empty());
    assert!(got.notes.is_empty());
    assert_eq!(
        got.unsupported,
        vec![
            kind_entry("colour", Some(2), Some([5, 10, 20, 25])),
            kind_entry("isf", Some(1), Some([30, 0, 40, 5])),
            kind_entry("work", Some(4), Some([50, 50, 60, 60])),
        ]
    );
    // Past the cap alone: `work`, no box.
    let got = marks_report(&read(&[], &[], 3), &[]).unwrap().unwrap();
    assert_eq!(got.unsupported, vec![kind_entry("work", Some(3), None)]);
}

#[test]
fn a_fill_of_no_key_is_unkeyed_and_a_note_is_in_notes() {
    let mut filled = fact(Outcome::Drawn, Some([0, 0, 100, 40]));
    filled.unkeyed = Some(MarkUnkeyed::TextFill);
    filled.note = Some(Box::new(note(Some("made up\n"), None)));
    let mut hidden = fact(
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: "made up",
        },
        None,
    );
    let mut text = note(None, None);
    text.left_out = Some((Fault::Work, "made up"));
    text.reasons = vec![crate::marks::rtf::Plain::Header];
    hidden.note = Some(Box::new(text));
    let facts = [filled, hidden];
    let got = marks_report(&read(&facts, &[], 0), &facts)
        .unwrap()
        .unwrap();
    assert_eq!(got.drawn, 1);
    assert_eq!(
        got.unkeyed,
        vec![kind_entry("text-fill", Some(1), Some([0, 0, 100, 40]))]
    );
    assert_eq!(got.unsupported, vec![kind_entry("work", Some(1), None)]);
    assert_eq!(
        got.notes,
        vec![
            NoteReport {
                area: Some([0, 0, 100, 40]),
                text: Some("made up\n".to_owned()),
                drawn: true,
                overflow: "box".to_owned(),
                plain: false,
            },
            NoteReport {
                area: None,
                text: None,
                drawn: false,
                overflow: "none".to_owned(),
                plain: true,
            },
        ]
    );
}

#[test]
fn a_note_in_tahoma_s_replacement_is_unkeyed_embedded_font_missing_with_its_box() {
    // Plan Q2, awaiting 9Reg.
    let mut n = note(Some("made up"), None);
    n.embedded_missing = true;
    let mut a = fact(Outcome::Drawn, Some([10, 10, 20, 20]));
    a.note = Some(Box::new(n.clone()));
    let mut b = fact(Outcome::Drawn, Some([0, 30, 5, 40]));
    b.note = Some(Box::new(n));
    let facts = [a, b];
    let got = marks_report(&read(&facts, &[], 0), &facts)
        .unwrap()
        .unwrap();
    assert_eq!(
        got.unkeyed,
        vec![kind_entry(
            "embedded-font-missing",
            Some(2),
            Some([0, 10, 20, 40])
        )]
    );
}

#[test]
fn facts_that_do_not_match_the_marks_are_a_bug() {
    let facts = [fact(Outcome::Drawn, None)];
    assert_eq!(
        marks_report(&read(&[], &[], 0), &facts),
        Err(MARKS_MISMATCH)
    );
    // A mark the writer says was not read must be one the reader could not read.
    let facts = [fact(Outcome::Unread, None)];
    let mut tag = read(&facts, &[], 0);
    if let PageMarks::Read(m) = &mut tag {
        let bounds = crate::marks::Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        m.list = vec![Mark::Stroke(crate::marks::Stroke {
            tool: crate::marks::Tool::Pen,
            colour: 0,
            width: 15,
            height: 15,
            points: vec![[0.0, 0.0]],
            bounds,
        })];
    }
    assert_eq!(marks_report(&tag, &facts), Err(MARKS_MISMATCH));
}

fn font(name: &str, found: Found, used: Option<&str>) -> FontUse {
    FontUse {
        face: name.encode_utf16().collect(),
        bold: false,
        italic: false,
        found,
        used: used.map(str::to_owned),
    }
}

#[test]
fn a_note_s_font_equal_to_an_emf_font_is_one_entry() {
    let tahoma = font("Tahoma", Found::Substitute, Some("Made Up Sans"));
    let text = TextFacts {
        fonts: vec![font("Arial", Found::Embedded, None), tahoma.clone()],
        ..TextFacts::default()
    };
    let mut a = fact(Outcome::Drawn, None);
    a.note = Some(Box::new(note(Some("x"), Some(tahoma.clone()))));
    let mut b = fact(Outcome::Drawn, None);
    let mut bold = tahoma;
    bold.bold = true;
    b.note = Some(Box::new(note(Some("y"), Some(bold))));
    let (fonts, cut) = page_fonts(Some(&text), &[a, b]);
    assert!(!cut);
    let names: Vec<_> = fonts
        .iter()
        .map(|f| {
            (
                f.emf_name.as_deref(),
                f.bold,
                f.found.as_deref(),
                f.used.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        names,
        vec![
            (Some("Arial"), false, Some("embedded"), None),
            (
                Some("Tahoma"),
                false,
                Some("substitute"),
                Some("Made Up Sans")
            ),
            (
                Some("Tahoma"),
                true,
                Some("substitute"),
                Some("Made Up Sans")
            ),
        ]
    );
    // A picture page: the notes' alone.
    let mut c = fact(Outcome::Drawn, None);
    c.note = Some(Box::new(note(
        Some("z"),
        Some(font("Tahoma", Found::System, None)),
    )));
    let (fonts, _) = page_fonts(None, &[c]);
    assert_eq!(fonts.len(), 1);
    assert_eq!(fonts[0].found.as_deref(), Some("system"));
}

#[test]
fn a_note_s_font_past_256_sets_the_cut_and_a_lone_surrogate_is_u_fffd() {
    let mut text = TextFacts::default();
    for i in 0..256 {
        text.add_font(font(&format!("Made Up {i}"), Found::FontDir, None));
    }
    let mut a = fact(Outcome::Drawn, None);
    a.note = Some(Box::new(note(
        Some("x"),
        Some(font("Tahoma", Found::None, None)),
    )));
    let (fonts, cut) = page_fonts(Some(&text), &[a]);
    assert_eq!((fonts.len(), cut), (256, true));
    assert_eq!(fonts[0].found.as_deref(), Some("font-dir"));

    let lone = FontUse {
        face: vec![0x41, 0xD800, 0x42],
        ..font("", Found::None, None)
    };
    let text = TextFacts {
        fonts: vec![lone],
        fonts_cut: true,
        ..TextFacts::default()
    };
    let (fonts, cut) = page_fonts(Some(&text), &[]);
    assert!(cut, "the EMF's own cut stands");
    assert_eq!(fonts[0].emf_name.as_deref(), Some("A\u{FFFD}B"));
    assert_eq!(fonts[0].found.as_deref(), Some("none"));
}

#[test]
fn no_unicode_and_missing_glyphs_are_the_emf_s_and_every_note_s() {
    let text = TextFacts {
        no_unicode: 10,
        missing_glyphs: 20,
        ..TextFacts::default()
    };
    let mut a = fact(Outcome::Drawn, None);
    a.note = Some(Box::new(note(Some("x"), None)));
    let mut b = fact(Outcome::Drawn, None);
    b.note = Some(Box::new(note(Some("y"), None)));
    let marks = [a, fact(Outcome::Drawn, None), b];
    assert_eq!(no_unicode(Some(&text), &marks), 16);
    assert_eq!(missing_glyphs(Some(&text), &marks), 24);
    assert_eq!(no_unicode(None, &marks), 6);
    assert_eq!(missing_glyphs(None, &[]), 0);
}

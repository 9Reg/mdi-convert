//! The reader as a whole (`Reader::read`): the fault names, a round trip of every kind of node
//! through a made-up tag, the container's tags that are not bytes, the page's cap of 100,000 marks
//! and the file's 1,000,000, and the tag cut and changed at every byte. Every byte is made up by
//! `tests/enc/marks.rs`.

use super::{
    Fault, Kind, MAX_FILE_MARKS, MAX_FILE_POINTS, MAX_PAGE_MARKS, MAX_XML_NAMES, Mark, Marks,
    PageMarks, Reader, Rect, Scale, Tool, Unread, Unsupported,
};
use crate::container::Tag;
use crate::enc::marks::{
    HIGHLIGHTER, LEAVES, NodeXml, PEN, ink_stream, isf, jpeg_bytes, note_bytes, ole2, pen_isf,
    pen_tags, scale, segment, segment_with, sized_tag, stroke_tags, tag, tag_of_xml, three_nodes,
    varint_bytes,
};

const DPI: [f64; 2] = [300.0, 200.0];

fn read(reader: &mut Reader, tag_bytes: &[u8]) -> PageMarks {
    reader.read(Tag::Present(tag_bytes), DPI[0], DPI[1])
}

fn read_marks(reader: &mut Reader, tag_bytes: &[u8]) -> Marks {
    match read(reader, tag_bytes) {
        PageMarks::Read(m) => m,
        other => panic!("wanted a read page, got {other:?}"),
    }
}

fn px(a: f64, e: f64, v: i64, dpi: f64) -> f64 {
    (a * v as f64 + e) * (dpi / 2540.0)
}

// ---------------------------------------------------------------- names

#[test]
fn every_fault_has_its_name() {
    let names = [
        (Fault::Tag, "tag"),
        (Fault::Header, "header"),
        (Fault::Zlib, "zlib"),
        (Fault::Ole2, "ole2"),
        (Fault::InkStream, "ink-stream"),
        (Fault::Xml, "xml"),
        (Fault::Kind, "kind"),
        (Fault::Box, "box"),
        (Fault::Transform, "transform"),
        (Fault::Units, "units"),
        (Fault::Base64, "base64"),
        (Fault::Text, "text"),
        (Fault::Isf, "isf"),
        (Fault::Coordinates, "coordinates"),
        (Fault::Colour, "colour"),
        (Fault::Jpeg, "jpeg"),
        (Fault::Work, "work"),
    ];
    for (fault, name) in names {
        assert_eq!(fault.as_str(), name);
        assert_eq!(fault.to_string(), name);
    }
    // No two are the same name.
    let mut all: Vec<&str> = names.iter().map(|n| n.1).collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 17);
}

// ---------------------------------------------------------------- tags that are not bytes

#[test]
fn an_absent_tag_is_absent_and_an_unreadable_one_is_a_tag_fault() {
    let mut r = Reader::new();
    assert_eq!(r.read(Tag::Absent, 300.0, 300.0), PageMarks::Absent);
    let got = r.read(
        Tag::Unreadable(crate::container::Reason::Twice),
        300.0,
        300.0,
    );
    assert_eq!(
        got,
        PageMarks::Unread(Unread {
            fault: Fault::Tag,
            detail: "twice",
        })
    );
    // Neither charges anything.
    assert_eq!(r.totals, super::Totals::default());
}

// ---------------------------------------------------------------- round trip

const BOUNDS: Rect = Rect {
    x: 100,
    y: 200,
    width: 300,
    height: 400,
};

#[test]
fn three_nodes_round_trip() {
    let mut r = Reader::new();
    let m = read_marks(&mut r, &tag_of_xml(&segment(&three_nodes())));
    assert_eq!((m.list.len(), m.past_cap, m.count()), (3, 0, 3));
    assert!(matches!(&m.list[0], Mark::Stroke(s) if s.tool == Tool::Pen));
    assert!(matches!(&m.list[1], Mark::Note(_)));
    assert!(matches!(&m.list[2], Mark::Picture(_)));
}

#[test]
fn several_nodes_of_each_kind_round_trip_in_order() {
    let pen_a = stroke_tags(&PEN, [1.0, 1.0, 0.0, 0.0], &[10, 20, 35], &[5, 5, -7], 2);
    let pen_b = stroke_tags(
        &PEN,
        [2.0, 2.0, 3.0, 4.0],
        &[-100, 0, 100, 300],
        &[1, 2, 3, 4],
        3,
    );
    let hi = stroke_tags(
        &HIGHLIGHTER,
        [1.0, 3.0, 4.0, 5.0],
        &[1000, 2000],
        &[-300, 400],
        5,
    );
    let mut transformed_note = NodeXml::note(&note_bytes(0x00ab_cdef, 255, b"{\\rtf1 second}"));
    transformed_note.transform = Some(scale("0.5", "-12.5", "1.25", "9681"));
    transformed_note.hosted = crate::enc::marks::rect(-5, 0, 1417, 250);
    let mut transformed_picture = NodeXml::picture(&[0xff, 0xd8, 9, 9, 9, 0xff, 0xd9]);
    transformed_picture.transform = Some(scale("2", "0", "2", "0"));
    let nodes = vec![
        NodeXml::ink(&isf(&pen_a)),
        NodeXml::note(&note_bytes(65535, 0, b"{\\rtf1 first}")),
        NodeXml::picture(&jpeg_bytes()),
        NodeXml::ink(&isf(&hi)),
        transformed_note,
        NodeXml::ink(&isf(&pen_b)),
        transformed_picture,
        NodeXml::note(&note_bytes(1, 128, b"")),
        NodeXml::picture(&[1]),
    ];
    let mut r = Reader::new();
    let m = read_marks(&mut r, &tag_of_xml(&segment(&nodes)));
    assert_eq!((m.list.len(), m.past_cap, m.count()), (9, 0, 9));

    let kinds: Vec<Kind> = m
        .list
        .iter()
        .map(|x| x.kind_and_bounds().0.unwrap())
        .collect();
    use Kind::{Ink, Picture, Text};
    assert_eq!(
        kinds,
        [Ink, Text, Picture, Ink, Text, Ink, Picture, Text, Picture]
    );

    let want = |a: f64, e: f64, xs: &[i64], dpi: f64| -> Vec<f64> {
        xs.iter().map(|&v| px(a, e, v, dpi)).collect()
    };
    let points = |x: &Mark| match x {
        Mark::Stroke(s) => s.points.clone(),
        other => panic!("{other:?}"),
    };
    let xy = |a: f64, d: f64, e: f64, f: f64, xs: &[i64], ys: &[i64]| -> Vec<[f64; 2]> {
        want(a, e, xs, DPI[0])
            .into_iter()
            .zip(want(d, f, ys, DPI[1]))
            .map(|(x, y)| [x, y])
            .collect()
    };
    assert_eq!(
        points(&m.list[0]),
        xy(1.0, 1.0, 0.0, 0.0, &[10, 20, 35], &[5, 5, -7])
    );
    assert_eq!(
        points(&m.list[5]),
        xy(2.0, 2.0, 3.0, 4.0, &[-100, 0, 100, 300], &[1, 2, 3, 4])
    );
    assert_eq!(
        points(&m.list[3]),
        xy(1.0, 3.0, 4.0, 5.0, &[1000, 2000], &[-300, 400])
    );
    match (&m.list[0], &m.list[3]) {
        (Mark::Stroke(p), Mark::Stroke(h)) => {
            assert_eq!(
                (p.tool, p.colour, p.width, p.height),
                (Tool::Pen, 255, 15, 15)
            );
            assert_eq!(
                (h.tool, h.colour, h.width, h.height),
                (Tool::Highlighter, 65535, 3, 175)
            );
            assert_eq!((p.bounds, h.bounds), (BOUNDS, BOUNDS));
        }
        other => panic!("{other:?}"),
    }

    let Mark::Note(n) = &m.list[1] else { panic!() };
    assert_eq!(
        (n.fill, n.opacity, n.rtf.as_slice()),
        (65535, 0, &b"{\\rtf1 first}"[..])
    );
    assert_eq!((n.bounds, n.hosted, n.transform), (BOUNDS, BOUNDS, None));
    let Mark::Note(n) = &m.list[4] else { panic!() };
    assert_eq!(
        (n.fill, n.opacity, n.rtf.as_slice()),
        (0x00ab_cdef, 255, &b"{\\rtf1 second}"[..])
    );
    assert_eq!(
        n.transform,
        Some(Scale {
            sx: 0.5,
            dx: -12.5,
            sy: 1.25,
            dy: 9681.0
        })
    );
    assert_eq!(
        n.hosted,
        Rect {
            x: -5,
            y: 0,
            width: 1417,
            height: 250
        }
    );
    let Mark::Note(n) = &m.list[7] else { panic!() };
    assert_eq!((n.fill, n.opacity, n.rtf.len()), (1, 128, 0));

    let Mark::Picture(p) = &m.list[2] else {
        panic!()
    };
    assert_eq!(p.jpeg, jpeg_bytes());
    assert_eq!((p.bounds, p.hosted, p.transform), (BOUNDS, BOUNDS, None));
    let Mark::Picture(p) = &m.list[6] else {
        panic!()
    };
    assert_eq!(p.jpeg, [0xff, 0xd8, 9, 9, 9, 0xff, 0xd9]);
    assert_eq!(
        p.transform,
        Some(Scale {
            sx: 2.0,
            dx: 0.0,
            sy: 2.0,
            dy: 0.0
        })
    );
    let Mark::Picture(p) = &m.list[8] else {
        panic!()
    };
    assert_eq!(p.jpeg, [1]);
}

#[test]
fn a_bad_node_is_kept_and_the_others_are_read() {
    let nodes = vec![
        NodeXml::note(&note_bytes(1, 1, b"a")),
        NodeXml::ink(b"not an isf"),
        NodeXml::picture(&[1, 2]),
    ];
    let mut r = Reader::new();
    let m = read_marks(&mut r, &tag_of_xml(&segment(&nodes)));
    assert_eq!(m.list.len(), 3);
    assert!(matches!(m.list[0], Mark::Note(_)));
    match &m.list[1] {
        Mark::Unsupported(u) => assert_eq!((u.kind, u.fault), (Some(Kind::Ink), Fault::Isf)),
        other => panic!("{other:?}"),
    }
    assert!(matches!(m.list[2], Mark::Picture(_)));
}

/// A pen node whose stroke claims `n` points over `zeros` zero bytes.
fn claiming_pen(n: u64, zeros: usize) -> String {
    let mut tags = pen_tags();
    let mut s = varint_bytes(n);
    s.extend(vec![0u8; zeros]);
    *tags.last_mut().unwrap() = sized_tag(10, &s);
    NodeXml::ink(&isf(&tags)).xml()
}

#[test]
fn a_stroke_claiming_points_its_bytes_cannot_hold_hides_no_later_mark() {
    // Review F3, its two inputs: one claim of 1 000 001 points over 125 001 bytes, and three of
    // 400 000 over 50 000, between good pens. Each claim is `isf`; the pens after are read.
    let pen = NodeXml::ink(&pen_isf()).xml();
    let one = claiming_pen(1_000_001, 125_001);
    let three = claiming_pen(400_000, 50_000);
    for (content, claims) in [
        (format!("{pen}{one}{pen}"), 1),
        (format!("{pen}{three}{three}{three}{pen}"), 3),
    ] {
        let m = read_marks(&mut Reader::new(), &tag_of_content(&content));
        assert_eq!((m.list.len(), m.past_cap), (claims + 2, 0));
        assert!(matches!(m.list[0], Mark::Stroke(_)));
        assert!(matches!(m.list[claims + 1], Mark::Stroke(_)));
        for u in &m.list[1..=claims] {
            let Mark::Unsupported(u) = u else {
                panic!("{u:?}")
            };
            assert_eq!(
                (u.fault, u.detail),
                (Fault::Isf, "more points than the stroke's arrays can hold")
            );
        }
    }
}

#[test]
fn a_whole_tag_fault_is_unread_with_its_name() {
    let mut r = Reader::new();
    let cases: [(Vec<u8>, Fault); 5] = [
        (vec![1, 2, 3], Fault::Header),
        (tag(b"not a compound file"), Fault::Ole2),
        (tag(&ole2(&[0; 40])), Fault::InkStream),
        (tag_of_xml("<NotTheRoot/>"), Fault::Xml),
        (
            {
                let mut t = tag_of_xml(&segment(&three_nodes()));
                t.truncate(t.len() - 1);
                t
            },
            Fault::Zlib,
        ),
    ];
    for (t, fault) in cases {
        match read(&mut r, &t) {
            PageMarks::Unread(u) => assert_eq!(u.fault, fault, "{}", u.detail),
            other => panic!("{other:?}"),
        }
    }
}

// ---------------------------------------------------------------- the page's 100,000 marks

/// `n` `HostedNode`s with nothing in them: each is a node, each is read as unsupported.
fn empties(n: u64) -> String {
    "<HostedNode/>".repeat(usize::try_from(n).unwrap())
}

fn tag_of_content(content: &str) -> Vec<u8> {
    tag_of_xml(&segment_with(LEAVES, content))
}

fn is_xml_unsupported(m: &Mark) -> bool {
    matches!(
        m,
        Mark::Unsupported(Unsupported {
            fault: Fault::Xml,
            ..
        })
    )
}

#[test]
fn a_page_of_exactly_100_000_marks_is_read_whole() {
    let t = tag_of_content(&empties(MAX_PAGE_MARKS));
    let mut r = Reader::new();
    let m = read_marks(&mut r, &t);
    assert_eq!((m.list.len() as u64, m.past_cap), (MAX_PAGE_MARKS, 0));
    assert!(m.list.iter().all(is_xml_unsupported));
    assert_eq!(r.totals.marks, MAX_PAGE_MARKS);
    assert!(!r.totals.over);
}

#[test]
fn one_more_than_100_000_is_counted_and_not_read() {
    let t = tag_of_content(&empties(MAX_PAGE_MARKS + 1));
    let mut r = Reader::new();
    let m = read_marks(&mut r, &t);
    assert_eq!((m.list.len() as u64, m.past_cap), (MAX_PAGE_MARKS, 1));
    assert_eq!(m.count(), MAX_PAGE_MARKS + 1);
    assert!(m.list.iter().all(is_xml_unsupported));
    // The page's cap is the page's: the file is not over, and the one past is not charged.
    assert_eq!(r.totals.marks, MAX_PAGE_MARKS);
    assert!(!r.totals.over);
}

#[test]
fn nodes_past_the_page_cap_are_not_read_even_if_good() {
    // Five real strokes after the cap: counted, not read, and their points not charged.
    let pen = NodeXml::ink(&pen_isf()).xml();
    let t = tag_of_content(&format!("{}{}", empties(MAX_PAGE_MARKS), pen.repeat(5)));
    let mut r = Reader::new();
    let m = read_marks(&mut r, &t);
    assert_eq!((m.list.len() as u64, m.past_cap), (MAX_PAGE_MARKS, 5));
    assert_eq!(m.count(), MAX_PAGE_MARKS + 5);
    assert!(m.list.iter().all(is_xml_unsupported));
    assert_eq!((r.totals.marks, r.totals.points), (MAX_PAGE_MARKS, 0));

    // The next page starts again from the file's totals, and reads.
    let m = read_marks(&mut r, &tag_of_xml(&segment(&three_nodes())));
    assert_eq!((m.list.len(), m.past_cap), (3, 0));
    assert!(matches!(m.list[0], Mark::Stroke(_)));
    assert_eq!(r.totals.marks, MAX_PAGE_MARKS + 3);
}

// ---------------------------------------------------------------- the file's 1,000,000 marks

const WORK_PAGE: &str = "a file total of the marks is passed on this page";
const WORK_LATER: &str = "a file total of the marks was passed on an earlier page";

#[test]
fn the_file_may_hold_exactly_1_000_000_marks_then_the_next_is_work() {
    let full = tag_of_content(&empties(MAX_PAGE_MARKS));
    let mut r = Reader::new();
    for page in 0..MAX_FILE_MARKS / MAX_PAGE_MARKS {
        let m = read_marks(&mut r, &full);
        assert_eq!(
            (m.list.len() as u64, m.past_cap),
            (MAX_PAGE_MARKS, 0),
            "page {page}"
        );
        assert!(m.list.iter().all(is_xml_unsupported), "page {page}");
    }
    assert_eq!(r.totals.marks, MAX_FILE_MARKS);
    assert!(!r.totals.over);

    // The mark that passes it: counted, not read; the page has no mark left to turn.
    let one = tag_of_content(&empties(1));
    let m = read_marks(&mut r, &one);
    assert_eq!((m.list.len(), m.past_cap), (0, 1));
    assert!(r.totals.over);
    assert_eq!(r.totals.marks, MAX_FILE_MARKS);

    // Every later page is not read at all; its tag is not even opened.
    for t in [one.clone(), full.clone(), vec![1u8, 2, 3]] {
        assert_eq!(
            read(&mut r, &t),
            PageMarks::Unread(Unread {
                fault: Fault::Work,
                detail: WORK_LATER,
            })
        );
    }
    // An absent or an unreadable tag is still what it is.
    assert_eq!(r.read(Tag::Absent, 300.0, 300.0), PageMarks::Absent);
    assert!(matches!(
        r.read(
            Tag::Unreadable(crate::container::Reason::Type),
            300.0,
            300.0
        ),
        PageMarks::Unread(Unread {
            fault: Fault::Tag,
            ..
        })
    ));
}

#[test]
fn the_page_that_passes_the_file_total_turns_every_mark_to_work() {
    let full = tag_of_content(&empties(MAX_PAGE_MARKS));
    let note = NodeXml::note(&note_bytes(1, 1, b"a"));
    let first_half = tag_of_content(&format!("{}{}", note.xml(), empties(50_000)));
    let mut r = Reader::new();
    for _ in 0..9 {
        read_marks(&mut r, &full);
    }
    // 900,000 and one real note and 50,000 empties: 950,001, still under.
    let m = read_marks(&mut r, &first_half);
    assert_eq!((m.list.len(), m.past_cap), (50_001, 0));
    assert!(matches!(m.list[0], Mark::Note(_)));
    assert!(!r.totals.over);
    assert_eq!(r.totals.marks, 950_001);

    // The next page of 100,000 passes 1,000,000 after 49,999 marks.
    let second = tag_of_content(&format!("{}{}", note.xml(), empties(MAX_PAGE_MARKS - 1)));
    let m = read_marks(&mut r, &second);
    let readable = MAX_FILE_MARKS - 950_001;
    assert_eq!(
        (m.list.len() as u64, m.past_cap),
        (readable, MAX_PAGE_MARKS - readable)
    );
    assert_eq!(m.count(), MAX_PAGE_MARKS);
    assert!(r.totals.over);
    assert_eq!(r.totals.marks, 950_001 + readable);
    // Every mark of it is work, the first with the note's kind and box, the rest with none.
    for (i, x) in m.list.iter().enumerate() {
        let Mark::Unsupported(u) = x else {
            panic!("mark {i} is {x:?}");
        };
        assert_eq!((u.fault, u.detail), (Fault::Work, WORK_PAGE), "mark {i}");
        if i == 0 {
            assert_eq!((u.kind, u.bounds), (Some(Kind::Text), Some(BOUNDS)));
        } else {
            assert_eq!((u.kind, u.bounds), (None, None), "mark {i}");
        }
    }

    // The page after it.
    assert_eq!(
        read(&mut r, &tag_of_xml(&segment(&three_nodes()))),
        PageMarks::Unread(Unread {
            fault: Fault::Work,
            detail: WORK_LATER,
        })
    );
}

#[test]
fn a_whole_tag_fault_on_the_page_that_passes_a_file_total_wins_and_the_total_stays_passed() {
    // Re-check N3, spec 0001 §8 "Over the file": the page that passes the marks or points keeps its
    // count unless a fault of the whole tag follows on it; then `count` is null, with that fault,
    // and the total stays passed, so the next page is `work`.
    let pen = NodeXml::ink(&pen_isf());
    let note = NodeXml::note(&note_bytes(1, 1, b"a"));
    let later = || {
        PageMarks::Unread(Unread {
            fault: Fault::Work,
            detail: WORK_LATER,
        })
    };
    // The marks: one left, three on the page, then an element after Content (`xml`).
    let mut r = Reader::new();
    r.totals.marks = MAX_FILE_MARKS - 1;
    let after = format!(
        "{}{}{}</Content><Bad/><Content>",
        pen.xml(),
        note.xml(),
        pen.xml()
    );
    assert_eq!(
        read(&mut r, &tag_of_content(&after)),
        PageMarks::Unread(Unread {
            fault: Fault::Xml,
            detail: "an element after Content",
        })
    );
    assert!(r.totals.over);
    assert_eq!(read(&mut r, &tag_of_xml(&segment(&three_nodes()))), later());
    // The points: one left, a stroke of three, then a node nested past 4096 (the whole tag's
    // `work`).
    let mut r = Reader::new();
    r.totals.points = MAX_FILE_POINTS - 1;
    // `<b>` is at depth 3 (root, Content): 4094 more are 4097.
    let depth = MAX_XML_NAMES - 2;
    let deep = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let page = tag_of_content(&format!("{}<b>{deep}</b>{}", pen.xml(), pen.xml()));
    assert_eq!(
        read(&mut r, &page),
        PageMarks::Unread(Unread {
            fault: Fault::Work,
            detail: "elements nested over 4096 deep",
        })
    );
    assert!(r.totals.over);
    assert_eq!(read(&mut r, &tag_of_xml(&segment(&three_nodes()))), later());
}

// ---------------------------------------------------------------- hostile bytes

/// What a read of hostile bytes may be: a page read, or a tag unread by one of the faults of a
/// whole tag. Never a panic (the test would not return), never a fault of a mark as the tag's.
fn judged(p: &PageMarks) -> bool {
    match p {
        PageMarks::Absent => false,
        PageMarks::Read(_) => true,
        PageMarks::Unread(u) => {
            !u.fault.as_str().is_empty()
                && !u.detail.is_empty()
                && matches!(
                    u.fault,
                    Fault::Header
                        | Fault::Zlib
                        | Fault::Ole2
                        | Fault::InkStream
                        | Fault::Xml
                        | Fault::Work
                )
        }
    }
}

fn is_unread(p: &PageMarks) -> bool {
    matches!(p, PageMarks::Unread(_))
}

/// Reads with a fresh reader (so that no total builds up over the thousands of reads).
fn fresh(tag_bytes: &[u8]) -> PageMarks {
    read(&mut Reader::new(), tag_bytes)
}

const CHANGES: [u8; 5] = [0x00, 0xff, 0x01, 0x80, 0x7f];

fn changes_of(b: u8) -> impl Iterator<Item = u8> {
    CHANGES
        .into_iter()
        .map(move |c| if c == 0x01 { b ^ 1 } else { c })
        .filter(move |&c| c != b)
}

#[test]
fn the_whole_tag_cut_and_changed_at_every_byte() {
    let t = tag_of_xml(&segment(&three_nodes()));
    assert!(judged(&fresh(&t)));
    // Cut at every byte: always unread (the zlib stream is cut, or the header is).
    for cut in 0..t.len() {
        let p = fresh(&t[..cut]);
        assert!(is_unread(&p) && judged(&p), "cut {cut}: {p:?}");
    }
    // Changed at every byte: read, or a named fault.
    for at in 0..t.len() {
        for c in changes_of(t[at]) {
            let mut v = t.clone();
            v[at] = c;
            let p = fresh(&v);
            assert!(judged(&p), "byte {at} to {c}: {p:?}");
        }
    }
}

#[test]
fn the_compound_file_cut_and_changed_at_every_byte() {
    let cfb = ole2(&ink_stream(segment(&three_nodes()).as_bytes()));
    for cut in 0..cfb.len() {
        let p = fresh(&tag(&cfb[..cut]));
        assert!(judged(&p), "cut {cut}: {p:?}");
    }
    // Every byte of the file, the InkStream's among them (it is in the mini stream).
    for at in 0..cfb.len() {
        for c in changes_of(cfb[at]) {
            let mut v = cfb.clone();
            v[at] = c;
            let p = fresh(&tag(&v));
            assert!(judged(&p), "byte {at} to {c}: {p:?}");
        }
    }
}

#[test]
fn the_ink_stream_cut_and_changed_at_every_byte() {
    let s = ink_stream(segment(&three_nodes()).as_bytes());
    let wrapped = |bytes: &[u8]| tag(&ole2(bytes));
    assert!(matches!(fresh(&wrapped(&s)), PageMarks::Read(_)));
    // Cut: the length and the tail no longer end the stream.
    for cut in 0..s.len() {
        let p = fresh(&wrapped(&s[..cut]));
        assert!(is_unread(&p) && judged(&p), "cut {cut}: {p:?}");
    }
    // Changed: the prefix, the marker, the length, the tail or the XML, which is read or a named
    // fault, and in the base64 of the nodes the nodes' own faults, which a page keeps.
    for at in 0..s.len() {
        for c in changes_of(s[at]) {
            let mut v = s.clone();
            v[at] = c;
            let p = fresh(&wrapped(&v));
            assert!(judged(&p), "byte {at} to {c}: {p:?}");
            if at < 8 || (16..24).contains(&at) || at >= s.len() - 5 {
                assert!(is_unread(&p), "byte {at} to {c}: {p:?}");
            }
        }
    }
}

#[test]
fn the_isf_of_a_stroke_changed_at_every_byte_through_the_reader() {
    let good = pen_isf();
    // Cut to nothing is empty base64 (`base64`), not the stroke's.
    for cut in 1..good.len() {
        let t = tag_of_xml(&segment(&[NodeXml::ink(&good[..cut])]));
        match fresh(&t) {
            PageMarks::Read(m) => assert!(
                matches!(&m.list[..], [Mark::Unsupported(u)] if u.fault == Fault::Isf),
                "cut {cut}: {m:?}"
            ),
            other => panic!("cut {cut}: {other:?}"),
        }
    }
    for at in 0..good.len() {
        for c in changes_of(good[at]) {
            let mut v = good.clone();
            v[at] = c;
            let t = tag_of_xml(&segment(&[NodeXml::ink(&v)]));
            match fresh(&t) {
                PageMarks::Read(m) => {
                    assert_eq!(m.list.len(), 1, "byte {at} to {c}");
                    if let Mark::Unsupported(u) = &m.list[0] {
                        assert!(
                            matches!(u.fault, Fault::Isf | Fault::Coordinates | Fault::Work),
                            "byte {at} to {c}: {u:?}"
                        );
                    }
                }
                other => panic!("byte {at} to {c}: {other:?}"),
            }
        }
    }
}

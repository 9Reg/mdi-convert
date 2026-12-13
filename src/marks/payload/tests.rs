//! A node's content: strict base64 and its 7 MiB cap (spec 0001 §8), the note's 12-byte header
//! (MDI-FORMAT §13.6), the picture kept raw (§13.7), and each kind's faults carried with its kind
//! and box. Every byte is made up.

use super::{Base64Fault, base64, mark};
use crate::enc::marks::{base64 as enc_base64, jpeg_bytes, note_bytes, pen_isf};
use crate::marks::xml::Node;
use crate::marks::{
    Budget, Fault, Kind, MAX_NODE_BYTES, Mark, Note, Rect, Scale, Tool, Totals, Unsupported,
};

const BOUNDS: Rect = Rect {
    x: 10,
    y: 20,
    width: 30,
    height: 40,
};
const HOSTED: Rect = Rect {
    x: 1,
    y: 2,
    width: 3,
    height: 4,
};

fn node(kind: Kind, text: &[u8]) -> Node<'_> {
    Node {
        kind,
        bounds: BOUNDS,
        hosted: HOSTED,
        transform: None,
        base64: text,
    }
}

fn mark_of(n: Result<Node<'_>, Unsupported>) -> Mark {
    let mut totals = Totals::default();
    let mut budget = Budget {
        totals: &mut totals,
        marks: 0,
        points: 0,
        page_over: false,
    };
    mark(n, [300.0, 300.0], &mut budget)
}

fn unsupported(m: Mark, kind: Kind, fault: Fault, detail: &'static str) {
    assert_eq!(
        m,
        Mark::Unsupported(Unsupported {
            kind: Some(kind),
            fault,
            detail,
            bounds: Some(BOUNDS),
        })
    );
}

// ---------------------------------------------------------------- base64

#[test]
fn base64_round_trips() {
    for n in 0..40usize {
        let b: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
        let t = enc_base64(&b);
        assert_eq!(base64(t.as_bytes(), MAX_NODE_BYTES), Ok(b), "{n} bytes");
    }
    assert_eq!(base64(b"////", 3), Ok(vec![0xff; 3]));
    assert_eq!(base64(b"+++/", 3), Ok(vec![0xfb, 0xef, 0xbf]));
}

#[test]
fn base64_is_strict() {
    // Claude's call 9: RFC 4648 strict, padding, no blanks, unused bits 0.
    for t in [
        &b"A"[..],
        b"AA",
        b"AAA",
        b"AAAAA",
        b"AA=",
        b"A===",
        b"====",
        b"AA=A",
        b"=AAA",
        b"AAAA AAAA",
        b"AAAA\nAAAA",
        b"AAA\tAAAA",
        b"AA-_",
        b"AA.A",
        b"AB==",
        b"AAB=",
        b"AAAAAB==",
        b"\x00AAA",
        b"AA\xffA",
    ] {
        assert_eq!(base64(t, MAX_NODE_BYTES), Err(Base64Fault::Form), "{t:?}");
    }
    // The unused bits 0: the last letter of each padding.
    assert_eq!(base64(b"AQ==", 1), Ok(vec![1]));
    assert_eq!(base64(b"AAE=", 2), Ok(vec![0, 1]));
    assert_eq!(base64(b"", 0), Ok(vec![]));
}

#[test]
fn base64_cap_at_its_limit_and_one_past() {
    for (t, cap, want) in [
        (&b"AAAA"[..], 3, Ok(vec![0; 3])),
        (b"AAAA", 2, Err(Base64Fault::Size)),
        (b"AA==", 1, Ok(vec![0])),
        (b"AAA=", 1, Err(Base64Fault::Size)),
        (b"", 0, Ok(vec![])),
    ] {
        assert_eq!(base64(t, cap), want, "{t:?} {cap}");
    }
}

#[test]
fn node_base64_of_7_mib_and_one_byte_more() {
    // 7 MiB = 2 446 678 groups of 3, less 2: the text is 2 446 678 groups of 4 ending `==`.
    let groups = (MAX_NODE_BYTES as usize).div_ceil(3);
    assert_eq!(groups * 3 - 2, MAX_NODE_BYTES as usize);
    let mut text = vec![b'A'; groups * 4];
    let len = text.len();
    text[len - 2..].copy_from_slice(b"==");
    let b = base64(&text, MAX_NODE_BYTES).unwrap();
    assert_eq!(b.len() as u64, MAX_NODE_BYTES);
    text[len - 2] = b'A';
    assert_eq!(base64(&text, MAX_NODE_BYTES), Err(Base64Fault::Size));
    // The size is judged from the length before a byte is read: letters that are not base64 at
    // all are `Size`, not `Form`.
    let junk = vec![b'!'; (groups + 1) * 4];
    assert_eq!(base64(&junk, MAX_NODE_BYTES), Err(Base64Fault::Size));
    // In a node: `work`.
    unsupported(
        mark_of(Ok(node(Kind::Picture, &text))),
        Kind::Picture,
        Fault::Work,
        "base64 decodes to over 7 MiB",
    );
}

// ---------------------------------------------------------------- marks by kind

#[test]
fn note_round_trip() {
    let t = enc_base64(&note_bytes(16_777_215, 255, b"{\\rtf1 x}"));
    let mut n = node(Kind::Text, t.as_bytes());
    let tr = Scale {
        sx: 0.5,
        dx: 3.0,
        sy: 2.0,
        dy: -1.0,
    };
    n.transform = Some(tr);
    assert_eq!(
        mark_of(Ok(n)),
        Mark::Note(Note {
            bounds: BOUNDS,
            hosted: HOSTED,
            transform: Some(tr),
            fill: 16_777_215,
            opacity: 255,
            rtf: b"{\\rtf1 x}".to_vec(),
        })
    );
}

#[test]
fn note_rtf_end() {
    // Claude's call 10: one trailing zero dropped; none is no fault; a second is kept.
    let note = |bytes: Vec<u8>| {
        let t = enc_base64(&bytes);
        match mark_of(Ok(node(Kind::Text, t.as_bytes()))) {
            Mark::Note(n) => n.rtf,
            m => panic!("{m:?}"),
        }
    };
    let mut no_zero = note_bytes(65535, 0, b"ab");
    no_zero.pop();
    assert_eq!(note(no_zero), b"ab");
    assert_eq!(note(note_bytes(65535, 0, b"ab\0")), b"ab\0");
    assert_eq!(note(note_bytes(65535, 0, b"")), b"");
    let header_only = note_bytes(65535, 0, b"")[..12].to_vec();
    assert_eq!(note(header_only), b"");
}

#[test]
fn note_header_faults() {
    let fails = |bytes: &[u8], detail| {
        let t = enc_base64(bytes);
        unsupported(
            mark_of(Ok(node(Kind::Text, t.as_bytes()))),
            Kind::Text,
            Fault::Text,
            detail,
        );
    };
    let good = note_bytes(65535, 128, b"x");
    // Cut to nothing is empty base64 (`base64`, its own test).
    for cut in 1..12 {
        fails(&good[..cut], "a text node under 12 bytes");
    }
    for magic in [0u32, 11, 13, 0x0c00_0000] {
        let mut b = good.clone();
        b[..4].copy_from_slice(&magic.to_le_bytes());
        fails(&b, "a text node whose first u32 is not 12");
    }
    // Opacity at its limit and one past.
    let mut b = good.clone();
    b[8..12].copy_from_slice(&255u32.to_le_bytes());
    assert!(matches!(
        mark_of(Ok(node(Kind::Text, enc_base64(&b).as_bytes()))),
        Mark::Note(Note { opacity: 255, .. })
    ));
    for o in [256u32, u32::MAX] {
        b[8..12].copy_from_slice(&o.to_le_bytes());
        fails(&b, "a text node's opacity over 255");
    }
}

#[test]
fn a_fill_whose_high_byte_is_not_0_is_a_colour_fault() {
    // Review F7: the note's fill was kept whatever its high byte.
    let fill = |f: u32| {
        let t = enc_base64(&note_bytes(f, 128, b"x"));
        mark_of(Ok(node(Kind::Text, t.as_bytes())))
    };
    assert!(matches!(
        fill(0x00ff_ffff),
        Mark::Note(Note {
            fill: 0x00ff_ffff,
            ..
        })
    ));
    for f in [0x0100_0000u32, 0xff00_00ff] {
        unsupported(
            fill(f),
            Kind::Text,
            Fault::Colour,
            "a fill whose high byte is not 0",
        );
    }
}

#[test]
fn picture_kept_raw() {
    let jpeg = jpeg_bytes();
    let t = enc_base64(&jpeg);
    match mark_of(Ok(node(Kind::Picture, t.as_bytes()))) {
        Mark::Picture(p) => {
            assert_eq!((p.bounds, p.hosted, p.transform), (BOUNDS, HOSTED, None));
            assert_eq!(p.jpeg, jpeg);
        }
        m => panic!("{m:?}"),
    }
    // Not a JPEG: still kept (nothing here decodes it).
    match mark_of(Ok(node(Kind::Picture, b"AAAA"))) {
        Mark::Picture(p) => assert_eq!(p.jpeg, vec![0; 3]),
        m => panic!("{m:?}"),
    }
}

#[test]
fn ink_to_a_stroke_and_its_faults() {
    let t = enc_base64(&pen_isf());
    match mark_of(Ok(node(Kind::Ink, t.as_bytes()))) {
        Mark::Stroke(s) => {
            assert_eq!((s.tool, s.bounds, s.points.len()), (Tool::Pen, BOUNDS, 3));
        }
        m => panic!("{m:?}"),
    }
    unsupported(
        mark_of(Ok(node(Kind::Ink, b"AAAA"))),
        Kind::Ink,
        Fault::Isf,
        "a stream length other than the bytes that follow",
    );
    // A stream cut short is the stroke's `isf`.
    let short = enc_base64(&pen_isf()[..1]);
    unsupported(
        mark_of(Ok(node(Kind::Ink, short.as_bytes()))),
        Kind::Ink,
        Fault::Isf,
        "a varint past its container",
    );
}

#[test]
fn base64_faults_of_each_kind() {
    for kind in [Kind::Ink, Kind::Text, Kind::Picture] {
        unsupported(
            mark_of(Ok(node(kind, b"AB=="))),
            kind,
            Fault::Base64,
            "not strict base64",
        );
    }
}

#[test]
fn empty_base64_is_that_nodes_base64_fault_for_every_kind() {
    // Re-check N4: MDI-FORMAT §13.8 names empty base64 the node's fault for any node; it was
    // `isf` for ink and `text` for a note, `base64` for a picture only.
    for kind in [Kind::Ink, Kind::Text, Kind::Picture] {
        unsupported(
            mark_of(Ok(node(kind, b""))),
            kind,
            Fault::Base64,
            "empty base64",
        );
    }
}

#[test]
fn a_rect_edges_do_not_overflow() {
    let r = Rect {
        x: i32::MAX,
        y: i32::MIN + 1,
        width: i32::MAX,
        height: i32::MAX,
    };
    assert_eq!(r.right(), 2 * i64::from(i32::MAX));
    assert_eq!(r.bottom(), 0);
    assert_eq!((BOUNDS.right(), BOUNDS.bottom()), (40, 60));
}

#[test]
fn a_node_fault_passes_through() {
    let u = Unsupported {
        kind: None,
        fault: Fault::Xml,
        detail: "made up",
        bounds: None,
    };
    assert_eq!(mark_of(Err(u)), Mark::Unsupported(u));
}

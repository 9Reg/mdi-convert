//! Unit tests of the text layer's reader. Every text here is made up.

use super::text::{counts, modi_text, words};
use super::*;

/// 37679's value of `text`: u16 1, u32 length, the text and its NUL, then `pad` NULs.
fn value(text: &str, pad: usize) -> Vec<u8> {
    let mut v = 1u16.to_le_bytes().to_vec();
    v.extend((text.len() as u32 + 1).to_le_bytes());
    v.extend(text.as_bytes());
    v.push(0);
    v.extend(std::iter::repeat_n(0, pad));
    v
}

fn text_fault(v: &[u8]) -> Fault {
    modi_text(v).unwrap_err().fault
}

#[test]
fn text_reads_its_length_without_the_nul() {
    assert_eq!(modi_text(&value("ab cd \n\r", 2)), Ok("ab cd \n\r"));
    assert_eq!(modi_text(&value("", 0)), Ok(""));
    // Length 0: no NUL at all, no words.
    assert_eq!(modi_text(&[1, 0, 0, 0, 0, 0]), Ok(""));
    // A last byte that is not NUL is taken as it is.
    assert_eq!(modi_text(&[1, 0, 2, 0, 0, 0, b'a', b'b']), Ok("ab"));
}

#[test]
fn text_head_faults() {
    assert_eq!(text_fault(&[]), Fault::TextHead);
    assert_eq!(text_fault(&[1, 0, 0, 0, 0]), Fault::TextHead);
    // The first u16 is 1, no other.
    for first in [0u16, 2, 0xffff] {
        let mut v = value("ab", 0);
        v[..2].copy_from_slice(&first.to_le_bytes());
        assert_eq!(text_fault(&v), Fault::TextHead, "{first}");
    }
    let mut v = value("ab", 0);
    v.pop();
    assert_eq!(text_fault(&v), Fault::TextLength);
    assert_eq!(
        text_fault(&[1, 0, 0xff, 0xff, 0xff, 0xff, 0]),
        Fault::TextLength
    );
    assert_eq!(text_fault(&value("a\0b", 0)), Fault::TextNul);
    // Two NULs at the end: the first is inside.
    assert_eq!(text_fault(&value("ab\0", 0)), Fault::TextNul);
    let mut v = value("ab", 0);
    v[6] = 0xc3;
    assert_eq!(text_fault(&v), Fault::TextUtf8);
}

#[test]
fn modi_text_of_each_tag() {
    use crate::container::{Reason, Tag};
    let v = value("ab", 0);
    assert_eq!(ModiText::of(Tag::Present(&v)), ModiText::Text("ab"));
    assert_eq!(ModiText::of(Tag::Absent), ModiText::Absent);
    let fault = |t| match ModiText::of(t) {
        ModiText::Unreadable(d) => d.fault,
        other => panic!("{other:?}"),
    };
    assert_eq!(fault(Tag::Unreadable(Reason::OverCap)), Fault::Work);
    assert_eq!(fault(Tag::Unreadable(Reason::OverSum)), Fault::Work);
    assert_eq!(fault(Tag::Unreadable(Reason::Twice)), Fault::Tag);
    assert_eq!(fault(Tag::Present(&[2, 0])), Fault::TextHead);
    // Debug never shows the text.
    assert_eq!(format!("{:?}", ModiText::Text("ab")), "Text(2 bytes)");
}

#[test]
fn counts_follow_the_separators() {
    let n = counts("ab cd \nef\u{c}  \n\rgh\u{10}i \n\r");
    assert_eq!(n.words, 4);
    // FF and the other controls are characters of their words.
    assert_eq!(n.chars, 2 + 2 + 3 + 4);
    assert_eq!(n.lines, 3);
    assert_eq!(n.zones, 2);
    assert_eq!(n.kept_bytes, 2 + 2 + 2 + 3);
    assert_eq!(counts(""), Default::default());
    assert_eq!(counts(" \n\r").words, 0);
    // Characters are code points, kept bytes UTF-8 bytes.
    let n = counts("\u{e9}\u{20ac}");
    assert_eq!((n.words, n.chars, n.kept_bytes), (1, 2, 5));
    // Only space, LF and CR separate: TAB, VT, NBSP and the line separator are inside words.
    let n = counts("a\tb c\u{b}d e\u{a0}f g\u{2028}h");
    assert_eq!((n.words, n.chars, n.lines, n.zones), (4, 12, 0, 0));
    assert_eq!(n.kept_bytes, 2 + 2 + 4 + 5);
}

/// A layer of `text`'s words, no box joined, for the iterator.
fn bare(text: &str) -> Layer {
    let n = counts(text);
    let (text, words) = words(text, &n).unwrap();
    Layer {
        text,
        words,
        matrix: Matrix::IDENTITY,
        lines: n.lines as u32,
        zones: n.zones as u32,
        counts: Counts::default(),
    }
}

#[test]
fn words_keep_their_characters_line_and_zone() {
    let layer = bare("ab cd \nef\u{c} \n\r\u{11}\u{12} g\u{10}h \n\r");
    let got: Vec<(String, u32, u32)> = layer
        .words()
        .map(|(s, w)| (s.to_string(), w.line, w.zone))
        .collect();
    assert_eq!(
        got,
        [
            ("ab".to_string(), 0, 0),
            ("cd".to_string(), 0, 0),
            ("ef".to_string(), 1, 0),
            (String::new(), 2, 1),
            ("gh".to_string(), 2, 1),
        ]
    );
    assert_eq!(layer.word_count(), 5);
    assert!(!layer.is_empty());
    assert!(bare("  \n\r").is_empty());
    // A word at the very end, with no separator after it.
    let got: Vec<String> = bare("x \u{e9}t\u{e9}")
        .words()
        .map(|(s, _)| s.to_string())
        .collect();
    assert_eq!(got, ["x", "\u{e9}t\u{e9}"]);
}

#[test]
fn words_reserve_exactly() {
    let text = "ab cd\u{c} \n\r";
    let n = counts(text);
    let (kept, list) = words(text, &n).unwrap();
    assert_eq!(kept.len() as u64, n.kept_bytes);
    assert_eq!(kept.capacity() as u64, n.kept_bytes);
    assert_eq!(list.capacity() as u64, n.words);
}

// ---------------------------------------------------------------- 37681 and the join

use crate::container::{Reason, Tag};
use crate::enc::textlayer::{Body, VERSION_PRINTER, text_value};
use crate::limits::MAX_FILE_TEXT_INFLATED_BYTES;

/// Two zones, three lines (the second with no word), five words; one FF, one control-only word.
const TEXT: &str = "ab cd \nef\u{c} \n \n\r\u{11} gh \n\r";
const SIDE: u32 = 1000;

fn read_with(reader: &mut Reader, text: &str, tag: &[u8], side: u32) -> TextLayer {
    let tv = text_value(text);
    reader
        .read(
            PageKind::Ptc,
            side,
            side,
            Tag::Present(&tv),
            Tag::Present(tag),
        )
        .layer
}

/// The layer of `body` on a page of `width` × `height`.
fn layer_on(text: &str, body: &Body, width: u32, height: u32) -> TextLayer {
    let tv = text_value(text);
    let tag = body.tag();
    Reader::new()
        .read(
            PageKind::Ptc,
            width,
            height,
            Tag::Present(&tv),
            Tag::Present(&tag),
        )
        .layer
}

fn layer_of(text: &str, body: &Body) -> TextLayer {
    read_with(&mut Reader::new(), text, &body.tag(), SIDE)
}

fn ok(text: &str, body: &Body) -> Layer {
    match layer_of(text, body) {
        TextLayer::Read(l) => l,
        other => panic!("{other:?}"),
    }
}

fn fault(text: &str, body: &Body) -> Fault {
    match layer_of(text, body) {
        TextLayer::Dropped(d) => d.fault,
        other => panic!("{other:?}"),
    }
}

/// A body changed by `f`, the zone boxes set again to the union of the line boxes.
fn changed(f: impl FnOnce(&mut Body)) -> Body {
    let mut b = Body::new(TEXT);
    f(&mut b);
    b
}

fn fix_zones(b: &mut Body) {
    let l = &b.line_boxes;
    let u = [
        l.iter().map(|x| x[0]).min().unwrap(),
        l.iter().map(|x| x[1]).min().unwrap(),
        l.iter().map(|x| x[2]).max().unwrap(),
        l.iter().map(|x| x[3]).max().unwrap(),
    ];
    b.zone_boxes.fill(u);
}

fn rect(b: [i64; 4]) -> Rect {
    Rect {
        x0: b[0] as u32,
        y0: b[1] as u32,
        x1: b[2] as u32 + 1,
        y1: b[3] as u32 + 1,
    }
}

#[test]
fn a_good_layer_places_every_word_in_its_box() {
    for version in [crate::enc::textlayer::VERSION_OCR, VERSION_PRINTER] {
        let body = changed(|b| b.version = version);
        let l = ok(TEXT, &body);
        assert_eq!((l.word_count(), l.lines, l.zones), (5, 4, 2));
        assert_eq!(l.matrix, Matrix::IDENTITY);
        let got: Vec<(String, Rect, u32, u32, Place)> = l
            .words()
            .map(|(s, w)| (s.to_string(), w.rect, w.line, w.zone, w.place))
            .collect();
        let want: Vec<(String, Rect, u32, u32, Place)> = [
            ("ab", 0, 0, 0),
            ("cd", 1, 0, 0),
            ("ef", 2, 1, 0),
            ("", 3, 3, 1),
            ("gh", 4, 3, 1),
        ]
        .iter()
        .map(|&(s, i, line, zone)| {
            (
                s.to_string(),
                rect(body.word_boxes[i]),
                line,
                zone,
                Place::Own,
            )
        })
        .collect();
        assert_eq!(got, want);
        // The control-only word is skipped; nothing else.
        assert_eq!(
            l.counts,
            Counts {
                empty: 0,
                moved: 0,
                outside: 0,
                partly: 0,
                skipped: 1
            }
        );
    }
}

#[test]
fn no_layer_without_both_tags_or_on_a_vector_page() {
    let tv = text_value(TEXT);
    let tag = Body::new(TEXT).tag();
    let mut r = Reader::new();
    let none = |p: PageText<'_>| p.layer == TextLayer::None;
    assert!(none(r.read(
        PageKind::Vector,
        SIDE,
        SIDE,
        Tag::Present(&tv),
        Tag::Present(&tag)
    )));
    assert!(none(r.read(
        PageKind::G4,
        SIDE,
        SIDE,
        Tag::Absent,
        Tag::Present(&tag)
    )));
    let p = r.read(PageKind::Blc, SIDE, SIDE, Tag::Present(&tv), Tag::Absent);
    assert!(p.layer == TextLayer::None);
    assert_eq!(p.modi_text, ModiText::Text(TEXT));
    // Neither the vector page nor the others inflated anything.
    assert_eq!(r.inflated(), 0);
    // A text of no word: a layer with none.
    let l = ok(" \n\r", &Body::new(" \n\r"));
    assert!(l.is_empty());
}

// One test a fault of spec 0001 §3b's list, each asserting its name.

#[test]
fn fault_tag_and_work_of_the_container() {
    let tv = text_value(TEXT);
    let mut r = Reader::new();
    let p = r.read(
        PageKind::Ptc,
        SIDE,
        SIDE,
        Tag::Present(&tv),
        Tag::Unreadable(Reason::Outside),
    );
    assert_eq!(p.modi_text, ModiText::Text(TEXT));
    assert!(matches!(p.layer, TextLayer::Dropped(d) if d.fault == Fault::Tag));
    let p = r.read(
        PageKind::Ptc,
        SIDE,
        SIDE,
        Tag::Present(&tv),
        Tag::Unreadable(Reason::OverCap),
    );
    assert!(matches!(p.layer, TextLayer::Dropped(d) if d.fault == Fault::Work));
    // 37679 unreadable: modi_text null and the layer dropped with the text's fault.
    let p = r.read(
        PageKind::Ptc,
        SIDE,
        SIDE,
        Tag::Unreadable(Reason::Twice),
        Tag::Present(&tv),
    );
    assert!(matches!(p.modi_text, ModiText::Unreadable(d) if d.fault == Fault::Tag));
    assert!(matches!(p.layer, TextLayer::Dropped(d) if d.fault == Fault::Tag));
}

#[test]
fn fault_text_drops_the_layer_and_modi_text() {
    let mut tv = text_value(TEXT);
    tv[7] = 0;
    let tag = Body::new(TEXT).tag();
    let p = Reader::new().read(
        PageKind::Ptc,
        SIDE,
        SIDE,
        Tag::Present(&tv),
        Tag::Present(&tag),
    );
    assert!(matches!(p.modi_text, ModiText::Unreadable(d) if d.fault == Fault::TextNul));
    assert!(matches!(p.layer, TextLayer::Dropped(d) if d.fault == Fault::TextNul));
}

#[test]
fn fault_head() {
    let raw = Body::new(TEXT).bytes();
    let z = crate::enc::blct::zlib(&raw);
    let n = raw.len() as u32;
    let read = |tag: &[u8]| read_with(&mut Reader::new(), TEXT, tag, SIDE);
    for head in [
        [1, n, 1, 0xffff_ffff, 0],
        [2, n, 0, 0xffff_ffff, 0],
        [2, n, 1, 0, 0],
        [2, n, 1, 0xffff_ffff, 1],
    ] {
        let tag = crate::enc::marks::tag_with(head, &z);
        assert!(matches!(read(&tag), TextLayer::Dropped(d) if d.fault == Fault::Head));
    }
    for cut in 0..20 {
        let tag = Body::new(TEXT).tag();
        assert!(matches!(read(&tag[..cut]), TextLayer::Dropped(d) if d.fault == Fault::Head));
    }
}

#[test]
fn fault_work_of_the_inflated_length_and_the_file() {
    let raw = Body::new(TEXT).bytes();
    let z = crate::enc::blct::zlib(&raw);
    let tag = crate::enc::marks::tag_with([2, 16 << 20 | 1, 1, 0xffff_ffff, 0], &z);
    let mut r = Reader::new();
    assert!(
        matches!(read_with(&mut r, TEXT, &tag, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Work)
    );
    assert_eq!(r.inflated(), 0, "nothing inflated past the head's cap");
    // A head length of exactly 16 MiB is allowed: this stream gives less, so `zlib`, not `work`.
    let tag = crate::enc::marks::tag_with([2, 16 << 20, 1, 0xffff_ffff, 0], &z);
    let mut r = Reader::new();
    assert!(
        matches!(read_with(&mut r, TEXT, &tag, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Zlib)
    );
    assert_eq!(r.inflated(), raw.len() as u64);
    // A failing stream charges the file too: one that passes 1 GiB is `work`, and so is the next
    // page, inflating nothing.
    let mut more = z.clone();
    more.push(0);
    let trailing = crate::enc::marks::tag_with([2, raw.len() as u32, 1, 0xffff_ffff, 0], &more);
    let mut r = Reader::new();
    r.inflated.total = MAX_FILE_TEXT_INFLATED_BYTES - 1;
    assert!(
        matches!(read_with(&mut r, TEXT, &trailing, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Work)
    );
    let at = r.inflated();
    assert_eq!(at, MAX_FILE_TEXT_INFLATED_BYTES - 1 + raw.len() as u64);
    let good = Body::new(TEXT).tag();
    assert!(
        matches!(read_with(&mut r, TEXT, &good, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Work)
    );
    assert_eq!(r.inflated(), at);
    // The file's 1 GiB: this page passes it, and every later page is work too, inflating nothing.
    let good = Body::new(TEXT).tag();
    let mut r = Reader::new();
    r.inflated.total = MAX_FILE_TEXT_INFLATED_BYTES - raw.len() as u64 + 1;
    assert!(
        matches!(read_with(&mut r, TEXT, &good, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Work)
    );
    let at = r.inflated();
    assert!(
        matches!(read_with(&mut r, TEXT, &good, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Work)
    );
    assert_eq!(r.inflated(), at);
    // Exactly at the cap is allowed.
    let mut r = Reader::new();
    r.inflated.total = MAX_FILE_TEXT_INFLATED_BYTES - raw.len() as u64;
    assert!(matches!(
        read_with(&mut r, TEXT, &good, SIDE),
        TextLayer::Read(_)
    ));
}

#[test]
fn fault_zlib() {
    let raw = Body::new(TEXT).bytes();
    let z = crate::enc::blct::zlib(&raw);
    let n = raw.len() as u32;
    // Each is `zlib`, and charges the file what the stream gave (§8's 1 GiB).
    let read = |tag: &[u8]| {
        let mut r = Reader::new();
        let l = read_with(&mut r, TEXT, tag, SIDE);
        (l, r.inflated())
    };
    let is_zlib = |l: TextLayer| matches!(l, TextLayer::Dropped(d) if d.fault == Fault::Zlib);
    // Not complete: what it gave before its end, some but not all.
    let tag = crate::enc::marks::tag_with([2, n, 1, 0xffff_ffff, 0], &z[..z.len() - 6]);
    let (l, charged) = read(&tag);
    assert!(is_zlib(l));
    assert!(charged > 0 && charged <= u64::from(n), "{charged}");
    // Not the stated length, either way: the stream gives n.
    for len in [n - 1, n + 1] {
        let tag = crate::enc::marks::tag_with([2, len, 1, 0xffff_ffff, 0], &z);
        let (l, charged) = read(&tag);
        assert!(is_zlib(l));
        assert_eq!(charged, u64::from(n), "stated {len}");
    }
    // Bytes after the stream: it gave n.
    let mut more = z.clone();
    more.push(0);
    let tag = crate::enc::marks::tag_with([2, n, 1, 0xffff_ffff, 0], &more);
    let (l, charged) = read(&tag);
    assert!(is_zlib(l));
    assert_eq!(charged, u64::from(n));
    // A stream far longer than stated: inflating stops one byte past it, and that is charged.
    let stated = 1u32 << 20;
    let long = crate::enc::blct::zlib(&vec![0u8; 2 << 20]);
    let tag = crate::enc::marks::tag_with([2, stated, 1, 0xffff_ffff, 0], &long);
    let (l, charged) = read(&tag);
    assert!(is_zlib(l));
    assert_eq!(charged, u64::from(stated) + 1);
    // Not a stream at all: nothing given.
    let tag = crate::enc::marks::tag_with([2, n, 1, 0xffff_ffff, 0], &[0xff; 8]);
    let (l, charged) = read(&tag);
    assert!(is_zlib(l));
    assert_eq!(charged, 0);
}

#[test]
fn fault_version() {
    assert_eq!(
        fault(TEXT, &changed(|b| b.version = 0x0101_0002)),
        Fault::Version
    );
}

#[test]
fn fault_constant() {
    for i in 0..3 {
        assert_eq!(
            fault(TEXT, &changed(|b| b.constants[i] += 1)),
            Fault::Constant
        );
    }
    for i in 0..4 {
        assert_eq!(fault(TEXT, &changed(|b| b.zeros[i] = 1)), Fault::Constant);
    }
    assert_eq!(fault(TEXT, &changed(|b| b.font_zero = 1)), Fault::Constant);
}

#[test]
fn fault_counts() {
    assert_eq!(fault(TEXT, &changed(|b| b.words += 1)), Fault::Counts);
    assert_eq!(fault(TEXT, &changed(|b| b.lines -= 1)), Fault::Counts);
    assert_eq!(fault(TEXT, &changed(|b| b.chars += 1)), Fault::Counts);
    // A W far past the text: refused before anything is sized by it.
    assert_eq!(fault(TEXT, &changed(|b| b.words = u32::MAX)), Fault::Counts);
}

#[test]
fn fault_short() {
    let raw = Body::new(TEXT).bytes();
    // Every cut before the tail's end bytes is a read past the end (a cut in the last 4 bytes
    // is a tail that is not 4 or 5 bytes long).
    for cut in 0..raw.len() - 4 {
        let tag = crate::enc::marks::tag(&raw[..cut]);
        assert!(
            matches!(read_with(&mut Reader::new(), TEXT, &tag, SIDE), TextLayer::Dropped(d) if d.fault == Fault::Short),
            "cut at {cut}"
        );
    }
}

#[test]
fn fault_tail() {
    assert_eq!(
        fault(TEXT, &changed(|b| b.fonts_again = Some(2))),
        Fault::Tail
    );
    assert_eq!(
        fault(TEXT, &changed(|b| b.words_again = Some(4))),
        Fault::Tail
    );
    // Only an end of 4 or 5 bytes (5: the turned pages).
    for len in 0..=8 {
        let body = changed(|b| b.end = vec![0; len]);
        if len == 4 || len == 5 {
            ok(TEXT, &body);
        } else {
            assert_eq!(fault(TEXT, &body), Fault::Tail, "{len} bytes");
        }
    }
    // Font indices 1, 2, ...
    let two = changed(|b| b.fonts = vec![10, 12]);
    ok(TEXT, &two);
    assert_eq!(
        fault(
            TEXT,
            &changed(|b| {
                b.fonts = vec![10, 12];
                b.font_index = Some(2);
            })
        ),
        Fault::Tail
    );
    // Hyphens, pictures, tables and cells are skipped by their counts.
    ok(
        TEXT,
        &changed(|b| {
            b.hyphens = vec![[1, 2, 10, 10, 50, 30, 2, 3]; 2];
            b.objects = [1, 2, 3];
        }),
    );
    // The printer's version ends after the font indices.
    let mut raw = changed(|b| b.version = VERSION_PRINTER).bytes();
    raw.push(0);
    let tag = crate::enc::marks::tag(&raw);
    assert!(matches!(
        read_with(&mut Reader::new(), TEXT, &tag, SIDE),
        TextLayer::Dropped(d) if d.fault == Fault::Tail
    ));
}

#[test]
fn fault_zones() {
    assert_eq!(
        fault(TEXT, &changed(|b| b.zone_boxes[1][2] += 1)),
        Fault::Zones
    );
    // Each side of the zones moved out or in by one pixel.
    for side in 0..4 {
        for d in [-1, 1] {
            let body = changed(|b| {
                for z in &mut b.zone_boxes {
                    z[side] += d;
                }
            });
            assert_eq!(fault(TEXT, &body), Fault::Zones, "side {side} by {d}");
        }
    }
    // Zone boxes inside the lines' union.
    let body = changed(|b| b.zone_boxes.fill([20, 20, 40, 40]));
    assert_eq!(fault(TEXT, &body), Fault::Zones);
    // A text with lines and no CR has no zone box: unlike its lines' bounds.
    let text = "ab \n";
    assert_eq!(fault(text, &Body::new(text)), Fault::Zones);
    // A CR and no LF: a zone box and no line box.
    let text = "ab \r";
    let body = Body::new(text);
    assert_eq!(body.zone_boxes.len(), 1);
    assert_eq!(fault(text, &body), Fault::Zones);
}

#[test]
fn zones_that_differ_but_share_the_lines_bounds_are_read() {
    let mut body = Body::new(TEXT);
    body.distinct_zones(TEXT);
    assert_ne!(body.zone_boxes[0], body.zone_boxes[1]);
    assert_eq!(ok(TEXT, &body), ok(TEXT, &Body::new(TEXT)));
}

/// An empty line box counts in the line bounds, as the reference's (*Claude's call*).
#[test]
fn an_empty_line_box_counts_in_the_bounds() {
    // The line of no word made empty (height 0) and reaching past the others, left and up.
    let mut body = changed(|b| {
        b.line_boxes[2] = [5, 5, 50, 5];
        fix_zones(b);
    });
    assert_eq!(body.zone_boxes[0][..2], [5, 5]);
    ok(TEXT, &body);
    // Zones that leave it out are unlike the lines.
    body.zone_boxes.fill([10, 10, 100, 120]);
    assert_eq!(fault(TEXT, &body), Fault::Zones);
}

#[test]
fn fault_matrix() {
    for m in [
        [f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 1.0, f32::INFINITY, 0.0],
        // Not finite in the shift alone: the shift's cap would not catch NaN.
        [1.0, 0.0, 0.0, 1.0, f32::NAN, 0.0],
        [1.0, 0.0, 0.0, 1.0, 0.0, f32::NAN],
        [1.0, 0.0, 0.0, 1.0, 0.0, f32::NEG_INFINITY],
        // About 41 degrees.
        [0.75, 0.66, -0.66, 0.75, 0.0, 0.0],
        [1.002, 0.0, 0.0, 1.0, 0.0, 0.0],
        // A mirror is not a turn.
        [-1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 1.0, 100_001.0, 0.0],
        [1.0, 0.0, 0.0, 1.0, -100_001.0, 0.0],
        [1.0, 0.0, 0.0, 1.0, 0.0, 100_001.0],
        [1.0, 0.0, 0.0, 1.0, 0.0, -100_001.0],
    ] {
        assert_eq!(
            fault(TEXT, &changed(|b| b.matrix = m)),
            Fault::Matrix,
            "{m:?}"
        );
    }
}

#[test]
fn matrix_tolerance_and_shift_at_their_bounds() {
    use super::positions::matrix;
    // Each element of each turn 0.0011 off is refused; 0.001 off a 0 is kept.
    let turns = [
        [1.0f32, 0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0, -1.0],
        [0.0, 1.0, -1.0, 0.0],
        [0.0, -1.0, 1.0, 0.0],
    ];
    for t in turns {
        let m = |e: [f32; 4]| [e[0], e[1], e[2], e[3], 0.0, 0.0];
        let snapped = matrix(m(t)).unwrap();
        assert_eq!(
            [snapped.m11, snapped.m12, snapped.m21, snapped.m22],
            t.map(|v| v as i8)
        );
        for i in 0..4 {
            for d in [0.0011f32, -0.0011] {
                let mut e = t;
                e[i] += d;
                assert_eq!(matrix(m(e)).unwrap_err().fault, Fault::Matrix, "{e:?}");
            }
            if t[i] == 0.0 {
                for d in [MATRIX_TOLERANCE, -MATRIX_TOLERANCE] {
                    let mut e = t;
                    e[i] = d;
                    assert_eq!(matrix(m(e)).unwrap(), snapped, "{e:?}");
                }
            }
        }
    }
    // Shifts of 100 000 either way are kept.
    for (dx, dy) in [
        (100_000.0, 0.0),
        (-100_000.0, 0.0),
        (0.0, 100_000.0),
        (0.0, -100_000.0),
    ] {
        let got = matrix([1.0, 0.0, 0.0, 1.0, dx, dy]).unwrap();
        assert_eq!((got.dx, got.dy), (dx as i32, dy as i32));
    }
    // Each mirror and shear is refused.
    for e in [
        [-1.0f32, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
        [0.0, 1.0, 1.0, 0.0],
        [0.0, -1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0, 1.0],
        [1.0, 0.0, 1.0, 1.0],
        [0.0, 0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    ] {
        assert_eq!(
            matrix([e[0], e[1], e[2], e[3], 0.0, 0.0])
                .unwrap_err()
                .fault,
            Fault::Matrix,
            "{e:?}"
        );
    }
}

/// A page turned a quarter either way: each word's box lands with its corners swapped.
#[test]
fn a_quarter_turn_places_the_boxes() {
    let (w, h) = (300u32, 200u32);
    // (0, 1, -1, 0): x' = -y + W, y' = x. The box [10, 10, 50, 30] spans [10, 51) × [10, 31).
    let body = changed(|b| b.matrix = [0.0, 1.0, -1.0, 0.0, w as f32, 0.0]);
    let TextLayer::Read(l) = layer_on(TEXT, &body, w, h) else {
        panic!("not read")
    };
    let (_, first) = l.words().next().unwrap();
    assert_eq!(
        (first.rect, first.place),
        (
            Rect {
                x0: w - 31,
                y0: 10,
                x1: w - 10,
                y1: 51
            },
            Place::Own
        )
    );
    // (0, -1, 1, 0): x' = y, y' = -x + H.
    let body = changed(|b| b.matrix = [0.0, -1.0, 1.0, 0.0, 0.0, h as f32]);
    let TextLayer::Read(l) = layer_on(TEXT, &body, w, h) else {
        panic!("not read")
    };
    let (_, first) = l.words().next().unwrap();
    assert_eq!(
        (first.rect, first.place),
        (
            Rect {
                x0: 10,
                y0: h - 51,
                x1: 31,
                y1: h - 10
            },
            Place::Own
        )
    );
    // The second word, [60, 10, 100, 30]: further along the turned line.
    let (_, second) = l.words().nth(1).unwrap();
    assert_eq!(
        second.rect,
        Rect {
            x0: 10,
            y0: h - 101,
            x1: 31,
            y1: h - 60
        }
    );
    assert_eq!(l.counts.outside, 0);
}

#[test]
fn matrix_turns_and_shifts_within_the_tolerance() {
    let m = super::positions::matrix([0.0005, 0.9995, -1.0, 0.0, 99.6, -0.4]).unwrap();
    assert_eq!(
        m,
        Matrix {
            m11: 0,
            m12: 1,
            m21: -1,
            m22: 0,
            dx: 100,
            dy: 0
        }
    );
    // A half turn about the page: the box [10, 10, 50, 30] spans [10, 51) × [10, 31).
    let body = changed(|b| b.matrix = [-1.0, 0.0, 0.0, -1.0, SIDE as f32, SIDE as f32]);
    let l = ok(TEXT, &body);
    let (_, w) = l.words().next().unwrap();
    assert_eq!(
        w.rect,
        Rect {
            x0: SIDE - 51,
            y0: SIDE - 31,
            x1: SIDE - 10,
            y1: SIDE - 10
        }
    );
    assert_eq!(w.place, Place::Own);
}

#[test]
fn fault_outside_over_one_word_in_ten() {
    // Ten words on one line; one outside is moved, two drop the layer.
    let text = "a b c d e f g h i j \n\r";
    let mut body = Body::new(text);
    body.word_boxes[3] = [2000, 10, 2040, 30];
    let l = ok(text, &body);
    let (_, w) = l.words().nth(3).unwrap();
    assert_eq!(w.place, Place::Moved);
    assert_eq!(w.rect, rect(body.line_boxes[0]));
    assert_eq!((l.counts.moved, l.counts.outside), (1, 1));
    body.word_boxes[5] = [-3000, 10, -2990, 30];
    body.word_boxes[6] = [10, 10, 40, 30];
    assert_eq!(fault(text, &body), Fault::Outside);
}

/// Over 1 word in 10 outside, at the bound on either side.
#[test]
fn fault_outside_at_the_bound() {
    // (words, outside, dropped)
    for (n, out, dropped) in [
        (9, 1, true),
        (10, 1, false),
        (11, 1, false),
        (11, 2, true),
        (20, 2, false),
        (20, 3, true),
    ] {
        let mut text = String::new();
        for _ in 0..n {
            text.push_str("w ");
        }
        text.push_str("\n\r");
        let mut body = Body::new(&text);
        for b in body.word_boxes.iter_mut().take(out) {
            *b = [5000, 10, 5040, 30];
        }
        let got = layer_on(&text, &body, 2000, 2000);
        match got {
            TextLayer::Dropped(d) => assert!(dropped && d.fault == Fault::Outside, "{n} {out}"),
            TextLayer::Read(l) => {
                assert!(!dropped, "{n} {out}");
                assert_eq!((l.counts.outside, l.counts.moved), (out as u64, out as u64));
            }
            TextLayer::None => panic!("none"),
        }
    }
}

// The rules of §3b the reader holds.

#[test]
fn an_empty_box_takes_its_lines_box_or_else_its_own() {
    // A height field of 0: the line's box.
    let body = changed(|b| b.word_boxes[1][3] = b.word_boxes[1][1]);
    let l = ok(TEXT, &body);
    let (_, w) = l.words().nth(1).unwrap();
    assert_eq!((w.place, w.rect), (Place::Line, rect(body.line_boxes[0])));
    assert_eq!(l.counts.empty, 1);
    // A width field of 0 and the line's box empty too: its own (one pixel across).
    let body = changed(|b| {
        b.word_boxes[2][2] = b.word_boxes[2][0];
        b.line_boxes[1][2] = b.line_boxes[1][0];
        fix_zones(b);
    });
    let l = ok(TEXT, &body);
    let (_, w) = l.words().nth(2).unwrap();
    assert_eq!(
        (w.place, w.rect),
        (Place::OwnEmpty, rect(body.word_boxes[2]))
    );
    assert_eq!(w.rect.width(), 1);
}

#[test]
fn a_box_is_clipped_to_the_page() {
    let body = changed(|b| b.word_boxes[0] = [-5, -5, 40, 30]);
    let l = ok(TEXT, &body);
    let (_, w) = l.words().next().unwrap();
    assert_eq!(
        w.rect,
        Rect {
            x0: 0,
            y0: 0,
            x1: 41,
            y1: 31
        }
    );
    let tv = text_value(TEXT);
    let tag = body.tag();
    // On a page of 20 × 20 the first line's words are cut to it; the rest are outside.
    let small = Reader::new()
        .read(
            PageKind::Ptc,
            200,
            20,
            Tag::Present(&tv),
            Tag::Present(&tag),
        )
        .layer;
    assert!(matches!(small, TextLayer::Dropped(d) if d.fault == Fault::Outside));
}

#[test]
fn outside_with_no_line_box_on_the_page_is_not_drawn() {
    // Ten words on a line whose box is off the page; one of them outside too.
    let text = "a b c d e f g h i j \n\r";
    let mut body = Body::new(text);
    body.line_boxes[0] = [5000, 10, 5040, 30];
    fix_zones(&mut body);
    body.word_boxes[9] = [3000, 10, 3040, 30];
    let l = ok(text, &body);
    let (s, w) = l.words().nth(9).unwrap();
    assert_eq!((s, w.place, w.rect), ("j", Place::Off, Rect::default()));
    assert_eq!(
        (l.counts.moved, l.counts.outside, l.counts.skipped),
        (0, 1, 1)
    );
    // An empty box on that line: the line's box is off the page, so its own (§3b's chain).
    body.word_boxes[9] = [460, 10, 460, 30];
    let l = ok(text, &body);
    let (_, w) = l.words().nth(9).unwrap();
    assert_eq!(
        (w.place, w.rect),
        (Place::OwnEmpty, rect(body.word_boxes[9]))
    );
    assert_eq!(
        (l.counts.empty, l.counts.outside, l.counts.skipped),
        (1, 0, 0)
    );
    // Its own off the page too: outside, not drawn.
    body.word_boxes[9] = [3000, 10, 3000, 30];
    let l = ok(text, &body);
    let (_, w) = l.words().nth(9).unwrap();
    assert_eq!((w.place, w.rect), (Place::Off, Rect::default()));
    assert_eq!(
        (l.counts.empty, l.counts.outside, l.counts.skipped),
        (1, 1, 1)
    );
}

/// Ten words on one line: word 3's box set to `b`, the line's to `line` (`None`: as made).
fn ten(b: [i64; 4], line: Option<[i64; 4]>, w: u32, h: u32) -> (Word, Counts) {
    let text = "a b c d e f g h i j \n\r";
    let mut body = Body::new(text);
    if let Some(lb) = line {
        body.line_boxes[0] = lb;
        fix_zones(&mut body);
    }
    body.word_boxes[3] = b;
    let TextLayer::Read(l) = layer_on(text, &body, w, h) else {
        panic!("not read")
    };
    (*l.words().nth(3).unwrap().1, l.counts)
}

#[test]
fn a_box_is_clipped_on_a_page_that_is_not_square() {
    // 600 × 100: across the right edge, across the bottom.
    let (w, _) = ten([550, 10, 640, 30], None, 600, 100);
    assert_eq!(
        (w.rect, w.place),
        (
            Rect {
                x0: 550,
                y0: 10,
                x1: 600,
                y1: 31
            },
            Place::Own
        )
    );
    let (w, n) = ten([160, 80, 200, 120], None, 600, 100);
    assert_eq!(
        (w.rect, w.place),
        (
            Rect {
                x0: 160,
                y0: 80,
                x1: 201,
                y1: 100
            },
            Place::Own
        )
    );
    assert_eq!((n.partly, n.outside), (1, 0));
}

#[test]
fn a_box_one_pixel_off_the_edge_is_outside_one_pixel_on_is_kept() {
    let s = SIDE as i64;
    for b in [
        [-41, 10, -1, 30],
        [s, 10, s + 40, 30],
        [160, -41, 200, -1],
        [160, s, 200, s + 40],
    ] {
        let (w, n) = ten(b, None, SIDE, SIDE);
        assert_eq!(w.place, Place::Moved, "{b:?}");
        assert_eq!((n.outside, n.moved, n.partly), (1, 1, 0), "{b:?}");
    }
    for (b, r) in [
        (
            [-40, 10, 0, 30],
            Rect {
                x0: 0,
                y0: 10,
                x1: 1,
                y1: 31,
            },
        ),
        (
            [s - 1, 10, s + 40, 30],
            Rect {
                x0: SIDE - 1,
                y0: 10,
                x1: SIDE,
                y1: 31,
            },
        ),
        (
            [160, -40, 200, 0],
            Rect {
                x0: 160,
                y0: 0,
                x1: 201,
                y1: 1,
            },
        ),
    ] {
        let (w, n) = ten(b, None, SIDE, SIDE);
        assert_eq!((w.place, w.rect), (Place::Own, r), "{b:?}");
        assert_eq!((n.outside, n.partly), (0, 1), "{b:?}");
    }
}

#[test]
fn empty_and_outside_boxes_on_empty_lines() {
    // (a) An empty word (height 0) on a line of height 0: its own box.
    let line = Some([10, 10, 500, 10]);
    let (w, n) = ten([160, 10, 200, 10], line, SIDE, SIDE);
    assert_eq!(
        (w.place, w.rect),
        (Place::OwnEmpty, rect([160, 10, 200, 10]))
    );
    assert_eq!((n.empty, n.outside), (1, 0));
    // (b) The same, its own box off the page: outside, not drawn.
    let (w, n) = ten([3000, 10, 3040, 10], line, SIDE, SIDE);
    assert_eq!((w.place, w.rect), (Place::Off, Rect::default()));
    assert_eq!((n.empty, n.outside, n.moved, n.skipped), (1, 1, 0, 1));
    // (c) A word off the page on a line whose box is empty: not moved, not drawn.
    let (w, n) = ten([3000, 10, 3040, 30], line, SIDE, SIDE);
    assert_eq!((w.place, w.rect), (Place::Off, Rect::default()));
    assert_eq!((n.empty, n.outside, n.moved, n.skipped), (0, 1, 0, 1));
    // (d) A word after the last LF, its own box off the page (empty or not): outside.
    let text = "a b c d e f g h i \n\rj";
    for b in [[3000, 10, 3000, 30], [3000, 10, 3040, 30]] {
        let mut body = Body::new(text);
        body.word_boxes[9] = b;
        let l = ok(text, &body);
        let (_, w) = l.words().nth(9).unwrap();
        assert_eq!((w.place, w.rect), (Place::Off, Rect::default()), "{b:?}");
        assert_eq!((l.counts.outside, l.counts.moved), (1, 0), "{b:?}");
    }
}

/// Gap sums past i32 are read in i64 (spec 0001 §3b).
#[test]
fn a_column_past_i32_is_read_in_i64() {
    let n = 22_000u64;
    let mut bytes = Vec::new();
    for _ in 0..2 * n {
        bytes.extend(i16::MAX.to_le_bytes());
        bytes.extend(u16::MAX.to_le_bytes());
    }
    let got = super::positions::boxes(&bytes, n).unwrap();
    let step = i64::from(i16::MAX) + i64::from(u16::MAX);
    let last = *got.last().unwrap();
    assert!(step * n as i64 > i64::from(i32::MAX));
    assert_eq!(
        last,
        [
            step * (n as i64 - 1) + i64::from(i16::MAX),
            step * (n as i64 - 1) + i64::from(i16::MAX),
            step * n as i64,
            step * n as i64
        ]
    );
    // Back again by negative gaps.
    assert_eq!(
        super::positions::boxes(&[0, 0x80, 0, 0, 0, 0x80, 1, 0], 1).unwrap(),
        [[-32768, -32768, -32768, -32767]]
    );
}

/// Every field the reader does not judge, varied as §4 measures them: the same layer.
#[test]
fn the_fields_not_judged_vary_freely() {
    let plain = ok(TEXT, &Body::new(TEXT));
    for rotation in [90, 180, 270] {
        let body = changed(|b| {
            b.language = 1031;
            b.bounds = [0, 0, 2480, 3508];
            b.rotation = rotation;
            b.dpi = [200, 600];
            b.paragraphs = 7;
            b.confidence = 512;
            b.fonts = vec![9, 14];
            b.zone_rotation = 3;
            b.zone_dwords = [5, 0];
            b.line_dword = 0xdead;
            b.word_confidence = 12;
            b.char_confidence = 200;
            b.char_font = 7;
            b.hyphens = vec![
                [0, 1, 10, 10, 50, 30, 2, 2],
                [3, 4, 60, 100, 100, 120, 1, 1],
            ];
            b.font_measure = [0x5a; 28];
            b.objects = [1, 1, 1];
            b.object_fill = 0xee;
            b.word_record = [0x33; 16];
            b.end = vec![1, 2, 3, 4, 5];
        });
        assert_eq!(ok(TEXT, &body), plain, "rotation {rotation}");
    }
}

#[test]
fn a_word_after_the_last_line_has_no_line_box() {
    let text = "ab \n\rcd";
    let mut body = Body::new(text);
    body.word_boxes[1] = [60, 40, 60, 60];
    let l = ok(text, &body);
    let (s, w) = l.words().nth(1).unwrap();
    assert_eq!((s, w.line, w.zone, w.place), ("cd", 1, 1, Place::OwnEmpty));
}

/// A tag of every cut and every change of a small 37681, inflated and packed: none panics.
#[test]
fn every_cut_and_change_of_a_small_37681_reads_without_panic() {
    let raw = Body::new(TEXT).bytes();
    let mut r = Reader::new();
    for cut in 0..=raw.len() {
        let _ = read_with(&mut r, TEXT, &crate::enc::marks::tag(&raw[..cut]), SIDE);
    }
    // Every outcome keeps the words for the report; a layer read has W words, each inside the
    // page; a change in a field not judged gives the same layer.
    let (_, free) = Body::new(TEXT).encode();
    let plain = ok(TEXT, &Body::new(TEXT));
    let tv = text_value(TEXT);
    for i in 0..raw.len() {
        for x in [0x01u8, 0x80, 0xff, 0x7f] {
            let mut b = raw.clone();
            b[i] ^= x;
            let tag = crate::enc::marks::tag(&b);
            let p = Reader::new().read(
                PageKind::Ptc,
                SIDE,
                SIDE,
                Tag::Present(&tv),
                Tag::Present(&tag),
            );
            assert_eq!(p.modi_text, ModiText::Text(TEXT));
            if let TextLayer::Read(l) = &p.layer {
                assert_eq!(l.word_count(), 5);
                for (_, w) in l.words() {
                    assert!(
                        w.rect.x1 <= SIDE
                            && w.rect.y1 <= SIDE
                            && w.rect.x0 <= w.rect.x1
                            && w.rect.y0 <= w.rect.y1
                    );
                }
            }
            if free.iter().any(|r| r.contains(&i)) {
                assert_eq!(p.layer, TextLayer::Read(plain.clone()), "byte {i} ^ {x:#x}");
            }
        }
    }
    // And of the packed tag as it is stored.
    let tag = Body::new(TEXT).tag();
    for cut in 0..=tag.len() {
        let _ = read_with(&mut Reader::new(), TEXT, &tag[..cut], SIDE);
    }
    for i in 0..tag.len() {
        for x in [0x01u8, 0x80, 0xff] {
            let mut b = tag.clone();
            b[i] ^= x;
            let _ = read_with(&mut Reader::new(), TEXT, &b, SIDE);
        }
    }
}

#[test]
fn fault_names() {
    let all = [
        Fault::Tag,
        Fault::Work,
        Fault::TextHead,
        Fault::TextLength,
        Fault::TextNul,
        Fault::TextUtf8,
        Fault::Head,
        Fault::Zlib,
        Fault::Version,
        Fault::Constant,
        Fault::Counts,
        Fault::Short,
        Fault::Tail,
        Fault::Zones,
        Fault::Matrix,
        Fault::Outside,
    ];
    let names: Vec<String> = all.iter().map(ToString::to_string).collect();
    assert_eq!(
        names.join(" "),
        "tag work text-head text-length text-nul text-utf8 head zlib version constant counts \
         short tail zones matrix outside"
    );
}

//! The EMF encoder of `tests/enc/emf.rs` against the reader: a made-up page holding one good record
//! of every type the reader parses must walk with no unsupported record and no refusal, through a
//! whole 34719 file. The tests that break one field of one record are in `emf_fields.rs`.

mod common;
mod enc;

use enc::emf::*;
use mdi_convert::container::{Document, PageKind};
use mdi_convert::emf::{Reader, Record, SUPPORTED};

#[test]
fn a_page_of_every_type_walks_with_nothing_unsupported() {
    let e = emf_of(&every_type());
    let recs = walk(&e).expect("walks");
    let bad: Vec<_> = recs
        .iter()
        .filter(|r| matches!(r, Record::Unsupported(_)))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(recs.len(), every_type().len());
    // Every type of the supported set but HEADER and EOF (the walk's own) is on the page.
    let mut kinds: Vec<u32> = every_type().iter().map(|r| get32(r, 0)).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let want: Vec<u32> = SUPPORTED
        .iter()
        .copied()
        .filter(|k| ![1, 14].contains(k))
        .collect();
    assert_eq!(kinds, want);
}

#[test]
fn kind_is_the_type_stored_for_every_record_of_the_page() {
    let want: Vec<u32> = every_type().iter().map(|r| get32(r, 0)).collect();
    let got: Vec<u32> = walk(&emf_of(&every_type()))
        .expect("walks")
        .iter()
        .map(Record::kind)
        .collect();
    assert_eq!(got, want);
}

#[test]
fn the_builders_give_the_rest_too() {
    let units = [0x41u16, 0x42];
    let e = emf_of(&[
        small_text_narrow(b"abc", false),
        small_text_wide(&units, false),
        font_dv(1, 2),
        clip_rgn(5, &[]),
        linked_ufis(1, true),
        compressed(77, 100, b"x"),
        poly16(86, &line_of(10)),
    ]);
    let recs = walk(&e).expect("walks");
    assert_eq!(recs.len(), 7);
    assert!(recs.iter().all(|r| !matches!(r, Record::Unsupported(_))));
}

#[test]
fn a_whole_file_inflates_and_walks() {
    let e = emf_of(&every_type());
    let f = file(&e);
    let doc = Document::parse(&f).expect("parses");
    let page = doc.pages.first().expect("a page");
    assert_eq!(page.kind, PageKind::Vector);
    let mut reader = Reader::new();
    let strip = reader.inflate(page).expect("inflates");
    assert_eq!(strip.emf(), &e[..]);
    let mut records = reader.records(strip.emf()).expect("header");
    assert_eq!(records.header().handles, 32);
    let mut n = 0;
    while records.next_record().expect("record").is_some() {
        n += 1;
    }
    assert_eq!(n, every_type().len());
    // HEADER, the records, EOF.
    assert_eq!(records.walked(), n as u64 + 2);
    assert_eq!(u64::from(records.header().records_claimed), n as u64 + 2);
}

/// The header of the walk of `emf`.
fn header_of(emf: &[u8]) -> mdi_convert::emf::Header {
    let mut reader = Reader::new();
    let records = reader.records(emf).expect("header");
    *records.header()
}

#[test]
fn every_field_of_the_header_is_read_from_its_own_offset() {
    use mdi_convert::emf::{Rect, Size};
    let e = emf_of(&[]);
    let h = header_of(&e);
    assert_eq!(h.device, Size { cx: 2480, cy: 3508 });
    assert_eq!(h.millimeters, Size { cx: 210, cy: 297 });
    assert_eq!(
        h.micrometers,
        Size {
            cx: 210_000,
            cy: 297_000
        }
    );
    assert_eq!(
        h.frame,
        Rect {
            left: 0,
            top: 0,
            right: 21000,
            bottom: 29700
        }
    );
    assert_eq!(
        h.bounds,
        Rect {
            left: 0,
            top: 0,
            right: 2479,
            bottom: 3507
        }
    );
    assert_eq!(h.version, 0x10000);
    assert_eq!(h.handles, 32);
    assert_eq!(h.bytes as usize, e.len());
    assert_eq!(h.records_claimed, 2);
    assert_eq!(h.palette_entries, 0);
    assert!(!h.pixel_format);

    let mut with_format = e.clone();
    put32(&mut with_format, 88, 4);
    put32(&mut with_format, 92, 108);
    assert!(header_of(&with_format).pixel_format);
    // Its size (88) is what says it is there, not its offset (92).
    let mut only_offset = e.clone();
    put32(&mut only_offset, 92, 108);
    assert!(!header_of(&only_offset).pixel_format);

    let mut with_palette = e.clone();
    put32(&mut with_palette, 68, 3);
    assert_eq!(header_of(&with_palette).palette_entries, 3);
}

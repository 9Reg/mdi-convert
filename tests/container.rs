//! The container reader against made-up files: every row of spec 0001 §7 that the container
//! decides, asserted by CODE, and hostile input (cuts, flipped bytes, long and looping chains).

mod common;

use common::*;
use mdi_convert::container::{Document, PageKind, Reason, Tag};
use mdi_convert::refusal::Code;

fn page(code: u32) -> PageSpec {
    PageSpec::new(code, 100, 200, 64)
}

fn parse_code(bytes: &[u8]) -> Code {
    match Document::parse(bytes) {
        Ok(_) => panic!("file was accepted"),
        Err(r) => r.code,
    }
}

fn one(p: PageSpec) -> Vec<u8> {
    build_tiff(&[p]).bytes
}

#[test]
fn every_kind_parses_with_its_fields() {
    let b = build_tiff(&[page(34719), page(34720), page(34718), page(4)]);
    let doc = Document::parse(&b.bytes).expect("valid");
    let kinds: Vec<_> = doc.pages.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [PageKind::Vector, PageKind::Ptc, PageKind::Blc, PageKind::G4]
    );
    let p = &doc.pages[0];
    assert_eq!((p.width, p.height), (100, 200));
    assert_eq!(p.strip.len(), 64);
    assert!((p.width_pt - 24.0).abs() < 1e-9 && (p.height_pt - 48.0).abs() < 1e-9);
    assert_eq!(doc.pages[3].kind.code(), 4);
    assert_eq!(p.date, Tag::Absent);
}

#[test]
fn grey_ptc_page_parses() {
    let p = page(34720)
        .set(Entry::shorts(258, &[8]))
        .set(Entry::short(277, 1))
        .set(Entry::short(262, 1));
    assert!(Document::parse(&one(p)).is_ok());
}

#[test]
fn absent_278_is_taken_as_the_height() {
    assert!(Document::parse(&one(page(4).remove(278))).is_ok());
}

#[test]
fn not_mdi() {
    assert_eq!(parse_code(b""), Code::NotMdi);
    assert_eq!(parse_code(b"EP*"), Code::NotMdi);
    assert_eq!(parse_code(b"II*\0\x08\0\0\0"), Code::NotMdi);
    let mut b = one(page(4));
    b[3] = 1;
    assert_eq!(parse_code(&b), Code::NotMdi);
}

#[test]
fn bad_container_chain_and_ifd() {
    // magic only: no header offset
    assert_eq!(parse_code(b"EP*\0"), Code::BadContainer);
    // offset 0: no IFD
    assert_eq!(parse_code(b"EP*\0\0\0\0\0"), Code::BadContainer);
    // IFD offset past the end, and an IFD cut short
    let b = one(page(4));
    let mut x = b.clone();
    put_u32(&mut x, 4, b.len() as u32 + 10);
    assert_eq!(parse_code(&x), Code::BadContainer);
    let ifd = build_tiff(&[page(4)]).ifd_offsets[0];
    assert_eq!(parse_code(&b[..ifd + 20]), Code::BadContainer);
    // an IFD at offset 4 overlaps the header
    let mut x = b.clone();
    put_u32(&mut x, 4, 4);
    assert_eq!(parse_code(&x), Code::BadContainer);
}

#[test]
fn ifd_chain_that_does_not_increase_or_loops() {
    let built = build_tiff(&[page(4), page(4)]);
    let n0 = built.ifd_offsets[0] + 2 + 12 * 13; // next field of IFD 0 (13 entries)
    let mut x = built.bytes.clone();
    assert_eq!(
        u32::from_le_bytes(x[n0..n0 + 4].try_into().unwrap()) as usize,
        built.ifd_offsets[1]
    );
    // second IFD points back to the first: a loop
    let n1 = built.ifd_offsets[1] + 2 + 12 * 13;
    put_u32(&mut x, n1, built.ifd_offsets[0] as u32);
    assert_eq!(parse_code(&x), Code::BadContainer);
    // an IFD pointing at itself
    let mut y = built.bytes.clone();
    put_u32(&mut y, n1, built.ifd_offsets[1] as u32);
    assert_eq!(parse_code(&y), Code::BadContainer);
    // the first pointing below itself
    let mut z = built.bytes.clone();
    put_u32(&mut z, n0, 8);
    assert_eq!(parse_code(&z), Code::BadContainer);
}

#[test]
fn ten_thousand_ifds_parse_and_one_more_is_too_large() {
    let pages: Vec<_> = (0..10_000).map(|_| PageSpec::new(4, 100, 100, 0)).collect();
    let b = build_tiff(&pages);
    assert_eq!(
        Document::parse(&b.bytes).expect("10000 pages").pages.len(),
        10_000
    );
    let pages: Vec<_> = (0..10_001).map(|_| PageSpec::new(4, 100, 100, 0)).collect();
    assert_eq!(parse_code(&build_tiff(&pages).bytes), Code::TooLarge);
}

#[test]
fn too_many_entries_is_too_large() {
    let mut p = page(4);
    for t in 1000..2001u16 {
        p = p.add(Entry::long(t, 1));
    }
    assert_eq!(parse_code(&one(p)), Code::TooLarge);
}

#[test]
fn a_thousand_entries_are_fine() {
    let mut p = page(4);
    for t in 1000..1987u16 {
        p = p.add(Entry::long(t, 1));
    }
    assert!(Document::parse(&one(p)).is_ok());
}

#[test]
fn each_missing_required_tag_is_bad_container() {
    for tag in [256, 257, 258, 259, 262, 273, 277, 279] {
        let p = page(4).remove(tag).add(Entry::omit(tag));
        assert_eq!(parse_code(&one(p)), Code::BadContainer, "tag {tag}");
    }
}

#[test]
fn missing_resolution_or_unit_is_page_size() {
    for tag in [282, 283, 296] {
        assert_eq!(
            parse_code(&one(page(4).remove(tag))),
            Code::PageSize,
            "tag {tag}"
        );
    }
}

#[test]
fn a_read_tag_twice_is_bad_container() {
    for e in [
        Entry::long(256, 100),
        Entry::short(259, 4),
        Entry::rational(282, 300, 1),
        Entry::long(278, 200),
    ] {
        assert_eq!(parse_code(&one(page(4).add(e))), Code::BadContainer);
    }
}

#[test]
fn wrong_type_count_or_place_is_bad_container() {
    // 256 as ASCII; 273 with two values; 282 as a long; 282 outside the file; 258 with the wrong count
    let bad = [
        Entry::bytes(256, 2, b"ab"),
        Entry {
            tag: 273,
            ty: 4,
            count: 2,
            data: vec![0; 8],
            raw: false,
        },
        Entry::long(282, 300),
        Entry::raw(282, 5, 1, [0xF0, 0xFF, 0xFF, 0x7F]),
        Entry::shorts(258, &[1, 1]),
        Entry::bytes(262, 7, &[1]),
        Entry::long(296, 2).clone_with_count(2),
    ];
    for e in bad {
        let tag = e.tag;
        assert_eq!(
            parse_code(&one(page(4).set(e))),
            Code::BadContainer,
            "tag {tag}"
        );
    }
}

trait WithCount {
    fn clone_with_count(self, n: u32) -> Entry;
}
impl WithCount for Entry {
    fn clone_with_count(mut self, n: u32) -> Entry {
        self.count = n;
        self
    }
}

#[test]
fn compression_not_one_of_four_names_the_number() {
    for c in [1u32, 2, 3, 5, 6, 7, 32773, 0, 65535, 70000] {
        let r = Document::parse(&one(page(4).set(PageSpec::code(c)))).expect_err("refused");
        assert_eq!(r.code, Code::Compression);
        assert!(r.detail.contains(&c.to_string()), "{}", r.detail);
    }
}

#[test]
fn row_of_the_kind_must_hold() {
    // 258, 277, 262 of another kind; mixed 258 values
    let cases = [
        page(4).set(Entry::short(262, 1)),
        page(34718).set(Entry::short(262, 0)),
        page(34720).set(Entry::shorts(258, &[8, 8, 4])),
        page(34720).set(Entry::short(277, 4)),
        page(34719)
            .set(Entry::shorts(258, &[8]))
            .set(Entry::short(277, 1))
            .set(Entry::short(262, 1)),
        page(34720)
            .set(Entry::shorts(258, &[1]))
            .set(Entry::short(277, 1)),
    ];
    for c in cases {
        assert_eq!(parse_code(&one(c)), Code::BadContainer);
    }
}

#[test]
fn tag_278_under_the_height_is_bad_container() {
    assert_eq!(
        parse_code(&one(page(4).set(Entry::long(278, 199)))),
        Code::BadContainer
    );
    assert!(Document::parse(&one(page(4).set(Entry::long(278, 500)))).is_ok());
}

#[test]
fn strip_outside_the_file_or_not_one_strip() {
    let b = one(page(4));
    let ifd = build_tiff(&[page(4)]).ifd_offsets[0];
    let mut x = b.clone();
    let at = entry_at(&x, ifd, 279) + 8;
    put_u32(&mut x, at, 1_000_000);
    assert_eq!(parse_code(&x), Code::BadContainer);
    let mut y = b.clone();
    let at = entry_at(&y, ifd, 273) + 8;
    put_u32(&mut y, at, b.len() as u32);
    assert_eq!(parse_code(&y), Code::BadContainer); // the strip has 64 bytes
    let mut z = b;
    let at = entry_at(&z, ifd, 273) + 8;
    put_u32(&mut z, at, u32::MAX);
    assert_eq!(parse_code(&z), Code::BadContainer);
}

#[test]
fn overlaps_are_bad_container() {
    let built = build_tiff(&[page(4), page(4)]);
    let (i0, i1) = (built.ifd_offsets[0], built.ifd_offsets[1]);
    // two pages naming one strip
    let mut x = built.bytes.clone();
    let at = entry_at(&x, i1, 273) + 8;
    put_u32(&mut x, at, built.strip_offsets[0] as u32);
    assert_eq!(parse_code(&x), Code::BadContainer);
    // a strip over the first IFD
    let mut y = built.bytes.clone();
    let at = entry_at(&y, i1, 273) + 8;
    put_u32(&mut y, at, i0 as u32 + 4);
    assert_eq!(parse_code(&y), Code::BadContainer);
    // a strip over the header
    let mut z = built.bytes.clone();
    let at = entry_at(&z, i0, 273) + 8;
    put_u32(&mut z, at, 0);
    assert_eq!(parse_code(&z), Code::BadContainer);
    // a strip that runs into its own IFD
    let mut w = built.bytes.clone();
    let at = entry_at(&w, i0, 273) + 8;
    put_u32(&mut w, at, i0 as u32 - 10);
    assert_eq!(parse_code(&w), Code::BadContainer);
}

#[test]
fn empty_strips_may_share_an_offset() {
    let a = PageSpec::new(4, 100, 100, 0);
    assert!(Document::parse(&build_tiff(&[a.clone(), a]).bytes).is_ok());
}

#[test]
fn page_size_rules() {
    let cases = [
        page(4).set(Entry::rational(282, 300, 0)),
        page(4).set(Entry::rational(283, 0, 0)),
        page(4).set(Entry::rational(282, 49, 1)),
        page(4).set(Entry::rational(283, 2401, 1)),
        page(4).set(Entry::short(296, 1)),
        PageSpec::new(4, 1, 1, 0), // 0.24 point
    ];
    for (i, c) in cases.into_iter().enumerate() {
        assert_eq!(parse_code(&one(c)), Code::PageSize, "case {i}");
    }
    // 15 000 pixels at 50 dpi is 21 600 points: over 14 400
    let big = PageSpec::new(34719, 15_000, 100, 0)
        .set(Entry::rational(282, 50, 1))
        .set(Entry::rational(283, 50, 1));
    assert_eq!(parse_code(&one(big)), Code::PageSize);
    // resolution may differ across and down, and is rational
    let ok = page(4)
        .set(Entry::rational(282, 600, 2))
        .set(Entry::rational(283, 400, 1));
    let bytes = one(ok);
    let doc = Document::parse(&bytes).expect("valid");
    assert!((doc.pages[0].width_pt - 24.0).abs() < 1e-9);
    assert!((doc.pages[0].height_pt - 36.0).abs() < 1e-9);
}

#[test]
fn picture_caps_are_too_large() {
    // 20 001 pixels a side at 2400 dpi is under 14 400 points
    let hi = |w, h| {
        PageSpec::new(4, w, h, 0)
            .set(Entry::rational(282, 2400, 1))
            .set(Entry::rational(283, 2400, 1))
    };
    assert_eq!(parse_code(&one(hi(20_001, 100))), Code::TooLarge);
    assert_eq!(parse_code(&one(hi(100, 20_001))), Code::TooLarge);
    assert_eq!(parse_code(&one(hi(20_000, 6_001))), Code::TooLarge);
    assert!(Document::parse(&one(hi(20_000, 6_000))).is_ok());
    // a vector page has no pixel cap
    let v = PageSpec::new(34719, 20_001, 100, 0)
        .set(Entry::rational(282, 2400, 1))
        .set(Entry::rational(283, 2400, 1));
    assert!(Document::parse(&one(v)).is_ok());
}

#[test]
fn whole_file_pixel_total_is_too_large() {
    let hi = || {
        PageSpec::new(4, 20_000, 6_000, 0)
            .set(Entry::rational(282, 2400, 1))
            .set(Entry::rational(283, 2400, 1))
    };
    let ok: Vec<_> = (0..166).map(|_| hi()).collect(); // 19.92 Gpx
    assert!(Document::parse(&build_tiff(&ok).bytes).is_ok());
    let over: Vec<_> = (0..167).map(|_| hi()).collect(); // 20.04 Gpx
    assert_eq!(parse_code(&build_tiff(&over).bytes), Code::TooLarge);
    // 10 000 pages of the largest size with empty strips
    let max: Vec<_> = (0..10_000).map(|_| hi()).collect();
    assert_eq!(parse_code(&build_tiff(&max).bytes), Code::TooLarge);
}

#[test]
fn unreadable_optional_tags_keep_the_page() {
    let p = page(4)
        .add(Entry::bytes(306, 7, b"2000:01:01 00:00:00\0")) // wrong type
        .add(Entry::bytes(37679, 2, b"text")) // wrong type
        .add(Entry::bytes(37681, 7, b"pos"))
        .add(Entry::raw(37686, 7, 1_000_000, [0xFF, 0xFF, 0xFF, 0x0F])); // outside the file
    let bytes = one(p);
    let doc = Document::parse(&bytes).expect("page kept");
    let pg = &doc.pages[0];
    assert!(matches!(pg.date, Tag::Unreadable(_)));
    assert!(matches!(pg.text, Tag::Unreadable(_)));
    assert_eq!(pg.positions, Tag::Present(b"pos"));
    assert!(matches!(pg.marks, Tag::Unreadable(_)));
    assert_eq!(pg.marks.bytes(), None);
}

#[test]
fn optional_tag_twice_is_unreadable() {
    let p = page(4)
        .add(Entry::bytes(306, 2, b"a\0"))
        .add(Entry::bytes(306, 2, b"b\0"));
    let bytes = one(p);
    let doc = Document::parse(&bytes).expect("kept");
    assert!(matches!(doc.pages[0].date, Tag::Unreadable(Reason::Twice)));
}

#[test]
fn readable_optional_tags() {
    let p = page(4)
        .add(Entry::bytes(306, 2, b"2001:02:03 04:05:06\0"))
        .add(Entry::bytes(37679, 7, &[1; 100]))
        .add(Entry::bytes(37686, 7, &[2; 9]));
    let bytes = one(p);
    let doc = Document::parse(&bytes).expect("valid");
    assert_eq!(
        doc.pages[0].date.bytes(),
        Some(&b"2001:02:03 04:05:06\0"[..])
    );
    assert_eq!(doc.pages[0].text.bytes().map(<[u8]>::len), Some(100));
    assert_eq!(doc.pages[0].marks.bytes().map(<[u8]>::len), Some(9));
}

#[test]
fn text_and_marks_over_the_sum_are_unreadable() {
    // page 2 names the 2000 bytes of page 1's marks too: together more than the file holds
    let p1 = page(4).add(Entry::bytes(37686, 7, &[7; 2000]));
    let built = build_tiff(&[p1.clone(), page(4)]);
    let doc = Document::parse(&built.bytes).expect("valid");
    let off = doc.pages[0].marks.bytes().expect("marks").as_ptr() as usize
        - built.bytes.as_ptr() as usize;
    let p2 = page(4).add(Entry::raw(37686, 7, 2000, (off as u32).to_le_bytes()));
    let built = build_tiff(&[p1, p2]);
    let doc = Document::parse(&built.bytes).expect("kept");
    assert!(doc.pages[0].marks.bytes().is_some());
    assert!(matches!(doc.pages[1].marks, Tag::Unreadable(_)));
}

#[test]
fn tag_37680_is_the_first_pages_only() {
    let both = build_tiff(&[
        page(4).add(Entry::bytes(37680, 7, b"first")),
        page(4).add(Entry::bytes(37680, 7, b"second")),
    ]);
    assert_eq!(
        Document::parse(&both.bytes).expect("valid").ole2,
        Tag::Present(b"first")
    );
    let late = build_tiff(&[page(4), page(4).add(Entry::bytes(37680, 7, b"second"))]);
    assert_eq!(
        Document::parse(&late.bytes).expect("valid").ole2,
        Tag::Absent
    );
    let wrong = one(page(4).add(Entry::bytes(37680, 2, b"x")));
    assert!(matches!(
        Document::parse(&wrong).expect("kept").ole2,
        Tag::Unreadable(_)
    ));
}

#[test]
fn tags_not_read_are_not_looked_at() {
    // 330 and 272 with nonsense types, counts and offsets
    let p = page(4)
        .add(Entry::raw(330, 99, 7, [255; 4]))
        .add(Entry::raw(272, 2, u32::MAX, [255; 4]));
    assert!(Document::parse(&one(p)).is_ok());
}

fn two_page_file() -> Vec<u8> {
    build_tiff(&[
        page(34720).add(Entry::bytes(306, 2, b"date\0")),
        page(4).add(Entry::bytes(37679, 7, &[3; 40])),
    ])
    .bytes
}

#[test]
fn a_valid_file_cut_at_every_byte_returns() {
    let b = two_page_file();
    assert!(Document::parse(&b).is_ok());
    // the last IFD ends the file, so a cut file is always refused
    for n in 0..b.len() {
        assert!(Document::parse(&b[..n]).is_err(), "cut at {n} accepted");
    }
}

#[test]
fn every_byte_set_to_0_255_and_plus_one_returns() {
    let b = two_page_file();
    for i in 0..b.len() {
        for v in [0, 255, b[i].wrapping_add(1)] {
            let mut x = b.clone();
            x[i] = v;
            let _ = Document::parse(&x);
        }
    }
}

#[test]
fn every_u32_field_set_to_extremes_returns() {
    let b = two_page_file();
    for i in 0..b.len() - 3 {
        for v in [0u32, u32::MAX, 0x8000_0000, 0x7FFF_FFFF] {
            let mut x = b.clone();
            put_u32(&mut x, i, v);
            let _ = Document::parse(&x);
        }
    }
}

#[test]
fn refusal_text_names_code_and_never_file_text() {
    let r = Document::parse(&one(page(4).set(PageSpec::code(7)))).expect_err("refused");
    assert_eq!(r.code.as_str(), "compression");
    assert_eq!(r.page, Some(1));
    assert_eq!(r.to_string(), format!("compression (page 1): {}", r.detail));
}

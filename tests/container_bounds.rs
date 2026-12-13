//! The container's bounds, one condition at a time: each case isolates one check, at the bound and
//! one past it, and asserts the code, the page and (where the code alone cannot tell) the detail.

mod common;

use common::*;
use mdi_convert::container::{Document, IntTag, MAGIC, PageKind, Reason, Tag};
use mdi_convert::refusal::{Code, Refusal};

const MIB: usize = 1 << 20;

fn page(code: u32) -> PageSpec {
    PageSpec::new(code, 100, 200, 64)
}

fn one(p: PageSpec) -> Vec<u8> {
    build_tiff(&[p]).bytes
}

fn refusal(bytes: &[u8]) -> Refusal {
    match Document::parse(bytes) {
        Ok(_) => panic!("file was accepted"),
        Err(r) => r,
    }
}

/// Asserts a refusal of `code` on page `n` (1-based) whose detail contains `has`.
fn assert_refused(bytes: &[u8], code: Code, n: usize, has: &str) {
    let r = refusal(bytes);
    assert_eq!(r.code, code, "{r}");
    assert_eq!(r.page, Some(n), "{r}");
    assert!(
        r.detail.contains(has),
        "detail {:?} lacks {has:?}",
        r.detail
    );
}

fn accepted(bytes: &[u8]) {
    if let Err(r) = Document::parse(bytes) {
        panic!("refused: {r}");
    }
}

fn dpi(p: PageSpec, n: u32, d: u32) -> PageSpec {
    p.set(Entry::rational(282, n, d))
        .set(Entry::rational(283, n, d))
}

// ---------------------------------------------------------------- A: the page of a refusal

#[test]
fn a_refusal_names_its_page() {
    let bad_278 = page(4).set(Entry::long(278, 199));
    let b = build_tiff(&[page(4), bad_278.clone()]).bytes;
    assert_refused(&b, Code::BadContainer, 2, "tag 278");
    let b = build_tiff(&[bad_278.clone(), page(4)]).bytes;
    assert_refused(&b, Code::BadContainer, 1, "tag 278");
    let b = build_tiff(&[page(4), page(4), page(4).set(PageSpec::code(7))]).bytes;
    assert_refused(&b, Code::Compression, 3, "7");
    assert_eq!(refusal(&b).detail, "7", "the number alone (§7)");
    // the IFD of page 2 is outside the file; the first IFD's next pointer is patched
    let built = build_tiff(&[page(4), page(4)]);
    let mut x = built.bytes.clone();
    let next = built.ifd_offsets[0] + 2 + 12 * 13;
    put_u32(&mut x, next, built.bytes.len() as u32 + 10);
    assert_refused(&x, Code::BadContainer, 2, "outside the file");
    // an IFD of 1001 entries is page 2's
    let mut x = built.bytes.clone();
    put_u16(&mut x, built.ifd_offsets[1], 1001);
    assert_refused(&x, Code::TooLarge, 2, "1001");
    // a loop is found at the page that closes it
    let mut x = built.bytes.clone();
    put_u32(
        &mut x,
        built.ifd_offsets[1] + 2 + 12 * 13,
        built.ifd_offsets[0] as u32,
    );
    assert_refused(&x, Code::BadContainer, 3, "not above");
}

#[test]
fn a_fault_of_the_whole_file_has_no_page() {
    assert_eq!(refusal(b"II*\0\x08\0\0\0").page, None);
    // two pages naming one strip: an overlap of the file
    let built = build_tiff(&[page(4), page(4)]);
    let mut x = built.bytes.clone();
    let at = entry_at(&x, built.ifd_offsets[1], 273) + 8;
    put_u32(&mut x, at, built.strip_offsets[0] as u32);
    let r = refusal(&x);
    assert_eq!((r.code, r.page), (Code::BadContainer, None));
    // the pixel total
    let hi = || dpi(PageSpec::new(4, 20_000, 6_000, 0), 2400, 1);
    let over: Vec<_> = (0..167).map(|_| hi()).collect();
    let r = refusal(&build_tiff(&over).bytes);
    assert_eq!((r.code, r.page), (Code::TooLarge, None));
    let pages: Vec<_> = (0..10_001).map(|_| PageSpec::new(4, 100, 100, 0)).collect();
    let r = refusal(&build_tiff(&pages).bytes);
    assert_eq!((r.code, r.page), (Code::TooLarge, None));
}

#[test]
fn display_names_the_page() {
    let r = Refusal::new(Code::PageSize, "tag 296 = 1, not 2");
    assert_eq!(r.to_string(), "page-size: tag 296 = 1, not 2");
    assert_eq!(
        r.with_page(2).to_string(),
        "page-size (page 2): tag 296 = 1, not 2"
    );
}

// ---------------------------------------------------------------- B: the page side, in whole numbers

#[test]
fn page_side_upper_bound_is_exact_for_a_rational_dpi() {
    // 12920 pixels at 323/5 dpi are exactly 14 400 points
    let wide = |w| dpi(PageSpec::new(4, w, 100, 0), 323, 5);
    let b = one(wide(12_920));
    accepted(&b);
    let doc = Document::parse(&b).expect("valid");
    assert!((doc.pages[0].width_pt - 14_400.0).abs() < 1e-6);
    assert_refused(&one(wide(12_921)), Code::PageSize, 1, "width");
    // the same down the page: 10 000 pixels at 50 dpi
    let tall = |h| dpi(PageSpec::new(4, 100, h, 0), 50, 1);
    accepted(&one(tall(10_000)));
    assert_refused(&one(tall(10_001)), Code::PageSize, 1, "height");
}

#[test]
fn page_side_lower_bound_is_three_points() {
    // at 144 dpi a pixel is half a point: 6 pixels are 3 points
    let wide = |w| dpi(PageSpec::new(4, w, 100, 0), 144, 1);
    accepted(&one(wide(6)));
    assert_refused(&one(wide(5)), Code::PageSize, 1, "width");
    let tall = |h| dpi(PageSpec::new(4, 100, h, 0), 144, 1);
    accepted(&one(tall(6)));
    assert_refused(&one(tall(5)), Code::PageSize, 1, "height");
    // at 2400 dpi 100 pixels are exactly 3 points, 99 are not
    let p = |w| dpi(PageSpec::new(4, w, 100, 0), 2400, 1);
    accepted(&one(p(100)));
    assert_refused(&one(p(99)), Code::PageSize, 1, "width");
}

#[test]
fn resolution_bounds_are_50_and_2400_dpi() {
    accepted(&one(dpi(page(4), 50, 1)));
    accepted(&one(dpi(PageSpec::new(4, 100, 100, 0), 2400, 1)));
    accepted(&one(dpi(page(4), 100, 2)));
    for (n, d) in [(49, 1), (4999, 100), (2401, 1), (240_001, 100)] {
        assert_refused(&one(dpi(page(4), n, d)), Code::PageSize, 1, "dpi");
    }
}

// ---------------------------------------------------------------- C: rows of MDI-FORMAT §1

type Row = (u16, u16, u16);

fn row_page(code: u32, bits: u16, samples: u16, photo: u16) -> PageSpec {
    PageSpec::new(code, 100, 200, 64)
        .set(Entry::shorts(258, &vec![bits; usize::from(samples)]))
        .set(Entry::short(277, samples))
        .set(Entry::short(262, photo))
}

#[test]
fn each_field_of_the_row_is_checked_for_each_kind() {
    let rows: [(u32, &[Row]); 4] = [
        (4, &[(1, 1, 0)]),
        (34718, &[(1, 1, 1)]),
        (34720, &[(8, 3, 2), (8, 1, 1)]),
        (34719, &[(8, 3, 2)]),
    ];
    for (code, valid) in rows {
        for &(b, s, p) in valid {
            accepted(&one(row_page(code, b, s, p)));
            let mut deviations = vec![(16, s, p), (4, s, p), (b, 2, p)];
            deviations.extend((0..4).filter(|&q| q != p).map(|q| (b, s, q)));
            for (b2, s2, p2) in deviations {
                if valid.contains(&(b2, s2, p2)) {
                    continue;
                }
                let bytes = one(row_page(code, b2, s2, p2));
                assert_refused(&bytes, Code::BadContainer, 1, "tags 258, 277, 262");
            }
        }
    }
}

#[test]
fn mixed_258_values_are_refused() {
    let p = page(34720).set(Entry::shorts(258, &[8, 8, 4]));
    assert_refused(&one(p), Code::BadContainer, 1, "tags 258, 277, 262");
}

// ---------------------------------------------------------------- C: types and counts

#[test]
fn a_rational_is_type_5_count_1() {
    let rat = |ty, count, data: Vec<u8>| Entry {
        tag: 282,
        ty,
        count,
        data,
        raw: false,
    };
    let eight = [300u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
    accepted(&one(page(4).set(rat(5, 1, eight.clone()))));
    // type 10 (SRATIONAL) with count 1: only the type is wrong
    assert_refused(
        &one(page(4).set(rat(10, 1, eight.clone()))),
        Code::BadContainer,
        1,
        "tag 282: type 10",
    );
    // type 5 with count 2: only the count is wrong
    let two = [eight.clone(), eight].concat();
    assert_refused(
        &one(page(4).set(rat(5, 2, two))),
        Code::BadContainer,
        1,
        "tag 282: count 2",
    );
}

#[test]
fn an_integer_is_type_3_or_4() {
    let int = |ty, data: &[u8]| Entry {
        tag: 256,
        ty,
        count: 1,
        data: data.to_vec(),
        raw: false,
    };
    accepted(&one(page(4).set(int(3, &[100, 0]))));
    accepted(&one(page(4).set(int(4, &[100, 0, 0, 0]))));
    for ty in [8, 1, 9, 11] {
        assert_refused(
            &one(page(4).set(int(ty, &[100, 0, 0, 0]))),
            Code::BadContainer,
            1,
            &format!("tag 256: type {ty}"),
        );
    }
}

// ---------------------------------------------------------------- C: caps of the whole file

/// A file of one picture page whose strip is `len` bytes at the end of the file.
fn file_with_strip(len: usize) -> Vec<u8> {
    let built = build_tiff(&[PageSpec::new(4, 100, 100, 0)]);
    let mut b = built.bytes;
    let end = b.len();
    let ifd = built.ifd_offsets[0];
    let at = entry_at(&b, ifd, 273) + 8;
    put_u32(&mut b, at, end as u32);
    let at = entry_at(&b, ifd, 279) + 8;
    put_u32(&mut b, at, len as u32);
    b.resize(end + len, 0);
    b
}

#[test]
fn a_picture_strip_is_capped_at_256_mib() {
    let mut b = file_with_strip(256 * MIB);
    accepted(&b);
    let ifd = build_tiff(&[PageSpec::new(4, 100, 100, 0)]).ifd_offsets[0];
    let at = entry_at(&b, ifd, 279) + 8;
    put_u32(&mut b, at, 256 * MIB as u32 + 1);
    b.push(0);
    assert_refused(&b, Code::TooLarge, 1, "strip bytes");
}

#[test]
fn input_is_capped_at_2_gib() {
    let gib2 = 2usize << 30;
    let mut v = vec![0u8; gib2 + 1];
    v[..4].copy_from_slice(&MAGIC);
    let r = refusal(&v);
    assert_eq!((r.code, r.page), (Code::TooLarge, None));
    v.truncate(gib2);
    // at the cap the file is read: it has no IFD, which is another refusal
    assert_eq!(refusal(&v).code, Code::BadContainer);
}

#[test]
fn picture_pixels_of_the_file_are_capped_at_20_giga() {
    let hi = |h| dpi(PageSpec::new(4, 20_000, h, 0), 2400, 1);
    let mut pages: Vec<_> = (0..166).map(|_| hi(6_000)).collect(); // 19.92 Gpx
    pages.push(hi(4_000)); // exactly 20 000 000 000
    accepted(&build_tiff(&pages).bytes);
    // one more page of 9 pixels (3 x 3 at 50 dpi is 4.32 points)
    pages.push(dpi(PageSpec::new(4, 3, 3, 0), 50, 1));
    let r = refusal(&build_tiff(&pages).bytes);
    assert_eq!((r.code, r.page), (Code::TooLarge, None));
}

#[test]
fn vector_pages_are_not_picture_pixels() {
    // 400 000 x 400 000 pixels at 2400 dpi is 12 000 points a side: 1.6e11 pixels if they counted
    let v = dpi(PageSpec::new(34719, 400_000, 400_000, 0), 2400, 1);
    let b = one(v);
    accepted(&b);
    assert_eq!(
        Document::parse(&b).expect("valid").pages[0].kind,
        PageKind::Vector
    );
}

// ---------------------------------------------------------------- C: ranges

#[test]
fn a_strip_over_the_next_ifd_field_is_an_overlap() {
    let built = build_tiff(&[page(4), page(4)]);
    let (i0, i1) = (built.ifd_offsets[0], built.ifd_offsets[1]);
    let next_field = i0 + 2 + 12 * 13;
    let mut x = built.bytes.clone();
    let at = entry_at(&x, i1, 273) + 8;
    put_u32(&mut x, at, next_field as u32);
    let at = entry_at(&x, i1, 279) + 8;
    put_u32(&mut x, at, 4);
    let r = refusal(&x);
    assert_eq!(r.code, Code::BadContainer);
    assert!(r.detail.contains("overlaps"), "{r}");
}

#[test]
fn an_empty_strip_may_lie_inside_another_range() {
    let built = build_tiff(&[page(4), page(4)]);
    let mut x = built.bytes.clone();
    let i1 = built.ifd_offsets[1];
    let at = entry_at(&x, i1, 273) + 8;
    put_u32(&mut x, at, built.strip_offsets[0] as u32 + 10);
    let at = entry_at(&x, i1, 279) + 8;
    put_u32(&mut x, at, 0);
    accepted(&x);
}

// ---------------------------------------------------------------- C: the text and marks tags

/// A one-page file with `tag` (type 7) of `size` zero bytes at the end of the file.
fn file_with_tail_tag(tag: u16, size: usize) -> Vec<u8> {
    let built = build_tiff(&[page(4).add(Entry::raw(tag, 7, size as u32, [0; 4]))]);
    let mut b = built.bytes;
    let end = b.len();
    let at = entry_at(&b, built.ifd_offsets[0], tag) + 8;
    put_u32(&mut b, at, end as u32);
    b.resize(end + size, 0);
    b
}

fn tag_of<'a>(doc: &Document<'a>, page: usize, tag: u16) -> Tag<'a> {
    let p = &doc.pages[page];
    match tag {
        37679 => p.text,
        37681 => p.positions,
        _ => p.marks,
    }
}

#[test]
fn each_text_tag_has_its_own_cap() {
    for (tag, cap) in [(37679u16, 16 * MIB), (37681, 16 * MIB), (37686, 7 * MIB)] {
        let b = file_with_tail_tag(tag, cap);
        let doc = Document::parse(&b).expect("valid");
        assert_eq!(
            tag_of(&doc, 0, tag).bytes().map(<[u8]>::len),
            Some(cap),
            "tag {tag} at its cap"
        );
        let b = file_with_tail_tag(tag, cap + 1);
        let doc = Document::parse(&b).expect("kept");
        assert_eq!(
            tag_of(&doc, 0, tag),
            Tag::Unreadable(Reason::OverCap),
            "tag {tag} one past"
        );
    }
}

#[test]
fn each_text_tag_is_charged_to_the_sum() {
    for tag in [37679u16, 37681, 37686] {
        // page 2 names the 2000 bytes of page 1 too: together more than the file holds
        let p1 = page(4).add(Entry::bytes(tag, 7, &[7; 2000]));
        let built = build_tiff(&[p1.clone(), page(4)]);
        let doc = Document::parse(&built.bytes).expect("valid");
        let first = tag_of(&doc, 0, tag).bytes().expect("present");
        let off = first.as_ptr() as usize - built.bytes.as_ptr() as usize;
        let p2 = page(4).add(Entry::raw(tag, 7, 2000, (off as u32).to_le_bytes()));
        let built = build_tiff(&[p1, p2]);
        let doc = Document::parse(&built.bytes).expect("kept");
        assert!(tag_of(&doc, 0, tag).bytes().is_some(), "tag {tag}");
        assert_eq!(
            tag_of(&doc, 1, tag),
            Tag::Unreadable(Reason::OverSum),
            "tag {tag}"
        );
    }
}

// ---------------------------------------------------------------- D to H

#[test]
fn an_unknown_code_is_compression_whatever_else_is_wrong() {
    // code 5 in the form it has in a TIFF: two strips
    let two_strips = Entry {
        tag: 273,
        ty: 4,
        count: 2,
        data: vec![0; 8],
        raw: false,
    };
    let p = page(4).set(PageSpec::code(5)).set(two_strips);
    assert_refused(&one(p), Code::Compression, 1, "5");
    // code 7 with four samples
    let p = page(4)
        .set(PageSpec::code(7))
        .set(Entry::shorts(258, &[8, 8, 8, 8]))
        .set(Entry::short(277, 4));
    assert_refused(&one(p), Code::Compression, 1, "7");
    // a missing tag too
    let p = page(4)
        .set(PageSpec::code(7))
        .remove(256)
        .add(Entry::omit(256));
    assert_refused(&one(p), Code::Compression, 1, "7");
    // but 259 itself missing, twice or of the wrong type is bad-container
    let p = page(4).remove(259).add(Entry::omit(259));
    assert_refused(&one(p), Code::BadContainer, 1, "tag 259 missing");
    assert_refused(
        &one(page(4).add(Entry::short(259, 4))),
        Code::BadContainer,
        1,
        "tag 259 twice",
    );
}

#[test]
fn details_name_the_true_cause() {
    // 282 right in type and count, its value outside the file
    let p = page(4).set(Entry::raw(282, 5, 1, [0xF0, 0xFF, 0xFF, 0x7F]));
    assert_refused(
        &one(p),
        Code::BadContainer,
        1,
        "tag 282: value of 8 bytes at 2147483632 outside the file",
    );
    // 277 out of range on a page with a right 258
    for e in [
        Entry::short(277, 4),
        Entry::short(277, 0),
        Entry::long(277, 70_000),
    ] {
        let v = u32::from_le_bytes([
            e.data[0],
            e.data[1],
            e.data.get(2).copied().unwrap_or(0),
            e.data.get(3).copied().unwrap_or(0),
        ]);
        assert_refused(
            &one(page(4).set(e)),
            Code::BadContainer,
            1,
            &format!("tag 277 = {v}"),
        );
    }
    // 258 with the wrong number of values names 277's value
    let p = page(34720).set(Entry::shorts(258, &[8, 8]));
    assert_refused(
        &one(p),
        Code::BadContainer,
        1,
        "tag 258: count 2, 3 wanted (tag 277 = 3)",
    );
}

#[test]
fn tags_266_and_293_are_kept_not_judged() {
    let b = one(page(4));
    let doc = Document::parse(&b).expect("valid");
    assert_eq!(doc.pages[0].fill_order, IntTag::Absent);
    assert_eq!(doc.pages[0].g4_options, IntTag::Absent);
    let p = page(4).add(Entry::short(266, 2)).add(Entry::long(293, 4));
    let b = one(p);
    let doc = Document::parse(&b).expect("valid");
    assert_eq!(doc.pages[0].fill_order, IntTag::Present(2));
    assert_eq!(doc.pages[0].g4_options, IntTag::Present(4));
    let p = page(4)
        .add(Entry::short(266, 1))
        .add(Entry::short(266, 1))
        .add(Entry::bytes(293, 2, b"a\0"));
    let b = one(p);
    let doc = Document::parse(&b).expect("kept");
    assert_eq!(doc.pages[0].fill_order, IntTag::Unreadable("twice"));
    assert_eq!(doc.pages[0].g4_options, IntTag::Unreadable("type"));
    let p = page(4).add(Entry::shorts(266, &[1, 1]));
    let b = one(p);
    let doc = Document::parse(&b).expect("kept");
    assert_eq!(doc.pages[0].fill_order, IntTag::Unreadable("count"));
}

#[test]
fn an_ifd_over_the_header_is_bad_container() {
    let mut b = one(page(4));
    put_u32(&mut b, 4, 1);
    assert_refused(&b, Code::BadContainer, 1, "over the header");
}

// ---------------------------------------------------------------- I: Debug holds no file text

#[test]
fn debug_of_a_document_holds_lengths_not_text() {
    let mut p = page(4)
        .add(Entry::bytes(306, 2, b"SECRETDATE\0"))
        .add(Entry::bytes(37679, 7, b"SECRETTEXT"))
        .add(Entry::bytes(37681, 7, b"SECRETPOS"))
        .add(Entry::bytes(37686, 7, b"SECRETMARKS"))
        .add(Entry::bytes(37680, 7, b"SECRETOLE2"));
    p.strip = b"SECRETSTRIP".to_vec();
    let bytes = one(p);
    let doc = Document::parse(&bytes).expect("valid");
    for shown in [
        format!("{doc:?}"),
        format!("{:?}", doc.pages[0]),
        format!("{:?}", doc.pages[0].text),
    ] {
        assert!(!shown.contains("SECRET"), "{shown}");
        assert!(!shown.contains("83, 69, 67"), "{shown}");
    }
    let shown = format!("{doc:?}");
    assert!(shown.contains("Present(10 bytes)"), "{shown}");
    assert!(shown.contains("Absent") || shown.contains("fill_order"));
}

#[test]
fn debug_of_an_ole2_file_holds_no_names_or_bytes() {
    use mdi_convert::ole2::Ole2;
    let c = build_cfb(&[("SECRETNAME", b"SECRETBYTES".to_vec())]);
    let o = Ole2::open(&c.bytes).expect("opens");
    let mut shown = format!("{o:?}");
    shown.push_str(&format!("{:?}", o.streams()));
    assert!(!shown.contains("SECRET"), "{shown}");
    assert!(!shown.contains("83, 0, 69"), "{shown}");
    assert!(!shown.contains("83, 69"), "{shown}");
    assert!(shown.contains("Stream"), "{shown}");
}

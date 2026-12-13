//! The fix round of the EMF reader (review-emf-code F1 to F7): each test fails on the code before
//! its fix. No real data.

mod common;
mod enc;

use enc::emf::*;
use mdi_convert::emf::{Record, Why};

/// The kinds of the unsupported records of `recs`, with their reasons.
fn skipped<'a>(recs: &'a [Record<'a>]) -> Vec<(u32, Why)> {
    recs.iter()
        .filter_map(|r| match r {
            Record::Unsupported(u) => Some((u.kind, u.why)),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- F1

#[test]
fn f1_lineto_in_a_path_is_charged_to_the_path_cap() {
    // 70,000 LINETO in one path: the first 65,536 are taken, the rest are unsupported.
    let mut body = bare(59);
    body.extend(pair(54, 1, 1).repeat(70_000));
    body.extend(bare(60));
    body.extend(boxed(62, BOX));
    let e = emf_body(32, &body, 70_003);
    let recs = walk(&e).expect("walks");
    let s = skipped(&recs);
    assert_eq!(s.len(), 70_000 - 65_536);
    assert!(
        s.iter()
            .all(|&(k, w)| k == 54 && w == Why::Limit("points of a path"))
    );
    // Record 0 is the BEGINPATH: the 65,537th LINETO is record 65,537 of the body.
    assert!(matches!(recs[65_536], Record::LineTo(_)));
    assert!(matches!(recs[65_537], Record::Unsupported(_)));
}

#[test]
fn f1_lineto_on_a_page_is_charged_to_the_page_cap() {
    let n = 1_000_001;
    let e = emf_body(32, &pair(54, 1, 1).repeat(n), n);
    let recs = walk(&e).expect("a skip, not a refusal");
    assert_eq!(skipped(&recs), [(54, Why::Limit("points of a page"))]);
    assert!(matches!(recs[n - 1], Record::Unsupported(_)));
}

#[test]
fn f1_moveto_rectangle_and_ellipse_are_charged() {
    // MOVETOEX one point; RECTANGLE five; ELLIPSE thirteen: 65,536 points fill a path exactly.
    let fill = |one: Vec<u8>, per: usize| {
        let take = 65_536 / per;
        let mut body = bare(59);
        body.extend(one.repeat(take + 1));
        let e = emf_body(32, &body, take + 2);
        skipped(&walk(&e).expect("walks"))
    };
    assert_eq!(
        fill(pair(27, 1, 1), 1),
        [(27, Why::Limit("points of a path"))]
    );
    assert_eq!(
        fill(boxed(43, BOX), 5),
        [(43, Why::Limit("points of a path"))]
    );
    assert_eq!(
        fill(boxed(42, BOX), 13),
        [(42, Why::Limit("points of a path"))]
    );
}

#[test]
fn f1_text_in_a_path_is_charged_by_its_units_and_outside_it_is_not() {
    let big = vec![0x41u16; 65_536];
    let one = [0x41u16];
    for text in [
        (text_out(&big, None, 0), text_out(&one, None, 0), 84),
        (
            small_text_wide(&big, false),
            small_text_wide(&one, false),
            108,
        ),
    ] {
        let (a, b, kind) = text;
        let mut body = bare(59);
        body.extend(a.clone());
        body.extend(b.clone());
        let e = emf_body(32, &body, 3);
        let recs = walk(&e).expect("walks");
        assert_eq!(skipped(&recs), [(kind, Why::Limit("points of a path"))]);
        // Outside a bracket the units are not points.
        let mut body = a;
        body.extend(b);
        let e = emf_body(32, &body, 2);
        assert!(skipped(&walk(&e).expect("walks")).is_empty());
    }
}

// ---------------------------------------------------------------- F2

#[test]
fn f2_a_text_past_the_page_dx_cap_is_unsupported_and_takes_no_dx_back() {
    // A text over the page's Dx cap is skipped, and a text without Dx after it is still taken.
    let dx = vec![1i32; 65_536];
    let units = vec![0x41u16; 65_536];
    let one = text_out(&[0x41], None, 0);
    // 15 x 65,536 = 983,040 units fit under 1,000,000; the 16th does not.
    let mut body = text_out(&units, Some(&dx), 0).repeat(16);
    body.extend(one);
    let e = emf_body(32, &body, 17);
    let recs = walk(&e).expect("skips, not a refusal");
    assert_eq!(skipped(&recs), [(84, Why::Limit("Dx units of a page"))]);
    assert!(matches!(recs[recs.len() - 1], Record::ExtTextOutW(_)));
}

#[test]
fn r1_a_text_skipped_at_the_path_cap_gives_its_dx_back() {
    // 15 x 65,536 = 983,040 Dx units; then a path of 65,536 points; then a text of 16,960 units
    // (the page cap's 1,000,000 less 983,040) skipped as "points of a path": its Dx units go back, so
    // the same text after the path is taken.
    let big = text_out(&vec![0x41u16; 65_536], Some(&vec![1i32; 65_536]), 0).repeat(15);
    let small = text_out(&vec![0x41u16; 16_960], Some(&vec![1i32; 16_960]), 0);
    let mut body = big;
    body.extend(bare(59));
    body.extend(pair(54, 1, 1).repeat(65_536));
    body.extend(small.clone());
    body.extend(bare(60));
    body.extend(boxed(62, BOX));
    body.extend(small);
    let e = emf_body(32, &body, 15 + 1 + 65_536 + 1 + 1 + 1 + 1);
    let recs = walk(&e).expect("walks");
    assert_eq!(skipped(&recs), [(84, Why::Limit("points of a path"))]);
    assert!(matches!(recs[recs.len() - 1], Record::ExtTextOutW(_)));
}

// ---------------------------------------------------------------- F5, F6

fn pen_of(r: Vec<u8>) -> mdi_convert::emf::ExtPen<'static> {
    // The EMF lives for the test; leaking it keeps the borrow simple.
    let e: &'static [u8] = Box::leak(emf_of(&[r]).into_boxed_slice());
    let recs: &'static [Record<'static>] = Box::leak(walk(e).expect("walks").into_boxed_slice());
    let Record::ExtCreatePen(_, p) = recs[0] else {
        panic!("{:?}", recs[0]);
    };
    p
}

#[test]
fn f5_a_pen_keeps_the_offsets_and_sizes_of_its_bitmap() {
    use mdi_convert::emf::BitmapParts;
    // As Windows writes a pen without a bitmap: both offsets at the end of the record, both sizes 0.
    let none = pen_of(ext_pen(3, 5, &[1]));
    assert_eq!(
        none.bitmap_parts,
        BitmapParts {
            off_info: 60,
            info_bytes: 0,
            off_bits: 60,
            bits_bytes: 0
        }
    );
}

#[test]
fn r5_a_pen_with_windows_offsets_and_no_sizes_is_not_a_bitmap_pen() {
    // 13,399 of 13,399 pens of the real files have offsets of 56 + 4 n and sizes 0.
    for dashes in [&[][..], &[1, 2], &[1, 2, 3, 4], &[1, 2, 3, 4, 5, 6]] {
        let end = 56 + 4 * dashes.len() as u32;
        let mut r = ext_pen(3, 5, dashes);
        assert_eq!((get32(&r, 12), get32(&r, 20)), (end, end));
        assert_eq!((get32(&r, 16), get32(&r, 24)), (0, 0));
        assert!(!pen_of(r.clone()).bitmap);
        // The same with the offsets 0, and with any offset: the sizes decide.
        for off in [0, 8, 64, 4000] {
            put32(&mut r, 12, off);
            put32(&mut r, 20, off);
            assert!(!pen_of(r.clone()).bitmap, "{off}");
        }
    }
}

#[test]
fn r4_a_pen_whose_info_size_is_past_its_record_is_refused() {
    // The review's probe: 60 bytes, cbBmi 1000, cbBits 4, offsets 0.
    let mut r = ext_pen(3, 5, &[1]);
    assert_eq!(r.len(), 60);
    put32(&mut r, 12, 0);
    put32(&mut r, 20, 0);
    put32(&mut r, 16, 1000);
    put32(&mut r, 24, 4);
    let e = emf_of(&[r]);
    let recs = walk(&e).expect("skips, not a refusal");
    assert_eq!(skipped(&recs), [(95, Why::Size)]);
}

#[test]
fn f6_a_pen_of_over_16_dash_entries_is_kept_and_flagged_solid() {
    for (n, solid) in [
        (0usize, false),
        (1, false),
        (16, false),
        (17, true),
        (200, true),
    ] {
        let p = pen_of(ext_pen(3, 7, &vec![4; n]));
        assert_eq!((p.dashes.iter().count(), p.solid_dash), (n, solid), "{n}");
    }
}

// ---------------------------------------------------------------- F7

#[test]
fn f7_an_empty_description_still_has_an_offset_of_108_or_more() {
    use mdi_convert::emf::Reader;
    use mdi_convert::refusal::Code;
    let head = |off: u32, pf_off: u32| {
        let mut e = emf_of(&[bare(28)]);
        put32(&mut e, at::OFF_DESCRIPTION, off);
        put32(&mut e, at::OFF_PIXEL_FORMAT, pf_off);
        Reader::new().records(&e).map(|_| ()).map_err(|r| r.code)
    };
    assert_eq!(head(0, 0), Err(Code::NotEmf));
    assert_eq!(head(100, 0), Err(Code::NotEmf));
    // Past the header (132 bytes): strict.py's `od + 2 nd > hs`.
    assert_eq!(head(133, 0), Err(Code::NotEmf));
    assert_eq!(head(108, 0), Ok(()));
    assert_eq!(head(132, 0), Ok(()));
    // An absent pixel format keeps its offset unread.
    assert_eq!(head(108, 7), Ok(()));
}

// ---------------------------------------------------------------- media (not run by default)

/// `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test emf_fixes -- --ignored --nocapture`:
/// the two header bytes of every vector page's zlib stream, counted (counts only, no names). Every
/// page has `78 01`, as `media_emf` holds; an unset variable, a file not read or parsed, or no page
/// is a failure.
#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn media_zlib_header_forms() {
    use mdi_convert::container::{Document, PageKind};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Read;
    use std::path::Path;
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    fn files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(read) = fs::read_dir(dir) else { return };
        for e in read.flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                files(&e.path(), out);
            } else if t.is_file() {
                out.push(e.path());
            }
        }
    }
    let mut all = Vec::new();
    files(Path::new(&root), &mut all);
    let is_mdi = |p: &Path| {
        let mut four = [0u8; 4];
        fs::File::open(p)
            .and_then(|mut f| f.read_exact(&mut four))
            .is_ok()
            && four == *b"EP*\0"
    };
    let mut forms: BTreeMap<String, u64> = BTreeMap::new();
    let (mut unreadable, mut unparsed, mut pages) = (0u64, 0u64, 0u64);
    for p in all.iter().filter(|p| is_mdi(p)) {
        let Ok(data) = fs::read(p) else {
            unreadable += 1;
            continue;
        };
        let Ok(doc) = Document::parse(&data) else {
            unparsed += 1;
            continue;
        };
        for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
            pages += 1;
            let form = match page.strip.get(28..30) {
                Some(h) => format!("{:02x} {:02x}", h[0], h[1]),
                None => "short".to_string(),
            };
            *forms.entry(form).or_default() += 1;
        }
    }
    println!(
        "zlib header forms {forms:?}, pages {pages}, unreadable {unreadable}, not parsed {unparsed}"
    );
    assert!(pages > 0, "no vector page under MDI_TEST_MEDIA");
    assert_eq!(
        (unreadable, unparsed),
        (0, 0),
        "MDI files not read or parsed"
    );
    assert_eq!(
        forms,
        BTreeMap::from([("78 01".to_string(), pages)]),
        "a zlib header form other than 78 01"
    );
}

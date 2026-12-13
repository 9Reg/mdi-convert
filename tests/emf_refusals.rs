//! Vector pages (code 34719): every refusal of spec 0001 §7 that the EMF reader raises, each with its
//! code and a detail that names the field and the value met; and the totals of §8 (records,
//! points, Dx units, region boxes; inflated bytes), each at its cap and one past it. One fault at a
//! time: a good strip or EMF is built, one field is broken. No real data.

mod common;
mod enc;

use enc::emf::zlib_seen as zlib;
use enc::emf::*;
use mdi_convert::emf::{Reader, Record, Strip, Why};
use mdi_convert::limits;
use mdi_convert::refusal::{Code, Refusal};

const MIB: u32 = 1 << 20;

/// The refusal in `r`: its `code`, and every one of `parts` in its detail.
#[track_caller]
fn expect<T: std::fmt::Debug>(r: Result<T, Refusal>, code: Code, parts: &[&str]) {
    let Err(e) = r else {
        panic!("not refused, wanted {code:?} {parts:?}: {r:?}");
    };
    assert_eq!(e.code, code, "{e:?}");
    for p in parts {
        assert!(e.detail.contains(p), "detail {:?} lacks {p:?}", e.detail);
    }
}

fn inflate(strip: &[u8]) -> Result<Strip, Refusal> {
    Reader::new().inflate_strip(strip)
}

/// The refusal of the EMF's header check, if any.
fn head(emf: &[u8]) -> Result<(), Refusal> {
    Reader::new().records(emf).map(|_| ())
}

fn good() -> Vec<u8> {
    emf_of(&[bare(28)])
}

// ---------------------------------------------------------------- strip-header

#[test]
fn a_strip_under_28_bytes_is_strip_header() {
    let s = strip(&good());
    for n in [0, 1, 27] {
        expect(
            inflate(&s[..n]),
            Code::StripHeader,
            &[&format!("strip of {n} bytes"), "28"],
        );
    }
}

#[test]
fn each_constant_field_is_checked_and_named() {
    // Fields 1, 2, 6, 7: 2, 123, 0xFFFFFFFF, 0.
    let e = good();
    for (i, want, bad) in [
        (0, "0x2", 3u32),
        (1, "0x7b", 124),
        (5, "0xffffffff", 0),
        (6, "0x0", 1),
    ] {
        let mut f = fields(e.len() as u32);
        f[i] = bad;
        expect(
            inflate(&strip_fields(f, &zlib(&e))),
            Code::StripHeader,
            &[&format!("field {}", i + 1), &format!("{bad:#x}"), want],
        );
    }
}

#[test]
fn field_4_is_1_or_3() {
    let e = good();
    for ok in [1, 3] {
        let mut f = fields(e.len() as u32);
        f[3] = ok;
        let s = inflate(&strip_fields(f, &zlib(&e))).expect("taken");
        assert_eq!(s.header().flags, ok);
    }
    // 5, 6 and 0x8000_0003 are 1 or 3 with another bit set: still not taken.
    for bad in [0, 2, 4, 5, 6, 7, 0x8000_0003, u32::MAX] {
        let mut f = fields(e.len() as u32);
        f[3] = bad;
        expect(
            inflate(&strip_fields(f, &zlib(&e))),
            Code::StripHeader,
            &["field 4", &format!("= {bad}")],
        );
    }
}

#[test]
fn field_5_is_0_90_180_or_270() {
    let e = good();
    for ok in [0u32, 90, 180, 270] {
        let mut f = fields(e.len() as u32);
        f[4] = ok;
        let s = inflate(&strip_fields(f, &zlib(&e))).expect("taken");
        assert_eq!(u32::from(s.header().turn.degrees()), ok);
    }
    for bad in [1, 45, 89, 91, 360, 450, u32::MAX] {
        let mut f = fields(e.len() as u32);
        f[4] = bad;
        expect(
            inflate(&strip_fields(f, &zlib(&e))),
            Code::StripHeader,
            &["field 5", &format!("= {bad}")],
        );
    }
}

// ---------------------------------------------------------------- too-large, the strip

#[test]
fn field_3_is_held_to_256_mib_a_page() {
    let cap = limits::MAX_EMF_BYTES as u32;
    assert_eq!(cap, 256 * MIB);
    // At the cap the strip is read on: the one byte inflated is not 256 MiB, so zlib, with no
    // allocation to the header's word.
    let mut f = fields(cap);
    expect(
        inflate(&strip_fields(f, &zlib(b"x"))),
        Code::Zlib,
        &["1 bytes", "field 3 is 268435456"],
    );
    f[2] = cap + 1;
    expect(
        inflate(&strip_fields(f, &zlib(b"x"))),
        Code::TooLarge,
        &["268435457", "268435456"],
    );
    f[2] = u32::MAX;
    expect(
        inflate(&strip_fields(f, &[])),
        Code::TooLarge,
        &["4294967295"],
    );
}

#[test]
fn the_inflated_bytes_of_a_file_are_held_to_4_gib() {
    let cap = limits::MAX_EMF_BYTES as u32;
    assert_eq!(16 * u64::from(cap), limits::MAX_FILE_EMF_BYTES);
    let mut reader = Reader::new();
    let s = strip_fields(fields(cap), &zlib(b"x"));
    // Sixteen pages of 256 MiB are 4 GiB: each is charged and none refused for the total (the
    // stream is one byte, so they fail as zlib, after the charge).
    for _ in 0..16 {
        let r = reader.inflate_strip(&s);
        assert_eq!(r.expect_err("a short stream").code, Code::Zlib);
    }
    // One more byte is past it.
    let one = strip_fields(fields(1), &zlib(b"x"));
    let r = reader.inflate_strip(&one);
    expect(r, Code::TooLarge, &["file", "4294967297", "4294967296"]);
    // A fresh reader has nothing charged.
    Reader::new().inflate_strip(&one).expect("a page of 1 byte");
}

// ---------------------------------------------------------------- zlib

#[test]
fn a_stream_that_is_not_zlib_is_zlib() {
    let f = |packed: &[u8]| strip_fields(fields(100), packed);
    expect(inflate(&f(&[])), Code::Zlib, &["cut short", "of 100"]);
    expect(
        inflate(&f(&[0x78, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF])),
        Code::Zlib,
        &["stream fails after 0 bytes"],
    );
    // Not the header seen: named (F3).
    expect(inflate(&f(&[0xFF; 20])), Code::Zlib, &["header ff ff"]);
    // A good stream with a byte changed in its body fails its checksum or its blocks.
    let e = good();
    let mut z = zlib(&e);
    let at = z.len() - 2;
    z[at] ^= 0x55;
    expect(
        inflate(&strip_fields(fields(e.len() as u32), &z)),
        Code::Zlib,
        &["stream"],
    );
}

#[test]
fn a_stream_cut_short_is_zlib_and_says_how_far() {
    let e = emf_n(&bare(28), 200);
    let z = zlib(&e);
    let cut = &z[..z.len() / 2];
    expect(
        inflate(&strip_fields(fields(e.len() as u32), cut)),
        Code::Zlib,
        &["cut short after", &format!("of {}", e.len())],
    );
}

#[test]
fn a_stream_shorter_than_field_3_is_zlib() {
    let e = good();
    let n = e.len() as u32;
    expect(
        inflate(&strip_fields(fields(n + 7), &zlib(&e))),
        Code::Zlib,
        &[
            &format!("gives {n} bytes"),
            &format!("field 3 is {}", n + 7),
        ],
    );
}

#[test]
fn a_stream_longer_than_field_3_is_zlib() {
    let e = good();
    let n = e.len() as u32;
    // One byte too many: the buffer of field 3 + 1 holds the whole stream, which then ends.
    expect(
        inflate(&strip_fields(fields(n - 1), &zlib(&e))),
        Code::Zlib,
        &[
            &format!("gives {n} bytes"),
            &format!("field 3 is {}", n - 1),
        ],
    );
    // More than one too many: the output stops at field 3 + 1 and the stream is not ended.
    expect(
        inflate(&strip_fields(fields(n - 2), &zlib(&e))),
        Code::Zlib,
        &[&format!("over {} bytes", n - 2), "field 3"],
    );
    // Field 3 of 0: the stream gives more than nothing.
    expect(
        inflate(&strip_fields(fields(0), &zlib(&e))),
        Code::Zlib,
        &["over 0 bytes"],
    );
}

#[test]
fn bytes_after_the_stream_are_zlib() {
    let e = good();
    for extra in [1usize, 4, 100] {
        let mut z = zlib(&e);
        z.extend(vec![0u8; extra]);
        expect(
            inflate(&strip_fields(fields(e.len() as u32), &z)),
            Code::Zlib,
            &[&format!("{extra} bytes after the stream")],
        );
    }
}

#[test]
fn only_the_zlib_header_seen_is_taken() {
    // 78 01 (levels 0 and 1) is the one form MDI-FORMAT §2 and §5 record; 78 9c and 78 da (levels
    // 6 and 9), though they inflate the same bytes, are forms never seen: refused with the value.
    let e = good();
    for (level, header) in [
        (0u32, None),
        (1, None),
        (6, Some("78 9c")),
        (9, Some("78 da")),
    ] {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(level));
        std::io::Write::write_all(&mut enc, &e).expect("in memory");
        let z = enc.finish().expect("in memory");
        let r = inflate(&strip_fields(fields(e.len() as u32), &z));
        match header {
            None => assert_eq!(r.expect("inflates").emf(), &e[..]),
            Some(h) => expect(r, Code::Zlib, &[h, "not 78 01"]),
        }
    }
}

// ---------------------------------------------------------------- not-emf, the header

#[test]
fn a_stream_without_a_header_is_not_emf() {
    for n in [0usize, 1, 7] {
        expect(
            head(&vec![0; n]),
            Code::NotEmf,
            &[&format!("stream of {n} bytes"), "no header"],
        );
    }
}

#[test]
fn the_first_record_must_be_the_header() {
    let mut e = good();
    put32(&mut e, 0, 2);
    expect(head(&e), Code::NotEmf, &["first record type 2", "HEADER"]);
    put32(&mut e, 0, 0);
    expect(head(&e), Code::NotEmf, &["first record type 0"]);
}

#[test]
fn the_header_size_is_108_or_more_inside_the_stream_and_a_multiple_of_4() {
    let e = good();
    let len = e.len();
    for size in [0u32, 8, 104, 107, 110, 133, len as u32 + 4, u32::MAX] {
        let mut b = e.clone();
        put32(&mut b, at::SIZE, size);
        expect(
            head(&b),
            Code::NotEmf,
            &[&format!("header size {size}"), &format!("{len} bytes")],
        );
    }
    // 108 (the least) is taken; so is the header of 132.
    let mut b = e.clone();
    put32(&mut b, at::SIZE, 108);
    assert!(head(&b).is_ok());
    assert!(head(&e).is_ok());
}

#[test]
fn the_signature_is_checked() {
    let mut e = good();
    put32(&mut e, at::SIGNATURE, 0x464D_4521);
    expect(head(&e), Code::NotEmf, &["signature", "0x464d4521"]);
    put32(&mut e, at::SIGNATURE, 0);
    expect(head(&e), Code::NotEmf, &["signature 0x00000000"]);
}

#[test]
fn n_bytes_is_the_streams_length() {
    let e = good();
    let n = e.len() as u32;
    for bad in [0, n - 1, n + 1, u32::MAX] {
        let mut b = e.clone();
        put32(&mut b, at::N_BYTES, bad);
        expect(
            head(&b),
            Code::NotEmf,
            &[&format!("nBytes {bad}"), &format!("{n} bytes")],
        );
    }
}

#[test]
fn the_description_and_pixel_format_lie_inside_the_header() {
    // (what, count at, offset at, bytes a unit)
    for (what, n_at, off_at, unit) in [
        ("description", at::N_DESCRIPTION, at::OFF_DESCRIPTION, 2u32),
        ("pixel format", at::CB_PIXEL_FORMAT, at::OFF_PIXEL_FORMAT, 1),
    ] {
        let e = good();
        // Exactly up to the header's end (132): 12 units of 2 bytes, 24 of 1 from 108.
        let fit = 24 / unit;
        let mut b = e.clone();
        put32(&mut b, n_at, fit);
        put32(&mut b, off_at, 108);
        assert!(head(&b).is_ok(), "{what} at the end of the header");
        // One unit more, or an offset inside the fixed part, or past the header.
        for (n, off) in [
            (fit + 1, 108u32),
            (1, 100),
            (1, 107),
            (1, 0),
            (1, 132),
            (u32::MAX, 108),
        ] {
            let mut b = e.clone();
            put32(&mut b, n_at, n);
            put32(&mut b, off_at, off);
            expect(
                head(&b),
                Code::NotEmf,
                &[what, &format!("of {n} at {off}"), "132 bytes"],
            );
        }
        // None: the pixel format's offset is not read; the description's is (`strict.py`).
        let mut b = e.clone();
        put32(&mut b, off_at, 7);
        if what == "description" {
            expect(head(&b), Code::NotEmf, &[what, "of 0 at 7"]);
        } else {
            assert!(head(&b).is_ok());
        }
    }
}

// ---------------------------------------------------------------- not-emf, the walk

fn walk_err(emf: &[u8]) -> Refusal {
    walk(emf).expect_err("refused")
}

#[test]
fn a_stream_with_no_eof_is_not_emf() {
    let raw = fix_n_bytes(Emf::of(&[bare(28), bare(33)]).raw());
    let n = raw.len();
    expect(walk(&raw), Code::NotEmf, &[&format!("no EOF in {n} bytes")]);
}

#[test]
fn bytes_too_few_for_a_record_are_not_emf() {
    for extra in 1..8usize {
        let mut raw = Emf::of(&[bare(28)]).raw();
        raw.extend(vec![0u8; extra]);
        let raw = fix_n_bytes(raw);
        let pos = raw.len() - extra;
        expect(
            walk(&raw),
            Code::NotEmf,
            &[&format!("{extra} bytes at {pos}"), "under a record"],
        );
    }
}

#[test]
fn a_record_size_under_8_or_outside_the_stream_is_not_emf() {
    // The record at 132 is the one broken; its type and size are in the detail.
    for size in [0u32, 1, 7, 9999, u32::MAX] {
        let mut e = good();
        put32(&mut e, HEADER_LEN + 4, size);
        expect(
            walk(&e),
            Code::NotEmf,
            &["record type 28 at 132", &format!("size {size}")],
        );
    }
    // A size to the stream's last byte is outside: the EOF is cut.
    let mut e = good();
    let n = e.len() as u32;
    put32(&mut e, HEADER_LEN + 4, n - HEADER_LEN as u32 + 1);
    assert_eq!(walk_err(&e).code, Code::NotEmf);
}

#[test]
fn a_second_header_is_not_emf() {
    let e = emf_of(&[bare(28), blank(1, 108), bare(28)]);
    expect(walk(&e), Code::NotEmf, &["second HEADER at 140"]);
}

#[test]
fn an_eof_that_is_not_20_bytes_with_no_palette_is_not_emf() {
    let mut e = Emf::of(&[bare(28)]).raw();
    let at = e.len();
    // Size 24, a palette entry, a last size other than 20: one at a time.
    let cases = [
        (rec(14, &[0; 16]), "size 24"),
        (with32(eof(), 8, 1), "palette entries 1"),
        (with32(eof(), 16, 24), "size 20"),
        (rec(14, &[]), "size 8"),
    ];
    for (r, want) in cases {
        e.truncate(at);
        e.extend(&r);
        let b = fix_n_bytes(e.clone());
        expect(walk(&b), Code::NotEmf, &[&format!("EOF at {at}"), want]);
    }
}

#[test]
fn bytes_after_eof_are_not_emf() {
    for extra in [1usize, 4, 20, 1000] {
        let mut e = good();
        e.extend(vec![0u8; extra]);
        let e = fix_n_bytes(e);
        expect(
            walk(&e),
            Code::NotEmf,
            &[&format!("{extra} bytes after EOF")],
        );
    }
    // A whole second EMF after the first is the same.
    let mut e = good();
    e.extend(good());
    expect(walk(&fix_n_bytes(e)), Code::NotEmf, &["after EOF"]);
}

#[test]
fn after_a_refusal_the_walk_gives_nothing_more() {
    let raw = fix_n_bytes(Emf::of(&[bare(28)]).raw());
    let mut reader = Reader::new();
    let mut records = reader.records(&raw).expect("header");
    assert!(matches!(
        records.next_record(),
        Ok(Some(Record::SetMetaRgn))
    ));
    assert_eq!(
        records.next_record().expect_err("no EOF").code,
        Code::NotEmf
    );
    assert!(matches!(records.next_record(), Ok(None)));
    assert!(matches!(records.next_record(), Ok(None)));
}

// ---------------------------------------------------------------- too-large, the walk

const PAGE_RECORDS: usize = limits::MAX_EMF_RECORDS as usize;

/// Walks `emf` to its end without keeping the records: how many there were.
fn drain(reader: &mut Reader, emf: &[u8]) -> Result<u64, Refusal> {
    let mut records = reader.records(emf)?;
    let mut n = 0;
    while records.next_record()?.is_some() {
        n += 1;
    }
    Ok(n)
}

#[test]
fn records_of_a_page_are_held_to_2_million_header_and_eof_counted() {
    assert_eq!(PAGE_RECORDS, 2_000_000);
    // HEADER + n + EOF = 2,000,000 is at the cap.
    let e = emf_n(&bare(28), PAGE_RECORDS - 2);
    assert_eq!(
        drain(&mut Reader::new(), &e).expect("at the cap"),
        PAGE_RECORDS as u64 - 2
    );
    // One record more: the EOF is the 2,000,001st.
    let e = emf_n(&bare(28), PAGE_RECORDS - 1);
    expect(
        drain(&mut Reader::new(), &e),
        Code::TooLarge,
        &["records of a page", "2000000"],
    );
    // No EOF at all, far past the cap: too-large first, not not-emf.
    let mut raw = header(32, 0, 0);
    raw.extend(bare(28).repeat(PAGE_RECORDS + 5));
    expect(
        drain(&mut Reader::new(), &fix_n_bytes(raw)),
        Code::TooLarge,
        &["2000000"],
    );
}

#[test]
// 0.2 s in a release build, minutes in debug: it runs under `cargo test --release` with no flag.
#[cfg_attr(
    debug_assertions,
    ignore = "walks 20 million records: run it with --release"
)]
fn records_of_a_file_are_held_to_20_million() {
    assert_eq!(limits::MAX_FILE_EMF_RECORDS, 10 * limits::MAX_EMF_RECORDS);
    let page = emf_n(&bare(28), PAGE_RECORDS - 2);
    let mut reader = Reader::new();
    // Ten pages at the page cap are 20,000,000 records, header and EOF counted.
    for _ in 0..10 {
        drain(&mut reader, &page).expect("under the cap");
    }
    // The next page's header is the one past.
    expect(
        reader.records(&good()).map(|_| ()),
        Code::TooLarge,
        &["records of the file", "20000000"],
    );
}

fn text_run(kind: u32, n: usize) -> Vec<u8> {
    poly16(kind, &line_of(n))
}

/// A page of `body` (`n` records) and its walk.
fn walk_body(body: &[u8], n: usize) -> Result<usize, Refusal> {
    let e = emf_body(32, body, n);
    let recs = walk(&e)?;
    assert!(
        recs.iter().all(|r| !matches!(r, Record::Unsupported(_))),
        "a record was skipped"
    );
    Ok(recs.len())
}

/// The page walks (a page's cap is a limit on one page, §8): its last record is unsupported for
/// `why` and the ones before are taken.
#[track_caller]
fn last_is_skipped(body: &[u8], n: usize, why: Why) {
    let e = emf_body(32, body, n);
    let recs = walk(&e).expect("a skip, not a refusal");
    let Some((Record::Unsupported(u), taken)) = recs.split_last() else {
        panic!("the last record is taken");
    };
    assert_eq!(u.why, why);
    assert!(taken.iter().all(|r| !matches!(r, Record::Unsupported(_))));
}

const REC_POINTS: usize = limits::MAX_RECORD_POINTS as usize;
const PAGE_POINTS: usize = limits::MAX_PAGE_POINTS as usize;

/// Records of 65,536 points, then one that brings the page to `total`.
fn points_page(total: usize) -> (Vec<u8>, usize) {
    let (full, rest) = (total / REC_POINTS, total % REC_POINTS);
    let mut body = text_run(87, REC_POINTS).repeat(full);
    let mut n = full;
    if rest > 0 {
        body.extend(text_run(87, rest));
        n += 1;
    }
    (body, n)
}

#[test]
fn points_of_a_record_are_held_to_65536() {
    assert_eq!(REC_POINTS, 65_536);
    let e = emf_of(&[text_run(87, REC_POINTS)]);
    assert!(matches!(
        walk(&e).expect("walks")[0],
        Record::Polyline16(..)
    ));
    let e = emf_of(&[text_run(87, REC_POINTS + 1)]);
    let recs = walk(&e).expect("a skip, not a refusal");
    let Record::Unsupported(u) = recs[0] else {
        panic!("{:?}", recs[0]);
    };
    assert_eq!((u.kind, u.why), (87, Why::Limit("points of a record")));
    assert_eq!(u.offset, HEADER_LEN as u64);
    assert_eq!(u64::from(u.size), 8 + 20 + 4 * (REC_POINTS as u64 + 1));
}

#[test]
fn points_of_an_open_path_are_held_to_65536() {
    let half = REC_POINTS / 2;
    let e = emf_of(&[
        bare(59),
        text_run(87, half),
        text_run(87, half),
        text_run(87, 1),
        bare(60),
        boxed(62, BOX),
        // A new bracket starts at 0.
        bare(59),
        text_run(87, REC_POINTS),
        bare(60),
    ]);
    let recs = walk(&e).expect("walks");
    assert!(matches!(recs[1], Record::Polyline16(..)));
    assert!(matches!(recs[2], Record::Polyline16(..)));
    let Record::Unsupported(u) = recs[3] else {
        panic!("{:?}", recs[3]);
    };
    assert_eq!(u.why, Why::Limit("points of a path"));
    assert!(matches!(recs[4], Record::EndPath));
    assert!(matches!(recs[5], Record::FillPath(_)));
    assert!(matches!(recs[7], Record::Polyline16(..)));
    // Outside a bracket the same points are not held to the path's cap.
    let e = emf_of(&[text_run(87, half), text_run(87, half), text_run(87, 1)]);
    assert!(
        walk(&e)
            .expect("walks")
            .iter()
            .all(|r| matches!(r, Record::Polyline16(..)))
    );
}

#[test]
fn points_drawn_after_the_path_is_closed_are_not_charged_to_it() {
    // MDI-FORMAT §3.2: between ENDPATH and the use of the path a record draws at once.
    let e = emf_of(&[
        bare(59),
        text_run(87, REC_POINTS),
        bare(60),
        text_run(87, 1),
        boxed(62, BOX),
    ]);
    let recs = walk(&e).expect("walks");
    assert!(matches!(recs[1], Record::Polyline16(..)), "{:?}", recs[1]);
    assert!(matches!(recs[3], Record::Polyline16(..)), "{:?}", recs[3]);
    assert!(matches!(recs[4], Record::FillPath(_)), "{:?}", recs[4]);
}

#[test]
fn points_of_a_page_are_held_to_one_million() {
    assert_eq!(PAGE_POINTS, 1_000_000);
    let (body, n) = points_page(PAGE_POINTS);
    assert_eq!(walk_body(&body, n).expect("at the cap"), n);
    let (body, n) = points_page(PAGE_POINTS + 1);
    last_is_skipped(&body, n, Why::Limit("points of a page"));
}

#[test]
fn points_of_a_file_are_held_to_100_million() {
    assert_eq!(limits::MAX_FILE_POINTS, 100 * limits::MAX_PAGE_POINTS);
    let (body, n) = points_page(PAGE_POINTS);
    let page = emf_body(32, &body, n);
    let mut reader = Reader::new();
    for i in 0..100 {
        let mut records = reader.records(&page).expect("header");
        let mut taken = 0;
        while let Some(r) = records.next_record().expect("under the cap") {
            assert!(!matches!(r, Record::Unsupported(_)), "page {i}");
            taken += 1;
        }
        assert_eq!(taken, n);
    }
    // 100,000,000 points are charged; one more, on a page of its own, is past the file's cap.
    let one = emf_of(&[text_run(87, 1)]);
    let mut records = reader.records(&one).expect("header");
    let r = records.next_record();
    expect(r, Code::TooLarge, &["points of the file", "100000000"]);
}

const REC_DX: usize = limits::MAX_RECORD_DX as usize;
const PAGE_DX: usize = limits::MAX_PAGE_DX as usize;

fn dx_text(n: usize, options: u32) -> Vec<u8> {
    let units = vec![0x41u16; n];
    let dx = vec![5i32; n * if options & 0x2000 != 0 { 2 } else { 1 }];
    text_out(&units, Some(&dx), options)
}

#[test]
fn dx_units_of_a_record_are_held_to_65536() {
    assert_eq!(REC_DX, 65_536);
    let e = emf_of(&[dx_text(REC_DX, 0)]);
    assert!(matches!(
        walk(&e).expect("walks")[0],
        Record::ExtTextOutW(_)
    ));
    let e = emf_of(&[dx_text(REC_DX + 1, 0)]);
    let Record::Unsupported(u) = walk(&e).expect("a skip")[0] else {
        panic!("taken");
    };
    assert_eq!((u.kind, u.why), (84, Why::Limit("Dx units of a record")));
    // With ETO_PDY a unit has two advances: 32,768 units are 65,536.
    let e = emf_of(&[dx_text(REC_DX / 2, 0x2000)]);
    assert!(matches!(
        walk(&e).expect("walks")[0],
        Record::ExtTextOutW(_)
    ));
    let e = emf_of(&[dx_text(REC_DX / 2 + 1, 0x2000)]);
    let Record::Unsupported(u) = walk(&e).expect("a skip")[0] else {
        panic!("taken");
    };
    assert_eq!(u.why, Why::Limit("Dx units of a record"));
}

#[test]
fn dx_units_of_a_page_are_held_to_one_million() {
    assert_eq!(PAGE_DX, 1_000_000);
    let page = |total: usize| {
        let (full, rest) = (total / REC_DX, total % REC_DX);
        let mut body = dx_text(REC_DX, 0).repeat(full);
        let mut n = full;
        if rest > 0 {
            body.extend(dx_text(rest, 0));
            n += 1;
        }
        (body, n)
    };
    let (body, n) = page(PAGE_DX);
    assert_eq!(walk_body(&body, n).expect("at the cap"), n);
    let (body, n) = page(PAGE_DX + 1);
    last_is_skipped(&body, n, Why::Limit("Dx units of a page"));
    // A text without Dx is not charged.
    let plain = text_out(&vec![0x41u16; 1000], None, 0).repeat(2000);
    assert_eq!(walk_body(&plain, 2000).expect("walks"), 2000);
}

const REC_RECTS: usize = limits::MAX_REGION_RECTS as usize;
const PAGE_RECTS: usize = limits::MAX_PAGE_REGION_RECTS as usize;

fn region(n: usize) -> Vec<u8> {
    clip_rgn(1, &vec![BOX; n])
}

#[test]
fn boxes_of_a_region_are_held_to_1024() {
    assert_eq!(REC_RECTS, 1_024);
    let e = emf_of(&[region(REC_RECTS)]);
    assert!(matches!(
        walk(&e).expect("walks")[0],
        Record::ExtSelectClipRgn(1, Some(_))
    ));
    let e = emf_of(&[region(REC_RECTS + 1)]);
    let Record::Unsupported(u) = walk(&e).expect("a skip")[0] else {
        panic!("taken");
    };
    assert_eq!((u.kind, u.why), (75, Why::Limit("rects of a region")));
}

#[test]
fn boxes_of_regions_of_a_page_are_held_to_100000() {
    assert_eq!(PAGE_RECTS, 100_000);
    let page = |total: usize| {
        let (full, rest) = (total / REC_RECTS, total % REC_RECTS);
        let mut body = region(REC_RECTS).repeat(full);
        let mut n = full;
        if rest > 0 {
            body.extend(region(rest));
            n += 1;
        }
        (body, n)
    };
    let (body, n) = page(PAGE_RECTS);
    assert_eq!(walk_body(&body, n).expect("at the cap"), n);
    let (body, n) = page(PAGE_RECTS + 1);
    last_is_skipped(&body, n, Why::Limit("region rects of a page"));
}

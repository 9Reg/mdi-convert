//! MDI-FORMAT §13.1 as `container.rs` reads it: every fault of the header, the zlib stream, the
//! compound file and the `InkStream` by name and detail, the 7 MiB size and the file's 1 GiB. The
//! tags are made up by `tests/enc/marks.rs`; no real bytes.

use super::{InkStream, ink_stream};
use crate::enc::blct::zlib;
use crate::enc::marks::{
    NodeXml, ink_stream as enc_ink_stream, ole2, segment, tag, tag_of_xml, tag_with,
};
use crate::marks::{Fault, MAX_FILE_INFLATED_BYTES, MAX_INFLATED_BYTES, Totals, Unread};

const GOOD_HEADER: [u32; 5] = [2, 0, 1, 0xffff_ffff, 0];

fn good_xml() -> String {
    segment(&[NodeXml::note(&[0; 12])])
}

/// The result with the totals it left.
fn run(tag: &[u8]) -> (Result<InkStream, Unread>, Totals) {
    let mut totals = Totals::default();
    let r = ink_stream(tag, &mut totals);
    (r, totals)
}

/// The fault and detail of a tag that must not be read.
fn refused(tag: &[u8]) -> (Fault, &'static str) {
    match run(tag).0 {
        Ok(_) => panic!("read, wanted a fault"),
        Err(u) => (u.fault, u.detail),
    }
}

/// A tag whose inflated bytes are `raw`, made as the encoder makes them.
fn tag_of_stream(stream: &[u8]) -> Vec<u8> {
    tag(&ole2(stream))
}

#[test]
fn a_good_tag_gives_its_xml() {
    let xml = good_xml();
    let t = tag_of_xml(&xml);
    let (r, totals) = run(&t);
    let s = r.expect("read");
    assert_eq!(s.xml(), xml.as_bytes());
    // Charged the header's size, which is the compound file's length.
    assert_eq!(
        totals.inflated,
        ole2(&enc_ink_stream(xml.as_bytes())).len() as u64
    );
    assert!(!totals.over);
}

#[test]
fn an_empty_xml_is_still_a_stream() {
    let t = tag_of_stream(&enc_ink_stream(b""));
    let s = run(&t).0.expect("read");
    assert!(s.xml().is_empty());
}

// ---------------------------------------------------------------- header

const HEADER_DETAIL: &str = "header is not 2, size, 1, ffffffff, 0";

#[test]
fn each_header_field_is_held_to_its_value() {
    let packed = zlib(b"x");
    let bad: [(usize, &[u32]); 4] = [
        (0, &[0, 1, 3, u32::MAX]),
        (2, &[0, 2, u32::MAX]),
        (3, &[0, 0xffff_fffe, 1]),
        (4, &[1, u32::MAX]),
    ];
    for (i, values) in bad {
        for &v in values {
            let mut h = GOOD_HEADER;
            h[1] = 1;
            h[i] = v;
            assert_eq!(
                refused(&tag_with(h, &packed)),
                (Fault::Header, HEADER_DETAIL),
                "field {i} = {v}"
            );
        }
    }
}

#[test]
fn a_tag_shorter_than_its_header_is_a_header_fault() {
    let full = tag_with([2, 1, 1, 0xffff_ffff, 0], &zlib(b"x"));
    for n in 0..20 {
        assert_eq!(
            refused(&full[..n]),
            (Fault::Header, HEADER_DETAIL),
            "cut at {n}"
        );
    }
}

#[test]
fn a_header_fault_charges_nothing() {
    let mut h = GOOD_HEADER;
    h[1] = 100;
    h[0] = 9;
    let (r, totals) = run(&tag_with(h, &zlib(b"x")));
    assert!(r.is_err());
    assert_eq!(totals, Totals::default());
}

// ---------------------------------------------------------------- size and file total

#[test]
fn a_size_over_7_mib_is_work_and_charges_nothing() {
    let mut h = GOOD_HEADER;
    h[1] = MAX_INFLATED_BYTES as u32 + 1;
    let (r, totals) = run(&tag_with(h, &zlib(b"x")));
    match r {
        Ok(_) => panic!("read"),
        Err(u) => assert_eq!(
            (u.fault, u.detail),
            (Fault::Work, "inflated size over 7 MiB")
        ),
    }
    assert_eq!(totals, Totals::default());
    // Even a size no stream could give is refused before anything is inflated.
    h[1] = u32::MAX;
    assert_eq!(
        refused(&tag_with(h, &[])),
        (Fault::Work, "inflated size over 7 MiB")
    );
}

/// 7 MiB of zeros, packed (about 7 KB).
fn seven_mib_of_zeros() -> Vec<u8> {
    vec![0; MAX_INFLATED_BYTES as usize]
}

#[test]
fn a_size_of_exactly_7_mib_passes_the_size_check() {
    // The size check passes, the stream inflates to 7 MiB, and the compound file is refused: its
    // header is zeros. A real 7 MiB compound file cannot be built, since it would need 112 FAT
    // sectors and the reader's limit is 109 (`build_cfb` cannot pass 109 either), so what the code
    // does at the limit is the compound file's refusal, not the size check's.
    let raw = seven_mib_of_zeros();
    let t = tag(&raw);
    let (r, totals) = run(&t);
    match r {
        Ok(_) => panic!("read"),
        Err(u) => assert_eq!((u.fault, u.detail), (Fault::Ole2, "compound file")),
    }
    assert_eq!(totals.inflated, MAX_INFLATED_BYTES);
    assert!(!totals.over);
}

#[test]
fn a_size_one_past_7_mib_is_work_whatever_follows() {
    let packed = zlib(&vec![0; MAX_INFLATED_BYTES as usize + 1]);
    let t = tag_with(
        [2, MAX_INFLATED_BYTES as u32 + 1, 1, 0xffff_ffff, 0],
        &packed,
    );
    assert_eq!(refused(&t), (Fault::Work, "inflated size over 7 MiB"),);
}

#[test]
fn the_files_inflated_bytes_are_held_to_1_gib() {
    let xml = good_xml();
    let t = tag_of_xml(&xml);
    let size = ole2(&enc_ink_stream(xml.as_bytes())).len() as u64;

    // Exactly at the limit: read, and the total is the limit.
    let mut totals = Totals {
        inflated: MAX_FILE_INFLATED_BYTES - size,
        ..Totals::default()
    };
    assert!(ink_stream(&t, &mut totals).is_ok());
    assert_eq!(totals.inflated, MAX_FILE_INFLATED_BYTES);
    assert!(!totals.over);

    // One byte past: work, `over` set, the bytes it gave charged.
    let mut totals = Totals {
        inflated: MAX_FILE_INFLATED_BYTES - size + 1,
        ..Totals::default()
    };
    match ink_stream(&t, &mut totals) {
        Ok(_) => panic!("read"),
        Err(u) => assert_eq!(
            (u.fault, u.detail),
            (
                Fault::Work,
                "inflated bytes of tag 37686 over 1 GiB in the file"
            )
        ),
    }
    assert!(totals.over);
    assert_eq!(totals.inflated, MAX_FILE_INFLATED_BYTES + 1);

    // A total already at the limit, then any size.
    let mut totals = Totals {
        inflated: u64::MAX,
        ..Totals::default()
    };
    assert!(ink_stream(&t, &mut totals).is_err());
    assert!(totals.over);
}

#[test]
fn a_zlib_fault_is_charged_by_the_bytes_it_gave() {
    let charged = |size: u32, packed: &[u8]| {
        let mut h = GOOD_HEADER;
        h[1] = size;
        let (r, totals) = run(&tag_with(h, packed));
        assert!(r.is_err());
        assert!(!totals.over);
        totals.inflated
    };
    let full = zlib(&[7u8; 5000]);
    // Not deflate at all: nothing came out, whatever the header says.
    assert_eq!(charged(50, &[0xff; 30]), 0);
    // Stream shorter than the size: what it gave.
    assert_eq!(charged(6000, &full), 5000);
    // Stream longer than the size: the size and the one byte that shows it.
    assert_eq!(charged(4000, &full), 4001);
    // Bytes after the stream: the size, which the stream gave.
    let mut trailing = full.clone();
    trailing.push(0);
    assert_eq!(charged(5000, &trailing), 5000);
    // Cut short: what came out before the cut.
    assert!(charged(5000, &full[..full.len() / 2]) < 5000);
}

#[test]
fn many_tiny_tags_stating_a_large_size_do_not_use_up_the_file_total() {
    let mut totals = Totals::default();
    let mut h = GOOD_HEADER;
    h[1] = MAX_INFLATED_BYTES as u32;
    let junk = tag_with(h, &[0x78, 0x9c, 0xff]);
    // 200 x 7 MiB is over 1 GiB by the header's word, nothing by what the streams gave.
    for _ in 0..200 {
        assert!(ink_stream(&junk, &mut totals).is_err());
    }
    assert!(!totals.over);
    assert_eq!(totals.inflated, 0);
    let t = tag_of_xml(&good_xml());
    assert!(ink_stream(&t, &mut totals).is_ok());
    assert!(!totals.over);
}

#[test]
fn a_zlib_fault_that_passes_the_file_total_is_work() {
    // Room for 4000, a stream that gives 5000 under a size of 4000: charged 4001.
    let mut h = GOOD_HEADER;
    h[1] = 4000;
    let mut totals = Totals {
        inflated: MAX_FILE_INFLATED_BYTES - 4000,
        ..Totals::default()
    };
    let r = ink_stream(&tag_with(h, &zlib(&[7u8; 5000])), &mut totals);
    assert!(matches!(r, Err(u) if u.fault == Fault::Work));
    assert!(totals.over);
    // Room for 4001: at the limit, not past it, a zlib fault.
    let mut totals = Totals {
        inflated: MAX_FILE_INFLATED_BYTES - 4001,
        ..Totals::default()
    };
    let r = ink_stream(&tag_with(h, &zlib(&[7u8; 5000])), &mut totals);
    assert!(matches!(r, Err(u) if u.fault == Fault::Zlib));
    assert!(!totals.over);
    assert_eq!(totals.inflated, MAX_FILE_INFLATED_BYTES);
}

// ---------------------------------------------------------------- zlib

fn zlib_fault(header_size: u32, packed: &[u8]) -> (Fault, &'static str) {
    let mut h = GOOD_HEADER;
    h[1] = header_size;
    refused(&tag_with(h, packed))
}

#[test]
fn a_stream_that_is_not_zlib_fails() {
    assert_eq!(zlib_fault(10, &[0xff; 30]), (Fault::Zlib, "stream fails"));
    assert_eq!(zlib_fault(10, &[]), (Fault::Zlib, "stream cut short"));
}

#[test]
fn a_stream_cut_short_is_cut_short() {
    let raw = vec![7u8; 5000];
    let packed = zlib(&raw);
    for n in [packed.len() - 1, packed.len() / 2, 2] {
        assert_eq!(
            zlib_fault(5000, &packed[..n]),
            (Fault::Zlib, "stream cut short"),
            "cut at {n}"
        );
    }
}

#[test]
fn a_stream_longer_than_its_size_is_too_long() {
    let packed = zlib(&[7u8; 5000]);
    assert_eq!(
        zlib_fault(4000, &packed),
        (Fault::Zlib, "stream gives over the header's size")
    );
}

#[test]
fn a_stream_shorter_than_its_size_gives_another_size() {
    let packed = zlib(&[7u8; 5000]);
    assert_eq!(
        zlib_fault(6000, &packed),
        (Fault::Zlib, "stream gives another size")
    );
}

#[test]
fn bytes_after_the_stream_are_refused() {
    let mut packed = zlib(&[7u8; 5000]);
    packed.push(0);
    assert_eq!(
        zlib_fault(5000, &packed),
        (Fault::Zlib, "bytes after the stream's end")
    );
}

#[test]
fn the_zlib_header_form_is_not_judged() {
    // 78 01, 78 5e, 78 9c and 78 da all pass their check bits and the deflate data is the same.
    let raw = ole2(&enc_ink_stream(good_xml().as_bytes()));
    for form in [[0x78, 0x01], [0x78, 0x5e], [0x78, 0x9c], [0x78, 0xda]] {
        let mut t = tag(&raw);
        t[20] = form[0];
        t[21] = form[1];
        assert!(run(&t).0.is_ok(), "form {form:02x?}");
    }
}

// ---------------------------------------------------------------- compound file

#[test]
fn a_compound_file_that_is_not_one_is_refused() {
    assert_eq!(
        refused(&tag(b"not a compound file at all")),
        (Fault::Ole2, "compound file")
    );
    let mut cfb = ole2(&enc_ink_stream(b"<x/>"));
    cfb[0] ^= 0xff;
    assert_eq!(refused(&tag(&cfb)), (Fault::Ole2, "compound file"));
    cfb[0] ^= 0xff;
    let short = &cfb[..cfb.len() - 1];
    // A cut file is refused or reads fewer bytes; either way never read as an InkStream.
    let (f, _) = refused(&tag(short));
    assert_eq!(f, Fault::Ole2);
}

#[test]
fn no_ink_stream_is_refused() {
    let cfb = crate::common::build_cfb(&[("Other", enc_ink_stream(b"<x/>"))]).bytes;
    assert_eq!(refused(&tag(&cfb)), (Fault::Ole2, "the one InkStream"));
}

#[test]
fn two_ink_streams_are_refused() {
    let s = enc_ink_stream(b"<x/>");
    let cfb = crate::common::build_cfb(&[("InkStream", s.clone()), ("InkStream", s)]).bytes;
    assert_eq!(refused(&tag(&cfb)), (Fault::Ole2, "the one InkStream"));
}

#[test]
fn the_name_is_compared_exactly() {
    let s = enc_ink_stream(b"<x/>");
    for name in ["inkstream", "InkStream2", "Ink"] {
        let cfb = crate::common::build_cfb(&[(name, s.clone())]).bytes;
        assert_eq!(
            refused(&tag(&cfb)),
            (Fault::Ole2, "the one InkStream"),
            "{name}"
        );
    }
}

#[test]
fn another_stream_beside_the_ink_stream_is_fine() {
    let xml = b"<x/>";
    let cfb =
        crate::common::build_cfb(&[("Other", vec![1; 100]), ("InkStream", enc_ink_stream(xml))])
            .bytes;
    let s = run(&tag(&cfb)).0.expect("read");
    assert_eq!(s.xml(), xml);
}

// ---------------------------------------------------------------- InkStream

fn ink_fault(stream: &[u8]) -> &'static str {
    let (f, d) = refused(&tag_of_stream(stream));
    assert_eq!(f, Fault::InkStream, "{d}");
    d
}

#[test]
fn each_prefix_byte_is_held() {
    let good = enc_ink_stream(b"<x/>");
    for i in 0..8 {
        let mut s = good.clone();
        s[i] ^= 1;
        assert_eq!(
            ink_fault(&s),
            "prefix is not 00 40 00 00 00 00 00 50",
            "byte {i}"
        );
    }
}

#[test]
fn the_filetime_is_not_judged() {
    let mut s = enc_ink_stream(b"<x/>");
    for b in &mut s[8..16] {
        *b = 0xa5;
    }
    let r = run(&tag_of_stream(&s)).0;
    assert_eq!(r.expect("read").xml(), b"<x/>");
}

#[test]
fn each_marker_byte_is_held() {
    let good = enc_ink_stream(b"<x/>");
    for i in 16..24 {
        let mut s = good.clone();
        s[i] ^= 1;
        assert_eq!(
            ink_fault(&s),
            "bytes 16-23 are not 01 20 01 00 78 56 34 12",
            "byte {i}"
        );
    }
}

#[test]
fn a_stream_too_short_for_the_prefix_or_marker() {
    let good = enc_ink_stream(b"<x/>");
    assert_eq!(ink_fault(&[]), "prefix is not 00 40 00 00 00 00 00 50");
    assert_eq!(
        ink_fault(&good[..7]),
        "prefix is not 00 40 00 00 00 00 00 50"
    );
    assert_eq!(
        ink_fault(&good[..23]),
        "bytes 16-23 are not 01 20 01 00 78 56 34 12"
    );
}

#[test]
fn no_xml_length_is_refused() {
    let good = enc_ink_stream(b"<x/>");
    for n in [24, 25, 27] {
        assert_eq!(ink_fault(&good[..n]), "no XML length", "cut at {n}");
    }
}

#[test]
fn the_xml_length_must_end_the_stream_with_the_tail() {
    let xml = b"<x/>";
    let good = enc_ink_stream(xml);
    let want = "XML length and tail do not end the stream";
    for n in [0u32, 3, 5, 100, u32::MAX, u32::MAX - 27, u32::MAX - 31] {
        let mut s = good.clone();
        s[24..28].copy_from_slice(&n.to_le_bytes());
        if n == xml.len() as u32 {
            continue;
        }
        assert_eq!(ink_fault(&s), want, "length {n}");
    }
    // One byte more or less after the XML.
    let mut s = good.clone();
    s.push(0);
    assert_eq!(ink_fault(&s), want);
    let mut s = good.clone();
    s.pop();
    assert_eq!(ink_fault(&s), want);
}

#[test]
fn each_tail_byte_is_held() {
    let good = enc_ink_stream(b"<x/>");
    for i in good.len() - 5..good.len() {
        let mut s = good.clone();
        s[i] ^= 1;
        assert_eq!(ink_fault(&s), "tail is not 00 00 00 ff ff", "byte {i}");
    }
}

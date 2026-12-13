//! The compound-file reader's checks, one at a time: each case changes one thing, so a check that is
//! taken out is found by the case that names it (kind and field are asserted).

mod common;

use common::*;
use mdi_convert::ole2::{Ole2, Ole2Error, Ole2Kind};

fn big(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 % 251) as u8).collect()
}

fn entry(c: &Cfb, k: usize) -> usize {
    sector_off(c.dir_sector) + 128 * (k + 1)
}

fn fat_at(s: u32) -> usize {
    sector_off(0) + 4 * s as usize
}

fn open_err(bytes: &[u8]) -> Ole2Error {
    match Ole2::open(bytes) {
        Ok(_) => panic!("file was accepted"),
        Err(e) => e,
    }
}

fn assert_open(bytes: &[u8], kind: Ole2Kind, field: &str) {
    let e = open_err(bytes);
    assert_eq!((e.kind, e.field), (kind, field), "{e}");
}

/// Opens the file and reads stream `k`, which must fail with `kind` at `field`.
fn assert_read(bytes: &[u8], k: usize, kind: Ole2Kind, field: &str) {
    let mut o = Ole2::open(bytes).expect("opens");
    let s = o.streams()[k];
    let e = o.read(&s).expect_err("stream was read");
    assert_eq!((e.kind, e.field), (kind, field), "{e}");
}

// ---------------------------------------------------------------- sectors that are already marked

/// A file of a small stream and `x` (8 sectors, in the FAT), and where `x` starts.
fn with_x() -> (Cfb, u32) {
    let c = build_cfb(&[("s", big(300)), ("x", big(4096))]);
    let start = c.starts[1];
    (c, start)
}

/// `x`'s chain with its last sector replaced by `target`: the same length, so only the sector's
/// visited bit can refuse it.
fn through(c: &Cfb, start: u32, target: u32) -> Vec<u8> {
    let mut b = c.bytes.clone();
    put_u32(&mut b, fat_at(start + 6), target);
    b
}

#[test]
fn a_chain_through_the_directory_is_refused_by_the_marks() {
    let (c, start) = with_x();
    assert_read(
        &through(&c, start, c.dir_sector),
        1,
        Ole2Kind::Chain,
        "stream",
    );
}

#[test]
fn a_chain_through_the_mini_stream_is_refused_by_the_marks() {
    let (c, start) = with_x();
    assert_read(
        &through(&c, start, c.ministream_sector),
        1,
        Ole2Kind::Chain,
        "stream",
    );
}

#[test]
fn a_chain_through_the_mini_fat_is_refused_by_the_marks() {
    let (c, start) = with_x();
    assert_read(
        &through(&c, start, c.minifat_sector),
        1,
        Ole2Kind::Chain,
        "stream",
    );
}

#[test]
fn a_chain_through_a_fat_sector_is_refused_by_the_marks() {
    let (c, start) = with_x();
    let mut b = through(&c, start, 0);
    // the FAT's own entry for itself is made a clean end, so only the mark can refuse it
    put_u32(&mut b, fat_at(0), END);
    assert_read(&b, 1, Ole2Kind::Chain, "stream");
}

#[test]
fn an_unmarked_replacement_would_read() {
    // the control of the four cases above: a chain through a free sector of the file is read
    let (c, start) = with_x();
    let mut b = c.bytes.clone();
    b.extend(vec![0u8; 512]);
    let free = (b.len() / 512 - 2) as u32;
    put_u32(&mut b, fat_at(start + 6), free);
    put_u32(&mut b, fat_at(free), END);
    let mut o = Ole2::open(&b).expect("opens");
    let s = o.streams()[1];
    assert_eq!(o.read(&s).expect("reads").len(), 4096);
}

// ---------------------------------------------------------------- the directory

#[test]
fn a_second_root_is_refused_by_its_own_rule() {
    let c = build_cfb(&[("DICT", dict_stream(100)), ("x", big(100))]);
    let mut b = c.bytes.clone();
    // entry 1 becomes a root of size 0, so the mini stream's size rule does not refuse it
    b[entry(&c, 0) + 66] = 5;
    put_u32(&mut b, entry(&c, 0) + 120, 0);
    assert_open(&b, Ole2Kind::Directory, "root entry");
}

#[test]
fn a_storage_is_not_a_stream_and_has_a_name_length() {
    let c = build_cfb(&[("DICT", dict_stream(100)), ("st", big(10)), ("o", big(10))]);
    let mut b = c.bytes.clone();
    b[entry(&c, 1) + 66] = 1;
    let o = Ole2::open(&b).expect("a storage is accepted");
    assert_eq!(o.streams().len(), 2);
    assert!(o.streams().iter().all(|s| s.index != 2));
    for len in [0u16, 1, 3, 66] {
        let mut x = b.clone();
        put_u16(&mut x, entry(&c, 1) + 64, len);
        assert_open(&x, Ole2Kind::Directory, "name length");
    }
}

#[test]
fn ink_stream_is_matched_whole() {
    for name in [
        "InkStreamX",
        "InkStrea",
        "Ink",
        "InkStream\u{1}",
        "InkStream\0Z",
    ] {
        let c = build_cfb(&[(name, big(100))]);
        let mut o = Ole2::open(&c.bytes).expect("opens");
        assert_eq!(
            o.read_ink_stream().expect_err(name).kind,
            Ole2Kind::Missing,
            "{name}"
        );
    }
    let c = build_cfb(&[("InkStream", big(100))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(o.read_ink_stream().expect("ink"), big(100));
}

// ---------------------------------------------------------------- lengths and counts

#[test]
fn a_mini_chain_must_be_as_long_as_the_size_says() {
    let c = build_cfb(&[("s", big(300))]);
    // 300 bytes are 5 mini sectors; 200 bytes would be 4: a chain longer than the size is refused
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 0) + 120, 200);
    assert_read(&b, 0, Ole2Kind::Chain, "mini chain");
    // and one shorter than the size
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 0) + 120, 400);
    assert_read(&b, 0, Ole2Kind::Chain, "mini chain");
}

#[test]
fn the_mini_fat_chain_must_be_as_long_as_the_header_says() {
    // 3 x 4000 bytes are 189 mini sectors: two mini FAT sectors
    let c = build_cfb(&[("a", big(4000)), ("b", big(4000)), ("c", big(4000))]);
    let mut o = [0u8; 4];
    o.copy_from_slice(&c.bytes[64..68]);
    assert_eq!(u32::from_le_bytes(o), 2);
    assert!(Ole2::open(&c.bytes).is_ok());
    let mut b = c.bytes.clone();
    put_u32(&mut b, 64, 1);
    assert_open(&b, Ole2Kind::Chain, "mini FAT chain");
    let mut b = c.bytes.clone();
    put_u32(&mut b, 64, 3);
    assert_open(&b, Ole2Kind::Chain, "mini FAT chain");
}

#[test]
fn the_sector_count_drops_a_partial_last_sector() {
    let c = build_cfb(&[("DICT", dict_stream(100))]);
    let n = (c.bytes.len() / 512 - 1) as u32;
    let mut b = c.bytes.clone();
    b.extend(vec![0u8; 100]); // a partial sector n
    put_u32(&mut b, 48, n);
    assert_open(&b, Ole2Kind::Header, "first directory sector");
}

#[test]
fn a_file_of_109_fat_sectors_and_of_7_mib_is_read() {
    // a stream of 13 716 sectors needs 109 FAT sectors
    let c = build_cfb(&[("x", big(13_716 * 512))]);
    assert_eq!(c.fat_sectors, 109);
    let mut o = Ole2::open(&c.bytes).expect("109 FAT sectors");
    let s = o.streams()[0];
    assert_eq!(o.read(&s).expect("reads"), big(13_716 * 512));
    // exactly 7 MiB (the rest of the file is never read), and one byte over
    let mut b = build_cfb(&[("DICT", dict_stream(100))]).bytes;
    b.resize(7 * 1024 * 1024, 0);
    assert!(Ole2::open(&b).is_ok());
    b.push(0);
    assert_open(&b, Ole2Kind::TooLarge, "length");
}

// ---------------------------------------------------------------- peek

#[test]
fn peek_stays_inside_the_mini_table_and_the_stream() {
    // the root's chain runs on into `pad`'s sectors, so the mini stream is longer than the mini FAT
    // covers (128 mini sectors); a start of 130 is inside the stream and outside the table
    let c = build_cfb(&[("DICT", dict_stream(100)), ("pad", big(9000))]);
    let mut b = c.bytes.clone();
    put_u32(&mut b, fat_at(c.ministream_sector), c.starts[1]);
    put_u32(&mut b, sector_off(c.dir_sector) + 120, 19 * 512);
    put_u32(&mut b, entry(&c, 0) + 116, 130);
    let mut o = Ole2::open(&b).expect("opens");
    let e = o.read_dict().expect_err("peek");
    assert_eq!((e.kind, e.field), (Ole2Kind::Stream, "start sector"));
}

#[test]
fn peek_takes_4096_bytes_as_a_fat_stream() {
    for n in [4096usize, 4095, 4097] {
        let c = build_cfb(&[("a", big(300)), ("DICT", dict_stream(n))]);
        let mut o = Ole2::open(&c.bytes).expect("opens");
        assert_eq!(o.read_dict().expect("dict"), dict_stream(n), "{n}");
    }
}

#[test]
fn peek_start_must_be_covered_by_the_fat() {
    // the header names one FAT sector (128 entries) of a file of 140 sectors: DICT starts past them
    let c = build_cfb(&[("a", big(130 * 512)), ("DICT", dict_stream(5000))]);
    assert_eq!(c.fat_sectors, 2);
    assert!(c.starts[1] >= 128);
    let mut b = c.bytes.clone();
    put_u32(&mut b, 44, 1);
    let mut o = Ole2::open(&b).expect("opens");
    let e = o.read_dict().expect_err("peek");
    assert_eq!((e.kind, e.field), (Ole2Kind::Stream, "start sector"));
}

#[test]
fn peek_never_reads_past_its_own_first_sector() {
    // a mini stream of 100 bytes chains 0 -> 1; a peek of 100 would read mini sector 1 too
    let c = build_cfb(&[("DICT", dict_stream(100)), ("other", big(100))]);
    let o = Ole2::open(&c.bytes).expect("opens");
    let (dict, other) = (o.streams()[0], o.streams()[1]);
    let first = o.peek(&dict, 64).expect("64").expect("long enough");
    assert_eq!(first, &dict_stream(100)[..64]);
    assert_eq!(o.peek(&dict, 6).expect("6"), Some(&dict_stream(100)[..6]));
    for n in [65u64, 100] {
        let e = o.peek(&dict, n).expect_err("past the sector");
        assert_eq!((e.kind, e.field), (Ole2Kind::Stream, "peek length"), "{n}");
    }
    assert_eq!(o.peek(&other, 101).expect("short"), None);
    // a FAT stream: 512 bytes are its first sector, 513 are not
    let c = build_cfb(&[("x", big(5000))]);
    let o = Ole2::open(&c.bytes).expect("opens");
    let x = o.streams()[0];
    assert_eq!(o.peek(&x, 512).expect("512").map(<[u8]>::len), Some(512));
    let e = o.peek(&x, 513).expect_err("past the sector");
    assert_eq!((e.kind, e.field), (Ole2Kind::Stream, "peek length"));
}

#[test]
fn difat_fields_are_named_by_the_one_that_is_wrong() {
    let good = build_cfb(&[("DICT", dict_stream(100))]).bytes;
    let mut b = good.clone();
    put_u32(&mut b, 68, 7);
    assert_open(&b, Ole2Kind::Header, "first DIFAT sector");
    let mut b = good;
    put_u32(&mut b, 72, 1);
    assert_open(&b, Ole2Kind::Header, "DIFAT sectors");
}

//! The compound-file reader against made-up files (MDI-FORMAT §15): a well-formed file reads back,
//! every fault the section names gives its `Ole2Kind`, and hostile input (cuts, every byte changed)
//! returns without a panic.

mod common;

use common::*;
use mdi_convert::ole2::{Ole2, Ole2Kind};

fn big(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 % 251) as u8).collect()
}

/// A file with a mini stream (`DICT`, `small`) and a FAT stream (`large`, 5000 bytes).
fn sample() -> Cfb {
    build_cfb(&[
        ("DICT", dict_stream(100)),
        ("small", big(300)),
        ("large", big(5000)),
    ])
}

/// The directory entry of stream `k` (entry 0 is the root).
fn entry(c: &Cfb, k: usize) -> usize {
    sector_off(c.dir_sector) + 128 * (k + 1)
}

/// Where the FAT entry of sector `s` is (the first FAT sector).
fn fat_at(s: u32) -> usize {
    sector_off(0) + 4 * s as usize
}

fn kind_of(bytes: &[u8]) -> Ole2Kind {
    match Ole2::open(bytes) {
        Ok(_) => panic!("file was accepted"),
        Err(e) => e.kind,
    }
}

/// Opens the file, which must be sound, and reads stream `k`, whose fault is returned.
fn read_kind(bytes: &[u8], k: usize) -> Ole2Kind {
    let mut o = Ole2::open(bytes).expect("opens");
    let s = o.streams()[k];
    match o.read(&s) {
        Ok(_) => panic!("stream was read"),
        Err(e) => e.kind,
    }
}

#[test]
fn well_formed_file_reads_back() {
    let c = sample();
    let mut o = Ole2::open(&c.bytes).expect("opens");
    let streams: Vec<_> = o.streams().to_vec();
    assert_eq!(streams.len(), 3);
    assert_eq!(streams[0].size, 100);
    assert_eq!(streams[1].size, 300);
    assert_eq!(streams[2].size, 5000);
    assert_eq!(streams[0].name_bytes(), b"D\0I\0C\0T\0\0\0");
    assert_eq!(o.read(&streams[1]).expect("mini"), big(300));
    assert_eq!(o.read(&streams[2]).expect("fat"), big(5000));
    // DICT is found by its first six bytes, and read whole.
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(o.read_dict().expect("dict"), dict_stream(100));
}

#[test]
fn dict_is_found_by_content_not_name() {
    let c = build_cfb(&[("other", dict_stream(5000))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(o.read_dict().expect("dict"), dict_stream(5000));
}

#[test]
fn ink_stream_by_name_byte_for_byte() {
    let c = build_cfb(&[("InkStream", big(4096)), ("other", big(10))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(o.read_ink_stream().expect("ink"), big(4096));
    let c = build_cfb(&[("inkstream", big(100))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(
        o.read_ink_stream().expect_err("case").kind,
        Ole2Kind::Missing
    );
    let c = build_cfb(&[("InkStream", big(100)), ("InkStream", big(100))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(
        o.read_ink_stream().expect_err("two").kind,
        Ole2Kind::Ambiguous
    );
}

#[test]
fn zero_size_stream_has_no_chain() {
    let c = build_cfb(&[("empty", Vec::new()), ("DICT", dict_stream(10))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    let s = o.streams()[0];
    assert!(o.read(&s).expect("empty").is_empty());
    assert_eq!(o.read_dict().expect("dict"), dict_stream(10));
}

#[test]
fn one_dict_or_none() {
    let c = build_cfb(&[("a", dict_stream(100)), ("b", dict_stream(5000))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(o.read_dict().expect_err("two").kind, Ole2Kind::Ambiguous);
    let c = build_cfb(&[("a", big(100)), ("b", big(5000)), ("c", big(3))]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    assert_eq!(o.read_dict().expect_err("none").kind, Ole2Kind::Missing);
}

#[test]
fn header_faults() {
    let good = sample().bytes;
    let case = |f: &dyn Fn(&mut Vec<u8>), want: Ole2Kind| {
        let mut b = good.clone();
        f(&mut b);
        assert_eq!(kind_of(&b), want);
    };
    case(&|b| b[0] = 0, Ole2Kind::Header);
    case(&|b| put_u16(b, 26, 4), Ole2Kind::Header);
    case(&|b| put_u16(b, 28, 0xFEFF), Ole2Kind::Header);
    case(&|b| put_u16(b, 30, 12), Ole2Kind::Header);
    case(&|b| put_u16(b, 32, 7), Ole2Kind::Header);
    case(&|b| put_u32(b, 56, 8192), Ole2Kind::Header);
    case(&|b| put_u32(b, 44, 0), Ole2Kind::Header);
    case(&|b| put_u32(b, 44, 110), Ole2Kind::Header);
    case(&|b| put_u32(b, 68, 0), Ole2Kind::Header);
    case(&|b| put_u32(b, 72, 1), Ole2Kind::Header);
    case(&|b| put_u32(b, 48, 1000), Ole2Kind::Header);
    case(&|b| put_u32(b, 64, 1000), Ole2Kind::Header);
    // Minor version, the two reserved fields and the directory count are not read.
    let mut b = good.clone();
    put_u16(&mut b, 24, 0x99);
    put_u32(&mut b, 40, 7);
    put_u32(&mut b, 52, 7);
    assert!(Ole2::open(&b).is_ok());
}

#[test]
fn length_faults() {
    let good = sample().bytes;
    assert_eq!(kind_of(&good[..1535]), Ole2Kind::TooShort);
    assert_eq!(kind_of(&[]), Ole2Kind::TooShort);
    let mut huge = good.clone();
    huge.resize(7 * 1024 * 1024 + 1, 0);
    assert_eq!(kind_of(&huge), Ole2Kind::TooLarge);
    // Bytes past the last whole sector are never read.
    let mut tail = good.clone();
    tail.extend([1, 2, 3]);
    assert!(Ole2::open(&tail).is_ok());
}

#[test]
fn fat_list_faults() {
    // 70000 bytes need two FAT sectors.
    let c = build_cfb(&[("x", big(70_000))]);
    assert_eq!(c.fat_sectors, 2);
    assert!(Ole2::open(&c.bytes).is_ok());
    let mut twice = c.bytes.clone();
    put_u32(&mut twice, 80, 0);
    assert_eq!(kind_of(&twice), Ole2Kind::Fat);
    let mut outside = c.bytes.clone();
    put_u32(&mut outside, 80, 100_000);
    assert_eq!(kind_of(&outside), Ole2Kind::Fat);
    let mut free = c.bytes.clone();
    put_u32(&mut free, 80, FREE);
    assert_eq!(kind_of(&free), Ole2Kind::Fat);
}

#[test]
fn looping_chain() {
    let c = build_cfb(&[("x", big(6144))]);
    let start = c.starts[0];
    let mut b = c.bytes.clone();
    // The last sector of the chain (start + 11) points back to the start.
    put_u32(&mut b, fat_at(start + 11), start);
    assert_eq!(read_kind(&b, 0), Ole2Kind::Chain);
    // A sector pointing at itself.
    let mut b = c.bytes.clone();
    put_u32(&mut b, fat_at(start), start);
    assert_eq!(read_kind(&b, 0), Ole2Kind::Chain);
}

#[test]
fn chain_leaving_the_file() {
    let c = build_cfb(&[("x", big(6144))]);
    let start = c.starts[0];
    for next in [100u32, 127, 128, 5000, FREE, 0xFFFF_FFFD] {
        let mut b = c.bytes.clone();
        put_u32(&mut b, fat_at(start + 1), next);
        assert_eq!(read_kind(&b, 0), Ole2Kind::Chain, "next {next:#x}");
    }
}

#[test]
fn two_chains_sharing_a_sector() {
    let c = build_cfb(&[("x", big(6144)), ("y", big(6144))]);
    // y starts in the middle of x's chain.
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 1) + 116, c.starts[0] + 2);
    let mut o = Ole2::open(&b).expect("opens");
    let (x, y) = (o.streams()[0], o.streams()[1]);
    o.read(&x).expect("x");
    assert_eq!(o.read(&y).expect_err("shared").kind, Ole2Kind::Chain);
    // x's chain runs into y's: the lengths differ.
    let mut b = c.bytes.clone();
    put_u32(&mut b, fat_at(c.starts[0] + 11), c.starts[1]);
    assert_eq!(read_kind(&b, 0), Ole2Kind::Chain);
    // A stream whose chain runs over the FAT's own sector.
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 0) + 116, 0);
    assert_eq!(read_kind(&b, 0), Ole2Kind::Chain);
    // A stream starting in the directory.
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 0) + 116, c.dir_sector);
    assert_eq!(read_kind(&b, 0), Ole2Kind::Chain);
}

#[test]
fn directory_faults() {
    let c = sample();
    // The directory chain leaves the file, or names a sector past the end.
    for next in [9999u32, 100, FREE] {
        let mut b = c.bytes.clone();
        put_u32(&mut b, fat_at(c.dir_sector), next);
        assert_eq!(kind_of(&b), Ole2Kind::Chain, "next {next:#x}");
    }
    // A directory that loops.
    let mut b = c.bytes.clone();
    put_u32(&mut b, fat_at(c.dir_sector), c.dir_sector);
    assert_eq!(kind_of(&b), Ole2Kind::Chain);
    // Entry type, name length, a second root, no root.
    let mut b = c.bytes.clone();
    b[entry(&c, 0) + 66] = 3;
    assert_eq!(kind_of(&b), Ole2Kind::Directory);
    for len in [0u16, 1, 3, 66] {
        let mut b = c.bytes.clone();
        put_u16(&mut b, entry(&c, 0) + 64, len);
        assert_eq!(kind_of(&b), Ole2Kind::Directory, "name length {len}");
    }
    let mut b = c.bytes.clone();
    b[entry(&c, 0) + 66] = 5;
    assert_eq!(kind_of(&b), Ole2Kind::Directory);
    let mut b = c.bytes.clone();
    b[sector_off(c.dir_sector) + 66] = 1;
    assert_eq!(kind_of(&b), Ole2Kind::Directory);
    let mut b = c.bytes.clone();
    b[sector_off(c.dir_sector) + 66] = 0;
    assert_eq!(kind_of(&b), Ole2Kind::Directory);
    // The mini stream's size is a multiple of 64.
    let mut b = c.bytes.clone();
    put_u32(&mut b, sector_off(c.dir_sector) + 120, 65);
    assert_eq!(kind_of(&b), Ole2Kind::Directory);
}

#[test]
fn directory_entry_cap() {
    let names: Vec<String> = (0..1023).map(|i| format!("s{i}")).collect();
    let streams: Vec<(&str, Vec<u8>)> = names.iter().map(|n| (n.as_str(), Vec::new())).collect();
    // 1023 streams and the root are 1024 entries: allowed.
    let c = build_cfb(&streams);
    assert_eq!(Ole2::open(&c.bytes).expect("1024").streams().len(), 1023);
    let names: Vec<String> = (0..1024).map(|i| format!("s{i}")).collect();
    let streams: Vec<(&str, Vec<u8>)> = names.iter().map(|n| (n.as_str(), Vec::new())).collect();
    let c = build_cfb(&streams);
    assert_eq!(kind_of(&c.bytes), Ole2Kind::Directory);
}

#[test]
fn stream_size_against_chain() {
    let c = sample();
    // FAT stream: longer than its chain (by one sector), and longer than the file.
    for size in [5000 + 512, 5000 + 4096, 0x7FFF_FFFF, 0xFFFF_FFF0] {
        let mut b = c.bytes.clone();
        put_u32(&mut b, entry(&c, 2) + 120, size);
        assert_eq!(read_kind(&b, 2), Ole2Kind::Chain, "size {size}");
    }
    // Shorter than its chain by a whole sector: also a fault (509 of 509 had exactly the count).
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 2) + 120, 4096);
    assert_eq!(read_kind(&b, 2), Ole2Kind::Chain);
    // Mini stream: longer than its chain.
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 1) + 120, 300 + 64);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 1) + 120, 4095);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
}

#[test]
fn mini_sector_faults() {
    let c = sample();
    // A mini sector past the mini stream: the root says the stream is shorter.
    let mut b = c.bytes.clone();
    put_u32(&mut b, sector_off(c.dir_sector) + 120, 64);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
    let mut o = Ole2::open(&b).expect("opens");
    assert_eq!(o.read_dict().expect_err("peek").kind, Ole2Kind::Stream);
    // The mini stream's chain is shorter than its size says.
    let mut b = c.bytes.clone();
    put_u32(&mut b, sector_off(c.dir_sector) + 120, 64 * 1000);
    assert_eq!(kind_of(&b), Ole2Kind::Chain);
    // A start past the mini FAT.
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 1) + 116, 5000);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
    let mut o = Ole2::open(&b).expect("opens");
    assert_eq!(o.read_dict().expect_err("peek").kind, Ole2Kind::Stream);
    // A mini chain that loops, and one that leaves the table.
    let mut b = c.bytes.clone();
    let mf = sector_off(c.minifat_sector);
    let first = c.starts[1] as usize;
    put_u32(&mut b, mf + 4 * (first + 1), first as u32);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
    let mut b = c.bytes.clone();
    put_u32(&mut b, mf + 4 * first, 100_000);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
    // Two mini chains sharing a mini sector.
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 1) + 116, c.starts[0]);
    let mut o = Ole2::open(&b).expect("opens");
    let (d, s) = (o.streams()[0], o.streams()[1]);
    o.read(&d).expect("first");
    assert_eq!(o.read(&s).expect_err("shared").kind, Ole2Kind::Chain);
    // The mini FAT's chain has the wrong length.
    let mut b = c.bytes.clone();
    put_u32(&mut b, 64, 2);
    assert_eq!(kind_of(&b), Ole2Kind::Chain);
    // No mini FAT at all: a stream under 4096 cannot be read.
    let mut b = c.bytes.clone();
    put_u32(&mut b, 64, 0);
    assert_eq!(read_kind(&b, 1), Ole2Kind::Chain);
}

#[test]
fn stream_larger_than_the_file_is_refused_before_a_copy() {
    let c = build_cfb(&[("DICT", dict_stream(5000))]);
    let mut b = c.bytes.clone();
    put_u32(&mut b, entry(&c, 0) + 120, u32::MAX);
    let mut o = Ole2::open(&b).expect("opens");
    assert_eq!(o.read_dict().expect_err("size").kind, Ole2Kind::Chain);
}

/// Everything the reader can be asked, on whatever bytes: it must return.
fn exercise(bytes: &[u8]) {
    if let Ok(mut o) = Ole2::open(bytes) {
        let all: Vec<_> = o.streams().to_vec();
        for s in &all {
            let _ = o.peek(s, 6);
            let _ = o.peek(s, 0);
            let _ = o.peek(s, u64::MAX);
        }
        let _ = o.read_dict();
        let _ = o.read_ink_stream();
    }
    if let Ok(mut o) = Ole2::open(bytes) {
        let all: Vec<_> = o.streams().to_vec();
        for s in &all {
            let _ = o.read(s);
        }
    }
}

#[test]
fn a_valid_file_cut_at_every_byte_returns() {
    let c = sample();
    for cut in 0..=c.bytes.len() {
        exercise(&c.bytes[..cut]);
    }
    let named = build_cfb(&[("InkStream", big(4096)), ("DICT", dict_stream(70))]);
    for cut in 0..=named.bytes.len() {
        exercise(&named.bytes[..cut]);
    }
}

#[test]
fn every_byte_set_to_0_255_and_plus_one_returns() {
    let c = sample();
    let mut b = c.bytes.clone();
    for i in 0..b.len() {
        let was = b[i];
        for v in [0, 255, was.wrapping_add(1)] {
            b[i] = v;
            exercise(&b);
        }
        b[i] = was;
    }
}

#[test]
fn every_header_and_directory_byte_changed_in_a_two_fat_file_returns() {
    let c = build_cfb(&[("DICT", dict_stream(100)), ("x", big(70_000))]);
    let mut b = c.bytes.clone();
    let limit = sector_off(c.dir_sector + 1).min(b.len());
    for i in (0..512).chain(sector_off(c.dir_sector)..limit) {
        let was = b[i];
        for v in [0, 255, was.wrapping_add(1)] {
            b[i] = v;
            exercise(&b);
        }
        b[i] = was;
    }
}

#[test]
fn a_rewind_lets_a_stream_be_read_again_and_nothing_else() {
    let c = build_cfb(&[("small", vec![5; 100]), ("big", vec![6; 5000])]);
    let mut o = Ole2::open(&c.bytes).expect("opens");
    let streams = o.streams().to_vec();
    for s in &streams {
        o.read(s).expect("reads once");
        assert_eq!(o.read(s).unwrap_err().kind, Ole2Kind::Chain, "not twice");
    }
    // Each reader of one open has its own visited sets, as if it had opened the file itself.
    o.rewind();
    for s in &streams {
        assert_eq!(
            o.read(s).expect("reads after a rewind").len() as u64,
            s.size
        );
    }
}

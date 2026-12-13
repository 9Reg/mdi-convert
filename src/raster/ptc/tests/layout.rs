//! The header, band table, tiles and substreams: the narrow tile widths and every refusal.

use super::enc::{Geometry, Sub, strip, tile};
use super::{page, refused};
use crate::raster::ptc::layout::{HEADER_LEN, Header, full_count};
use crate::refusal::{Code, Refusal};

/// A strip with every substream empty: `w` x `h`, `comps` components.
pub fn blank(w: u32, h: u32, comps: u16) -> Vec<u8> {
    let g = Geometry::new(w as usize, h as usize);
    let empty = Sub {
        count: 0,
        bits: vec![],
    };
    let band: Vec<u8> =
        g.m.iter()
            .flat_map(|_| tile(&vec![empty.clone(); comps as usize]))
            .collect();
    strip(w, h, comps, 0xd567, &vec![band; g.bands])
}

fn read(s: &[u8], w: u32, h: u32, comps: u16) -> Result<Header<'_>, Refusal> {
    Header::read(&page(s, w, h, comps))
}

fn put32(s: &mut [u8], at: usize, v: u32) {
    s[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn header_fault(s: &[u8], (w, h, comps): (u32, u32, u16), words: &[&str]) {
    refused(read(s, w, h, comps), Code::PtcHeader, words);
}

fn layout_fault<T: std::fmt::Debug>(r: Result<T, Refusal>, words: &[&str]) {
    refused(r, Code::PtcLayout, words);
}

#[test]
fn a_good_strip_reads_and_gives_what_the_transform_needs() {
    let s = blank(300, 70, 3);
    let hd = read(&s, 300, 70, 3).unwrap();
    assert_eq!((hd.width(), hd.height()), (300, 70));
    assert_eq!(
        (hd.bands(), hd.components(), hd.quantiser()),
        (6, 3, 0xd567)
    );
    assert_eq!(hd.across(), 20);
    assert_eq!(hd.tiles(), 2);
    let grey = blank(300, 70, 1);
    assert_eq!(read(&grey, 300, 70, 1).unwrap().components(), 1);
}

#[test]
fn the_tile_width_and_the_macroblocks_of_every_width_come_out_as_the_spec_says() {
    // (width, tile width, luma macroblocks of each tile): min(256, W up to a multiple of 32); the
    // right-edge tile has ceil(w / 16) rounded up to even.
    let table: [(u32, u32, &[usize]); 11] = [
        (1, 32, &[2]),
        (31, 32, &[2]),
        (32, 32, &[2]),
        (33, 64, &[4]),
        (96, 96, &[6]),
        (160, 160, &[10]),
        (255, 256, &[16]),
        (256, 256, &[16]),
        (257, 256, &[16, 2]),
        (300, 256, &[16, 4]),
        (600, 256, &[16, 16, 6]),
    ];
    for (w, tw, ms) in table {
        let g = Geometry::new(w as usize, 40);
        assert_eq!((g.tile_width, &g.m[..]), (tw as usize, ms), "width {w}");
        let comps = if w == 1 { 1 } else { 3 };
        let s = blank(w, 40, comps);
        let hd = read(&s, w, 40, comps).unwrap();
        assert_eq!(hd.across(), ms.iter().sum::<usize>(), "width {w}");
        assert_eq!(hd.tiles(), ms.len());
        let subs = hd.substreams(1).unwrap();
        assert_eq!(subs.len(), ms.len() * usize::from(comps));
        for (i, sub) in subs.iter().enumerate() {
            let (t, c) = (i / usize::from(comps), i % usize::from(comps));
            let m = if c == 0 { ms[t] } else { ms[t] / 2 };
            assert_eq!((sub.component, sub.m), (c, m), "width {w} sub {i}");
            let first = t * (tw as usize / if c == 0 { 16 } else { 32 });
            assert_eq!(sub.first, first, "width {w} sub {i}");
        }
        // A width with the tile width of the table is the only one read.
        let mut bad = s.clone();
        bad[84] = (tw / 32 * 32 + 32).min(255) as u8;
        if tw != 256 || bad[84] != s[84] {
            header_fault(&bad, (w, 40, comps), &["tile width"]);
        }
    }
}

#[test]
fn the_band_count_is_twice_the_height_over_32_rounded_up() {
    for (h, bands) in [(1, 2), (32, 2), (33, 4), (64, 4), (65, 6), (1649, 104)] {
        let s = blank(40, h, 3);
        assert_eq!(read(&s, 40, h, 3).unwrap().bands(), bands, "height {h}");
    }
}

#[test]
fn every_header_constant_is_checked_and_the_refusal_names_the_byte_and_the_value() {
    let ok = blank(300, 70, 3);
    let size = (300, 70, 3);
    // (the byte to put a value at, the width of the field in bytes, the value, words in the detail)
    let cases: [(usize, usize, u32, &[&str]); 16] = [
        (8, 4, 0x15, &["byte 8", "0x15", "0x14"]),
        (20, 4, 0x1234, &["byte 20", "0x1234"]),
        (40, 4, 0x1234, &["byte 40", "0x1234"]),
        (24, 4, 2, &["byte 24", "0x2"]),
        (44, 2, 3, &["byte 44", "0x3"]),
        (46, 2, 2, &["byte 46", "0x2"]),
        (52, 4, 0x4cd36, &["byte 52", "0x4cd36"]),
        (76, 4, 16, &["byte 76", "0x10"]),
        (82, 2, 1, &["byte 82 is 1", "byte 80 is 3"]),
        (72, 4, 12345, &["byte 72", "12345"]),
        (84, 2, 128, &["tile width is 128", "256"]),
        (60, 4, 0, &["size is 300 x 0"]),
        (64, 4, 0, &["size is 0 x 70"]),
        (60, 4, 71, &["height is 71", "tag 257 is 70"]),
        (64, 4, 301, &["width is 301", "tag 256 is 300"]),
        (80, 2, 4, &["byte 82 is 3", "byte 80 is 4"]),
    ];
    for (at, bytes, v, words) in cases {
        let mut s = ok.clone();
        s[at..at + bytes].copy_from_slice(&v.to_le_bytes()[..bytes]);
        header_fault(&s, size, words);
    }
    // A quantiser that is not one of the three, equal at both places.
    let mut s = ok.clone();
    put32(&mut s, 48, 0xd568);
    put32(&mut s, 52, 0xd568);
    header_fault(&s, size, &["quantiser is 0xd568"]);
    // The pair 2, 2.
    let mut s = ok.clone();
    s[80] = 2;
    s[82] = 2;
    header_fault(&s, size, &["components are 2"]);
    // The pair 1, 1 on a three-component page, and 3, 3 on a page of one component.
    header_fault(&ok, (300, 70, 1), &["components are 3", "tag 277 is 1"]);
    let grey = blank(300, 70, 1);
    header_fault(&grey, size, &["components are 1", "tag 277 is 3"]);
    // The token.
    let mut s = ok.clone();
    s[0] = b'X';
    header_fault(&s, size, &["token", "PTC+MSHM"]);
    // Bytes the table does not name are 0.
    for at in [12, 19, 28, 39, 56, 59] {
        let mut s = ok.clone();
        s[at] = 1;
        header_fault(&s, size, &[&format!("byte {at} is 0x1, not 0")]);
    }
    // The three quantisers are read.
    for q in [0xd567, 0x4cd36, 0x8ed91] {
        let mut s = ok.clone();
        put32(&mut s, 48, q);
        put32(&mut s, 52, q);
        assert_eq!(read(&s, 300, 70, 3).unwrap().quantiser(), q);
    }
    // W = 1 with three components (a one-component page of width 1 is read).
    let narrow = blank(1, 40, 3);
    header_fault(&narrow, (1, 40, 3), &["width 1", "3 components"]);
    assert!(read(&blank(1, 40, 1), 1, 40, 1).is_ok());
}

#[test]
fn a_header_size_smaller_than_the_tags_is_refused_as_a_larger_one_is() {
    // The header's width and height must equal tags 256 and 257: a strip that is smaller than
    // its tags would otherwise decode to a smaller picture.
    let ok = blank(300, 70, 3);
    header_fault(&ok, (301, 70, 3), &["width is 300", "tag 256 is 301"]);
    header_fault(&ok, (300, 71, 3), &["height is 70", "tag 257 is 71"]);
    header_fault(&ok, (299, 70, 3), &["width is 300", "tag 256 is 299"]);
    header_fault(&ok, (300, 69, 3), &["height is 70", "tag 257 is 69"]);
    assert!(read(&ok, 300, 70, 3).is_ok());
}

#[test]
fn every_byte_of_the_header_changed_to_any_value_is_refused() {
    // Each of the 86 bytes is a constant, a field that must match a tag, or one of a pair that must
    // be equal (the quantiser at 48 and 52, the resolution at 68 and 72, the components at 80 and
    // 82): changing one byte alone to any other value is `ptc-header`, whichever byte it is.
    for comps in [1u16, 3] {
        let s = blank(40, 40, comps);
        assert!(read(&s, 40, 40, comps).is_ok());
        for at in 0..HEADER_LEN {
            for v in 0..=255u8 {
                if v == s[at] {
                    continue;
                }
                let mut c = s.clone();
                c[at] = v;
                let e = read(&c, 40, 40, comps).unwrap_err();
                assert_eq!(e.code, Code::PtcHeader, "byte {at} = {v}: {e}");
            }
        }
        // The resolution is the one field that is free: any value, the same at both places.
        for dpi in [0u32, 1, 2835, u32::MAX] {
            let mut c = s.clone();
            put32(&mut c, 68, dpi);
            put32(&mut c, 72, dpi);
            assert!(read(&c, 40, 40, comps).is_ok(), "resolution {dpi}");
        }
    }
}

#[test]
fn a_strip_too_short_for_its_header_or_band_table_is_refused() {
    let ok = blank(300, 70, 3);
    header_fault(&ok[..85], (300, 70, 3), &["85 bytes", "86"]);
    header_fault(&[], (300, 70, 3), &["0 bytes"]);
    // Cut inside the table, its own length fields made right: 86 + 4 x 6 is 110.
    let mut s = ok[..109].to_vec();
    put32(&mut s, 20, 109 - 86);
    put32(&mut s, 40, 109 - 86);
    header_fault(&s, (300, 70, 3), &["109 bytes", "6 bands", "110"]);
    // Cut anywhere without making them right: the length fields are not the strip's.
    header_fault(&ok[..ok.len() - 1], (300, 70, 3), &["byte 20"]);
}

#[test]
fn a_band_offset_that_breaks_its_row_of_the_table_is_refused() {
    let ok = blank(300, 70, 3);
    // The bands are 28 + 2 x 14... each of two tiles of 14: 28 bytes.
    let body = ok.len() - 86 - 24;
    let mut s = ok.clone();
    put32(&mut s, 86, 4);
    layout_fault(read(&s, 300, 70, 3), &["band 0 starts at 4", "not 0"]);
    let mut s = ok.clone();
    put32(&mut s, 86 + 8, 10);
    layout_fault(
        read(&s, 300, 70, 3),
        &["band 2 starts at 10", "band 1 at 28"],
    );
    let mut s = ok.clone();
    put32(&mut s, 86 + 12, body as u32 + 1);
    layout_fault(
        read(&s, 300, 70, 3),
        &[
            "band 3",
            &format!("starts at {}", body + 1),
            &format!("{body} bytes"),
        ],
    );
    // The last band may start at the strip's end (it is then empty: the layout needs more).
    let mut s = ok.clone();
    put32(&mut s, 86 + 20, body as u32);
    assert!(read(&s, 300, 70, 3).is_ok());
    let hd = read(&s, 300, 70, 3).unwrap();
    layout_fault(hd.substreams(5), &["band 5 has 0 tiles", "needs 2"]);
    let mut s = ok;
    put32(&mut s, 86 + 20, u32::MAX);
    layout_fault(read(&s, 300, 70, 3), &["band 5", "4294967295"]);
}

#[test]
fn a_strip_shorter_than_its_bands_and_tiles_need_is_refused_before_any_allocation() {
    // 6 bands of 2 tiles, 14 bytes each, after 86 + 24: 110 + 168.
    let s = strip(300, 70, 3, 0xd567, &vec![vec![]; 6]);
    layout_fault(
        read(&s, 300, 70, 3),
        &["110 bytes", "6 bands", "2 tiles", "278"],
    );
    // The most a page can ask: 20,000 x 20,000, in a strip of 86 + 4 x 1250 bytes.
    let big = strip(20_000, 20_000, 3, 0xd567, &vec![vec![]; 1250]);
    layout_fault(read(&big, 20_000, 20_000, 3), &["1250 bands", "79 tiles"]);
    // One byte less than the least is refused, the least is read.
    let g = Geometry::new(300, 70);
    let least = 86 + 24 + 6 * g.m.len() * 14;
    assert_eq!(least, 278);
    let ok = blank(300, 70, 3);
    assert_eq!(ok.len(), least);
    assert!(read(&ok, 300, 70, 3).is_ok());
    // The same strip a byte shorter, its two length fields made right: its offsets are all inside.
    let mut short = ok[..least - 1].to_vec();
    put32(&mut short, 20, (least - 1 - 86) as u32);
    put32(&mut short, 40, (least - 1 - 86) as u32);
    layout_fault(
        read(&short, 300, 70, 3),
        &["277 bytes", "6 bands of 2 tiles", "need 278"],
    );
}

#[test]
fn bands_and_tiles_past_spec_0001_s_rows_are_too_large() {
    let s = blank(40, 20_100, 1);
    refused(
        read(&s, 40, 20_100, 1),
        Code::TooLarge,
        &["bands 1258", "1250"],
    );
    let s = blank(20_300, 40, 1);
    refused(
        read(&s, 20_300, 40, 1),
        Code::TooLarge,
        &["tiles in a band 80", "79"],
    );
}

/// A strip of 6 bands of 2 tiles (the width 300) with the first band built from `tiles`.
fn with_band_0(tiles: &[Vec<u8>]) -> Vec<u8> {
    let empty = tile(&vec![
        Sub {
            count: 0,
            bits: vec![]
        };
        3
    ]);
    let mut bands = vec![empty.repeat(2); 6];
    // Band 1 is never read here: it makes the strip as long as the layout needs.
    bands[1] = empty.repeat(3);
    bands[0] = tiles.concat();
    strip(300, 70, 3, 0xd567, &bands)
}

fn subs(s: &[u8], b: usize) -> Result<usize, Refusal> {
    read(s, 300, 70, 3)
        .and_then(|h| h.substreams(b))
        .map(|v| v.len())
}

fn sub(count: u16, bits: &[u8]) -> Sub {
    Sub {
        count,
        bits: bits.to_vec(),
    }
}

#[test]
fn a_tile_whose_length_is_outside_its_bounds_is_refused() {
    let t = tile(&[sub(0, &[]), sub(0, &[]), sub(0, &[])]);
    // A tile is at least 2 + 4 x 3 = 14 bytes.
    let mut short = t.clone();
    short[0] = 13;
    let s = with_band_0(&[short, t.clone()]);
    layout_fault(subs(&s, 0), &["band 0 tile 0", "length 13", "at least 14"]);
    // And at most the bytes left in the band: 28.
    let mut long = t.clone();
    long[0] = 29;
    let s = with_band_0(&[long, t.clone()]);
    layout_fault(subs(&s, 0), &["tile 0", "length 29", "at most 28"]);
    // The second tile of the band: 14 bytes left, so 15 is too long.
    let mut long = t.clone();
    long[0] = 15;
    let s = with_band_0(&[t.clone(), long]);
    layout_fault(subs(&s, 0), &["tile 1", "length 15", "at most 14"]);
    // The first tile as long as the whole band leaves the second no length.
    let mut all = t.clone();
    all[0] = 28;
    all.extend(&t);
    let s = with_band_0(&[all]);
    layout_fault(subs(&s, 0), &["tile 0", "14 bytes left"]);
}

#[test]
fn a_band_that_has_too_few_tiles_or_bytes_over_is_refused() {
    let t = tile(&[sub(0, &[]), sub(0, &[]), sub(0, &[])]);
    let s = with_band_0(std::slice::from_ref(&t));
    layout_fault(subs(&s, 0), &["band 0 has 1 tiles", "needs 2"]);
    let s = with_band_0(&[t.clone(), t.clone(), t.clone()]);
    layout_fault(subs(&s, 0), &["band 0", "14 bytes left", "2 tiles"]);
    let s = with_band_0(&[t.clone(), t.clone(), vec![0]]);
    layout_fault(subs(&s, 0), &["1 bytes left"]);
    assert_eq!(subs(&with_band_0(&[t.clone(), t]), 0).unwrap(), 6);
}

#[test]
fn a_substream_length_outside_its_bounds_or_the_wrong_number_of_them_is_refused() {
    // A tile whose first substream declares `declared` bytes and holds `pad` more than its four,
    // then two empty ones.
    let one = |declared: u16, pad: usize| {
        let mut b = declared.to_le_bytes().to_vec();
        b.extend(1u16.to_le_bytes());
        b.extend(vec![0; pad]);
        for _ in 0..2 {
            b.extend([4, 0, 0, 0]);
        }
        let mut t = ((b.len() + 2) as u16).to_le_bytes().to_vec();
        t.extend(b);
        t
    };
    let plain = one(4, 0);
    let plain = {
        let mut p = plain;
        p[4] = 0;
        p
    };
    let s = with_band_0(&[one(3, 0), plain.clone()]);
    layout_fault(
        subs(&s, 0),
        &["tile 0 substream 0", "length 3", "at least 4"],
    );
    let s = with_band_0(&[one(30, 0), plain.clone()]);
    layout_fault(subs(&s, 0), &["substream 0", "length 30", "at most 12"]);
    // The first takes all but 4 bytes: the second has 4 bytes and the third none.
    let s = with_band_0(&[one(17, 9), plain.clone()]);
    layout_fault(subs(&s, 0), &["tile 0 holds 2 substreams", "needs 3"]);
    // Two substreams in a tile of a three-component page.
    let mut two = vec![10, 0];
    two.extend([4, 0, 0, 0, 4, 0, 0, 0]);
    let s = with_band_0(&[two, plain.clone()]);
    layout_fault(subs(&s, 0), &["tile 0", "length 10", "at least 14"]);
    // Bytes left in the tile after its three substreams.
    let mut extra = plain.clone();
    extra[0] += 1;
    extra.push(0);
    let s = with_band_0(&[extra, plain.clone()]);
    layout_fault(subs(&s, 0), &["tile 0", "1 bytes left", "3 substreams"]);
    // A substream's length of 4 is the empty substream.
    assert_eq!(subs(&with_band_0(&[plain.clone(), plain]), 0).unwrap(), 6);
}

#[test]
fn a_substream_one_byte_longer_than_the_bytes_left_in_its_tile_is_refused() {
    // A tile of three empty substreams (4 bytes each) holds 12 bytes after its length: 12, 8 and 4
    // are left at the three substreams, so declaring 13, 9 and 5 asks for one byte too many.
    let t = tile(&[sub(0, &[]), sub(0, &[]), sub(0, &[])]);
    assert_eq!(t.len(), 14);
    for (i, left) in [(0, 12), (1, 8), (2, 4)] {
        let mut long = t.clone();
        long[2 + 4 * i] = left + 1;
        let s = with_band_0(&[long, t.clone()]);
        layout_fault(
            subs(&s, 0),
            &[
                &format!("tile 0 substream {i}"),
                &format!("length {}", left + 1),
                &format!("at most {left}"),
            ],
        );
    }
    assert_eq!(subs(&with_band_0(&[t.clone(), t]), 0).unwrap(), 6);
}

#[test]
fn a_count_over_the_full_count_or_zero_with_bits_is_refused() {
    // Tile 0 of the width 300 has 16 macroblocks (luma 4096, chroma 8 x 128 = 1024), tile 1 has 4
    // (luma 1024, chroma 2 x 128 = 256).
    assert_eq!(
        [
            full_count(0, 16),
            full_count(1, 8),
            full_count(0, 4),
            full_count(2, 2)
        ],
        [4096, 1024, 1024, 256]
    );
    let bits = [0u8; 2];
    let try_count = |tile_index: usize, comp: usize, count: u16| {
        let mk = |t: usize| {
            let mut subs = [sub(0, &[]), sub(0, &[]), sub(0, &[])];
            if t == tile_index {
                subs[comp] = sub(count, &bits);
            }
            tile(&subs)
        };
        subs(&with_band_0(&[mk(0), mk(1)]), 0)
    };
    for (t, c, full) in [
        (0, 0, 4096),
        (0, 1, 1024),
        (0, 2, 1024),
        (1, 0, 1024),
        (1, 1, 256),
        (1, 2, 256),
    ] {
        assert!(try_count(t, c, full).is_ok(), "tile {t} comp {c}");
        layout_fault(
            try_count(t, c, full + 1),
            &[
                &format!("tile {t} substream {c}"),
                &format!("count {}", full + 1),
                &format!("full count {full}"),
            ],
        );
        layout_fault(try_count(t, c, u16::MAX), &["65535", "full count"]);
    }
    // Count 0 with bits is refused in every substream of both tiles, chroma too.
    for t in 0..2 {
        for c in 0..3 {
            layout_fault(
                try_count(t, c, 0),
                &[
                    &format!("tile {t} substream {c}"),
                    "count 0 with 2 bytes of bits",
                ],
            );
        }
    }
    // Count 0 with no bits is the empty substream.
    assert!(
        subs(
            &with_band_0(&[
                tile(&[sub(0, &[]), sub(0, &[]), sub(0, &[])]),
                tile(&[sub(0, &[]), sub(0, &[]), sub(0, &[])])
            ]),
            0
        )
        .is_ok()
    );
}

#[test]
fn a_band_past_the_last_is_refused() {
    let s = blank(300, 70, 3);
    let hd = read(&s, 300, 70, 3).unwrap();
    // Band 6 is the first past the last: the answer is the count check's, not the table's.
    layout_fault(hd.substreams(6), &["band 6, the strip has 6"]);
    layout_fault(hd.substreams(7), &["band 7, the strip has 6"]);
    assert!(hd.substreams(5).is_ok());
    assert_eq!(HEADER_LEN, 86);
}

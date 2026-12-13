//! Code 4 (CCITT G4): made-up pages of known pixels, every refusal row by its code and its words,
//! hostile strips, and the end test tested. No real data: every pixel is invented.

mod common;
mod enc;

use enc::g4::{G4Stats, encode};
use enc::{HEIGHTS, Img, Rng, WIDTHS, decode_as, file_with};
use mdi_convert::container::Document;
use mdi_convert::raster::{self, Bitmap};
use mdi_convert::refusal::{Code, Refusal};

use common::Entry;

fn decode(w: usize, h: usize, strip: &[u8]) -> Result<Bitmap, Refusal> {
    decode_as(4, w, h, strip, |p| p)
}

/// Bits written as text ("001 0101"), spaces ignored, padded with zeros to a byte.
fn bs(s: &str) -> Vec<u8> {
    let mut w = enc::BitWriter::default();
    for c in s.chars().filter(|c| !c.is_whitespace()) {
        w.put(u64::from(c == '1'), 1);
    }
    w.out
}

fn eofb() -> &'static str {
    "000000000001 000000000001"
}

fn refused(r: Result<Bitmap, Refusal>, code: Code, words: &str) {
    match r {
        Ok(_) => panic!("decoded, wanted {code} ({words})"),
        Err(e) => {
            assert_eq!(e.code, code, "{e}");
            assert!(
                e.detail.contains(words),
                "detail {:?} lacks {words:?}",
                e.detail
            );
        }
    }
}

/// Made-up images for one size: flat, random of three densities, stripes, a diagonal, edges.
fn patterns(w: usize, h: usize, seed: u64) -> Vec<Img> {
    let mut rng = Rng::new(seed ^ (w as u64 * 131 + h as u64));
    vec![
        Img::new(w, h),
        Img::from_fn(w, h, |_, _| true),
        Img::random(&mut rng, w, h, 1, 2),
        Img::random(&mut rng, w, h, 1, 8),
        Img::random(&mut rng, w, h, 7, 8),
        Img::from_fn(w, h, |x, _| x % 3 == 0),
        Img::from_fn(w, h, |x, y| (x + y) % 2 == 0),
        Img::from_fn(w, h, |x, y| x == y),
        Img::from_fn(w, h, |x, y| x == w - 1 || y == h - 1),
        Img::from_fn(w, h, |x, y| x == 0 && y % 2 == 0),
    ]
}

#[test]
fn made_up_pages_decode_to_their_pixels() {
    let mut stats = G4Stats::default();
    let mut n = 0;
    for &w in &WIDTHS {
        for &h in &HEIGHTS {
            for img in patterns(w, h, 1) {
                let (strip, st) = encode(&img);
                let bm = decode(w, h, &strip).unwrap_or_else(|e| panic!("{w}x{h}: {e}"));
                assert_eq!(bm.data(), &img.pack()[..], "{w}x{h}");
                assert_eq!((bm.width() as usize, bm.height() as usize), (w, h));
                stats.pass += st.pass;
                stats.horizontal += st.horizontal;
                for (a, b) in stats.vertical.iter_mut().zip(st.vertical) {
                    *a += b;
                }
                stats.zero_runs += st.zero_runs;
                n += 1;
            }
        }
    }
    // Every mode of T.6 was used.
    assert!(stats.pass > 0 && stats.horizontal > 0, "{stats:?}");
    assert!(stats.vertical.iter().all(|&v| v > 0), "{stats:?}");
    assert!(stats.zero_runs > 0, "{stats:?}");
    println!("pages: {n}, {stats:?}");
}

#[test]
fn long_runs_use_make_up_codes_and_repeat_2560() {
    let mut seen = G4Stats::default();
    // Runs of 63, 64, 65, 1727 .. 1729, 1791 .. 1793, 2559 .. 2561, 2623 .. 2625, 5200, 6000.
    for w in [
        63, 64, 65, 127, 128, 129, 1727, 1728, 1729, 1791, 1792, 1793, 2559, 2560, 2561, 2623,
        2624, 2625, 5119, 5120, 5121, 5200, 6000,
    ] {
        for h in [1usize, 3] {
            for img in [
                Img::new(w, h),
                Img::from_fn(w, h, |_, _| true),
                Img::from_fn(w, h, |x, y| x >= w / 2 + y),
                Img::from_fn(w, h, |x, _| x % 977 < 400),
            ] {
                let (strip, st) = encode(&img);
                let bm = decode(w, h, &strip).unwrap_or_else(|e| panic!("{w}x{h}: {e}"));
                assert_eq!(bm.data(), &img.pack()[..], "{w}x{h}");
                seen.makeup += st.makeup;
                seen.makeup_2560 += st.makeup_2560;
                seen.max_makeups_in_run = seen.max_makeups_in_run.max(st.max_makeups_in_run);
            }
        }
    }
    assert!(
        seen.makeup_2560 > 0 && seen.max_makeups_in_run >= 3,
        "{seen:?}"
    );
}

#[test]
fn every_make_up_code_and_terminating_code_round_trips() {
    // A white run of every length 0 .. 2600 ends a row of that length; the second row, black.
    for run in (0..=2600usize).step_by(1) {
        let w = run.max(1) + 3;
        let img = Img::from_fn(w, 2, |x, y| if y == 0 { x >= run } else { x < run });
        let (strip, _) = encode(&img);
        let bm = decode(w, 2, &strip).unwrap();
        assert_eq!(bm.data(), &img.pack()[..], "run {run}");
    }
}

// ---- g4-tags -----------------------------------------------------------------------------

fn tagged(e: Vec<Entry>) -> Result<Bitmap, Refusal> {
    let img = Img::from_fn(9, 4, |x, y| (x + 2 * y) % 5 < 2);
    let (strip, _) = encode(&img);
    decode_as(4, 9, 4, &strip, |mut p| {
        for x in e {
            p = p.add(x);
        }
        p
    })
}

#[test]
fn tags_266_and_293_are_judged_one_condition_at_a_time() {
    assert!(tagged(vec![]).is_ok());
    assert!(
        tagged(vec![Entry::short(266, 1)]).is_ok(),
        "fill order 1 is MSB first"
    );
    assert!(tagged(vec![Entry::short(293, 0)]).is_ok(), "options 0");
    assert!(
        tagged(vec![Entry::long(293, 0)]).is_ok(),
        "options 0 as a long"
    );
    refused(
        tagged(vec![Entry::short(266, 2)]),
        Code::G4Tags,
        "tag 266 is 2",
    );
    refused(
        tagged(vec![Entry::short(266, 0)]),
        Code::G4Tags,
        "tag 266 is 0",
    );
    refused(
        tagged(vec![Entry::short(293, 1)]),
        Code::G4Tags,
        "tag 293 is 1",
    );
    refused(
        tagged(vec![Entry::short(293, 4)]),
        Code::G4Tags,
        "tag 293 is 4",
    );
    refused(
        tagged(vec![Entry::short(266, 1), Entry::short(266, 1)]),
        Code::G4Tags,
        "tag 266",
    );
    refused(
        tagged(vec![Entry::short(293, 0), Entry::short(293, 0)]),
        Code::G4Tags,
        "tag 293",
    );
    refused(
        tagged(vec![Entry::bytes(266, 1, &[1])]),
        Code::G4Tags,
        "tag 266",
    );
    refused(
        tagged(vec![Entry::bytes(293, 1, &[0])]),
        Code::G4Tags,
        "tag 293",
    );
    refused(
        tagged(vec![Entry::shorts(266, &[1, 1])]),
        Code::G4Tags,
        "tag 266",
    );
}

// ---- g4-coder ----------------------------------------------------------------------------

#[test]
fn a_mode_code_that_is_none_is_refused() {
    refused(decode(8, 1, &bs("0000000")), Code::G4Coder, "no mode code");
    // Seven zeros mid-page: the end code before the last row is not a mode.
    refused(
        decode(8, 3, &bs(&format!("1 1 {}", eofb()))),
        Code::G4Coder,
        "no mode code",
    );
}

#[test]
fn the_extension_and_uncompressed_codes_are_refused() {
    refused(
        decode(8, 1, &bs("0000001 111")),
        Code::G4Coder,
        "extension code",
    );
    refused(
        decode(8, 1, &bs("0000001 000")),
        Code::G4Coder,
        "extension code",
    );
}

#[test]
fn a_run_code_not_in_the_tables_is_refused() {
    refused(
        decode(8, 1, &bs("001 0000000000000")),
        Code::G4Coder,
        "not in T.6's tables",
    );
    // The first run is white 8 (10011) and the second a black code that is not one: 0000000.
    refused(
        decode(8, 1, &bs("001 10011 00000000")),
        Code::G4Coder,
        "not in T.6's tables",
    );
}

#[test]
fn data_that_ends_inside_a_code_is_refused() {
    // H, white 3 (1000), then black code cut: "000" is a prefix of codes, bits run out.
    refused(decode(8, 1, &bs("001 1000 0")), Code::G4Coder, "");
    // Exactly the three mode bits and nothing more.
    let r = decode(8, 1, &[0b0010_0000]);
    assert_eq!(r.unwrap_err().code, Code::G4Coder);
    // A strip that is one byte of a V0 mode and then nothing: the next row is missing.
    refused(decode(8, 2, &[0b1000_0000]), Code::G4Coder, "");
}

#[test]
fn a_row_that_passes_the_width_is_refused() {
    // White 8 then black 1 on a row of 8.
    refused(
        decode(8, 1, &bs("001 10011 010")),
        Code::G4Coder,
        "run passes the width",
    );
    // The white run alone fills the row and the black run is of 1.
    refused(
        decode(2, 1, &bs("001 0111 11")),
        Code::G4Coder,
        "run passes the width",
    );
    // Vertical past the width: b1 is the width, VR1 goes one past.
    refused(
        decode(8, 1, &bs("011")),
        Code::G4Coder,
        "changing element passes the width",
    );
    refused(
        decode(8, 1, &bs("000011")),
        Code::G4Coder,
        "changing element passes the width",
    );
}

#[test]
fn a_changing_element_that_goes_backwards_or_stands_still_is_refused() {
    // Width 1: VL3 from b1 = 1 is -2.
    refused(
        decode(1, 1, &bs("0000010")),
        Code::G4Coder,
        "goes backwards",
    );
    // Row 0 has changes at 3 and 5; row 1: VR2 to 5 (black from 5), then VL3 from b1 = 8 to 5.
    let row0 = "001 1000 11"; // H: white 3 (1000), black 2 (11): changes at 3 and 5, a0 = 5
    let row0 = format!("{row0} 1"); // then V0: b1 is the width: the row closes
    refused(
        decode(8, 2, &bs(&format!("{row0} 000011 0000010"))),
        Code::G4Coder,
        "goes backwards",
    );
    // H with two runs of no length after a vertical to 4: a0 does not move.
    refused(
        decode(8, 2, &bs("1 011 011 1 001 00110101 0000110111")),
        Code::G4Coder,
        "",
    );
}

// MDI-FORMAT §14, last paragraph: codings T.6's coder never makes are refused, each by its own
// check. Width 8; white 0 = 00110101, black 0 = 0000110111, white 3 = 1000, black 2 = 11,
// white 8 = 10011, black 8 = 000101, black 5 = 0011.

#[test]
fn a_run_of_no_length_is_refused_except_the_two_the_coder_makes() {
    let page = |rows: usize, words: &str| decode(8, rows, &bs(&format!("{words} {}", eofb())));
    // A first run of no length in mid-row (H after H: white 0, then black 3).
    refused(
        page(1, "001 1000 11 001 00110101 10"),
        Code::G4Coder,
        "(first run)",
    );
    // A second run of no length short of the width: white 3, black 0, then V0.
    refused(
        page(1, "001 1000 0000110111 1"),
        Code::G4Coder,
        "second run of no length",
    );
}

#[test]
fn the_runs_of_no_length_the_coder_makes_are_accepted() {
    // A white run of 0 after a black run that ends at the width, which the T.6 coder makes as
    // well (the §14 sentence names only the black one): row 0 has changes at 3 and 5; row 1 goes
    // V0 to 3 (black from there), then H black 5, white 0. Rows: 2 + 5 black pixels.
    let bm = decode(
        8,
        2,
        &bs(&format!("001 1000 11 1  1 001 0011 00110101 {}", eofb())),
    )
    .unwrap();
    assert_eq!(bm.black_count(), 7);
    // A white run of 0 at a row's start: the row is black.
    let bm = decode(8, 1, &bs(&format!("001 00110101 000101 {}", eofb()))).unwrap();
    assert_eq!(bm.black_count(), 8);
    // A black run of 0 after a white run that ends at the width: the row is white.
    let bm = decode(8, 2, &bs(&format!("001 10011 0000110111 1 {}", eofb()))).unwrap();
    assert_eq!(bm.black_count(), 0);
}

#[test]
fn a_vertical_mode_right_of_b2_is_refused() {
    // Row 0: changes at 1 and 2. Row 1: VR3 from b1 = 1 gives 4, right of b2 = 2 (T.6 codes a
    // pass there); VR1 ends at b2 and stays legal.
    let row0 = "001 000111 010 1";
    let page = |mode: &str| decode(8, 2, &bs(&format!("{row0} {mode} 1 {}", eofb())));
    refused(page("0000011"), Code::G4Coder, "vertical mode right of b2");
    assert!(page("011").is_ok());
}

#[test]
fn a_pass_mode_to_the_width_is_refused() {
    // Row 0 is white, so row 1's b2 is the width.
    refused(
        decode(8, 2, &bs(&format!("1 0001 {}", eofb()))),
        Code::G4Coder,
        "pass mode to the width",
    );
}

#[test]
fn no_end_code_after_the_last_row_is_refused() {
    refused(decode(8, 1, &bs("1")), Code::G4Coder, "no end code");
    refused(
        decode(8, 1, &bs("1 000000000001")),
        Code::G4Coder,
        "no end code",
    );
    refused(
        decode(8, 1, &bs("1 000000000001 000000000010")),
        Code::G4Coder,
        "no end code",
    );
}

#[test]
fn the_end_code_may_be_followed_by_under_eight_zero_bits_only() {
    // 1 + 24 = 25 bits: 7 pad bits. 8 zero bits more would be a whole byte after the end code.
    assert!(decode(8, 1, &bs(&format!("1 {}", eofb()))).is_ok());
    refused(
        decode(
            8,
            1,
            &bs(&format!("1 {} 0000000", eofb()))
                .iter()
                .chain(&[0u8])
                .copied()
                .collect::<Vec<_>>(),
        ),
        Code::G4Coder,
        "whole byte",
    );
    // Exactly 8 zero bits: 8 rows end on a byte boundary with the end code, and one zero byte
    // follows (refused); exactly 7 (1 row, the end code at bit 25, the pad to bit 32) is accepted.
    let eight_rows = format!("11111111 {}", eofb());
    assert!(decode(8, 8, &bs(&eight_rows)).is_ok());
    let mut s = bs(&eight_rows);
    s.push(0);
    refused(decode(8, 8, &s), Code::G4Coder, "whole byte");
    assert_eq!(bs(&format!("1 {}", eofb())).len() * 8 - 25, 7);
    // 17 bits: 1 + 24 = 25 bits, byte 4 holds bit 25..: set the last bit of the pad.
    let mut s = bs(&format!("1 {}", eofb()));
    assert_eq!(s.len(), 4);
    s[3] |= 1;
    refused(decode(8, 1, &s), Code::G4Coder, "set bit");
    // Every length of pad, 0 to 7 bits (the page's rows decide how many).
    let mut lens = [false; 8];
    for rows in 1..=8usize {
        let img = Img::from_fn(8, rows, |x, y| x == y);
        let (strip, _) = encode(&img);
        lens[(strip.len() * 8 - encoded_bits(&img)) % 8] = true;
        assert!(decode(8, rows, &strip).is_ok());
    }
    assert!(lens.iter().filter(|&&b| b).count() >= 3);
}

/// Bits of the coded rows plus the end code, without padding.
fn encoded_bits(img: &Img) -> usize {
    // The pad is under 8 bits and the strip's last byte holds an EOFB bit, so the bit count is the
    // strip's length less the zero bits at its end.
    let (strip, _) = encode(img);
    let last = *strip.last().unwrap();
    strip.len() * 8 - last.trailing_zeros() as usize
}

#[test]
fn a_page_past_the_caps_is_too_large() {
    let img = Img::new(8, 8);
    let (strip, _) = encode(&img);
    let file = file_with(4, 100, 100, &strip, |p| p);
    let doc = Document::parse(&file).unwrap();
    for (w, h) in [
        (20_001u32, 1u32),
        (1, 20_001),
        (12_001, 10_000),
        (0, 8),
        (8, 0),
    ] {
        let mut p = doc.pages[0].clone();
        p.width = w;
        p.height = h;
        let r = raster::decode_g4(&p).unwrap_err();
        assert_eq!(r.code, Code::TooLarge, "{w}x{h}: {r}");
    }
}

// ---- hostile ----------------------------------------------------------------------------

fn some_pages() -> Vec<Img> {
    let mut v = Vec::new();
    for (w, h) in [(1, 1), (7, 17), (9, 16), (64, 15), (65, 17), (257, 9)] {
        v.extend(patterns(w, h, 3).into_iter().take(7));
    }
    v
}

#[test]
fn every_strip_cut_at_every_byte_is_refused() {
    for img in some_pages() {
        let (strip, _) = encode(&img);
        for cut in 1..strip.len() {
            let r = decode(img.w, img.h, strip.get(..cut).unwrap());
            assert!(r.is_err(), "{}x{} cut at {cut} decoded", img.w, img.h);
        }
    }
}

#[test]
fn every_byte_zero_ff_and_plus_one_returns() {
    let mut count = 0usize;
    for img in some_pages() {
        let (strip, _) = encode(&img);
        for i in 0..strip.len() {
            for v in [0u8, 255, strip[i].wrapping_add(1)] {
                let mut s = strip.clone();
                s[i] = v;
                // Only that it returns: an accepted change may decode to other or the same pixels.
                let _ = decode(img.w, img.h, &s);
                count += 1;
            }
        }
    }
    assert!(count > 1000);
}

#[test]
fn random_bits_with_a_fixed_seed_return() {
    let mut rng = Rng::new(0xC0DE);
    let mut ok = 0;
    for case in 0..6000 {
        let len = 1 + rng.below(80) as usize;
        let strip: Vec<u8> = (0..len)
            .map(|_| match case % 3 {
                0 => rng.byte(),
                1 => rng.byte() & rng.byte(),
                _ => rng.byte() | rng.byte(),
            })
            .collect();
        let (w, h) = [(9, 3), (64, 5), (1, 1), (300, 2)][case % 4];
        ok += usize::from(decode(w, h, &strip).is_ok());
    }
    println!("random strips decoded: {ok} of 6000");
}

#[test]
fn an_all_horizontal_mode_row_and_other_hostile_rows() {
    // 1000 rows of H mode each, all-white then black runs of 1: whatever the width, returns.
    let mut s = String::new();
    for _ in 0..200 {
        s.push_str("001 000111 010 ");
    }
    for w in [1usize, 4, 5, 63, 64] {
        let _ = decode(w, 200, &bs(&s));
    }
    // Row of changing elements past the width: V mode again and again.
    let _ = decode(8, 1, &bs(&"011 ".repeat(100)));
    let _ = decode(8, 1, &bs(&"010 ".repeat(100)));
    // No end code at all, the extension code, all zeros, all ones.
    refused(decode(8, 2, &bs("1 1")), Code::G4Coder, "no end code");
    refused(
        decode(8, 2, &bs("1 0000001111")),
        Code::G4Coder,
        "extension code",
    );
    assert!(decode(8, 2, &[0u8; 64]).is_err());
    assert!(decode(8, 2, &[255u8; 64]).is_err());
    // All ones: V0 for every row of a page that has that many rows.
    let ones = vec![0xFFu8; 8];
    assert!(decode(8, 8, &ones).is_err(), "V0 rows with no end code");
}

#[test]
fn a_page_of_120_million_pixels_decodes_and_a_cut_one_is_refused() {
    // 20 000 x 6 000, all white: one V0 bit a row, then the end code. This is the cheapest page
    // of the size (about 62 us of decoding); the next test holds a page of the other kind.
    let w = 20_000usize;
    let h = 6_000usize;
    let mut s = "1".repeat(h);
    s.push_str(eofb());
    let strip = bs(&s);
    let bm = decode(w, h, &strip).unwrap();
    assert_eq!(bm.black_count(), 0);
    // The same page in a 140-byte strip: the data runs out after about 1120 rows.
    assert!(decode(w, h, &strip[..140]).is_err());
}

#[test]
fn a_page_of_runs_one_pixel_long_decodes_to_its_pixels() {
    // Every run is 1 pixel and each row is the one above shifted by one: the most changing
    // elements a row can have. A 15 MB strip of this kind took 0.92 s in release (measured by
    // hand, 2026-11-25); the cost is linear in the strip, so no time is asserted here.
    for (w, h) in [(2_000usize, 400usize), (1_999, 301)] {
        let img = Img::from_fn(w, h, |x, y| (x + y) % 2 == 0);
        let (strip, _) = encode(&img);
        let bm = decode(w, h, &strip).unwrap();
        assert_eq!(bm.data(), &img.pack()[..], "{w} x {h}");
    }
}

// ---- the end test is tested -------------------------------------------------------------

#[test]
fn flipping_each_bit_is_refused_or_changes_the_pixels() {
    let (mut refused_n, mut other_pixels, mut same_pixels) = (0usize, 0usize, 0usize);
    let mut bits = 0usize;
    for (w, h) in [
        (1, 1),
        (2, 3),
        (7, 5),
        (8, 4),
        (9, 17),
        (17, 16),
        (65, 9),
        (257, 3),
    ] {
        for img in patterns(w, h, 5).into_iter().take(8) {
            let (strip, _) = encode(&img);
            let good = img.pack();
            for byte in 0..strip.len() {
                for bit in 0..8 {
                    let mut s = strip.clone();
                    s[byte] ^= 0x80 >> bit;
                    bits += 1;
                    match decode(w, h, &s) {
                        Err(_) => refused_n += 1,
                        Ok(bm) if bm.data() != &good[..] => other_pixels += 1,
                        Ok(_) => same_pixels += 1,
                    }
                }
            }
        }
    }
    println!(
        "bit flips: {bits}; refused {refused_n}; end exactly with other pixels {other_pixels}; \
         accepted with the same pixels {same_pixels}"
    );
    assert_eq!(refused_n + other_pixels + same_pixels, bits);
    // A flipped bit that decodes to the same pixels is a second coding of them, which T.6's
    // coder never makes (MDI-FORMAT §14): none may be accepted.
    assert_eq!(
        same_pixels, 0,
        "accepted with the same pixels: an equivalent coding, {same_pixels} of {bits}"
    );
}

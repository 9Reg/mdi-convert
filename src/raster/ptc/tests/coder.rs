//! The entropy coder: streams derived by hand, round trips of random values, every refusal.

use super::enc::{Cover, Enc, substream};
use super::reference::random_symbols;
use super::{bs, refused};
use crate::enc::Rng;
use crate::raster::ptc::coder::{self, MAX_UNARY};
use crate::refusal::Code;

fn dec(bits: &[u8], count: usize, m: usize) -> Result<Vec<i32>, crate::refusal::Refusal> {
    let mut out = vec![99; 3];
    coder::decode(bits, count, m, &mut out).map(|()| out)
}

fn coder_fault(bits: &[u8], count: usize, m: usize, words: &[&str]) {
    refused(dec(bits, count, m), Code::PtcCoder, words);
}

#[test]
fn a_stream_derived_by_hand_from_the_table() {
    // k = 1, kr = 1, kp = 8, krp = 4 at the start.
    // 5: `1` (k > 0), run 0 in k = 1 bit `0`, sign `0`, GR(1) of 4: `110` `0`      kp 0, krp 5: k 0, kr 0
    // 0: `0` (k = 0, kr < 3)                                                        kp 6
    // -2: `1`, sign `1`, GR(0) of 1: `10`                                           kp 2, krp 5
    let bits = bs("1 0 0 110 0  0  1 1 10");
    assert_eq!(bits, [0x98, 0xE0]);
    assert_eq!(dec(&bits, 3, 2).unwrap(), [5, 0, -2]);
    // With m = 4 it is a DC-only stream of 3 DCs: the same bits, the sum 3.
    assert_eq!(dec(&bits, 3, 4).unwrap(), [5, 0, -2]);
}

#[test]
fn a_zero_run_is_cut_at_the_segment_s_end_and_the_second_segment_starts_fresh() {
    // m = 1: 16 zeros then 3. The first segment: `0` x 5 (2, 2, 2, 4, 8 zeros: k 1 1 2 3 3, the
    // last passes 16) and 3 pad bits; the second, one value, from k = 1 again:
    // `1`, run `0`, sign `0`, GR(1) of 2: `10` `0`.
    let bits = bs("00000 000  1 0 0 10 0");
    assert_eq!(bits, [0x00, 0x90]);
    let mut want = vec![0; 16];
    want.push(3);
    assert_eq!(dec(&bits, 17, 1).unwrap(), want);
}

#[test]
fn the_states_with_k_0_and_kr_3_by_hand() {
    // 43: `1`, run `0`, sign `0`, GR(1) of 42: 21 ones `0` `0`     kp 0 (k 0), krp 24 (kr 3)
    // 0:  (k = 0, kr >= 3) sign `0`, GR(3) of 0: `0` `000`          kp 4, krp 23 (kr 2)
    // -5: (k = 0, kr < 3) `1`, sign `1`, GR(2) of 4: `10` `00`
    let text = format!("100 {} 0 0  0 0 000  1 1 10 00", "1".repeat(21));
    assert_eq!(dec(&bs(&text), 3, 1).unwrap(), [43, 0, -5]);
}

#[test]
fn a_one_run_that_stops_one_short_of_the_end_is_read() {
    // Two values: `1` run 1 (in k = 1 bit) sign `0` GR(1) of 0: `0` `0`: [0, 1].
    assert_eq!(dec(&bs("1 1 0 0 0"), 2, 1).unwrap(), [0, 1]);
}

#[test]
fn the_unary_part_may_be_4095_and_not_4096() {
    let ok = format!("1 0 0 {} 0 0", "1".repeat(MAX_UNARY as usize));
    assert_eq!(dec(&bs(&ok), 1, 1).unwrap(), [(4095 << 1) + 1]);
    let over = format!("1 0 0 {} 0 0", "1".repeat(MAX_UNARY as usize + 1));
    coder_fault(&bs(&over), 1, 1, &["unary part", "4095"]);
}

#[test]
fn a_negative_zero_is_refused() {
    // After 43 (above) the state is k = 0, kr = 3: sign `1`, magnitude 0.
    let text = format!("100 {} 0 0  1 0 000", "1".repeat(21));
    coder_fault(&bs(&text), 2, 1, &["negative zero", "value 1"]);
}

#[test]
fn a_one_run_that_reaches_the_segment_s_end_is_refused() {
    // One value, `1` run 1: the value would stand at 1.
    coder_fault(
        &bs("1 1 0 0 0"),
        1,
        1,
        &["run of zeros", "position 1", "segment of 1"],
    );
}

// "The second decoder" below is `ind.py`: a coefficient decoder in Python written from §10's words
// alone, kept in `test-media/` outside the repo. Where a test names it, the expected values are its
// output for the same bits, and the bits are written by hand from the table, never by `enc.rs`.

#[test]
fn the_state_moves_of_the_table_each_decide_a_stream() {
    // Each stream is one segment of m = 1, a count of 2 to 11, written by hand from the table (kp
    // starts 8, k 1, kr 1, krp 4). In each, one move of the state decides on which side of a
    // multiple of 16 (kp) or of 8 (krp) the state lands: a move of another size reads the bits
    // another way and gives other values or a refusal. The values are the second decoder's too.
    //
    // kp - 14 after a value with k > 0 (not -12; -16 reads this stream alike):
    //   `0` 2 zeros (kp 18); `0` 2 zeros (kp 28); `1` run 1 `1` sign -, GR(1) of 0 `00`: a zero
    //   at 4, -1 at 5; kp 14, k 0, krp 3, kr 0 (-12 would give kp 16, k 1).
    //   `0` one zero (k 0, kr < 3; kp 20, k 1); `1` run 1 `0` sign +, GR(0) of 0 `0`: a zero at
    //   7, 1 at 8 (kp 6, krp 2); `1` `0` GR(0) `0` (k 0, kr < 3): 1 at 9.
    // kp + 6 for a zero with k = 0, kr < 3 (not +4):
    //   `0` 2 zeros (kp 18); `1` run 1 `0` GR(1) of 0 `00`: a zero at 2, 1 at 3 (kp 4, k 0); `0` `0` two
    //   single zeros at 4 and 5 (kp 10, 16: k 1; +4 would stay at k 0, kp 14); `1` run 1 `1`
    //   GR(0) of 1 `10`: a zero at 6, -2 at 7; `1` `0` `0`: 1 at 8.
    // kp - 4 for a value with k = 0, kr < 3 (not -6):
    //   `0` `0` (kp 28); `1` run 0 `1` GR(1) of 0 `00`: -1 at 4 (kp 14, krp 3); `1` `0` GR(0)
    //   `0`: 1 at 5 (kp 10, not 8; krp 2); `0` a zero at 6: kp 16, k 1 (with -6: 14, k 0); `0`
    //   2 zeros (7, 8); `1` run 1 `1` GR(0) `0`: a zero at 9, -1 at 10.
    // krp starts at 4 (not 3): -11 is `1` run 0 `1` GR(1) of 10 `11111 0 0` (unary 5: krp 8, kr
    // 1; with 3 it would be 7, kr 0), then `1` sign - GR(1) of 2 `100`: -3, read in kr 1.
    let cases: [(&str, usize, &[i32]); 4] = [
        ("0 0 11100 0 1100 100", 10, &[0, 0, 0, 0, 0, -1, 0, 0, 1, 1]),
        ("0 11000 0 0 11110 100", 9, &[0, 0, 0, 1, 0, 0, 0, -2, 1]),
        (
            "0 0 10100 100 0 0 1110",
            11,
            &[0, 0, 0, 0, -1, 1, 0, 0, 0, 0, -1],
        ),
        ("1011111100 11100", 2, &[-11, -3]),
    ];
    for (text, count, want) in cases {
        assert_eq!(dec(&bs(text), count, 1).unwrap(), want, "{text}");
    }
}

#[test]
fn any_set_bit_between_the_segments_is_refused() {
    // The first segment is 16 values (m = 1), then 1 to 7 pad bits to the byte, all 0, then a
    // second segment of one value. Each pad bit is set alone: the seam must read every one.
    // First segments, by hand from the table (kp starts 8, k 1, kr 1):
    //  3 pad bits: five `0` words: 2 + 2 + 2 + 4 + 8 zeros (kp 48), cut at 16.
    //  5 pad bits: four `0` words (10 zeros, kp 48, k 3); `1`, run 5 in 3 bits, sign `0`, GR(1)
    //              of 0: a 1 at 15.
    //  6 pad bits: three `0` words (6 zeros, kp 38, k 2); `1`, run 2, sign `1`, GR(1) of 2 (`100`):
    //              -3 at 8 (kp 24, kr 0); `0` words of 2 and 4 zeros (kp 44, k 2); `1`, run 0 (2
    //              bits), sign `1`, GR(0) of 1 (`10`): -2 at 15.
    //  7 pad bits: four `0` words (10 zeros); `1`, run 2, sign `1`, GR(1) of 0: -1 at 12 (kp 34,
    //              k 2, kr 0); `1`, run 2, sign `1`, GR(0) of 1: -2 at 15.
    // The values are the second decoder's too.
    // (first segment, pad bits, second segment, the non-zero values by place)
    type Case<'a> = (&'a str, usize, &'a str, &'a [(usize, i32)]);
    let cases: [Case; 4] = [
        ("00000", 3, "1 0 0 10 0", &[(16, 3)]),
        ("0 0 0 0  1 101 0 0 0", 5, "1 0 0 0 0", &[(15, 1), (16, 1)]),
        (
            "0 0 0 110 1 100 0 0 100 1 10",
            6,
            "1 0 0 0 0",
            &[(8, -3), (15, -2), (16, 1)],
        ),
        (
            "0 0 0 0 1010 1 00 110 1 10",
            7,
            "1 0 0 0 0",
            &[(12, -1), (15, -2), (16, 1)],
        ),
    ];
    for (first, pad, second, nonzero) in cases {
        let len = first.replace(' ', "").len();
        assert_eq!((len + pad) % 8, 0, "{first}");
        let bits = bs(&format!("{first} {} {second}", "0".repeat(pad)));
        let mut want = vec![0; 17];
        for &(at, v) in nonzero {
            want[at] = v;
        }
        assert_eq!(dec(&bits, 17, 1).unwrap(), want, "{pad} pad bits");
        for at in len..len + pad {
            let mut set = bits.clone();
            set[at / 8] |= 0x80 >> (at % 8);
            let start = format!("bit {len}");
            let value = format!("are {:#b}, not 0", 1 << (len + pad - 1 - at));
            coder_fault(&set, 17, 1, &["pad bits at the seam", &start, &value]);
        }
    }
}

#[test]
fn a_read_past_the_end_is_refused() {
    let bits = bs("1 0 0 110 0  0  1 1 10");
    coder_fault(&bits[..1], 3, 2, &["read past the end", "of 8"]);
    coder_fault(&[], 3, 2, &["read past the end", "of 0"]);
    // A unary part that runs out.
    coder_fault(&[0b1001_1111, 0xFF], 1, 1, &["read past the end"]);
}

#[test]
fn the_end_test_refuses_bits_left_a_set_bit_and_a_last_zero() {
    let bits = bs("1 0 0 110 0  0  1 1 10");
    // 8 or more bits left.
    let mut more = bits.clone();
    more.push(0);
    coder_fault(&more, 3, 2, &["12 bits left"]);
    // The last bit of the last byte set: a left-over 1.
    for last in [0x01, 0x02, 0x08] {
        let mut set = bits.clone();
        set[1] |= last;
        let at = format!("is 1: bit {} of 16", 15 - last.trailing_zeros());
        coder_fault(&set, 3, 2, &["a bit left", &at]);
    }
    // The last coded value is 0: `5`, `0` with m = 1 (count 2 is over m).
    coder_fault(&bs("1 0 0 110 0  0"), 2, 1, &["value 1 is 0"]);
    // DC-only: the DC sum is 0: 5, -5 with m = 2 is the stream below.
    let zero_sum = bs("1 0 0 110 0  1 1 1111 0");
    assert_eq!(zero_sum, [0x99, 0xF8]);
    coder_fault(
        &zero_sum,
        2,
        2,
        &["the DC sum at value 1 is 0", "last difference is -5"],
    );
    // With m = 1 it is not DC-only, and ends in -5.
    assert_eq!(dec(&zero_sum, 2, 1).unwrap(), [5, -5]);
}

#[test]
fn count_0_is_an_empty_list_and_a_full_segment_has_no_second() {
    assert_eq!(dec(&[], 0, 3).unwrap(), [] as [i32; 0]);
    // Exactly 16 m values: one segment, no seam.
    let mut v = vec![0; 15];
    v.push(-7);
    let (bits, _) = substream(&v, 1);
    assert_eq!(dec(&bits, 16, 1).unwrap(), v);
}

#[test]
fn random_values_come_back_and_reach_every_row_and_limit() {
    let mut cover = Cover::default();
    let mut rng = Rng::new(0x34720);
    for round in 0..900 {
        let m = [1, 2, 3, 4, 8, 16][round % 6];
        let chroma = round % 3 == 2;
        let symbols = random_symbols(&mut rng, m, chroma);
        let (bits, c) = substream(&symbols, m);
        cover.add(&c);
        let got = dec(&bits, symbols.len(), m);
        assert_eq!(got.as_ref().ok(), Some(&symbols), "round {round}: {got:?}");
    }
    assert!(cover.rows.iter().all(|&n| n > 0), "{cover:?}");
    assert!(cover.kp_low > 0, "{cover:?}");
    assert!(cover.krp_low > 0 && cover.krp_high > 0, "{cover:?}");
    assert_eq!(cover.kr_max, 10, "{cover:?}");
}

#[test]
fn a_long_zero_run_takes_kp_to_its_cap_and_k_to_10() {
    let mut seg = vec![0; 3000];
    seg.push(1);
    let (bits, cover) = substream(&seg, 16);
    assert_eq!(dec(&bits, seg.len(), 16).unwrap(), seg);
    assert!(cover.kp_high > 0 && cover.k_max == 10, "{cover:?}");
}

#[test]
fn large_values_and_the_state_limits() {
    // Every magnitude up to the cap at kr 10 (unary 4095), signs both ways, zeros between.
    let mut e = Enc::new();
    let mut seg = vec![4000; 40];
    seg.extend([
        4_000_000, -4_190_000, 0, 0, 1, 0, 0, -1, 0, 1, 1, -1, 1, 0, 5,
    ]);
    e.segment(&seg);
    let bits = e.w.out.clone();
    assert_eq!(dec(&bits, seg.len(), 16).unwrap(), seg);
    assert_eq!(e.cover.kr_max, 10);
}

#[test]
fn a_value_can_reach_the_largest_magnitude() {
    // kr 10 after the 40 values above: (4095 << 10) + 1023 is the largest value of a row 5 word.
    let mut e = Enc::new();
    let mut seg = vec![4000; 40];
    seg.push((1 << 22) - 1);
    e.segment(&seg);
    assert_eq!(dec(&e.w.out, seg.len(), 16).unwrap(), seg);
}

#[test]
fn kp_stops_at_160_and_a_zero_word_at_k_10_is_1024_zeros() {
    // §10: kp is clamped to 160, k = kp >> 4, a `0` word is 2^k zeros. Written by hand, 3421
    // values, one segment (m = 240):
    //  16 `0` words: 2 2 2 4 8 8 16 16 32 64 64 128 256 256 512 512 = 1882 zeros, kp 8 + 160 =
    //    168 clamped to 160 (k 10); one more `0` word: 1024 zeros (2906 in all), kp stays 160;
    //  `1`, run 0 in 10 bits, sign `0`, GR(1) of 0 (`0 0`): value 1 at 2906; kp 146 (k 9), kr 0;
    //  `0` word: 512 zeros, kp 156 (k 9); `1`, run 1 in 9 bits (3419), sign `1`, GR(0) of 0:
    //  value -1 at 3420. A cap of 164 or more leaves kp 150 or more after the value, so the next
    //  `0` word is 1024 zeros, not 512; a k clamped at 9 makes the first `0` word of k 10 512
    //  zeros. The second decoder (ind.py) gives the same two values.
    let bits = bs("0000000000000000 0  1 0000000000 0 0 0   0  1 000000001 1 0");
    let mut want = vec![0; 3421];
    want[2906] = 1;
    want[3420] = -1;
    assert_eq!(dec(&bits, 3421, 240).unwrap(), want);
}

#[test]
fn krp_stops_at_0() {
    // §10: krp is clamped to 0 .. 80. kr 0 from krp 3 (start 4, unary 0 of a value: 4 - 1), kp 0
    // after the first value, so every value that follows is in the row k = 0, kr < 3:
    //  1: `1 0 0 0 0`, krp 3; -1: `1 1 0`, krp 2; 1: `1 0 0` krp 1; 1: krp 0; 1: krp 0 (-1 clamped);
    //  9: `1 0`, unary 8 (`11111111 0`), krp 0 + 8 - 1 = 7, kr 0 (a floor of 1 gives 8, kr 1);
    //  2: `1 0 10`, unary 1, no remainder bit at kr 0; 1: `1 0 0`.
    // The second decoder (ind.py) gives these eight values.
    let bits = bs("1 0 0 0 0  1 1 0  1 0 0  1 0 0  1 0 0  1 0 11111111 0  1 0 10  1 0 0");
    assert_eq!(dec(&bits, 8, 1).unwrap(), [1, -1, 1, 1, 1, 9, 2, 1]);
}

#[test]
fn krp_stops_at_80_and_kr_at_10() {
    // §10: krp is clamped to 0 .. 80 (kr 10). A first value with unary 100: krp 4 + 99 clamped to
    // 80, kr 10, kp 0: 201 = (100 << 1) + 1. Then in the row k = 0, kr >= 3: 3 (sign `0`, unary 0,
    // 10 remainder bits, krp 79, kr 9) and -7 (sign `1`, unary 0, 9 remainder bits). An unclamped
    // krp (84, 88) reads 10 bits for -7. The second decoder (ind.py) gives [201, 3, -7].
    let text = format!("100 {} 0 0  0 0 0000000011  1 0 000000111", "1".repeat(100));
    assert_eq!(dec(&bs(&text), 3, 1).unwrap(), [201, 3, -7]);
}

#[test]
fn kr_is_recomputed_when_krp_does_not_move_and_kp_stops_at_0() {
    // §10: after every magnitude kr = krp >> 3, also when the unary part is 1 and krp stays. The
    // start has kr 1 with krp 4 (4 >> 3 is 0). 3: `1 0 0`, GR(1) of 2 (`10 0`): krp 4, kr 0, kp 0.
    // Then 2: k = 0, kr 0: `1 0`, GR(0) of 1 (`10`): with kr 1 kept, a remainder bit is read.
    assert_eq!(dec(&bs("1 0 0 10 0  1 0 10"), 2, 1).unwrap(), [3, 2]);
    // kp stops at 0: 1 at 0 (kp 8 - 14 clamped to 0), then in the row k = 0, kr 0: zero (kp 6),
    // zero (12), 1 (`1 0 0`, kp 8), zero (14, k still 0), zero (20, k 1), then `1`, run 0, 1.
    // A floor of 2 gives kp 2, 8, 14, 10, 16: k 1 a word early.
    assert_eq!(
        dec(&bs("1 0 0 0 0  0 0  1 0 0  0 0  1 0 0 0"), 7, 1).unwrap(),
        [1, 0, 0, 1, 0, 0, 1]
    );
}

#[test]
fn the_moves_of_kp_in_the_rows_with_k_over_0_and_kr_under_3() {
    // §10 moves: `0` word +10, `1` word -14, zero at k = 0 +6, value at k = 0 -4; k = kp >> 4.
    // m = 10, ten values. kp 8: three `0` words (6 zeros, kp 38, k 2); `1`, run 0 in 2 bits,
    // sign `0`, GR(1) of 0: 1 at 6 (kp 24, k 1, krp 3, kr 0); `1`, run 0, sign, unary 0: 1 at 7
    // (kp 10, k 0); `0`: zero at 8 (kp 16, k 1); `1 0 0 0`: 1 at 9.
    assert_eq!(
        dec(&bs("0 0 0  1 00 0 0 0  1 0 0 0  0  1 0 0 0"), 10, 10).unwrap(),
        [0, 0, 0, 0, 0, 0, 1, 1, 0, 1]
    );
    // kp 0 after a first 1, then three zeros at +6: 6, 12, 18 (k 1 only after the third).
    assert_eq!(
        dec(&bs("1 0 0 0 0  0 0 0  1 0 0 0"), 5, 1).unwrap(),
        [1, 0, 0, 0, 1]
    );
    // `0` word: kp 18; `1` -14: 4 (k 0), 1 at 2; zero 10; value `1 0 0` -4: 6; zeros 12, 18 (k 1);
    // `1 0 0 0`: 1 at 7.
    assert_eq!(
        dec(&bs("0  1 0 0 0 0  0  1 0 0  0  0  1 0 0 0"), 8, 8).unwrap(),
        [0, 0, 1, 0, 1, 0, 0, 1]
    );
}

#[test]
fn the_moves_of_kp_in_the_row_with_k_0_and_kr_from_3() {
    // §10: with k = 0 and kr >= 3 there is no flag: sign, GR(kr) of the magnitude, kp +4 for a
    // zero, -4 for a non-zero. Nine values, one segment (m = 1).
    // Two `0` words (4 zeros, kp 28); `1`, run 0, sign `0`, unary 40 (`1`s, `0`), remainder `0`:
    // 81, kp 14 (k 0), krp 4 + 39 = 43, kr 5.
    // 32: sign `0`, unary 1 (`10`), 5 remainder bits: kp 10; zero (`0 0 00000`): kp 14, krp 42;
    // zero: kp 18 (k 1), krp 41; `1`, run 0, sign `0`, unary 0, 5 bits: 1 at 8.
    // A move of +2 or +6 for a zero, or -2 for a non-zero, puts kp elsewhere: with -2 the first
    // zero already reaches 16 and the next word is read with k 1, not 0. The bits are not
    // `enc.rs`'s: written by hand and checked against the second decoder (ind.py).
    let text = format!(
        "0 0  1 0 0 {} 0 0   0 10 00000  0 0 00000  0 0 00000  1 0 0 0 00000",
        "1".repeat(40)
    );
    assert_eq!(
        dec(&bs(&text), 9, 1).unwrap(),
        [0, 0, 0, 0, 81, 32, 0, 0, 1]
    );
    // 121 (unary 60, kp 0, krp 63, kr 7); three zeros (`0 0 0000000`: kp 4, 8, 12, krp 60); -5
    // (`1 0 0000101`: kp 8); zeros 12, 16 (k 1 after the second); `1`, run 0, sign, unary 0, 7 bits.
    let z = "0 0 0000000";
    let text = format!(
        "100 {} 0 0 {z} {z} {z} 1 0 0000101 {z} {z} 1 0 0 0 0000000",
        "1".repeat(60)
    );
    assert_eq!(dec(&bs(&text), 8, 1).unwrap(), [121, 0, 0, 0, -5, 0, 0, 1]);
}

#[test]
fn a_stream_that_is_exactly_its_bytes_is_read_and_a_whole_byte_more_is_not() {
    // §10: a stream with 8 or more bits left after its last value is refused. `1 0 0 111 0 0` is
    // 8 bits: GR(1) of 6 is `111 0`, remainder `0`: value 7.
    let full = bs("1 0 0 111 0 0");
    assert_eq!(dec(&full, 1, 1).unwrap(), [7]);
    let mut over = full.clone();
    over.push(0);
    coder_fault(&over, 1, 1, &["8 bits left"]);
    // Fewer than 8 left are padding: 5 bits of stream, 3 left.
    assert_eq!(dec(&bs("1 0 0 0 0"), 1, 1).unwrap(), [1]);
}

#[test]
fn every_left_over_bit_must_be_0() {
    // 9, 10, 11 bits of stream: 7, 6, 5 bits left in the second byte, each set alone. Values 9
    // (`1 0 0`, unary 4, `0`, remainder `0`), 11, 13: GR(1) with unary 4, 5, 6.
    for (text, value, left) in [
        ("1 0 0 1111 0 0", 9, 7),
        ("1 0 0 11111 0 0", 11, 6),
        ("1 0 0 111111 0 0", 13, 5),
    ] {
        let bits = bs(text);
        assert_eq!(dec(&bits, 1, 1).unwrap(), [value]);
        for b in 0..left {
            let mut set = bits.clone();
            set[1] |= 1 << b;
            // Bit `8 + 7 - b` of the stream is the only one set.
            let at = format!("is 1: bit {} of 16", 15 - b);
            coder_fault(&set, 1, 1, &["a bit left", &at]);
        }
    }
}

#[test]
fn the_last_value_of_the_second_segment_is_not_0() {
    // m = 1, count 18: 16 zeros in the first segment, then 3 and 0. The coder ends on a 0: the
    // last of the list, though the list is over 16 m.
    coder_fault(&bs("00000 000  1 0 0 10 0  0"), 18, 1, &["value 17 is 0"]);
}

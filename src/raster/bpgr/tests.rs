//! One `BPGR` stream (MDI-FORMAT §12): made-up values, streams derived by hand from the spec's
//! words, every refusal, hostile bytes. No real data: every value is invented.

use crate::enc::bpgr::{encode, head, with_bits};
use crate::enc::{BitWriter, Rng};
use crate::raster::bpgr::{self, MAX_PLANES, MAX_VALUES, Stream};
use crate::refusal::{Code, Refusal};

fn dec(data: &[u8], n: usize) -> Result<Stream, Refusal> {
    bpgr::decode(data, n)
}

/// Bits written as text ("001 0101"), spaces ignored, padded with zeros to a byte.
fn bs(s: &str) -> Vec<u8> {
    let mut w = BitWriter::default();
    for c in s.chars().filter(|c| !c.is_whitespace()) {
        w.put(u64::from(c == '1'), 1);
    }
    w.out
}

/// A stream of `planes` planes and `n` values whose bits are the text `bits`.
fn hand(planes: u32, n: usize, bits: &str) -> Vec<u8> {
    with_bits(planes, n as u32, &bs(bits))
}

/// The stream is refused `blct-positions`, with `words` in its detail.
fn refused(r: Result<Stream, Refusal>, words: &str) {
    match r {
        Ok(s) => panic!(
            "decoded {} values, wanted a refusal ({words})",
            s.values.len()
        ),
        Err(e) => {
            assert_eq!(e.code, Code::BlctPositions, "{e}");
            assert!(
                e.detail.contains(words),
                "detail {:?} lacks {words:?}",
                e.detail
            );
        }
    }
}

fn values_of(s: &[u8], n: usize) -> Vec<i32> {
    dec(s, n).expect("decodes").values
}

// ---------------------------------------------------------------------------------------------
// Streams derived by hand from the spec's words (no table of the decoder or the encoder)

#[test]
fn hand_derived_streams() {
    // 3 values, 1 plane, all zero: c = 8, k = 2: `0` leaves the next 4 zero (it may run past the
    // last): one bit, then 7 pad bits. One byte of bits: the stream is the 21 header bytes + 1.
    let s = hand(1, 3, "0");
    assert_eq!(
        dec(&s, 3).unwrap(),
        Stream {
            values: vec![0; 3],
            used: 22
        }
    );
    // One value, `1` (a run ends in a value), sign 0, r = 0 in k = 2 bits: +1. Sign 1: -1.
    assert_eq!(values_of(&hand(1, 1, "1 0 00"), 1), [1]);
    assert_eq!(values_of(&hand(1, 1, "1 1 00"), 1), [-1]);
    assert_eq!(hand(1, 1, "1 1 00").get(21..), Some(&[0xc0][..]));
    // 4 values 2, -1, 0, 3 in 2 planes. Plane 1 (the 2s bit): zeros are all four, 2 and 3 turn on.
    //   c = 8, k = 2: `1` sign 0 r = 00 (the first). c = 3, k = 0: `0` skips one (-1 is still
    //   zero here), c = 5, k = 1: `1` sign 0 r = 1 (skips the 0 value, the 3 turns on): 8 bits.
    // Plane 0: refinement for 2 and 3: bits 0, 1. Zeros are -1 and 0: c = 8 again: `1` sign 1
    //   r = 00 (-1 turns on), c = 3, k = 0: `0` skips the last: 7 bits, 1 pad bit.
    let s = hand(2, 4, "1 0 00  0  1 0 1   01 1 1 00 0");
    assert_eq!(s.get(21..), Some(&[0x85, 0x70][..]));
    assert_eq!(
        dec(&s, 4).unwrap(),
        Stream {
            values: vec![2, -1, 0, 3],
            used: 23
        }
    );
    // n = 20, one plane: `0` `0` `0` (c = 8, 11, 14: k = 2, 2, 3: 4 + 4 + 8 = 16 zeros skipped),
    // then c = 17, k = 4: `1` sign 0 r = 0001 (the one after one more zero turns on, index 17),
    // c = 12, k = 3: `0` skips the last two. A counter that rose by 2 would read k = 3 here.
    let s = hand(1, 20, "000 1 0 0001 0");
    let mut want = vec![0; 20];
    want[17] = 1;
    assert_eq!(
        dec(&s, 20).unwrap(),
        Stream {
            values: want,
            used: 23
        }
    );
    // 6 values, one plane: `1` 0 00 (first, +1), c = 3, k = 0: `1` 1 (no r bits: the next, -1),
    // k = 0 stays 0 and c stays 3: `0` skips one (index 2), c = 5, k = 1: `1` 0 1 (skips index 3,
    // index 4 is +1), c = 0, k = 0: `0` skips the last.
    let s = hand(1, 6, "1 0 00  1 1  0  1 0 1  0");
    assert_eq!(s.get(21..), Some(&[0x8d, 0x40][..]));
    assert_eq!(
        dec(&s, 6).unwrap(),
        Stream {
            values: vec![1, -1, 0, 0, 1, 0],
            used: 23
        }
    );
    // No zero value left in plane 0: no run bit is read at all, only the two refinement bits.
    // Plane 1: `1` 0 00 (+), c = 3: `1` 1 (-): 6 bits and 2 pad. Plane 0: 3 = 11, 2 = 10: bits 1 0.
    let s = hand(2, 2, "1 0 00 1 1  00  1 0");
    assert_eq!(s.get(21..), Some(&[0x8c, 0x80][..]));
    assert_eq!(
        dec(&s, 2).unwrap(),
        Stream {
            values: vec![3, -2],
            used: 23
        }
    );
    // The counter starts at 8 again in each plane. [1, 0, 2] in 2 planes. Plane 1: all three are
    // zero, c = 8, k = 2: `1` 0 10 (r = 2: the third turns on, a value of 2): 4 bits, 4 pad.
    // Plane 0 (c = 8 again, not the 3 plane 1 ended on): refinement of the 2: `0`; the zeros are
    // the first two: `1` 0 00 (the first is +1), c = 3, k = 0: `0` skips the other.
    let s = hand(2, 3, "1 0 10 0000  0  1 0 00  0");
    assert_eq!(dec(&s, 3).unwrap().values, [1, 0, 2]);
}

#[test]
fn n_of_zero_values_is_a_header_and_the_byte_b() {
    for planes in [0, 5] {
        let s = encode(&[], planes);
        assert_eq!(s.len(), 21);
        assert_eq!(
            dec(&s, 0).unwrap(),
            Stream {
                values: vec![],
                used: 21
            }
        );
    }
}

#[test]
fn no_planes_are_zeros_and_read_no_bit() {
    // The bytes after it are the next stream's.
    let mut s = head(0, 3);
    s.extend([0, 0xff]);
    assert_eq!(
        dec(&s, 3).unwrap(),
        Stream {
            values: vec![0; 3],
            used: 21
        }
    );
    // The byte equal to B is there for 0 planes as well.
    s[20] = 1;
    refused(dec(&s, 3), "the byte after the header is 1, B is 0");
    refused(dec(&head(0, 3), 3), "stream is 20 bytes");
}

#[test]
fn a_zero_run_past_the_last_value_ends_the_plane_and_a_next_stream_starts_at_the_next_byte() {
    // 10 zeros in 1 plane: c = 8, 11 (k = 2: 4 + 4), then k = 3 skips 8, past the end: 3 bits.
    let a = hand(1, 10, "000");
    let b = encode(&[7, -3], 3);
    let mut both = a.clone();
    both.extend(&b);
    both.extend([0xde, 0xad]);
    let first = dec(&both, 10).unwrap();
    assert_eq!((first.values, first.used), (vec![0; 10], a.len()));
    assert_eq!(a.len(), 22);
    let second = dec(both.get(first.used..).unwrap(), 2).unwrap();
    assert_eq!((second.values, second.used), (vec![7, -3], b.len()));
}

// ---------------------------------------------------------------------------------------------
// Round trips

fn check(values: &[i32], planes: u32) {
    let s = encode(values, planes);
    let got = dec(&s, values.len()).unwrap_or_else(|e| panic!("{e}: {values:?} in {planes}"));
    assert_eq!(got.values, values, "planes {planes}");
    assert_eq!(got.used, s.len(), "planes {planes}");
}

#[test]
fn made_up_values_come_back_in_every_number_of_planes() {
    let mut rng = Rng::new(5);
    for planes in 1..=MAX_PLANES {
        let top = (1i32 << planes) - 1;
        // Zeros, one value alone at the start, middle and end, both signs, the extremes.
        for n in [1usize, 2, 3, 5, 8, 17, 100] {
            check(&vec![0; n], planes);
            for at in [0, n / 2, n - 1] {
                for v in [1, -1, top, -top, top / 2 + 1, -(top / 2 + 1)] {
                    let mut vals = vec![0; n];
                    vals[at] = v;
                    check(&vals, planes);
                }
            }
            check(&vec![top; n], planes);
            check(&vec![-top; n], planes);
            // Random magnitudes of every length, a third of them zero.
            for round in 0..6 {
                let vals: Vec<i32> = (0..n)
                    .map(|_| {
                        if rng.chance(1, 3) && round < 4 {
                            return 0;
                        }
                        let bits = rng.below(u64::from(planes) + 1) as u32;
                        let m = (rng.next_u64() & ((1u64 << bits) - 1)) as i32;
                        if rng.chance(1, 2) { -m } else { m }
                    })
                    .collect();
                check(&vals, planes);
            }
        }
    }
}

#[test]
fn long_runs_of_zeros_and_sparse_values() {
    let mut rng = Rng::new(8);
    for (n, ones) in [(1000usize, 0usize), (1000, 1), (5000, 3), (5000, 40)] {
        let mut vals = vec![0i32; n];
        for _ in 0..ones {
            let at = rng.below(n as u64) as usize;
            let m = 1 + rng.below(8000) as i32;
            vals[at] = if rng.chance(1, 2) { -m } else { m };
        }
        check(&vals, 13);
    }
}

#[test]
fn a_page_of_a_million_marks_comes_back() {
    let n = MAX_VALUES;
    // All zero in 16 planes: the longest run, 2^20 and over, past the end of every plane.
    check(&vec![0; n], 16);
    // Sparse, with the first and last values set.
    let mut rng = Rng::new(3);
    let mut vals = vec![0i32; n];
    for _ in 0..2000 {
        let m = 1 + rng.below(65_534) as i32;
        vals[rng.below(n as u64) as usize] = if rng.chance(1, 2) { -m } else { m };
    }
    vals[0] = 65_535;
    vals[n - 1] = -65_535;
    check(&vals, 16);
}

// ---------------------------------------------------------------------------------------------
// The vector: made-up values, their stream and values as hashes fixed once

/// FNV-1a, 64 bits.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// 3000 values in 13 planes: a third zero, a long blank stretch, the extremes, every magnitude
/// length, both signs.
fn vector_values() -> Vec<i32> {
    let mut rng = Rng::new(77);
    let mut v: Vec<i32> = (0..3000)
        .map(|i| {
            if (1000..1700).contains(&i) || rng.chance(1, 3) {
                return 0;
            }
            let bits = 1 + rng.below(13) as u32;
            let m = 1 + (rng.next_u64() % ((1u64 << bits) - 1).max(1)) as i32;
            if rng.chance(1, 2) { -m } else { m }
        })
        .collect();
    v[0] = 8191;
    v[1] = -8191;
    v[2999] = -1;
    v
}

const VECTOR_LEN: usize = 2323;
const VECTOR_STREAM_FNV: u64 = 2_274_095_307_727_361_553;
const VECTOR_VALUES_FNV: u64 = 16_175_168_356_780_847_305;

#[test]
fn a_made_up_stream_holds_every_constant_of_the_coder_in_both_directions() {
    // A constant changed in the decoder and the encoder together changes the stream's hash; one
    // changed in the decoder alone changes the values. The stream was made by `tests/enc`, and
    // `probes/blc-34718/bpgr_dec.py` was run on it once: the same values, ending on the last byte.
    let vals = vector_values();
    let s = encode(&vals, 13);
    let le: Vec<u8> = vals.iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(
        (s.len(), fnv(&s), fnv(&le)),
        (VECTOR_LEN, VECTOR_STREAM_FNV, VECTOR_VALUES_FNV),
        "stream length, stream and values"
    );
    let got = dec(&s, vals.len()).unwrap();
    assert_eq!(
        fnv(&got
            .values
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>()),
        VECTOR_VALUES_FNV
    );
    assert_eq!((got.values, got.used), (vals, s.len()));
}

// ---------------------------------------------------------------------------------------------
// Refusals

#[test]
fn a_count_over_the_cap_is_refused_before_anything_is_allocated() {
    let s = encode(&[1], 1);
    refused(dec(&s, MAX_VALUES + 1), "1000001 values, at most 1000000");
    refused(dec(&s, usize::MAX), "values, at most 1000000");
    // The stream's own count is not what is allocated: a header that claims 4 billion is the
    // wrong count, not a 16 GB list.
    let mut t = head(1, u32::MAX);
    t.push(1);
    t.push(0);
    refused(dec(&t, 1), "count is 4294967295, expected 1");
}

#[test]
fn each_header_field_is_checked_and_its_value_named() {
    let good = encode(&[1, 0, -2], 2);
    let with = |at: usize, v: u8| {
        let mut t = good.clone();
        t[at] = v;
        t
    };
    refused(dec(&with(0, 21), 3), "header size is 21, not 20");
    refused(dec(&with(1, 1), 3), "header size is 276, not 20");
    refused(dec(&with(2, 111), 3), "header version is 111, not 110");
    refused(dec(&with(3, 1), 3), "header version is 366, not 110");
    refused(
        dec(&with(4, b'X'), 3),
        "token is [58, 50, 47, 52], not BPGR",
    );
    refused(dec(&with(7, b'S'), 3), "not BPGR");
    refused(dec(&with(8, 3), 3), "header field at byte 8 is 3, not 2");
    refused(
        dec(&with(11, 1), 3),
        "header field at byte 8 is 16777218, not 2",
    );
    refused(
        dec(&with(12, 0), 3),
        "the byte after the header is 2, B is 0",
    );
    refused(dec(&with(12, 17), 3), "B is 17, at most 16");
    refused(dec(&with(15, 1), 3), "B is 16777218, at most 16");
    refused(dec(&with(16, 4), 3), "count is 4, expected 3");
    refused(dec(&with(19, 1), 3), "count is 16777219, expected 3");
    refused(
        dec(&with(20, 3), 3),
        "the byte after the header is 3, B is 2",
    );
    refused(dec(&good, 4), "count is 3, expected 4");
    // B = 16 is the last; the byte after the header is checked against it as well.
    let top = encode(&[65_535], 16);
    assert_eq!(values_of(&top, 1), [65_535]);
    let mut over = top.clone();
    over[12] = 17;
    over[20] = 17;
    refused(dec(&over, 1), "B is 17");
}

#[test]
fn a_cut_header_is_named_by_its_length() {
    let good = encode(&[1], 1);
    for n in 0..21 {
        refused(
            dec(&good[..n], 1),
            &format!("stream is {n} bytes, its header and the byte equal to B are 21"),
        );
    }
}

#[test]
fn a_set_pad_bit_is_refused_in_any_plane() {
    // 1 value in 1 plane, `0` then 7 pad bits: the last of them set.
    refused(
        dec(&with_bits(1, 3, &[0x01]), 3),
        "plane 0: pad bits 0000001, not 0",
    );
    // Plane 1 of a 2-plane stream of zeros, `0` and pad: the first pad bit set, then plane 0.
    refused(
        dec(&with_bits(2, 3, &[0x40, 0x00]), 3),
        "plane 1: pad bits 1000000, not 0",
    );
    refused(
        dec(&with_bits(2, 3, &[0x00, 0x20]), 3),
        "plane 0: pad bits 0100000, not 0",
    );
    // After a refinement bit, with the pad of 5 bits: `1 0 00` (+1) / plane 0 refinement `0`, then
    // the zero list is empty, so the pad is 7 bits.
    let mut s = hand(2, 1, "1 0 00");
    s.push(0x01);
    refused(dec(&s, 1), "plane 0: pad bits 0000001, not 0");
}

#[test]
fn data_that_runs_out_is_refused_where_it_does() {
    // No bit at all for the first run word.
    refused(
        dec(&with_bits(1, 1, &[]), 1),
        "plane 0: data ran out in a run word",
    );
    // A `1` word with its sign and k = 2 bits cut: after 6 `0` words (96 zeros skipped, c = 26,
    // k = 6) the 7th word is `1` sign 0 and six bits, of which the byte holds none.
    let s = hand(1, 100, "000000 1 1");
    refused(dec(&s, 100), "plane 0: data ran out in a run's 6 bits");
    // The sign missing: 7 `0` words (c = 8 to 26: 160 zeros skipped, k = 7 next), then the `1` is
    // the last bit of the last byte.
    let s = hand(1, 300, "0000000 1");
    refused(dec(&s, 300), "plane 0: data ran out in a sign");
    // A refinement bit missing: plane 1 is `1 0 00` + 4 pad, plane 0 needs its refinement bit.
    let s = hand(2, 1, "1 0 00");
    assert_eq!(s.len(), 22);
    refused(dec(&s, 1), "plane 0: data ran out in a refinement bit");
}

#[test]
fn a_run_that_points_past_the_last_zero_value_is_refused() {
    // 2 zeros, `1` 0 and r = 3 (k = 2): the 4th zero value, which is not there.
    refused(
        dec(&hand(1, 2, "1 0 11"), 2),
        "plane 0: a run of 3 zeros points past the last zero value (0 of 2 dealt with)",
    );
    // r = 2 is the third: also past; r = 1 is the last: fine.
    refused(dec(&hand(1, 2, "1 0 10"), 2), "a run of 2 zeros");
    assert_eq!(values_of(&hand(1, 2, "1 0 01"), 2), [0, 1]);
    // After a `0` word that skipped 4 of 6: r = 2 would be the 7th zero value (past), r = 1 the 6th.
    refused(
        dec(&hand(1, 6, "0 1 0 10"), 6),
        "a run of 2 zeros points past the last zero value (4 of 6 dealt with)",
    );
    assert_eq!(values_of(&hand(1, 6, "0 1 0 01"), 6), [0, 0, 0, 0, 0, 1]);
    // In a later plane, where fewer values are zero: plane 1 turns the first on and skips the
    // second (`0` at k = 0); plane 0 has the refinement bit `0`, one zero, and a run of 1 past it.
    refused(
        dec(&hand(2, 2, "1 0 00 0 000  0  1 0 01"), 2),
        "plane 0: a run of 1 zeros",
    );
}

#[test]
fn a_stream_cut_at_every_byte_is_refused_and_one_byte_longer_is_not_read() {
    let mut rng = Rng::new(12);
    let vals: Vec<i32> = (0..60)
        .map(|_| {
            if rng.chance(1, 2) {
                0
            } else {
                rng.below(200) as i32 - 100
            }
        })
        .collect();
    let s = encode(&vals, 7);
    for n in 0..s.len() {
        let e = dec(&s[..n], vals.len()).expect_err("a cut stream");
        assert_eq!(e.code, Code::BlctPositions, "cut at {n}: {e}");
    }
    let mut longer = s.clone();
    longer.push(0xff);
    let got = dec(&longer, vals.len()).unwrap();
    assert_eq!((got.values, got.used), (vals, s.len()));
}

// ---------------------------------------------------------------------------------------------
// Hostile input

#[test]
fn random_bytes_and_flipped_bits_never_panic() {
    let mut rng = Rng::new(31);
    let vals: Vec<i32> = (0..200)
        .map(|i| if i % 3 == 0 { i - 100 } else { 0 })
        .collect();
    let s = encode(&vals, 9);
    let (mut ok, mut bad) = (0, 0);
    let mut one = |t: &[u8], n: usize| match dec(t, n) {
        Ok(got) => {
            assert!(got.used <= t.len() && got.values.len() == n);
            assert!(got.values.iter().all(|v| v.unsigned_abs() < 1 << 9));
            ok += 1;
        }
        Err(e) => {
            assert_eq!(e.code, Code::BlctPositions);
            bad += 1;
        }
    };
    // Every bit of a good stream flipped, header included.
    for at in 0..s.len() * 8 {
        let mut t = s.clone();
        t[at / 8] ^= 0x80 >> (at % 8);
        one(&t, vals.len());
    }
    // Random data behind a good header, for many planes and counts, some very long.
    for round in 0..4000 {
        let planes = 1 + (round % 16) as u32;
        let n = [0usize, 1, 2, 7, 100, 5000, MAX_VALUES][round % 7];
        let data: Vec<u8> = (0..rng.below(300)).map(|_| rng.byte()).collect();
        one(&with_bits(planes, n as u32, &data), n);
    }
    // Random bytes alone.
    for _ in 0..2000 {
        let data: Vec<u8> = (0..rng.below(60)).map(|_| rng.byte()).collect();
        one(&data, rng.below(50) as usize);
    }
    assert!(ok > 0 && bad > 0, "{ok} {bad}");
}

//! Band placement: a tile derived by hand, spot values of the layout, random whole strips against
//! the reference placement, and hostile bytes.

use super::enc::{Sub, strip, substream, tile};
use super::reference::{random_symbols, strip_of};
use super::{bands_of, bs, page, refused};
use crate::enc::{Rng, fnv};
use crate::raster::ptc::band::{Band, decode_band};
use crate::raster::ptc::layout::Header;
use crate::refusal::{Code, Refusal};

/// A made-up strip of random substreams and the planes it must decode to, band by band.
fn random_strip(seed: u64, w: u32, h: u32, comps: u16) -> (Vec<u8>, Vec<Vec<Band>>) {
    let mut rng = Rng::new(seed);
    strip_of(w, h, comps, 0x4cd36, |m, chroma| {
        random_symbols(&mut rng, m, chroma)
    })
}

#[test]
fn a_tile_derived_by_hand_lands_where_the_layout_says() {
    // Width 32, height 32: two bands, one tile of luma m = 2, chroma m = 1.
    // Y: [5, 0, -2] (the stream of the coder's hand test): DCs 5, 5; LP j = 1 of macroblock 0.
    let y = Sub {
        count: 3,
        bits: bs("1 0 0 110 0  0  1 1 10"),
    };
    // Co: [43, 0, -5]: DC 43; LP j = 2, position (0, 1).
    let co = Sub {
        count: 3,
        bits: bs(&format!("100 {} 0 0  0 0 000  1 1 10 00", "1".repeat(21))),
    };
    // Cg: 16 zeros and a 3: the first HP value, position (1, 0) of block (0, 0).
    let cg = Sub {
        count: 17,
        bits: bs("00000 000  1 0 0 10 0"),
    };
    let empty = tile(&[
        Sub {
            count: 0,
            bits: vec![],
        },
        Sub {
            count: 0,
            bits: vec![],
        },
        Sub {
            count: 0,
            bits: vec![],
        },
    ]);
    let s = strip(32, 32, 3, 0xd567, &[tile(&[y, co, cg]), empty]);
    let p = page(&s, 32, 32, 3);
    let hd = Header::read(&p).unwrap();
    let mut bands = bands_of(&hd);
    decode_band(&hd, 0, &mut bands).unwrap();
    let at = |c: usize, row: usize, col: usize| bands[c].values[row * bands[c].columns + col];
    assert_eq!(bands[0].columns, 32);
    assert_eq!(bands[1].columns, 16);
    let mut nonzero = vec![];
    for (c, plane) in bands.iter().enumerate() {
        for (i, &v) in plane.values.iter().enumerate() {
            if v != 0 {
                nonzero.push((c, i / plane.columns, i % plane.columns, v));
            }
        }
    }
    assert_eq!(
        nonzero,
        [
            (0, 0, 0, 5),
            (0, 0, 4, -2),
            (0, 0, 16, 5),
            (1, 0, 0, 43),
            (1, 4, 0, -5),
            (2, 0, 1, 3)
        ]
    );
    assert_eq!(at(0, 0, 16), 5);
    // Any band, any order, into the same memory: band 1 is all zeros, then band 0 again.
    decode_band(&hd, 1, &mut bands).unwrap();
    assert!(bands.iter().all(|p| p.values.iter().all(|&v| v == 0)));
    decode_band(&hd, 0, &mut bands).unwrap();
    assert_eq!(bands[0].values[4], -2);
}

#[test]
fn spot_values_of_the_hp_layout_of_a_full_luma_substream() {
    // Width 16 has m = 2 (a right-edge tile is rounded up to even): count 512, symbol h is h + 1.
    let symbols: Vec<i32> = (1..=512).collect();
    let s = strip(
        16,
        16,
        1,
        0xd567,
        &[
            tile(&[Sub {
                count: 512,
                bits: substream(&symbols, 2).0,
            }]),
            tile(&[Sub {
                count: 0,
                bits: vec![],
            }]),
        ],
    );
    let p = page(&s, 16, 16, 1);
    let hd = Header::read(&p).unwrap();
    let mut bands = bands_of(&hd);
    decode_band(&hd, 0, &mut bands).unwrap();
    assert_eq!(bands[0].columns, 32);
    let v = |row: usize, col: usize| bands[0].values[row * 32 + col];
    // DCs are running sums: 1, 1 + 2.
    assert_eq!((v(0, 0), v(0, 16)), (1, 3));
    // LP j = 1, position (1, 0), is symbol 2 + k.
    assert_eq!((v(0, 4), v(0, 20)), (3, 4));
    // HP: group 0 block 0 and block 1 (Hilbert (1, 0)), position (1, 0); group 0 block 5
    // (Hilbert (0, 3)) third position (1, 1); group 1 block 0 position (2, 0); group 3 block 0
    // position (3, 2); the last symbol, group 3 block 31 (macroblock 1, Hilbert (3, 0)) position (3, 3).
    assert_eq!((v(0, 1), v(0, 5), v(13, 1)), (33, 36, 50));
    assert_eq!((v(0, 2), v(2, 3), v(3, 31)), (129, 417, 512));
}

#[test]
fn random_strips_decode_to_the_reference_planes_in_any_band_order() {
    let sizes = [
        (1, 40, 1),
        (31, 33, 3),
        (32, 32, 3),
        (33, 70, 1),
        (96, 20, 3),
        (257, 40, 3),
        (300, 70, 3),
    ];
    for (i, &(w, h, comps)) in sizes.iter().enumerate() {
        let (s, want) = random_strip(100 + i as u64, w, h, comps);
        let p = page(&s, w, h, comps);
        let hd = Header::read(&p).unwrap();
        let mut bands = bands_of(&hd);
        let order: Vec<usize> = (0..hd.bands()).rev().chain(0..hd.bands()).collect();
        for b in order {
            decode_band(&hd, b, &mut bands).unwrap();
            assert_eq!(bands, want[b], "{w} x {h} band {b}");
        }
    }
}

/// The strip (seed 7, 70 × 40, colour) and the planes it decodes to, band by band (little-endian
/// i32, as `decode_band` leaves them), by two hashes taken from a decoder that is not this one: a
/// Python decoder written from MDI-FORMAT §10 alone, run on the strip's bytes, gave the same
/// strip hash and the same planes hash as these. The hashes pin the layout of the coded values
/// (group, Hilbert and chroma orders, the DC sums) in a state of the coder the hand streams do
/// not all reach.
#[test]
fn a_fixed_strip_decodes_to_a_fixed_hash() {
    let (s, _) = random_strip(7, 70, 40, 3);
    let p = page(&s, 70, 40, 3);
    let hd = Header::read(&p).unwrap();
    let mut bands = bands_of(&hd);
    let mut bytes = vec![];
    for b in 0..hd.bands() {
        decode_band(&hd, b, &mut bands).unwrap();
        for plane in &bands {
            bytes.extend(plane.values.iter().flat_map(|v| v.to_le_bytes()));
        }
    }
    assert_eq!(
        (fnv(&s), fnv(&bytes)),
        (0x80a1_ceff_f0af_03ed, 0xa241_d82b_be61_6d07)
    );
}

/// Reads and decodes every band of `s`, whatever a band before it did: the first refusal, if any.
fn run(s: &[u8], w: u32, h: u32, comps: u16) -> Result<(), Refusal> {
    let p = page(s, w, h, comps);
    let hd = Header::read(&p)?;
    let mut bands = bands_of(&hd);
    let mut first = Ok(());
    for b in 0..hd.bands() {
        if let Err(e) = decode_band(&hd, b, &mut bands) {
            first = first.and(Err(e));
        }
    }
    first
}

/// The code of `run`'s refusal; `None` for a strip that decoded.
fn code_of(s: &[u8], w: u32, h: u32, comps: u16) -> Option<Code> {
    run(s, w, h, comps).err().map(|e| e.code)
}

#[test]
fn a_coder_fault_in_any_component_of_any_band_refuses_the_band() {
    // §10: the coder refuses a left-over 1 bit. One DC of 1 (`1 0 0 0 0`) is a good substream; with
    // 3 more bits, the last set, it is not. Width 32, height 32: two bands of one tile.
    let none = || Sub {
        count: 0,
        bits: vec![],
    };
    for comps in [1usize, 3] {
        for band in 0..2 {
            for bad in 0..comps {
                let strip_with = |bits: &str| {
                    let mut subs: Vec<Sub> = (0..comps).map(|_| none()).collect();
                    subs[bad] = Sub {
                        count: 1,
                        bits: bs(bits),
                    };
                    let mut bands = vec![tile(&vec![none(); comps]); 2];
                    bands[band] = tile(&subs);
                    strip(32, 32, comps as u16, 0xd567, &bands)
                };
                let comps = comps as u16;
                let good = strip_with("1 0 0 0 0");
                assert_eq!(code_of(&good, 32, 32, comps), None);
                let s = strip_with("1 0 0 0 0 001");
                refused(
                    run(&s, 32, 32, comps),
                    Code::PtcCoder,
                    &["a bit left at the end is 1"],
                );
                // The band by itself, the others never asked.
                let p = page(&s, 32, 32, comps);
                let hd = Header::read(&p).unwrap();
                let mut bands = bands_of(&hd);
                for b in 0..2 {
                    let r = decode_band(&hd, b, &mut bands);
                    if b == band {
                        refused(r, Code::PtcCoder, &["a bit left"]);
                    } else {
                        assert!(r.is_ok(), "band {b}: {r:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_strip_cut_anywhere_is_refused_and_the_undamaged_strip_decodes() {
    for (w, h, comps) in [(40, 40, 3), (20, 20, 1)] {
        let (s, _) = random_strip(5, w, h, comps);
        assert_eq!(code_of(&s, w, h, comps), None);
        let table_end = 86 + 4 * Header::read(&page(&s, w, h, comps)).unwrap().bands();
        for cut in 0..s.len() {
            // The strip's length fields (20 and 40) say what it was, not what is left.
            let mut c = s[..cut].to_vec();
            assert_eq!(
                code_of(&c, w, h, comps),
                Some(Code::PtcHeader),
                "cut at {cut}"
            );
            if cut >= 86 {
                // With the fields made right a cut leaves a table or a band that is short.
                c[20..24].copy_from_slice(&((cut - 86) as u32).to_le_bytes());
                c[40..44].copy_from_slice(&((cut - 86) as u32).to_le_bytes());
                let want = if cut < table_end {
                    Code::PtcHeader
                } else {
                    Code::PtcLayout
                };
                assert_eq!(
                    code_of(&c, w, h, comps),
                    Some(want),
                    "cut at {cut}, lengths right"
                );
            }
        }
    }
}

#[test]
fn a_changed_byte_is_refused_by_the_part_of_the_strip_it_is_in() {
    // Every byte, to 0, 255 and + 1: a header byte is `ptc-header` (each of the 86 is a constant,
    // a field of a tag or one of a pair), a table byte `ptc-layout` (an offset that breaks its
    // row, or cuts the tiles of the bands beside it wrongly); a body byte is refused by the layout
    // (a length or count) or the coder (bits), or it decodes to other values.
    let (mut decoded, mut layout, mut coder) = (0, 0, 0);
    for (w, h, comps) in [(40, 40, 3), (20, 20, 1)] {
        let (s, _) = random_strip(5, w, h, comps);
        let table_end = 86 + 4 * Header::read(&page(&s, w, h, comps)).unwrap().bands();
        for at in 0..s.len() {
            for v in [0, 255, s[at].wrapping_add(1)] {
                if v == s[at] {
                    continue;
                }
                let mut c = s.clone();
                c[at] = v;
                let code = code_of(&c, w, h, comps);
                match at {
                    _ if at < 86 => {
                        assert_eq!(code, Some(Code::PtcHeader), "byte {at} = {v}");
                    }
                    _ if at < table_end => {
                        assert_eq!(code, Some(Code::PtcLayout), "byte {at} = {v}");
                    }
                    _ => match code {
                        None => decoded += 1,
                        Some(Code::PtcLayout) => layout += 1,
                        Some(Code::PtcCoder) => coder += 1,
                        other => panic!("byte {at} = {v}: {other:?}"),
                    },
                }
            }
        }
    }
    assert!(
        decoded > 0 && layout > 0 && coder > 0,
        "{decoded} {layout} {coder}"
    );
}

#[test]
fn random_payloads_behind_a_good_header_and_random_offsets_are_refused_by_the_layout_or_coder() {
    let mut rng = Rng::new(99);
    for round in 0..300 {
        let n = rng.below(400) as usize;
        let bands: Vec<Vec<u8>> = (0..4)
            .map(|_| (0..n).map(|_| rng.byte()).collect())
            .collect();
        let s = strip(40, 40, 3, 0xd567, &bands);
        let mut t = s.clone();
        for b in 0..4 {
            let at = 86 + 4 * b;
            t[at..at + 4].copy_from_slice(&(rng.below(n as u64 + 4) as u32).to_le_bytes());
        }
        for (what, strip) in [("bytes", &s), ("offsets", &t)] {
            let code = code_of(strip, 40, 40, 3);
            assert!(
                matches!(code, Some(Code::PtcLayout | Code::PtcCoder)),
                "round {round}, {what}: {code:?}"
            );
        }
    }
}

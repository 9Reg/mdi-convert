//! Hostile input to the vector reader (spec 0001 §10.1): a good made-up page, holding one record of
//! every type, is cut at every byte, has each bit of its strip header and of the first 108 bytes of
//! its EMF header flipped, and has its record sizes and counts randomised from a fixed seed. Every
//! case ends `Ok` or `Err(Refusal)`, never a panic, and never holds more than a §8 cap. A larger
//! run of the random cases is `#[ignore]`d.

mod common;
mod enc;

use enc::Rng;
use enc::emf::*;
use mdi_convert::emf::{Reader, Record};
use mdi_convert::limits;
use mdi_convert::refusal::{Code, Refusal};

/// What a walk gave: the records, or the refusal, and the §8 caps checked on either.
fn walked(emf: &[u8]) -> Result<usize, Refusal> {
    let mut reader = Reader::new();
    let mut records = reader.records(emf)?;
    let mut n = 0usize;
    let result = loop {
        match records.next_record() {
            Ok(Some(_)) => n += 1,
            Ok(None) => break Ok(n),
            Err(e) => break Err(e),
        }
    };
    let walked = records.walked();
    assert!(
        walked <= limits::MAX_EMF_RECORDS,
        "{walked} records walked, past the cap"
    );
    // Each record is 8 bytes or more and the header 132, so no walk counts more than the bytes hold:
    // a counter that ran away on a damaged page fails here, whatever the cap.
    assert!(
        walked <= emf.len() as u64 / 8,
        "{walked} records counted in {} bytes",
        emf.len()
    );
    // The header and each record given are counted; a walk that went on to EOF counts it too, and
    // one that stopped counts the record it stopped at at most.
    match &result {
        Ok(n) => assert_eq!(
            walked,
            *n as u64 + 2,
            "a whole walk counts header, records, EOF"
        ),
        Err(_) => assert!(
            (n as u64 + 1..=n as u64 + 2).contains(&walked),
            "{walked} counted after {n} records and a refusal"
        ),
    }
    result
}

/// A refusal of the vector reader is one of these two codes.
#[track_caller]
fn only_vector_codes(r: &Result<usize, Refusal>) {
    if let Err(e) = r {
        assert!(
            matches!(e.code, Code::NotEmf | Code::TooLarge),
            "a walk refused with {:?}",
            e
        );
        assert!(!e.detail.is_empty());
    }
}

fn page() -> Vec<Vec<u8>> {
    every_type()
}

// ---------------------------------------------------------------- cuts

#[test]
fn the_strip_cut_at_every_byte_is_refused_never_a_panic() {
    let emf = emf_of(&page());
    let s = strip(&emf);
    for n in 0..s.len() {
        let r = Reader::new().inflate_strip(&s[..n]);
        let e = r.expect_err(&format!("a strip cut at {n} of {} was taken", s.len()));
        assert!(
            matches!(e.code, Code::StripHeader | Code::Zlib),
            "cut at {n}: {e:?}"
        );
        if n < STRIP_HEADER {
            assert_eq!(e.code, Code::StripHeader, "cut at {n}");
        } else {
            assert_eq!(e.code, Code::Zlib, "cut at {n}");
        }
    }
    let whole = Reader::new().inflate_strip(&s).expect("whole strip");
    assert_eq!(whole.emf(), &emf[..]);
}

#[test]
fn the_emf_cut_at_every_byte_is_not_emf_never_a_panic() {
    let emf = emf_of(&page());
    // Inside the header: its size is more than the stream.
    for n in 0..HEADER_LEN {
        let r = walked(&emf[..n]);
        let e = r.expect_err(&format!("an EMF cut at {n} of {} was taken", emf.len()));
        assert_eq!(e.code, Code::NotEmf, "cut at {n}: {e:?}");
    }
    // After it, nBytes is made the cut length, so the walk's own end rules are the ones met: no
    // EOF at a record's end, under a record's 8 bytes, a record leaving the stream.
    let (mut no_eof, mut under, mut leaves) = (0, 0, 0);
    for n in HEADER_LEN..emf.len() {
        let cut = fix_n_bytes(emf[..n].to_vec());
        let e = walked(&cut).expect_err(&format!("an EMF cut at {n} of {} was taken", emf.len()));
        assert_eq!(e.code, Code::NotEmf, "cut at {n}: {e:?}");
        assert!(!e.detail.contains("nBytes"), "cut at {n}: {e:?}");
        if e.detail.starts_with("no EOF") {
            no_eof += 1;
        } else if e.detail.ends_with("under a record") {
            under += 1;
        } else if e.detail.contains(&format!("in {n} bytes")) {
            leaves += 1;
        } else {
            panic!("cut at {n}: {e:?}");
        }
    }
    // Every record boundary, some cuts of 1 to 7 bytes into a record, and the rest.
    assert_eq!(no_eof, page().len() + 1, "one for each record's end");
    assert!(under > 0 && leaves > under, "{under} {leaves}");
    assert_eq!(walked(&emf).expect("whole"), page().len());
}

// ---------------------------------------------------------------- flipped bits

#[test]
fn each_bit_of_the_strip_header_flipped() {
    let emf = emf_of(&page());
    let s = strip(&emf);
    let mut taken = 0;
    for byte in 0..STRIP_HEADER {
        for bit in 0..8 {
            let mut f = s.clone();
            f[byte] ^= 1 << bit;
            match Reader::new().inflate_strip(&f) {
                Ok(strip) => {
                    taken += 1;
                    // Only field 4 (1 or 3) has a second good value: bit 1 of its low byte.
                    assert_eq!((byte, bit), (12, 1), "a flip at {byte}.{bit} was taken");
                    assert_eq!(strip.emf(), &emf[..]);
                    assert_eq!(strip.header().flags, 1);
                }
                Err(e) => {
                    assert!(
                        matches!(e.code, Code::StripHeader | Code::Zlib | Code::TooLarge),
                        "flip {byte}.{bit}: {e:?}"
                    );
                }
            }
        }
    }
    assert_eq!(taken, 1);
}

#[test]
fn each_bit_of_the_zlib_stream_flipped() {
    // The first 64 bytes of the stream (its header and the first blocks) and its last 4 (the
    // Adler-32): each flip is a `zlib` refusal, or the stream still gives the same EMF.
    let emf = emf_of(&page());
    let s = strip(&emf);
    let z = s.len() - STRIP_HEADER;
    assert!(z > 68, "a stream of {z} bytes");
    let spots: Vec<usize> = (0..64).chain(z - 4..z).collect();
    let (mut refused, mut same) = (0, 0);
    for at in spots {
        for bit in 0..8 {
            let mut f = s.clone();
            f[STRIP_HEADER + at] ^= 1 << bit;
            match Reader::new().inflate_strip(&f) {
                Ok(strip) => {
                    same += 1;
                    assert_eq!(strip.emf(), &emf[..], "flip {at}.{bit} gave another EMF");
                }
                Err(e) => {
                    refused += 1;
                    assert_eq!(e.code, Code::Zlib, "flip {at}.{bit}: {e:?}");
                }
            }
        }
    }
    // Most flips are caught: by the checksum, the blocks or the lengths.
    assert!(refused > 10 * same, "{refused} refused, {same} the same");
}

#[test]
fn each_bit_of_the_first_108_header_bytes_flipped() {
    let emf = emf_of(&page());
    let n = page().len();
    let mut taken = 0;
    for byte in 0..108 {
        for bit in 0..8 {
            let mut f = emf.clone();
            f[byte] ^= 1 << bit;
            let r = walked(&f);
            only_vector_codes(&r);
            // The type, the signature, nBytes and the pixel format's count are checked (its offset
            // only when the count is not 0). The description's offset is always checked and the
            // header holds it at 108, so a small description count fits and is not refused.
            let checked = matches!(byte, 0..=3 | 40..=43 | 48..=51 | 88..=91);
            if checked {
                assert!(r.is_err(), "a flip at {byte}.{bit} was taken");
            }
            if let Ok(got) = r {
                taken += 1;
                // A header size is any from 108 to the stream's (the records start after it), so
                // a flip there may cut the records differently; no other flip changes them.
                if !(4..=7).contains(&byte) {
                    assert_eq!(got, n, "flip {byte}.{bit} changed the records");
                }
            }
        }
    }
    // Bounds, frame, device, nHandles and the like are not form: many flips pass.
    assert!(taken > 100, "{taken}");
}

// ---------------------------------------------------------------- random

/// An edge or random 32-bit value.
fn value(rng: &mut Rng) -> u32 {
    match rng.below(8) {
        0 => 0,
        1 => 1,
        2 => 7,
        3 => u32::MAX,
        4 => 0x8000_0000,
        5 => rng.below(0x1_0000) as u32,
        6 => 8 + 4 * rng.below(64) as u32,
        _ => rng.next_u64() as u32,
    }
}

/// One random case: a page of the good records, damaged one way. The way gives what the walk must
/// give; everything gives a result inside the caps.
fn case(rng: &mut Rng) {
    let mut recs = page();
    let n = recs.len();
    let i = rng.below(n as u64) as usize;
    match rng.below(6) {
        // A body word of one record set to a random value: the record is skipped or taken, the
        // page walks on (a fault inside a record is never a refusal, MDI-FORMAT §3).
        0 => {
            let len = recs[i].len();
            if len > 8 {
                let at = 8 + 4 * rng.below(((len - 8) / 4) as u64) as usize;
                let v = value(rng);
                put32(&mut recs[i], at, v);
            }
            let r = walked(&emf_of(&recs));
            only_vector_codes(&r);
            assert_eq!(r.expect("a body word is not a refusal"), n);
        }
        // One record resized, its size field the new length, to any size from 8 to 4 times its own.
        1 => {
            let len = 8 + rng.below(4 * recs[i].len() as u64) as usize;
            recs[i] = resize(recs[i].clone(), len);
            let r = walked(&emf_of(&recs));
            only_vector_codes(&r);
            assert_eq!(r.expect("a resized record walks"), n);
        }
        // A size field alone set to a random value: a refusal or a different cut of the stream.
        2 => {
            let v = value(rng);
            put32(&mut recs[i], 4, v);
            only_vector_codes(&walked(&emf_of(&recs)));
        }
        // A type alone set to a random value: the record is skipped or another type's reader meets it.
        3 => {
            let v = value(rng);
            put32(&mut recs[i], 0, v);
            let r = walked(&emf_of(&recs));
            only_vector_codes(&r);
            if let Ok(got) = r {
                assert_eq!(got, n);
            }
        }
        // The same record `k` times, so a page of many records; the header's count is true.
        4 => {
            let k = 1 + rng.below(300) as usize;
            let r = walked(&emf_n(&recs[i], k));
            only_vector_codes(&r);
            if let Ok(got) = r {
                assert_eq!(got, k);
            }
        }
        // Random bytes written over a stretch of the body, nBytes kept true.
        _ => {
            let mut e = emf_of(&recs);
            let from = 132 + rng.below((e.len() - 132 - 20) as u64) as usize;
            let upto = (from + 1 + rng.below(32) as usize).min(e.len() - 20);
            for b in &mut e[from..upto] {
                *b = rng.byte();
            }
            only_vector_codes(&walked(&fix_n_bytes(e)));
        }
    }
}

fn run(seed: u64, cases: usize) {
    let mut rng = Rng::new(seed);
    for _ in 0..cases {
        case(&mut rng);
    }
}

#[test]
fn random_sizes_and_counts_four_thousand_cases() {
    run(0x454D_4601, 4000);
}

#[test]
fn a_random_page_through_the_strip_holds_what_field_3_says() {
    let mut rng = Rng::new(0x454D_4602);
    for _ in 0..300 {
        let mut recs = page();
        let i = rng.below(recs.len() as u64) as usize;
        let len = 8 + rng.below(2 * recs[i].len() as u64) as usize;
        recs[i] = resize(recs[i].clone(), len);
        let emf = emf_of(&recs);
        let s = strip(&emf);
        let inflated = Reader::new().inflate_strip(&s).expect("a good strip");
        assert_eq!(
            inflated.emf().len() as u64,
            u64::from(inflated.header().length)
        );
        assert!(inflated.emf().len() as u64 <= limits::MAX_EMF_BYTES);
        assert_eq!(inflated.emf(), &emf[..]);
    }
}

#[test]
fn every_record_of_a_random_page_is_a_value_not_a_panic() {
    // Debug on a record never shows text or pixels, and never panics, for any damage.
    let mut rng = Rng::new(0x454D_4603);
    for _ in 0..300 {
        let mut recs = page();
        let i = rng.below(recs.len() as u64) as usize;
        let v = value(&mut rng);
        let at = 4 * rng.below(recs[i].len() as u64 / 4) as usize;
        if at >= 8 {
            put32(&mut recs[i], at, v);
        }
        let e = emf_of(&recs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).expect("header");
        while let Ok(Some(r)) = records.next_record() {
            let text = format!("{r:?}");
            assert!(!text.is_empty());
            if let Record::Unsupported(u) = &r {
                assert!(!format!("{u:?}").is_empty());
            }
        }
    }
}

#[test]
fn debug_of_a_record_never_shows_text_or_pixels() {
    // The units of "QZXW", and the bytes 0x51, 0x5A, 0x58, 0x57 (81, 90, 88, 87) as page text,
    // payload and pixels; in no record's `Debug` is there the text or a byte list of them.
    let units = [0x51u16, 0x5A, 0x58, 0x57];
    let secret = b"QZXW";
    let pixels = |mut b: Bmp| {
        b.bits = secret.iter().copied().cycle().take(b.bits.len()).collect();
        b
    };
    let recs = [
        font(1, "QZXW"),
        text_out(&units, Some(&[81, 90, 88, 87]), 0),
        small_text_wide(&units, true),
        small_text_narrow(secret, false),
        comment(secret),
        escape(150, secret),
        compressed(81, 4 * 4 * 3, secret),
        stretch_dibits(COPY, Some(&pixels(bmp(4, 4, 8)))),
        blt(77, COPY, Some(&pixels(bmp(4, 4, 24)))),
        blt(114, ALPHA, Some(&pixels(bmp(4, 4, 32)))),
        mono_brush(2, &pixels(bmp(8, 8, 1))),
        // A record that is skipped: its type, size and offset only.
        text_out(&units, None, 0x4000_0000),
    ];
    let e = emf_of(&recs);
    let walked = walk(&e).expect("walks");
    assert_eq!(walked.len(), recs.len());
    assert!(matches!(walked[recs.len() - 1], Record::Unsupported(_)));
    for r in &walked {
        for text in [format!("{r:?}"), format!("{r:#?}")] {
            for bad in ["QZXW", "81, 90", "[81", "[Q", "0x51", "81,\n"] {
                assert!(
                    !text.contains(bad),
                    "{bad:?} in the Debug of a record: {text}"
                );
            }
        }
    }
}

/// The larger run, `cargo test -- --ignored`.
#[test]
#[ignore = "a larger run: two million random cases"]
fn random_sizes_and_counts_two_million_cases() {
    for seed in 0..8 {
        run(0x454D_4610 + seed, 250_000);
    }
}

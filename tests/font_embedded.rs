//! The document's embedded fonts (tag 37680; MDI-FORMAT §4) on made-up tags: a well-formed one is
//! found by its face name and gives its unmasked font, and each fault alone makes that face missing
//! with its reason, never a panic.

mod common;
mod enc;
#[path = "common/pdf.rs"]
mod reader;

use common::{build_cfb, dict_stream};
use enc::font::{entry, eot, inflated, masked, stream, tag, tag_of};
use mdi_convert::font::{Embedded, Missing, NotFound, Origin, check_face};
use mdi_convert::ole2::Ole2Kind;
use reader::ttf;

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn two() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let (a, b) = (ttf(4, 0, 1000, "Made"), ttf(5, 2, 1000, "Other"));
    let data = inflated(&[("Face A", masked(&a)), ("Face B", masked(&b))]);
    (a, b, data)
}

#[test]
fn a_face_is_found_by_its_logfont_name_and_gives_its_unmasked_font() {
    let (a, b, data) = two();
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.entries(), 2);
    assert_eq!(e.names().count(), 2);
    assert_eq!(e.find(&units("Face A")).unwrap(), a);
    assert_eq!(e.find(&units("Face B")).unwrap(), b);
    // The name is read up to its first NUL, and as the font's own, exactly.
    let mut nul = units("Face B");
    nul.extend([0, u16::from(b'x')]);
    assert_eq!(e.find(&nul).unwrap(), b);
    for other in ["face a", "Face", "Face A ", "Made", ""] {
        assert_eq!(e.find(&units(other)), Err(Missing::NotThere), "{other}");
    }
    // What it gives passes check 1.
    assert_eq!(
        check_face(&e.find(&units("Face A")).unwrap(), 0, Origin::Embedded)
            .unwrap()
            .glyphs,
        4
    );
}

#[test]
fn of_two_entries_of_one_name_the_first_is_used() {
    let (a, b) = (ttf(4, 0, 1000, "Made"), ttf(5, 2, 1000, "Other"));
    let data = inflated(&[("Same", masked(&a)), ("Same", masked(&b))]);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.entries(), 2);
    assert_eq!(e.find(&units("Same")).unwrap(), a);
    // Each entry's own font, by its place in the chain.
    assert_eq!(e.font(0).unwrap(), a);
    assert_eq!(e.font(1).unwrap(), b);
    assert_eq!(e.font(2), Err(Missing::NotThere));
}

#[test]
fn an_unmasked_font_is_read_as_it_is() {
    let a = ttf(4, 0, 1000, "Made");
    let data = inflated(&[("Plain", eot(&a, 0))]);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.find(&units("Plain")).unwrap(), a);
}

/// The first face's `find` after `fault` is made to the first EOT of `two`'s data.
fn eot_fault(fault: impl Fn(&mut Vec<u8>)) -> Result<Vec<u8>, Missing> {
    let a = ttf(4, 0, 1000, "Made");
    let mut e = masked(&a);
    fault(&mut e);
    let data = inflated(&[("Face A", e)]);
    Embedded::open(&tag(&data)).unwrap().find(&units("Face A"))
}

#[test]
fn a_compressed_eot_is_missing() {
    let r = eot_fault(|e| e[12..16].copy_from_slice(&0x1000_0004u32.to_le_bytes()));
    assert_eq!(r, Err(Missing::EotCompressed));
}

#[test]
fn a_wrong_eot_size_is_missing() {
    for delta in [1i64, -1, 1000, -1000] {
        let r = eot_fault(|e| {
            let size = i64::from(u32::from_le_bytes(e[0..4].try_into().unwrap())) + delta;
            e[0..4].copy_from_slice(&(size as u32).to_le_bytes());
        });
        assert_eq!(r, Err(Missing::EotSize), "{delta}");
    }
    // FontDataSize that does not end where the header's strings end.
    for delta in [1i64, -1, 100] {
        let r = eot_fault(|e| {
            let size = i64::from(u32::from_le_bytes(e[4..8].try_into().unwrap())) + delta;
            e[4..8].copy_from_slice(&(size as u32).to_le_bytes());
        });
        assert_eq!(r, Err(Missing::EotSize), "{delta}");
    }
    // A string size that runs past the EOT.
    let r = eot_fault(|e| e[82..84].copy_from_slice(&u16::MAX.to_le_bytes()));
    assert_eq!(r, Err(Missing::EotSize));
}

#[test]
fn a_font_data_size_over_4_mib_is_missing() {
    let r = eot_fault(|e| e[4..8].copy_from_slice(&((4u32 << 20) + 1).to_le_bytes()));
    assert_eq!(r, Err(Missing::TooLarge));
}

#[test]
fn another_eot_version_or_magic_is_missing() {
    let r = eot_fault(|e| e[8..12].copy_from_slice(&0x0002_0001u32.to_le_bytes()));
    assert_eq!(r, Err(Missing::EotVersion));
    let r = eot_fault(|e| e[34] ^= 1);
    assert_eq!(r, Err(Missing::EotMagic));
}

#[test]
fn a_bad_sfnt_directory_is_missing() {
    // Not TrueType; and a table outside the font.
    let mut font = ttf(4, 0, 1000, "Made");
    font[0..4].copy_from_slice(b"OTTO");
    let data = inflated(&[("Bad", masked(&font))]);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.find(&units("Bad")), Err(Missing::Sfnt(NotFound::Cff)));
    let mut font = ttf(4, 0, 1000, "Made");
    font[0..4].copy_from_slice(&[9, 9, 9, 9]);
    let data = inflated(&[("Bad", masked(&font))]);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(
        e.find(&units("Bad")),
        Err(Missing::Sfnt(NotFound::NotTrueType))
    );
    let font = ttf(4, 0, 1000, "Made");
    let data = inflated(&[("Bad", masked(&font[..font.len() - 40]))]);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert!(matches!(e.find(&units("Bad")), Err(Missing::Sfnt(_))));
}

#[test]
fn a_bad_zlib_length_or_stream_is_missing() {
    let (_, _, data) = two();
    let n = data.len() as u32;
    for raw in [n + 1, n - 1, 0, n * 2] {
        let r = Embedded::open(&tag_of(stream(&data, raw)));
        assert_eq!(r.unwrap_err(), Missing::Zlib, "{raw}");
    }
    // Over 64 MiB is refused before it is inflated.
    let r = Embedded::open(&tag_of(stream(&data, (64 << 20) + 1)));
    assert_eq!(r.unwrap_err(), Missing::TooLarge);
    // Bytes after the zlib stream; a changed byte; a cut.
    let mut s = stream(&data, n);
    s.push(0);
    assert_eq!(Embedded::open(&tag_of(s)).unwrap_err(), Missing::Zlib);
    let mut s = stream(&data, n);
    let mid = s.len() / 2;
    s[mid] ^= 0xFF;
    assert_eq!(Embedded::open(&tag_of(s)).unwrap_err(), Missing::Zlib);
    let mut s = stream(&data, n);
    s.truncate(s.len() - 6);
    assert_eq!(Embedded::open(&tag_of(s)).unwrap_err(), Missing::Zlib);
    let mut s = stream(&data, n);
    s[24] = 0; // not a zlib header
    assert_eq!(Embedded::open(&tag_of(s)).unwrap_err(), Missing::Zlib);
}

#[test]
fn a_bad_stream_header_is_missing() {
    let (_, _, data) = two();
    for (at, v) in [(0usize, 2u32), (4, 2), (12, 25), (16, 0), (20, 1)] {
        let mut s = stream(&data, data.len() as u32);
        s[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let r = Embedded::open(&tag_of(s));
        // Words 0, 4 and 12 are what finds the stream; the others are checked once it is read.
        let want = if matches!(at, 16 | 20) {
            Missing::StreamHeader
        } else {
            Missing::NoStream
        };
        assert_eq!(r.unwrap_err(), want, "{at}");
    }
}

#[test]
fn the_stream_is_found_by_content_and_there_must_be_one() {
    let (a, _, data) = two();
    // Found whatever its name or place: first here.
    let t = build_cfb(&[
        ("Fonts", stream(&data, data.len() as u32)),
        ("Z", dict_stream(50)),
    ]);
    let e = Embedded::open(&t.bytes).unwrap();
    assert_eq!(e.find(&units("Face A")).unwrap(), a);
    // None.
    let t = build_cfb(&[("Other", dict_stream(100))]);
    assert_eq!(Embedded::open(&t.bytes).unwrap_err(), Missing::NoStream);
    let t = build_cfb(&[("Tiny", vec![1; 10])]);
    assert_eq!(Embedded::open(&t.bytes).unwrap_err(), Missing::NoStream);
    // Two.
    let s = stream(&data, data.len() as u32);
    let t = build_cfb(&[("One", s.clone()), ("Two", s)]);
    assert_eq!(Embedded::open(&t.bytes).unwrap_err(), Missing::Ambiguous);
    // Not a compound file.
    assert!(matches!(
        Embedded::open(&[0; 3000]).unwrap_err(),
        Missing::Container(_)
    ));
    assert!(matches!(
        Embedded::open(&[]).unwrap_err(),
        Missing::Container(Ole2Kind::TooShort)
    ));
}

/// `two`'s data with `fault` made to it, and what each face gives.
fn entry_fault(
    fault: impl Fn(&mut Vec<u8>, usize),
) -> (Result<Vec<u8>, Missing>, Result<Vec<u8>, Missing>) {
    let (_, _, mut data) = two();
    let second = 352 + masked(&ttf(4, 0, 1000, "Made")).len();
    fault(&mut data, second);
    let e = Embedded::open(&tag(&data)).unwrap();
    (e.find(&units("Face A")), e.find(&units("Face B")))
}

fn put(data: &mut [u8], at: usize, v: u32) {
    data[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

#[test]
fn a_damaged_entry_makes_its_face_missing_and_the_ones_before_it_stay() {
    // Font offset, length, next offset and EMF offset and length, each wrong, in the second entry.
    for (word, v) in [
        (1usize, 0u32),
        (1, 100_000_000),
        (0, 1_000_000),
        (2, 5),
        (2, 100_000_000),
    ] {
        let (a, b) = entry_fault(|d, at| put(d, at + 4 * word, v));
        assert!(a.is_ok(), "{word} {v}");
        assert_eq!(b, Err(Missing::Entry), "{word} {v}");
    }
    // The EMF's offset or length is wrong (outside the entry, running into the font, too short for
    // the face name): the face cannot be named, so no one finds it.
    for (word, v) in [
        (3usize, 1u32),
        (3, 100_000_000),
        (4, 1000),
        (4, 60),
        (4, 100_000_000),
    ] {
        let (a, b) = entry_fault(|d, at| put(d, at + 4 * word, v));
        assert!(a.is_ok(), "{word} {v}");
        assert_eq!(b, Err(Missing::NotThere), "{word} {v}");
    }
}

#[test]
fn an_entry_may_not_point_back_into_an_earlier_one() {
    // The second entry's font at the first entry's start (inflated 0, written 24): not sound.
    let (a, b) = entry_fault(|d, at| put(d, at + 4, 24));
    assert!(a.is_ok());
    assert_eq!(b, Err(Missing::Entry));
    // Its EMF at the first entry's EMF (inflated 20): the face cannot be named from it.
    let (_, _, mut data) = two();
    let second = 352 + masked(&ttf(4, 0, 1000, "Made")).len();
    put(&mut data, second + 12, 24 + 20);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.entries(), 2);
    assert_eq!(e.names().count(), 1);
    assert_eq!(e.find(&units("Face B")), Err(Missing::NotThere));
}

#[test]
fn a_damaged_first_entry_ends_the_chain() {
    let (a, b) = entry_fault(|d, _| put(d, 8, 5));
    assert_eq!(a, Err(Missing::Entry));
    assert_eq!(b, Err(Missing::NotThere));
    // A next offset that does not move on cannot loop.
    let (_, _, mut data) = two();
    put(&mut data, 8, 24);
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.entries(), 1);
    assert_eq!(e.find(&units("Face A")), Err(Missing::Entry));
}

#[test]
fn no_more_than_65536_entries_are_read() {
    let mut data = Vec::new();
    for _ in 0..65_537 {
        data.extend(entry(data.len(), "x", &[]));
    }
    let e = Embedded::open(&tag(&data)).unwrap();
    assert_eq!(e.entries(), 65_536);
    // A zero length EOT is not an EOT.
    assert_eq!(e.find(&units("x")), Err(Missing::EotSize));
}

#[test]
fn bytes_changed_or_cut_anywhere_never_panic() {
    let (_, _, data) = two();
    let faces = [units("Face A"), units("Face B")];
    let run = |data: &[u8], raw: u32| {
        if let Ok(e) = Embedded::open(&tag_of(stream(data, raw))) {
            for f in &faces {
                let _ = e.find(f);
            }
        }
    };
    for i in (0..data.len()).step_by(3) {
        for v in [0u8, 0xFF, 0x80, 1] {
            let mut d = data.clone();
            d[i] ^= v.max(1);
            run(&d, d.len() as u32);
        }
    }
    for cut in (0..data.len()).step_by(7) {
        run(&data[..cut], cut as u32);
    }
}

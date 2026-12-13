//! The rebuild and check 1 of spec 0001 §3d on made-up fonts: each row broken alone.

#[path = "common/pdf.rs"]
mod reader;

use mdi_convert::font::{NotFound, Origin, check_face};
use reader::ttf;

/// Where table `tag` of a font made by `ttf` starts.
fn table(font: &[u8], tag: &[u8; 4]) -> usize {
    let n = u16::from_be_bytes([font[4], font[5]]) as usize;
    (0..n)
        .map(|i| 12 + 16 * i)
        .find(|&e| &font[e..e + 4] == tag)
        .map(|e| u32::from_be_bytes(font[e + 8..e + 12].try_into().unwrap()) as usize)
        .unwrap()
}

fn with(tag: &[u8; 4], at: usize, value: u16) -> Result<(), NotFound> {
    let mut font = ttf(4, 0, 1000, "Made");
    let t = table(&font, tag) + at;
    font[t..t + 2].copy_from_slice(&value.to_be_bytes());
    check_face(&font, 0, Origin::File).map(|_| ())
}

#[test]
fn a_well_formed_font_passes_and_is_rebuilt_with_its_name() {
    let c = check_face(&ttf(4, 3, 1000, "Made-1 x"), 0, Origin::File).unwrap();
    assert_eq!((c.glyphs, c.units_per_em), (4, 1000));
    // No OS/2: hhea's 800 and -200.
    assert_eq!((c.ascent, c.descent), (800.0, 200.0));
    let name: Vec<u8> = "Made-1x"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    assert!(c.bytes.windows(name.len()).any(|w| w == name));
}

#[test]
fn each_row_of_check_1_broken_alone_is_not_found() {
    assert_eq!(with(b"head", 18, 15), Err(NotFound::UnitsPerEm));
    assert_eq!(with(b"head", 18, 16385), Err(NotFound::UnitsPerEm));
    assert_eq!(with(b"head", 50, 2), Err(NotFound::LocaFormat));
    assert_eq!(with(b"maxp", 4, 1), Err(NotFound::NumGlyphs));
    assert_eq!(with(b"maxp", 4, 9), Err(NotFound::HorizontalMetrics));
    assert_eq!(with(b"hhea", 34, 0), Err(NotFound::HorizontalMetrics));
    assert_eq!(with(b"hhea", 34, 5), Err(NotFound::HorizontalMetrics));
    // A loca offset past glyf (long offsets: offset 1's low half made 0xFFFF).
    assert_eq!(with(b"loca", 6, 0xFFFF), Err(NotFound::Loca));
    // A loca offset that falls: offset 2 (72) made 10, below offset 1 (36).
    assert_eq!(with(b"loca", 10, 10), Err(NotFound::Loca));
    assert!(with(b"head", 18, 16).is_ok());
    assert!(with(b"head", 18, 16384).is_ok());
}

#[test]
fn a_cff_face_and_a_table_outside_the_file_are_not_found() {
    let mut font = ttf(4, 0, 1000, "Made");
    font[..4].copy_from_slice(b"OTTO");
    assert_eq!(
        check_face(&font, 0, Origin::File).err(),
        Some(NotFound::Cff)
    );
    let mut font = ttf(4, 0, 1000, "Made");
    font[12 + 12..12 + 16].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        check_face(&font, 0, Origin::File).err(),
        Some(NotFound::Directory)
    );
    let font = ttf(4, 0, 1000, "LastResort");
    assert_eq!(
        check_face(&font, 0, Origin::File).err(),
        Some(NotFound::LastResort)
    );
    assert_eq!(
        check_face(&ttf(4, 0, 1000, "Made"), 1, Origin::File).err(),
        Some(NotFound::Collection)
    );
}

#[test]
fn every_cut_of_a_font_is_refused_or_passes_without_a_panic() {
    let font = ttf(3, 2, 1000, "Made");
    for len in 0..font.len() {
        let _ = check_face(&font[..len], 0, Origin::Embedded);
    }
}

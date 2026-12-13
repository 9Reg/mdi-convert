//! `Bitmap::new`'s caps (spec 0001 §8, "Picture page") and `Bitmap::get`'s bounds.

use mdi_convert::raster::Bitmap;
use mdi_convert::refusal::Code;

#[test]
fn new_holds_the_picture_caps_exactly() {
    // At the caps: 20 000 a side, 120 000 000 pixels.
    for (w, h) in [(1u32, 1u32), (20_000, 6_000), (6_000, 20_000), (8, 20_000)] {
        let bm = Bitmap::new(w, h).unwrap();
        assert_eq!((bm.width(), bm.height()), (w, h));
        assert_eq!(bm.stride(), (w as usize).div_ceil(8));
        assert_eq!(bm.data().len(), bm.stride() * h as usize);
        assert_eq!(bm.black_count(), 0);
    }
    // Past them, or empty: refused before anything is allocated.
    for (w, h) in [
        (20_001u32, 1u32),
        (1, 20_001),
        (20_000, 6_001),
        (6_001, 20_000),
        (12_001, 10_000),
        (u32::MAX, u32::MAX),
        (0, 1),
        (1, 0),
        (0, 0),
    ] {
        let e = Bitmap::new(w, h).unwrap_err();
        assert_eq!(e.code, Code::TooLarge, "{w} x {h}: {e}");
    }
}

#[test]
fn get_reads_the_pixel_and_is_white_outside() {
    // A fresh bitmap is all white; where a set pad bit must not show is the unit test beside
    // the type, which can set one.
    let bm = Bitmap::new(9, 2).unwrap();
    for (x, y) in [(0, 0), (8, 1), (9, 0), (0, 2), (u32::MAX, 0), (0, u32::MAX)] {
        assert!(!bm.get(x, y), "{x},{y}");
    }
    assert!(bm.row(1).is_some() && bm.row(2).is_none() && bm.row(u32::MAX).is_none());
}

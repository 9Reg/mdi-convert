//! A picture mark (MDI-FORMAT §13.7) over a page: the JPEG's own pixels averaged by area where the
//! box is smaller, the nearest sample where it is larger, opaque, and only the pixels on the page.
//! The expected pixels come from the area average written out naively (`scale::naive`) and the
//! nearest rule's words, over the decoder's own pixels of a made-up JPEG.

use super::scale::naive;
use crate::marks::area::Sheet;
use crate::marks::{Mark, Picture, Rect, jpeg};
use crate::render::marks::{Canvas, Fate, draw};

/// A made-up JPEG of 24 x 16, baseline, three components at 1 x 1.
const BASELINE: &[u8] = include_bytes!("../../../tests/data/jpeg/baseline.jpg");
const W: usize = 24;
const H: usize = 16;

/// A picture mark over a box of pixels (the page is at 1000 dpi: 1/1000 inch is a pixel).
fn picture(jpeg: &[u8], [l, t, r, b]: [i32; 4]) -> Mark {
    let bounds = Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    };
    Mark::Picture(Picture {
        bounds,
        hosted: bounds,
        transform: None,
        jpeg: jpeg.to_vec(),
    })
}

fn source() -> Vec<u8> {
    let header = jpeg::read_header(BASELINE).unwrap();
    assert_eq!((header.width as usize, header.height as usize), (W, H));
    jpeg::decode(BASELINE, &header).unwrap()
}

/// A page of `w` x `h` of one grey, with `marks` drawn at 1000 dpi: the page and the fates.
fn draw_on(w: usize, h: usize, marks: &[Mark]) -> (Canvas, Vec<Fate>) {
    let mut c = Canvas::new(w as u32, h as u32).unwrap();
    c.rgb.resize(w * h * 3, 7);
    let sheet = Sheet {
        width: w as i64,
        height: h as i64,
        dpi_x: 1000.0,
        dpi_y: 1000.0,
    };
    let fates = draw(
        &mut c,
        marks,
        sheet,
        0,
        0,
        &mut crate::font::Faces::open(None),
    )
    .unwrap();
    (c, fates)
}

/// The page expected: grey 7, `image` (`iw` x `ih`) with its top left at (`l`, `t`), only on the page.
fn expect(w: usize, h: usize, image: &[u8], iw: usize, ih: usize, l: i64, t: i64) -> Vec<u8> {
    let mut page = vec![7u8; w * h * 3];
    for y in 0..ih {
        for x in 0..iw {
            let (px, py) = (l + x as i64, t + y as i64);
            if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                continue;
            }
            let at = (py as usize * w + px as usize) * 3;
            page[at..at + 3].copy_from_slice(&image[(y * iw + x) * 3..][..3]);
        }
    }
    page
}

/// The nearest sample of the rule: source ⌊(2 q + 1) N / (2 n)⌋ for target q of n, from N.
fn nearest(q: usize, n: usize, big: usize) -> usize {
    (2 * q + 1) * big / (2 * n)
}

/// `image` (`w` x `h`) with each axis picked to `ow` x `oh` by [`nearest`] where it is larger.
fn picked(image: &[u8], w: usize, h: usize, ow: usize, oh: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..oh {
        let sy = if oh == h { y } else { nearest(y, oh, h) };
        for x in 0..ow {
            let sx = if ow == w { x } else { nearest(x, ow, w) };
            out.extend_from_slice(&image[(sy * w + sx) * 3..][..3]);
        }
    }
    out
}

#[test]
fn a_reduced_picture_is_the_area_average_in_its_box_and_nothing_outside_it() {
    let src = source();
    // 24 x 16 into 12 x 8 at (10, 5), and into 5 x 3 at (30, 20): each axis shrinks.
    for (n, [bw, bh]) in [(0, [12, 8]), (1, [5, 3])] {
        let (l, t) = if n == 0 { (10, 5) } else { (30, 20) };
        let mark = picture(BASELINE, [l, t, l + bw as i32, t + bh as i32]);
        let (page, fates) = draw_on(60, 40, &[mark]);
        assert_eq!(fates, [Fate::Drawn]);
        let avg = naive(&src, W, H, bw, bh);
        assert_eq!(
            page.rgb,
            expect(60, 40, &avg, bw, bh, i64::from(l), i64::from(t))
        );
    }
}

#[test]
fn an_enlarged_picture_takes_the_nearest_sample_by_the_rule() {
    let src = source();
    // 24 x 16 into 48 x 32, and into 25 x 17 (not a whole multiple).
    for (bw, bh) in [(48, 32), (25, 17)] {
        let mark = picture(BASELINE, [4, 3, 4 + bw as i32, 3 + bh as i32]);
        let (page, fates) = draw_on(60, 40, &[mark]);
        assert_eq!(fates, [Fate::Drawn]);
        let want = picked(&src, W, H, bw, bh);
        assert_eq!(page.rgb, expect(60, 40, &want, bw, bh, 4, 3));
    }
}

#[test]
fn an_axis_shrunk_and_one_enlarged_keep_each_its_own_rule() {
    let src = source();
    // Narrower and taller: x averaged to 12, y picked to 32. Then wider and shorter.
    for (bw, bh) in [(12, 32), (40, 8)] {
        let mark = picture(BASELINE, [2, 2, 2 + bw as i32, 2 + bh as i32]);
        let (page, fates) = draw_on(60, 40, &[mark]);
        assert_eq!(fates, [Fate::Drawn]);
        let (mw, mh) = (bw.min(W), bh.min(H));
        let avg = naive(&src, W, H, mw, mh);
        let want = picked(&avg, mw, mh, bw, bh);
        assert_eq!(page.rgb, expect(60, 40, &want, bw, bh, 2, 2));
    }
}

#[test]
fn only_the_pixels_on_the_page_are_put() {
    let src = source();
    // Two reduced boxes of 12 x 8, one hanging off the top left, one off the bottom right.
    let marks = [
        picture(BASELINE, [-6, -4, 6, 4]),
        picture(BASELINE, [54, 44, 66, 52]),
    ];
    let (page, fates) = draw_on(60, 50, &marks);
    assert_eq!(fates, [Fate::Drawn, Fate::Drawn]);
    let avg = naive(&src, W, H, 12, 8);
    let second = expect(60, 50, &avg, 12, 8, 54, 44);
    // The second image's own 7s are not told from the page's: compare where it is drawn.
    for y in 44..50 {
        for x in 54..60 {
            let at = (y * 60 + x) * 3;
            assert_eq!(page.rgb[at..at + 3], second[at..at + 3], "({x}, {y})");
        }
    }
    for y in 0..4 {
        for x in 0..6 {
            let at = (y * 60 + x) * 3;
            let from = ((y + 4) * 12 + x + 6) * 3;
            assert_eq!(page.rgb[at..at + 3], avg[from..from + 3], "({x}, {y})");
        }
    }
    // Everywhere else the page is as it was.
    for y in 0..50 {
        for x in 0..60 {
            let on = (x < 6 && y < 4) || (x >= 54 && y >= 44);
            if !on {
                let at = (y * 60 + x) * 3;
                assert_eq!(page.rgb[at..at + 3], [7, 7, 7], "({x}, {y})");
            }
        }
    }
}

#[test]
fn a_box_wholly_off_the_page_or_of_no_size_draws_nothing() {
    let marks = [
        picture(BASELINE, [100, 100, 112, 108]),
        picture(BASELINE, [10, 10, 10, 20]),
        picture(BASELINE, [10, 10, 20, 10]),
    ];
    let (page, fates) = draw_on(60, 40, &marks);
    assert_eq!(fates, [Fate::Nothing; 3]);
    assert!(page.rgb.iter().all(|&v| v == 7));
}

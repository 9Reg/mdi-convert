//! Code 34718, `BLCT`: the totals of one `Decoder` (spec 0001 §8): marks of the file, drawn pixels of
//! a page, pixels of the file; each at its cap and one past. The drawn pixels of the file (2 x 10^10)
//! are a unit test in `src/raster/blct.rs`. The worst-case times are `#[ignore]`d (release).

mod common;
mod enc;

use common::{Entry, PageSpec, build_tiff};
use enc::blct::{Bitv, Desc, DictSpec, Spot, Src, file, good, ole2, spot};
use enc::{Img, atlas};
use mdi_convert::container::Document;
use mdi_convert::raster::{Bitmap, Decoder};
use mdi_convert::refusal::Code;

fn pages(strips: &[Vec<u8>], d: &Desc) -> Vec<(Vec<u8>, u32, u32)> {
    strips
        .iter()
        .map(|s| (s.clone(), d.w as u32, d.h as u32))
        .collect()
}

#[test]
fn marks_of_the_file_at_the_cap_and_one_past() {
    let d = good();
    let filler = |n: u32| {
        let mut p = d.parts();
        p.bodies[0] = Bitv {
            n,
            bits: vec![false; n as usize],
            spare: 0,
            tail: vec![],
        }
        .bytes();
        p.strip()
    };
    // 9 pages of 1,000,000 marks, one of 999,994, a good one of 6: exactly 10,000,000
    let mut strips = vec![filler(1_000_000); 9];
    strips.push(filler(999_994));
    strips.push(d.strip());
    strips.push(d.strip()); // 6 more: one past
    let out = file(&pages(&strips, &d), Some(&d.ole2())).run();
    for (i, r) in out.iter().enumerate().take(10) {
        // the marks are counted, then the counts of the sections disagree: not too-large
        assert_eq!(r.as_ref().unwrap_err().code, Code::BlctSections, "page {i}");
    }
    assert!(out[10].is_ok(), "10,000,000 marks");
    let e = out[11].as_ref().unwrap_err();
    assert_eq!(e.code, Code::TooLarge);
    assert!(
        e.detail
            .contains("BLCT marks of the file 10000006, at most 10000000"),
        "{}",
        e.detail
    );
}

#[test]
fn drawn_pixels_of_a_page_at_16_times_its_pixels_and_one_past() {
    // a page of 64 x 4 = 256 pixels: 4,096 drawn is the cap; a solid 64 x 4 shape is 256
    let mut d = Desc::new(64, 4);
    d.page_shapes = vec![Img::from_fn(64, 4, |_, _| true)];
    d.dict_shapes = vec![Img::from_fn(1, 1, |_, _| true)];
    for n in [16usize, 17] {
        let spots: Vec<Spot> = (0..n).map(|k| spot(Src::Page, 0, 0, 3, k == 0)).collect();
        d.layout(&spots);
        let r = file(&pages(&[d.strip()], &d), Some(&d.ole2()))
            .run()
            .remove(0);
        if n == 16 {
            assert!(r.is_ok(), "exactly 16 x");
        } else {
            let e = r.unwrap_err();
            assert_eq!(e.code, Code::TooLarge);
            assert!(
                e.detail
                    .contains("BLCT drawn pixels of a page 4352, at most 4096"),
                "{}",
                e.detail
            );
        }
    }
    // over the cap by one mark of 1 x 1, which costs 64: 15 big ones and 5 small
    let mut spots: Vec<Spot> = (0..15).map(|k| spot(Src::Page, 0, 0, 3, k == 0)).collect();
    spots.extend((0..4).map(|_| spot(Src::Dict, 0, 0, 0, false)));
    d.layout(&spots);
    assert!(
        file(&pages(&[d.strip()], &d), Some(&d.ole2()))
            .run()
            .remove(0)
            .is_ok()
    );
    d.layout(&[spots, vec![spot(Src::Dict, 0, 0, 0, false)]].concat());
    assert_eq!(
        file(&pages(&[d.strip()], &d), Some(&d.ole2()))
            .run()
            .remove(0)
            .unwrap_err()
            .code,
        Code::TooLarge
    );
}

/// A page of `w` x `h` with `n` solid `mw` x `mh` marks of the page's own, each at the left edge.
fn marks_page(w: usize, h: usize, mw: usize, mh: usize, n: usize) -> Desc {
    let mut d = Desc::new(w, h);
    d.page_shapes = vec![Img::from_fn(mw, mh, |_, _| true)];
    d.dict_shapes = vec![Img::from_fn(1, 1, |_, _| true)];
    let spots: Vec<Spot> = (0..n)
        .map(|_| spot(Src::Page, 0, 0, mh as i64 - 1, true))
        .collect();
    d.layout(&spots);
    d
}

fn run(d: &Desc) -> Result<mdi_convert::raster::Bitmap, mdi_convert::refusal::Refusal> {
    file(&pages(&[d.strip()], d), Some(&d.ole2()))
        .run()
        .remove(0)
}

#[test]
fn a_page_under_4_columns_is_not_refused_for_one_mark_of_its_own_height() {
    // A mark costs height x max(width, min(64, page width)): on a page of 1 to 3 columns, at most
    // 16 of its own pixels a row, so one full-height mark is far inside the cap of 16 x the page.
    for w in 1..=3usize {
        for h in [1usize, 5, 200] {
            let d = marks_page(w, h, w, h, 1);
            let bm =
                run(&d).unwrap_or_else(|e| panic!("{w} x {h}: {} {}", e.code.as_str(), e.detail));
            assert_eq!(bm.width() as usize, w);
            assert_eq!(
                (0..h)
                    .filter(|&y| (0..w).all(|x| bm.get(x as u32, y as u32)))
                    .count(),
                h
            );
        }
    }
}

#[test]
fn a_row_costs_the_pages_width_up_to_64_and_64_beyond() {
    // Page of 3 x 10: cap 16 x 30 = 480; a full-height mark costs 10 x 3 = 30: 16 marks fit, 17 not
    // (the work bound: 16 rows of marks for each row of the page).
    for (w, h, mw, mh, rows) in [(3usize, 10usize, 3, 10, 16usize), (10, 4, 1, 1, 64)] {
        // A mark of 1 x 1 on a page 10 wide costs 10: 16 x 40 = 640 is 64 marks.
        let fits = marks_page(w, h, mw, mh, rows);
        assert!(run(&fits).is_ok(), "{rows} marks on {w} x {h}");
        let over = marks_page(w, h, mw, mh, rows + 1);
        assert_eq!(run(&over).unwrap_err().code, Code::TooLarge, "{w} x {h}");
    }
    // A wide page keeps the floor of 64: 100 x 2 holds 16 x 200 = 3,200, so 50 marks of 1 x 1.
    assert!(run(&marks_page(100, 2, 1, 1, 50)).is_ok());
    assert_eq!(
        run(&marks_page(100, 2, 1, 1, 51)).unwrap_err().code,
        Code::TooLarge
    );
    // 63 wide pays its width, 63: 16 x 252 = 4,032 is 64 marks.
    assert!(run(&marks_page(63, 4, 1, 1, 64)).is_ok());
    assert_eq!(
        run(&marks_page(63, 4, 1, 1, 65)).unwrap_err().code,
        Code::TooLarge
    );
}

#[test]
fn the_floor_of_a_row_is_exactly_64() {
    // Page 64 x 4: cap 16 x 256 = 4,096; a mark of 1 x 1 costs the floor, 64: 64 marks fit, 65 not
    // (a floor of 63 would hold 65; one of 65 is cut to this page's width, so the next page holds it).
    assert!(run(&marks_page(64, 4, 1, 1, 64)).is_ok());
    let e = run(&marks_page(64, 4, 1, 1, 65)).unwrap_err();
    assert_eq!(e.code, Code::TooLarge);
    assert!(
        e.detail
            .contains("drawn pixels of a page 4160, at most 4096"),
        "{}",
        e.detail
    );
    // Page 65 x 4: cap 4,160 is 65 marks at 64; a floor of 65 would stop at 64.
    assert!(run(&marks_page(65, 4, 1, 1, 65)).is_ok());
    assert_eq!(
        run(&marks_page(65, 4, 1, 1, 66)).unwrap_err().code,
        Code::TooLarge
    );
}

#[test]
fn a_mark_wider_than_the_floor_pays_its_width() {
    // Page 128 x 4: cap 16 x 512 = 8,192; a mark of 128 x 4 costs its width, 512: 16 fit, 17 not.
    // Charged the floor alone (64 x 4 = 256) 32 would fit.
    assert!(run(&marks_page(128, 4, 128, 4, 16)).is_ok());
    let e = run(&marks_page(128, 4, 128, 4, 17)).unwrap_err();
    assert_eq!(e.code, Code::TooLarge);
    assert!(
        e.detail
            .contains("drawn pixels of a page 8704, at most 8192"),
        "{}",
        e.detail
    );
}

/// The cap of the file's pixels, spec 0001 §8.
const CAP: u64 = 20_000_000_000;

/// Pages (code 4, empty) whose tags add up to `total` pixels, each side kept inside the page-size
/// rule: 100,000 x 100,000 pages, one of 100,000 x q, then 3 x x and 4 x y for the rest.
fn dummies(total: u64) -> Vec<PageSpec> {
    let page = |w: u64, h: u64, dpi: u32| {
        PageSpec::new(4, w as u32, h as u32, 1)
            .set(Entry::rational(282, dpi, 1))
            .set(Entry::rational(283, dpi, 1))
    };
    let mut out = Vec::new();
    let mut left = total;
    while left >= 108_100_000 {
        out.push(page(12_000, 9_000, 100));
        left -= 108_000_000;
    }
    let m = left;
    let a = m / 12_000 - 1;
    out.push(page(12_000, a, 100));
    let r = m - 12_000 * a;
    let y = r % 3 + 3;
    let x = (r - 4 * y) / 3;
    assert_eq!(3 * x + 4 * y, r);
    out.push(page(3, x, 50));
    out.push(page(4, y, 50));
    out
}

#[test]
fn pixels_of_the_file_at_the_cap_and_one_past() {
    let d = good();
    let one = |s: &[Img]| {
        let a = atlas::build(s, 0);
        (a.w * a.h) as u64
    };
    let (dict, page, resi) = (one(&d.dict_shapes), one(&d.page_shapes), 24 * 16);
    // two BLCT pages: their tags (RESI is the page's own image) and PAGE twice, DICT once
    let fixed = 2 * resi + dict + 2 * page;
    for over in [0u64, 1] {
        let mut specs = dummies(CAP - fixed + over);
        let mut blct = Vec::new();
        for (i, strip) in [d.strip(), d.strip()].iter().enumerate() {
            let mut p = PageSpec::new(34718, 24, 16, 0)
                .set(Entry::rational(282, 100, 1))
                .set(Entry::rational(283, 100, 1));
            p.strip = strip.clone();
            if i == 0 {
                p = p.add(Entry::bytes(37680, 7, &d.ole2()));
            }
            blct.push(p);
        }
        specs.splice(0..0, blct);
        let built = build_tiff(&specs);
        // the tags alone are inside the cap (they leave out the atlases), so the file is read
        let doc = Document::parse(&built.bytes).expect("the tags alone fit");
        let mut dec = Decoder::new(&doc);
        let first = dec.decode_blc(&doc.pages[0]);
        let second = dec.decode_blc(&doc.pages[1]);
        if over == 0 {
            assert!(first.is_ok() && second.is_ok(), "exactly at the cap");
        } else {
            assert!(first.is_ok(), "DICT and PAGE of page 1 fit");
            let e = second.unwrap_err();
            assert_eq!(e.code, Code::TooLarge);
            assert!(
                e.detail
                    .contains("pixels of the file 20000000001, at most 20000000000"),
                "{}",
                e.detail
            );
        }
    }
}

/// One `BLCT` page of 24 x 16 and code 4 pages after it, so that the file's pixels are `CAP + over`
/// once the atlases that come before the image of interest (`charged` pixels) are read. Decodes
/// that page.
fn file_near_cap(
    strip: Vec<u8>,
    ole: &[u8],
    charged: u64,
    over: u64,
) -> Result<Bitmap, mdi_convert::refusal::Refusal> {
    let mut p = PageSpec::new(34718, 24, 16, 0)
        .set(Entry::rational(282, 100, 1))
        .set(Entry::rational(283, 100, 1))
        .add(Entry::bytes(37680, 7, ole));
    p.strip = strip;
    let mut specs = dummies(CAP + over - 24 * 16 - charged);
    specs.insert(0, p);
    let built = build_tiff(&specs);
    let doc = Document::parse(&built.bytes).expect("the tags alone fit");
    Decoder::new(&doc).decode_blc(&doc.pages[0])
}

#[test]
fn an_atlas_is_charged_to_the_file_before_it_is_decoded() {
    let d = good();
    let px = |s: &[Img]| {
        let a = atlas::build(s, 0);
        (a.w * a.h) as u64
    };
    let (dict, page) = (px(&d.dict_shapes), px(&d.page_shapes));
    let too_large = |r: Result<Bitmap, mdi_convert::refusal::Refusal>, what: &str| {
        let e = r.expect_err(what);
        assert_eq!(e.code, Code::TooLarge, "{what}: {}", e.detail);
        assert!(
            e.detail.contains("pixels of the file 20000000001"),
            "{what}"
        );
    };
    // DICT: its last byte is cut. Exactly at the cap the cut is the coder's; one pixel past, the
    // total is refused first.
    let mut ds = DictSpec::of(&d.id, &d.dict_shapes);
    ds.atlas.pop();
    let cut = ole2(&ds.bytes());
    let r = file_near_cap(d.strip(), &cut, dict, 0);
    assert_eq!(r.unwrap_err().code, Code::BlcCoder, "DICT, at the cap");
    too_large(file_near_cap(d.strip(), &cut, dict, 1), "DICT");
    // PAGE: its last byte is cut, the DICT whole.
    let mut p = d.parts();
    p.bodies[3].pop();
    let r = file_near_cap(p.strip(), &d.ole2(), dict + page, 0);
    assert_eq!(r.unwrap_err().code, Code::BlcCoder, "PAGE, at the cap");
    too_large(file_near_cap(p.strip(), &d.ole2(), dict + page, 1), "PAGE");
    // the whole page, one pixel short and exactly fitting
    assert!(file_near_cap(d.strip(), &d.ole2(), dict + page, 0).is_ok());
}

#[test]
fn drawn_pixels_of_a_page_are_charged_at_each_mark_not_after_the_last() {
    // 8 x 8: the cap is 16 x 64 = 1,024; a solid 8 x 8 mark costs 64: 16 fit, the 17th is refused,
    // and the 18th, which leaves the page, is never reached.
    assert!(run(&marks_page(8, 8, 8, 8, 16)).is_ok());
    let mut d = marks_page(8, 8, 8, 8, 1);
    let mut spots: Vec<Spot> = (0..17).map(|_| spot(Src::Page, 0, 0, 7, true)).collect();
    spots.push(spot(Src::Page, 0, 1, 7, true));
    d.layout(&spots);
    let e = run(&d).unwrap_err();
    assert_eq!(e.code, Code::TooLarge, "{}", e.detail);
    assert!(
        e.detail
            .contains("drawn pixels of a page 1088, at most 1024")
    );
    // the control: the 17th mark leaving the page is a position
    spots.truncate(16);
    spots.push(spot(Src::Page, 0, 1, 7, true));
    d.layout(&spots);
    assert_eq!(run(&d).unwrap_err().code, Code::BlctPositions);
}

/// Worst cases of time (release): `cargo test --release --test blct_totals -- --ignored --nocapture`.
mod worst {
    use super::*;
    use std::time::Instant;

    fn time(name: &str, d: &Desc, shape_marks: usize) {
        let strip = d.strip();
        let ole = d.ole2();
        let f = file(&[(strip.clone(), d.w as u32, d.h as u32)], Some(&ole));
        let t = Instant::now();
        let r = f.run().remove(0);
        let ms = t.elapsed().as_millis();
        let bm = r.unwrap_or_else(|e| panic!("{name}: {} {}", e.code.as_str(), e.detail));
        println!(
            "{name}: {shape_marks} marks, strip {} bytes, {ms} ms, {} x {}",
            strip.len(),
            bm.width(),
            bm.height()
        );
        assert_eq!((bm.width() as usize, bm.height() as usize), (d.w, d.h));
        assert!(ms < BOUND_MS, "{name}: {ms} ms");
    }

    /// About 25 times the slowest time measured (80 ms), so a loaded machine passes.
    const BOUND_MS: u128 = 2_000;

    #[test]
    #[ignore = "time: release"]
    fn a_page_at_the_drawn_pixel_cap_of_one_column_marks() {
        // 4000 x 5000: cap 320,000,000; a mark 1 wide and 5000 tall costs 320,000: 1,000 of them
        let mut d = Desc::new(4000, 5000);
        d.page_shapes = vec![Img::from_fn(1, 5000, |_, _| true)];
        d.dict_shapes = vec![Img::from_fn(1, 1, |_, _| true)];
        let spots: Vec<Spot> = (0..1_000)
            .map(|k| spot(Src::Page, 0, (k % 4000) as i64, 4999, k == 0))
            .collect();
        d.layout(&spots);
        time("drawn-pixel cap", &d, 1_000);
    }

    #[test]
    #[ignore = "time: release"]
    fn a_million_marks() {
        // 64,000,000 drawn pixels, the cap of 2000 x 2000
        let mut d = Desc::new(2000, 2000);
        d.page_shapes = vec![Img::from_fn(1, 1, |_, _| true)];
        d.dict_shapes = d.page_shapes.clone();
        let spots: Vec<Spot> = (0..1_000_000usize)
            .map(|k| {
                spot(
                    Src::Page,
                    0,
                    (k % 1000) as i64,
                    (k / 1000) as i64,
                    k % 1000 == 0,
                )
            })
            .collect();
        d.layout(&spots);
        time("1,000,000 marks", &d, 1_000_000);
    }

    #[test]
    #[ignore = "time: release"]
    fn a_large_atlas_from_few_bytes() {
        // 20,000 x 6,000 = 120,000,000 pixels, one shape, nearly all white
        let mut d = Desc::new(20, 20);
        d.dict_shapes = vec![Img::from_fn(1, 1, |_, _| true)];
        d.page_shapes = vec![Img::from_fn(1, 1, |_, _| true)];
        d.layout(&[spot(Src::Dict, 0, 1, 1, true)]);
        let big = Img::from_fn(6_000, 20_000, |x, y| {
            (x == 0 && y == 0) || (y == 19_999 && x == 5_999)
        });
        let mut p = d.parts();
        p.bodies[3] = [&[1u8][..], &atlas::bytes(&big)].concat();
        let f = file(&[(p.strip(), 20, 20)], Some(&d.ole2()));
        let t = Instant::now();
        let r = f.run().remove(0);
        let ms = t.elapsed().as_millis();
        println!("atlas 120 Mpx: strip {} bytes, {ms} ms", p.strip().len());
        let bm = r.unwrap_or_else(|e| panic!("{} {}", e.code.as_str(), e.detail));
        assert_eq!((bm.width(), bm.height()), (20, 20));
        assert!(ms < BOUND_MS, "{ms} ms");
    }
}

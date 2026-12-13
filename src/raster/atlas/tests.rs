//! The atlas of `PAGE` and `DICT` (MDI-FORMAT §12): made-up shapes, every rule and cap, hostile
//! bytes. No real data: every pixel is invented.

use crate::enc::atlas::{art, build, bytes};
use crate::enc::{Img, Rng};
use crate::raster::atlas::{self, Atlas, Shape};
use crate::refusal::{Code, Refusal};

fn load(data: &[u8]) -> Result<Atlas, Refusal> {
    let hdr = atlas::read_header(data)?;
    atlas::decode(data, &hdr)
}

fn refused(r: Result<Atlas, Refusal>, code: Code, words: &str) {
    match r {
        Ok(a) => panic!(
            "decoded {} shapes, wanted {code} ({words})",
            a.shapes().len()
        ),
        Err(e) => {
            assert_eq!(e.code, code, "{e}");
            assert!(e.detail.contains(words), "{:?} lacks {words:?}", e.detail);
        }
    }
}

fn sh(column: u32, width: u32, height: u32) -> Shape {
    Shape {
        column,
        width,
        height,
    }
}

/// A header alone: `96 00 BLCR`, 2 bytes, height, width.
fn header(w: u32, h: u32) -> Vec<u8> {
    let mut v = vec![0x96, 0, b'B', b'L', b'C', b'R', 0, 0];
    v.extend(h.to_le_bytes());
    v.extend(w.to_le_bytes());
    v
}

/// The black runs of row `y` of shape `i`, as (offset from its first column, length).
fn runs(a: &Atlas, i: usize, y: u32) -> Vec<(u32, u32)> {
    let (s, row) = (a.shape(i).unwrap(), a.row(y).unwrap());
    let black = |x: u32| row[(x >> 3) as usize] >> (7 - (x & 7)) & 1 == 1;
    let mut out: Vec<(u32, u32)> = Vec::new();
    for x in (0..s.width).filter(|x| black(s.column + x)) {
        match out.last_mut() {
            Some((at, len)) if *at + *len == x => *len += 1,
            _ => out.push((x, 1)),
        }
    }
    out
}

/// What the atlas gives for shape `i`, row `y`, as a row of 0 and 1 of the shape's width.
fn drawn(a: &Atlas, i: usize, y: u32) -> Vec<u8> {
    let w = a.shape(i).unwrap().width as usize;
    let mut row = vec![0u8; w];
    for (at, len) in runs(a, i, y) {
        for x in at..at + len {
            row[x as usize] = 1;
        }
    }
    row
}

#[test]
fn shapes_heights_and_black_runs_of_a_small_atlas() {
    let img = art(&["##.#.", ".#...", "...#.", "..#.#"]);
    let a = load(&bytes(&img)).unwrap();
    assert_eq!(a.shapes(), [sh(0, 2, 2), sh(3, 1, 3)]);
    assert_eq!(runs(&a, 0, 0), [(0, 2)]);
    assert_eq!(runs(&a, 0, 1), [(1, 1)]);
    assert_eq!(runs(&a, 1, 2), [(0, 1)]);
    assert!(runs(&a, 1, 1).is_empty());
    assert_eq!(a.shape(2), None);
    assert!(a.row(3).is_some() && a.row(4).is_none());
    // The smallest atlas: 2 x 2, one shape of one pixel.
    let a = load(&bytes(&art(&["#.", ".#"]))).unwrap();
    assert_eq!(a.shapes(), [sh(0, 1, 1)]);
}

#[test]
fn made_up_shapes_come_back_with_their_pixels() {
    let mut rng = Rng::new(4);
    for round in 0..40 {
        let n = 1 + rng.below(30) as usize;
        let shapes: Vec<Img> = (0..n)
            .map(|_| {
                // Widths from 1 (a one-column shape), heights 1 to 9 with the last row black
                // somewhere, so that the height is the shape's own; sometimes a blank row first.
                let (w, h) = (1 + rng.below(9) as usize, 1 + rng.below(9) as usize);
                let mut s = Img::random(&mut rng, w, h, 1, 2);
                let at = rng.below(w as u64) as usize;
                s.px[(h - 1) * w + at] = 1;
                s
            })
            .collect();
        let img = build(&shapes, round % 3);
        let a = load(&bytes(&img)).unwrap();
        assert_eq!(a.shapes().len(), n);
        let mut col = 0;
        for (i, s) in shapes.iter().enumerate() {
            assert_eq!(
                a.shape(i),
                Some(sh(col, s.w as u32, s.h as u32)),
                "round {round}"
            );
            for y in 0..s.h {
                assert_eq!(drawn(&a, i, y as u32), s.row(y), "shape {i} row {y}");
            }
            col += s.w as u32 + 1;
        }
    }
}

#[test]
fn black_at_both_edges_of_a_shape_and_the_atlas() {
    // Shape 0 black in its first and last column only, shape 1 in one column at the last edge.
    let shapes = [art(&["#.#", "#.#"]), art(&["#"])];
    let a = load(&bytes(&build(&shapes, 0))).unwrap();
    assert_eq!(a.shapes(), [sh(0, 3, 2), sh(4, 1, 1)]);
    assert_eq!(runs(&a, 0, 1), [(0, 1), (2, 1)]);
    assert_eq!(runs(&a, 1, 0), [(0, 1)]);
}

#[test]
fn every_rule_of_the_atlas_is_a_refusal_naming_what_was_met() {
    let s = Code::BlctSections;
    let case = |rows: &[&str], words: &str| refused(load(&bytes(&art(rows))), s, words);
    case(&["#.#"], "atlas 3 x 1, the height is under 2");
    case(
        &["#.", ".."],
        "no marker in the last row of an atlas of 2 columns",
    );
    case(
        &["#..", ".#."],
        "1 columns after the last marker (column 1), an atlas of 3",
    );
    case(
        &["#..", ".##"],
        "a shape of no columns: markers at columns 1 and 2",
    );
    case(
        &["..#", "#.#"],
        "a shape of no columns: a marker at column 0",
    );
    case(
        &["#.#", "..#"],
        "the marker column 2 is black at row 0, above the last row",
    );
    case(
        &["##", ".#"],
        "the marker column 1 is black at row 0, above the last row",
    );
    case(
        &["...", "..#"],
        "shape 0, columns 0 to 1, has no black pixel above the marker row",
    );
    case(&["#....", "..#.#"], "shape 1, columns 3 to 3");
}

#[test]
fn a_bad_header_is_a_section_fault_and_a_zero_side_is_a_coder_fault() {
    let good = bytes(&art(&["#.", ".#"]));
    let with = |at: usize, v: u8| {
        let mut t = good.clone();
        t[at] = v;
        t
    };
    refused(
        load(&with(1, 1)),
        Code::BlctSections,
        "image starts 96 01, not 96 00",
    );
    refused(
        load(&with(5, b'X')),
        Code::BlctSections,
        "token is 42 4c 43 58, not BLCR",
    );
    refused(load(&good[..3]), Code::BlctSections, "image is 3 bytes");
    refused(load(&[]), Code::BlctSections, "image is 0 bytes");
    refused(load(&header(0, 5)), Code::BlcCoder, "a side is 0");
    refused(load(&header(5, 0)), Code::BlcCoder, "a side is 0");
    // Bands that are cut or left over are the coder's.
    refused(
        load(&good[..good.len() - 1]),
        Code::BlcCoder,
        "data ran out",
    );
    let mut longer = good.clone();
    longer.push(0);
    refused(load(&longer), Code::BlcCoder, "after the last band");
}

#[test]
fn the_caps_are_held_by_the_header_before_anything_is_decoded() {
    let r = |w, h| atlas::read_header(&header(w, h)).map(|h| (h.width(), h.height()));
    assert_eq!(r(4_194_304, 2), Ok((4_194_304, 2)));
    assert_eq!(r(12_000, 10_000), Ok((12_000, 10_000)));
    assert_eq!(r(1, 20_000), Ok((1, 20_000)));
    let too = |x: Result<(u32, u32), Refusal>, words: &str| {
        let e = x.unwrap_err();
        assert_eq!(e.code, Code::TooLarge, "{e}");
        assert!(e.detail.contains(words), "{}", e.detail);
    };
    too(r(4_194_305, 2), "atlas 4194305 x 2");
    too(r(5, 20_001), "atlas 5 x 20001");
    too(r(12_000, 10_001), "atlas pixels 120012000");
    // exactly the cap of 120,000,000 pixels is accepted; 39,383 x 3,047 is one pixel over it
    assert_eq!(r(40_000, 3_000), Ok((40_000, 3_000)));
    assert_eq!(39_383u64 * 3_047, 120_000_001);
    too(r(39_383, 3_047), "atlas pixels 120000001");
    too(r(u32::MAX, u32::MAX), "atlas");
    // Height 1 is the rule's (sections), not a cap.
    assert_eq!(r(5, 1).unwrap_err().code, Code::BlctSections);
}

#[test]
fn at_most_65791_shapes() {
    let n = 65_791usize;
    let dot = art(&["#"]);
    let a = load(&bytes(&build(&vec![dot.clone(); n], 0))).unwrap();
    assert_eq!(a.shapes().len(), n);
    assert_eq!(a.shape(n - 1), Some(sh(2 * (n as u32 - 1), 1, 1)));
    refused(
        load(&bytes(&build(&vec![dot; n + 1], 0))),
        Code::TooLarge,
        "atlas shapes over 65791",
    );
}

#[test]
fn a_blank_atlas_at_the_width_cap_is_refused_for_its_markers_not_its_size() {
    let w = 4_194_304usize;
    let img = Img::new(w, 2);
    refused(
        load(&bytes(&img)),
        Code::BlctSections,
        "no marker in the last row",
    );
}

#[test]
fn cut_flipped_and_random_atlases_never_panic() {
    let mut rng = Rng::new(9);
    let shapes: Vec<Img> = (0..12)
        .map(|_| {
            let w = 1 + rng.below(5) as usize;
            let bits: Vec<bool> = (0..w * 3).map(|_| rng.byte() & 1 == 1).collect();
            Img::from_fn(w, 3, |x, y| y == 2 || bits[y * w + x])
        })
        .collect();
    let good = bytes(&build(&shapes, 1));
    assert!(load(&good).is_ok());
    for n in 0..good.len() {
        assert!(load(&good[..n]).is_err(), "cut at {n}");
    }
    for at in 0..good.len() * 8 {
        let mut t = good.clone();
        t[at / 8] ^= 0x80 >> (at % 8);
        let _ = load(&t);
    }
    for _ in 0..2000 {
        let mut t = good.get(..16).unwrap().to_vec();
        t.extend((0..rng.below(80)).map(|_| rng.byte()));
        let _ = load(&t);
    }
}

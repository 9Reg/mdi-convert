//! Code 34718, `BLCT` (MDI-FORMAT §12, the token variant): made-up pages drawn by a plain
//! per-pixel drawing in the test and compared with the decoder's. The refusals are in
//! `blct_refusals.rs`, the totals in `blct_totals.rs`. No real data: every pixel is invented.

mod common;
mod enc;

use enc::blct::{Desc, Mark, Spot, Src, file, random, shape, spot, vector_page, vector_parts};
use enc::{Img, Rng, fnv};
use mdi_convert::raster::{Bitmap, Decoder};
use mdi_convert::refusal::{Code, Refusal};

/// The page of `d`, with `d`'s `DICT`, alone in a file.
fn decode(d: &Desc) -> Result<Bitmap, Refusal> {
    let f = file(&[(d.strip(), d.w as u32, d.h as u32)], Some(&d.ole2()));
    f.run().remove(0)
}

fn same(bm: &Bitmap, img: &Img) {
    assert_eq!((bm.width() as usize, bm.height() as usize), (img.w, img.h));
    for y in 0..img.h {
        for x in 0..img.w {
            assert_eq!(
                bm.get(x as u32, y as u32),
                img.get(x, y) == 1,
                "pixel {x},{y}"
            );
        }
    }
}

fn check(d: &Desc) {
    let bm = decode(d).unwrap_or_else(|r| panic!("refused: {} {}", r.code.as_str(), r.detail));
    same(&bm, &d.draw());
}

/// Checks a page that may be past its drawn-pixel cap (a row of a mark costs at least 64, or the page's width if less): whether
/// it is inside, and so decodes.
fn check_charge(d: &Desc) -> bool {
    let cost = |m: &enc::blct::Mark| {
        let s = d.shape(m.src, m.index);
        s.h * s.w.max(64.min(d.w))
    };
    let inside = d.marks.iter().map(cost).sum::<usize>() <= 16 * d.w * d.h;
    if inside {
        check(d);
    } else {
        assert_eq!(decode(d).unwrap_err().code, Code::TooLarge);
    }
    inside
}

/// A page of `w` x `h` with these shapes: 3 of the page's, 2 of the document's, unlike each other.
fn base(w: usize, h: usize) -> Desc {
    let mut rng = Rng::new(7);
    let mut d = Desc::new(w, h);
    for (a, b) in [(3, 4), (1, 2), (5, 1)] {
        d.page_shapes.push(shape(&mut rng, a, b));
    }
    for (a, b) in [(2, 3), (4, 4)] {
        d.dict_shapes.push(shape(&mut rng, a, b));
    }
    d
}

#[test]
fn a_page_of_both_sources_in_two_lines() {
    let mut d = base(40, 30);
    d.residue = Img::from_fn(40, 30, |x, y| (x * 3 + y) % 11 == 0);
    d.layout(&[
        spot(Src::Page, 0, 2, 5, true),
        spot(Src::Dict, 1, 8, 6, false),
        spot(Src::Page, 2, 14, 7, false),
        spot(Src::Dict, 0, 3, 20, true),
        spot(Src::Page, 1, 9, 21, false),
    ]);
    check(&d);
    d.flag1 = false; // the page's shapes in order: 0, 1, 2 (so the marks name them so)
    d.layout(&[
        spot(Src::Page, 0, 2, 5, true),
        spot(Src::Dict, 1, 8, 6, false),
        spot(Src::Page, 1, 14, 7, false),
        spot(Src::Dict, 0, 3, 20, true),
        spot(Src::Page, 2, 9, 21, false),
    ]);
    check(&d);
}

#[test]
fn no_marks_of_one_source() {
    // No 0 marks: an empty block 1, with the DICT there and without its tag.
    let mut d = base(20, 20);
    d.layout(&[
        spot(Src::Page, 0, 1, 4, true),
        spot(Src::Page, 2, 6, 4, false),
    ]);
    check(&d);
    d.flag1 = false;
    check(&d);
    let bm = file(&[(d.strip(), 20, 20)], None).run().remove(0).unwrap();
    same(&bm, &d.draw());
    // No 1 marks, flag 1: an empty block 2; and flag 0.
    let mut d = base(20, 20);
    d.layout(&[
        spot(Src::Dict, 0, 1, 4, true),
        spot(Src::Dict, 1, 6, 4, false),
    ]);
    check(&d);
    d.flag1 = false;
    check(&d);
}

#[test]
fn one_mark_and_one_line() {
    for src in [Src::Page, Src::Dict] {
        let mut d = base(16, 16);
        d.layout(&[spot(src, 0, 4, 9, true)]);
        check(&d);
        // L = 1: one line of many marks, then the same marks in as many lines as marks.
        let spots: Vec<Spot> = (0..5)
            .map(|k| spot(src, k % 2, 1 + 3 * k as i64, 10, k == 0))
            .collect();
        d.layout(&spots);
        assert_eq!(d.marks.iter().filter(|m| m.line.is_some()).count(), 1);
        d.marks[0].line = None;
        check(&d);
        let spots: Vec<Spot> = (0..5)
            .map(|k| spot(src, k % 2, 1 + 3 * k as i64, 10 - k as i64, true))
            .collect();
        d.layout(&spots);
        check(&d);
    }
}

#[test]
fn indexes_at_the_byte_and_word_forms() {
    // 65,791 shapes: the most an index names. Solid boxes, 1 to 5 wide and 1 to 4 high by index.
    let boxes = |n: usize| -> Vec<Img> {
        (0..n)
            .map(|i| Img::from_fn(1 + (i / 5) % 4, 1 + i % 5, |_, _| true))
            .collect()
    };
    let mut d = Desc::new(260, 12);
    d.page_shapes = boxes(65_791);
    d.dict_shapes = boxes(65_791);
    // Every index form, from both tables, in two lines: the encoders and decoders are slow in
    // debug, so one page does it all.
    let picks = [0, 1, 253, 254, 255, 256, 257, 510, 511, 512, 65_789, 65_790];
    let mut spots = Vec::new();
    for (k, &i) in picks.iter().enumerate() {
        spots.push(spot(Src::Dict, i, 2 + 10 * k as i64, 8, k == 0));
        spots.push(spot(
            Src::Page,
            picks[picks.len() - 1 - k],
            6 + 10 * k as i64,
            8,
            false,
        ));
    }
    spots.push(spot(Src::Page, 65_790, 4, 11, true));
    spots.push(spot(Src::Dict, 255, 20, 11, false));
    d.layout(&spots);
    check(&d);
}

#[test]
fn many_lines_and_every_kind_of_step() {
    let mut d = base(60, 50);
    let mut spots = Vec::new();
    for k in 0..12i64 {
        // y goes down and up, x jumps back and forth (negative dy and x steps)
        let y = [30, 10, 40, 5, 45, 20, 20, 21, 19, 49, 4, 33][k as usize];
        spots.push(spot(
            Src::Dict,
            (k % 2) as usize,
            [50, 0, 25, 3, 40, 10, 11, 12, 30, 0, 55, 20][k as usize],
            y,
            true,
        ));
        spots.push(spot(Src::Page, (k % 3) as usize, 0, 0, false)); // placed below
    }
    // marks after a line start follow it, to the right or (a negative gap) back over it
    for k in 0..12 {
        let (line, follower) = (spots[2 * k].clone(), 2 * k + 1);
        let w = d.shape(Src::Dict, k % 2).w as i64;
        let back = k % 3 == 0;
        spots[follower].left = if back {
            line.left + 1
        } else {
            (line.left + w + 1).min(60 - 5)
        };
        spots[follower].bottom = (line.bottom - 1).clamp(0, 49);
        spots[follower].index = k % 2; // 3 and 1 wide
    }
    for s in &mut spots {
        if s.src == Src::Page {
            s.left = s.left.min(60 - d.shape(s.src, s.index).w as i64);
        }
    }
    d.layout(&spots);
    assert!(d.marks.iter().any(|m| m.gap < 0), "a negative gap");
    check(&d);
}

#[test]
fn a_gap_that_is_not_0_at_a_line_start_and_negative_ones() {
    let mut d = base(30, 20);
    let mut s = vec![
        spot(Src::Dict, 0, 5, 8, true),
        spot(Src::Dict, 1, 6, 9, false),
        spot(Src::Dict, 0, 9, 12, true),
    ];
    s[2].gap0 = 4;
    d.layout(&s);
    assert_eq!(d.marks[2].gap, 4);
    check(&d);
    s[2].gap0 = -3; // X + gap: a gap back from the line's x
    s[2].left = 2;
    d.layout(&s);
    assert_eq!(d.marks[2].gap, -3);
    check(&d);
    // the same page with the first mark's header x and y nonzero and a line step of 0
    d.layout(&[
        spot(Src::Page, 0, 9, 9, true),
        spot(Src::Page, 1, 1, 9, true),
    ]);
    assert!(d.marks[1].line.is_some());
    check(&d);
}

#[test]
fn marks_on_each_of_the_four_page_edges() {
    // shapes 3 x 4 (page 0) and 5 x 1 (page 2) on a 20 x 15 page
    for (name, left, bottom) in [
        ("left", 0, 8),
        ("right", 20 - 3, 8),
        ("top", 6, 3),
        ("bottom", 6, 14),
        ("top left", 0, 3),
        ("bottom right", 17, 14),
        ("top right", 17, 3),
        ("bottom left", 0, 14),
    ] {
        let mut d = base(20, 15);
        d.residue = Img::from_fn(20, 15, |x, y| (x + y) % 7 == 0);
        d.layout(&[spot(Src::Page, 0, left, bottom, true)]);
        let bm = decode(&d).unwrap_or_else(|r| panic!("{name}: {} {}", r.code.as_str(), r.detail));
        same(&bm, &d.draw());
        // a one-row shape on the first and last row, and at both ends
        d.layout(&[spot(
            Src::Page,
            2,
            left.min(15),
            if bottom < 8 { 0 } else { 14 },
            true,
        )]);
        check(&d);
    }
}

#[test]
fn the_bottom_row_is_where_the_shape_ends_not_its_top() {
    let mut d = base(10, 10);
    // 4 high: bottom row 3 puts the top at row 0; one more is out of the page at the top
    d.layout(&[spot(Src::Page, 0, 0, 3, true)]);
    check(&d);
    let s = d.shape(Src::Page, 0).clone();
    let bm = decode(&d).unwrap();
    for y in 0..4 {
        for x in 0..3 {
            assert!(!bm.get(x, y) || s.get(x as usize, y as usize) == 1);
        }
    }
}

#[test]
fn marks_that_overlap_are_or_ed() {
    let mut d = base(20, 20);
    d.layout(&[
        spot(Src::Page, 0, 4, 10, true),
        spot(Src::Dict, 1, 3, 11, false),
        spot(Src::Page, 0, 4, 10, false),
        spot(Src::Dict, 0, 5, 9, false),
    ]);
    d.residue = Img::from_fn(20, 20, |x, y| x == y);
    check(&d);
}

#[test]
fn shapes_one_column_wide_and_pages_of_every_width() {
    let mut decoded = 0;
    for &w in &enc::WIDTHS {
        for h in [1usize, 2, 9, 61] {
            let mut rng = Rng::new((w * 100 + h) as u64);
            let mut d = Desc::new(w, h);
            d.page_shapes = vec![shape(&mut rng, 1, h.min(3)), shape(&mut rng, w.min(4), 1)];
            d.dict_shapes = vec![shape(&mut rng, 1, 1), shape(&mut rng, 1, h)];
            d.residue = Img::random(&mut rng, w, h, 1, 5);
            let (s2, s3) = (d.dict_shapes[1].h as i64, d.page_shapes[0].h as i64);
            let last = w as i64 - 1;
            d.layout(&[
                spot(Src::Dict, 1, 0, s2 - 1, true),
                spot(Src::Page, 0, last, s3 - 1, true),
                spot(Src::Dict, 0, last, h as i64 - 1, true),
                spot(Src::Page, 1, 0, 0, false),
            ]);
            decoded += usize::from(check_charge(&d));
        }
    }
    // all but pages of under 16 columns
    assert!(decoded >= 4 * enc::WIDTHS.iter().filter(|w| **w >= 16).count());
}

#[test]
fn random_pages_of_fixed_seeds() {
    let mut marks = 0;
    for seed in 0..120u64 {
        let w = 1 + (seed as usize * 37) % 90;
        let h = 3 + (seed as usize * 13) % 70;
        let (np, nd) = (1 + (seed % 5) as usize, 1 + (seed % 7) as usize);
        let d = random(seed, w, h, np, nd, 1 + (seed % 40) as usize);
        if check_charge(&d) {
            marks += d.marks.len();
        }
    }
    assert!(marks > 1000);
}

#[test]
fn one_dict_for_several_pages_and_blcr_pages_among_them() {
    let a = random(1, 50, 40, 3, 4, 20);
    let mut b = random(2, 33, 25, 2, 4, 15);
    b.dict_shapes = a.dict_shapes.clone();
    let mut c = random(3, 64, 64, 4, 4, 30);
    c.dict_shapes = a.dict_shapes.clone();
    // a BLCR page: the plain form of an image, between BLCT pages
    let plain = Img::random(&mut Rng::new(9), 41, 77, 1, 3);
    let blcr = enc::blc::strip(&plain, &enc::blc::natural(&plain));
    let pages = [
        (a.strip(), 50, 40),
        (blcr, 41, 77),
        (b.strip(), 33, 25),
        (c.strip(), 64, 64),
    ];
    let f = file(&pages, Some(&a.ole2()));
    let out = f.run();
    same(out[0].as_ref().unwrap(), &a.draw());
    same(out[1].as_ref().unwrap(), &plain);
    same(out[2].as_ref().unwrap(), &b.draw());
    same(out[3].as_ref().unwrap(), &c.draw());

    // Pages in another order through one decoder (the DICT is read on the first BLCT page asked).
    let doc = f.doc();
    let mut dec = Decoder::new(&doc);
    for (i, want) in [
        (3, c.draw()),
        (2, b.draw()),
        (1, plain.clone()),
        (0, a.draw()),
        (3, c.draw()),
    ] {
        same(&dec.decode_blc(&doc.pages[i]).unwrap(), &want);
    }
}

#[test]
fn a_line_start_mark_is_not_confused_with_a_following_one() {
    // marks of one line after a step: the step applies to the line's start only
    let mut d = base(40, 30);
    d.layout(&[
        spot(Src::Page, 0, 1, 5, true),
        spot(Src::Page, 1, 6, 5, false),
        spot(Src::Dict, 0, 2, 15, true),
        spot(Src::Dict, 1, 9, 15, false),
        spot(Src::Dict, 1, 14, 14, false),
    ]);
    let ms: Vec<&Mark> = d.marks.iter().collect();
    assert!(ms[2].line.is_some() && ms[3].line.is_none() && ms[4].line.is_none());
    check(&d);
}
// The vector: two made-up pages of one file (`vector_page`: both flags, page numbers 2 and 5), their
// strips and the decoded pixels, as FNV-1a hashes fixed once. The expected values were not taken
// from this decoder: `probes/blc-34718/blct_draw.py`'s `place` and `draw` drew the pixels of the
// made-up description with the position streams that `bpgr_dec.py` read from the made-up file
// of the made-up file, and the strips' index blocks are stored zlib, so no compressor's
// version changes a hash. Any change to the encoder's bytes or to the decoder's reading fails here.
/// (page number, flag, strip bytes, strip hash, pixel hash).
const VECTOR_PAGES: [(u32, bool, usize, u64, u64); 2] = [
    (2, true, 3316, 0x1526_15b9_2f51_ec99, 0x08e1_5428_4004_e113),
    (5, false, 3249, 0x583e_14ae_be04_c6b2, 0x8b86_a214_f2fe_36e7),
];

/// The `DICT` stream of the file: its bytes and hash (its fields were read with `struct`, apart from the decoder).
const VECTOR_DICT: (usize, u64) = (3095, 0xa7ce_d295_4446_82fc);

fn pixels(bm: &Bitmap) -> Vec<u8> {
    let (w, h) = (bm.width(), bm.height());
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| u8::from(bm.get(x, y)))
        .collect()
}

/// What the vector page must hold for its hashes to bind every rule (the review's list).
fn assert_vector_facts(d: &Desc) {
    let places = d.places();
    let n = d.marks.len();
    let starts: Vec<usize> = (0..n)
        .filter(|&k| k == 0 || d.marks[k].line.is_some())
        .collect();
    assert!(
        !n.is_multiple_of(8) && !starts.len().is_multiple_of(8) && starts.len() != n,
        "bit counts"
    );
    assert_ne!(d.x0, d.y0);
    let gaps: Vec<i32> = d.marks.iter().map(|m| m.gap).collect();
    assert!(gaps.iter().any(|&g| g < 0) && gaps.iter().any(|&g| g > 0));
    assert!(
        starts.iter().any(|&k| d.marks[k].gap != 0),
        "gap at a line start"
    );
    assert!(d.marks.iter().any(|m| m.bottom != 0));
    let lines: Vec<(i32, i32)> = d.marks.iter().skip(1).filter_map(|m| m.line).collect();
    assert!(
        lines.windows(2).any(|w| w[1].0 < w[0].0),
        "line x not sorted"
    );
    assert!(lines.windows(2).any(|w| w[1].0 > w[0].0));
    assert!(
        lines.iter().any(|l| l.1 < 0) && lines.iter().any(|l| l.1 > 0),
        "line y"
    );
    let size = |k: usize| {
        let s = d.shape(places[k].0, places[k].1);
        (s.w, s.h)
    };
    assert!((0..n).any(|k| size(k).0 != size(0).0) && (0..n).any(|k| size(k).1 != size(0).1));
    if d.flag1 {
        // an index of 256 or more from each table, the word's two bytes unlike
        for src in [Src::Dict, Src::Page] {
            let high = places.iter().filter(|p| p.0 == src && p.1 >= 256);
            assert!(
                high.map(|p| p.1 - 255).any(|v| v >> 8 != v & 0xff),
                "{src:?}"
            );
        }
    }
    // the black of two marks on one pixel (or-ed, not xor-ed), and RESI black under and outside
    let mut seen = vec![0u8; d.w * d.h];
    let mut covered = vec![false; d.w * d.h];
    for &(src, index, left, bottom) in &places {
        let s = d.shape(src, index);
        for y in 0..s.h {
            for x in 0..s.w {
                let at = (bottom as usize + 1 - s.h + y) * d.w + left as usize + x;
                covered[at] = true;
                seen[at] += s.get(x, y);
            }
        }
    }
    assert!(seen.iter().any(|&c| c >= 2), "overlapping ink");
    assert!(
        (0..seen.len()).any(|i| d.residue.px[i] == 1 && covered[i]),
        "RESI under a mark"
    );
    assert!(
        (0..seen.len()).any(|i| d.residue.px[i] == 1 && !covered[i]),
        "RESI outside"
    );
}

#[test]
fn the_vector_pages_hold_every_fact_of_the_page_layer() {
    let pages: Vec<Desc> = VECTOR_PAGES.iter().map(|p| vector_page(p.1)).collect();
    let strips: Vec<Vec<u8>> = pages
        .iter()
        .zip(&VECTOR_PAGES)
        .map(|(d, p)| vector_parts(d, p.0).strip())
        .collect();
    // PTRS flag 1 on the first, 0 on the second; DICT is the file's, the same for both
    assert_eq!(pages[0].dict(), pages[1].dict());
    let dict = pages[0].dict();
    assert_eq!((dict.len(), fnv(&dict)), VECTOR_DICT);
    assert_vector_facts(&pages[0]);
    assert_vector_facts(&pages[1]);
    let page_numbers: Vec<u32> = strips
        .iter()
        .map(|s| u32::from_le_bytes(s[24 + 36..24 + 40].try_into().unwrap()))
        .collect();
    assert_eq!(page_numbers, [2, 5]);
    let sized: Vec<_> = strips.iter().map(|s| (s.clone(), 70, 50)).collect();
    let got = file(&sized, Some(&pages[0].ole2())).run();
    for ((p, strip), (d, r)) in VECTOR_PAGES.iter().zip(&strips).zip(pages.iter().zip(got)) {
        let bm = r.unwrap_or_else(|e| panic!("{} {}", e.code.as_str(), e.detail));
        assert_eq!(
            (strip.len(), fnv(strip)),
            (p.2, p.3),
            "strip of page {}",
            p.0
        );
        assert_eq!(fnv(&pixels(&bm)), p.4, "pixels of page {}", p.0);
        same(&bm, &d.draw());
    }
}

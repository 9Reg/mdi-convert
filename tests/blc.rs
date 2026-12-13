//! Code 34718, `BLCR` (MDI-FORMAT §12): made-up pages of known pixels, strips derived by hand,
//! every refusal row, hostile strips. No real data: every pixel is invented.

mod common;
mod enc;

use enc::blc::{Mode, image, natural, strip};
use enc::{BitWriter, Img, Rng, file_with, fnv};
use mdi_convert::container::Document;
use mdi_convert::raster::{Bitmap, Decoder};
use mdi_convert::refusal::{Code, Refusal};

/// Decodes `strip` as a page of `w` x `h`. The file is built as a 100 x 100 page (the container
/// refuses a side under 3 points, which the decoder alone does not), then the size is set.
fn decode(w: usize, h: usize, strip: &[u8]) -> Result<Bitmap, Refusal> {
    let file = file_with(34718, 100, 100, strip, |p| p);
    let doc = Document::parse(&file)?;
    let mut page = doc.pages.first().cloned().expect("a page");
    page.width = w as u32;
    page.height = h as u32;
    Decoder::new(&doc).decode_blc(&page)
}

/// Bits written as text ("001 0101"), spaces ignored, padded with zeros to a byte.
fn bs(s: &str) -> Vec<u8> {
    let mut w = BitWriter::default();
    for c in s.chars().filter(|c| !c.is_whitespace()) {
        w.put(u64::from(c == '1'), 1);
    }
    w.out
}

/// The 24 header bytes of a strip, then the image form: height, width, then `bands`.
fn hand(w: u32, h: u32, bands: &[u8]) -> Vec<u8> {
    let mut s = vec![0x18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0, 0];
    s.extend([
        0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0x96, 0, b'B', b'L', b'C', b'R', 0, 0,
    ]);
    s.extend(h.to_le_bytes());
    s.extend(w.to_le_bytes());
    s.extend(bands);
    s
}

fn refused(r: Result<Bitmap, Refusal>, code: Code, words: &str) {
    match r {
        Ok(_) => panic!("decoded, wanted {code} ({words})"),
        Err(e) => {
            assert_eq!(e.code, code, "{e}");
            assert!(
                e.detail.contains(words),
                "detail {:?} lacks {words:?}",
                e.detail
            );
        }
    }
}

fn code_of(r: Result<Bitmap, Refusal>) -> Code {
    r.expect_err("must be refused").code
}

fn same(bm: &Bitmap, img: &Img) -> bool {
    bm.width() as usize == img.w && bm.height() as usize == img.h && bm.data() == img.pack()
}

fn round_trip(img: &Img, modes: &[Mode]) {
    let s = strip(img, modes);
    let bm =
        decode(img.w, img.h, &s).unwrap_or_else(|e| panic!("{} x {} {modes:?}: {e}", img.w, img.h));
    assert!(same(&bm, img), "{} x {} {modes:?}", img.w, img.h);
}

// ---------------------------------------------------------------------------------------------
// Made-up pictures

const WIDTHS: [usize; 10] = [1, 2, 7, 8, 9, 15, 16, 17, 64, 1000];
const HEIGHTS: [usize; 7] = [1, 59, 60, 61, 119, 120, 121];

/// Black rectangles on white, some rows blank: a page of text, roughly.
fn text_like(rng: &mut Rng, w: usize, h: usize) -> Img {
    let mut img = Img::new(w, h);
    for _ in 0..(w * h / 40).clamp(1, 400) {
        let (x0, y0) = (rng.below(w as u64) as usize, rng.below(h as u64) as usize);
        let (dx, dy) = (1 + rng.below(6) as usize, 1 + rng.below(9) as usize);
        for y in y0..(y0 + dy).min(h) {
            for x in x0..(x0 + dx).min(w) {
                img.px[y * w + x] = 1;
            }
        }
    }
    img
}

fn patterns(rng: &mut Rng, w: usize, h: usize) -> Vec<(&'static str, Img)> {
    vec![
        ("blank", Img::new(w, h)),
        ("black", Img::from_fn(w, h, |_, _| true)),
        ("noise 1/50", Img::random(rng, w, h, 1, 50)),
        ("noise 1/8", Img::random(rng, w, h, 1, 8)),
        ("noise 1/2", Img::random(rng, w, h, 1, 2)),
        ("noise 7/8", Img::random(rng, w, h, 7, 8)),
        ("text", text_like(rng, w, h)),
        ("row stripes", Img::from_fn(w, h, |_, y| y % 3 == 0)),
        ("column stripes", Img::from_fn(w, h, |x, _| x % 2 == 1)),
        ("diagonal", Img::from_fn(w, h, |x, y| (x + y) % 5 < 2)),
        ("blank rows between noise", {
            let n = Img::random(rng, w, h, 1, 3);
            Img::from_fn(w, h, |x, y| y % 4 != 0 && n.get(x, y) == 1)
        }),
    ]
}

#[test]
fn made_up_pictures_come_back_pixel_for_pixel() {
    let mut rng = Rng::new(34718);
    for &w in &WIDTHS {
        for &h in &HEIGHTS {
            for (name, img) in patterns(&mut rng, w, h) {
                let modes = natural(&img);
                let s = strip(&img, &modes);
                let bm = decode(w, h, &s).unwrap_or_else(|e| panic!("{name} {w} x {h}: {e}"));
                assert!(same(&bm, &img), "{name} {w} x {h}");
            }
        }
    }
}

#[test]
fn every_way_of_writing_a_band_gives_the_same_picture() {
    // Coded bands, a one-colour band between them (its pixels and pads are context), a short last
    // band; each band in each mode it allows.
    let mut rng = Rng::new(7);
    for &w in &[1usize, 7, 8, 9, 17, 64] {
        for (h, flat_rows) in [
            (121usize, 60..120),
            (119, 0..60),
            (180, 60..120),
            (61, 0..60),
        ] {
            for colour in [false, true] {
                let n = Img::random(&mut rng, w, h, 1, 3);
                let img = Img::from_fn(w, h, |x, y| {
                    if flat_rows.contains(&y) {
                        colour
                    } else {
                        n.get(x, y) == 1
                    }
                });
                let bands = h.div_ceil(60);
                let flat_band = flat_rows.start / 60;
                let one = if colour { Mode::Black } else { Mode::White };
                for coded in [Mode::Plain, Mode::Flags, Mode::Noisy] {
                    for flat in [one, Mode::Plain, Mode::Flags, Mode::Noisy] {
                        let modes: Vec<Mode> = (0..bands)
                            .map(|b| if b == flat_band { flat } else { coded })
                            .collect();
                        round_trip(&img, &modes);
                    }
                }
            }
        }
    }
}

#[test]
fn one_colour_rows_inside_a_coded_band_and_blank_bands() {
    let mut rng = Rng::new(9);
    for &w in &[3usize, 8, 13, 100] {
        let n = Img::random(&mut rng, w, 130, 1, 4);
        // Rows of one colour of both colours among coded ones, in every band.
        let img = Img::from_fn(w, 130, |x, y| match y % 7 {
            1 => true,
            4 => false,
            _ => n.get(x, y) == 1,
        });
        for m in [Mode::Flags, Mode::Noisy, Mode::Plain] {
            round_trip(&img, &[m, m, m]);
        }
        let blank = Img::new(w, 130);
        round_trip(&blank, &[Mode::White; 3]);
        round_trip(&blank, &[Mode::Plain, Mode::Flags, Mode::White]);
    }
}

#[test]
fn the_run_length_k_reaches_14_and_the_clamp_at_224() {
    // A blank page: right guesses only, k' climbs by 3 3 4 5 6 8 and stops at 224 (k = 14).
    let blank = Img::new(4000, 120);
    let (_, st) = image(&blank, &[Mode::Plain, Mode::Plain]);
    assert_eq!(st.max_k, 14);
    assert!(st.hit_cap > 0);
    round_trip(&blank, &[Mode::Plain, Mode::Plain]);
    // After the clamp a miss takes k' from 224 to 212 (k = 13). This holds the cap only from 228
    // up; `a_cap_of_225_to_227_gives_another_picture` holds it from below. The blank page and a
    // few black pixels, in bands after k' reached 224:
    let spots = [
        (2000, 130),
        (100, 150),
        (3000, 170),
        (500, 200),
        (3500, 230),
    ];
    let dots = Img::from_fn(4000, 240, |x, y| spots.contains(&(x, y)));
    let modes = [Mode::Plain; 4];
    let (_, st) = image(&dots, &modes);
    assert!(st.hit_cap > 0 && st.miss_words >= 5);
    round_trip(&dots, &modes);
    // Noise: k' stays low (k = 3 at most here, k = 0 falls by 0).
    let mut rng = Rng::new(3);
    let noise = Img::random(&mut rng, 300, 120, 1, 2);
    let (_, st) = image(&noise, &[Mode::Plain, Mode::Plain]);
    assert!(
        st.miss_words > 100 && st.max_k <= 3 && st.k0_words > 1000,
        "{st:?}"
    );
    round_trip(&noise, &[Mode::Plain, Mode::Plain]);
    // Sparse dots on a blank page: long runs, misses at high k (k = 6 and up all fall by 12).
    let dots = Img::from_fn(2000, 180, |x, y| (x * 7 + y * 13) % 1999 == 0);
    let (_, st) = image(&dots, &[Mode::Plain; 3]);
    assert!(st.miss_words > 10);
    round_trip(&dots, &[Mode::Plain; 3]);
}

/// A one-band picture `w` x 60 in which the pixels of the all-white context, in reading order,
/// are wrong (against the predictor) where `wrong` says, and right after the list. Made from the
/// predictor alone: no coder, no k', no strip.
fn steered(w: usize, wrong: &[bool]) -> (Img, usize) {
    const H: usize = 60;
    let mut q: Vec<u8> = (0..1024u32)
        .map(|c| [7u8, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0][c.count_ones() as usize])
        .collect();
    let mut px = vec![0u8; w * H];
    let mut seen = 0;
    for y in 0..H {
        for x in 0..w {
            let at = |y: i64, x: i64| -> usize {
                if y < 0 || x < 0 || x >= w as i64 {
                    0
                } else {
                    usize::from(px[y as usize * w + x as usize])
                }
            };
            let (yy, xx) = (y as i64, x as i64);
            let mut c = 0;
            for t in -1..=1 {
                c = c << 1 | at(yy - 2, xx + t);
            }
            for t in -2..=2 {
                c = c << 1 | at(yy - 1, xx + t);
            }
            for t in -2..=-1 {
                c = c << 1 | at(yy, xx + t);
            }
            let miss = c == 0 && {
                seen += 1;
                wrong.get(seen - 1) == Some(&true)
            };
            let black = (q[c] < 4) != miss;
            q[c] = if black {
                q[c].saturating_sub(1)
            } else {
                (q[c] + 1).min(7)
            };
            px[y * w + x] = u8::from(black);
        }
    }
    (Img::from_fn(w, H, |x, y| px[y * w + x] == 1), seen)
}

#[test]
fn a_cap_of_225_to_227_gives_another_picture() {
    // Words of one context (`0` = 2^k rights, `1` = a miss at once), 53 of them: 34 `0`, then
    // `1010111111111111110`. By §12's table they take k' from 16 to 224 and then down and up so
    // that the next word has k = 3 under a cap of 224 and k = 4 under 225 (found by a search over
    // paired k' states; 226 and 227 give another picture here too, as measured). Then 40 misses,
    // each after 0 to 4 rights, which let the readings drift apart for good.
    let words = "0".repeat(34) + "1010111111111111110";
    assert_eq!(words.len(), 53);
    let (mut k, mut wrong) = (16usize, Vec::new());
    for word in words.chars() {
        let kk = k >> 4;
        if word == '0' {
            wrong.extend(std::iter::repeat_n(false, 1 << kk));
            k = (k + [3, 3, 4, 5, 6, 8][kk.min(5)]).min(224);
        } else {
            wrong.push(true);
            k -= [0, 3, 6, 6, 8, 10, 12][kk.min(6)];
        }
    }
    assert_eq!(k >> 4, 3, "the words end at k = 3");
    for i in 0..40 {
        wrong.extend(std::iter::repeat_n(false, i % 5));
        wrong.push(true);
    }
    let w = ((wrong.len() + 1000) / 40 + 400).next_multiple_of(8);
    let (img, seen) = steered(w, &wrong);
    assert!(seen >= wrong.len(), "{seen} pixels of context 0");
    let s = strip(&img, &[Mode::Plain]);
    let bm = decode(w, 60, &s).expect("decodes");
    assert!(same(&bm, &img));
}

/// The black pixels in the ten pixels around each coded pixel, for each context that occurs.
fn counts_of_black_seen(img: &Img) -> [bool; 11] {
    let at = |y: i64, x: i64| -> u32 {
        if y < 0 || x < 0 || x >= img.w as i64 {
            0
        } else {
            u32::from(img.get(x as usize, y as usize))
        }
    };
    let mut seen = [false; 11];
    for y in 0..img.h as i64 {
        for x in 0..img.w as i64 {
            let ring = (-1..=1).map(|t| at(y - 2, x + t)).sum::<u32>()
                + (-2..=2).map(|t| at(y - 1, x + t)).sum::<u32>()
                + (-2..=-1).map(|t| at(y, x + t)).sum::<u32>();
            if let Some(s) = seen.get_mut(ring as usize) {
                *s = true;
            }
        }
    }
    seen
}

// The vector: `enc::vector_page(41)`, its strip and its pixels, as hashes fixed once.
// The pixels were also decoded from the strip by `probes/blc-34718/blc.c` (cc, run on the strip
// with the pixels as its key): 0 wrong, the strip ends on its last byte.
const VECTOR_STRIP_LEN: usize = 14_740;
const VECTOR_STRIP_FNV: u64 = 2_588_612_988_363_082_495;
const VECTOR_PIXELS_FNV: u64 = 13_424_518_758_191_054_937;

#[test]
fn a_made_up_page_holds_every_constant_of_the_coder_in_both_directions() {
    // The page is in the tests (no real file) and the numbers are fixed: a constant changed in the
    // decoder and the encoder together changes the strip's hash, one changed in the decoder alone
    // changes the pixels. The strip was made by `tests/enc` (so its hash is this encoder's), and
    // `blc.c` was run on it once: it decodes to these pixels, so the pixels' hash is the picture's.
    let img = enc::vector_page(41);
    // Band 0 and the short band coded plain (blank rows are coded too), band 1 with flags.
    let modes = [Mode::Plain, Mode::Flags, Mode::Plain];
    let (_, st) = image(&img, &modes);
    // What the page must reach, so that the hashes hold what they are for.
    assert_eq!(st.max_k, 14, "k' reaches its cap");
    assert!(st.hit_cap > 0 && st.k0_words > 100 && st.miss_words > 100);
    assert!(
        counts_of_black_seen(&img).iter().all(|&s| s),
        "every count of black pixels in a context, 0 to 10, occurs"
    );
    let s = strip(&img, &modes);
    assert_eq!(
        (s.len(), fnv(&s), fnv(&img.pack())),
        (VECTOR_STRIP_LEN, VECTOR_STRIP_FNV, VECTOR_PIXELS_FNV),
        "strip length, strip and pixels"
    );
    let bm = decode(img.w, img.h, &s).expect("decodes");
    assert_eq!(fnv(bm.data()), VECTOR_PIXELS_FNV);
    assert!(same(&bm, &img));
}

#[test]
fn the_predictor_and_k_carry_over_from_band_to_band_but_the_runs_do_not() {
    // Two bands with the same rows: the second starts with the first's k' and predictors, so its
    // words differ from the first's; the picture is the same either way.
    let mut rng = Rng::new(11);
    let top = Img::random(&mut rng, 40, 60, 1, 6);
    let img = Img::from_fn(40, 120, |x, y| top.get(x, y % 60) == 1);
    let s = strip(&img, &[Mode::Plain, Mode::Plain]);
    let ends = image(&img, &[Mode::Plain, Mode::Plain]).1.ends;
    let (first, second) = (&s[40..40 + ends[0]], &s[40 + ends[0]..]);
    assert_ne!(first, second);
    round_trip(&img, &[Mode::Plain, Mode::Plain]);
}

// ---------------------------------------------------------------------------------------------
// Strips worked out by hand from §12 (no table of the decoder or the encoder is used)

#[test]
fn one_pixel_pages_in_the_one_colour_bands() {
    // `10 1` + zeros = a0: white. `10 0` + zeros = 80: black.
    let white = decode(1, 1, &hand(1, 1, &[0xa0])).unwrap();
    assert_eq!((white.data(), white.black_count()), (&[0u8][..], 0));
    let black = decode(1, 1, &hand(1, 1, &[0x80])).unwrap();
    assert_eq!(black.data(), &[0x80]);
    // 9 x 61: two one-colour bands. Black rows, pad bits 0 in the bitmap.
    let b = decode(9, 61, &hand(9, 61, &[0x80, 0xa0])).unwrap();
    assert_eq!(b.black_count(), 9 * 60);
    assert_eq!(b.row(59), Some(&[0xff, 0x80][..]));
    assert_eq!(b.row(60), Some(&[0, 0][..]));
}

#[test]
fn a_black_pixel_first_in_a_row_of_eight() {
    // 8 x 1, pixel 0 black, `00` (no flags). Every context starts at k' = 16 (k = 1), the
    // predictor 7 for 0 or 1 black neighbours: white.
    //   x0  context of 0 black: wrong at once         `1` + 1 bit r = 0      k' 16 - 3 = 13
    //   x1  left pixels 0,1 (1 black): right, 2 run   `0`
    //   x2  left 1,0 (1 black): right                 `0`
    //   x3  all white again, the first context: k = 0 `0` (one right)        k' 13 + 3 = 16
    //   x4  k' = 16, k = 1: two rights (x4, x5)       `0`
    //   x6  two rights (x6, x7)                       `0`
    let s = hand(8, 1, &bs("00 10 0 0 0 0 0"));
    assert_eq!(s.last(), Some(&0));
    assert_eq!(&s[40..], &[0x20, 0x00]);
    let bm = decode(8, 1, &s).unwrap();
    assert_eq!(bm.data(), &[0x80]);
}

#[test]
fn pads_move_the_predictor_of_their_own_context() {
    // 3 x 5 (padded to 8). Rows 0, 2, 3 are one colour (white), rows 1 and 4 are black coded rows
    // (mode 01: flags, then the words). Flags: row 59 first, so rows 3, 2, 1, 0 are the last four
    // bits of each 60: "one colour" 1 1 0 1, "white" 1 1 0 1 (the free bit of coded row 1 is 0).
    // Row 1, all neighbours above white, the white row's pads change nothing:
    //   x0 context 0: predictor 7, white, wrong       `10`   (k = 1, r = 0 in one bit)
    //   x1 left 0,1: predictor 7, white, wrong        `10`
    //   x2 left 1,1: predictor 6 (two black), white, wrong; predictor 5   `10`
    //   pads x3..x7 copy black: each steps this context's predictor, 5 4 3 2 1 0
    // Row 4 (rows 2 and 3 above are white):
    //   x0 context 0 again: predictor 6, white, wrong; k' is 13, k = 0: `1` and no bits
    //   x1 the second context again: predictor 6, white, wrong: `1`
    //   x2 left 1,1: predictor 0 by the pads: black, right; k' 13, k = 0: `0`
    let flags = format!("{}1101", "0".repeat(56));
    let s = hand(3, 5, &bs(&format!("01 {flags} {flags} 10 10 10 1 1 0")));
    let bm = decode(3, 5, &s).unwrap();
    assert_eq!(bm.data(), &[0, 0xe0, 0, 0, 0xe0]);
}

#[test]
fn the_outside_is_white_at_the_right_edge() {
    // 8 x 3 (no pads). Row 0 black and row 1 white, both one colour; row 2 coded, all black.
    // Flags: row 59 first, rows 0 and 1 are the last two of the 60: "one colour" 0..0 0 1 1;
    // "white" 0..0 0 1 0 (row 2 free: 0, row 1 white, row 0 black).
    // Contexts of row 2 (rows above: 3 pixels of row 0, 5 of row 1; left 2):
    //   x0 (white, black, black | 5 white | 0 0): 2 black, predictor 6, white, wrong     `10`
    //   x1 (111 | | 0 1): 4 black, predictor 5, white, wrong                              `10`
    //   x2 (111 | | 1 1): 5 black, predictor 4, white, wrong; then 3 (k' 13)              `10`
    //   x3 same context: predictor 3, black, right; k = 0                                 `0`
    //   x4 same: predictor 2, right, k' = 16, k = 1: two rights, x4 and x5                `0`
    //   (x5 uses the second right; the predictor reaches 0)
    //   x6 same: predictor 0, right; k' 16, k = 1: two rights, but x7 is another context `0`
    //   x7 (110: column 8 is white | | 1 1): 4 black, predictor 5, white, wrong           `10`
    // With column 8 black x7 would be the context of x2's kind and read `0`.
    let s = hand(
        8,
        3,
        &bs(&format!(
            "01 {0}011 {0}010 10 10 10 0 0 0 10",
            "0".repeat(57)
        )),
    );
    let bm = decode(8, 3, &s).unwrap();
    assert_eq!(bm.data(), &[0xff, 0x00, 0xff]);
    // Row 59 first: the flags read from row 0 first are another page.
    let s = hand(
        8,
        3,
        &bs(&format!(
            "01 110{0} 010{0} 10 10 10 0 0 0 10",
            "0".repeat(57)
        )),
    );
    // They put row 0 in the coded rows' place: the words that follow no longer fit the strip.
    refused(
        decode(8, 3, &s),
        Code::BlcCoder,
        "band 0: data ran out in a run word",
    );
}

/// The 60 flag bits of a band, row 59 first, a 1 at each of `rows`.
fn flag_bits(rows: &[usize]) -> String {
    (0..60)
        .map(|i| if rows.contains(&(59 - i)) { '1' } else { '0' })
        .collect()
}

#[test]
fn the_predictor_of_a_context_with_no_black_pixel_starts_at_7() {
    // 1 x 10: rows 0, 3, 6 and 9 are black and coded, the six between are white and one colour (so
    // they change no predictor), and every pixel of x = 0 has an all-white context: the first
    // context of the table. Its predictor starts at 7 and falls 6 5 4 (a wrong guess each time);
    // at 4 it still guesses white, so the fourth black pixel is wrong too. k' 16 (k = 1), then 13.
    //   row 0   `10` (k = 1: one bit, r = 0)      rows 3, 6, 9   `1` (k = 0: no bits)
    let flat = [1, 2, 4, 5, 7, 8];
    let bits = format!("01 {} {} 10 1 1 1", flag_bits(&flat), flag_bits(&flat));
    let bm = decode(1, 10, &hand(1, 10, &bs(&bits))).unwrap();
    assert_eq!(bm.data(), &[0x80, 0, 0, 0x80, 0, 0, 0x80, 0, 0, 0x80]);
}

#[test]
fn flags_of_rows_that_are_coded_or_missing_are_free() {
    // The page of `pads_move_...` with the free bits set. Rows 5 .. 59 do not exist in a short
    // band; row 4 is coded (its first-pixel flag is not used); so are rows 1 and 4 in that.
    let img = Img::from_fn(3, 5, |_, y| y == 1 || y == 4);
    for modes in [[Mode::Flags], [Mode::Noisy]] {
        assert_eq!(
            decode(3, 5, &strip(&img, &modes)).unwrap().data(),
            img.pack()
        );
    }
    let one_colour = format!("{}0 1101", "1".repeat(55));
    let white = "1".repeat(60);
    let s = hand(
        3,
        5,
        &bs(&format!("01 {one_colour} {white} 10 10 10 1 1 0")),
    );
    assert_eq!(decode(3, 5, &s).unwrap().data(), &[0, 0xe0, 0, 0, 0xe0]);
}

// ---------------------------------------------------------------------------------------------
// Refusals

fn good() -> (Img, Vec<u8>) {
    let mut rng = Rng::new(21);
    let img = Img::random(&mut rng, 9, 70, 1, 3);
    let s = strip(&img, &natural(&img));
    assert!(same(&decode(9, 70, &s).unwrap(), &img));
    (img, s)
}

#[test]
fn each_header_byte_is_checked_except_the_four_not_read() {
    let (img, s) = good();
    for at in 0..40 {
        for v in [s[at] ^ 1, s[at] ^ 0x80, s[at].wrapping_add(1), 0] {
            let mut t = s.clone();
            t[at] = v;
            let r = decode(9, 70, &t);
            if v == s[at] || at == 14 || at == 15 || at == 30 || at == 31 {
                assert!(same(&r.unwrap(), &img), "byte {at} is not read");
            } else if at < 32 {
                refused(r, Code::BlcHeader, "");
            } else {
                // Height (32-35) and width (36-39) against the tags 9 x 70; 0 is its own refusal.
                match r.expect_err("size bytes").code {
                    Code::BlcHeader => {}
                    Code::BlcCoder => assert_eq!(v, 0),
                    c => panic!("{c}"),
                }
            }
        }
    }
    for at in [14, 15, 30, 31] {
        for v in [0u8, 0x67, 0xff] {
            let mut t = s.clone();
            t[at] = v;
            assert!(same(&decode(9, 70, &t).unwrap(), &img));
        }
    }
}

#[test]
fn a_token_other_than_blcr_and_blct_is_refused() {
    let (_, mut s) = good();
    // Read as a `BLCT` page, the bands are no section table.
    s[26..30].copy_from_slice(b"BLCT");
    refused(decode(9, 70, &s), Code::BlctSections, "");
    s[26..30].copy_from_slice(b"BLCX");
    refused(decode(9, 70, &s), Code::BlcHeader, "token");
    s[26..30].copy_from_slice(b"blcr");
    refused(decode(9, 70, &s), Code::BlcHeader, "token");
}

#[test]
fn a_size_other_than_the_tags_is_refused() {
    let (_, s) = good();
    refused(decode(10, 70, &s), Code::BlcHeader, "tags");
    refused(decode(9, 71, &s), Code::BlcHeader, "tags");
    refused(decode(70, 9, &s), Code::BlcHeader, "tags");
}

#[test]
fn a_refusal_names_the_field_and_the_value_met_and_a_cut_strip_reads_differently() {
    let (_, s) = good();
    let with = |at: usize, v: u8| {
        let mut t = s.clone();
        t[at] = v;
        decode(9, 70, &t)
    };
    refused(
        with(16, 0),
        Code::BlcHeader,
        "strip byte 16 is 0x00, not 0xff",
    );
    refused(
        with(0, 0x19),
        Code::BlcHeader,
        "strip byte 0 is 0x19, not 0x18",
    );
    refused(with(13, 0xfe), Code::BlcHeader, "strip byte 13 is 0xfe");
    // Cut short: the length is named, not a byte.
    refused(
        decode(9, 70, &s[..10]),
        Code::BlcHeader,
        "strip is 10 bytes, bytes 0 to 13 are constants",
    );
    refused(
        decode(9, 70, &s[..20]),
        Code::BlcHeader,
        "strip is 20 bytes, bytes 16 to 23 are constants",
    );
    refused(decode(9, 70, &s[..24]), Code::BlcHeader, "image is 0 bytes");
    refused(decode(9, 70, &s[..25]), Code::BlcHeader, "image is 1 bytes");
    refused(decode(9, 70, &s[..27]), Code::BlcHeader, "image is 3 bytes");
    refused(
        decode(9, 70, &s[..35]),
        Code::BlcHeader,
        "the size is bytes 8 to 11",
    );
    refused(
        decode(9, 70, &s[..38]),
        Code::BlcHeader,
        "the size is bytes 12 to 15",
    );
    // The image's own first bytes, the token and the size.
    let at = |i: usize, v: u8| with(24 + i, v);
    refused(at(1, 1), Code::BlcHeader, "image starts 96 01, not 96 00");
    refused(
        decode(9, 70, &{
            let mut t = s.clone();
            t[26..30].copy_from_slice(b"BLCX");
            t
        }),
        Code::BlcHeader,
        "token is 42 4c 43 58, not BLCR",
    );
    refused(
        decode(9, 71, &s),
        Code::BlcHeader,
        "image 9 x 70, tags 9 x 71",
    );
    refused(
        decode(0, 5, &hand(0, 5, &[0xa0])),
        Code::BlcCoder,
        "image 0 x 5, a side is 0",
    );
    // The coder's faults name the band and what was met.
    refused(
        decode(1, 61, &hand(1, 61, &[0xa0, 0xc0])),
        Code::BlcCoder,
        "band 1: mode 11",
    );
    refused(
        decode(1, 61, &hand(1, 61, &[0xa0, 0xa1])),
        Code::BlcCoder,
        "band 1: pad bits 00001, not 0",
    );
    // A coded band cut at the first bit of a word (the strip ends after pixel 4's word) ...
    refused(
        decode(8, 1, &hand(8, 1, &[0x20])),
        Code::BlcCoder,
        "band 0: data ran out in a run word",
    );
    // ... and inside a `1` word's k bits, in the second band: 1 x 71, band 0 white, band 1 of 11
    // rows is `00`, five `0` words (two pixels each) and a `1` whose one bit r is past the end.
    refused(
        decode(1, 71, &hand(1, 71, &[0xa0, 0x01])),
        Code::BlcCoder,
        "band 1: data ran out in a run word",
    );
    let flags = "1".repeat(60);
    refused(
        decode(1, 61, &hand(1, 61, &bs(&format!("01 {flags} {flags}")))),
        Code::BlcCoder,
        "band 1: data ran out in a band mode",
    );
    refused(
        decode(1, 2, &hand(1, 2, &bs("01 1111"))),
        Code::BlcCoder,
        "band 0: data ran out in row flags",
    );
}

#[test]
fn a_one_word_must_see_its_wrong_guess_before_the_band_ends_a_zero_word_may_not() {
    // Context 0 starts at k = 1: `1` and one bit r is r right guesses and a wrong one.
    // 3 x 1, `00`: `1 1` = one right (pixel 0), a wrong one (pixel 1, black); pixel 2 is another
    // context, `0` = two rights (one pixel left in the band: a `0` word may run past the end).
    let ok = decode(3, 1, &hand(3, 1, &bs("00 1 1 0"))).unwrap();
    assert_eq!(ok.data(), &[0x40]);
    // 1 x 1: `1 0` is a wrong guess at once: a black pixel. `1 1` waits for one that never comes.
    assert_eq!(
        decode(1, 1, &hand(1, 1, &bs("00 1 0"))).unwrap().data(),
        &[0x80]
    );
    refused(
        decode(1, 1, &hand(1, 1, &bs("00 1 1"))),
        Code::BlcCoder,
        "band 0: context 0 ends the band with a `1` word, 0 right guesses left",
    );
    // 1 x 1, `0`: two rights, one pixel: white.
    assert_eq!(decode(1, 1, &hand(1, 1, &bs("00 0"))).unwrap().data(), &[0]);
    // The same in the last band, after a band of the other kind.
    refused(
        decode(1, 61, &hand(1, 61, &bs("10 1 00000 00 1 1"))),
        Code::BlcCoder,
        "band 1: context 0",
    );
}

#[test]
fn the_wrong_guess_that_never_comes_is_found_in_any_band_mode_context_and_count() {
    // Each strip ends a band with a `1` word whose wrong guess is still due: in a band that is not
    // the last, in mode 01, in a context other than 0, or with 2 guesses left. Each of five narrower
    // rules passes every other test.
    let rows = |r: std::ops::Range<usize>| flag_bits(&r.collect::<Vec<_>>());
    // 1 x 61: band 0 has rows 1 to 59 one colour (white) and row 0 coded: `1 1` is one right
    // guess, then a wrong one that never comes. Band 1 is white and fine. Context 0.
    let bits = format!("01 {0} {0} 1 1 0000 10 1", rows(1..60));
    refused(
        decode(1, 61, &hand(1, 61, &bs(&bits))),
        Code::BlcCoder,
        "band 0: context 0 ends the band with a `1` word, 0 right guesses left",
    );
    // 2 x 3: row 0 black and row 1 white, both one colour; row 2 coded: `0` (two rights, the first
    // pixel), then `1 1` in the context that the black row 0 and the white pixel give: 896.
    let bits = format!("01 {} {} 0 1 1", rows(0..2), rows(1..2));
    refused(
        decode(2, 3, &hand(2, 3, &bs(&bits))),
        Code::BlcCoder,
        "band 0: context 896 ends the band with a `1` word, 0 right guesses left",
    );
    // 13 x 1: six `0` words (two pixels each, k = 1 while k' < 32) cover pixels 0 to 11; k' is 34
    // then, k = 2, and `1 11` is three right guesses and a wrong one: one is spent on pixel 12.
    refused(
        decode(13, 1, &hand(13, 1, &bs("00 000000 1 11"))),
        Code::BlcCoder,
        "band 0: context 0 ends the band with a `1` word, 2 right guesses left",
    );
}

#[test]
fn zero_height_or_width_is_refused() {
    refused(decode(0, 0, &hand(0, 0, &[0xa0])), Code::BlcCoder, "0");
    refused(decode(5, 0, &hand(5, 0, &[0xa0])), Code::BlcCoder, "0");
    refused(decode(0, 5, &hand(0, 5, &[0xa0])), Code::BlcCoder, "0");
}

#[test]
fn mode_11_is_refused() {
    refused(
        decode(1, 1, &hand(1, 1, &[0xc0])),
        Code::BlcCoder,
        "mode 11",
    );
    refused(
        decode(1, 1, &hand(1, 1, &[0xe0])),
        Code::BlcCoder,
        "mode 11",
    );
    refused(
        decode(1, 61, &hand(1, 61, &[0xa0, 0xc0])),
        Code::BlcCoder,
        "band 1",
    );
}

#[test]
fn a_set_pad_bit_is_refused_after_a_one_colour_band_and_a_coded_band() {
    // After `10 w`: each of the 5 bits.
    for bit in 0..5 {
        let r = decode(1, 1, &hand(1, 1, &[0xa0 | 1 << bit]));
        refused(r, Code::BlcCoder, "band 0");
        let r = decode(1, 61, &hand(1, 61, &[0xa0, 0x80 | 1 << bit]));
        refused(r, Code::BlcCoder, "band 1");
    }
    // After a coded band: 8 x 1 of the hand-made strip, 9 bits, 7 pad bits.
    let good = hand(8, 1, &[0x20, 0x00]);
    assert!(decode(8, 1, &good).is_ok());
    for bit in 0..7 {
        let mut s = good.clone();
        *s.last_mut().unwrap() |= 0x80 >> (1 + bit);
        refused(decode(8, 1, &s), Code::BlcCoder, "band 0");
    }
    // In the middle of a strip and at its end: each pad bit of each band of a made-up strip.
    let mut rng = Rng::new(2);
    let mut tried = 0;
    for w in [5usize, 6, 11] {
        let img = Img::random(&mut rng, w, 130, 1, 3);
        let modes = [Mode::Plain, Mode::Flags, Mode::Plain];
        let (_, st) = image(&img, &modes);
        let s = strip(&img, &modes);
        for (b, &pad) in st.pad_bits.iter().enumerate() {
            for bit in 0..pad {
                let mut t = s.clone();
                t[40 + st.ends[b] - 1] |= 1 << bit;
                refused(decode(w, 130, &t), Code::BlcCoder, &format!("band {b}"));
                tried += 1;
            }
        }
    }
    assert!(tried > 10, "{tried}");
}

#[test]
fn a_strip_cut_anywhere_or_one_byte_longer_is_refused() {
    let (_, s) = good();
    for n in 0..s.len() {
        let r = decode(9, 70, &s[..n]);
        let c = code_of(r);
        assert!(
            c == Code::BlcHeader || c == Code::BlcCoder,
            "cut at {n}: {c}"
        );
    }
    let mut t = s.clone();
    t.push(0);
    refused(
        decode(9, 70, &t),
        Code::BlcCoder,
        "1 bytes after the last band",
    );
    // Also a one-colour page, and a coded one that ends inside its last byte.
    let t = hand(8, 1, &[0x20, 0x00, 0x00]);
    refused(
        decode(8, 1, &t),
        Code::BlcCoder,
        "1 bytes after the last band",
    );
    for n in 0..hand(8, 1, &[0x20, 0x00]).len() {
        assert!(decode(8, 1, &hand(8, 1, &[0x20, 0x00])[..n]).is_err());
    }
}

#[test]
fn a_strip_needs_one_byte_a_band_before_anything_is_made() {
    // 20000 x 6000 is 100 bands: 99 bytes are not enough, 100 are (all white).
    refused(
        decode(20000, 6000, &hand(20000, 6000, &[0xa0; 99])),
        Code::BlcCoder,
        "one byte a band",
    );
    let r = decode(20000, 6000, &hand(20000, 6000, &[0xa0; 100]));
    assert_eq!(r.unwrap().black_count(), 0);
}

#[test]
fn a_picture_past_the_caps_is_too_large_before_it_is_allocated() {
    refused(
        decode(20001, 1, &hand(20001, 1, &[0xa0])),
        Code::TooLarge,
        "side 20001",
    );
    refused(
        decode(1, 20001, &hand(1, 20001, &[0xa0])),
        Code::TooLarge,
        "side 20001",
    );
    refused(
        decode(12000, 10001, &hand(12000, 10001, &[0xa0])),
        Code::TooLarge,
        "pixels 120012000",
    );
    refused(
        decode(12001, 10000, &hand(12001, 10000, &[0xa0])),
        Code::TooLarge,
        "pixels",
    );
    refused(
        decode(
            u32::MAX as usize,
            u32::MAX as usize,
            &hand(u32::MAX, u32::MAX, &[0]),
        ),
        Code::TooLarge,
        "side",
    );
}

#[test]
fn a_big_page_from_a_small_strip_is_legal() {
    // 20000 x 600 pixels of coded bands at k = 14: the words are `0` and cost few bits.
    let img = Img::new(20000, 600);
    let modes = vec![Mode::Plain; 10];
    let s = strip(&img, &modes);
    assert!(s.len() < 400, "{}", s.len());
    assert_eq!(decode(20000, 600, &s).unwrap().black_count(), 0);
}

// ---------------------------------------------------------------------------------------------
// Hostile input

#[test]
fn random_bytes_and_flipped_bits_never_panic() {
    let mut rng = Rng::new(99);
    let (img, s) = good();
    // Every single bit of the strip flipped, past the header too.
    let (mut same_picture, mut refused_n) = (0, 0);
    for at in 0..s.len() * 8 {
        let mut t = s.clone();
        t[at / 8] ^= 0x80 >> (at % 8);
        match decode(9, 70, &t) {
            Ok(bm) if same(&bm, &img) => same_picture += 1,
            Ok(_) => {}
            Err(_) => refused_n += 1,
        }
    }
    // The 4 bytes not read (32 flips) and the free bits give the same picture, most flips refuse.
    assert!(
        same_picture >= 32 && refused_n > 100,
        "{same_picture} {refused_n}"
    );
    // Random bodies behind a good header, of sizes where bands are many and few.
    for _ in 0..300 {
        let h = 1 + rng.below(200) as u32;
        let w = 1 + rng.below(50) as u32;
        let n = rng.below(120) as usize;
        let body: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        let _ = decode(w as usize, h as usize, &hand(w, h, &body));
    }
    // Random everything.
    for _ in 0..300 {
        let n = rng.below(150) as usize;
        let t: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        let _ = decode(9, 70, &t);
    }
    // Zeros and ones: endless `0` words, and `1` words with every k.
    for fill in [0x00u8, 0xff, 0x55, 0xaa] {
        let _ = decode(300, 130, &hand(300, 130, &vec![fill; 4000]));
        let _ = decode(300, 130, &hand(300, 130, &[fill; 3]));
    }
}

/// The blank page of 120 Mpx took 0.6 s in release when measured, and 6 Mpx of noise 0.1 s (16 ns
/// a pixel): each bound is about 10 times that, and no more.
const BLANK_BOUND: std::time::Duration = std::time::Duration::from_secs(6);
const NOISE_BOUND: std::time::Duration = std::time::Duration::from_secs(1);

#[test]
#[ignore = "timing: run with --release"]
fn a_blank_page_of_120_megapixels_and_a_noise_page_decode_inside_the_time_bound() {
    // Blank: zero bytes are `00` bands of `0` words, a 120 Mpx page from a tiny strip, the cheapest
    // shape. The first decode names the bytes left over; without them the strip is exact.
    let (w, h) = (20_000usize, 6_000usize);
    let long = decode(w, h, &hand(w as u32, h as u32, &[0; 4000]));
    let left: usize = long
        .expect_err("bytes left over")
        .detail
        .split(' ')
        .next()
        .and_then(|n| n.parse().ok())
        .expect("a count");
    let exact = hand(w as u32, h as u32, &vec![0; 4000 - left]);
    let t = std::time::Instant::now();
    let bm = decode(w, h, &exact).unwrap();
    let blank = t.elapsed();
    println!("blank {} bytes, {w} x {h}: {blank:?}", exact.len());
    assert_eq!(bm.black_count(), 0);
    assert!(blank < BLANK_BOUND, "{blank:?}");
    // Noise at p = 1/2, the dearest shape (a word a pixel or two), 6 Mpx: the strip is as long as
    // the page is big, so the size is the encoder's and memory's limit, not the decoder's.
    let noise = Img::random(&mut Rng::new(5), 3000, 2000, 1, 2);
    let s = strip(&noise, &natural(&noise));
    let t = std::time::Instant::now();
    let bm = decode(3000, 2000, &s).unwrap();
    let dear = t.elapsed();
    println!("noise {} bytes, 3000 x 2000: {dear:?}", s.len());
    assert!(same(&bm, &noise));
    assert!(dear < NOISE_BOUND, "{dear:?}");
}

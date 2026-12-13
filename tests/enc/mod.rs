//! Encoders for made-up bilevel pages: the tests' inverse of the decoders. No real bytes: every
//! pixel here is invented (a fixed-seed PRNG or a formula).
#![allow(dead_code)]

pub mod atlas;
pub mod blc;
pub mod blct;
pub mod bpgr;
pub mod emf;
pub mod font;
pub mod g4;
pub mod marks;
pub mod textlayer;

/// A small deterministic PRNG (xorshift64*), so no dependency and the same bytes everywhere.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0 .. n (n > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        (self.next_u64() >> 11) % n.max(1)
    }

    pub fn byte(&mut self) -> u8 {
        (self.next_u64() >> 24) as u8
    }

    /// True with probability `num` / `den`.
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

/// A made-up image, one byte a pixel, 1 = black.
#[derive(Clone, PartialEq, Eq)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Img {
    pub fn new(w: usize, h: usize) -> Img {
        Img {
            w,
            h,
            px: vec![0; w * h],
        }
    }

    pub fn from_fn(w: usize, h: usize, f: impl Fn(usize, usize) -> bool) -> Img {
        let mut i = Img::new(w, h);
        for y in 0..h {
            for x in 0..w {
                i.px[y * w + x] = u8::from(f(x, y));
            }
        }
        i
    }

    /// Black with probability `num / den`, with runs: a pixel keeps the one to its left half the time.
    pub fn random(rng: &mut Rng, w: usize, h: usize, num: u64, den: u64) -> Img {
        let mut i = Img::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let left = if x > 0 { i.px[y * w + x - 1] } else { 0 };
                let up = if y > 0 { i.px[(y - 1) * w + x] } else { 0 };
                i.px[y * w + x] = match rng.below(4) {
                    0 => left,
                    1 => up,
                    _ => u8::from(rng.chance(num, den)),
                };
            }
        }
        i
    }

    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }

    pub fn row(&self, y: usize) -> &[u8] {
        &self.px[y * self.w..(y + 1) * self.w]
    }

    /// Packed rows, MSB first, black = 1, pads 0: what `Bitmap::data` holds.
    pub fn pack(&self) -> Vec<u8> {
        let stride = self.w.div_ceil(8);
        let mut out = vec![0u8; stride * self.h];
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y) == 1 {
                    out[y * stride + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
        out
    }
}

/// The made-up page of `blc.rs`'s vector test: 2385 x 130 (bands of 60, 60 and 10 rows; 7 pad
/// pixels, 15 to a multiple of 16), the seed fixing its noise. Bands 0 and 2, top 14 rows, left to
/// right: a black block with holes in pairs (the first events of the contexts with 10 and 9 black
/// neighbours are white), on row 0 a train of black pairs after it (the first events of the
/// contexts with 0 and 1 black are black), then noise at 1/2, a lighter noise, heavier noise,
/// stripes and a diagonal pattern. Below them the rows are blank but for dots: the blank rows
/// (context 0) take k' to its cap in band 0, the noise takes other contexts to k = 0, the dots
/// are misses at the cap. Band 1 is noise of twelve densities from 1/32 to 31/32, which walks
/// the predictors of most contexts.
pub fn vector_page(seed: u64) -> Img {
    let mut rng = Rng::new(seed);
    let (w, h) = (2385, 130);
    let dense = Img::random(&mut rng, 200, h, 1, 2);
    let light = Img::random(&mut rng, 200, h, 1, 10);
    let heavy = Img::random(&mut rng, 100, h, 7, 8);
    let densities = [16, 1, 31, 4, 28, 8, 24, 2, 30, 12, 20, 6];
    let mut iid = Img::new(w, h);
    for y in 60..120 {
        let d = densities[(y - 60) / 5];
        for x in 0..w {
            iid.px[y * w + x] = u8::from(rng.chance(d, 32));
        }
    }
    let dots = [(1000, 40), (1400, 48), (1800, 55), (2200, 125), (1200, 128)];
    Img::from_fn(w, h, |x, y| match (x, y % 60) {
        _ if (60..120).contains(&y) => iid.get(x, y) == 1,
        _ if dots.contains(&(x, y)) => true,
        (720.., _) | (_, 14..) => false,
        (0..40, 2) => x % 4 < 2,
        (0..40, ty) => ty < 12,
        (42..90, 0) => (x - 42) % 4 < 2,
        (100..300, _) => dense.get(x - 100, y) == 1,
        (300..500, _) => light.get(x - 300, y) == 1,
        (500..600, _) => heavy.get(x - 500, y) == 1,
        (600..660, ty) => (x + ty) % 5 < 2 || ty % 7 == 0,
        (660..720, _) => (x / 2 + y / 3) % 4 == 0,
        _ => false,
    })
}

/// The widths and heights the made-up pages use (spec 0001 §10.2).
pub const WIDTHS: [usize; 15] = [1, 2, 7, 8, 9, 63, 64, 65, 255, 256, 257, 16, 17, 31, 33];
pub const HEIGHTS: [usize; 5] = [1, 15, 16, 17, 61];

/// Packs bits MSB first.
#[derive(Default)]
pub struct BitWriter {
    pub out: Vec<u8>,
    pub n: usize,
}

impl BitWriter {
    pub fn put(&mut self, v: u64, bits: u32) {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if (v >> i) & 1 == 1 {
                let last = self.out.len() - 1;
                self.out[last] |= 0x80 >> (self.n % 8);
            }
            self.n += 1;
        }
    }

    /// To the next byte boundary with zeros.
    pub fn align(&mut self) {
        self.n = self.out.len() * 8;
    }
}

use mdi_convert::container::Document;
use mdi_convert::raster::{self, Bitmap};
use mdi_convert::refusal::Refusal;

/// A one-page file: tag 259 = `code`, `w` x `h`, the strip as given; `tweak` edits the page's tags.
pub fn file_with(
    code: u32,
    w: usize,
    h: usize,
    strip: &[u8],
    tweak: impl FnOnce(crate::common::PageSpec) -> crate::common::PageSpec,
) -> Vec<u8> {
    let mut p = crate::common::PageSpec::new(code, w as u32, h as u32, 0);
    p.strip = strip.to_vec();
    crate::common::build_tiff(&[tweak(p)]).bytes
}

/// Parses `file` and decodes its first page.
pub fn decode_file(file: &[u8]) -> Result<Bitmap, Refusal> {
    let doc = Document::parse(file)?;
    let page = doc
        .pages
        .first()
        .ok_or_else(|| Refusal::new(mdi_convert::refusal::Code::BadContainer, "no page"))?;
    raster::decode_g4(page)
}

/// Decodes a strip as a page of `w` x `h`. The file is built as a 100 x 100 page (the container
/// refuses a side under 3 points, which the decoder alone does not), then the size is set.
pub fn decode_as(
    code: u32,
    w: usize,
    h: usize,
    strip: &[u8],
    tweak: impl FnOnce(crate::common::PageSpec) -> crate::common::PageSpec,
) -> Result<Bitmap, Refusal> {
    let file = file_with(code, 100, 100, strip, tweak);
    let doc = Document::parse(&file)?;
    let mut page = doc
        .pages
        .first()
        .cloned()
        .ok_or_else(|| Refusal::new(mdi_convert::refusal::Code::BadContainer, "no page"))?;
    page.width = w as u32;
    page.height = h as u32;
    raster::decode_g4(&page)
}

/// FNV-1a, 64 bits: the fixed hashes of the tests' vectors.
pub fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

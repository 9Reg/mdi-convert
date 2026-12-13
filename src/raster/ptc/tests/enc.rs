//! The tests' encoder for code 34720: the inverse of the coder, written from the spec's table (not
//! from the decoder), and builders for made-up strips. Every value here is invented.
#![allow(dead_code)]

use crate::enc::BitWriter;

/// What an encoder met, to show a test reached every row of the state table and every limit.
#[derive(Debug, Default, Clone)]
pub struct Cover {
    /// The six codeword forms: k > 0 `0`; k > 0 `1`; k = 0 kr < 3 `0`; k = 0 kr < 3 `1`;
    /// k = 0 kr >= 3 zero; k = 0 kr >= 3 non-zero.
    pub rows: [u64; 6],
    /// `kp` pushed below 0 (clamped), above 160 (clamped).
    pub kp_low: u64,
    pub kp_high: u64,
    /// `krp` pushed below 0, above 80.
    pub krp_low: u64,
    pub krp_high: u64,
    pub k_max: u32,
    pub kr_max: u32,
}

impl Cover {
    pub fn add(&mut self, o: &Cover) {
        for (a, b) in self.rows.iter_mut().zip(o.rows) {
            *a += b;
        }
        self.kp_low += o.kp_low;
        self.kp_high += o.kp_high;
        self.krp_low += o.krp_low;
        self.krp_high += o.krp_high;
        self.k_max = self.k_max.max(o.k_max);
        self.kr_max = self.kr_max.max(o.kr_max);
    }
}

/// The state of one segment, and the bits written.
pub struct Enc {
    pub w: BitWriter,
    pub kp: u32,
    pub krp: i32,
    pub k: u32,
    pub kr: u32,
    pub cover: Cover,
}

impl Default for Enc {
    fn default() -> Enc {
        Enc::new()
    }
}

impl Enc {
    pub fn new() -> Enc {
        Enc {
            w: BitWriter::default(),
            kp: 8,
            krp: 4,
            k: 1,
            kr: 1,
            cover: Cover::default(),
        }
    }

    /// A fresh segment's state; the bits stay.
    pub fn reset(&mut self) {
        self.kp = 8;
        self.krp = 4;
        self.k = 1;
        self.kr = 1;
    }

    fn move_kp(&mut self, by: i32) {
        let raw = self.kp as i32 + by;
        if raw < 0 {
            self.cover.kp_low += 1;
        }
        if raw > 160 {
            self.cover.kp_high += 1;
        }
        self.kp = raw.clamp(0, 160) as u32;
        self.k = self.kp >> 4;
        self.cover.k_max = self.cover.k_max.max(self.k);
    }

    /// Golomb-Rice of `x` with `kr`, the unary part first; the unary part. Panics when it passes
    /// the cap (the test chose a value the state cannot hold).
    fn rice(&mut self, x: u32) -> u32 {
        let unary = x >> self.kr;
        assert!(unary <= 4095, "{x} does not fit kr {}", self.kr);
        for _ in 0..unary {
            self.w.put(1, 1);
        }
        self.w.put(0, 1);
        self.w.put(u64::from(x & ((1 << self.kr) - 1)), self.kr);
        unary
    }

    fn move_krp(&mut self, unary: u32) {
        let raw = self.krp + unary as i32 - 1;
        if raw < 0 {
            self.cover.krp_low += 1;
        }
        if raw > 80 {
            self.cover.krp_high += 1;
        }
        self.krp = raw.clamp(0, 80);
        self.kr = (self.krp >> 3) as u32;
        self.cover.kr_max = self.cover.kr_max.max(self.kr);
    }

    /// The `0` codeword: 2^k zeros when k > 0, one zero when k = 0 and kr < 3. Returns the zeros.
    pub fn zero_word(&mut self) -> usize {
        self.w.put(0, 1);
        if self.k > 0 {
            let n = 1usize << self.k;
            self.cover.rows[0] += 1;
            self.move_kp(10);
            n
        } else {
            assert!(self.kr < 3, "no `0` word at k = 0, kr >= 3");
            self.cover.rows[2] += 1;
            self.move_kp(6);
            1
        }
    }

    /// A value after `run` zeros (`run` is 0 when k = 0). In the state k = 0, kr >= 3 the value may
    /// be 0; elsewhere it is not.
    pub fn value(&mut self, run: usize, v: i32) {
        let sign = u64::from(v < 0);
        let mag = v.unsigned_abs();
        if self.k > 0 {
            assert!(v != 0 && run < 1 << self.k);
            self.w.put(1, 1);
            self.w.put(run as u64, self.k);
            self.w.put(sign, 1);
            let unary = self.rice(mag - 1);
            self.cover.rows[1] += 1;
            self.move_kp(-14);
            self.move_krp(unary);
        } else if self.kr < 3 {
            assert!(v != 0 && run == 0);
            self.w.put(1, 1);
            self.w.put(sign, 1);
            let unary = self.rice(mag - 1);
            self.cover.rows[3] += 1;
            self.move_kp(-4);
            self.move_krp(unary);
        } else {
            assert!(run == 0);
            self.w.put(sign, 1);
            let unary = self.rice(mag);
            self.cover.rows[if v == 0 { 4 } else { 5 }] += 1;
            self.move_kp(if v == 0 { 4 } else { -4 });
            self.move_krp(unary);
        }
    }

    /// One segment: `vals`, from a fresh state. Zeros at the end are a `0` word that is cut.
    pub fn segment(&mut self, vals: &[i32]) {
        self.reset();
        let n = vals.len();
        let mut i = 0;
        while i < n {
            if self.k > 0 {
                let run = vals
                    .get(i..)
                    .unwrap()
                    .iter()
                    .take_while(|&&v| v == 0)
                    .count();
                if i + run >= n || run >= 1 << self.k {
                    i += self.zero_word();
                } else {
                    self.value(run, vals[i + run]);
                    i += run + 1;
                }
            } else if self.kr < 3 && vals[i] == 0 {
                i += self.zero_word();
            } else {
                self.value(0, vals[i]);
                i += 1;
            }
        }
    }
}

/// A substream's bits for `symbols` (its `count` is their number; the last is not 0), `m`
/// macroblocks: the first 16 m in one segment, the rest in a second from the next byte.
pub fn substream(symbols: &[i32], m: usize) -> (Vec<u8>, Cover) {
    let mut e = Enc::new();
    let first = symbols.len().min(16 * m);
    e.segment(&symbols[..first]);
    if symbols.len() > first {
        e.w.align();
        e.segment(&symbols[first..]);
    }
    (e.w.out, e.cover)
}

/// One substream of a tile.
#[derive(Debug, Clone)]
pub struct Sub {
    pub count: u16,
    pub bits: Vec<u8>,
}

impl Sub {
    pub fn bytes(&self) -> Vec<u8> {
        let mut o = ((self.bits.len() + 4) as u16).to_le_bytes().to_vec();
        o.extend(self.count.to_le_bytes());
        o.extend(&self.bits);
        o
    }
}

/// A tile: its length, then the substreams.
pub fn tile(subs: &[Sub]) -> Vec<u8> {
    let body: Vec<u8> = subs.iter().flat_map(Sub::bytes).collect();
    let mut o = ((body.len() + 2) as u16).to_le_bytes().to_vec();
    o.extend(body);
    o
}

/// The page's tile geometry, from the spec's words.
#[derive(Debug, Clone)]
pub struct Geometry {
    pub tile_width: usize,
    /// Luma macroblocks of each tile of a band.
    pub m: Vec<usize>,
    pub bands: usize,
}

impl Geometry {
    pub fn new(width: usize, height: usize) -> Geometry {
        let tile_width = (width.div_ceil(32) * 32).min(256);
        let tiles = width.div_ceil(tile_width);
        let mut m = vec![tile_width / 16; tiles];
        let w = width - tile_width * (tiles - 1);
        // The right-edge tile: ceil(w / 16) rounded up to even.
        m[tiles - 1] = w.div_ceil(16).div_ceil(2) * 2;
        Geometry {
            tile_width,
            m,
            bands: 2 * height.div_ceil(32),
        }
    }

    /// Macroblock column of a tile's first luma macroblock.
    pub fn first(&self, t: usize) -> usize {
        t * (self.tile_width / 16)
    }

    pub fn across(&self) -> usize {
        self.m.iter().sum()
    }
}

/// A strip: the 86 header bytes, the band table and the bands' bytes, all as the spec has them.
pub fn strip(width: u32, height: u32, comps: u16, quantiser: u32, bands: &[Vec<u8>]) -> Vec<u8> {
    let table = 4 * bands.len();
    let body: usize = bands.iter().map(Vec::len).sum();
    let mut s = vec![0u8; 86];
    let put32 =
        |s: &mut Vec<u8>, at: usize, v: u32| s[at..at + 4].copy_from_slice(&v.to_le_bytes());
    s[..8].copy_from_slice(b"PTC+MSHM");
    put32(&mut s, 8, 0x14);
    put32(&mut s, 20, (table + body) as u32);
    put32(&mut s, 24, 1);
    s[44..46].copy_from_slice(&2u16.to_le_bytes());
    s[46..48].copy_from_slice(&1u16.to_le_bytes());
    put32(&mut s, 48, quantiser);
    put32(&mut s, 52, quantiser);
    put32(&mut s, 60, height);
    put32(&mut s, 64, width);
    put32(&mut s, 68, 11811);
    put32(&mut s, 72, 11811);
    put32(&mut s, 76, 8);
    s[80..82].copy_from_slice(&comps.to_le_bytes());
    s[82..84].copy_from_slice(&comps.to_le_bytes());
    let tw = (width.div_ceil(32) * 32).min(256) as u16;
    s[84..86].copy_from_slice(&tw.to_le_bytes());
    put32(&mut s, 40, (table + body) as u32);
    let mut at = 0u32;
    for b in bands {
        s.extend(at.to_le_bytes());
        at += b.len() as u32;
    }
    for b in bands {
        s.extend(b);
    }
    s
}

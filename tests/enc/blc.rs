//! A `BLCR` encoder written from MDI-FORMAT §12, the inverse of `raster::blc`. It is built the other
//! way round on purpose: each context is looked up by ten reads of a whole padded picture, and a band
//! is coded in two passes. Pass 1 walks the band's pixels in order and records, for each, its
//! context and whether the predictor was wrong. Pass 2 walks those records and, where a context
//! has no word running, looks ahead in that context's own list and writes its next word.

use super::{BitWriter, Img, Rng};

/// How a band is written. `Flags` flags the rows of one colour as such; `Noisy` also sets the free
/// bits (first-pixel flag of a coded row, flags of rows a short last band lacks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    White,
    Black,
    Flags,
    Noisy,
    /// `Flags`, with the first-pixel flag of a coded row the row's real first pixel.
    Faithful,
    Plain,
}

/// What the encoding reached.
#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub words: usize,
    pub miss_words: usize,
    pub max_k: u16,
    pub hit_cap: usize,
    /// Words written while k = 0.
    pub k0_words: usize,
    pub flat_rows: usize,
    /// The byte offset in the image form's bands where each band ends.
    pub ends: Vec<usize>,
    /// The pad bits a band ends with (0 to 7), as written.
    pub pad_bits: Vec<usize>,
}

struct Enc {
    w: usize,
    padded: usize,
    /// All rows, `padded` pixels each, pads included, 1 = black.
    pic: Vec<u8>,
    q: Vec<u8>,
    k: Vec<u16>,
    stats: Stats,
}

impl Enc {
    /// A pixel with §12's outside rule: white above the image, left of it and from column P on.
    fn at(&self, y: i64, x: i64) -> usize {
        if y < 0 || x < 0 || x >= self.padded as i64 {
            return 0;
        }
        usize::from(self.pic[y as usize * self.padded + x as usize])
    }

    fn context(&self, y: usize, x: usize) -> usize {
        let (y, x) = (y as i64, x as i64);
        let mut c = 0;
        for t in -1..=1 {
            c = c << 1 | self.at(y - 2, x + t);
        }
        for t in -2..=2 {
            c = c << 1 | self.at(y - 1, x + t);
        }
        for t in -2..=-1 {
            c = c << 1 | self.at(y, x + t);
        }
        c
    }

    fn learn(&mut self, c: usize, black: bool) {
        let q = &mut self.q[c];
        *q = if black {
            q.saturating_sub(1)
        } else {
            (*q + 1).min(7)
        };
    }
}

fn uniform(img: &Img, y: usize) -> Option<u8> {
    let r = img.row(y);
    r.iter().all(|&p| p == r[0]).then_some(r[0])
}

/// The bands' natural modes: one colour where the band is, else `Flags`.
pub fn natural(img: &Img) -> Vec<Mode> {
    (0..img.h.div_ceil(60))
        .map(|b| {
            let rows = b * 60..((b + 1) * 60).min(img.h);
            let first = uniform(img, rows.start);
            if first.is_some() && rows.clone().all(|y| uniform(img, y) == first) {
                if first == Some(0) {
                    Mode::White
                } else {
                    Mode::Black
                }
            } else {
                Mode::Flags
            }
        })
        .collect()
}

/// The image form: `96 00 BLCR`, two bytes not read (0), height, width, the bands. `modes` has one
/// entry a band; a one-colour mode needs a band of that colour.
pub fn image(img: &Img, modes: &[Mode]) -> (Vec<u8>, Stats) {
    assert_eq!(modes.len(), img.h.div_ceil(60), "a mode a band");
    encode(img, |b, _| modes[b])
}

/// The image form again, each band in the mode `bands` (the bytes of a real strip after its image
/// header) used at the same place: `10` one colour, `01` flags (free bits 0), `00` plain. A band
/// that did not come out as the strip's makes the rest follow the strip's modes by position, which
/// is then wrong too: the caller compares the bytes.
pub fn image_like(img: &Img, bands: &[u8]) -> (Vec<u8>, Stats) {
    encode(img, |_, pos| match bands.get(pos).map(|b| b >> 6) {
        Some(0b10) => {
            if bands.get(pos).is_some_and(|b| b & 0x20 == 0) {
                Mode::Black
            } else {
                Mode::White
            }
        }
        Some(0b01) => Mode::Faithful,
        _ => Mode::Plain,
    })
}

/// `pick(band, byte position in the bands)` names the band's mode.
fn encode(img: &Img, mut pick: impl FnMut(usize, usize) -> Mode) -> (Vec<u8>, Stats) {
    let padded = img.w.next_multiple_of(8);
    let mut e = Enc {
        w: img.w,
        padded,
        pic: vec![0; padded * img.h],
        q: (0..1024usize)
            .map(|c| [7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0][c.count_ones() as usize])
            .collect(),
        k: vec![16; 1024],
        stats: Stats::default(),
    };
    let mut out = BitWriter::default();
    for b in 0..img.h.div_ceil(60) {
        let mode = pick(b, out.out.len());
        band(&mut e, img, b, mode, &mut out);
        e.stats.pad_bits.push((8 - out.n % 8) % 8);
        out.align();
        e.stats.ends.push(out.out.len());
    }
    let mut v = vec![0x96, 0, b'B', b'L', b'C', b'R', 0, 0];
    v.extend((img.h as u32).to_le_bytes());
    v.extend((img.w as u32).to_le_bytes());
    v.extend(out.out);
    (v, e.stats)
}

/// A strip: the 24 header bytes (14-15 and 30-31 zero), then the image form.
pub fn strip(img: &Img, modes: &[Mode]) -> Vec<u8> {
    let mut s = vec![0x18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0, 0];
    s.extend([0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
    s.extend(image(img, modes).0);
    s
}

fn band(e: &mut Enc, img: &Img, b: usize, mode: Mode, out: &mut BitWriter) {
    let (y0, y1) = (b * 60, ((b + 1) * 60).min(img.h));
    let mut rng = Rng::new(b as u64 + 1);
    let one_colour = |y: usize| match mode {
        Mode::White | Mode::Black => {
            let want = u8::from(mode == Mode::Black);
            assert_eq!(uniform(img, y), Some(want), "band {b} is not one colour");
            Some(want)
        }
        Mode::Flags | Mode::Noisy | Mode::Faithful => uniform(img, y),
        Mode::Plain => None,
    };
    let flat: Vec<Option<u8>> = (y0..y1).map(one_colour).collect();
    match mode {
        Mode::White | Mode::Black => {
            out.put(0b10, 2);
            out.put(u64::from(mode == Mode::White), 1);
        }
        Mode::Flags | Mode::Noisy | Mode::Faithful => {
            let noisy = mode == Mode::Noisy;
            out.put(0b01, 2);
            // Row 59 first: "one colour", then "first pixel white".
            for pass in 0..2 {
                for r in (0..60).rev() {
                    let bit = match flat.get(r) {
                        Some(Some(c)) => u64::from(pass == 0 || *c == 0),
                        Some(None) if mode == Mode::Faithful => {
                            u64::from(pass == 1 && img.get(0, y0 + r) == 0)
                        }
                        Some(None) => u64::from(pass == 1 && noisy && rng.chance(1, 2)),
                        None => u64::from(noisy && rng.chance(1, 2)),
                    };
                    out.put(bit, 1);
                }
            }
        }
        Mode::Plain => out.put(0b00, 2),
    }
    // Pass 1: every coded pixel's context and whether the predictor was wrong.
    let mut events: Vec<(usize, bool)> = Vec::new();
    for (i, y) in (y0..y1).enumerate() {
        let row = y * e.padded;
        if let Some(c) = flat[i] {
            e.pic[row..row + e.padded].fill(c);
            e.stats.flat_rows += 1;
            continue;
        }
        for x in 0..e.padded {
            let c = e.context(y, x);
            let black = if x < e.w {
                img.get(x, y) == 1
            } else {
                e.pic[row + e.w - 1] == 1
            };
            if x < e.w {
                events.push((c, black != (e.q[c] < 4)));
            }
            e.pic[row + x] = u8::from(black);
            e.learn(c, black);
        }
    }
    // Pass 2: a context's word is written where its first pixel after the last word needs it.
    let mut by_ctx: Vec<Vec<bool>> = vec![Vec::new(); 1024];
    for &(c, wrong) in &events {
        by_ctx[c].push(wrong);
    }
    let mut next = vec![0usize; 1024];
    let mut left = vec![0usize; 1024];
    for &(c, _) in &events {
        if left[c] == 0 {
            let list = &by_ctx[c][next[c]..];
            let k = u32::from(e.k[c] >> 4);
            let rights = list.iter().position(|&w| w);
            e.stats.words += 1;
            e.stats.max_k = e.stats.max_k.max(k as u16);
            e.stats.k0_words += usize::from(k == 0);
            match rights {
                Some(r) if (r as u64) < 1 << k => {
                    out.put(1, 1);
                    out.put(r as u64, k);
                    left[c] = r + 1;
                    let down = [0, 3, 6, 6, 8, 10, 12][k.min(6) as usize];
                    e.k[c] = e.k[c].saturating_sub(down);
                    e.stats.miss_words += 1;
                }
                _ => {
                    out.put(0, 1);
                    left[c] = 1 << k;
                    let up = [3, 3, 4, 5, 6, 8][k.min(5) as usize];
                    if e.k[c] + up > 224 {
                        e.stats.hit_cap += 1;
                    }
                    e.k[c] = (e.k[c] + up).min(224);
                }
            }
        }
        left[c] -= 1;
        next[c] += 1;
    }
}

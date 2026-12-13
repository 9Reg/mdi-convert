//! Made-up JPEG files for measurements (spec 0001 §9): a frame of any size and sampling whose scans
//! carry one byte of entropy data each, `00` (with none, a progressive scan's first code finds no
//! bit and fails). At the marker after a scan `zune-jpeg` reads zero bits for what is
//! missing (spec 0001 §9, "What strict mode catches"), so the forged frame decodes whole. One
//! quantization table of ones; one Huffman table each for DC and AC of one 1-bit code (`0`): DC
//! difference 0, and AC either an end of block (`dense` false) or run 0, size 1 (`dense` true: every
//! coefficient of every block is decoded, the most work zero bits can ask for). No real bytes.
#![allow(dead_code)]

/// The shape of a forged JPEG.
#[derive(Clone, Debug)]
pub struct Forge {
    pub width: u16,
    pub height: u16,
    /// Each component's sampling factors (h, v).
    pub factors: Vec<(u8, u8)>,
    /// `SOF2`: a DC scan of all components, then `ac_scans` AC scans (1 to 63), one component
    /// each in turn. Baseline: one scan of all components.
    pub progressive: bool,
    pub ac_scans: usize,
    /// The AC code means run 0, size 1 rather than an end of block.
    pub dense: bool,
    /// Segments put after the start marker, as they are.
    pub extra: Vec<u8>,
    /// When not empty, the scans instead of the ones above.
    pub script: Vec<Scan>,
}

/// A scan of a script: its components (indexes from 0), Ss, Se and the Ah, Al byte.
#[derive(Clone, Debug)]
pub struct Scan(pub Vec<u8>, pub u8, pub u8, pub u8);

/// libjpeg's progressive script for 3-component YCbCr (`jpeg_simple_progression`, `jcparam.c`):
/// 10 scans with successive approximation.
pub fn ycbcr_script() -> Vec<Scan> {
    vec![
        Scan(vec![0, 1, 2], 0, 0, 0x01),
        Scan(vec![0], 1, 5, 0x02),
        Scan(vec![2], 1, 63, 0x01),
        Scan(vec![1], 1, 63, 0x01),
        Scan(vec![0], 6, 63, 0x02),
        Scan(vec![0], 1, 63, 0x21),
        Scan(vec![0, 1, 2], 0, 0, 0x10),
        Scan(vec![2], 1, 63, 0x10),
        Scan(vec![1], 1, 63, 0x10),
        Scan(vec![0], 1, 63, 0x10),
    ]
}

/// libjpeg's progressive script for any other colour space of `n` components (`jcparam.c`); for
/// one component it is its grey script, 6 scans.
pub fn generic_script(n: u8) -> Vec<Scan> {
    let all: Vec<u8> = (0..n).collect();
    let each = |ss, se, a| (0..n).map(move |c| Scan(vec![c], ss, se, a));
    let mut s = vec![Scan(all.clone(), 0, 0, 0x01)];
    s.extend(each(1, 5, 0x02));
    s.extend(each(6, 63, 0x02));
    s.extend(each(1, 63, 0x21));
    s.push(Scan(all, 0, 0, 0x10));
    s.extend(each(1, 63, 0x10));
    s
}

impl Forge {
    pub fn new(width: u16, height: u16, factors: &[(u8, u8)], progressive: bool) -> Forge {
        Forge {
            width,
            height,
            factors: factors.to_vec(),
            progressive,
            ac_scans: if progressive { factors.len() } else { 0 },
            dense: false,
            extra: Vec::new(),
            script: Vec::new(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let n = self.factors.len();
        let mut b = vec![0xFF, 0xD8];
        b.extend_from_slice(&self.extra);
        // DQT: table 0, 8 bits, all ones.
        b.extend_from_slice(&[0xFF, 0xDB, 0, 67, 0]);
        b.extend_from_slice(&[1; 64]);
        // The frame.
        let sof = if self.progressive { 0xC2 } else { 0xC0 };
        b.extend_from_slice(&[0xFF, sof]);
        b.extend_from_slice(&(8 + 3 * n as u16).to_be_bytes());
        b.push(8);
        b.extend_from_slice(&self.height.to_be_bytes());
        b.extend_from_slice(&self.width.to_be_bytes());
        b.push(n as u8);
        for (i, &(h, v)) in self.factors.iter().enumerate() {
            b.extend_from_slice(&[i as u8 + 1, (h << 4) | v, 0]);
        }
        // DHT: DC 0 and AC 0, one code of length 1 each.
        let ac = if self.dense { 0x01 } else { 0x00 };
        b.extend_from_slice(&[0xFF, 0xC4, 0, 38]);
        for (class, symbol) in [(0x00, 0x00), (0x10, ac)] {
            b.push(class);
            b.push(1);
            b.extend_from_slice(&[0; 15]);
            b.push(symbol);
        }
        if !self.script.is_empty() {
            for Scan(comps, ss, se, a) in &self.script {
                b.extend_from_slice(&[0xFF, 0xDA]);
                b.extend_from_slice(&(6 + 2 * comps.len() as u16).to_be_bytes());
                b.push(comps.len() as u8);
                for &c in comps {
                    b.extend_from_slice(&[c + 1, 0x00]);
                }
                b.extend_from_slice(&[*ss, *se, *a, 0]);
            }
            b.extend_from_slice(&[0xFF, 0xD9]);
            return b;
        }
        // The first scan: all components, DC only when progressive.
        b.extend_from_slice(&[0xFF, 0xDA]);
        b.extend_from_slice(&(6 + 2 * n as u16).to_be_bytes());
        b.push(n as u8);
        for i in 0..n {
            b.extend_from_slice(&[i as u8 + 1, 0x00]);
        }
        let se = if self.progressive { 0 } else { 63 };
        b.extend_from_slice(&[0, se, 0, 0]);
        if self.progressive {
            for k in 0..self.ac_scans {
                b.extend_from_slice(&[0xFF, 0xDA, 0, 8, 1, (k % n) as u8 + 1, 0x00, 1, 63, 0, 0]);
            }
        }
        b.extend_from_slice(&[0xFF, 0xD9]);
        b
    }
}

/// The largest height a header of `fits` allows (1 if none), by bisection over 1 to 20 000.
pub fn tallest(fits: impl Fn(u16) -> bool) -> u16 {
    let (mut lo, mut hi) = (1u16, 20_000u16);
    if fits(hi) {
        return hi;
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) { lo = mid } else { hi = mid }
    }
    lo
}

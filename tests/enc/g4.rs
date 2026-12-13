//! A T.6 encoder (the coding procedure of the Recommendation), the inverse of `raster::g4`.

use super::{BitWriter, Img};

mod tables {
    include!("../../src/raster/g4_tables.rs");
}
use tables::{BLACK_MAKEUP, BLACK_TERM, EXT_MAKEUP, WHITE_MAKEUP, WHITE_TERM};

/// What an encoding used: a count for each mode and for the run-length codes.
#[derive(Default, Debug, Clone)]
pub struct G4Stats {
    pub pass: usize,
    pub horizontal: usize,
    /// V0, VR1, VR2, VR3, VL1, VL2, VL3
    pub vertical: [usize; 7],
    pub makeup: usize,
    pub makeup_2560: usize,
    /// Most make-up codes in one run.
    pub max_makeups_in_run: usize,
    pub zero_runs: usize,
}

fn code(black: bool, run: usize) -> &'static str {
    let (t, m) = if black {
        (&BLACK_TERM[..], &BLACK_MAKEUP[..])
    } else {
        (&WHITE_TERM[..], &WHITE_MAKEUP[..])
    };
    if run < 64 {
        t[run]
    } else if run <= 1728 {
        m[run / 64 - 1]
    } else {
        EXT_MAKEUP[(run - 1792) / 64]
    }
}

fn put_code(w: &mut BitWriter, s: &str) {
    for c in s.bytes() {
        w.put(u64::from(c == b'1'), 1);
    }
}

fn put_run(w: &mut BitWriter, st: &mut G4Stats, black: bool, mut n: usize) {
    let mut makeups = 0;
    while n >= 2560 + 64 {
        put_code(w, code(black, 2560));
        st.makeup += 1;
        st.makeup_2560 += 1;
        makeups += 1;
        n -= 2560;
    }
    if n >= 64 {
        put_code(w, code(black, n / 64 * 64));
        st.makeup += 1;
        makeups += 1;
        n %= 64;
    }
    put_code(w, code(black, n));
    st.zero_runs += usize::from(n == 0);
    st.max_makeups_in_run = st.max_makeups_in_run.max(makeups);
}

/// First x at or after `from` where `row[x] != c`, or `w`.
fn chg(row: Option<&[u8]>, w: usize, from: usize, c: u8) -> usize {
    let mut x = from;
    while x < w && row.map_or(0, |r| r[x]) == c {
        x += 1;
    }
    x
}

/// The strip for `img`: every row coded, then EOFB, then zero bits to the byte.
pub fn encode(img: &Img) -> (Vec<u8>, G4Stats) {
    let mut w = BitWriter::default();
    let mut st = G4Stats::default();
    let width = img.w;
    for y in 0..img.h {
        let cur = img.row(y);
        let refr = if y > 0 { Some(img.row(y - 1)) } else { None };
        let mut a0: i64 = -1;
        let mut col = 0u8;
        while a0 < width as i64 {
            let a1 = chg(Some(cur), width, a0.max(0) as usize, col);
            let mut b1 = (a0 + 1) as usize;
            while b1 < width {
                let v = refr.map_or(0, |r| r[b1]);
                let pv = if b1 > 0 {
                    refr.map_or(0, |r| r[b1 - 1])
                } else {
                    0
                };
                if v != pv && v != col {
                    break;
                }
                b1 += 1;
            }
            let b2 = if b1 < width {
                chg(refr, width, b1, 1 - col)
            } else {
                width
            };
            let d = a1 as i64 - b1 as i64;
            if b2 < a1 {
                w.put(1, 4);
                st.pass += 1;
                a0 = b2 as i64;
            } else if (-3..=3).contains(&d) {
                const VV: [u64; 7] = [2, 2, 2, 1, 3, 3, 3];
                const VL: [u32; 7] = [7, 6, 3, 1, 3, 6, 7];
                w.put(VV[(d + 3) as usize], VL[(d + 3) as usize]);
                // V0, VR1, VR2, VR3, VL1, VL2, VL3
                let slot = if d >= 0 { d as usize } else { (3 - d) as usize };
                st.vertical[slot] += 1;
                a0 = a1 as i64;
                col = 1 - col;
            } else {
                let a2 = if a1 < width {
                    chg(Some(cur), width, a1, 1 - col)
                } else {
                    width
                };
                w.put(1, 3);
                st.horizontal += 1;
                put_run(&mut w, &mut st, col == 1, a1 - a0.max(0) as usize);
                put_run(&mut w, &mut st, col == 0, a2 - a1);
                a0 = a2 as i64;
            }
        }
    }
    w.put(0x00_1001, 24);
    (w.out, st)
}

/// The end code alone, as the last 24 bits of a strip.
pub const EOFB: u64 = 0x00_1001;

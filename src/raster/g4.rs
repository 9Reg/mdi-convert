//! Code 4: CCITT G4, ITU-T T.6 (MDI-FORMAT §14). Spec 0001 §7 rows `g4-tags` and `g4-coder`.
//!
//! The tables are T.6's Tables 2 and 3 (the same as T.4's), written as bit strings and turned into
//! a 13-bit lookup once. A row is read against the row above: the changing elements of the row
//! above are kept as a list, so a mode costs no pixel scan.

use std::sync::OnceLock;

use super::bits::BitReader;
use super::g4_tables::{BLACK_MAKEUP, BLACK_TERM, EXT_MAKEUP, WHITE_MAKEUP, WHITE_TERM};
use super::{Bitmap, fill};
use crate::container::{IntTag, Page};
use crate::refusal::{Code, Refusal};

/// The longest code word.
const PEEK: u32 = 13;

/// `[colour][13 bits]` to `length << 16 | run + 1`; 0 is no code word. Colour 0 is white.
type Lookup = [Vec<u32>; 2];

fn lookup() -> &'static Lookup {
    static TABLES: OnceLock<Lookup> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut t: Lookup = [vec![0; 1 << PEEK], vec![0; 1 << PEEK]];
        let mut add = |colour: usize, code: &str, run: u32| {
            let len = code.len() as u32;
            let value = code
                .bytes()
                .fold(0u32, |a, b| (a << 1) | u32::from(b == b'1'));
            let first = (value << (PEEK - len)) as usize;
            for slot in 0..(1usize << (PEEK - len)) {
                if let Some(e) = t.get_mut(colour).and_then(|c| c.get_mut(first + slot)) {
                    *e = (len << 16) | (run + 1);
                }
            }
        };
        for (i, (w, b)) in WHITE_TERM.iter().zip(BLACK_TERM.iter()).enumerate() {
            add(0, w, i as u32);
            add(1, b, i as u32);
        }
        for (i, (w, b)) in WHITE_MAKEUP.iter().zip(BLACK_MAKEUP.iter()).enumerate() {
            add(0, w, 64 * (i as u32 + 1));
            add(1, b, 64 * (i as u32 + 1));
        }
        for (i, c) in EXT_MAKEUP.iter().enumerate() {
            add(0, c, 1792 + 64 * i as u32);
            add(1, c, 1792 + 64 * i as u32);
        }
        t
    })
}

fn coder(detail: &str) -> Refusal {
    Refusal::new(Code::G4Coder, detail)
}

/// A run of `colour`: make-up codes, then one terminating code. At most `limit` pixels.
fn run(rd: &mut BitReader<'_>, colour: usize, limit: i64) -> Result<i64, Refusal> {
    let mut total = 0i64;
    loop {
        let entry = lookup()
            .get(colour)
            .and_then(|t| t.get(rd.peek(PEEK) as usize))
            .copied()
            .unwrap_or(0);
        if entry == 0 {
            return Err(coder("run code not in T.6's tables"));
        }
        rd.advance(entry >> 16)
            .ok_or_else(|| coder("data ran out inside a run"))?;
        let r = i64::from((entry & 0xFFFF) - 1);
        total += r;
        if total > limit {
            return Err(coder("run passes the width"));
        }
        if r < 64 {
            return Ok(total);
        }
    }
}

/// Pushes the changing element `x`. A run of no length never reaches here except the two the coder
/// makes (MDI-FORMAT §14): at the row's start (the element 0, first in the list) and at its end
/// (the width twice, which is no change at all, so both go).
fn push(list: &mut Vec<u32>, x: u32) {
    if list.last() == Some(&x) {
        list.pop();
    } else {
        list.push(x);
    }
}

/// Decodes a code 4 page.
pub(crate) fn decode(page: &Page<'_>) -> Result<Bitmap, Refusal> {
    let tags = |d: &str| Refusal::new(Code::G4Tags, d);
    match page.fill_order {
        IntTag::Absent | IntTag::Present(1) => {}
        IntTag::Present(v) => return Err(tags(&format!("tag 266 is {v}"))),
        IntTag::Unreadable(why) => return Err(tags(&format!("tag 266: {why}"))),
    }
    match page.g4_options {
        IntTag::Absent | IntTag::Present(0) => {}
        IntTag::Present(v) => return Err(tags(&format!("tag 293 is {v}"))),
        IntTag::Unreadable(why) => return Err(tags(&format!("tag 293: {why}"))),
    }
    let (w, h) = (page.width, page.height);
    let mut bm = Bitmap::new(w, h)?;
    let stride = bm.stride();
    let width = i64::from(w);
    let mut rd = BitReader::new(page.strip);
    let mut above: Vec<u32> = Vec::new();
    let mut cur: Vec<u32> = Vec::new();
    for y in 0..h as usize {
        cur.clear();
        let mut a0 = -1i64;
        let mut colour = 0usize;
        let mut hint = 0usize;
        while a0 < width {
            // b1: the first changing element right of a0 whose colour is the opposite of a0's;
            // b2: the one after it. None left: the width.
            let mut j = hint.saturating_sub(1);
            while let Some(&e) = above.get(j) {
                if j & 1 == colour && i64::from(e) > a0 {
                    break;
                }
                j += 1;
            }
            hint = j;
            let b1 = above.get(j).map_or(width, |&e| i64::from(e));
            let b2 = above.get(j + 1).map_or(width, |&e| i64::from(e));
            let pk = rd.peek(7);
            let (bits, next, flips) = match pk {
                0b1000000..=0b1111111 => (1, b1, true),
                0b0110000..=0b0111111 => (3, b1 + 1, true),
                0b0100000..=0b0101111 => (3, b1 - 1, true),
                0b0010000..=0b0011111 => {
                    rd.advance(3).ok_or_else(|| coder("data ran out"))?;
                    let start = a0.max(0);
                    let r1 = run(&mut rd, colour, width - start)?;
                    // MDI-FORMAT §14: T.6's coder makes a run of no length only as the white run
                    // at a row's start and as the run after one that ends at the width (the
                    // second run, whose colour is the other one's: T.6 codes a1a2 there).
                    if r1 == 0 && a0 >= 0 {
                        return Err(coder("a run of no length in mid-row (first run)"));
                    }
                    let r2 = run(&mut rd, 1 - colour, width - start - r1)?;
                    if r2 == 0 && start + r1 != width {
                        return Err(coder("a second run of no length short of the width"));
                    }
                    let (a1, a2) = (start + r1, start + r1 + r2);
                    push(&mut cur, a1 as u32);
                    push(&mut cur, a2 as u32);
                    a0 = a2;
                    continue;
                }
                0b0001000..=0b0001111 => (4, b2, false),
                0b0000110..=0b0000111 => (6, b1 + 2, true),
                0b0000100..=0b0000101 => (6, b1 - 2, true),
                0b0000011 => (7, b1 + 3, true),
                0b0000010 => (7, b1 - 3, true),
                0b0000001 => return Err(coder("extension code")),
                _ => return Err(coder("no mode code")),
            };
            rd.advance(bits).ok_or_else(|| coder("data ran out"))?;
            if next > width {
                return Err(coder("changing element passes the width"));
            }
            if next <= a0 {
                return Err(coder("changing element goes backwards"));
            }
            if flips && next > b2 {
                return Err(coder("vertical mode right of b2 (T.6 codes a pass there)"));
            }
            if !flips && next >= width {
                return Err(coder("pass mode to the width"));
            }
            if flips {
                push(&mut cur, next as u32);
                colour = 1 - colour;
            }
            a0 = next;
        }
        // The row closed. Black runs run from an even element to the next.
        let row_start = y * stride;
        if let Some(row) = bm.data_mut().get_mut(row_start..row_start + stride) {
            for pair in cur.chunks(2) {
                let x0 = pair.first().map_or(0, |&e| e as usize);
                let x1 = pair.get(1).map_or(w as usize, |&e| e as usize);
                fill(row, x0, x1);
            }
        }
        std::mem::swap(&mut above, &mut cur);
    }
    if rd.peek(24) != 0x00_1001 {
        return Err(coder("no end code after the last row"));
    }
    rd.advance(24).ok_or_else(|| coder("data ran out"))?;
    let left = rd.len_bits() - rd.pos();
    if left >= 8 {
        return Err(coder("a whole byte after the end code"));
    }
    if rd.peek(left as u32) != 0 {
        return Err(coder("a set bit after the end code"));
    }
    Ok(bm)
}

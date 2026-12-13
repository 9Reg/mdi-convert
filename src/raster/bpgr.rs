//! One `BPGR` stream of a `BLCT` page's `POSI` section (MDI-FORMAT §12, "A `BPGR` stream"): `n`
//! signed integers as magnitude bit planes. Every fault is `blct-positions` (spec 0001 §7), with the
//! field and the value met in its detail.
//!
//! The stream is `u16 20`, `u16 110`, `BPGR`, `u32 2`, `u32 B`, `u32 n`, a byte equal to `B`, then
//! `B` planes, the top one first. A plane is the refinement bits (one a value already non-zero,
//! in order), then the first-significance runs over the values still zero, then zero bits up to
//! the next byte boundary. There is no length: the next stream starts at the next byte.
//!
//! `B` is the bit length of the largest magnitude, so a stream of zeros only, or of no values, has
//! `B` = 0 and no plane.
//!
//! Work is bounded by the planes times `n` and by the bits: each word reads a bit, and nothing is
//! allocated but two lists of `n`, 5 bytes a value (the count is the caller's, from `BITV` or
//! `POSI`, never the stream's own).

use super::bits::BitReader;
use crate::refusal::{Code, Refusal};

/// Planes: at most 16 (spec 0001 §8, "`BPGR` planes"; 5 to 13 are seen). A value is then below 2^16.
pub const MAX_PLANES: u32 = 16;
/// Values in one stream: the marks of a page (spec 0001 §8). Its own check: the caller's `n` is
/// caught here too, before anything is allocated.
pub const MAX_VALUES: usize = crate::limits::MAX_BLCT_PAGE_MARKS as usize;
/// Bytes before the first plane: the 20 of the header, then the byte equal to `B`.
const HEAD_LEN: usize = 21;
/// The run counter's start, in every plane.
const C_START: u32 = 8;

fn fault(detail: String) -> Refusal {
    Refusal::new(Code::BlctPositions, detail)
}

/// A decoded stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    /// The `n` values, each between -65,535 and 65,535.
    pub values: Vec<i32>,
    /// Bytes the stream took from the start of the slice (header included): the next stream starts
    /// there.
    pub used: usize,
}

/// Decodes the stream that starts at `data[0]`, which must hold `n` values.
///
/// # Errors
///
/// `blct-positions`: `n` is over [`MAX_VALUES`]; a header field is not its constant; `B` is over
/// [`MAX_PLANES`] (0 is read: no plane, so every value is 0); the count is not `n`; the byte after
/// the header is not `B`; the bits run out; a pad bit is set; or a run word points past the last
/// zero value.
pub fn decode(data: &[u8], n: usize) -> Result<Stream, Refusal> {
    if n > MAX_VALUES {
        return Err(fault(format!("{n} values, at most {MAX_VALUES}")));
    }
    let b = read_head(data, n)?;
    let mut rd = BitReader::new(data.get(HEAD_LEN..).unwrap_or_default());
    // Magnitudes so far (0 = not yet significant) and signs, set when a value turns on.
    let mut mag = vec![0i32; n];
    let mut neg = vec![false; n];
    for plane in (0..b).rev() {
        refine(&mut rd, &mut mag, plane)?;
        first_significance(&mut rd, &mut mag, &mut neg, plane)?;
        align(&mut rd, plane)?;
    }
    // In place: a page's marks are held once (see `blct`).
    let mut values = mag;
    for (v, _) in values.iter_mut().zip(&neg).filter(|(_, neg)| **neg) {
        *v = -*v;
    }
    // The bits end on a byte boundary: `pos` is a multiple of 8.
    let used = HEAD_LEN.saturating_add(usize::try_from(rd.pos() / 8).unwrap_or(usize::MAX));
    Ok(Stream { values, used })
}

/// Reads the 20 header bytes and the byte equal to `B`; `B`.
fn read_head(data: &[u8], n: usize) -> Result<u32, Refusal> {
    if data.len() < HEAD_LEN {
        return Err(fault(format!(
            "stream is {} bytes, its header and the byte equal to B are {HEAD_LEN}",
            data.len()
        )));
    }
    let le16 = |at: usize| {
        data.get(at..at + 2)
            .and_then(|b| <[u8; 2]>::try_from(b).ok())
            .map(u16::from_le_bytes)
            .unwrap_or_default()
    };
    let le32 = |at: usize| {
        data.get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_le_bytes)
            .unwrap_or_default()
    };
    if le16(0) != 20 {
        return Err(fault(format!("header size is {}, not 20", le16(0))));
    }
    if le16(2) != 110 {
        return Err(fault(format!("header version is {}, not 110", le16(2))));
    }
    if data.get(4..8) != Some(b"BPGR") {
        return Err(fault(format!(
            "token is {:02x?}, not BPGR",
            data.get(4..8).unwrap_or_default()
        )));
    }
    if le32(8) != 2 {
        return Err(fault(format!(
            "header field at byte 8 is {}, not 2",
            le32(8)
        )));
    }
    let b = le32(12);
    if b > MAX_PLANES {
        return Err(fault(format!("B is {b}, at most {MAX_PLANES}")));
    }
    let count = le32(16);
    if u64::from(count) != n as u64 {
        return Err(fault(format!("count is {count}, expected {n}")));
    }
    let first = data.get(20).copied().unwrap_or_default();
    if u32::from(first) != b {
        return Err(fault(format!(
            "the byte after the header is {first}, B is {b}"
        )));
    }
    Ok(b)
}

/// One bit; its place named when the data ends.
fn bit(rd: &mut BitReader<'_>, plane: u32, what: &str) -> Result<u32, Refusal> {
    let v = rd.peek(1);
    rd.advance(1)
        .ok_or_else(|| fault(format!("plane {plane}: data ran out in {what}")))?;
    Ok(v)
}

/// The next bit of each value that is already non-zero, in order.
fn refine(rd: &mut BitReader<'_>, mag: &mut [i32], plane: u32) -> Result<(), Refusal> {
    for m in mag.iter_mut().filter(|m| **m != 0) {
        // At most 2 * 32767 + 1: a value is under 2^16 after the last plane.
        *m = *m * 2 + bit(rd, plane, "a refinement bit")? as i32;
    }
    Ok(())
}

/// The index of the zero value after `skip` zeros, looking from `from`.
fn nth_zero(mag: &[i32], from: usize, skip: u64) -> Option<usize> {
    let skip = usize::try_from(skip).ok()?;
    mag.get(from..)?
        .iter()
        .enumerate()
        .filter(|(_, m)| **m == 0)
        .nth(skip)
        .map(|(i, _)| from + i)
}

/// The values still zero, in order, as runs: `0` = the next 2^k stay zero (it may run past the
/// last), `1` = a sign, k bits r, r stay zero and the next turns on. `k = c >> 2`, `c` starts at 8
/// in every plane, +3 (k > 0) or +2 after a `0`, -5 (k > 0) after a `1`, never under 0.
///
/// k is at most 19 whenever a word is read: only a `0` raises c, by at most 3, and the `0`s that
/// bring it to 80 skip at least 2^20 > [`MAX_VALUES`] values, which ends the plane.
fn first_significance(
    rd: &mut BitReader<'_>,
    mag: &mut [i32],
    neg: &mut [bool],
    plane: u32,
) -> Result<(), Refusal> {
    let zeros = mag.iter().filter(|m| **m == 0).count() as u64;
    let mut c = C_START;
    // Zeros dealt with so far; where the next search starts; zeros skipped by `0` words since.
    let (mut done, mut from, mut pending) = (0u64, 0usize, 0u64);
    while done < zeros {
        let k = c >> 2;
        if bit(rd, plane, "a run word")? == 0 {
            let run = 1u64 << k;
            done += run;
            pending += run;
            c += if k > 0 { 3 } else { 2 };
            continue;
        }
        let negative = bit(rd, plane, "a sign")? == 1;
        let r = rd.peek(k);
        rd.advance(k)
            .ok_or_else(|| fault(format!("plane {plane}: data ran out in a run's {k} bits")))?;
        let skip = pending + u64::from(r);
        let at = nth_zero(mag, from, skip).ok_or_else(|| {
            fault(format!(
                "plane {plane}: a run of {r} zeros points past the last zero value ({done} of {zeros} dealt with)"
            ))
        })?;
        if let (Some(m), Some(s)) = (mag.get_mut(at), neg.get_mut(at)) {
            *m = 1;
            *s = negative;
        }
        done += u64::from(r) + 1;
        from = at + 1;
        pending = 0;
        if k > 0 {
            c = c.saturating_sub(5);
        }
    }
    Ok(())
}

/// Skips to the next byte boundary; the skipped bits must be 0.
fn align(rd: &mut BitReader<'_>, plane: u32) -> Result<(), Refusal> {
    let skip = ((8 - rd.pos() % 8) % 8) as u32;
    let bits = rd.peek(skip);
    if bits != 0 {
        return Err(fault(format!(
            "plane {plane}: pad bits {bits:0width$b}, not 0",
            width = skip as usize
        )));
    }
    rd.advance(skip)
        .ok_or_else(|| fault(format!("plane {plane}: data ran out in the pad bits")))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

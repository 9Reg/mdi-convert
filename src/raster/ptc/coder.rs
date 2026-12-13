//! Code 34720: the entropy coder of one substream (MDI-FORMAT §10, "Coder track 4"). Spec 0001 §7
//! row `ptc-coder`.
//!
//! A substream is two segments, each starting from a fresh state: the DC and LP values (the first
//! 16 m symbols, or all of them when `count` is fewer), then, only when `count` is over 16 m, the HP
//! values from the next byte boundary. A segment is a list of codewords, each a run of zeros or one
//! magnitude with a sign; two counters decide the codeword's form (`k`, from `kp`) and the Golomb-Rice
//! parameter of a magnitude (`kr`, from `krp`). The result is the list of `count` values in coding
//! order; where they stand in a band is [`super::band`]'s.
//!
//! Work is bounded by the bits: every codeword reads at least one, and nothing is allocated but the
//! caller's list of `count` values (at most 4096).

use crate::raster::bits::BitReader;
use crate::refusal::{Code, Refusal};

/// The unary part of a magnitude: at most this many ones (spec 0001 §8, "34720 unary part").
pub(crate) const MAX_UNARY: u32 = 4095;
/// `kp` is clamped to 0 ..= this; `k` is `kp >> 4`.
const KP_MAX: u32 = 160;
/// `krp` is clamped to 0 ..= this; `kr` is `krp >> 3`.
const KRP_MAX: i32 = 80;
/// `kp` at the start of a segment.
const KP_START: u32 = 8;
/// `krp` at the start of a segment.
const KRP_START: i32 = 4;

fn fault(detail: String) -> Refusal {
    Refusal::new(Code::PtcCoder, detail)
}

/// The bits of a substream, read with the refusal for a read past the end.
struct Reader<'a> {
    bits: BitReader<'a>,
}

impl Reader<'_> {
    fn read(&mut self, n: u32) -> Result<u32, Refusal> {
        let v = self.bits.peek(n);
        self.bits.advance(n).ok_or_else(|| {
            fault(format!(
                "read past the end: {n} bits at bit {} of {}",
                self.bits.pos(),
                self.bits.len_bits()
            ))
        })?;
        Ok(v)
    }

    fn bit(&mut self) -> Result<u32, Refusal> {
        self.read(1)
    }

    fn left(&self) -> u64 {
        self.bits.len_bits() - self.bits.pos()
    }
}

/// Decodes one substream of `m` macroblocks holding `count` values, into `out` (cleared, then
/// `count` long; the values past the last coded one are 0).
///
/// `count` is at most the full count (the layout's check): at most 4096.
///
/// # Errors
///
/// `ptc-coder`: a unary part over [`MAX_UNARY`]; a negative zero; a `1` run that reaches its
/// segment's end; a set bit between the segments; a read past the end; or the end test: 8 or more
/// bits left, a left-over bit that is 1, or the last coded value is 0 (in a DC-only stream, the DC
/// sum at `count - 1`).
pub(crate) fn decode(
    bits: &[u8],
    count: usize,
    m: usize,
    out: &mut Vec<i32>,
) -> Result<(), Refusal> {
    out.clear();
    out.resize(count, 0);
    if count == 0 {
        return Ok(());
    }
    let mut rd = Reader {
        bits: BitReader::new(bits),
    };
    let first = count.min(m.saturating_mul(16));
    let (lp, hp) = out.split_at_mut(first);
    segment(&mut rd, lp)?;
    if !hp.is_empty() {
        // The bits skipped to the next byte are all 0.
        let skip = (8 - rd.bits.pos() % 8) % 8;
        let pad = rd.read(skip as u32)?;
        if pad != 0 {
            return Err(fault(format!(
                "pad bits at the seam, bit {}, are {pad:#b}, not 0",
                rd.bits.pos() - skip
            )));
        }
        segment(&mut rd, hp)?;
    }
    let left = rd.left();
    if left >= 8 {
        return Err(fault(format!("{left} bits left at the end")));
    }
    let rest = rd.bits.peek(left as u32);
    if rest != 0 {
        // `left` is under 8: the first set bit of the `left` bits, counted from the stream's start.
        let first = rd.bits.pos() + u64::from(left as u32 - (u32::BITS - rest.leading_zeros()));
        return Err(fault(format!(
            "a bit left at the end is 1: bit {first} of {}, {left} bits left",
            rd.bits.len_bits()
        )));
    }
    let last_value = out.last().map_or(0, |&v| i64::from(v));
    if count <= m {
        // DC-only: the values are differences, and the last DC is their sum.
        if out.iter().map(|&v| i64::from(v)).sum::<i64>() == 0 {
            return Err(fault(format!(
                "the DC sum at value {} is 0, the last difference is {last_value}",
                count - 1
            )));
        }
    } else if last_value == 0 {
        return Err(fault(format!("value {} is 0, the last coded", count - 1)));
    }
    Ok(())
}

/// One segment: `out.len()` values from a fresh state.
fn segment(rd: &mut Reader<'_>, out: &mut [i32]) -> Result<(), Refusal> {
    let n = out.len();
    let (mut kp, mut krp) = (KP_START, KRP_START);
    // They do not follow from `kp` and `krp` at the start: k = 1 holds for the first codeword and
    // kr = 1 until the first magnitude.
    let (mut k, mut kr) = (1u32, 1u32);
    let mut i = 0;
    while i < n {
        let (negative, add) = if k > 0 {
            if rd.bit()? == 0 {
                // 2^k zeros, cut at the segment's end.
                i += 1 << k;
                kp = (kp + 10).min(KP_MAX);
                k = kp >> 4;
                continue;
            }
            i += rd.read(k)? as usize;
            if i >= n {
                return Err(fault(format!(
                    "a run of zeros reaches position {i} of a segment of {n}"
                )));
            }
            let negative = rd.bit()? == 1;
            kp = kp.saturating_sub(14);
            (negative, 1)
        } else if kr < 3 {
            if rd.bit()? == 0 {
                i += 1;
                kp = (kp + 6).min(KP_MAX);
                k = kp >> 4;
                continue;
            }
            let negative = rd.bit()? == 1;
            kp = kp.saturating_sub(4);
            (negative, 1)
        } else {
            (rd.bit()? == 1, 0)
        };
        let mut unary = 0u32;
        while rd.bit()? == 1 {
            unary += 1;
            if unary > MAX_UNARY {
                return Err(fault(format!("unary part passes {MAX_UNARY} at value {i}")));
            }
        }
        // At most 4095 × 2^10 + 2^10 - 1 + 1: fits.
        let magnitude = ((unary << kr) | rd.read(kr)?) as i32 + add;
        if add == 0 {
            kp = if magnitude == 0 {
                (kp + 4).min(KP_MAX)
            } else {
                kp.saturating_sub(4)
            };
            if magnitude == 0 && negative {
                return Err(fault(format!("negative zero at value {i}")));
            }
        }
        if let Some(o) = out.get_mut(i) {
            *o = if negative { -magnitude } else { magnitude };
        }
        i += 1;
        k = kp >> 4;
        krp = (krp + unary as i32 - 1).clamp(0, KRP_MAX);
        kr = (krp >> 3) as u32;
    }
    Ok(())
}

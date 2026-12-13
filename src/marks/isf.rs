//! MDI-FORMAT §13.3: one ISF stream (Ink Serialized Format, SOURCES S60) to one stroke, every rule
//! of §13.8 "for one stroke" a fault of the node. The reference decoders are
//! `probes/marks/isf.py` (tags, attributes) and `probes/marks/packet.py` (the arrays).
//!
//! Every varint that is a length is compared with the bytes left in its container, and every count
//! with the bits left, before it is used; the stroke's points are charged to the page and the file
//! ([`Budget`]) before its arrays are decoded.

use super::{Budget, Fault, MAX_POINT_PIXELS, Tool};
use crate::raster::bits::BitReader;

/// The bits after a code's prefix of q ones, by table (S61; MDI-FORMAT §13.3's table).
const BITS: [&[u32]; 8] = [
    &[0, 1, 2, 4, 6, 8, 12, 16, 24, 32],
    &[0, 1, 1, 2, 4, 8, 12, 16, 24, 32],
    &[0, 1, 1, 1, 2, 4, 8, 14, 22, 32],
    &[0, 2, 2, 3, 5, 8, 12, 16, 24, 32],
    &[0, 3, 4, 5, 8, 12, 16, 24, 32],
    &[0, 4, 6, 8, 12, 16, 24, 32],
    &[0, 6, 8, 12, 16, 24, 32],
    &[0, 7, 8, 12, 16, 24, 32],
];
/// The longest table.
const MAX_PREFIX: usize = 10;
/// A packet value is below 2^31 in size (spec 0001 §8 "A packet value").
const VALUE_LIMIT: i64 = 1 << 31;
/// The one packet property seen after X and Y: pressure (MDI-FORMAT §13.3).
const PRESSURE: u8 = 56;
/// HIMETRIC a inch.
const HIMETRIC_PER_INCH: f64 = 2540.0;

/// A stroke read: its tool and attributes, and its points in page pixels.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Ink {
    pub(super) tool: Tool,
    pub(super) colour: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) points: Vec<[f64; 2]>,
}

/// The fault of a stroke: `isf`, `coordinates` or `work`, and the rule met.
pub(super) type Error = (Fault, &'static str);

fn isf(detail: &'static str) -> Error {
    (Fault::Isf, detail)
}

/// `base[q]` of a table: `base[1]` = 1, `base[q + 1]` = `base[q]` + 2^(`bits[q]` − 1).
fn bases(bits: &[u32]) -> [u64; MAX_PREFIX] {
    let mut b = [0u64; MAX_PREFIX];
    let mut next = 1u64;
    for (q, slot) in b.iter_mut().enumerate().skip(1) {
        *slot = next;
        if let Some(&n) = bits.get(q) {
            next += 1u64 << n.saturating_sub(1);
        }
    }
    b
}

/// Reads a varint at `*pos`: 7 bits a byte, low first, at most 5 bytes (so below 2^35).
fn varint(d: &[u8], pos: &mut usize) -> Result<u64, Error> {
    let mut v = 0u64;
    for i in 0..5u32 {
        let b = *d.get(*pos).ok_or(isf("a varint past its container"))?;
        *pos += 1;
        v |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(isf("a varint over 5 bytes"))
}

/// A varint that is a length, and the `n` bytes after it: compared with the bytes left first.
fn sized<'a>(d: &'a [u8], pos: &mut usize) -> Result<&'a [u8], Error> {
    let n = varint(d, pos)?;
    let left = d.len().saturating_sub(*pos) as u64;
    if n > left {
        return Err(isf("a length past its container"));
    }
    let start = *pos;
    // n is at most the bytes left, so the sum is within the slice.
    *pos += n as usize;
    d.get(start..*pos).ok_or(isf("a length past its container"))
}

fn f32_at(d: &[u8], pos: &mut usize) -> Result<f64, Error> {
    let b = d
        .get(*pos..)
        .and_then(|r| r.first_chunk::<4>())
        .ok_or(isf("a transform past the stream"))?;
    *pos += 4;
    let v = f64::from(f32::from_le_bytes(*b));
    if !v.is_finite() {
        return Err(isf("a transform number not finite"));
    }
    Ok(v)
}

/// The transform: x' = `a` x + `e`, y' = `d` y + `f` (HIMETRIC); b = c = 0 checked.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transform {
    a: f64,
    d: f64,
    e: f64,
    f: f64,
}

/// The attributes of one block (MDI-FORMAT §13.3): 68 colour, 69 width, 70 height, 71 tip,
/// 72 flags, 87 ROP (a LE u32); each once *(Claude's call: "a tag twice" read for attributes
/// too)*; any other is a fault.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Attributes {
    colour: Option<u64>,
    width: Option<u64>,
    height: Option<u64>,
    tip: Option<u64>,
    flags: Option<u64>,
    rop: Option<u64>,
}

fn attributes(block: &[u8]) -> Result<Attributes, Error> {
    let mut a = Attributes::default();
    let mut pos = 0;
    while pos < block.len() {
        let tag = varint(block, &mut pos)?;
        let value = if tag == 87 {
            let b = block
                .get(pos..)
                .and_then(|r| r.first_chunk::<4>())
                .ok_or(isf("a ROP past its block"))?;
            pos += 4;
            u64::from(u32::from_le_bytes(*b))
        } else {
            varint(block, &mut pos)?
        };
        let slot = match tag {
            68 => &mut a.colour,
            69 => &mut a.width,
            70 => &mut a.height,
            71 => &mut a.tip,
            72 => &mut a.flags,
            87 => &mut a.rop,
            _ => return Err(isf("an unknown attribute")),
        };
        if slot.replace(value).is_some() {
            return Err(isf("an attribute twice"));
        }
    }
    Ok(a)
}

/// Over this, a COLORREF's high byte is not 0: a palette mode, a form not seen (`colour`).
pub(super) const MAX_COLORREF: u32 = 0x00ff_ffff;

/// The tool whose every value the block has (MDI-FORMAT §13.3's table), and its colour.
/// *(Claude's call: the kinds are matched as wholes, not value by value.)* A colour over
/// [`MAX_COLORREF`] (all three seen are under 2^24) is the node's `colour` fault.
fn tool(a: &Attributes) -> Result<(Tool, u32, u32, u32), Error> {
    let colour = u32::try_from(a.colour.unwrap_or(0))
        .ok()
        .filter(|&c| c <= MAX_COLORREF)
        .ok_or((Fault::Colour, "a colour whose high byte is not 0"))?;
    let t = match (a.width, a.height, a.tip, a.flags, a.rop) {
        (Some(3), Some(175), Some(1), Some(20), Some(9)) => Tool::Highlighter,
        (Some(15), Some(15), None, Some(20), Some(13)) => Tool::Pen,
        _ => return Err(isf("attributes of neither highlighter nor pen")),
    };
    // Both kinds' widths and heights are small: the casts are exact.
    let (w, h) = match t {
        Tool::Highlighter => (3, 175),
        Tool::Pen => (15, 15),
    };
    Ok((t, colour, w, h))
}

/// A table of attribute blocks (tag 2): varint length and block, repeated, to its end. The number
/// of blocks, every block checked.
fn table_len(table: &[u8]) -> Result<u64, Error> {
    let mut pos = 0;
    let mut n = 0u64;
    while pos < table.len() {
        attributes(sized(table, &mut pos)?)?;
        n += 1;
    }
    Ok(n)
}

/// Block `index` of a table, walked to (its length was checked by [`table_len`]).
fn table_block(table: &[u8], index: u64) -> Result<&[u8], Error> {
    let mut pos = 0;
    let mut i = 0u64;
    while pos < table.len() {
        let b = sized(table, &mut pos)?;
        if i == index {
            return Ok(b);
        }
        i += 1;
    }
    Err(isf("an attribute index at or past its table"))
}

/// The tags read once each. Transforms (16, 17, 18, 20, 21) are one tag here *(Claude's call: one
/// transform in all 1519 streams; a second, of any form, is "a tag twice")*, and so are the two
/// sources of attributes, 2 and 3.
#[derive(Debug, Default)]
struct Seen {
    tags: u32,
}

impl Seen {
    fn once(&mut self, slot: u32) -> Result<(), Error> {
        let bit = 1u32 << slot;
        if self.tags & bit != 0 {
            return Err(isf("a tag twice that is seen once"));
        }
        self.tags |= bit;
        Ok(())
    }
}

/// Reads one ISF stream into one stroke, its points at `dpi` (x, y) in page pixels.
pub(super) fn read(d: &[u8], dpi: [f64; 2], budget: &mut Budget<'_>) -> Result<Ink, Error> {
    let mut pos = 0;
    if varint(d, &mut pos)? != 0 {
        return Err(isf("a version other than 0"));
    }
    let n = varint(d, &mut pos)?;
    if n != d.len().saturating_sub(pos) as u64 {
        return Err(isf("a stream length other than the bytes that follow"));
    }
    let mut seen = Seen::default();
    // Attributes: one block (tag 3) or a table (tag 2), and an index into it (tag 9, default 0).
    let mut block: Option<&[u8]> = None;
    let mut table: Option<(&[u8], u64)> = None;
    let mut attr_index = 0u64;
    let mut transform: Option<Transform> = None;
    let mut transform_index = 0u64;
    // Arrays after X and Y: 0, or 1 for the one byte 56.
    let mut extra_arrays = 0usize;
    let mut ink: Option<Ink> = None;
    while pos < d.len() {
        let tag = varint(d, &mut pos)?;
        match tag {
            29 => {
                seen.once(0)?;
                sized(d, &mut pos)?;
            }
            0 => {
                seen.once(1)?;
                sized(d, &mut pos)?;
            }
            25 => {
                seen.once(2)?;
                sized(d, &mut pos)?;
            }
            30 => {
                seen.once(3)?;
                sized(d, &mut pos)?;
            }
            3 => {
                seen.once(4)?;
                let b = sized(d, &mut pos)?;
                attributes(b)?;
                block = Some(b);
            }
            2 => {
                seen.once(4)?;
                let t = sized(d, &mut pos)?;
                table = Some((t, table_len(t)?));
            }
            9 => {
                seen.once(5)?;
                attr_index = varint(d, &mut pos)?;
            }
            23 => {
                seen.once(6)?;
                transform_index = varint(d, &mut pos)?;
            }
            5 => {
                seen.once(7)?;
                if sized(d, &mut pos)? != [PRESSURE] {
                    return Err(isf("a packet property other than the one byte 56"));
                }
                extra_arrays = 1;
            }
            16 | 17 | 18 | 20 | 21 => {
                seen.once(8)?;
                let mut take = || f32_at(d, &mut pos);
                let (a, b, c, dd, e, f) = match tag {
                    16 => (take()?, take()?, take()?, take()?, take()?, take()?),
                    17 => {
                        let a = take()?;
                        (a, 0.0, 0.0, a, 0.0, 0.0)
                    }
                    18 => (take()?, 0.0, 0.0, take()?, 0.0, 0.0),
                    20 => (1.0, 0.0, 0.0, 1.0, take()?, take()?),
                    _ => (take()?, 0.0, 0.0, take()?, take()?, take()?),
                };
                // -0 equals 0.
                if b != 0.0 || c != 0.0 {
                    return Err(isf("a transform that turns or shears"));
                }
                if a <= 0.0 || dd <= 0.0 {
                    return Err(isf("a transform scale not above 0"));
                }
                transform = Some(Transform { a, d: dd, e, f });
            }
            10 => {
                seen.once(9)?;
                let stroke = sized(d, &mut pos)?;
                let attrs = match (block, table) {
                    (Some(b), None) if attr_index == 0 => attributes(b)?,
                    (None, Some((t, count))) if attr_index < count => {
                        attributes(table_block(t, attr_index)?)?
                    }
                    (None, None) => return Err(isf("no attribute block before the stroke")),
                    _ => return Err(isf("an attribute index at or past its table")),
                };
                let Some(tr) = transform else {
                    return Err(isf("no transform before the stroke"));
                };
                if transform_index != 0 {
                    return Err(isf("a transform index at or past its table"));
                }
                let (tool, colour, width, height) = tool(&attrs)?;
                let points = points(stroke, 2 + extra_arrays, tr, dpi, budget)?;
                ink = Some(Ink {
                    tool,
                    colour,
                    width,
                    height,
                    points,
                });
            }
            _ => return Err(isf("an unknown tag")),
        }
    }
    ink.ok_or(isf("no stroke"))
}

/// A stroke's bytes: varint n, then `arrays` arrays (X, Y, then pressure, never drawn) of n codes.
fn points(
    s: &[u8],
    arrays: usize,
    tr: Transform,
    dpi: [f64; 2],
    budget: &mut Budget<'_>,
) -> Result<Vec<[f64; 2]>, Error> {
    let mut pos = 0;
    let n = varint(s, &mut pos)?;
    if n == 0 {
        return Err(isf("a stroke of 0 points"));
    }
    // Spec 0001 §8 "Points of a stroke": the stroke's bits. Each of the `arrays` arrays is its
    // algorithm byte and n codes of at least one bit each, to a whole byte: n points need
    // arrays × (1 + ⌈n / 8⌉) bytes. So only points that can be there are charged below.
    let left = s.len().saturating_sub(pos) as u64;
    let need = n
        .div_ceil(8)
        .saturating_add(1)
        .saturating_mul(arrays as u64);
    if need > left {
        return Err(isf("more points than the stroke's arrays can hold"));
    }
    // The first array's algorithm byte is judged before the charge too (free).
    if let Some(&algo) = s.get(pos) {
        table(algo)?;
    }
    if !budget.take_points(n) {
        return Err((Fault::Work, "points over the page's or the file's cap"));
    }
    let mut out: Vec<[f64; 2]> = Vec::new();
    // n is at most the points of a page, charged above: well within `usize`.
    let count = usize::try_from(n).map_err(|_| (Fault::Work, "points"))?;
    out.try_reserve_exact(count)
        .map_err(|_| (Fault::Work, "no memory for the points"))?;
    out.resize(count, [0.0, 0.0]);
    // Pixels a HIMETRIC unit, as the keyed probe computes it (`probes/marks/marksin.py`: s =
    // dpi / 2540, then (a x + e) × s): the same rounding as the drawing's key.
    let scales = [
        (tr.a, tr.e, dpi[0] / HIMETRIC_PER_INCH),
        (tr.d, tr.f, dpi[1] / HIMETRIC_PER_INCH),
    ];
    for k in 0..arrays {
        let algo = *s.get(pos).ok_or(isf("an array missing"))?;
        let rest = s.get(pos + 1..).unwrap_or_default();
        let mut slot = 0usize;
        let used = array(rest, n, algo, |v| {
            if let Some(&(scale, shift, per_unit)) = scales.get(k) {
                let px = (scale * v as f64 + shift) * per_unit;
                // Tested on the double, NaN too (MDI-FORMAT §13.8).
                if px.is_nan() || px.abs() > MAX_POINT_PIXELS {
                    return Err((Fault::Coordinates, "a point over 2^24 pixels from 0"));
                }
                if let Some(p) = out.get_mut(slot).and_then(|p| p.get_mut(k)) {
                    *p = px;
                }
            }
            slot += 1;
            Ok(())
        })?;
        pos += 1 + used;
    }
    if pos != s.len() {
        return Err(isf("bytes left after the last array"));
    }
    Ok(out)
}

/// The table an algorithm byte `10 iiiiii` names (i = 0..7).
fn table(algo: u8) -> Result<&'static [u32], Error> {
    if algo & 0xc0 != 0x80 {
        return Err(isf("an algorithm byte outside 80-87"));
    }
    BITS.get(usize::from(algo & 0x3f))
        .copied()
        .ok_or(isf("an algorithm byte outside 80-87"))
}

/// One array: `algo` (`10 iiiiii`, i = 0..7) names the table; `n` codes, MSB first, each q ones and
/// a zero, then `bits[q]` more bits v; the values are second differences from 0. Each value goes to
/// `put`; the bytes used are returned (spare bits to the byte checked 0).
fn array(
    d: &[u8],
    n: u64,
    algo: u8,
    mut put: impl FnMut(i64) -> Result<(), Error>,
) -> Result<usize, Error> {
    let bits = table(algo)?;
    let base = bases(bits);
    let mut r = BitReader::new(d);
    let end = r.len_bits();
    let (mut value, mut delta) = (0i64, 0i64);
    for _ in 0..n {
        let mut q = 0usize;
        loop {
            if r.pos() >= end {
                return Err(isf("an array past the stroke"));
            }
            let one = r.peek(1) == 1;
            r.advance(1).ok_or(isf("an array past the stroke"))?;
            if !one {
                break;
            }
            q += 1;
            if q >= bits.len() {
                return Err(isf("a prefix longer than the table"));
            }
        }
        let code = if q == 0 {
            0
        } else {
            let k = *bits.get(q).ok_or(isf("a prefix longer than the table"))?;
            if r.pos().saturating_add(u64::from(k)) > end {
                return Err(isf("an array past the stroke"));
            }
            let v = u64::from(r.peek(k));
            r.advance(k).ok_or(isf("an array past the stroke"))?;
            let m = (v >> 1) + base.get(q).copied().unwrap_or(0);
            // m is below 2^32 + 2^24: an `i64`.
            let m = i64::try_from(m).map_err(|_| isf("a value of 2^31 or more"))?;
            if v & 1 == 1 { -m } else { m }
        };
        // |value| < 2^31 at each step, so |delta| < 2^32 and the sums stay far inside `i64`.
        delta += code;
        value += delta;
        if value.abs() >= VALUE_LIMIT {
            return Err(isf("a value of 2^31 or more"));
        }
        put(value)?;
    }
    let p = r.pos();
    if !p.is_multiple_of(8) {
        let spare = 8 - (p % 8) as u32;
        if r.peek(spare) != 0 {
            return Err(isf("a spare bit set"));
        }
    }
    usize::try_from(p.div_ceil(8)).map_err(|_| isf("array length"))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

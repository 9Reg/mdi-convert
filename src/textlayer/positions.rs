//! Tag 37681, the text's positions (MDI-FORMAT §4): its 20-byte head and zlib stream, then the
//! inflated walk, field by field, every read checked (past the end: [`Fault::Short`]), and the join
//! of word i of 37679 with word box i (spec 0001 §3b).

use super::text::TextCounts;
use super::{
    Counts, Dropped, Fault, MATRIX_TOLERANCE, MAX_MATRIX_SHIFT, Matrix, Place, Rect, Word,
};
use crate::bytes::slice;
use crate::limits::{MAX_FILE_TEXT_INFLATED_BYTES, MAX_TEXT_INFLATED_BYTES};
use crate::zlib;

/// Bytes of the tag's head: five LE u32.
const HEAD_BYTES: usize = 20;
/// Version of the OCR's 37681, with the tail.
pub(super) const VERSION_OCR: u32 = 0x0101_0003;
/// Version of the printer driver's 37681, ending after the font indices.
pub(super) const VERSION_PRINTER: u32 = 0x0100_0002;

fn dropped(fault: Fault, detail: &'static str) -> Dropped {
    Dropped { fault, detail }
}

/// What a file's 37681 tags have inflated, against §8's 1 GiB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Inflated {
    /// Bytes the streams gave.
    pub total: u64,
    /// The total passed 1 GiB: every later layer is `work`.
    pub over: bool,
}

/// The inflated bytes of 37681's value. Its head's length is held to 16 MiB before anything is
/// inflated; the file's total is charged by what the stream gave (as tag 37686's, spec 0001 §8).
pub(super) fn inflate(value: &[u8], file: &mut Inflated) -> Result<Vec<u8>, Dropped> {
    if file.over {
        return Err(dropped(
            Fault::Work,
            "inflated bytes of tag 37681 over 1 GiB in the file",
        ));
    }
    let head_fault = || dropped(Fault::Head, "head is not 2, length, 1, ffffffff, 0");
    let (head, packed) = value
        .split_first_chunk::<HEAD_BYTES>()
        .ok_or_else(head_fault)?;
    let (fields, _) = head.as_chunks::<4>();
    let field = |i: usize| fields.get(i).copied().map(u32::from_le_bytes);
    let (Some(2), Some(length), Some(1), Some(0xffff_ffff), Some(0)) =
        (field(0), field(1), field(2), field(3), field(4))
    else {
        return Err(head_fault());
    };
    let length = u64::from(length);
    if length > MAX_TEXT_INFLATED_BYTES {
        return Err(dropped(Fault::Work, "inflated length over 16 MiB"));
    }
    // Under 16 MiB, so a `usize` on every target.
    let size = usize::try_from(length).map_err(|_| dropped(Fault::Work, "inflated length"))?;
    let result = zlib::inflate_exact(packed, size);
    let gave = match &result {
        Ok(_) | Err(zlib::Fault::Trailing { .. }) => length,
        Err(
            zlib::Fault::Fails { made }
            | zlib::Fault::Short { made }
            | zlib::Fault::Length { made },
        ) => *made,
        Err(zlib::Fault::TooLong) => length.saturating_add(1),
        Err(zlib::Fault::Memory) => 0,
    };
    file.total = file.total.saturating_add(gave);
    if file.total > MAX_FILE_TEXT_INFLATED_BYTES {
        file.over = true;
        return Err(dropped(
            Fault::Work,
            "inflated bytes of tag 37681 over 1 GiB in the file",
        ));
    }
    result.map_err(|f| match f {
        zlib::Fault::Memory => dropped(Fault::Work, "no memory to inflate"),
        zlib::Fault::Fails { .. } => dropped(Fault::Zlib, "stream fails"),
        zlib::Fault::TooLong => dropped(Fault::Zlib, "stream gives over the stated length"),
        zlib::Fault::Short { .. } => dropped(Fault::Zlib, "stream not complete"),
        zlib::Fault::Length { .. } => dropped(Fault::Zlib, "stream gives another length"),
        zlib::Fault::Trailing { .. } => dropped(Fault::Zlib, "bytes after the stream's end"),
    })
}

/// A reader of the inflated bytes: every read is checked, past the end is `short`.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: u64,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: u64) -> Result<&'a [u8], Dropped> {
        let b = slice(self.bytes, self.at, n)
            .ok_or_else(|| dropped(Fault::Short, "a read past the end"))?;
        self.at = self.at.saturating_add(n);
        Ok(b)
    }

    /// `count` items of `each` bytes, the product checked.
    fn take_n(&mut self, count: u64, each: u64) -> Result<&'a [u8], Dropped> {
        let n = count
            .checked_mul(each)
            .ok_or_else(|| dropped(Fault::Short, "a read past the end"))?;
        self.take(n)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Dropped> {
        let b = self.take(N as u64)?;
        b.first_chunk::<N>()
            .copied()
            .ok_or_else(|| dropped(Fault::Short, "a read past the end"))
    }

    fn u16(&mut self) -> Result<u16, Dropped> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, Dropped> {
        self.array().map(u32::from_le_bytes)
    }

    fn f32(&mut self) -> Result<f32, Dropped> {
        self.array().map(f32::from_le_bytes)
    }

    fn left(&self) -> u64 {
        (self.bytes.len() as u64).saturating_sub(self.at)
    }
}

/// Offsets 0 to 108 of the inflated 37681, checked: what the rest of the walk needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Head {
    pub version: u32,
    pub matrix: Matrix,
    /// Characters C.
    pub chars: u32,
    /// Words W.
    pub words: u32,
    /// Lines L.
    pub lines: u32,
}

/// The six f32 at offset 44, checked (spec 0001 §3b): finite, a quarter turn within 0.001 (a
/// mirror is not a multiple of 90 degrees *(Claude's call)*), shifts of at most 100 000 pixels,
/// rounded to whole pixels *(Claude's call: the boxes are whole pixels)*.
pub(super) fn matrix(m: [f32; 6]) -> Result<Matrix, Dropped> {
    if !m.iter().all(|v| v.is_finite()) {
        return Err(dropped(Fault::Matrix, "matrix not finite"));
    }
    let [m11, m12, m21, m22, dx, dy] = m;
    let snap = |v: f32| -> Result<i8, Dropped> {
        [-1i8, 0, 1]
            .into_iter()
            .find(|&k| (v - f32::from(k)).abs() <= MATRIX_TOLERANCE)
            .ok_or_else(|| dropped(Fault::Matrix, "matrix not a multiple of 90 degrees"))
    };
    let (a, b, c, d) = (snap(m11)?, snap(m12)?, snap(m21)?, snap(m22)?);
    let turn = matches!(
        (a, b, c, d),
        (1, 0, 0, 1) | (-1, 0, 0, -1) | (0, 1, -1, 0) | (0, -1, 1, 0)
    );
    if !turn {
        return Err(dropped(
            Fault::Matrix,
            "matrix not a multiple of 90 degrees",
        ));
    }
    if dx.abs() > MAX_MATRIX_SHIFT || dy.abs() > MAX_MATRIX_SHIFT {
        return Err(dropped(Fault::Matrix, "matrix shift over 100 000"));
    }
    // Within ±100 000, so the rounded values fit an i32 exactly.
    #[allow(clippy::cast_possible_truncation)]
    let (dx, dy) = (dx.round() as i32, dy.round() as i32);
    Ok(Matrix {
        m11: a,
        m12: b,
        m21: c,
        m22: d,
        dx,
        dy,
    })
}

/// Offsets 0 to 108, each constant checked in order; the counts are compared by the caller.
pub(super) fn head(x: &[u8]) -> Result<Head, Dropped> {
    let mut c = Cursor { bytes: x, at: 0 };
    let version = c.u32()?;
    if version != VERSION_OCR && version != VERSION_PRINTER {
        return Err(dropped(Fault::Version, "version not 01010003 or 01000002"));
    }
    let constant = |v: u32, want: u32, detail| {
        if v == want {
            Ok(())
        } else {
            Err(dropped(Fault::Constant, detail))
        }
    };
    constant(c.u32()?, 64, "dword 1 is not 64")?;
    let _language = c.u32()?;
    constant(c.u32()?, 63, "dword 3 is not 63")?;
    // Bounds (16), rotation (32: not applied) and dpi (36: not used).
    c.take(7 * 4)?;
    let mut m = [0f32; 6];
    for v in &mut m {
        *v = c.f32()?;
    }
    let matrix = matrix(m)?;
    constant(c.u32()?, 40, "dword 17 is not 40")?;
    let chars = c.u32()?;
    let zero = |v: u32| constant(v, 0, "a zero dword of offset 68 is not 0");
    zero(c.u32()?)?;
    zero(c.u32()?)?;
    let words = c.u32()?;
    zero(c.u32()?)?;
    zero(c.u32()?)?;
    let lines = c.u32()?;
    Ok(Head {
        version,
        matrix,
        chars,
        words,
        lines,
    })
}

/// Whether 37681's counts are the text's (spec 0001 §3b): checked before any vector sized by them.
pub(super) fn counts_match(h: &Head, n: &TextCounts) -> bool {
    u64::from(h.words) == n.words && u64::from(h.lines) == n.lines && u64::from(h.chars) == n.chars
}

/// One box of a column, as stored: inclusive pixels of the page before the matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawBox {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    /// A width or height field of 0.
    empty: bool,
}

/// A box column of `n` boxes (MDI-FORMAT §4): n × (i16 gap, u16 width), then n × (i16 gap, u16
/// height); x0 = the previous box's x1 + gap (the first: from 0), x1 = x0 + width, y the same.
/// Arithmetic is i64 and saturates (it cannot pass 2^42 under the caps).
fn column<'a>(c: &mut Cursor<'a>, n: u64) -> Result<impl Iterator<Item = RawBox> + 'a, Dropped> {
    let xs = c.take_n(n, 4)?;
    let ys = c.take_n(n, 4)?;
    let (mut px, mut py) = (0i64, 0i64);
    Ok(xs.as_chunks::<4>().0.iter().zip(ys.as_chunks::<4>().0).map(
        move |(&[g0, g1, w0, w1], &[h0, h1, s0, s1])| {
            let (gx, w) = (i16::from_le_bytes([g0, g1]), u16::from_le_bytes([w0, w1]));
            let (gy, h) = (i16::from_le_bytes([h0, h1]), u16::from_le_bytes([s0, s1]));
            let x0 = px.saturating_add(i64::from(gx));
            px = x0.saturating_add(i64::from(w));
            let y0 = py.saturating_add(i64::from(gy));
            py = y0.saturating_add(i64::from(h));
            RawBox {
                x0,
                y0,
                x1: px,
                y1: py,
                empty: w == 0 || h == 0,
            }
        },
    ))
}

/// The boxes of a column of `n` in `bytes`, as x0, y0, x1, y1, for the tests.
#[cfg(test)]
pub(super) fn boxes(bytes: &[u8], n: u64) -> Result<Vec<[i64; 4]>, Dropped> {
    let mut c = Cursor { bytes, at: 0 };
    Ok(column(&mut c, n)?
        .map(|b| [b.x0, b.y0, b.x1, b.y1])
        .collect())
}

/// Left, top, right, bottom of boxes (`None`: no box).
type Bounds = Option<[i64; 4]>;

fn grow(b: Bounds, r: &RawBox) -> Bounds {
    Some(match b {
        None => [r.x0, r.y0, r.x1, r.y1],
        Some([a, b, c, d]) => [a.min(r.x0), b.min(r.y0), c.max(r.x1), d.max(r.y1)],
    })
}

/// Where a box lands on the page, before and after clipping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Landing {
    /// Wholly inside the page.
    Inside(Rect),
    /// Partly outside: the part on the page.
    Partly(Rect),
    /// Nothing of it on the page.
    Outside,
}

impl Landing {
    fn rect(self) -> Option<Rect> {
        match self {
            Landing::Inside(r) | Landing::Partly(r) => Some(r),
            Landing::Outside => None,
        }
    }
}

/// The box through the matrix and clipped to a page of `width` × `height` pixels. The box's pixels
/// x0..=x1 are the span \[x0, x1 + 1); its corners are turned and shifted *(Claude's call: the
/// matrix maps points, a pixel box its span)*.
fn place(b: &RawBox, m: &Matrix, width: u32, height: u32) -> Landing {
    let map = |x: i64, y: i64| {
        let tx = i64::from(m.m11)
            .saturating_mul(x)
            .saturating_add(i64::from(m.m21).saturating_mul(y))
            .saturating_add(i64::from(m.dx));
        let ty = i64::from(m.m12)
            .saturating_mul(x)
            .saturating_add(i64::from(m.m22).saturating_mul(y))
            .saturating_add(i64::from(m.dy));
        (tx, ty)
    };
    let (ax, ay) = map(b.x0, b.y0);
    let (bx, by) = map(b.x1.saturating_add(1), b.y1.saturating_add(1));
    let span = [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)];
    let x0 = span[0].max(0);
    let y0 = span[1].max(0);
    let x1 = span[2].min(i64::from(width));
    let y1 = span[3].min(i64::from(height));
    if x0 >= x1 || y0 >= y1 {
        return Landing::Outside;
    }
    // Each is now within 0 ..= the page's side, a u32.
    let (Ok(rx0), Ok(ry0), Ok(rx1), Ok(ry1)) = (
        u32::try_from(x0),
        u32::try_from(y0),
        u32::try_from(x1),
        u32::try_from(y1),
    ) else {
        return Landing::Outside;
    };
    let r = Rect {
        x0: rx0,
        y0: ry0,
        x1: rx1,
        y1: ry1,
    };
    if span == [x0, y0, x1, y1] {
        Landing::Inside(r)
    } else {
        Landing::Partly(r)
    }
}

/// The rest of the walk, from offset 108: fonts, zones, lines, words and the tail, each word of
/// `words` (37679's, in order, as many as the head's W) given its box. Returns the counts.
/// `zones` is K, the text's CR.
pub(super) fn join(
    x: &[u8],
    h: &Head,
    zones: u64,
    words: &mut [Word],
    width: u32,
    height: u32,
) -> Result<Counts, Dropped> {
    let mut c = Cursor { bytes: x, at: 108 };
    let w_count = u64::from(h.words);
    let c_count = u64::from(h.chars);
    // Fonts: u16 n; n × (u16 size, u32 0).
    let fonts = c.u16()?;
    let font_list = c.take_n(u64::from(fonts), 6)?;
    if font_list
        .as_chunks::<6>()
        .0
        .iter()
        .any(|&[_, _, a, b, d, e]| u32::from_le_bytes([a, b, d, e]) != 0)
    {
        return Err(dropped(Fault::Constant, "a font's zero dword is not 0"));
    }
    // K zone boxes, for their bounds only; K × u8, K × u32, K × u32: not judged (spec 0001 §3b
    // lists no fault of them; the second u32 is 1 on every measured page, MDI-FORMAT §4).
    let mut zone_bounds: Bounds = None;
    for b in column(&mut c, zones)? {
        zone_bounds = grow(zone_bounds, &b);
    }
    c.take_n(zones, 9)?;
    // L line boxes: each is set, provisionally, on its words (a line's words are one run of the
    // list): `Line` and its rect when it is not empty and on the page; `OwnEmpty` when it is
    // empty, off the page, or the word has no line box (after the last LF): no line box to take.
    // Every line box, an empty one too, counts in the bounds *(Claude's call: as the reference
    // `probes/text-positions/decode.py`; both readings agree on every measured page)*.
    let mut line_bounds: Bounds = None;
    let mut next = 0usize;
    for (i, b) in column(&mut c, u64::from(h.lines))?.enumerate() {
        line_bounds = grow(line_bounds, &b);
        let line = u32::try_from(i).unwrap_or(u32::MAX);
        let landing = if b.empty {
            None
        } else {
            place(&b, &h.matrix, width, height).rect()
        };
        let (prov, rect) = match landing {
            Some(r) => (Place::Line, r),
            None => (Place::OwnEmpty, Rect::default()),
        };
        for w in words.iter_mut().skip(next).take_while(|w| w.line == line) {
            w.place = prov;
            w.rect = rect;
            next = next.saturating_add(1);
        }
    }
    for w in words.iter_mut().skip(next) {
        w.place = Place::OwnEmpty;
    }
    // L × u32 0: not judged (spec 0001 §3b lists no fault of it).
    c.take_n(u64::from(h.lines), 4)?;
    if zone_bounds != line_bounds {
        return Err(dropped(Fault::Zones, "zone bounds unlike line bounds"));
    }
    // W word boxes, joined to the words in order. After the lines, a word's place is `Line` (its
    // line's box is on the page, in its rect) or `OwnEmpty` (no line box to take).
    let mut n = Counts::default();
    for (w, b) in words.iter_mut().zip(column(&mut c, w_count)?) {
        let own = place(&b, &h.matrix, width, height);
        if matches!(own, Landing::Partly(_)) {
            n.partly = n.partly.saturating_add(1);
        }
        let on_line = w.place == Place::Line;
        let (at, rect) = match (b.empty, on_line, own.rect()) {
            // Empty: its line's box, on the page.
            (true, true, _) => (Place::Line, w.rect),
            // Empty and no line box to take: its own.
            (true, false, Some(r)) => (Place::OwnEmpty, r),
            (false, _, Some(r)) => (Place::Own, r),
            // Wholly outside: its line's box.
            (false, true, None) => {
                n.outside = n.outside.saturating_add(1);
                n.moved = n.moved.saturating_add(1);
                (Place::Moved, w.rect)
            }
            // Wholly outside, or empty with no box on the page: nowhere to go.
            (_, false, None) => {
                n.outside = n.outside.saturating_add(1);
                (Place::Off, Rect::default())
            }
        };
        if b.empty {
            n.empty = n.empty.saturating_add(1);
        }
        w.place = at;
        w.rect = rect;
    }
    // W × u8 word confidence, C × u8 character confidence, C × u8 font index (not used).
    c.take(w_count)?;
    c.take_n(c_count, 2)?;
    tail(&mut c, h, fonts)?;
    Ok(n)
}

/// After the font indices: nothing for version 0x01000002 (*Claude's call*: bytes left are
/// `tail`); else the tail of MDI-FORMAT §4, its repeated n, font indices and W checked, ending in
/// 4 or 5 bytes.
fn tail(c: &mut Cursor<'_>, h: &Head, fonts: u16) -> Result<(), Dropped> {
    if h.version == VERSION_PRINTER {
        return if c.left() == 0 {
            Ok(())
        } else {
            Err(dropped(Fault::Tail, "bytes after version 01000002's end"))
        };
    }
    // Hyphenated words: u16 a, a × 8 u32 (the word is put whole in its first box).
    let a = c.u16()?;
    c.take_n(u64::from(a), 32)?;
    if c.u32()? != u32::from(fonts) {
        return Err(dropped(Fault::Tail, "the tail's font count is not n"));
    }
    for i in 0..fonts {
        if i > 0 && c.u16()? != i {
            return Err(dropped(Fault::Tail, "a font measure's index is wrong"));
        }
        c.take(28)?;
    }
    // Pictures, tables, cells.
    for each in [16, 32, 16] {
        let k = c.u16()?;
        c.take_n(u64::from(k), each)?;
    }
    if u32::from(c.u16()?) != h.words {
        return Err(dropped(Fault::Tail, "the tail's word count is not W"));
    }
    c.take_n(u64::from(h.words), 16)?;
    match c.left() {
        4 | 5 => Ok(()),
        _ => Err(dropped(
            Fault::Tail,
            "the tail does not end in 4 or 5 bytes",
        )),
    }
}

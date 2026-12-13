//! The record walk over an inflated EMF (MDI-FORMAT §2, §3, §5), the rules of
//! `probes/vector-decode/strict.py` in Rust. The walk goes by record size, needs no alignment, and
//! treats `nBytes` as the authority: one EMF from `HEADER` to `EOF`, nothing after it, every record
//! size at least 8 and inside the stream, or `not-emf`. Inside a record every fault makes it
//! unsupported, and the page's state (handles, saves, path bracket) moves only with a record that is
//! taken.

use super::Totals;
use super::record::{
    BitmapParts, Blt, ColorRef, Compressed, Dib, Embedded, ExtPen, Handle, Header, LogBrush,
    LogFont, LogPen, Point, Points16, PolyDraw16, PolyPolygon16, Record, Rect, Region, Size,
    SmallTextOut, StretchDiBits, TextOut, Unsupported, Why, Words, XForm, rect_of,
};
use crate::bytes;
use crate::limits;
use crate::refusal::{Code, Refusal};

/// The supported set (MDI-FORMAT §3): 63 types and record 123. `HEADER` (1) and `EOF` (14) are the
/// walk's own.
pub const SUPPORTED: &[u32] = &[
    1, 9, 10, 11, 12, 13, 14, 17, 18, 19, 20, 21, 22, 24, 25, 27, 28, 29, 30, 33, 34, 35, 36, 37,
    38, 39, 40, 42, 43, 48, 54, 58, 59, 60, 61, 62, 64, 67, 70, 75, 76, 77, 81, 82, 84, 85, 86, 87,
    88, 89, 91, 92, 93, 95, 98, 100, 106, 108, 109, 114, 115, 119, 123,
];

/// `" EMF"`, at offset 40 of the header.
const SIGNATURE: u32 = 0x464D_4520;
/// Points a path-building record is charged (spec 0001 §8 row "Vector records"): one for MOVETOEX
/// and for LINETO, five for RECTANGLE (four corners and the close), thirteen for ELLIPSE (four
/// Béziers).
const POINTS_OF_A_MOVE: u64 = 1;
/// Dash entries of a pen past which it is drawn solid (§8 row "Vector records", §3a).
const MAX_DASH_ENTRIES: u64 = 16;
const POINTS_OF_A_LINE: u64 = 1;
const POINTS_OF_A_RECTANGLE: u64 = 5;
const POINTS_OF_AN_ELLIPSE: u64 = 13;
/// The header's size at least: through the micrometres (MDI-FORMAT §2: present on every page).
const HEADER_MIN: u32 = 108;
/// The design vector's signature of a font record of 368 bytes and more.
const DESIGN_VECTOR: u32 = 0x0800_7664;
/// The options bits `[MS-EMF]` defines for text records.
const TEXT_OPTIONS: u32 = 0x13fd6;
/// Largest Dx value taken (`strict.py`).
const MAX_DX_VALUE: i32 = 100_000;
/// Largest size of a transform value taken (`strict.py`).
const MAX_XFORM_VALUE: f32 = 1e7;

/// A fault of a record: skipped with a reason, or the page refused.
enum Fault {
    Skip(Why),
    Refuse(Refusal),
}

impl From<Why> for Fault {
    fn from(w: Why) -> Fault {
        Fault::Skip(w)
    }
}

type Taken<T> = Result<T, Fault>;

/// Where the page's path bracket is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Path {
    None,
    Open,
    Closed,
}

/// The walk of one page's records. [`Records::next_record`] gives them in order.
pub struct Records<'r, 'a> {
    emf: &'a [u8],
    pos: u64,
    header: Header,
    totals: &'r mut Totals,
    done: bool,
    records: u64,
    points: u64,
    dx: u64,
    rects: u64,
    saves: u32,
    /// SAVEDCs past the cap not yet undone.
    skipped_saves: u32,
    path: Path,
    path_points: u64,
    live: Vec<bool>,
    live_count: u32,
}

impl std::fmt::Debug for Records<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Records")
            .field("header", &self.header)
            .field("pos", &self.pos)
            .field("records", &self.records)
            .finish_non_exhaustive()
    }
}

fn not_emf(detail: String) -> Refusal {
    Refusal::new(Code::NotEmf, detail)
}

/// `n` rounded up to a multiple of 4.
fn up4(n: u64) -> u64 {
    n.saturating_add(3) & !3
}

/// Checked reads of one record: a read outside it is a size fault.
#[derive(Clone, Copy)]
struct Rec<'a>(&'a [u8]);

impl<'a> Rec<'a> {
    fn len(self) -> u64 {
        self.0.len() as u64
    }
    fn u32(self, at: u64) -> Taken<u32> {
        bytes::u32_at(self.0, at).ok_or(Fault::Skip(Why::Size))
    }
    fn i32(self, at: u64) -> Taken<i32> {
        Ok(self.u32(at)? as i32)
    }
    fn u16(self, at: u64) -> Taken<u16> {
        bytes::u16_at(self.0, at).ok_or(Fault::Skip(Why::Size))
    }
    fn u8(self, at: u64) -> Taken<u8> {
        Ok(self.slice(at, 1)?.first().copied().unwrap_or_default())
    }
    fn f32(self, at: u64) -> Taken<f32> {
        Ok(f32::from_bits(self.u32(at)?))
    }
    fn slice(self, at: u64, len: u64) -> Taken<&'a [u8]> {
        bytes::slice(self.0, at, len).ok_or(Fault::Skip(Why::Size))
    }
    fn point(self, at: u64) -> Taken<Point> {
        Ok(Point {
            x: self.i32(at)?,
            y: self.i32(at + 4)?,
        })
    }
    fn size(self, at: u64) -> Taken<Size> {
        Ok(Size {
            cx: self.i32(at)?,
            cy: self.i32(at + 4)?,
        })
    }
    fn rect(self, at: u64) -> Taken<Rect> {
        Ok(rect_of(self.slice(at, 16)?))
    }
    fn xform(self, at: u64) -> Taken<XForm> {
        let mut m = [0f32; 6];
        for (i, v) in (0u64..).zip(m.iter_mut()) {
            *v = self.f32(at + 4 * i)?;
        }
        Ok(XForm { m })
    }
}

/// The record's size must be `want`.
fn exact(r: Rec<'_>, want: u64) -> Taken<()> {
    if r.len() == want {
        Ok(())
    } else {
        Err(Why::Size.into())
    }
}

/// The record's size must be at least `want`.
fn at_least(r: Rec<'_>, want: u64) -> Taken<()> {
    if r.len() >= want {
        Ok(())
    } else {
        Err(Why::Size.into())
    }
}

/// The value must be one of `ok`.
fn one_of(v: u32, ok: std::ops::RangeInclusive<u32>, field: &'static str) -> Taken<u32> {
    if ok.contains(&v) {
        Ok(v)
    } else {
        Err(Why::Value(field).into())
    }
}

/// A world transform's values: finite, at most 1e7 in size.
fn checked_xform(x: XForm) -> Taken<XForm> {
    if x.m
        .iter()
        .all(|v| v.is_finite() && v.abs() <= MAX_XFORM_VALUE)
    {
        Ok(x)
    } else {
        Err(Why::Value("transform").into())
    }
}

/// Whether a raster operation reads its source (`strict.py`).
fn rop_needs_source(rop: u32) -> bool {
    let r = (rop >> 16) & 0xff;
    ((r >> 2) & 0x33) != (r & 0x33)
}

/// The bitmap at `ob`, `cb` (info) and `oi`, `ci` (bits) of a record whose fixed part is `fixed`
/// bytes; `None` when the four are 0. Both parts in the record, the bits after the info and
/// ending the record (padded to 4); a 40-byte header of 1 plane and a known bit count; a usage of 0
/// to 2; a width of at least 1 and a height not 0, held to §8's caps; and, uncompressed, bits for
/// every row.
fn dib<'a>(
    r: Rec<'a>,
    fixed: u64,
    [ob, cb, oi, ci]: [u32; 4],
    usage: u32,
) -> Taken<Option<Dib<'a>>> {
    if ob == 0 && cb == 0 && oi == 0 && ci == 0 {
        return Ok(None);
    }
    let (ob, cb, oi, ci) = (u64::from(ob), u64::from(cb), u64::from(oi), u64::from(ci));
    if ob < fixed || cb < 40 || ob + cb > r.len() || oi < ob + cb || oi + ci > r.len() {
        return Err(Why::Size.into());
    }
    if up4(oi + ci) != r.len() {
        return Err(Why::Size.into());
    }
    if r.u32(ob)? != 40 {
        return Err(Why::Value("bitmap header size").into());
    }
    let (width, height) = (r.i32(ob + 4)?, r.i32(ob + 8)?);
    if r.u16(ob + 12)? != 1 {
        return Err(Why::Value("bitmap planes").into());
    }
    let bit_count = r.u16(ob + 14)?;
    if ![1, 4, 8, 16, 24, 32].contains(&bit_count) {
        return Err(Why::Value("bit count").into());
    }
    let compression = r.u32(ob + 16)?;
    let clr_used = r.u32(ob + 32)?;
    if usage > 2 {
        return Err(Why::Value("colour usage").into());
    }
    if width < 1 || height == 0 {
        return Err(Why::Value("bitmap size").into());
    }
    let (w, h) = (
        u64::from(width.unsigned_abs()),
        u64::from(height.unsigned_abs()),
    );
    let side = u64::from(limits::MAX_EMF_PICTURE_SIDE);
    if w > side || h > side {
        return Err(Why::Limit("picture side").into());
    }
    let decoded = match bit_count {
        1 => w.div_ceil(8) * h,
        32 => w * h * 4,
        _ => w * h * 3,
    };
    if decoded > limits::MAX_EMF_PICTURE_BYTES {
        return Err(Why::Limit("picture bytes").into());
    }
    if compression == 0 || compression == 3 {
        let stride = (w * u64::from(bit_count)).div_ceil(32) * 4;
        if ci < stride * h {
            return Err(Why::Size.into());
        }
    }
    Ok(Some(Dib {
        width,
        height,
        bit_count,
        compression,
        clr_used,
        table: r.slice(ob + 40, cb - 40)?,
        bits: r.slice(oi, ci)?,
    }))
}

/// The four bitmap words at `at`.
fn bitmap_words(r: Rec<'_>, at: u64) -> Taken<[u32; 4]> {
    Ok([r.u32(at)?, r.u32(at + 4)?, r.u32(at + 8)?, r.u32(at + 12)?])
}

/// `STRETCHDIBITS`' fields, 80 bytes, without its bitmap; and its four bitmap words.
fn stretch_dibits_fields(r: Rec<'_>) -> Taken<(StretchDiBits<'static>, [u32; 4])> {
    Ok((
        StretchDiBits {
            bounds: r.rect(8)?,
            dest: r.point(24)?,
            src: r.point(32)?,
            src_size: r.size(40)?,
            usage: r.u32(64)?,
            rop: r.u32(68)?,
            dest_size: r.size(72)?,
            dib: None,
        },
        bitmap_words(r, 48)?,
    ))
}

/// `BITBLT`'s (100 bytes) or `STRETCHBLT`'s and `ALPHABLEND`'s (108) fields, without the bitmap;
/// and the four bitmap words.
fn blt_fields(r: Rec<'_>, with_src_size: bool) -> Taken<(Blt<'static>, [u32; 4])> {
    let dest_size = r.size(32)?;
    Ok((
        Blt {
            bounds: r.rect(8)?,
            dest: r.point(24)?,
            dest_size,
            rop: r.u32(40)?,
            src: r.point(44)?,
            xform_src: r.xform(52)?,
            bk_color_src: ColorRef(r.u32(76)?),
            usage: r.u32(80)?,
            src_size: if with_src_size {
                r.size(100)?
            } else {
                dest_size
            },
            dib: None,
        },
        bitmap_words(r, 84)?,
    ))
}

/// The source must be there exactly when the operation reads one, and a record without one has its
/// fixed size.
fn source_agrees(r: Rec<'_>, fixed: u64, has: bool, needs: bool) -> Taken<()> {
    if !has && r.len() != fixed {
        return Err(Why::Size.into());
    }
    if has != needs {
        return Err(Why::Value("raster operation").into());
    }
    Ok(())
}

/// `POLYDRAW16`'s types: a move, a line, or three curve points (the first two without close); a
/// move never closes.
fn polydraw_types(t: &[u8]) -> Taken<()> {
    let bad = || Fault::Skip(Why::Value("point type"));
    let mut i = 0;
    while let Some(&b) = t.get(i) {
        let a = b & 6;
        if b & !7 != 0 || a == 0 {
            return Err(bad());
        }
        if a == 4 {
            let group = t.get(i..i + 3).ok_or_else(bad)?;
            let firsts = group.get(..2).unwrap_or_default();
            if group.iter().any(|x| x & 6 != 4) || firsts.iter().any(|x| x & 1 != 0) {
                return Err(bad());
            }
            i += 3;
        } else {
            if a == 6 && b & 1 != 0 {
                return Err(bad());
            }
            i += 1;
        }
    }
    Ok(())
}

impl<'r, 'a> Records<'r, 'a> {
    /// Checks the header (MDI-FORMAT §2) and starts the walk after it.
    pub(crate) fn new(emf: &'a [u8], totals: &'r mut Totals) -> Result<Records<'r, 'a>, Refusal> {
        let len = emf.len() as u64;
        let word = |at: u64| bytes::u32_at(emf, at);
        let (Some(kind), Some(size)) = (word(0), word(4)) else {
            return Err(not_emf(format!("stream of {len} bytes, no header")));
        };
        if kind != 1 {
            return Err(not_emf(format!("first record type {kind}, not HEADER")));
        }
        if size < HEADER_MIN || u64::from(size) > len || size % 4 != 0 {
            return Err(not_emf(format!(
                "header size {size} in a stream of {len} bytes"
            )));
        }
        let r = Rec(emf.get(..size as usize).unwrap_or_default());
        let get = |at: u64| r.u32(at).unwrap_or_default();
        let signature = get(40);
        if signature != SIGNATURE {
            return Err(not_emf(format!("signature {signature:#010x}")));
        }
        let n_bytes = get(48);
        if u64::from(n_bytes) != len {
            return Err(not_emf(format!(
                "nBytes {n_bytes}, the stream is {len} bytes"
            )));
        }
        // `strict.py`: the description's offset is checked even when it is empty (under 108, or past
        // the header); the pixel format's only when there is one.
        for (what, n, off, unit, always) in [
            ("description", get(60), get(64), 2, true),
            ("pixel format", get(88), get(92), 1, false),
        ] {
            let end = u64::from(off) + u64::from(n) * unit;
            if (always || n > 0) && (off < HEADER_MIN || end > u64::from(size)) {
                return Err(not_emf(format!(
                    "header {what} of {n} at {off}, header of {size} bytes"
                )));
            }
        }
        let header = Header {
            bounds: r.rect(8).unwrap_or_default(),
            frame: r.rect(24).unwrap_or_default(),
            version: get(44),
            bytes: n_bytes,
            records_claimed: get(52),
            handles: r.u16(56).unwrap_or_default(),
            palette_entries: get(68),
            device: r.size(72).unwrap_or_default(),
            millimeters: r.size(80).unwrap_or_default(),
            pixel_format: get(88) > 0,
            micrometers: r.size(100).unwrap_or_default(),
        };
        let mut walk = Records {
            emf,
            pos: u64::from(size),
            header,
            totals,
            done: false,
            records: 0,
            points: 0,
            dx: 0,
            rects: 0,
            saves: 0,
            skipped_saves: 0,
            path: Path::None,
            path_points: 0,
            live: vec![false; usize::from(header.handles)],
            live_count: 0,
        };
        walk.count_record()?;
        Ok(walk)
    }

    /// The page's EMF header.
    #[must_use]
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// The EMF walked: the records' bitmaps lie in it.
    #[must_use]
    pub fn emf(&self) -> &'a [u8] {
        self.emf
    }

    /// Records walked so far, the header and skipped ones included.
    #[must_use]
    pub fn walked(&self) -> u64 {
        self.records
    }

    /// The next record, `None` after `EOF`.
    ///
    /// # Errors
    ///
    /// `not-emf` when the stream ends without `EOF`, a record size is under 8 or leaves the stream,
    /// a second `HEADER` comes, `EOF` is not 20 bytes with no palette, or anything follows it;
    /// `too-large` past a total of §8 (the records of a page or the file, the points of the file).
    /// Past a page's points, Dx units or region boxes the record is unsupported, not a refusal.
    /// After an error the walk gives `None`.
    pub fn next_record(&mut self) -> Result<Option<Record<'a>>, Refusal> {
        if self.done {
            return Ok(None);
        }
        let out = self.step();
        if !matches!(out, Ok(Some(_))) {
            self.done = true;
        }
        out
    }

    fn step(&mut self) -> Result<Option<Record<'a>>, Refusal> {
        let (len, pos) = (self.emf.len() as u64, self.pos);
        if pos == len {
            return Err(not_emf(format!("no EOF in {len} bytes")));
        }
        let (Some(kind), Some(size)) = (
            bytes::u32_at(self.emf, pos),
            bytes::u32_at(self.emf, pos + 4),
        ) else {
            return Err(not_emf(format!(
                "{} bytes at {pos}, under a record",
                len - pos
            )));
        };
        let Some(r) = bytes::slice(self.emf, pos, u64::from(size)).filter(|_| size >= 8) else {
            return Err(not_emf(format!(
                "record type {kind} at {pos}: size {size} in {len} bytes"
            )));
        };
        self.count_record()?;
        self.pos = pos + u64::from(size);
        match kind {
            1 => Err(not_emf(format!("second HEADER at {pos}"))),
            14 => {
                let r = Rec(r);
                let (n_pal, last) = (r.u32(8).ok(), r.u32(16).ok());
                if size != 20 || n_pal != Some(0) || last != Some(20) {
                    return Err(not_emf(format!(
                        "EOF at {pos}: size {size}, palette entries {}",
                        n_pal.unwrap_or_default()
                    )));
                }
                if self.pos != len {
                    return Err(not_emf(format!("{} bytes after EOF", len - self.pos)));
                }
                Ok(None)
            }
            _ => match self.record(kind, Rec(r)) {
                Ok(rec) => Ok(Some(rec)),
                Err(Fault::Skip(why)) => Ok(Some(Record::Unsupported(Unsupported {
                    kind,
                    size,
                    offset: pos,
                    why,
                }))),
                Err(Fault::Refuse(refusal)) => Err(refusal),
            },
        }
    }

    /// One more record of the page and of the file.
    fn count_record(&mut self) -> Result<(), Refusal> {
        self.records += 1;
        if self.records > limits::MAX_EMF_RECORDS {
            return Err(Refusal::new(
                Code::TooLarge,
                format!("EMF records of a page over {}", limits::MAX_EMF_RECORDS),
            ));
        }
        self.totals.records += 1;
        if self.totals.records > limits::MAX_FILE_EMF_RECORDS {
            return Err(Refusal::new(
                Code::TooLarge,
                format!(
                    "EMF records of the file over {}",
                    limits::MAX_FILE_EMF_RECORDS
                ),
            ));
        }
        Ok(())
    }

    /// Charges `n` points of one record: past one record's, the open path's or the page's cap it is
    /// skipped (§8: a limit on one), past the file's total the file is refused.
    fn charge_points(&mut self, n: u64) -> Taken<()> {
        if n > limits::MAX_RECORD_POINTS {
            return Err(Why::Limit("points of a record").into());
        }
        let in_path = self.path == Path::Open;
        if in_path && self.path_points + n > limits::MAX_RECORD_POINTS {
            return Err(Why::Limit("points of a path").into());
        }
        let page = self.points + n;
        if page > limits::MAX_PAGE_POINTS {
            return Err(Why::Limit("points of a page").into());
        }
        let file = self.totals.points + n;
        if file > limits::MAX_FILE_POINTS {
            return Err(Fault::Refuse(Refusal::new(
                Code::TooLarge,
                format!("EMF points of the file over {}", limits::MAX_FILE_POINTS),
            )));
        }
        self.points = page;
        self.totals.points = file;
        if in_path {
            self.path_points += n;
        }
        Ok(())
    }

    /// Text inside an open bracket joins the path: at least its unit count in points (the glyph
    /// points are charged by the drawing branch at each draw). Outside a bracket nothing is charged.
    fn charge_text_in_path(&mut self, units: u64) -> Taken<()> {
        if self.path == Path::Open {
            self.charge_points(units)?;
        }
        Ok(())
    }

    /// Charges `n` Dx units of one text record.
    fn charge_dx(&mut self, n: u64) -> Taken<()> {
        if n > limits::MAX_RECORD_DX {
            return Err(Why::Limit("Dx units of a record").into());
        }
        let page = self.dx + n;
        if page > limits::MAX_PAGE_DX {
            return Err(Why::Limit("Dx units of a page").into());
        }
        self.dx = page;
        Ok(())
    }

    /// Charges `n` boxes of one region.
    fn charge_rects(&mut self, n: u64) -> Taken<()> {
        if n > limits::MAX_REGION_RECTS {
            return Err(Why::Limit("rects of a region").into());
        }
        let page = self.rects + n;
        if page > limits::MAX_PAGE_REGION_RECTS {
            return Err(Why::Limit("region rects of a page").into());
        }
        self.rects = page;
        Ok(())
    }

    /// An object is made at `handle`: inside the table, not 0, not live, under the cap. Marks it live.
    fn create(&mut self, handle: u32) -> Taken<u32> {
        if handle == 0 {
            return Err(Why::Handle.into());
        }
        if self.live_count >= limits::MAX_LIVE_OBJECTS {
            return Err(Why::Limit("objects").into());
        }
        match self.live.get_mut(handle as usize) {
            Some(slot) if !*slot => {
                *slot = true;
                self.live_count += 1;
                Ok(handle)
            }
            _ => Err(Why::Handle.into()),
        }
    }

    fn is_live(&self, handle: u32) -> bool {
        handle != 0 && self.live.get(handle as usize).copied().unwrap_or(false)
    }

    /// The typed record of `kind`, its checks, and the state it moves.
    fn record(&mut self, kind: u32, r: Rec<'a>) -> Taken<Record<'a>> {
        if !SUPPORTED.contains(&kind) {
            return Err(Why::Type.into());
        }
        if kind != 123 && !r.len().is_multiple_of(4) {
            return Err(Why::Size.into());
        }
        let fixed = |want: u64| exact(r, want);
        Ok(match kind {
            9 | 10 | 11 | 12 | 13 | 27 | 54 => {
                fixed(16)?;
                match kind {
                    9 => Record::SetWindowExtEx(r.size(8)?),
                    10 => Record::SetWindowOrgEx(r.point(8)?),
                    11 => Record::SetViewportExtEx(r.size(8)?),
                    12 => Record::SetViewportOrgEx(r.point(8)?),
                    13 => Record::SetBrushOrgEx(r.point(8)?),
                    27 => {
                        let p = r.point(8)?;
                        self.charge_points(POINTS_OF_A_MOVE)?;
                        Record::MoveToEx(p)
                    }
                    _ => {
                        let p = r.point(8)?;
                        self.charge_points(POINTS_OF_A_LINE)?;
                        Record::LineTo(p)
                    }
                }
            }
            17 | 18 | 19 | 20 | 21 | 22 | 24 | 25 | 48 | 58 | 98 | 100 | 115 => {
                fixed(12)?;
                let v = r.u32(8)?;
                match kind {
                    17 => Record::SetMapMode(one_of(v, 1..=8, "map mode")?),
                    18 => Record::SetBkMode(one_of(v, 1..=2, "background mode")?),
                    19 => Record::SetPolyFillMode(one_of(v, 1..=2, "fill mode")?),
                    20 => Record::SetRop2(one_of(v, 1..=16, "ROP2")?),
                    21 => Record::SetStretchBltMode(one_of(v, 1..=4, "stretch mode")?),
                    22 => Record::SetTextAlign(v),
                    24 => Record::SetTextColor(ColorRef(v)),
                    25 => Record::SetBkColor(ColorRef(v)),
                    48 => Record::SelectPalette(v),
                    58 => Record::SetMiterLimit(v),
                    98 => Record::SetIcmMode(one_of(v, 1..=4, "ICM mode")?),
                    100 => Record::SetColorSpace(v),
                    _ => Record::SetLayout(v),
                }
            }
            28 | 33 | 59 | 60 | 61 => {
                fixed(8)?;
                match kind {
                    28 => Record::SetMetaRgn,
                    33 => {
                        // Past the cap it is unsupported and counted, so the RESTOREDC that
                        // undoes it stays paired (spec 0001 §8, "Vector records").
                        if self.saves >= limits::MAX_SAVES {
                            self.skipped_saves = self.skipped_saves.saturating_add(1);
                            return Err(Why::Saves.into());
                        }
                        self.saves += 1;
                        Record::SaveDc
                    }
                    59 => {
                        if self.path == Path::Open {
                            return Err(Why::Path.into());
                        }
                        self.path = Path::Open;
                        self.path_points = 0;
                        Record::BeginPath
                    }
                    60 => {
                        if self.path != Path::Open {
                            return Err(Why::Path.into());
                        }
                        self.path = Path::Closed;
                        Record::EndPath
                    }
                    _ => Record::CloseFigure,
                }
            }
            29 | 30 | 42 | 43 | 62 | 64 => {
                fixed(24)?;
                let b = r.rect(8)?;
                match kind {
                    29 => Record::ExcludeClipRect(b),
                    30 => Record::IntersectClipRect(b),
                    42 => {
                        self.charge_points(POINTS_OF_AN_ELLIPSE)?;
                        Record::Ellipse(b)
                    }
                    43 => {
                        self.charge_points(POINTS_OF_A_RECTANGLE)?;
                        Record::Rectangle(b)
                    }
                    _ => {
                        self.use_path()?;
                        if kind == 62 {
                            Record::FillPath(b)
                        } else {
                            Record::StrokePath(b)
                        }
                    }
                }
            }
            34 => {
                fixed(12)?;
                let rel = i64::from(r.i32(8)?);
                if rel >= 0 || -rel > i64::from(self.saves) + i64::from(self.skipped_saves) {
                    return Err(Why::Saves.into());
                }
                if self.path == Path::Open {
                    return Err(Why::Path.into());
                }
                // The skipped saves are undone first.
                let n = u32::try_from(-rel).unwrap_or_default();
                let spent = n.min(self.skipped_saves);
                self.skipped_saves -= spent;
                self.saves -= n - spent;
                Record::RestoreDc(rel as i32)
            }
            35 => {
                fixed(32)?;
                Record::SetWorldTransform(checked_xform(r.xform(8)?)?)
            }
            36 => {
                fixed(36)?;
                let x = checked_xform(r.xform(8)?)?;
                Record::ModifyWorldTransform(x, one_of(r.u32(32)?, 1..=4, "transform mode")?)
            }
            37 => {
                fixed(12)?;
                let h = r.u32(8)?;
                if h & 0x8000_0000 != 0 {
                    let n = h & 0x7fff_ffff;
                    if n > 19 || n == 9 {
                        return Err(Why::Value("stock object").into());
                    }
                    Record::SelectObject(Handle::Stock(n))
                } else if self.is_live(h) {
                    Record::SelectObject(Handle::Object(h))
                } else {
                    return Err(Why::Handle.into());
                }
            }
            38 => {
                fixed(28)?;
                let style = r.u32(12)?;
                if style & !0xf != 0 || style & 0xf > 8 {
                    return Err(Why::Value("pen style").into());
                }
                let pen = LogPen {
                    style,
                    width: r.i32(16)?,
                    color: ColorRef(r.u32(24)?),
                };
                Record::CreatePen(self.create(r.u32(8)?)?, pen)
            }
            39 => {
                fixed(24)?;
                let brush = LogBrush {
                    style: one_of(r.u32(12)?, 0..=2, "brush style")?,
                    color: ColorRef(r.u32(16)?),
                    hatch: r.u32(20)?,
                };
                Record::CreateBrushIndirect(self.create(r.u32(8)?)?, brush)
            }
            40 => {
                fixed(12)?;
                let h = r.u32(8)?;
                if !self.is_live(h) {
                    return Err(Why::Handle.into());
                }
                if let Some(slot) = self.live.get_mut(h as usize) {
                    *slot = false;
                }
                self.live_count = self.live_count.saturating_sub(1);
                Record::DeleteObject(h)
            }
            67 => {
                fixed(12)?;
                let mode = one_of(r.u32(8)?, 1..=5, "clip mode")?;
                self.use_path()?;
                Record::SelectClipPath(mode)
            }
            70 => {
                at_least(r, 12)?;
                let n = u64::from(r.u32(8)?);
                fixed(up4(12 + n))?;
                Record::Comment(r.slice(12, n)?)
            }
            75 => self.ext_select_clip_rgn(r)?,
            76 | 77 | 114 => {
                let fixed_len = if kind == 76 { 100 } else { 108 };
                at_least(r, fixed_len)?;
                let (mut blt, words) = blt_fields(r, kind != 76)?;
                if words[1] == 0 {
                    blt.usage = 0;
                }
                blt.dib = dib(r, fixed_len, words, blt.usage)?;
                let needs = kind == 114 || rop_needs_source(blt.rop);
                source_agrees(r, fixed_len, blt.dib.is_some(), needs)?;
                match kind {
                    76 => Record::BitBlt(blt),
                    77 => Record::StretchBlt(blt),
                    _ => Record::AlphaBlend(blt),
                }
            }
            81 => {
                at_least(r, 80)?;
                let (mut s, words) = stretch_dibits_fields(r)?;
                s.dib = dib(r, 80, words, s.usage)?;
                source_agrees(r, 80, s.dib.is_some(), rop_needs_source(s.rop))?;
                Record::StretchDiBits(s)
            }
            82 => {
                let size = r.len();
                if size != 332 && size < 368 {
                    return Err(Why::Size.into());
                }
                if size >= 368 {
                    let axes = r.u32(364)?;
                    if r.u32(360)? != DESIGN_VECTOR || axes > 16 {
                        return Err(Why::Value("design vector").into());
                    }
                    fixed(368 + 4 * u64::from(axes))?;
                }
                let face = r.slice(40, 64)?;
                if !face.as_chunks::<2>().0.contains(&[0, 0]) {
                    return Err(Why::Value("face name").into());
                }
                let font = LogFont {
                    height: r.i32(12)?,
                    width: r.i32(16)?,
                    escapement: r.i32(20)?,
                    orientation: r.i32(24)?,
                    weight: r.i32(28)?,
                    italic: r.u8(32)?,
                    underline: r.u8(33)?,
                    strike_out: r.u8(34)?,
                    charset: r.u8(35)?,
                    out_precision: r.u8(36)?,
                    clip_precision: r.u8(37)?,
                    quality: r.u8(38)?,
                    pitch_and_family: r.u8(39)?,
                    face,
                };
                Record::ExtCreateFontIndirectW(self.create(r.u32(8)?)?, font)
            }
            84 => Record::ExtTextOutW(self.ext_text_out(r)?),
            85..=89 => {
                at_least(r, 28)?;
                let n = u64::from(r.u32(24)?);
                fixed(28 + 4 * n)?;
                let count_ok = n > 0
                    && match kind {
                        85 => n % 3 == 1,
                        88 => n % 3 == 0,
                        _ => true,
                    };
                if !count_ok {
                    return Err(Why::Value("point count").into());
                }
                let b = r.rect(8)?;
                let p = Points16(r.slice(28, 4 * n)?);
                self.charge_points(n)?;
                match kind {
                    85 => Record::PolyBezier16(b, p),
                    86 => Record::Polygon16(b, p),
                    87 => Record::Polyline16(b, p),
                    88 => Record::PolyBezierTo16(b, p),
                    _ => Record::PolylineTo16(b, p),
                }
            }
            91 => {
                at_least(r, 32)?;
                let (polygons, n) = (u64::from(r.u32(24)?), u64::from(r.u32(28)?));
                fixed(32 + 4 * polygons + 4 * n)?;
                let counts = Words(r.slice(32, 4 * polygons)?);
                if counts.iter().map(u64::from).sum::<u64>() != n {
                    return Err(Why::Size.into());
                }
                let points = Points16(r.slice(32 + 4 * polygons, 4 * n)?);
                self.charge_points(n)?;
                Record::PolyPolygon16(PolyPolygon16 {
                    bounds: r.rect(8)?,
                    counts,
                    points,
                })
            }
            92 => {
                at_least(r, 28)?;
                let n = u64::from(r.u32(24)?);
                fixed(28 + 4 * n + up4(n))?;
                if n == 0 {
                    return Err(Why::Value("point count").into());
                }
                let types = r.slice(28 + 4 * n, n)?;
                polydraw_types(types)?;
                let points = Points16(r.slice(28, 4 * n)?);
                self.charge_points(n)?;
                Record::PolyDraw16(PolyDraw16 {
                    bounds: r.rect(8)?,
                    points,
                    types,
                })
            }
            93 => {
                at_least(r, 32)?;
                let usage = r.u32(12)?;
                let cell = dib(r, 32, bitmap_words(r, 16)?, usage)?.ok_or(Why::Size)?;
                if cell.bit_count != 1 {
                    return Err(Why::Value("pattern bit count").into());
                }
                let side = limits::MAX_PATTERN_CELL_SIDE;
                if cell.width.unsigned_abs() > side || cell.height.unsigned_abs() > side {
                    return Err(Why::Limit("pattern cell").into());
                }
                Record::CreateMonoBrush(self.create(r.u32(8)?)?, usage, cell)
            }
            95 => self.ext_create_pen(r)?,
            106 => {
                at_least(r, 16)?;
                let n = u64::from(r.u32(12)?);
                fixed(up4(16 + n))?;
                Record::ExtEscape(r.u32(8)?, r.slice(16, n)?)
            }
            108 => Record::SmallTextOut(self.small_text_out(r)?),
            109 => {
                fixed(16)?;
                Record::ForceUfiMapping(r.u32(8)?, r.u32(12)?)
            }
            119 => {
                at_least(r, 12)?;
                let n = r.u32(8)?;
                let body = 12 + 8 * u64::from(n);
                if r.len() != body && r.len() != body + 8 {
                    return Err(Why::Size.into());
                }
                Record::SetLinkedUfis(n)
            }
            123 => Record::Compressed(compressed(r)?),
            _ => return Err(Why::Type.into()),
        })
    }

    /// A use of the path (FILLPATH, STROKEPATH, SELECTCLIPPATH): it must be closed; it is used up.
    fn use_path(&mut self) -> Taken<()> {
        if self.path != Path::Closed {
            return Err(Why::Path.into());
        }
        self.path = Path::None;
        Ok(())
    }

    fn ext_select_clip_rgn(&mut self, r: Rec<'a>) -> Taken<Record<'a>> {
        at_least(r, 16)?;
        let data = u64::from(r.u32(8)?);
        exact(r, up4(16 + data))?;
        let mode = one_of(r.u32(12)?, 1..=5, "region mode")?;
        if data == 0 {
            if mode != 5 {
                return Err(Why::Value("region mode").into());
            }
            return Ok(Record::ExtSelectClipRgn(mode, None));
        }
        let (head, kind, n, size) = (r.u32(16)?, r.u32(20)?, r.u32(24)?, r.u32(28)?);
        let n64 = u64::from(n);
        if head != 32
            || kind != 1
            || 32 + 16 * n64 != data
            || (size != 0 && u64::from(size) != 16 * n64)
        {
            return Err(Why::Size.into());
        }
        let region = Region {
            bound: r.rect(32)?,
            rects: r.slice(48, 16 * n64)?,
        };
        self.charge_rects(n64)?;
        Ok(Record::ExtSelectClipRgn(mode, Some(region)))
    }

    fn ext_create_pen(&mut self, r: Rec<'a>) -> Taken<Record<'a>> {
        at_least(r, 56)?;
        let n = u64::from(r.u32(48)?);
        exact(r, 56 + 4 * n)?;
        let style = r.u32(28)?;
        let ok = style & !0x1f_ffff == 0
            && style & 0xf <= 8
            && matches!(style & 0xf00, 0 | 0x100 | 0x200)
            && matches!(style & 0xf000, 0 | 0x1000 | 0x2000);
        if !ok {
            return Err(Why::Value("pen style").into());
        }
        let [ob, cb, oi, ci] = bitmap_words(r, 12)?;
        // A part of size 0 is no part, whatever its offset (Windows writes the end of the record
        // there). A part with a size lies at or past the dashes and inside the record, the info at
        // least a 40-byte header.
        let fixed = 56 + 4 * n;
        for (off, len, least) in [(ob, cb, 40), (oi, ci, 0)] {
            if len != 0
                && (u64::from(off) < fixed
                    || u64::from(off) + u64::from(len) > r.len()
                    || len < least)
            {
                return Err(Why::Size.into());
            }
        }
        let pen = ExtPen {
            style,
            width: r.u32(32)?,
            brush_style: r.u32(36)?,
            color: ColorRef(r.u32(40)?),
            hatch: r.u32(44)?,
            dashes: Words(r.slice(52, 4 * n)?),
            bitmap: cb != 0 || ci != 0,
            bitmap_parts: BitmapParts {
                off_info: ob,
                info_bytes: cb,
                off_bits: oi,
                bits_bytes: ci,
            },
            solid_dash: n > MAX_DASH_ENTRIES,
        };
        Ok(Record::ExtCreatePen(self.create(r.u32(8)?)?, pen))
    }

    fn ext_text_out(&mut self, r: Rec<'a>) -> Taken<TextOut<'a>> {
        at_least(r, 76)?;
        let graphics_mode = one_of(r.u32(24)?, 1..=2, "graphics mode")?;
        let (n, off_string, options, off_dx) = (
            u64::from(r.u32(44)?),
            u64::from(r.u32(48)?),
            r.u32(52)?,
            u64::from(r.u32(72)?),
        );
        if off_string < 76 || off_string + 2 * n > r.len() {
            return Err(Why::Size.into());
        }
        if options & !TEXT_OPTIONS != 0 {
            return Err(Why::Value("text options").into());
        }
        let units = if options & 0x2000 != 0 { 2 * n } else { n };
        let dx = if off_dx == 0 {
            &[][..]
        } else {
            if off_dx < 76 || off_dx % 4 != 0 || off_dx + 4 * units > r.len() {
                return Err(Why::Size.into());
            }
            r.slice(off_dx, 4 * units)?
        };
        let text = TextOut {
            bounds: r.rect(8)?,
            graphics_mode,
            ex_scale: r.f32(28)?,
            ey_scale: r.f32(32)?,
            reference: r.point(36)?,
            options,
            rectangle: r.rect(56)?,
            string: r.slice(off_string, 2 * n)?,
            dx,
        };
        if text.dx().any(|d| d > MAX_DX_VALUE) {
            return Err(Why::Value("Dx").into());
        }
        let dx_before = self.dx;
        if off_dx != 0 {
            self.charge_dx(units)?;
        }
        // The last step: a skipped record moves nothing, so the Dx charge is taken back.
        if let Err(e) = self.charge_text_in_path(n) {
            self.dx = dx_before;
            return Err(e);
        }
        Ok(text)
    }

    fn small_text_out(&mut self, r: Rec<'a>) -> Taken<SmallTextOut<'a>> {
        at_least(r, 36)?;
        let (n, options) = (u64::from(r.u32(16)?), r.u32(20)?);
        let graphics_mode = one_of(r.u32(24)?, 1..=2, "graphics mode")?;
        if options & !TEXT_OPTIONS != 0 {
            return Err(Why::Value("text options").into());
        }
        let has_box = options & 0x100 == 0;
        let at = if has_box { 52 } else { 36 };
        let width = if options & 0x200 != 0 { 1 } else { 2 };
        exact(r, up4(at + width * n))?;
        self.charge_text_in_path(n)?;
        Ok(SmallTextOut {
            reference: r.point(8)?,
            options,
            graphics_mode,
            ex_scale: r.f32(28)?,
            ey_scale: r.f32(32)?,
            bounds: if has_box { Some(r.rect(36)?) } else { None },
            string: r.slice(at, width * n)?,
        })
    }
}

/// Record 123 (MDI-FORMAT §3.3, `probes/vector-decode/rec123.py`): the 32-byte head (embedded type
/// 81 with a fixed part of 80 bytes or 77 with 108, then 2, 32, the payload at 32 + that part,
/// the record exactly the head, the part and the payload); the embedded record of that type, its
/// size and bitmap offsets the original's (a bitmap header of 40 bytes right after the part);
/// a payload of at least one byte.
fn compressed(r: Rec<'_>) -> Taken<Compressed<'_>> {
    at_least(r, 32)?;
    let (kind, two, head, part, at, len) = (
        r.u32(8)?,
        r.u32(12)?,
        r.u32(16)?,
        r.u32(20)?,
        r.u32(24)?,
        r.u32(28)?,
    );
    if !matches!((kind, part), (81, 80) | (77, 108)) {
        return Err(Why::Value("embedded type").into());
    }
    if two != 2 || head != 32 {
        return Err(Why::Value("record 123 head").into());
    }
    if at != 32 + part || u64::from(at) + u64::from(len) != r.len() || len == 0 {
        return Err(Why::Size.into());
    }
    let m = Rec(r.slice(32, u64::from(part))?);
    if m.u32(0)? != kind {
        return Err(Why::Value("embedded type").into());
    }
    let (embedded, words) = if kind == 81 {
        let (s, w) = stretch_dibits_fields(m)?;
        (Embedded::StretchDiBits(s), w)
    } else {
        let (b, w) = blt_fields(m, true)?;
        (Embedded::StretchBlt(b), w)
    };
    let [ob, cb, oi, cb_bits] = words;
    let size = u64::from(m.u32(4)?);
    if size != u64::from(part) + 40 + u64::from(cb_bits) || (ob, cb, oi) != (part, 40, part + 40) {
        return Err(Why::Size.into());
    }
    Ok(Compressed {
        embedded,
        cb_bits,
        payload: r.slice(u64::from(at), u64::from(len))?,
    })
}

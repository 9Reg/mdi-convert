//! The typed records of the supported set (MDI-FORMAT §3: 63 types and record 123). Layouts are
//! `[MS-EMF]`'s (S64); offsets below are from the record's first byte. A record's variable parts
//! are slices of the page, read by the accessors; every slice was checked to lie in its record.

use crate::bytes;

/// A point, `PointL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    /// Across.
    pub x: i32,
    /// Down.
    pub y: i32,
}

/// A size, `SizeL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size {
    /// Across.
    pub cx: i32,
    /// Down.
    pub cy: i32,
}

/// A box, `RectL`: as stored, not ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge.
    pub right: i32,
    /// Bottom edge.
    pub bottom: i32,
}

/// A `COLORREF` as stored: red in the low byte, then green, blue, and a high byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColorRef(pub u32);

/// A world transform, `XForm`: x' = m11 x + m21 y + dx, y' = m12 x + m22 y + dy. In
/// `SETWORLDTRANSFORM` and `MODIFYWORLDTRANSFORM` every value is finite and at most 1e7 in size (as
/// `probes/vector-decode/strict.py` reads it); a picture record's source transform is as stored.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct XForm {
    /// The six values in their stored order: m11, m12, m21, m22, dx, dy.
    pub m: [f32; 6],
}

/// What `SELECTOBJECT` names: a stock object (its number, one of those `[MS-EMF]` names) or a
/// live object of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// A stock object: 0 to 19, not 9.
    Stock(u32),
    /// An index of the page's object table, live when selected.
    Object(u32),
}

/// The EMF header (record 1), as MDI-FORMAT §2 lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Bounds, device units.
    pub bounds: Rect,
    /// Frame, 0.01 mm.
    pub frame: Rect,
    /// Version (0x10000 on the share).
    pub version: u32,
    /// `nBytes`: the stream's length (checked equal).
    pub bytes: u32,
    /// `nRecords`, never trusted (spec 0001 §7, `records_claimed`).
    pub records_claimed: u32,
    /// `nHandles`: the size of the object table, entry 0 reserved.
    pub handles: u16,
    /// Palette entries (0 on the share).
    pub palette_entries: u32,
    /// The reference device in pixels (MDI-FORMAT §2: the page, turned).
    pub device: Size,
    /// The reference device in millimetres.
    pub millimeters: Size,
    /// Whether a pixel format is present (none on the share).
    pub pixel_format: bool,
    /// The reference device in micrometres.
    pub micrometers: Size,
}

/// Why a record is skipped (spec 0001 §5 `unsupported`). No variant holds input text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The type is not in the supported set.
    Type,
    /// The record's size disagrees with its own fields, or a part of it lies outside it.
    Size,
    /// A field holds a value outside `[MS-EMF]`'s, or outside the form MDI-FORMAT §3 reads; the
    /// field is named.
    Value(&'static str),
    /// An object handle that is not live (selected, deleted), is in use (created), or is outside the
    /// header's table.
    Handle,
    /// `RESTOREDC` past the saves, or `SAVEDC` past §8's 256.
    Saves,
    /// A path record out of its bracket: `BEGINPATH` inside one, `ENDPATH` without one, a use of a
    /// path that is not closed, `RESTOREDC` inside an open one.
    Path,
    /// A cap of spec 0001 §8 for one record, path, object or picture; the cap is named.
    Limit(&'static str),
}

/// A skipped record: its type, size and offset in the inflated stream, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    /// The record type.
    pub kind: u32,
    /// The record size.
    pub size: u32,
    /// Its offset in the inflated EMF.
    pub offset: u64,
    /// Why it is skipped.
    pub why: Why,
}

/// 16-bit points, `PointS`, as stored: four bytes each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Points16<'a>(pub(crate) &'a [u8]);

impl<'a> Points16<'a> {
    /// How many.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len() / 4
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The points, in order.
    pub fn iter(&self) -> impl Iterator<Item = (i16, i16)> + 'a {
        self.0
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[a, b, c, d]| (i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])))
    }
}

impl std::fmt::Debug for Points16<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Points16({})", self.len())
    }
}

/// `u32` values stored one after another (dash entries, polygon counts).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Words<'a>(pub(crate) &'a [u8]);

impl<'a> Words<'a> {
    /// How many.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len() / 4
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The values, in order.
    pub fn iter(&self) -> impl Iterator<Item = u32> + 'a {
        self.0
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
    }
}

impl std::fmt::Debug for Words<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Words({})", self.len())
    }
}

/// `POLYPOLYGON16`: the polygons' point counts (they sum to the points) and the points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolyPolygon16<'a> {
    /// Bounds.
    pub bounds: Rect,
    /// Points of each polygon, in order.
    pub counts: Words<'a>,
    /// All points.
    pub points: Points16<'a>,
}

/// `POLYDRAW16`: points and a type byte each (checked: `PT_MOVETO`, `PT_LINETO`, three
/// `PT_BEZIERTO` in a row, `PT_CLOSEFIGURE` on a line or a curve's last point only).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PolyDraw16<'a> {
    /// Bounds.
    pub bounds: Rect,
    /// The points.
    pub points: Points16<'a>,
    pub(crate) types: &'a [u8],
}

impl PolyDraw16<'_> {
    /// The type byte of each point, in order.
    #[must_use]
    pub fn types(&self) -> &[u8] {
        self.types
    }
}

impl std::fmt::Debug for PolyDraw16<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PolyDraw16")
            .field("bounds", &self.bounds)
            .field("points", &self.points)
            .finish_non_exhaustive()
    }
}

/// `LogPen` of `CREATEPEN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogPen {
    /// Style: the low 4 bits 0 to 8, no other bit.
    pub style: u32,
    /// Width (the x of the stored `PointL`; its y is not read).
    pub width: i32,
    /// Colour.
    pub color: ColorRef,
}

/// `LogPenEx` of `EXTCREATEPEN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtPen<'a> {
    /// Style: type, cap and join bits as `[MS-EMF]` defines them.
    pub style: u32,
    /// Width.
    pub width: u32,
    /// Brush style.
    pub brush_style: u32,
    /// Colour.
    pub color: ColorRef,
    /// Hatch.
    pub hatch: u32,
    /// The dash entries (MDI-FORMAT §3.1: 56 + 4 n bytes; the C struct's one more word is after them).
    pub dashes: Words<'a>,
    /// Whether the record has a pattern bitmap: a size is not 0 (`[MS-EMF]` 2.3.7.9). The offsets of an
    /// empty part are whatever the writer put: Windows writes the end of the record, 56 + 4 n.
    pub bitmap: bool,
    /// The pattern bitmap's four words as `CREATEMONOBRUSH` and the pictures read them: where the
    /// info is, its size, where the bits are, their size (each part with a size checked to lie
    /// past the dashes and in the record; a part of size 0 is no part, its offset unchecked). The
    /// drawing branch draws a pattern pen from these.
    pub bitmap_parts: BitmapParts,
    /// More than 16 dash entries (spec 0001 §3a, §8): the pen is kept, drawn solid and reported
    /// `dash`. A period under 1/4 device pixel needs the mapping and is the drawing branch's.
    pub solid_dash: bool,
}

/// The offsets and sizes of a record's bitmap: `[MS-EMF]` `offBmi`, `cbBmi`, `offBits`, `cbBits`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitmapParts {
    /// Offset of the bitmap info in the record.
    pub off_info: u32,
    /// Bytes of the bitmap info.
    pub info_bytes: u32,
    /// Offset of the bits in the record.
    pub off_bits: u32,
    /// Bytes of the bits.
    pub bits_bytes: u32,
}

/// `LogBrush32` of `CREATEBRUSHINDIRECT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogBrush {
    /// 0 solid, 1 null, 2 hatched.
    pub style: u32,
    /// Colour.
    pub color: ColorRef,
    /// Hatch.
    pub hatch: u32,
}

/// `LogFont` of `EXTCREATEFONTINDIRECTW` (at offset 12). The face is never shown by `Debug`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LogFont<'a> {
    /// Height.
    pub height: i32,
    /// Width.
    pub width: i32,
    /// Escapement, tenths of a degree.
    pub escapement: i32,
    /// Orientation, tenths of a degree.
    pub orientation: i32,
    /// Weight.
    pub weight: i32,
    /// Italic (not 0).
    pub italic: u8,
    /// Underline (not 0).
    pub underline: u8,
    /// Strike-out (not 0).
    pub strike_out: u8,
    /// Character set.
    pub charset: u8,
    /// Output precision.
    pub out_precision: u8,
    /// Clip precision.
    pub clip_precision: u8,
    /// Quality.
    pub quality: u8,
    /// Pitch (low 2 bits) and family (high 4).
    pub pitch_and_family: u8,
    pub(crate) face: &'a [u8],
}

impl<'a> LogFont<'a> {
    /// The face name's UTF-16 units up to its terminating 0 (checked within its 32 units).
    pub fn face(&self) -> impl Iterator<Item = u16> + 'a {
        self.face
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
    }
}

impl std::fmt::Debug for LogFont<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogFont")
            .field("height", &self.height)
            .field("weight", &self.weight)
            .field("charset", &self.charset)
            .finish_non_exhaustive()
    }
}

/// A device-independent bitmap inside a record: its 40-byte header read, the table after it and the
/// bits, each checked to lie in the record. `Debug` shows the sizes only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dib<'a> {
    /// Width, at least 1.
    pub width: i32,
    /// Height, not 0; negative is rows from the top.
    pub height: i32,
    /// Bits a pixel: 1, 4, 8, 16, 24 or 32.
    pub bit_count: u16,
    /// Compression.
    pub compression: u32,
    /// Colours used (0: all the bit count allows).
    pub clr_used: u32,
    pub(crate) table: &'a [u8],
    pub(crate) bits: &'a [u8],
}

impl Dib<'_> {
    /// What follows the 40-byte header in the bitmap info: the colour table, or three masks.
    #[must_use]
    pub fn table(&self) -> &[u8] {
        self.table
    }

    /// The pixel bits: at least stride x height bytes for compression 0 and 3.
    #[must_use]
    pub fn bits(&self) -> &[u8] {
        self.bits
    }
}

impl std::fmt::Debug for Dib<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Dib({} x {}, {} bpp, compression {}, table {} bytes, bits {} bytes)",
            self.width,
            self.height,
            self.bit_count,
            self.compression,
            self.table.len(),
            self.bits.len()
        )
    }
}

/// `BITBLT`, `STRETCHBLT` and `ALPHABLEND`: one layout but for the field at 40 and the source size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blt<'a> {
    /// Bounds.
    pub bounds: Rect,
    /// Destination origin.
    pub dest: Point,
    /// Destination size.
    pub dest_size: Size,
    /// The raster operation; for `ALPHABLEND` its `BLENDFUNCTION`.
    pub rop: u32,
    /// Source origin.
    pub src: Point,
    /// The source's transform.
    pub xform_src: XForm,
    /// The source's background colour.
    pub bk_color_src: ColorRef,
    /// Colour usage of the source's table (read as 0 when there is no source).
    pub usage: u32,
    /// Source size; `BITBLT` has none and gives the destination's.
    pub src_size: Size,
    /// The source bitmap: present when the operation uses a source (checked both ways).
    pub dib: Option<Dib<'a>>,
}

/// `STRETCHDIBITS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StretchDiBits<'a> {
    /// Bounds.
    pub bounds: Rect,
    /// Destination origin.
    pub dest: Point,
    /// Source origin.
    pub src: Point,
    /// Source size.
    pub src_size: Size,
    /// Colour usage of the table.
    pub usage: u32,
    /// The raster operation.
    pub rop: u32,
    /// Destination size.
    pub dest_size: Size,
    /// The bitmap: present when the operation uses a source (checked both ways).
    pub dib: Option<Dib<'a>>,
}

/// The fixed part of record 123's embedded record (its bitmap is not there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Embedded {
    /// Type 81, 80 bytes.
    StretchDiBits(StretchDiBits<'static>),
    /// Type 77, 108 bytes.
    StretchBlt(Blt<'static>),
}

/// Record 123 (MDI-FORMAT §3.3): a picture record whose DIB is a 34720 strip.
#[derive(Clone, Copy, PartialEq)]
pub struct Compressed<'a> {
    /// The embedded record, fixed part only, with `dib` `None`.
    pub embedded: Embedded,
    /// The original DIB's `cbBits` (nothing is taken from it).
    pub cb_bits: u32,
    pub(crate) payload: &'a [u8],
}

impl Compressed<'_> {
    /// The 34720 strip, for its decoder (MDI-FORMAT §10). Not checked here.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        self.payload
    }
}

impl std::fmt::Debug for Compressed<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Compressed")
            .field("embedded", &self.embedded)
            .field("payload_bytes", &self.payload.len())
            .finish_non_exhaustive()
    }
}

/// `EMRTEXT` of `EXTTEXTOUTW`. The string is never shown by `Debug`.
#[derive(Clone, Copy, PartialEq)]
pub struct TextOut<'a> {
    /// Bounds.
    pub bounds: Rect,
    /// Graphics mode: 1 or 2.
    pub graphics_mode: u32,
    /// x scale (not read when drawing, MDI-FORMAT §3.5).
    pub ex_scale: f32,
    /// y scale.
    pub ey_scale: f32,
    /// Reference point.
    pub reference: Point,
    /// Options (the bits `[MS-EMF]` defines only).
    pub options: u32,
    /// The clip or opaque box.
    pub rectangle: Rect,
    pub(crate) string: &'a [u8],
    pub(crate) dx: &'a [u8],
}

impl<'a> TextOut<'a> {
    /// The UTF-16 units of the string (or glyph indices with option 0x10).
    pub fn units(&self) -> impl Iterator<Item = u16> + 'a {
        self.string
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
    }

    /// How many units.
    #[must_use]
    pub fn unit_count(&self) -> usize {
        self.string.len() / 2
    }

    /// The advances: one a unit, two with `ETO_PDY` (0x2000); none when the record has no Dx.
    pub fn dx(&self) -> impl Iterator<Item = i32> + 'a {
        self.dx
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| i32::from_le_bytes(*c))
    }

    /// Whether the record has Dx.
    #[must_use]
    pub fn has_dx(&self) -> bool {
        !self.dx.is_empty()
    }
}

impl std::fmt::Debug for TextOut<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextOut")
            .field("reference", &self.reference)
            .field("options", &self.options)
            .field("units", &self.unit_count())
            .field("dx", &(self.dx.len() / 4))
            .finish_non_exhaustive()
    }
}

/// `SMALLTEXTOUT`: one or two bytes a unit (option 0x200), a box unless option 0x100. The string is
/// never shown by `Debug`.
#[derive(Clone, Copy, PartialEq)]
pub struct SmallTextOut<'a> {
    /// Reference point.
    pub reference: Point,
    /// Options.
    pub options: u32,
    /// Graphics mode: 1 or 2.
    pub graphics_mode: u32,
    /// x scale.
    pub ex_scale: f32,
    /// y scale.
    pub ey_scale: f32,
    /// The box, when there is one.
    pub bounds: Option<Rect>,
    pub(crate) string: &'a [u8],
}

impl<'a> SmallTextOut<'a> {
    /// The units, widened to UTF-16 (a byte is the code point of its value, MDI-FORMAT §3.5).
    pub fn units(&self) -> impl Iterator<Item = u16> + 'a {
        let wide = self.options & 0x200 == 0;
        let s = self.string;
        let n = if wide { s.len() / 2 } else { s.len() };
        (0..n).map(move |i| {
            if wide {
                bytes::u16_at(s, 2 * i as u64).unwrap_or_default()
            } else {
                u16::from(s.get(i).copied().unwrap_or_default())
            }
        })
    }

    /// How many units.
    #[must_use]
    pub fn unit_count(&self) -> usize {
        if self.options & 0x200 == 0 {
            self.string.len() / 2
        } else {
            self.string.len()
        }
    }
}

impl std::fmt::Debug for SmallTextOut<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmallTextOut")
            .field("reference", &self.reference)
            .field("options", &self.options)
            .field("units", &self.unit_count())
            .finish_non_exhaustive()
    }
}

/// The region of `EXTSELECTCLIPRGN`: its bound and its boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Region<'a> {
    /// The bound of the boxes.
    pub bound: Rect,
    pub(crate) rects: &'a [u8],
}

impl<'a> Region<'a> {
    /// The boxes, in order.
    pub fn rects(&self) -> impl Iterator<Item = Rect> + 'a {
        self.rects.as_chunks::<16>().0.iter().map(|c| rect_of(c))
    }

    /// How many boxes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rects.len() / 16
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl std::fmt::Debug for Region<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Region({} rects)", self.len())
    }
}

/// The 16 bytes as a `RectL` (0 for what is not there).
pub(crate) fn rect_of(b: &[u8]) -> Rect {
    let v = |i: u64| bytes::u32_at(b, 4 * i).unwrap_or_default() as i32;
    Rect {
        left: v(0),
        top: v(1),
        right: v(2),
        bottom: v(3),
    }
}

/// One record of the supported set, typed, or a skipped one. `HEADER` is
/// [`Records::header`](crate::emf::Records::header); `EOF` ends the walk and is not given. `Debug`
/// shows no page text and no pixels: a comment and an escape give their length only.
#[derive(Clone, Copy, PartialEq)]
pub enum Record<'a> {
    /// 9.
    SetWindowExtEx(Size),
    /// 10.
    SetWindowOrgEx(Point),
    /// 11.
    SetViewportExtEx(Size),
    /// 12.
    SetViewportOrgEx(Point),
    /// 13.
    SetBrushOrgEx(Point),
    /// 17: 1 to 8.
    SetMapMode(u32),
    /// 18: 1 or 2.
    SetBkMode(u32),
    /// 19: 1 or 2.
    SetPolyFillMode(u32),
    /// 20: 1 to 16.
    SetRop2(u32),
    /// 21: 1 to 4.
    SetStretchBltMode(u32),
    /// 22.
    SetTextAlign(u32),
    /// 24.
    SetTextColor(ColorRef),
    /// 25.
    SetBkColor(ColorRef),
    /// 27.
    MoveToEx(Point),
    /// 28.
    SetMetaRgn,
    /// 29.
    ExcludeClipRect(Rect),
    /// 30.
    IntersectClipRect(Rect),
    /// 33.
    SaveDc,
    /// 34: negative, within the saves.
    RestoreDc(i32),
    /// 35.
    SetWorldTransform(XForm),
    /// 36: mode 1 to 4.
    ModifyWorldTransform(XForm, u32),
    /// 37.
    SelectObject(Handle),
    /// 38.
    CreatePen(u32, LogPen),
    /// 39.
    CreateBrushIndirect(u32, LogBrush),
    /// 40: a live handle.
    DeleteObject(u32),
    /// 42.
    Ellipse(Rect),
    /// 43.
    Rectangle(Rect),
    /// 48: the palette's handle as stored.
    SelectPalette(u32),
    /// 54.
    LineTo(Point),
    /// 58: the limit as stored (an integer on the share).
    SetMiterLimit(u32),
    /// 59.
    BeginPath,
    /// 60.
    EndPath,
    /// 61.
    CloseFigure,
    /// 62.
    FillPath(Rect),
    /// 64.
    StrokePath(Rect),
    /// 67: mode 1 to 5.
    SelectClipPath(u32),
    /// 70: the comment's data.
    Comment(&'a [u8]),
    /// 75: mode 1 to 5; no region only with mode 5.
    ExtSelectClipRgn(u32, Option<Region<'a>>),
    /// 76.
    BitBlt(Blt<'a>),
    /// 77.
    StretchBlt(Blt<'a>),
    /// 81.
    StretchDiBits(StretchDiBits<'a>),
    /// 82.
    ExtCreateFontIndirectW(u32, LogFont<'a>),
    /// 84.
    ExtTextOutW(TextOut<'a>),
    /// 85: 3 n + 1 points.
    PolyBezier16(Rect, Points16<'a>),
    /// 86.
    Polygon16(Rect, Points16<'a>),
    /// 87.
    Polyline16(Rect, Points16<'a>),
    /// 88: 3 n points.
    PolyBezierTo16(Rect, Points16<'a>),
    /// 89.
    PolylineTo16(Rect, Points16<'a>),
    /// 91.
    PolyPolygon16(PolyPolygon16<'a>),
    /// 92.
    PolyDraw16(PolyDraw16<'a>),
    /// 93: handle, usage, the 1 bpp cell.
    CreateMonoBrush(u32, u32, Dib<'a>),
    /// 95.
    ExtCreatePen(u32, ExtPen<'a>),
    /// 98: 1 to 4.
    SetIcmMode(u32),
    /// 100: the colour space's handle as stored.
    SetColorSpace(u32),
    /// 106: the escape and its data.
    ExtEscape(u32, &'a [u8]),
    /// 108.
    SmallTextOut(SmallTextOut<'a>),
    /// 109: checksum and index of the universal font.
    ForceUfiMapping(u32, u32),
    /// 114.
    AlphaBlend(Blt<'a>),
    /// 115.
    SetLayout(u32),
    /// 119: how many universal fonts.
    SetLinkedUfis(u32),
    /// 123.
    Compressed(Compressed<'a>),
    /// Skipped and reported.
    Unsupported(Unsupported),
}

impl std::fmt::Debug for Record<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Every variant by its number of fields, so a new one is a compile error until it is listed.
        macro_rules! show {
            ($($none:ident),*; $($one:ident),*; $($two:ident),*; $($three:ident),*) => {
                match self {
                    Record::Comment(data) => write!(f, "Comment({} bytes)", data.len()),
                    Record::ExtEscape(code, data) => {
                        write!(f, "ExtEscape({code}, {} bytes)", data.len())
                    }
                    $(Record::$none => f.write_str(stringify!($none)),)*
                    $(Record::$one(a) => f.debug_tuple(stringify!($one)).field(a).finish(),)*
                    $(Record::$two(a, b) => {
                        f.debug_tuple(stringify!($two)).field(a).field(b).finish()
                    })*
                    $(Record::$three(a, b, c) => {
                        f.debug_tuple(stringify!($three)).field(a).field(b).field(c).finish()
                    })*
                }
            };
        }
        show!(
            SetMetaRgn, SaveDc, BeginPath, EndPath, CloseFigure;
            SetWindowExtEx, SetWindowOrgEx, SetViewportExtEx, SetViewportOrgEx, SetBrushOrgEx,
            SetMapMode, SetBkMode, SetPolyFillMode, SetRop2, SetStretchBltMode, SetTextAlign,
            SetTextColor, SetBkColor, MoveToEx, ExcludeClipRect, IntersectClipRect, RestoreDc,
            SetWorldTransform, SelectObject, DeleteObject, Ellipse, Rectangle, SelectPalette,
            LineTo, SetMiterLimit, FillPath, StrokePath, SelectClipPath, BitBlt, StretchBlt,
            StretchDiBits, ExtTextOutW, PolyPolygon16, PolyDraw16, SetIcmMode, SetColorSpace,
            SmallTextOut, AlphaBlend, SetLayout, SetLinkedUfis, Compressed, Unsupported;
            ModifyWorldTransform, CreatePen, CreateBrushIndirect, ExtSelectClipRgn,
            ExtCreateFontIndirectW, PolyBezier16, Polygon16, Polyline16, PolyBezierTo16,
            PolylineTo16, ExtCreatePen, ForceUfiMapping;
            CreateMonoBrush
        )
    }
}

impl Record<'_> {
    /// The record's type number as stored (`[MS-EMF]` 2.1.1): the number in each variant's
    /// documentation, or, for [`Record::Unsupported`], the type it was skipped under.
    #[must_use]
    pub fn kind(&self) -> u32 {
        match self {
            Record::SetWindowExtEx(_) => 9,
            Record::SetWindowOrgEx(_) => 10,
            Record::SetViewportExtEx(_) => 11,
            Record::SetViewportOrgEx(_) => 12,
            Record::SetBrushOrgEx(_) => 13,
            Record::SetMapMode(_) => 17,
            Record::SetBkMode(_) => 18,
            Record::SetPolyFillMode(_) => 19,
            Record::SetRop2(_) => 20,
            Record::SetStretchBltMode(_) => 21,
            Record::SetTextAlign(_) => 22,
            Record::SetTextColor(_) => 24,
            Record::SetBkColor(_) => 25,
            Record::MoveToEx(_) => 27,
            Record::SetMetaRgn => 28,
            Record::ExcludeClipRect(_) => 29,
            Record::IntersectClipRect(_) => 30,
            Record::SaveDc => 33,
            Record::RestoreDc(_) => 34,
            Record::SetWorldTransform(_) => 35,
            Record::ModifyWorldTransform(..) => 36,
            Record::SelectObject(_) => 37,
            Record::CreatePen(..) => 38,
            Record::CreateBrushIndirect(..) => 39,
            Record::DeleteObject(_) => 40,
            Record::Ellipse(_) => 42,
            Record::Rectangle(_) => 43,
            Record::SelectPalette(_) => 48,
            Record::LineTo(_) => 54,
            Record::SetMiterLimit(_) => 58,
            Record::BeginPath => 59,
            Record::EndPath => 60,
            Record::CloseFigure => 61,
            Record::FillPath(_) => 62,
            Record::StrokePath(_) => 64,
            Record::SelectClipPath(_) => 67,
            Record::Comment(_) => 70,
            Record::ExtSelectClipRgn(..) => 75,
            Record::BitBlt(_) => 76,
            Record::StretchBlt(_) => 77,
            Record::StretchDiBits(_) => 81,
            Record::ExtCreateFontIndirectW(..) => 82,
            Record::ExtTextOutW(_) => 84,
            Record::PolyBezier16(..) => 85,
            Record::Polygon16(..) => 86,
            Record::Polyline16(..) => 87,
            Record::PolyBezierTo16(..) => 88,
            Record::PolylineTo16(..) => 89,
            Record::PolyPolygon16(_) => 91,
            Record::PolyDraw16(_) => 92,
            Record::CreateMonoBrush(..) => 93,
            Record::ExtCreatePen(..) => 95,
            Record::SetIcmMode(_) => 98,
            Record::SetColorSpace(_) => 100,
            Record::ExtEscape(..) => 106,
            Record::SmallTextOut(_) => 108,
            Record::ForceUfiMapping(..) => 109,
            Record::AlphaBlend(_) => 114,
            Record::SetLayout(_) => 115,
            Record::SetLinkedUfis(_) => 119,
            Record::Compressed(_) => 123,
            Record::Unsupported(u) => u.kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_is_the_number_of_the_variant_and_the_type_of_an_unsupported_one() {
        assert_eq!(Record::SetMapMode(8).kind(), 17);
        assert_eq!(Record::SaveDc.kind(), 33);
        assert_eq!(Record::RestoreDc(-1).kind(), 34);
        assert_eq!(Record::BeginPath.kind(), 59);
        assert_eq!(Record::Comment(&[]).kind(), 70);
        assert_eq!(Record::SetLayout(0).kind(), 115);
        let u = Unsupported {
            kind: 0xFFFF_0001,
            size: 12,
            offset: 132,
            why: Why::Type,
        };
        assert_eq!(Record::Unsupported(u).kind(), 0xFFFF_0001);
    }
}

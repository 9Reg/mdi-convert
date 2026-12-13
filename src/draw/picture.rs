//! Pictures of a vector page (spec 0001 §3a, "SRCCOPY pictures, record 123"; MDI-FORMAT §3.3): a
//! picture record's bitmap read and checked into a [`Source`], which the writer reads its rows from.
//!
//! The list holds no pixels (spec 0001 §3d, §8: one picture decoded at a time, when it is written):
//! a [`Source`] holds the checked facts of the bitmap and where its bits are in the page's inflated
//! EMF ([`Span`]); the writer is given the EMF beside the list. Every length and offset is checked
//! again where it is read: nothing here indexes or panics.

use super::list::{Path, Rgb, Rule, Segment};
use crate::container::{IntTag, Page as ContainerPage, PageKind, Tag};
use crate::emf::{Dib, Point, Size};

/// `BI_RGB` and `BI_BITFIELDS` (MDI-FORMAT §3.3: 3 only on 32 bpp, with the masks below).
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
/// The only masks of compression 3 seen (5 of 5): red, green, blue.
const MASKS: [u8; 12] = [0, 0, 0xFF, 0, 0, 0xFF, 0, 0, 0xFF, 0, 0, 0];

/// Where the page's EMF is, kept by the builder without borrowing it (no lifetime on the list):
/// its address and length. A part of it is found by address ([`Span::within`]), all safe code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Base {
    addr: usize,
    len: usize,
}

impl Base {
    /// The base of `emf`.
    pub(crate) fn of(emf: &[u8]) -> Base {
        Base {
            addr: emf.as_ptr().addr(),
            len: emf.len(),
        }
    }
}

/// Where a part of the page's EMF is: `start` and `len` in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// First byte.
    pub start: usize,
    /// Bytes.
    pub len: usize,
}

impl Span {
    /// Where `part` lies in `base`, by their addresses; `None` when it is not wholly inside.
    pub(crate) fn within(base: Base, part: &[u8]) -> Option<Span> {
        let start = part.as_ptr().addr().checked_sub(base.addr)?;
        let end = start.checked_add(part.len())?;
        (end <= base.len).then_some(Span {
            start,
            len: part.len(),
        })
    }

    /// The bytes of `emf` the span names; `None` when they are not there.
    #[must_use]
    pub fn of(self, emf: &[u8]) -> Option<&[u8]> {
        emf.get(self.start..self.start.checked_add(self.len)?)
    }
}

/// How a stored pixel is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pixels {
    /// 1, 4 or 8 bits, an index into the table; an index past it is black (spec 0001 §3a).
    Indexed {
        /// Bits a pixel.
        bits: u8,
        /// The colour table, as long as the DIB's (at most 2^bits entries).
        table: Vec<Rgb>,
    },
    /// 24 bits: blue, green, red.
    Bgr24,
    /// 32 bits: blue, green, red and a byte that is not read (but by ALPHABLEND).
    Bgrx32,
}

/// The part of the stored picture that is drawn: columns `x .. x + w`, stored rows `y .. y + h`
/// (rows in their stored order: a bottom-up DIB's from the bottom, so `ySrc` counts from the bottom,
/// MDI-FORMAT §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    /// First column.
    pub x: u32,
    /// First stored row.
    pub y: u32,
    /// Columns.
    pub w: u32,
    /// Rows.
    pub h: u32,
}

/// What a source rectangle is against the picture's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// A size of 0: nothing is drawn.
    Empty,
    /// Negative, or past the picture otherwise than below: the record is unsupported.
    Unsupported,
    /// Inside the picture.
    Inside(Crop),
    /// `xSrc` 0 and the picture's own size, `ySrc` past it (MDI-FORMAT §3.3, 5 STRETCHDIBITS): the
    /// whole picture, reported `source`.
    Whole(Crop),
}

/// The part of a `width` x `height` picture that the source `src`, `size` names.
#[must_use]
pub fn cut(width: u32, height: u32, src: Point, size: Size) -> Cut {
    let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
        u32::try_from(src.x),
        u32::try_from(src.y),
        u32::try_from(size.cx),
        u32::try_from(size.cy),
    ) else {
        return Cut::Unsupported;
    };
    if w == 0 || h == 0 {
        return Cut::Empty;
    }
    let inside = |at: u32, n: u32, side: u32| u64::from(at) + u64::from(n) <= u64::from(side);
    if inside(x, w, width) && inside(y, h, height) {
        Cut::Inside(Crop { x, y, w, h })
    } else if x == 0 && w == width && h == height {
        Cut::Whole(Crop { x: 0, y: 0, w, h })
    } else {
        Cut::Unsupported
    }
}

/// Where a picture's samples are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bits {
    /// A DIB's bits: `stride` bytes a row, rows in their stored order.
    Dib {
        /// The bits.
        span: Span,
        /// Bytes a stored row (padded to 4).
        stride: usize,
        /// How a pixel is read.
        pixels: Pixels,
    },
    /// Record 123's 34720 strip (MDI-FORMAT §3.3), three components, bottom-up; decoded by the
    /// writer.
    Strip {
        /// The strip.
        span: Span,
    },
}

/// A picture's stored samples, checked, and the part drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Stored width.
    pub width: u32,
    /// Stored height.
    pub height: u32,
    /// Rows stored top first (a DIB of negative height, *(Claude's call)* MDI-FORMAT §3.3).
    pub top_down: bool,
    /// The part drawn.
    pub crop: Crop,
    /// The samples.
    pub bits: Bits,
}

/// How a picture is painted (spec 0001 §3a).
#[derive(Debug, Clone, PartialEq)]
pub enum How {
    /// An image, its own colours (SRCCOPY, record 123).
    Image,
    /// An image mask (spec 0001 §3a, "Stencils"): `paint` where the pixel's table colour is `on`,
    /// every other pixel keeps what is under it. SRCAND (1 bpp, and 8 bpp black and white): black
    /// on black; PSDPxax: the brush's colour on black; SRCPAINT, the pair's first: white on white.
    Stencil {
        /// The table colour that paints (bit 1 of the mask).
        on: Rgb,
        /// The colour painted.
        paint: Rgb,
    },
    /// The image in blend mode Multiply (spec 0001 §3a): the pair's SRCAND, and an 8 bpp SRCAND
    /// of other colours than black and white.
    Multiply,
    /// ALPHABLEND of 32 bpp (spec 0001 §3a, "Alpha"): each pixel's high byte its alpha, the colour
    /// already multiplied by it; drawn un-premultiplied with a soft mask of the alpha.
    Alpha,
    /// The SRCINVERT trio (spec 0001 §3a): the image, its own colours, clipped to the black
    /// polygon drawn under ROP2 9 between its two SRCINVERTs, in device pixels.
    Invert {
        /// The polygon, closed.
        polygon: Path,
        /// The fill mode in force when it was drawn.
        rule: Rule,
    },
}

impl How {
    /// The bytes the writer makes of `crop` painted so, before it deflates them (spec 0001 §8, "One
    /// embedded image of an EMF", as drawn): an image mask a bit a pixel, its rows padded to a
    /// byte; ALPHABLEND its colour and its alpha, 4 bytes a pixel; every other picture in colour, 3
    /// bytes a pixel whatever its depth (a 1 bpp picture too).
    #[must_use]
    pub fn written_bytes(&self, crop: Crop) -> u64 {
        let (w, h) = (u64::from(crop.w), u64::from(crop.h));
        match self {
            How::Stencil { .. } => w.div_ceil(8) * h,
            How::Alpha => w * h * 4,
            How::Image | How::Multiply | How::Invert { .. } => w * h * 3,
        }
    }

    /// Whether `crop` painted so is within §8's bytes of a picture as written (256 MiB): checked
    /// before the picture is listed, so the writer reserves no stream past it.
    #[must_use]
    pub fn fits(&self, crop: Crop) -> bool {
        self.written_bytes(crop) <= crate::limits::MAX_EMF_PICTURE_BYTES
    }
}

/// A picture as it goes into the PDF: its samples, how it is painted, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The samples and the part drawn.
    pub source: Source,
    /// How it is painted.
    pub how: How,
    /// PDF's order `[a, b, c, d, e, f]`: the unit square, y down, its first row at the top, to device
    /// pixels (the destination box's corners through the world and map transforms, each checked as a
    /// point). Its determinant is not 0.
    pub place: [f32; 6],
    /// The destination's box in device pixels `[left, top, right, bottom]`: what the report names
    /// when the writer leaves the picture out (a strip that does not decode).
    pub area: [i64; 4],
}

impl Picture {
    /// Bytes the list holds for it (spec 0001 §8, the drawing list's charge): the entry, its
    /// colour table and the trio's polygon.
    #[must_use]
    pub fn list_bytes(&self) -> u64 {
        let table = match &self.source.bits {
            Bits::Dib {
                pixels: Pixels::Indexed { table, .. },
                ..
            } => table.len(),
            _ => 0,
        };
        let segments = match &self.how {
            How::Invert { polygon, .. } => polygon.0.len(),
            _ => 0,
        };
        let rgb = std::mem::size_of::<Rgb>() as u64;
        let segment = std::mem::size_of::<Segment>() as u64;
        (std::mem::size_of::<Picture>() as u64)
            .saturating_add((table as u64).saturating_mul(rgb))
            .saturating_add((segments as u64).saturating_mul(segment))
    }

    /// The content numbers of its own clip, a run of its own (spec 0001 §8): the trio's polygon;
    /// `None` when it has none.
    #[must_use]
    pub fn clip_numbers(&self) -> Option<u64> {
        match &self.how {
            How::Invert { polygon, .. } => Some(polygon.numbers()),
            _ => None,
        }
    }
}

/// A pattern brush's cell (spec 0001 §3a, CREATEMONOBRUSH; MDI-FORMAT §3.3): a 1 bpp DIB of
/// 1 ..= 1024 pixels a side, checked when the brush is made. Its colours are the text and background
/// colours at use ([`Cell::source`]), so it holds none: a plain value the brush state copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cell {
    width: u32,
    height: u32,
    top_down: bool,
    stride: usize,
    bits: Span,
}

impl Cell {
    /// The cell as a picture's source: bit 0 is `zero` (the text colour), bit 1 `one` (the
    /// background colour), MDI-FORMAT §3.3.
    pub(crate) fn source(self, zero: Rgb, one: Rgb) -> Source {
        Source {
            width: self.width,
            height: self.height,
            top_down: self.top_down,
            crop: Crop {
                x: 0,
                y: 0,
                w: self.width,
                h: self.height,
            },
            bits: Bits::Dib {
                span: self.bits,
                stride: self.stride,
                pixels: Pixels::Indexed {
                    bits: 1,
                    table: vec![zero, one],
                },
            },
        }
    }
}

/// Reads CREATEMONOBRUSH's DIB into a [`Cell`]: 1 bit a pixel, compression 0, 1 ..= `most` pixels a
/// side, the bits of every row inside `emf`. Its colour table and usage are not read: the colours
/// are the text and background colours at use (MDI-FORMAT §3.3).
///
/// # Errors
///
/// [`Unreadable`] for anything else: the brush is unsupported (spec 0001 §8).
pub(crate) fn read_cell(dib: &Dib<'_>, most: u32, emf: Base) -> Result<Cell, Unreadable> {
    if dib.bit_count != 1 || dib.compression != BI_RGB {
        return Err(Unreadable);
    }
    let width = u32::try_from(dib.width).map_err(|_| Unreadable)?;
    let height = dib.height.unsigned_abs();
    if !(1..=most).contains(&width) || !(1..=most).contains(&height) {
        return Err(Unreadable);
    }
    let stride = stride(width, 1).ok_or(Unreadable)?;
    let needed = stride
        .checked_mul(usize::try_from(height).map_err(|_| Unreadable)?)
        .ok_or(Unreadable)?;
    let all = dib.bits().get(..needed).ok_or(Unreadable)?;
    Ok(Cell {
        width,
        height,
        top_down: dib.height < 0,
        stride,
        bits: Span::within(emf, all).ok_or(Unreadable)?,
    })
}

/// A fill with a pattern brush (spec 0001 §3a, CREATEMONOBRUSH): the cell, in its two colours at
/// use, tiled from `origin`, its top row at the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The cell as a 1 bpp picture: table entry 0 the text colour, 1 the background colour.
    pub cell: Source,
    /// Where a cell's top left corner is, device pixels: the brush origin.
    pub origin: super::list::Pt,
}

impl Tile {
    /// Bytes the list holds for it beside its shape (spec 0001 §8): the entry and its table.
    #[must_use]
    pub fn list_bytes(&self) -> u64 {
        let rgb = std::mem::size_of::<Rgb>() as u64;
        (std::mem::size_of::<Tile>() as u64).saturating_add(2 * rgb)
    }
}

/// What a DIB is when it cannot be drawn: the record is unsupported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

/// Bytes of a stored row of `width` pixels at `bits`, padded to 4.
fn stride(width: u32, bits: u16) -> Option<usize> {
    let bytes = (u64::from(width) * u64::from(bits)).div_ceil(32) * 4;
    usize::try_from(bytes).ok()
}

/// The colour table of an indexed DIB: `clrUsed` entries (all that `bits` allows when 0, never
/// more), cut to the table's bytes (MDI-FORMAT §3.3: tables may be short).
fn table(dib: &Dib<'_>, bits: u16) -> Vec<Rgb> {
    let most = 1usize << bits;
    let asked = match usize::try_from(dib.clr_used) {
        Ok(0) | Err(_) => most,
        Ok(n) => n.min(most),
    };
    dib.table()
        .as_chunks::<4>()
        .0
        .iter()
        .take(asked)
        .map(|&[b, g, r, _]| Rgb { r, g, b })
        .collect()
}

/// Reads a DIB of a picture record whose colour usage is `usage`, its bits in `emf` (MDI-FORMAT
/// §3.3): usage 0; 1, 4, 8, 24 or 32 bits; compression 0, or 3 on 32 bits with the masks red,
/// green, blue; bits for every row. The whole picture is the crop: [`Source::cropped`] narrows it.
///
/// # Errors
///
/// [`Unreadable`] for anything else (16 bits, another compression or mask, a table usage), or when
/// the bits are not inside `emf`.
pub(crate) fn read_dib(dib: &Dib<'_>, usage: u32, emf: Base) -> Result<Source, Unreadable> {
    let bits = dib.bit_count;
    let compression_ok = match dib.compression {
        BI_RGB => true,
        BI_BITFIELDS => bits == 32 && dib.table().get(..12) == Some(&MASKS[..]),
        _ => false,
    };
    if usage != 0 || !compression_ok || ![1, 4, 8, 24, 32].contains(&bits) {
        return Err(Unreadable);
    }
    let width = u32::try_from(dib.width).map_err(|_| Unreadable)?;
    let height = dib.height.unsigned_abs();
    if width == 0 || height == 0 {
        return Err(Unreadable);
    }
    let stride = stride(width, bits).ok_or(Unreadable)?;
    let needed = stride
        .checked_mul(usize::try_from(height).map_err(|_| Unreadable)?)
        .ok_or(Unreadable)?;
    let all = dib.bits().get(..needed).ok_or(Unreadable)?;
    let span = Span::within(emf, all).ok_or(Unreadable)?;
    let pixels = match bits {
        24 => Pixels::Bgr24,
        32 => Pixels::Bgrx32,
        // 1, 4, 8: `bits` is one of them.
        n => Pixels::Indexed {
            bits: u8::try_from(n).map_err(|_| Unreadable)?,
            table: table(dib, n),
        },
    };
    Ok(Source {
        width,
        height,
        top_down: dib.height < 0,
        crop: Crop {
            x: 0,
            y: 0,
            w: width,
            h: height,
        },
        bits: Bits::Dib {
            span,
            stride,
            pixels,
        },
    })
}

/// Bytes of a 34720 strip's header (MDI-FORMAT §10).
const STRIP_HEADER: usize = 86;

/// Reads the header of record 123's strip `payload`, in `emf` (MDI-FORMAT §3.3, §10): its height
/// at 60, width at 64 and components at 80, which must be 3; each side 1 to 20 000 and 3 bytes a
/// pixel within 256 MiB (spec 0001 §8, "Pictures of a vector page"). The rest of the header and the
/// bands are the writer's decoder's to check. The whole picture is the crop.
///
/// # Errors
///
/// [`Unreadable`] for a strip shorter than its header, another component count, a size past the
/// caps, or a strip not inside `emf`.
pub(crate) fn read_strip(payload: &[u8], emf: Base) -> Result<Source, Unreadable> {
    use crate::bytes::{u16_at, u32_at};
    use crate::limits::{MAX_EMF_PICTURE_BYTES, MAX_EMF_PICTURE_SIDE};
    if payload.len() < STRIP_HEADER {
        return Err(Unreadable);
    }
    let (Some(height), Some(width), Some(3)) = (
        u32_at(payload, 60),
        u32_at(payload, 64),
        u16_at(payload, 80),
    ) else {
        return Err(Unreadable);
    };
    let side = 1..=MAX_EMF_PICTURE_SIDE;
    let bytes = u64::from(width) * u64::from(height) * 3;
    if !side.contains(&width) || !side.contains(&height) || bytes > MAX_EMF_PICTURE_BYTES {
        return Err(Unreadable);
    }
    let span = Span::within(emf, payload).ok_or(Unreadable)?;
    Ok(Source {
        width,
        height,
        // Stored bottom-up: `ySrc` counts from the bottom (MDI-FORMAT §3.3, keyed).
        top_down: false,
        crop: Crop {
            x: 0,
            y: 0,
            w: width,
            h: height,
        },
        bits: Bits::Strip { span },
    })
}

impl Source {
    /// The image row, counted from the picture's top, of the crop's top row.
    #[must_use]
    pub fn top_row(&self) -> Option<u32> {
        if self.top_down {
            Some(self.crop.y)
        } else {
            self.height
                .checked_sub(self.crop.y.checked_add(self.crop.h)?)
        }
    }

    /// The source with `crop` drawn in place of the whole.
    #[must_use]
    pub fn cropped(self, crop: Crop) -> Source {
        Source { crop, ..self }
    }

    /// The stored row of output row `i` (0 the top of the crop): bottom-up rows are read from the
    /// crop's last.
    fn stored_row(&self, i: u32) -> Option<u32> {
        if i >= self.crop.h {
            return None;
        }
        let step = if self.top_down {
            i
        } else {
            self.crop.h - 1 - i
        };
        self.crop.y.checked_add(step)
    }

    /// Bits a pixel of a DIB source of 8 bits or more, and record 123's (24): what a shrink of it
    /// reports `scaled` (spec 0001 §3a).
    #[must_use]
    pub fn bits_a_pixel(&self) -> u8 {
        match &self.bits {
            Bits::Dib {
                pixels: Pixels::Indexed { bits, .. },
                ..
            } => *bits,
            Bits::Dib {
                pixels: Pixels::Bgr24,
                ..
            }
            | Bits::Strip { .. } => 24,
            Bits::Dib {
                pixels: Pixels::Bgrx32,
                ..
            } => 32,
        }
    }

    /// Output row `i` of a DIB source (0 the top of the crop) as RGB samples into `out` (cleared
    /// first), read from `emf`. `None` for a strip, a row past the crop, or bits not in `emf`.
    pub fn rgb_row(&self, emf: &[u8], i: u32, out: &mut Vec<u8>) -> Option<()> {
        let Bits::Dib { span, .. } = &self.bits else {
            return None;
        };
        self.rgb_row_in(span.of(emf)?, i, out)
    }

    /// [`Source::rgb_row`] read from `bits`, the DIB's bits themselves (the span's bytes, or the
    /// record's bits, which begin with them): what the builder reads before the list holds a span.
    pub(crate) fn rgb_row_in(&self, bits: &[u8], i: u32, out: &mut Vec<u8>) -> Option<()> {
        let Bits::Dib { pixels, .. } = &self.bits else {
            return None;
        };
        let row = self.stored_bytes(bits, i)?;
        let (x, w) = (usize::try_from(self.crop.x).ok()?, self.crop.w);
        out.clear();
        out.reserve(usize::try_from(w).ok()?.checked_mul(3)?);
        for j in (x..).take(usize::try_from(w).ok()?) {
            let c = match pixels {
                Pixels::Indexed { bits, table } => {
                    let index = index_at(row, *bits, j)?;
                    table.get(usize::from(index)).copied().unwrap_or_default()
                }
                Pixels::Bgr24 => {
                    let p = row.get(j.checked_mul(3)?..)?;
                    let [b, g, r] = [p.first()?, p.get(1)?, p.get(2)?].map(|v| *v);
                    Rgb { r, g, b }
                }
                Pixels::Bgrx32 => {
                    let p = row.get(j.checked_mul(4)?..)?;
                    let [b, g, r] = [p.first()?, p.get(1)?, p.get(2)?].map(|v| *v);
                    Rgb { r, g, b }
                }
            };
            out.extend([c.r, c.g, c.b]);
        }
        Some(())
    }

    /// Output row `i` of a 32 bpp DIB source (0 the top of the crop) as its stored four bytes a
    /// pixel, blue, green, red and the high byte, into `out` (cleared first), read from `emf`: what
    /// ALPHABLEND reads its alpha from. `None` for another source, a row past the crop, or bits not
    /// in `emf`.
    pub fn bgra_row(&self, emf: &[u8], i: u32, out: &mut Vec<u8>) -> Option<()> {
        let Bits::Dib {
            span,
            pixels: Pixels::Bgrx32,
            ..
        } = &self.bits
        else {
            return None;
        };
        let row = self.stored_bytes(span.of(emf)?, i)?;
        let x = usize::try_from(self.crop.x).ok()?.checked_mul(4)?;
        let w = usize::try_from(self.crop.w).ok()?.checked_mul(4)?;
        let part = row.get(x..x.checked_add(w)?)?;
        out.clear();
        out.extend_from_slice(part);
        Some(())
    }

    /// The stored bytes of output row `i` in a DIB's `bits`, the whole stride. `None` for a strip,
    /// a row past the crop, or a row not in `bits`.
    fn stored_bytes<'b>(&self, bits: &'b [u8], i: u32) -> Option<&'b [u8]> {
        let Bits::Dib { stride, .. } = &self.bits else {
            return None;
        };
        let at = usize::try_from(self.stored_row(i)?)
            .ok()?
            .checked_mul(*stride)?;
        bits.get(at..at.checked_add(*stride)?)
    }
}

/// The 34720 page the decoder reads a strip of `width` x `height` RGB from: the tags it checks the
/// strip's header against (MDI-FORMAT §3.3: three components). The rest is not read. One copy for the
/// PDF writer and `render` (mdi-65 D2).
pub(crate) fn strip_page(width: u32, height: u32, strip: &[u8]) -> ContainerPage<'_> {
    ContainerPage {
        kind: PageKind::Ptc,
        width,
        height,
        bits_per_sample: 8,
        samples_per_pixel: 3,
        photometric: 2,
        dpi_x: 300.0,
        dpi_y: 300.0,
        width_pt: f64::from(width) * 72.0 / 300.0,
        height_pt: f64::from(height) * 72.0 / 300.0,
        strip,
        strip_offset: 0,
        ifd_offset: 0,
        fill_order: IntTag::Absent,
        g4_options: IntTag::Absent,
        date: Tag::Absent,
        text: Tag::Absent,
        positions: Tag::Absent,
        marks: Tag::Absent,
    }
}

/// The table index of pixel `j` of a stored row at 1, 4 or 8 bits (high bits first).
fn index_at(row: &[u8], bits: u8, j: usize) -> Option<u8> {
    match bits {
        1 => Some((row.get(j / 8)? >> (7 - j % 8)) & 1),
        4 => Some((row.get(j / 2)? >> if j.is_multiple_of(2) { 4 } else { 0 }) & 0x0F),
        8 => row.get(j).copied(),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };

    fn pt(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    fn size(cx: i32, cy: i32) -> Size {
        Size { cx, cy }
    }

    /// A DIB over `emf`'s bytes: the table is `emf[..table]`, the bits the rest.
    fn dib(emf: &[u8], w: i32, h: i32, bits: u16, table: usize) -> Dib<'_> {
        Dib {
            width: w,
            height: h,
            bit_count: bits,
            compression: 0,
            clr_used: 0,
            table: &emf[..table],
            bits: &emf[table..],
        }
    }

    #[test]
    fn a_cell_is_1_bit_uncompressed_1_to_most_a_side_with_every_row_inside() {
        // 9 x 3 at 1 bpp: 4 bytes a row, 12 bytes; a table of 8 bytes not read.
        let emf = [0u8; 20];
        let base = Base::of(&emf);
        let cell = read_cell(&dib(&emf, 9, -3, 1, 8), 16, base).unwrap();
        let source = cell.source(BLACK, Rgb { r: 1, g: 2, b: 3 });
        assert_eq!((source.width, source.height, source.top_down), (9, 3, true));
        assert_eq!(
            source.bits,
            Bits::Dib {
                span: Span { start: 8, len: 12 },
                stride: 4,
                pixels: Pixels::Indexed {
                    bits: 1,
                    table: vec![BLACK, Rgb { r: 1, g: 2, b: 3 }],
                },
            }
        );
        // Each side 1 ..= most; short bits; another depth or a compression.
        for (w, h, bits) in [
            (0, 3, 1),
            (9, 0, 1),
            (17, 1, 1),
            (1, -17, 1),
            (9, 4, 1),
            (2, 2, 4),
        ] {
            assert_eq!(
                read_cell(&dib(&emf, w, h, bits, 8), 16, base),
                Err(Unreadable),
                "{w} x {h} at {bits}"
            );
        }
        let mut packed = dib(&emf, 9, 3, 1, 8);
        packed.compression = 3;
        assert_eq!(read_cell(&packed, 16, base), Err(Unreadable));
    }

    #[test]
    fn each_way_of_painting_is_held_to_its_bytes_as_written_at_the_limit_and_one_past() {
        use crate::limits::MAX_EMF_PICTURE_BYTES;
        let crop = |w, h| Crop { x: 0, y: 0, w, h };
        let invert = How::Invert {
            polygon: Path(Vec::new()),
            rule: Rule::EvenOdd,
        };
        // 3 bytes a pixel: 20 000 x 4 473 is the most of that width, whatever the source's depth.
        for how in [How::Image, How::Multiply, invert] {
            assert_eq!(
                how.written_bytes(crop(20_000, 4_473)),
                268_380_000,
                "{how:?}"
            );
            assert!(how.fits(crop(20_000, 4_473)), "{how:?}");
            assert!(!how.fits(crop(20_000, 4_474)), "{how:?}");
        }
        // ALPHABLEND, colour and alpha: 4 bytes a pixel, 8 192 x 8 192 exactly at the limit.
        assert_eq!(
            How::Alpha.written_bytes(crop(8_192, 8_192)),
            MAX_EMF_PICTURE_BYTES
        );
        assert!(How::Alpha.fits(crop(8_192, 8_192)));
        assert!(!How::Alpha.fits(crop(8_192, 8_193)));
        // An image mask, a bit a pixel and rows padded to a byte: 9 pixels are 2 bytes.
        let mask = How::Stencil {
            on: Rgb { r: 0, g: 0, b: 0 },
            paint: Rgb { r: 0, g: 0, b: 0 },
        };
        assert_eq!(mask.written_bytes(crop(9, 3)), 6);
        assert!(mask.fits(crop(20_000, 20_000)));
        assert!(mask.fits(crop(8, 268_435_456)));
        assert!(!mask.fits(crop(9, 134_217_729)));
    }

    #[test]
    fn a_span_is_found_inside_its_base_only() {
        let base = [0u8; 16];
        assert_eq!(
            Span::within(Base::of(&base), &base[4..10]),
            Some(Span { start: 4, len: 6 })
        );
        assert_eq!(Span { start: 4, len: 6 }.of(&base), Some(&base[4..10]));
        let other = [0u8; 4];
        assert_eq!(
            Span::within(Base::of(&base), &other).filter(|s| s.start < 16),
            None
        );
        assert_eq!(Span { start: 12, len: 6 }.of(&base), None);
        assert_eq!(
            Span {
                start: usize::MAX,
                len: 2
            }
            .of(&base),
            None
        );
    }

    #[test]
    fn a_source_cut_inside_past_negative_and_empty() {
        let inside = Crop {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
        };
        assert_eq!(cut(4, 6, pt(1, 2), size(3, 4)), Cut::Inside(inside));
        assert_eq!(
            cut(4, 6, pt(0, 0), size(4, 6)),
            Cut::Inside(Crop {
                x: 0,
                y: 0,
                w: 4,
                h: 6
            })
        );
        // The 5 STRETCHDIBITS: xSrc 0, ySrc past, the picture's own size.
        assert_eq!(
            cut(4, 6, pt(0, 5), size(4, 6)),
            Cut::Whole(Crop {
                x: 0,
                y: 0,
                w: 4,
                h: 6
            })
        );
        assert_eq!(cut(4, 6, pt(1, 5), size(3, 2)), Cut::Unsupported);
        assert_eq!(cut(4, 6, pt(0, 3), size(4, 4)), Cut::Unsupported);
        assert_eq!(cut(4, 6, pt(-1, 0), size(4, 6)), Cut::Unsupported);
        assert_eq!(cut(4, 6, pt(0, 0), size(4, -6)), Cut::Unsupported);
        assert_eq!(cut(4, 6, pt(0, 0), size(0, 6)), Cut::Empty);
        assert_eq!(
            cut(0x7FFF_FFFF, 6, pt(i32::MAX, 0), size(i32::MAX, 1)),
            Cut::Unsupported
        );
    }

    #[test]
    fn an_8_bpp_picture_reads_through_its_table_and_a_short_one_is_black() {
        // Two table entries (red, green), a 3 x 2 bottom-up picture: stored row 0 is the bottom.
        let mut emf = vec![0, 0, 255, 0, 0, 255, 0, 0];
        emf.extend([0, 1, 2, 0, 1, 1, 0, 0]);
        let d = dib(&emf, 3, 2, 8, 8);
        let s = read_dib(&d, 0, Base::of(&emf)).unwrap();
        assert_eq!(s.bits_a_pixel(), 8);
        let mut out = Vec::new();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        assert_eq!(
            out,
            [0, 255, 0, 0, 255, 0, 255, 0, 0],
            "top = the last stored row"
        );
        s.rgb_row(&emf, 1, &mut out).unwrap();
        assert_eq!(
            out,
            [255, 0, 0, 0, 255, 0, 0, 0, 0],
            "index 2 past the table: black"
        );
        assert_eq!(s.rgb_row(&emf, 2, &mut out), None);
    }

    #[test]
    fn clr_used_narrows_the_table() {
        let mut emf = vec![0, 0, 255, 0, 0, 255, 0, 0];
        emf.extend([1, 0, 0, 0]);
        let mut d = dib(&emf, 1, 1, 8, 8);
        d.clr_used = 1;
        let s = read_dib(&d, 0, Base::of(&emf)).unwrap();
        let mut out = Vec::new();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        assert_eq!(out, [BLACK.r, BLACK.g, BLACK.b]);
    }

    #[test]
    fn one_and_four_bits_read_high_bits_first() {
        // 1 bpp, 9 wide: two table entries black, white; row 0b1000_0000, 0b1000_0000.
        let mut emf = vec![0, 0, 0, 0, 255, 255, 255, 0];
        emf.extend([0x80, 0x80, 0, 0]);
        let s = read_dib(&dib(&emf, 9, 1, 1, 8), 0, Base::of(&emf)).unwrap();
        let mut out = Vec::new();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        let whites: Vec<usize> = (0..9).filter(|i| out[3 * i] == 255).collect();
        assert_eq!(whites, [0, 8]);
        // 4 bpp, 3 wide: indices 1, 0, 1.
        let mut emf = vec![0, 0, 0, 0, 255, 255, 255, 0];
        emf.extend([0x10, 0x10, 0, 0]);
        let s = read_dib(&dib(&emf, 3, 1, 4, 8), 0, Base::of(&emf)).unwrap();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        assert_eq!(out, [255, 255, 255, 0, 0, 0, 255, 255, 255]);
    }

    #[test]
    fn twenty_four_and_thirty_two_bits_are_bgr_and_the_high_byte_is_not_read() {
        let emf = [1, 2, 3, 4, 5, 6, 0, 0];
        let s = read_dib(&dib(&emf, 2, 1, 24, 0), 0, Base::of(&emf)).unwrap();
        let mut out = Vec::new();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        assert_eq!(out, [3, 2, 1, 6, 5, 4]);
        let emf = [1, 2, 3, 99, 5, 6, 7, 0];
        let s = read_dib(&dib(&emf, 2, 1, 32, 0), 0, Base::of(&emf)).unwrap();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        assert_eq!(out, [3, 2, 1, 7, 6, 5]);
    }

    #[test]
    fn compression_3_needs_32_bits_and_the_three_masks() {
        let mut emf = MASKS.to_vec();
        emf.extend([1, 2, 3, 4]);
        let mut d = dib(&emf, 1, 1, 32, 12);
        d.compression = BI_BITFIELDS;
        assert!(read_dib(&d, 0, Base::of(&emf)).is_ok());
        let mut other = emf.clone();
        other[2] = 0xFE;
        let mut d = dib(&other, 1, 1, 32, 12);
        d.compression = BI_BITFIELDS;
        assert_eq!(read_dib(&d, 0, Base::of(&other)), Err(Unreadable));
        let mut d = dib(&emf, 1, 1, 24, 12);
        d.compression = BI_BITFIELDS;
        assert_eq!(read_dib(&d, 0, Base::of(&emf)), Err(Unreadable));
        let mut d = dib(&emf, 1, 1, 32, 12);
        d.compression = 1;
        assert_eq!(read_dib(&d, 0, Base::of(&emf)), Err(Unreadable));
    }

    #[test]
    fn sixteen_bits_a_table_usage_and_short_bits_are_unreadable() {
        let emf = [0u8; 8];
        assert_eq!(
            read_dib(&dib(&emf, 2, 1, 16, 0), 0, Base::of(&emf)),
            Err(Unreadable)
        );
        assert_eq!(
            read_dib(&dib(&emf, 2, 1, 24, 0), 1, Base::of(&emf)),
            Err(Unreadable)
        );
        assert_eq!(
            read_dib(&dib(&emf, 2, 2, 24, 0), 0, Base::of(&emf)),
            Err(Unreadable)
        );
        // Bits that are not in the EMF given.
        let elsewhere = [0u8; 8];
        assert_eq!(
            read_dib(&dib(&elsewhere, 2, 1, 24, 0), 0, Base::of(&emf)),
            Err(Unreadable)
        );
    }

    #[test]
    fn a_crop_counts_stored_rows_from_the_bottom_and_a_top_down_dib_from_the_top() {
        // 1 x 3 at 8 bpp, table: index i is grey i * 100; stored rows 0, 1, 2 hold 0, 1, 2.
        let mut emf = vec![0, 0, 0, 0, 100, 100, 100, 0, 200, 200, 200, 0];
        emf.extend([0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0]);
        let grey = |s: &Source, i: u32| {
            let mut out = Vec::new();
            s.rgb_row(&emf, i, &mut out).unwrap();
            out[0]
        };
        let up = read_dib(&dib(&emf, 1, 3, 8, 12), 0, Base::of(&emf)).unwrap();
        let part = up.clone().cropped(Crop {
            x: 0,
            y: 1,
            w: 1,
            h: 2,
        });
        assert_eq!([grey(&part, 0), grey(&part, 1)], [200, 100]);
        let down = read_dib(&dib(&emf, 1, -3, 8, 12), 0, Base::of(&emf)).unwrap();
        assert!(down.top_down);
        let part = down.cropped(Crop {
            x: 0,
            y: 1,
            w: 1,
            h: 2,
        });
        assert_eq!([grey(&part, 0), grey(&part, 1)], [100, 200]);
        assert_eq!(grey(&up, 0), 200);
    }

    #[test]
    fn a_crop_takes_columns_from_x() {
        let emf = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0];
        let s = read_dib(&dib(&emf, 3, 1, 24, 0), 0, Base::of(&emf))
            .unwrap()
            .cropped(Crop {
                x: 1,
                y: 0,
                w: 2,
                h: 1,
            });
        let mut out = Vec::new();
        s.rgb_row(&emf, 0, &mut out).unwrap();
        assert_eq!(out, [6, 5, 4, 9, 8, 7]);
    }
}

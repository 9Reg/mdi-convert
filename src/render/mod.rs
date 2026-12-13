//! `render` (spec 0001 §4.2): a page drawn to a PNG. So far the two parts that draw nothing: the PNG
//! writer ([`png`], §4.2: 8-bit RGB, an `sRGB` chunk, nothing else) and the area average ([`scale`],
//! MDI-FORMAT §13.7) that takes a composed page to another dpi.
//!
//! [`render`] is the whole-file entry: one page of a file read whole, to the bytes of a PNG. So far a
//! picture page's decoded pixels with its marks (a note's
//! text is S6), and a vector page's drawing list ([`vector`], S4): fills, strokes and clip
//! rectangles (S4); dashes, masks, pictures and pattern brushes (S5). Text and marks on vector pages
//! (S6) are not drawn yet.

use crate::container::{Document, Page, PageKind, Tag};
use crate::convert::Bug;
use crate::draw::{Sheet as DrawSheet, draw_page_with};
use crate::emf;
use crate::font::Faces;
use crate::font::search::Search;
use crate::marks::area::Sheet;
use crate::marks::{Mark, PageMarks, Reader};
use crate::ole2::Ole2;
use crate::raster::{self, Bitmap, Colour, Decoder};
use crate::refusal::{Code, Refusal};
use marks::{Canvas, MarkError};
use png::{PngError, PngWriter};
use scale::{Enlarge, Scaler};

pub mod charge;
pub mod cut;
mod marks;
#[doc(hidden)]
pub use marks::take_last_charge as marks_charge_taken;
pub mod png;
pub mod scale;
pub mod vector;

/// The most pages a file has (spec 0001 §8), so the most `--page` can be.
pub const MAX_PAGE: u32 = 10_000;
/// The most dpi of `--dpi`.
pub const MAX_DPI: u32 = 2_400;

/// What a render is asked for besides the input.
#[derive(Debug)]
pub struct RenderOptions {
    /// The page, counted from 1.
    pub page: u32,
    /// The output's dots per inch.
    pub dpi: u32,
    /// The search of the machine's fonts, as a conversion has it (drawn text comes in a later slice).
    pub search: Option<Search>,
}

/// How a render came out.
#[derive(Debug, PartialEq, Eq)]
pub enum Rendered {
    /// The PNG's bytes.
    Png(Vec<u8>),
    /// The file or the page is refused (spec 0001 §7): no PNG.
    Refused(Refusal),
    /// `page` is past the last: the caller's mistake, not the file's (exit 2).
    PastEnd {
        /// How many pages the file has.
        pages: usize,
    },
}

/// The pixels of the PNG for `page` at `dpi`, as the rule of spec 0001 §4.2 sizes it. A picture page is `round(N x d / dpi)` a
/// side, N itself when `d` is that side's dpi; a vector page `round(side in points x d / 72)`; at least
/// 1 each. The caps are not applied here.
#[must_use]
pub fn output_size(page: &Page<'_>, dpi: u32) -> (u64, u64) {
    let d = f64::from(dpi);
    let side = |n: f64| -> u64 {
        // A float to an integer saturates; a size that large is past every cap.
        (n.round() as u64).max(1)
    };
    if page.kind == PageKind::Vector {
        (
            vector_side(page.width_pt, dpi),
            vector_side(page.height_pt, dpi),
        )
    } else {
        let axis = |pixels: u32, own: f64| {
            if own == d {
                u64::from(pixels).max(1)
            } else {
                side(f64::from(pixels) * d / own)
            }
        };
        (axis(page.width, page.dpi_x), axis(page.height, page.dpi_y))
    }
}

/// The pixels of a vector page's side of `points` at `dpi` (spec 0001 §4.2): `round(points x dpi /
/// 72)`, at least 1. A side that is not a number is 1; one too large saturates (past every cap).
#[must_use]
pub fn vector_side(points: f64, dpi: u32) -> u64 {
    // A float to an integer saturates; NaN is 0.
    ((points * f64::from(dpi) / 72.0).round() as u64).max(1)
}

/// The pixels of `page` at [`charge::FLOOR_DPI`] by §4.2's rule ([`output_size`]): the floor of
/// `render`'s marks time (spec 0001 §8, "`render`'s marks").
fn floor_of(page: &Page<'_>) -> u64 {
    let (w, h) = output_size(page, charge::FLOOR_DPI);
    w.saturating_mul(h)
}

/// The caps of the output (spec 0001 §8): 20,000 a side and 120 Mpx.
fn within_caps(width: u64, height: u64) -> bool {
    width <= u64::from(png::MAX_SIDE)
        && height <= u64::from(png::MAX_SIDE)
        && width.saturating_mul(height) <= png::MAX_PIXELS
}

/// Why a page could not be drawn: the input's refusal, or this program's bug.
enum Stop {
    Refused(Refusal),
    Bug(Bug),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::Refused(refusal)
    }
}

impl From<PngError> for Stop {
    fn from(error: PngError) -> Stop {
        match error {
            PngError::Size => Stop::Bug(Bug("a render output of a size the caps let by")),
            PngError::Memory => Stop::Refused(Refusal::new(
                Code::TooLarge,
                "render output could not be reserved",
            )),
            PngError::Bug(what) => Stop::Bug(Bug(what)),
        }
    }
}

impl From<scale::ScaleError> for Stop {
    fn from(error: scale::ScaleError) -> Stop {
        match error {
            scale::ScaleError::Memory => Stop::Refused(Refusal::new(
                Code::TooLarge,
                "render output could not be reserved",
            )),
            scale::ScaleError::Size => Stop::Bug(Bug("a render scale of a size the caps let by")),
            scale::ScaleError::Bug(what) => Stop::Bug(Bug(what)),
        }
    }
}

/// Renders page `options.page` of `input`, an MDI file read whole, to a PNG (spec 0001 §4.2).
///
/// Only the container and the page asked for are looked at: another page's fault is not this
/// render's. A page past the last is [`Rendered::PastEnd`], decided before anything is decoded.
///
/// # Errors
///
/// [`Bug`]: this program's fault, which no input reaches (exit 1).
pub fn render(input: &[u8], options: RenderOptions) -> Result<Rendered, Bug> {
    let doc = match Document::parse(input) {
        Ok(doc) => doc,
        Err(refusal) => return Ok(Rendered::Refused(refusal)),
    };
    let index = usize::try_from(options.page)
        .ok()
        .and_then(|n| n.checked_sub(1));
    let Some((index, page)) = index.and_then(|i| doc.pages.get(i).map(|p| (i, p))) else {
        return Ok(Rendered::PastEnd {
            pages: doc.pages.len(),
        });
    };
    let n = index + 1;
    let (width, height) = output_size(page, options.dpi);
    if !within_caps(width, height) {
        return Ok(Rendered::Refused(
            Refusal::new(Code::TooLarge, format!("render output {width} x {height}")).with_page(n),
        ));
    }
    // Both are within 20,000 now.
    let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err(Bug("a render output past the caps"));
    };
    let drawn = match page.kind {
        PageKind::Vector => vector_page(&doc, page, (width, height), options.dpi, options.search),
        _ => picture_page(&doc, page, (width, height), options.search),
    };
    match drawn {
        Ok(png) => Ok(Rendered::Png(png)),
        Err(Stop::Refused(refusal)) => Ok(Rendered::Refused(match refusal.page {
            Some(_) => refusal,
            None => refusal.with_page(n),
        })),
        Err(Stop::Bug(bug)) => Err(bug),
    }
}

impl From<vector::VectorError> for Stop {
    fn from(error: vector::VectorError) -> Stop {
        match error {
            vector::VectorError::TooLarge(what) => {
                Stop::Refused(Refusal::new(Code::TooLarge, what))
            }
            vector::VectorError::Memory => Stop::Refused(Refusal::new(
                Code::TooLarge,
                "render output could not be reserved",
            )),
            vector::VectorError::Bug(what) => Stop::Bug(Bug(what)),
        }
    }
}

/// A vector page (34719), as a conversion draws it (`convert.rs`'s vector page): the document's
/// faces with the caller's search and the pre-pass, the strip inflated, its records walked into the
/// drawing list, which [`vector::draw`] draws at `dpi`; its rows to the PNG.
fn vector_page(
    doc: &Document<'_>,
    page: &Page<'_>,
    size: (u32, u32),
    dpi: u32,
    search: Option<Search>,
) -> Result<Vec<u8>, Stop> {
    let mut faces = faces_of(doc, search, true);
    let mut emfs = emf::Reader::new();
    let strip = emfs.inflate(page)?;
    let turn = strip.header().turn;
    let list = {
        let mut records = emfs.records(strip.emf())?;
        draw_page_with(&mut records, turn, DrawSheet::of(page), &mut faces)?
    };
    // The EMF is kept: the list's pictures name their samples in it.
    let (width, height) = size;
    let drawn = vector::draw(&list, strip.emf(), width, height, dpi)?;
    drop(list);
    drop(strip);
    // Read as if the page were alone, after the list and the EMF are gone (mdi-65 D4).
    let mut read = Reader::new().read_page(page);
    let drawable = match &mut read {
        PageMarks::Read(m) if m.list.iter().any(|m| !matches!(m, Mark::Unsupported(_))) => {
            Some(&mut m.list)
        }
        _ => None,
    };
    if let Some(list) = drawable {
        return vector_marks(drawn, list, page, size, dpi, &mut faces);
    }
    let mut png = PngWriter::new(width, height)?;
    let mut row = Vec::new();
    row.try_reserve_exact(3 * width as usize)
        .map_err(|_| Refusal::new(Code::TooLarge, "render row could not be reserved"))?;
    for y in 0..height {
        drawn.rgb_row(y, &mut row);
        png.row(&row)?;
    }
    Ok(png.finish()?)
}

/// The document's faces as a conversion makes them: tag 37680's fonts, the caller's search, and
/// for a vector page (`prepass`) the pre-pass. A picture page's notes are Unicode and read no
/// codes, so it is not run for one (spec 0001 §8, `render`).
fn faces_of(doc: &Document<'_>, search: Option<Search>, prepass: bool) -> Faces {
    let mut ole2 = match doc.ole2 {
        Tag::Present(bytes) => Some(Ole2::open(bytes)),
        Tag::Absent | Tag::Unreadable(_) => None,
    };
    let mut faces = Faces::of_ole2(ole2.as_mut());
    if let Some(search) = search {
        faces = faces.searching(search);
    }
    if prepass {
        crate::convert::prepass(doc, &mut faces);
    }
    faces
}

/// A vector page's marks over its drawing, by MDI-FORMAT §13's pixel rules at `dpi` (mdi-65 D4), and
/// the rows to the PNG. The marks are read at the page's own dpi, as the PDF reads them, and a
/// stroke's points (page pixels) are scaled by `dpi` over the page's: the PDF puts page pixel p at
/// p × 72 / dpi points, the output's d / 72 a point puts it at p × d / dpi, so both place a mark
/// alike, and a point is refused (2^24 page pixels) as in the PDF *(Claude's call)*. Their boxes in
/// 1/1000 inch and tips in 1/2540 inch are taken at `dpi` by the [`Sheet`]. The canvas is the
/// drawing's own bytes packed to RGB ([`vector::Drawn::into_rgb`]): nothing is allocated for it.
fn vector_marks(
    drawn: vector::Drawn,
    list: &mut [Mark],
    page: &Page<'_>,
    size: (u32, u32),
    dpi: u32,
    faces: &mut Faces,
) -> Result<Vec<u8>, Stop> {
    let (width, height) = size;
    if (drawn.width(), drawn.height()) != size {
        return Err(Stop::Bug(Bug("a vector page drawn at another size")));
    }
    let d = f64::from(dpi);
    let dpis = [page.dpi_x, page.dpi_y];
    if !dpis.iter().all(|v| v.is_finite() && *v > 0.0) {
        return Err(Stop::Bug(Bug("a page's dpi the container does not give")));
    }
    let scale = dpis.map(|own| d / own);
    for mark in list.iter_mut() {
        if let Mark::Stroke(s) = mark {
            for p in &mut s.points {
                *p = [p[0] * scale[0], p[1] * scale[1]];
            }
        }
    }
    let mut canvas = Canvas {
        width: width as usize,
        height: height as usize,
        rgb: drawn.into_rgb(),
    };
    if canvas.rgb.len() != 3 * canvas.width * canvas.height {
        return Err(Stop::Bug(Bug("a vector page's pixels not of its size")));
    }
    let sheet = Sheet {
        width: i64::from(width),
        height: i64::from(height),
        dpi_x: d,
        dpi_y: d,
    };
    marks::draw(&mut canvas, list, sheet, 0, floor_of(page), faces)?;
    let mut png = PngWriter::new(width, height)?;
    for row in canvas.rgb.chunks_exact(3 * canvas.width.max(1)) {
        png.row(row)?;
    }
    Ok(png.finish()?)
}

impl From<MarkError> for Stop {
    fn from(error: MarkError) -> Stop {
        match error {
            MarkError::Memory(what) => Stop::Refused(Refusal::new(Code::TooLarge, what)),
            MarkError::Bug(what) => Stop::Bug(Bug(what)),
        }
    }
}

/// Where a picture page's rows go: the PNG (through the average), or the page composed whole for
/// its marks.
trait Rows {
    /// Takes the next source row (R, G, B); false once no more rows are used.
    fn row(&mut self, rgb: &[u8]) -> Result<bool, Stop>;
}

impl Rows for Canvas {
    fn row(&mut self, rgb: &[u8]) -> Result<bool, Stop> {
        if rgb.len() != 3 * self.width || self.rgb.len() + rgb.len() > self.rgb.capacity() {
            return Err(Stop::Bug(Bug("a page row past the composed page")));
        }
        self.rgb.extend_from_slice(rgb);
        Ok(true)
    }
}

/// The rows of a picture page on their way to the PNG: scaled when the size is not the page's own.
struct Out {
    scaler: Option<Scaler>,
    png: PngWriter,
}

impl Rows for Out {
    fn row(&mut self, rgb: &[u8]) -> Result<bool, Stop> {
        let Some(scaler) = self.scaler.as_mut() else {
            self.png.row(rgb)?;
            return Ok(true);
        };
        scaler.push_row(rgb)?;
        while let Some(row) = scaler.next_row() {
            self.png.row(row)?;
        }
        Ok(scaler.rows_left() > 0)
    }
}

/// A picture page's decoded pixels with its marks over them, at `size`. With no mark to draw its
/// rows stream to the PNG and none is held; with one, the page is composed whole at its own pixels
/// (§8: its pixels, 345 MiB at most, on top of the render's sum), the marks drawn over it
/// ([`marks::draw`]), and its rows then go to the PNG.
fn picture_page(
    doc: &Document<'_>,
    page: &Page<'_>,
    size: (u32, u32),
    search: Option<Search>,
) -> Result<Vec<u8>, Stop> {
    // Read as if the page were alone: no file totals carried from other pages (mdi-65 D4).
    let read = Reader::new().read_page(page);
    let list: &[Mark] = read.as_ref();
    if list.iter().all(|m| matches!(m, Mark::Unsupported(_))) {
        return picture_rows(doc, page, size, None);
    }
    let bytes = 3 * u64::from(page.width) * u64::from(page.height);
    if bytes > 3 * crate::limits::MAX_PICTURE_PIXELS {
        return Err(Stop::Bug(Bug("a picture page past the container's pixels")));
    }
    let canvas = Canvas::new(page.width, page.height)
        .ok_or_else(|| Refusal::new(Code::TooLarge, "the composed page could not be reserved"))?;
    // The notes' face is chosen as a conversion chooses it; with no note, none is opened.
    let mut faces = if list.iter().any(|m| matches!(m, Mark::Note(_))) {
        faces_of(doc, search, false)
    } else {
        Faces::open(None)
    };
    picture_rows(doc, page, size, Some((canvas, list, &mut faces)))
}

/// The page's rows to the PNG at `size`, through `marked` (the composed page and its marks) when
/// there is one.
fn picture_rows(
    doc: &Document<'_>,
    page: &Page<'_>,
    size: (u32, u32),
    marked: Option<(Canvas, &[Mark], &mut Faces)>,
) -> Result<Vec<u8>, Stop> {
    let (width, height) = size;
    let png = PngWriter::new(width, height)?;
    let scaler = if (width, height) == (page.width, page.height) {
        None
    } else {
        Some(Scaler::new(
            page.width,
            page.height,
            width,
            height,
            Enlarge::Average,
        )?)
    };
    let mut out = Out { scaler, png };
    match marked {
        None => {
            decode_rows(doc, page, &mut out)?;
        }
        Some((mut canvas, list, faces)) => {
            let drawn = decode_rows(doc, page, &mut canvas)?;
            let sheet = Sheet {
                width: i64::from(page.width),
                height: i64::from(page.height),
                dpi_x: page.dpi_x,
                dpi_y: page.dpi_y,
            };
            marks::draw(&mut canvas, list, sheet, drawn, floor_of(page), faces)?;
            for row in canvas.rgb.chunks_exact(3 * canvas.width.max(1)) {
                if !out.row(row)? {
                    break;
                }
            }
        }
    }
    if out.scaler.as_ref().is_some_and(|s| s.rows_left() > 0) {
        return Err(Stop::Bug(Bug("the picture ended before its output")));
    }
    Ok(out.png.finish()?)
}

/// Decodes the page's picture into `rows`; its `BLCT` shapes' drawn pixels (0 for other pages),
/// which its marks add to (spec 0001 §8, "Work").
fn decode_rows(doc: &Document<'_>, page: &Page<'_>, rows: &mut impl Rows) -> Result<u64, Stop> {
    match page.kind {
        PageKind::G4 => bitmap_rows(&raster::decode_g4(page)?, rows).map(|()| 0),
        PageKind::Blc => {
            let opened = match doc.ole2 {
                Tag::Present(bytes) => Some(Ole2::open(bytes)),
                Tag::Absent | Tag::Unreadable(_) => None,
            };
            let mut decoder = Decoder::with_ole2(doc, opened);
            let (bitmap, drawn) = decoder.decode_blc_drawn(page)?;
            bitmap_rows(&bitmap, rows).map(|()| drawn)
        }
        PageKind::Ptc => ptc_rows(page, rows).map(|()| 0),
        PageKind::Vector => Err(Stop::Bug(Bug("a vector page has no picture"))),
    }
}

/// A bilevel page: bit 1 is ink (0 in all three channels), bit 0 paper (255).
fn bitmap_rows(bitmap: &Bitmap, out: &mut impl Rows) -> Result<(), Stop> {
    let width = bitmap.width() as usize;
    let mut rgb = Vec::new();
    rgb.try_reserve_exact(3 * width)
        .map_err(|_| Refusal::new(Code::TooLarge, "render row could not be reserved"))?;
    for y in 0..bitmap.height() {
        let row = bitmap
            .row(y)
            .ok_or(Stop::Bug(Bug("a bitmap row is missing")))?;
        rgb.clear();
        for x in 0..width {
            let byte = row.get(x / 8).copied().unwrap_or(0);
            let v = if (byte >> (7 - x % 8)) & 1 == 1 {
                0
            } else {
                255
            };
            rgb.extend_from_slice(&[v, v, v]);
        }
        if !out.row(&rgb)? {
            break;
        }
    }
    Ok(())
}

/// A 34720 page: its rows as they decode, grey in all three channels.
fn ptc_rows(page: &Page<'_>, out: &mut impl Rows) -> Result<(), Stop> {
    let mut picture = raster::decode_ptc(page)?;
    let (stride, colour) = (picture.stride().max(1), picture.colour());
    let mut rgb = Vec::new();
    rgb.try_reserve_exact(3 * picture.width() as usize)
        .map_err(|_| Refusal::new(Code::TooLarge, "render row could not be reserved"))?;
    while let Some(rows) = picture.next_rows()? {
        for row in rows.chunks_exact(stride) {
            let more = match colour {
                Colour::Rgb => out.row(row)?,
                Colour::Grey => {
                    rgb.clear();
                    for &v in row {
                        rgb.extend_from_slice(&[v, v, v]);
                    }
                    out.row(&rgb)?
                }
            };
            if !more {
                return Ok(());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

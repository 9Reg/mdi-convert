//! A vector page's drawing list drawn into pixels (spec 0001 §4.2, mdi-65 D1, D2) by tiny-skia.
//!
//! Device pixels go to output pixels by `scale(d / 72) · page.matrix`: the list's `cm` (device
//! pixels to the turned page's points, y down) then points to pixels. The map must be finite and a
//! quarter turn (one of the four the list makes); anything else is a list `draw_page` does not make,
//! a [`VectorError::Bug`].
//!
//! Each drawing, in order: a clip rectangle of no area draws nothing. The box a shape is drawn
//! against is the clip rectangle (output pixels) met with the page grown by [`MARGIN`] on each side
//! (tiny-skia draws nothing of a path whose bounds pass `i32`, `scan/path_aa.rs:35-45`, and the
//! list's points reach 2e10 output pixels). A stroke is always its outline (tiny-skia's stroker),
//! filled non-zero, so a line under one output pixel wide is its area's coverage, never tiny-skia's
//! hairline *(Claude's call)*. A fill or an outline wholly inside the box is filled as it is,
//! anti-aliased; one that is not is cut to the box first ([`super::cut`]).
//!
//! A dashed stroke is cut into its "on" runs by [`dash`] (§8 "Dashes"), each run stroked as above;
//! a period under 1/4 output pixel along either axis is drawn solid.
//!
//! A drawing under clip pieces is drawn through the page's one mask ([`mask`], §8 "Clip masks"),
//! built and charged at the first drawing under a set of pieces other than the one it holds; its
//! box is also met with the mask's live box, outside which the mask is 0. The SRCINVERT trio's
//! polygon is one more piece for its drawing, built each time and never held.
//!
//! A picture is its box filled with its pixels, after the drawing's shapes ([`picture`]); a strip
//! that does not decode is left out and counted ([`Drawn::left_out`]). A pattern brush's fill is
//! its cell repeated from the brush origin, 1 device pixel a sample (`Drawer::tiled`).
//!
//! A text run is its glyphs' outlines, read by skrifa and filled after the drawing's shapes and before
//! its picture, through the same box and mask ([`text`]). Every unit of work is charged to the page's
//! [`Meter`] before it is done (§8's `render` of a vector page row): a box's pixels drawn through the
//! mask at [`crate::render::charge::SLOW_PIXEL_WEIGHT`] each (9Reg's ruling of 2026-12-11), as a
//! pattern brush or as a picture at [`crate::render::charge::SHADED_PIXEL_WEIGHT`] (mdi-68 F4),
//! others at 1; past its total the page is
//! [`VectorError::TooLarge`] and no PNG is made.

use tiny_skia::{
    FillRule, IntSize, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, PathStroker, Pixmap,
    Stroke, Transform,
};

use super::charge::{
    FILL, FLOOR_DPI, Meter, ScanBuf, box_pixels, charge_scan, partial_pixels, tiles,
};
use super::cut::{self, Affine};
use crate::draw::{self, Cap, Join, Rgb, Rule, Segment};

/// Output pixels the page is grown by on each side for the box a shape is drawn against *(Claude's
/// call)*: wide enough that nothing drawn inside the page is cut short by it (a cut edge out there is
/// never seen), small enough that every point inside it is far inside `i32`.
pub const MARGIN: f64 = 1024.0;

/// The largest number a list holds (spec 0001 §3d): a value past it is not one `draw_page` makes.
const MAX_NUMBER: f64 = 1_000_000.0;

/// Why a page could not be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorError {
    /// The page's work passed its total, or a cut shape had too many points: `too-large`.
    TooLarge(&'static str),
    /// The pixels could not be reserved: `too-large`.
    Memory,
    /// A list `draw_page` does not make, or a size the caps let by: this program's fault.
    Bug(&'static str),
}

/// A vector page drawn: its pixels, the pictures left out and the work charged.
pub struct Drawn {
    pixmap: Pixmap,
    /// Pictures left out, as the PDF leaves them out: record 123's strips that do not decode.
    pub left_out: u64,
    /// Units charged.
    pub used: u64,
    /// Pixels charged at [`crate::render::charge::SLOW_PIXEL_WEIGHT`] or
    /// [`crate::render::charge::SHADED_PIXEL_WEIGHT`] (each one, not its units).
    pub slow: u64,
}

impl Drawn {
    /// Output width.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    /// Output height.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// Row `y` as RGB, 3 bytes a pixel, into `out` (cleared first); nothing past the last row. Every
    /// pixel is opaque (white paper, opaque paint), so its premultiplied channels are the colour.
    pub fn rgb_row(&self, y: u32, out: &mut Vec<u8>) {
        out.clear();
        let w = self.pixmap.width() as usize;
        let start = (y as usize).saturating_mul(w);
        if let Some(row) = self.pixmap.pixels().get(start..start.saturating_add(w)) {
            for p in row {
                out.extend_from_slice(&[p.red(), p.green(), p.blue()]);
            }
        }
    }

    /// The pixels as RGB, 3 bytes a pixel, rows top down, packed in place in the pixmap's own bytes
    /// (as [`Drawn::rgb_row`] gives them: every pixel is opaque). Nothing is allocated: the bytes
    /// keep the pixmap's 4 a pixel of capacity, so a page's marks are drawn with no memory beyond
    /// its output's (spec 0001 §8).
    pub(crate) fn into_rgb(self) -> Vec<u8> {
        let mut data = self.pixmap.take();
        let n = data.len() / 4;
        // Pixel i moves from 4 i to 3 i, front to back: its bytes are read before any later
        // pixel's write reaches them.
        for i in 0..n {
            data.copy_within(4 * i..4 * i + 3, 3 * i);
        }
        data.truncate(3 * n);
        data
    }
}

/// tiny-skia's path of a list's path, as built by the same `PathBuilder` that krilla builds the
/// PDF's path with (mdi-65 D1); `None` for fewer than two points, which draws nothing. A number not
/// finite or past 1e6 is a [`VectorError::Bug`].
///
/// # Errors
///
/// [`VectorError::Bug`] as above.
pub fn tiny_path(path: &draw::Path) -> Result<Option<Path>, VectorError> {
    let ok = |p: &draw::Pt| number(f64::from(p.x)) && number(f64::from(p.y));
    let mut b = PathBuilder::new();
    for s in &path.0 {
        match s {
            Segment::MoveTo(p) if ok(p) => b.move_to(p.x, p.y),
            Segment::LineTo(p) if ok(p) => b.line_to(p.x, p.y),
            Segment::CubicTo(p1, p2, p) if ok(p1) && ok(p2) && ok(p) => {
                b.cubic_to(p1.x, p1.y, p2.x, p2.y, p.x, p.y);
            }
            Segment::Close => b.close(),
            _ => return Err(BROKEN),
        }
    }
    Ok(b.finish())
}

const BROKEN: VectorError = VectorError::Bug("a vector list draw_page does not make");

fn number(v: f64) -> bool {
    v.is_finite() && v.abs() <= MAX_NUMBER
}

/// Whether every point of `path` is a number the list makes (within [`MAX_NUMBER`]).
fn points_ok(path: &draw::Path) -> bool {
    let ok = |p: &draw::Pt| number(f64::from(p.x)) && number(f64::from(p.y));
    path.0.iter().all(|s| match s {
        Segment::MoveTo(p) | Segment::LineTo(p) => ok(p),
        Segment::CubicTo(p1, p2, p) => ok(p1) && ok(p2) && ok(p),
        Segment::Close => true,
    })
}

/// Whether a pen is one the list makes (spec 0001 §8, every number within [`MAX_NUMBER`]): a width
/// over 0, a miter limit of at least 1, each dash entry a number ([`dash::Pattern::new`] checks the
/// rest: none negative, a period over 0). The one check of a stroke's numbers (mdi-65 review B6).
fn stroke_ok(s: &draw::Stroke) -> bool {
    number(f64::from(s.width))
        && s.width > 0.0
        && number(f64::from(s.miter_limit))
        && s.miter_limit >= 1.0
        && s.dash
            .as_deref()
            .is_none_or(|d| d.iter().all(|&v| number(f64::from(v))))
}

/// The map from device pixels to output pixels, `scale(dpi / 72) · matrix`, checked: finite, of a
/// quarter turn with no zero scale.
///
/// # Errors
///
/// [`VectorError::Bug`] for any other.
pub fn output_map(matrix: [f32; 6], dpi: u32) -> Result<Affine, VectorError> {
    let k = f64::from(dpi) / 72.0;
    let m = matrix.map(|v| f64::from(v) * k);
    let [a, b, c, d, ..] = m;
    let finite = m.iter().all(|v| v.is_finite());
    let straight = b == 0.0 && c == 0.0 && a != 0.0 && d != 0.0;
    let turned = a == 0.0 && d == 0.0 && b != 0.0 && c != 0.0;
    // The f32 transform too must be finite and of a quarter turn.
    let small = m.iter().all(|v| v.abs() <= f64::from(f32::MAX));
    if finite && small && (straight || turned) {
        Ok(Affine(m))
    } else {
        Err(VectorError::Bug(
            "a vector page's map is not a quarter turn",
        ))
    }
}

/// `[left, top, right, bottom]` of the device box `b` under `map` (a quarter turn: corners to
/// corners).
fn map_box(map: Affine, b: [f64; 4]) -> [f64; 4] {
    let [l, t, r, bo] = b;
    let [a, bb, c, d, e, f] = map.0;
    let x0 = a * l + c * t + e;
    let y0 = bb * l + d * t + f;
    let x1 = a * r + c * bo + e;
    let y1 = bb * r + d * bo + f;
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

fn inside(b: [f64; 4], area: [f64; 4]) -> bool {
    b[0] >= area[0] && b[1] >= area[1] && b[2] <= area[2] && b[3] <= area[3]
}

fn grow(b: [f64; 4], by: f64) -> [f64; 4] {
    [b[0] - by, b[1] - by, b[2] + by, b[3] + by]
}

fn paint_of(c: Rgb) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(c.r, c.g, c.b, 255);
    paint.anti_alias = true;
    paint
}

fn rule_of(r: Rule) -> FillRule {
    match r {
        Rule::EvenOdd => FillRule::EvenOdd,
        Rule::NonZero => FillRule::Winding,
    }
}

fn stroke_of(s: &draw::Stroke) -> Stroke {
    Stroke {
        width: s.width,
        miter_limit: s.miter_limit,
        line_cap: match s.cap {
            Cap::Butt => LineCap::Butt,
            Cap::Round => LineCap::Round,
            Cap::Square => LineCap::Square,
        },
        line_join: match s.join {
            Join::Miter => LineJoin::Miter,
            Join::Round => LineJoin::Round,
            Join::Bevel => LineJoin::Bevel,
        },
        dash: None,
    }
}

/// The meter of `page` drawn to `width` x `height`: its total is the larger of that output's and the
/// same page's at [`FLOOR_DPI`] (spec 0001 §8, 9Reg's ruling of 2026-12-11), the latter from the
/// page's size in points by §4.2's rule, not by drawing it.
#[must_use]
pub fn meter_of(page: &draw::Page, width: u32, height: u32) -> Meter {
    let floor = super::vector_side(page.width_pt, FLOOR_DPI)
        .saturating_mul(super::vector_side(page.height_pt, FLOOR_DPI));
    Meter::floored(u64::from(width) * u64::from(height), floor)
}

/// The pixels of `page`, white paper, `width` x `height` (the output's, within §8's caps) at `dpi`;
/// its pictures' samples read from `emf`, the page's inflated EMF the list was built from.
///
/// # Errors
///
/// [`VectorError::TooLarge`] past the page's work; [`VectorError::Memory`] when the pixels cannot
/// be reserved; [`VectorError::Bug`] for a list `draw_page` does not make.
pub fn draw(
    page: &draw::Page,
    emf: &[u8],
    width: u32,
    height: u32,
    dpi: u32,
) -> Result<Drawn, VectorError> {
    let map = output_map(page.matrix, dpi)?;
    let size =
        IntSize::from_wh(width, height).ok_or(VectorError::Bug("a render output of no size"))?;
    let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4)
        .map_err(|_| VectorError::Bug("a render output past the caps"))?;
    let mut data = Vec::new();
    data.try_reserve_exact(bytes)
        .map_err(|_| VectorError::Memory)?;
    // White, opaque: premultiplied 255 in every channel.
    data.resize(bytes, 255);
    let mut pixmap =
        Pixmap::from_vec(data, size).ok_or(VectorError::Bug("a pixmap of the output's size"))?;
    let mut page_drawer = Drawer {
        map,
        transform: transform_of(map),
        page: [
            -MARGIN,
            -MARGIN,
            f64::from(width) + MARGIN,
            f64::from(height) + MARGIN,
        ],
        width,
        height,
        meter: meter_of(page, width, height),
        scan_buf: ScanBuf::default(),
        left_out: 0,
    };
    let mut masks = mask::Masks::default();
    let mut outlines = text::Outlines::new(&page.fonts)?;
    for drawing in &page.drawings {
        page_drawer.drawing(page, drawing, emf, &mut pixmap, &mut masks, &mut outlines)?;
    }
    Ok(Drawn {
        pixmap,
        left_out: page_drawer.left_out,
        used: page_drawer.meter.used(),
        slow: page_drawer.meter.slow(),
    })
}

fn transform_of(map: Affine) -> Transform {
    // Checked finite and within f32 by `output_map`.
    let [a, b, c, d, e, f] = map.0.map(|v| v as f32);
    Transform::from_row(a, b, c, d, e, f)
}

/// One page's drawing state.
struct Drawer {
    map: Affine,
    transform: Transform,
    /// The page grown by [`MARGIN`], output pixels.
    page: [f64; 4],
    width: u32,
    height: u32,
    meter: Meter,
    /// Scratch for the scan's charge, kept across the page's fills.
    scan_buf: ScanBuf,
    left_out: u64,
}

/// Points of dash runs stroked together *(Claude's call)*: past it the runs held are stroked and
/// filled, so a long dashed line never holds more than this many of them.
const DASH_POINTS: usize = 1 << 16;

/// The dashed stroke's runs, stroked [`DASH_POINTS`] at a time.
struct DashOut<'a> {
    drawer: &'a mut Drawer,
    pixmap: &'a mut Pixmap,
    mask: Option<&'a Mask>,
    stroke: &'a draw::Stroke,
    area: [f64; 4],
    builder: PathBuilder,
    points: usize,
}

impl DashOut<'_> {
    fn flush(&mut self) -> Result<(), VectorError> {
        let builder = std::mem::take(&mut self.builder);
        self.points = 0;
        let Some(path) = builder.finish() else {
            return Ok(());
        };
        self.drawer
            .meter
            .path(cut::walked(&path, self.drawer.map))
            .map_err(|_| OVER)?;
        self.drawer
            .outline(&path, self.stroke, self.area, self.pixmap, self.mask)
    }
}

impl dash::Runs for DashOut<'_> {
    fn charge(&mut self, entries: u64) -> Result<(), VectorError> {
        self.drawer.meter.charge(entries).map_err(|_| OVER)
    }

    fn run(&mut self, points: &[[f64; 2]]) -> Result<(), VectorError> {
        let mut first = true;
        for p in points {
            // Inside the box, which is inside `MAX_NUMBER` grown by the pen: within f32.
            let (x, y) = (p[0] as f32, p[1] as f32);
            if first {
                self.builder.move_to(x, y);
                first = false;
            } else {
                self.builder.line_to(x, y);
            }
        }
        self.points = self.points.saturating_add(points.len());
        if self.points > DASH_POINTS {
            self.flush()?;
        }
        Ok(())
    }
}

/// `area` (output pixels) in device pixels under `map`, a quarter turn.
fn device_box(map: Affine, area: [f64; 4]) -> Result<[f64; 4], VectorError> {
    let [a, b, c, d, e, f] = map.0;
    let det = a * d - b * c;
    if det == 0.0 || !det.is_finite() {
        return Err(BROKEN);
    }
    let back = |x: f64, y: f64| {
        let (x, y) = (x - e, y - f);
        [(d * x - c * y) / det, (a * y - b * x) / det]
    };
    let p = back(area[0], area[1]);
    let q = back(area[2], area[3]);
    Ok([
        p[0].min(q[0]),
        p[1].min(q[1]),
        p[0].max(q[0]),
        p[1].max(q[1]),
    ])
}

const OVER: VectorError = VectorError::TooLarge("render of the page is past its work");

/// The map of a path already in output pixels.
const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

impl Drawer {
    fn drawing(
        &mut self,
        page: &draw::Page,
        drawing: &draw::Drawing,
        emf: &[u8],
        pixmap: &mut Pixmap,
        masks: &mut mask::Masks,
        outlines: &mut text::Outlines<'_>,
    ) -> Result<(), VectorError> {
        let clip = page.clips.get(drawing.clip).ok_or(BROKEN)?;
        // Every piece index read, even where the rectangle leaves nothing to draw (review B6).
        if clip.pieces.iter().any(|&i| i >= page.pieces.len()) {
            return Err(BROKEN);
        }
        let mut area = self.page;
        if let Some(r) = clip.rect {
            if r.iter().any(|&v| !number(v as f64)) {
                return Err(BROKEN);
            }
            let [l, t, rt, bo] = r;
            if l >= rt || t >= bo {
                return Ok(());
            }
            // Within 1e6: exact in f64.
            let [ml, mt, mr, mb] = map_box(self.map, [l as f64, t as f64, rt as f64, bo as f64]);
            area = [
                area[0].max(ml),
                area[1].max(mt),
                area[2].min(mr),
                area[3].min(mb),
            ];
        }
        if area[0] >= area[2] || area[1] >= area[3] {
            return Ok(());
        }
        let mut mask = None;
        // The SRCINVERT trio's polygon: one more piece, for all of the drawing, as in the PDF.
        let invert = match drawing.picture.as_deref() {
            Some(draw::Picture {
                how: draw::How::Invert { polygon, rule },
                ..
            }) => Some((polygon, *rule)),
            _ => None,
        };
        if !clip.pieces.is_empty() || invert.is_some() {
            // Built for a drawing with anything in it, so the build is charged where §8 says.
            let anything = !drawing.shapes.is_empty()
                || !drawing.texts.is_empty()
                || drawing.picture.is_some();
            if !anything || !self.hold(page, &clip.pieces, invert, masks)? {
                return Ok(());
            }
            let live = masks.live().map(f64::from);
            area = [
                area[0].max(live[0]),
                area[1].max(live[1]),
                area[2].min(live[2]),
                area[3].min(live[3]),
            ];
            if area[0] >= area[2] || area[1] >= area[3] {
                return Ok(());
            }
            mask = Some(
                masks
                    .mask()
                    .ok_or(VectorError::Bug("a mask held and not made"))?,
            );
        }
        for shape in &drawing.shapes {
            self.shape(shape, emf, area, pixmap, mask)?;
        }
        for text in &drawing.texts {
            self.text(text, outlines, area, pixmap, mask)?;
        }
        if let Some(p) = &drawing.picture
            && let picture::Outcome::LeftOut = self.picture(p, emf, area, pixmap, mask)?
        {
            self.left_out = self.left_out.saturating_add(1);
        }
        Ok(())
    }

    fn shape(
        &mut self,
        shape: &draw::Shape,
        emf: &[u8],
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&Mask>,
    ) -> Result<(), VectorError> {
        match &shape.paint {
            draw::Paint::Pattern(..) | draw::Paint::Fill(..) => {}
            draw::Paint::Stroke(s) => {
                if !stroke_ok(s) {
                    return Err(BROKEN);
                }
                if let Some(entries) = &s.dash {
                    let pattern = dash::Pattern::new(entries).ok_or(BROKEN)?;
                    // The shorter of the two axes' output pixels a device pixel.
                    let [a, b, c, d, ..] = self.map.0;
                    let k = (a.abs() + c.abs()).min(b.abs() + d.abs());
                    if pattern.period() * k >= 0.25 {
                        return self.dashed(shape, s, &pattern, area, pixmap, mask);
                    }
                }
            }
        }
        let Some(path) = tiny_path(&shape.path)? else {
            return Ok(());
        };
        let Some(extent) = shape.path.extent() else {
            return Ok(());
        };
        let extent = extent.map(f64::from);
        self.meter
            .path(cut::walked(&path, self.map))
            .map_err(|_| OVER)?;
        match &shape.paint {
            draw::Paint::Fill(colour, rule) => {
                let bounds = map_box(self.map, extent);
                self.meter
                    .pixels(box_pixels(bounds, self.width, self.height), mask.is_some())
                    .map_err(|_| OVER)?;
                let paint = paint_of(*colour);
                self.fill(
                    &path,
                    inside(bounds, area),
                    area,
                    &paint,
                    rule_of(*rule),
                    pixmap,
                    mask,
                )?;
            }
            draw::Paint::Stroke(s) => {
                // Its numbers checked above (`stroke_ok`).
                self.outline(&path, s, area, pixmap, mask)?;
            }
            draw::Paint::Pattern(tile, rule) => {
                self.tiled(&path, extent, tile, *rule, emf, area, pixmap, mask)?;
            }
        }
        Ok(())
    }

    /// A dashed stroke: its runs, cut to `area` grown by what the pen reaches past its line, each
    /// lot stroked as a solid stroke is.
    fn dashed(
        &mut self,
        shape: &draw::Shape,
        s: &draw::Stroke,
        pattern: &dash::Pattern,
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&Mask>,
    ) -> Result<(), VectorError> {
        // The pen is checked by `shape` (`stroke_ok`); the points here, as `tiny_path` checks a
        // solid path's, since the dasher reads the list's path itself.
        if !points_ok(&shape.path) {
            return Err(BROKEN);
        }
        // The dasher charges each line it walks, a curve's as it cuts it (`dash::Runs::charge`).
        // A cut end is a butt or a cap inside the stroke's own body; a join or a square cap left
        // out past the box reaches at most half the pen times the miter limit or sqrt 2.
        let reach = match s.join {
            Join::Miter => f64::from(s.miter_limit).max(std::f64::consts::SQRT_2),
            Join::Round | Join::Bevel => std::f64::consts::SQRT_2,
        } * f64::from(s.width)
            / 2.0;
        let device = grow(device_box(self.map, area)?, reach + 1.0);
        let map = self.map;
        let mut out = DashOut {
            drawer: self,
            pixmap,
            mask,
            stroke: s,
            area,
            builder: PathBuilder::new(),
            points: 0,
        };
        dash::dash(&shape.path, pattern, device, map, &mut out)?;
        out.flush()
    }

    /// The stroke `s` of `path` (device pixels): always its outline filled non-zero, so its
    /// coverage is its area at any width, cut or not (no hairline of tiny-skia's own below one
    /// pixel). The outline is made first (its points are the path's, charged by the caller; the
    /// path made, [`PATH`](super::charge::PATH), here), and
    /// charged as a fill before it is drawn: its own box grown by one pixel (§8; a mitred spike
    /// reaches far past the path's extent grown by half the pen, mdi-65 review B5), then its edges.
    fn outline(
        &mut self,
        path: &Path,
        s: &draw::Stroke,
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&Mask>,
    ) -> Result<(), VectorError> {
        // The outline is a path made: [`PATH`](super::charge::PATH) before the stroker runs (F3).
        self.meter.path(0).map_err(|_| OVER)?;
        let scale = PathStroker::compute_resolution_scale(&self.transform);
        let Some(outline) = path.stroke(&stroke_of(s), scale) else {
            return Ok(());
        };
        let r = outline.bounds();
        let reach = map_box(
            self.map,
            [r.left(), r.top(), r.right(), r.bottom()].map(f64::from),
        );
        self.meter
            .pixels(
                box_pixels(grow(reach, 1.0), self.width, self.height),
                mask.is_some(),
            )
            .map_err(|_| OVER)?;
        let paint = paint_of(s.color);
        self.fill(
            &outline,
            inside(reach, area),
            area,
            &paint,
            FillRule::Winding,
            pixmap,
            mask,
        )
    }

    /// The scan of `path` (to output pixels by `map`) charged before it is filled (§8, mdi-65
    /// review B1, mdi-68 re-check B N2 and N5): its edge-rows, the pairs of its edges that can
    /// cross (a glyph's too: an embedded face's outlines are the file's) ([`charge_scan`]) and, when the fill is drawn in colour (`coverage`)
    /// and its box is not charged at the slow weight already, the pixels that may get a partial
    /// coverage ([`partial_pixels`]) at the slow weight.
    ///
    /// `false` when the path's box, grown by one pixel, misses the output: the caller does not fill
    /// it, and nothing is charged. tiny-skia would draw nothing of it (`scan/path_aa.rs:35-53`: its
    /// box rounded out misses the clip; the pad holds the `f32` rounding of its points, under
    /// 1/100 pixel within the page grown by [`MARGIN`]), but only after building its blitter for
    /// each tile (re-check B N1: such a fill took 211 ns a unit charged). Else [`FILL`] for each of
    /// the output's [`tiles`] first, a fill's setup (F3).
    fn scan(
        &mut self,
        path: &Path,
        map: Affine,
        slow: bool,
        coverage: bool,
    ) -> Result<bool, VectorError> {
        let r = path.bounds();
        let b = map_box(
            map,
            [r.left(), r.top(), r.right(), r.bottom()].map(f64::from),
        );
        if box_pixels(grow(b, 1.0), self.width, self.height) == 0 {
            return Ok(false);
        }
        self.meter
            .charge(FILL.saturating_mul(tiles(self.width, self.height)))
            .map_err(|_| OVER)?;
        let px = box_pixels(b, self.width, self.height);
        if px == 0 {
            // tiny-skia drops a path whose bounds miss the output before it builds an edge.
            return Ok(true);
        }
        charge_scan(
            &mut self.meter,
            &mut self.scan_buf,
            |f| cut::pieces(path, map, f),
            b,
            self.width,
            self.height,
        )
        .map_err(|_| OVER)?;
        let e = cut::edges(path, map, self.width, self.height);
        let box_width = box_pixels([b[0], 0.0, b[2], 1.0], self.width, 1);
        if coverage && !slow {
            self.meter
                .partial(partial_pixels(&e, box_width, px))
                .map_err(|_| OVER)?;
        }
        Ok(true)
    }

    /// `path` (device pixels) filled: as it is when it is `whole`ly inside the box, else cut to
    /// `area` first; its scan charged first either way.
    #[allow(clippy::too_many_arguments)]
    fn fill(
        &mut self,
        path: &Path,
        whole: bool,
        area: [f64; 4],
        paint: &Paint<'_>,
        rule: FillRule,
        pixmap: &mut Pixmap,
        mask: Option<&Mask>,
    ) -> Result<(), VectorError> {
        if whole {
            if self.scan(path, self.map, mask.is_some(), true)? {
                pixmap.fill_path(path, paint, rule, self.transform, mask);
            }
            Ok(())
        } else {
            self.cut_fill(path, area, paint, rule, pixmap, mask, mask.is_some())
        }
    }

    /// `path` (device pixels) cut to `area` and filled; the cut charged first (`Meter::cut`), then
    /// the cut's scan (its box charged at the slow weight already when `slow`).
    #[allow(clippy::too_many_arguments)]
    fn cut_fill(
        &mut self,
        path: &Path,
        area: [f64; 4],
        paint: &Paint<'_>,
        rule: FillRule,
        pixmap: &mut Pixmap,
        mask: Option<&Mask>,
        slow: bool,
    ) -> Result<(), VectorError> {
        self.meter
            .cut(cut::walked(path, self.map))
            .map_err(|_| OVER)?;
        match cut::cut(path, self.map, area) {
            Ok(Some(cut)) => {
                if self.scan(&cut, IDENTITY, slow, true)? {
                    pixmap.fill_path(&cut, paint, rule, Transform::identity(), mask);
                }
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(cut::TooMany) => Err(VectorError::TooLarge(
                "a shape cut to its box has too many points",
            )),
        }
    }
}

pub mod dash;
mod mask;
pub mod picture;
pub(in crate::render) mod text;

#[cfg(test)]
mod tests;

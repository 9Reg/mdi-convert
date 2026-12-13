//! The record walk of a vector page (spec 0001 §3a, §3d; MDI-FORMAT §3.1, §3.2): each record of the
//! EMF moves the device context, joins the open path, or becomes a drawing in device pixels under
//! the clip in force. The page's `cm` takes device pixels to the turned page's points.
//!
//! This step draws shapes and paths with solid and dashed pens and solid brushes, BITBLT PATCOPY and
//! SMALLTEXTOUT's opaque box, each charged against the page's caps (spec 0001 §8). Pictures, text
//! and pattern brushes are counted in [`Facts::not_drawn_yet`](super::Facts::not_drawn_yet) for
//! the next thirds.
//!
//! Points: mapped by the transforms in force (f64), checked (finite, at most the page's bound),
//! snapped to whole device pixels (MDI-FORMAT §3.1 "Device pixels"), then given as `f32`. Fills lie
//! on the coordinates; strokes on the pixel centres, half a pixel right and down *(Claude's call:
//! GDI's line of one pixel covers the pixels the coordinates name)*.

mod patterns;
mod pictures;

use std::collections::BTreeMap;

use super::clip::InForce;
use super::geom::{Affine, MAX_NUMBER, number, snap};
use super::list::{
    Cap, Join, Later, Page, Paint, Path, Piece, Pt, Rule, Segment, Shape, Stroke, Text, Unkeyed,
};
use super::picture::{self, Base, Picture};
use super::state::{self, Brush, Object, Pen, PenSpec, Saves, State, Style, Width};
use super::text;
use crate::emf::{Blt, Handle, Header, Point, PolyDraw16, Record, Records, Rect, Turn};
use crate::font::Faces;
use crate::limits::{
    CONTENT_RUN_BYTES, CONTENT_WORD_BYTES, MAX_DRAWING_LIST_BYTES, MAX_PAGE_CONTENT_BYTES,
    MAX_PAGE_DX, MAX_PATTERN_CELL_SIDE, MAX_RECORD_DX, MAX_SIDE_POINTS,
};
use crate::refusal::Refusal;

// The record types this step names.
const SETPOLYFILLMODE: u32 = 19;
const EXCLUDECLIPRECT: u32 = 29;
const SAVEDC: u32 = 33;
const RESTOREDC: u32 = 34;
const CREATEPEN: u32 = 38;
const CREATEBRUSHINDIRECT: u32 = 39;
const ELLIPSE: u32 = 42;
const RECTANGLE: u32 = 43;
const LINETO: u32 = 54;
const ENDPATH: u32 = 60;
const FILLPATH: u32 = 62;
const STROKEPATH: u32 = 64;
const SELECTCLIPPATH: u32 = 67;
const EXTSELECTCLIPRGN: u32 = 75;
const BITBLT: u32 = 76;
const STRETCHBLT: u32 = 77;
const STRETCHDIBITS: u32 = 81;
const EXTCREATEFONTINDIRECTW: u32 = 82;
const EXTTEXTOUTW: u32 = 84;
const POLYBEZIER16: u32 = 85;
const POLYGON16: u32 = 86;
const POLYLINE16: u32 = 87;
const POLYBEZIERTO16: u32 = 88;
const POLYLINETO16: u32 = 89;
const POLYPOLYGON16: u32 = 91;
const POLYDRAW16: u32 = 92;
const CREATEMONOBRUSH: u32 = 93;
const EXTCREATEPEN: u32 = 95;
const SMALLTEXTOUT: u32 = 108;
const ALPHABLEND: u32 = 114;
const COMPRESSED: u32 = 123;

/// ROP2 `R2_COPYPEN`, the one this step draws.
/// The state records' types (`[MS-EMF]` 2.1.1) that the walk reads: they draw nothing, whatever
/// their outcome (spec 0001 §3a: they may stand between the pair's or the trio's records).
const STATE_KINDS: [u32; 42] = [
    9, 10, 11, 12, 13, 17, 18, 19, 20, 21, 22, 24, 25, 27, 28, 29, 30, 33, 34, 35, 36, 37, 38, 39,
    40, 48, 58, 59, 60, 61, 67, 70, 75, 82, 93, 95, 98, 100, 106, 109, 115, 119,
];
const ROP2_COPY: u32 = 13;
/// ROP2 `R2_MASKPEN` (the page AND the pen): under it a black POLYGON16 between two SRCINVERTs
/// is the trio's polygon (spec 0001 §3a).
const ROP2_MASK: u32 = 9;
/// `ETO_OPAQUE`.
const ETO_OPAQUE: u32 = 0x2;
/// The raster operation `PATCOPY`: the brush, no source.
const PATCOPY: u32 = 0x00F0_0021;
/// The four cubic Béziers of an ellipse: the control points' distance over the radius.
const KAPPA: f64 = 0.552_284_749_830_793_4;

/// The page as its tags give it (spec 0001 §3, MDI-FORMAT §2): the turned page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheet {
    /// Tags 256 and 257: pixels across and down, as turned.
    pub pixels: [u32; 2],
    /// The page's width in points, as turned.
    pub width_pt: f64,
    /// The page's height in points, as turned.
    pub height_pt: f64,
}

impl Sheet {
    /// The sheet of a container page.
    #[must_use]
    pub fn of(page: &crate::container::Page<'_>) -> Sheet {
        Sheet {
            pixels: [page.width, page.height],
            width_pt: page.width_pt,
            height_pt: page.height_pt,
        }
    }
}

/// Draws a vector page: every record of the walk pushed into a [`Builder`].
///
/// # Errors
///
/// What the walk refuses (`not-emf`, `too-large`); a record never refuses.
pub fn draw_page(records: &mut Records<'_, '_>, turn: Turn, sheet: Sheet) -> Result<Page, Refusal> {
    draw_page_with(records, turn, sheet, &mut Faces::default())
}

/// [`draw_page`] with the document's fonts: text in an embedded face, a machine's font found by
/// the search `faces` carries, or a bundled substitute is drawn. The file's `font_search` is
/// read from `faces` once its last page is done ([`Faces::font_search`]), not from a page.
///
/// # Errors
///
/// As [`draw_page`].
pub fn draw_page_with(
    records: &mut Records<'_, '_>,
    turn: Turn,
    sheet: Sheet,
    faces: &mut Faces,
) -> Result<Page, Refusal> {
    let mut builder = Builder::new(records.header(), turn, sheet).reading(records.emf());
    while let Some(record) = records.next_record()? {
        builder.push_with(&record, faces);
    }
    Ok(builder.finish())
}

/// The page `cm` (spec 0001 §3a): device pixels stretched onto the unturned page, each axis by its
/// own factor, then turned clockwise by `turn`; krilla's order, y down. A device side under 1 is
/// taken as 1 here only to keep the numbers finite: such a page draws nothing ([`Builder::new`]).
fn page_matrix(device: [i32; 2], turn: Turn, sheet: Sheet) -> [f64; 6] {
    let (wu, hu) = match turn {
        Turn::Quarter | Turn::ThreeQuarters => (sheet.height_pt, sheet.width_pt),
        Turn::None | Turn::Half => (sheet.width_pt, sheet.height_pt),
    };
    let [cx, cy] = device.map(|v| f64::from(v.max(1)));
    let (sx, sy) = (wu / cx, hu / cy);
    match turn {
        Turn::None => [sx, 0.0, 0.0, sy, 0.0, 0.0],
        Turn::Quarter => [0.0, sx, -sy, 0.0, hu, 0.0],
        Turn::Half => [-sx, 0.0, 0.0, -sy, wu, hu],
        Turn::ThreeQuarters => [0.0, -sx, sy, 0.0, 0.0, wu],
    }
}

/// A device value rounded to 1/1000 as an `f32` (spec 0001 §3d). It is checked: finite, at most 1e6.
fn coord(v: f64) -> f32 {
    ((v * 1000.0).round() / 1000.0) as f32
}

fn pt(x: f64, y: f64) -> Pt {
    Pt {
        x: coord(x),
        y: coord(y),
    }
}

/// The map from logical units to device pixels, and the bound a device value must keep.
#[derive(Debug, Clone, Copy)]
struct Mapper {
    map: Option<Affine>,
    bound: f64,
}

impl Mapper {
    /// Whether the map flattens the plane: its determinant is 0.
    fn flat(self) -> bool {
        self.map.is_some_and(|a| a.determinant() == 0.0)
    }

    /// A device value: checked, then snapped.
    fn value(self, v: f64) -> Option<f64> {
        let v = number(v)?;
        (v.abs() <= self.bound).then(|| snap(v))
    }

    /// A logical point in device pixels, snapped; `None` when the map or a number fails.
    fn point(self, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let (dx, dy) = self.map?.apply(x, y);
        Some((self.value(dx)?, self.value(dy)?))
    }

    /// A logical box in device pixels, its corners mapped unsnapped, snapped and ordered; `None`
    /// when the map fails, turns or shears it *(Claude's call: MDI-FORMAT §3.1 sees no turned world
    /// transform; a turned box is no box)*, or a number fails.
    fn boxed(self, r: Rect) -> Option<[f64; 4]> {
        self.boxed_at(rect_corners(r))
    }

    /// The same for a box given by two logical corners `[x0, y0, x1, y1]`.
    fn boxed_at(self, [x0, y0, x1, y1]: [f64; 4]) -> Option<[f64; 4]> {
        let map = self.map?;
        if !map.is_axis_aligned() {
            return None;
        }
        let (l, t) = self.point((x0, y0))?;
        let (r, b) = self.point((x1, y1))?;
        Some([l.min(r), t.min(b), l.max(r), t.max(b)])
    }
}

/// A box's corners, logical.
fn rect_corners(r: Rect) -> [f64; 4] {
    [
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
    ]
}

/// The figures a record or a bracket makes, in device pixels (snapped, no offset).
#[derive(Debug, Clone, Default, PartialEq)]
struct Trace {
    segments: Vec<Segment>,
    /// The open figure's first point, logical; `None` when no figure is open.
    figure: Option<(f64, f64)>,
    /// A point failed: the map or a number.
    broken: bool,
}

impl Trace {
    fn push(&mut self, m: Mapper, at: (f64, f64), make: impl FnOnce(Pt) -> Segment) {
        match m.point(at) {
            Some((x, y)) => self.segments.push(make(pt(x, y))),
            None => self.broken = true,
        }
    }

    /// Starts a figure at `at`.
    fn begin(&mut self, m: Mapper, at: (f64, f64)) {
        self.push(m, at, Segment::MoveTo);
        self.figure = Some(at);
    }

    /// A line from the current point `from` (the figure starts there when none is open) to `to`.
    fn line(&mut self, m: Mapper, from: (f64, f64), to: (f64, f64)) {
        if self.figure.is_none() {
            self.begin(m, from);
        }
        self.push(m, to, Segment::LineTo);
    }

    /// A cubic Bézier from the current point `from`.
    fn cubic(&mut self, m: Mapper, from: (f64, f64), [a, b, c]: [(f64, f64); 3]) {
        if self.figure.is_none() {
            self.begin(m, from);
        }
        match (m.point(a), m.point(b), m.point(c)) {
            (Some(a), Some(b), Some(c)) => {
                self.segments
                    .push(Segment::CubicTo(pt(a.0, a.1), pt(b.0, b.1), pt(c.0, c.1)));
            }
            _ => self.broken = true,
        }
    }

    /// Closes the open figure; its first point, `None` when none was open.
    fn close(&mut self) -> Option<(f64, f64)> {
        let start = self.figure.take();
        if start.is_some() {
            self.segments.push(Segment::Close);
        }
        start
    }

    /// Ends the open figure without closing it: the next line starts a new one.
    fn end(&mut self) {
        self.figure = None;
    }

    /// A closed figure of a box's four sides, clockwise on the page.
    fn boxed(&mut self, b: Option<[f64; 4]>) {
        self.end();
        let Some([l, t, r, bo]) = b else {
            self.broken = true;
            return;
        };
        self.segments.extend([
            Segment::MoveTo(pt(l, t)),
            Segment::LineTo(pt(r, t)),
            Segment::LineTo(pt(r, bo)),
            Segment::LineTo(pt(l, bo)),
            Segment::Close,
        ]);
    }

    /// A closed figure of the ellipse in a box: four cubic Béziers, clockwise on the page from the
    /// right end of the horizontal axis.
    fn ellipse(&mut self, b: Option<[f64; 4]>) {
        self.end();
        let Some([l, t, r, bo]) = b else {
            self.broken = true;
            return;
        };
        let (cx, cy) = ((l + r) / 2.0, (t + bo) / 2.0);
        let (kx, ky) = (KAPPA * (r - l) / 2.0, KAPPA * (bo - t) / 2.0);
        self.segments.extend([
            Segment::MoveTo(pt(r, cy)),
            Segment::CubicTo(pt(r, cy + ky), pt(cx + kx, bo), pt(cx, bo)),
            Segment::CubicTo(pt(cx - kx, bo), pt(l, cy + ky), pt(l, cy)),
            Segment::CubicTo(pt(l, cy - ky), pt(cx - kx, t), pt(cx, t)),
            Segment::CubicTo(pt(cx + kx, t), pt(r, cy - ky), pt(r, cy)),
            Segment::Close,
        ]);
    }

    /// Whether a segment draws: a line or a curve.
    fn draws(segments: &[Segment]) -> bool {
        segments
            .iter()
            .any(|s| matches!(s, Segment::LineTo(_) | Segment::CubicTo(..)))
    }
}

fn logical(p: (i16, i16)) -> (f64, f64) {
    (f64::from(p.0), f64::from(p.1))
}

fn of_point(p: Point) -> (f64, f64) {
    (f64::from(p.x), f64::from(p.y))
}

/// A polyline from its first point (POLYLINE16, POLYGON16, and each polygon of POLYPOLYGON16).
fn trace_poly(t: &mut Trace, m: Mapper, points: impl Iterator<Item = (i16, i16)>, close: bool) {
    t.end();
    let mut points = points.map(logical);
    let Some(first) = points.next() else { return };
    t.begin(m, first);
    let mut at = first;
    for p in points {
        t.line(m, at, p);
        at = p;
    }
    if close {
        t.close();
    }
}

/// Béziers from `current`, three points each; a short last group is not drawn (the reader gives
/// whole groups). Returns the last point.
fn trace_beziers(
    t: &mut Trace,
    m: Mapper,
    mut current: (f64, f64),
    mut points: impl Iterator<Item = (f64, f64)>,
) -> (f64, f64) {
    while let (Some(a), Some(b), Some(c)) = (points.next(), points.next(), points.next()) {
        t.cubic(m, current, [a, b, c]);
        current = c;
    }
    current
}

/// `POLYDRAW16`: moves, lines, groups of three Bézier points, each maybe closing its figure.
/// Types the reader would not give (a broken Bézier group, another type) break the trace.
/// Returns the current point after it: the last point, or a closed figure's first.
fn trace_polydraw(
    t: &mut Trace,
    m: Mapper,
    mut current: (f64, f64),
    d: &PolyDraw16<'_>,
) -> (f64, f64) {
    const CLOSE: u8 = 0x1;
    const LINE: u8 = 0x2;
    const BEZIER: u8 = 0x4;
    const MOVE: u8 = 0x6;
    let mut group: [(f64, f64); 3] = [(0.0, 0.0); 3];
    let mut held = 0usize;
    for (p, &kind) in d.points.iter().map(logical).zip(d.types().iter()) {
        let base = kind & !CLOSE;
        if held > 0 && base != BEZIER {
            t.broken = true;
            return current;
        }
        match base {
            MOVE => {
                t.end();
                current = p;
            }
            LINE => {
                t.line(m, current, p);
                current = p;
            }
            BEZIER => {
                if let Some(slot) = group.get_mut(held) {
                    *slot = p;
                }
                held += 1;
                if held == 3 {
                    t.cubic(m, current, group);
                    current = p;
                    held = 0;
                }
            }
            _ => {
                t.broken = true;
                return current;
            }
        }
        if kind & CLOSE != 0
            && held == 0
            && let Some(start) = t.close()
        {
            current = start;
        }
    }
    if held > 0 {
        t.broken = true;
    }
    current
}

/// The figures of a path record into `t`; `current` (logical) moves as GDI moves it. Records that
/// are no path record leave `t` as it is.
fn trace_record(t: &mut Trace, m: Mapper, current: &mut (f64, f64), record: &Record<'_>) {
    match record {
        Record::LineTo(p) => {
            let to = of_point(*p);
            t.line(m, *current, to);
            *current = to;
        }
        Record::Polyline16(_, p) => trace_poly(t, m, p.iter(), false),
        Record::Polygon16(_, p) => trace_poly(t, m, p.iter(), true),
        Record::PolylineTo16(_, p) => {
            for to in p.iter().map(logical) {
                t.line(m, *current, to);
                *current = to;
            }
        }
        Record::PolyBezier16(_, p) => {
            t.end();
            let mut points = p.iter().map(logical);
            if let Some(first) = points.next() {
                t.begin(m, first);
                trace_beziers(t, m, first, points);
            }
            // POLYBEZIER16 does not move the current point; the next line starts a figure there.
            t.end();
        }
        Record::PolyBezierTo16(_, p) => {
            *current = trace_beziers(t, m, *current, p.iter().map(logical));
        }
        Record::PolyPolygon16(pp) => {
            let mut points = pp.points.iter();
            for n in pp.counts.iter() {
                let n = usize::try_from(n).unwrap_or(usize::MAX);
                trace_poly(t, m, points.by_ref().take(n), true);
            }
        }
        Record::PolyDraw16(d) => *current = trace_polydraw(t, m, *current, d),
        Record::Rectangle(r) => t.boxed(m.boxed(*r)),
        Record::Ellipse(r) => t.ellipse(m.boxed(*r)),
        _ => {}
    }
    if matches!(record, Record::Polyline16(..)) {
        // POLYLINE16 does not move the current point either.
        t.end();
    }
}

/// The path with every point moved by `d` in x and y.
fn offset(segments: &[Segment], d: f32) -> Path {
    let m = |p: &Pt| Pt {
        x: p.x + d,
        y: p.y + d,
    };
    Path(
        segments
            .iter()
            .map(|s| match s {
                Segment::MoveTo(p) => Segment::MoveTo(m(p)),
                Segment::LineTo(p) => Segment::LineTo(m(p)),
                Segment::CubicTo(a, b, c) => Segment::CubicTo(m(a), m(b), m(c)),
                Segment::Close => Segment::Close,
            })
            .collect(),
    )
}

/// The figures with every open one closed (FILLPATH closes them, as GDI's `FillPath`).
fn close_all(segments: Vec<Segment>) -> Vec<Segment> {
    let mut out = Vec::with_capacity(segments.len() + segments.len() / 2 + 1);
    let mut open = false;
    for s in segments {
        match s {
            Segment::MoveTo(_) => {
                if open {
                    out.push(Segment::Close);
                }
                open = true;
            }
            Segment::Close => open = false,
            Segment::LineTo(_) | Segment::CubicTo(..) => {}
        }
        out.push(s);
    }
    if open {
        out.push(Segment::Close);
    }
    out
}

/// Whether krilla takes the path (spec 0001 §3d: `PathBuilder::finish` is met while the list is
/// built, never unwrapped).
fn krilla_takes(path: &Path) -> bool {
    let mut b = krilla::geom::PathBuilder::new();
    for s in &path.0 {
        match s {
            Segment::MoveTo(p) => b.move_to(p.x, p.y),
            Segment::LineTo(p) => b.line_to(p.x, p.y),
            Segment::CubicTo(a, c, p) => b.cubic_to(a.x, a.y, c.x, c.y, p.x, p.y),
            Segment::Close => b.close(),
        }
    }
    b.finish().is_some()
}

/// How far a mitred join of `segments` reaches past its corner, over half the width: the largest
/// miter ratio 1 / sin(θ / 2) of a corner between straight lines that stays within `limit` (one
/// past it is bevelled, 1); `limit` itself when the path has a curve.
fn miter_reach(segments: &[Segment], limit: f64) -> f64 {
    if segments.iter().any(|s| matches!(s, Segment::CubicTo(..))) {
        return limit;
    }
    let mut most = 1.0f64;
    let mut corner = |a: Pt, b: Pt, c: Pt| {
        let (ux, uy) = (f64::from(a.x - b.x), f64::from(a.y - b.y));
        let (vx, vy) = (f64::from(c.x - b.x), f64::from(c.y - b.y));
        let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
        if lu == 0.0 || lv == 0.0 {
            return;
        }
        // θ is the angle between the two sides at the corner.
        let cos = ((ux * vx + uy * vy) / (lu * lv)).clamp(-1.0, 1.0);
        let half_sin = ((1.0 - cos) / 2.0).sqrt();
        if half_sin > 0.0 && 1.0 / half_sin <= limit {
            most = most.max(1.0 / half_sin);
        }
    };
    // Each figure's points, its first again when it is closed. A point equal to the one before is
    // left out, as krilla and the viewers drop a side of length 0 and mitre the sides round it.
    let mut figure: Vec<Pt> = Vec::new();
    let add = |figure: &mut Vec<Pt>, p: Pt| {
        if figure.last() != Some(&p) {
            figure.push(p);
        }
    };
    let mut each = |figure: &[Pt], closed: bool| {
        let n = figure.len();
        for w in figure.windows(3) {
            if let [a, b, c] = *w {
                corner(a, b, c);
            }
        }
        if closed
            && n >= 3
            && let (Some(&a), Some(&b), Some(&c)) =
                (figure.get(n - 2), figure.get(n - 1), figure.get(1))
        {
            corner(a, b, c);
        }
    };
    for s in segments {
        match *s {
            Segment::MoveTo(p) => {
                each(&figure, false);
                figure.clear();
                figure.push(p);
            }
            Segment::LineTo(p) => add(&mut figure, p),
            Segment::CubicTo(..) => {}
            Segment::Close => {
                // After a close the figure goes on from its first point; a last point equal to the
                // first is the closing side already.
                let first = figure.first().copied();
                if figure.len() > 1 && figure.last().copied() == first {
                    figure.pop();
                }
                figure.extend(first);
                each(&figure, true);
                figure.clear();
                figure.extend(first);
            }
        }
    }
    each(&figure, false);
    most
}

/// The box of a drawing's ink in whole device pixels, outward (spec 0001 §5): each shape's points,
/// a stroke's grown by half its width, times the miter ratio for mitred joins and √2 for square
/// caps (the corner of a square cap is that far from the end); `None` when no shape has a point.
fn ink(shapes: &[Shape]) -> Option<[i64; 4]> {
    let mut area: Option<[f64; 4]> = None;
    for s in shapes {
        let Some([l, t, r, b]) = s.path.extent().map(|e| e.map(f64::from)) else {
            continue;
        };
        let grow = match &s.paint {
            Paint::Fill(..) | Paint::Pattern(..) => 0.0,
            Paint::Stroke(k) => {
                let cap = if k.cap == Cap::Square {
                    std::f64::consts::SQRT_2
                } else {
                    1.0
                };
                let join = if k.join == Join::Miter {
                    miter_reach(&s.path.0, f64::from(k.miter_limit))
                } else {
                    1.0
                };
                f64::from(k.width) / 2.0 * cap.max(join)
            }
        };
        let [l, t, r, b] = [l - grow, t - grow, r + grow, b + grow];
        area = Some(match area {
            None => [l, t, r, b],
            Some([al, at, ar, ab]) => [al.min(l), at.min(t), ar.max(r), ab.max(b)],
        });
    }
    // Every value is within the bound times the miter limit (each at most 1e6): an `i64` holds it.
    area.map(|[l, t, r, b]| {
        [
            l.floor() as i64,
            t.floor() as i64,
            r.ceil() as i64,
            b.ceil() as i64,
        ]
    })
}

/// The open or closed path bracket.
#[derive(Debug, Clone, Default)]
struct Bracket {
    trace: Trace,
    /// ENDPATH came: the path waits for its use.
    closed: bool,
    /// A record came under a map that flattens the plane and added nothing: the path is not the
    /// one GDI would clip by (spec 0001 §3d).
    flat: bool,
}

/// What a record fills with.
#[derive(Debug, Clone, Copy)]
enum Fill {
    /// Nothing.
    None,
    /// The brush in force, the path moved by the offset (0, or half a pixel for a box drawn with a
    /// pen).
    Brush(f32),
    /// A colour of the context, the path as it is (SMALLTEXTOUT's opaque box: the background).
    Color(state::Color),
}

/// The device box of a RECTANGLE or an ELLIPSE (snapped, inclusive), for a pen of style 6.
#[derive(Debug, Clone, Copy)]
struct Frame {
    boxed: [f64; 4],
    ellipse: bool,
}

/// What a record paints: a fill, a stroke, or both.
#[derive(Debug, Clone, Copy)]
struct Paints {
    fill: Fill,
    stroke: bool,
    /// POLYGON16: with the null pen and a solid brush, a line of one pixel in the brush's colour
    /// too (spec 0001 §3a).
    outline: bool,
    /// RECTANGLE and ELLIPSE: their box, which a pen of style 6 is drawn inside.
    frame: Option<Frame>,
    /// ROP2 applies: lines and shapes. BITBLT has its own raster operation and the text's box is
    /// the background's *(Claude's call: GDI applies ROP2 to pens and brushes of shapes only)*.
    rop2: bool,
}

const LINE: Paints = Paints {
    fill: Fill::None,
    stroke: true,
    outline: false,
    frame: None,
    rop2: true,
};

/// A shape filled with the brush at `at` and stroked.
const fn shape(at: f32) -> Paints {
    Paints {
        fill: Fill::Brush(at),
        stroke: true,
        outline: false,
        frame: None,
        rop2: true,
    }
}

/// A box filled, nothing stroked, ROP2 not read: BITBLT PATCOPY, the opaque text box.
const fn box_fill(fill: Fill) -> Paints {
    Paints {
        fill,
        stroke: false,
        outline: false,
        frame: None,
        rop2: false,
    }
}

/// What a drawing is reported for (spec 0001 §3a, "What is not exact").
#[derive(Debug, Clone, Copy, Default)]
struct Notes {
    color: bool,
    dash: bool,
    inside_frame: bool,
    scaled: bool,
    source: bool,
    srcand: bool,
    pattern: bool,
    /// A text's kinds.
    text: text::TextNotes,
}

/// A drawing made of several records is reported for what any of them is.
impl std::ops::BitOrAssign for Notes {
    fn bitor_assign(&mut self, other: Notes) {
        self.color |= other.color;
        self.dash |= other.dash;
        self.inside_frame |= other.inside_frame;
        self.scaled |= other.scaled;
        self.source |= other.source;
        self.srcand |= other.srcand;
        self.pattern |= other.pattern;
        let (t, o) = (&mut self.text, other.text);
        t.color |= o.color;
        t.opaque |= o.opaque;
        t.letter |= o.letter;
        t.glyph_index |= o.glyph_index;
        t.no_advances |= o.no_advances;
        t.align_top |= o.align_top;
        t.font_style |= o.font_style;
        t.embedded_missing |= o.embedded_missing;
        t.symbol |= o.symbol;
        t.layout.font_size |= o.layout.font_size;
        t.layout.text_scale |= o.layout.text_scale;
        t.layout.font_width |= o.layout.font_width;
    }
}

/// Where a text record is: its box (the clip or opaque rectangle), its reference, its options.
#[derive(Debug, Clone, Copy)]
struct TextAt {
    rect: Option<Rect>,
    /// rclBounds, device (EXTTEXTOUTW only; SMALLTEXTOUT has none).
    bounds: Option<Rect>,
    reference: Point,
    options: u32,
}

/// What a drawing puts in the list: its shapes, then its text runs, then its picture; the box
/// `ETO_CLIPPED` clips it to.
#[derive(Debug, Default)]
struct Drawn {
    shapes: Vec<Shape>,
    texts: Vec<Text>,
    picture: Option<Box<Picture>>,
    clipped: Option<Rect>,
}

/// A text record's units, read only once their count is within the caps (spec 0001 §8).
struct Units<'a> {
    count: usize,
    units: Box<dyn Iterator<Item = u16> + 'a>,
    /// The Dx, when the record has them.
    dx: Option<Box<dyn Iterator<Item = i32> + 'a>>,
}

/// The area of a text's rclBounds (inclusive device pixels), `None` for the empty box GDI writes
/// as right under left or bottom over top.
fn bounds_area(r: Rect) -> Option<[i64; 4]> {
    (r.right >= r.left && r.bottom >= r.top).then(|| {
        [
            i64::from(r.left),
            i64::from(r.top),
            i64::from(r.right) + 1,
            i64::from(r.bottom) + 1,
        ]
    })
}

/// A drawing that cannot be drawn as asked.
#[derive(Debug, Clone, Copy)]
enum Fault {
    /// Left to the next thirds.
    Later(Later),
    /// Unsupported, with the drawing's box.
    Area,
    /// Unsupported, no box (a number failed, spec 0001 §3d).
    Null,
}

/// Bytes the drawing list holds for one segment, shape, drawing, clip, piece (spec 0001 §8: each
/// element counted before it is added). A segment is charged twice its size: while the writer
/// builds krilla's path from it, the builder holds up to 50 bytes for it (a curve's verb and three
/// points, 25, in a buffer that can double) beside the list's 28 (spec 0001 §8, working memory).
const SEGMENT_BYTES: u64 = 2 * std::mem::size_of::<Segment>() as u64;
const SHAPE_BYTES: u64 = std::mem::size_of::<Shape>() as u64;
const DRAWING_BYTES: u64 = std::mem::size_of::<super::list::Drawing>() as u64;
/// A text run's bytes in the list, and a glyph's.
const TEXT_BYTES: u64 = std::mem::size_of::<Text>() as u64;
const GLYPH_BYTES: u64 = std::mem::size_of::<super::list::Glyph>() as u64;
const CLIP_BYTES: u64 = std::mem::size_of::<super::list::Clip>() as u64;
const INDEX_BYTES: u64 = std::mem::size_of::<usize>() as u64;
/// A piece, and its numbers' count beside it.
const PIECE_BYTES: u64 =
    std::mem::size_of::<super::list::Piece>() as u64 + std::mem::size_of::<u64>() as u64;

/// The list's bytes of a shape: its segments and its dash entries.
fn shape_bytes(s: &Shape) -> u64 {
    let dash = match &s.paint {
        Paint::Stroke(Stroke { dash: Some(d), .. }) => d.len() as u64 * 4,
        Paint::Pattern(tile, _) => tile.list_bytes(),
        _ => 0,
    };
    SHAPE_BYTES
        .saturating_add((s.path.0.len() as u64).saturating_mul(SEGMENT_BYTES))
        .saturating_add(dash)
}

/// Whether a dashed stroke of `width` device pixels goes where no key has checked it (spec 0001
/// §3a, the `dash` row; MDI-FORMAT §3.2): a 0 entry, round caps on a curve, a dot (an "on" entry of
/// 1 on a pen wider than a pixel *(Claude's call: the keyed dots are (1, 4) of w2)*), a sloped
/// line or a curve of a pen 2 wide *(Claude's call: w2 is keyed on straight lines across and down
/// only)*.
fn dash_unkeyed(entries: &[u32], width: f64, cap: Cap, segments: &[Segment]) -> bool {
    let curve = segments.iter().any(|s| matches!(s, Segment::CubicTo(..)));
    // With an odd count every entry is "on" in turn.
    let step = if entries.len().is_multiple_of(2) {
        2
    } else {
        1
    };
    let dot = width > 1.0 && entries.iter().step_by(step).any(|&e| e == 1);
    entries.contains(&0)
        || (cap == Cap::Round && curve)
        || dot
        || (width == 2.0 && (curve || sloped(segments)))
}

/// Whether a straight line of the path (a figure's closing one too) is neither across nor down.
fn sloped(segments: &[Segment]) -> bool {
    let mut at: Option<Pt> = None;
    let mut start: Option<Pt> = None;
    let tilted = |a: Pt, b: Pt| a.x != b.x && a.y != b.y;
    for s in segments {
        match *s {
            Segment::MoveTo(p) => {
                at = Some(p);
                start = Some(p);
            }
            Segment::LineTo(p) => {
                if at.is_some_and(|a| tilted(a, p)) {
                    return true;
                }
                at = Some(p);
            }
            Segment::CubicTo(_, _, p) => at = Some(p),
            Segment::Close => {
                if let (Some(a), Some(s)) = (at, start)
                    && tilted(a, s)
                {
                    return true;
                }
                at = start;
            }
        }
    }
    false
}

/// The walk from records to a [`Page`]: the device context, the objects, the path bracket.
#[derive(Debug, Clone)]
pub struct Builder {
    page: Page,
    state: State,
    saves: Saves<State>,
    objects: BTreeMap<u32, Object>,
    handles: u32,
    bracket: Option<Bracket>,
    /// The largest device value a point may have: the page's `cm` keeps it under 1e6 points.
    bound: f64,
    /// The page's `cm` passes the number check; when not, nothing on the page is drawn.
    matrix_ok: bool,
    /// Bytes of the drawing list, by the elements' sizes (spec 0001 §8: 128 MiB a page).
    memory: u64,
    /// The content numbers of each piece of `page.pieces`, counted once when it is made.
    piece_numbers: Vec<u64>,
    /// Units of the page's text records without Dx, charged as Dx units are (spec 0001 §8,
    /// "Vector records"; the reader charges those with Dx).
    text_units: u64,
    /// Where the page's EMF is (address, length): a picture's bits are found in it as a span
    /// ([`Builder::reading`]). Until it is told, every picture is unsupported.
    emf: Base,
    /// Records held back until the next drawing record tells whether they are the first of the
    /// pair (a SRCPAINT) or of the SRCINVERT trio (spec 0001 §3a).
    held: Option<Box<pictures::Held>>,
}

impl Builder {
    /// A builder for the page of `header`, turned by `turn` onto `sheet`. A turn of 180 is reported
    /// `rot-180`; a device size other than the tags' (swapped for 90 and 270) `device_mismatch`.
    #[must_use]
    pub fn new(header: &Header, turn: Turn, sheet: Sheet) -> Builder {
        let device = [header.device.cx, header.device.cy];
        let matrix = page_matrix(device, turn, sheet);
        // The `cm` as written (each entry checked, under 1e-6 written as 0): a failing entry, a
        // determinant of 0, or a device side under 1 (which cannot be stretched) draws nothing
        // (spec 0001 §3a, §3d).
        let checked: Option<Vec<f64>> = matrix.iter().map(|v| number(*v)).collect();
        let matrix_ok = device.iter().all(|&v| v >= 1)
            && checked.is_some_and(|m| matches!(m[..], [a, b, c, d, ..] if a * d - b * c != 0.0));
        let scale = matrix.iter().take(4).fold(0.0f64, |s, v| s.max(v.abs()));
        let page_pt = MAX_SIDE_POINTS as f64;
        // *(Claude's call)* A point times the page's scale, plus its translation (at most the page's
        // side), stays within 1e6; one pixel is kept free for what is drawn past a point (the
        // strokes' half pixel, the inclusive box's last pixel).
        let bound = (MAX_NUMBER.min((MAX_NUMBER - page_pt) / scale.max(1.0)) - 1.0).max(0.0);
        let [tw, th] = sheet.pixels.map(i64::from);
        let expected = match turn {
            Turn::Quarter | Turn::ThreeQuarters => [th, tw],
            Turn::None | Turn::Half => [tw, th],
        };
        let mut page = Page {
            width_pt: sheet.width_pt,
            height_pt: sheet.height_pt,
            device,
            // A page that draws nothing gets the identity, which the writer takes *(Claude's call)*.
            matrix: if matrix_ok {
                matrix.map(|v| number(v).unwrap_or(0.0) as f32)
            } else {
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
            },
            // HEADER, and EOF: a page is drawn only when the walk reached it (spec 0001 §5).
            facts: super::list::Facts {
                records: 2,
                ..Default::default()
            },
            // The page's `cm`: six numbers, no run of its own *(Claude's call, as a picture page's
            // "12 numbers, one run" counts its two matrices and its image)*.
            numbers: 6,
            ..Page::default()
        };
        if device.map(i64::from) != expected {
            page.facts.device_mismatch = Some(device);
        }
        let device = device.map(i64::from);
        if turn == Turn::Half {
            page.facts
                .add_unkeyed(Unkeyed::Rot180, Some([0, 0, device[0], device[1]]));
        }
        Builder {
            page,
            state: State::start(device),
            saves: Saves::new(),
            objects: BTreeMap::new(),
            handles: u32::from(header.handles),
            bracket: None,
            bound,
            matrix_ok,
            memory: std::mem::size_of::<Page>() as u64,
            piece_numbers: Vec::new(),
            text_units: 0,
            emf: Base::default(),
            held: None,
        }
    }

    /// The bytes held for `numbers` and `runs` more of content, when the page stays within 64 MiB
    /// by the estimate (spec 0001 §8: 20 bytes a number, 100 a run).
    fn content_fits(&self, numbers: u64, runs: u64) -> bool {
        let n = self.page.numbers.saturating_add(numbers);
        let r = self.page.runs.saturating_add(runs);
        n.saturating_mul(CONTENT_WORD_BYTES)
            .saturating_add(r.saturating_mul(CONTENT_RUN_BYTES))
            <= MAX_PAGE_CONTENT_BYTES
    }

    /// Whether `bytes` more of drawing list stay within 128 MiB (spec 0001 §8).
    fn memory_fits(&self, bytes: u64) -> bool {
        self.memory.saturating_add(bytes) <= MAX_DRAWING_LIST_BYTES
    }

    /// A clip record that may make a piece of at most `segments` segments: charged by that bound
    /// before it is made, then by what it made (spec 0001 §8). Past the drawing list's cap the
    /// record is unsupported and the clip state over, so nothing it would hide is drawn *(Claude's
    /// call: §8 makes the record unsupported; dropping a clip would show what it hides)*.
    fn clip_record(
        &mut self,
        kind: u32,
        segments: u64,
        apply: impl FnOnce(&mut super::clip::ClipState, &mut Vec<Piece>),
    ) {
        let most = PIECE_BYTES.saturating_add(segments.saturating_mul(SEGMENT_BYTES));
        if !self.memory_fits(most) {
            self.state.clip.set_over();
            return self.unsupported(kind, None);
        }
        let before = self.page.pieces.len();
        apply(&mut self.state.clip, &mut self.page.pieces);
        for piece in self.page.pieces.get(before..).unwrap_or(&[]) {
            let bytes = PIECE_BYTES
                .saturating_add((piece.path.0.len() as u64).saturating_mul(SEGMENT_BYTES));
            self.memory = self.memory.saturating_add(bytes);
            self.piece_numbers.push(piece.path.numbers());
        }
        self.state_record();
    }

    /// The page: the drawings and the facts. A path still open or never used draws nothing;
    /// records held to the end (a SRCPAINT, the trio's first two) had no record to complete them.
    #[must_use]
    pub fn finish(mut self) -> Page {
        self.release_held();
        self.page
    }

    fn mapper(&self) -> Mapper {
        Mapper {
            map: self.state.transforms.map(),
            bound: self.bound,
        }
    }

    /// The builder told where the page's EMF is, which the records it is given lie in: their
    /// pictures' bits are found there (spec 0001 §3d: the list holds where, never the pixels).
    #[must_use]
    pub fn reading(mut self, emf: &[u8]) -> Builder {
        self.emf = Base::of(emf);
        self
    }

    fn state_record(&mut self) {
        self.page.facts.state = self.page.facts.state.saturating_add(1);
    }

    fn empty(&mut self) {
        self.page.facts.empty = self.page.facts.empty.saturating_add(1);
    }

    fn unsupported(&mut self, kind: u32, area: Option<[i64; 4]>) {
        self.page.facts.add_unsupported(kind, area);
    }

    /// The open bracket, when there is one.
    fn open_path(&mut self) -> Option<&mut Bracket> {
        self.bracket.as_mut().filter(|b| !b.closed)
    }

    /// Takes one record. Text waits, as no document's font is given: [`Builder::push_with`] draws it.
    pub fn push(&mut self, record: &Record<'_>) {
        self.push_with(record, &mut Faces::default());
    }

    /// Takes one record, its text drawn in the document's fonts `faces`. Records held by an
    /// earlier record are released (unsupported) when this one is a drawing record that did not
    /// take them: only state records may stand between the pair's two halves, or the trio's three
    /// (spec 0001 §3a). A text record is a drawing record, drawn or not.
    pub fn push_with(&mut self, record: &Record<'_>, faces: &mut Faces) {
        let draws = self.draws(record);
        self.push_one(record, faces);
        let earlier = self
            .held
            .as_ref()
            .is_some_and(|h| h.record() < self.page.facts.records);
        if earlier && draws {
            self.release_held();
        }
    }

    /// Whether `record` is a drawing record (spec 0001 §3a, "follow each other"), by its type and
    /// not its outcome, so a state record counted unsupported is none. A line or shape in an open
    /// bracket only adds to the path: none either *(Claude's call, for the pictures side's reason:
    /// nothing is painted)*. A text is a drawing record, in a bracket too *(Claude's call)*.
    /// Outside a bracket it is visible output that the halves' XOR would paint over, so each record
    /// is drawn on its own, the faithful choice. Inside one `Builder::text` breaks the path and
    /// counts the record unsupported (GDI would add the text to the path): that is not a state
    /// record either, so the halves are not adjacent and each is drawn or counted on its own, with
    /// nothing guessed. Any type not known as a state record (pictures, text, FILLPATH,
    /// STROKEPATH, a type the walk does not read) is one.
    fn draws(&self, record: &Record<'_>) -> bool {
        match record.kind() {
            ELLIPSE
            | RECTANGLE
            | LINETO
            | POLYBEZIER16..=POLYLINETO16
            | POLYPOLYGON16
            | POLYDRAW16 => !self.bracket.as_ref().is_some_and(|b| !b.closed),
            kind => !STATE_KINDS.contains(&kind),
        }
    }

    fn push_one(&mut self, record: &Record<'_>, faces: &mut Faces) {
        self.page.facts.records = self.page.facts.records.saturating_add(1);
        match record {
            // Transforms.
            Record::SetWindowExtEx(s) => self.state.transforms.set_window_ext(*s),
            Record::SetWindowOrgEx(p) => self.state.transforms.set_window_org(*p),
            Record::SetViewportExtEx(s) => self.state.transforms.set_viewport_ext(*s),
            Record::SetViewportOrgEx(p) => self.state.transforms.set_viewport_org(*p),
            Record::SetMapMode(m) => self.state.transforms.set_map_mode(*m),
            Record::SetWorldTransform(x) => self.state.transforms.set_world(*x),
            Record::ModifyWorldTransform(x, mode) => self.state.transforms.modify_world(*x, *mode),
            // Modes and colours.
            Record::SetBkMode(v) => self.state.bk_mode = *v,
            Record::SetPolyFillMode(v) => {
                self.state.rule = match v {
                    1 => Rule::EvenOdd,
                    2 => Rule::NonZero,
                    _ => return self.unsupported(SETPOLYFILLMODE, None),
                }
            }
            Record::SetRop2(v) => self.state.rop2 = *v,
            Record::SetStretchBltMode(v) => self.state.stretch_mode = *v,
            Record::SetTextAlign(v) => self.state.text_align = *v,
            Record::SetTextColor(c) => self.state.text_color = state::Color::of(*c),
            Record::SetBkColor(c) => self.state.bk_color = state::Color::of(*c),
            Record::SetMiterLimit(v) => self.state.miter_limit = *v,
            Record::SetBrushOrgEx(p) => self.state.brush_origin = (p.x, p.y),
            // Not drawn (MDI-FORMAT §3.1).
            Record::SelectPalette(_)
            | Record::Comment(_)
            | Record::SetIcmMode(_)
            | Record::SetColorSpace(_)
            | Record::ExtEscape(..)
            | Record::ForceUfiMapping(..)
            | Record::SetLayout(_)
            | Record::SetLinkedUfis(_) => {}
            // Saves.
            Record::SaveDc => return self.save(),
            Record::RestoreDc(rel) => return self.restore(*rel),
            // Objects.
            Record::CreatePen(h, p) => {
                return self.create(CREATEPEN, *h, Object::Pen(state::log_pen(*p)));
            }
            Record::ExtCreatePen(h, p) => {
                return self.create(EXTCREATEPEN, *h, Object::Pen(state::ext_pen(p)));
            }
            Record::CreateBrushIndirect(h, b) => {
                return self.create(CREATEBRUSHINDIRECT, *h, Object::Brush(state::log_brush(*b)));
            }
            Record::CreateMonoBrush(h, _, dib) => {
                let brush = match picture::read_cell(dib, MAX_PATTERN_CELL_SIDE, self.emf) {
                    Ok(cell) => Brush::Pattern(cell),
                    Err(_) => Brush::Unsupported("pattern cell"),
                };
                return self.create(CREATEMONOBRUSH, *h, Object::Brush(brush));
            }
            Record::ExtCreateFontIndirectW(h, f) => {
                let font = Object::Font(Some(state::FontSpec::of(f)));
                return self.create(EXTCREATEFONTINDIRECTW, *h, font);
            }
            Record::SelectObject(h) => return self.select(*h),
            Record::DeleteObject(h) => self.delete(*h),
            // Clips.
            Record::SetMetaRgn => self.state.clip.set_meta(),
            Record::IntersectClipRect(r) => {
                let map = self.state.transforms.map();
                self.state.clip.intersect_rect(*r, map);
            }
            Record::ExcludeClipRect(r) => {
                let map = self.state.transforms.map();
                // The page's box and the box: ten segments.
                return self.clip_record(EXCLUDECLIPRECT, 10, |clip, pieces| {
                    clip.exclude_rect(*r, map, pieces);
                });
            }
            Record::ExtSelectClipRgn(mode, region) => {
                // Five segments a box, and the page's box for mode 4.
                let boxes = region.as_ref().map_or(0, |g| g.len() as u64);
                let segments = boxes.saturating_add(1).saturating_mul(5);
                return self.clip_record(EXTSELECTCLIPRGN, segments, |clip, pieces| {
                    clip.select_region(*mode, region.as_ref(), pieces);
                });
            }
            Record::SelectClipPath(mode) => return self.select_clip_path(*mode),
            // The bracket.
            Record::BeginPath => self.bracket = Some(Bracket::default()),
            Record::EndPath => match self.open_path() {
                Some(b) => b.closed = true,
                None => return self.unsupported(ENDPATH, None),
            },
            Record::CloseFigure => {
                // Outside an open bracket it does nothing *(Claude's call: GDI fails it)*.
                if let Some(start) = self.open_path().and_then(|b| b.trace.close()) {
                    self.state.current = start;
                }
            }
            Record::FillPath(_) => return self.use_path(FILLPATH),
            Record::StrokePath(_) => return self.use_path(STROKEPATH),
            Record::MoveToEx(p) => {
                self.state.current = of_point(*p);
                if let Some(b) = self.open_path() {
                    b.trace.end();
                    self.page.facts.in_path = self.page.facts.in_path.saturating_add(1);
                    return;
                }
            }
            // Shapes and lines.
            Record::LineTo(_) => return self.figure(LINETO, record, LINE),
            Record::Polyline16(..) => return self.figure(POLYLINE16, record, LINE),
            Record::PolylineTo16(..) => return self.figure(POLYLINETO16, record, LINE),
            Record::PolyBezier16(..) => return self.figure(POLYBEZIER16, record, LINE),
            Record::PolyBezierTo16(..) => return self.figure(POLYBEZIERTO16, record, LINE),
            Record::PolyDraw16(_) => return self.figure(POLYDRAW16, record, LINE),
            Record::Polygon16(..) => {
                // With the null pen and a solid brush its outline is painted in the brush too
                // (MDI-FORMAT §3.2); POLYPOLYGON16 has no such line.
                let paints = Paints {
                    outline: true,
                    ..shape(0.0)
                };
                return self.figure(POLYGON16, record, paints);
            }
            Record::PolyPolygon16(_) => return self.figure(POLYPOLYGON16, record, shape(0.0)),
            Record::Rectangle(r) | Record::Ellipse(r) => {
                let ellipse = matches!(record, Record::Ellipse(_));
                let kind = if ellipse { ELLIPSE } else { RECTANGLE };
                // The box is inclusive: with a pen the shape lies on the pixel centres and is filled
                // there too; with the null pen it is filled one pixel less each way (MDI-FORMAT §3.2).
                // A pen of style 6 is drawn inside the box.
                let with_pen = !matches!(self.state.pen, Pen::Null);
                let inside = matches!(
                    self.state.pen,
                    Pen::Draws(PenSpec {
                        style: Style::InsideFrame,
                        ..
                    })
                );
                let frame = if inside {
                    self.mapper()
                        .boxed(*r)
                        .map(|boxed| Frame { boxed, ellipse })
                } else {
                    None
                };
                let paints = Paints {
                    frame,
                    ..shape(if with_pen { 0.5 } else { 0.0 })
                };
                return self.figure(kind, record, paints);
            }
            Record::BitBlt(b) if b.rop == PATCOPY => return self.pattern_copy(b),
            // Pictures (`pictures.rs`).
            Record::BitBlt(_)
            | Record::StretchBlt(_)
            | Record::StretchDiBits(_)
            | Record::Compressed(_)
            | Record::AlphaBlend(_) => return self.picture(record),
            // Text (`text.rs`).
            Record::ExtTextOutW(t) => {
                let at = TextAt {
                    rect: Some(t.rectangle),
                    bounds: Some(t.bounds),
                    reference: t.reference,
                    options: t.options,
                };
                let units = Units {
                    count: t.unit_count(),
                    units: Box::new(t.units()),
                    dx: t
                        .has_dx()
                        .then(|| Box::new(t.dx()) as Box<dyn Iterator<Item = i32>>),
                };
                return self.text(EXTTEXTOUTW, at, units, faces);
            }
            Record::SmallTextOut(t) => {
                let at = TextAt {
                    rect: t.bounds,
                    bounds: None,
                    reference: t.reference,
                    options: t.options,
                };
                let units = Units {
                    count: t.unit_count(),
                    units: Box::new(t.units()),
                    dx: None,
                };
                return self.text(SMALLTEXTOUT, at, units, faces);
            }
            Record::Unsupported(u)
                if u.kind == SAVEDC && matches!(u.why, crate::emf::Why::Saves) =>
            {
                return self.skip_save();
            }
            Record::Unsupported(u) => return self.unsupported(u.kind, None),
        }
        self.state_record();
    }

    /// A text record (spec 0001 §3a "Text"): its units read once within the caps, its `emf_text`
    /// kept whether or not it draws (§5), the current point moved, then built in [`text::build`]
    /// and placed under the clip, which `ETO_CLIPPED` narrows to the record's box.
    fn text(&mut self, kind: u32, at: TextAt, units: Units<'_>, faces: &mut Faces) {
        let bk = self.state.bk_color;
        if units.count == 0 {
            // No character and ETO_OPAQUE: the box in the background colour (spec 0001 §3a),
            // right and bottom out as a clip box's *(Claude's call: GDI's rectangles leave
            // them out)*. It is no text: no `opaque` (§3a's table names text's background).
            // Inside a bracket it is drawn at once *(Claude's call: it is no path record)*.
            return match at.rect {
                Some(r) if at.options & ETO_OPAQUE != 0 => {
                    self.fill_box(kind, rect_corners(r), box_fill(Fill::Color(bk)));
                }
                _ => self.empty(),
            };
        }
        let area = at.bounds.and_then(bounds_area);
        let count = units.count as u64;
        let has_dx = units.dx.is_some();
        // ETO_PDY gives two values a unit: not one a unit, so unsupported *(Claude's call: the
        // share has none)*. The reader holds a record with Dx to 65 536 units, 131 072 values.
        let dx: Option<Vec<i32>> = units
            .dx
            .filter(|_| count <= MAX_RECORD_DX)
            .map(|d| d.take(2 * units.count).collect());
        // TA_UPDATECP: the current point moves by the advances whenever they are known, drawn,
        // refused at a cap or not, as GDI moves it; when they are not, it cannot move and the
        // record is unsupported (spec 0001 §3a *(Claude's call)*; re-check NEW-3). The layout
        // starts at the point before the move.
        let start = self.state.current;
        let mut moves = true;
        if self.state.text_align & text::TA_UPDATECP != 0 {
            let escapement = self.state.font.as_ref().map_or(0, |f| f.escapement);
            match text::moved(start, dx.as_deref(), units.count, escapement) {
                Some(p) => self.state.current = p,
                None => moves = false,
            }
        }
        // Text in an open bracket, refused or not: GDI adds its outlines to the path; they are not
        // drawn here, so the record is unsupported and the path broken, its use unsupported too
        // (spec 0001 §3a *(Claude's call)*; re-check NEW-3).
        let in_bracket = match self.open_path() {
            Some(b) => {
                b.trace.broken = true;
                true
            }
            None => false,
        };
        // The units are capped before they are copied (spec 0001 §8, "Vector records": 65 536 a
        // record, 1 000 000 a page). The reader charges a record with Dx; one without is charged
        // here, apart *(Claude's call: review-text-build F10)*.
        let unit_room = if has_dx {
            count <= MAX_RECORD_DX
        } else {
            count <= MAX_RECORD_DX && self.text_units.saturating_add(count) <= MAX_PAGE_DX
        };
        if !unit_room {
            return self.unsupported(kind, area);
        }
        if !has_dx {
            self.text_units = self.text_units.saturating_add(count);
        }
        let codes: Vec<u16> = units.units.take(units.count).collect();
        let glyph_indices = at.options & text::ETO_GLYPH_INDEX != 0;
        let read = text::read(&codes, glyph_indices, self.state.font.as_ref(), faces);
        // `emf_text`: one string for each record of at least one unit, drawn or not (spec 0001
        // §5), charged to the list. Past the list's cap the record is unsupported and has none
        // (§5 *(Claude's call)*).
        let bytes = read.text.as_ref().map_or(0, |t| t.len() as u64);
        if !self.memory_fits(bytes) {
            return self.unsupported(kind, area);
        }
        self.memory = self.memory.saturating_add(bytes);
        self.page.facts.text.emf_text.push(read.text);
        if !moves {
            // A text without Dx, in any face, is counted as it is without TA_UPDATECP (log Q3;
            // re-check NEW-4).
            if dx.is_none() {
                let t = &mut self.page.facts.text;
                t.no_advances = t.no_advances.saturating_add(1);
            }
            return self.unsupported(kind, area);
        }
        if in_bracket {
            return self.unsupported(kind, area);
        }
        if !self.matrix_ok {
            return self.unsupported(kind, None);
        }
        // Every face is drawn: embedded, a machine's, a substitute or a symbol line's. No face
        // only when a bundled one failed to load, which its tests rule out: unsupported.
        let Some(face) = read.face else {
            return self.unsupported(kind, area);
        };
        // A stock font (no LOGFONT selected) is Arial, 12 pt (MDI-FORMAT §3.1), as `read` took it.
        let spec = self.state.font.unwrap_or_else(state::FontSpec::stock);
        let mapper = self.mapper();
        // A map that fails its numbers (spec 0001 §3d): `area` null.
        let Some(map) = mapper.map else {
            return self.unsupported(kind, None);
        };
        let [_, _, c, d, ..] = self.page.matrix.map(f64::from);
        let opaque = at.options & ETO_OPAQUE != 0;
        let req = text::Request {
            units: &codes,
            glyph_indices,
            source: text::Source {
                reference: of_point(at.reference),
                align: self.state.text_align,
                dx,
                ems: None,
                small: kind == SMALLTEXTOUT,
            },
            context: text::Context {
                map,
                bound: self.bound,
                current: start,
                points_per_pixel: c.hypot(d),
                map_mode_8: self.state.transforms.map_mode() == 8,
                cm: self.page.matrix,
            },
            color: self.state.text_color,
            cell: (self.state.bk_mode == 2).then_some(bk),
            boxed: at.rect.filter(|_| opaque).map(|r| (bk, mapper.boxed(r))),
            area,
        };
        let built = match text::build(&req, &spec, &face, faces, &mut self.page.fonts) {
            Ok(b) => b,
            Err(text::Outcome::Unsupported(area)) => return self.unsupported(kind, area),
            Err(text::Outcome::Empty) => return self.empty(),
        };
        let clipped = at.rect.filter(|_| at.options & text::ETO_CLIPPED != 0);
        let notes = Notes {
            text: built.notes,
            ..Notes::default()
        };
        let drawn = Drawn {
            shapes: built.shapes,
            texts: built.texts,
            picture: None,
            clipped,
        };
        if self.place(kind, built.area, drawn, notes) {
            let t = &mut self.page.facts.text;
            t.no_unicode = t.no_unicode.saturating_add(built.no_unicode);
            t.missing_glyphs = t.missing_glyphs.saturating_add(built.missing);
            t.no_advances = t.no_advances.saturating_add(u64::from(built.font_advances));
            if let Some(font) = built.font {
                t.add_font(font);
            }
        }
    }

    /// A record of the next thirds; on a page that draws nothing, unsupported (spec 0001 §3a).
    fn later(&mut self, kind: u32, what: Later) {
        if !self.matrix_ok || self.saves.skipped() > 0 {
            return self.unsupported(kind, None);
        }
        self.page.facts.add_later(kind, what);
    }

    /// `SAVEDC`: past 256 saves unsupported, and counted so that each RESTOREDC still undoes its
    /// own SAVEDC; the state at the first skipped one is kept (spec 0001 §8, "Vector records").
    fn save(&mut self) {
        if self.saves.save(&self.state) {
            return self.state_record();
        }
        self.unsupported(SAVEDC, None);
    }

    /// A SAVEDC past the cap: unsupported and counted (the reader gives it so too).
    fn skip_save(&mut self) {
        self.saves.skip(&self.state);
        self.unsupported(SAVEDC, None);
    }

    /// `RESTOREDC`: `rel` is negative and within the saves, the skipped ones first; another is
    /// unsupported.
    fn restore(&mut self, rel: i32) {
        if !self.saves.restore(rel, &mut self.state) {
            return self.unsupported(RESTOREDC, None);
        }
        self.state_record();
    }

    /// An object made at handle `h`: 0 and handles past the header's table are unsupported.
    fn create(&mut self, kind: u32, h: u32, object: Object) {
        if h == 0 || h >= self.handles {
            return self.unsupported(kind, None);
        }
        self.objects.insert(h, object);
        self.state_record();
    }

    /// `SELECTOBJECT`: a free handle and an unknown stock number are ignored (MDI-FORMAT §3.1).
    fn select(&mut self, h: Handle) {
        let (object, handle) = match h {
            Handle::Stock(n) => (state::stock(n), None),
            Handle::Object(i) => (self.objects.get(&i).copied(), Some(i)),
        };
        match object {
            Some(Object::Pen(p)) => {
                self.state.pen = p;
                self.state.pen_handle = handle;
            }
            Some(Object::Brush(b)) => {
                self.state.brush = b;
                self.state.brush_handle = handle;
            }
            Some(Object::Font(f)) => {
                self.state.font = f;
                self.state.font_handle = handle;
            }
            None => {}
        }
        self.state_record();
    }

    /// `DELETEOBJECT`: the object leaves the table; a pen or brush selected from it gives way to
    /// the stock one (`[MS-EMF]` §3.1.1.1 item 6, MDI-FORMAT §3.1). Saved states keep theirs.
    fn delete(&mut self, h: u32) {
        self.objects.remove(&h);
        self.state.delete(h);
        self.saves.each_mut(|s| s.forget(h));
    }

    /// The closed bracket's figures, used up: `None` when no closed bracket waits; `Some(None)` when
    /// it is broken.
    fn take_path(&mut self) -> Option<Option<Vec<Segment>>> {
        if !self.bracket.as_ref().is_some_and(|b| b.closed) {
            return None;
        }
        let b = self.bracket.take()?;
        Some((!b.trace.broken).then_some(b.trace.segments))
    }

    /// FILLPATH and STROKEPATH: the bracket's path filled (every figure closed) or stroked.
    fn use_path(&mut self, kind: u32) {
        let Some(segments) = self.take_path() else {
            return self.unsupported(kind, None);
        };
        if kind == FILLPATH {
            let paints = Paints {
                stroke: false,
                ..shape(0.0)
            };
            self.draw(kind, segments.map(close_all), paints);
        } else {
            self.draw(kind, segments, LINE);
        }
    }

    /// `SELECTCLIPPATH`: the bracket's path, in device pixels, as the clip takes it; its piece
    /// charged by the path's segments. A bracket that took a record under a flat map is
    /// unsupported and marks the clip over (spec 0001 §3d), as a clip record past the cap does.
    fn select_clip_path(&mut self, mode: u32) {
        if self.bracket.as_ref().is_some_and(|b| b.closed && b.flat) {
            self.bracket = None;
            self.state.clip.set_over();
            return self.unsupported(SELECTCLIPPATH, None);
        }
        let Some(segments) = self.take_path() else {
            return self.unsupported(SELECTCLIPPATH, None);
        };
        let path = segments.map(Path);
        let most = path.as_ref().map_or(0, |p| p.0.len() as u64);
        let rule = self.state.rule;
        self.clip_record(SELECTCLIPPATH, most, |clip, pieces| {
            clip.select_path(mode, path.as_ref(), rule, pieces);
        });
    }

    /// BITBLT PATCOPY: its destination box filled with the brush, on the coordinates, right and
    /// bottom out (MDI-FORMAT §3.2); a pattern brush is the next third's. Inside a bracket it is
    /// drawn at once *(Claude's call: it is no path record)*.
    fn pattern_copy(&mut self, b: &Blt<'_>) {
        let (x, y) = of_point(b.dest);
        let corners = [
            x,
            y,
            x + f64::from(b.dest_size.cx),
            y + f64::from(b.dest_size.cy),
        ];
        self.fill_box(BITBLT, corners, box_fill(Fill::Brush(0.0)));
    }

    /// A box of two logical corners, filled: a box the map turns, or a number that fails, is
    /// unsupported; a box of no area draws nothing *(Claude's call)*.
    fn fill_box(&mut self, kind: u32, corners: [f64; 4], paints: Paints) {
        let boxed = self.mapper().boxed_at(corners);
        if self.matrix_ok && boxed.is_some_and(|[l, t, r, b]| l == r || t == b) {
            return self.empty();
        }
        let mut t = Trace::default();
        t.boxed(boxed);
        self.draw(kind, (!t.broken).then_some(t.segments), paints);
    }

    /// A path record: inside an open bracket it joins the path; outside it draws at once.
    fn figure(&mut self, kind: u32, record: &Record<'_>, paints: Paints) {
        let m = self.mapper();
        // A map that flattens the plane draws nothing (spec 0001 §3d) *(Claude's call: GDI refuses
        // such a world transform)*: in a bracket the record adds nothing (its figure ends, so the
        // next record starts its own); at once no segment is left, so the record is empty.
        if let Some(b) = self.bracket.as_mut().filter(|b| !b.closed) {
            let before = b.trace.segments.len();
            trace_record(&mut b.trace, m, &mut self.state.current, record);
            if m.flat() {
                b.trace.segments.truncate(before);
                b.trace.end();
                b.flat = true;
            }
            self.page.facts.in_path = self.page.facts.in_path.saturating_add(1);
            return;
        }
        let mut t = Trace::default();
        trace_record(&mut t, m, &mut self.state.current, record);
        if m.flat() {
            t.segments.clear();
        }
        self.draw(kind, (!t.broken).then_some(t.segments), paints);
    }

    /// The stroke of a pen along `segments`: its device width (MDI-FORMAT §3.2: the logical width
    /// times the x scale, rounded, at least 1), caps, joins, the miter limit (at least 1), and for
    /// style 7 its dash array, with whether the array is reported `dash`. `None` when a number
    /// fails (a dash entry too: spec 0001 §3d).
    ///
    /// Style 7 (MDI-FORMAT §3.2, spec 0001 §3a): the entries in device pixels, not times the width,
    /// dash first, phase 0 (PDF starts the array afresh at each figure and carries it across
    /// corners, as GDI does); times 3 for a pen one device pixel wide. Over 16 entries, or a period
    /// under 1/4 device pixel (entries are whole: all 0, or none *(Claude's call: GDI makes no such
    /// pen)*), the line is solid and reported. Style 6 is solid here: only a box draws it inside.
    fn stroke(&self, pen: &PenSpec, segments: &[Segment]) -> Option<(Stroke, bool)> {
        let width = match pen.width {
            Width::Pixel => 1.0,
            Width::Logical(w) => (w * self.state.transforms.map()?.x_scale())
                .round()
                .max(1.0),
        };
        // The width is a device value held to the bound, as a coordinate; the miter limit is a
        // ratio, clamped to it (spec 0001 §3d).
        let width = number(width).filter(|w| *w <= self.bound)?;
        let miter_limit = f64::from(self.state.miter_limit).min(self.bound).max(1.0);
        let (dash, unkeyed) = match pen.style {
            Style::Solid | Style::InsideFrame => (None, false),
            Style::Dash {
                entries,
                len,
                too_many,
            } => {
                let entries = entries.get(..len).unwrap_or(&[]);
                let unit = if width == 1.0 { 3.0 } else { 1.0 };
                let period = entries.iter().map(|&e| f64::from(e)).sum::<f64>() * unit;
                if too_many || period < 0.25 {
                    (None, true)
                } else {
                    let mut dash = Vec::with_capacity(entries.len());
                    for &e in entries {
                        let v = number(f64::from(e) * unit).filter(|v| v.abs() <= self.bound)?;
                        dash.push(v as f32);
                    }
                    let unkeyed = dash_unkeyed(entries, width, pen.cap, segments);
                    (Some(dash), unkeyed)
                }
            }
        };
        let stroke = Stroke {
            color: pen.color.rgb,
            width: width as f32,
            cap: pen.cap,
            join: pen.join,
            miter_limit: miter_limit as f32,
            dash,
        };
        Some((stroke, unkeyed))
    }

    /// The shapes of a drawing (fill first, then the line), or why it is not drawn; `notes` takes
    /// what it is reported for.
    fn shapes(
        &self,
        segments: &[Segment],
        paints: Paints,
        notes: &mut Notes,
    ) -> Result<Vec<Shape>, Fault> {
        let pen = match (paints.stroke, self.state.pen) {
            (false, _) | (true, Pen::Null) => None,
            (true, Pen::Draws(pen)) => Some(pen),
            (true, Pen::Pattern) => return Err(Fault::Later(Later::Pattern)),
            (true, Pen::Unsupported(_)) => return Err(Fault::Area),
        };
        let fill = match paints.fill {
            Fill::None => None,
            Fill::Color(c) => Some((0.0, c)),
            Fill::Brush(at) => match self.state.brush {
                Brush::Null => None,
                Brush::Solid(c) => Some((at, c)),
                Brush::Pattern(cell) => {
                    // A pen of style 6 over a pattern: no key, no record of the share.
                    if pen.is_some_and(|p| matches!(p.style, Style::InsideFrame))
                        && paints.frame.is_some()
                    {
                        return Err(Fault::Later(Later::Pattern));
                    }
                    let tile = self.tile(cell, notes);
                    let mut shapes = vec![Shape {
                        path: offset(segments, at),
                        paint: Paint::Pattern(Box::new(tile), self.state.rule),
                    }];
                    // A pattern brush draws no outline (spec 0001 §3a, the POLYGON16 row).
                    if let Some(pen) = pen {
                        shapes.push(self.pen_line(&pen, segments, notes)?);
                    }
                    return Ok(shapes);
                }
                Brush::Unsupported(_) => return Err(Fault::Area),
            },
        };
        if let (Some(pen), Some(frame)) = (pen, paints.frame)
            && matches!(pen.style, Style::InsideFrame)
        {
            return self.inside_frame(&pen, frame, fill.map(|(_, c)| c), notes);
        }
        let mut shapes = Vec::with_capacity(2);
        if let Some((at, c)) = fill {
            notes.color |= c.unkeyed;
            shapes.push(Shape {
                path: offset(segments, at),
                paint: Paint::Fill(c.rgb, self.state.rule),
            });
        }
        // POLYGON16 with the null pen: a line of one pixel in the solid brush's colour (a pattern
        // brush returned above, without it).
        let line = match pen {
            Some(pen) => Some(pen),
            None if paints.outline && matches!(self.state.pen, Pen::Null) => {
                fill.map(|(_, color)| PenSpec {
                    color,
                    width: Width::Pixel,
                    style: Style::Solid,
                    cap: Cap::Butt,
                    join: Join::Miter,
                })
            }
            None => None,
        };
        if let Some(pen) = line {
            shapes.push(self.pen_line(&pen, segments, notes)?);
        }
        Ok(shapes)
    }

    /// The line of `pen` along `segments`, at pixel centres.
    fn pen_line(
        &self,
        pen: &PenSpec,
        segments: &[Segment],
        notes: &mut Notes,
    ) -> Result<Shape, Fault> {
        let (stroke, dash) = self.stroke(pen, segments).ok_or(Fault::Null)?;
        notes.color |= pen.color.unkeyed;
        notes.dash |= dash;
        Ok(Shape {
            path: offset(segments, 0.5),
            paint: Paint::Stroke(stroke),
        })
    }

    /// A pen of style 6 on a box (MDI-FORMAT §3.2, spec 0001 §3a): the inclusive box `[l, r + 1]`
    /// shrunk by half the pen's width each side, filled with the brush and stroked; a box no wider
    /// or no taller than the pen *(Claude's call: either side; the pen then covers it)* is filled
    /// with the pen's colour alone. Reported `inside-frame`.
    fn inside_frame(
        &self,
        pen: &PenSpec,
        frame: Frame,
        brush: Option<state::Color>,
        notes: &mut Notes,
    ) -> Result<Vec<Shape>, Fault> {
        let (stroke, _) = self.stroke(pen, &[]).ok_or(Fault::Null)?;
        notes.inside_frame = true;
        notes.color |= pen.color.unkeyed;
        let figure = |b: [f64; 4]| {
            let mut t = Trace::default();
            if frame.ellipse {
                t.ellipse(Some(b));
            } else {
                t.boxed(Some(b));
            }
            Path(t.segments)
        };
        let w = f64::from(stroke.width);
        let [l, t, r, b] = frame.boxed;
        let (r, b) = (r + 1.0, b + 1.0);
        if r - l <= w || b - t <= w {
            return Ok(vec![Shape {
                path: figure([l, t, r, b]),
                paint: Paint::Fill(stroke.color, Rule::NonZero),
            }]);
        }
        let h = w / 2.0;
        let path = figure([l + h, t + h, r - h, b - h]);
        let mut shapes = Vec::with_capacity(2);
        if let Some(c) = brush {
            notes.color |= c.unkeyed;
            shapes.push(Shape {
                path: path.clone(),
                paint: Paint::Fill(c.rgb, self.state.rule),
            });
        }
        shapes.push(Shape {
            path,
            paint: Paint::Stroke(stroke),
        });
        Ok(shapes)
    }

    /// One drawing record: routed (ROP2, pen, brush, clip), then its shapes in the list.
    fn draw(&mut self, kind: u32, segments: Option<Vec<Segment>>, paints: Paints) {
        // Under ROP2 9 only a POLYGON16 drawn at once (in a bracket it reaches here as the
        // bracket's use) may be the SRCINVERT trio's polygon (spec 0001 §3a); any other record goes
        // the way of a ROP2 other than 13 below.
        if paints.rop2 && self.state.rop2 == ROP2_MASK && kind == POLYGON16 {
            return self.trio_polygon(segments);
        }
        let Some(segments) = segments.filter(|_| self.matrix_ok) else {
            return self.unsupported(kind, None);
        };
        if !Trace::draws(&segments) {
            return self.empty();
        }
        // The box is the ink's when the shapes are known (the pen's reach included), else the
        // points'.
        let points = Path(segments.clone()).bounds();
        let mut notes = Notes::default();
        let shapes = self.shapes(&segments, paints, &mut notes);
        let area = shapes.as_deref().ok().and_then(ink).or(points);
        if paints.rop2 && self.state.rop2 != ROP2_COPY {
            return self.unsupported(kind, area);
        }
        let shapes = match shapes {
            Ok(shapes) => shapes,
            Err(Fault::Later(what)) => return self.later(kind, what),
            Err(Fault::Area) => return self.unsupported(kind, points),
            Err(Fault::Null) => return self.unsupported(kind, None),
        };
        if shapes.is_empty() {
            return self.empty();
        }
        let drawn = Drawn {
            shapes,
            ..Drawn::default()
        };
        self.place(kind, area, drawn, notes);
    }

    /// A drawing's shapes, texts and picture under the clip in force, charged (spec 0001 §8), into
    /// the list; whether it went in. A picture is charged as its matrix (six numbers) and one run,
    /// and its list entry's bytes.
    fn place(&mut self, kind: u32, area: Option<[i64; 4]>, drawn: Drawn, notes: Notes) -> bool {
        let Drawn {
            shapes,
            texts,
            picture,
            clipped,
        } = drawn;
        // While a SAVEDC past the cap is not undone nothing is drawn (spec 0001 §8, "Vector
        // records").
        if self.saves.skipped() > 0 {
            self.unsupported(kind, area);
            return false;
        }
        let in_force = match clipped {
            Some(r) => self
                .state
                .clip
                .in_force_within(r, self.state.transforms.map()),
            None => self.state.clip.in_force(),
        };
        let clip = match in_force {
            InForce::Over => {
                self.unsupported(kind, area);
                return false;
            }
            InForce::Empty => {
                self.empty();
                return false;
            }
            InForce::Draw(c) => c,
        };
        // A drawing none of whose ink reaches the page is counted, not drawn (spec 0001 §5): the
        // box is the ink's, and the page's right and bottom edges are out.
        let [pl, ptop, pr, pb] = self.state.clip.page_box();
        if area.is_some_and(|[l, t, r, b]| r <= pl || b <= ptop || l >= pr || t >= pb) {
            self.page.facts.outside_page = self.page.facts.outside_page.saturating_add(1);
            return false;
        }
        // Defence only: no record reaches it (review-draw-tests MINOR 3). `finish` refuses a path
        // of one verb or of a non-finite box; every path here has a line or a curve
        // (`Trace::draws`) of checked numbers. The guard stays because spec 0001 §3d meets
        // krilla's refusal while the list is built, never in the writer.
        if !shapes.iter().all(|s| krilla_takes(&s.path)) {
            self.unsupported(kind, None);
            return false;
        }
        // The charge, before anything is added: the list's bytes of the drawing (and of its clip
        // when it is new), and the content of its shapes, each a run, and of the clip written
        // around it, the rectangle a run of four numbers and each piece a run of its own. A
        // pattern's cell is a stream of its own, one run more (spec 0001 §3d "Clips").
        let fresh = self.page.clips.last() != Some(&clip);
        let mut bytes = DRAWING_BYTES;
        let mut numbers = 0u64;
        let mut runs = 0u64;
        for s in &shapes {
            bytes = bytes.saturating_add(shape_bytes(s));
            numbers = numbers.saturating_add(s.numbers());
            runs = runs.saturating_add(if matches!(s.paint, Paint::Pattern(..)) {
                2
            } else {
                1
            });
        }
        if let Some(p) = &picture {
            bytes = bytes.saturating_add(p.list_bytes());
            // Its matrix, and a mask's fill colour, set before it is drawn.
            let fill = if matches!(p.how, picture::How::Stencil { .. }) {
                3
            } else {
                0
            };
            numbers = numbers.saturating_add(6 + fill);
            runs = runs.saturating_add(1);
            if let Some(n) = p.clip_numbers() {
                numbers = numbers.saturating_add(n);
                runs = runs.saturating_add(1);
            }
        }
        // A text run: its list bytes (its `emf_text` was charged when it was read); its content
        // the colour, the origin and the size, and the axes, one run; each glyph 20 bytes as a
        // number is (§8, "each glyph").
        let mut glyphs = 0u64;
        for t in &texts {
            let n = t.glyphs.len() as u64;
            bytes = bytes
                .saturating_add(TEXT_BYTES)
                .saturating_add(n.saturating_mul(GLYPH_BYTES));
            numbers = numbers.saturating_add(if t.axes.is_some() { 10 } else { 6 });
            runs = runs.saturating_add(1);
            glyphs = glyphs.saturating_add(n);
        }
        if clip.rect.is_some() {
            numbers = numbers.saturating_add(4);
            runs = runs.saturating_add(1);
        }
        for &i in &clip.pieces {
            let n = self.piece_numbers.get(i).copied().unwrap_or(0);
            numbers = numbers.saturating_add(n);
            runs = runs.saturating_add(1);
        }
        if fresh {
            let indices = (clip.pieces.len() as u64).saturating_mul(INDEX_BYTES);
            bytes = bytes.saturating_add(CLIP_BYTES).saturating_add(indices);
        }
        // Past a page's cap the record is unsupported (spec 0001 §8, "Vector records").
        let content = numbers
            .saturating_add(self.page.glyphs)
            .saturating_add(glyphs);
        if !self.memory_fits(bytes) || !self.content_fits(content, runs) {
            self.unsupported(kind, area);
            return false;
        }
        self.memory = self.memory.saturating_add(bytes);
        self.page.numbers = self.page.numbers.saturating_add(numbers);
        self.page.runs = self.page.runs.saturating_add(runs);
        self.page.glyphs = self.page.glyphs.saturating_add(glyphs);
        let t = notes.text;
        for (on, kind) in [
            (notes.color || t.color, Unkeyed::Color),
            (notes.dash, Unkeyed::Dash),
            (notes.inside_frame, Unkeyed::InsideFrame),
            (notes.scaled, Unkeyed::Scaled),
            (notes.source, Unkeyed::Source),
            (notes.srcand, Unkeyed::Srcand),
            (notes.pattern, Unkeyed::Pattern),
            (t.opaque, Unkeyed::Opaque),
            (t.layout.font_size, Unkeyed::FontSize),
            (t.layout.text_scale, Unkeyed::TextScale),
            (t.layout.font_width, Unkeyed::FontWidth),
            (t.letter, Unkeyed::Letter),
            (t.glyph_index, Unkeyed::GlyphIndex),
            (t.no_advances, Unkeyed::NoAdvances),
            (t.align_top, Unkeyed::AlignTop),
            (t.font_style, Unkeyed::FontStyle),
            (t.embedded_missing, Unkeyed::EmbeddedFontMissing),
            (t.symbol, Unkeyed::Symbol),
        ] {
            if on {
                self.page.facts.add_unkeyed(kind, area);
            }
        }
        let clip = match self.page.clips.last() {
            Some(last) if *last == clip => self.page.clips.len() - 1,
            _ => {
                self.page.clips.push(clip);
                self.page.clips.len() - 1
            }
        };
        self.page.drawings.push(super::list::Drawing {
            record: kind,
            clip,
            shapes,
            texts,
            picture,
        });
        self.page.facts.drawn = self.page.facts.drawn.saturating_add(1);
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use crate::draw::list::{Cap, Clip, Drawing, FontKey, FontUse, Found, Join, Rgb};
    use crate::emf::Reader;
    use crate::enc::emf as enc;
    use crate::limits::MAX_SAVES;

    /// The encoder's device size, A4 at 300 dpi.
    const DEVICE: [u32; 2] = [2480, 3508];
    const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
    const WHITE: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    const STOCK: u32 = 0x8000_0000;
    /// The ink of the triangle (0,0) (10,0) (10,10) with the start's pen (one pixel, mitred): its
    /// outline on the centres 0.5 .. 10.5, and its two corners of 45° reach 1.31 px further.
    const TRIANGLE_INK: Option<[i64; 4]> = Some([-1, -1, 12, 12]);

    fn sheet(turn: Turn) -> Sheet {
        let [w, h] = match turn {
            Turn::Quarter | Turn::ThreeQuarters => [DEVICE[1], DEVICE[0]],
            Turn::None | Turn::Half => DEVICE,
        };
        Sheet {
            pixels: [w, h],
            width_pt: f64::from(w) * 72.0 / 300.0,
            height_pt: f64::from(h) * 72.0 / 300.0,
        }
    }

    /// Every record lands in one count; HEADER and EOF are the two more.
    pub(super) fn check_counts(p: &Page) {
        let f = &p.facts;
        let unsupported: u64 = f.unsupported.iter().map(|e| e.count).sum();
        let later: u64 = f.not_drawn_yet.iter().map(|e| e.2).sum();
        assert_eq!(
            f.records,
            2 + f.drawn + f.empty + f.in_path + f.state + unsupported + later + f.outside_page,
            "{f:?}"
        );
    }

    fn turned(rs: &[Vec<u8>], turn: Turn, sheet: Sheet) -> Page {
        let e = enc::emf_of(rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let page = draw_page(&mut records, turn, sheet).unwrap();
        check_counts(&page);
        page
    }

    fn page(rs: &[Vec<u8>]) -> Page {
        turned(rs, Turn::None, sheet(Turn::None))
    }

    /// The page of `rs` with the EMF header's device patched to `device`, on the A4 sheet.
    fn on_device(rs: &[Vec<u8>], device: [u32; 2], sheet: Sheet) -> Page {
        let mut e = enc::emf_of(rs);
        enc::put32(&mut e, enc::at::DEVICE, device[0]);
        enc::put32(&mut e, enc::at::DEVICE + 4, device[1]);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let page = draw_page(&mut records, Turn::None, sheet).unwrap();
        check_counts(&page);
        page
    }

    /// A builder for records pushed by hand (what the reader would not give).
    fn builder() -> Builder {
        let e = enc::emf_of(&[]);
        let mut reader = Reader::new();
        let records = reader.records(&e).unwrap();
        Builder::new(records.header(), Turn::None, sheet(Turn::None))
    }

    fn p(x: f32, y: f32) -> Pt {
        Pt { x, y }
    }

    fn mv(x: f32, y: f32) -> Segment {
        Segment::MoveTo(p(x, y))
    }

    fn ln(x: f32, y: f32) -> Segment {
        Segment::LineTo(p(x, y))
    }

    fn one_pixel(color: Rgb) -> Stroke {
        Stroke {
            color,
            width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            miter_limit: 10.0,
            dash: None,
        }
    }

    fn stroked(path: Vec<Segment>) -> Shape {
        Shape {
            path: Path(path),
            paint: Paint::Stroke(one_pixel(BLACK)),
        }
    }

    fn filled(path: Vec<Segment>, rule: Rule) -> Shape {
        Shape {
            path: Path(path),
            paint: Paint::Fill(WHITE, rule),
        }
    }

    fn only(p: &Page) -> &Drawing {
        assert_eq!(p.drawings.len(), 1, "{:?}", p.facts);
        &p.drawings[0]
    }

    fn select(n: u32) -> Vec<u8> {
        enc::word(37, n)
    }

    fn move_to(x: i32, y: i32) -> Vec<u8> {
        enc::pair(27, x, y)
    }

    fn line_to(x: i32, y: i32) -> Vec<u8> {
        enc::pair(54, x, y)
    }

    fn apply(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }

    #[test]
    fn each_turns_cm_takes_a_known_point_to_the_turned_page() {
        // Device (100, 200) is (24, 48) points on the unturned page of 595.2 x 841.92.
        for (turn, want) in [
            (Turn::None, (24.0, 48.0)),
            (Turn::Quarter, (841.92 - 48.0, 24.0)),
            (Turn::Half, (595.2 - 24.0, 841.92 - 48.0)),
            (Turn::ThreeQuarters, (48.0, 595.2 - 24.0)),
        ] {
            let page = turned(&[], turn, sheet(turn));
            let (x, y) = apply(page.matrix, 100.0, 200.0);
            assert!(
                (x - want.0).abs() < 1e-3 && (y - want.1).abs() < 1e-3,
                "{turn:?}: {x}, {y}"
            );
            assert_eq!(page.facts.device_mismatch, None);
            assert_eq!(page.device, [2480, 3508]);
            let rot = u64::from(turn == Turn::Half);
            assert_eq!(page.facts.unkeyed_count(Unkeyed::Rot180), rot);
            // The page's corners go to the turned page's corners.
            let (x, y) = apply(page.matrix, 2480.0, 3508.0);
            let s = sheet(turn);
            let corners = [
                (0.0, 0.0),
                (s.width_pt as f32, 0.0),
                (0.0, s.height_pt as f32),
                (s.width_pt as f32, s.height_pt as f32),
            ];
            assert!(
                corners
                    .iter()
                    .any(|c| (c.0 - x).abs() < 1e-2 && (c.1 - y).abs() < 1e-2),
                "{turn:?}"
            );
        }
    }

    #[test]
    fn a_device_size_unlike_the_tags_is_reported_and_stretched_each_axis() {
        let s = Sheet {
            pixels: [1240, 3508],
            width_pt: 297.6,
            height_pt: 841.92,
        };
        let page = turned(&[], Turn::None, s);
        assert_eq!(page.facts.device_mismatch, Some([2480, 3508]));
        let (x, y) = apply(page.matrix, 2480.0, 3508.0);
        assert!((x - 297.6).abs() < 1e-3 && (y - 841.92).abs() < 1e-3);
        // Unturned tags under a quarter turn are a mismatch too.
        let page = turned(&[], Turn::Quarter, sheet(Turn::None));
        assert_eq!(page.facts.device_mismatch, Some([2480, 3508]));
    }

    #[test]
    fn lineto_draws_from_the_current_point_on_pixel_centres() {
        let page = page(&[move_to(10, 20), line_to(30, 20)]);
        let d = only(&page);
        assert_eq!(d.record, LINETO);
        assert_eq!(
            d.shapes,
            vec![stroked(vec![mv(10.5, 20.5), ln(30.5, 20.5)])]
        );
        assert_eq!(page.clips, vec![Clip::default()]);
        assert_eq!(d.clip, 0);
        assert_eq!(page.facts.drawn, 1);
        assert_eq!(page.facts.state, 1);
    }

    #[test]
    fn polyline_does_not_move_the_current_point_and_polylineto_does() {
        let page = page(&[
            move_to(1, 1),
            enc::poly16(87, &[(5, 5), (9, 5)]),
            line_to(2, 1),
            enc::poly16(89, &[(3, 3), (4, 3)]),
            line_to(4, 4),
        ]);
        let paths: Vec<_> = page
            .drawings
            .iter()
            .map(|d| (d.record, d.shapes[0].path.0.clone()))
            .collect();
        assert_eq!(
            paths,
            vec![
                (POLYLINE16, vec![mv(5.5, 5.5), ln(9.5, 5.5)]),
                (LINETO, vec![mv(1.5, 1.5), ln(2.5, 1.5)]),
                (POLYLINETO16, vec![mv(2.5, 1.5), ln(3.5, 3.5), ln(4.5, 3.5)]),
                (LINETO, vec![mv(4.5, 3.5), ln(4.5, 4.5)]),
            ]
        );
    }

    #[test]
    fn polygon_fills_on_the_coordinates_and_strokes_on_the_centres() {
        let page = page(&[enc::poly16(86, &[(0, 0), (10, 0), (10, 10)])]);
        let d = only(&page);
        assert_eq!(
            d.shapes,
            vec![
                filled(
                    vec![mv(0.0, 0.0), ln(10.0, 0.0), ln(10.0, 10.0), Segment::Close],
                    Rule::EvenOdd
                ),
                stroked(vec![
                    mv(0.5, 0.5),
                    ln(10.5, 0.5),
                    ln(10.5, 10.5),
                    Segment::Close
                ]),
            ]
        );
        // Fill mode 2 is non-zero.
        let page = super::tests::page(&[
            enc::word(19, 2),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
        ]);
        assert_eq!(
            only(&page).shapes[0].paint,
            Paint::Fill(WHITE, Rule::NonZero)
        );
    }

    #[test]
    fn polypolygon_is_closed_figures_one_a_polygon() {
        let a: &[(i16, i16)] = &[(0, 0), (4, 0), (4, 4)];
        let b: &[(i16, i16)] = &[(10, 10), (14, 10), (14, 14), (10, 10)];
        let page = page(&[select(STOCK + 8), enc::polypolygon16(&[a, b])]);
        let d = only(&page);
        assert_eq!(d.record, POLYPOLYGON16);
        assert_eq!(
            d.shapes,
            vec![filled(
                vec![
                    mv(0.0, 0.0),
                    ln(4.0, 0.0),
                    ln(4.0, 4.0),
                    Segment::Close,
                    mv(10.0, 10.0),
                    ln(14.0, 10.0),
                    ln(14.0, 14.0),
                    ln(10.0, 10.0),
                    Segment::Close
                ],
                Rule::EvenOdd
            )]
        );
    }

    #[test]
    fn beziers_from_their_first_point_and_from_the_current_point() {
        let c = |a: (f32, f32), b: (f32, f32), e: (f32, f32)| {
            Segment::CubicTo(p(a.0, a.1), p(b.0, b.1), p(e.0, e.1))
        };
        let page = page(&[
            enc::poly16(85, &[(0, 0), (1, 2), (3, 2), (4, 0)]),
            move_to(10, 10),
            enc::poly16(88, &[(11, 12), (13, 12), (14, 10)]),
            line_to(20, 10),
        ]);
        let paths: Vec<_> = page
            .drawings
            .iter()
            .map(|d| d.shapes[0].path.0.clone())
            .collect();
        assert_eq!(
            paths,
            vec![
                vec![mv(0.5, 0.5), c((1.5, 2.5), (3.5, 2.5), (4.5, 0.5))],
                vec![mv(10.5, 10.5), c((11.5, 12.5), (13.5, 12.5), (14.5, 10.5))],
                vec![mv(14.5, 10.5), ln(20.5, 10.5)],
            ]
        );
    }

    #[test]
    fn polydraw_moves_lines_curves_and_closes() {
        let page = page(&[
            enc::polydraw16(
                &[(0, 0), (10, 0), (10, 10), (20, 10), (20, 0)],
                &[6, 2, 4, 4, 5],
            ),
            // The close left the current point at the figure's start.
            line_to(5, 5),
        ]);
        assert_eq!(page.drawings.len(), 2);
        assert_eq!(
            page.drawings[0].shapes[0].path.0,
            vec![
                mv(0.5, 0.5),
                ln(10.5, 0.5),
                Segment::CubicTo(p(10.5, 10.5), p(20.5, 10.5), p(20.5, 0.5)),
                Segment::Close
            ]
        );
        assert_eq!(
            page.drawings[1].shapes[0].path.0,
            vec![mv(0.5, 0.5), ln(5.5, 5.5)]
        );
        // A broken Bézier group (pushed by hand: the reader refuses it) is unsupported.
        let mut b = builder();
        let points = [0u8, 0, 0, 0, 1, 0, 1, 0];
        let types = [6u8, 4];
        b.push(&Record::PolyDraw16(PolyDraw16 {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            },
            points: crate::emf::Points16(&points),
            types: &types,
        }));
        let page = b.finish();
        assert_eq!(page.facts.unsupported_count(POLYDRAW16), 1);
    }

    #[test]
    fn rectangle_is_inclusive_with_a_pen_and_one_less_with_the_null_pen() {
        let page = page(&[enc::boxed(43, [10, 20, 0, 5])]);
        let box_at = |l: f32, t: f32, r: f32, b: f32| {
            vec![mv(l, t), ln(r, t), ln(r, b), ln(l, b), Segment::Close]
        };
        assert_eq!(
            only(&page).shapes,
            vec![
                filled(box_at(0.5, 5.5, 10.5, 20.5), Rule::EvenOdd),
                stroked(box_at(0.5, 5.5, 10.5, 20.5)),
            ]
        );
        let page = super::tests::page(&[select(STOCK + 8), enc::boxed(43, [0, 5, 10, 20])]);
        assert_eq!(
            only(&page).shapes,
            vec![filled(box_at(0.0, 5.0, 10.0, 20.0), Rule::EvenOdd)]
        );
        // The null pen and the null brush draw nothing.
        let page = super::tests::page(&[
            select(STOCK + 8),
            select(STOCK + 5),
            enc::boxed(43, [0, 5, 10, 20]),
        ]);
        assert_eq!(page.facts.empty, 1);
        assert!(page.drawings.is_empty());
    }

    #[test]
    fn ellipse_is_four_curves_in_the_box() {
        let page = page(&[enc::boxed(42, [0, 0, 10, 20])]);
        let d = only(&page);
        assert_eq!(d.record, ELLIPSE);
        let path = &d.shapes[1].path;
        assert_eq!(path.0.len(), 6);
        assert_eq!(path.0[0], mv(10.5, 10.5));
        assert_eq!(path.bounds(), Some([0, 0, 11, 21]));
        let Segment::CubicTo(a, _, e) = path.0[1] else {
            panic!("a curve")
        };
        assert_eq!(e, p(5.5, 20.5));
        assert!((a.y - (10.5 + 10.0 * KAPPA as f32)).abs() < 1e-3);
    }

    #[test]
    fn a_bracket_joins_records_and_fillpath_strokepath_use_it_up() {
        let path = |use_kind: u32| {
            page(&[
                enc::bare(59),
                move_to(10, 10),
                line_to(20, 10),
                line_to(20, 20),
                enc::bare(61),
                move_to(30, 30),
                line_to(40, 30),
                enc::bare(60),
                enc::boxed(use_kind, enc::BOX),
            ])
        };
        let fill = path(62);
        let d = only(&fill);
        assert_eq!(d.record, FILLPATH);
        // FILLPATH closes the open figure.
        assert_eq!(
            d.shapes,
            vec![filled(
                vec![
                    mv(10.0, 10.0),
                    ln(20.0, 10.0),
                    ln(20.0, 20.0),
                    Segment::Close,
                    mv(30.0, 30.0),
                    ln(40.0, 30.0),
                    Segment::Close
                ],
                Rule::EvenOdd
            )]
        );
        assert_eq!(fill.facts.in_path, 5);
        let stroke = path(64);
        assert_eq!(
            only(&stroke).shapes,
            vec![stroked(vec![
                mv(10.5, 10.5),
                ln(20.5, 10.5),
                ln(20.5, 20.5),
                Segment::Close,
                mv(30.5, 30.5),
                ln(40.5, 30.5),
            ])]
        );
    }

    #[test]
    fn closefigure_takes_the_current_point_to_the_figures_start() {
        let page = page(&[
            enc::bare(59),
            move_to(10, 10),
            line_to(20, 10),
            enc::bare(61),
            line_to(10, 20),
            enc::bare(60),
            enc::boxed(64, enc::BOX),
        ]);
        assert_eq!(
            only(&page).shapes[0].path.0,
            vec![
                mv(10.5, 10.5),
                ln(20.5, 10.5),
                Segment::Close,
                mv(10.5, 10.5),
                ln(10.5, 20.5)
            ]
        );
    }

    #[test]
    fn shapes_join_a_bracket_without_offsets() {
        let page = page(&[
            enc::bare(59),
            enc::boxed(43, [0, 0, 4, 4]),
            enc::poly16(86, &[(10, 10), (12, 10), (12, 12)]),
            enc::bare(60),
            enc::boxed(62, enc::BOX),
        ]);
        assert_eq!(
            only(&page).shapes[0].path.0,
            vec![
                mv(0.0, 0.0),
                ln(4.0, 0.0),
                ln(4.0, 4.0),
                ln(0.0, 4.0),
                Segment::Close,
                mv(10.0, 10.0),
                ln(12.0, 10.0),
                ln(12.0, 12.0),
                Segment::Close
            ]
        );
    }

    #[test]
    fn selectclippath_takes_the_bracket_as_the_clip() {
        let page = page(&[
            enc::bare(59),
            enc::boxed(43, [100, 100, 200, 300]),
            enc::bare(60),
            enc::word(67, 1),
            line_to(150, 150),
            line_to(160, 160),
        ]);
        assert_eq!(page.drawings.len(), 2);
        assert_eq!(
            page.clips,
            vec![Clip {
                rect: Some([100, 100, 200, 300]),
                pieces: vec![]
            }]
        );
        // The same clip is named once.
        assert!(page.drawings.iter().all(|d| d.clip == 0));
    }

    #[test]
    fn a_broken_bracket_is_unsupported_and_its_clip_over() {
        let broken = |use_record: Vec<u8>| {
            page(&[
                enc::bare(59),
                // 30000 times 1e6 passes no check.
                enc::set_world([1e6, 0.0, 0.0, 1e6, 0.0, 0.0]),
                line_to(30_000, 1),
                enc::set_world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                enc::bare(60),
                use_record,
                enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            ])
        };
        let fill = broken(enc::boxed(62, enc::BOX));
        assert_eq!(fill.facts.unsupported_count(FILLPATH), 1);
        assert_eq!(fill.facts.unsupported[0].area, None);
        assert_eq!(fill.facts.drawn, 1);
        let clip = broken(enc::word(67, 5));
        assert_eq!(clip.facts.unsupported_count(POLYGON16), 1);
        assert_eq!(clip.facts.unsupported[0].area, TRIANGLE_INK);
        assert_eq!(clip.facts.drawn, 0);
    }

    #[test]
    fn an_unclosed_bracket_draws_nothing() {
        let page = page(&[enc::bare(59), move_to(1, 1), line_to(5, 5)]);
        assert!(page.drawings.is_empty());
        assert_eq!(page.facts.in_path, 2);
        // A use without a closed bracket, pushed by hand, is unsupported.
        let mut b = builder();
        for r in [
            Record::FillPath(Rect::default()),
            Record::StrokePath(Rect::default()),
            Record::SelectClipPath(1),
            Record::EndPath,
        ] {
            b.push(&r);
        }
        let page = b.finish();
        check_counts(&page);
        for kind in [FILLPATH, STROKEPATH, SELECTCLIPPATH, ENDPATH] {
            assert_eq!(page.facts.unsupported_count(kind), 1, "{kind}");
        }
    }

    #[test]
    fn under_rop2_9_a_polygon16_with_no_srcinvert_and_every_other_record_are_unsupported() {
        // review-draw-walk F11: a LINETO, a RECTANGLE and a bracket's FILLPATH under ROP2 9 are
        // unsupported with their boxes; so is a POLYGON16 drawn at once that no SRCINVERT is
        // held for (the trio: `pictures.rs`).
        let page = page(&[
            enc::word(20, 9),
            line_to(10, 10),
            enc::boxed(43, [0, 0, 9, 9]),
            enc::bare(59),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            enc::bare(60),
            enc::boxed(FILLPATH, enc::BOX),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
        ]);
        assert!(page.facts.not_drawn_yet.is_empty());
        for kind in [LINETO, RECTANGLE, FILLPATH, POLYGON16] {
            assert_eq!(page.facts.unsupported_count(kind), 1, "{kind}");
        }
        assert!(page.facts.unsupported.iter().all(|e| e.area.is_some()));
        assert_eq!(page.facts.drawn, 0);
    }

    #[test]
    fn a_polygon_under_rop2_9_or_another_is_unsupported_with_its_box() {
        let page = page(&[
            enc::word(20, 9),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            enc::word(20, 6),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            enc::word(20, 13),
            line_to(3, 3),
        ]);
        // Under ROP2 9 its points' box (it would be a clip), under 6 its ink's: here the same.
        assert!(page.facts.not_drawn_yet.is_empty());
        assert_eq!(page.facts.unsupported_count(86), 2);
        assert!(
            page.facts
                .unsupported
                .iter()
                .all(|e| e.area == TRIANGLE_INK)
        );
        assert_eq!(page.facts.drawn, 1);
    }

    #[test]
    fn a_lone_srcinvert_is_unsupported_and_text_without_a_document_font_waits() {
        // SRCCOPY pictures and masks are drawn (`pictures.rs`); a SRCINVERT that no trio
        // completes is unsupported with its box. Text in the stock font, with no document's
        // font, is drawn in Arial's substitute (`text.rs`).
        const SRCINVERT: u32 = 0x0066_0046;
        let cell = enc::bmp(8, 8, 1);
        let page = page(&[
            enc::blt(76, SRCINVERT, Some(&enc::bmp(8, 8, 1))),
            enc::stretch_dibits(SRCINVERT, Some(&enc::bmp(4, 4, 1))),
            enc::small_text_wide(&[0x41], true),
            enc::text_out(&[0x41], None, 0),
            enc::mono_brush(1, &cell),
            select(1),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            // A line does not use the brush.
            line_to(4, 4),
        ]);
        assert!(page.facts.not_drawn_yet.is_empty());
        assert_eq!(page.facts.unsupported_count(BITBLT), 1);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert!(page.facts.unsupported.iter().all(|e| e.area.is_some()));
        // The two texts, the line, and the polygon in the pattern (`patterns.rs`).
        assert_eq!(page.facts.drawn, 4);
        let fonts = &page.facts.text.fonts;
        assert_eq!(fonts.len(), 1, "one entry for the two texts");
        assert_eq!(fonts[0].face, "Arial".encode_utf16().collect::<Vec<u16>>());
        assert_eq!(
            (fonts[0].found, fonts[0].used.as_deref()),
            (Found::Substitute, Some("Liberation Sans"))
        );
    }

    #[test]
    fn an_unsupported_record_has_no_box() {
        let page = page(&[enc::word(20, 13), enc::bare(2)]);
        assert_eq!(page.facts.unsupported.len(), 1);
        assert_eq!(page.facts.unsupported[0].area, None);
    }

    #[test]
    fn a_drawing_under_an_over_clip_is_unsupported_and_under_an_empty_one_empty() {
        let page = page(&[
            enc::clip_rgn(3, &[[0, 0, 5, 5]]),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            enc::clip_rgn(5, &[]),
            enc::boxed(30, [5, 5, 5, 9]),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
        ]);
        assert_eq!(page.facts.unsupported_count(86), 1);
        assert_eq!(page.facts.unsupported[0].area, TRIANGLE_INK);
        assert_eq!(page.facts.empty, 1);
        assert!(page.drawings.is_empty());
    }

    #[test]
    fn restoredc_brings_back_the_pen_and_the_clip() {
        let page = page(&[
            enc::bare(33),
            select(STOCK + 8),
            enc::boxed(30, [0, 0, 50, 50]),
            enc::restore_dc(-1),
            line_to(100, 100),
        ]);
        let d = only(&page);
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(page.clips[d.clip], Clip::default());
        // Two saves, restored two deep at once.
        let page = super::tests::page(&[
            enc::bare(33),
            enc::word(20, 6),
            enc::bare(33),
            enc::word(20, 7),
            enc::restore_dc(-2),
            line_to(1, 1),
        ]);
        assert_eq!(page.facts.drawn, 1);
        // Past the bottom, pushed by hand: unsupported, the state kept.
        let mut b = builder();
        b.push(&Record::SaveDc);
        b.push(&Record::SetRop2(6));
        b.push(&Record::RestoreDc(-2));
        b.push(&Record::RestoreDc(0));
        b.push(&Record::RestoreDc(i32::MIN));
        let page = b.finish();
        check_counts(&page);
        assert_eq!(page.facts.unsupported_count(RESTOREDC), 3);
    }

    #[test]
    fn objects_are_made_selected_and_deleted() {
        let page = page(&[
            enc::create_pen(1, 0, 4, 0x0000_00ff),
            enc::create_brush(2, 0, 0x0000_ff00, 0),
            select(1),
            select(2),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            // Deleting the selected pen selects the stock black pen ([MS-EMF] §3.1.1.1 item 6).
            enc::word(40, 1),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            // And the selected brush, the stock white brush.
            enc::word(40, 2),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
        ]);
        assert_eq!(page.drawings.len(), 3);
        let paints: Vec<_> = page
            .drawings
            .iter()
            .map(|d| [d.shapes[0].paint.clone(), d.shapes[1].paint.clone()])
            .collect();
        let green = Paint::Fill(Rgb { r: 0, g: 255, b: 0 }, Rule::EvenOdd);
        let red = Paint::Stroke(Stroke {
            color: Rgb { r: 255, g: 0, b: 0 },
            width: 4.0,
            cap: Cap::Round,
            join: Join::Round,
            miter_limit: 10.0,
            dash: None,
        });
        let black = Paint::Stroke(one_pixel(BLACK));
        let white = Paint::Fill(WHITE, Rule::EvenOdd);
        assert_eq!(
            paints,
            vec![[green.clone(), red], [green, black.clone()], [white, black]]
        );
        // A handle past the table or 0, pushed by hand, is unsupported.
        let mut b = builder();
        let pen = crate::emf::LogPen {
            style: 0,
            width: 1,
            color: crate::emf::ColorRef(0),
        };
        b.push(&Record::CreatePen(0, pen));
        b.push(&Record::CreatePen(32, pen));
        b.push(&Record::SelectObject(Handle::Object(7)));
        b.push(&Record::SelectObject(Handle::Stock(9)));
        let page = b.finish();
        check_counts(&page);
        assert_eq!(page.facts.unsupported_count(CREATEPEN), 2);
        assert_eq!(page.facts.state, 2);
    }

    #[test]
    fn a_deleted_selected_pen_comes_back_by_restoredc_and_a_later_delete_at_its_handle_leaves_it() {
        // MDI-FORMAT §3.1: the delete selects the stock pen now; the saved state keeps its pen (by
        // value), and a new object made and deleted at the same handle does not take it away.
        let line = || line_to(10, 0);
        let page = page(&[
            enc::create_pen(1, 0, 4, 0x0000_00ff),
            select(1),
            enc::bare(33),
            enc::word(40, 1),
            line(),
            enc::create_pen(1, 0, 6, 0x00ff_0000),
            enc::restore_dc(-1),
            enc::word(40, 1),
            line(),
            // A pen not selected: its delete changes nothing.
            enc::create_pen(2, 0, 6, 0),
            enc::word(40, 2),
            line(),
        ]);
        let colors: Vec<_> = page.drawings.iter().map(|d| stroke_of(d).color).collect();
        assert_eq!(colors, vec![BLACK, RED, RED]);
        assert_eq!(stroke_of(&page.drawings[0]).width, 1.0);
    }

    #[test]
    fn a_deleted_selected_brush_comes_back_by_restoredc_and_a_later_delete_at_its_handle_leaves_it()
    {
        // recheck-draw-tests MAJOR 7: the brush twin of the pen's test (MDI-FORMAT §3.1).
        let tri = || enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]);
        let page = page(&[
            select(STOCK | 8),
            enc::create_brush(1, 0, 0x0000_00ff, 0),
            select(1),
            enc::bare(33),
            enc::word(40, 1),
            tri(),
            enc::create_brush(1, 0, 0x00ff_0000, 0),
            enc::restore_dc(-1),
            enc::word(40, 1),
            tri(),
        ]);
        let fills: Vec<_> = page
            .drawings
            .iter()
            .map(|d| d.shapes[0].paint.clone())
            .collect();
        assert_eq!(
            fills,
            vec![
                Paint::Fill(WHITE, Rule::EvenOdd),
                Paint::Fill(RED, Rule::EvenOdd)
            ]
        );
    }

    #[test]
    fn a_delete_forgets_the_handle_in_the_skipped_saves_state_too() {
        // recheck-draw-tests MAJOR 7 (MDI-FORMAT §3.1 with spec 0001 §8): the red pen selected at
        // the 257th save comes back by its RESTOREDC; the pen deleted and made again at its handle
        // meanwhile is not it, so a later delete there leaves the red pen.
        let mut rs = vec![enc::bare(33); MAX_SAVES as usize];
        rs.extend([
            enc::create_pen(1, 0, 1, 0x0000_00ff),
            select(1),
            enc::bare(33),
            enc::word(40, 1),
            enc::create_pen(1, 0, 1, 0x00ff_0000),
            enc::restore_dc(-1),
            line_to(10, 0),
            enc::word(40, 1),
            line_to(20, 0),
        ]);
        let page = page(&rs);
        let colors: Vec<_> = page.drawings.iter().map(|d| stroke_of(d).color).collect();
        assert_eq!(colors, vec![RED, RED]);
    }

    #[test]
    fn a_square_cap_reaches_root_2_times_half_the_width() {
        // recheck-draw-tests MAJOR 5 (spec 0001 §5): a geometric pen 3 wide with square caps
        // along x = -2 (centre -1.5) reaches -1.5 + 1.5 × √2 = 0.62, on the page.
        let pen = || enc::ext_pen(1, 0x0001_0100, &[]);
        let line = || enc::poly16(87, &[(-2, 100), (-2, 500)]);
        let drawn = page(&[pen(), select(1), line()]);
        assert_eq!((drawn.facts.drawn, drawn.facts.outside_page), (1, 0));
        let rop = page(&[pen(), select(1), enc::word(20, 6), line()]);
        assert_eq!(rop.facts.unsupported[0].area.map(|a| a[2]), Some(1));
    }

    #[test]
    fn restoredc_brings_back_the_pen_and_brush_saved_not_the_object_now_at_their_handles() {
        // review-draw-clip-writer, open question: handles 1 and 2 are deleted and made again
        // between SAVEDC and RESTOREDC, and the new ones are not selected. MDI-FORMAT §3.1: the
        // saved objects come back (red pen, green brush), not the new ones at those handles.
        let page = page(&[
            enc::create_pen(1, 0, 4, 0x0000_00ff),
            enc::create_brush(2, 0, 0x0000_ff00, 0),
            select(1),
            select(2),
            enc::bare(33),
            select(STOCK + 7),
            select(STOCK),
            enc::word(40, 1),
            enc::word(40, 2),
            enc::create_pen(1, 0, 4, 0x00ff_0000),
            enc::create_brush(2, 0, 0x00ff_0000, 0),
            enc::restore_dc(-1),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
        ]);
        let d = only(&page);
        assert_eq!(
            d.shapes[0].paint,
            Paint::Fill(Rgb { r: 0, g: 255, b: 0 }, Rule::EvenOdd)
        );
        assert!(matches!(
            d.shapes[1].paint,
            Paint::Stroke(Stroke {
                color: Rgb { r: 255, g: 0, b: 0 },
                ..
            })
        ));
    }

    #[test]
    fn a_pens_device_width_is_scaled_and_rounded_and_its_caps_joins_and_miter_kept() {
        let page = page(&[
            // Map mode 8, x scale 2.5.
            enc::word(17, 8),
            enc::pair(9, 2, 2),
            enc::pair(11, 5, 5),
            enc::create_pen(1, 0, 3, 0),
            select(1),
            line_to(2, 0),
            // A geometric pen with square caps and bevel joins.
            enc::ext_pen(2, 0x0001_1100, &[]),
            select(2),
            enc::word(58, 4),
            line_to(4, 0),
        ]);
        let widths: Vec<_> = page
            .drawings
            .iter()
            .map(|d| match &d.shapes[0].paint {
                Paint::Stroke(s) => (s.width, s.cap, s.join, s.miter_limit),
                Paint::Fill(..) | Paint::Pattern(..) => panic!("a stroke"),
            })
            .collect();
        // 3 x 2.5 = 7.5 rounds to 8; the pen of 3 is 7.5 too.
        assert_eq!(
            widths,
            vec![
                (8.0, Cap::Round, Join::Round, 10.0),
                (8.0, Cap::Square, Join::Bevel, 4.0)
            ]
        );
    }

    #[test]
    fn a_colour_no_key_has_is_unkeyed() {
        let page = page(&[
            enc::create_brush(1, 0, 0x0472_4c25, 0),
            select(1),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
            enc::create_brush(2, 0, 0x0400_0000, 0),
            select(2),
            enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]),
        ]);
        assert_eq!(page.facts.drawn, 2);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Color), 1);
    }

    #[test]
    fn huge_coordinates_and_a_failing_transform_make_the_record_unsupported() {
        let page = page(&[
            // 32767 x 100 passes the transform check but not the point bound.
            enc::set_world([100.0, 0.0, 0.0, 100.0, 0.0, 0.0]),
            enc::poly16(87, &[(0, 0), (32_767, 0)]),
            // 1e6 x 1e6 fails the transform check: every point fails.
            enc::set_world([1e6, 0.0, 0.0, 1e6, 0.0, 0.0]),
            enc::modify_world([1e6, 0.0, 0.0, 1e6, 0.0, 0.0], 2),
            enc::poly16(87, &[(0, 0), (0, 0)]),
            enc::boxed(43, [0, 0, 1, 1]),
            // A transform that passes again draws again.
            enc::set_world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            enc::poly16(87, &[(0, 0), (5, 0)]),
        ]);
        assert_eq!(page.facts.unsupported_count(POLYLINE16), 2);
        assert_eq!(page.facts.unsupported_count(RECTANGLE), 1);
        assert!(page.facts.unsupported.iter().all(|e| e.area.is_none()));
        assert_eq!(page.facts.drawn, 1);
        // The bound: 985,600 device pixels at the page's scale of 0.24, less the pixel kept free.
        let b = builder();
        assert_eq!(b.bound, MAX_NUMBER - 14_400.0 - 1.0);
    }

    #[test]
    fn a_turned_world_makes_boxes_unsupported_and_a_flat_one_draws_nothing() {
        let page = page(&[
            enc::set_world([0.0, 1.0, -1.0, 0.0, 100.0, 0.0]),
            enc::boxed(43, [0, 0, 10, 10]),
            enc::poly16(87, &[(0, 0), (10, 0)]),
            enc::set_world([1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            enc::poly16(87, &[(0, 0), (10, 0)]),
        ]);
        assert_eq!(page.facts.unsupported_count(RECTANGLE), 1);
        // A line turns: (0,0)-(10,0) goes to (100,0)-(100,10).
        assert_eq!(
            page.drawings[0].shapes[0].path.0,
            vec![mv(100.5, 0.5), ln(100.5, 10.5)]
        );
        assert_eq!(page.facts.empty, 1);
    }

    #[test]
    fn a_flat_world_adds_nothing_to_a_bracket() {
        // review-draw-walk F2: the bracket drew a collapsed line where the same record at once was
        // empty.
        let page = page(&[
            enc::set_world([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            enc::bare(59),
            move_to(10, 10),
            line_to(10, 500),
            enc::bare(60),
            enc::boxed(STROKEPATH, enc::BOX),
            line_to(10, 900),
        ]);
        assert_eq!(page.facts.drawn, 0);
        assert_eq!(page.facts.empty, 2);
        // A figure begun before the flat map keeps its points; the flat record's are left out.
        let page = page_of_bracket_across_a_flat_map();
        assert_eq!(
            only(&page).shapes[0].path.0,
            vec![mv(10.5, 10.5), ln(20.5, 10.5)]
        );
        // recheck-draw-tests MAJOR 1: the flat record ends its figure, so the next LINETO starts
        // its own from the current point and no line from (20, 10) is drawn.
        let ended = super::tests::page(&[
            enc::bare(59),
            move_to(10, 10),
            line_to(20, 10),
            enc::set_world([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            line_to(20, 20),
            enc::set_world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            line_to(30, 30),
            enc::bare(60),
            enc::boxed(STROKEPATH, enc::BOX),
        ]);
        assert_eq!(
            only(&ended).shapes[0].path.0,
            vec![
                mv(10.5, 10.5),
                ln(20.5, 10.5),
                mv(20.5, 20.5),
                ln(30.5, 30.5)
            ]
        );
    }

    fn page_of_bracket_across_a_flat_map() -> Page {
        page(&[
            enc::bare(59),
            move_to(10, 10),
            line_to(20, 10),
            enc::set_world([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            line_to(20, 20),
            enc::bare(60),
            enc::boxed(STROKEPATH, enc::BOX),
        ])
    }

    #[test]
    fn a_page_whose_cm_draws_nothing_makes_every_drawing_unsupported() {
        // review-draw-walk F5 and F7, review-draw-clip-writer F1: a device of 0 x 0, one whose
        // `cm` rounds to 0, and one side whose scale rounds to 0.
        let a4 = sheet(Turn::None);
        let narrow = Sheet {
            width_pt: 3.0,
            ..a4
        };
        for (device, sheet) in [
            ([0, 0], a4),
            ([2_480, 0], a4),
            ([i32::MAX as u32, i32::MAX as u32], a4),
            ([10_000_000, 3_508], narrow),
        ] {
            let page = on_device(
                &[
                    enc::poly16(87, &[(10, 100), (10, 500)]),
                    enc::boxed(43, [5, 5, 50, 50]),
                    enc::blt(76, enc::COPY, Some(&enc::bmp(2, 2, 24))),
                ],
                device,
                sheet,
            );
            let f = &page.facts;
            assert_eq!((f.drawn, f.empty, f.outside_page), (0, 0, 0), "{device:?}");
            assert!(f.not_drawn_yet.is_empty(), "{device:?}");
            for kind in [POLYLINE16, RECTANGLE, BITBLT] {
                assert_eq!(f.unsupported_count(kind), 1, "{device:?} {kind}");
            }
            assert!(f.unsupported.iter().all(|e| e.area.is_none()));
            assert_eq!(page.matrix, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            // recheck-draw-tests MAJOR 2: a PATCOPY of no area is unsupported too, not `empty`.
            let patcopy = on_device(
                &[enc::with32(enc::blt_fixed(76, enc::PAT), 32, 0)],
                device,
                sheet,
            );
            assert_eq!(patcopy.facts.unsupported_count(BITBLT), 1, "{device:?}");
            assert_eq!(patcopy.facts.empty, 0, "{device:?}");
        }
    }

    #[test]
    fn emf_records_counts_header_and_eof() {
        // review-draw-walk F9: `emf.records` equals `records_claimed` on a good page.
        let e = enc::emf_of(&[line_to(1, 1), enc::word(20, 13)]);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let claimed = u64::from(records.header().records_claimed);
        let page = draw_page(&mut records, Turn::None, sheet(Turn::None)).unwrap();
        assert_eq!(page.facts.records, 4);
        assert_eq!(page.facts.records, claimed);
    }

    #[test]
    fn a_pen_width_past_the_bound_is_unsupported_and_a_huge_miter_limit_clamped() {
        // review-draw-walk F4: a sheet of 14 400 points on the A4 device: the bound is about
        // 169 750 device pixels, so a pen of 900 000 fails though it is under 1e6.
        let big = Sheet {
            width_pt: 14_400.0,
            height_pt: 14_400.0,
            ..sheet(Turn::None)
        };
        let wide = on_device(
            &[
                enc::create_pen(1, 0, 900_000, 0),
                select(1),
                enc::poly16(87, &[(10, 100), (10, 500)]),
            ],
            DEVICE,
            big,
        );
        assert_eq!(wide.facts.drawn, 0);
        assert_eq!(wide.facts.unsupported_count(POLYLINE16), 1);
        assert_eq!(wide.facts.unsupported[0].area, None);
        // review-draw-walk F8: a miter limit past 1e6 is clamped to the bound, the line drawn.
        let mitred = page(&[
            enc::word(58, 2_000_000),
            enc::poly16(87, &[(10, 100), (10, 500)]),
        ]);
        let b = builder();
        assert_eq!(stroke_of(only(&mitred)).miter_limit, b.bound as f32);
    }

    #[test]
    fn a_drawing_wholly_off_the_page_is_counted_not_drawn() {
        let page = page(&[
            enc::poly16(86, &[(-100, -100), (-50, -100), (-50, -50)]),
            enc::poly16(86, &[(-10, -10), (10, -10), (10, 10)]),
        ]);
        assert_eq!(page.facts.outside_page, 1);
        assert_eq!(page.facts.drawn, 1);
    }

    #[test]
    fn a_savedc_past_the_cap_is_counted_so_restoredc_stays_paired() {
        // review-draw-walk F3: 256 saves, a clip, a 257th save, its RESTOREDC: the clip of 0..10
        // is still in force, not the page's.
        let saves = || vec![enc::bare(33); MAX_SAVES as usize];
        let mut rs = saves();
        rs.extend([
            enc::boxed(30, [0, 0, 10, 10]),
            enc::bare(33),
            enc::bare(33),
            enc::boxed(43, [0, 0, 1000, 1000]),
            enc::blt(76, enc::COPY, Some(&enc::bmp(2, 2, 24))),
            enc::restore_dc(-1),
            enc::boxed(43, [0, 0, 1000, 1000]),
            enc::restore_dc(-1),
            enc::boxed(43, [0, 0, 1000, 1000]),
        ]);
        let paired = page(&rs);
        assert_eq!(paired.facts.unsupported_count(SAVEDC), 2);
        // While a skipped save is not undone, nothing draws: the rectangle and the picture.
        assert_eq!(paired.facts.unsupported_count(RECTANGLE), 2);
        assert_eq!(paired.facts.unsupported_count(BITBLT), 1);
        assert_eq!(paired.drawings.len(), 1);
        assert_eq!(paired.clips[0].rect, Some([0, 0, 10, 10]));
        // A RESTOREDC of -2 spends the skipped save, then the real one before it.
        let mut rs = saves();
        rs.extend([
            enc::boxed(30, [0, 0, 10, 10]),
            enc::bare(33),
            enc::restore_dc(-2),
            enc::boxed(43, [0, 0, 1000, 1000]),
        ]);
        let page = page(&rs);
        assert_eq!(page.clips[only_clip(&page)].rect, None);
    }

    #[test]
    fn the_state_at_the_first_skipped_savedc_is_kept() {
        // recheck-draw-tests MAJOR 3 (spec 0001 §8): a clip set between the 257th and the 258th
        // save is not in the state RESTOREDC -2 brings back.
        let mut rs = vec![enc::bare(33); MAX_SAVES as usize];
        rs.extend([
            enc::bare(33),
            enc::boxed(30, [0, 0, 10, 10]),
            enc::bare(33),
            enc::restore_dc(-2),
            enc::boxed(43, [0, 0, 1000, 1000]),
        ]);
        let page = page(&rs);
        assert_eq!(page.clips[only_clip(&page)].rect, None);
    }

    #[test]
    fn a_restoredc_of_every_save_the_skipped_one_included_is_taken() {
        // recheck-draw-tests MAJOR 4 (spec 0001 §8: each RESTOREDC still undoes its own SAVEDC).
        let mut rs = vec![enc::bare(33); MAX_SAVES as usize];
        rs.extend([
            enc::bare(33),
            enc::boxed(30, [0, 0, 10, 10]),
            enc::restore_dc(-257),
            enc::boxed(43, [0, 0, 1000, 1000]),
        ]);
        let page = page(&rs);
        assert_eq!(page.facts.unsupported_count(RESTOREDC), 0);
        assert_eq!(page.clips[only_clip(&page)].rect, None);
    }

    fn only_clip(p: &Page) -> usize {
        only(p).clip
    }

    #[test]
    fn a_mitred_corner_reaches_its_ratio_within_the_limit() {
        let square = [
            mv(0.0, 0.0),
            ln(10.0, 0.0),
            ln(10.0, 10.0),
            ln(0.0, 10.0),
            Segment::Close,
        ];
        assert!((miter_reach(&square, 10.0) - std::f64::consts::SQRT_2).abs() < 1e-9);
        assert_eq!(miter_reach(&[mv(0.0, 0.0), ln(10.0, 0.0)], 10.0), 1.0);
        // A spike of about 5.7°: its ratio, about 20, is past the limit, so it is bevelled.
        let spike = [mv(0.0, 0.0), ln(100.0, 0.0), ln(0.0, 10.0)];
        assert_eq!(miter_reach(&spike, 10.0), 1.0);
        assert!(miter_reach(&spike, 30.0) > 19.0);
        // recheck-draw-tests MAJOR 6: a closed figure whose sharp corner is its first point.
        let start = [
            mv(0.0, 0.0),
            ln(100.0, -5.0),
            ln(100.0, 5.0),
            Segment::Close,
        ];
        assert!(miter_reach(&start, 30.0) > 19.0);
        // recheck-draw-tests MINOR 1: a ratio equal to the limit is within it (the limit is the
        // right angle's ratio as the reach works it out, so the two are equal bit for bit).
        let right_angle = 1.0 / 0.5f64.sqrt();
        assert_eq!(miter_reach(&square, right_angle), right_angle);
        let curve = [
            mv(0.0, 0.0),
            Segment::CubicTo(p(1.0, 1.0), p(2.0, 1.0), p(3.0, 0.0)),
        ];
        assert_eq!(miter_reach(&curve, 7.0), 7.0);
    }

    #[test]
    fn a_wide_pen_reaching_the_page_is_drawn_and_the_right_edge_is_out() {
        // review-draw-walk F1: a pen 20 wide along x = -5 covers x = -14.5..5.5, on the page; along
        // x = -11 it covers -20.5..-0.5, off it.
        let wide = page(&[
            enc::create_pen(1, 0, 20, 0),
            select(1),
            enc::poly16(87, &[(-5, 100), (-5, 500)]),
            enc::poly16(87, &[(-11, 100), (-11, 500)]),
        ]);
        assert_eq!((wide.facts.drawn, wide.facts.outside_page), (1, 1));
        // Its box in `unsupported` and `unkeyed` is the ink's too: under ROP2 6.
        let rop = page(&[
            enc::create_pen(1, 0, 20, 0),
            select(1),
            enc::word(20, 6),
            enc::poly16(87, &[(-5, 100), (-5, 500)]),
        ]);
        assert_eq!(rop.facts.unsupported[0].area, Some([-15, 90, 6, 511]));
        // review-draw-walk F6: a fill whose left edge is the page's right edge covers no pixel.
        // POLYPOLYGON16 with the null pen: the fill alone.
        let edge = page(&[
            select(STOCK | 8),
            enc::polypolygon16(&[&[(2480, 10), (2490, 10), (2490, 20)]]),
            enc::polypolygon16(&[&[(2479, 10), (2490, 10), (2490, 20)]]),
            enc::polypolygon16(&[&[(10, 3508), (20, 3508), (20, 3520)]]),
        ]);
        assert_eq!((edge.facts.drawn, edge.facts.outside_page), (1, 2));
        // A POLYGON16's outline of one pixel, mitred: its 45° corner reaches 1.3 px past the
        // vertex, back onto the page.
        let outlined = page(&[
            select(STOCK | 8),
            enc::poly16(86, &[(2480, 10), (2490, 10), (2490, 20)]),
        ]);
        assert_eq!(outlined.facts.drawn, 1);
    }

    #[test]
    fn a_short_line_or_a_lone_point_is_empty() {
        let page = page(&[
            enc::poly16(87, &[(1, 1)]),
            enc::poly16(86, &[(1, 1)]),
            line_to(0, 0),
        ]);
        assert_eq!(page.facts.empty, 2);
        // A line of no length is a line: krilla takes it.
        assert_eq!(page.facts.drawn, 1);
    }

    #[test]
    fn a_horizontal_line_passes_krilla() {
        assert!(krilla_takes(&Path(vec![mv(0.0, 5.5), ln(10.0, 5.5)])));
        assert!(!krilla_takes(&Path(vec![mv(0.0, 5.5)])));
    }

    // ------------------------------------------------------------------ dashes, style 6, boxes

    /// The encoder's EXTCREATEPEN colour, 0x00010203.
    const PEN: Rgb = Rgb { r: 3, g: 2, b: 1 };
    const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
    /// A geometric pen, flat caps, round joins: `EXTCREATEPEN` style 7.
    const FLAT_DASH: u32 = 0x0001_0207;
    /// The same with round caps.
    const ROUND_DASH: u32 = 0x0001_0007;
    /// A cosmetic pen of style 7.
    const COSMETIC_DASH: u32 = 7;

    fn stroke_of(d: &Drawing) -> &Stroke {
        d.shapes
            .iter()
            .find_map(|s| match &s.paint {
                Paint::Stroke(s) => Some(s),
                Paint::Fill(..) | Paint::Pattern(..) => None,
            })
            .unwrap()
    }

    /// A page drawing `record` with the pen of `style` and `dashes`, after `before`.
    fn dashed(before: &[Vec<u8>], style: u32, dashes: &[u32], record: Vec<u8>) -> Page {
        let mut rs = before.to_vec();
        rs.extend([enc::ext_pen(1, style, dashes), select(1), record]);
        page(&rs)
    }

    /// Map mode 8 with an x and y scale of `viewport / window`.
    fn scaled(window: i32, viewport: i32) -> Vec<Vec<u8>> {
        vec![
            enc::word(17, 8),
            enc::pair(9, window, window),
            enc::pair(11, viewport, viewport),
        ]
    }

    #[test]
    fn a_dashed_pen_is_in_device_pixels_dash_first_not_times_its_width() {
        let page = dashed(&[], FLAT_DASH, &[4, 2], line_to(10, 0));
        let d = only(&page);
        assert_eq!(d.shapes[0].path, Path(vec![mv(0.5, 0.5), ln(10.5, 0.5)]));
        assert_eq!(
            *stroke_of(d),
            Stroke {
                color: PEN,
                width: 3.0,
                cap: Cap::Butt,
                join: Join::Round,
                miter_limit: 10.0,
                dash: Some(vec![4.0, 2.0]),
            }
        );
        assert!(page.facts.unkeyed.is_empty());
    }

    #[test]
    fn a_pen_one_device_pixel_wide_counts_its_array_in_threes() {
        // Cosmetic: one pixel.
        let page = dashed(&[], COSMETIC_DASH, &[1, 2], line_to(10, 0));
        let s = stroke_of(only(&page));
        assert_eq!((s.width, s.dash.clone()), (1.0, Some(vec![3.0, 6.0])));
        assert!(page.facts.unkeyed.is_empty());
        // Geometric, 3 logical units at a scale of 1/3: one device pixel too.
        let page = dashed(&scaled(3, 1), FLAT_DASH, &[2, 1], line_to(30, 0));
        let s = stroke_of(only(&page));
        assert_eq!((s.width, s.dash.clone()), (1.0, Some(vec![6.0, 3.0])));
    }

    #[test]
    fn the_dash_fallbacks_are_solid_or_as_written_and_reported() {
        let seventeen: Vec<u32> = (1..=17).collect();
        for (dashes, want) in [
            // Over 16 entries: solid.
            (seventeen.as_slice(), None),
            // A period of 0 (all 0s, or no entry): solid.
            (&[0, 0][..], None),
            (&[][..], None),
            // A 0 entry: as written.
            (&[3, 0][..], Some(vec![3.0, 0.0])),
        ] {
            let page = dashed(&[], FLAT_DASH, dashes, line_to(10, 0));
            assert_eq!(stroke_of(only(&page)).dash, want, "{dashes:?}");
            assert_eq!(page.facts.unkeyed_count(Unkeyed::Dash), 1, "{dashes:?}");
            // The ink: the centres 0.5 .. 10.5 grown by half the pen of 3.
            assert_eq!(page.facts.unkeyed[0].area, Some([-1, -1, 12, 2]));
        }
    }

    #[test]
    fn a_dash_entry_past_the_bound_makes_the_record_unsupported() {
        // The bound is 985,599 device pixels; a cosmetic pen's entries are times 3.
        for (style, dashes, drawn) in [
            (FLAT_DASH, [985_599, 1], true),
            (FLAT_DASH, [985_600, 1], false),
            (FLAT_DASH, [u32::MAX, u32::MAX], false),
            (COSMETIC_DASH, [328_533, 1], true),
            (COSMETIC_DASH, [328_534, 1], false),
            (COSMETIC_DASH, [u32::MAX, 1], false),
        ] {
            let page = dashed(&[], style, &dashes, line_to(10, 0));
            assert_eq!(page.facts.drawn == 1, drawn, "{dashes:?}");
            if !drawn {
                assert_eq!(page.facts.unsupported_count(LINETO), 1);
                assert_eq!(page.facts.unsupported[0].area, None);
            }
        }
        // 17 huge entries are not read: the line is solid.
        let page = dashed(&[], FLAT_DASH, &[u32::MAX; 17], line_to(10, 0));
        assert_eq!(stroke_of(only(&page)).dash, None);
    }

    #[test]
    fn the_unkeyed_dash_cases_are_reported_and_drawn_as_written() {
        let curve = || enc::poly16(85, &[(0, 0), (5, 5), (10, 5), (15, 0)]);
        for (before, style, dashes, record, reported) in [
            // Round caps on a curve; flat caps on one are keyed.
            (vec![], ROUND_DASH, &[4u32, 2][..], curve(), true),
            (vec![], FLAT_DASH, &[4, 2][..], curve(), false),
            // Round caps on a straight line are keyed.
            (vec![], ROUND_DASH, &[4, 2][..], line_to(10, 10), false),
            // Dots: an "on" entry of 1 on a pen of 3; with an odd count every entry is "on".
            (vec![], FLAT_DASH, &[1, 4][..], line_to(10, 0), true),
            (vec![], FLAT_DASH, &[2, 1, 3][..], line_to(10, 0), true),
            (vec![], FLAT_DASH, &[2, 1][..], line_to(10, 0), false),
            // A pen of one pixel has no dots: its entries are times 3.
            (vec![], COSMETIC_DASH, &[1, 2][..], line_to(10, 0), false),
            // A pen 2 wide (3 at 2/3): sloped or curved is reported, across and down are keyed.
            (scaled(3, 2), FLAT_DASH, &[4, 2][..], line_to(30, 30), true),
            (scaled(3, 2), FLAT_DASH, &[4, 2][..], line_to(30, 0), false),
            (scaled(3, 2), FLAT_DASH, &[4, 2][..], curve(), true),
        ] {
            let page = dashed(&before, style, dashes, record);
            let d = only(&page);
            assert!(stroke_of(d).dash.is_some());
            assert_eq!(
                page.facts.unkeyed_count(Unkeyed::Dash),
                u64::from(reported),
                "{style:x} {dashes:?} {d:?}"
            );
        }
    }

    #[test]
    fn a_polygons_closing_side_counts_as_a_line_for_the_slope() {
        assert!(sloped(&[
            mv(0.0, 0.0),
            ln(5.0, 0.0),
            ln(5.0, 5.0),
            Segment::Close
        ]));
        assert!(!sloped(&[
            mv(0.0, 0.0),
            ln(5.0, 0.0),
            ln(5.0, 5.0),
            ln(0.0, 5.0),
            Segment::Close
        ]));
    }

    fn box_path(l: f32, t: f32, r: f32, b: f32) -> Path {
        Path(vec![mv(l, t), ln(r, t), ln(r, b), ln(l, b), Segment::Close])
    }

    #[test]
    fn style_6_draws_inside_the_box() {
        // Width 4 on the inclusive box 10..=29: the line's middle at 12 and 28, its edges 10 and 30.
        let page = page(&[
            enc::create_pen(1, 6, 4, 0),
            select(1),
            enc::boxed(43, [10, 10, 29, 29]),
        ]);
        let d = only(&page);
        let path = box_path(12.0, 12.0, 28.0, 28.0);
        assert_eq!(
            d.shapes,
            vec![
                Shape {
                    path: path.clone(),
                    paint: Paint::Fill(WHITE, Rule::EvenOdd),
                },
                Shape {
                    path,
                    paint: Paint::Stroke(Stroke {
                        width: 4.0,
                        cap: Cap::Round,
                        join: Join::Round,
                        ..one_pixel(BLACK)
                    }),
                },
            ]
        );
        assert_eq!(page.facts.unkeyed_count(Unkeyed::InsideFrame), 1);
        // The ink: the box 12 .. 28 grown by half the pen of 4, the inclusive box's own.
        assert_eq!(page.facts.unkeyed[0].area, Some([10, 10, 30, 30]));
    }

    #[test]
    fn style_6_on_an_ellipse_shrinks_its_box() {
        let page = page(&[
            enc::create_pen(1, 6, 4, 0),
            select(1),
            enc::boxed(42, [10, 10, 29, 29]),
        ]);
        let d = only(&page);
        assert_eq!(d.shapes.len(), 2);
        // From the right end of the axis of the box 12..28.
        assert_eq!(d.shapes[1].path.0[0], mv(28.0, 20.0));
        assert_eq!(d.shapes[1].path.bounds(), Some([12, 12, 28, 28]));
        assert_eq!(page.facts.unkeyed_count(Unkeyed::InsideFrame), 1);
    }

    #[test]
    fn a_box_no_wider_than_the_pen_is_filled_in_the_pens_colour() {
        for (r, width, ellipse) in [
            // 20 px across, a pen of 20, 40; a box 4 across and 91 down, a pen of 4.
            ([10, 10, 29, 29], 20, false),
            ([10, 10, 29, 29], 40, false),
            ([10, 10, 13, 100], 4, false),
            ([10, 10, 29, 29], 20, true),
        ] {
            let kind = if ellipse { 42 } else { 43 };
            let page = page(&[
                enc::create_pen(1, 6, width, 0x0000_00ff),
                select(1),
                enc::boxed(kind, r),
            ]);
            let d = only(&page);
            assert_eq!(d.shapes.len(), 1);
            assert_eq!(d.shapes[0].paint, Paint::Fill(RED, Rule::NonZero));
            let [l, t, rr, b] = r.map(|v| v as f32);
            if ellipse {
                assert_eq!(d.shapes[0].path.bounds(), Some([10, 10, 30, 30]));
            } else {
                assert_eq!(d.shapes[0].path, box_path(l, t, rr + 1.0, b + 1.0));
            }
            assert_eq!(page.facts.unkeyed_count(Unkeyed::InsideFrame), 1);
        }
    }

    #[test]
    fn style_6_without_a_box_is_style_0() {
        let page = page(&[
            enc::create_pen(1, 6, 4, 0),
            select(1),
            line_to(10, 0),
            // In a bracket the box is a path: STROKEPATH has no box.
            enc::bare(59),
            enc::boxed(43, [10, 10, 29, 29]),
            enc::bare(60),
            enc::boxed(64, enc::BOX),
        ]);
        assert_eq!(page.drawings.len(), 2);
        assert_eq!(
            page.drawings[0].shapes[0].path,
            Path(vec![mv(0.5, 0.5), ln(10.5, 0.5)])
        );
        assert_eq!(
            page.drawings[1].shapes[0].path,
            box_path(10.5, 10.5, 29.5, 29.5)
        );
        assert_eq!(page.facts.unkeyed_count(Unkeyed::InsideFrame), 0);
    }

    #[test]
    fn polygon16_with_the_null_pen_and_a_solid_brush_paints_its_outline() {
        let tri = [(0, 0), (10, 0), (10, 10)];
        let page = page(&[select(STOCK | 8), enc::poly16(86, &tri)]);
        let path = vec![mv(0.0, 0.0), ln(10.0, 0.0), ln(10.0, 10.0), Segment::Close];
        let at_centres = vec![mv(0.5, 0.5), ln(10.5, 0.5), ln(10.5, 10.5), Segment::Close];
        assert_eq!(
            only(&page).shapes,
            vec![
                filled(path, Rule::EvenOdd),
                Shape {
                    path: Path(at_centres),
                    paint: Paint::Stroke(one_pixel(WHITE)),
                },
            ]
        );
    }

    #[test]
    fn polypolygon16_a_pattern_brush_or_no_brush_paint_no_outline() {
        let tri: &[(i16, i16)] = &[(0, 0), (10, 0), (10, 10)];
        let page = page(&[
            select(STOCK | 8),
            enc::polypolygon16(&[tri, tri]),
            enc::mono_brush(1, &enc::bmp(8, 8, 1)),
            select(1),
            enc::poly16(86, tri),
            select(STOCK | 5),
            enc::poly16(86, tri),
        ]);
        assert_eq!(page.drawings.len(), 2);
        for d in &page.drawings {
            assert_eq!(d.shapes.len(), 1);
        }
        assert!(matches!(page.drawings[0].shapes[0].paint, Paint::Fill(..)));
        assert!(matches!(
            page.drawings[1].shapes[0].paint,
            Paint::Pattern(..)
        ));
        assert_eq!(page.facts.empty, 1);
    }

    #[test]
    fn bitblt_patcopy_fills_its_box_with_the_brush_on_the_coordinates() {
        let page = page(&[
            enc::blt_fixed(76, enc::PAT),
            // ROP2 is not read: BITBLT has its own operation.
            enc::word(20, 9),
            // A negative width goes left.
            enc::with32(enc::blt_fixed(76, enc::PAT), 32, (-8i32) as u32),
        ]);
        assert_eq!(page.drawings.len(), 2);
        assert_eq!(page.drawings[0].record, BITBLT);
        assert_eq!(
            page.drawings[0].shapes,
            vec![filled(
                box_path(100.0, 200.0, 108.0, 208.0).0,
                Rule::EvenOdd
            )]
        );
        assert_eq!(
            page.drawings[1].shapes[0].path,
            box_path(92.0, 200.0, 100.0, 208.0)
        );
    }

    #[test]
    fn bitblt_patcopy_with_a_pattern_no_brush_no_area_or_a_huge_box() {
        let page = page(&[
            // No area.
            enc::with32(enc::blt_fixed(76, enc::PAT), 32, 0),
            // Past the bound: i32::MAX + i32::MAX.
            enc::with32(
                enc::with32(enc::blt_fixed(76, enc::PAT), 24, i32::MAX as u32),
                32,
                i32::MAX as u32,
            ),
            select(STOCK | 5),
            enc::blt_fixed(76, enc::PAT),
            enc::mono_brush(1, &enc::bmp(8, 8, 1)),
            select(1),
            enc::blt_fixed(76, enc::PAT),
        ]);
        // The pattern's PATCOPY is drawn (`patterns.rs`).
        assert_eq!(page.facts.drawn, 1);
        assert_eq!(page.facts.empty, 2);
        assert_eq!(page.facts.unsupported_count(BITBLT), 1);
        assert_eq!(page.facts.unsupported[0].area, None);
        assert!(page.facts.not_drawn_yet.is_empty());
    }

    #[test]
    fn smalltextout_with_no_character_and_eto_opaque_is_a_box_in_the_background() {
        let page = page(&[
            enc::small_text(ETO_OPAQUE, 0, &[]),
            enc::word(25, 0x0000_00ff),
            enc::small_text(ETO_OPAQUE, 0, &[]),
            // A colour no key has.
            enc::word(25, 0x0472_4c25),
            enc::small_text(ETO_OPAQUE, 0, &[]),
            // No box, no ETO_OPAQUE: nothing; characters: text.
            enc::small_text(ETO_OPAQUE | 0x100, 0, &[]),
            enc::small_text(0, 0, &[]),
            enc::small_text(ETO_OPAQUE, 1, &[0x41, 0]),
        ]);
        // The three boxes, then the text in the stock font's substitute.
        assert_eq!(page.drawings.len(), 4);
        let [l, t, r, b] = enc::BOX.map(|v| v as f32);
        assert_eq!(
            page.drawings[0].shapes,
            vec![filled(box_path(l, t, r, b).0, Rule::EvenOdd)]
        );
        assert_eq!(
            page.drawings[1].shapes[0].paint,
            Paint::Fill(RED, Rule::EvenOdd)
        );
        assert_eq!(page.drawings[3].texts.len(), 1);
        // The unkeyed colour's box, and the text's box in that background.
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Color), 2);
        assert_eq!(page.facts.empty, 2);
        assert!(page.facts.not_drawn_yet.is_empty());
    }

    // ------------------------------------------------------------------ charges

    fn line(x: i32, y: i32) -> Record<'static> {
        Record::LineTo(Point { x, y })
    }

    /// The content bytes by the estimate (spec 0001 §8).
    fn content(p: &Page) -> u64 {
        p.numbers * CONTENT_WORD_BYTES + p.runs * CONTENT_RUN_BYTES
    }

    #[test]
    fn the_content_counts_shapes_and_the_clip_around_each_drawing() {
        // The cm's 6; a line's 4 and its stroke's 5, one run.
        let p = page(&[line_to(10, 0)]);
        assert_eq!((p.numbers, p.runs), (15, 1));
        // A rectangle clip: 4 numbers and a run more.
        let p = page(&[enc::boxed(30, [0, 0, 100, 100]), line_to(10, 0)]);
        assert_eq!((p.numbers, p.runs), (19, 2));
        // A piece (the page's box and the box: 16 numbers), written around each drawing.
        let p = page(&[
            enc::boxed(29, [0, 0, 100, 100]),
            line_to(10, 0),
            line_to(0, 0),
        ]);
        assert_eq!(p.pieces.len(), 1);
        assert_eq!((p.numbers, p.runs), (6 + 2 * (9 + 16), 4));
        // A dashed stroke: its entries and its phase.
        let p = dashed(&[], FLAT_DASH, &[4, 2], line_to(10, 0));
        assert_eq!((p.numbers, p.runs), (18, 1));
        // A filled and stroked box: two shapes.
        let p = page(&[enc::boxed(43, [0, 0, 10, 10])]);
        assert_eq!((p.numbers, p.runs), (6 + 11 + 13, 2));
    }

    #[test]
    fn the_drawing_list_counts_each_element_before_it_is_added() {
        let mut b = builder();
        let start = std::mem::size_of::<Page>() as u64;
        assert_eq!(b.memory, start);
        // A segment is charged twice its 28 bytes: krilla's builder can hold up to 50 for a
        // curve beside the list's copy (spec 0001 §8, working memory).
        assert_eq!(std::mem::size_of::<Segment>(), 28);
        assert_eq!(SEGMENT_BYTES, 56);
        b.push(&line(10, 0));
        let one = DRAWING_BYTES + SHAPE_BYTES + 2 * SEGMENT_BYTES;
        assert_eq!(b.memory, start + one + CLIP_BYTES);
        // The same clip: no new one.
        b.push(&line(0, 0));
        assert_eq!(b.memory, start + 2 * one + CLIP_BYTES);
        // A piece: 10 segments; the next drawing's clip is new and names it.
        b.push(&Record::ExcludeClipRect(Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        }));
        assert_eq!(
            b.memory,
            start + 2 * one + CLIP_BYTES + PIECE_BYTES + 10 * SEGMENT_BYTES
        );
        b.push(&line(10, 0));
        assert_eq!(
            b.memory,
            start + 3 * one + 2 * CLIP_BYTES + INDEX_BYTES + PIECE_BYTES + 10 * SEGMENT_BYTES
        );
    }

    #[test]
    fn past_the_drawing_lists_cap_a_drawing_is_unsupported() {
        let mut b = builder();
        let one = DRAWING_BYTES + SHAPE_BYTES + 2 * SEGMENT_BYTES;
        // Room for exactly one line and its clip.
        b.memory = MAX_DRAWING_LIST_BYTES - one - CLIP_BYTES;
        b.push(&line(10, 0));
        b.push(&line(0, 0));
        assert_eq!(b.memory, MAX_DRAWING_LIST_BYTES);
        let page = b.finish();
        assert_eq!(page.facts.drawn, 1);
        assert_eq!(page.facts.unsupported_count(LINETO), 1);
        // The ink of a one-pixel line on the centres.
        assert_eq!(page.facts.unsupported[0].area, Some([0, 0, 11, 1]));
        check_counts(&page);
    }

    #[test]
    fn past_the_drawing_lists_cap_a_clip_piece_is_not_made_and_the_clip_is_over() {
        let mut b = builder();
        // One segment short of EXCLUDECLIPRECT's ten.
        b.memory = MAX_DRAWING_LIST_BYTES - PIECE_BYTES - 9 * SEGMENT_BYTES;
        b.push(&Record::ExcludeClipRect(Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        }));
        b.push(&line(10, 0));
        let page = b.finish();
        assert!(page.pieces.is_empty());
        assert_eq!(page.facts.unsupported_count(EXCLUDECLIPRECT), 1);
        // Drawn without the piece it would show what the piece hides.
        assert_eq!(page.facts.unsupported_count(LINETO), 1);
        assert_eq!(page.facts.unsupported[1].area, Some([0, 0, 11, 1]));
        check_counts(&page);

        // The bracket's path and a region are charged by their segments too.
        let mut b = builder();
        b.memory = MAX_DRAWING_LIST_BYTES - PIECE_BYTES;
        for r in [
            Record::BeginPath,
            line(10, 0),
            line(10, 10),
            Record::EndPath,
            Record::SelectClipPath(5),
        ] {
            b.push(&r);
        }
        assert!(b.state.clip.is_over());
        let page = b.finish();
        assert_eq!(page.facts.unsupported_count(SELECTCLIPPATH), 1);
        assert!(page.pieces.is_empty());
    }

    #[test]
    fn past_the_contents_cap_a_drawing_is_unsupported() {
        let mut b = builder();
        // A line is 9 numbers and a run: 280 bytes. Leave 280 and 4 bytes more.
        b.page.numbers = (MAX_PAGE_CONTENT_BYTES - 280) / CONTENT_WORD_BYTES;
        b.page.runs = 0;
        b.push(&line(10, 0));
        let fits = content(&b.page);
        b.push(&line(0, 0));
        let page = b.finish();
        assert_eq!(fits, MAX_PAGE_CONTENT_BYTES - 4);
        assert_eq!(content(&page), fits);
        assert_eq!(page.facts.drawn, 1);
        assert_eq!(page.facts.unsupported_count(LINETO), 1);
        check_counts(&page);
    }

    #[test]
    fn a_page_of_lines_under_a_region_of_1024_boxes_reaches_the_content_cap() {
        // 32 x 32 boxes, banded: one non-zero piece of 1024 boxes (8 numbers each), in the box
        // 0..315 (a rectangle smaller than the page).
        let boxes: Vec<[i32; 4]> = (0..1024)
            .map(|i| {
                let (x, y) = ((i % 32) * 10, (i / 32) * 10);
                [x, y, x + 5, y + 5]
            })
            .collect();
        let mut rs = vec![enc::clip_rgn(5, &boxes)];
        for i in 0..500 {
            rs.push(if i % 2 == 0 {
                line_to(10, 0)
            } else {
                line_to(0, 0)
            });
        }
        let page = page(&rs);
        assert_eq!(page.pieces.len(), 1);
        // Each line: 9 + 8192 + 4 numbers and 3 runs, 164,400 bytes; 408 of them and the cm fit.
        let each = (9 + 8192 + 4) * CONTENT_WORD_BYTES + 3 * CONTENT_RUN_BYTES;
        assert_eq!(each, 164_400);
        assert_eq!(page.facts.drawn, 408);
        assert_eq!(page.facts.unsupported_count(LINETO), 92);
        assert_eq!(content(&page), 120 + 408 * each);
        assert!(content(&page) + each > MAX_PAGE_CONTENT_BYTES);
    }

    // ------------------------------------------------------------------ text in an embedded face

    const SETBKMODE_REC: u32 = 18;
    const SETTEXTALIGN_REC: u32 = 22;
    const TA_UPDATECP_BIT: u32 = 1;
    const TA_BASELINE_BITS: u32 = 0x18;
    const ETO_CLIPPED_BIT: u32 = 0x4;
    const ETO_GLYPH_INDEX_BIT: u32 = 0x10;

    /// The made-up document's faces: "A", 8 glyphs, the codes F0DF to 1 and F0DE to 2.
    fn faces_a() -> Faces {
        let name: Vec<u16> = "A".encode_utf16().collect();
        Faces::of_fonts(vec![(
            name,
            crate::font::face_font(&[(0xF0DF, 1), (0xF0DE, 2)]),
        )])
    }

    /// A text record of `units` and `dx` in the record's box `rect`.
    fn text_in(units: &[u16], dx: &[i32], options: u32, rect: [i32; 4]) -> Vec<u8> {
        let mut r = enc::text_out(units, Some(dx), options);
        for (i, v) in rect.iter().enumerate() {
            r[56 + 4 * i..60 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        r
    }

    /// The records of `rs` pushed through a builder `before` has touched, the text in `faces`.
    fn pushed(rs: &[Vec<u8>], faces: &mut Faces, before: impl FnOnce(&mut Builder)) -> Page {
        let e = enc::emf_of(rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let mut b = Builder::new(records.header(), Turn::None, sheet(Turn::None));
        before(&mut b);
        while let Some(record) = records.next_record().unwrap() {
            b.push_with(&record, faces);
        }
        let page = b.finish();
        check_counts(&page);
        page
    }

    /// Face "A" selected, then `rs`.
    fn in_face_a(rs: &[Vec<u8>]) -> Page {
        // Mode 1 (transparent): the default is opaque, which adds the cell's box.
        let mut all = vec![enc::font(1, "A"), select(1), enc::word(SETBKMODE_REC, 1)];
        all.extend_from_slice(rs);
        pushed(&all, &mut faces_a(), |_| {})
    }

    #[test]
    fn a_text_in_an_embedded_face_is_a_run_of_its_glyphs_and_a_missing_glyph_is_a_box() {
        // F0DF and F0DE have glyphs 1 and 2; F0DD has none.
        let page = in_face_a(&[text_in(
            &[0xF0DF, 0xF0DE, 0xF0DD],
            &[10, 20, 30],
            0,
            enc::BOX,
        )]);
        let d = only(&page);
        assert_eq!(page.facts.drawn, 1);
        assert_eq!(page.facts.not_drawn_yet, vec![]);
        // The embedded run holds glyphs 1 and 2 and the blank font's the third.
        assert_eq!(d.texts.len(), 2);
        let ids: Vec<u16> = d.texts[0].glyphs.iter().map(|g| g.id).collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(d.texts[0].glyphs[0].advance, 10.0);
        assert_eq!(d.texts[0].glyphs[1].advance, 20.0);
        assert_eq!(d.texts[0].origin.x, 50.0);
        assert_eq!(page.glyphs, 3);
        assert_eq!(page.facts.text.missing_glyphs, 1);
        // The missing glyph's box, in the text's colour.
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(page.fonts.len(), 2);
        assert_eq!(page.fonts[0].key, FontKey::Embedded(0));
    }

    #[test]
    fn a_text_in_a_face_the_document_lacks_is_drawn_in_a_substitute() {
        let lacked = |page: &Page| {
            assert_eq!(page.drawings.len(), 1);
            assert_eq!(page.drawings[0].texts.len(), 1);
            assert!(page.facts.not_drawn_yet.is_empty());
            let fonts = &page.facts.text.fonts;
            assert_eq!(fonts.len(), 1);
            assert_eq!(fonts[0].found, Found::Substitute);
            assert!(
                fonts[0]
                    .used
                    .as_deref()
                    .is_some_and(|u| u.starts_with("Liberation"))
            );
            assert!(matches!(page.fonts[0].key, FontKey::Named(_)));
        };
        // No document fonts at all.
        lacked(&page(&[
            enc::font(1, "A"),
            select(1),
            text_in(&[0x42], &[10], 0, enc::BOX),
        ]));
        // A face the document lacks, beside one it has.
        lacked(&pushed(
            &[
                enc::font(1, "Z"),
                select(1),
                text_in(&[0x42], &[10], 0, enc::BOX),
            ],
            &mut faces_a(),
            |_| {},
        ));
    }

    #[test]
    fn a_pages_fonts_keep_one_entry_each_and_at_most_256() {
        use super::super::list::{MAX_PAGE_FONTS, MAX_USED_CHARS, TextFacts};
        let font = |i: usize| FontUse {
            face: vec![u16::try_from(i).unwrap()],
            bold: false,
            italic: false,
            found: Found::Substitute,
            used: Some(FontUse::used_name(&"L".repeat(MAX_USED_CHARS + 5))),
        };
        assert_eq!(font(0).used.unwrap().chars().count(), MAX_USED_CHARS);
        let mut t = TextFacts::default();
        t.add_font(font(0));
        t.add_font(font(0));
        assert_eq!((t.fonts.len(), t.fonts_cut), (1, false));
        // The same face drawn from elsewhere is an entry of its own.
        t.add_font(FontUse {
            found: Found::System,
            ..font(0)
        });
        assert_eq!(t.fonts.len(), 2);
        for i in 1..=MAX_PAGE_FONTS {
            t.add_font(font(i));
        }
        assert_eq!((t.fonts.len(), t.fonts_cut), (MAX_PAGE_FONTS, true));
        // One already there is still found, not cut again.
        let mut full = t.clone();
        full.fonts_cut = false;
        full.add_font(font(0));
        assert!(!full.fonts_cut);
    }

    #[test]
    fn eto_clipped_with_an_empty_box_draws_nothing() {
        let page = in_face_a(&[text_in(
            &[0xF0DF],
            &[10],
            ETO_CLIPPED_BIT,
            [100, 100, 100, 100],
        )]);
        assert_eq!(page.drawings.len(), 0);
        assert_eq!(page.facts.empty, 1);
        // Drawn or not, a record of a unit has its `emf_text` (spec 0001 §5).
        assert_eq!(page.facts.text.emf_text, [Some("A".to_owned())]);
        assert_eq!(page.glyphs, 0);
    }

    #[test]
    fn eto_clipped_narrows_the_clip_to_the_records_box() {
        let page = in_face_a(&[
            text_in(&[0xF0DF], &[10], 0, enc::BOX),
            text_in(&[0xF0DF], &[10], ETO_CLIPPED_BIT, [40, 50, 70, 80]),
        ]);
        assert_eq!(page.drawings.len(), 2);
        assert_eq!(page.clips[page.drawings[0].clip].rect, None);
        let clip = &page.clips[page.drawings[1].clip];
        assert_eq!(clip.rect, Some([40, 50, 70, 80]));
    }

    #[test]
    fn eto_clipped_meets_the_clip_already_in_force() {
        let mut rs = vec![enc::clip_rgn(5, &[[0, 0, 60, 60]])];
        rs.push(text_in(
            &[0xF0DF],
            &[10],
            ETO_CLIPPED_BIT,
            [40, 50, 100, 100],
        ));
        let page = in_face_a(&rs);
        let clip = &page.clips[only(&page).clip];
        let rect = clip.rect.unwrap();
        // The meet exactly (review-text-tests 5), not a range a shrunk or shifted box passes.
        // The region [0, 0, 60, 60] (right and bottom out) meets the box [40, 50, 100, 100].
        assert_eq!(rect, [40, 50, 60, 60]);
    }

    #[test]
    fn a_text_past_the_pages_glyph_cap_is_unsupported() {
        let rs = [
            enc::font(1, "A"),
            select(1),
            text_in(&[0xF0DF, 0xF0DF], &[10, 10], 0, enc::BOX),
        ];
        // The room left on the content: its cm only; two glyphs and a run's numbers do not fit.
        let page = pushed(&rs, &mut faces_a(), |b| {
            b.page.glyphs = MAX_PAGE_CONTENT_BYTES / CONTENT_WORD_BYTES - 7;
        });
        assert_eq!(page.drawings.len(), 0);
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 1);
        // Counted only when drawn, but its `emf_text` (spec 0001 §5).
        assert_eq!(page.glyphs, MAX_PAGE_CONTENT_BYTES / CONTENT_WORD_BYTES - 7);
        assert_eq!(page.facts.text.emf_text, [Some("AA".to_owned())]);
        assert!(page.facts.text.fonts.is_empty());
        assert!(page.facts.unsupported[0].area.is_some());
        // Under the cap it is drawn.
        let page = pushed(&rs, &mut faces_a(), |_| {});
        assert_eq!(page.drawings.len(), 1);
    }

    #[test]
    fn a_text_past_the_drawing_lists_memory_cap_is_unsupported() {
        let rs = [
            enc::font(1, "A"),
            select(1),
            text_in(&[0xF0DF], &[10], 0, enc::BOX),
        ];
        let page = pushed(&rs, &mut faces_a(), |b| {
            b.memory = MAX_DRAWING_LIST_BYTES - DRAWING_BYTES;
        });
        assert_eq!(page.drawings.len(), 0);
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 1);
        // Its `emf_text` (one byte) fits and is kept.
        assert_eq!(page.facts.text.emf_text, [Some("A".to_owned())]);
        // With no room for even that, it is not.
        let page = pushed(&rs, &mut faces_a(), |b| b.memory = MAX_DRAWING_LIST_BYTES);
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 1);
        assert!(page.facts.text.emf_text.is_empty());
    }

    #[test]
    fn a_texts_charge_is_its_runs_and_its_glyphs() {
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::word(SETBKMODE_REC, 1),
            text_in(&[0xF0DF, 0xF0DE], &[10, 10], 0, enc::BOX),
        ];
        let mut faces = faces_a();
        let e = enc::emf_of(&rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let mut b = Builder::new(records.header(), Turn::None, sheet(Turn::None));
        let (start, cm) = (b.memory, b.page.numbers);
        while let Some(record) = records.next_record().unwrap() {
            b.push_with(&record, &mut faces);
        }
        // One run: colour, origin and size (6 numbers), its 2 glyphs a number each in the glyphs.
        assert_eq!((b.page.runs, b.page.glyphs, b.page.numbers - cm), (1, 2, 6));
        assert_eq!(
            b.memory,
            start + DRAWING_BYTES + TEXT_BYTES + 2 * GLYPH_BYTES + 2 + CLIP_BYTES
        );
    }

    #[test]
    fn ta_updatecp_starts_at_the_current_point_and_moves_it_by_the_advances() {
        let page = in_face_a(&[
            enc::word(SETTEXTALIGN_REC, TA_UPDATECP_BIT | TA_BASELINE_BITS),
            text_in(&[0xF0DF, 0xF0DE], &[10, 15], 0, enc::BOX),
            text_in(&[0xF0DF], &[7], 0, enc::BOX),
        ]);
        assert_eq!(page.drawings.len(), 2);
        let (a, b) = (&page.drawings[0].texts[0], &page.drawings[1].texts[0]);
        assert_eq!((a.origin.x, a.origin.y), (0.0, 0.0));
        assert_eq!((b.origin.x, b.origin.y), (25.0, 0.0));
        // Without the bit the record's point is used again.
        let page = in_face_a(&[
            enc::word(SETTEXTALIGN_REC, TA_BASELINE_BITS),
            text_in(&[0xF0DF], &[10], 0, enc::BOX),
            text_in(&[0xF0DF], &[7], 0, enc::BOX),
        ]);
        assert_eq!(page.drawings[1].texts[0].origin.x, 50.0);
        assert_eq!(page.drawings[1].texts[0].origin.y, 60.0);
    }

    /// A builder that took `rs` (face "A" in `faces`) after `before`.
    fn builder_of(rs: &[Vec<u8>], faces: &mut Faces, before: impl FnOnce(&mut Builder)) -> Builder {
        let e = enc::emf_of(rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let mut b = Builder::new(records.header(), Turn::None, sheet(Turn::None));
        before(&mut b);
        while let Some(record) = records.next_record().unwrap() {
            b.push_with(&record, faces);
        }
        b
    }

    /// `rs` pushed into `b` (its header ignored).
    fn push_more(b: &mut Builder, rs: &[Vec<u8>], faces: &mut Faces) {
        let e = enc::emf_of(rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        while let Some(record) = records.next_record().unwrap() {
            b.push_with(&record, faces);
        }
    }

    #[test]
    fn a_text_not_drawn_still_moves_the_current_point_and_adds_only_its_emf_text() {
        // review-text-tests 4 and 7: past the glyph cap, so not drawn. F0DD has no glyph, F0A0 is
        // a high letter with none, F000 has no letter: drawn, they would count 3 missing, 1
        // no_unicode, `letter` and `opaque` (bk mode 2, the default).
        let mut faces = faces_a();
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::word(SETTEXTALIGN_REC, TA_UPDATECP_BIT | TA_BASELINE_BITS),
            text_in(&[0xF0DD, 0xF0A0, 0xF000], &[10, 10, 10], 0, enc::BOX),
        ];
        let mut b = builder_of(&rs, &mut faces, |b| {
            b.page.glyphs = MAX_PAGE_CONTENT_BYTES / CONTENT_WORD_BYTES;
        });
        assert_eq!(b.page.facts.unsupported_count(EXTTEXTOUTW), 1);
        assert!(b.page.drawings.is_empty());
        let t = &b.page.facts.text;
        assert_eq!(t.emf_text.len(), 1);
        assert_eq!((t.fonts.len(), t.no_unicode, t.missing_glyphs), (0, 0, 0));
        assert_eq!(b.page.facts.unkeyed_count(Unkeyed::Letter), 0);
        assert_eq!(b.page.facts.unkeyed_count(Unkeyed::Opaque), 0);
        // GDI moves the point whether or not the text draws: the next text starts 30 on.
        assert_eq!(b.state.current, (30.0, 0.0));
        b.page.glyphs = 0;
        // A text clipped to an empty box draws nothing and moves it too.
        push_more(
            &mut b,
            &[
                text_in(&[0xF0DF], &[5], ETO_CLIPPED_BIT, [100, 100, 100, 100]),
                text_in(&[0xF0DF], &[7], 0, enc::BOX),
            ],
            &mut faces,
        );
        assert_eq!(b.page.facts.empty, 1);
        assert_eq!(b.page.drawings.len(), 1);
        assert_eq!(b.page.drawings[0].texts[0].origin.x, 35.0);
        assert_eq!(b.state.current, (42.0, 0.0));
    }

    #[test]
    fn under_updatecp_a_text_without_known_advances_is_unsupported_and_does_not_move() {
        let mut faces = faces_a();
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::word(SETTEXTALIGN_REC, TA_UPDATECP_BIT | TA_BASELINE_BITS),
            enc::small_text_wide(&[0xF0DF], true),
            enc::text_out(&[0xF0DF], Some(&[3, 0]), 0x2000),
        ];
        let b = builder_of(&rs, &mut faces, |_| {});
        assert_eq!(b.page.facts.unsupported_count(SMALLTEXTOUT), 1);
        assert_eq!(b.page.facts.unsupported_count(EXTTEXTOUTW), 1);
        assert_eq!(b.state.current, (0.0, 0.0));
        assert_eq!(b.page.facts.text.emf_text.len(), 2);
    }

    #[test]
    fn a_text_refused_at_a_cap_breaks_the_bracket_and_follows_the_updatecp_rule() {
        // re-check NEW-3: past the page's units cap, in a bracket: the FILLPATH is unsupported too.
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::bare(59),
            enc::small_text_narrow(b"AB", false),
            enc::bare(60),
            enc::boxed(FILLPATH, enc::BOX),
        ];
        let page = pushed(&rs, &mut faces_a(), |b| b.text_units = MAX_PAGE_DX - 1);
        assert_eq!(page.facts.unsupported_count(SMALLTEXTOUT), 1);
        assert_eq!(page.facts.unsupported_count(FILLPATH), 1);
        // Past the list's memory under TA_UPDATECP: the point moves by its Dx, as GDI moves it.
        let mut faces = faces_a();
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::word(SETTEXTALIGN_REC, TA_UPDATECP_BIT | TA_BASELINE_BITS),
            text_in(&[0xF0DF, 0xF0DF], &[10, 4], 0, enc::BOX),
        ];
        let b = builder_of(&rs, &mut faces, |b| b.memory = MAX_DRAWING_LIST_BYTES);
        assert_eq!(b.page.facts.unsupported_count(EXTTEXTOUTW), 1);
        assert!(b.page.facts.text.emf_text.is_empty());
        assert_eq!(b.state.current, (14.0, 0.0));
    }

    #[test]
    fn under_updatecp_an_embedded_text_without_dx_is_counted_in_no_advances() {
        // re-check NEW-4: counted as without TA_UPDATECP (log, Q3).
        let mut faces = faces_a();
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::word(SETTEXTALIGN_REC, TA_UPDATECP_BIT | TA_BASELINE_BITS),
            enc::small_text_wide(&[0xF0DF], true),
        ];
        let b = builder_of(&rs, &mut faces, |_| {});
        assert_eq!(b.page.facts.unsupported_count(SMALLTEXTOUT), 1);
        assert_eq!(b.page.facts.text.no_advances, 1);
    }

    #[test]
    fn a_text_in_an_open_bracket_is_unsupported_and_breaks_the_path() {
        // review-text-build F4: GDI adds the outlines to the path; they are not drawn here.
        let page = in_face_a(&[
            enc::bare(59),
            text_in(&[0xF0DF], &[10], 0, enc::BOX),
            enc::bare(60),
            enc::boxed(FILLPATH, enc::BOX),
        ]);
        assert!(page.drawings.is_empty());
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 1);
        assert_eq!(page.facts.unsupported_count(FILLPATH), 1);
        assert_eq!(page.facts.text.emf_text, [Some("A".to_owned())]);
    }

    #[test]
    fn glyph_indices_without_an_embedded_face_have_a_null_emf_text() {
        // Spec 0001 §3a's table: `emf_text` is null for them (re-check item 3); in an embedded
        // face they are read by its cmap backwards.
        let gi = text::ETO_GLYPH_INDEX;
        let rs = [
            enc::font(1, "Z"),
            select(1),
            enc::text_out(&[1, 2], Some(&[10, 10]), gi),
            enc::font(2, "A"),
            select(2),
            enc::text_out(&[1], Some(&[10]), gi),
        ];
        let page = pushed(&rs, &mut faces_a(), |_| ());
        let t = &page.facts.text.emf_text;
        assert_eq!(t.len(), 2);
        assert_eq!(t[0], None);
        assert!(t[1].is_some());
    }

    #[test]
    fn a_texts_units_are_capped_before_they_are_read() {
        // review-text-build F10: 65 536 units a record, 1 000 000 a page, Dx or not.
        let max = MAX_RECORD_DX as usize;
        let page = in_face_a(&[
            enc::small_text_narrow(&vec![b'A'; max + 1], false),
            enc::text_out(&vec![0xF0DF; max + 1], None, 0),
            enc::small_text_narrow(&vec![b'A'; max], false),
        ]);
        assert_eq!(page.facts.unsupported_count(SMALLTEXTOUT), 2);
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 1);
        // Only the one within the cap is read. It is still not drawn (unsupported), so it is not
        // counted in `no_advances`, which counts the texts drawn at their fonts' advances.
        assert_eq!(page.facts.text.emf_text.len(), 1);
        assert_eq!(page.facts.text.no_advances, 0);
        let rs = [
            enc::font(1, "A"),
            select(1),
            enc::small_text_narrow(b"AB", false),
        ];
        let page = pushed(&rs, &mut faces_a(), |b| b.text_units = MAX_PAGE_DX - 1);
        assert_eq!(page.facts.unsupported_count(SMALLTEXTOUT), 1);
        assert!(page.facts.text.emf_text.is_empty());
        let page = pushed(&rs, &mut faces_a(), |b| b.text_units = MAX_PAGE_DX - 2);
        assert_eq!(page.facts.text.emf_text, [Some("AB".to_owned())]);
    }

    #[test]
    fn whitespace_and_controls_have_no_box_as_looked_up_before_the_filter() {
        // review-text-build F7: U+0009 is a control before the filter makes it U+FFFD.
        let page = in_face_a(&[text_in(
            &[0x0009, 0xF020, 0xF0DD],
            &[10, 10, 10],
            0,
            enc::BOX,
        )]);
        assert_eq!(page.facts.text.missing_glyphs, 3);
        assert_eq!(only(&page).shapes.len(), 1, "only F0DD's box");
        assert_eq!(page.facts.text.emf_text, [Some("\u{FFFD} C".to_owned())]);
    }

    #[test]
    fn a_surrogate_pair_is_one_glyph_of_both_dx_and_a_lone_one_is_u_fffd() {
        // review-text-build F8, spec 0001 §3d.
        let page = in_face_a(&[text_in(
            &[0xD83D, 0xDE00, 0xD800, 0xF0DF],
            &[10, 5, 10, 10],
            0,
            enc::BOX,
        )]);
        let d = only(&page);
        let glyphs: Vec<(char, f32)> = d
            .texts
            .iter()
            .flat_map(|t| t.glyphs.iter().map(|g| (g.text, g.advance)))
            .collect();
        assert_eq!(
            glyphs,
            [('\u{1F600}', 15.0), ('\u{FFFD}', 10.0), ('A', 10.0)]
        );
        assert_eq!(
            page.facts.text.emf_text,
            [Some("\u{1F600}\u{FFFD}A".to_owned())]
        );
        assert_eq!(page.facts.text.no_unicode, 1);
        assert_eq!(page.facts.text.missing_glyphs, 2);
        // The last glyph starts after all four Dx but its own.
        assert_eq!(d.texts.last().unwrap().origin.x, 50.0 + 25.0);
    }

    #[test]
    fn an_unsupported_text_reports_its_bounds_as_its_area() {
        // review-text-build F12: align right, unsupported; rclBounds (inclusive) is its area.
        let page = in_face_a(&[
            enc::word(SETTEXTALIGN_REC, 2),
            text_in(&[0xF0DF], &[10], 0, enc::BOX),
        ]);
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 1);
        let [l, t, r, b] = enc::BOX.map(i64::from);
        assert_eq!(page.facts.unsupported[0].area, Some([l, t, r + 1, b + 1]));
    }

    #[test]
    fn the_report_counts_of_a_text_are_added_when_it_is_drawn() {
        // F0DF, F0DE, F0DD: two glyphs and a missing one; 0x80-range code F0A0: high letter, no glyph.
        let page = in_face_a(&[
            enc::word(SETBKMODE_REC, 2),
            text_in(&[0xF0DF, 0xF0DD, 0xF0A0], &[10, 10, 10], 0, enc::BOX),
            text_in(&[0xF0DE, 0xF000], &[10, 10], 0, enc::BOX),
        ]);
        let t = &page.facts.text;
        assert_eq!(t.emf_text.len(), 2);
        assert_eq!(t.fonts.len(), 1, "one face a page, however many texts");
        // F0DD, F0A0 and F000 have no glyph; F000 has no Unicode letter either (b 0).
        assert_eq!(t.missing_glyphs, 3);
        assert_eq!(t.no_unicode, 1);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Opaque), 2);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Letter), 1);
        // Counted once a text drawn, not by unit.
        assert_eq!(page.facts.drawn, 2);
    }

    #[test]
    fn a_glyph_index_text_reports_glyph_index_and_a_text_without_dx_is_counted() {
        let page = in_face_a(&[
            text_in(&[1, 2], &[10, 10], ETO_GLYPH_INDEX_BIT, enc::BOX),
            enc::text_out(&[0xF0DF], None, 0),
        ]);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::GlyphIndex), 1);
        // The text without Dx is drawn at its embedded face's advances: exact, not unkeyed.
        assert_eq!(page.facts.drawn, 2);
        assert_eq!(page.facts.text.no_advances, 1);
        assert_eq!(page.facts.unsupported_count(EXTTEXTOUTW), 0);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::NoAdvances), 0);
        // Both records have their `emf_text` (spec 0001 §5); glyph indices read by the face.
        assert_eq!(page.facts.text.emf_text.len(), 2);
    }

    #[test]
    fn a_glyph_of_0_or_past_n_never_reaches_the_run() {
        // The face has 8 glyphs: 0, 8 and 9 are missing; 1 and 7 are glyphs.
        let page = in_face_a(&[text_in(
            &[0, 1, 8, 7, 9],
            &[10, 10, 10, 10, 10],
            ETO_GLYPH_INDEX_BIT,
            enc::BOX,
        )]);
        let d = only(&page);
        assert_eq!(page.facts.text.missing_glyphs, 3);
        for t in d.texts.iter().filter(|t| t.font == 0) {
            for g in &t.glyphs {
                assert!(g.id >= 1 && g.id < 8, "{g:?}");
            }
        }
        let embedded: Vec<u16> = d
            .texts
            .iter()
            .filter(|t| t.font == 0)
            .flat_map(|t| t.glyphs.iter().map(|g| g.id))
            .collect();
        assert_eq!(embedded, [1, 7]);
        // Every glyph is in some run: 5 in all.
        let all: usize = d.texts.iter().map(|t| t.glyphs.len()).sum();
        assert_eq!(all, 5);
        // Three missing glyphs, three boxes.
        assert_eq!(d.shapes.len(), 3);
        assert!(d.texts.iter().all(|t| t.glyphs.iter().all(|g| g.id != 0)));
    }

    // ------------------------------------------------------------------ review-draw-tests

    #[test]
    fn a_pens_device_width_is_rounded_to_the_nearest_and_at_least_1() {
        // review-draw-tests MAJOR 1 and MINOR 1 (MDI-FORMAT §3.2: rounded, at least 1; spec 0001
        // §3d: never 0): a pen of 1 at a scale of 0.4 is 1, not 0; one of 3 at 2.4 (7.2) is 7 and
        // at 2.6 (7.8) is 8.
        // recheck-draw-tests MAJOR 8 (spec 0001 §3a): a logical width of 1 is times the scale too.
        for (window, viewport, width, want) in [
            (5, 2, 1, 1.0),
            (5, 12, 3, 7.0),
            (5, 13, 3, 8.0),
            (5, 15, 1, 3.0),
        ] {
            let mut rs = scaled(window, viewport);
            rs.extend([enc::create_pen(1, 0, width, 0), select(1), line_to(100, 0)]);
            let page = page(&rs);
            assert_eq!(stroke_of(only(&page)).width, want, "{window}:{viewport}");
        }
        // The same for a geometric EXTCREATEPEN of width 1 (its width at byte 32).
        let mut rs = scaled(5, 15);
        rs.extend([
            enc::with32(enc::ext_pen(1, 0x0001_0000, &[]), 32, 1),
            select(1),
            line_to(100, 0),
        ]);
        assert_eq!(stroke_of(only(&page(&rs))).width, 3.0);
    }

    #[test]
    fn a_miter_limit_of_0_is_1() {
        // review-draw-tests MAJOR 3: the writer refuses a miter limit under 1 as a broken list.
        let page = page(&[enc::word(58, 0), line_to(100, 0)]);
        assert_eq!(stroke_of(only(&page)).miter_limit, 1.0);
    }

    #[test]
    fn the_builder_takes_256_saves_and_skips_the_257th() {
        // review-draw-tests MAJOR 2 (spec 0001 §8, MAX_SAVES): pushed by hand, as the reader skips
        // the 257th itself (a_savedc_past_the_cap_is_counted_so_restoredc_stays_paired).
        let mut b = builder();
        for _ in 0..=MAX_SAVES {
            b.push(&Record::SaveDc);
        }
        assert_eq!(b.saves.kept(), MAX_SAVES as usize);
        for _ in 0..=MAX_SAVES {
            b.push(&Record::RestoreDc(-1));
        }
        b.push(&Record::RestoreDc(-1));
        let page = b.finish();
        check_counts(&page);
        assert_eq!(page.facts.unsupported_count(SAVEDC), 1);
        assert_eq!(page.facts.unsupported_count(RESTOREDC), 1);
        assert_eq!(page.facts.state, u64::from(2 * MAX_SAVES + 1));
    }

    #[test]
    fn a_sheet_whose_cm_fails_the_number_check_draws_nothing() {
        // review-draw-tests MINOR 2 (spec 0001 §3d: every entry of the page matrix checked).
        let nan = Sheet {
            width_pt: f64::NAN,
            ..sheet(Turn::None)
        };
        let page = turned(&[line_to(100, 100)], Turn::None, nan);
        assert_eq!(page.facts.drawn, 0);
        assert_eq!(page.facts.unsupported_count(LINETO), 1);
        assert_eq!(page.facts.unsupported[0].area, None);
        assert_eq!(page.matrix, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn setpolyfillmode_1_is_even_odd_2_non_zero_and_another_unsupported() {
        // review-draw-tests MAJOR 4 (spec 0001 §3a, MDI-FORMAT §3.2).
        let tri = || enc::poly16(86, &[(0, 0), (10, 0), (10, 10)]);
        let page = page(&[enc::word(19, 2), tri(), enc::word(19, 1), tri()]);
        let rules: Vec<_> = page
            .drawings
            .iter()
            .map(|d| d.shapes[0].paint.clone())
            .collect();
        assert_eq!(
            rules,
            vec![
                Paint::Fill(WHITE, Rule::NonZero),
                Paint::Fill(WHITE, Rule::EvenOdd)
            ]
        );
        // Mode 3, pushed by hand (the reader skips it first): unsupported, the mode kept.
        let mut b = builder();
        b.push(&Record::SetPolyFillMode(2));
        b.push(&Record::SetPolyFillMode(3));
        assert_eq!(b.state.rule, Rule::NonZero);
        let page = b.finish();
        check_counts(&page);
        assert_eq!(page.facts.unsupported_count(SETPOLYFILLMODE), 1);
    }

    #[test]
    fn selectclippath_makes_its_piece_with_the_fill_mode() {
        // review-draw-tests MAJOR 5 (spec 0001 §3d: each piece one path with its fill rule).
        let bracket = || {
            [
                enc::bare(59),
                enc::poly16(86, &[(0, 0), (100, 0), (0, 100)]),
                enc::bare(60),
            ]
        };
        let mut rs = bracket().to_vec();
        rs.extend([enc::word(67, 1), line_to(10, 10), enc::word(19, 2)]);
        rs.extend(bracket());
        rs.extend([enc::word(67, 5), line_to(20, 10)]);
        let page = page(&rs);
        let rules: Vec<_> = page.pieces.iter().map(|p| p.rule).collect();
        assert_eq!(rules, vec![Rule::EvenOdd, Rule::NonZero]);
        assert_eq!(page.facts.drawn, 2);
    }

    #[test]
    fn movetoex_in_a_bracket_starts_a_new_figure() {
        // review-draw-tests MAJOR 6: no CLOSEFIGURE before the MOVETOEX.
        let page = page(&[
            enc::bare(59),
            move_to(10, 10),
            line_to(20, 10),
            move_to(30, 30),
            line_to(40, 30),
            enc::bare(60),
            enc::boxed(STROKEPATH, enc::BOX),
        ]);
        assert_eq!(
            only(&page).shapes[0].path.0,
            vec![
                mv(10.5, 10.5),
                ln(20.5, 10.5),
                mv(30.5, 30.5),
                ln(40.5, 30.5)
            ]
        );
    }

    #[test]
    fn a_pen_and_a_style_6_pen_or_brush_of_a_colour_no_key_has_are_unkeyed() {
        // review-draw-tests MINOR 4 (spec 0001 §3a, `color`).
        const ODD: u32 = 0x0472_4c25;
        let frame = || enc::boxed(RECTANGLE, [0, 0, 50, 50]);
        let pen = page(&[enc::create_pen(1, 0, 1, ODD), select(1), line_to(10, 0)]);
        let frame_pen = page(&[enc::create_pen(1, 6, 4, ODD), select(1), frame()]);
        let frame_brush = page(&[
            enc::create_pen(1, 6, 4, 0),
            select(1),
            enc::create_brush(2, 0, ODD, 0),
            select(2),
            frame(),
        ]);
        for (name, p) in [
            ("pen", &pen),
            ("frame pen", &frame_pen),
            ("frame brush", &frame_brush),
        ] {
            assert_eq!(p.facts.drawn, 1, "{name}");
            assert_eq!(p.facts.unkeyed_count(Unkeyed::Color), 1, "{name}");
        }
    }

    #[test]
    fn restoredc_brings_back_the_clip_and_the_transforms_saved() {
        // review-draw-tests MAJOR 7 (spec 0001 §3d; MDI-FORMAT §3.1): a clip, saved, clipped
        // again, restored.
        let clipped = page(&[
            enc::boxed(30, [10, 10, 100, 100]),
            enc::bare(33),
            enc::boxed(30, [20, 20, 30, 30]),
            enc::restore_dc(-1),
            line_to(50, 50),
        ]);
        assert_eq!(
            clipped.clips[only(&clipped).clip].rect,
            Some([10, 10, 100, 100])
        );
        // A scale of 2 saved, 3 set, restored: the line is at 2.
        let mut rs = scaled(1, 2);
        rs.push(enc::bare(33));
        rs.extend(scaled(1, 3));
        rs.extend([enc::restore_dc(-1), enc::poly16(87, &[(10, 10), (20, 10)])]);
        assert_eq!(
            only(&page(&rs)).shapes[0].path.0,
            vec![mv(20.5, 20.5), ln(40.5, 20.5)]
        );
        // 25 pieces saved, a 26th after: over until the RESTOREDC, then the 25 again.
        let mut rs: Vec<_> = (0..25)
            .map(|i| enc::boxed(29, [i * 10, 1000, i * 10 + 5, 1005]))
            .collect();
        rs.extend([
            enc::bare(33),
            enc::boxed(29, [500, 1000, 505, 1005]),
            line_to(10, 0),
            enc::restore_dc(-1),
            line_to(20, 0),
        ]);
        let pieces = page(&rs);
        assert_eq!(pieces.facts.unsupported_count(LINETO), 1);
        assert_eq!(pieces.clips[only(&pieces).clip].pieces.len(), 25);
    }

    #[test]
    fn an_unsupported_type_widens_its_box_to_each_record() {
        // review-draw-tests MINOR 6 (spec 0001 §3d: the box it would draw in).
        let tri = |x: i16| enc::poly16(86, &[(x, 0), (x + 10, 0), (x + 10, 10)]);
        let page = page(&[enc::clip_rgn(3, &[[0, 0, 5, 5]]), tri(0), tri(100)]);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 2);
        assert_eq!(page.facts.unsupported[0].area, Some([-1, -1, 112, 12]));
    }

    // ------------------------------------------------------------------ recheck-draw-code

    #[test]
    fn a_doubled_vertex_or_closing_point_keeps_its_miter_in_the_ink_box() {
        // recheck-draw-code N1: a corner of 11.8° (ratio 9.73, within the stock limit 10) at
        // x = -3 reaches x = 2.37, on the page, whether its point is written once or twice.
        let line = |pts: &[(i16, i16)]| page(&[enc::poly16(87, pts)]);
        let once = line(&[(-100, 90), (-3, 100), (-100, 110)]);
        let twice = line(&[(-100, 90), (-3, 100), (-3, 100), (-100, 110)]);
        for (name, p) in [("once", &once), ("twice", &twice)] {
            assert_eq!((p.facts.drawn, p.facts.outside_page), (1, 0), "{name}");
        }
        // A polygon (null brush) whose sharp point is its first, and the same with it written again
        // at the end.
        let polygon = |pts: &[(i16, i16)]| page(&[select(STOCK | 5), enc::poly16(86, pts)]);
        let open = polygon(&[(-3, 100), (-100, 90), (-100, 110)]);
        let closed = polygon(&[(-3, 100), (-100, 90), (-100, 110), (-3, 100)]);
        for (name, p) in [("open", &open), ("closed", &closed)] {
            assert_eq!((p.facts.drawn, p.facts.outside_page), (1, 0), "{name}");
        }
        // The reach itself, straight from the points.
        let doubled = [mv(0.0, 0.0), ln(100.0, 0.0), ln(100.0, 0.0), ln(0.0, 10.0)];
        assert!(miter_reach(&doubled, 30.0) > 19.0);
        let again = [
            mv(100.0, 0.0),
            ln(0.0, -5.0),
            ln(0.0, 5.0),
            ln(100.0, 0.0),
            Segment::Close,
        ];
        assert!(miter_reach(&again, 30.0) > 19.0);
    }

    #[test]
    fn a_clip_path_built_under_a_flat_map_is_unsupported_and_marks_the_clip_over() {
        // recheck-draw-code N2 (spec 0001 §3d): the drawings under it are unsupported, not
        // `empty`, until the RESTOREDC.
        let page = page(&[
            enc::bare(33),
            enc::set_world([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            enc::bare(59),
            move_to(10, 10),
            line_to(10, 500),
            line_to(500, 500),
            enc::bare(60),
            enc::word(67, 1),
            enc::set_world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            enc::boxed(RECTANGLE, [0, 0, 1000, 1000]),
            enc::restore_dc(-1),
            enc::boxed(RECTANGLE, [0, 0, 1000, 1000]),
        ]);
        assert_eq!(page.facts.unsupported_count(SELECTCLIPPATH), 1);
        assert_eq!(page.facts.unsupported_count(RECTANGLE), 1);
        let clip_path = page
            .facts
            .unsupported
            .iter()
            .find(|e| e.kind == Some(SELECTCLIPPATH));
        assert_eq!(clip_path.map(|e| e.area), Some(None));
        assert_eq!((page.facts.empty, page.facts.drawn), (0, 1));
        assert_eq!(page.clips[only(&page).clip].rect, None);
    }
}

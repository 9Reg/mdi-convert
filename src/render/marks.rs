//! The marks over a picture page's pixels (spec 0001 §3b's table, "In `render` at the page's dpi";
//! MDI-FORMAT §13.4 to 13.7), ported from `probes/marks/render.c`, the code the keys were measured
//! with, and not from the PDF writer's paths: C4 compares two unrelated renderers.
//!
//! **Which** marks are drawn is shared with the PDF writer ([`crate::marks::area`]): the same
//! footprint, the same "no pixel on the page draws nothing", the same highlighter colour rule, the
//! same order of the checks, and the page's drawn pixels against 16 × its pixels from where the page's
//! `BLCT` shapes left them, a cap passed leaving that mark and the page's rest out. Render also
//! meters its own time, a pen's pixels at [`PEN_WEIGHT`], against 16 × the larger of the page's
//! pixels and its pixels at 300 dpi: near the cap that may leave out a pen the PDF draws, and the
//! floor keeps it from doing so below 300 dpi (spec 0001 §8, "`render`'s marks"). The writer's
//! other caps measure the PDF (its content's 64 MiB, its bytes and objects, numbers past 10^6 points)
//! or the file's totals across pages; render has no PDF and draws a page as if alone, so it draws
//! what those leave out, and C4 shows the difference (the safe side, mdi-65 D4). A note's text
//! goes over its fill ([`note`]).
//!
//! **How**, by §13:
//! - Highlighter (§13.4): each two successive points' tip rectangles, their convex hull filled by
//!   whole pixels (crossings rounded up), the stroke's union, then pixel AND colour.
//! - Pen (§13.5): a quadrilateral a segment and a 12-gon a point, vertices rounded up to 1/16 px,
//!   8 × 4 samples a pixel, the stroke's union, alpha ⌊(510 c + 32) / 64⌋, then r() compositing.
//! - Note fill (§13.6): its box at its opacity by r(); then its text, black, its glyphs' coverage by
//!   r() ([`note`]).
//! - Picture (§13.7): the JPEG's decode averaged by area into its box, nearest where enlarged; only
//!   the target pixels on the page are put.
//!
//! A stroke's coverage is held for its box cut to the page, in bands of at most [`MASK_BYTES`], with
//! the list of the pixels it set, so only those are composed and cleared (not the span between two
//! lines a page apart: mdi-68, NEW MAJOR A).

use super::scale::{Enlarge, ScaleError, Scaler};
use crate::font::Faces;
use crate::limits;
use crate::marks::area::{self, PxBox, Sheet, cut, pen_moved, pixels, segments};
use crate::marks::{Mark, Note, Picture, Stroke, Tool, jpeg};

mod note;

/// MDI-FORMAT §13.4's e.
const E: f64 = 0.0064;
/// MDI-FORMAT §13.5: the points of a pen's round tip.
const ROUND: usize = 12;
/// The most bytes of a stroke's coverage held at once: its box is drawn in bands under it.
pub(crate) const MASK_BYTES: u64 = 16 << 20;
/// A stroke's bytes a pixel of its band: its coverage (`u32`) and its place in the set list (`u32`).
const CELL_BYTES: u64 = 8;
/// Spec 0001 §8, "`render`'s marks": the units a pen's pixel is charged (its footprint's and its
/// walked edge's). A pen's fill sets 8 x 4 samples a pixel, a crossing of each edge a sample row:
/// measured 15 to 95 ns a pixel, so 192 holds every case at or under about 0.5 ns a unit, as the
/// vector pages' 64 does (9Reg's ruling of 2026-12-11; mdi-68).
const PEN_WEIGHT: u64 = 192;
/// Spec 0001 §8: the working memory of one page of `render` (1024 MiB), which a picture mark's
/// decode and its averaged copy are charged against before either is allocated.
pub(crate) const ROOM_BYTES: u64 = 1024 << 20;

/// What became of one mark, as the PDF's outcome would name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    /// Drawn.
    Drawn,
    /// No ink on the page (or a fill of opacity 0): no fault.
    Nothing,
    /// Left out: a fault of the mark, or a cap passed.
    LeftOut,
    /// A node the reader could not read.
    Unread,
}

/// Why the marks could not be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkError {
    /// A buffer could not be reserved: the page is `too-large`.
    Memory(&'static str),
    /// This program's bug.
    Bug(&'static str),
}

impl From<ScaleError> for MarkError {
    fn from(e: ScaleError) -> MarkError {
        match e {
            ScaleError::Memory => MarkError::Memory("a picture mark's rows could not be reserved"),
            ScaleError::Size => MarkError::Bug("a picture mark's scale of a size checked"),
            ScaleError::Bug(what) => MarkError::Bug(what),
        }
    }
}

/// A composed page: RGB, 8 bits, rows top down.
#[derive(Debug)]
pub(crate) struct Canvas {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgb: Vec<u8>,
}

impl Canvas {
    /// An empty page whose rows are pushed next, its bytes reserved once (`None` when they cannot
    /// be).
    pub(crate) fn new(width: u32, height: u32) -> Option<Canvas> {
        let (w, h) = (width as usize, height as usize);
        let n = w.checked_mul(h)?.checked_mul(3)?;
        let mut rgb = Vec::new();
        rgb.try_reserve_exact(n).ok()?;
        Some(Canvas {
            width: w,
            height: h,
            rgb,
        })
    }

    /// The pixel at column `x`, row `y`, if on the page.
    fn pixel(&mut self, x: i64, y: i64) -> Option<&mut [u8]> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = (y * self.width + x) * 3;
        self.rgb.get_mut(at..at + 3)
    }
}

/// r(a) = ⌊(2a + 255) / 510⌋ (§13.5).
fn r(a: u32) -> u32 {
    (2 * a + 255) / 510
}

/// One channel of `colour` (a COLORREF, red low) over `page` at `alpha`: r(c × a) + r(p × (255 − a)).
fn blend(px: &mut [u8], colour: u32, alpha: u32) {
    for (z, p) in px.iter_mut().enumerate() {
        let c = (colour >> (8 * z)) & 0xff;
        let v = r(c * alpha) + r(u32::from(*p) * (255 - alpha));
        *p = u8::try_from(v).unwrap_or(u8::MAX);
    }
}

/// The decision of the page: its drawn pixels against 16 × its pixels, as the PDF writer charges
/// them; render's own time, a pen's pixels at [`PEN_WEIGHT`], against 16 × the larger of its pixels
/// and the same page's at [`FLOOR_DPI`](super::charge::FLOOR_DPI) (spec 0001 §8, "`render`'s marks"); and whether either was
/// passed.
struct Pass {
    sheet: Sheet,
    cap: u64,
    drawn: u64,
    time_cap: u64,
    time: u64,
    stopped: bool,
}

/// A mark's charge: its drawn pixels, as the shared decision counts them, and its time, a pen's
/// pixels weighted.
#[derive(Clone, Copy)]
struct Cost {
    drawn: u64,
    time: u64,
}

impl Cost {
    /// A charge whose time is its pixels (all but a pen's).
    fn plain(pixels: u64) -> Cost {
        Cost {
            drawn: pixels,
            time: pixels,
        }
    }
}

impl Pass {
    /// Checks `cost` against both caps, charging nothing: the new totals, or `None` (and the page's
    /// rest left out) past either.
    fn check(&mut self, cost: Cost) -> Option<Cost> {
        let next = Cost {
            drawn: self.drawn.saturating_add(cost.drawn),
            time: self.time.saturating_add(cost.time),
        };
        if next.drawn > self.cap || next.time > self.time_cap {
            self.stopped = true;
            return None;
        }
        Some(next)
    }

    /// Charges the totals `check` gave.
    fn charge(&mut self, totals: Cost) {
        self.drawn = totals.drawn;
        self.time = totals.time;
    }

    /// Checks and charges `cost`: `false` past a cap.
    fn admit(&mut self, cost: Cost) -> bool {
        match self.check(cost) {
            Some(totals) => {
                self.charge(totals);
                true
            }
            None => false,
        }
    }
}

/// Draws `marks` over `canvas`, a page of `sheet`'s pixels and dpi, in document order; `drawn` is
/// what the page's `BLCT` shapes drew (0 for other pages); `floor` the same page's pixels at
/// [`FLOOR_DPI`](super::charge::FLOOR_DPI) by §4.2's rule ([`super::output_size`]), under which the time's cap does not fall;
/// `faces` the document's, as a conversion makes them, for the notes' text. One [`Fate`] a mark.
pub(crate) fn draw(
    canvas: &mut Canvas,
    marks: &[Mark],
    sheet: Sheet,
    drawn: u64,
    floor: u64,
    faces: &mut Faces,
) -> Result<Vec<Fate>, MarkError> {
    let pixels_of_page = u64::try_from(sheet.width.saturating_mul(sheet.height)).unwrap_or(0);
    let mut pass = Pass {
        sheet,
        cap: limits::MAX_DRAWN_PER_PAGE_PIXEL.saturating_mul(pixels_of_page),
        drawn,
        time_cap: limits::MAX_DRAWN_PER_PAGE_PIXEL.saturating_mul(pixels_of_page.max(floor)),
        time: drawn,
        stopped: false,
    };
    let mut fates = Vec::new();
    fates
        .try_reserve_exact(marks.len())
        .map_err(|_| MarkError::Memory("the marks' outcomes could not be reserved"))?;
    let mut mask = Mask::default();
    let canvas_pixels = u64::try_from(canvas.width.saturating_mul(canvas.height)).unwrap_or(0);
    let mut notes = note::Notes::new(faces, canvas_pixels);
    for mark in marks {
        let fate = match mark {
            Mark::Unsupported(_) => Fate::Unread,
            Mark::Stroke(s) => stroke(canvas, s, &mut pass, &mut mask)?,
            Mark::Note(n) => {
                let fill = note_fill(canvas, n, &mut pass);
                notes.text(canvas, n, fill, &mut pass)?
            }
            Mark::Picture(p) => picture(canvas, p, &mut pass)?,
        };
        fates.push(fate);
    }
    // The meter nearer its cap: drawn / cap against time / time_cap, crossed in 128 bits.
    let nearer = if u128::from(pass.time) * u128::from(pass.cap)
        >= u128::from(pass.drawn) * u128::from(pass.time_cap)
    {
        (pass.time, pass.time_cap)
    } else {
        (pass.drawn, pass.cap)
    };
    LAST_CHARGE.with(|c| c.set(Some((nearer.0, nearer.1, pass.stopped))));
    Ok(fates)
}

thread_local! {
    /// The last page this thread drew marks on: the charge and the cap of its meter nearer its cap
    /// (the drawn pixels or the time), and whether a cap was passed. Read by the marks census (`tests/media_render_marks_charge.rs`) through
    /// [`last_charge`]; nothing else reads it.
    static LAST_CHARGE: std::cell::Cell<Option<(u64, u64, bool)>> = const { std::cell::Cell::new(None) };
}

/// Takes the charge of the last page this thread drew marks on: `(charge, cap, stopped)` of its meter
/// nearer its cap, `None` when
/// no marks were drawn since the last take. The census's meter, not part of the API.
#[doc(hidden)]
pub fn take_last_charge() -> Option<(u64, u64, bool)> {
    LAST_CHARGE.with(std::cell::Cell::take)
}

/// A stroke: the shared decision, then its drawing.
fn stroke(
    canvas: &mut Canvas,
    s: &Stroke,
    pass: &mut Pass,
    mask: &mut Mask,
) -> Result<Fate, MarkError> {
    let footprint = match s.tool {
        Tool::Highlighter => area::highlighter(s, &pass.sheet),
        Tool::Pen => area::pen(s, &pass.sheet),
    };
    let Some(f) = footprint else {
        return Ok(Fate::LeftOut);
    };
    if f.kept == 0 {
        return Ok(Fate::Nothing);
    }
    if pass.stopped {
        return Ok(Fate::LeftOut);
    }
    if s.tool == Tool::Highlighter && !area::highlighter_colour_drawn(s.colour) {
        return Ok(Fate::LeftOut);
    }
    // The ink's box, a pixel wider each way for the 1/16 rounding, cut to the page.
    let Some(b) = f
        .area
        .map(widened)
        .and_then(|b| cut(b, pass.sheet.width, pass.sheet.height))
    else {
        return Err(MarkError::Bug("a stroke kept with no box on the page"));
    };
    let [l, t, rt, bt] = b;
    let width = rt - l;
    let cells = i64::try_from(MASK_BYTES / CELL_BYTES).unwrap_or(i64::MAX);
    let rows = (cells / width.max(1)).max(1);
    // Render's own part of the charge: the walk the footprint does not count; in the time, a pen's
    // pixels at its weight.
    let (looks, edge) = walk(s, &pass.sheet, (bt - t + rows - 1) / rows);
    let weight = match s.tool {
        Tool::Highlighter => 1,
        Tool::Pen => PEN_WEIGHT,
    };
    let ink = f.cost.saturating_add(edge);
    let cost = Cost {
        drawn: ink.saturating_add(looks),
        time: ink.saturating_mul(weight).saturating_add(looks),
    };
    if !pass.admit(cost) {
        return Ok(Fate::LeftOut);
    }
    let mut top = t;
    while top < bt {
        let bottom = top.saturating_add(rows).min(bt);
        mask.start([l, top, rt, bottom])?;
        match s.tool {
            Tool::Highlighter => highlighter_band(s, &pass.sheet, mask),
            Tool::Pen => pen_band(s, &pass.sheet, mask),
        }
        mask.compose(canvas, s);
        top = bottom;
    }
    Ok(Fate::Drawn)
}

/// `b` a pixel wider each way: what a pen's 1/16 px rounding can touch past its box.
fn widened([l, t, r, b]: PxBox) -> PxBox {
    [
        l.saturating_sub(1),
        t.saturating_sub(1),
        r.saturating_add(1),
        b.saturating_add(1),
    ]
}

/// The walk of a stroke's bands that its footprint does not charge (spec 0001 §8, "`render`'s
/// marks"): each segment looked at once a band, and each pen segment with no pixel on the page whose
/// box a pixel wider each way still reaches it (the bands walk its rows) its wider box's pixels on
/// the page. A segment whose box misses a band is not walked in it ([`highlighter_band`],
/// [`pen_band`]), so nothing else is walked past what is charged. The looks, then the edge's pixels
/// (0 for a highlighter).
fn walk(s: &Stroke, sheet: &Sheet, bands: i64) -> (u64, u64) {
    let n = match s.points.len() {
        0 => 0,
        1 => 1,
        n => n - 1,
    };
    let looks = u64::try_from(bands)
        .unwrap_or(0)
        .saturating_mul(u64::try_from(n).unwrap_or(u64::MAX));
    if s.tool != Tool::Pen {
        return (looks, 0);
    }
    let (rx, ry) = sheet.pen_radii(s);
    let mut edge = 0u64;
    for (p, q) in segments(&s.points) {
        let Some(whole) = area::pen_box(pen_moved(p), pen_moved(q), rx, ry) else {
            continue;
        };
        if cut(whole, sheet.width, sheet.height).is_none() {
            edge = edge.saturating_add(pixels(cut(widened(whole), sheet.width, sheet.height)));
        }
    }
    (looks, edge)
}

/// The coverage of one band of a stroke's box: a `u32` a pixel (a highlighter's 1, a pen's 32
/// sample bits), and the pixels set, each once, in the order first set.
#[derive(Debug, Default)]
struct Mask {
    band: PxBox,
    cells: Vec<u32>,
    /// The index in `cells` of each pixel set since the band started, each once: compose walks
    /// these and nothing else.
    set: Vec<u32>,
}

impl Mask {
    /// Makes the mask the band `b` (within [`MASK_BYTES`]), all clear.
    fn start(&mut self, b: PxBox) -> Result<(), MarkError> {
        let [l, t, r, bo] = b;
        let (w, h) = (
            usize::try_from(r - l).unwrap_or(0),
            usize::try_from(bo - t).unwrap_or(0),
        );
        let n = w.saturating_mul(h);
        if n as u64 > (MASK_BYTES / CELL_BYTES).max(w as u64) || u32::try_from(n).is_err() {
            return Err(MarkError::Bug("a stroke's band past its bytes"));
        }
        self.band = b;
        if self.cells.len() < n {
            self.cells
                .try_reserve_exact(n - self.cells.len())
                .map_err(|_| MarkError::Memory("a stroke's coverage could not be reserved"))?;
            self.cells.resize(n, 0);
        }
        self.set.clear();
        if self.set.capacity() < n {
            self.set
                .try_reserve_exact(n)
                .map_err(|_| MarkError::Memory("a stroke's coverage could not be reserved"))?;
        }
        Ok(())
    }

    /// Sets `bits` at page column `x`, row `y`, when in the band.
    fn set(&mut self, x: i64, y: i64, bits: u32) {
        let [l, t, r, b] = self.band;
        if x < l || x >= r || y < t || y >= b || bits == 0 {
            return;
        }
        let (row, col) = ((y - t) as usize, (x - l) as usize);
        let at = row * (r - l) as usize + col;
        let Some(c) = self.cells.get_mut(at) else {
            return;
        };
        // A pixel is listed when it is first set; the list holds the band's pixels at most, which
        // `start` reserved, so the push never grows it.
        if *c == 0 && self.set.len() < self.set.capacity() {
            self.set.push(at as u32);
        }
        *c |= bits;
    }

    /// Puts the stroke's colour where the band is covered, once a pixel (§13.4, 13.5), and clears
    /// what it set: the pixels set, not the span between them.
    fn compose(&mut self, canvas: &mut Canvas, s: &Stroke) {
        let [l, t, r, _] = self.band;
        let width = (r - l) as usize;
        for &at in &self.set {
            let at = at as usize;
            let Some(cell) = self.cells.get_mut(at) else {
                continue;
            };
            let m = std::mem::take(cell);
            let (Ok(dy), Ok(dx)) = (i64::try_from(at / width), i64::try_from(at % width)) else {
                continue;
            };
            let Some(px) = canvas.pixel(l + dx, t + dy) else {
                continue;
            };
            match s.tool {
                Tool::Highlighter => {
                    for (z, p) in px.iter_mut().enumerate() {
                        *p &= (s.colour >> (8 * z)) as u8;
                    }
                }
                Tool::Pen => blend(px, s.colour, (510 * m.count_ones() + 32) / 64),
            }
        }
        self.set.clear();
    }
}

/// The sample grid of a polygon's fill (render.c's `fill`): samples at multiples of `sx`, `sy` of
/// the vertices' units, `px` × `py` a pixel.
#[derive(Debug, Clone, Copy)]
struct Grid {
    sx: i64,
    sy: i64,
    px: i64,
    py: i64,
}

/// A highlighter's whole pixels.
const PIXELS: Grid = Grid {
    sx: 1,
    sy: 1,
    px: 1,
    py: 1,
};
/// A pen's 8 × 4 samples, vertices in 1/16 px.
const SAMPLES: Grid = Grid {
    sx: 2,
    sy: 4,
    px: 8,
    py: 4,
};

/// Fills `poly` even-odd into the mask's band (render.c's `fill`): sample rows at multiples of `sy`
/// from the top vertex, an edge crossing a row when its top ≤ y < its bottom, its x rounded up, then
/// to a sample column rounded up (0 below 0); a sample in from a crossing to the next, left in,
/// right out.
fn fill(poly: &[[i64; 2]], g: Grid, mask: &mut Mask) {
    let [l, t, r, b] = mask.band;
    let (Some(lo), Some(hi)) = (
        poly.iter().map(|p| p[1]).min(),
        poly.iter().map(|p| p[1]).max(),
    ) else {
        return;
    };
    // The band's sample rows and columns.
    let (row_from, row_to) = (t * g.sy * g.py, b * g.sy * g.py);
    let (col_from, col_to) = (l * g.px, r * g.px);
    let first = lo.div_euclid(g.sy) * g.sy + if lo.rem_euclid(g.sy) > 0 { g.sy } else { 0 };
    let mut y = first.max(row_from.div_euclid(g.sy) * g.sy);
    let mut xs: Vec<i64> = Vec::with_capacity(poly.len());
    while y < hi.min(row_to) {
        xs.clear();
        let n = poly.len();
        for i in 0..n {
            let (Some(&a), Some(&c)) = (poly.get(i), poly.get((i + 1) % n)) else {
                continue;
            };
            if a[1] == c[1] {
                continue;
            }
            let (a, c) = if a[1] > c[1] { (c, a) } else { (a, c) };
            if y < a[1] || y >= c[1] {
                continue;
            }
            let num = i128::from(c[0] - a[0]) * i128::from(y - a[1]);
            let den = i128::from(c[1] - a[1]);
            let q = num.div_euclid(den) + i128::from(num.rem_euclid(den) > 0);
            let q = i64::try_from(q + i128::from(a[0])).unwrap_or(i64::MAX);
            xs.push(if q > 0 {
                q.saturating_add(g.sx - 1) / g.sx
            } else {
                0
            });
        }
        xs.sort_unstable();
        let (row, sub) = (y / g.sy / g.py, (y / g.sy) % g.py);
        for &[from, to] in xs.as_chunks::<2>().0 {
            for x in from.max(col_from)..to.min(col_to) {
                mask.set(x / g.px, row, 1 << (x % g.px + g.px * sub));
            }
        }
        y += g.sy;
    }
}

/// The highlighter's part of one band (§13.4): each segment's hull of its two tips.
fn highlighter_band(s: &Stroke, sheet: &Sheet, mask: &mut Mask) {
    let (w2, h2) = {
        let (w, h) = sheet.tip_sides(s);
        (w / 2.0, h / 2.0)
    };
    let [l, t, r, b] = mask.band;
    for (p, q) in segments(&s.points) {
        let mut v = [[0i64; 2]; 8];
        let mut ok = true;
        for (e, corner) in v.iter_mut().enumerate() {
            let c = if e & 4 != 0 { q } else { p };
            let x = area::floor(c[0] + if e & 1 != 0 { w2 } else { -w2 } + 0.5);
            let y = area::floor(c[1] + if e & 2 != 0 { h2 } else { -h2 } + 0.5 + E);
            match (x, y) {
                (Some(x), Some(y)) => *corner = [x, y],
                _ => ok = false,
            }
        }
        let (top, bottom) = (
            v.iter().map(|c| c[1]).min().unwrap_or(0),
            v.iter().map(|c| c[1]).max().unwrap_or(0),
        );
        let (left, right) = (
            v.iter().map(|c| c[0]).min().unwrap_or(0),
            v.iter().map(|c| c[0]).max().unwrap_or(0),
        );
        // The hull's crossings stay within its corners: nothing of it in the band otherwise.
        if !ok || bottom <= t || top >= b || right <= l || left >= r {
            continue;
        }
        fill(&hull(&mut v), PIXELS, mask);
    }
}

/// (b − a) × (c − a), in `i128`.
fn cross(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i128 {
    let (x1, y1) = (
        i128::from(b[0]) - i128::from(a[0]),
        i128::from(b[1]) - i128::from(a[1]),
    );
    let (x2, y2) = (
        i128::from(c[0]) - i128::from(a[0]),
        i128::from(c[1]) - i128::from(a[1]),
    );
    x1 * y2 - y1 * x2
}

/// The convex hull of the eight corners (render.c's `hull`: sorted, two chains, a turn kept only
/// when it is strictly one way).
fn hull(p: &mut [[i64; 2]; 8]) -> Vec<[i64; 2]> {
    p.sort_unstable();
    let mut h: Vec<[i64; 2]> = Vec::with_capacity(17);
    for half in 0..2 {
        let base = h.len();
        for j in 0..p.len() {
            let Some(&c) = p.get(if half == 1 { p.len() - 1 - j } else { j }) else {
                continue;
            };
            while h.len() - base > 1 {
                let n = h.len();
                let (Some(&a), Some(&b)) = (h.get(n - 2), h.get(n - 1)) else {
                    break;
                };
                if cross(a, b, c) <= 0 {
                    h.pop();
                } else {
                    break;
                }
            }
            h.push(c);
        }
        h.pop();
    }
    h
}

/// A vertex in 1/16 px rounded up (§13.5; render.c's `r16`): ⌊16 v + 1 − 10^−9⌋.
fn r16(v: f64) -> Option<i64> {
    area::floor(v * 16.0 + 1.0 - 1e-9)
}

/// The pen's part of one band (§13.5): a quadrilateral a segment and a 12-gon a point.
fn pen_band(s: &Stroke, sheet: &Sheet, mask: &mut Mask) {
    let (rx, ry) = sheet.pen_radii(s);
    let [l, t, r, b] = mask.band;
    let last = s.points.len().saturating_sub(2);
    for (j, (p, q)) in segments(&s.points).enumerate() {
        let (a, c) = (pen_moved(p), pen_moved(q));
        let (top, bottom) = (a[1].min(c[1]) - ry - 1.0, a[1].max(c[1]) + ry + 1.0);
        if !(bottom > t as f64 && top < b as f64) {
            continue;
        }
        // Its quadrilateral and discs touch nothing past its box a pixel wider each way.
        if let Some([left, _, right, _]) = area::pen_box(a, c, rx, ry).map(widened)
            && (right <= l || left >= r)
        {
            continue;
        }
        let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
        let length = dx.hypot(dy);
        if length > 0.0 {
            // The normal times the radius; for an ellipse (dpi across not down), the circle's normal
            // in the space where the tip is round.
            let (nx, ny) = if rx == ry {
                (-dy / length * rx, dx / length * rx)
            } else {
                let l = (dx / rx).hypot(dy / ry);
                (-dy * rx / ry / l, dx * ry / rx / l)
            };
            let quad = [
                [a[0] + nx, a[1] + ny],
                [c[0] + nx, c[1] + ny],
                [c[0] - nx, c[1] - ny],
                [a[0] - nx, a[1] - ny],
            ];
            if let Some(v) = polygon(&quad) {
                fill(&v, SAMPLES, mask);
            }
        }
        // A disc at each point: every segment's start, and the last one's end.
        disc(a, rx, ry, mask);
        if j == last && s.points.len() > 1 {
            disc(c, rx, ry, mask);
        }
    }
}

/// A polygon's vertices in 1/16 px, `None` for a number out of range.
fn polygon(points: &[[f64; 2]]) -> Option<Vec<[i64; 2]>> {
    points
        .iter()
        .map(|&[x, y]| Some([r16(x)?, r16(y)?]))
        .collect()
}

/// The 12-gon of angles 2π i / 12 about `c` (§13.5).
fn disc(c: [f64; 2], rx: f64, ry: f64, mask: &mut Mask) {
    let mut v = [[0.0f64; 2]; ROUND];
    for (i, p) in v.iter_mut().enumerate() {
        let a = 2.0 * std::f64::consts::PI * i as f64 / ROUND as f64;
        *p = [c[0] + rx * a.cos(), c[1] + ry * a.sin()];
    }
    if let Some(v) = polygon(&v) {
        fill(&v, SAMPLES, mask);
    }
}

/// A note's fill (§13.6): the shared decision, then its box at its opacity.
fn note_fill(canvas: &mut Canvas, n: &Note, pass: &mut Pass) -> Fate {
    let Some(whole) = pass.sheet.xml_box(n.bounds) else {
        return Fate::LeftOut;
    };
    let Some(on) = cut(whole, pass.sheet.width, pass.sheet.height).filter(|_| n.opacity > 0) else {
        return Fate::Nothing;
    };
    if pass.stopped || !pass.admit(Cost::plain(pixels(Some(on)))) {
        return Fate::LeftOut;
    }
    let [l, t, r, b] = on;
    for y in t..b {
        for x in l..r {
            if let Some(px) = canvas.pixel(x, y) {
                blend(px, n.fill, u32::from(n.opacity));
            }
        }
    }
    Fate::Drawn
}

/// A picture (§13.7): the shared decision, its JPEG decoded, averaged into its box (nearest where
/// enlarged), opaque, only its pixels on the page.
fn picture(canvas: &mut Canvas, p: &Picture, pass: &mut Pass) -> Result<Fate, MarkError> {
    let Some(whole) = pass.sheet.xml_box(p.bounds) else {
        return Ok(Fate::LeftOut);
    };
    let [l, t, r, b] = whole;
    let on = cut(whole, pass.sheet.width, pass.sheet.height);
    let (Some(on), true) = (on, r > l && b > t) else {
        return Ok(Fate::Nothing);
    };
    if pass.stopped {
        return Ok(Fate::LeftOut);
    }
    let Ok(header) = jpeg::read_header(&p.jpeg) else {
        return Ok(Fate::LeftOut);
    };
    // Its decode, then its averaged copy beside the decoded pixels, in the page's room (§8).
    let (nx, ny) = (
        u64::try_from(r - l).unwrap_or(u64::MAX),
        u64::try_from(b - t).unwrap_or(u64::MAX),
    );
    let (sw, sh) = (u64::from(header.width), u64::from(header.height));
    let (mw, mh) = (nx.min(sw), ny.min(sh));
    let copy = mw.saturating_mul(mh).saturating_mul(3);
    let room = header
        .working_bytes()
        .max(header.output_bytes().saturating_add(copy));
    if room > ROOM_BYTES {
        return Ok(Fate::LeftOut);
    }
    // Charged once decoded, as the writer adds a mark's charge only when it is built.
    let cost = Cost::plain(pixels(Some(on)).saturating_add(sw.saturating_mul(sh)));
    let Some(totals) = pass.check(cost) else {
        return Ok(Fate::LeftOut);
    };
    let Ok(rgb) = jpeg::decode(&p.jpeg, &header) else {
        return Ok(Fate::LeftOut);
    };
    pass.charge(totals);
    // An axis it shrinks along is averaged; one it is enlarged along keeps its samples, picked
    // nearest below (the two commute: a pick takes whole rows or columns).
    let (mw32, mh32) = (
        u32::try_from(mw).map_err(|_| MarkError::Bug("a picture side past 20,000"))?,
        u32::try_from(mh).map_err(|_| MarkError::Bug("a picture side past 20,000"))?,
    );
    let averaged = if (mw, mh) == (sw, sh) {
        rgb
    } else {
        average(&rgb, header.width, header.height, mw32, mh32)?
    };
    let pick = |q: i64, n: u64, from: u64, kept: u64| -> usize {
        let q = u64::try_from(q).unwrap_or(0);
        let i = if kept == n {
            q
        } else {
            // floor((2 q + 1) N / (2 n)), in 128 bits.
            let v = (2 * u128::from(q) + 1) * u128::from(from) / (2 * u128::from(n));
            u64::try_from(v).unwrap_or(u64::MAX).min(from - 1)
        };
        usize::try_from(i).unwrap_or(usize::MAX)
    };
    let row_bytes = mw as usize * 3;
    let [ol, ot, or, ob] = on;
    for y in ot..ob {
        let iy = pick(y - t, ny, sh, mh);
        for x in ol..or {
            let ix = pick(x - l, nx, sw, mw);
            let at = iy.saturating_mul(row_bytes).saturating_add(ix * 3);
            let (Some(src), Some(px)) = (averaged.get(at..at + 3), canvas.pixel(x, y)) else {
                return Err(MarkError::Bug("a picture mark's sample out of its copy"));
            };
            px.copy_from_slice(src);
        }
    }
    Ok(Fate::Drawn)
}

/// The decoded picture averaged by area (§13.7) to `w` × `h`, each no more than its own side.
fn average(rgb: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Result<Vec<u8>, MarkError> {
    let mut scaler = Scaler::new(sw, sh, w, h, Enlarge::Nearest)?;
    let n = (w as usize) * (h as usize) * 3;
    let mut out = Vec::new();
    out.try_reserve_exact(n)
        .map_err(|_| MarkError::Memory("a picture mark's copy could not be reserved"))?;
    for row in rgb.chunks_exact(sw as usize * 3) {
        if scaler.rows_left() == 0 {
            break;
        }
        scaler.push_row(row)?;
        while let Some(done) = scaler.next_row() {
            out.extend_from_slice(done);
        }
    }
    if out.len() != n {
        return Err(MarkError::Bug("a picture mark's average ended short"));
    }
    Ok(out)
}

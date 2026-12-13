//! Which marks are drawn, in page pixels, without any drawing (MDI-FORMAT §13.4 to 13.7; spec 0001
//! §3b "Marks", §8 "Work"): the PDF writer and `render` both decide by these, so a mark comes out
//! drawn, nothing or left out alike in both, except that near the page's cap `render`, charging a
//! pen's pixels 192 in its own time, may leave out a stroke the PDF draws (that time is floored at
//! the page's pixels at 300 dpi, so a lower dpi leaves out no stroke 300 dpi draws). How each draws
//! it is its own (`render` is C4's second renderer: it shares the decision, never the drawing).
//!
//! - A mark's **footprint**: the box of its ink, and the drawn pixels it is charged (each segment's
//!   box cut to the page; a pen's also its two discs' boxes; a note's or a picture's box), with how
//!   many of its segments have a pixel on the page. None on the page draws nothing and is no fault.
//! - A highlighter's colour with a channel other than 0 or 255 is not drawn (`colour`).
//!
//! Every value of the input is checked here: a number that is not finite or not below 2^53 in size
//! makes no box (`None`, the mark's `coordinates`), and integer products are in `i128` or saturate,
//! so nothing wraps or panics.

use super::{Rect, Stroke};

/// A box of page pixels, `[left, top, right, bottom]`, right and bottom out.
pub(crate) type PxBox = [i64; 4];

/// MDI-FORMAT §13.4: the highlighter's rows are rounded at y + 0.5 + e (measured, its reason unknown).
pub(crate) const E: f64 = 0.0064;

/// 2^53: past it a double holds no longer every whole number, and the cast would not be exact.
pub(crate) const EXACT: f64 = 9_007_199_254_740_992.0;

/// ⌊v⌋, or `None` for a value that is not finite or not below 2^53 in size.
pub(crate) fn floor(v: f64) -> Option<i64> {
    if !v.is_finite() || v.abs() >= EXACT {
        return None;
    }
    // In range and whole: the cast is exact.
    Some(v.floor() as i64)
}

/// ⌈v⌉, as [`floor`].
pub(crate) fn ceil(v: f64) -> Option<i64> {
    floor(v).map(|f| {
        if (f as f64) < v {
            f.saturating_add(1)
        } else {
            f
        }
    })
}

/// `b` cut to a page of `width` × `height` pixels: `None` when no pixel of it is on the page.
pub(crate) fn cut(b: PxBox, width: i64, height: i64) -> Option<PxBox> {
    let [l, t, r, bo] = b;
    let (l, t, r, bo) = (l.max(0), t.max(0), r.min(width), bo.min(height));
    (l < r && t < bo).then_some([l, t, r, bo])
}

/// The pixels of a box (0 for none), saturated.
pub(crate) fn pixels(b: Option<PxBox>) -> u64 {
    let Some([l, t, r, bo]) = b else {
        return 0;
    };
    let side = |lo: i64, hi: i64| u64::try_from(i128::from(hi) - i128::from(lo)).unwrap_or(0);
    side(l, r).saturating_mul(side(t, bo))
}

/// The smallest box holding `a` (if any) and `b`.
pub(crate) fn union(a: Option<PxBox>, b: PxBox) -> PxBox {
    let [bl, bt, br, bb] = b;
    match a {
        None => b,
        Some([l, t, r, bo]) => [l.min(bl), t.min(bt), r.max(br), bo.max(bb)],
    }
}

/// The highlighter's tip at a point (§13.4): left, right = ⌊x ∓ w/2 + 0.5⌋, top, bottom =
/// ⌊y ∓ h/2 + 0.5 + e⌋. `None` for a number out of range.
pub(crate) fn tip(p: [f64; 2], w: f64, h: f64) -> Option<PxBox> {
    let [x, y] = p;
    Some([
        floor(x - w / 2.0 + 0.5)?,
        floor(y - h / 2.0 + 0.5 + E)?,
        floor(x + w / 2.0 + 0.5)?,
        floor(y + h / 2.0 + 0.5 + E)?,
    ])
}

/// The box of a pen's segment from `p` to `q` (§13.5: its quadrilateral and its two discs), its
/// half widths `rx`, `ry` pixels across and down, whole pixels outward. One point: `p` = `q`, its
/// disc's box.
pub(crate) fn pen_box(p: [f64; 2], q: [f64; 2], rx: f64, ry: f64) -> Option<PxBox> {
    let ([px, py], [qx, qy]) = (p, q);
    Some([
        floor(px.min(qx) - rx)?,
        floor(py.min(qy) - ry)?,
        ceil(px.max(qx) + rx)?,
        ceil(py.max(qy) + ry)?,
    ])
}

/// A note's box (§13.6): `BoundingRect` (1/1000 inch) × dpi / 1000, every edge ⌊v + 0.5⌋, right and
/// bottom out. `[x, y, right, bottom]` as the XML gives them, below 2^32 in size.
pub(crate) fn note_box(edges: [i64; 4], dpi_x: f64, dpi_y: f64) -> Option<PxBox> {
    let [l, t, r, b] = edges;
    let edge = |v: i64, dpi: f64| floor(v as f64 * dpi / 1000.0 + 0.5);
    Some([
        edge(l, dpi_x)?,
        edge(t, dpi_y)?,
        edge(r, dpi_x)?,
        edge(b, dpi_y)?,
    ])
}

/// The page the marks are on, as the decision needs it: its pixels and its dpi (tags 256, 257,
/// 282, 283).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sheet {
    /// Pixels across and down.
    pub(crate) width: i64,
    pub(crate) height: i64,
    /// Dots per inch across and down.
    pub(crate) dpi_x: f64,
    pub(crate) dpi_y: f64,
}

impl Sheet {
    /// A box of the XML (1/1000 inch) in page pixels, as a note's or a picture's (§13.6, 13.7).
    pub(crate) fn xml_box(&self, r: Rect) -> Option<PxBox> {
        let edges = [i64::from(r.x), i64::from(r.y), r.right(), r.bottom()];
        note_box(edges, self.dpi_x, self.dpi_y)
    }

    /// The highlighter's tip sides in pixels (§13.4): w = max(1, width × dpi_x / 2540), h the same
    /// of the height down.
    pub(crate) fn tip_sides(&self, s: &Stroke) -> (f64, f64) {
        (
            (f64::from(s.width) * self.dpi_x / 2540.0).max(1.0),
            (f64::from(s.height) * self.dpi_y / 2540.0).max(1.0),
        )
    }

    /// The pen's half widths in pixels across and down (§13.5: d = width × dpi / 2540).
    pub(crate) fn pen_radii(&self, s: &Stroke) -> (f64, f64) {
        let d = f64::from(s.width);
        (d * self.dpi_x / 2540.0 / 2.0, d * self.dpi_y / 2540.0 / 2.0)
    }
}

/// The segments of a stroke's points: each two successive points, or the one point with itself.
pub(crate) fn segments(points: &[[f64; 2]]) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
    let one = match points {
        [p] => Some((*p, *p)),
        _ => None,
    };
    one.into_iter()
        .chain(points.windows(2).filter_map(|w| match w {
            [p, q] => Some((*p, *q)),
            _ => None,
        }))
}

/// What a stroke's ink covers, for the decision and its charge (spec 0001 §8, "Work").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Footprint {
    /// The box of all its ink, not cut to the page (`None` only for a stroke of no segment).
    pub(crate) area: Option<PxBox>,
    /// The drawn pixels it is charged.
    pub(crate) cost: u64,
    /// Its segments with a pixel on the page: 0 draws nothing (no fault).
    pub(crate) kept: u64,
}

/// A highlighter's footprint (§13.4): each segment's box (its two tips'), cut to the page. `None`:
/// a number out of range (`coordinates`).
pub(crate) fn highlighter(s: &Stroke, sheet: &Sheet) -> Option<Footprint> {
    let (w, h) = sheet.tip_sides(s);
    let mut f = Footprint {
        area: None,
        cost: 0,
        kept: 0,
    };
    for (p, q) in segments(&s.points) {
        let whole = union(Some(tip(p, w, h)?), tip(q, w, h)?);
        f.area = Some(union(f.area, whole));
        if let Some(on) = cut(whole, sheet.width, sheet.height) {
            f.cost = f.cost.saturating_add(pixels(Some(on)));
            f.kept = f.kept.saturating_add(1);
        }
    }
    Some(f)
}

/// A pen's points moved by (0.5, 0.5) pixel (§13.5).
pub(crate) fn pen_moved([x, y]: [f64; 2]) -> [f64; 2] {
    [x + 0.5, y + 0.5]
}

/// A pen's footprint (§13.5): each segment's box, and, when the stroke has two points or more, its
/// two discs' boxes, cut to the page. `None`: a number out of range (`coordinates`).
pub(crate) fn pen(s: &Stroke, sheet: &Sheet) -> Option<Footprint> {
    let (rx, ry) = sheet.pen_radii(s);
    let (w, h) = (sheet.width, sheet.height);
    let single = s.points.len() == 1;
    let mut f = Footprint {
        area: None,
        cost: 0,
        kept: 0,
    };
    for (p, q) in segments(&s.points) {
        let (p, q) = (pen_moved(p), pen_moved(q));
        let whole = pen_box(p, q, rx, ry)?;
        let (dp, dq) = (pen_box(p, p, rx, ry)?, pen_box(q, q, rx, ry)?);
        f.area = Some(union(f.area, whole));
        let Some(on) = cut(whole, w, h) else {
            continue;
        };
        f.kept = f.kept.saturating_add(1);
        f.cost = f.cost.saturating_add(pixels(Some(on)));
        if !single {
            f.cost = f
                .cost
                .saturating_add(pixels(cut(dp, w, h)))
                .saturating_add(pixels(cut(dq, w, h)));
        }
    }
    Some(f)
}

/// Whether a highlighter of `colour` (a COLORREF) is drawn: each channel 0 or 255 (Multiply is AND
/// then), else it is left out (`colour`).
pub(crate) fn highlighter_colour_drawn(colour: u32) -> bool {
    let [r, g, b, _] = colour.to_le_bytes();
    [r, g, b].iter().all(|&c| c == 0 || c == u8::MAX)
}

//! A shape cut to a box edge by edge (spec 0001 §8 "Clip masks": in `render` a clip rectangle is no
//! mask; a drawing not wholly inside it is flattened and cut to it before it is filled).
//!
//! The path, in device pixels, is taken to output pixels by the page's matrix, its curves cut into
//! lines (Wang's bound, at most [`MAX_CURVE_LINES`] a curve), and each figure cut against the box's
//! four sides in turn (Sutherland–Hodgman), streamed: no figure is held whole, only the result. A
//! figure cut against a convex box keeps its winding at every point inside the box, so a fill of
//! the result by either rule is the fill of the path inside the box.

use tiny_skia::{Path, PathBuilder, PathSegment, Point};

use super::charge::Edges;

/// The most lines one curve is cut into.
pub const MAX_CURVE_LINES: u64 = 1024;
/// The largest distance, in output pixels, between a curve and its lines *(Claude's call: a
/// sixteenth of a pixel is under what anti-aliasing shows)*.
const TOLERANCE: f64 = 1.0 / 16.0;
/// The most points of one cut shape *(Claude's call)*: 16 Mi points are 144 MiB in tiny-skia's path
/// (8 bytes a point, 1 a verb), inside the page's working memory (§8, 1024 MiB).
pub const MAX_CUT_POINTS: u64 = 1 << 24;

/// The shape's cut has more points than [`MAX_CUT_POINTS`]: `too-large`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooMany;

/// An affine map, PDF's order: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine(pub [f64; 6]);

impl Affine {
    /// `p` mapped.
    #[must_use]
    pub fn apply(&self, p: Point) -> [f64; 2] {
        let [a, b, c, d, e, f] = self.0;
        let (x, y) = (f64::from(p.x), f64::from(p.y));
        [a * x + c * y + e, b * x + d * y + f]
    }
}

/// Lines a curve of control points `ctrl` (output pixels, the start first) is cut into: Wang's
/// formula, `ceil(sqrt(n (n − 1) / 8 × M / tolerance))` for degree n and M the largest second
/// difference; at least 1, at most [`MAX_CURVE_LINES`]; a curve that is not a number takes the most.
#[must_use]
pub fn curve_lines(ctrl: &[[f64; 2]]) -> u64 {
    // `f64::max` drops a NaN, so a point that is not a number is caught here, not by the sum.
    if ctrl.iter().flatten().any(|v| !v.is_finite()) {
        return MAX_CURVE_LINES;
    }
    let degree = ctrl.len().saturating_sub(1) as f64;
    let mut m: f64 = 0.0;
    for w in ctrl.windows(3) {
        if let [p, q, r] = w {
            let dx = p[0] - 2.0 * q[0] + r[0];
            let dy = p[1] - 2.0 * q[1] + r[1];
            m = m.max(dx.hypot(dy));
        }
    }
    let n = (degree * (degree - 1.0) / 8.0 * m / TOLERANCE)
        .sqrt()
        .ceil();
    if n.is_nan() {
        return MAX_CURVE_LINES;
    }
    // A float to an integer saturates: a curve past the bound takes the most.
    (n as u64).clamp(1, MAX_CURVE_LINES)
}

/// Points walked to cut `path` under `map` (spec 0001 §8: a curve's points as stored, or the lines
/// made when they are more).
#[must_use]
pub fn walked(path: &Path, map: Affine) -> u64 {
    let mut n: u64 = 0;
    let mut last = [0.0, 0.0];
    for seg in path.segments() {
        let more = match seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => {
                last = map.apply(p);
                1
            }
            PathSegment::QuadTo(c, p) => {
                let pts = [last, map.apply(c), map.apply(p)];
                last = map.apply(p);
                curve_lines(&pts).max(2)
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let pts = [last, map.apply(c1), map.apply(c2), map.apply(p)];
                last = map.apply(p);
                curve_lines(&pts).max(3)
            }
            PathSegment::Close => 0,
        };
        n = n.saturating_add(more);
    }
    n
}

/// The length of `lo ..= hi` (either order) within `0 ..= side`; the whole side when either end is
/// not a number (more, never less).
fn within(a: f64, b: f64, side: u32) -> f64 {
    let side = f64::from(side);
    if !(a.is_finite() && b.is_finite()) {
        return side;
    }
    (a.max(b).min(side) - a.min(b).max(0.0)).max(0.0)
}

/// Each piece of `path` under `map` as tiny-skia's scan converter meets it, in order, to `f`: its
/// points (2 for a line, a figure's closing line included; a curve's control polygon, 3 or 4) and
/// the lines it is cut into (1 a line; a curve's [`curve_lines`]).
pub fn pieces(path: &Path, map: Affine, mut f: impl FnMut(&[[f64; 2]], u64)) {
    let (mut last, mut start, mut figure) = ([0.0, 0.0], [0.0, 0.0], false);
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                // The figure before is closed by a line back to its start.
                if figure {
                    f(&[last, start], 1);
                }
                figure = true;
                last = map.apply(p);
                start = last;
            }
            PathSegment::LineTo(p) => {
                let p = map.apply(p);
                f(&[last, p], 1);
                last = p;
            }
            PathSegment::QuadTo(c, p) => {
                let pts = [last, map.apply(c), map.apply(p)];
                f(&pts, curve_lines(&pts));
                last = pts[2];
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let pts = [last, map.apply(c1), map.apply(c2), map.apply(p)];
                f(&pts, curve_lines(&pts));
                last = pts[3];
            }
            PathSegment::Close => {}
        }
    }
    if figure {
        f(&[last, start], 1);
    }
}

/// `path`'s edges under `map` as tiny-skia's scan converter meets them on an output of `width` x
/// `height` (spec 0001 §8, the scan of a fill): its lines (a curve's as [`curve_lines`] cuts it,
/// each figure's closing line counted), the rows each spans within the output plus one, and the
/// columns. A curve's rows and columns are its control polygon's, which bound the curve's.
#[must_use]
pub fn edges(path: &Path, map: Affine, width: u32, height: u32) -> Edges {
    let (mut lines, mut rows, mut across) = (0u64, 0.0f64, 0.0f64);
    pieces(path, map, |pts, n| {
        for w in pts.windows(2) {
            if let [a, b] = w {
                rows += within(a[1], b[1], height);
                across += within(a[0], b[0], width);
            }
        }
        lines = lines.saturating_add(n);
    });
    // Each within the output's side, a line at most 2^20 of them: far inside u64 and exact enough.
    Edges {
        lines,
        rows: (rows.ceil() as u64).saturating_add(lines),
        across: across.ceil() as u64,
    }
}

/// One side of the box: which coordinate, the value, and whether inside is above it.
#[derive(Debug, Clone, Copy)]
struct Side {
    /// 0 for x, 1 for y.
    axis: usize,
    at: f64,
    /// Inside is `>= at` (true) or `<= at`.
    above: bool,
}

impl Side {
    fn coord(&self, p: [f64; 2]) -> f64 {
        if self.axis == 0 { p[0] } else { p[1] }
    }

    fn inside(&self, p: [f64; 2]) -> bool {
        let v = self.coord(p);
        if self.above {
            v >= self.at
        } else {
            v <= self.at
        }
    }

    /// Where `a`–`b` crosses the side; the two are on its two sides, so the line is not along it.
    fn cross(&self, a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
        let (va, vb) = (self.coord(a), self.coord(b));
        let t = (self.at - va) / (vb - va);
        if self.axis == 0 {
            [self.at, a[1] + t * (b[1] - a[1])]
        } else {
            [a[0] + t * (b[0] - a[0]), self.at]
        }
    }
}

/// A side's state in the figure being cut.
#[derive(Debug, Clone, Copy, Default)]
struct Stage {
    first: Option<[f64; 2]>,
    prev: Option<[f64; 2]>,
}

/// The streamed cut: four stages, then the path.
struct Cutter {
    sides: [Side; 4],
    stages: [Stage; 4],
    out: PathBuilder,
    open: bool,
    points: u64,
}

impl Cutter {
    fn emit(&mut self, k: usize, p: [f64; 2]) {
        let Some(side) = self.sides.get(k).copied() else {
            self.sink(p);
            return;
        };
        let Some(stage) = self.stages.get_mut(k) else {
            return;
        };
        let prev = stage.prev.replace(p);
        if stage.first.is_none() {
            stage.first = Some(p);
        }
        if let Some(a) = prev {
            self.edge(k, side, a, p);
        }
    }

    /// The edge `a`–`b` through side `k`: what of it is inside goes on to the next.
    fn edge(&mut self, k: usize, side: Side, a: [f64; 2], b: [f64; 2]) {
        match (side.inside(a), side.inside(b)) {
            (true, true) => self.emit(k + 1, b),
            (true, false) => self.emit(k + 1, side.cross(a, b)),
            (false, true) => {
                self.emit(k + 1, side.cross(a, b));
                self.emit(k + 1, b);
            }
            (false, false) => {}
        }
    }

    /// Ends the figure at stage `k`: its closing edge, then the next stage's end.
    fn close(&mut self, k: usize) {
        let Some(side) = self.sides.get(k).copied() else {
            if self.open {
                self.out.close();
                self.open = false;
            }
            return;
        };
        let Some(stage) = self.stages.get_mut(k) else {
            return;
        };
        let taken = std::mem::take(stage);
        if let (Some(first), Some(last)) = (taken.first, taken.prev) {
            self.edge(k, side, last, first);
        }
        self.close(k + 1);
    }

    fn sink(&mut self, p: [f64; 2]) {
        self.points = self.points.saturating_add(1);
        if self.points > MAX_CUT_POINTS {
            return;
        }
        // Inside the box: within its sides, which the caller keeps to f32's range.
        let (x, y) = (p[0] as f32, p[1] as f32);
        if self.open {
            self.out.line_to(x, y);
        } else {
            self.out.move_to(x, y);
            self.open = true;
        }
    }
}

/// `path` (device pixels) under `map`, cut to `area` (`[left, top, right, bottom]`, output pixels),
/// in output pixels; `Ok(None)` when nothing of it is left. `area` is the caller's, kept to a few
/// times the page; the points walked are [`walked`]'s, charged by the caller first.
///
/// # Errors
///
/// [`TooMany`] past [`MAX_CUT_POINTS`].
pub fn cut(path: &Path, map: Affine, area: [f64; 4]) -> Result<Option<Path>, TooMany> {
    let [l, t, r, b] = area;
    let mut c = Cutter {
        sides: [
            Side {
                axis: 0,
                at: l,
                above: true,
            },
            Side {
                axis: 0,
                at: r,
                above: false,
            },
            Side {
                axis: 1,
                at: t,
                above: true,
            },
            Side {
                axis: 1,
                at: b,
                above: false,
            },
        ],
        stages: [Stage::default(); 4],
        out: PathBuilder::new(),
        open: false,
        points: 0,
    };
    let mut last = [0.0, 0.0];
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                c.close(0);
                last = map.apply(p);
                c.emit(0, last);
            }
            PathSegment::LineTo(p) => {
                last = map.apply(p);
                c.emit(0, last);
            }
            PathSegment::QuadTo(p1, p) => {
                let pts = [last, map.apply(p1), map.apply(p)];
                curve(&mut c, &pts, |s| {
                    let u = 1.0 - s;
                    let w = [u * u, 2.0 * u * s, s * s];
                    mix(&pts, &w)
                });
                last = map.apply(p);
            }
            PathSegment::CubicTo(p1, p2, p) => {
                let pts = [last, map.apply(p1), map.apply(p2), map.apply(p)];
                curve(&mut c, &pts, |s| {
                    let u = 1.0 - s;
                    let w = [u * u * u, 3.0 * u * u * s, 3.0 * u * s * s, s * s * s];
                    mix(&pts, &w)
                });
                last = map.apply(p);
            }
            PathSegment::Close => c.close(0),
        }
        if c.points > MAX_CUT_POINTS {
            return Err(TooMany);
        }
    }
    c.close(0);
    if c.points > MAX_CUT_POINTS {
        return Err(TooMany);
    }
    Ok(c.out.finish())
}

/// The curve of control points `pts` into its lines: the points at i / n for i in 1 ..= n, the last
/// the curve's end itself.
fn curve(c: &mut Cutter, pts: &[[f64; 2]], at: impl Fn(f64) -> [f64; 2]) {
    let n = curve_lines(pts);
    for i in 1..n {
        // Both under 2^10: exact.
        c.emit(0, at(i as f64 / n as f64));
    }
    if let Some(&end) = pts.last() {
        c.emit(0, end);
    }
}

/// The sum of `pts` weighted by `w`.
fn mix(pts: &[[f64; 2]], w: &[f64]) -> [f64; 2] {
    pts.iter()
        .zip(w)
        .fold([0.0, 0.0], |[x, y], (p, w)| [x + w * p[0], y + w * p[1]])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;

    const ID: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn poly(pts: &[(f32, f32)]) -> Path {
        let mut b = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i == 0 {
                b.move_to(x, y)
            } else {
                b.line_to(x, y)
            }
        }
        b.close();
        b.finish().unwrap()
    }

    fn points(p: &Path) -> Vec<(f32, f32)> {
        p.points().iter().map(|p| (p.x, p.y)).collect()
    }

    #[test]
    fn a_box_inside_comes_out_as_it_is() {
        let p = poly(&[(1.0, 1.0), (5.0, 1.0), (5.0, 5.0), (1.0, 5.0)]);
        let c = cut(&p, ID, [0.0, 0.0, 10.0, 10.0]).unwrap().unwrap();
        let mut got = points(&c);
        got.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(got, vec![(1.0, 1.0), (1.0, 5.0), (5.0, 1.0), (5.0, 5.0)]);
    }

    #[test]
    fn a_box_across_a_corner_is_cut_to_the_overlap() {
        let p = poly(&[(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0)]);
        let c = cut(&p, ID, [0.0, 0.0, 10.0, 10.0]).unwrap().unwrap();
        let b = c.bounds();
        assert_eq!(
            (b.left(), b.top(), b.right(), b.bottom()),
            (0.0, 0.0, 5.0, 5.0)
        );
    }

    #[test]
    fn a_shape_outside_leaves_nothing() {
        let p = poly(&[(20.0, 20.0), (30.0, 20.0), (30.0, 30.0)]);
        assert!(cut(&p, ID, [0.0, 0.0, 10.0, 10.0]).unwrap().is_none());
    }

    #[test]
    fn the_map_is_applied_before_the_cut() {
        let p = poly(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        let map = Affine([2.0, 0.0, 0.0, 3.0, 1.0, 1.0]);
        let c = cut(&p, map, [0.0, 0.0, 100.0, 100.0]).unwrap().unwrap();
        let b = c.bounds();
        assert_eq!(
            (b.left(), b.top(), b.right(), b.bottom()),
            (1.0, 1.0, 21.0, 31.0)
        );
    }

    #[test]
    fn a_curve_is_cut_into_lines_by_wang_s_bound_up_to_1024() {
        // A straight curve: one line.
        assert_eq!(
            curve_lines(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]]),
            1
        );
        // M = 200: sqrt(0.75 × 200 × 16) = 48.99 → 49.
        assert_eq!(
            curve_lines(&[[0.0, 0.0], [0.0, 100.0], [0.0, 0.0], [0.0, 0.0]]),
            49
        );
        assert_eq!(
            curve_lines(&[[0.0, 0.0], [0.0, 1e12], [0.0, 0.0], [0.0, 0.0]]),
            1024
        );
        assert_eq!(
            curve_lines(&[[0.0, 0.0], [f64::NAN, 0.0], [0.0, 0.0]]),
            1024
        );
        assert_eq!(
            curve_lines(&[[0.0, 0.0], [f64::INFINITY, 0.0], [0.0, 0.0]]),
            1024
        );
    }

    #[test]
    fn a_cut_curve_ends_on_its_end_and_stays_near_it() {
        let mut b = PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.cubic_to(0.0, 50.0, 100.0, 50.0, 100.0, 0.0);
        b.close();
        let p = b.finish().unwrap();
        let c = cut(&p, ID, [-1.0, -1.0, 200.0, 200.0]).unwrap().unwrap();
        assert!(c.points().iter().any(|q| (q.x, q.y) == (100.0, 0.0)));
        // The curve's top is 37.5 at t = 1/2.
        let top = c.bounds().bottom();
        assert!((top - 37.5).abs() < 1.0 / 16.0, "{top}");
        assert_eq!(
            walked(&p, ID),
            1 + curve_lines(&[[0.0, 0.0], [0.0, 50.0], [100.0, 50.0], [100.0, 0.0]])
        );
    }

    #[test]
    fn winding_is_kept_by_both_rules() {
        // Two squares, one inside the other, the same way round: non-zero fills both as one,
        // even-odd leaves the hole. Cut across both, the counts of figures and points are kept.
        let mut b = PathBuilder::new();
        for (lo, hi) in [(0.0, 10.0), (3.0, 7.0)] {
            b.move_to(lo, lo);
            b.line_to(hi, lo);
            b.line_to(hi, hi);
            b.line_to(lo, hi);
            b.close();
        }
        let p = b.finish().unwrap();
        let c = cut(&p, ID, [5.0, -1.0, 20.0, 20.0]).unwrap().unwrap();
        let figures = c
            .segments()
            .filter(|s| matches!(s, PathSegment::MoveTo(_)))
            .count();
        assert_eq!(figures, 2);
        let b = c.bounds();
        assert_eq!((b.left(), b.right()), (5.0, 10.0));
    }

    #[test]
    fn hostile_numbers_do_not_panic() {
        let p = poly(&[(0.0, 0.0), (1e6, 0.0), (1e6, 1e6)]);
        for map in [
            Affine([f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]),
            Affine([1e300, 0.0, 0.0, 1e300, 0.0, 0.0]),
            Affine([f64::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0]),
        ] {
            let _ = cut(&p, map, [0.0, 0.0, 10.0, 10.0]);
            let _ = walked(&p, map);
        }
        let _ = cut(&p, ID, [f64::NAN, 0.0, 10.0, 10.0]);
        let _ = cut(&p, ID, [10.0, 10.0, 0.0, 0.0]);
    }
}

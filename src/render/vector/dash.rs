//! The dasher of `render` (spec 0001 §8 "Dashes", mdi-65 D2): a list's path and its dash array, in
//! device pixels, into the "on" runs, each a polyline handed on to be stroked.
//!
//! Each straight piece is cut to a box (the drawing's box grown by what a stroke reaches past its
//! line, device pixels) before it is dashed; the pattern goes on over the length cut off (modulo
//! its cycle, in f64). A curve is first cut into lines, at most [`MAX_CURVE_LINES`]. The pattern
//! starts afresh at each figure (a move, or the figure after a close), as PDF's does; inside a
//! figure it is carried over the corners, so a corner inside a dash keeps its join. An odd array
//! goes round twice, on and off swapped, as PDF's does. Entries are charged before they are made:
//! `(length / period + 1) × entries` for each piece's part inside the box.

use super::super::cut::{Affine, curve_lines};
use super::{BROKEN, VectorError};
use crate::draw::{self, Segment};

/// The most lines one curve is cut into before it is dashed (spec 0001 §8).
pub const MAX_CURVE_LINES: u64 = 256;

/// A dash array, checked: device pixels, each finite and not negative, the period over 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    entries: Vec<f64>,
    period: f64,
    cycle: f64,
}

impl Pattern {
    /// The pattern of `entries`; `None` for an empty array, an entry not finite or negative, or a
    /// period not over 0 (none of which the list makes).
    #[must_use]
    pub fn new(entries: &[f32]) -> Option<Pattern> {
        let entries: Vec<f64> = entries.iter().map(|&v| f64::from(v)).collect();
        if entries.is_empty() || entries.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return None;
        }
        let period: f64 = entries.iter().sum();
        if !(period > 0.0 && period.is_finite()) {
            return None;
        }
        let cycle = if entries.len() % 2 == 1 {
            2.0 * period
        } else {
            period
        };
        Some(Pattern {
            entries,
            period,
            cycle,
        })
    }

    /// The sum of the entries, device pixels.
    #[must_use]
    pub fn period(&self) -> f64 {
        self.period
    }
}

/// Where the runs go.
pub(super) trait Runs {
    /// `entries` dash entries are about to be made.
    fn charge(&mut self, entries: u64) -> Result<(), VectorError>;
    /// An "on" run: two or more points (two equal ones for a dash of length 0).
    fn run(&mut self, points: &[[f64; 2]]) -> Result<(), VectorError>;
}

/// Where in the pattern the walk is.
struct Phase<'p> {
    pattern: &'p Pattern,
    /// Entries passed since the figure began, modulo twice their count: even is "on".
    step: usize,
    /// What is left of the current entry.
    left: f64,
}

impl<'p> Phase<'p> {
    fn start(pattern: &'p Pattern) -> Phase<'p> {
        Phase {
            pattern,
            step: 0,
            left: pattern.entries.first().copied().unwrap_or(0.0),
        }
    }

    fn on(&self) -> bool {
        self.step.is_multiple_of(2)
    }

    fn next(&mut self) {
        let n = self.pattern.entries.len();
        self.step = (self.step + 1) % (2 * n);
        self.left = self
            .pattern
            .entries
            .get(self.step % n)
            .copied()
            .unwrap_or(0.0);
    }

    /// The pattern moved on by `length` drawn nowhere.
    fn skip(&mut self, length: f64) {
        let mut s = length % self.pattern.cycle;
        // One cycle is at most twice the entries; a step more for rounding.
        for _ in 0..=2 * self.pattern.entries.len() + 1 {
            if s < self.left {
                self.left -= s;
                return;
            }
            s -= self.left;
            self.next();
        }
    }
}

/// The dasher of one path.
struct Dasher<'p, 'r, R: Runs> {
    phase: Phase<'p>,
    /// Device box: `[left, top, right, bottom]`.
    area: [f64; 4],
    run: Vec<[f64; 2]>,
    out: &'r mut R,
}

impl<R: Runs> Dasher<'_, '_, R> {
    fn end(&mut self) -> Result<(), VectorError> {
        if self.run.len() >= 2 {
            self.out.run(&self.run)?;
        }
        self.run.clear();
        Ok(())
    }

    fn restart(&mut self) -> Result<(), VectorError> {
        self.end()?;
        self.phase = Phase::start(self.phase.pattern);
        Ok(())
    }

    /// The straight piece from `a` to `b`.
    fn line(&mut self, a: [f64; 2], b: [f64; 2]) -> Result<(), VectorError> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if !length.is_finite() {
            return Err(BROKEN);
        }
        if length == 0.0 {
            return Ok(());
        }
        // Each line walked, a curve's as it is cut, is a point (§8, mdi-65 review B3); one outside
        // the box also steps the phase past it, at most twice the entries and two more.
        let entries = self.phase.pattern.entries.len() as u64;
        self.out.charge(crate::render::charge::POINT)?;
        let Some((t0, t1)) = clip(a, b, self.area) else {
            self.out
                .charge(entries.saturating_mul(2).saturating_add(2))?;
            self.end()?;
            self.phase.skip(length);
            return Ok(());
        };
        if t0 > 0.0 {
            self.end()?;
            self.phase.skip(t0 * length);
        }
        let seen = (t1 - t0) * length;
        let per = (seen / self.phase.pattern.period).floor() as u64;
        self.out
            .charge(per.saturating_add(1).saturating_mul(entries))?;
        let at = |pos: f64| {
            let t = t0 + pos / length;
            [a[0] + dx * t, a[1] + dy * t]
        };
        // What t's rounding leaves of a dash at the box's edge is no dash: a part of the line under
        // 1e-12 of its length (2e-6 px at 2e6 px) is taken as its end.
        let eps = length * 1e-12;
        let mut pos = 0.0;
        loop {
            let take = self.phase.left.min(seen - pos);
            if self.phase.on() {
                if self.run.is_empty() {
                    self.run.push(at(pos));
                }
                self.run.push(at(pos + take));
            }
            pos += take;
            self.phase.left -= take;
            if self.phase.left <= eps {
                if self.phase.on() {
                    self.end()?;
                }
                self.phase.next();
            } else {
                break;
            }
            if pos >= seen - eps {
                break;
            }
        }
        if t1 < 1.0 {
            self.end()?;
            self.phase.skip((1.0 - t1) * length);
        }
        Ok(())
    }
}

/// The part `[t0, t1]` of the line from `a` to `b` inside `area` (Liang–Barsky); `None` when
/// nothing of it is.
fn clip(a: [f64; 2], b: [f64; 2], area: [f64; 4]) -> Option<(f64, f64)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-dx, a[0] - area[0]),
        (dx, area[2] - a[0]),
        (-dy, a[1] - area[1]),
        (dy, area[3] - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    (t0 < t1).then_some((t0, t1))
}

fn point(p: &draw::Pt) -> [f64; 2] {
    [f64::from(p.x), f64::from(p.y)]
}

/// `path` (device pixels) dashed by `pattern` inside `area` (device pixels), its runs to `out`;
/// `map` (device to output pixels) sets how finely a curve is cut.
///
/// # Errors
///
/// What `out` returns; [`VectorError::Bug`] for a length that is not a number.
pub(super) fn dash<R: Runs>(
    path: &draw::Path,
    pattern: &Pattern,
    area: [f64; 4],
    map: Affine,
    out: &mut R,
) -> Result<(), VectorError> {
    let mut d = Dasher {
        phase: Phase::start(pattern),
        area,
        run: Vec::new(),
        out,
    };
    let (mut current, mut start) = ([0.0; 2], [0.0; 2]);
    let mut closed = false;
    for segment in &path.0 {
        match segment {
            Segment::MoveTo(p) => {
                d.restart()?;
                current = point(p);
                start = current;
                closed = false;
                continue;
            }
            _ if closed => {
                // A line after a close is a new figure from the figure's start (PDF's rule).
                d.restart()?;
                closed = false;
            }
            _ => {}
        }
        match segment {
            Segment::LineTo(p) => {
                let p = point(p);
                d.line(current, p)?;
                current = p;
            }
            Segment::CubicTo(c1, c2, p) => {
                let ctrl = [current, point(c1), point(c2), point(p)];
                let on_page = ctrl.map(|q| {
                    let [a, b, c, dd, e, f] = map.0;
                    [a * q[0] + c * q[1] + e, b * q[0] + dd * q[1] + f]
                });
                let n = curve_lines(&on_page).min(MAX_CURVE_LINES);
                let mut last = current;
                for i in 1..=n {
                    // Both under 2^9: exact.
                    let s = i as f64 / n as f64;
                    let u = 1.0 - s;
                    let w = [u * u * u, 3.0 * u * u * s, 3.0 * u * s * s, s * s * s];
                    let q = if i == n {
                        ctrl[3]
                    } else {
                        [
                            w.iter().zip(&ctrl).map(|(w, c)| w * c[0]).sum(),
                            w.iter().zip(&ctrl).map(|(w, c)| w * c[1]).sum(),
                        ]
                    };
                    d.line(last, q)?;
                    last = q;
                }
                current = ctrl[3];
            }
            Segment::Close => {
                d.line(current, start)?;
                d.end()?;
                current = start;
                closed = true;
            }
            Segment::MoveTo(_) => {}
        }
    }
    d.end()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;
    use crate::draw::{Path, Pt};

    #[derive(Default)]
    struct Collect {
        charged: u64,
        runs: Vec<Vec<[f64; 2]>>,
    }

    impl Runs for Collect {
        fn charge(&mut self, entries: u64) -> Result<(), VectorError> {
            self.charged += entries;
            Ok(())
        }
        fn run(&mut self, points: &[[f64; 2]]) -> Result<(), VectorError> {
            self.runs.push(points.to_vec());
            Ok(())
        }
    }

    const ID: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    const BIG: [f64; 4] = [-1e9, -1e9, 1e9, 1e9];

    fn line(points: &[(f32, f32)]) -> Path {
        let mut v = Vec::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            let p = Pt { x, y };
            v.push(if i == 0 {
                Segment::MoveTo(p)
            } else {
                Segment::LineTo(p)
            });
        }
        Path(v)
    }

    fn runs(path: &Path, entries: &[f32], area: [f64; 4]) -> Collect {
        let mut c = Collect::default();
        dash(path, &Pattern::new(entries).unwrap(), area, ID, &mut c).unwrap();
        c
    }

    #[test]
    fn a_line_is_cut_into_its_on_runs() {
        let c = runs(&line(&[(0.0, 0.0), (25.0, 0.0)]), &[6.0, 4.0], BIG);
        let want: Vec<Vec<[f64; 2]>> = vec![
            vec![[0.0, 0.0], [6.0, 0.0]],
            vec![[10.0, 0.0], [16.0, 0.0]],
            vec![[20.0, 0.0], [25.0, 0.0]],
        ];
        assert_eq!(c.runs, want);
        // 16 for the line, and 25 / 10 + 1 = 3 periods of 2 entries.
        assert_eq!(c.charged, 16 + 6);
    }

    #[test]
    fn a_corner_inside_a_dash_keeps_the_run_whole() {
        let c = runs(
            &line(&[(0.0, 0.0), (4.0, 0.0), (4.0, 10.0)]),
            &[6.0, 4.0],
            BIG,
        );
        assert_eq!(c.runs[0], vec![[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]]);
        assert_eq!(c.runs[1], vec![[4.0, 6.0], [4.0, 10.0]]);
    }

    #[test]
    fn an_odd_array_goes_round_twice_on_and_off_swapped() {
        let c = runs(&line(&[(0.0, 0.0), (12.0, 0.0)]), &[2.0], BIG);
        let starts: Vec<f64> = c.runs.iter().map(|r| r[0][0]).collect();
        assert_eq!(starts, vec![0.0, 4.0, 8.0]);
    }

    #[test]
    fn the_pattern_restarts_at_each_figure() {
        let mut p = line(&[(0.0, 0.0), (7.0, 0.0)]);
        p.0.push(Segment::MoveTo(Pt { x: 0.0, y: 5.0 }));
        p.0.push(Segment::LineTo(Pt { x: 7.0, y: 5.0 }));
        let c = runs(&p, &[6.0, 4.0], BIG);
        assert_eq!(c.runs[0], vec![[0.0, 0.0], [6.0, 0.0]]);
        assert_eq!(c.runs[1], vec![[0.0, 5.0], [6.0, 5.0]]);
    }

    #[test]
    fn the_part_cut_off_carries_the_phase_over() {
        // Box from x = 13: on 0..6, off 6..10, on 10..16, off 16..20, on 20..26; the 13 px cut off
        // leave the pattern 3 px into its second "on", so the first run is 13..16.
        let c = runs(
            &line(&[(0.0, 0.0), (25.0, 0.0)]),
            &[6.0, 4.0],
            [13.0, -1.0, 100.0, 1.0],
        );
        assert_eq!(c.runs[0], vec![[13.0, 0.0], [16.0, 0.0]]);
        assert_eq!(c.runs[1], vec![[20.0, 0.0], [25.0, 0.0]]);
        // 16 for the line, and only the 12 px inside: 12 / 10 + 1 = 2 periods.
        assert_eq!(c.charged, 16 + 4);
    }

    #[test]
    fn a_line_past_1e6_pixels_is_dashed_only_inside_its_box() {
        let c = runs(
            &line(&[(-1e6, 0.0), (1e6, 0.0)]),
            &[3.0, 1.0],
            [0.0, -1.0, 8.0, 1.0],
        );
        // f64 at 2e6 px: within 1e-6 px of the exact ends.
        assert_eq!(c.runs.len(), 2, "{:?}", c.runs);
        let want = [[0.0, 3.0], [4.0, 7.0]];
        for (run, [x0, x1]) in c.runs.iter().zip(want) {
            assert_eq!(run.len(), 2);
            assert!(
                (run[0][0] - x0).abs() < 1e-6 && (run[1][0] - x1).abs() < 1e-6,
                "{run:?}"
            );
        }
    }

    #[test]
    fn a_dash_of_length_0_is_a_run_of_one_point_twice() {
        let c = runs(&line(&[(0.0, 0.0), (10.0, 0.0)]), &[0.0, 5.0], BIG);
        assert_eq!(c.runs[0], vec![[0.0, 0.0], [0.0, 0.0]]);
        assert_eq!(c.runs[1], vec![[5.0, 0.0], [5.0, 0.0]]);
    }

    #[test]
    fn a_pattern_of_no_period_or_a_bad_entry_is_none() {
        assert!(Pattern::new(&[]).is_none());
        assert!(Pattern::new(&[0.0, 0.0]).is_none());
        assert!(Pattern::new(&[1.0, -1.0]).is_none());
        assert!(Pattern::new(&[f32::NAN]).is_none());
        assert!(Pattern::new(&[f32::INFINITY]).is_none());
    }
}

//! The geometry of the marks in page pixels (MDI-FORMAT §13.4 to 13.6), without krilla: the convex
//! hull of a highlighter's two rectangles. The boxes, and each box cut to the page with its pixels
//! (what a mark's drawing is charged, spec 0001 §8), are the decision's, shared with `render`
//! ([`crate::marks::area`]).
//!
//! Every value of the input is checked here: a number that is not finite or not below 2^53 in size
//! makes no box (`None`), and integer products are in `i128` or saturate, so nothing wraps or panics.

#[cfg(test)]
use crate::marks::area::{EXACT, ceil, floor, note_box};
pub(crate) use crate::marks::area::{PxBox, cut, pen_box, pixels, tip, union};

/// The corners of a box, clockwise from the top left (y down).
fn corners([l, t, r, b]: PxBox) -> [[i64; 2]; 4] {
    [[l, t], [r, t], [r, b], [l, b]]
}

/// (b − a) × (c − a), in `i128`. A tip's edges are below 2^53 ([`crate::marks::area::floor`]), so the products are below
/// 2^108; saturated all the same, so no box can make it wrap.
fn cross(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i128 {
    let d = |[px, py]: [i64; 2], [qx, qy]: [i64; 2]| {
        [
            i128::from(qx) - i128::from(px),
            i128::from(qy) - i128::from(py),
        ]
    };
    let ([x1, y1], [x2, y2]) = (d(a, b), d(a, c));
    x1.saturating_mul(y2).saturating_sub(y1.saturating_mul(x2))
}

/// One half of Andrew's monotone chain over sorted points: each turn kept strictly one way.
fn chain(points: impl Iterator<Item = [i64; 2]>) -> Vec<[i64; 2]> {
    let mut h: Vec<[i64; 2]> = Vec::with_capacity(8);
    for p in points {
        loop {
            let n = h.len();
            let (Some(&a), Some(&b)) = (
                n.checked_sub(2).and_then(|i| h.get(i)),
                n.checked_sub(1).and_then(|i| h.get(i)),
            ) else {
                break;
            };
            if cross(a, b, p) <= 0 {
                h.pop();
            } else {
                break;
            }
        }
        h.push(p);
    }
    h
}

/// The convex hull of the corners of two boxes (§13.4: of the tips at two successive points), at
/// most 8 vertices, every hull wound the same way, so a nonzero fill of many is their union. Boxes of
/// no area are not given here (a tip is at least 1 pixel a side).
pub(super) fn hull(a: PxBox, b: PxBox) -> Vec<[i64; 2]> {
    let mut points: Vec<[i64; 2]> = corners(a).into_iter().chain(corners(b)).collect();
    points.sort_unstable();
    points.dedup();
    let mut lower = chain(points.iter().copied());
    let mut upper = chain(points.iter().rev().copied());
    // Each half ends where the other starts.
    lower.pop();
    upper.pop();
    lower.append(&mut upper);
    lower
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

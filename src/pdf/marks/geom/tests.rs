//! The marks' geometry in page pixels (MDI-FORMAT §13.4 to 13.6), on made-up points.

use super::*;

#[test]
fn floor_takes_finite_numbers_below_2_pow_53_only() {
    assert_eq!(floor(2.5), Some(2));
    assert_eq!(floor(-2.5), Some(-3));
    assert_eq!(floor(-0.0), Some(0));
    assert_eq!(floor(9_007_199_254_740_991.0), Some(9_007_199_254_740_991));
    for v in [
        EXACT,
        -EXACT,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
    ] {
        assert_eq!(floor(v), None, "{v}");
    }
    assert_eq!(ceil(2.0), Some(2));
    assert_eq!(ceil(2.1), Some(3));
    assert_eq!(ceil(-2.1), Some(-2));
}

#[test]
fn a_box_is_cut_to_the_page_and_counts_its_pixels() {
    assert_eq!(cut([-5, -5, 3, 4], 10, 10), Some([0, 0, 3, 4]));
    assert_eq!(cut([8, 8, 20, 20], 10, 10), Some([8, 8, 10, 10]));
    // Right and bottom are out: a box that ends at 0 or starts at the page's side misses it.
    assert_eq!(cut([-5, 0, 0, 4], 10, 10), None);
    assert_eq!(cut([10, 0, 12, 4], 10, 10), None);
    assert_eq!(cut([3, 3, 3, 9], 10, 10), None);
    assert_eq!(pixels(Some([0, 0, 3, 4])), 12);
    assert_eq!(pixels(None), 0);
    assert_eq!(pixels(Some([5, 5, 1, 9])), 0);
    assert_eq!(
        pixels(Some([i64::MIN, i64::MIN, i64::MAX, i64::MAX])),
        u64::MAX
    );
    assert_eq!(union(None, [1, 2, 3, 4]), [1, 2, 3, 4]);
    assert_eq!(union(Some([1, 2, 3, 4]), [0, 3, 2, 9]), [0, 2, 3, 9]);
}

#[test]
fn a_highlighter_tip_has_whole_pixel_edges_with_e() {
    // w = 1, h = 21 at (10.2, 50.0): left, right = ⌊9.7 + 0.5⌋, ⌊10.7 + 0.5⌋; top, bottom =
    // ⌊39.5 + 0.5 + e⌋, ⌊60.5 + 0.5 + e⌋.
    assert_eq!(tip([10.2, 50.0], 1.0, 21.0), Some([10, 40, 11, 61]));
    // e moves a row edge that sits just under a whole number.
    assert_eq!(tip([0.0, 9.995], 1.0, 1.0), Some([0, 10, 1, 11]));
    assert_eq!(tip([0.0, 9.99], 1.0, 1.0), Some([0, 9, 1, 10]));
    assert_eq!(tip([f64::NAN, 0.0], 1.0, 1.0), None);
}

/// Twice the area of a polygon, by the shoelace formula; its sign is the winding.
fn area2(poly: &[[i64; 2]]) -> i128 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let ([x0, y0], [x1, y1]) = (poly[i], poly[(i + 1) % n]);
            i128::from(x0) * i128::from(y1) - i128::from(x1) * i128::from(y0)
        })
        .sum()
}

#[test]
fn the_hull_of_one_tip_is_its_rectangle() {
    let h = hull([0, 0, 2, 5], [0, 0, 2, 5]);
    assert_eq!(h.len(), 4);
    assert_eq!(area2(&h).abs(), 2 * 10);
}

#[test]
fn the_hull_of_two_tips_is_a_hexagon_wound_like_every_other() {
    // Two 1 x 3 tips, one moved 4 right and 2 down: six corners on the hull.
    let (a, b) = ([0, 0, 1, 3], [4, 2, 5, 5]);
    let h = hull(a, b);
    assert_eq!(h.len(), 6, "{h:?}");
    for c in corners(a).into_iter().chain(corners(b)) {
        // Every corner is on or inside: on the same side of every edge.
        for i in 0..h.len() {
            assert!(cross(h[i], h[(i + 1) % h.len()], c) >= 0, "{c:?}");
        }
    }
    // Area: the two rectangles' 3 + 3, and the band between them.
    assert_eq!(area2(&h), 2 * 17);
    // Moved the other way, the hull winds the same way: their nonzero fill is the union.
    let back = hull([4, 0, 5, 3], [0, 2, 1, 5]);
    assert_eq!(area2(&back).signum(), area2(&h).signum());
    // Collinear tips in a row: a rectangle again.
    let row = hull([0, 0, 1, 3], [6, 0, 7, 3]);
    assert_eq!(row.len(), 4);
    assert_eq!(area2(&row), 2 * 21);
}

#[test]
fn a_hull_of_far_tips_does_not_wrap() {
    let far = 1 << 52;
    let h = hull([-far, -far, 1 - far, 1 - far], [far - 1, far - 1, far, far]);
    assert_eq!(h.len(), 6);
    assert!(area2(&h) > 0);
}

#[test]
fn a_pen_box_holds_both_discs_whole_pixels_outward() {
    assert_eq!(
        pen_box([10.5, 20.5], [30.25, 5.5], 2.0, 3.0),
        Some([8, 2, 33, 24])
    );
    assert_eq!(
        pen_box([1.0, 1.0], [1.0, 1.0], 0.5, 0.5),
        Some([0, 0, 2, 2])
    );
    assert_eq!(pen_box([f64::INFINITY, 0.0], [0.0, 0.0], 1.0, 1.0), None);
}

#[test]
fn a_note_box_is_its_thousandths_of_an_inch_at_the_dpi_rounded() {
    // 300 dpi: 1000 units are 300 px; 1001 is 300.3 -> 300; 1002 is 300.6 -> 301.
    assert_eq!(
        note_box([1000, 1001, 1002, 3000], 300.0, 300.0),
        Some([300, 300, 301, 900])
    );
    // Each axis at its own dpi.
    assert_eq!(
        note_box([1000, 1000, 2000, 2000], 200.0, 400.0),
        Some([200, 400, 400, 800])
    );
    // The largest boxes the reader lets through stay exact.
    let big = i64::from(i32::MAX);
    assert_eq!(
        note_box([big, 0, 2 * big, 0], 2400.0, 2400.0),
        Some([5_153_960_753, 0, 10_307_921_506, 0])
    );
}

//! Coordinates (MDI-FORMAT §3.1 "Coordinates", "Device pixels"; spec 0001 §3d "Numbers"): the world
//! transform, the map mode with its window and viewport, composed in f64 into one matrix from logical
//! units to device pixels, the one check on every number, and the device rounding.

use crate::emf::{Point, Size, XForm};

/// Spec 0001 §3d: every number krilla gets is finite and at most this in size.
pub(crate) const MAX_NUMBER: f64 = 1_000_000.0;
/// Spec 0001 §3d: a number under this in size, and not 0, is written as 0.
pub(crate) const MIN_NUMBER: f64 = 1e-6;

/// An affine map, PDF's order: x' = a x + c y + e, y' = b x + d y + f. GDI's `XForm` is the same
/// six numbers in the same order (m11, m12, m21, m22, dx, dy).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Affine(pub(crate) [f64; 6]);

impl Affine {
    pub(crate) const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub(crate) fn of(x: XForm) -> Affine {
        let m = x.m;
        Affine([
            f64::from(m[0]),
            f64::from(m[1]),
            f64::from(m[2]),
            f64::from(m[3]),
            f64::from(m[4]),
            f64::from(m[5]),
        ])
    }

    /// `self` first, then `next`.
    pub(crate) fn then(self, next: Affine) -> Affine {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = next.0;
        Affine([
            a2 * a1 + c2 * b1,
            b2 * a1 + d2 * b1,
            a2 * c1 + c2 * d1,
            b2 * c1 + d2 * d1,
            a2 * e1 + c2 * f1 + e2,
            b2 * e1 + d2 * f1 + f2,
        ])
    }

    pub(crate) fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// The matrix checked as spec 0001 §3d says: every entry finite and at most 1e6 in size, an
    /// entry under 1e-6 written as 0. `None` when one fails.
    pub(crate) fn checked(self) -> Option<Affine> {
        let mut m = self.0;
        for v in &mut m {
            *v = number(*v)?;
        }
        Some(Affine(m))
    }

    /// Whether the map keeps boxes boxes: no turn and no shear.
    pub(crate) fn is_axis_aligned(self) -> bool {
        self.0[1] == 0.0 && self.0[2] == 0.0
    }

    /// The length of the x unit's image: the "x scale" of MDI-FORMAT §3.2's pen width
    /// *(Claude's call: |m11| when the map is not turned, as on the share, and still a length when
    /// it is)*.
    pub(crate) fn x_scale(self) -> f64 {
        self.0[0].hypot(self.0[1])
    }

    /// The determinant.
    pub(crate) fn determinant(self) -> f64 {
        self.0[0] * self.0[3] - self.0[1] * self.0[2]
    }
}

/// A number as spec 0001 §3d checks it: `None` when it is not finite or over 1e6 in size; 0 when it
/// is under 1e-6 in size; else itself.
pub(crate) fn number(v: f64) -> Option<f64> {
    if !v.is_finite() || v.abs() > MAX_NUMBER {
        None
    } else if v.abs() < MIN_NUMBER {
        Some(0.0)
    } else {
        Some(v)
    }
}

/// A device value as GDI takes it (MDI-FORMAT §3.1 "Device pixels", keyed): to 1/16 px, nearest,
/// ties up; then to the whole pixel, nearest, ties up. The value is finite and in range (checked
/// before), so the result is a whole number that an `i64` and an `f32` hold exactly.
pub(crate) fn snap(v: f64) -> f64 {
    let sixteenths = (v * 16.0 + 0.5).floor() / 16.0;
    (sixteenths + 0.5).floor()
}

/// The map mode and its window and viewport, and the world transform (MDI-FORMAT §3.1): the part
/// of the device context that maps logical units to device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Transforms {
    /// 1 (`MM_TEXT`) or 8 (`MM_ANISOTROPIC`); another mode is not drawn.
    map_mode: u32,
    window_org: (f64, f64),
    window_ext: (f64, f64),
    viewport_org: (f64, f64),
    viewport_ext: (f64, f64),
    world: Affine,
    /// The composed and checked map, `None` when it fails (spec 0001 §3d: the records drawn under it
    /// are unsupported, not the page).
    composed: Option<Affine>,
}

impl Default for Transforms {
    fn default() -> Transforms {
        let mut t = Transforms {
            map_mode: 1,
            window_org: (0.0, 0.0),
            window_ext: (1.0, 1.0),
            viewport_org: (0.0, 0.0),
            viewport_ext: (1.0, 1.0),
            world: Affine::IDENTITY,
            composed: None,
        };
        t.compose();
        t
    }
}

fn pair_of_point(p: Point) -> (f64, f64) {
    (f64::from(p.x), f64::from(p.y))
}

fn pair_of_size(s: Size) -> (f64, f64) {
    (f64::from(s.cx), f64::from(s.cy))
}

impl Transforms {
    /// The map from logical units to device pixels, `None` while it fails the check.
    pub(crate) fn map(&self) -> Option<Affine> {
        self.composed
    }

    /// The map mode in force.
    pub(crate) fn map_mode(&self) -> u32 {
        self.map_mode
    }

    /// `SETMAPMODE`. Mode 1 sets the extents to 1 : 1, as GDI does; mode 8 keeps them. Another mode
    /// is not drawn: the records under it are unsupported until mode 1 or 8 comes *(Claude's call:
    /// MDI-FORMAT §3.1 sees only 1 and 8)*.
    pub(crate) fn set_map_mode(&mut self, mode: u32) {
        self.map_mode = mode;
        if mode == 1 {
            self.window_ext = (1.0, 1.0);
            self.viewport_ext = (1.0, 1.0);
        }
        self.compose();
    }

    /// `SETWINDOWEXTEX`; ignored in mode 1, as GDI does.
    pub(crate) fn set_window_ext(&mut self, s: Size) {
        if self.map_mode != 1 {
            self.window_ext = pair_of_size(s);
            self.compose();
        }
    }

    /// `SETVIEWPORTEXTEX`; ignored in mode 1, as GDI does.
    pub(crate) fn set_viewport_ext(&mut self, s: Size) {
        if self.map_mode != 1 {
            self.viewport_ext = pair_of_size(s);
            self.compose();
        }
    }

    pub(crate) fn set_window_org(&mut self, p: Point) {
        self.window_org = pair_of_point(p);
        self.compose();
    }

    pub(crate) fn set_viewport_org(&mut self, p: Point) {
        self.viewport_org = pair_of_point(p);
        self.compose();
    }

    /// `SETWORLDTRANSFORM`.
    pub(crate) fn set_world(&mut self, x: XForm) {
        self.world = Affine::of(x);
        self.compose();
    }

    /// `MODIFYWORLDTRANSFORM`: 1 identity, 2 the new one first (left multiply), 3 the new one last
    /// (right multiply), 4 set.
    pub(crate) fn modify_world(&mut self, x: XForm, mode: u32) {
        let x = Affine::of(x);
        self.world = match mode {
            1 => Affine::IDENTITY,
            2 => x.then(self.world),
            3 => self.world.then(x),
            _ => x,
        };
        self.compose();
    }

    /// The world transform, then the page transform of the map mode, in f64, checked.
    fn compose(&mut self) {
        let page = match self.map_mode {
            1 => Some(Affine([
                1.0,
                0.0,
                0.0,
                1.0,
                self.viewport_org.0 - self.window_org.0,
                self.viewport_org.1 - self.window_org.1,
            ])),
            8 => {
                let sx = self.viewport_ext.0 / self.window_ext.0;
                let sy = self.viewport_ext.1 / self.window_ext.1;
                Some(Affine([
                    sx,
                    0.0,
                    0.0,
                    sy,
                    self.viewport_org.0 - self.window_org.0 * sx,
                    self.viewport_org.1 - self.window_org.1 * sy,
                ]))
            }
            _ => None,
        };
        self.composed = page.and_then(|p| self.world.then(p).checked());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)] // a test
mod tests {
    use super::*;

    fn xf(m: [f32; 6]) -> XForm {
        XForm { m }
    }

    #[test]
    fn the_start_is_the_identity() {
        assert_eq!(Transforms::default().map(), Some(Affine::IDENTITY));
    }

    #[test]
    fn map_mode_8_scales_by_viewport_over_window_after_the_origins() {
        let mut t = Transforms::default();
        t.set_map_mode(8);
        t.set_window_org(Point { x: 10, y: 20 });
        t.set_window_ext(Size { cx: 100, cy: 200 });
        t.set_viewport_org(Point { x: 5, y: 6 });
        t.set_viewport_ext(Size { cx: 300, cy: 100 });
        let m = t.map().unwrap();
        // (10, 20) is the window's origin: the viewport's.
        assert_eq!(m.apply(10.0, 20.0), (5.0, 6.0));
        assert_eq!(m.apply(110.0, 220.0), (305.0, 106.0));
    }

    #[test]
    fn mode_1_ignores_extents_and_keeps_origins() {
        let mut t = Transforms::default();
        t.set_window_ext(Size { cx: 7, cy: 7 });
        t.set_window_org(Point { x: 3, y: 4 });
        let m = t.map().unwrap();
        assert_eq!(m.apply(3.0, 4.0), (0.0, 0.0));
        assert_eq!(m.apply(4.0, 4.0), (1.0, 0.0));
    }

    #[test]
    fn mode_8_then_1_resets_the_extents() {
        let mut t = Transforms::default();
        t.set_map_mode(8);
        t.set_window_ext(Size { cx: 2, cy: 2 });
        t.set_map_mode(1);
        assert_eq!(t.map(), Some(Affine::IDENTITY));
    }

    #[test]
    fn a_zero_extent_or_another_mode_fails_and_a_later_good_one_is_used() {
        let mut t = Transforms::default();
        t.set_map_mode(8);
        t.set_window_ext(Size { cx: 0, cy: 1 });
        assert_eq!(t.map(), None);
        t.set_window_ext(Size { cx: 1, cy: 1 });
        assert!(t.map().is_some());
        t.set_map_mode(3);
        assert_eq!(t.map(), None);
        t.set_map_mode(1);
        assert!(t.map().is_some());
    }

    #[test]
    fn world_transforms_compose_in_order() {
        let mut t = Transforms::default();
        t.set_world(xf([2.0, 0.0, 0.0, 2.0, 10.0, 0.0]));
        // Left multiply: the new one first.
        t.modify_world(xf([1.0, 0.0, 0.0, 1.0, 1.0, 0.0]), 2);
        assert_eq!(t.map().unwrap().apply(0.0, 0.0), (12.0, 0.0));
        t.set_world(xf([2.0, 0.0, 0.0, 2.0, 10.0, 0.0]));
        // Right multiply: the new one last.
        t.modify_world(xf([1.0, 0.0, 0.0, 1.0, 1.0, 0.0]), 3);
        assert_eq!(t.map().unwrap().apply(0.0, 0.0), (11.0, 0.0));
        t.modify_world(xf([9.0; 6]), 1);
        assert_eq!(t.map(), Some(Affine::IDENTITY));
        t.modify_world(xf([3.0, 0.0, 0.0, 3.0, 0.0, 0.0]), 4);
        assert_eq!(t.map().unwrap().apply(1.0, 1.0), (3.0, 3.0));
    }

    #[test]
    fn the_product_is_checked_not_each_alone() {
        let mut t = Transforms::default();
        t.set_world(xf([1e6, 0.0, 0.0, 1e6, 0.0, 0.0]));
        assert!(t.map().is_some());
        t.set_map_mode(8);
        t.set_window_ext(Size { cx: 1, cy: 1 });
        t.set_viewport_ext(Size { cx: 2, cy: 2 });
        assert_eq!(t.map(), None);
    }

    #[test]
    fn small_entries_are_zero_and_the_determinant_is_kept() {
        let m = Affine([1e-7, 0.0, 0.0, 1.0, 0.0, 0.0]).checked().unwrap();
        assert_eq!(m.0[0], 0.0);
        assert_eq!(m.determinant(), 0.0);
    }

    #[test]
    fn numbers_fail_on_nan_infinity_and_size() {
        assert_eq!(number(f64::NAN), None);
        assert_eq!(number(f64::INFINITY), None);
        assert_eq!(number(1_000_000.5), None);
        assert_eq!(number(-1_000_000.0), Some(-1_000_000.0));
        assert_eq!(number(-5e-7), Some(0.0));
        // review-draw-tests MINOR 5: "under 1e-6" is 0; 1e-6 itself is kept.
        assert_eq!(number(1e-6), Some(1e-6));
        assert_eq!(number(-1e-6), Some(-1e-6));
    }

    #[test]
    fn device_values_go_to_sixteenths_then_whole_pixels_ties_up() {
        assert_eq!(snap(0.5), 1.0);
        assert_eq!(snap(-0.5), 0.0);
        assert_eq!(snap(1.45), 1.0);
        // 1.47 is 23.52 sixteenths: 24, 1.5, then 2. Without the first step it would be 1.
        assert_eq!(snap(1.47), 2.0);
        assert_eq!(snap(2.0), 2.0);
    }
}

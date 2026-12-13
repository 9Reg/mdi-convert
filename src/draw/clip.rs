//! The clip of a vector page (spec 0001 §3d "Clips", §3a's clip row; MDI-FORMAT §3.2 "Clips"): one
//! rectangle, intersected by i64 arithmetic in device pixels, and at most 25 pieces, each one path
//! with its rule, kept as indices into the page's [`Piece`] list. A clip PDF cannot draw (a union, a
//! 26th piece) marks the state "over": every drawing under it is unsupported until the state goes,
//! or the clip region is replaced whole (which clears the clip region's mark, never the meta's).
//!
//! The state is two clips, as GDI's: the meta region (`SETMETARGN`) and the clip region; what is in
//! force is both. [`ClipState`] lives in the saved state (`State`), so `RESTOREDC` brings it back.

use super::geom::{Affine, MAX_NUMBER, snap};
use super::list::{self, Path, Piece, Pt, Rule, Segment};
use crate::emf::{Rect, Region};
use crate::limits::{MAX_CLIP_PIECES, MAX_REGION_RECTS};

/// A box `[left, top, right, bottom]` in device pixels, right and bottom out. Empty when right ≤ left
/// or bottom ≤ top.
pub(crate) type Box4 = [i64; 4];

/// The largest page side the clip holds: every coordinate of a piece is at most this, so it passes
/// spec 0001 §3d's number check *(Claude's call: a larger device size is the page's fault, which the
/// record walk reports; the clip cuts to this so no piece carries a larger number)*.
// MAX_NUMBER is a whole number that i64 holds exactly.
const MAX_SIDE: i64 = MAX_NUMBER as i64;

fn meet(a: Box4, b: Box4) -> Box4 {
    let [al, at, ar, ab] = a;
    let [bl, bt, br, bb] = b;
    [al.max(bl), at.max(bt), ar.min(br), ab.min(bb)]
}

fn is_empty(b: Box4) -> bool {
    let [l, t, r, bo] = b;
    r <= l || bo <= t
}

fn contains(outer: Box4, inner: Box4) -> bool {
    let [ol, ot, or, ob] = outer;
    let [il, it, ir, ib] = inner;
    ol <= il && ot <= it && or >= ir && ob >= ib
}

/// A box with its edges in order: a stored box is not ordered (`RectL`, "as stored").
/// *(Claude's call: GDI orders the corners of a clip box; an inverted box is the same box.)*
fn ordered(l: i64, t: i64, r: i64, b: i64) -> Box4 {
    [l.min(r), t.min(b), l.max(r), t.max(b)]
}

fn of_rect(r: Rect) -> Box4 {
    ordered(
        i64::from(r.left),
        i64::from(r.top),
        i64::from(r.right),
        i64::from(r.bottom),
    )
}

/// A device value of a mapped corner as a whole pixel: snapped (MDI-FORMAT §3.1 "Device pixels").
/// The value is finite (checked); one past i64 saturates, and the box is then cut to the page.
fn whole(v: f64) -> Option<i64> {
    // `as` saturates, and the value is a whole number after `snap`.
    v.is_finite().then(|| snap(v) as i64)
}

/// A logical box mapped to device pixels: its two corners mapped unsnapped, then snapped, then
/// ordered. `None` when the map fails or turns or shears the box (it is then not a box).
pub(crate) fn device_box(r: Rect, map: Option<Affine>) -> Option<Box4> {
    let m = map?;
    if !m.is_axis_aligned() {
        return None;
    }
    let (x0, y0) = m.apply(f64::from(r.left), f64::from(r.top));
    let (x1, y1) = m.apply(f64::from(r.right), f64::from(r.bottom));
    Some(ordered(whole(x0)?, whole(y0)?, whole(x1)?, whole(y1)?))
}

fn pt(x: i64, y: i64) -> Pt {
    // Every box here is cut to the page, whose sides are at most MAX_SIDE: f32 holds them exactly.
    Pt {
        x: x as f32,
        y: y as f32,
    }
}

/// The four sides of a box as one closed figure, clockwise on the page (y down).
fn push_box(path: &mut Vec<Segment>, b: Box4) {
    let [l, t, r, bo] = b;
    path.extend([
        Segment::MoveTo(pt(l, t)),
        Segment::LineTo(pt(r, t)),
        Segment::LineTo(pt(r, bo)),
        Segment::LineTo(pt(l, bo)),
        Segment::Close,
    ]);
}

/// The most points [`axis_box`] keeps while it reads a figure: four corners, a fifth on the first
/// (the closing side written out) and one more for a figure that begins mid-side. A figure that
/// needs more is no box, so the reading never holds more than this.
const MOST_KEPT: usize = 6;

/// Whether `b` is no corner between `a` and `c`: the three on one line along an axis. Such a point
/// adds no area (a point mid-side, or the tip of a spike of no width).
fn no_corner(a: Pt, b: Pt, c: Pt) -> bool {
    (a.x == b.x && b.x == c.x) || (a.y == b.y && b.y == c.y)
}

/// The box a path goes once round, when it is one figure of straight sides that, once its points of
/// no corner are left out (a point on the one before, or on the axis line through its neighbours),
/// has four sides, each along an axis (spec 0001 §8 "Clip masks"). The figure may be closed.
fn axis_box(path: &Path) -> Option<Box4> {
    let mut points: Vec<Pt> = Vec::with_capacity(MOST_KEPT);
    let mut segments = path.0.iter();
    match segments.next() {
        Some(Segment::MoveTo(p)) => points.push(*p),
        _ => return None,
    }
    let mut closed = false;
    for s in segments {
        let p = match s {
            Segment::LineTo(p) if !closed => *p,
            Segment::Close => {
                closed = true;
                continue;
            }
            _ => return None,
        };
        while let &[.., a, b] = points.as_slice() {
            if !no_corner(a, b, p) {
                break;
            }
            points.pop();
        }
        if points.last() == Some(&p) {
            continue;
        }
        if points.len() == MOST_KEPT {
            return None;
        }
        points.push(p);
    }
    // Round the end to the start: the last point on the first, or no corner before it; then the
    // first no corner between the last and the second.
    loop {
        match *points.as_slice() {
            [first, .., a, b] if b == first || no_corner(a, b, first) => {
                points.pop();
            }
            [first, second, .., last] if no_corner(last, first, second) => {
                points.remove(0);
            }
            _ => break,
        }
    }
    let [p0, p1, p2, p3] = <[Pt; 4]>::try_from(points).ok()?;
    let h = |a: Pt, b: Pt| a.y == b.y;
    let v = |a: Pt, b: Pt| a.x == b.x;
    let round = (h(p0, p1) && v(p1, p2) && h(p2, p3) && v(p3, p0))
        || (v(p0, p1) && h(p1, p2) && v(p2, p3) && h(p3, p0));
    if !round {
        return None;
    }
    // The points are whole device pixels (snapped, checked to 1e6): rounding only takes them to i64.
    let i = |f: f32| f64::from(f).round() as i64;
    Some(ordered(i(p0.x), i(p0.y), i(p2.x), i(p2.y)))
}

/// Whether a region's boxes are banded as GDI writes them (`[MS-EMF]` `RegionData`: by bands top to
/// bottom, each band's boxes left to right with one top and bottom), so no two overlap. Empty boxes
/// overlap nothing and are left out. Linear: each box is checked against the one before; bands go
/// down, so a box clear of the one before is clear of all before it.
fn banded(boxes: &[Box4]) -> bool {
    let mut before: Option<Box4> = None;
    for b in boxes.iter().filter(|b| !is_empty(**b)) {
        let [l, t, _, bo] = *b;
        if let Some([_, pt, pr, pb]) = before {
            let same_band = t == pt && bo == pb && l >= pr;
            if !same_band && t < pb {
                return false;
            }
        }
        before = Some(*b);
    }
    true
}

/// A clip: the rectangle, the pieces (indices into the page's list, oldest first), and whether it
/// is over (spec 0001 §3d: a 26th piece, or a clip PDF cannot draw).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Clip {
    pub(crate) rect: Box4,
    pub(crate) pieces: Vec<usize>,
    pub(crate) over: bool,
}

impl Clip {
    fn whole(page: Box4) -> Clip {
        Clip {
            rect: page,
            pieces: Vec::new(),
            over: false,
        }
    }
}

/// What a region or a path clips to, in device pixels, cut to the page.
enum Shape {
    /// Nothing: no box, or boxes and paths of no area.
    Empty,
    /// One box.
    Box(Box4),
    /// More: the box round it, and the piece.
    Piece(Box4, Piece),
}

/// What is in force for a drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InForce {
    /// The state is over: the drawing is unsupported (spec 0001 §3d).
    Over,
    /// The rectangle is empty: the drawing draws nothing (§3a: "an empty region draws nothing").
    Empty,
    /// The clip to draw under: the rectangle if smaller than the page's box, then the pieces, the
    /// meta region's first, each oldest first.
    Draw(list::Clip),
}

/// The clip state of the device context: the meta region and the clip region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClipState {
    /// The page's box `[0, 0, width, height]`, each side cut to 0..=1e6.
    page: Box4,
    meta: Clip,
    clip: Clip,
}

impl ClipState {
    /// No clip (MDI-FORMAT §3.1: "Clip: none"), on a page of `device` pixels.
    pub(crate) fn page(device: [i64; 2]) -> ClipState {
        let [w, h] = device;
        let page = [0, 0, w.clamp(0, MAX_SIDE), h.clamp(0, MAX_SIDE)];
        ClipState {
            page,
            meta: Clip::whole(page),
            clip: Clip::whole(page),
        }
    }

    /// The page's box, as the clip holds it.
    pub(crate) fn page_box(&self) -> Box4 {
        self.page
    }

    /// Marks the clip region over: a clip record that could not be kept (spec 0001 §8, the drawing
    /// list's cap). The mark goes as a 26th piece's goes.
    pub(crate) fn set_over(&mut self) {
        self.clip.over = true;
    }

    /// Whether the state is over.
    pub(crate) fn is_over(&self) -> bool {
        self.meta.over || self.clip.over
    }

    /// What is in force for a drawing. Over comes first: after an OR or an XOR the rectangle is no
    /// bound of the true clip, so an empty one proves nothing.
    pub(crate) fn in_force(&self) -> InForce {
        self.in_force_meeting(None)
    }

    /// What is in force for a text of `ETO_CLIPPED`: as [`ClipState::in_force`], with the record's
    /// box, mapped as `intersect_rect` maps it, intersected into the rectangle; a box the map turns
    /// or a failing map is over, as there.
    pub(crate) fn in_force_within(&self, r: Rect, map: Option<Affine>) -> InForce {
        match device_box(r, map) {
            Some(b) => self.in_force_meeting(Some(b)),
            None => InForce::Over,
        }
    }

    fn in_force_meeting(&self, more: Option<Box4>) -> InForce {
        if self.is_over() {
            return InForce::Over;
        }
        let rect = meet(self.meta.rect, self.clip.rect);
        let rect = more.map_or(rect, |b| meet(rect, b));
        if is_empty(rect) {
            return InForce::Empty;
        }
        let mut pieces = Vec::with_capacity(self.meta.pieces.len() + self.clip.pieces.len());
        pieces.extend_from_slice(&self.meta.pieces);
        pieces.extend_from_slice(&self.clip.pieces);
        InForce::Draw(list::Clip {
            rect: (!contains(rect, self.page)).then_some(rect),
            pieces,
        })
    }

    /// Adds a piece to the clip region: kept in the page's list when fewer than 25 are in force, else
    /// the state is over and the piece is not kept (spec 0001 §3d).
    fn add_piece(&mut self, piece: Piece, pieces: &mut Vec<Piece>) {
        if self.clip.over {
            return;
        }
        if self.meta.pieces.len() + self.clip.pieces.len() >= MAX_CLIP_PIECES {
            self.clip.over = true;
            return;
        }
        self.clip.pieces.push(pieces.len());
        pieces.push(piece);
    }

    /// The clip region intersected with a shape (mode 1, AND).
    fn and(&mut self, shape: Shape, pieces: &mut Vec<Piece>) {
        match shape {
            Shape::Empty => self.clip.rect = [0, 0, 0, 0],
            Shape::Box(b) => self.clip.rect = meet(self.clip.rect, b),
            Shape::Piece(b, piece) => {
                self.clip.rect = meet(self.clip.rect, b);
                // A piece under an empty rectangle changes nothing.
                if !is_empty(self.clip.rect) {
                    self.add_piece(piece, pieces);
                }
            }
        }
    }

    /// The clip region replaced by a shape (mode 5, COPY). The clip region's over mark goes with it:
    /// the replaced clip hides nothing more; the meta region's stays (spec 0001 §3d, "A 26th
    /// piece").
    fn copy(&mut self, shape: Shape, pieces: &mut Vec<Piece>) {
        self.clip = Clip::whole(self.page);
        self.and(shape, pieces);
    }

    /// The clip region less some boxes, device pixels, none overlapping another: one even-odd piece,
    /// the page's box and the boxes (spec 0001 §3a: "EXCLUDECLIPRECT is even-odd with the page
    /// rectangle"). Boxes are cut to the rectangle first: one outside it changes nothing, one that
    /// covers it leaves nothing *(Claude's call: no piece is spent on either)*.
    fn exclude(&mut self, boxes: &[Box4], pieces: &mut Vec<Piece>) {
        let rect = self.clip.rect;
        let cut: Vec<Box4> = boxes
            .iter()
            .map(|b| meet(*b, rect))
            .filter(|b| !is_empty(*b))
            .collect();
        match cut.as_slice() {
            [] => {}
            [b] if *b == rect => self.clip.rect = [0, 0, 0, 0],
            _ => {
                let mut path = Vec::with_capacity(5 * (cut.len() + 1));
                push_box(&mut path, self.page);
                for b in &cut {
                    push_box(&mut path, *b);
                }
                self.add_piece(
                    Piece {
                        path: Path(path),
                        rule: Rule::EvenOdd,
                    },
                    pieces,
                );
            }
        }
    }

    /// `INTERSECTCLIPRECT`: the box, mapped by the transforms in force (`map`), is intersected into
    /// the rectangle. A box the map turns or shears, or a failing map, makes the state over
    /// *(Claude's call: neither is on the share; a turned box would need a piece)*.
    pub(crate) fn intersect_rect(&mut self, r: Rect, map: Option<Affine>) {
        match device_box(r, map) {
            Some(b) => self.clip.rect = meet(self.clip.rect, b),
            None => self.clip.over = true,
        }
    }

    /// `EXCLUDECLIPRECT`: the box, mapped as `intersect_rect` maps it, is taken out by an even-odd
    /// piece.
    pub(crate) fn exclude_rect(&mut self, r: Rect, map: Option<Affine>, pieces: &mut Vec<Piece>) {
        match device_box(r, map) {
            Some(b) => self.exclude(&[b], pieces),
            None => self.clip.over = true,
        }
    }

    /// The boxes of a region, device units (spec 0001 §3d), ordered, cut to the page, empty ones
    /// left out; `None` past [`MAX_REGION_RECTS`] (the reader refuses those first).
    fn region_boxes(&self, region: &Region<'_>) -> Option<Vec<Box4>> {
        if region.len() as u64 > MAX_REGION_RECTS {
            return None;
        }
        Some(
            region
                .rects()
                .map(|r| meet(of_rect(r), self.page))
                .filter(|b| !is_empty(*b))
                .collect(),
        )
    }

    /// A region's boxes as a shape: none is empty, one a box, more one non-zero piece (every box goes
    /// the same way round, so non-zero is their union, overlapping or not) inside the box round them.
    fn region_shape(boxes: &[Box4]) -> Shape {
        match boxes {
            [] => Shape::Empty,
            [b] => Shape::Box(*b),
            [first, ..] => {
                let mut bound = *first;
                let mut path = Vec::with_capacity(5 * boxes.len());
                for b in boxes {
                    let [l, t, r, bo] = *b;
                    let [bl, bt, br, bb] = bound;
                    bound = [bl.min(l), bt.min(t), br.max(r), bb.max(bo)];
                    push_box(&mut path, *b);
                }
                Shape::Piece(
                    bound,
                    Piece {
                        path: Path(path),
                        rule: Rule::NonZero,
                    },
                )
            }
        }
    }

    /// `EXTSELECTCLIPRGN`. Mode 5 without a region: no clip (the over mark goes). With a region:
    /// 1 AND, 5 COPY; 4 DIFF, one even-odd piece; 2 OR leaves a clip that is the whole page as it is
    /// and else is over; 3 XOR is over unless the region is empty. Another mode, or another mode
    /// than 5 without a region, which the reader does not give, is over *(Claude's call)*.
    pub(crate) fn select_region(
        &mut self,
        mode: u32,
        region: Option<&Region<'_>>,
        pieces: &mut Vec<Piece>,
    ) {
        let Some(region) = region else {
            if mode == 5 {
                self.clip = Clip::whole(self.page);
            } else {
                self.clip.over = true;
            }
            return;
        };
        let Some(boxes) = self.region_boxes(region) else {
            self.clip.over = true;
            return;
        };
        match mode {
            1 => self.and(Self::region_shape(&boxes), pieces),
            5 => self.copy(Self::region_shape(&boxes), pieces),
            4 => {
                // Even-odd is their difference only if no two boxes overlap: GDI's regions are
                // banded; another is over *(Claude's call: mode 4 is not on the share)*.
                let ordered: Vec<Box4> = region.rects().map(of_rect).collect();
                if banded(&ordered) {
                    self.exclude(&boxes, pieces);
                } else {
                    self.clip.over = true;
                }
            }
            // A union or an exclusive or with nothing changes nothing; a union with the whole page
            // is the page *(Claude's call: the page's box holds every box here)*.
            2 | 3 if boxes.is_empty() => {}
            2 if self.clip == Clip::whole(self.page) => {}
            _ => self.clip.over = true,
        }
    }

    /// `SELECTCLIPPATH`, with the path the bracket made in device pixels, and the fill mode's rule;
    /// `None` when the path is broken (a transform in the bracket failed): over. A path of one
    /// figure round an axis box is a box; another a piece with the rule, inside its bounds; a path
    /// with no area clips everything away. Modes 1 AND and 5 COPY; 2, 3, 4 and another are over
    /// *(Claude's call: only 1 and 5 are on the share)*.
    pub(crate) fn select_path(
        &mut self,
        mode: u32,
        path: Option<&Path>,
        rule: Rule,
        pieces: &mut Vec<Piece>,
    ) {
        let Some(path) = path else {
            self.clip.over = true;
            return;
        };
        if !matches!(mode, 1 | 5) {
            self.clip.over = true;
            return;
        }
        let shape = match (axis_box(path), path.bounds()) {
            (Some(b), _) => Shape::Box(meet(b, self.page)),
            (None, Some(b)) if !is_empty(meet(b, self.page)) => Shape::Piece(
                meet(b, self.page),
                Piece {
                    path: path.clone(),
                    rule,
                },
            ),
            _ => Shape::Empty,
        };
        if mode == 1 {
            self.and(shape, pieces);
        } else {
            self.copy(shape, pieces);
        }
    }

    /// `SETMETARGN`: the meta region becomes its meet with the clip region (pieces after its own,
    /// over if either is), and the clip region is none.
    pub(crate) fn set_meta(&mut self) {
        let clip = std::mem::replace(&mut self.clip, Clip::whole(self.page));
        self.meta.rect = meet(self.meta.rect, clip.rect);
        self.meta.pieces.extend(clip.pieces);
        self.meta.over |= clip.over;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    const PAGE: [i64; 2] = [2480, 3508];

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn region_bytes(boxes: &[[i32; 4]]) -> Vec<u8> {
        boxes
            .iter()
            .flat_map(|b| b.iter().flat_map(|v| v.to_le_bytes()))
            .collect()
    }

    fn region(bytes: &[u8]) -> Region<'_> {
        Region {
            bound: Rect::default(),
            rects: bytes,
        }
    }

    fn drawn(s: &ClipState) -> list::Clip {
        match s.in_force() {
            InForce::Draw(c) => c,
            other => panic!("not drawn: {other:?}"),
        }
    }

    fn box_path(b: [f32; 4]) -> Path {
        let [l, t, r, bo] = b;
        Path(vec![
            Segment::MoveTo(Pt { x: l, y: t }),
            Segment::LineTo(Pt { x: r, y: t }),
            Segment::LineTo(Pt { x: r, y: bo }),
            Segment::LineTo(Pt { x: l, y: bo }),
            Segment::Close,
        ])
    }

    fn triangle() -> Path {
        Path(vec![
            Segment::MoveTo(Pt { x: 10.0, y: 10.0 }),
            Segment::LineTo(Pt { x: 100.0, y: 10.0 }),
            Segment::LineTo(Pt { x: 10.0, y: 80.0 }),
            Segment::Close,
        ])
    }

    #[test]
    fn the_start_is_no_clip() {
        let s = ClipState::page(PAGE);
        assert_eq!(s.page_box(), [0, 0, 2480, 3508]);
        assert_eq!(drawn(&s), list::Clip::default());
    }

    #[test]
    fn a_page_side_is_cut_to_the_number_bound_and_a_negative_one_to_0() {
        let s = ClipState::page([i64::MAX, i64::MIN]);
        assert_eq!(s.page_box(), [0, 0, 1_000_000, 0]);
        assert_eq!(s.in_force(), InForce::Empty);
    }

    #[test]
    fn intersect_rect_is_arithmetic_and_right_and_bottom_are_out() {
        let mut s = ClipState::page(PAGE);
        s.intersect_rect(rect(10, 20, 110, 220), Some(Affine::IDENTITY));
        s.intersect_rect(rect(50, 0, 3000, 100), Some(Affine::IDENTITY));
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([50, 20, 110, 100]),
                pieces: vec![]
            }
        );
    }

    #[test]
    fn intersect_rect_maps_snaps_and_orders_the_corners() {
        let mut s = ClipState::page(PAGE);
        // Scale 2, flipped in y, offset 0.46: corners at 20.46 and 200.46 go to 20.4375 and 200.4375
        // in sixteenths, then 20 and 200.
        let m = Affine([2.0, 0.0, 0.0, -2.0, 0.46, 1000.0]);
        s.intersect_rect(rect(10, 10, 100, 100), Some(m));
        assert_eq!(drawn(&s).rect, Some([20, 800, 200, 980]));
        // 0.47 is 0.5 in sixteenths, and a tie goes up: 21 and 201.
        let mut s = ClipState::page(PAGE);
        let m = Affine([2.0, 0.0, 0.0, -2.0, 0.47, 1000.0]);
        s.intersect_rect(rect(10, 10, 100, 100), Some(m));
        assert_eq!(drawn(&s).rect, Some([21, 800, 201, 980]));
    }

    #[test]
    fn intersect_rect_at_i32_extremes_and_inverted_is_the_page() {
        let mut s = ClipState::page(PAGE);
        s.intersect_rect(
            rect(i32::MAX, i32::MAX, i32::MIN, i32::MIN),
            Some(Affine::IDENTITY),
        );
        assert_eq!(drawn(&s).rect, None);
        // The largest map entries the check lets through times i32's extremes.
        let m = Affine([1e6, 0.0, 0.0, 1e6, 1e6, -1e6]);
        s.intersect_rect(rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX), Some(m));
        assert_eq!(drawn(&s).rect, None);
    }

    #[test]
    fn an_empty_box_draws_nothing() {
        let mut s = ClipState::page(PAGE);
        s.intersect_rect(rect(10, 10, 10, 50), Some(Affine::IDENTITY));
        assert_eq!(s.in_force(), InForce::Empty);
        let mut s = ClipState::page(PAGE);
        s.intersect_rect(rect(-50, -50, -10, -10), Some(Affine::IDENTITY));
        assert_eq!(s.in_force(), InForce::Empty);
    }

    #[test]
    fn a_turned_box_or_a_failing_map_is_over() {
        let mut s = ClipState::page(PAGE);
        s.intersect_rect(
            rect(0, 0, 9, 9),
            Some(Affine([0.0, 1.0, -1.0, 0.0, 0.0, 0.0])),
        );
        assert_eq!(s.in_force(), InForce::Over);
        let mut s = ClipState::page(PAGE);
        let mut pieces = Vec::new();
        s.exclude_rect(rect(0, 0, 9, 9), None, &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);
        assert!(pieces.is_empty());
    }

    #[test]
    fn exclude_rect_is_one_even_odd_piece_with_the_page() {
        let mut s = ClipState::page(PAGE);
        let mut pieces = Vec::new();
        s.exclude_rect(rect(10, 10, 20, 30), Some(Affine::IDENTITY), &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: None,
                pieces: vec![0]
            }
        );
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].rule, Rule::EvenOdd);
        assert_eq!(pieces[0].path.bounds(), Some([0, 0, 2480, 3508]));
        assert_eq!(pieces[0].path.0.len(), 10);
        assert_eq!(
            pieces[0].path.0[5],
            Segment::MoveTo(Pt { x: 10.0, y: 10.0 })
        );
        assert_eq!(
            pieces[0].path.0[7],
            Segment::LineTo(Pt { x: 20.0, y: 30.0 })
        );
    }

    #[test]
    fn exclude_outside_the_clip_is_nothing_and_over_all_of_it_empties_it() {
        let mut s = ClipState::page(PAGE);
        let mut pieces = Vec::new();
        s.intersect_rect(rect(100, 100, 200, 200), Some(Affine::IDENTITY));
        s.exclude_rect(
            rect(300, 300, 400, 400),
            Some(Affine::IDENTITY),
            &mut pieces,
        );
        assert!(pieces.is_empty());
        assert_eq!(drawn(&s).rect, Some([100, 100, 200, 200]));
        s.exclude_rect(
            rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX),
            Some(Affine::IDENTITY),
            &mut pieces,
        );
        assert!(pieces.is_empty());
        assert_eq!(s.in_force(), InForce::Empty);
    }

    #[test]
    fn a_region_of_no_box_draws_nothing_and_one_box_is_the_rectangle() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_region(1, Some(&region(&[])), &mut pieces);
        assert_eq!(s.in_force(), InForce::Empty);

        let bytes = region_bytes(&[[200, 100, 50, 10]]);
        let mut s = ClipState::page(PAGE);
        s.select_region(5, Some(&region(&bytes)), &mut pieces);
        assert_eq!(drawn(&s).rect, Some([50, 10, 200, 100]));
        assert!(pieces.is_empty());
    }

    #[test]
    fn a_region_of_many_boxes_is_one_non_zero_piece_in_its_bound() {
        let bytes = region_bytes(&[[10, 10, 20, 20], [30, 10, 40, 20], [10, 20, 40, 50]]);
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_region(1, Some(&region(&bytes)), &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([10, 10, 40, 50]),
                pieces: vec![0]
            }
        );
        assert_eq!(pieces[0].rule, Rule::NonZero);
        assert_eq!(pieces[0].path.0.len(), 15);
    }

    #[test]
    fn region_boxes_at_i32_extremes_are_cut_to_the_page() {
        let bytes = region_bytes(&[
            [i32::MIN, i32::MIN, 5, 5],
            [100, 100, i32::MAX, i32::MAX],
            [-9, -9, -1, -1],
        ]);
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_region(5, Some(&region(&bytes)), &mut pieces);
        assert_eq!(drawn(&s).rect, None);
        assert_eq!(pieces[0].path.bounds(), Some([0, 0, 2480, 3508]));
        // The box off the page is gone: two figures.
        assert_eq!(pieces[0].path.0.len(), 10);
    }

    #[test]
    fn mode_5_copies_and_mode_5_without_data_resets() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.intersect_rect(rect(0, 0, 10, 10), Some(Affine::IDENTITY));
        let bytes = region_bytes(&[[100, 100, 200, 200]]);
        s.select_region(5, Some(&region(&bytes)), &mut pieces);
        assert_eq!(drawn(&s).rect, Some([100, 100, 200, 200]));
        s.select_region(5, None, &mut pieces);
        assert_eq!(drawn(&s), list::Clip::default());
    }

    #[test]
    fn a_region_of_1024_boxes_is_taken_and_one_of_1025_is_over() {
        // review-draw-tests MINOR 5 (spec 0001 §8): the reader refuses 1025 first; this is the
        // defence behind it.
        for (n, over) in [(1024, false), (1025, true)] {
            let boxes: Vec<[i32; 4]> = (0..n).map(|i| [i * 2, 0, i * 2 + 1, 1]).collect();
            let bytes = region_bytes(&boxes);
            let mut pieces = Vec::new();
            let mut s = ClipState::page(PAGE);
            s.select_region(5, Some(&region(&bytes)), &mut pieces);
            assert_eq!(s.in_force() == InForce::Over, over, "{n}");
        }
    }

    #[test]
    fn mode_4_takes_banded_boxes_out_and_overlapping_ones_are_over() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        let bytes = region_bytes(&[[10, 10, 20, 20], [30, 10, 40, 20], [0, 20, 5, 30]]);
        s.select_region(4, Some(&region(&bytes)), &mut pieces);
        assert_eq!(drawn(&s).pieces, vec![0]);
        assert_eq!(pieces[0].rule, Rule::EvenOdd);
        assert_eq!(pieces[0].path.0.len(), 20);

        let mut s = ClipState::page(PAGE);
        let bytes = region_bytes(&[[10, 10, 20, 20], [15, 15, 40, 40]]);
        s.select_region(4, Some(&region(&bytes)), &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);
        assert_eq!(pieces.len(), 1);
    }

    #[test]
    fn or_is_the_page_on_the_page_and_else_over_and_xor_is_over() {
        let mut pieces = Vec::new();
        let bytes = region_bytes(&[[10, 10, 20, 20]]);
        let mut s = ClipState::page(PAGE);
        s.select_region(2, Some(&region(&bytes)), &mut pieces);
        assert_eq!(drawn(&s), list::Clip::default());
        s.intersect_rect(rect(0, 0, 5, 5), Some(Affine::IDENTITY));
        s.select_region(2, Some(&region(&bytes)), &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);

        let mut s = ClipState::page(PAGE);
        s.select_region(3, Some(&region(&[])), &mut pieces);
        assert_eq!(drawn(&s), list::Clip::default());
        s.select_region(3, Some(&region(&bytes)), &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);
        let mut s = ClipState::page(PAGE);
        s.select_region(0, Some(&region(&bytes)), &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);
        assert!(pieces.is_empty());
    }

    #[test]
    fn the_25th_piece_is_kept_and_the_26th_is_over() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        for i in 0..25 {
            s.exclude_rect(rect(i, 0, i + 1, 1), Some(Affine::IDENTITY), &mut pieces);
        }
        assert_eq!(drawn(&s).pieces, (0..25).collect::<Vec<_>>());
        s.exclude_rect(rect(100, 0, 101, 1), Some(Affine::IDENTITY), &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);
        // The 26th is not kept.
        assert_eq!(pieces.len(), 25);
    }

    #[test]
    fn over_goes_with_mode_5_or_restoredc_and_the_meta_mark_only_with_restoredc() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        let saved = s.clone();
        let bytes = region_bytes(&[[10, 10, 20, 20]]);
        s.select_region(3, Some(&region(&bytes)), &mut pieces);
        assert!(s.is_over());
        // Not by an AND, a box, or a path AND.
        s.select_region(1, Some(&region(&bytes)), &mut pieces);
        assert!(s.is_over());
        s.intersect_rect(rect(0, 0, 5, 5), Some(Affine::IDENTITY));
        assert_eq!(s.in_force(), InForce::Over);
        s.select_path(1, Some(&triangle()), Rule::EvenOdd, &mut pieces);
        assert!(s.is_over());
        s.set_meta();
        assert!(s.is_over());
        // The meta region keeps it past every mode 5: only RESTOREDC brings the old one back.
        s.select_region(5, None, &mut pieces);
        assert!(s.is_over());
        s.select_region(5, Some(&region(&bytes)), &mut pieces);
        assert!(s.is_over());
        s.select_path(
            5,
            Some(&box_path([0.0, 0.0, 9.0, 9.0])),
            Rule::EvenOdd,
            &mut pieces,
        );
        assert!(s.is_over());
        s = saved;
        assert!(!s.is_over());

        let mut s = ClipState::page(PAGE);
        s.select_region(3, Some(&region(&bytes)), &mut pieces);
        s.select_region(5, None, &mut pieces);
        assert_eq!(drawn(&s), list::Clip::default());
    }

    #[test]
    fn a_region_copy_clears_the_clip_regions_over_mark() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        let bytes = region_bytes(&[[10, 10, 20, 20]]);
        s.select_region(3, Some(&region(&bytes)), &mut pieces);
        assert!(s.is_over());
        s.select_region(5, Some(&region(&bytes)), &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([10, 10, 20, 20]),
                pieces: vec![]
            }
        );
    }

    #[test]
    fn a_path_copy_clears_the_clip_regions_over_mark() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        for i in 0..26 {
            s.exclude_rect(rect(i, 0, i + 1, 1), Some(Affine::IDENTITY), &mut pieces);
        }
        assert!(s.is_over());
        s.select_path(5, Some(&triangle()), Rule::NonZero, &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([10, 10, 100, 80]),
                pieces: vec![25]
            }
        );
    }

    #[test]
    fn a_path_round_an_axis_box_is_the_rectangle_with_or_without_its_last_side() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_path(
            1,
            Some(&box_path([50.0, 60.0, 10.0, 20.0])),
            Rule::NonZero,
            &mut pieces,
        );
        assert_eq!(drawn(&s).rect, Some([10, 20, 50, 60]));
        let mut p = box_path([0.0, 0.0, 30.0, 40.0]);
        p.0.pop();
        p.0.push(Segment::LineTo(Pt { x: 0.0, y: 0.0 }));
        s.select_path(1, Some(&p), Rule::NonZero, &mut pieces);
        assert_eq!(drawn(&s).rect, Some([10, 20, 30, 40]));
        assert!(pieces.is_empty());
    }

    fn figure(points: &[(f32, f32)], close: bool) -> Path {
        let mut segments: Vec<Segment> = points
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| {
                let p = Pt { x, y };
                if i == 0 {
                    Segment::MoveTo(p)
                } else {
                    Segment::LineTo(p)
                }
            })
            .collect();
        if close {
            segments.push(Segment::Close);
        }
        Path(segments)
    }

    #[test]
    fn a_box_with_a_doubled_or_mid_side_point_is_the_rectangle() {
        // review-draw-clip-writer F2: each of these goes once round [10, 10, 100, 100].
        let boxes = [
            // A point mid-side.
            figure(
                &[
                    (10., 10.),
                    (50., 10.),
                    (100., 10.),
                    (100., 100.),
                    (10., 100.),
                ],
                true,
            ),
            // A doubled first point (MOVETOEX then LINETO to it).
            figure(
                &[
                    (10., 10.),
                    (10., 10.),
                    (100., 10.),
                    (100., 100.),
                    (10., 100.),
                ],
                true,
            ),
            // A doubled vertex, the closing side written out.
            figure(
                &[
                    (10., 10.),
                    (100., 10.),
                    (100., 100.),
                    (100., 100.),
                    (10., 100.),
                    (10., 10.),
                ],
                false,
            ),
            // Begun mid-side, ended on that point.
            figure(
                &[
                    (50., 10.),
                    (100., 10.),
                    (100., 100.),
                    (10., 100.),
                    (10., 10.),
                    (50., 10.),
                ],
                true,
            ),
            // Begun mid-side, ended short of it, with a spike of no width at a corner.
            figure(
                &[
                    (50., 10.),
                    (100., 10.),
                    (100., 100.),
                    (10., 100.),
                    (10., 10.),
                    (10., 5.),
                    (10., 10.),
                    (40., 10.),
                ],
                false,
            ),
        ];
        for b in &boxes {
            assert_eq!(axis_box(b), Some([10, 10, 100, 100]), "{b:?}");
            let mut pieces = Vec::new();
            let mut s = ClipState::page(PAGE);
            s.select_path(1, Some(b), Rule::EvenOdd, &mut pieces);
            assert_eq!(drawn(&s).rect, Some([10, 10, 100, 100]));
            assert!(pieces.is_empty());
        }
        // Twice round is no box (even-odd: no area), nor are five corners, nor a side after the
        // figure is closed.
        let twice = figure(
            &[
                (10., 10.),
                (100., 10.),
                (100., 100.),
                (10., 100.),
                (10., 10.),
                (100., 10.),
                (100., 100.),
                (10., 100.),
            ],
            true,
        );
        let five = figure(
            &[
                (10., 10.),
                (100., 10.),
                (100., 100.),
                (50., 100.),
                (50., 50.),
            ],
            true,
        );
        let mut after = figure(&[(10., 10.), (100., 10.), (100., 100.), (10., 100.)], true);
        after.0.push(Segment::LineTo(Pt { x: 5.0, y: 5.0 }));
        // recheck-draw-tests MINOR 2: a side after the close that would keep four corners is a
        // second figure, so no box either.
        let mut second = figure(&[(10., 10.), (100., 10.), (100., 100.), (10., 100.)], true);
        second.0.push(Segment::LineTo(Pt { x: 10.0, y: 50.0 }));
        for p in [twice, five, after, second] {
            assert_eq!(axis_box(&p), None, "{p:?}");
        }
    }

    #[test]
    fn another_path_is_a_piece_with_its_rule_inside_its_bounds() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_path(1, Some(&triangle()), Rule::NonZero, &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([10, 10, 100, 80]),
                pieces: vec![0]
            }
        );
        assert_eq!(
            pieces[0],
            Piece {
                path: triangle(),
                rule: Rule::NonZero
            }
        );
        // Two figures of boxes are not one box.
        let mut two = box_path([0.0, 0.0, 5.0, 5.0]);
        two.0.extend(box_path([10.0, 10.0, 20.0, 20.0]).0);
        assert_eq!(axis_box(&two), None);
        // A box with a diagonal side is not a box.
        let skew = Path(vec![
            Segment::MoveTo(Pt { x: 0.0, y: 0.0 }),
            Segment::LineTo(Pt { x: 5.0, y: 0.0 }),
            Segment::LineTo(Pt { x: 6.0, y: 5.0 }),
            Segment::LineTo(Pt { x: 0.0, y: 5.0 }),
        ]);
        assert_eq!(axis_box(&skew), None);
    }

    #[test]
    fn a_path_of_no_area_or_no_point_draws_nothing() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        let line = Path(vec![
            Segment::MoveTo(Pt { x: 0.0, y: 5.0 }),
            Segment::LineTo(Pt { x: 50.0, y: 5.0 }),
        ]);
        s.select_path(1, Some(&line), Rule::EvenOdd, &mut pieces);
        assert_eq!(s.in_force(), InForce::Empty);
        let mut s = ClipState::page(PAGE);
        s.select_path(5, Some(&Path::default()), Rule::EvenOdd, &mut pieces);
        assert_eq!(s.in_force(), InForce::Empty);
        assert!(pieces.is_empty());
    }

    #[test]
    fn a_broken_path_and_modes_2_3_4_are_over() {
        for (mode, path) in [
            (1, None),
            (2, Some(triangle())),
            (3, Some(triangle())),
            (4, Some(triangle())),
        ] {
            let mut pieces = Vec::new();
            let mut s = ClipState::page(PAGE);
            s.select_path(mode, path.as_ref(), Rule::EvenOdd, &mut pieces);
            assert_eq!(s.in_force(), InForce::Over, "mode {mode}");
        }
    }

    #[test]
    fn a_path_copy_replaces_the_clip() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_path(1, Some(&triangle()), Rule::EvenOdd, &mut pieces);
        s.select_path(
            5,
            Some(&box_path([0.0, 0.0, 9.0, 9.0])),
            Rule::EvenOdd,
            &mut pieces,
        );
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([0, 0, 9, 9]),
                pieces: vec![]
            }
        );
    }

    #[test]
    fn setmetargn_moves_the_clip_into_the_meta_region_meta_first() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        s.select_path(1, Some(&triangle()), Rule::EvenOdd, &mut pieces);
        s.intersect_rect(rect(0, 0, 50, 50), Some(Affine::IDENTITY));
        s.set_meta();
        // A reset of the clip region keeps the meta region.
        s.select_region(5, None, &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([10, 10, 50, 50]),
                pieces: vec![0]
            }
        );
        s.exclude_rect(rect(20, 20, 30, 30), Some(Affine::IDENTITY), &mut pieces);
        assert_eq!(drawn(&s).pieces, vec![0, 1]);
        // A copy of the clip region cannot widen the meta region.
        let bytes = region_bytes(&[[0, 0, 2000, 2000]]);
        s.select_region(5, Some(&region(&bytes)), &mut pieces);
        assert_eq!(
            drawn(&s),
            list::Clip {
                rect: Some([10, 10, 50, 50]),
                pieces: vec![0]
            }
        );
    }

    #[test]
    fn meta_and_clip_pieces_count_together_to_25() {
        let mut pieces = Vec::new();
        let mut s = ClipState::page(PAGE);
        for i in 0..20 {
            s.exclude_rect(rect(i, 0, i + 1, 1), Some(Affine::IDENTITY), &mut pieces);
        }
        s.set_meta();
        for i in 0..5 {
            s.exclude_rect(rect(i, 5, i + 1, 6), Some(Affine::IDENTITY), &mut pieces);
        }
        assert_eq!(drawn(&s).pieces.len(), 25);
        s.exclude_rect(rect(9, 9, 10, 10), Some(Affine::IDENTITY), &mut pieces);
        assert_eq!(s.in_force(), InForce::Over);
        // Mode 5 without data drops the clip region's 5 and the mark: 20 are left.
        s.select_region(5, None, &mut pieces);
        assert_eq!(drawn(&s).pieces, (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn banding_is_checked_box_to_box() {
        assert!(banded(&[]));
        assert!(banded(&[[0, 0, 5, 5], [5, 0, 9, 5], [0, 5, 9, 9]]));
        assert!(!banded(&[[0, 0, 5, 5], [4, 0, 9, 5]]));
        assert!(!banded(&[[0, 0, 5, 5], [0, 4, 9, 9]]));
        assert!(banded(&[[3, 3, 3, 3], [0, 0, 9, 9]]));
        assert!(!banded(&[[0, 0, 5, 5], [3, 3, 3, 3], [0, 0, 9, 9]]));
        // A box in the band after must start below the band before.
        assert!(!banded(&[[0, 0, 5, 5], [6, 0, 9, 5], [0, 4, 9, 9]]));
    }
}

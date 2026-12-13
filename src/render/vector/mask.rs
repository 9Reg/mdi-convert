//! The clip pieces' mask of `render` (spec 0001 §8 "Clip masks", mdi-65 D2): one mask, the output's
//! size, a byte a pixel, built from all the pieces a drawing is under at the first drawing under a
//! set of pieces other than the one it holds, so a RESTOREDC that brings back an older set builds it
//! again, charged again.
//!
//! A build is charged before its work: [`BUILD`] first, then piece by piece as each is read, a path
//! read ([`PATH`]) and its points at [`PIECE_POINT`] (read and walked again at each build, mdi-68 F3;
//! a cut, below, [`PATH`] and [`CUT_POINT`] a point more) and its box's pixels on the page (§8: "a mask's pieces"). Then the
//! first piece is filled into the mask and each later one into a temporary of the same size, which
//! is multiplied into the mask (tiny-skia's `premultiply_u8`, copied, as `Mask::intersect_path` does) and
//! cleared again. tiny-skia's `intersect_path` is not used: it allocates its temporary with an
//! `unwrap` (`mask.rs:352`); both buffers here are reserved with `try_reserve_exact`, and a failure
//! is [`VectorError::Memory`].
//!
//! The work stays inside the pieces' boxes: the mask is non-zero only inside its live box (the
//! pieces' boxes met), so a build clears the last live box, not the page; a later piece multiplies
//! within the new live box and zeroes what leaves it (each pixel once a build); the temporary is
//! cleared within the piece's box. A piece of fewer than two points makes the drawing draw nothing,
//! as the writer leaves it out (`src/pdf/vector.rs`, `add_vector_page`). A piece not wholly inside
//! the page grown by [`MARGIN`](super::MARGIN) is cut to it first (tiny-skia's `Mask::fill_path`
//! skips a path too big for its math, `mask.rs:276`); a piece of no width or height fills nothing,
//! so the mask is empty and the drawing clipped away, as in the PDF.
//!
//! The SRCINVERT trio's polygon (spec 0001 §3d "Clips") is one more piece after a drawing's pieces,
//! for all of its drawing, as the PDF's own clip is; a mask built with it is never held.

use tiny_skia::{FillRule, IntSize, Mask, Path, Transform};

use super::{BROKEN, Drawer, OVER, VectorError, inside, map_box, rule_of, tiny_path};
use crate::draw::{self, Rule};
use crate::limits::MAX_CLIP_PIECES;
use crate::render::charge::{BUILD, CUT_POINT, PATH, PIECE_POINT, box_pixels};
use crate::render::cut;

/// Whole output pixels `[left, top, right, bottom]`, right and bottom out.
pub(super) type Px = [u32; 4];

/// No pixels.
const NONE: Px = [0, 0, 0, 0];

fn empty(b: Px) -> bool {
    b[0] >= b[2] || b[1] >= b[3]
}

fn meet(a: Px, b: Px) -> Px {
    let m = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    if empty(m) { NONE } else { m }
}

/// The pixels a fill of output-pixel bounds `b` can touch, cut to `width` × `height`: rounded
/// outward (tiny-skia's anti-aliasing stays inside its bounds rounded out) and grown by one more
/// pixel (its bounds are f32, these f64).
fn touched(b: [f64; 4], width: u32, height: u32) -> Px {
    let side = |lo: f64, hi: f64, n: u32| {
        let n = f64::from(n);
        // `f64::max` and `min` drop a NaN; a float to an integer saturates.
        let lo = (lo.floor() - 1.0).max(0.0).min(n);
        let hi = (hi.ceil() + 1.0).min(n).max(0.0);
        (lo as u32, hi as u32)
    };
    let (l, r) = side(b[0], b[2], width);
    let (t, bo) = side(b[1], b[3], height);
    let p = [l, t, r, bo];
    if empty(p) { NONE } else { p }
}

/// The page's one mask, its temporary, and what they hold.
#[derive(Default)]
pub(super) struct Masks {
    /// The mask, the output's size; made at the first build.
    mask: Option<Mask>,
    /// The temporary a second or later piece is filled into; made at the first build of two.
    temp: Option<Mask>,
    /// The pieces the mask holds; `None` before the first build and while one is under way.
    held: Option<Vec<usize>>,
    /// Where the mask may be non-zero; outside it every byte is 0.
    live: Px,
}

impl Masks {
    /// The mask, once built.
    pub(super) fn mask(&self) -> Option<&Mask> {
        self.mask.as_ref()
    }

    /// The pixels the mask may let through.
    pub(super) fn live(&self) -> Px {
        self.live
    }
}

/// A mask of `width` × `height`, all 0, its bytes reserved first.
fn new_mask(width: u32, height: u32) -> Result<Mask, VectorError> {
    let size = IntSize::from_wh(width, height).ok_or(VectorError::Bug("a mask of no size"))?;
    let bytes = usize::try_from(u64::from(width) * u64::from(height))
        .map_err(|_| VectorError::Bug("a mask past the caps"))?;
    let mut data = Vec::new();
    data.try_reserve_exact(bytes)
        .map_err(|_| VectorError::Memory)?;
    data.resize(bytes, 0);
    Mask::from_vec(data, size).ok_or(VectorError::Bug("a mask of the output's size"))
}

/// The row `y`'s pixels `x0 .. x1` of a mask `width` wide; `None` past its bytes.
fn row(data: &mut [u8], width: u32, y: u32, x0: u32, x1: u32) -> Option<&mut [u8]> {
    let start = (y as usize).checked_mul(width as usize)?;
    data.get_mut(start.checked_add(x0 as usize)?..start.checked_add(x1 as usize)?)
}

/// The pixels of `b`.
fn area(b: Px) -> u64 {
    u64::from(b[2].saturating_sub(b[0])) * u64::from(b[3].saturating_sub(b[1]))
}

/// Zeroes the pixels of `b`.
fn clear(mask: &mut Mask, b: Px) {
    let width = mask.width();
    for y in b[1]..b[3] {
        if let Some(r) = row(mask.data_mut(), width, y, b[0], b[2]) {
            r.fill(0);
        }
    }
}

/// The mask, non-zero only in `live`, met with `temp`: multiplied inside `next` (within `live`),
/// zeroed in the rest of `live`.
fn combine(mask: &mut Mask, temp: &Mask, live: Px, next: Px) {
    let width = mask.width();
    let temp_data = temp.data();
    for y in live[1]..live[3] {
        let Some(m) = row(mask.data_mut(), width, y, live[0], live[2]) else {
            continue;
        };
        if empty(next) || y < next[1] || y >= next[3] {
            m.fill(0);
            continue;
        }
        let start = (y as usize).saturating_mul(width as usize);
        for (x, a) in (live[0]..live[2]).zip(m.iter_mut()) {
            *a = if x >= next[0] && x < next[2] {
                let b = temp_data
                    .get(start.saturating_add(x as usize))
                    .copied()
                    .unwrap_or(0);
                multiply(*a, b)
            } else {
                0
            };
        }
    }
}

/// `a × b / 255` rounded, as tiny-skia's `premultiply_u8` (`color.rs:432`, not public), which its
/// `Mask::intersect_path` meets two masks with.
fn multiply(a: u8, b: u8) -> u8 {
    let p = u32::from(a) * u32::from(b) + 128;
    // At most 255 × 255 + 128 + 254: the result is at most 255.
    ((p + (p >> 8)) >> 8) as u8
}

/// One piece, read and charged.
struct Piece {
    path: Path,
    rule: FillRule,
    /// Its bounds, output pixels.
    bounds: [f64; 4],
    /// Not wholly inside the page grown by the margin: cut to it first.
    cut: bool,
}

impl Drawer {
    /// Makes `masks` hold `pieces` (indices into `page.pieces`), built and charged unless it holds
    /// them already; `false` when a piece has fewer than two points, and the drawing draws nothing.
    ///
    /// `extra`, the SRCINVERT trio's polygon and its rule (spec 0001 §3d "Clips"), is one more piece
    /// after them, charged as a piece is: the PDF pushes it as the drawing's own clip after the
    /// pieces (`src/pdf/vector.rs`, `own_clip`). A mask built with it is never held, so the next
    /// drawing builds again.
    ///
    /// # Errors
    ///
    /// [`VectorError::TooLarge`] past the page's work or a cut past its points;
    /// [`VectorError::Memory`] when the mask or its temporary cannot be reserved;
    /// [`VectorError::Bug`] for more than 25 pieces, an index out of range, or an `extra` of fewer
    /// than two points (the writer's error too).
    pub(super) fn hold(
        &mut self,
        page: &draw::Page,
        pieces: &[usize],
        extra: Option<(&draw::Path, Rule)>,
        masks: &mut Masks,
    ) -> Result<bool, VectorError> {
        if extra.is_none() && masks.held.as_deref() == Some(pieces) {
            return Ok(true);
        }
        if pieces.len() > MAX_CLIP_PIECES {
            return Err(BROKEN);
        }
        // A build's own setup (its lists made, the held set copied), before it (F3).
        self.meter.charge(BUILD).map_err(|_| OVER)?;
        let mut read = Vec::with_capacity(pieces.len() + 1);
        let listed = pieces.iter().map(|&i| {
            page.pieces
                .get(i)
                .map(|p| (&p.path, p.rule, false))
                .ok_or(BROKEN)
        });
        let extra = extra.map(|(path, rule)| Ok((path, rule, true)));
        for item in listed.chain(extra) {
            let (path, rule, own) = item?;
            let Some(path) = tiny_path(path)? else {
                return if own { Err(BROKEN) } else { Ok(false) };
            };
            let r = path.bounds();
            let bounds = map_box(
                self.map,
                [r.left(), r.top(), r.right(), r.bottom()].map(f64::from),
            );
            let cut = !inside(bounds, self.page);
            // Read and walked again at each build ([`PIECE_POINT`]); a cut, its own walk and cut.
            let walked = cut::walked(&path, self.map);
            let units = walked
                .saturating_mul(PIECE_POINT)
                .saturating_add(PATH)
                .saturating_add(if cut {
                    walked.saturating_mul(CUT_POINT).saturating_add(PATH)
                } else {
                    0
                });
            self.meter.charge(units).map_err(|_| OVER)?;
            self.meter
                .charge(box_pixels(bounds, self.width, self.height))
                .map_err(|_| OVER)?;
            read.push(Piece {
                path,
                rule: rule_of(rule),
                bounds,
                cut,
            });
        }
        let own = read.len() > pieces.len();
        let (width, height) = (self.width, self.height);
        if masks.mask.is_none() {
            masks.mask = Some(new_mask(width, height)?);
        }
        if read.len() > 1 && masks.temp.is_none() {
            masks.temp = Some(new_mask(width, height)?);
        }
        masks.held = None;
        let Masks {
            mask: Some(mask),
            temp,
            live,
            ..
        } = masks
        else {
            return Err(VectorError::Bug("a mask made and gone"));
        };
        clear(mask, *live);
        *live = NONE;
        let mut first = true;
        for piece in &read {
            let b = touched(piece.bounds, width, height);
            if first {
                first = false;
                self.fill_mask(mask, piece)?;
                *live = b;
                continue;
            }
            if empty(*live) {
                // Clipped away whole: the later pieces cannot bring anything back.
                break;
            }
            let temp = temp
                .as_mut()
                .ok_or(VectorError::Bug("a mask's temporary not made"))?;
            // Its fill was charged at the read; its clearing and the combine's walk over the live
            // box are charged here, before they are done (§8, mdi-65 review B4).
            self.meter
                .charge(area(b).saturating_add(area(*live)))
                .map_err(|_| OVER)?;
            self.fill_mask(temp, piece)?;
            let next = meet(*live, b);
            combine(mask, temp, *live, next);
            clear(temp, b);
            *live = next;
        }
        if !own {
            masks.held = Some(pieces.to_vec());
        }
        Ok(true)
    }

    /// `piece` filled into `mask`, anti-aliased, cut to the page grown by the margin when it is not
    /// inside it.
    /// Its scan's edge-rows are charged first (§8, mdi-65 review B1); a mask holds coverage, not
    /// colour, so its partial pixels cost no more.
    fn fill_mask(&mut self, mask: &mut Mask, piece: &Piece) -> Result<(), VectorError> {
        if !piece.cut {
            if self.scan(&piece.path, self.map, false, false)? {
                mask.fill_path(&piece.path, piece.rule, true, self.transform);
            }
            return Ok(());
        }
        match cut::cut(&piece.path, self.map, self.page) {
            Ok(Some(c)) => {
                if self.scan(&c, super::IDENTITY, false, false)? {
                    mask.fill_path(&c, piece.rule, true, Transform::identity());
                }
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(cut::TooMany) => Err(VectorError::TooLarge(
                "a clip piece cut to the page has too many points",
            )),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_box_is_rounded_out_grown_by_one_and_cut_to_the_output() {
        assert_eq!(touched([2.5, 3.0, 4.2, 5.0], 10, 10), [1, 2, 6, 6]);
        assert_eq!(touched([-50.0, -50.0, 0.0, 0.0], 10, 10), [0, 0, 1, 1]);
        assert_eq!(touched([20.0, 0.0, 30.0, 5.0], 10, 10), NONE);
        assert_eq!(
            touched([f64::NAN, 0.0, f64::NAN, 5.0], 10, 10),
            [0, 0, 10, 6]
        );
    }

    #[test]
    fn combining_multiplies_inside_and_zeroes_what_leaves_the_live_box() {
        let mut mask = new_mask(4, 2).unwrap();
        mask.data_mut()
            .copy_from_slice(&[0, 255, 128, 255, 0, 255, 255, 255]);
        let mut temp = new_mask(4, 2).unwrap();
        temp.data_mut()
            .copy_from_slice(&[0, 128, 255, 255, 0, 0, 9, 9]);
        combine(&mut mask, &temp, [1, 0, 4, 2], [1, 0, 3, 1]);
        assert_eq!(mask.data(), &[0, 128, 128, 0, 0, 0, 0, 0]);
    }
}

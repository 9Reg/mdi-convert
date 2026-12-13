//! A text note's text as krilla draws it (spec 0001 §3c "What", "Place"; §3d): the lines of
//! [`layout`] made into checked runs of the note's face, each missing glyph's frame into one
//! even-odd path and its character into the blank font's run, under the node's transform.
//!
//! Everything is built and checked here, before krilla gets any of it; [`Text::draw`] holds no `?`,
//! `unwrap`, index or early return, and pops the one transform it pushes.

use krilla::geom::{Path as KrillaPath, PathBuilder, Transform};
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, FillRule};
use krilla::surface::Surface;

use super::{COORDINATES, MARK_NUMBERS, Miss, points};
use crate::draw::NoteFace;
use crate::font::{Faces, Font, MAX_RUN_GLYPHS, Run};
use crate::marks::layout::{self, EM, Glyph, Line, POINTS_PER_UNIT, Placing};
use crate::marks::{Fault, Rect, Scale};
use crate::pdf::budget::Content;

/// The text's size in points (Tahoma 9 pt, MDI-FORMAT §13.6).
const SIZE: f32 = 9.0;
/// Numbers of a run besides its glyphs': its origin and size.
const RUN_NUMBERS: u64 = 3;
/// Numbers of a missing glyph's frame, from above: two boxes of 4 points, and their moves.
const FRAME_NUMBERS: u64 = 20;
/// Numbers of the node's transform.
const TRANSFORM_NUMBERS: u64 = 6;

/// A note's character past the 17 blank fonts (spec 0001 §3d).
pub(super) const BLANK: Miss = (
    Fault::Work,
    "the blank fonts of missing glyphs (17, spec 0001 §3d)",
);
/// The memory of a note's text could not be had.
pub(super) const MEMORY: Miss = (Fault::Work, "the memory of a note's text");

/// A note's text, checked, as krilla draws it.
pub(in crate::pdf) struct Text {
    /// Its runs, in order: the note's face and, for missing glyphs, the blank fonts.
    runs: Vec<Run>,
    /// The missing glyphs' frames, one even-odd path; `None` for none.
    frames: Option<KrillaPath>,
    /// The node's transform; `None` for none.
    transform: Option<Transform>,
    /// Its content by the estimate (spec 0001 §8), as built: the tests hold it to [`count`]'s,
    /// which is what is charged.
    #[cfg(test)]
    content: Content,
}

impl Text {
    /// Its runs, for the writer's charge of fonts and glyphs.
    pub(super) fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// Its content by the estimate as built: a run's origin, size and an advance a glyph; 20
    /// numbers a frame and one path; the transform's 6; the colour.
    #[cfg(test)]
    pub(super) fn content(&self) -> Content {
        self.content
    }

    /// Draws the text black and opaque, its frames first, under its transform. No `?`, index or
    /// early return; the one push is popped.
    pub(super) fn draw(&self, surface: &mut Surface<'_>) {
        surface.set_stroke(None);
        match &self.transform {
            Some(t) => {
                surface.push_transform(t);
                self.body(surface);
                surface.pop();
            }
            None => self.body(surface),
        }
    }

    fn body(&self, surface: &mut Surface<'_>) {
        if let Some(frames) = &self.frames {
            surface.set_fill(Some(black(FillRule::EvenOdd)));
            surface.draw_path(frames);
        }
        surface.set_fill(Some(black(FillRule::NonZero)));
        for run in &self.runs {
            run.draw(surface);
        }
    }
}

/// Black, opaque.
fn black(rule: FillRule) -> Fill {
    Fill {
        paint: krilla::color::rgb::Color::new(0, 0, 0).into(),
        opacity: NormalizedF32::ONE,
        rule,
    }
}

/// The node's transform as krilla takes it (x' = sx x + dx in points): every entry checked (§3d).
/// `Ok(None)` for no transform; `Err(None)` for a scale that is 0 as krilla gets it (the text
/// draws nothing, no fault); `Err(Some(miss))` for a number out of range.
pub(super) fn transform(scale: Option<Scale>) -> Result<Option<Transform>, Option<Miss>> {
    match layout::placing(scale) {
        Placing::Plain => Ok(None),
        Placing::Scaled([sx, sy, dx, dy]) => {
            Ok(Some(Transform::from_row(sx, 0.0, 0.0, sy, dx, dy)))
        }
        Placing::Hidden => Err(None),
        Placing::OutOfRange => Err(Some(COORDINATES)),
    }
}

/// Which font a glyph is drawn in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    /// The note's face.
    Face,
    /// Blank font `n`.
    Blank(usize),
}

/// The runs being built, or only counted: the glyphs of the run open, and the runs done.
struct Runs<'f> {
    face: &'f Font,
    /// `false` to count the runs and glyphs only, building nothing.
    keep: bool,
    runs: Vec<Run>,
    /// The runs ended, built or not.
    count: u64,
    /// The open run's glyphs, when kept.
    open: Vec<(u16, char, f32)>,
    /// The open run's glyphs, by number.
    open_len: usize,
    key: Key,
    /// Where the open run starts, in points.
    origin: (f32, f32),
    glyphs: u64,
}

impl Runs<'_> {
    /// Ends the open run, if any.
    fn flush(&mut self, faces: &Faces) -> Result<(), Miss> {
        if self.open_len == 0 {
            return Ok(());
        }
        if self.keep {
            let font = match self.key {
                Key::Face => Some(self.face),
                Key::Blank(n) => faces.blank_font(n),
            };
            let run = font
                .and_then(|f| f.run(self.origin, SIZE, &self.open))
                .ok_or(COORDINATES)?;
            self.runs.try_reserve(1).map_err(|_| MEMORY)?;
            self.runs.push(run);
            #[cfg(test)]
            spent::built(1);
        }
        self.count = self.count.saturating_add(1);
        self.glyphs = self.glyphs.saturating_add(self.open_len as u64);
        self.open.clear();
        self.open_len = 0;
        Ok(())
    }

    /// Adds a glyph to the open run.
    fn push(&mut self, glyph: (u16, char, f32)) -> Result<(), Miss> {
        if self.keep {
            self.open.try_reserve(1).map_err(|_| MEMORY)?;
            self.open.push(glyph);
        }
        self.open_len = self.open_len.saturating_add(1);
        Ok(())
    }
}

/// What a note's text adds to the page, counted before anything of it is built (spec 0001 §8,
/// "Cost of an object": checked before it is done).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Count {
    /// Its content by the estimate, as [`Text::content`] gives it once built.
    pub(super) content: Content,
    /// Its runs of glyphs (the frames' path not among them).
    runs: u64,
}

/// Counts the text of `lines` as [`build`] would build it: its runs, glyphs and frames, and so its
/// content, every number of §3d checked as `build` checks it (the pens' box through the transform
/// holds every pen position, a line's end spaces too). Places each missing glyph's character in a blank font of `faces`, as `build`
/// will. `Ok(None)` when it draws nothing: no line holds a character, or the scale is 0 as krilla
/// gets it. Holds nothing but the counts.
pub(super) fn count(
    glyphs: &[Glyph],
    lines: &[Line],
    hosted: Rect,
    scale: Option<Scale>,
    face: &NoteFace,
    faces: &mut Faces,
) -> Result<Option<Count>, Miss> {
    let Some(transform) = checked(glyphs, lines, hosted, scale)? else {
        return Ok(None);
    };
    let mut runs = Runs {
        face: &face.font,
        keep: false,
        runs: Vec::new(),
        count: 0,
        open: Vec::new(),
        open_len: 0,
        key: Key::Face,
        origin: (0.0, 0.0),
        glyphs: 0,
    };
    let framed = walk(glyphs, lines, hosted, &mut runs, None, faces)?;
    let content = tally(&runs, framed, transform.is_some());
    Ok(content.map(|content| Count {
        content,
        runs: runs.count,
    }))
}

/// The transform, once the text's box through it is in §3d's range: `Ok(None)` for a scale that is
/// 0 as krilla gets it; `Ok(Some(None))` for no transform.
#[allow(clippy::option_option)] // a scale of 0, no transform, a transform: three answers
fn checked(
    glyphs: &[Glyph],
    lines: &[Line],
    hosted: Rect,
    scale: Option<Scale>,
) -> Result<Option<Option<Transform>>, Miss> {
    let transform = match transform(scale) {
        Ok(t) => t,
        Err(None) => return Ok(None),
        Err(Some(miss)) => return Err(miss),
    };
    // Every number after the transform in range too: the pens' box, through it, holds every pen
    // position and frame (§3d), a line's end spaces too (the box of `overflow` leaves them out).
    if !layout::pens_in_range(glyphs, lines, hosted, scale) {
        return Err(COORDINATES);
    }
    Ok(Some(transform))
}

/// The content of the runs and `framed` frames walked, with the transform's numbers if `transformed`;
/// `None` when there is nothing to draw.
fn tally(runs: &Runs<'_>, framed: u64, transformed: bool) -> Option<Content> {
    if runs.count == 0 && framed == 0 {
        return None;
    }
    let mut numbers = runs
        .count
        .saturating_mul(RUN_NUMBERS)
        .saturating_add(runs.glyphs)
        .saturating_add(framed.saturating_mul(FRAME_NUMBERS))
        .saturating_add(MARK_NUMBERS);
    if transformed {
        numbers = numbers.saturating_add(TRANSFORM_NUMBERS);
    }
    Some(Content {
        numbers,
        glyphs: runs.glyphs,
        runs: runs.count.saturating_add(u64::from(framed > 0)),
    })
}

/// Builds the text of `lines` (of `glyphs`, laid out in `hosted`) under `scale`, in the note's
/// `face` and, for a missing glyph, the blank fonts of `faces`, once [`count`] gave `counted` and
/// its content was charged: its runs are taken at once, at their number. `Ok(None)` when it draws
/// nothing: no line holds a character, or the scale is 0 as krilla gets it. `Err` for a number past
/// §3d's range (`coordinates`), past the 17 blank fonts, or memory not had.
pub(super) fn build(
    glyphs: &[Glyph],
    lines: &[Line],
    hosted: Rect,
    scale: Option<Scale>,
    face: &NoteFace,
    faces: &mut Faces,
    counted: Count,
) -> Result<Option<Text>, Miss> {
    let Some(transform) = checked(glyphs, lines, hosted, scale)? else {
        return Ok(None);
    };
    let mut runs = Runs {
        face: &face.font,
        keep: true,
        runs: Vec::new(),
        count: 0,
        open: Vec::new(),
        open_len: 0,
        key: Key::Face,
        origin: (0.0, 0.0),
        glyphs: 0,
    };
    let held = usize::try_from(counted.runs).map_err(|_| MEMORY)?;
    runs.runs.try_reserve_exact(held).map_err(|_| MEMORY)?;
    let mut frames = PathBuilder::new();
    let framed = walk(glyphs, lines, hosted, &mut runs, Some(&mut frames), faces)?;
    let frames = if framed > 0 {
        Some(frames.finish().ok_or(COORDINATES)?)
    } else {
        None
    };
    let Some(_content) = tally(&runs, framed, transform.is_some()) else {
        return Ok(None);
    };
    Ok(Some(Text {
        runs: runs.runs,
        frames,
        transform,
        #[cfg(test)]
        content: _content,
    }))
}

/// Walks the glyphs of `lines` into `runs`, and each missing glyph's frame into `frames` when
/// given (else only counted): the frames, by number.
fn walk(
    glyphs: &[Glyph],
    lines: &[Line],
    hosted: Rect,
    runs: &mut Runs<'_>,
    mut frames: Option<&mut PathBuilder>,
    faces: &mut Faces,
) -> Result<u64, Miss> {
    let mut framed = 0u64;
    let left = layout::left(hosted);
    for (k, line) in lines.iter().enumerate() {
        let Some(chars) = glyphs.get(line.start..line.end).filter(|g| !g.is_empty()) else {
            continue;
        };
        let baseline = layout::baseline(hosted, k);
        let y = points(baseline * POINTS_PER_UNIT).ok_or(COORDINATES)?;
        let mut pen = left;
        runs.flush(faces)?;
        for g in chars {
            let (key, id) = if g.missing() {
                let (n, id) = faces.blank(g.c).ok_or(BLANK)?;
                (Key::Blank(n), id)
            } else {
                (Key::Face, g.id)
            };
            if g.missing() && g.framed {
                if let Some(frames) = frames.as_deref_mut() {
                    frame(frames, pen, baseline)?;
                }
                framed = framed.saturating_add(1);
            }
            if key != runs.key || runs.open_len >= MAX_RUN_GLYPHS {
                runs.flush(faces)?;
            }
            if runs.open_len == 0 {
                runs.key = key;
                runs.origin = (points(pen * POINTS_PER_UNIT).ok_or(COORDINATES)?, y);
            }
            runs.push((id, g.c, (g.advance / EM) as f32))?;
            pen += g.advance;
        }
    }
    runs.flush(faces)?;
    Ok(framed)
}

/// Adds the missing glyph's frame whose pen is at `pen` on `baseline` (units) to `frames`: the box
/// and the one a frame inside it, even-odd.
fn frame(frames: &mut PathBuilder, pen: f64, baseline: f64) -> Result<(), Miss> {
    for [l, r, b, t] in layout::frame_boxes(pen, baseline) {
        let at = |x: f64, y: f64| -> Result<(f32, f32), Miss> {
            let x = points(x * POINTS_PER_UNIT).ok_or(COORDINATES)?;
            let y = points(y * POINTS_PER_UNIT).ok_or(COORDINATES)?;
            Ok((x, y))
        };
        let corners = [at(l, b)?, at(r, b)?, at(r, t)?, at(l, t)?];
        for (i, (x, y)) in corners.into_iter().enumerate() {
            if i == 0 {
                frames.move_to(x, y);
            } else {
                frames.line_to(x, y);
            }
        }
        frames.close();
    }
    Ok(())
}

/// What the tests read of the work done: the runs built on this thread.
#[cfg(test)]
pub(super) mod spent {
    use std::cell::Cell;

    thread_local! {
        static BUILT: Cell<u64> = const { Cell::new(0) };
    }

    /// Counts `n` runs built.
    pub(super) fn built(n: u64) {
        BUILT.with(|b| b.set(b.get().saturating_add(n)));
    }

    /// The runs built on this thread since the last call, and starts again from 0.
    pub(in crate::pdf) fn take() -> u64 {
        BUILT.with(|b| b.replace(0))
    }
}

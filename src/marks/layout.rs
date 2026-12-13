//! A text note's lines (spec 0001 §3c, "Place", "Layout", "Overflow"): the reader's text measured in
//! the font drawn and wrapped inside the note's `HostedBoundingRect`. Pure arithmetic, no krilla:
//! the writer builds the PDF's runs from what this gives.
//!
//! Lengths are the XML's units (1/1000 inch) until the writer turns them into points (× 0.072).
//! The font is 9 points, 125 units an em; lines start 30 units inside the left edge and end 30
//! inside the right one; the first baseline is 125 units below the top, each next one 151 further,
//! whichever font is drawn. A line breaks at spaces (U+0020), as many words as fit; the spaces at a
//! break are in neither line; a word wider than the room breaks between characters, at least one a
//! line; a word that fits the room alone but not after the paragraph's leading spaces starts the
//! next line, the spaces a line of their own; an empty paragraph is an empty line. A line's width
//! leaves out the spaces at its end: they are drawn but show nothing.

use super::{Rect, Scale};
use crate::font::{Font, Letters, Lookup, letter_code};

/// The size of the text, in units: 9 points (Tahoma 9 pt, MDI-FORMAT §13.6).
pub const EM: f64 = 125.0;
/// The room left free inside each side of the box, in units.
pub const SIDE: f64 = 30.0;
/// The first baseline below the box's top, in units: Tahoma's ascent at 9 points.
pub const FIRST_BASELINE: f64 = 125.0;
/// Each next baseline below the one before, in units: Tahoma's ascent and descent (2472 of 2048).
pub const LINE_STEP: f64 = 151.0;
/// Below a baseline, the line's part, in units: the step less the ascent.
pub const DESCENT: f64 = LINE_STEP - FIRST_BASELINE;
/// A missing glyph's advance, in ems (spec 0001 §3d).
pub const MISSING_EMS: f64 = 0.5;

/// Points a unit (1/1000 inch): where the PDF puts a unit; `render` puts it at the page's dpi / 1000
/// pixels, the same place.
pub const POINTS_PER_UNIT: f64 = 0.072;
/// Spec 0001 §3d: every number the PDF gets is finite and at most this in size, in points.
const MAX_NUMBER: f64 = 1_000_000.0;
/// Spec 0001 §3d: a value under this and not 0 is written as 0.
const MIN_NUMBER: f64 = 1e-6;
/// The missing glyph's frame (spec 0001 §3d), in ems: left, right and top of the box, and the
/// frame's width (as `crate::draw`'s text draws it).
const BOX_LEFT: f64 = 0.05;
const BOX_RIGHT: f64 = 0.45;
const BOX_TOP: f64 = 0.70;
const BOX_FRAME: f64 = 0.05;

/// A character the text is broken at.
const SPACE: char = ' ';
/// The end of a paragraph in the reader's text.
const BREAK: char = '\n';

/// One character of the text as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The character after 3d's filter: what the PDF holds and what is looked up; `\n` ends a
    /// paragraph.
    pub c: char,
    /// Its glyph in the font, 0 when the font lacks it (the missing glyph) and for `\n`.
    pub id: u16,
    /// Its advance in units (0.5 em for a missing glyph, 0 for `\n`).
    pub advance: f64,
    /// A missing glyph that has a frame: not White_Space or a control (the character as read,
    /// before the filter, spec 0001 §3d).
    pub framed: bool,
}

impl Glyph {
    /// Whether the font lacks it.
    #[must_use]
    pub fn missing(&self) -> bool {
        self.id == 0 && self.c != BREAK
    }
}

/// The text measured in a font.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Measured {
    /// Each character, `\n` included.
    pub glyphs: Vec<Glyph>,
    /// Characters the font lacks (`missing_glyphs`).
    pub missing: u64,
    /// Characters the filter changed (`no_unicode`).
    pub no_unicode: u64,
}

/// Measures the reader's `text` (each paragraph followed by `\n`) in `font`: every character
/// through 3d's filter, then looked up. `letters` is `None` for a machine's font or a bundled
/// substitute (Unicode, `Lookup::Unicode`); for the document's embedded face it is the face's table,
/// and a character is the code whose letter it is ([`letter_code`], the mirror rule backwards),
/// looked up as the face's own records are (`Lookup::Embedded`). `None` only when the memory
/// cannot be had.
#[must_use]
pub fn measure(text: &str, font: &Font, letters: Option<Letters>) -> Option<Measured> {
    let mut glyphs = Vec::new();
    glyphs.try_reserve_exact(text.chars().count()).ok()?;
    let per_em = f64::from(font.units_per_em());
    let (mut missing, mut no_unicode) = (0u64, 0u64);
    for read in text.chars() {
        if read == BREAK {
            glyphs.push(Glyph {
                c: BREAK,
                id: 0,
                advance: 0.0,
                framed: false,
            });
            continue;
        }
        let c = crate::pdf::filter(read);
        if c != read {
            no_unicode = no_unicode.saturating_add(1);
        }
        let found = match letters {
            None => font.glyph(u32::from(c), Lookup::Unicode),
            Some(letters) => {
                letter_code(c, letters).map_or(0, |code| font.glyph(code, Lookup::Embedded))
            }
        };
        // A glyph whose advance cannot be read (none of a font that passed check 1) is missing.
        let (id, em) = match font.advance(found) {
            Some(units) if found != 0 && per_em > 0.0 => (found, f64::from(units) / per_em),
            _ => (0, MISSING_EMS),
        };
        if id == 0 {
            missing = missing.saturating_add(1);
        }
        glyphs.push(Glyph {
            c,
            id,
            advance: em * EM,
            framed: id == 0 && !read.is_whitespace() && !read.is_control(),
        });
    }
    Some(Measured {
        glyphs,
        missing,
        no_unicode,
    })
}

/// One line: the characters `start..end` of the text, and their width in units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Its first character.
    pub start: usize,
    /// Past its last character.
    pub end: usize,
    /// The sum of its characters' advances, less the spaces at its end (a paragraph's last ones,
    /// in the line but showing nothing): what shows, for `overflow`. Where its pen ends, the end
    /// spaces too, is [`Line::full`].
    pub width: f64,
}

/// Wraps `glyphs` (each paragraph ended by `\n`; the last one too, as the reader gives it, or not)
/// in `room` units: one [`Line`] a line, in order. `None` only when the memory cannot be had.
#[must_use]
pub fn wrap(glyphs: &[Glyph], room: f64) -> Option<Vec<Line>> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < glyphs.len() {
        let end = glyphs
            .get(start..)?
            .iter()
            .position(|g| g.c == BREAK)
            .map_or(glyphs.len(), |at| start + at);
        paragraph(glyphs, start, end, room, &mut lines)?;
        start = end + 1;
    }
    Some(lines)
}

/// The width of `glyphs[from..to]`.
fn width(glyphs: &[Glyph], from: usize, to: usize) -> f64 {
    glyphs
        .get(from..to)
        .map_or(0.0, |g| g.iter().map(|g| g.advance).sum())
}

/// Adds the lines of the paragraph `glyphs[start..end]` (no `\n` in it).
fn paragraph(
    glyphs: &[Glyph],
    start: usize,
    end: usize,
    room: f64,
    lines: &mut Vec<Line>,
) -> Option<()> {
    let is_space = |i: usize| glyphs.get(i).is_some_and(|g| g.c == SPACE);
    let advance = |i: usize| glyphs.get(i).map_or(0.0, |g| g.advance);
    let mut push = |s: usize, e: usize| -> Option<()> {
        // The spaces at the line's end (a paragraph's own last ones) are in it but show nothing:
        // its width stops at its last other character.
        let shown = (s..e).rev().find(|&i| !is_space(i)).map_or(s, |i| i + 1);
        lines.try_reserve(1).ok()?;
        lines.push(Line {
            start: s,
            end: e,
            width: width(glyphs, s, shown),
        });
        Some(())
    };
    // Whether a word, `word` wide up to `after`, fits the room alone: read on only while it does.
    let fits = |mut word: f64, mut after: usize| {
        while word <= room && after < end && !is_space(after) {
            word += advance(after);
            after += 1;
        }
        word <= room
    };
    if start == end {
        return push(start, end);
    }
    let mut line = start;
    let mut first = true;
    while line < end {
        // The spaces at a break are in neither line (a paragraph's own first ones stay).
        if !first {
            while line < end && is_space(line) {
                line += 1;
            }
            if line == end {
                break;
            }
        }
        first = false;
        // The last break in the line so far: the end of its words, the start of the next.
        let mut cut: Option<(usize, usize)> = None;
        let mut used = 0.0;
        let mut at = line;
        let mut next = end;
        let mut stop = end;
        while at < end {
            if is_space(at) {
                let mut after = at;
                while after < end && is_space(after) {
                    after += 1;
                }
                if at > line {
                    cut = Some((at, after));
                }
                used += width(glyphs, at, after);
                at = after;
                continue;
            }
            // The word, read only as far as it fits and one more character: a long word costs
            // its own length once, not once a line.
            let (mut after, mut word) = (at, 0.0);
            while after < end && !is_space(after) {
                word += advance(after);
                after += 1;
                if used + word > room {
                    break;
                }
            }
            if used + word <= room {
                used += word;
                at = after;
                continue;
            }
            if let Some((words_end, next_start)) = cut {
                stop = words_end;
                next = next_start;
            } else if at > line && fits(word, after) {
                // Only the paragraph's leading spaces before it, and the word alone fits the room:
                // the spaces are a line and the word starts the next, whole.
                stop = at;
                next = at;
            } else {
                // The word is wider than the room: as many of its characters as fit, at least one
                // of it a line.
                let mut k = at;
                while k < after {
                    let w = advance(k);
                    if used + w > room && k > at {
                        break;
                    }
                    used += w;
                    k += 1;
                }
                stop = k;
                next = k;
            }
            break;
        }
        if at >= end {
            stop = end;
            next = end;
        }
        push(line, stop)?;
        line = next;
    }
    Some(())
}

/// Where the text runs past (spec 0001 §5, a note's `overflow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    /// All inside its box: `"none"`.
    None,
    /// Past its box, on the page: `"box"`.
    Box,
    /// Past the page's edge: `"page"`.
    Page,
}

impl Overflow {
    /// The report's name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Overflow::None => "none",
            Overflow::Box => "box",
            Overflow::Page => "page",
        }
    }
}

impl Line {
    /// The sum of all its characters' advances in `glyphs` (those it was wrapped from), the spaces
    /// at its end too: where its pen ends, for §3d's range (krilla gets every pen position, a
    /// space's as well). Summed when asked, not held: a line stays the 24 bytes of §8's memory row.
    #[must_use]
    pub fn full(&self, glyphs: &[Glyph]) -> f64 {
        width(glyphs, self.start, self.end)
    }
}

/// The box of the lines that hold a character (an empty line shows nothing), in units, before the
/// transform: `[left, top, right, bottom]`, each line to its [`Line::width`] (what shows); `None`
/// for none.
#[must_use]
pub fn text_box(lines: &[Line], hosted: Rect) -> Option<[f64; 4]> {
    lines_box(lines, hosted, |line| line.width)
}

/// As [`text_box`], each line of `glyphs` to its [`Line::full`] width: the box of every pen
/// position the text gives krilla, its lines' end spaces too (spec 0001 §3d's range is checked on
/// it).
#[must_use]
pub fn pen_box(glyphs: &[Glyph], lines: &[Line], hosted: Rect) -> Option<[f64; 4]> {
    lines_box(lines, hosted, |line| line.full(glyphs))
}

/// The box of the lines that hold a character, each `width(line)` wide.
fn lines_box(lines: &[Line], hosted: Rect, width: impl Fn(&Line) -> f64) -> Option<[f64; 4]> {
    let left = left(hosted);
    let mut out: Option<[f64; 4]> = None;
    for (k, line) in lines.iter().enumerate() {
        if line.end <= line.start {
            continue;
        }
        let baseline = baseline(hosted, k);
        let b = [
            left,
            baseline - FIRST_BASELINE,
            left + width(line),
            baseline + DESCENT,
        ];
        out = Some(match out {
            None => b,
            Some(o) => [
                o[0].min(b[0]),
                o[1].min(b[1]),
                o[2].max(b[2]),
                o[3].max(b[3]),
            ],
        });
    }
    out
}

/// A number the PDF may get (spec 0001 §3d): finite, at most 1 000 000 in size; under 1e-6 and not 0
/// it is 0.
#[must_use]
pub fn points(v: f64) -> Option<f32> {
    if !v.is_finite() || v.abs() > MAX_NUMBER {
        return None;
    }
    if v.abs() < MIN_NUMBER {
        return Some(0.0);
    }
    Some(v as f32)
}

/// What the node's transform makes of a note's text (spec 0001 §3c, "Drawing"), decided before
/// anything of it is laid out: the PDF writer's and `render`'s one rule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placing {
    /// No transform.
    Plain,
    /// The transform as the PDF gets it, `[sx, sy, dx, dy]`, `dx` and `dy` in points.
    Scaled([f32; 4]),
    /// A scale that is 0 as the PDF gets it: the text draws nothing, no fault.
    Hidden,
    /// A number out of §3d's range: the text is left out (`coordinates`).
    OutOfRange,
}

/// The node's transform checked: every entry in §3d's range (the offsets in points), then a scale
/// of 0 hides the text.
#[must_use]
pub fn placing(scale: Option<Scale>) -> Placing {
    let Some(s) = scale else {
        return Placing::Plain;
    };
    let entries = [
        points(s.sx),
        points(s.sy),
        points(s.dx * POINTS_PER_UNIT),
        points(s.dy * POINTS_PER_UNIT),
    ];
    let [Some(sx), Some(sy), Some(dx), Some(dy)] = entries else {
        return Placing::OutOfRange;
    };
    if sx == 0.0 || sy == 0.0 {
        return Placing::Hidden;
    }
    Placing::Scaled([sx, sy, dx, dy])
}

/// Whether every pen position and frame of `lines` (of `glyphs`, in `hosted`), through `scale`, is
/// in §3d's range in points: the pens' box ([`pen_box`], a line's end spaces too) is checked.
#[must_use]
pub fn pens_in_range(glyphs: &[Glyph], lines: &[Line], hosted: Rect, scale: Option<Scale>) -> bool {
    let Some(b) = pen_box(glyphs, lines, hosted) else {
        return true;
    };
    transformed(b, scale)
        .iter()
        .all(|v| points(v * POINTS_PER_UNIT).is_some())
}

/// Where each line's pen starts, in units: the box's left edge + [`SIDE`].
#[must_use]
pub fn left(hosted: Rect) -> f64 {
    f64::from(hosted.x) + SIDE
}

/// Line `k`'s baseline (0 first), in units.
#[must_use]
pub fn baseline(hosted: Rect, k: usize) -> f64 {
    f64::from(hosted.y) + FIRST_BASELINE + LINE_STEP * k as f64
}

/// The missing glyph's frame whose pen is at `pen` on `baseline` (units): the box and the one a
/// frame inside it, each `[left, right, bottom, top]` in units; filled even-odd they are the frame.
#[must_use]
pub fn frame_boxes(pen: f64, baseline: f64) -> [[f64; 4]; 2] {
    let outer = [BOX_LEFT, BOX_RIGHT, 0.0, -BOX_TOP];
    let inner = [
        BOX_LEFT + BOX_FRAME,
        BOX_RIGHT - BOX_FRAME,
        -BOX_FRAME,
        -BOX_TOP + BOX_FRAME,
    ];
    [outer, inner].map(|[l, r, b, t]| {
        [
            pen + l * EM,
            pen + r * EM,
            baseline + b * EM,
            baseline + t * EM,
        ]
    })
}

/// A box through the node's transform (x' = sx x + dx, y' = sy y + dy; sx, sy above 0).
#[must_use]
pub fn transformed([l, t, r, b]: [f64; 4], transform: Option<Scale>) -> [f64; 4] {
    match transform {
        None => [l, t, r, b],
        Some(s) => [
            s.sx * l + s.dx,
            s.sy * t + s.dy,
            s.sx * r + s.dx,
            s.sy * b + s.dy,
        ],
    }
}

/// The note's `overflow`: `Page` when the text's box, through the transform, runs past the page
/// (`page`: its width and height in units, the page's pixels × 1000 / dpi), else `Box` when, before
/// it, it runs past `hosted`, else `None`.
#[must_use]
pub fn overflow(
    lines: &[Line],
    hosted: Rect,
    transform: Option<Scale>,
    page: [f64; 2],
) -> Overflow {
    let Some(b) = text_box(lines, hosted) else {
        return Overflow::None;
    };
    let [l, t, r, bottom] = transformed(b, transform);
    if l < 0.0
        || t < 0.0
        || r > page[0]
        || bottom > page[1]
        || ![l, t, r, bottom].iter().all(|v| v.is_finite())
    {
        return Overflow::Page;
    }
    let edges = [
        f64::from(hosted.x),
        f64::from(hosted.y),
        hosted.right() as f64,
        hosted.bottom() as f64,
    ];
    if b[0] < edges[0] || b[1] < edges[1] || b[2] > edges[2] || b[3] > edges[3] {
        Overflow::Box
    } else {
        Overflow::None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::float_cmp)]
mod tests;

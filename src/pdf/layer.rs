//! The invisible text layer of a picture page (spec 0001 §3b): each word of the layer the reader
//! gave ([`crate::textlayer`]) as its own run of the blank font (§3d), in ordinary fill, black, so it
//! has no ink: drawn after the picture and before the marks.
//!
//! A word of n characters in a box A pixels along its text and h across is a run at size h, its
//! baseline a fifth of h above the box's bottom, each glyph the blank font's advance of 0.5 em, the
//! space (U+0020) last and not counted, scaled along by s = A / (0.5 h n), so the n characters fill
//! the box. One `cm` a word holds the scale, the page's quarter turn and the pixel-to-point scale:
//!
//! ```text
//! [a c e]   [kx 0  0] [u.x v.x Cx] [s 0 0]
//! [b d f] = [0  ky 0] [u.y v.y Cy] [0 1 0]
//! ```
//!
//! with u = (m11, m12) along the text and v = (m21, m22) down it (the matrix of 37681), C the box's
//! corner where the text starts, kx = 72 / dpi_x and ky = 72 / dpi_y.
//!
//! Everything is checked and charged before the page starts ([`prepare`], on a trial budget, added
//! only when the whole layer fits); past the page's 64 MiB of content or a cap of the PDF the layer is
//! dropped (`dropped: work`), never the page. A word is charged from its number of characters before
//! anything of it is looked up, and no run of it is ever built: [`walk`] goes through its glyphs one
//! at a time, to count its runs, to plan its fonts and, in the open page, to fill one [`RunRoom`]
//! reserved before the page, so [`draw`] asks for no memory and cannot fail on a word [`prepare`]
//! kept. It holds no `?`, `unwrap`, index or early return *(Claude's calls, spec 0001 §3b and §8's
//! memory)*.

use std::fmt;

use krilla::geom::Transform;
use krilla::paint::Fill;
use krilla::surface::Surface;
use krilla::text::Font as KrillaFont;

use super::budget::{Budget, Cap, Content, OverCap};
use super::fonts::{FontPlan, Fonts};
use super::marks::{Grid, points};
use super::unicode;
use crate::font::{Faces, Font, MAX_RUN_GLYPHS, RunRoom};
use crate::limits;
use crate::textlayer::{Dropped, Fault, Layer, Matrix, Place, Rect, TextLayer};

/// The blank font's advance, in ems (500 of 1000 units, spec 0001 §3d).
const ADVANCE: f32 = 0.5;
/// The baseline, as a share of the box's height from its top: a fifth of it above the bottom.
const BASELINE: f64 = 0.8;
/// Numbers of a word's `cm`.
const CM_NUMBERS: u64 = 6;
/// Numbers of a run besides its glyphs' advances: its origin and size.
const RUN_NUMBERS: u64 = 3;
/// The layer's fill, set once in our calls: black, its three numbers and one operator.
const FILL: Content = Content {
    numbers: 3,
    glyphs: 0,
    runs: 1,
};
/// Bytes of a character in UTF-8, at the most.
const CHAR_BYTES: u64 = 4;

/// Past the page's 64 MiB of content (spec 0001 §8, "the page content of the marks and of the text
/// layer").
pub(super) const CONTENT: Dropped = Dropped {
    fault: Fault::Work,
    detail: "the page content (64 MiB)",
};
/// No memory for the words kept from charging to drawing, or for the room a run is drawn from.
const MEMORY: Dropped = Dropped {
    fault: Fault::Work,
    detail: "no memory for the layer",
};
/// A word's glyphs not the same on the walk that plans its fonts as on the one that counted its
/// runs, or the words kept not the same on the pass that keeps them as on the one that charged
/// them: a bug, which [`walk`] and [`kept_words`] being the same on the same words rule out.
const CHANGED: Dropped = Dropped {
    fault: Fault::Work,
    detail: "a word's glyphs changed between its charges (a bug)",
};

/// Past a cap of the PDF: the cap, in the detail (the report says `work`).
pub(super) fn over(over: OverCap) -> Dropped {
    Dropped {
        fault: Fault::Work,
        detail: match over.cap {
            Cap::PdfBytes => "the PDF's bytes (spec 0001 §8)",
            Cap::ObjectBytes => "the memory of the PDF's objects (spec 0001 §8)",
            Cap::Objects => "the PDF's objects (spec 0001 §8)",
            Cap::Fonts => "the PDF's fonts (spec 0001 §8)",
            Cap::Pixels => "the file's pixels (spec 0001 §8)",
        },
    }
}

/// What became of a picture page's text layer: the report's `text_layer` (spec 0001 §5) but `emf`,
/// which is a vector page's and not this type's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayerState {
    /// No text of the layer in the PDF (`none`): a page without both tags, a layer of no word, or
    /// one none of whose words can be drawn, which `words_skipped` counts *(Claude's call: the PDF
    /// holds no text, so a caller must not read "drawn")*.
    NoText,
    /// The layer is in the PDF (`drawn`), a word at least; some of its words may be skipped.
    Drawn,
    /// The layer is not in the PDF (`dropped: <reason>`): the reader's fault, or `work` when it
    /// would pass a cap of §8.
    Dropped(Dropped),
}

impl fmt::Display for LayerState {
    /// The report's words: `none`, `drawn`, `dropped: <reason>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayerState::NoText => f.write_str("none"),
            LayerState::Drawn => f.write_str("drawn"),
            LayerState::Dropped(d) => write!(f, "dropped: {}", d.fault),
        }
    }
}

/// A page's text layer for the report (spec 0001 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerFact {
    /// `text_layer`.
    pub state: LayerState,
    /// Words in the PDF (not in the report; for the tests and the census): those kept, each of
    /// which is drawn.
    pub words_drawn: u64,
    /// `words_moved`: words drawn in their line's box, their own being wholly outside the page.
    pub words_moved: u64,
    /// `words_skipped`: words with nothing to draw (no character, no box on the page, a scale that
    /// draws nothing, or a run past §3d's numbers).
    pub words_skipped: u64,
}

impl LayerFact {
    /// No layer, nothing counted. A dropped layer counts nothing either *(Claude's call: nothing
    /// of it is in the PDF)*.
    #[must_use]
    pub fn of(state: LayerState) -> LayerFact {
        LayerFact {
            state,
            words_drawn: 0,
            words_moved: 0,
            words_skipped: 0,
        }
    }
}

/// A word to draw, every number checked: its `cm`, its run's size and baseline, and where its
/// characters end in [`Prepared::text`]. 36 bytes.
#[derive(Debug, Clone, Copy)]
struct Placed {
    at: Transform,
    size: f32,
    baseline: f32,
    end: u32,
}

/// The words of a page's layer to draw, charged, with their characters one after the other, and the
/// room their runs are drawn from (only when a word is kept).
#[derive(Debug, Default)]
pub(super) struct Prepared {
    words: Vec<Placed>,
    text: String,
    room: Option<RunRoom>,
}

impl Prepared {
    /// Room for exactly the `words` kept and their `text` bytes, counted by the first pass of
    /// [`charge`], reserved exact once, so it never grows. Kept words are bounded by the page's
    /// content: at the most what 64 MiB holds at the least a word costs (460 bytes: a character and
    /// the space in one run), and characters at the most a tenth of 64 MiB (40 bytes a glyph against
    /// at most 4 a character); past either, which the charges rule out, no memory.
    fn reserved(words: u64, text: u64) -> Result<Prepared, Dropped> {
        let page = limits::MAX_PAGE_CONTENT_BYTES;
        let most_words = page / word_cost(2, 1).bytes();
        let most_text = page / word_glyph().bytes() * CHAR_BYTES;
        if words > most_words || text > most_text {
            return Err(MEMORY);
        }
        let words = usize::try_from(words).map_err(|_| MEMORY)?;
        let text = usize::try_from(text).map_err(|_| MEMORY)?;
        let mut prepared = Prepared::default();
        prepared
            .words
            .try_reserve_exact(words)
            .map_err(|_| MEMORY)?;
        prepared.text.try_reserve_exact(text).map_err(|_| MEMORY)?;
        Ok(prepared)
    }

    /// Keeps a word inside the room [`Prepared::reserved`] made: past it, no memory, never a grown
    /// buffer.
    fn keep(&mut self, chars: &str, kept: &Kept) -> Result<(), Dropped> {
        let end = self.text.len().checked_add(chars.len()).ok_or(MEMORY)?;
        if self.words.len() >= self.words.capacity() || end > self.text.capacity() {
            return Err(MEMORY);
        }
        let end = u32::try_from(end).map_err(|_| MEMORY)?;
        self.text.push_str(chars);
        self.words.push(Placed {
            at: kept.at,
            size: kept.size,
            baseline: kept.baseline,
            end,
        });
        Ok(())
    }

    /// Words to draw.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.words.len()
    }
}

/// A word's content by the estimate (spec 0001 §8): its `cm`, each run's origin and size, each
/// glyph its advance and itself, its runs and the `q`/`Q` around them.
fn word_cost(glyphs: u64, runs: u64) -> Content {
    Content {
        numbers: CM_NUMBERS
            .saturating_add(RUN_NUMBERS.saturating_mul(runs))
            .saturating_add(glyphs),
        glyphs,
        runs: runs.saturating_add(1),
    }
}

/// What a glyph adds to a word's content: its advance and itself (40 bytes).
fn word_glyph() -> Content {
    Content {
        numbers: 1,
        glyphs: 1,
        runs: 0,
    }
}

/// What the writer lends the layer: its budget, its fonts and glyphs charged, the file's faces
/// (whose blank fonts the layer draws in).
pub(super) struct Writing<'a> {
    pub(super) budget: &'a mut Budget,
    pub(super) fonts: &'a mut Fonts,
    pub(super) faces: &'a mut Faces,
}

/// Checks, charges and keeps the words of `layer` on a page of `grid` ([`Grid::ok`]) whose content so
/// far is `content` bytes by the estimate (its picture's, already in the budget). Returns the words
/// to draw, the fact, and the page's content with the layer's, from which the marks go on.
///
/// The charges, all on a trial copy of the budget and put back only when the whole layer fits (to
/// all sums or none): per word in 37679's order its content against the page's 64 MiB (first the
/// least it can be from its number of characters, then what its runs make it), then the PDF's
/// bytes, then its blank fonts and new glyphs; then the fill once. Past one: the layer is dropped
/// (`work`) and nothing is charged. A layer of which no word is kept is `none` and charges nothing.
pub(super) fn prepare(
    layer: &TextLayer,
    grid: Grid,
    content: u64,
    w: Writing<'_>,
) -> (Prepared, LayerFact, u64) {
    let read = match layer {
        TextLayer::None => {
            return (
                Prepared::default(),
                LayerFact::of(LayerState::NoText),
                content,
            );
        }
        TextLayer::Dropped(d) => {
            let fact = LayerFact::of(LayerState::Dropped(*d));
            return (Prepared::default(), fact, content);
        }
        TextLayer::Read(read) if read.is_empty() => {
            return (
                Prepared::default(),
                LayerFact::of(LayerState::NoText),
                content,
            );
        }
        TextLayer::Read(read) => read,
    };
    match charge(read, grid, content, w) {
        Ok((prepared, fact, sum)) => (prepared, fact, sum),
        Err(dropped) => (
            Prepared::default(),
            LayerFact::of(LayerState::Dropped(dropped)),
            content,
        ),
    }
}

/// [`prepare`] of a layer with words, in two passes over its words that share [`kept_words`], so
/// they cannot disagree on which are kept: the first charges the kept words on the trial budget and
/// counts them and their bytes, storing nothing; the second keeps them in a room reserved exact for
/// that count, so the room holds only kept words, never the skipped ones.
fn charge(
    layer: &Layer,
    grid: Grid,
    content: u64,
    w: Writing<'_>,
) -> Result<(Prepared, LayerFact, u64), Dropped> {
    let mut trial = w.budget.clone();
    let mut plan = FontPlan::default();
    let fonts: &Fonts = w.fonts;
    let tally = kept_words(layer, grid, content, w.faces, |faces, chars, kept| {
        trial.charge_content(kept.cost).map_err(over)?;
        plan_word(chars, fonts, faces, &mut trial, &mut plan)
    })?;
    if tally.kept == 0 {
        // Nothing kept, so nothing charged: the page is as without a layer.
        let fact = LayerFact {
            words_skipped: tally.skipped,
            ..LayerFact::of(LayerState::NoText)
        };
        return Ok((Prepared::default(), fact, content));
    }
    let sum = tally.sum.saturating_add(FILL.bytes());
    if sum > limits::MAX_PAGE_CONTENT_BYTES {
        return Err(CONTENT);
    }
    trial.charge_content(FILL).map_err(over)?;
    let mut prepared = Prepared::reserved(tally.kept, tally.text)?;
    let again = kept_words(layer, grid, content, w.faces, |_, chars, kept| {
        prepared.keep(chars, kept)
    })?;
    if again != tally {
        return Err(CHANGED);
    }
    prepared.room = Some(RunRoom::new(tally.longest).ok_or(MEMORY)?);
    *w.budget = trial;
    w.fonts.add(plan);
    let fact = LayerFact {
        state: LayerState::Drawn,
        words_drawn: tally.kept,
        words_moved: tally.moved,
        words_skipped: tally.skipped,
    };
    Ok((prepared, fact, sum))
}

/// A word [`kept_words`] keeps: its `cm`, size and baseline, and its content by the estimate.
#[derive(Debug, Clone, Copy)]
struct Kept {
    at: Transform,
    size: f32,
    baseline: f32,
    cost: Content,
}

/// What a pass of [`kept_words`] counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tally {
    /// Words kept.
    kept: u64,
    /// Of them, drawn in their line's box.
    moved: u64,
    /// Words skipped: the reader's and those with nothing to draw.
    skipped: u64,
    /// Their bytes of UTF-8.
    text: u64,
    /// The page's content with them.
    sum: u64,
    /// The most glyphs a run of a kept word has: the room the page's runs are drawn from.
    longest: usize,
}

/// The one rule of which words of `layer` are kept, both passes of [`charge`] walk it: in 37679's
/// order, a word is skipped when the reader skipped it (no character, no box on the page), when its
/// geometry fails ([`geometry`], the pen's rule among them), or when it does not walk
/// ([`count_runs`]); its content is checked against the page's 64 MiB, first the least it can be
/// from its number of characters (before a glyph of it is looked up), then what its runs make it
/// (past either, the layer is dropped). `on` is given each kept word, with the faces, and its error
/// drops the layer.
fn kept_words(
    layer: &Layer,
    grid: Grid,
    content: u64,
    faces: &mut Faces,
    mut on: impl FnMut(&mut Faces, &str, &Kept) -> Result<(), Dropped>,
) -> Result<Tally, Dropped> {
    let scale = [72.0 / grid.dpi_x, 72.0 / grid.dpi_y];
    let matrix = layer.matrix();
    let mut tally = Tally {
        kept: 0,
        moved: 0,
        skipped: layer.counts().skipped,
        text: 0,
        sum: content,
        longest: 0,
    };
    for (chars, word) in layer.words() {
        // The reader's skipped, already in its count.
        if chars.is_empty() || word.place == Place::Off {
            continue;
        }
        let n = chars.chars().count();
        let glyphs = (n as u64).saturating_add(1);
        let Some((at, size, baseline)) = geometry(word.rect, matrix, scale, n) else {
            tally.skipped = tally.skipped.saturating_add(1);
            continue;
        };
        // The least the word can cost, from its characters alone, before a glyph of it is looked
        // up: one run a 16 383 glyphs.
        let least = word_cost(glyphs, glyphs.div_ceil(MAX_RUN_GLYPHS as u64));
        if tally.sum.saturating_add(least.bytes()) > limits::MAX_PAGE_CONTENT_BYTES {
            return Err(CONTENT);
        }
        let Some(runs) = count_runs(chars, faces) else {
            tally.skipped = tally.skipped.saturating_add(1);
            continue;
        };
        let cost = word_cost(glyphs, runs);
        tally.sum = tally.sum.saturating_add(cost.bytes());
        if tally.sum > limits::MAX_PAGE_CONTENT_BYTES {
            return Err(CONTENT);
        }
        let kept = Kept {
            at,
            size,
            baseline,
            cost,
        };
        on(faces, chars, &kept)?;
        tally.kept = tally.kept.saturating_add(1);
        tally.text = tally.text.saturating_add(chars.len() as u64);
        if word.place == Place::Moved {
            tally.moved = tally.moved.saturating_add(1);
        }
        tally.longest = tally.longest.max(n.saturating_add(1).min(MAX_RUN_GLYPHS));
    }
    Ok(tally)
}

/// A word's `cm`, size and baseline (the module's matrix), every number checked as spec 0001 §3d
/// asks: each finite and at most 1 000 000, under 1e-6 written as 0, every entry of the `cm`
/// times the size too, and the pen after the word's last glyph, 0.5 × size × (n + 1). `None` when
/// one fails, when the box has no side, or when the `cm`'s determinant is 0 once its entries are (a
/// scale too small): the word draws nothing.
fn geometry(rect: Rect, m: Matrix, [kx, ky]: [f64; 2], n: usize) -> Option<(Transform, f32, f32)> {
    let (u, v) = (
        (f64::from(m.m11), f64::from(m.m12)),
        (f64::from(m.m21), f64::from(m.m22)),
    );
    let (width, height) = (f64::from(rect.width()), f64::from(rect.height()));
    let (along, h) = if m.m11 != 0 {
        (width, height)
    } else {
        (height, width)
    };
    if along <= 0.0 || h <= 0.0 || n == 0 {
        return None;
    }
    let s = along / (f64::from(ADVANCE) * h * n as f64);
    let cx = f64::from(if u.0 + v.0 > 0.0 { rect.x0 } else { rect.x1 });
    let cy = f64::from(if u.1 + v.1 > 0.0 { rect.y0 } else { rect.y1 });
    let entries = [
        kx * u.0 * s,
        ky * u.1 * s,
        kx * v.0,
        ky * v.1,
        kx * cx,
        ky * cy,
    ];
    let mut t = [0.0f32; 6];
    for (slot, v) in t.iter_mut().zip(entries) {
        *slot = points(v)?;
    }
    let size = points(h)?;
    let baseline = points(BASELINE * h)?;
    // The product of the `cm` and the run's size, as krilla writes the text matrix under it.
    for v in t.iter().take(4) {
        points(f64::from(*v) * f64::from(size))?;
    }
    // The pen past the last glyph (the space): every run's origin and pen is at most it.
    points(f64::from(ADVANCE) * f64::from(size) * (n as f64 + 1.0))?;
    let [a, b, c, d, e, f] = t;
    if f64::from(a) * f64::from(d) - f64::from(b) * f64::from(c) == 0.0 || size == 0.0 {
        return None;
    }
    Some((Transform::from_row(a, b, c, d, e, f), size, baseline))
}

/// A glyph of a word, as [`walk`] gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Step {
    /// Its blank font, 0 first.
    font: usize,
    /// Its glyph in that font.
    id: u16,
    /// Its character, through §3d's filter.
    c: char,
    /// Whether a run starts at it: the word's first glyph, a change of blank font, or after
    /// [`MAX_RUN_GLYPHS`].
    starts: bool,
    /// Its place in the word, 0 first: its run's origin is 0.5 em a glyph before it.
    at: usize,
}

/// Walks the glyphs of a word's characters `chars` (each ≥ U+0020): each character through §3d's
/// filter, then the space, each its blank font's glyph, checked as [`Font::run`] checks it; `each`
/// is given each glyph's font and [`Step`], and stops the walk with `false`. `false` when a
/// character has no blank glyph (past the 17th blank font), when a glyph is one a run may not hold,
/// or when `each` stopped. It builds nothing: the only memory asked for is the blank map's place for
/// a character new to it. The same characters walk the same way every time.
fn walk(chars: &str, faces: &mut Faces, mut each: impl FnMut(&Font, Step) -> bool) -> bool {
    let mut current = None;
    let mut in_run = 0usize;
    for (at, c) in chars.chars().map(unicode::filter).chain([' ']).enumerate() {
        let Some((font, id)) = faces.blank(c) else {
            return false;
        };
        let Some(blank) = faces.blank_font(font) else {
            return false;
        };
        if !blank.takes(id, c) {
            return false;
        }
        let starts = current != Some(font) || in_run >= MAX_RUN_GLYPHS;
        if starts {
            current = Some(font);
            in_run = 0;
        }
        in_run = in_run.saturating_add(1);
        let step = Step {
            font,
            id,
            c,
            starts,
            at,
        };
        if !each(blank, step) {
            return false;
        }
    }
    true
}

/// The runs of a word ([`walk`]); `None` when it does not walk.
fn count_runs(chars: &str, faces: &mut Faces) -> Option<u64> {
    let mut runs = 0u64;
    walk(chars, faces, |_, step| {
        if step.starts {
            runs = runs.saturating_add(1);
        }
        true
    })
    .then_some(runs)
}

/// Plans a word's blank fonts and new glyphs on `trial` ([`Fonts::plan_ids`]), a glyph at a time.
fn plan_word(
    chars: &str,
    fonts: &Fonts,
    faces: &mut Faces,
    trial: &mut Budget,
    plan: &mut FontPlan,
) -> Result<(), Dropped> {
    let mut passed = None;
    let walked = walk(chars, faces, |font, step| {
        let ids = [u32::from(step.id)];
        match fonts.plan_ids(trial, font.krilla_font(), font.font_file_bytes(), ids, plan) {
            Ok(()) => true,
            Err(cap) => {
                passed = Some(cap);
                false
            }
        }
    });
    match passed {
        Some(cap) => Err(over(cap)),
        None if walked => Ok(()),
        None => Err(CHANGED),
    }
}

/// Draws the prepared words, in order, in the open page: the fill black once, then each word's
/// runs under its `cm`, pushed and popped around them, each filled into the room reserved before
/// the page ([`RunRoom`]), so nothing here asks for memory. No `?`, `unwrap`, index or early
/// return.
pub(super) fn draw(surface: &mut Surface<'_>, prepared: &mut Prepared, faces: &mut Faces) {
    let Prepared { words, text, room } = prepared;
    if let Some(room) = room.as_mut() {
        surface.set_fill(Some(Fill::default()));
        surface.set_stroke(None);
        let mut start = 0usize;
        for word in words.iter() {
            let end = word.end as usize;
            if let Some(chars) = text.get(start..end) {
                surface.push_transform(&word.at);
                draw_word(surface, room, chars, word, faces);
                surface.pop();
            }
            start = end;
        }
        surface.set_fill(None);
    }
}

/// One word's runs, each drawn from `room` at its first glyph once the next run starts or the word
/// ends.
fn draw_word(
    surface: &mut Surface<'_>,
    room: &mut RunRoom,
    chars: &str,
    word: &Placed,
    faces: &mut Faces,
) {
    let (size, baseline) = (word.size, word.baseline);
    // In range: `geometry` checked the pen past the last glyph.
    let origin = |first: usize| {
        let x = f64::from(ADVANCE) * f64::from(size) * first as f64;
        (points(x).unwrap_or(0.0), baseline)
    };
    let mut held: Option<(KrillaFont, usize)> = None;
    room.clear();
    walk(chars, faces, |font, step| {
        if step.starts {
            if let Some((krilla, first)) = held.take() {
                room.draw(surface, &krilla, origin(first), size);
            }
            room.clear();
            held = Some((font.krilla_font().clone(), step.at));
        }
        room.push(font, step.id, step.c, ADVANCE)
    });
    if let Some((krilla, first)) = held {
        room.draw(surface, &krilla, origin(first), size);
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

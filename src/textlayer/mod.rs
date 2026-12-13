//! The text of a picture page (spec 0001 §3b, MDI-FORMAT §4): tag 37679's words and tag 37681's
//! boxes read into a checked, typed [`Layer`], or the named [`Fault`] that drops it. Nothing here
//! draws: the scale, baseline and glyphs are the drawing's; this module gives it every word's
//! characters, its box in page pixels and the page's [`Matrix`], so the drawing needs nothing more
//! from the bytes.
//!
//! Nothing in 37679 or 37681 refuses a page. On the first fault the layer is dropped
//! ([`TextLayer::Dropped`]); a fault of 37679 also makes the report's `modi_text` null
//! ([`ModiText::Unreadable`]), while a fault of 37681 keeps the words for the report
//! ([`ModiText::Text`]).

mod positions;
mod text;

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

use std::fmt;

use crate::container::{Page, PageKind, Reason, Tag};

/// Reads the text of a file's pages, in order: it holds the file's total of 37681 inflated (spec
/// 0001 §8, 1 GiB; past it every later layer is dropped, `work`).
#[derive(Debug, Clone, Default)]
pub struct Reader {
    inflated: positions::Inflated,
}

impl Reader {
    /// A reader for one file.
    #[must_use]
    pub fn new() -> Reader {
        Reader::default()
    }

    /// Bytes of 37681 the file's streams have inflated so far.
    #[must_use]
    pub fn inflated(&self) -> u64 {
        self.inflated.total
    }

    /// A page's `modi_text` and text layer.
    pub fn read_page<'a>(&mut self, page: &Page<'a>) -> PageText<'a> {
        self.read(
            page.kind,
            page.width,
            page.height,
            page.text,
            page.positions,
        )
    }

    /// The same, of a page of `kind`, `width` × `height` pixels, with tags 37679 and 37681 as the
    /// container gives them. A vector page, or a page without both tags, has no layer; 37681 is
    /// then not read.
    pub fn read<'a>(
        &mut self,
        kind: PageKind,
        width: u32,
        height: u32,
        text: Tag<'a>,
        positions: Tag<'a>,
    ) -> PageText<'a> {
        let modi_text = ModiText::of(text);
        let layer = match (kind, modi_text, positions) {
            (PageKind::Vector, _, _) | (_, ModiText::Absent, _) | (_, _, Tag::Absent) => {
                TextLayer::None
            }
            (_, ModiText::Unreadable(d), _) => TextLayer::Dropped(d),
            (_, ModiText::Text(_), Tag::Unreadable(why)) => TextLayer::Dropped(unreadable(why)),
            (_, ModiText::Text(t), Tag::Present(value)) => {
                match self.layer(t, value, width, height) {
                    Ok(l) => TextLayer::Read(l),
                    Err(d) => TextLayer::Dropped(d),
                }
            }
        };
        PageText { modi_text, layer }
    }

    /// The layer of a readable text and 37681's value, or its first fault.
    fn layer(
        &mut self,
        text: &str,
        value: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Layer, Dropped> {
        let x = positions::inflate(value, &mut self.inflated)?;
        let head = positions::head(&x)?;
        let n = text::counts(text);
        if !positions::counts_match(&head, &n) {
            return Err(Dropped {
                fault: Fault::Counts,
                detail: "W, L or C is not the text's",
            });
        }
        let (kept, mut words) = text::words(text, &n)?;
        let mut counts = positions::join(&x, &head, n.zones, &mut words, width, height)?;
        drop(x);
        // More than 1 word in 10 wholly outside the page.
        if counts.outside.saturating_mul(10) > n.words {
            return Err(Dropped {
                fault: Fault::Outside,
                detail: "over 1 word in 10 outside the page",
            });
        }
        counts.skipped = word_texts(&kept, &words)
            .filter(|(s, w)| s.is_empty() || w.place == Place::Off)
            .count() as u64;
        Ok(Layer {
            text: kept,
            words,
            matrix: head.matrix,
            lines: head.lines,
            zones: u32::try_from(n.zones).unwrap_or(u32::MAX),
            counts,
        })
    }
}

/// Each word with its characters in `text` (the words' kept characters, one after the other).
fn word_texts<'a>(text: &'a str, words: &'a [Word]) -> impl Iterator<Item = (&'a str, &'a Word)> {
    let mut start = 0usize;
    words.iter().map(move |w| {
        let end = usize::try_from(w.end).unwrap_or(usize::MAX);
        let s = text.get(start..end).unwrap_or_default();
        start = end;
        (s, w)
    })
}

/// The most a matrix element may be off -1, 0 or 1 (§3b: "a multiple of 90 degrees (0.001)").
pub const MATRIX_TOLERANCE: f32 = 0.001;
/// The most |dx| or |dy| of the matrix may be, in page pixels (§3b).
pub const MAX_MATRIX_SHIFT: f32 = 100_000.0;

/// Why a page's text layer is dropped: the report's name after `dropped:` (spec 0001 §3b's list of
/// faults; the names are *Claude's call*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fault {
    /// The container found the tag unreadable: twice, of another type, or outside the file.
    Tag,
    /// A cap of spec 0001 §8: a tag over 16 MiB or past the file's sum of text and marks tags, 37681
    /// inflated over 16 MiB, the file's 1 GiB of 37681 inflated, or no memory for the words.
    Work,
    /// 37679's head: under 6 bytes, or its first u16 is not 1.
    TextHead,
    /// 37679's length runs past the value.
    TextLength,
    /// 37679 holds a NUL before its last byte.
    TextNul,
    /// 37679's text is not UTF-8.
    TextUtf8,
    /// 37681's 20-byte head is not `2, length, 1, ffffffff, 0`.
    Head,
    /// 37681's zlib stream is not complete, not of the stated length, or not all of the value.
    Zlib,
    /// 37681's version is neither 0x01010003 nor 0x01000002.
    Version,
    /// One of 37681's constants (64, 63, 40) or zero dwords is not.
    Constant,
    /// 37681's words W, lines L or characters C are not 37679's.
    Counts,
    /// A read past the end of the inflated 37681.
    Short,
    /// The tail of version 0x01010003 (its repeated n, font indices, repeated W, or an end that is not
    /// 4 or 5 bytes), or bytes after version 0x01000002's last confidence.
    Tail,
    /// The zone boxes' bounds are not the line boxes' bounds.
    Zones,
    /// The matrix is not a quarter turn (within 0.001), not finite, or shifts over 100 000 pixels.
    Matrix,
    /// More than 1 word in 10 lies wholly outside the page.
    Outside,
}

impl Fault {
    /// The name in the report.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Fault::Tag => "tag",
            Fault::Work => "work",
            Fault::TextHead => "text-head",
            Fault::TextLength => "text-length",
            Fault::TextNul => "text-nul",
            Fault::TextUtf8 => "text-utf8",
            Fault::Head => "head",
            Fault::Zlib => "zlib",
            Fault::Version => "version",
            Fault::Constant => "constant",
            Fault::Counts => "counts",
            Fault::Short => "short",
            Fault::Tail => "tail",
            Fault::Zones => "zones",
            Fault::Matrix => "matrix",
            Fault::Outside => "outside",
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A fault and the rule it met, in words (never bytes of the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    /// The report's name.
    pub fault: Fault,
    /// The rule met.
    pub detail: &'static str,
}

/// Tag 37679 of a page, for the report's `modi_text`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModiText<'a> {
    /// The page has no tag 37679 (`modi_text` null).
    Absent,
    /// The tag cannot be read (`modi_text` null): its fault.
    Unreadable(Dropped),
    /// The text, its one closing NUL taken off; control characters are kept (the report escapes
    /// them).
    Text(&'a str),
}

impl fmt::Debug for ModiText<'_> {
    /// Shows the text's length, never the text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModiText::Absent => f.write_str("Absent"),
            ModiText::Unreadable(d) => write!(f, "Unreadable({d:?})"),
            ModiText::Text(t) => write!(f, "Text({} bytes)", t.len()),
        }
    }
}

impl<'a> ModiText<'a> {
    /// Tag 37679 as the container gives it.
    #[must_use]
    pub fn of(tag: Tag<'a>) -> ModiText<'a> {
        match tag {
            Tag::Absent => ModiText::Absent,
            Tag::Unreadable(why) => ModiText::Unreadable(unreadable(why)),
            Tag::Present(value) => match text::modi_text(value) {
                Ok(t) => ModiText::Text(t),
                Err(d) => ModiText::Unreadable(d),
            },
        }
    }
}

/// The fault of a tag the container found unreadable (`src/container/page.rs`): its caps are
/// `work` (spec 0001 §8's row), the rest `tag`.
fn unreadable(why: Reason) -> Dropped {
    let fault = if why.is_cap() {
        Fault::Work
    } else {
        Fault::Tag
    };
    Dropped {
        fault,
        detail: why.as_str(),
    }
}

/// The text layer of a page.
#[derive(Debug, Clone, PartialEq)]
pub enum TextLayer {
    /// No layer: a vector page, or a page without both tags (the report's `none`).
    None,
    /// The layer read (it may hold no word: the report's `none` then).
    Read(Layer),
    /// The layer dropped on its first fault; the page is kept.
    Dropped(Dropped),
}

/// What a page's tags 37679 and 37681 give.
#[derive(Debug, Clone, PartialEq)]
pub struct PageText<'a> {
    /// Tag 37679 for the report.
    pub modi_text: ModiText<'a>,
    /// The layer.
    pub layer: TextLayer,
}

/// A box in page pixels (tags 256 and 257, origin top left), after the matrix and clipped to the
/// page: x0 ≤ x1 ≤ the page's width, y0 ≤ y1 ≤ its height. Half-open: a box of MDI-FORMAT §4 whose
/// inclusive edges are x0 and x1 covers \[x0, x1 + 1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub x0: u32,
    /// Top edge.
    pub y0: u32,
    /// Right edge (exclusive).
    pub x1: u32,
    /// Bottom edge (exclusive).
    pub y1: u32,
}

impl Rect {
    /// Pixels across.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.x1.saturating_sub(self.x0)
    }

    /// Pixels down.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.y1.saturating_sub(self.y0)
    }
}

/// The matrix of 37681 (MDI-FORMAT §4) as checked: a quarter turn and a shift. A point (x, y) of a
/// box goes to x' = m11 x + m21 y + dx, y' = m12 x + m22 y + dy. A word's text runs along (m11, m12)
/// in page pixels; its box's width along the text is the [`Rect`]'s width when m11 is not 0, else
/// its height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Matrix {
    /// -1, 0 or 1.
    pub m11: i8,
    /// -1, 0 or 1.
    pub m12: i8,
    /// -1, 0 or 1.
    pub m21: i8,
    /// -1, 0 or 1.
    pub m22: i8,
    /// The shift across, rounded to a whole pixel *(Claude's call)*; at most 100 000 either way.
    pub dx: i32,
    /// The shift down, the same.
    pub dy: i32,
}

impl Matrix {
    /// No turn, no shift.
    pub const IDENTITY: Matrix = Matrix {
        m11: 1,
        m12: 0,
        m21: 0,
        m22: 1,
        dx: 0,
        dy: 0,
    };
}

/// Which box a word is placed in (spec 0001 §3b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// Its own box.
    Own,
    /// Its own box is empty (a width or height field of 0): its line's box.
    Line,
    /// Its own box is empty and its line's is empty too, absent (after the last LF) or off the
    /// page: its own.
    OwnEmpty,
    /// Its own box is wholly outside the page: its line's box (`words_moved`).
    Moved,
    /// Not drawn, its [`Rect`] zero, counted in `words_skipped`: its own box is wholly outside the
    /// page and its line's box is empty, absent or off the page *(Claude's call: an empty line box
    /// gives no width to draw in)*; or, for an empty word, neither box is on the page.
    Off,
}

/// One word of 37679 with its box of 37681. Its characters are in [`Layer::words`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    /// Where its characters end in the layer's text.
    end: u32,
    /// Its box (see [`Place`]).
    pub rect: Rect,
    /// Its line: the number of LF before it in 37679.
    pub line: u32,
    /// Its zone: the number of CR before it in 37679.
    pub zone: u32,
    /// Which box it is in.
    pub place: Place,
}

/// Counts for the report and the tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Words whose own box is empty (a width or height field of 0).
    pub empty: u64,
    /// Words moved to their line's box from wholly outside the page (`words_moved`).
    pub moved: u64,
    /// Words whose own box is wholly outside the page, moved or not, and empty words whose line's
    /// box and own box are both off the page (the 1 in 10 rule's count).
    pub outside: u64,
    /// Words whose own box is partly outside the page: cut to it where drawn in it (for the
    /// census; not in the report).
    pub partly: u64,
    /// Words not drawn: no character ≥ U+0020, or [`Place::Off`] (the reader's part of
    /// `words_skipped`; a word whose advances sum to 0 is the drawing's).
    pub skipped: u64,
}

/// A page's text layer, read and checked; made only by [`Reader`], so its counts are its words'.
#[derive(Clone, PartialEq)]
pub struct Layer {
    /// Every word's characters ≥ U+0020, one word after the other.
    text: String,
    /// The words in 37679's order.
    words: Vec<Word>,
    /// The page's matrix.
    matrix: Matrix,
    /// Lines L (LF in 37679).
    lines: u32,
    /// Zones K (CR in 37679).
    zones: u32,
    /// The counts.
    counts: Counts,
}

impl fmt::Debug for Layer {
    /// Shows counts, never the text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layer")
            .field("text_bytes", &self.text.len())
            .field("words", &self.words.len())
            .field("matrix", &self.matrix)
            .field("lines", &self.lines)
            .field("zones", &self.zones)
            .field("counts", &self.counts)
            .finish()
    }
}

impl Layer {
    /// The words in order, each with its characters ≥ U+0020 (empty for a word of control
    /// characters only).
    pub fn words(&self) -> impl Iterator<Item = (&str, &Word)> {
        word_texts(&self.text, &self.words)
    }

    /// The page's matrix.
    #[must_use]
    pub fn matrix(&self) -> Matrix {
        self.matrix
    }

    /// Lines L (LF in 37679).
    #[must_use]
    pub fn lines(&self) -> u32 {
        self.lines
    }

    /// Zones K (CR in 37679).
    #[must_use]
    pub fn zones(&self) -> u32 {
        self.zones
    }

    /// The counts.
    #[must_use]
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Words W.
    #[must_use]
    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    /// No word.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

#[cfg(test)]
mod size {
    use super::Word;
    use crate::limits::TEXT_LAYER_WORD_BYTES;

    /// §8's memory line counts 32 bytes a word.
    #[test]
    fn a_word_is_32_bytes() {
        assert_eq!(std::mem::size_of::<Word>(), TEXT_LAYER_WORD_BYTES);
    }
}

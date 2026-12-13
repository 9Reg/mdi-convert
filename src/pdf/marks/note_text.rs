//! The charges of a text note's text (spec 0001 §3c, §8 rows "Text of notes drawn, per page" and
//! "Over the file: ... note text") and the fact of a note's text (§5, `notes`).
//!
//! A note's characters ([`NoteText::chars`], each paragraph end one) are checked against the
//! file's [`limits::MAX_FILE_NOTE_CHARS`], then the page's [`limits::MAX_PAGE_NOTE_CHARS`], before
//! the text is laid out, as the marks' drawn pixels are (the file's first) *(Claude's call)*; they
//! are added only when the text is built ([`NoteChars::commit`]), so a text left out for any reason
//! keeps no charge. Past the page's: this note's text and every later note's of the page are not
//! drawn; past the file's: of the file. Only the text: the notes' fills are drawn and charged as
//! every mark's. A note the reader cut at its own 1 000 000 characters ([`Plain::Cut`], at or over
//! the page's cap) is not drawn either, and charges nothing: the later notes go on *(Claude's call)*.

use std::fmt;

use super::Miss;
use crate::draw::FontUse;
use crate::limits;
use crate::marks::Fault;
use crate::marks::layout::Overflow;
use crate::marks::rtf::{NoteText, Plain};

/// A note's text past the page's characters.
pub(super) const PAGE_CHARS: Miss = (Fault::Work, "the page's note text (50 000 characters)");
/// A note's text past the file's characters.
pub(super) const FILE_CHARS: Miss = (Fault::Work, "the file's note text (10 000 000 characters)");
/// A note's text the reader cut at its own 1 000 000 characters.
pub(super) const CUT: Miss = (Fault::Work, "a note's text past 1 000 000 characters");

/// The characters of notes' text drawn, on the page and in the file, and whether a cap was passed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct NoteChars {
    page: u64,
    file: u64,
    /// The page's cap was passed: no later note of the page has its text drawn.
    page_over: bool,
    /// The file's cap was passed: no later note of the file has its text drawn.
    file_over: bool,
}

/// A note's characters checked, to be added by [`NoteChars::commit`] once its text is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a checked charge is added only by `commit`"]
pub(super) struct CharCharge {
    page: u64,
    file: u64,
}

impl NoteChars {
    /// A new page: its characters start at 0 and its cap is not passed; the file's go on.
    pub(super) fn start_page(&mut self) {
        self.page = 0;
        self.page_over = false;
    }

    /// Checks `text`'s characters, charging nothing: `Err` with the report's fault and detail when
    /// the text is not drawn. Past a cap, it is noted passed (this and the later notes of the page,
    /// or of the file).
    pub(super) fn check(&mut self, text: &NoteText) -> Result<CharCharge, Miss> {
        if self.file_over {
            return Err(FILE_CHARS);
        }
        if self.page_over {
            return Err(PAGE_CHARS);
        }
        if text.reasons.contains(&Plain::Cut) {
            return Err(CUT);
        }
        let chars = u64::try_from(text.chars).unwrap_or(u64::MAX);
        let file = self.file.saturating_add(chars);
        if file > limits::MAX_FILE_NOTE_CHARS {
            self.file_over = true;
            return Err(FILE_CHARS);
        }
        let page = self.page.saturating_add(chars);
        if page > limits::MAX_PAGE_NOTE_CHARS {
            self.page_over = true;
            return Err(PAGE_CHARS);
        }
        Ok(CharCharge { page, file })
    }

    /// Adds a checked charge: the note's text is built and drawn.
    pub(super) fn commit(&mut self, charge: CharCharge) {
        self.page = charge.page;
        self.file = charge.file;
    }
}

/// What became of a note's text (spec 0001 §5, a note's entry). `Debug` shows neither the text nor
/// the face name.
#[derive(Clone, PartialEq, Eq)]
pub struct NoteFact {
    /// The text drawn, filtered (§3d), each paragraph ended by `\n` as the reader gives it; `None` when it is not drawn
    /// (a text not drawn is not held, so the facts stay within the page's 50 000 characters).
    pub text: Option<String>,
    /// Why the text is not drawn (the report's `work` and its detail); `None` when it is drawn.
    pub left_out: Option<(Fault, &'static str)>,
    /// Where the text runs past its box; `None` when it is not drawn.
    pub overflow: Option<Overflow>,
    /// Why the note is `plain`, each once, in the reader's order; empty is the shape seen.
    pub reasons: Vec<Plain>,
    /// Its lines, as laid out; 0 when it is not drawn.
    pub lines: u64,
    /// Characters drawn as the missing glyph (`missing_glyphs`).
    pub missing: u64,
    /// Characters the filter changed (`no_unicode`).
    pub no_unicode: u64,
    /// The page's `fonts` entry of the face drawn; `None` when the text is not drawn.
    pub font: Option<FontUse>,
    /// Tag 37680 has Tahoma and refused it: drawn in its replacement, the page's
    /// `embedded-font-missing` as a vector page's text reports it.
    pub embedded_missing: bool,
}

impl NoteFact {
    /// The fact of a text not drawn, for `why`: what the reader said of it (`plain`), nothing else.
    #[must_use]
    pub fn left_out(text: &NoteText, why: Miss) -> NoteFact {
        NoteFact {
            text: None,
            left_out: Some(why),
            overflow: None,
            reasons: text.reasons.clone(),
            lines: 0,
            missing: 0,
            no_unicode: 0,
            font: None,
            embedded_missing: false,
        }
    }

    /// The fact of a text a scale of 0 hides: drawn nowhere, with no fault. As a text left out, it
    /// says only what the reader said of it (`plain`): no overflow, line, missing glyph or font, as
    /// nothing of it is laid out *(Claude's call)*.
    #[must_use]
    pub fn hidden(text: &NoteText) -> NoteFact {
        NoteFact {
            text: None,
            left_out: None,
            overflow: None,
            reasons: text.reasons.clone(),
            lines: 0,
            missing: 0,
            no_unicode: 0,
            font: None,
            embedded_missing: false,
        }
    }

    /// Whether the text is drawn (the report's `drawn`): not left out, and held. A text under a
    /// transform whose scale krilla would get as 0 is neither: it draws nothing, with no fault
    /// *(Claude's call)*.
    #[must_use]
    pub fn drawn(&self) -> bool {
        self.left_out.is_none() && self.text.is_some()
    }
}

impl fmt::Debug for NoteFact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NoteFact")
            .field("chars", &self.text.as_ref().map(|t| t.chars().count()))
            .field("left_out", &self.left_out)
            .field("overflow", &self.overflow)
            .field("reasons", &self.reasons)
            .field("lines", &self.lines)
            .field("missing", &self.missing)
            .field("no_unicode", &self.no_unicode)
            .field("font", &self.font.as_ref().map(|u| u.found))
            .field("embedded_missing", &self.embedded_missing)
            .finish()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    /// A note of `chars` characters (its text is not looked at by the charge).
    fn note(chars: usize) -> NoteText {
        NoteText {
            text: String::new(),
            chars,
            reasons: Vec::new(),
        }
    }

    /// Checks and, if it fits, commits: whether the text is drawn.
    fn take(sums: &mut NoteChars, chars: usize) -> Result<(), Miss> {
        let charge = sums.check(&note(chars))?;
        sums.commit(charge);
        Ok(())
    }

    /// The page's cap, in characters.
    const PAGE: usize = 50_000;

    #[test]
    fn the_limits_are_those_of_section_8_and_the_reader_cuts_at_or_over_the_pages() {
        assert_eq!(limits::MAX_PAGE_NOTE_CHARS, 50_000);
        assert_eq!(limits::MAX_PAGE_NOTE_CHARS, PAGE as u64);
        assert_eq!(limits::MAX_FILE_NOTE_CHARS, 10_000_000);
        assert!(
            u64::try_from(crate::marks::rtf::MAX_CHARS).unwrap() >= limits::MAX_PAGE_NOTE_CHARS
        );
    }

    #[test]
    fn past_the_pages_characters_this_and_every_later_note_of_the_page_is_left_out() {
        let mut sums = NoteChars::default();
        assert_eq!(take(&mut sums, 30_000), Ok(()));
        assert_eq!(take(&mut sums, 20_000), Ok(()));
        assert_eq!(take(&mut sums, 1), Err(PAGE_CHARS));
        // A later note that would fit is left out too, and an empty one.
        assert_eq!(take(&mut sums, 0), Err(PAGE_CHARS));
        // The next page starts again; the file's sum goes on.
        sums.start_page();
        assert_eq!(take(&mut sums, PAGE), Ok(()));
        assert_eq!(sums.file, 2 * PAGE as u64);
    }

    #[test]
    fn one_note_past_the_page_s_cap_and_under_the_reader_s_is_the_page_s() {
        let mut sums = NoteChars::default();
        assert_eq!(take(&mut sums, PAGE + 1), Err(PAGE_CHARS));
        assert_eq!(take(&mut sums, 1), Err(PAGE_CHARS));
        assert_eq!(sums.file, 0);
    }

    #[test]
    fn past_the_files_characters_every_later_note_of_the_file_is_left_out() {
        let mut sums = NoteChars::default();
        for _ in 0..limits::MAX_FILE_NOTE_CHARS / limits::MAX_PAGE_NOTE_CHARS {
            sums.start_page();
            assert_eq!(take(&mut sums, PAGE), Ok(()));
        }
        sums.start_page();
        assert_eq!(take(&mut sums, 1), Err(FILE_CHARS));
        assert_eq!(take(&mut sums, 0), Err(FILE_CHARS));
        sums.start_page();
        assert_eq!(take(&mut sums, 0), Err(FILE_CHARS));
        assert_eq!(sums.file, limits::MAX_FILE_NOTE_CHARS);
    }

    #[test]
    fn a_text_checked_and_not_built_charges_nothing() {
        let mut sums = NoteChars::default();
        let _ = sums.check(&note(PAGE - 1)).unwrap();
        assert_eq!(sums, NoteChars::default());
        assert_eq!(take(&mut sums, PAGE), Ok(()));
    }

    #[test]
    fn a_text_the_reader_cut_is_left_out_alone_and_charges_nothing() {
        let mut sums = NoteChars::default();
        let mut cut = note(1_000_000);
        cut.reasons.push(Plain::Cut);
        assert_eq!(sums.check(&cut), Err(CUT));
        assert_eq!(sums, NoteChars::default());
        assert_eq!(take(&mut sums, 10), Ok(()));
        // A count past what a u64 holds saturates: past both caps.
        assert_eq!(sums.check(&note(usize::MAX)), Err(FILE_CHARS));
    }

    #[test]
    fn a_text_left_out_is_not_held_and_says_why() {
        let mut text = note(5);
        text.text = "hello".to_owned();
        text.reasons.push(Plain::Word);
        let fact = NoteFact::left_out(&text, PAGE_CHARS);
        assert!(!fact.drawn());
        assert_eq!(fact.text, None);
        assert_eq!(fact.left_out, Some(PAGE_CHARS));
        assert_eq!(fact.reasons, [Plain::Word]);
        assert_eq!(
            (fact.lines, fact.overflow, fact.font.is_none()),
            (0, None, true)
        );
        let shown = format!(
            "{:?}",
            NoteFact {
                text: Some("hello".to_owned()),
                left_out: None,
                ..fact
            }
        );
        assert!(
            !shown.contains("hello") && shown.contains("chars: Some(5)"),
            "{shown}"
        );
    }
}

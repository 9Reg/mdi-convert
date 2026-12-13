//! Tag 37679, the page's text (MDI-FORMAT §4): u16 1, u32 length, that many bytes of UTF-8 ending
//! in one NUL the length counts; and its words: runs of space, LF and CR separate them, anything
//! else is inside a word; a word's line is the number of LF before it, its zone the number of CR.

use super::{Dropped, Fault, Place, Rect, Word};
use crate::bytes::{slice, u16_at, u32_at};

/// Bytes of the head: u16 1, u32 length.
const HEAD_BYTES: u64 = 6;

fn dropped(fault: Fault, detail: &'static str) -> Dropped {
    Dropped { fault, detail }
}

/// The text of 37679's value, its one closing NUL taken off. Bytes after the length (0 to 2 NULs
/// pad the value) are not read. A text whose last byte is not NUL is taken as it is *(Claude's call:
/// §3b's faults do not name it; the reference reads it so)*.
pub(super) fn modi_text(value: &[u8]) -> Result<&str, Dropped> {
    let head = || dropped(Fault::TextHead, "head is not u16 1 and a u32 length");
    if u16_at(value, 0).ok_or_else(head)? != 1 {
        return Err(head());
    }
    let length = u64::from(u32_at(value, 2).ok_or_else(head)?);
    let bytes = slice(value, HEAD_BYTES, length)
        .ok_or_else(|| dropped(Fault::TextLength, "length runs past the value"))?;
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    if bytes.contains(&0) {
        return Err(dropped(Fault::TextNul, "NUL inside the text"));
    }
    std::str::from_utf8(bytes).map_err(|_| dropped(Fault::TextUtf8, "text is not UTF-8"))
}

/// Whether `c` separates words.
fn is_separator(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\r')
}

/// A text's counts, as 37681 states them, taken without allocating.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct TextCounts {
    /// Words W.
    pub words: u64,
    /// Characters C: the code points of the words, control characters (FF) counted.
    pub chars: u64,
    /// Lines L: LF.
    pub lines: u64,
    /// Zones K: CR.
    pub zones: u64,
    /// Bytes of the words' characters ≥ U+0020.
    pub kept_bytes: u64,
}

/// The counts of `text`.
pub(super) fn counts(text: &str) -> TextCounts {
    let mut n = TextCounts::default();
    let mut in_word = false;
    for c in text.chars() {
        match c {
            '\n' => n.lines += 1,
            '\r' => n.zones += 1,
            _ => {}
        }
        if is_separator(c) {
            in_word = false;
            continue;
        }
        if !in_word {
            n.words += 1;
            in_word = true;
        }
        n.chars += 1;
        if c >= ' ' {
            n.kept_bytes += c.len_utf8() as u64;
        }
    }
    n
}

/// The words of `text`, whose counts are `n`: their kept characters one after the other, and one
/// [`Word`] each with its line, zone and text's end; its box is zero and its place [`Place::Own`]
/// until 37681's boxes are joined. Both are reserved exactly, before anything is pushed; a failed
/// reservation is `work`.
pub(super) fn words(text: &str, n: &TextCounts) -> Result<(String, Vec<Word>), Dropped> {
    let work = || dropped(Fault::Work, "no memory for the words");
    let mut kept = String::new();
    kept.try_reserve_exact(usize::try_from(n.kept_bytes).map_err(|_| work())?)
        .map_err(|_| work())?;
    let mut list: Vec<Word> = Vec::new();
    list.try_reserve_exact(usize::try_from(n.words).map_err(|_| work())?)
        .map_err(|_| work())?;
    // The text is under 16 MiB (the container's cap), so every count and offset fits a u32; the
    // conversions below saturate rather than fail.
    let (mut line, mut zone) = (0u32, 0u32);
    let mut in_word = false;
    for c in text.chars() {
        if is_separator(c) {
            in_word = false;
            match c {
                '\n' => line = line.saturating_add(1),
                '\r' => zone = zone.saturating_add(1),
                _ => {}
            }
            continue;
        }
        if !in_word {
            in_word = true;
            list.push(Word {
                end: u32::try_from(kept.len()).unwrap_or(u32::MAX),
                rect: Rect::default(),
                line,
                zone,
                place: Place::Own,
            });
        }
        if c >= ' ' {
            kept.push(c);
            // The word in hand ends where its kept characters do.
            if let Some(w) = list.last_mut() {
                w.end = u32::try_from(kept.len()).unwrap_or(u32::MAX);
            }
        }
    }
    Ok((kept, list))
}

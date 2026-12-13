//! The library's facts of one page grouped into the report's pieces (spec 0001 §5; plan D6–D8).
//!
//! [`page`](super::page) holds plain values only; this is the one place that reads the drawing's,
//! the writer's and the marks' facts and turns them into those values. Nothing here draws or
//! decides what is drawn: it counts, merges by key and joins boxes.

use super::page::{Area, FontReport, KindEntry, MarksReport, NoteReport, TypeEntry};
use crate::draw::{Facts, FontUse, TextFacts, Unkeyed, type_key};
use crate::marks::layout::Overflow;
use crate::marks::{Mark, PageMarks};
use crate::pdf::{LeftOut, MarkFact, Outcome};

/// The marks' facts do not match the marks read: the driver's bug, never an input's.
pub const MARKS_MISMATCH: &str = "a page's mark facts do not match its marks";

/// The box of both, either `None` when it is not known: the other.
fn union(a: Option<Area>, b: Option<Area>) -> Option<Area> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

/// Adds `count` records of `key` to `entries`: a new entry the first time, else the count summed
/// and the box joined (§5: "one entry a type or kind a page, `count` adding up and `area` the box
/// of all").
fn add_type(entries: &mut Vec<TypeEntry>, key: Option<u32>, count: u64, area: Option<Area>) {
    match entries.iter_mut().find(|e| e.record_type == key) {
        Some(e) => {
            e.count = e.count.saturating_add(count);
            e.area = union(e.area, area);
        }
        None => entries.push(TypeEntry {
            record_type: key,
            count,
            area,
        }),
    }
}

/// As [`add_type`], for a kind or fault name; `count` `None` stays `None` (a fault of the whole
/// tag, which is alone in its list).
fn add_kind(entries: &mut Vec<KindEntry>, kind: &str, count: u64, area: Option<Area>) {
    match entries.iter_mut().find(|e| e.kind == kind) {
        Some(e) => {
            e.count = e.count.map(|n| n.saturating_add(count));
            e.area = union(e.area, area);
        }
        None => entries.push(KindEntry {
            kind: kind.to_owned(),
            count: Some(count),
            area,
        }),
    }
}

/// A vector page's `unsupported` (plan D6): the drawing's own entries, then each record the writer
/// left out ([`LeftOut`], one a record) by its type and box, then each record no rule draws yet
/// ([`Facts::not_drawn_yet`]) by its type with no box. Types over 128 share one entry (`null`), in
/// the order first met.
#[must_use]
pub fn vector_unsupported(facts: &Facts, left_out: &[LeftOut]) -> Vec<TypeEntry> {
    let mut entries: Vec<TypeEntry> = facts
        .unsupported
        .iter()
        .map(|e| TypeEntry {
            record_type: e.kind,
            count: e.count,
            area: e.area,
        })
        .collect();
    for l in left_out {
        add_type(&mut entries, type_key(l.record), 1, Some(l.area));
    }
    for &(kind, _, count) in &facts.not_drawn_yet {
        add_type(&mut entries, type_key(kind), count, None);
    }
    entries
}

/// A vector page's `unkeyed`, as the drawing counted it (device pixels).
#[must_use]
pub fn vector_unkeyed(facts: &Facts) -> Vec<KindEntry> {
    facts
        .unkeyed
        .iter()
        .map(|e| KindEntry {
            kind: e.kind.name().to_owned(),
            count: Some(e.count),
            area: e.area,
        })
        .collect()
}

/// The page's `marks` (plan D7): `None` for a page without tag 37686.
///
/// `facts` is one a mark of `marks`' list, in order, as the writer handed them back. A tag that
/// cannot be read is `count` null and one `unsupported` entry of its fault, `count` null and no
/// box. Of a read tag: `drawn` the marks drawn; `unkeyed` one entry a kind, the box of all;
/// `unsupported` one entry a fault, counts summed, the box of all; a node the reader could not
/// read by its own fault (the handed-back [`Mark::Unsupported`]); the nodes past a cap `work`
/// with no box; `notes` one a text note, in order.
///
/// # Errors
///
/// [`MARKS_MISMATCH`] when `facts` are not one a mark of the list, or a mark the writer says was
/// not read is not [`Mark::Unsupported`]: the caller's bug.
pub fn marks_report(
    marks: &PageMarks,
    facts: &[MarkFact],
) -> Result<Option<MarksReport>, &'static str> {
    let read = match marks {
        PageMarks::Absent => return Ok(None),
        PageMarks::Unread(u) => {
            return Ok(Some(MarksReport {
                count: None,
                unsupported: vec![KindEntry {
                    kind: u.fault.as_str().to_owned(),
                    count: None,
                    area: None,
                }],
                ..MarksReport::default()
            }));
        }
        PageMarks::Read(read) => read,
    };
    if facts.len() != read.list.len() {
        return Err(MARKS_MISMATCH);
    }
    let mut report = MarksReport {
        count: Some(read.count()),
        ..MarksReport::default()
    };
    for (fact, mark) in facts.iter().zip(&read.list) {
        match fact.outcome {
            Outcome::Drawn => report.drawn = report.drawn.saturating_add(1),
            Outcome::Nothing => {}
            Outcome::LeftOut { fault, .. } => {
                add_kind(&mut report.unsupported, fault.as_str(), 1, fact.area);
            }
            Outcome::Unread => {
                let Mark::Unsupported(u) = mark else {
                    return Err(MARKS_MISMATCH);
                };
                add_kind(&mut report.unsupported, u.fault.as_str(), 1, fact.area);
            }
        }
        if let Some(kind) = fact.unkeyed {
            add_kind(&mut report.unkeyed, kind.name(), 1, fact.area);
        }
        if let Some(note) = &fact.note {
            // A note drawn in Tahoma's replacement, tag 37680's Tahoma refused: a kind of
            // `marks.unkeyed` with the note's box, as a vector text's `embedded-font-missing`
            // (plan Q2, awaiting 9Reg: the other option is the page's `unkeyed`).
            if note.embedded_missing {
                add_kind(
                    &mut report.unkeyed,
                    Unkeyed::EmbeddedFontMissing.name(),
                    1,
                    fact.area,
                );
            }
            report.notes.push(NoteReport {
                area: fact.area,
                text: note.text.clone(),
                drawn: fact.outcome == Outcome::Drawn && note.left_out.is_none(),
                // A text not drawn runs past nothing *(Claude's call)*.
                overflow: note.overflow.unwrap_or(Overflow::None).as_str().to_owned(),
                plain: !note.reasons.is_empty(),
            });
        }
    }
    if read.past_cap > 0 {
        add_kind(&mut report.unsupported, "work", read.past_cap, None);
    }
    Ok(Some(report))
}

/// The page's `fonts` (plan D8) and whether the list was cut: the EMF's (`text`, `None` on a
/// picture page), then each drawn note's font in mark order, each (name, bold, italic, found,
/// used) once, at most [`crate::draw::TextFacts::add_font`]'s 256; one more sets the cut, which
/// the report writes as one entry with `emf_name` null.
#[must_use]
pub fn page_fonts(text: Option<&TextFacts>, marks: &[MarkFact]) -> (Vec<FontReport>, bool) {
    let mut all = TextFacts::default();
    if let Some(text) = text {
        all.fonts.clone_from(&text.fonts);
        all.fonts_cut = text.fonts_cut;
    }
    for font in marks
        .iter()
        .filter_map(|m| m.note.as_ref().and_then(|n| n.font.clone()))
    {
        all.add_font(font);
    }
    let fonts = all.fonts.iter().map(font_report).collect();
    (fonts, all.fonts_cut)
}

/// One entry of `fonts`: the face name as asked (a lone surrogate is U+FFFD).
fn font_report(f: &FontUse) -> FontReport {
    FontReport {
        emf_name: Some(super::json::utf16_lossy(&f.face)),
        bold: f.bold,
        italic: f.italic,
        found: Some(f.found.name().to_owned()),
        used: f.used.clone(),
    }
}

/// The page's `no_unicode`: the EMF's and every note's together.
#[must_use]
pub fn no_unicode(text: Option<&TextFacts>, marks: &[MarkFact]) -> u64 {
    notes_sum(text.map_or(0, |t| t.no_unicode), marks, |n| n.no_unicode)
}

/// The page's `missing_glyphs`: the EMF's and every note's together.
#[must_use]
pub fn missing_glyphs(text: Option<&TextFacts>, marks: &[MarkFact]) -> u64 {
    notes_sum(text.map_or(0, |t| t.missing_glyphs), marks, |n| n.missing)
}

fn notes_sum(emf: u64, marks: &[MarkFact], of: impl Fn(&crate::pdf::NoteFact) -> u64) -> u64 {
    marks
        .iter()
        .filter_map(|m| m.note.as_deref())
        .fold(emf, |sum, n| sum.saturating_add(of(n)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests;

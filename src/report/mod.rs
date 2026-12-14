//! The report (spec 0001 §5): what the converter says about a file it converted or refused.
//!
//! Plain data in, bytes out: [`Report`] takes the input, each page as a [`PageReport`], and at the
//! end the PDF's numbers, and gives the JSON. It holds the report's bytes and charges them (§8,
//! row "Report JSON"): each page is written as it is added, measured whole, and refused
//! (`too-large`) when it would take the report past [`MAX_REPORT_BYTES`]; only its `modi_text` is
//! given up instead, and the page is named in `modi_text_cut`. The frame (the keys and values
//! outside `pages`) is charged [`REPORT_FRAME_BYTES`] when the report is begun, so the report as
//! written is never longer than the cap. The pages' bytes are one buffer that grows to the cap at
//! most, and [`Report::finish`] writes the frame into that same buffer: no second copy. The pieces: [`json`] (the writer),
//! [`sha256`] (the digests), [`page`] (one page's types and JSON), [`group`] (the library's facts
//! of a page grouped into those types).

pub mod group;
pub mod json;
pub mod page;
pub mod sha256;

use crate::limits::{MAX_REPORT_BYTES, MODI_CUT_ROOM, REPORT_ENTRY_BYTES, REPORT_FRAME_BYTES};
use crate::refusal::{Code, Refusal};
pub use page::{
    Area, EmfReport, FontReport, ImageReport, KindEntry, MarksReport, NoteReport, PageReport,
    TypeEntry,
};

/// The report's `report_version`.
pub const VERSION: u64 = 2;
/// The `contract` the report's shared core follows (RENEW's converter contract, version 1).
pub const CONTRACT: u64 = 1;
/// The `pdf.profile`.
pub const PROFILE: &str = "PDF/A-2u";

/// `font_search`: present when a font had to be looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontSearch {
    /// Font files opened.
    pub files: u64,
    /// A limit of §8 cut the search short.
    pub cut: bool,
}

/// `dates` (§6.2), each already written as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dates<'a> {
    /// `2005-03-01T10:22:31`, or the conversion moment with its zone.
    pub created: &'a str,
    /// `tiff-306` or `conversion`.
    pub created_from: &'a str,
    /// The conversion moment, with its zone.
    pub modified: &'a str,
}

/// What the report needs of a converted file once its last page is added.
#[derive(Debug, Clone)]
pub struct Finished<'a> {
    /// The PDF, for its size and its hash.
    pub pdf: &'a [u8],
    /// The PDF's pages.
    pub pages: u64,
    /// §6.2.
    pub dates: Dates<'a>,
    /// `None` when no font had to be looked for.
    pub font_search: Option<FontSearch>,
}

/// A report being built.
#[derive(Debug)]
pub struct Report {
    input_bytes: u64,
    input_sha256: String,
    cap: u64,
    /// The pages' JSON, comma-separated.
    pages: Vec<u8>,
    /// Bytes and entries held, charged (§8).
    held: u64,
    /// Pages whose `modi_text` was given up.
    modi_text_cut: Vec<u64>,
}

impl Report {
    /// A report of `input`: its length and SHA-256.
    #[must_use]
    pub fn new(input: &[u8]) -> Self {
        let mut h = sha256::Sha256::new();
        h.update(input);
        Report {
            input_bytes: input.len() as u64,
            input_sha256: sha256::hex(&h.finish()),
            cap: MAX_REPORT_BYTES,
            pages: Vec::new(),
            held: REPORT_FRAME_BYTES,
            modi_text_cut: Vec::new(),
        }
    }

    /// The same with another cap, for tests that reach it with small inputs.
    #[cfg(test)]
    #[must_use]
    fn with_cap(mut self, cap: u64) -> Self {
        self.cap = cap;
        self
    }

    /// Adds the next page (§8 "Report JSON"): measured whole before it is held, then written
    /// straight into the held pages, its two texts (`emf_text`, `modi_text`) never held beside them.
    ///
    /// # Errors
    ///
    /// [`AddError::Refused`] (`too-large`, naming the page) when everything but its `modi_text`
    /// would take the report past the cap. Only `modi_text` is given up when it alone does not fit.
    /// [`AddError::Bug`] when the page as written is not the length it was measured at (a bug: the
    /// room made and the charge would be wrong); the page is taken back out.
    pub fn add_page(&mut self, page: &PageReport<'_>) -> Result<(), AddError> {
        // The page with both texts as `null`: the small part, held beside the pages a moment.
        let mut bytes = Vec::new();
        let written = page::write(&mut bytes, page);
        // Taken back with the page on a bug, so the report names no page it does not hold.
        let cut_before = self.modi_text_cut.len();
        let emf_len = page.emf_text.as_deref().map_or(4, page::emf_text_len);
        let page_len = (bytes.len() as u64)
            .saturating_sub(4)
            .saturating_add(emf_len);
        // The page, its comma, and 32 bytes an entry.
        let charge = page_len
            .saturating_add(1)
            .saturating_add(written.entries.saturating_mul(REPORT_ENTRY_BYTES));
        // A page with a `modi_text` must fit with its text cut, so that the cut never takes the
        // report past the cap (§8).
        let cut = page.modi_text.map_or(0, |_| cut_charge(page.page));
        let held = self.held.saturating_add(charge);
        if held.saturating_add(cut) > self.cap {
            return Err(AddError::Refused(
                Refusal::new(
                    Code::TooLarge,
                    format!("the report, at most {} bytes", self.cap),
                )
                .with_page(usize::try_from(page.page).unwrap_or(usize::MAX)),
            ));
        }
        let mut held = held;
        let mut modi_len = 4;
        let mut modi_kept = None;
        if let Some(text) = page.modi_text {
            // `"text"` in place of `null`, and one entry; the room for every page's number in
            // `modi_text_cut` stays free.
            let len = 2 + json::escaped_len(text);
            let extra = (len + REPORT_ENTRY_BYTES).saturating_sub(4);
            let with = held.saturating_add(extra).saturating_add(MODI_CUT_ROOM);
            if with <= self.cap {
                held += extra;
                modi_len = len;
                modi_kept = Some(text);
            } else {
                held = held.saturating_add(cut);
                self.modi_text_cut.push(page.page);
            }
        }
        let len = page_len.saturating_sub(4).saturating_add(modi_len);
        let before = self.pages.len();
        self.room(usize::try_from(len).unwrap_or(usize::MAX));
        let start = self.pages.len();
        let (head, rest) = bytes.split_at(written.emf_at.min(bytes.len()));
        let between = rest
            .get(4..written.modi_at.saturating_sub(written.emf_at))
            .unwrap_or_default();
        let tail = bytes.get(written.modi_at + 4..).unwrap_or_default();
        let out = &mut self.pages;
        out.extend_from_slice(head);
        match &page.emf_text {
            Some(t) => page::emf_text(out, t),
            None => json::null(out),
        }
        out.extend_from_slice(between);
        match modi_kept {
            Some(text) => json::write_str(out, text),
            None => json::null(out),
        }
        out.extend_from_slice(tail);
        // One compare a page, in release too: a page longer than measured would grow the buffer
        // past the room made for it, unseen (§8, [report]).
        if (self.pages.len() - start) as u64 != len {
            self.pages.truncate(before);
            self.modi_text_cut.truncate(cut_before);
            return Err(AddError::Bug(
                "a report page not the length it was measured at",
            ));
        }
        self.held = held;
        Ok(())
    }
}

/// Why [`Report::add_page`] did not add a page.
#[derive(Debug)]
pub enum AddError {
    /// The report would pass its cap (`too-large`, §8).
    Refused(Refusal),
    /// The page as written is not the length measured: a bug, never a fault of the file.
    Bug(&'static str),
}

impl Report {
    /// Makes room for a page of `len` bytes (and its comma) in the held pages, and writes the comma.
    /// The buffer grows by doubling, as a `Vec` does, but never past the cap: what is written is
    /// never longer (§8, [report]).
    fn room(&mut self, len: usize) {
        let comma = usize::from(!self.pages.is_empty());
        let need = self.pages.len().saturating_add(comma).saturating_add(len);
        if need > self.pages.capacity() {
            let cap = usize::try_from(self.cap).unwrap_or(usize::MAX);
            let grown = self.pages.capacity().saturating_mul(2).min(cap).max(need);
            self.pages.reserve_exact(grown - self.pages.len());
        }
        if comma == 1 {
            self.pages.push(b',');
        }
    }

    /// The report of a converted file. The frame is written after the held pages, in their
    /// buffer, and turned to the front in place: the pages are never copied.
    #[must_use]
    pub fn finish(self, done: &Finished<'_>) -> Vec<u8> {
        let mut out = self.frame("converted", done.font_search);
        json::key(&mut out, "refusal");
        json::null(&mut out);
        out.push(b',');
        json::key(&mut out, "output");
        out.push(b'{');
        json::key(&mut out, "bytes");
        json::u64_value(&mut out, done.pdf.len() as u64);
        out.push(b',');
        json::key(&mut out, "sha256");
        let mut h = sha256::Sha256::new();
        h.update(done.pdf);
        json::write_str(&mut out, &sha256::hex(&h.finish()));
        out.push(b',');
        json::key(&mut out, "units");
        json::u64_value(&mut out, done.pages);
        out.push(b'}');
        out.push(b',');
        json::key(&mut out, "pdf");
        out.push(b'{');
        json::key(&mut out, "profile");
        json::write_str(&mut out, PROFILE);
        out.push(b'}');
        out.push(b',');
        json::key(&mut out, "dates");
        out.push(b'{');
        json::key(&mut out, "created");
        json::write_str(&mut out, done.dates.created);
        out.push(b',');
        json::key(&mut out, "created_from");
        json::write_str(&mut out, done.dates.created_from);
        out.push(b',');
        json::key(&mut out, "modified");
        json::write_str(&mut out, done.dates.modified);
        out.push(b'}');
        out.push(b',');
        json::key(&mut out, "pages");
        out.push(b'[');
        let head = out;
        let mut out = self.pages;
        out.reserve_exact(head.len().saturating_add(2));
        out.extend_from_slice(&head);
        out.rotate_right(head.len());
        out.extend_from_slice(b"]}");
        out
    }

    /// The report of a refused file: no PDF, so `pdf` is `null`.
    ///
    /// What it holds besides `refusal` is plan Q1 (awaiting 9Reg), recommended **empty**: `pages`
    /// `[]` and `dates` `null`, the pages converted before the refusal dropped. Changing the
    /// answer to *partial* is this function alone (write `self.pages` and the dates in
    /// `refused_tail`).
    #[must_use]
    pub fn refused(self, refusal: &Refusal, font_search: Option<FontSearch>) -> Vec<u8> {
        let mut out = self.frame("refused", font_search);
        json::key(&mut out, "refusal");
        out.push(b'{');
        json::key(&mut out, "page");
        match refusal.page {
            Some(n) => json::u64_value(&mut out, n as u64),
            None => json::null(&mut out),
        }
        out.push(b',');
        json::key(&mut out, "code");
        json::write_str(&mut out, refusal.code.as_str());
        out.push(b',');
        json::key(&mut out, "detail");
        json::write_str(&mut out, &refusal.detail);
        out.push(b'}');
        out.push(b',');
        self.refused_tail(&mut out);
        out
    }

    /// `output`, `pdf`, `dates` and `pages` of a refused report (Q1, awaiting 9Reg: empty).
    fn refused_tail(&self, out: &mut Vec<u8>) {
        json::key(out, "output");
        json::null(out);
        out.push(b',');
        json::key(out, "pdf");
        json::null(out);
        out.push(b',');
        json::key(out, "dates");
        json::null(out);
        out.push(b',');
        json::key(out, "pages");
        out.extend_from_slice(b"[]}");
    }

    /// The top of the report, up to and including the comma before `refusal`.
    fn frame(&self, result: &str, font_search: Option<FontSearch>) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(b'{');
        json::key(&mut out, "report_version");
        json::u64_value(&mut out, VERSION);
        out.push(b',');
        json::key(&mut out, "contract");
        json::u64_value(&mut out, CONTRACT);
        out.push(b',');
        json::key(&mut out, "tool");
        json::write_str(&mut out, "mdi-convert");
        out.push(b',');
        json::key(&mut out, "version");
        json::write_str(&mut out, env!("CARGO_PKG_VERSION"));
        out.push(b',');
        json::key(&mut out, "input");
        out.push(b'{');
        json::key(&mut out, "bytes");
        json::u64_value(&mut out, self.input_bytes);
        out.push(b',');
        json::key(&mut out, "sha256");
        json::write_str(&mut out, &self.input_sha256);
        out.push(b'}');
        out.push(b',');
        json::key(&mut out, "result");
        json::write_str(&mut out, result);
        out.push(b',');
        json::key(&mut out, "font_search");
        match font_search {
            Some(f) => {
                out.push(b'{');
                json::key(&mut out, "files");
                json::u64_value(&mut out, f.files);
                out.push(b',');
                json::key(&mut out, "cut");
                json::boolean(&mut out, f.cut);
                out.push(b'}');
            }
            None => json::null(&mut out),
        }
        out.push(b',');
        json::key(&mut out, "modi_text_cut");
        out.push(b'[');
        // A refused report holds no pages, so no cut either.
        if result == "converted" {
            for (i, n) in self.modi_text_cut.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                json::u64_value(&mut out, *n);
            }
        }
        out.extend_from_slice(b"],");
        out
    }
}

/// What a page number in `modi_text_cut` is charged: its digits, a comma, and an entry.
fn cut_charge(page: u64) -> u64 {
    let digits = u64::from(page.checked_ilog10().unwrap_or(0)) + 1;
    digits + 1 + REPORT_ENTRY_BYTES
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;

    /// SHA-256 of `abc`, the input and the PDF of every test here.
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn vector_page() -> PageReport<'static> {
        PageReport {
            page: 1,
            kind: "vector".into(),
            compression: 34719,
            pixels: [3508, 2480],
            dpi: [300.0, 72.5],
            turn: 0,
            text_layer: "emf".into(),
            words_moved: 0,
            words_skipped: 0,
            image: None,
            marks: None,
            emf: Some(EmfReport {
                bytes: 9876,
                records: 42,
                records_claimed: 44,
                device_mismatch: Some([3507, 2480]),
            }),
            unsupported: vec![
                TypeEntry {
                    record_type: Some(3),
                    count: 2,
                    area: Some([12, 34, 98, 41]),
                },
                TypeEntry {
                    record_type: None,
                    count: 1,
                    area: None,
                },
            ],
            unkeyed: vec![KindEntry {
                kind: "font-width".into(),
                count: Some(2),
                area: None,
            }],
            no_unicode: 1,
            missing_glyphs: 2,
            outside_page: 3,
            emf_text: Some(vec![Some("Hello \"w\"".into()), None]),
            modi_text: Some("Hello"),
            fonts: vec![FontReport {
                emf_name: Some("Arial".into()),
                bold: true,
                italic: false,
                found: Some("system".into()),
                used: Some("Arial Bold".into()),
            }],
            fonts_cut: false,
        }
    }

    fn picture_page() -> PageReport<'static> {
        PageReport {
            page: 2,
            kind: "ptc".into(),
            compression: 34720,
            pixels: [248, 350],
            dpi: [300.0, 300.0],
            turn: 0,
            text_layer: "dropped: work".into(),
            words_moved: 4,
            words_skipped: 5,
            image: Some(ImageReport {
                strip_bytes: 6543,
                components: 3,
                bits: 8,
                stored_bytes: 5432,
                pixels_sha256: ABC.into(),
            }),
            marks: Some(MarksReport {
                count: Some(5),
                drawn: 4,
                unkeyed: vec![KindEntry {
                    kind: "text-fill".into(),
                    count: Some(1),
                    area: Some([1, 2, 3, 4]),
                }],
                unsupported: vec![KindEntry {
                    kind: "isf".into(),
                    count: Some(1),
                    area: None,
                }],
                notes: vec![NoteReport {
                    area: Some([1, 2, 3, 4]),
                    text: Some("Note".into()),
                    drawn: true,
                    overflow: "none".into(),
                    plain: false,
                }],
            }),
            emf: None,
            unsupported: vec![],
            unkeyed: vec![],
            no_unicode: 0,
            missing_glyphs: 0,
            outside_page: 0,
            emf_text: None,
            modi_text: None,
            fonts: vec![],
            fonts_cut: false,
        }
    }

    fn finish(r: Report) -> String {
        let out = r.finish(&Finished {
            pdf: b"abc",
            pages: 2,
            dates: Dates {
                created: "2005-03-01T10:22:31",
                created_from: "tiff-306",
                modified: "2026-11-22T14:40:02+00:00",
            },
            font_search: Some(FontSearch {
                files: 378,
                cut: false,
            }),
        });
        String::from_utf8(out).unwrap()
    }

    /// Every object key of `json`, in order, nested objects included.
    fn keys(json: &str) -> Vec<String> {
        let b = json.as_bytes();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < b.len() {
            if b[i] == b'"' {
                let start = i + 1;
                i += 1;
                while b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                if b.get(i + 1) == Some(&b':') {
                    out.push(json[start..i].to_string());
                }
            }
            i += 1;
        }
        out
    }

    fn joined(k: &[&str]) -> Vec<String> {
        k.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn converted_report_byte_for_byte() {
        let mut r = Report::new(b"abc");
        r.add_page(&vector_page()).unwrap();
        r.add_page(&picture_page()).unwrap();
        let got = finish(r);
        let want = [
            r#"{"report_version":2,"contract":1,"tool":"mdi-convert","version":""#,
            env!("CARGO_PKG_VERSION"),
            r#"","input":{"bytes":3,"sha256":""#,
            ABC,
            r#""},"result":"converted","font_search":{"files":378,"cut":false},"modi_text_cut":[],"#,
            r#""refusal":null,"output":{"bytes":3,"sha256":""#,
            ABC,
            r#"","units":2},"pdf":{"profile":"PDF/A-2u"},"dates":{"created":"2005-03-01T10:22:31","created_from":"tiff-306","modified":"2026-11-22T14:40:02+00:00"},"#,
            r#""pages":["#,
            &vector_json(),
            ",",
            &picture_json(),
            "]}",
        ]
        .concat();
        assert_eq!(got, want);
    }

    /// `vector_page()` as written, by hand.
    fn vector_json() -> String {
        [
            r#"{"page":1,"kind":"vector","compression":34719,"pixels":[3508,2480],"dpi":[300,72.5],"turn":0,"#,
            r#""text_layer":"emf","words_moved":0,"words_skipped":0,"image":null,"marks":null,"#,
            r#""emf":{"bytes":9876,"records":42,"records_claimed":44,"device_mismatch":[3507,2480]},"#,
            r#""unsupported":[{"type":3,"count":2,"area":[12,34,98,41]},{"type":null,"count":1,"area":null}],"#,
            r#""unkeyed":[{"kind":"font-width","count":2,"area":null}],"no_unicode":1,"missing_glyphs":2,"outside_page":3,"#,
            r#""emf_text":["Hello \"w\"",null],"modi_text":"Hello","#,
            r#""fonts":[{"emf_name":"Arial","bold":true,"italic":false,"found":"system","used":"Arial Bold"}]}"#,
        ]
        .concat()
    }

    /// `picture_page()` as written, by hand.
    fn picture_json() -> String {
        [
            r#"{"page":2,"kind":"ptc","compression":34720,"pixels":[248,350],"dpi":[300,300],"turn":0,"#,
            r#""text_layer":"dropped: work","words_moved":4,"words_skipped":5,"#,
            r#""image":{"strip_bytes":6543,"components":3,"bits":8,"stored_bytes":5432,"pixels_sha256":""#,
            ABC,
            r#""},"marks":{"count":5,"drawn":4,"unkeyed":[{"kind":"text-fill","count":1,"area":[1,2,3,4]}],"#,
            r#""unsupported":[{"kind":"isf","count":1,"area":null}],"#,
            r#""notes":[{"area":[1,2,3,4],"text":"Note","drawn":true,"overflow":"none","plain":false}]},"#,
            r#""emf":null,"unsupported":[],"unkeyed":[],"no_unicode":0,"missing_glyphs":0,"outside_page":0,"#,
            r#""emf_text":null,"modi_text":null,"fonts":[]}"#,
        ]
        .concat()
    }

    #[test]
    fn keys_of_each_kind_are_pinned() {
        // report_version 2 (plan D10): a change here is a change of the report's version.
        let mut r = Report::new(b"abc");
        r.add_page(&vector_page()).unwrap();
        r.add_page(&picture_page()).unwrap();
        let all = keys(&finish(r));
        let first = all.iter().position(|k| k == "page").unwrap();
        let second = all.iter().rposition(|k| k == "page").unwrap();
        let top = joined(&[
            "report_version",
            "contract",
            "tool",
            "version",
            "input",
            "bytes",
            "sha256",
            "result",
            "font_search",
            "files",
            "cut",
            "modi_text_cut",
            "refusal",
            "output",
            "bytes",
            "sha256",
            "units",
            "pdf",
            "profile",
            "dates",
            "created",
            "created_from",
            "modified",
            "pages",
        ]);
        let mut head = all[..first].to_vec();
        head.sort();
        let mut want = top;
        want.sort();
        assert_eq!(head, want);
        let vector = joined(&[
            "page",
            "kind",
            "compression",
            "pixels",
            "dpi",
            "turn",
            "text_layer",
            "words_moved",
            "words_skipped",
            "image",
            "marks",
            "emf",
            "bytes",
            "records",
            "records_claimed",
            "device_mismatch",
            "unsupported",
            "type",
            "count",
            "area",
            "type",
            "count",
            "area",
            "unkeyed",
            "kind",
            "count",
            "area",
            "no_unicode",
            "missing_glyphs",
            "outside_page",
            "emf_text",
            "modi_text",
            "fonts",
            "emf_name",
            "bold",
            "italic",
            "found",
            "used",
        ]);
        assert_eq!(all[first..second], vector[..]);
        let picture = joined(&[
            "page",
            "kind",
            "compression",
            "pixels",
            "dpi",
            "turn",
            "text_layer",
            "words_moved",
            "words_skipped",
            "image",
            "strip_bytes",
            "components",
            "bits",
            "stored_bytes",
            "pixels_sha256",
            "marks",
            "count",
            "drawn",
            "unkeyed",
            "kind",
            "count",
            "area",
            "unsupported",
            "kind",
            "count",
            "area",
            "notes",
            "area",
            "text",
            "drawn",
            "overflow",
            "plain",
            "emf",
            "unsupported",
            "unkeyed",
            "no_unicode",
            "missing_glyphs",
            "outside_page",
            "emf_text",
            "modi_text",
            "fonts",
        ]);
        assert_eq!(all[second..], picture[..]);
    }

    /// What a report holds after `page` alone, under the real cap.
    fn held_of(page: &PageReport<'_>) -> u64 {
        let mut r = Report::new(b"abc");
        r.add_page(page).unwrap();
        r.held
    }

    #[test]
    fn modi_text_at_the_cap_is_kept_and_one_over_is_cut() {
        let mut p = picture_page();
        p.modi_text = Some("some text");
        let held = held_of(&p);
        let mut r = Report::new(b"abc").with_cap(held + MODI_CUT_ROOM);
        r.add_page(&p).unwrap();
        assert!(r.modi_text_cut.is_empty());
        let json = String::from_utf8(r.pages).unwrap();
        assert!(json.contains(r#""modi_text":"some text""#));

        let mut r = Report::new(b"abc").with_cap(held + MODI_CUT_ROOM - 1);
        r.add_page(&p).unwrap();
        assert_eq!(r.modi_text_cut, vec![2]);
        assert!(
            String::from_utf8(r.pages.clone())
                .unwrap()
                .contains(r#""modi_text":null"#)
        );
        // The cut is charged: the page without its text, and its number's entry.
        let mut bare = p.clone();
        bare.modi_text = None;
        assert_eq!(r.held, held_of(&bare) + cut_charge(2));
    }

    #[test]
    fn modi_text_cut_is_listed_in_a_converted_report() {
        let mut p = picture_page();
        p.modi_text = Some("x");
        let mut r = Report::new(b"abc").with_cap(MODI_CUT_ROOM);
        r.add_page(&p).unwrap();
        assert_eq!(r.modi_text_cut, vec![2]);
        assert!(finish(r).contains(r#""modi_text_cut":[2],"#));
    }

    #[test]
    fn a_control_character_in_modi_text_is_charged_six() {
        let mut p = picture_page();
        p.modi_text = Some("ab");
        let plain = held_of(&p);
        p.modi_text = Some("a\u{1}");
        assert_eq!(held_of(&p), plain + 5);
        let mut r = Report::new(b"abc");
        r.add_page(&p).unwrap();
        assert!(
            String::from_utf8(r.pages)
                .unwrap()
                .contains(r#""modi_text":"a\u0001""#)
        );
    }

    #[test]
    fn emf_text_one_byte_over_is_too_large_naming_the_page() {
        let mut p = vector_page();
        p.modi_text = None;
        let held = held_of(&p);
        let mut r = Report::new(b"abc").with_cap(held);
        r.add_page(&p).unwrap();
        let mut r = Report::new(b"abc").with_cap(held - 1);
        let AddError::Refused(e) = r.add_page(&p).unwrap_err() else {
            panic!("a refusal")
        };
        assert_eq!(e.code, Code::TooLarge);
        assert_eq!(e.page, Some(1));
        assert_eq!(e.detail, format!("the report, at most {} bytes", held - 1));
        // Nothing was held for the refused page.
        assert_eq!(r.held, REPORT_FRAME_BYTES);
        // A longer emf_text entry by one byte is one byte more held.
        let mut q = p.clone();
        q.emf_text = Some(vec![Some("Hello \"w\"!".into()), None]);
        assert_eq!(held_of(&q), held + 1);
    }

    fn font(n: usize) -> FontReport {
        FontReport {
            emf_name: Some(format!("F{n}")),
            bold: false,
            italic: false,
            found: Some("substitute".into()),
            used: Some("Liberation Sans".into()),
        }
    }

    fn emf_names(n: usize) -> Vec<String> {
        let mut p = picture_page();
        p.fonts = (0..n).map(font).collect();
        let mut r = Report::new(b"abc");
        r.add_page(&p).unwrap();
        let json = String::from_utf8(r.pages).unwrap();
        let at = json.find(r#""fonts":"#).unwrap();
        json[at..]
            .split(r#""emf_name":"#)
            .skip(1)
            .map(|s| s.split(',').next().unwrap().to_string())
            .collect()
    }

    #[test]
    fn fonts_are_cut_at_256_with_one_null_entry() {
        let f = emf_names(256);
        assert_eq!(f.len(), 256);
        assert_eq!(f.last().unwrap(), "\"F255\"");
        let f = emf_names(257);
        assert_eq!(f.len(), 257);
        assert_eq!(f[255], "\"F255\"");
        assert_eq!(f[256], "null");
        // The driver's own cut is written the same way.
        let mut p = picture_page();
        p.fonts = vec![font(0)];
        p.fonts_cut = true;
        let mut r = Report::new(b"abc");
        r.add_page(&p).unwrap();
        assert!(String::from_utf8(r.pages).unwrap().ends_with(
            r#"{"emf_name":null,"bold":false,"italic":false,"found":null,"used":null}]}"#
        ));
    }

    #[test]
    fn used_is_cut_at_128_characters() {
        let mut p = picture_page();
        p.fonts = vec![FontReport {
            used: Some("é".repeat(129)),
            ..font(0)
        }];
        let mut r = Report::new(b"abc");
        r.add_page(&p).unwrap();
        let json = String::from_utf8(r.pages).unwrap();
        assert!(json.contains(&format!(r#""used":"{}"}}"#, "é".repeat(128))));
        p.fonts[0].used = Some("é".repeat(128));
        let mut r2 = Report::new(b"abc");
        r2.add_page(&p).unwrap();
        assert_eq!(String::from_utf8(r2.pages).unwrap(), json);
    }

    #[test]
    fn a_refused_report_is_empty() {
        // Q1 (awaiting 9Reg): empty. Pages added before the refusal are not in it.
        let mut r = Report::new(b"abc");
        r.add_page(&picture_page()).unwrap();
        let out = String::from_utf8(r.refused(
            &Refusal::new(Code::Compression, "5").with_page(2),
            Some(FontSearch {
                files: 0,
                cut: true,
            }),
        ))
        .unwrap();
        let want = [
            r#"{"report_version":2,"contract":1,"tool":"mdi-convert","version":""#,
            env!("CARGO_PKG_VERSION"),
            r#"","input":{"bytes":3,"sha256":""#,
            ABC,
            r#""},"result":"refused","font_search":{"files":0,"cut":true},"modi_text_cut":[],"#,
            r#""refusal":{"page":2,"code":"compression","detail":"5"},"#,
            r#""output":null,"pdf":null,"dates":null,"pages":[]}"#,
        ]
        .concat();
        assert_eq!(out, want);
        let out = Report::new(b"abc").refused(&Refusal::new(Code::NotMdi, "x\"y"), None);
        assert!(String::from_utf8(out).unwrap().contains(
            r#""font_search":null,"modi_text_cut":[],"refusal":{"page":null,"code":"not-mdi","detail":"x\"y"}"#
        ));
    }

    /// A3: what a page is charged, by hand (§8): the frame's room, the page's bytes and its comma,
    /// 32 an entry, then `modi_text`'s quotes and text in place of `null` and its entry, or the
    /// cut's number, comma and entry.
    #[test]
    fn a_page_s_charge_is_pinned_by_hand() {
        let frame = 1024;
        // vector_page(): the page, 2 unsupported, 1 unkeyed, 2 emf_text, 1 font: 7 entries;
        // "Hello" in place of null: 2 + 5 - 4 bytes, and its entry.
        let bare = vector_json().replace(r#""modi_text":"Hello""#, r#""modi_text":null"#);
        let want = frame + bare.len() as u64 + 1 + 32 * 7 + (2 + 5 - 4) + 32;
        assert_eq!(held_of(&vector_page()), want);
        // picture_page(): the page, marks' 1 unkeyed, 1 unsupported and 1 note: 4 entries.
        let want = frame + picture_json().len() as u64 + 1 + 32 * 4;
        assert_eq!(held_of(&picture_page()), want);
        // Its text cut: page 2's one digit, a comma and an entry.
        let mut p = picture_page();
        p.modi_text = Some("x");
        let mut r = Report::new(b"abc").with_cap(want + MODI_CUT_ROOM);
        r.add_page(&p).unwrap();
        assert_eq!(r.modi_text_cut, vec![2]);
        assert_eq!(r.held, want + 1 + 1 + 32);
    }

    /// A2: a page with a `modi_text` whose other bytes reach the cap is refused, not cut past it;
    /// with its cut's room it is cut, and the report holds exactly the cap.
    #[test]
    fn cutting_a_modi_text_never_passes_the_cap() {
        let bare = held_of(&picture_page());
        let mut p = picture_page();
        p.modi_text = Some("x");
        let mut r = Report::new(b"abc").with_cap(bare);
        let AddError::Refused(e) = r.add_page(&p).unwrap_err() else {
            panic!("a refusal")
        };
        assert_eq!(e.code, Code::TooLarge);
        let cap = bare + cut_charge(2);
        let mut r = Report::new(b"abc").with_cap(cap);
        r.add_page(&p).unwrap();
        assert_eq!(r.modi_text_cut, vec![2]);
        assert_eq!(r.held, cap);
        // Content without a modi_text before it cannot take the cut's room either.
        let mut first = picture_page();
        first.page = 1;
        let mut r = Report::new(b"abc").with_cap(held_of(&first) - REPORT_FRAME_BYTES + bare);
        r.add_page(&first).unwrap();
        assert!(r.add_page(&p).is_err());
        assert!(r.held <= r.cap);
    }

    /// The frame of a report with every number at its largest.
    fn largest_frame(r: Report) -> Vec<u8> {
        let mut r = r;
        r.input_bytes = u64::MAX;
        r.finish(&Finished {
            pdf: b"abc",
            pages: u64::MAX,
            dates: Dates {
                created: "2026-11-22T14:40:02+00:00",
                created_from: "conversion",
                modified: "2026-11-22T14:40:02+00:00",
            },
            font_search: Some(FontSearch {
                files: u64::MAX,
                cut: false,
            }),
        })
    }

    /// A1: the frame fits its room, converted (the PDF's size at 20 digits too) or refused (with
    /// a detail of 256 bytes, longer than the program's own words).
    #[test]
    fn the_frame_fits_its_room() {
        let converted = largest_frame(Report::new(b"abc")).len() as u64 + 19;
        assert!(converted < 600, "{converted}");
        let mut r = Report::new(b"abc");
        r.input_bytes = u64::MAX;
        let refused = r.refused(
            &Refusal::new(Code::TooLarge, "d".repeat(256)).with_page(usize::MAX),
            Some(FontSearch {
                files: u64::MAX,
                cut: true,
            }),
        );
        assert!(
            (refused.len() as u64) < REPORT_FRAME_BYTES,
            "{}",
            refused.len()
        );
    }

    /// A1: at a small cap, pages added until one is refused, some of them cut: the report as
    /// written is never longer than the cap.
    #[test]
    fn the_written_report_is_never_longer_than_the_cap() {
        for extra in [0, 1, 500, 2000, 5000] {
            let cap = REPORT_FRAME_BYTES + held_of(&vector_page()) + extra;
            let mut r = Report::new(b"abc").with_cap(cap);
            for n in 1..=100 {
                let mut p = if n % 2 == 0 {
                    picture_page()
                } else {
                    vector_page()
                };
                p.page = n;
                p.modi_text = Some("some text of the page, longer than its cut's charge");
                if r.add_page(&p).is_err() {
                    break;
                }
            }
            assert!(r.held <= cap);
            let out = largest_frame(r);
            assert!(out.len() as u64 + 19 <= cap, "{} > {cap}", out.len() + 19);
        }
    }

    /// A5: the pages' buffer never grows past the cap, and `finish` writes into it.
    #[test]
    fn the_pages_buffer_stays_under_the_cap() {
        let cap = 40_000;
        let mut r = Report::new(b"abc").with_cap(cap);
        let mut n = 1;
        while r.add_page(&picture_page()).is_ok() {
            n += 1;
        }
        assert!(n > 10);
        assert!(r.pages.capacity() as u64 <= cap);
        let out = finish(r);
        assert!(out.len() as u64 <= cap);
        assert!(out.capacity() as u64 <= cap);
    }
}

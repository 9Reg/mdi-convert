//! The whole-file driver (spec 0001 §3, §5, §7): one MDI in, its PDF and its report out.
//!
//! [`convert`] is the one loop every page goes through, so a library caller gets the same PDF and
//! the same report as the command line, which only reads the input and writes what this gives
//! (spec 0001 §4). The file is parsed; tag 37680's compound file is opened once, for its embedded
//! fonts ([`Faces::of_ole2`]) and its `DICT` ([`Decoder::with_ole2`]) both, each read as from a
//! fresh open (spec 0001 §8); the fonts come with the caller's search of the machine's fonts; the
//! [`prepass`] hook runs; then each page, in order, by its kind: a vector page is inflated, walked
//! and drawn ([`draw_page_with`]), then written with its marks; a picture page is decoded and written with
//! its text layer and its marks, its samples hashed as they are encoded. Each page's facts go
//! into the report as soon as its PDF page is written. The first refusal ends the file: no PDF,
//! and the report says why (§7). At the end the PDF is finished and `font_search` is read once
//! from the file's fonts.
//!
//! What is a refusal and what is a [`Bug`]: a refusal is the input's (a code of §7, its page); a
//! bug is this program's, which no input reaches (exit 1, no PDF and no report). A bug's words are
//! fixed text of this program, never text of the file.

use std::fmt;

use crate::container::{Document, PageKind, Tag};
use crate::date::{LocalTime, Moment};
use crate::draw::{self, Sheet, draw_page_with};
use crate::emf;
use crate::font::Faces;
use crate::font::search::Search;
use crate::marks;
use crate::ole2::{Ole2, Ole2Error};
use crate::pdf::{Budget, Grid, Info, WriteError, Writer};
use crate::raster::{self, Decoder};
use crate::refusal::Refusal;
use crate::report::group;
use crate::report::sha256::{self, Sha256};
use crate::report::{
    AddError, Dates, EmfReport, Finished, FontSearch, ImageReport, PageReport, Report,
};
use crate::textlayer::{self, ModiText};

/// What a conversion is given besides the input.
#[derive(Debug)]
pub struct Options {
    /// The moment of the conversion, taken once a file (spec 0001 §6.2).
    pub moment: Moment,
    /// The PDF's Creator (`--creator`), through §3d's filter; `None`: none.
    pub creator: Option<String>,
    /// The search of the machine's fonts for this file's named fonts (§3b); `None`: no search,
    /// a named font is drawn in its bundled substitute. A search answers one file alone, so it is
    /// moved in with the options.
    pub search: Option<Search>,
}

/// How a file came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The PDF was made (exit 0).
    Converted,
    /// The file was refused (spec 0001 §7): no PDF, the report says why.
    Refused,
}

/// What a conversion gives: the PDF when converted, and the report either way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// The PDF; `None` when refused.
    pub pdf: Option<Vec<u8>>,
    /// The report's JSON (spec 0001 §5). It holds the page text of the file: it is written only
    /// where the caller asked.
    pub report: Vec<u8>,
    /// Converted or refused.
    pub outcome: Outcome,
    /// Why, when refused (`outcome` is [`Outcome::Refused`]): the refusal the report's `refusal`
    /// holds (spec 0001 §7), so that a caller need not read it back out of the JSON. `None` when
    /// converted.
    pub refusal: Option<Refusal>,
}

/// A bug of this program, which no input reaches (spec 0001 §7, exit 1): no PDF and no report.
/// Its words are fixed text, never text of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bug(pub &'static str);

impl fmt::Display for Bug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bug: {}", self.0)
    }
}

impl std::error::Error for Bug {}

/// Why the pages stopped: the input's refusal, or a bug.
enum Stop {
    Refused(Refusal),
    Bug(Bug),
}

impl From<WriteError> for Stop {
    fn from(error: WriteError) -> Stop {
        match (error.refusal(), error) {
            (Some(refusal), _) => Stop::Refused(refusal),
            (None, WriteError::Bug(what)) => Stop::Bug(Bug(what)),
            (None, _) => Stop::Bug(Bug("a page of the wrong kind given to the writer")),
        }
    }
}

/// The refusal of page `n` (counted from 1): a reader that does not know the page gives none.
fn on_page(refusal: Refusal, n: usize) -> Stop {
    Stop::Refused(match refusal.page {
        Some(_) => refusal,
        None => refusal.with_page(n),
    })
}

/// Converts `input`, an MDI file read whole, to PDF/A and its report (spec 0001 §3, §5).
///
/// A refused file is `Ok` with [`Outcome::Refused`], no PDF and the refused report: what it holds
/// besides `refusal` is an open question (built "empty", `report::Report::refused`).
///
/// # Errors
///
/// [`Bug`]: this program's fault, which no input reaches; the caller writes no PDF and no report.
pub fn convert(input: &[u8], options: Options) -> Result<Converted, Bug> {
    let report = Report::new(input);
    let doc = match Document::parse(input) {
        Ok(doc) => doc,
        Err(refusal) => return Ok(refused(report, &refusal, None)),
    };
    // Once a file (§8): the fonts now, `DICT` from the same open on the first page that needs it.
    let mut ole2 = match doc.ole2 {
        Tag::Present(bytes) => Some(Ole2::open(bytes)),
        Tag::Absent | Tag::Unreadable(_) => None,
    };
    let mut faces = Faces::of_ole2(ole2.as_mut());
    if let Some(search) = options.search {
        faces = faces.searching(search);
    }
    prepass(&doc, &mut faces);

    let created = doc.pages.first().and_then(|p| LocalTime::from_tag(&p.date));
    let info = Info {
        created,
        moment: options.moment,
        creator: options.creator.as_deref(),
    };
    let mut report = report;
    let pages = write_pages(&doc, ole2, &info, &mut faces, &mut report);
    // Read once, at the file's end: every page's search is in it, a failed one's too.
    let font_search = faces.font_search().map(|s| FontSearch {
        files: s.files,
        cut: s.cut,
    });
    match pages {
        Ok(pdf) => {
            let moment = options.moment.to_string();
            let created_text = created.map(|c| c.to_string());
            let dates = Dates {
                created: created_text.as_deref().unwrap_or(&moment),
                created_from: if created.is_some() {
                    "tiff-306"
                } else {
                    "conversion"
                },
                modified: &moment,
            };
            let json = report.finish(&Finished {
                pdf: &pdf,
                pages: doc.pages.len() as u64,
                dates,
                font_search,
            });
            Ok(Converted {
                pdf: Some(pdf),
                report: json,
                outcome: Outcome::Converted,
                refusal: None,
            })
        }
        Err(Stop::Refused(refusal)) => Ok(refused(report, &refusal, font_search)),
        Err(Stop::Bug(bug)) => Err(bug),
    }
}

/// The refused file's result.
fn refused(report: Report, refusal: &Refusal, font_search: Option<FontSearch>) -> Converted {
    Converted {
        pdf: None,
        report: report.refused(refusal, font_search),
        outcome: Outcome::Refused,
        refusal: Some(refusal.clone()),
    }
}

/// The whole-file pre-pass, before the first page is drawn (spec 0001 §3a: a missing embedded
/// face's letters are the mirror rule over the codes the file's records use of that face): every
/// vector page, in order, inflated and walked by [`draw::codes::note_codes`], each face's codes
/// F000 to F0FF noted in `faces`. It runs on every file with a vector page (9Reg, 2026-12-10).
///
/// Its own [`emf::Reader`], so its own totals (§8: 4 GiB inflated, 20 000 000 records, beside
/// the draw's): the draw's caps and refusals are as without it. It never refuses: a page whose
/// inflate or records refuse is passed over, the codes it noted before the refusal kept (the draw
/// notes the same before it refuses), and the next page walked *(Claude's call)*, so `render`,
/// which draws one page and may succeed past another's refusal, reads the same codes of every
/// page it can walk; once the totals are spent every later page refuses at once, so the work
/// stays bounded. In `convert` the draw meets the same refusal at the same page from the same
/// bytes. It loads no font, so the §8 proofs are spent in the draw's order. One page's EMF is held
/// at a time, and freed before the next. Text notes are not read: their text is Unicode, not codes
/// (§3c).
#[doc(hidden)]
pub fn prepass(doc: &Document<'_>, faces: &mut Faces) {
    let mut emfs = emf::Reader::new();
    for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
        let Ok(strip) = emfs.inflate(page) else {
            continue;
        };
        // A refusal ends this page's walk only.
        let _walked = emfs
            .records(strip.emf())
            .and_then(|mut records| draw::codes::note_codes(&mut records, faces));
    }
}

/// Every page of `doc` into one PDF, in order, each page's facts added to `report` once its PDF
/// page is written; the PDF. The first refusal or bug stops it. `ole2` is tag 37680's compound
/// file as `convert` opened it, for `DICT`.
fn write_pages<'a>(
    doc: &Document<'a>,
    ole2: Option<Result<Ole2<'a>, Ole2Error>>,
    info: &Info<'_>,
    faces: &mut Faces,
    report: &mut Report,
) -> Result<Vec<u8>, Stop> {
    let mut writer = Writer::new(info, Budget::new())?;
    let mut decoder = Decoder::with_ole2(doc, ole2);
    let mut emfs = emf::Reader::new();
    let mut texts = textlayer::Reader::new();
    // One a file: its totals of §8 run across the pages.
    let mut marks = marks::Reader::new();
    for (i, page) in doc.pages.iter().enumerate() {
        let n = i + 1;
        let page_report;
        (writer, page_report) = if page.kind == PageKind::Vector {
            vector_page(writer, page, n, faces, &mut emfs, &mut marks)?
        } else {
            picture_page(writer, page, n, &mut decoder, faces, &mut texts, &mut marks)?
        };
        report.add_page(&page_report).map_err(|e| match e {
            AddError::Refused(refusal) => Stop::Refused(refusal),
            AddError::Bug(what) => Stop::Bug(Bug(what)),
        })?;
    }
    Ok(writer.finish()?)
}

/// The report's fields every page has, of the container's page.
fn base<'a>(page: &crate::container::Page<'a>, n: usize) -> PageReport<'a> {
    PageReport {
        page: n as u64,
        kind: raster::report_kind(page).to_owned(),
        compression: u64::from(page.kind.code()),
        pixels: [u64::from(page.width), u64::from(page.height)],
        dpi: [page.dpi_x, page.dpi_y],
        turn: 0,
        text_layer: String::new(),
        words_moved: 0,
        words_skipped: 0,
        image: None,
        marks: None,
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

/// Tag 37679's text for `modi_text`; `None` when absent or unreadable.
fn modi_text(text: ModiText<'_>) -> Option<&str> {
    match text {
        ModiText::Text(t) => Some(t),
        ModiText::Absent | ModiText::Unreadable(_) => None,
    }
}

/// A vector page (34719): inflated, walked, drawn with the file's fonts, written with its marks.
fn vector_page<'a>(
    writer: Writer,
    page: &crate::container::Page<'a>,
    n: usize,
    faces: &mut Faces,
    emfs: &mut emf::Reader,
    marks: &mut marks::Reader,
) -> Result<(Writer, PageReport<'a>), Stop> {
    let strip = emfs.inflate(page).map_err(|r| on_page(r, n))?;
    let turn = strip.header().turn;
    let emf_bytes = strip.emf().len() as u64;
    let (claimed, mut drawn) = {
        let mut records = emfs.records(strip.emf()).map_err(|r| on_page(r, n))?;
        let claimed = u64::from(records.header().records_claimed);
        let drawn = draw_page_with(&mut records, turn, Sheet::of(page), faces)
            .map_err(|r| on_page(r, n))?;
        (claimed, drawn)
    };
    let mut facts = std::mem::take(&mut drawn.facts);
    // The EMF is handed on, not copied: the writer frees it once the page is walked (§8).
    let (writer, left_out, mark_facts, read) =
        writer.add_marked_vector_page(drawn, strip.into_emf(), Grid::of(page), faces, || {
            marks.read_page(page)
        })?;
    let (fonts, fonts_cut) = group::page_fonts(Some(&facts.text), &mark_facts);
    let mut r = base(page, n);
    r.turn = u64::from(turn.degrees());
    r.text_layer = "emf".to_owned();
    r.marks = group::marks_report(&read, &mark_facts).map_err(|what| Stop::Bug(Bug(what)))?;
    r.emf = Some(EmfReport {
        bytes: emf_bytes,
        records: facts.records,
        records_claimed: claimed,
        device_mismatch: facts.device_mismatch.map(|d| d.map(i64::from)),
    });
    r.unsupported = group::vector_unsupported(&facts, &left_out);
    r.unkeyed = group::vector_unkeyed(&facts);
    r.no_unicode = group::no_unicode(Some(&facts.text), &mark_facts);
    r.missing_glyphs = group::missing_glyphs(Some(&facts.text), &mark_facts);
    r.outside_page = facts.outside_page;
    r.emf_text = Some(std::mem::take(&mut facts.text.emf_text));
    r.modi_text = modi_text(ModiText::of(page.text));
    r.fonts = fonts;
    r.fonts_cut = fonts_cut;
    Ok((writer, r))
}

/// A picture page (34720, 34718, 4): decoded, its samples hashed as the PDF has them, written with
/// its text layer and its marks.
fn picture_page<'a>(
    writer: Writer,
    page: &crate::container::Page<'a>,
    n: usize,
    decoder: &mut Decoder<'_>,
    faces: &mut Faces,
    texts: &mut textlayer::Reader,
    marks: &mut marks::Reader,
) -> Result<(Writer, PageReport<'a>), Stop> {
    let mut pixels = Sha256::new();
    let mut modi = ModiText::Absent;
    let (writer, facts, read) = writer.add_picture_page(
        page,
        decoder,
        faces,
        |row| pixels.update(row),
        || {
            let text = texts.read_page(page);
            modi = text.modi_text;
            text.layer
        },
        || marks.read_page(page),
    )?;
    let mut r = base(page, n);
    r.text_layer = facts.text_layer.state.to_string();
    r.words_moved = facts.text_layer.words_moved;
    r.words_skipped = facts.text_layer.words_skipped;
    r.image = Some(ImageReport {
        strip_bytes: page.strip.len() as u64,
        components: u64::from(facts.image.components),
        bits: u64::from(facts.image.bits),
        stored_bytes: facts.image.stored_bytes,
        pixels_sha256: sha256::hex(&pixels.finish()),
    });
    r.marks = group::marks_report(&read, &facts.marks).map_err(|what| Stop::Bug(Bug(what)))?;
    r.no_unicode = group::no_unicode(None, &facts.marks);
    r.missing_glyphs = group::missing_glyphs(None, &facts.marks);
    let (fonts, fonts_cut) = group::page_fonts(None, &facts.marks);
    r.fonts = fonts;
    r.fonts_cut = fonts_cut;
    r.modi_text = modi_text(modi);
    Ok((writer, r))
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
    use crate::pdf::{Cap, OverCap};
    use crate::refusal::Code;

    #[test]
    fn a_bug_says_so_in_fixed_words() {
        assert_eq!(
            Bug("a PDF without pages").to_string(),
            "bug: a PDF without pages"
        );
    }

    #[test]
    fn a_writer_s_refusal_stops_as_a_refusal_and_its_bug_as_a_bug() {
        let refused = Refusal::new(Code::Compression, "5").with_page(3);
        assert!(matches!(
            Stop::from(WriteError::Refused(refused.clone())),
            Stop::Refused(r) if r == refused
        ));
        let over = WriteError::OverCap {
            page: Some(2),
            over: OverCap {
                cap: Cap::PdfBytes,
                sum: 1,
            },
        };
        assert!(matches!(
            Stop::from(over),
            Stop::Refused(r) if r.code == Code::TooLarge && r.page == Some(2)
        ));
        assert!(matches!(
            Stop::from(WriteError::Bug("made up")),
            Stop::Bug(Bug("made up"))
        ));
        assert!(matches!(
            Stop::from(WriteError::VectorPage(1)),
            Stop::Bug(_)
        ));
    }

    #[test]
    fn a_refusal_without_a_page_gets_the_page_and_one_with_keeps_its_own() {
        let page = |s: Stop| match s {
            Stop::Refused(r) => r.page,
            Stop::Bug(_) => panic!("a refusal"),
        };
        assert_eq!(
            page(on_page(Refusal::new(Code::BadContainer, "x"), 4)),
            Some(4)
        );
        let own = Refusal::new(Code::BadContainer, "x").with_page(2);
        assert_eq!(page(on_page(own, 4)), Some(2));
    }

    #[test]
    fn the_marks_of_a_page_go_to_the_writer_whole() {
        use crate::marks::{Fault, Mark, Marks, PageMarks, Unread, Unsupported};
        assert!(PageMarks::Absent.as_ref().is_empty());
        let unread = PageMarks::Unread(Unread {
            fault: Fault::Tag,
            detail: "made up",
        });
        assert!(unread.as_ref().is_empty());
        let one = Mark::Unsupported(Unsupported {
            kind: None,
            fault: Fault::Xml,
            detail: "made up",
            bounds: None,
        });
        let read = PageMarks::Read(Marks {
            list: vec![one.clone()],
            past_cap: 2,
        });
        assert_eq!(read.as_ref(), [one]);
    }

    /// A tag 37680 holding a `DICT` and a fonts stream, each of which reads alone, and a file of
    /// one `BLCT` page that needs `DICT` with it on its first page.
    fn fonts_and_dict() -> (Vec<u8>, Vec<u8>) {
        use crate::enc::{blct, font};
        let d = blct::good();
        let fonts = font::inflated(&[("Face A", font::eot(&[7; 64], 0))]);
        let tag = crate::common::build_cfb(&[
            ("prop2", d.dict()),
            ("Fonts", font::stream(&fonts, fonts.len() as u32)),
        ])
        .bytes;
        let file = blct::file(&[(d.strip(), 24, 16)], Some(&tag)).bytes;
        (tag, file)
    }

    #[test]
    fn tag_37680_is_opened_once_and_its_fonts_and_dict_both_read() {
        let (tag, file) = fonts_and_dict();
        let doc = Document::parse(&file).unwrap();
        assert_eq!(doc.ole2, Tag::Present(&tag[..]));
        // The pieces, as `convert` joins them: the fonts, then `DICT` from the same open.
        let before = crate::ole2::opens();
        let mut ole2 = Some(Ole2::open(&tag));
        let faces = Faces::of_ole2(ole2.as_mut());
        assert_eq!(faces.unread(), None, "the fonts are read");
        let mut decoder = Decoder::with_ole2(&doc, ole2);
        decoder.decode_blc(&doc.pages[0]).unwrap();
        assert_eq!(crate::ole2::opens() - before, 1, "one open for both");
        // The whole file.
        let before = crate::ole2::opens();
        let options = Options {
            moment: Moment::from(std::time::UNIX_EPOCH),
            creator: None,
            search: None,
        };
        let done = convert(&file, options).unwrap();
        assert_eq!(done.outcome, Outcome::Converted);
        assert_eq!(crate::ole2::opens() - before, 1, "convert opens it once");
    }

    #[test]
    fn a_failed_open_is_the_fonts_container_fault_and_blct_dict() {
        let (tag, file) = fonts_and_dict();
        let mut bad = file.clone();
        // The compound file's signature, cut: the open fails, once, for both readers.
        let at = bad.windows(tag.len()).position(|w| w == &tag[..]).unwrap();
        bad[at] ^= 0xFF;
        let doc = Document::parse(&bad).unwrap();
        let Tag::Present(bytes) = doc.ole2 else {
            panic!("the tag is there")
        };
        let mut ole2 = Some(Ole2::open(bytes));
        let e = *ole2.as_ref().unwrap().as_ref().unwrap_err();
        assert!(matches!(
            Faces::of_ole2(ole2.as_mut()).unread(),
            Some(crate::font::Missing::Container(k)) if k == e.kind
        ));
        let refusal = Decoder::with_ole2(&doc, ole2)
            .decode_blc(&doc.pages[0])
            .unwrap_err();
        assert_eq!(refusal.code, crate::refusal::Code::BlctDict);
        assert_eq!(refusal.detail, format!("tag 37680: {e}"));
    }

    #[test]
    fn a_refused_file_carries_the_refusal_its_report_writes() {
        let options = || Options {
            moment: Moment::from(std::time::UNIX_EPOCH),
            creator: None,
            search: None,
        };
        let refusal = Document::parse(b"not an MDI").unwrap_err();
        let done = convert(b"not an MDI", options()).unwrap();
        assert_eq!(done.outcome, Outcome::Refused);
        assert_eq!(done.refusal.as_ref(), Some(&refusal));
        let json = String::from_utf8(done.report).unwrap();
        assert!(
            json.contains(&format!("\"code\": \"{}\"", refusal.code))
                || json.contains(&format!("\"code\":\"{}\"", refusal.code)),
            "{json}"
        );
        // Refused on a page: the page is in both.
        let (_, file) = fonts_and_dict();
        let mut cut = file.clone();
        let strip = crate::enc::blct::good().strip();
        let at = cut
            .windows(strip.len())
            .position(|w| w == &strip[..])
            .unwrap();
        cut[at..at + strip.len()].fill(0);
        let done = convert(&cut, options()).unwrap();
        assert_eq!(done.outcome, Outcome::Refused);
        let r = done.refusal.unwrap();
        assert_eq!(r.page, Some(1));
        let json = String::from_utf8(done.report).unwrap();
        assert!(json.contains(r.code.as_str()), "{json}");
        assert_eq!(convert(&file, options()).unwrap().refusal, None);
    }
}

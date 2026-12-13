//! The note-text reader against real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_notes_text -- --ignored --nocapture`
//!
//! Reads every text note of every file and prints counts only: never a name or a note's text.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::Document;
use mdi_convert::draw::{Found, note_face};
use mdi_convert::font::Faces;
use mdi_convert::font::search::{Dirs, Limits as SearchLimits, Search};
use mdi_convert::marks::layout::{Overflow, SIDE, measure, overflow, wrap};
use mdi_convert::marks::rtf::read;
use mdi_convert::marks::{Mark, PageMarks, Reader};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            walk(&e.path(), out);
        } else if t.is_file() {
            out.push(e.path());
        }
    }
}

fn is_mdi(p: &Path) -> bool {
    let mut four = [0u8; 4];
    fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut four))
        .is_ok()
        && four == *b"EP*\0"
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn every_note_text_reads() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    let (mut notes, mut paragraphs, mut chars, mut plain, mut fffd, mut empty) =
        (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut why: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut unparsed = 0u64;
    for p in all.iter().filter(|p| is_mdi(p)) {
        let Ok(data) = fs::read(p) else {
            unparsed += 1;
            continue;
        };
        let Ok(doc) = Document::parse(&data) else {
            unparsed += 1;
            continue;
        };
        let mut reader = Reader::new();
        for page in &doc.pages {
            let PageMarks::Read(m) = reader.read_page(page) else {
                continue;
            };
            for mark in &m.list {
                let Mark::Note(n) = mark else { continue };
                let t = read(&n.rtf);
                notes += 1;
                paragraphs += t.paragraphs().count() as u64;
                chars += t.chars as u64;
                fffd += t.text.chars().filter(|&c| c == '\u{FFFD}').count() as u64;
                if t.text.is_empty() {
                    empty += 1;
                }
                if t.plain() {
                    plain += 1;
                    for r in &t.reasons {
                        *why.entry(r.as_str()).or_default() += 1;
                    }
                }
            }
        }
    }
    eprintln!("notes {notes}, paragraphs {paragraphs}, characters {chars} (breaks included)");
    eprintln!("plain {plain}, empty text {empty}, U+FFFD {fffd}, unparsed files {unparsed}");
    for (k, n) in &why {
        eprintln!("plain because {k}: {n}");
    }
    assert_eq!(unparsed, 0, "files not read");
    assert!(notes >= 53, "text nodes: {notes}");
    // MDI-FORMAT §13.6: every note seen is the one shape, and no byte of code page 1252 is a hole.
    assert_eq!(plain, 0, "notes outside the shape: {why:?}");
    assert_eq!(fffd, 0, "U+FFFD in the text");
}

/// The sizes the memory row of spec 0001 §8 counts a note's text at.
#[test]
fn held_sizes_are_those_of_the_spec() {
    use mdi_convert::marks::layout::{Glyph, Line};
    assert_eq!(std::mem::size_of::<Glyph>(), 16);
    assert_eq!(std::mem::size_of::<Line>(), 24);
    assert!(std::mem::size_of::<krilla::text::KrillaGlyph>() <= 48);
}

/// Lays out every local note as the drawing does and prints counts only.
#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn every_note_lays_out() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    // The machine's fonts, and `<media>/fonts` when it is there (a copy of a Tahoma for a run in
    // the container, which cannot see the Mac's fonts).
    let extra = Path::new(&root).join("fonts");
    let dirs = if extra.is_dir() {
        vec![extra]
    } else {
        Vec::new()
    };
    let mut faces =
        Faces::default().searching(Search::new(Dirs::platform(dirs), SearchLimits::default()));
    let face = note_face(&mut faces).expect("a note face");
    let kind = match face.font_use.found {
        Found::System => "the machine's Tahoma",
        Found::FontDir => "Tahoma from a font directory",
        Found::Substitute => "Liberation Sans (bundled)",
        Found::Embedded => "an embedded face",
        _ => "another face",
    };
    eprintln!("font used: {kind}");
    let (mut notes, mut lines, mut paragraphs) = (0u64, 0u64, 0u64);
    let (mut wrapped, mut fits, mut over_box, mut over_page, mut missing) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut failed = 0u64;
    for p in all.iter().filter(|p| is_mdi(p)) {
        let Ok(data) = fs::read(p) else { continue };
        let Ok(doc) = Document::parse(&data) else {
            continue;
        };
        let mut reader = Reader::new();
        for page in &doc.pages {
            let PageMarks::Read(m) = reader.read_page(page) else {
                continue;
            };
            let sheet = [
                f64::from(page.width) * 1000.0 / page.dpi_x,
                f64::from(page.height) * 1000.0 / page.dpi_y,
            ];
            for mark in &m.list {
                let Mark::Note(n) = mark else { continue };
                let t = read(&n.rtf);
                let Some(measured) = measure(&t.text, &face.font, face.letters) else {
                    failed += 1;
                    continue;
                };
                let room = f64::from(n.hosted.width) - 2.0 * SIDE;
                let Some(laid) = wrap(&measured.glyphs, room) else {
                    failed += 1;
                    continue;
                };
                notes += 1;
                let paras = t.paragraphs().count() as u64;
                paragraphs += paras;
                lines += laid.len() as u64;
                missing += measured.missing;
                if laid.len() as u64 > paras {
                    wrapped += 1;
                }
                if laid.len() as f64 * 151.0 <= f64::from(n.hosted.height) {
                    fits += 1;
                }
                match overflow(&laid, n.hosted, n.transform, sheet) {
                    Overflow::None => {}
                    Overflow::Box => over_box += 1,
                    Overflow::Page => over_page += 1,
                }
            }
        }
    }
    eprintln!("notes {notes}, paragraphs {paragraphs}, lines {lines}, not laid out {failed}");
    eprintln!(
        "notes that wrap beyond their paragraphs {wrapped}, notes whose lines fit their box height {fits}"
    );
    eprintln!("overflow: box {over_box}, page {over_page}; missing glyphs {missing}");
    assert_eq!(failed, 0);
}

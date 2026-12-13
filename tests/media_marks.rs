//! The marks reader against real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_marks -- --ignored --nocapture`
//!
//! Every page with tag 37686 must read with no unread tag and no unsupported node. Prints counts
//! by kind and by fault only: never a name, a text or a pixel of a file.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::Document;
use mdi_convert::marks::{Kind, Mark, PageMarks, Reader};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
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
fn every_marks_tag_reads_with_no_fault() {
    // A run with no media is a failure, not a pass: an unset or empty variable must be seen.
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    let (mut files, mut pages, mut absent, mut unread_n, mut read_n) = (0u64, 0u64, 0u64, 0, 0u64);
    let (mut strokes, mut notes, mut pictures, mut unsupported_n, mut points) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut past_cap = 0u64;
    let mut unread: BTreeMap<String, u64> = BTreeMap::new();
    let mut unsupported: BTreeMap<String, u64> = BTreeMap::new();
    // MDI files that could not be read or parsed: each is a failure, never skipped.
    let (mut unreadable, mut unparsed) = (0u64, 0u64);
    for p in all.iter().filter(|p| is_mdi(p)) {
        let Ok(data) = fs::read(p) else {
            unreadable += 1;
            continue;
        };
        let Ok(doc) = Document::parse(&data) else {
            unparsed += 1;
            continue;
        };
        files += 1;
        let mut reader = Reader::new();
        for page in &doc.pages {
            match reader.read_page(page) {
                PageMarks::Absent => absent += 1,
                PageMarks::Unread(u) => {
                    pages += 1;
                    unread_n += 1;
                    *unread
                        .entry(format!("{}: {}", u.fault, u.detail))
                        .or_default() += 1;
                }
                PageMarks::Read(m) => {
                    pages += 1;
                    read_n += 1;
                    past_cap += m.past_cap;
                    for mark in &m.list {
                        match mark {
                            Mark::Stroke(s) => {
                                strokes += 1;
                                points += s.points.len() as u64;
                            }
                            Mark::Note(_) => notes += 1,
                            Mark::Picture(_) => pictures += 1,
                            Mark::Unsupported(u) => {
                                unsupported_n += 1;
                                let kind = match u.kind {
                                    Some(Kind::Ink) => "ink",
                                    Some(Kind::Text) => "text",
                                    Some(Kind::Picture) => "picture",
                                    None => "none",
                                };
                                *unsupported
                                    .entry(format!("{} ({kind}): {}", u.fault, u.detail))
                                    .or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!("files {files}, unreadable {unreadable}, unparsed {unparsed}");
    eprintln!("pages with the tag {pages}; absent {absent}");
    eprintln!("Absent {absent}, Unread {unread_n}, Read {read_n}");
    eprintln!(
        "Stroke {strokes}, Note {notes}, Picture {pictures}, Unsupported {unsupported_n}, past cap {past_cap}"
    );
    eprintln!("total points {points}");
    for (k, n) in &unread {
        eprintln!("unread  {n:>6}  {k}");
    }
    for (k, n) in &unsupported {
        eprintln!("unsupported  {n:>6}  {k}");
    }
    assert_eq!(unreadable + unparsed, 0, "files not read or parsed");
    assert_eq!(unread_n, 0, "unread tags: {unread:?}");
    assert_eq!(unsupported_n, 0, "unsupported nodes: {unsupported:?}");
    assert_eq!(past_cap, 0, "nodes past a cap");
    // The local floor (probes/marks/NOTES.md); the share holds more (MDI-FORMAT §13).
    assert!(pages >= 47, "pages with the tag: {pages}");
    assert!(strokes >= 862, "ink nodes: {strokes}");
    assert!(notes >= 53, "text nodes: {notes}");
    assert!(pictures >= 1, "picture nodes: {pictures}");
}

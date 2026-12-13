//! The container and OLE2 readers against real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media -- --ignored --nocapture`
//!
//! Walks the directory for regular files starting `EP*\0` (the first four bytes of any other file
//! are all that is read) and asserts that each parses as a `Document`. It prints counts, sizes and
//! file indexes only: never a name, a tag's text or a byte of a file.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, IntTag, PageKind, Tag};
use mdi_convert::ole2::Ole2;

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

fn starts_with_magic(p: &Path) -> bool {
    let mut four = [0u8; 4];
    fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut four))
        .is_ok()
        && four == *b"EP*\0"
}

/// A tag 37686 value is packed: five u32 (2, unpacked size, 1, ffffffff, 0), then a zlib stream
/// (MDI-FORMAT §13.1). The crate has no inflater yet, so only that header is checked here.
fn marks_header_ok(v: &[u8]) -> bool {
    let word = |i: usize| {
        v.get(4 * i..4 * i + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_le_bytes)
    };
    word(0) == Some(2) && word(2) == Some(1) && word(3) == Some(u32::MAX) && word(4) == Some(0)
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn real_files_parse() {
    let Some(root) = std::env::var_os("MDI_TEST_MEDIA") else {
        println!("MDI_TEST_MEDIA is not set: nothing to do");
        return;
    };
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    let mdi: Vec<&PathBuf> = all.iter().filter(|p| starts_with_magic(p)).collect();
    println!(
        "regular files: {}, starting EP*\\0: {}",
        all.len(),
        mdi.len()
    );

    let mut kinds: BTreeMap<u16, usize> = BTreeMap::new();
    let mut refusals: Vec<(usize, &'static str)> = Vec::new();
    let (mut ole2_tags, mut ole2_open, mut dict_ok) = (0, 0, 0);
    let (mut marks, mut marks_shaped) = (0, 0);
    let mut pages = 0;
    let mut unreadable = 0;
    let mut g4_tags_present = 0;
    for (index, p) in mdi.iter().enumerate() {
        let Ok(bytes) = fs::read(p) else {
            refusals.push((index, "unreadable"));
            continue;
        };
        let doc = match Document::parse(&bytes) {
            Ok(d) => d,
            Err(r) => {
                refusals.push((index, r.code.as_str()));
                continue;
            }
        };
        for page in &doc.pages {
            pages += 1;
            *kinds.entry(page.kind.code()).or_default() += 1;
            for t in [page.date, page.text, page.positions, page.marks] {
                unreadable += usize::from(matches!(t, Tag::Unreadable(_)));
            }
            for t in [page.fill_order, page.g4_options] {
                unreadable += usize::from(matches!(t, IntTag::Unreadable(_)));
                g4_tags_present += usize::from(t != IntTag::Absent);
            }
            if let Tag::Present(v) = page.marks {
                marks += 1;
                marks_shaped += usize::from(marks_header_ok(v));
            }
        }
        unreadable += usize::from(matches!(doc.ole2, Tag::Unreadable(_)));
        if let Tag::Present(v) = doc.ole2 {
            ole2_tags += 1;
            if let Ok(mut o) = Ole2::open(v) {
                ole2_open += 1;
                dict_ok += usize::from(o.read_dict().is_ok());
            }
        }
    }
    println!(
        "parsed documents: {}, pages: {pages}",
        mdi.len() - refusals.len()
    );
    for (code, n) in &kinds {
        let name = match *code {
            c if c == PageKind::Vector.code() => "vector",
            c if c == PageKind::Ptc.code() => "ptc",
            c if c == PageKind::Blc.code() => "blc",
            c if c == PageKind::G4.code() => "g4",
            _ => "other",
        };
        println!("pages of code {code} ({name}): {n}");
    }
    println!(
        "tag 37680 values: {ole2_tags}, opened by the OLE2 reader: {ole2_open}, DICT read: {dict_ok}"
    );
    println!(
        "tag 37686 values: {marks}, header-shaped: {marks_shaped} (packed; the crate has no zlib \
         inflater yet, so none is opened)"
    );
    for (index, code) in &refusals {
        println!("refused: file index {index}, code {code}");
    }
    println!("kept tags unreadable: {unreadable}, tags 266 or 293 present: {g4_tags_present}");
    assert!(
        !mdi.is_empty(),
        "no MDI file under MDI_TEST_MEDIA: the test saw nothing"
    );
    assert!(refusals.is_empty(), "{} files refused", refusals.len());
    assert_eq!(unreadable, 0, "kept tags that cannot be read");
    assert_eq!(
        ole2_open, ole2_tags,
        "tag 37680 values the OLE2 reader refused"
    );
    assert_eq!(dict_ok, ole2_open, "OLE2 files whose DICT cannot be read");
    assert_eq!(
        marks_shaped, marks,
        "tag 37686 values without the packed header"
    );
}

//! The document's embedded fonts (tag 37680) of real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_fonts -- --ignored --nocapture`
//!
//! Walks the directory for regular files starting `EP*\0`, reads every document's tag 37680 and
//! asserts that every entry's own EOT unwraps and passes check 1, that every face name finds its
//! font, and that the share's 797 entries are all there (spec 0001 §10.1: 797 fonts on 717 pages).
//! It prints how many entries hold another font than the first of their name (MDI-FORMAT §4 says
//! none). It fails when `MDI_TEST_MEDIA` is unset, empty or holds no font. It prints counts only:
//! never a name of a file or a face, a tag's text or a byte of a file.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, Tag};
use mdi_convert::font::{Embedded, Missing, Origin, check_face};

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

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn every_embedded_font_is_found_and_passes_check_1() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|r| !r.is_empty())
        .expect("MDI_TEST_MEDIA is not set");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    let (mut documents, mut tags, mut with_fonts) = (0usize, 0usize, 0usize);
    let (mut entries, mut found, mut passed, mut glyphs) = (0usize, 0usize, 0usize, 0u64);
    let (mut unwrapped, mut other_font) = (0usize, 0usize);
    let mut missing: BTreeMap<String, usize> = BTreeMap::new();
    let mut failed: BTreeMap<String, usize> = BTreeMap::new();
    let (mut largest, mut no_stream) = (0usize, 0usize);
    for p in all.iter().filter(|p| starts_with_magic(p)) {
        let Ok(bytes) = fs::read(p) else { continue };
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        documents += 1;
        let Tag::Present(v) = doc.ole2 else { continue };
        tags += 1;
        let embedded = match Embedded::open(v) {
            Ok(e) => e,
            Err(Missing::NoStream) => {
                no_stream += 1;
                continue;
            }
            Err(m) => {
                *missing.entry(format!("{m:?}")).or_default() += 1;
                continue;
            }
        };
        with_fonts += 1;
        entries += embedded.entries();
        // Every entry's own EOT, by its place in the chain; and its name finds a font, the first
        // entry's of that name, which is compared with its own.
        for i in 0..embedded.entries() {
            let own = match embedded.font(i) {
                Ok(font) => font,
                Err(m) => {
                    *missing.entry(format!("{m:?}")).or_default() += 1;
                    continue;
                }
            };
            unwrapped += 1;
            largest = largest.max(own.len());
            match check_face(&own, 0, Origin::Embedded) {
                Ok(c) => {
                    passed += 1;
                    glyphs += u64::from(c.glyphs);
                }
                Err(e) => *failed.entry(format!("{e:?}")).or_default() += 1,
            }
            let Some(name) = embedded.name(i) else {
                *missing.entry("no name".to_string()).or_default() += 1;
                continue;
            };
            match embedded.find(name) {
                Ok(first) => {
                    found += 1;
                    if first != own {
                        other_font += 1;
                    }
                }
                Err(m) => *missing.entry(format!("find, {m:?}")).or_default() += 1,
            }
        }
    }
    println!(
        "documents: {documents}, with a tag 37680: {tags}, with fonts: {with_fonts}, without: {no_stream}"
    );
    println!(
        "entries: {entries}, unwrapped: {unwrapped}, passing check 1: {passed}, names found: {found}"
    );
    println!("entries holding another font than the first of their name: {other_font}");
    println!("glyphs: {glyphs}, largest font: {largest} bytes");
    for (k, n) in &missing {
        println!("missing, {k}: {n}");
    }
    for (k, n) in &failed {
        println!("check 1 failed, {k}: {n}");
    }
    assert!(
        with_fonts > 0 && entries > 0,
        "no embedded font under MDI_TEST_MEDIA"
    );
    assert!(missing.is_empty(), "{missing:?}");
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!((unwrapped, passed, found), (entries, entries, entries));
    // The share's count (spec 0001 §3a, §10.1; MDI-FORMAT §4).
    assert_eq!(entries, SHARE_ENTRIES);
}

/// Entries of tag 37680 on the share: every one is a font that passes both checks.
const SHARE_ENTRIES: usize = 797;

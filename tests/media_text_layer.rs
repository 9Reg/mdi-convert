//! The text layer's reader against real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_text_layer -- --ignored --nocapture`
//!
//! Prints counts only: never a name, a text or a pixel of a file.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::textlayer::{ModiText, Place, Reader, TextLayer};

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
fn every_text_layer_reads() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    let mut n: BTreeMap<&str, u64> = BTreeMap::new();
    let mut dropped: BTreeMap<String, u64> = BTreeMap::new();
    let mut add = |k: &'static str, v: u64| *n.entry(k).or_default() += v;
    for p in all.iter().filter(|p| is_mdi(p)) {
        let Ok(data) = fs::read(p) else {
            add("files unreadable", 1);
            continue;
        };
        let Ok(doc) = Document::parse(&data) else {
            add("files unparsed", 1);
            continue;
        };
        add("files", 1);
        let mut reader = Reader::new();
        for page in &doc.pages {
            let raster = page.kind != PageKind::Vector;
            let both = !matches!(page.text, Tag::Absent) && !matches!(page.positions, Tag::Absent);
            if both {
                add(
                    if raster {
                        "raster pages with both tags"
                    } else {
                        "vector pages with both tags"
                    },
                    1,
                );
            }
            let t = reader.read_page(page);
            if let ModiText::Unreadable(d) = t.modi_text {
                *dropped
                    .entry(format!(
                        "modi_text null, {}: {}",
                        if raster { "raster" } else { "vector" },
                        d.fault
                    ))
                    .or_default() += 1;
            }
            match t.layer {
                TextLayer::None => {}
                TextLayer::Dropped(d) => {
                    *dropped
                        .entry(format!(
                            "{} {}: {}",
                            if raster { "raster" } else { "vector" },
                            d.fault,
                            d.detail
                        ))
                        .or_default() += 1;
                }
                TextLayer::Read(l) => {
                    add("layers read", 1);
                    add("words", l.word_count() as u64);
                    add("lines", u64::from(l.lines()));
                    add("zones", u64::from(l.zones()));
                    add("words moved", l.counts().moved);
                    add("words outside", l.counts().outside);
                    add("words skipped", l.counts().skipped);
                    add("empty boxes", l.counts().empty);
                    if l.counts().empty > 0 {
                        add("pages with an empty box", 1);
                    }
                    let m = l.matrix();
                    if (m.m11, m.m12, m.m21, m.m22) != (1, 0, 0, 1) {
                        add("pages turned by the matrix", 1);
                    }
                    let off = l.words().filter(|(_, w)| w.place == Place::Off).count();
                    add("words off the page", off as u64);
                    let blank = l.words().filter(|(s, _)| s.is_empty()).count();
                    add("words of control characters only", blank as u64);
                    if blank > 0 {
                        add("pages with a control-only word", 1);
                    }
                    add(
                        "raster pages with both tags, read",
                        u64::from(raster && both),
                    );
                    add("words partly outside", l.counts().partly);
                    if l.counts().partly > 0 {
                        add("pages with a word partly outside", 1);
                    }
                    if (m.m11, m.m12, m.m21, m.m22) == (1, 0, 0, 1) && (m.dx, m.dy) != (0, 0) {
                        add("pages shifted only", 1);
                    }
                }
            }
        }
    }
    for (k, v) in &n {
        eprintln!("{k}: {v}");
    }
    for (k, v) in &dropped {
        eprintln!("dropped  {v:>6}  {k}");
    }
    assert_eq!(n.get("files unreadable").copied().unwrap_or(0), 0);
    assert_eq!(n.get("files unparsed").copied().unwrap_or(0), 0);
    // Any set: no raster layer dropped, and a moved word is an outside one.
    let get = |k: &str| n.get(k).copied().unwrap_or(0);
    assert!(
        !dropped.keys().any(|k| k.starts_with("raster ")),
        "a raster layer dropped"
    );
    assert!(get("words moved") <= get("words outside"));
    // The local set's figures (`test-media`, measured with probes/text-positions; spec 0001 §3b).
    if get("raster pages with both tags") == 2382 {
        assert_eq!(get("raster pages with both tags, read"), 2382);
        assert_eq!((get("empty boxes"), get("pages with an empty box")), (6, 2));
        assert_eq!(get("words of control characters only"), 3);
        assert_eq!(get("words outside"), 0);
        assert_eq!(
            (
                get("words partly outside"),
                get("pages with a word partly outside")
            ),
            (2, 1)
        );
        assert_eq!(get("pages turned by the matrix"), 96);
    }
}

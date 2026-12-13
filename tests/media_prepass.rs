//! The whole-file pre-pass's cost on real files (not run by default): every local MDI parsed and
//! put through `convert::prepass` alone (each vector page inflated and its records walked for the
//! codes of its fonts; no drawing, no font loaded), timed, then the same pages inflated and walked
//! with nothing noted, so the pre-pass's own share of the time is apart from inflation's.
//!
//! `MDI_TEST_MEDIA=<repo>/test-media scripts/cargo.sh test --release --test media_prepass -- --ignored --nocapture`
//!
//! Prints counts and seconds only, never a name. It fails when no file is found.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mdi_convert::container::{Document, PageKind};
use mdi_convert::convert::prepass;
use mdi_convert::emf::Reader;
use mdi_convert::font::Faces;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mdi")) {
            out.push(p);
        }
    }
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn the_pre_pass_of_every_local_file_is_timed() {
    let Some(root) = std::env::var_os("MDI_TEST_MEDIA") else {
        println!("MDI_TEST_MEDIA is not set: nothing to do");
        return;
    };
    let mut files = vec![];
    walk(Path::new(&root), &mut files);
    assert!(!files.is_empty(), "no file found");
    let (mut parsed, mut vector_files, mut vector_pages, mut inflated) = (0u64, 0u64, 0u64, 0u64);
    let (mut pre, mut bare, mut slowest) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    for path in &files {
        let bytes = std::fs::read(path).unwrap();
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        parsed += 1;
        let pages = doc
            .pages
            .iter()
            .filter(|p| p.kind == PageKind::Vector)
            .count() as u64;
        if pages == 0 {
            continue;
        }
        vector_files += 1;
        vector_pages += pages;
        let mut faces = Faces::default();
        let start = Instant::now();
        prepass(&doc, &mut faces);
        let took = start.elapsed();
        pre += took;
        slowest = slowest.max(took);
        // The same inflation and walk, nothing noted.
        let start = Instant::now();
        let mut reader = Reader::new();
        for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
            let Ok(strip) = reader.inflate(page) else {
                break;
            };
            inflated += strip.emf().len() as u64;
            let Ok(mut records) = reader.records(strip.emf()) else {
                break;
            };
            while let Ok(Some(_)) = records.next_record() {}
        }
        bare += start.elapsed();
    }
    println!(
        "files {} parsed {parsed} with a vector page {vector_files} vector pages {vector_pages} \
         inflated bytes {inflated}",
        files.len()
    );
    println!(
        "pre-pass {:.3} s (slowest file {:.3} s); inflate and walk alone {:.3} s",
        pre.as_secs_f64(),
        slowest.as_secs_f64(),
        bare.as_secs_f64()
    );
}

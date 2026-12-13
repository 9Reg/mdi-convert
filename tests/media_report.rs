//! Every local MDI through `convert` (spec 0001 §5): each converts or is refused with a report
//! that is JSON, every page has every key, `emf.records` is `records_claimed` or 2 less,
//! `marks.drawn` is at most `count`, no page's `modi_text` is cut, the report has the PDF's pages,
//! and a picture page's `pixels_sha256` is its image read back from the PDF (with a text layer or
//! marks too: `tests/report.rs` runs the same check on a made-up page of both). Counts only are printed, never a name.
//! The pages drawing a missing embedded face are counted (`pages embedded-font-missing`): only
//! they read the whole-file pre-pass's codes.
//!
//! The last line is one SHA-256 of every report, the files in sorted order and the moment fixed: a
//! change that must leave the reports byte for byte is run before and after and the lines compared.
//!
//! `MDI_TEST_MEDIA=<repo>/test-media scripts/cargo.sh test --release --test media_report -- --ignored --nocapture`

#[path = "common/json.rs"]
mod json;
#[path = "common/pdf.rs"]
mod reader;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use mdi_convert::convert::{Options, Outcome, convert};
use mdi_convert::date::Moment;
use mdi_convert::limits::MAX_REPORT_BYTES;
use mdi_convert::report::sha256::{Sha256, hex};
use reader::{Pdf, page_image_of, read_image};

const PAGE_KEYS: [&str; 20] = [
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
    "unsupported",
    "unkeyed",
    "no_unicode",
    "missing_glyphs",
    "outside_page",
    "emf_text",
    "modi_text",
    "fonts",
];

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
fn every_local_file_converts_with_a_report() {
    let Some(root) = std::env::var_os("MDI_TEST_MEDIA") else {
        println!("MDI_TEST_MEDIA is not set: nothing to do");
        return;
    };
    let mut files = vec![];
    walk(Path::new(&root), &mut files);
    // One order and one moment, so that two runs' reports can be compared by one hash.
    files.sort();
    let mut all_reports = Sha256::new();
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut add = |k: &str, n: u64| *counts.entry(k.to_owned()).or_default() += n;
    for (i, path) in files.iter().enumerate() {
        let bytes = std::fs::read(path).unwrap();
        let options = Options {
            moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
            creator: None,
            search: None,
        };
        // File numbers, never names.
        let done = convert(&bytes, options).unwrap_or_else(|bug| panic!("file {i}: {bug}"));
        assert!(
            (done.report.len() as u64) < MAX_REPORT_BYTES,
            "file {i}: report size"
        );
        all_reports.update(&(done.report.len() as u64).to_le_bytes());
        all_reports.update(&done.report);
        let report = json::parse(&done.report).unwrap_or_else(|e| panic!("file {i}: {e}"));
        add("files", 1);
        let Some(pdf) = done.pdf else {
            assert_eq!(done.outcome, Outcome::Refused);
            add(
                &format!("refused: {}", report.get("refusal").get("code").str()),
                1,
            );
            continue;
        };
        assert!(
            report.get("modi_text_cut").arr().is_empty(),
            "file {i}: modi_text cut"
        );
        let back = Pdf::parse(pdf);
        let pages = back.pages();
        assert_eq!(
            report.get("pages").arr().len(),
            pages.len(),
            "file {i}: pages"
        );
        for (n, page) in report.get("pages").arr().iter().enumerate() {
            assert_eq!(page.keys(), PAGE_KEYS, "file {i} page {}", n + 1);
            add(&format!("pages {}", page.get("kind").str()), 1);
            // A missing embedded face is the only reader of the pre-pass's codes (spec 0001 §3a):
            // none, and no PDF can differ by it.
            if page
                .get("unkeyed")
                .arr()
                .iter()
                .any(|e| e.get("kind").str() == "embedded-font-missing")
            {
                add("pages embedded-font-missing", 1);
            }
            let emf = page.get("emf");
            if !emf.is_null() {
                let (walked, claimed) =
                    (emf.get("records").u64(), emf.get("records_claimed").u64());
                assert!(
                    walked == claimed || walked + 2 == claimed,
                    "file {i} page {}",
                    n + 1
                );
            }
            let marks = page.get("marks");
            if !marks.is_null() && !marks.get("count").is_null() {
                assert!(marks.get("drawn").u64() <= marks.get("count").u64());
            }
            let image = page.get("image");
            if !image.is_null() {
                let mut h = Sha256::new();
                // The page's own image, among its layer's text and its marks.
                read_image(&back, page_image_of(&back, pages[n]), |row| h.update(row));
                assert_eq!(
                    image.get("pixels_sha256").str(),
                    hex(&h.finish()),
                    "file {i} page {}",
                    n + 1
                );
                add("picture pages read back equal", 1);
            }
        }
    }
    println!("{counts:#?}");
    // Counts only: one hash of every report, in the files' sorted order (a change that must not
    // change the report is run before and after and the two lines compared).
    println!("reports sha256: {}", hex(&all_reports.finish()));
}

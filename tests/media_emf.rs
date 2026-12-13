//! The vector strip and the EMF record walk against real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_emf -- --ignored --nocapture`
//!
//! Every vector page must inflate and walk with no refusal and no unsupported record. Prints counts
//! by record type and by reason only: never a name, a byte, a text or a pixel of a file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, PageKind};
use mdi_convert::emf::{Reader, Record};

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
fn every_vector_page_walks_with_no_fault() {
    // A run with no media is a failure, not a pass: an unset or empty variable must be seen.
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    // Every record type: how many records, and how many pages hold at least one (HEADER, type 1,
    // and EOF, type 14, included: one each a page).
    let mut by_type: BTreeMap<u32, u64> = BTreeMap::new();
    let mut pages_with: BTreeMap<u32, u64> = BTreeMap::new();
    let mut walked_total = 0u64;
    let mut unsupported: BTreeMap<String, u64> = BTreeMap::new();
    let mut refusals: BTreeMap<&'static str, u64> = BTreeMap::new();
    let (mut files, mut pages, mut bytes, mut claimed_off) = (0u64, 0u64, 0u64, 0u64);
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
        let mut reader = Reader::new();
        let mut any = false;
        for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
            any = true;
            pages += 1;
            let strip = match reader.inflate(page) {
                Ok(s) => s,
                Err(r) => {
                    // The detail holds field names and numbers only (spec 0001 §7).
                    if refusals.values().sum::<u64>() < 3 {
                        println!("refused: {r}");
                    }
                    *refusals.entry(r.code.as_str()).or_default() += 1;
                    continue;
                }
            };
            let emf = strip.emf();
            bytes += emf.len() as u64;
            let mut seen: BTreeSet<u32> = BTreeSet::new();
            seen.insert(1);
            *by_type.entry(1).or_default() += 1;
            let mut records = match reader.records(emf) {
                Ok(r) => r,
                Err(r) => {
                    *refusals.entry(r.code.as_str()).or_default() += 1;
                    continue;
                }
            };
            let claimed = records.header().records_claimed;
            loop {
                match records.next_record() {
                    Ok(Some(Record::Unsupported(u))) => {
                        seen.insert(u.kind);
                        *by_type.entry(u.kind).or_default() += 1;
                        *unsupported
                            .entry(format!("type {} {:?}", u.kind, u.why))
                            .or_default() += 1;
                    }
                    Ok(Some(r)) => {
                        seen.insert(r.kind());
                        *by_type.entry(r.kind()).or_default() += 1;
                    }
                    Ok(None) => {
                        seen.insert(14);
                        *by_type.entry(14).or_default() += 1;
                        break;
                    }
                    Err(r) => {
                        *refusals.entry(r.code.as_str()).or_default() += 1;
                        break;
                    }
                }
            }
            walked_total += records.walked();
            for k in seen {
                *pages_with.entry(k).or_default() += 1;
            }
            if u64::from(claimed) != records.walked() {
                claimed_off += 1;
            }
        }
        files += u64::from(any);
    }
    println!("files with vector pages {files}, vector pages {pages}, inflated bytes {bytes}");
    println!("records walked {walked_total}");
    println!("type records pages");
    for (k, n) in &by_type {
        println!("{k} {n} {}", pages_with.get(k).copied().unwrap_or(0));
    }
    println!("pages whose nRecords differs from the walk: {claimed_off}");
    println!("refusals {refusals:?}");
    println!("unsupported {unsupported:?}");
    println!("files unreadable {unreadable}, not parsed {unparsed}");
    assert!(
        pages > 0,
        "no vector page under MDI_TEST_MEDIA: the test saw nothing"
    );
    assert_eq!(
        (unreadable, unparsed),
        (0, 0),
        "MDI files not read or parsed"
    );
    assert!(refusals.is_empty(), "refusals {refusals:?}");
    assert!(unsupported.is_empty(), "unsupported {unsupported:?}");
    // The local counts of the last run (this machine's set, as tests/media.rs holds its sums): the
    // totals, then each type's records and the pages that hold it. A new set changes them, and the
    // change is read, not skipped.
    assert_eq!(files, LOCAL_FILES, "files with vector pages");
    assert_eq!(pages, LOCAL_PAGES, "vector pages");
    assert_eq!(walked_total, LOCAL_RECORDS, "records walked");
    assert_eq!(
        claimed_off, LOCAL_CLAIMED_OFF,
        "pages whose nRecords differs"
    );
    let got: Vec<(u32, u64, u64)> = by_type
        .iter()
        .map(|(k, n)| (*k, *n, pages_with.get(k).copied().unwrap_or(0)))
        .collect();
    assert_eq!(got, LOCAL_BY_TYPE, "records and pages of each record type");
}

/// Files with vector pages, vector pages, records walked (HEADER and EOF counted) and pages whose
/// header's nRecords is not the walk's: counts of this machine's set, 2026-11-27.
const LOCAL_FILES: u64 = 142;
const LOCAL_PAGES: u64 = 1353;
const LOCAL_RECORDS: u64 = 2_332_983;
const LOCAL_CLAIMED_OFF: u64 = 230;

/// Each record type: (type, records, pages that hold one).
const LOCAL_BY_TYPE: &[(u32, u64, u64)] = &[
    (1, 1353, 1353),
    (9, 44, 19),
    (10, 1280, 174),
    (11, 38, 19),
    (12, 1234, 401),
    (13, 2391, 1353),
    (14, 1353, 1353),
    (17, 38, 19),
    (18, 175_411, 1238),
    (19, 91_526, 1002),
    (20, 16_574, 467),
    (21, 44_412, 925),
    (22, 77_090, 1221),
    (24, 119_713, 1237),
    (25, 494, 110),
    (27, 102_837, 1353),
    (28, 10, 6),
    (29, 6, 1),
    (30, 1914, 738),
    (33, 85_912, 1215),
    (34, 85_912, 1215),
    (35, 7, 3),
    (36, 759, 160),
    (37, 525_050, 1353),
    (38, 1326, 122),
    (39, 36_119, 1027),
    (40, 103_685, 1205),
    (42, 30, 4),
    (43, 3114, 142),
    (48, 9, 6),
    (54, 118_530, 827),
    (58, 5388, 719),
    (59, 56_435, 858),
    (60, 56_435, 858),
    (61, 39_644, 744),
    (62, 28_568, 681),
    (64, 13_030, 713),
    (67, 14_837, 857),
    (70, 6, 3),
    (75, 21_898, 625),
    (76, 12_457, 215),
    (77, 847, 93),
    (81, 42_065, 921),
    (82, 62_042, 1235),
    (84, 87_654, 1100),
    (85, 89, 7),
    (86, 39_234, 613),
    (87, 162, 21),
    (88, 197_436, 640),
    (89, 11, 3),
    (91, 98, 8),
    (92, 19_249, 462),
    (93, 113, 80),
    (95, 13_399, 736),
    (98, 2105, 1353),
    (100, 1353, 1353),
    (106, 8, 5),
    (108, 17_504, 156),
    (109, 42, 4),
    (114, 4, 2),
    (115, 6, 3),
    (119, 923, 682),
    (123, 1770, 168),
];

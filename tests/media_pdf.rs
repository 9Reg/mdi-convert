//! Real files to PDF (not run by default): every file whose pages are all picture pages goes through the
//! container, the decoders and the writer, as a caller's would, and the PDF is read back by the tests'
//! own reader: the pages, their sizes, their samples (by hash, against the rows given to the caller) and
//! the dates.
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh --config 'env.MDI_SHARD="k"' --config 'env.MDI_SHARDS="n"' test --release --test media_pdf -- --ignored --nocapture`
//!
//! Runs the files whose index is k modulo n, on `MDI_THREADS` threads (4), the largest file first.
//! Prints counts only: never a name, a date, a byte or a pixel of a file. `part` lines of the shards
//! add up.
//!
//! The test fails when no file is found, when a picture page is refused, or when a PDF reads back as
//! something else.

#[path = "common/pdf.rs"]
mod reader;

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use mdi_convert::container::{Document, Page, PageKind};
use mdi_convert::date::LocalTime;
use mdi_convert::pdf::{Budget, Info, WriteError, Writer};
use mdi_convert::raster::Decoder;
use reader::{Pdf, Shape, image_of, read_image, sides};

const CREATOR: &str = "a test of every file";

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

/// A hash of samples, the same whatever the pieces are, if each is a row: FNV-1a's step over 8 bytes at a
/// time (a shorter last piece with zeros).
fn hash(mut h: u64, samples: &[u8]) -> u64 {
    for eight in samples.chunks(8) {
        let mut word = [0; 8];
        word[..eight.len()].copy_from_slice(eight);
        h = (h ^ u64::from_le_bytes(word)).wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 29;
    }
    h
}

fn kind(page: &Page<'_>) -> &'static str {
    match page.kind {
        PageKind::Vector => "vector",
        PageKind::Ptc if page.samples_per_pixel == 3 => "ptc",
        PageKind::Ptc => "ptc-grey",
        PageKind::Blc if page.strip.get(26..30) == Some(b"BLCT") => "blct",
        PageKind::Blc => "blcr",
        PageKind::G4 => "g4",
    }
}

/// The samples a page's image must have.
fn shape(page: &Page<'_>) -> Shape {
    let (colours, bits) = match kind(page) {
        "ptc" => (3, 8),
        "ptc-grey" => (1, 8),
        _ => (1, 1),
    };
    Shape {
        width: page.width,
        height: page.height,
        colours,
        bits,
    }
}

#[derive(Default)]
struct Total {
    /// What became of the files.
    files: BTreeMap<String, u32>,
    /// Pages and pixels by kind.
    pages: BTreeMap<&'static str, (u32, u64)>,
    input: u64,
    pdf: u64,
    largest: u64,
    /// Of writing, and of reading back.
    write: Duration,
    read: Duration,
}

impl Total {
    fn file(&mut self, what: impl Into<String>) {
        *self.files.entry(what.into()).or_default() += 1;
    }
}

/// The date as Info (`D:20050301102231`) and XMP (`2005-03-01T10:22:31`) write it. XMP's is the report's.
fn check_dates(pdf: &Pdf, created: Option<LocalTime>) {
    const MOMENT: [&str; 2] = ["(D:20261125090807Z)", "2026-11-25T09:08:07+00:00"];
    let info = pdf.only("/CreationDate");
    let xmp = String::from_utf8(pdf.only("/Subtype/XML").stream.clone()).unwrap();
    let [in_info, in_xmp] = match created {
        None => MOMENT.map(str::to_owned),
        Some(date) => {
            let date = date.to_string();
            let digits: String = date.chars().filter(char::is_ascii_digit).collect();
            [format!("(D:{digits})"), date]
        }
    };
    // Plain assertions: a date of a file is never printed.
    assert!(info.get("/CreationDate") == in_info, "Created, in Info");
    assert!(info.get("/ModDate") == MOMENT[0], "Modified, in Info");
    for (name, want) in [
        ("xmp:CreateDate", &*in_xmp),
        ("xmp:ModifyDate", MOMENT[1]),
        ("xmp:CreatorTool", CREATOR),
    ] {
        assert!(
            xmp.contains(&format!("<{name}>{want}</{name}>")),
            "{name}, in XMP"
        );
    }
    assert!(!info.dict.contains("/Title"), "a title");
}

/// One file, written and read back, or what it was skipped for.
fn one(bytes: &[u8], total: &Mutex<Total>) {
    let doc = match Document::parse(bytes) {
        Ok(doc) => doc,
        Err(refusal) => {
            let what = format!("refused by the container: {}", refusal.code);
            return total.lock().unwrap().file(what);
        }
    };
    let vector = doc.pages.iter().filter(|p| p.kind == PageKind::Vector);
    match vector.count() {
        0 => {}
        n if n == doc.pages.len() => {
            return total.lock().unwrap().file("skipped, all pages vector");
        }
        _ => {
            return total
                .lock()
                .unwrap()
                .file("skipped, vector and picture pages");
        }
    }

    let start = Instant::now();
    let created = doc.pages.first().and_then(|p| LocalTime::from_tag(&p.date));
    let info = Info {
        created,
        moment: (UNIX_EPOCH + Duration::from_secs(1_795_597_687)).into(),
        creator: Some(CREATOR),
    };
    let mut given = vec![];
    let mut write = || -> Result<Vec<u8>, WriteError> {
        let mut decoder = Decoder::new(&doc);
        let mut writer = Writer::new(&info, Budget::new())?;
        for page in &doc.pages {
            let (mut h, mut rows) = (0, 0);
            writer = writer.add_page(page, &mut decoder, |row| {
                h = hash(h, row);
                rows += 1;
            })?;
            given.push((h, rows));
        }
        writer.finish()
    };
    let written = match write() {
        Ok(written) => written,
        Err(error) => {
            let what = match error {
                WriteError::Refused(refusal) => format!("refused: {}", refusal.code),
                WriteError::OverCap { over, .. } => format!("refused: too-large, {:?}", over.cap),
                WriteError::VectorPage(_) => "refused: a vector page".to_owned(),
                WriteError::Bug(what) => format!("bug: {what}"),
                other => format!("error: {other}"),
            };
            return total.lock().unwrap().file(what);
        }
    };
    let (wrote, size, start) = (start.elapsed(), written.len() as u64, Instant::now());

    let pdf = Pdf::parse(written);
    let pages = pdf.pages();
    assert_eq!(pages.len(), doc.pages.len(), "pages");
    assert_eq!(given.len(), pages.len(), "pages given to the caller");
    for ((page, of), (want, rows)) in pages.into_iter().zip(&doc.pages).zip(given) {
        assert_eq!(sides(page), (of.width_pt as f32, of.height_pt as f32));
        assert_eq!(rows, of.height, "rows given to the caller");
        let mut got = 0;
        let read = read_image(&pdf, image_of(&pdf, page), |row| got = hash(got, row));
        assert_eq!(read, shape(of));
        assert!(got == want, "a page reads back to other samples");
    }
    check_dates(&pdf, created);

    let mut total = total.lock().unwrap();
    total.file(match created {
        Some(_) => "ok, created from the file",
        None => "ok, created from the moment",
    });
    for page in &doc.pages {
        let of = total.pages.entry(kind(page)).or_default();
        of.0 += 1;
        of.1 += u64::from(page.width) * u64::from(page.height);
    }
    total.input += bytes.len() as u64;
    total.pdf += size;
    total.largest = total.largest.max(size);
    total.write += wrote;
    total.read += start.elapsed();
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn real_files_become_pdfs_and_read_back() {
    let Some(root) = std::env::var_os("MDI_TEST_MEDIA") else {
        println!("MDI_TEST_MEDIA is not set: nothing to do");
        return;
    };
    let env = |n: &str, d: usize| {
        std::env::var(n)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (shard, shards) = (env("MDI_SHARD", 0), env("MDI_SHARDS", 1).max(1));
    let threads = env("MDI_THREADS", 4).max(1);
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    all.retain(|p| is_mdi(p));
    let mut mine: Vec<PathBuf> = all.into_iter().skip(shard).step_by(shards).collect();
    mine.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).map_or(0, |m| m.len())));
    assert!(!mine.is_empty(), "no MDI file in this run");

    let (start, next, total) = (
        Instant::now(),
        AtomicUsize::new(0),
        Mutex::new(Total::default()),
    );
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(path) = mine.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let Ok(bytes) = fs::read(path) else {
                        total.lock().unwrap().file("unreadable");
                        continue;
                    };
                    one(&bytes, &total);
                }
            });
        }
    });

    let total = total.into_inner().unwrap();
    println!(
        "part: shard {shard} of {shards}, files {}, {:.0} s in all",
        mine.len(),
        start.elapsed().as_secs_f64()
    );
    for (what, n) in &total.files {
        println!("part: files {n} {what}");
    }
    for (kind, (pages, pixels)) in &total.pages {
        println!("part: {kind} pages {pages} pixels {pixels}");
    }
    println!(
        "part: input {} pdf {} largest {} write {:.1} s read {:.1} s",
        total.input,
        total.pdf,
        total.largest,
        total.write.as_secs_f64(),
        total.read.as_secs_f64(),
    );
    let bad = |what: &&String| what.starts_with("refused: ") || what.starts_with("bug: ");
    assert_eq!(total.files.keys().find(bad), None);
}

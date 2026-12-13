//! The text layer drawn, against real files (not run by default): every picture page with both tags
//! goes through `Writer::add_picture_page` as a caller's would, and the PDF is read back by the tests'
//! own reader: one word a run of text in the page's content.
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh --config 'env.MDI_SHARD="k"' --config 'env.MDI_SHARDS="n"' test --release --test media_text_layer_pdf -- --ignored --nocapture`
//!
//! Runs the files whose index is k modulo n, on `MDI_THREADS` threads (4). Prints counts only: never
//! a name, a text, a box or a pixel of a file. The `part` lines of the shards add up. On the whole
//! local set (one shard) the counts of `tests/media_text_layer.rs` are asserted too: no layer dropped,
//! 3 words skipped.

#[path = "common/pdf.rs"]
mod reader;
#[path = "common/runs.rs"]
mod runs;

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use mdi_convert::container::{Document, PageKind};
use mdi_convert::font::Faces;
use mdi_convert::marks::Mark;
use mdi_convert::pdf::{Budget, Info, LayerState, WriteError, Writer};
use mdi_convert::raster::Decoder;
use mdi_convert::textlayer::{Place, Reader, TextLayer};
use reader::{Pdf, inflate};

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

#[derive(Default)]
struct Total {
    counts: BTreeMap<String, u64>,
}

impl Total {
    fn add(&mut self, what: &str, n: u64) {
        *self.counts.entry(what.to_owned()).or_default() += n;
    }
}

/// A page's words drawn, their boxes (points, and whether its own box is empty) and its height in points.
type Drawn = (u64, Vec<([f64; 4], bool)>, f64);

/// One file's picture pages with both tags, drawn and read back.
fn one(bytes: &[u8], total: &Mutex<Total>) {
    let Ok(doc) = Document::parse(bytes) else {
        return total.lock().unwrap().add("files unparsed", 1);
    };
    let info = Info {
        created: None,
        moment: (UNIX_EPOCH + Duration::from_secs(1_795_597_687)).into(),
        creator: Some("a test of every layer"),
    };
    let mut local = Total::default();
    local.add("files", 1);
    let mut decoder = Decoder::new(&doc);
    let (mut faces, mut texts) = (Faces::default(), Reader::new());
    let Ok(mut writer) = Writer::new(&info, Budget::new()) else {
        return total.lock().unwrap().add("writers refused", 1);
    };
    let mut drawn_words: Vec<Drawn> = vec![];
    for page in &doc.pages {
        let both = !matches!(page.text, mdi_convert::container::Tag::Absent)
            && !matches!(page.positions, mdi_convert::container::Tag::Absent);
        if page.kind == PageKind::Vector || !both {
            continue;
        }
        local.add("picture pages with both tags", 1);
        let mut read_words = None;
        // Each word the layer should draw: its box in points (y down), and whether its own box is empty.
        let mut boxes: Vec<([f64; 4], bool)> = vec![];
        let (kx, ky) = (
            page.width_pt / f64::from(page.width),
            page.height_pt / f64::from(page.height),
        );
        let layer = || {
            let layer = texts.read_page(page).layer;
            if let TextLayer::Read(l) = &layer {
                read_words = Some(l.word_count());
                for (chars, w) in l.words() {
                    if !chars.is_empty() && w.place != Place::Off {
                        let r = w.rect;
                        boxes.push((
                            [
                                f64::from(r.x0) * kx,
                                f64::from(r.y0) * ky,
                                f64::from(r.x1) * kx,
                                f64::from(r.y1) * ky,
                            ],
                            matches!(w.place, Place::Line | Place::OwnEmpty),
                        ));
                    }
                }
            }
            layer
        };
        let (next, facts, _) = match writer.add_picture_page(
            page,
            &mut decoder,
            &mut faces,
            |_| (),
            layer,
            Vec::<Mark>::new,
        ) {
            Ok(done) => done,
            Err(WriteError::Refused(r)) => {
                local.add(&format!("page refused: {}", r.code), 1);
                total.lock().unwrap().merge(local);
                return;
            }
            Err(_) => {
                local.add("page failed", 1);
                total.lock().unwrap().merge(local);
                return;
            }
        };
        writer = next;
        let fact = facts.text_layer;
        match fact.state {
            LayerState::Drawn => local.add("pages drawn", 1),
            LayerState::NoText => {
                // `none` is a layer of no word drawn: a page with a word not skipped must be drawn.
                local.add("pages with no layer (none)", 1);
                if read_words != Some(0) && read_words.map(|n| n as u64) != Some(fact.words_skipped)
                {
                    local.add("pages none with words", 1);
                }
            }
            LayerState::Dropped(d) => local.add(&format!("pages dropped: {}", d.fault), 1),
            _ => local.add("pages of a state unknown to this test", 1),
        }
        local.add("words drawn", fact.words_drawn);
        local.add("words moved", fact.words_moved);
        local.add("words skipped", fact.words_skipped);
        drawn_words.push((fact.words_drawn, boxes, page.height_pt));
    }
    if drawn_words.is_empty() {
        // A writer with no page has no PDF to finish.
    } else if let Ok(pdf) = writer.finish() {
        let pdf = Pdf::parse(pdf);
        let pages = pdf.pages();
        if pages.len() != drawn_words.len() {
            local.add("pdf pages unlike pages given", 1);
        }
        for (page, (want, boxes, height)) in pages.into_iter().zip(drawn_words) {
            let content = inflate(&pdf.content_of(page).stream);
            // The picture's `Do` has no run: each word read back is a layer's word.
            let got = runs::words(&runs::runs(&content), height);
            let same = got.len() as u64 == want
                && got.len() == boxes.len()
                && got
                    .iter()
                    .zip(&boxes)
                    .all(|(g, (b, _))| g.bbox.iter().zip(b).all(|(x, y)| (x - y).abs() <= 0.01));
            local.add(
                if same {
                    "pages read back with each word at its box"
                } else {
                    "pages read back with other words"
                },
                1,
            );
            if same {
                let line = boxes.iter().filter(|(_, line)| *line).count() as u64;
                local.add("words of an empty box drawn (line's box or own)", line);
                if line > 0 {
                    local.add("pages with a word of an empty box", 1);
                }
            }
        }
    } else {
        local.add("pdfs not finished", 1);
    }
    total.lock().unwrap().merge(local);
}

impl Total {
    fn merge(&mut self, other: Total) {
        for (k, v) in other.counts {
            *self.counts.entry(k).or_default() += v;
        }
    }
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn every_text_layer_is_drawn() {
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
                    match fs::read(path) {
                        Ok(bytes) => one(&bytes, &total),
                        Err(_) => total.lock().unwrap().add("files unreadable", 1),
                    }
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
    for (what, n) in &total.counts {
        println!("part: {n} {what}");
    }
    let get = |k: &str| total.counts.get(k).copied().unwrap_or(0);
    for bad in [
        "files unparsed",
        "files unreadable",
        "writers refused",
        "page failed",
        "pdf pages unlike pages given",
        "pages read back with other words",
        "pdfs not finished",
        "pages none with words",
    ] {
        assert_eq!(get(bad), 0, "{bad}");
    }
    assert!(total.counts.keys().all(|k| !k.starts_with("page refused")));
    assert!(total.counts.keys().all(|k| !k.starts_with("pages dropped")));
    assert_eq!(
        get("pages drawn") + get("pages with no layer (none)"),
        get("picture pages with both tags")
    );
    if shards == 1 {
        // The reader's media run (tests/media_text_layer.rs): 2382 pages, 3 control-only words.
        assert_eq!(get("picture pages with both tags"), 2382);
        assert_eq!(get("words skipped"), 3);
        assert_eq!(get("words moved"), 0);
        assert_eq!(get("words drawn"), 796_268);
        assert_eq!(get("words of an empty box drawn (line's box or own)"), 6);
        assert_eq!(get("pages with a word of an empty box"), 2);
    }
}

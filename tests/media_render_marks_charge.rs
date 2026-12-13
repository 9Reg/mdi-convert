//! The census of `render`'s marks charge over every local marked page (mdi-68; 9Reg's ruling of
//! 2026-12-11 that a pen's pixel is charged 192; spec 0001 §8, the `render` row's marks census; not
//! run by default). It needs no key: it reads only the meter.
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_render_marks_charge -- --ignored --nocapture`
//!
//! Every page of every MDI file under `<dir>` that has a mark `render` reads (a stroke, a note or a
//! picture) is rendered at 72, 100 and 300 dpi and at the largest dpi the size rule lets it reach
//! (20,000 a side, 120 Mpx). The marks' charge, what `marks::draw` charged on its meter nearer its
//! cap (the drawn pixels or the time, floored at the page's 300 dpi pixels), is read
//! ([`mdi_convert::render::marks_charge_taken`]) as a fraction of that cap. Fails if a page's
//! marks passed the cap (a mark left out). Prints counts and fractions only, never a name, a folder
//! or a page's text.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mdi_convert::container::{Document, PageKind};
use mdi_convert::marks::{Mark, PageMarks, Reader};
use mdi_convert::render::png::{MAX_PIXELS, MAX_SIDE};
use mdi_convert::render::{RenderOptions, Rendered, marks_charge_taken, output_size, render};

const DPI: u32 = 300;
/// The dpis below 300 the census also renders at (mdi-68 final review, MAJOR 1).
const LOW: [u32; 2] = [100, 72];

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

fn within(w: u64, h: u64) -> bool {
    w <= u64::from(MAX_SIDE) && h <= u64::from(MAX_SIDE) && w.saturating_mul(h) <= MAX_PIXELS
}

#[derive(Default)]
struct Totals {
    files: u64,
    pages: u64,
    /// Pages whose render gave no marks charge (refused, or not drawn).
    unmeasured: Vec<&'static str>,
    at300: Vec<(f64, bool)>,
    at_top: Vec<(f64, bool)>,
    at_low: [Vec<(f64, bool)>; 2],
}

fn charge_at(data: &[u8], page: u32, dpi: u32) -> Result<(f64, bool), &'static str> {
    let _ = marks_charge_taken();
    let options = RenderOptions {
        page,
        dpi,
        search: None,
    };
    match render(data, options) {
        Ok(Rendered::Png(_)) => {}
        Ok(Rendered::Refused(_)) => return Err("refused"),
        Ok(_) => return Err("not a png"),
        Err(_) => panic!("render found a bug"),
    }
    match marks_charge_taken() {
        Some((drawn, cap, stopped)) => Ok((drawn as f64 / cap.max(1) as f64, stopped)),
        None => Err("no marks charge"),
    }
}

fn one(data: &[u8], totals: &Mutex<Totals>) {
    let Ok(doc) = Document::parse(data) else {
        return;
    };
    for (n, page) in doc.pages.iter().enumerate() {
        if !matches!(page.kind, PageKind::Ptc | PageKind::Vector) {
            continue;
        }
        let PageMarks::Read(read) = Reader::new().read_page(page) else {
            continue;
        };
        if read.list.iter().all(|m| matches!(m, Mark::Unsupported(_))) {
            continue;
        }
        let mut top = DPI;
        while {
            let (w, h) = output_size(page, top + 1);
            within(w, h)
        } {
            top += 1;
        }
        let number = n as u32 + 1;
        let a: Result<(f64, bool), &str> = charge_at(data, number, DPI);
        let b: Result<(f64, bool), &str> = charge_at(data, number, top);
        let low = LOW.map(|dpi| charge_at(data, number, dpi));
        let mut t = totals.lock().unwrap();
        t.pages += 1;
        match a {
            Ok(c) => t.at300.push(c),
            Err(w) => t.unmeasured.push(w),
        }
        match b {
            Ok(c) => t.at_top.push(c),
            Err(w) => t.unmeasured.push(w),
        }
        for (i, c) in low.into_iter().enumerate() {
            match c {
                Ok(c) => t.at_low[i].push(c),
                Err(w) => t.unmeasured.push(w),
            }
        }
    }
}

fn report(name: &str, v: &mut [(f64, bool)]) -> usize {
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    let over = v.iter().filter(|c| c.1 || c.0 > 1.0).count();
    let top: Vec<String> = v.iter().take(5).map(|c| format!("{:.4}", c.0)).collect();
    println!(
        "{name}: {} pages, {over} over; the five highest: {}",
        v.len(),
        top.join(", ")
    );
    over
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA; renders every local marked page four times"]
fn every_local_marked_page_is_under_the_marks_cap() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|r| !r.is_empty())
        .expect("MDI_TEST_MEDIA is not set");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    all.retain(|p| is_mdi(p));
    assert!(!all.is_empty(), "no MDI file");
    let totals = Mutex::new(Totals::default());
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(6));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(p) = all.get(i) else { break };
                    let Ok(bytes) = fs::read(p) else { continue };
                    totals.lock().unwrap().files += 1;
                    one(&bytes, &totals);
                }
            });
        }
    });
    let mut t = totals.into_inner().unwrap();
    println!(
        "files {}, marked pages {}, unmeasured renders {}",
        t.files,
        t.pages,
        t.unmeasured.len()
    );
    for w in &t.unmeasured {
        println!("  unmeasured: {w}");
    }
    let mut over = report("300 dpi", &mut t.at300) + report("largest dpi", &mut t.at_top);
    for (dpi, v) in LOW.iter().zip(t.at_low.iter_mut()) {
        over += report(&format!("{dpi} dpi"), v);
    }
    assert_eq!(over, 0, "pages whose marks passed the cap");
    assert!(
        t.unmeasured.is_empty(),
        "marked pages whose charge was not read"
    );
}

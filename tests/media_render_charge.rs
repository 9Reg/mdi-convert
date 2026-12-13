//! The census of `render`'s charge over the local vector pages (mdi-65, 9Reg's ruling of 2026-12-11;
//! spec 0001 §8, the `render` of a vector page row; not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_render_charge -- --ignored --nocapture`
//!
//! Every vector page (34719) of every MDI file under `<dir>` is drawn by `vector::draw` at 300 dpi
//! (C4's), its list built as `render` builds it (the file's embedded fonts, no search), and its
//! charge read from the real meter: the units used, the pixels charged at the slow weight (drawn
//! through a mask, as a pattern brush or as a picture), and the page's total. At the largest dpi
//! the size rule lets the page reach (20,000 a side, 120 Mpx), its charge is bounded by the 300 dpi
//! charge scaled by the pixels' ratio (boxes grow with the area, points do not) and held to that
//! size's total; a page whose bound passes a quarter of it is drawn there too. Prints counts, units
//! and shares only, a page by its file's index in the sorted list: never a name, a folder or a
//! page's text. Then every page is drawn again at each of [`LOW_DPIS`] (a low dpi is a real use:
//! previews), where a small glyph's pieces all meet (mdi-68 F2). Fails if any page is past its
//! total at any of these dpis.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::draw::{Sheet, draw_page_with};
use mdi_convert::emf::Reader;
use mdi_convert::font::Faces;
use mdi_convert::render::output_size;
use mdi_convert::render::png::{MAX_PIXELS, MAX_SIDE};
use mdi_convert::render::vector::{self, VectorError};

/// The dpi each page is drawn at first, and its largest dpi's bound is scaled from.
const DPI: u32 = 300;

/// The low dpis each page is drawn at too, each held to 0 pages over. Below 300 dpi a page's total is
/// its 300 dpi total (spec 0001 §8, `charge::FLOOR_DPI`); without that floor, 2 of 1,353 local pages were
/// over at 72 dpi, 614 at 36, all at 1 (mdi-68 F2 notes, "Census, low dpi").
const LOW_DPIS: &[u32] = &[1, 36, 72, 150];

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

/// One page's charge.
#[derive(Clone, Copy, Debug)]
struct Charge {
    file: usize,
    page: usize,
    pixels: u64,
    used: u64,
    slow: u64,
    total: u64,
    /// The largest dpi within the size rule, its pixels and total, and the bound of its charge.
    top_dpi: u32,
    top_pixels: u64,
    top_total: u64,
    top_bound: u64,
}

#[derive(Default)]
struct Totals {
    files: u64,
    not_read: u64,
    pages: u64,
    not_built: u64,
    over: Vec<(usize, usize, &'static str)>,
    charges: Vec<Charge>,
    /// Pages drawn again at their largest dpi.
    top: Vec<Top>,
    /// Pages drawn at each of [`LOW_DPIS`].
    low: Vec<Top>,
}

/// A page drawn again at its largest dpi: its units and total, or why it was refused.
struct Top {
    file: usize,
    page: usize,
    dpi: u32,
    charge: Result<(u64, u64), &'static str>,
}

fn share(used: u64, total: u64) -> f64 {
    used as f64 / total as f64
}

fn one(index: usize, bytes: &[u8], totals: &Mutex<Totals>) {
    let Ok(doc) = Document::parse(bytes) else {
        totals.lock().unwrap().not_read += 1;
        return;
    };
    let tag = match doc.ole2 {
        Tag::Present(v) => Some(v),
        Tag::Absent | Tag::Unreadable(_) => None,
    };
    let mut faces = Faces::open(tag);
    let mut reader = Reader::new();
    for (n, page) in doc.pages.iter().enumerate() {
        if page.kind != PageKind::Vector {
            continue;
        }
        totals.lock().unwrap().pages += 1;
        let Ok(strip) = reader.inflate(page) else {
            totals.lock().unwrap().not_built += 1;
            continue;
        };
        let turn = strip.header().turn;
        let list = reader
            .records(strip.emf())
            .and_then(|mut r| draw_page_with(&mut r, turn, Sheet::of(page), &mut faces));
        let Ok(list) = list else {
            totals.lock().unwrap().not_built += 1;
            continue;
        };
        for &dpi in LOW_DPIS {
            let (w, h) = output_size(page, dpi);
            let total = vector::meter_of(&list, w as u32, h as u32).total();
            let charge = vector::draw(&list, strip.emf(), w as u32, h as u32, dpi)
                .map(|d| (d.used, total))
                .map_err(|e| match e {
                    VectorError::TooLarge(what) | VectorError::Bug(what) => what,
                    VectorError::Memory => "memory",
                });
            totals.lock().unwrap().low.push(Top {
                file: index,
                page: n + 1,
                dpi,
                charge,
            });
        }
        let (w, h) = output_size(page, DPI);
        if !within(w, h) {
            totals.lock().unwrap().not_built += 1;
            continue;
        }
        let drawn = vector::draw(&list, strip.emf(), w as u32, h as u32, DPI);
        let drawn = match drawn {
            Ok(d) => d,
            Err(VectorError::TooLarge(what)) => {
                totals.lock().unwrap().over.push((index, n + 1, what));
                continue;
            }
            Err(VectorError::Memory) => {
                totals.lock().unwrap().over.push((index, n + 1, "memory"));
                continue;
            }
            Err(VectorError::Bug(what)) => panic!("file {index} page {}: bug {what}", n + 1),
        };
        let pixels = w * h;
        // The largest dpi within the size rule.
        let mut top_dpi = DPI;
        while {
            let (w, h) = output_size(page, top_dpi + 1);
            within(w, h)
        } {
            top_dpi += 1;
        }
        let (tw, th) = output_size(page, top_dpi);
        let top_pixels = tw * th;
        let ratio = top_pixels as f64 / pixels as f64;
        let charge = Charge {
            file: index,
            page: n + 1,
            pixels,
            used: drawn.used,
            slow: drawn.slow,
            total: vector::meter_of(&list, w as u32, h as u32).total(),
            top_dpi,
            top_pixels,
            top_total: vector::meter_of(&list, tw as u32, th as u32).total(),
            top_bound: (drawn.used as f64 * ratio.max(1.0)).ceil() as u64,
        };
        drop(drawn);
        if charge.top_bound * 4 > charge.top_total {
            let again = vector::draw(&list, strip.emf(), tw as u32, th as u32, top_dpi)
                .map(|d| (d.used, charge.top_total))
                .map_err(|e| match e {
                    VectorError::TooLarge(what) | VectorError::Bug(what) => what,
                    VectorError::Memory => "memory",
                });
            totals.lock().unwrap().top.push(Top {
                file: index,
                page: n + 1,
                dpi: top_dpi,
                charge: again,
            });
        }
        totals.lock().unwrap().charges.push(charge);
    }
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA; draws every local vector page"]
fn every_local_vector_page_is_under_its_charge_with_the_slow_weight() {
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
                    let Ok(bytes) = fs::read(p) else {
                        totals.lock().unwrap().not_read += 1;
                        continue;
                    };
                    totals.lock().unwrap().files += 1;
                    one(i, &bytes, &totals);
                }
            });
        }
    });
    let mut t = totals.into_inner().unwrap();
    println!(
        "files {}, not read {}, vector pages {}, not built {}, drawn {}",
        t.files,
        t.not_read,
        t.pages,
        t.not_built,
        t.charges.len()
    );
    let with_slow = t.charges.iter().filter(|c| c.slow > 0).count();
    println!("pages with slow pixels: {with_slow}");
    t.charges
        .sort_by(|a, b| share(b.used, b.total).total_cmp(&share(a.used, a.total)));
    println!("300 dpi, largest shares of the total (file, page, units, slow px, x page, share):");
    for c in t.charges.iter().take(10) {
        println!(
            "  {} p{}: {} units, {} slow px, {:.2} x the page, {:.4} of {}",
            c.file,
            c.page,
            c.used,
            c.slow,
            c.used as f64 / c.pixels as f64,
            share(c.used, c.total),
            c.total
        );
    }
    let most = t.charges.iter().map(|c| c.used).max().unwrap_or(0);
    println!("300 dpi, most units of a page: {most}");
    t.charges.sort_by(|a, b| {
        share(b.top_bound, b.top_total).total_cmp(&share(a.top_bound, a.top_total))
    });
    println!("largest dpi, largest bounds (file, page, dpi, px, bound, share):");
    for c in t.charges.iter().take(10) {
        println!(
            "  {} p{}: {} dpi, {} px, bound {}, {:.4} of {}",
            c.file,
            c.page,
            c.top_dpi,
            c.top_pixels,
            c.top_bound,
            share(c.top_bound, c.top_total),
            c.top_total
        );
    }
    let key = |x: &Top| x.charge.map_or(f64::INFINITY, |(u, t)| share(u, t));
    t.top.sort_by(|a, b| key(b).total_cmp(&key(a)));
    println!(
        "drawn again at the largest dpi (a bound past 1/4 of its total): {} pages; the largest:",
        t.top.len()
    );
    for x in t.top.iter().take(10) {
        match x.charge {
            Ok((used, total)) => println!(
                "  {} p{} at {} dpi: {used} units, {:.4} of {total}",
                x.file,
                x.page,
                x.dpi,
                share(used, total)
            ),
            Err(what) => println!("  {} p{} at {} dpi: refused, {what}", x.file, x.page, x.dpi),
        }
    }
    for (file, page, what) in &t.over {
        println!("  over at 300 dpi: {file} p{page}: {what}");
    }
    let top_over = t.top.iter().filter(|x| x.charge.is_err()).count();
    t.low.sort_by(|a, b| key(b).total_cmp(&key(a)));
    let mut low_over = 0;
    for &dpi in LOW_DPIS {
        let at: Vec<&Top> = t.low.iter().filter(|x| x.dpi == dpi).collect();
        let over = at.iter().filter(|x| x.charge.is_err()).count();
        low_over += over;
        println!(
            "{dpi} dpi: {} pages drawn, {over} over; the largest shares:",
            at.len()
        );
        for x in at.iter().take(10) {
            match x.charge {
                Ok((used, total)) => println!(
                    "  {} p{}: {used} units, {:.4} of {total}",
                    x.file,
                    x.page,
                    share(used, total)
                ),
                Err(what) => println!("  {} p{}: refused, {what}", x.file, x.page),
            }
        }
    }
    println!(
        "pages over: {} at 300 dpi, {top_over} at the largest dpi, {low_over} at the low dpis",
        t.over.len()
    );
    assert!(
        t.over.is_empty() && top_over == 0 && low_over == 0,
        "pages past the charge"
    );
}

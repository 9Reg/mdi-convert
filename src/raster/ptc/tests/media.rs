//! Code 34720's layout and coder against real files (not run by default): every band of every
//! 34720 page, the coefficients hashed to be compared with the C reference of
//! `probes/ptc-34720/ptcfull.h`.
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --lib ptc::tests::media -- --ignored --nocapture`
//!
//! `MDI_SHARD=k MDI_SHARDS=n` runs only the files whose index is k modulo n (`scripts/cargo.sh` does
//! not pass them into its container; use a copy that does). The collection takes more than 240 s in
//! one run: each shard prints a `part` line (pages, pixels, the wrapping sum of the page hashes),
//! and the parts add up to the whole's.
//!
//! One line a page: file size in bytes, page number in the file (from 1), width, height,
//! components, quantiser, FNV-1a-64 of the coefficients (see [`hash_page`]), or the refusal's code
//! and detail. Then a `total` line with the time spent in `decode_band`, and the `part` line. Never
//! a name, a byte or a pixel of a file.
//!
//! The test fails when no page is found or one is refused. Over the whole collection (one run, 2282
//! pages) the sum of the hashes is compared with [`PTC_COEFF_SUM`]; for another size of collection
//! the test says the sum was not checked.

/// The local collection of 34720 pages the sum was taken on, its pixels (width times height) and the
/// wrapping sum of the page hashes [`hash_page`] gives. They are the C reference's values: its
/// driver over `probes/ptc-34720/ptcfull.h` hashes the coefficients the same way, and its per-page
/// list agrees with this test's line for line, so the sums agree. A sum, so that shards add up.
const PTC_PAGES: u32 = 2282;
const PTC_PIXELS: u64 = 24_649_358_015;
const PTC_COEFF_SUM: u64 = 0x5920_63d3_870b_ffe5;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::super::band::decode_band;
use super::super::layout::Header;
use super::bands_of;
use crate::container::{Document, PageKind};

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

/// FNV-1a-64 over `values` as little-endian i32, continuing from `h`.
fn fnv(mut h: u64, values: &[i32]) -> u64 {
    for v in values {
        for b in v.to_le_bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// The hash of a page's coefficients: for each component, the A values (the 16 low-pass values of
/// each macroblock, band by band, macroblock by macroblock, `y * 4 + x`), then the P values (the
/// plane's rows 16 b + r by 16 × macroblocks columns, row-major, 0 wherever the row and the
/// column are both multiples of 4).
fn hash_page(header: &Header<'_>) -> Result<(u64, std::time::Duration), crate::refusal::Refusal> {
    let comps = header.components();
    let n = header.bands();
    let mut a: Vec<Vec<i32>> = vec![Vec::new(); comps];
    let mut p: Vec<Vec<i32>> = vec![Vec::new(); comps];
    let mut bands = bands_of(header);
    let mut spent = std::time::Duration::ZERO;
    for b in 0..n {
        let t = Instant::now();
        decode_band(header, b, &mut bands)?;
        spent += t.elapsed();
        for (c, plane) in bands.iter().enumerate() {
            let cols = plane.columns;
            for mb in 0..cols / 16 {
                for y in 0..4 {
                    for x in 0..4 {
                        a[c].push(plane.values[(4 * y) * cols + 16 * mb + 4 * x]);
                    }
                }
            }
            for r in 0..16 {
                for col in 0..cols {
                    let v = plane.values[r * cols + col];
                    p[c].push(if r % 4 == 0 && col % 4 == 0 { 0 } else { v });
                }
            }
        }
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for c in 0..comps {
        h = fnv(h, &a[c]);
        h = fnv(h, &p[c]);
    }
    Ok((h, spent))
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn ptc_pages_hashed() {
    let Some(root) = std::env::var_os("MDI_TEST_MEDIA") else {
        println!("MDI_TEST_MEDIA is not set: nothing to do");
        return;
    };
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    let (mut pages, mut refused, mut pixels) = (0u32, 0u32, 0u64);
    let mut sum = 0u64;
    let mut spent = std::time::Duration::ZERO;
    // MDI_SHARD=k MDI_SHARDS=n: only the MDI files whose index in name order is k modulo n.
    let env = |n: &str, d: usize| {
        std::env::var(n)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (shard, shards) = (env("MDI_SHARD", 0), env("MDI_SHARDS", 1).max(1));
    for (_, p) in all
        .iter()
        .filter(|p| is_mdi(p))
        .enumerate()
        .filter(|(i, _)| i % shards == shard)
    {
        let Ok(bytes) = fs::read(p) else { continue };
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        for (n, page) in doc.pages.iter().enumerate() {
            if page.kind != PageKind::Ptc {
                continue;
            }
            pages += 1;
            let key = format!("{} {}", bytes.len(), n + 1);
            let r = Header::read(page).and_then(|h| hash_page(&h).map(|(x, t)| (h, x, t)));
            match r {
                Ok((h, x, t)) => {
                    spent += t;
                    pixels += u64::from(h.width()) * u64::from(h.height());
                    sum = sum.wrapping_add(x);
                    println!(
                        "{key} {} {} {} {} {x:016x}",
                        h.width(),
                        h.height(),
                        h.components(),
                        h.quantiser()
                    );
                }
                Err(e) => {
                    refused += 1;
                    println!("{key} refused {} {}", e.code, e.detail);
                }
            }
        }
    }
    println!(
        "total pages {pages} refused {refused} megapixels {:.2} decode_band ms {:.0} ms/Mpx {:.2}",
        pixels as f64 / 1e6,
        spent.as_secs_f64() * 1e3,
        spent.as_secs_f64() * 1e3 / (pixels as f64 / 1e6).max(1e-9)
    );
    println!("part: shard {shard} of {shards}, pages {pages}, pixels {pixels}, sum {sum:016x}");
    assert!(pages > 0, "no 34720 page in this run");
    assert_eq!(refused, 0, "pages refused");
    if shards > 1 || pages != PTC_PAGES {
        println!(
            "coefficients not checked against the reference: {pages} pages in this run, the reference has {PTC_PAGES} in one run"
        );
        return;
    }
    assert_eq!(
        (pixels, sum),
        (PTC_PIXELS, PTC_COEFF_SUM),
        "pixels and sum differ from the reference's over {PTC_PAGES} pages (pixels {PTC_PIXELS}, sum {PTC_COEFF_SUM:016x})"
    );
}

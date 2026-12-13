//! The picture decoders against real files (not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_raster -- --ignored --nocapture`
//!
//! `MDI_SHARD=k MDI_SHARDS=n` runs the 34720 test on the files whose index is k modulo n only
//! (`scripts/cargo.sh` does not pass them into its container).
//!
//! Counts and indexes only: never a name, a byte or a pixel of a file.

mod common;
mod enc;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, Page, PageKind};
use mdi_convert::raster::{self, Bitmap, Decoder};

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

/// Calls `f(file index, page number from 1, page, the document's decoder)` for every page of every
/// MDI file under `MDI_TEST_MEDIA`, files in name order. False (and a line printed) when the variable
/// is not set.
fn each_page(mut f: impl FnMut(usize, usize, &Page<'_>, &mut Decoder<'_>)) -> bool {
    let Some(root) = std::env::var_os("MDI_TEST_MEDIA") else {
        println!("MDI_TEST_MEDIA is not set: nothing to do");
        return false;
    };
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    for (index, p) in all.iter().filter(|p| is_mdi(p)).enumerate() {
        let Ok(bytes) = fs::read(p) else { continue };
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        let mut decoder = Decoder::new(&doc);
        for (n, page) in doc.pages.iter().enumerate() {
            f(index, n + 1, page, &mut decoder);
        }
    }
    true
}

/// Whether a 34718 page is the token variant.
fn is_blct(page: &Page<'_>) -> bool {
    page.strip.get(26..30) == Some(b"BLCT")
}

fn to_img(bm: &Bitmap) -> enc::Img {
    enc::Img::from_fn(bm.width() as usize, bm.height() as usize, |x, y| {
        bm.get(x as u32, y as u32)
    })
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn code_4_pages_decode_and_encode_back_to_the_strip() {
    let (mut pages, mut refused, mut same_strip) = (0usize, 0usize, 0usize);
    let found = each_page(|index, n, page, _| {
        if page.kind != PageKind::G4 {
            return;
        }
        pages += 1;
        match raster::decode_g4(page) {
            Err(r) => {
                refused += 1;
                println!("refused: file {index} page {} code {}", n, r.code);
            }
            Ok(bm) => {
                let (strip, _) = enc::g4::encode(&to_img(&bm));
                if strip == page.strip {
                    same_strip += 1;
                } else {
                    println!("coded again differs: file {index} page {}", n);
                }
            }
        }
    });
    if !found {
        return;
    }
    println!(
        "code 4 pages: {pages}; refused {refused}; coded again equal to the strip {same_strip}"
    );
    assert!(pages > 0, "no code 4 page under MDI_TEST_MEDIA");
    assert_eq!(refused, 0);
    assert_eq!(same_strip, pages);
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn code_34718_blcr_pages_decode_and_encode_back_to_the_strips_bands() {
    let (mut pages, mut refused, mut same_bands) = (0usize, 0usize, 0usize);
    let found = each_page(|index, n, page, decoder| {
        if page.kind != PageKind::Blc || is_blct(page) {
            return;
        }
        pages += 1;
        match decoder.decode_blc(page) {
            Err(r) => {
                refused += 1;
                println!("refused: file {index} page {} code {}", n, r.code);
            }
            Ok(bm) => {
                let body = page.strip.get(40..).unwrap_or_default();
                let (image, st) = enc::blc::image_like(&to_img(&bm), body);
                let same = image.get(16..) == Some(body);
                if same {
                    same_bands += 1;
                } else {
                    let at = image
                        .get(16..)
                        .unwrap_or_default()
                        .iter()
                        .zip(body)
                        .position(|(a, b)| a != b);
                    let band = at.map(|at| st.ends.iter().position(|&e| at < e));
                    println!(
                        "coded again differs: file {index} page {} first byte {at:?} band {band:?}",
                        n
                    );
                }
            }
        }
    });
    if !found {
        return;
    }
    println!(
        "BLCR pages: {pages}; refused {refused}; coded again equal to the strip's bands (bytes 40 on) {same_bands}"
    );
    assert!(pages > 0, "no BLCR page under MDI_TEST_MEDIA");
    assert_eq!(refused, 0);
    assert_eq!(same_bands, pages);
}

/// The local collection of 34720 pages the sum below was taken on.
const PTC_PAGES: u32 = 2282;
/// Its pixels (width times height, summed).
const PTC_PIXELS: u64 = 24_649_358_015;
/// The wrapping sum of the FNV-1a-64 hashes of its pages' pixels, each as `code_34720_pages_decode`
/// prints it. These are the values of the C reference's driver on the same pages (the pixels of
/// `probes/ptc-34720/ptcfull.h`, hashed the same way): the per-page lists of the two agree line
/// for line, and so do their sums. A sum, not a hash of a sorted list, so that shards add up.
const PTC_PIXEL_SUM: u64 = 0x0dc4_b352_da6a_88f4;

/// Every 34720 page under `MDI_TEST_MEDIA` decodes (a page refused, or none found, fails), and
/// the pixels are the C reference's.
///
/// One line a page: where its strip ends in the file, page number in the file (from 1), width,
/// height, samples of a pixel, FNV-1a-64 of the pixels (rows top first). Then the totals, the time
/// of `next_rows` (colour and grey) and `part`: the pages, the pixels and the wrapping sum of the
/// hashes. The sum is compared with the reference's only when the run holds the whole collection
/// (one shard, 2282 pages): the media change, and then the test says the sum was not checked and
/// prints the counts, never a name.
///
/// To run: `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_raster
/// code_34720 -- --ignored --nocapture`. The collection decodes in more than 240 s, so a run may
/// be cut into shards (`MDI_SHARD=k MDI_SHARDS=n`, k from 0 to n - 1; `scripts/cargo.sh` does not
/// pass them into its container: use a copy that does). Each shard prints its `part`; the pages
/// and pixels add up, and the sums add up (wrapping) to the whole's, which is what `PTC_PAGES`,
/// `PTC_PIXELS` and `PTC_PIXEL_SUM` hold.
#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn code_34720_pages_decode() {
    let env = |n: &str, d: usize| {
        std::env::var(n)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (shard, shards) = (env("MDI_SHARD", 0), env("MDI_SHARDS", 1).max(1));
    let (mut pages, mut refused) = (0u32, 0u32);
    let (mut all_pixels, mut sum) = (0u64, 0u64);
    // Pixels and milliseconds: grey, colour.
    let mut spent = [(0u64, 0f64); 2];
    let found = each_page(|index, n, page, _| {
        if page.kind != PageKind::Ptc || index % shards != shard {
            return;
        }
        pages += 1;
        let start = std::time::Instant::now();
        let mut picture = match raster::decode_ptc(page) {
            Ok(picture) => picture,
            Err(r) => {
                refused += 1;
                println!("refused: file {index} page {n} code {}", r.code);
                return;
            }
        };
        let mut time = start.elapsed();
        let (mut hash, mut bytes) = (enc::fnv(&[]), 0);
        loop {
            let start = std::time::Instant::now();
            let rows = picture.next_rows();
            time += start.elapsed();
            match rows {
                Ok(Some(rows)) => {
                    bytes += rows.len();
                    hash = rows.iter().fold(hash, |h, b| {
                        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
                    });
                }
                Ok(None) => break,
                Err(r) => {
                    refused += 1;
                    println!("refused: file {index} page {n} code {}", r.code);
                    return;
                }
            }
        }
        assert_eq!(bytes, picture.stride() * page.height as usize);
        let samples = picture.colour().samples();
        let (w, h) = (picture.width(), picture.height());
        let total = &mut spent[samples / 3];
        total.0 += u64::from(w) * u64::from(h);
        total.1 += time.as_secs_f64() * 1e3;
        all_pixels += u64::from(w) * u64::from(h);
        sum = sum.wrapping_add(hash);
        println!(
            "{} {n} {w} {h} {samples} {hash:016x}",
            page.strip_offset + page.strip.len() as u64
        );
    });
    if !found {
        return;
    }
    println!("34720 pages: {pages}; refused {refused}");
    for (what, (pixels, ms)) in ["grey", "colour"].iter().zip(spent) {
        let mpx = pixels as f64 / 1e6;
        println!(
            "{what}: {mpx:.2} megapixels, {:.2} ms each",
            ms / mpx.max(1e-9)
        );
    }
    println!("part: shard {shard} of {shards}, pages {pages}, pixels {all_pixels}, sum {sum:016x}");
    assert!(pages > 0, "no 34720 page in this run");
    assert_eq!(refused, 0, "pages refused");
    if shards > 1 || pages != PTC_PAGES {
        println!(
            "pixels not checked against the reference: {pages} pages in this run, the reference has {PTC_PAGES} in one run"
        );
        return;
    }
    assert_eq!(
        (all_pixels, sum),
        (PTC_PIXELS, PTC_PIXEL_SUM),
        "pixels and sum differ from the reference's over {PTC_PAGES} pages (pixels {PTC_PIXELS}, sum {PTC_PIXEL_SUM:016x})"
    );
}

/// FNV-1a of a page's size and its drawn pixels, packed 8 to a byte: a hash is not content.
fn pixel_hash(bm: &Bitmap) -> u64 {
    let mut bytes = bm.width().to_le_bytes().to_vec();
    bytes.extend(bm.height().to_le_bytes());
    bytes.extend(to_img(bm).pack());
    enc::fnv(&bytes)
}

/// The hashes of the drawn pixels of the 3 distinct `BLCT` pages the test media holds (each in 2
/// copies), sorted, as this decoder drew them when the hashes were taken (every check of the page
/// passed): a change of the drawing changes a hash.
const BLCT_PIXELS: [u64; 3] = [
    0x23b3_0358_46ed_6bcd,
    0xba16_a794_1e26_7c46,
    0xd37a_87ed_39ab_baed,
];

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn code_34718_blct_pages_decode() {
    let (mut pages, mut refused) = (0usize, 0usize);
    let mut hashes = Vec::new();
    let found = each_page(|index, n, page, decoder| {
        if page.kind != PageKind::Blc || !is_blct(page) {
            return;
        }
        pages += 1;
        match decoder.decode_blc(page) {
            Err(r) => {
                refused += 1;
                println!("refused: file {index} page {n} code {}", r.code);
            }
            Ok(bm) => {
                assert_eq!((bm.width(), bm.height()), (page.width, page.height));
                let h = pixel_hash(&bm);
                println!(
                    "file {index} page {n}: {} black pixels, hash {h:016x}",
                    bm.black_count()
                );
                hashes.push(h);
            }
        }
    });
    if !found {
        return;
    }
    println!("BLCT pages: {pages}; refused {refused}");
    assert!(pages > 0, "no BLCT page under MDI_TEST_MEDIA");
    assert_eq!(refused, 0);
    // 3 distinct pages, each in both copies, each drawn as before
    hashes.sort_unstable();
    let copies: Vec<u64> = hashes.iter().copied().step_by(2).collect();
    assert_eq!(hashes.len(), 2 * BLCT_PIXELS.len(), "{hashes:x?}");
    assert!(hashes.chunks(2).all(|c| c[0] == c[1]), "{hashes:x?}");
    assert_eq!(copies, BLCT_PIXELS, "{copies:x?}");
}

//! Picture streams of real files (not run by default): every picture page is decoded alone and its
//! samples hashed, encoded, and read back by [`read`](super::read) to the same hash.
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh --config 'env.MDI_SHARD="k"' --config 'env.MDI_SHARDS="n"' test --release --lib pdf::image::tests::media -- --ignored --nocapture`
//!
//! Runs the files whose index is k modulo n, the 34720 pages of a file on `MDI_THREADS` threads (4).
//! Totals by kind: pages, pixels, bytes of the streams, bytes a pixel, seconds of decoding alone and
//! of encoding without it (of one core, the threads' summed). Never a name, a byte or a pixel of a
//! file. `part` lines of the shards add up.
//!
//! The test fails when no picture page is found, one is refused, or one reads back to other pixels.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::read::read;
use crate::container::{Document, Page, PageKind};
use crate::pdf::{Budget, ImageStream, encode_bitmap, encode_ptc};
use crate::raster::{Bitmap, Colour, Decoder, decode_g4, decode_ptc};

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

/// A hash of samples: FNV-1a's step over 8 bytes at a time (a shorter last piece with zeros).
fn hash(mut h: u64, samples: &[u8]) -> u64 {
    for eight in samples.chunks(8) {
        let mut word = [0; 8];
        word[..eight.len()].copy_from_slice(eight);
        h = (h ^ u64::from_le_bytes(word)).wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 29;
    }
    h
}

#[derive(Default)]
struct Total {
    pages: u32,
    pixels: u64,
    bytes: u64,
    decode: Duration,
    encode: Duration,
    largest: u64,
}

impl Total {
    fn add(&mut self, one: &Total) {
        self.pages += one.pages;
        self.pixels += one.pixels;
        self.bytes += one.bytes;
        self.decode += one.decode;
        self.encode += one.encode;
        self.largest = self.largest.max(one.largest);
    }
}

/// Checks the stream against the hashes of the rows, each a row long: the decoder's and `on_row`'s.
fn checked(stream: &ImageStream, stride: usize, want: u64, given: u64) {
    assert_eq!(given, want, "on_row");
    let back = read(stream).chunks_exact(stride).fold(0, hash);
    assert!(back == want, "a page reads back to other pixels");
}

fn total(stream: &ImageStream, decode: Duration, encode: Duration) -> Total {
    let bytes = stream.bytes().len() as u64;
    Total {
        pages: 1,
        pixels: u64::from(stream.width()) * u64::from(stream.height()),
        bytes,
        decode,
        encode,
        largest: bytes,
    }
}

fn ptc(page: &Page<'_>) -> (&'static str, Total) {
    let start = Instant::now();
    let mut picture = decode_ptc(page).unwrap();
    let (stride, colour) = (picture.stride(), picture.colour());
    let mut want = 0;
    while let Some(rows) = picture.next_rows().unwrap() {
        want = rows.chunks_exact(stride).fold(want, hash);
    }
    let decode = start.elapsed();
    let (mut given, mut budget) = (0, Budget::new());
    let start = Instant::now();
    let picture = decode_ptc(page).unwrap();
    let stream = encode_ptc(picture, &mut budget, |row| given = hash(given, row)).unwrap();
    let encode = start.elapsed().saturating_sub(decode);
    assert_eq!(budget.pdf_bytes(), stream.bytes().len() as u64);
    checked(&stream, stride, want, given);
    let kind = match colour {
        Colour::Rgb => "ptc",
        Colour::Grey => "ptc-grey",
    };
    (kind, total(&stream, decode, encode))
}

fn bilevel(ink: &Bitmap, decode: Duration) -> Total {
    let stride = ink.stride();
    let pad = stride as u32 * 8 - ink.width();
    let want = ink.data().chunks_exact(stride).fold(0, |h, row| {
        let mut row: Vec<u8> = row.iter().map(|b| 255 - b).collect();
        row[stride - 1] = row[stride - 1] >> pad << pad;
        hash(h, &row)
    });
    let mut given = 0;
    let start = Instant::now();
    let stream = encode_bitmap(ink, &mut Budget::new(), |row| given = hash(given, row)).unwrap();
    let encode = start.elapsed();
    checked(&stream, stride, want, given);
    total(&stream, decode, encode)
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn picture_pages_encode_and_read_back() {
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
    let mut totals: BTreeMap<&str, Total> = BTreeMap::new();
    let mut largest_file = 0;
    let start = Instant::now();
    for (_, path) in all
        .iter()
        .filter(|p| is_mdi(p))
        .enumerate()
        .filter(|(i, _)| i % shards == shard)
    {
        let Ok(bytes) = fs::read(path) else { continue };
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        let mut done: Vec<(&str, Total)> = Vec::new();
        let mut decoder = Decoder::new(&doc);
        for page in &doc.pages {
            let start = Instant::now();
            let (kind, ink) = match page.kind {
                PageKind::Blc if page.strip.get(26..30) == Some(b"BLCT") => {
                    ("blct", decoder.decode_blc(page).unwrap())
                }
                PageKind::Blc => ("blcr", decoder.decode_blc(page).unwrap()),
                PageKind::G4 => ("g4", decode_g4(page).unwrap()),
                _ => continue,
            };
            done.push((kind, bilevel(&ink, start.elapsed())));
        }
        let pages: Vec<&Page<'_>> = doc
            .pages
            .iter()
            .filter(|p| p.kind == PageKind::Ptc)
            .collect();
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(|| {
                        let mut mine = Vec::new();
                        while let Some(page) = pages.get(next.fetch_add(1, Ordering::Relaxed)) {
                            mine.push(ptc(page));
                        }
                        mine
                    })
                })
                .collect();
            for worker in workers {
                done.extend(worker.join().unwrap());
            }
        });
        largest_file = largest_file.max(done.iter().map(|(_, t)| t.bytes).sum());
        for (kind, one) in &done {
            totals.entry(kind).or_default().add(one);
        }
    }
    println!(
        "part: shard {shard} of {shards}, largest file {largest_file} bytes, {:.0} s in all",
        start.elapsed().as_secs_f64()
    );
    for (kind, t) in &totals {
        println!(
            "part: {kind} pages {} pixels {} bytes {} bytes/px {:.4} largest {} decode {:.1} s encode {:.1} s",
            t.pages,
            t.pixels,
            t.bytes,
            t.bytes as f64 / t.pixels as f64,
            t.largest,
            t.decode.as_secs_f64(),
            t.encode.as_secs_f64(),
        );
    }
    assert!(!totals.is_empty(), "no picture page in this run");
}

/// The time of made-up pictures at the caps: 120 Mpx of RGB, a scan's samples and noise.
#[test]
#[ignore = "takes a minute in release"]
fn made_up_pictures_timed() {
    use super::{ImageFormat, Look, encode, samples};
    use crate::png_filter::Filter;
    for (look, name) in [(Look::Scan, "scan"), (Look::Noise, "noise")] {
        // 10 000 x 200 pixels, over and over: 12 000 rows are 120 Mpx.
        let part = samples(look, 4, 30_000, 200, 3);
        let mut filter = Filter::new(30_000, 3);
        let start = Instant::now();
        let mut sum = 0;
        for row in part.chunks(30_000) {
            sum += u64::from(filter.row(row)[0]);
        }
        let mb = part.len() as f64 / 1e6;
        let filtered = start.elapsed().as_secs_f64();
        let start = Instant::now();
        let picture: Vec<u8> = part.iter().copied().cycle().take(360_000_000).collect();
        let made = start.elapsed().as_secs_f64();
        let start = Instant::now();
        let stream = encode(ImageFormat::Rgb8, 10_000, &picture, &mut Budget::new()).unwrap();
        println!(
            "{name}: filter choice {:.0} MB/s ({sum}); 120 Mpx RGB in {:.1} s, {} bytes (made in {made:.1} s)",
            mb / filtered,
            start.elapsed().as_secs_f64(),
            stream.bytes().len(),
        );
    }
}

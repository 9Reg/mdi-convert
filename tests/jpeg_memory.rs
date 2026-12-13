//! A mark's picture: the decode's peak memory against what the writer charges for it,
//! `Header::working_bytes` (spec 0001 §8, "A mark's picture (JPEG)"; §9, the crate's buffers).
//! Every request of the program is counted (a global allocator, so a binary of its own), and the
//! tests here run one at a time (a lock). Made-up files only. Measurements: run in release with
//! `--ignored --nocapture`.

#[path = "common/jpeg_forge.rs"]
mod forge;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use forge::{Forge, tallest};
use mdi_convert::marks::jpeg::{decode, read_header};

/// The bytes asked for and not yet given back, and their most; a growing buffer counts the old and
/// the new one together, as they are for a moment.
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

fn add(bytes: usize) {
    let now = NOW.fetch_add(bytes, SeqCst) + bytes;
    MOST.fetch_max(now, SeqCst);
}

struct Counting;

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        // Old and new together, in the worst case (the allocator may move the pages instead).
        MOST.fetch_max(NOW.load(SeqCst) + new, SeqCst);
        NOW.fetch_sub(layout.size(), SeqCst);
        add(new);
        unsafe { System.realloc(ptr, layout, new) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Sampling mixes: grey, three and four components, each factor the crate reads (h 1, 2, 4).
const MIXES: [&[(u8, u8)]; 12] = [
    &[(1, 1)],
    &[(2, 2)],
    &[(1, 1), (1, 1), (1, 1)],
    &[(2, 1), (1, 1), (1, 1)],
    &[(1, 2), (1, 1), (1, 1)],
    &[(2, 2), (1, 1), (1, 1)],
    &[(4, 1), (1, 1), (1, 1)],
    &[(1, 4), (1, 1), (1, 1)],
    &[(2, 2), (1, 2), (2, 1)],
    &[(4, 1), (2, 1), (1, 1)],
    &[(1, 1), (1, 1), (1, 1), (1, 1)],
    &[(2, 2), (1, 1), (1, 1), (2, 2)],
];

/// The decode's peak above what was held before it, and the bytes charged for it.
fn peak(jpeg: &[u8]) -> (u64, u64) {
    let header = read_header(jpeg).expect("a forged file passes the pre-scan");
    let before = NOW.load(SeqCst);
    MOST.store(before, SeqCst);
    let rgb = decode(jpeg, &header).expect("a forged file decodes");
    let most = MOST.load(SeqCst) - before;
    assert_eq!(rgb.len() as u64, header.output_bytes());
    drop(rgb);
    (most as u64, header.working_bytes())
}

/// Each case's peak and charge, one line each; the worst ratio; and every case over its charge.
/// The cases are made under the lock too: another test's forging, counted by the one allocator,
/// once put 137 MB on a decode's peak.
fn measure(name: &str, cases: impl FnOnce() -> Vec<(String, Vec<u8>)>) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let cases = cases();
    let mut worst = 0f64;
    let mut over = Vec::new();
    for (shape, jpeg) in cases {
        let start = std::time::Instant::now();
        let (most, charged) = peak(&jpeg);
        let ratio = most as f64 / charged as f64;
        worst = worst.max(ratio);
        println!(
            "{name}: {shape}: peak {most}, charged {charged}, ratio {ratio:.4}, {:.2} s",
            start.elapsed().as_secs_f64()
        );
        if most > charged {
            over.push(shape);
        }
    }
    println!("{name}: worst ratio {worst:.4}; over the charge: {over:?}");
    assert!(over.is_empty(), "{name}: peak over working_bytes: {over:?}");
}

/// Every mix at 20 000 wide and as tall as the caps allow, at an odd width and height, and 1 × 1.
fn sized_cases(progressive: bool) -> Vec<(String, Vec<u8>)> {
    let mut cases = Vec::new();
    for mix in MIXES {
        let at = |w: u16, h: u16| Forge::new(w, h, mix, progressive).bytes();
        let top = tallest(|h| read_header(&at(20_000, h)).is_ok());
        for (w, h) in [(20_000, top), (19_993, 17), (1, 1)] {
            cases.push((format!("{mix:?} {w} x {h}"), at(w, h)));
        }
    }
    cases
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn a_baseline_decode_s_peak_is_within_its_charge() {
    measure("baseline", || sized_cases(false));
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn a_progressive_decode_s_peak_is_within_its_charge() {
    measure("progressive", || sized_cases(true));
}

/// An APP2 ICC chunk of one byte of profile (payload 15 bytes).
fn icc(seq: u8) -> Vec<u8> {
    let mut seg = vec![0xFF, 0xE2, 0, 17];
    seg.extend_from_slice(b"ICC_PROFILE\0");
    seg.extend_from_slice(&[seq, 255, 0x20]);
    seg
}

/// An extended-XMP APP1 of no data (one GUID for all), offset `offset` of `total` bytes.
fn extended_xmp(total: u32, offset: u32, data: &[u8]) -> Vec<u8> {
    let len = u16::try_from(2 + 35 + 32 + 8 + data.len()).unwrap();
    let mut seg = vec![0xFF, 0xE1];
    seg.extend_from_slice(&len.to_be_bytes());
    seg.extend_from_slice(b"http://ns.adobe.com/xmp/extension/\0");
    seg.extend_from_slice(&[b'0'; 32]);
    seg.extend_from_slice(&total.to_be_bytes());
    seg.extend_from_slice(&offset.to_be_bytes());
    seg.extend_from_slice(data);
    seg
}

/// An APPn segment of `len` payload bytes of spaces.
fn app(marker: u8, len: usize) -> Vec<u8> {
    let mut seg = vec![0xFF, marker];
    seg.extend_from_slice(&u16::try_from(len + 2).unwrap().to_be_bytes());
    seg.extend_from_slice(&vec![0x20; len]);
    seg
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn metadata_s_peak_is_within_its_charge() {
    measure("metadata", metadata_cases);
}

fn metadata_cases() -> Vec<(String, Vec<u8>)> {
    // The fixtures as they are; then the most segments of small metadata (the review's N2 (b)) and
    // of large, before a frame of 1 × 1 and of 8 × 8 grey and colour.
    let mut cases: Vec<(String, Vec<u8>)> = [
        "baseline",
        "progressive",
        "subsampled",
        "grey",
        "cmyk",
        "orientation1",
        "orientation6",
    ]
    .iter()
    .map(|f| {
        let path = format!("{}/tests/data/jpeg/{f}.jpg", env!("CARGO_MANIFEST_DIR"));
        (f.to_string(), std::fs::read(path).unwrap())
    })
    .collect();
    let n = 1024 - 5;
    let metadata: [(&str, Vec<u8>); 6] = [
        (
            "ICC 1 byte",
            (0..n).flat_map(|i| icc((i % 255) as u8 + 1)).collect(),
        ),
        (
            "extended XMP never complete",
            (0..n).flat_map(|_| extended_xmp(1, 1, &[])).collect(),
        ),
        (
            "extended XMP walked, 1 byte",
            (0..n)
                .flat_map(|i| extended_xmp(u32::MAX, i as u32, &[0x20]))
                .collect(),
        ),
        (
            "extended XMP walked, 7000 bytes",
            (0..n)
                .flat_map(|i| extended_xmp(u32::MAX, i as u32 * 7000, &[0x20; 7000]))
                .collect(),
        ),
        ("APP2 ICC 65 000 bytes", {
            (0..112)
                .flat_map(|i| {
                    let mut seg = app(0xE2, 65_000);
                    seg[4..16].copy_from_slice(b"ICC_PROFILE\0");
                    seg[16] = i as u8 + 1;
                    seg[17] = 112;
                    seg
                })
                .collect()
        }),
        (
            "APP3 to APP13, 1 byte",
            (0..n).flat_map(|i| app(0xE3 + (i % 11) as u8, 1)).collect(),
        ),
    ];
    for (name, extra) in metadata {
        for mix in [&[(1, 1)][..], &[(1, 1), (1, 1), (1, 1)]] {
            for (w, h) in [(1, 1), (8, 8)] {
                let mut f = Forge::new(w, h, mix, false);
                f.extra = extra.clone();
                cases.push((
                    format!("{name}, {} components {w} x {h}", mix.len()),
                    f.bytes(),
                ));
            }
        }
    }
    cases
}

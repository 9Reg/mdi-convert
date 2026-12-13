//! Inflating a vector page's strip holds the page once (review-emf-code F4; spec 0001 §8, "a vector
//! page: inflated EMF 256 MiB"): the buffer is sized once from field 3, so the old and the new buffer of
//! a growing `Vec` are never together; and the first reservation is bound by what the stream can give
//! (1032 to 1), not by field 3 alone. Every request of the program is counted, so the two tests here
//! run one at a time (a lock).

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use mdi_convert::emf::Reader;

/// The bytes asked for and not yet given back, and their most; a growing buffer counts the old and the
/// new one together, as they are for a moment.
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

#[test]
fn a_page_is_inflated_into_one_buffer() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    const LEN: usize = 24 << 20;
    let mut e = ZlibEncoder::new(Vec::new(), Compression::fast());
    e.write_all(&vec![0u8; LEN]).expect("in memory");
    let packed = e.finish().expect("in memory");
    assert_eq!(packed[..2], [0x78, 0x01]);
    let mut strip: Vec<u8> = [2u32, 123, LEN as u32, 3, 0, u32::MAX, 0]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    strip.extend(&packed);

    let base = NOW.load(SeqCst);
    MOST.store(base, SeqCst);
    let page = Reader::new().inflate_strip(&strip).expect("inflates");
    assert_eq!(page.emf().len(), LEN);
    let peak = MOST.load(SeqCst) - base;
    // The page, one byte for the stream's end, and the decompressor's own state; with the old growth
    // by doubling the peak was the page and the 16 MiB before it, over 40 MiB.
    assert!(
        peak < LEN + (1 << 20),
        "peak {peak} bytes for a page of {LEN}"
    );
}

#[test]
fn the_first_reservation_is_bound_by_the_stream_not_by_field_3() {
    // Field 3 says 200 MiB; the stream is 100 zero bytes after its header: it is no zlib stream of
    // that size, and nothing near 200 MiB is reserved on the header's word alone.
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    const CLAIMED: u32 = 200 << 20;
    let mut strip: Vec<u8> = [2u32, 123, CLAIMED, 3, 0, u32::MAX, 0]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    strip.extend([0x78, 0x01]);
    strip.extend([0u8; 98]);
    let base = NOW.load(SeqCst);
    MOST.store(base, SeqCst);
    let got = Reader::new().inflate_strip(&strip);
    assert!(got.is_err(), "a stream of zeros is not a page");
    let peak = MOST.load(SeqCst) - base;
    assert!(
        peak < 1 << 20,
        "peak {peak} bytes for a stream of 100 bytes"
    );
}

//! What the writer asks for when the PDF is 1 GB (spec 0001 §8; not run by default): made-up 34720 pages of
//! noise, whose samples do not deflate well. Every request of the program is counted, so this file holds
//! nothing else, and each test is best run on its own.
//!
//! `scripts/cargo.sh test --release --test pdf_memory many -- --ignored --nocapture`, and `large` for `many`.

mod common;
mod enc;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;
#[path = "common/pdf.rs"]
mod reader;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::textlayer::{Body, text_value};
use enc::{Img, Rng, g4};
use mdi_convert::container::Document;
use mdi_convert::font::Faces;
use mdi_convert::marks::Mark;
use mdi_convert::pdf::{Budget, Info, Writer};
use mdi_convert::raster::Decoder;
use mdi_convert::textlayer::Reader;
use ptc_enc::Geometry;
use ptc_page::{band, of_bands};
use reader::{Pdf, image_of, read_image};

/// The bytes asked for and not yet given back, and their most. A buffer that grows or is cut is one buffer
/// in `MOST`, and the old and the new one for a moment in `MOST_COPIED`.
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
static MOST_COPIED: AtomicUsize = AtomicUsize::new(0);

fn add(bytes: usize) {
    let now = NOW.fetch_add(bytes, SeqCst) + bytes;
    MOST.fetch_max(now, SeqCst);
    MOST_COPIED.fetch_max(now, SeqCst);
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
        MOST_COPIED.fetch_max(NOW.load(SeqCst) + new, SeqCst);
        NOW.fetch_sub(layout.size(), SeqCst);
        add(new);
        unsafe { System.realloc(ptr, layout, new) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most asked for since the last call, beyond `base`: as one buffer, and copied.
fn most(base: usize) -> [usize; 2] {
    let now = NOW.load(SeqCst);
    [&MOST, &MOST_COPIED].map(|most| most.swap(now, SeqCst).saturating_sub(base))
}

/// The system's own figure of memory touched, in bytes (Linux): `VmRSS` now, `VmHWM` its most so far.
fn touched(which: &str) -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix(which));
    let kib = line.and_then(|l| {
        l.trim_matches([':', ' ', '\t', 'k', 'B'])
            .parse::<usize>()
            .ok()
    });
    kib.unwrap_or(0) * 1024
}

/// Pages of noise, all different: the bands of each begin with another one.
fn file(pages: usize, w: u32, h: u32) -> Vec<u8> {
    let geometry = Geometry::new(w as usize, h as usize);
    let mut rng = Rng::new(44);
    let mut bands: Vec<Vec<u8>> = (0..64)
        .map(|_| band(&mut rng, &geometry, 3, (4, 100)))
        .collect();
    let specs: Vec<PageSpec> = (0..pages)
        .map(|_| {
            bands.rotate_left(1);
            let all: Vec<Vec<u8>> = bands.iter().cycle().take(geometry.bands).cloned().collect();
            of_bands(w, h, 3, &all)
        })
        .collect();
    build_tiff(&specs).bytes
}

/// One test at a time: the count is of the whole program.
static ONE: Mutex<()> = Mutex::new(());

const MIB: f64 = 1_048_576.0;

fn measure(pages: usize, w: u32, h: u32) {
    let file = file(pages, w, h);
    let rss = touched("VmRSS");
    let base = NOW.load(SeqCst);
    most(base);

    let start = Instant::now();
    let info = Info {
        created: None,
        moment: (UNIX_EPOCH + Duration::from_secs(1_795_597_687)).into(),
        creator: None,
    };
    let (asked, held, pdf) = {
        let doc = Document::parse(&file).unwrap();
        let mut decoder = Decoder::new(&doc);
        let mut writer = Writer::new(&info, Budget::new()).unwrap();
        for page in &doc.pages {
            writer = writer.add_page(page, &mut decoder, |_| ()).unwrap();
        }
        let asked = most(base);
        let held = NOW.load(SeqCst) - base;
        (asked, held, writer.finish().unwrap())
    };
    let in_finish = most(base);
    let seconds = start.elapsed().as_secs_f64();

    // §8: the chunks, the finished PDF's buffer at 1.1 times them, one page's pixels at most deflated to
    // nothing less, the 34720 window, and the cost of the pages' objects.
    let pixels = 3 * w as usize * h as usize;
    let page = pixels + h as usize + (pixels + h as usize) / 512 + 1024;
    let window = 64 << 20;
    let objects = (pages + 1) * (4096 + 3072) + 65_536;
    let sum = pdf.len() * 21 / 10 + page + window + objects;
    println!(
        "{pages} pages of {w} x {h}: file {} bytes, PDF {} bytes ({:.3} a pixel), {seconds:.0} s",
        file.len(),
        pdf.len(),
        pdf.len() as f64 / (pages as f64 * f64::from(w) * f64::from(h)),
    );
    for (name, [one, copied]) in [("pages", asked), ("finish", in_finish)] {
        println!(
            "  asked, most in {name}: {one} bytes ({:.1} MiB, {:.3} times the PDF); copied {copied} bytes ({:.3} times)",
            one as f64 / MIB,
            one as f64 / pdf.len() as f64,
            copied as f64 / pdf.len() as f64,
        );
    }
    println!(
        "  held after the pages {held} bytes ({:.3} times); §8's sum for it {sum} bytes ({:.3} times)",
        held as f64 / pdf.len() as f64,
        sum as f64 / pdf.len() as f64,
    );
    println!(
        "  touched, the program's most so far {} bytes, with the file's {rss}",
        touched("VmHWM")
    );
    let most = asked[0].max(in_finish[0]);
    assert!(most <= sum, "asked for {most}, §8 says {sum}");

    // It is the PDF of these pages.
    let pdf = Pdf::parse(pdf);
    assert_eq!(pdf.pages().len(), pages);
    for page in pdf.pages() {
        let mut rows = 0;
        read_image(&pdf, image_of(&pdf, page), |_| rows += 1);
        assert_eq!(rows, h);
    }
}

/// A scanner's pages.
#[test]
#[ignore = "takes minutes and 4 GB in release"]
fn many_pages_ask_for_what_the_spec_says() {
    let _one = ONE.lock();
    measure(27, 4000, 5000);
}

/// The largest pages of §8, 344 MiB of samples each.
#[test]
#[ignore = "takes minutes and 4 GB in release"]
fn large_pages_ask_for_what_the_spec_says() {
    let _one = ONE.lock();
    measure(5, 10_000, 12_000);
}

/// One word of `n` characters on a 3000 x 3000 bilevel page, in a box 2981 pixels along and, from its
/// top at 10 to `bottom`, `bottom` less 9 high (the ends count): the most the page's call asks for above
/// what was held before it, in bytes. Made-up text, no real data.
fn one_long_word(n: usize, bottom: i64) -> usize {
    let text: String = std::iter::repeat_n('a', n).collect();
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 2990, bottom]];
    let img = Img::random(&mut Rng::new(7), 3000, 3000, 1, 4);
    let mut spec = PageSpec::new(4, 3000, 3000, 0);
    spec.strip = g4::encode(&img).0;
    let spec = spec
        .add(Entry::bytes(37679, 7, &text_value(&text)))
        .add(Entry::bytes(37681, 7, &body.tag()));
    let file = build_tiff(&[spec]).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let mut texts = Reader::new();
    let info = Info {
        created: None,
        moment: (UNIX_EPOCH + Duration::from_secs(1_795_597_687)).into(),
        creator: None,
    };
    let mut writer = Writer::new(&info, Budget::new()).unwrap();
    let base = NOW.load(SeqCst);
    most(base);
    for page in &doc.pages {
        let (w, _, _) = writer
            .add_picture_page(
                page,
                &mut decoder,
                &mut faces,
                |_| (),
                || texts.read_page(page).layer,
                Vec::<Mark>::new,
            )
            .unwrap();
        writer = w;
    }
    most(base)[0]
}

/// What a 1000 x 1000 bilevel page whose layer is `text` with every word in the box (10, 10)-(50, 30)
/// holds above what was held before its call when its marks are read: the kept words' rooms, the
/// layer's text read and dropped before. Made-up text, no real data.
fn held_at_the_marks(text: &str) -> usize {
    let words = text
        .split([' ', '\r', '\n'])
        .filter(|w| !w.is_empty())
        .count();
    let mut body = Body::new(text);
    body.word_boxes = vec![[10, 10, 50, 30]; words];
    body.line_boxes = vec![[10, 10, 50, 30]];
    body.zone_boxes = vec![[10, 10, 50, 30]];
    let img = Img::random(&mut Rng::new(7), 1000, 1000, 1, 4);
    let mut spec = PageSpec::new(4, 1000, 1000, 0);
    spec.strip = g4::encode(&img).0;
    let spec = spec
        .add(Entry::bytes(37679, 7, &text_value(text)))
        .add(Entry::bytes(37681, 7, &body.tag()));
    let file = build_tiff(&[spec]).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let info = Info {
        created: None,
        moment: (UNIX_EPOCH + Duration::from_secs(1_795_597_687)).into(),
        creator: None,
    };
    let mut writer = Writer::new(&info, Budget::new()).unwrap();
    let base = NOW.load(SeqCst);
    let mut held = 0;
    for page in &doc.pages {
        let (w, facts, _) = writer
            .add_picture_page(
                page,
                &mut decoder,
                &mut faces,
                |_| (),
                || Reader::new().read_page(page).layer,
                || {
                    held = NOW.load(SeqCst).saturating_sub(base);
                    Vec::<Mark>::new()
                },
            )
            .unwrap();
        assert_eq!(facts.text_layer.words_drawn, 1);
        writer = w;
    }
    held
}

/// The re-check's probe of mdi-61: one word kept ("ab"), 65 000 words of a control character, one of
/// 6 000 000 characters skipped by the pen's rule. The kept words' rooms were sized by the words read,
/// so 2 340 072 + 6 000 002 bytes were held through the marks for one word of 2 characters; now the
/// page holds what it holds for that one word alone.
#[test]
fn the_kept_words_room_through_the_marks_is_the_kept_words_size() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut text = String::from("\rab ");
    for _ in 0..65_000 {
        text.push_str("\u{1} ");
    }
    text.push_str(&"a".repeat(6_000_000));
    text.push('\n');
    // Once first, so what is made once a run (krilla's and the fonts') is in neither.
    held_at_the_marks("\rab\n");
    let alone = held_at_the_marks("\rab\n");
    let probe = held_at_the_marks(&text);
    println!("held at the marks: {probe} bytes, {alone} for the kept word alone");
    assert!(
        probe <= alone + 1024,
        "held {probe} bytes at the marks, {alone} for the kept word alone"
    );
}

/// Spec 0001 §8: a word is charged from its character count before anything of it is built, and its
/// glyphs are drawn from a room reserved before the page. Before that (the reviewer's probe of
/// mdi-61, box 2 high), the page's call asked for 67, 116 and 181 MiB at 1, 4 and 8 million
/// characters; now 3, 12 and 23 MiB (the layer's text, held once by the reader), and 1.5 million
/// characters in a box 1 high, which are drawn (60 000 000 bytes of content), ask for 30 MiB.
#[test]
fn one_long_word_asks_for_a_few_times_its_characters() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for (n, bottom) in [
        (1_000_000usize, 11),
        (4_000_000, 11),
        (8_000_000, 11),
        (1_500_000, 10),
    ] {
        let asked = one_long_word(n, bottom);
        println!("one word of {n} characters: {} MiB asked", asked >> 20);
        // Skipped: the reader's text and little else (4 bytes a character); drawn: the kept text, its
        // glyphs' content and the room, 24 bytes a character (measured 21).
        let each = if bottom == 10 { 24 } else { 4 };
        assert!(
            asked <= each * n + (8 << 20),
            "{n} characters: {asked} bytes"
        );
    }
}

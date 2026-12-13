// `memory LABEL PAGES MB`: what the allocator is asked for by PAGES pages, each with an incompressible image
// whose stream is about MB megabytes. The streams are the caller's own buffers: they are made first, kept
// to the end (a clone of the Arc goes to krilla), and counted out. Bytes asked for, not resident.
use super::{noise, noon, settings, zlib};
use krilla::geom::Size;
use krilla::image::{EncodedFormat, Image};
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::Document;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator unchanged; realloc is the default one (a new block
// asked for before the old one is given back), so that the peak is what was asked for.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(LIVE.fetch_add(l.size(), SeqCst) + l.size(), SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), SeqCst);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static A: Counting = Counting;

pub fn run(label: &str, pages: usize, mb: usize) {
    let (w, h) = (1000usize, mb * 1_000_000 / 1001);
    let streams: Vec<Arc<Vec<u8>>> = (0..pages)
        .map(|p| {
            let mut raw = noise(100 + p as u64, (w + 1) * h);
            for r in 0..h {
                raw[r * (w + 1)] = 0; // filter None
            }
            Arc::new(zlib(&raw, 1))
        })
        .collect();
    let total: usize = streams.iter().map(|s| s.len()).sum();
    let base = LIVE.load(SeqCst);
    PEAK.store(base, SeqCst);

    let mut d = Document::new_with(settings(true));
    d.set_metadata(Metadata::new().title("made up".into()).creation_date(noon()));
    for s in &streams {
        let image = Image::from_encoded(s.clone().into(), w as u32, h as u32, EncodedFormat::Luma8, ((w + 1) * h) as u64).unwrap();
        let mut p = d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap());
        let mut surf = p.surface();
        surf.draw_image(image, Size::from_wh(100.0, 100.0).unwrap());
        surf.finish();
        p.finish();
    }
    let held = LIVE.load(SeqCst) - base;
    let peak_pages = PEAK.load(SeqCst) - base;
    PEAK.store(LIVE.load(SeqCst), SeqCst);
    let pdf = d.finish().unwrap();
    let peak_finish = PEAK.load(SeqCst) - base;
    let mib = |n: usize| n as f64 / 1_048_576.0;
    let times = |n: usize| n as f64 / total as f64;
    println!("{label}: {pages} pages, streams {} bytes ({:.1} MiB), the PDF {} bytes ({:.3} times)", total, mib(total), pdf.len(), times(pdf.len()));
    println!("{label}: held when the pages are done {:.1} MiB ({:.3} times the streams)", mib(held), times(held));
    println!("{label}: peak asked while the pages are made {:.1} MiB ({:.3} times)", mib(peak_pages), times(peak_pages));
    println!("{label}: peak asked in finish {:.1} MiB ({:.3} times; beyond the streams, counted from the start)", mib(peak_finish), times(peak_finish));
    drop(streams);
}

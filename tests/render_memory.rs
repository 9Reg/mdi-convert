//! What one `render` asks for and how long it takes at its caps (spec 0001 §8, the `render` memory line;
//! mdi-65 S7; not run by default): made-up pages at the caps, each rendered whole under a counting
//! allocator, its most asked for beyond the input set against the line's sum, and timed; the same file
//! converted to PDF on the same machine, for the PDF writer's comparable time. Every number is invented.
//!
//! `scripts/cargo.sh test --release --test render_memory -- --ignored --nocapture --test-threads 1`

mod common;
mod enc;
#[path = "common/png_read.rs"]
mod png_read;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{
    Emf, bare, bmp, clip_rgn, create_brush, ext_pen, font, pair, polypolygon16, put32, restore_dc,
    stretch_dibits, strip, text_out, with32, word,
};
use enc::marks::{NodeXml, PEN, isf, note_bytes, rect, segment, stroke_tags, tag_of_xml};
use enc::{Img, g4};
use mdi_convert::convert::{Options, convert};
use mdi_convert::date::Moment;
use mdi_convert::draw;
use mdi_convert::emf::Reader;
use mdi_convert::render::vector;
use mdi_convert::render::{RenderOptions, Rendered, render};

/// The bytes asked for and not yet given back, and their most (a buffer grown or cut is one buffer).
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
        NOW.fetch_sub(layout.size(), SeqCst);
        add(new);
        unsafe { System.realloc(ptr, layout, new) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// One test at a time: the count is of the whole program.
static ONE: Mutex<()> = Mutex::new(());

const MIB: f64 = 1_048_576.0;
/// §8's `render` line: output 458, one mask and its temporary 115 each, one page's working 1024, the
/// fonts 516; a picture page has its pixels (345) on top.
const RENDER_LINE: f64 = 2228.0;
const PICTURE_PIXELS: f64 = 345.0;

/// The system's own figure of memory touched, in bytes (Linux): `VmHWM`, its most so far.
fn touched() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM"));
    let kib = line.and_then(|l| {
        l.trim_matches([':', ' ', '\t', 'k', 'B'])
            .parse::<usize>()
            .ok()
    });
    kib.unwrap_or(0) * 1024
}

/// Renders page 1 of `file` at `dpi` under the count: the PNG, the most asked for beyond what was held
/// before (the input), and the seconds.
fn measured(file: &[u8], dpi: u32) -> (Vec<u8>, usize, f64) {
    let base = NOW.load(SeqCst);
    MOST.store(base, SeqCst);
    let start = Instant::now();
    let out = render(
        file,
        RenderOptions {
            page: 1,
            dpi,
            search: None,
        },
    )
    .expect("no bug");
    let seconds = start.elapsed().as_secs_f64();
    let most = MOST.load(SeqCst) - base;
    let Rendered::Png(png) = out else {
        panic!("not a PNG: {out:?}");
    };
    (png, most, seconds)
}

/// The same file converted, timed (the PDF writer's comparable case on this machine), and its most
/// asked for beyond the input.
fn converted(file: &[u8]) -> (usize, f64) {
    let base = NOW.load(SeqCst);
    MOST.store(base, SeqCst);
    let start = Instant::now();
    let out = convert(
        file,
        Options {
            moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
            creator: None,
            search: None,
        },
    )
    .expect("no bug");
    let seconds = start.elapsed().as_secs_f64();
    assert!(out.pdf.is_some(), "the file converts");
    (MOST.load(SeqCst) - base, seconds)
}

/// Prints a case and holds its most to §8's line.
fn report(case: &str, file: &[u8], png: &[u8], most: usize, seconds: f64, line: f64) {
    let ratio = most as f64 / MIB / line;
    println!(
        "{case}: file {} bytes, PNG {} bytes, {seconds:.1} s; asked, most beyond the input {most} bytes \
         ({:.1} MiB) against §8's {line} MiB: {ratio:.3}; touched, the program's most so far {} bytes",
        file.len(),
        png.len(),
        most as f64 / MIB,
        touched(),
    );
    assert!(ratio <= 1.0, "{case}: asked {most}, §8 says {line} MiB");
}

/// A 34720 page of dense noise of `w` x `h` at 300 dpi (every coefficient set, up to 100, as
/// `pdf_memory`'s): its samples do not deflate well, so the PNG is near the most it can be.
fn noise_page(w: u32, h: u32) -> Vec<u8> {
    let geometry = ptc_enc::Geometry::new(w as usize, h as usize);
    let mut rng = enc::Rng::new(44);
    let bands: Vec<Vec<u8>> = (0..geometry.bands)
        .map(|_| ptc_page::band(&mut rng, &geometry, 3, (4, 100)))
        .collect();
    build_tiff(&[ptc_page::of_bands(w, h, 3, &bands)]).bytes
}

/// A picture page at its pixel cap (120 Mpx of noise) at its own dpi: the decoded pixels, the PNG
/// buffer at its most. Then at 299 dpi, through the area average.
#[test]
#[ignore = "takes minutes and some GB in release"]
fn a_picture_page_at_its_pixel_cap_asks_within_the_render_line() {
    let _one = ONE.lock();
    let file = noise_page(10_000, 12_000);
    let line = RENDER_LINE + PICTURE_PIXELS;
    for dpi in [300, 299] {
        let (png, most, seconds) = measured(&file, dpi);
        report(
            &format!("picture page 10000 x 12000 of noise at {dpi} dpi"),
            &file,
            &png,
            most,
            seconds,
            line,
        );
    }
    let (most, seconds) = converted(&file);
    println!(
        "  converted to PDF: {seconds:.1} s, asked {most} bytes ({:.1} MiB)",
        most as f64 / MIB
    );
}

const SELECT: u32 = 37;
const NULL_PEN: u32 = 0x8000_0008;
/// Device 2480 x 3504 at 576 dpi: 310 x 438 points.
const DEVICE: [u32; 2] = [2480, 3504];
/// 310 x 438 points at 2140 dpi: 9214 x 13018, 119,947,852 px, the most under 120 Mpx this page has.
const VECTOR_DPI: u32 = 2140;

/// A square of device pixels as a one-polygon POLYPOLYGON16 (no outline: the list's meaning).
fn whole_page() -> Vec<u8> {
    let (r, b) = (DEVICE[0] as i16, DEVICE[1] as i16);
    polypolygon16(&[&[(0, 0), (r, 0), (r, b), (0, b)]])
}

/// A fill of the page's top sixteenth (inside the mask's first box).
fn band() -> Vec<u8> {
    let (r, b) = (DEVICE[0] as i16, (DEVICE[1] / 16) as i16);
    polypolygon16(&[&[(0, 0), (r, 0), (r, b), (0, b)]])
}

/// The vector page's records: a red brush and no pen, a clip of two boxes (one mask), the largest
/// picture §8 lets by (9000 x 9900 at 24 bits, 267,300,000 bytes) over the page, a text run, and
/// `fills` fills of the page's top sixteenth through the mask.
fn vector_records(fills: usize) -> Vec<Vec<u8>> {
    let mut recs = vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        word(SELECT, 1),
        word(SELECT, NULL_PEN),
        clip_rgn(5, &[[0, 0, 2480, 1700], [0, 1710, 2480, 3504]]),
    ];
    let (pw, ph) = (9000i32, 9900i32);
    let mut pic = stretch_dibits(0x00CC_0020, Some(&bmp(pw, ph, 24)));
    for (at, v) in [(24, 0), (28, 0), (32, 0), (36, 0), (40, pw), (44, ph)] {
        put32(&mut pic, at, v as u32);
    }
    put32(&mut pic, 72, DEVICE[0]);
    put32(&mut pic, 76, DEVICE[1]);
    recs.push(pic);
    let mut f = font(2, "Arial");
    put32(&mut f, 12, (-800i32) as u32);
    recs.push(f);
    recs.push(word(SELECT, 2));
    let mut t = text_out(&[0x48, 0x49, 0x4A, 0x4B], None, 0);
    put32(&mut t, 36, 400);
    put32(&mut t, 40, 1600);
    recs.push(t);
    recs.extend(std::iter::repeat_with(band).take(fills));
    recs
}

fn vector_emf(records: &[Vec<u8>]) -> Vec<u8> {
    let mut v = Emf::of(records).bytes();
    put32(&mut v, enc::emf::at::DEVICE, DEVICE[0]);
    put32(&mut v, enc::emf::at::DEVICE + 4, DEVICE[1]);
    v
}

/// The page's list of `emf`, as `render` draws it.
fn vector_list(emf: &[u8]) -> draw::Page {
    let mut reader = Reader::new();
    let mut walk = reader.records(emf).unwrap();
    let sheet = draw::Sheet {
        pixels: DEVICE,
        width_pt: 310.0,
        height_pt: 438.0,
    };
    draw::draw_page(&mut walk, mdi_convert::emf::Turn::None, sheet).unwrap()
}

/// The units of the vector page with `fills` bands.
fn vector_units(fills: usize) -> u64 {
    let emf = vector_emf(&vector_records(fills));
    let page = vector_list(&emf);
    vector::draw(&page, &emf, 9214, 13018, VECTOR_DPI)
        .unwrap()
        .used
}

/// A vector page at 120 Mpx and its charge cap: one mask (and its temporary), the largest picture's
/// pixmap, a text run's face, as many fills of a sixteenth of the page through the mask as the cap
/// takes (counted from the page without them and with one); the PNG of the whole.
#[test]
#[ignore = "takes minutes and some GB in release"]
fn a_vector_page_at_its_charge_cap_asks_within_the_render_line() {
    let _one = ONE.lock();
    let base = vector_units(0);
    let per = vector_units(1) - base;
    let fills = usize::try_from((mdi_convert::render::charge::MOST - base) / per).unwrap();
    println!("  {base} units without the fills, {per} a fill: {fills} fills");
    let recs = vector_records(fills);
    let emf = vector_emf(&recs);
    let mut p = PageSpec::new(34719, DEVICE[0], DEVICE[1], 0).dpi(576, 576);
    p.strip = strip(&emf);
    let file = build_tiff(&[p]).bytes;
    let (png, most, seconds) = measured(&file, VECTOR_DPI);
    report(
        &format!(
            "vector page 9214 x 13018, a mask, a 9000 x 9900 picture, a text, {fills} fills of 1/16 page"
        ),
        &file,
        &png,
        most,
        seconds,
        RENDER_LINE,
    );
    // The units used, by the list drawn again outside the count's line: at the cap, not past it.
    let page = vector_list(&emf);
    let start = Instant::now();
    let drawn = vector::draw(&page, &emf, 9214, 13018, VECTOR_DPI).unwrap();
    println!(
        "  the list alone drawn in {:.1} s: {} units of {}, {} px charged slow",
        start.elapsed().as_secs_f64(),
        drawn.used,
        mdi_convert::render::charge::MOST,
        drawn.slow
    );
    drop(drawn);
    let (most, seconds) = converted(&file);
    println!(
        "  converted to PDF: {seconds:.1} s, asked {most} bytes ({:.1} MiB)",
        most as f64 / MIB
    );
}

/// A paper page at 120 Mpx (10000 x 12000 at 300 dpi, 33.33 x 40 inch: 84,666 x 101,600 HIMETRIC,
/// 33,333 x 40,000 thousandths) with the marks of `nodes`.
fn marked_page(nodes: &[NodeXml]) -> Vec<u8> {
    let (w, h) = (10_000usize, 12_000usize);
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&Img::new(w, h)).0;
    let page = page.add(Entry::bytes(37686, 7, &tag_of_xml(&segment(nodes))));
    build_tiff(&[page]).bytes
}

/// A note over the whole page: fill yellow at half opacity, `rtf` its text.
fn whole_note(rtf: &[u8]) -> NodeXml {
    let mut note = NodeXml::note(&note_bytes(0x0000_FFFF, 128, rtf));
    note.bounds = rect(0, 0, 33_333, 40_000);
    note.hosted = note.bounds.clone();
    note
}

/// `n` characters of words, as the text of a note.
fn long_text(n: usize) -> Vec<u8> {
    let words = "made up text of many words ".repeat(n / 27 + 1);
    format!("{{\\rtf1 {}}}", &words[..n]).into_bytes()
}

/// Marks near their 16 x cap on a picture page at 120 Mpx: 12 whole-page fills, a note of the page's
/// 50,000 characters over the whole page, a pen corner to corner and back; at its own dpi, then at
/// 299 (marks drawn at the page's dpi, then averaged).
#[test]
#[ignore = "takes minutes and some GB in release"]
fn marks_at_their_cap_ask_within_the_render_line() {
    let _one = ONE.lock();
    let mut nodes: Vec<NodeXml> = (0..12).map(|_| whole_note(b"")).collect();
    nodes.push(whole_note(&long_text(50_000)));
    nodes.push(NodeXml::ink(&isf(&stroke_tags(
        &PEN,
        [1.0, 1.0, 0.0, 0.0],
        &[0, 84_000, 0],
        &[0, 101_000, 100],
        5,
    ))));
    let file = marked_page(&nodes);
    let line = RENDER_LINE + PICTURE_PIXELS;
    for dpi in [300, 299] {
        let (png, most, seconds) = measured(&file, dpi);
        report(
            &format!(
                "paper page 10000 x 12000, 13 notes (one of 50,000 characters), a pen, at {dpi} dpi"
            ),
            &file,
            &png,
            most,
            seconds,
            line,
        );
        if dpi == 300 {
            // The text is drawn (black ink), not left out at a cap.
            let page = png_read::decode(&png).unwrap();
            let ink = page
                .rows
                .chunks(3)
                .filter(|p| p.iter().all(|&c| c < 64))
                .count();
            println!("  pixels of text ink: {ink}");
            assert!(ink > 100_000, "{ink}");
        }
    }
    let (most, seconds) = converted(&file);
    println!(
        "  converted to PDF: {seconds:.1} s, asked {most} bytes ({:.1} MiB)",
        most as f64 / MIB
    );
}

/// The time of one whole-page fill at 120 Mpx, with the mask and without it (2 fills each, as many as
/// the slow weight lets through the mask; no picture), of a page's tilted figure (not a box), a
/// pattern brush's fill and a whole-page picture (an 8 x 8 DIB stretched over the page, no mask):
/// what the charge cap's time is made of.
#[test]
#[ignore = "takes a minute and some GB in release"]
fn a_whole_page_fill_is_timed_with_and_without_the_mask() {
    let _one = ONE.lock();
    let sheet = draw::Sheet {
        pixels: DEVICE,
        width_pt: 310.0,
        height_pt: 438.0,
    };
    let tilted = || {
        let (r, b) = (DEVICE[0] as i16, DEVICE[1] as i16);
        polypolygon16(&[&[(0, 3), (r, 0), (r - 2, b), (0, b)]])
    };
    let picture = || {
        let mut pic = stretch_dibits(0x00CC_0020, Some(&bmp(8, 8, 24)));
        for (at, v) in [(24, 0), (28, 0), (32, 0), (36, 0), (40, 8), (44, 8)] {
            put32(&mut pic, at, v);
        }
        put32(&mut pic, 72, DEVICE[0]);
        put32(&mut pic, 76, DEVICE[1]);
        pic
    };
    for (masked, figure, pattern, pictures) in [
        (true, false, false, false),
        (false, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        let brush = if pattern {
            enc::emf::mono_brush(1, &bmp(8, 8, 1))
        } else {
            create_brush(1, 0, 0x0000_00FF, 0)
        };
        let mut recs = vec![brush, word(SELECT, 1), word(SELECT, NULL_PEN)];
        if masked {
            recs.push(clip_rgn(5, &[[0, 0, 2480, 1700], [0, 1710, 2480, 3504]]));
        }
        for fills in [0usize, 2] {
            let mut all = recs.clone();
            if pictures {
                all.extend(std::iter::repeat_with(picture).take(fills));
            } else if figure {
                all.extend(std::iter::repeat_with(tilted).take(fills));
            } else {
                all.extend(std::iter::repeat_with(whole_page).take(fills));
            }
            let emf = vector_emf(&all);
            let page = {
                let mut reader = Reader::new();
                let mut walk = reader.records(&emf).unwrap();
                draw::draw_page(&mut walk, mdi_convert::emf::Turn::None, sheet).unwrap()
            };
            let start = Instant::now();
            let drawn = vector::draw(&page, &emf, 9214, 13018, VECTOR_DPI).unwrap();
            println!(
                "mask {masked}, tilted {figure}, pattern {pattern}, picture {pictures}, {fills} whole-page fills at 9214 x 13018: {:.2} s, {} units, {} slow px",
                start.elapsed().as_secs_f64(),
                drawn.used,
                drawn.slow
            );
        }
    }
}

// ------------------------------------------------ §10.1's limits, made up: each under the count

const SAVEDC: u32 = 33;
const MOVETOEX: u32 = 27;
const LINETO: u32 = 54;
const BEGINPATH: u32 = 59;
const ENDPATH: u32 = 60;
const CLOSEFIGURE: u32 = 61;
const SELECTCLIPPATH: u32 = 67;
const RGN_COPY: u32 = 5;
/// §10.1's limits are drawn at 300 dpi: the page 1292 x 1825.
const LIMITS_DPI: u32 = 300;

/// Renders page 1 of `file` at `dpi` under the count, as [`measured`], whatever comes out.
fn rendered(file: &[u8], dpi: u32) -> (Rendered, usize, f64) {
    let base = NOW.load(SeqCst);
    MOST.store(base, SeqCst);
    let start = Instant::now();
    let out = render(
        file,
        RenderOptions {
            page: 1,
            dpi,
            search: None,
        },
    )
    .expect("no bug");
    let seconds = start.elapsed().as_secs_f64();
    (out, MOST.load(SeqCst) - base, seconds)
}

/// A vector page of `records` on the 2480 x 3504 device, as one file.
fn limits_file(records: &[Vec<u8>]) -> Vec<u8> {
    let emf = vector_emf(records);
    let mut p = PageSpec::new(34719, DEVICE[0], DEVICE[1], 0).dpi(576, 576);
    p.strip = strip(&emf);
    build_tiff(&[p]).bytes
}

/// `n` times: save, a clip path of the figure `points` (closed), a fill of a 20 unit square inside
/// it, restore (the fills alone are far under the page's work).
fn clip_and_restore(points: &[(i32, i32)], n: usize) -> Vec<Vec<u8>> {
    let mut recs = vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        word(SELECT, 1),
        word(SELECT, NULL_PEN),
    ];
    for _ in 0..n {
        recs.push(bare(SAVEDC));
        recs.push(bare(BEGINPATH));
        recs.push(pair(MOVETOEX, points[0].0, points[0].1));
        for &(x, y) in &points[1..] {
            recs.push(pair(LINETO, x, y));
        }
        recs.push(bare(CLOSEFIGURE));
        recs.push(bare(ENDPATH));
        recs.push(word(SELECTCLIPPATH, RGN_COPY));
        recs.push(polypolygon16(&[&[
            (100, 100),
            (120, 100),
            (120, 120),
            (100, 120),
        ]]));
        recs.push(restore_dc(-1));
    }
    recs
}

/// Prints a limit case: what came out, its time, and the most asked against `render`'s line.
fn limit_case(case: &str, out: &Rendered, most: usize, seconds: f64) {
    let what = match out {
        Rendered::Png(png) => format!("PNG {} bytes", png.len()),
        Rendered::Refused(r) => format!("refused {:?}: {}", r.code, r.detail),
        Rendered::PastEnd { pages } => format!("past the end of {pages}"),
    };
    let ratio = most as f64 / MIB / RENDER_LINE;
    println!(
        "{case}: {what}, {seconds:.1} s; asked, most beyond the input {most} bytes ({:.1} MiB) against \
         §8's {RENDER_LINE} MiB: {ratio:.3}",
        most as f64 / MIB,
    );
    assert!(
        ratio <= 1.0,
        "{case}: asked {most}, §8 says {RENDER_LINE} MiB"
    );
}

/// A clip box given as a path (a box: no mask, no charge), set and taken back by RESTOREDC 2,999
/// times, a fill of a 20-unit square under each (§10.1). Rendered at 300 dpi.
///
/// `scripts/cargo.sh test --release --test render_memory -- --ignored --nocapture --test-threads 1 a_clip_box`
#[test]
#[ignore = "run with the others by hand"]
fn a_clip_box_as_a_path_under_3_000_restores_asks_within_the_render_line() {
    let _one = ONE.lock();
    let recs = clip_and_restore(&[(10, 10), (2000, 10), (2000, 3000), (10, 3000)], 2_999);
    let (out, most, seconds) = rendered(&limits_file(&recs), LIMITS_DPI);
    limit_case("a clip box as a path, 2,999 restores", &out, most, seconds);
    assert!(matches!(out, Rendered::Png(_)), "a box is no mask: drawn");
}

/// The same with a triangle (a mask piece: each RESTOREDC builds the mask again and is charged
/// again), `too-large` by the charge (§10.1). Rendered at 300 dpi.
///
/// `scripts/cargo.sh test --release --test render_memory -- --ignored --nocapture --test-threads 1 a_triangle`
#[test]
#[ignore = "run with the others by hand"]
fn a_triangle_clip_under_3_000_restores_is_too_large_within_the_render_line() {
    let _one = ONE.lock();
    let recs = clip_and_restore(&[(10, 10), (2400, 10), (10, 3400)], 2_999);
    let (out, most, seconds) = rendered(&limits_file(&recs), LIMITS_DPI);
    limit_case("a triangle clip, 2,999 restores", &out, most, seconds);
    assert!(
        matches!(&out, Rendered::Refused(r) if r.code == mdi_convert::refusal::Code::TooLarge),
        "a triangle is a mask, built again at each restore: too-large"
    );
}

/// A line of 4,000,000 px at 300 dpi (7,680,000 device units at 576 dpi, through the page) with a
/// dash of 1 px (a geometric pen 2 units wide, dashes of 1 and 1 widths: 1.04 px each), cut to the
/// page (§10.1).
///
/// `scripts/cargo.sh test --release --test render_memory -- --ignored --nocapture --test-threads 1 a_line_of`
#[test]
#[ignore = "run with the others by hand"]
fn a_line_of_4_000_000_px_dashed_by_1_asks_within_the_render_line() {
    let _one = ONE.lock();
    let recs = vec![
        with32(ext_pen(4, 0x0001_0207, &[1, 1]), 32, 2),
        word(SELECT, 4),
        pair(MOVETOEX, -3_840_000 + 1240, 1752),
        pair(LINETO, 3_840_000 + 1240, 1752),
    ];
    let (out, most, seconds) = rendered(&limits_file(&recs), LIMITS_DPI);
    limit_case(
        "a line of 4,000,000 px at 300 dpi, dash 1",
        &out,
        most,
        seconds,
    );
    assert!(matches!(out, Rendered::Png(_)), "cut to the page and drawn");
}

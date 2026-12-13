//! The whole program's memory against spec 0001 §8's one sum (10130 MiB) and its rows, case by case
//! (§10.1 "Limits, made up" and "§8's rules"; mdi-70 D; not run by default). Each case is a made-up
//! file, written to a temporary file, the generator's copy dropped, then run as the command line runs
//! it: read whole by `input::read` (the [input] row), then `convert` (pre-pass, pages, marks, text
//! layer, fonts, report, PDF and `finish`), under a counting allocator. Every request of the program is
//! counted, so this file holds nothing else, and the tests run one at a time. Every number is invented.
//!
//! `scripts/cargo.sh test --release --test convert_memory -- --ignored --nocapture --test-threads 1`
//! (or one case by name).

mod common;
mod enc;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;
#[path = "common/pdf.rs"]
mod reader;

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{Emf, font, strip, text_out, word};
use enc::textlayer::{Body, VERSION_PRINTER, text_value};
use enc::{Img, Rng, g4};
use mdi_convert::convert::{Converted, Options, Outcome, convert};
use mdi_convert::date::Moment;
use mdi_convert::font::search::{Dirs, Limits, Search};
use mdi_convert::input;
use mdi_convert::limits::MAX_INPUT_BYTES;
use ptc_enc::Geometry;
use ptc_page::{band, of_bands};
use reader::ttf;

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

/// §8's rows, MiB.
const PDF: f64 = 5376.0;
const OBJECTS: f64 = 512.0;
const PIXELS: f64 = 345.0;
const WORKING: f64 = 1024.0;
const FONTS: f64 = 569.0;
const REPORT: f64 = 256.0;
const INPUT: f64 = 2048.0;
const SUM: f64 = 10130.0;

/// What the rest of the program asks beside a case's own row, held small where a case is held to
/// one row (MiB; *Claude's call*: measured 0.04 beside the report's 256).
const REST: f64 = 1.0;

/// §8's working cases, MiB.
const TEXT_LAYER: f64 = 428.0;
const BEFORE_FIRST_PAGE: f64 = 78.0;

/// What one case asked for.
struct Measured {
    out: Converted,
    /// The input as read (the [input] row's bytes).
    input: usize,
    /// The most asked for while reading and converting, the input in it.
    most: usize,
    seconds: f64,
}

impl Measured {
    fn beyond(&self) -> usize {
        self.most.saturating_sub(self.input)
    }
}

fn options() -> Options {
    Options {
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
        search: None,
    }
}

/// The options with a search of `font_dirs` alone (no system directory), §8's limits.
fn searching(font_dirs: Vec<PathBuf>) -> Options {
    Options {
        search: Some(Search::new(
            Dirs {
                system: Vec::new(),
                font_dirs,
            },
            Limits::default(),
        )),
        ..options()
    }
}

/// A temporary file of its own for `file` (the generator's copy is dropped by the caller).
fn temp(case: &str, file: &[u8]) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("convert-memory-{}-{case}.mdi", std::process::id()));
    std::fs::write(&path, file).expect("temporary file written");
    path
}

/// Writes `file` out, drops it, then reads it back as the command line does and converts it, under
/// the count.
fn run(case: &str, file: Vec<u8>) -> Measured {
    run_with(case, file, options())
}

/// [`run`] with `options` (a search).
fn run_with(case: &str, file: Vec<u8>, options: Options) -> Measured {
    let path = temp(case, &file);
    drop(file);
    let base = NOW.load(SeqCst);
    MOST.store(base, SeqCst);
    let start = Instant::now();
    let bytes = input::read(&path, MAX_INPUT_BYTES).expect("input read");
    let input = bytes.len();
    let out = convert(&bytes, options).expect("no bug");
    drop(bytes);
    let seconds = start.elapsed().as_secs_f64();
    let most = MOST.load(SeqCst) - base;
    std::fs::remove_file(&path).expect("temporary file removed");
    Measured {
        out,
        input,
        most,
        seconds,
    }
}

/// Prints a case and holds it to its rows: beyond the input under the rows it fills (MiB), and the
/// whole, input in, under §8's sum.
fn hold(case: &str, m: &Measured, rows: &[(&str, f64)]) {
    let cap: f64 = rows.iter().map(|r| r.1).sum();
    let names: Vec<&str> = rows.iter().map(|r| r.0).collect();
    let beyond = m.beyond() as f64 / MIB;
    let whole = m.most as f64 / MIB;
    println!(
        "{case}: {:?}, {:.1} s; input {} bytes; PDF {} bytes, report {} bytes; most asked {} bytes \
         ({whole:.1} MiB, {:.3} of {SUM}); beyond the input {:.1} MiB against {names:?} {cap} MiB: {:.3}",
        m.out.outcome,
        m.seconds,
        m.input,
        m.out.pdf.as_ref().map_or(0, Vec::len),
        m.out.report.len(),
        m.most,
        whole / SUM,
        beyond,
        beyond / cap,
    );
    if let Some(r) = &m.out.refusal {
        println!("  refused: {:?} page {:?}: {}", r.code, r.page, r.detail);
    }
    assert!(
        beyond <= cap,
        "{case}: {beyond:.1} MiB over {names:?} {cap} MiB"
    );
    assert!(
        m.input as f64 / MIB <= INPUT,
        "{case}: the input over its row"
    );
    assert!(whole <= SUM, "{case}: {whole:.1} MiB over §8's sum");
}

/// The `found` of every font entry the report gives for `name` (`"embedded"`, `"none"`, ...), in order.
fn found_of(report: &str, name: &str) -> Vec<String> {
    let key = format!("\"emf_name\":\"{name}\",");
    report
        .match_indices(&key)
        .filter_map(|(at, _)| {
            let rest = &report[at..];
            let f = rest.find("\"found\":")? + "\"found\":".len();
            let end = rest[f..].find(',')?;
            Some(rest[f..f + end].trim_matches('"').to_owned())
        })
        .collect()
}

/// The number after `"key":` at its first place in `report`.
fn number_of(report: &str, key: &str) -> Option<u64> {
    let key = format!("\"{key}\":");
    let at = report.find(&key)? + key.len();
    let digits: String = report[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// 34720 pages of noise, all different: the bands of each begin with another one (`pdf_memory`'s).
fn noise_file(pages: usize, w: u32, h: u32) -> Vec<u8> {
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

/// A PDF of 1 GB through the whole program: 27 pages of 4000 x 5000 noise (`pdf_memory`'s first
/// case, there the writer alone). Rows: [pdf], [pixels], [working], [objects], [report].
#[test]
#[ignore = "takes minutes and some GB in release"]
fn a_1_gb_pdf_through_convert_asks_within_the_sum() {
    let _one = ONE.lock();
    let m = run("1gb", noise_file(27, 4000, 5000));
    assert_eq!(m.out.outcome, Outcome::Converted);
    assert!(m.out.pdf.as_ref().unwrap().len() > 1_000_000_000);
    hold(
        "1 GB PDF, 27 pages of 4000 x 5000 noise",
        &m,
        &[
            ("pdf", PDF),
            ("pixels", PIXELS),
            ("working", WORKING),
            ("objects", OBJECTS),
            ("report", REPORT),
        ],
    );
}

/// A 100 x 100 vector page of `emf`.
fn vector_page(emf: &Emf) -> PageSpec {
    let mut p = PageSpec::new(34719, 100, 100, 0);
    p.strip = strip(&emf.bytes());
    p
}

/// The report at its cap: three empty vector pages whose tag 37679 is `n` control characters each,
/// 6 bytes each in the JSON, 254.9 MiB of `modi_text` in all. Rows: [report],
/// one page's [working] (the tag's text held while the page is read), [pdf], [objects]. Run
/// 2026-12-12 after the page was written straight into the report's buffer: 268,477,382 bytes
/// beyond the input, the buffer's 256 MiB and 41,926 bytes of the rest (382.9 MiB before). Held to
/// its own row: beyond the input at most 256 MiB and [`REST`] for the rest of the program, the three
/// texts kept whole (none cut), so the report's buffer is the one filled.
#[test]
#[ignore = "takes a minute and 1 GB in release"]
fn the_report_at_its_cap_asks_within_its_row() {
    let _one = ONE.lock();
    // 3 × 6n is 254.9 MiB, under 256 with the frame and the cut's room: all three are kept.
    let n = 14_850_000;
    let text: String = std::iter::repeat_n('\u{1}', n).collect();
    let value = text_value(&text);
    drop(text);
    let pages: Vec<PageSpec> = (0..3)
        .map(|_| vector_page(&Emf::new()).add(Entry::bytes(37679, 7, &value)))
        .collect();
    drop(value);
    let m = run("report", build_tiff(&pages).bytes);
    assert_eq!(m.out.outcome, Outcome::Converted);
    let report = String::from_utf8_lossy(&m.out.report);
    assert!(
        report.contains("\"modi_text_cut\":[]"),
        "no text cut: {}",
        &report[..report.len().min(400)]
    );
    assert_eq!(
        report.matches("\"modi_text\":\"\\u0001\\u0001").count(),
        3,
        "the three texts kept"
    );
    assert!(
        m.out.report.len() > 267_000_000,
        "the report near its cap: {} bytes",
        m.out.report.len()
    );
    drop(report);
    let beyond = m.beyond() as f64 / MIB;
    assert!(
        beyond <= REPORT + REST,
        "report: {beyond:.3} MiB beyond the input, over its own row {REPORT} and {REST} of the rest"
    );
    hold(
        "report: 3 pages of 37679 of 14,850,000 control characters",
        &m,
        &[
            ("report", REPORT),
            ("working", WORKING),
            ("pdf", PDF),
            ("objects", OBJECTS),
        ],
    );
}

/// A bilevel page of 1000 x 1000 whose 37679 is `w` one-letter words on one line and whose 37681
/// (the printer driver's version, whose word count is a u32: the OCR version's tail holds W in a
/// u16) puts them all in one box. Returns the file and 37681's inflated bytes.
fn layer_file(w: usize) -> (Vec<u8>, usize) {
    let text = vec!["a"; w].join(" ") + "\r\n";
    let mut body = Body::new(&text);
    body.version = VERSION_PRINTER;
    body.word_boxes = vec![[10, 10, 50, 30]; w];
    body.line_boxes = vec![[10, 10, 50, 30]];
    body.zone_boxes = vec![[10, 10, 50, 30]];
    let inflated = body.bytes().len();
    let img = Img::random(&mut Rng::new(7), 1000, 1000, 1, 4);
    let mut spec = PageSpec::new(4, 1000, 1000, 0);
    spec.strip = g4::encode(&img).0;
    let spec = spec
        .add(Entry::bytes(37679, 7, &text_value(&text)))
        .add(Entry::bytes(37681, 7, &body.tag()));
    (build_tiff(&[spec]).bytes, inflated)
}

/// Runs a layer page of `w` words; prints and returns it with its `text_layer`.
fn layer_case(case: &str, w: usize) -> (Measured, String) {
    let (file, inflated) = layer_file(w);
    let m = run(case, file);
    assert_eq!(m.out.outcome, Outcome::Converted);
    let report = String::from_utf8_lossy(&m.out.report);
    let layer = report
        .find("\"text_layer\":\"")
        .map(|at| &report[at + 14..])
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("")
        .to_owned();
    println!(
        "  {w} words, 37681 inflated {inflated} bytes: text_layer {layer}, words_skipped {:?}",
        number_of(&report, "words_skipped")
    );
    drop(report);
    (m, layer)
}

/// The text layer against its case's 428 MiB (§8; rows: that case of [working], [pixels] (the page's
/// own), [pdf], [objects], [report] (its `modi_text`)), on one bilevel page of one-letter words in one
/// box, three ways:
/// - 37681 near its 16 MiB (1,525,124 words, 11 bytes a word in the printer's version): read whole,
///   then dropped (`work`) at the page's 64 MiB of content, since a word's content is at least 460
///   bytes (the reading's peak);
/// - 145,800 words, under the 64 MiB (picture 240, fill 160, 460 a word: 145,887 fit): drawn, every
///   word kept (the drawing's peak, the kept words at their most);
/// - 146,000 words: dropped (`work`), the content's cap between them.
///
/// Each held beyond the input under the case's 428 alone. 8,388,608 words cannot be reached: 16 MiB
/// of 37681 holds about 1,525,000, so the case's 256 MiB of words is a bound from above.
///
/// `scripts/cargo.sh test --release --test convert_memory -- --ignored --nocapture --test-threads 1 a_text_layer`
#[test]
#[ignore = "takes a minute and 1 GB in release"]
fn a_text_layer_near_its_caps_asks_within_its_case() {
    let _one = ONE.lock();
    // Bytes of 37681 a word, from two small bodies.
    let (small, large) = (layer_file(1000).1, layer_file(2000).1);
    let per = (large - small) / 1000;
    let full = (16 * 1024 * 1024 - small) / per + 1000 - 64;
    let cases = [
        ("layer-full", full, "dropped: work"),
        ("layer-drawn", 145_800, "drawn"),
        ("layer-past", 146_000, "dropped: work"),
    ];
    for (case, w, want) in cases {
        let (m, layer) = layer_case(case, w);
        assert_eq!(layer, want, "{case}: {w} words");
        hold(
            &format!("text layer, {case}: {w} one-letter words"),
            &m,
            &[
                ("working: text layer", TEXT_LAYER),
                ("pixels", PIXELS),
                ("pdf", PDF),
                ("objects", OBJECTS),
                ("report", REPORT),
            ],
        );
        let beyond = m.beyond() as f64 / MIB;
        assert!(
            beyond <= TEXT_LAYER,
            "{case}: {beyond:.1} MiB beyond the input, over the case's {TEXT_LAYER}"
        );
    }
}

fn be16(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_be_bytes([b[at], b[at + 1]]))
}

fn be32(b: &[u8], at: usize) -> usize {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

type Tables = BTreeMap<[u8; 4], Vec<u8>>;

/// The tables of a plain font (`font_caps`'s).
fn tables(font: &[u8]) -> Tables {
    (0..be16(font, 4))
        .map(|i| 12 + 16 * i)
        .map(|e| {
            let (at, len) = (be32(font, e + 8), be32(font, e + 12));
            (
                font[e..e + 4].try_into().unwrap(),
                font[at..at + len].to_vec(),
            )
        })
        .collect()
}

/// A plain font of `tables` (`font_caps`'s).
fn font_of(tables: &Tables) -> Vec<u8> {
    face_at(tables, 0)
}

/// A face of `tables`, its offsets counted from `base` in the file (`font_proof`'s `face`).
fn face_at(tables: &Tables, base: usize) -> Vec<u8> {
    let n = tables.len() as u16;
    let e = n.ilog2() as u16;
    let mut out = 0x0001_0000u32.to_be_bytes().to_vec();
    for v in [n, 16 << e, e, 16 * n - (16 << e)] {
        out.extend(v.to_be_bytes());
    }
    let mut at = base + 12 + 16 * tables.len();
    for (tag, data) in tables {
        out.extend(tag);
        for v in [0, at as u32, data.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for data in tables.values() {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

/// A font of `n` empty glyphs named `name` (`font_caps`'s `font`, every glyph empty).
fn empty_font(n: u16, name: &str) -> Vec<u8> {
    let mut t = tables(&ttf(1, 0, 1000, name));
    t.insert(*b"glyf", Vec::new());
    t.insert(*b"loca", vec![0u8; 4 * (usize::from(n) + 1)]);
    t.get_mut(b"maxp").unwrap()[4..6].copy_from_slice(&n.to_be_bytes());
    t.get_mut(b"hhea").unwrap()[34..36].copy_from_slice(&n.to_be_bytes());
    t.insert(*b"hmtx", [1, 244, 0, 0].repeat(usize::from(n)));
    font_of(&t)
}

const SELECT: u32 = 37;
const DELETE: u32 = 40;
const GLYPH_INDEX: u32 = 0x10;

/// The [objects] row and the document's fonts: `fonts` embedded faces (tag 37680) of 65,535 empty
/// glyphs, each glyph drawn once by index (advance 0, so every place is in range), 15 faces a page (the page's 1,000,000 units). At 256 bytes
/// a distinct glyph the 512 MiB of objects is passed at the 33rd face: `too-large`. The tag's stream
/// inflates to near its 64 MiB (the before-the-first-page case). Rows: [objects], [fonts], [pdf],
/// [working], [report].
#[test]
#[ignore = "takes minutes and some GB in release"]
fn faces_of_65_535_glyphs_each_drawn_once_are_too_large_within_the_sum() {
    let _one = ONE.lock();
    let fonts = 100;
    let names: Vec<String> = (0..fonts).map(|i| format!("Empty {i:03}")).collect();
    let items: Vec<(&str, Vec<u8>)> = names
        .iter()
        .map(|name| (name.as_str(), enc::font::masked(&empty_font(65_535, name))))
        .collect();
    let data = enc::font::inflated(&items);
    drop(items);
    println!("  font stream inflated: {} bytes", data.len());
    let tag = enc::font::tag(&data);
    drop(data);
    let all: Vec<u16> = (1..=65_534).collect();
    let dx = vec![0i32; all.len()];
    let pages: Vec<PageSpec> = names
        .chunks(15)
        .enumerate()
        .map(|(i, chunk)| {
            let mut emf = Emf::new();
            for name in chunk {
                emf = emf
                    .with(font(1, name))
                    .with(word(SELECT, 1))
                    .with(text_out(&all, Some(&dx), GLYPH_INDEX))
                    .with(word(SELECT, 0x8000_000D))
                    .with(word(DELETE, 1));
            }
            let page = vector_page(&emf);
            if i == 0 {
                page.add(Entry::bytes(37680, 7, &tag))
            } else {
                page
            }
        })
        .collect();
    let m = run("objects", build_tiff(&pages).bytes);
    hold(
        "objects: 100 embedded faces of 65,535 empty glyphs, each drawn once",
        &m,
        &[
            ("objects", OBJECTS),
            ("fonts", FONTS),
            ("pdf", PDF),
            ("working", WORKING),
            ("report", REPORT),
        ],
    );
    assert_eq!(m.out.outcome, Outcome::Refused, "too-large at the objects");
    let r = m.out.refusal.as_ref().expect("a refusal");
    assert_eq!(r.code.as_str(), "too-large");
    assert_eq!(r.page, Some(3), "page 3: {}", r.detail);
    assert!(
        r.detail.starts_with("pdf object bytes"),
        "the objects filled: {}",
        r.detail
    );
}

/// Before the first page alone: the same tag 37680 on a file of one empty vector page, nothing drawn
/// (the tag's 14 and its stream inflated, 64: 78 MiB; the faces are not loaded). Rows: the
/// before-the-first-page case, [pdf], [objects], [report].
#[test]
#[ignore = "takes a minute in release"]
fn the_fonts_tag_before_the_first_page_asks_within_its_case() {
    let _one = ONE.lock();
    let names: Vec<String> = (0..120).map(|i| format!("Empty {i:03}")).collect();
    let items: Vec<(&str, Vec<u8>)> = names
        .iter()
        .map(|name| (name.as_str(), enc::font::masked(&empty_font(65_535, name))))
        .collect();
    let data = enc::font::inflated(&items);
    drop(items);
    println!("  font stream inflated: {} bytes", data.len());
    let tag = enc::font::tag(&data);
    drop(data);
    let page = vector_page(&Emf::new()).add(Entry::bytes(37680, 7, &tag));
    let m = run("tag", build_tiff(&[page]).bytes);
    assert_eq!(m.out.outcome, Outcome::Converted);
    hold(
        "before the first page: 120 faces' tag, nothing drawn",
        &m,
        &[
            ("working: before the first page", BEFORE_FIRST_PAGE),
            ("pdf", PDF),
            ("objects", OBJECTS),
            ("report", REPORT),
        ],
    );
}

/// 20,000,000 text records of no unit (§10.1): 10 vector pages of 1,999,990 each, which add no
/// entry to the report. Rows: one page's [working] (its EMF held), [pdf], [objects], [report].
#[test]
#[ignore = "takes minutes in release"]
fn twenty_million_text_records_of_no_unit_make_a_small_report() {
    let _one = ONE.lock();
    let record = text_out(&[], None, 0);
    let mut emf = Emf::new();
    emf.recs = vec![record; 1_999_990];
    let page = vector_page(&emf);
    drop(emf);
    let pages: Vec<PageSpec> = (0..10)
        .map(|_| PageSpec {
            entries: page.entries.clone(),
            strip: page.strip.clone(),
        })
        .collect();
    drop(page);
    let m = run("records", build_tiff(&pages).bytes);
    hold(
        "20,000,000 text records of no unit",
        &m,
        &[
            ("working", WORKING),
            ("pdf", PDF),
            ("objects", OBJECTS),
            ("report", REPORT),
        ],
    );
    assert!(m.out.report.len() < 1_048_576, "a small report");
}

// ------------------------------------------------ the fonts found by the search (§3b, §8 [fonts])

/// A `name` table of these (name ID, text) records, Windows Unicode, US English.
fn name_table(names: &[(u16, &str)]) -> Vec<u8> {
    let n = names.len() as u16;
    let mut head = Vec::new();
    for v in [0u16, n, 6 + 12 * n] {
        head.extend(v.to_be_bytes());
    }
    let mut text = Vec::new();
    for &(id, s) in names {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for v in [3u16, 1, 0x409, id, units.len() as u16, text.len() as u16] {
            head.extend(v.to_be_bytes());
        }
        text.extend(units);
    }
    head.extend(text);
    head
}

/// The tables of a font of `n` empty glyphs whose family and full name are `name`.
fn named_tables(n: u16, name: &str) -> Tables {
    let mut t = tables(&empty_font(n, name));
    t.insert(*b"name", name_table(&[(1, name), (4, name)]));
    t
}

/// A collection of the faces, in their order (`font_proof`'s `ttc`).
fn ttc(faces: &[Tables]) -> Vec<u8> {
    let mut out = b"ttcf".to_vec();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend((faces.len() as u32).to_be_bytes());
    let mut bodies = Vec::new();
    let mut at = 12 + 4 * faces.len();
    for t in faces {
        out.extend((at as u32).to_be_bytes());
        let body = face_at(t, at);
        at += body.len();
        bodies.push(body);
    }
    for body in bodies {
        out.extend(body);
    }
    out
}

/// A directory of its own for a case's fonts, made empty.
fn font_dir(case: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "convert-memory-{}-{case}-fonts",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("font directory made");
    dir
}

/// A vector page that asks for each of `names` by a run of "Ag" (a face each, nothing embedded).
fn asking_page(names: &[String]) -> PageSpec {
    let mut emf = Emf::new();
    for name in names {
        emf = emf
            .with(font(1, name))
            .with(word(SELECT, 1))
            .with(text_out(&[0x41, 0x67], None, 0))
            .with(word(SELECT, 0x8000_000D))
            .with(word(DELETE, 1));
    }
    vector_page(&emf)
}

/// [fonts] beyond the document's faces: a `--font-dir` whose index fills near its 64 MiB of names
/// (217 collections of 256 faces, each three names of 128 characters, never asked for), and 160
/// faces of 65,535 empty glyphs asked for by name, 15 a page, which the search loads until its
/// 192 MiB of faces held is spent (the rest are missing, their letters in a substitute). Rows:
/// [fonts], [working], [pdf], [objects], [report].
///
/// `scripts/cargo.sh test --release --test convert_memory -- --ignored --nocapture --test-threads 1 fonts_found`
#[test]
#[ignore = "takes minutes and some GB in release"]
fn fonts_found_by_the_search_at_their_caps_ask_within_the_sum() {
    let _one = ONE.lock();
    let dir = font_dir("found");
    let asked: Vec<String> = (0..160).map(|i| format!("Search {i:03}")).collect();
    for (i, name) in asked.iter().enumerate() {
        let file = face_at(&named_tables(65_535, name), 0);
        std::fs::write(dir.join(format!("f{i:03}.ttf")), file).expect("font written");
    }
    let long = |i: usize, k: char| -> String {
        let head = format!("{k}{i:06}");
        let pad = 128 - head.len();
        head + &"x".repeat(pad)
    };
    for c in 0..217 {
        let faces: Vec<Tables> = (0..256)
            .map(|f| {
                let i = c * 256 + f;
                let mut t = tables(&ttf(1, 0, 1000, "N"));
                let (a, b, d) = (long(i, 'a'), long(i, 'b'), long(i, 'c'));
                t.insert(*b"name", name_table(&[(1, &a), (16, &b), (4, &d)]));
                t
            })
            .collect();
        std::fs::write(dir.join(format!("n{c:03}.ttc")), ttc(&faces)).expect("collection written");
    }
    let pages: Vec<PageSpec> = asked.chunks(15).map(asking_page).collect();
    let m = run_with(
        "found",
        build_tiff(&pages).bytes,
        searching(vec![dir.clone()]),
    );
    std::fs::remove_dir_all(&dir).expect("font directory removed");
    let report = String::from_utf8_lossy(&m.out.report);
    let search = report
        .find("\"font_search\"")
        .map_or("", |at| &report[at..(at + 48).min(report.len())]);
    println!(
        "  {search}; faces from the font directory {}, in a substitute {}, missing {}",
        report.matches("\"found\":\"font-dir\"").count(),
        report.matches("\"found\":\"substitute\"").count(),
        report.matches("\"found\":null").count()
    );
    // 160 faces asked; the search loads until its 192 MiB held is spent (95 measured, each charged
    // its file and its glyphs), the rest in a substitute; the index cut at its 64 MiB of names.
    let loaded = report.matches("\"found\":\"font-dir\"").count();
    let substitute = report.matches("\"found\":\"substitute\"").count();
    assert!(report.contains("\"cut\":true"), "the index cut: {search}");
    assert!(
        (85..=105).contains(&loaded),
        "faces loaded to the search's 192 MiB: {loaded}"
    );
    assert_eq!(
        loaded + substitute,
        160,
        "every face asked, loaded or substituted"
    );
    hold(
        "fonts found: 160 faces of 65,535 glyphs asked, an index of 55,552 faces",
        &m,
        &[
            ("fonts", FONTS),
            ("working", WORKING),
            ("pdf", PDF),
            ("objects", OBJECTS),
            ("report", REPORT),
        ],
    );
}

/// A font directory 9 deep (§10.1): a face 8 deep is found, one 9 deep is not (the walk is cut), and
/// the page asks for both. Rows: [fonts], [working], [pdf], [objects], [report].
///
/// `scripts/cargo.sh test --release --test convert_memory -- --ignored --nocapture --test-threads 1 a_font_directory`
#[test]
#[ignore = "run with the others by hand"]
fn a_font_directory_9_deep_asks_within_the_sum() {
    let _one = ONE.lock();
    let dir = font_dir("deep");
    let names = ["Deep Eight".to_owned(), "Deep Nine".to_owned()];
    for (deep, name) in [(8, &names[0]), (9, &names[1])] {
        let mut at = dir.clone();
        for d in 1..=deep {
            at.push(d.to_string());
        }
        std::fs::create_dir_all(&at).expect("directories made");
        std::fs::write(at.join("f.ttf"), face_at(&named_tables(16, name), 0))
            .expect("font written");
    }
    let m = run_with(
        "deep",
        build_tiff(&[asking_page(&names)]).bytes,
        searching(vec![dir.clone()]),
    );
    std::fs::remove_dir_all(&dir).expect("font directory removed");
    let report = String::from_utf8_lossy(&m.out.report);
    assert!(report.contains("\"cut\":true"), "the walk is cut");
    assert_eq!(
        found_of(&report, "Deep Eight"),
        ["font-dir"],
        "8 deep found"
    );
    assert_ne!(
        found_of(&report, "Deep Nine"),
        ["font-dir"],
        "9 deep not found"
    );
    hold(
        "a font directory 9 deep",
        &m,
        &[
            ("fonts", FONTS),
            ("working", WORKING),
            ("pdf", PDF),
            ("objects", OBJECTS),
            ("report", REPORT),
        ],
    );
}

/// A composite glyph `levels` deep in a document's face (glyph 1 a composite of glyph 2, and so on,
/// the last a square), drawn by index (§10.1): 8 deep is drawn, 9 deep fails check 1 and the face is
/// missing. Rows: [fonts], [working], [pdf], [objects], [report].
///
/// `scripts/cargo.sh test --release --test convert_memory -- --ignored --nocapture --test-threads 1 a_composite`
#[test]
#[ignore = "run with the others by hand"]
fn a_composite_9_deep_asks_within_the_sum() {
    let _one = ONE.lock();
    let composite = |c: u16| -> Vec<u8> {
        let mut g = Vec::new();
        for v in [0xFFFFu16, 0, 0, 500, 500, 0x0002, c, 0] {
            g.extend(v.to_be_bytes());
        }
        g
    };
    let tower = |levels: u16, name: &str| -> Vec<u8> {
        let mut t = tables(&ttf(1, 0, 1000, name));
        let square = t[b"glyf"].clone();
        let mut glyphs = vec![square.clone()];
        glyphs.extend((1..=levels).map(|k| composite(k + 1)));
        glyphs.push(square);
        let n = glyphs.len() as u16;
        let (mut glyf, mut loca) = (Vec::new(), vec![0u8; 4]);
        for g in &glyphs {
            glyf.extend(g);
            loca.extend((glyf.len() as u32).to_be_bytes());
        }
        t.insert(*b"glyf", glyf);
        t.insert(*b"loca", loca);
        t.get_mut(b"maxp").unwrap()[4..6].copy_from_slice(&n.to_be_bytes());
        t.get_mut(b"hhea").unwrap()[34..36].copy_from_slice(&n.to_be_bytes());
        t.insert(*b"hmtx", [1, 244, 0, 0].repeat(glyphs.len()));
        font_of(&t)
    };
    let names = ["Tower Eight", "Tower Nine"];
    let items: Vec<(&str, Vec<u8>)> = [(8, names[0]), (9, names[1])]
        .into_iter()
        .map(|(levels, name)| (name, enc::font::masked(&tower(levels, name))))
        .collect();
    let tag = enc::font::tag(&enc::font::inflated(&items));
    let mut emf = Emf::new();
    for name in names {
        emf = emf
            .with(font(1, name))
            .with(word(SELECT, 1))
            .with(text_out(&[1], Some(&[0]), GLYPH_INDEX))
            .with(word(SELECT, 0x8000_000D))
            .with(word(DELETE, 1));
    }
    let page = vector_page(&emf).add(Entry::bytes(37680, 7, &tag));
    let m = run("composite", build_tiff(&[page]).bytes);
    assert_eq!(m.out.outcome, Outcome::Converted);
    let report = String::from_utf8_lossy(&m.out.report);
    println!(
        "  Tower Eight {:?}, Tower Nine {:?}; missing glyphs {:?}",
        found_of(&report, names[0]),
        found_of(&report, names[1]),
        number_of(&report, "missing_glyphs")
    );
    assert_eq!(found_of(&report, names[0]), ["embedded"], "8 deep drawn");
    assert_eq!(
        found_of(&report, names[1]),
        ["substitute"],
        "9 deep in a substitute"
    );
    hold(
        "a composite 9 deep",
        &m,
        &[
            ("fonts", FONTS),
            ("working", WORKING),
            ("pdf", PDF),
            ("objects", OBJECTS),
            ("report", REPORT),
        ],
    );
}

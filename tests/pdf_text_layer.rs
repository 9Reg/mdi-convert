//! The text layer in the PDF: made-up layers (tags 37679 and 37681 of `tests/enc/textlayer.rs`)
//! through `Writer::add_picture_page`, the PDF read back by the tests' own reader, run by run. No
//! real data: every text and box is invented.

mod common;
mod enc;
#[path = "common/pdf.rs"]
mod reader;
#[path = "common/runs.rs"]
mod runs;

use std::time::{Duration, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::textlayer::{Body, text_value, union};
use enc::{Img, Rng, g4};
use mdi_convert::container::Document;
use mdi_convert::date::Moment;
use mdi_convert::font::Faces;
use mdi_convert::limits;
use mdi_convert::marks::{Fault as MarkFault, Mark, Rect as MarkRect, Stroke, Tool};
use mdi_convert::pdf::{Budget, Content, Info, LayerState, Object, Outcome, PageFacts, Writer};
use mdi_convert::raster::Decoder;
use mdi_convert::textlayer::{Fault, Reader};
use reader::{Pdf, inflate};
use runs::{Event, Word, events, runs, words};

fn info() -> Info<'static> {
    Info {
        created: None,
        // 2026-11-25 09:08:07 UTC.
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    }
}

/// A bilevel G4 page of `w` x `h` pixels at `dpi` (across, down), invented, with the tags of a
/// text layer.
fn page_at(w: usize, h: usize, dpi: [u32; 2], text: &str, body: &Body) -> PageSpec {
    bare(w, h)
        .dpi(dpi[0], dpi[1])
        .add(Entry::bytes(37679, 7, &text_value(text)))
        .add(Entry::bytes(37681, 7, &body.tag()))
}

/// [`page_at`] 300 dpi.
fn page(w: usize, h: usize, text: &str, body: &Body) -> PageSpec {
    page_at(w, h, [300, 300], text, body)
}

/// A page with no layer tags, at 300 dpi.
fn bare(w: usize, h: usize) -> PageSpec {
    let img = Img::random(&mut Rng::new(7), w, h, 1, 4);
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&img).0;
    page
}

/// One PDF of pages, each with its marks, through `add_picture_page` (the reader's layer) on a
/// writer of `budget`, and each page's facts.
fn write(pages: &[(PageSpec, Vec<Mark>)], budget: Budget) -> (Vec<u8>, Vec<PageFacts>) {
    let specs: Vec<PageSpec> = pages.iter().map(|(p, _)| p.clone()).collect();
    let file = build_tiff(&specs).bytes;
    let doc = Document::parse(&file).expect("a file");
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let mut texts = Reader::new();
    let mut writer = Writer::new(&info(), budget).unwrap();
    let mut all = vec![];
    for (page, (_, marks)) in doc.pages.iter().zip(pages) {
        let (w, facts, _) = writer
            .add_picture_page(
                page,
                &mut decoder,
                &mut faces,
                |_| (),
                || texts.read_page(page).layer,
                || marks,
            )
            .unwrap();
        writer = w;
        all.push(facts);
    }
    (writer.finish().unwrap(), all)
}

/// [`write`] with no marks, on a new budget.
fn layered(pages: &[PageSpec]) -> (Vec<u8>, Vec<PageFacts>) {
    let pages: Vec<(PageSpec, Vec<Mark>)> = pages.iter().map(|p| (p.clone(), vec![])).collect();
    write(&pages, Budget::new())
}

fn content(pdf: &Pdf, n: usize) -> Vec<u8> {
    let page = pdf.pages()[n];
    inflate(&pdf.content_of(page).stream)
}

/// Points a pixel at 300 dpi.
const K: f64 = 72.0 / 300.0;

/// The page's box of a word's pixel box `b` (inclusive x0, y0, x1, y1: the span
/// [x0, x1 + 1) x [y0, y1 + 1)) through the matrix `m` (m11, m12, m21, m22, dx, dy), in points at
/// `k` points a pixel (across, down).
fn expect(m: [f32; 6], b: [i64; 4], k: [f64; 2]) -> [f64; 4] {
    let m = m.map(f64::from);
    let (xs, ys) = ([b[0], b[2] + 1], [b[1], b[3] + 1]);
    let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for x in xs {
        for y in ys {
            let (x, y) = (x as f64, y as f64);
            let (px, py) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
            out = [
                out[0].min(px),
                out[1].min(py),
                out[2].max(px),
                out[3].max(py),
            ];
        }
    }
    [out[0] * k[0], out[1] * k[1], out[2] * k[0], out[3] * k[1]]
}

/// The words of page `n` read back (`runs::words`) on a page `height` points tall, each one's runs
/// one after the other.
fn read_back(bytes: &[u8], n: usize, height: f64) -> Vec<Word> {
    let pdf = Pdf::parse(bytes.to_vec());
    let got = words(&runs(&content(&pdf, n)), height);
    for (i, w) in got.iter().enumerate() {
        assert!(w.joined, "word {i}: each run where the last ended");
    }
    got
}

fn same(got: &[Word], want: &[[f64; 4]]) {
    assert_eq!(got.len(), want.len(), "words drawn");
    for (g, w) in got.iter().zip(want) {
        for (a, b) in g.bbox.iter().zip(w) {
            assert!((a - b).abs() < 1e-3, "{:?} is not {w:?}", g.bbox);
        }
    }
}

const TEXT: &str = "ab cd\r\nef gh ij\nkl\n";

/// The page's two resolutions: 300 x 300, and 200 across by 400 down (each axis its own points a
/// pixel).
const DPIS: [[u32; 2]; 2] = [[300, 300], [200, 400]];

fn points_a_pixel(dpi: [u32; 2]) -> [f64; 2] {
    [72.0 / f64::from(dpi[0]), 72.0 / f64::from(dpi[1])]
}

#[test]
fn each_word_reads_back_at_its_box() {
    let body = Body::new(TEXT);
    for dpi in DPIS {
        let k = points_a_pixel(dpi);
        let (bytes, facts) = layered(&[page_at(600, 400, dpi, TEXT, &body)]);
        let fact = facts[0].text_layer;
        assert_eq!(
            (
                fact.state,
                fact.words_drawn,
                fact.words_moved,
                fact.words_skipped
            ),
            (LayerState::Drawn, 6, 0, 0)
        );
        let got = read_back(&bytes, 0, 400.0 * k[1]);
        let want: Vec<[f64; 4]> = body
            .word_boxes
            .iter()
            .map(|b| expect(body.matrix, *b, k))
            .collect();
        // The first word's box is 10..51 across and 10..31 down: at 300 dpi 2.4..12.24 points
        // across, at 200 x 400 3.6..18.36 across and 1.8..5.58 down.
        let first = if dpi == [300, 300] {
            [2.4, 2.4, 12.24, 7.44]
        } else {
            [3.6, 1.8, 18.36, 5.58]
        };
        assert!(
            want[0].iter().zip(first).all(|(a, b)| (a - b).abs() < 1e-9),
            "{dpi:?}"
        );
        same(&got, &want);
    }
}

#[test]
fn turned_pages_read_back_at_their_boxes() {
    // (m11, m12, m21, m22, dx, dy) on a page of 600 x 400, wider than high, so a quarter turn's
    // shift is the page's other side and the words sit near the far edges: the three turns, and
    // none shifted.
    let turns: [[f32; 6]; 4] = [
        [0.0, 1.0, -1.0, 0.0, 600.0, 0.0],
        [-1.0, 0.0, 0.0, -1.0, 600.0, 400.0],
        [0.0, -1.0, 1.0, 0.0, 0.0, 400.0],
        [1.0, 0.0, 0.0, 1.0, 20.0, -5.0],
    ];
    for dpi in DPIS {
        let k = points_a_pixel(dpi);
        for m in turns {
            let mut body = Body::new(TEXT);
            body.matrix = m;
            let (bytes, facts) = layered(&[page_at(600, 400, dpi, TEXT, &body)]);
            let fact = facts[0].text_layer;
            assert_eq!(
                (fact.state, fact.words_drawn),
                (LayerState::Drawn, 6),
                "{m:?} at {dpi:?}"
            );
            let got = read_back(&bytes, 0, 400.0 * k[1]);
            let want: Vec<[f64; 4]> = body.word_boxes.iter().map(|b| expect(m, *b, k)).collect();
            same(&got, &want);
        }
    }
}

#[test]
fn a_word_of_control_characters_only_is_skipped() {
    // Words: ab, two control characters, cd, ef.
    let text = "ab \u{1}\u{2} cd\r\nef\n";
    let body = Body::new(text);
    let (bytes, facts) = layered(&[page(600, 400, text, &body)]);
    let fact = facts[0].text_layer;
    assert_eq!(
        (
            fact.state,
            fact.words_drawn,
            fact.words_moved,
            fact.words_skipped
        ),
        (LayerState::Drawn, 3, 0, 1)
    );
    let got = read_back(&bytes, 0, 400.0 * K);
    let want: Vec<[f64; 4]> = [0, 2, 3]
        .iter()
        .map(|i| expect(body.matrix, body.word_boxes[*i], [K, K]))
        .collect();
    same(&got, &want);
}

#[test]
fn a_word_of_height_0_is_drawn_in_its_lines_box() {
    // The words: ab, cd, ef, gh; the second has a box of height 0, so it takes its line's.
    let text = "ab cd\r\nef gh\n";
    let mut body = Body::new(text);
    let b = body.word_boxes[1];
    body.word_boxes[1] = [b[0], b[1], b[2], b[1]];
    let (bytes, facts) = layered(&[page(600, 400, text, &body)]);
    let fact = facts[0].text_layer;
    assert_eq!(
        (
            fact.state,
            fact.words_drawn,
            fact.words_moved,
            fact.words_skipped
        ),
        (LayerState::Drawn, 4, 0, 0)
    );
    let got = read_back(&bytes, 0, 400.0 * K);
    let mut want: Vec<[f64; 4]> = body
        .word_boxes
        .iter()
        .map(|b| expect(body.matrix, *b, [K, K]))
        .collect();
    want[1] = expect(body.matrix, body.line_boxes[0], [K, K]);
    same(&got, &want);
}

/// `n` distinct characters from U+4E00 up, none of which the filter of spec 0001 §3d changes.
fn distinct(n: usize) -> impl Iterator<Item = char> {
    (0x4E00u32..)
        .filter_map(char::from_u32)
        .filter(|c| u32::from(*c) & 0xFFFE != 0xFFFE && *c != '\u{FEFF}')
        .take(n)
}

#[test]
fn a_word_in_several_runs_reads_back_whole_each_run_where_the_last_ended() {
    // 65 533 distinct characters: with the space after them, the first blank font's 65 534 glyphs,
    // in five runs of at most 16 383. Then an old character and a new one, which opens the second
    // blank font: three runs (first font, second, first again for the space).
    let many: String = distinct(65_533).collect();
    let old = many.chars().next().unwrap();
    let text = format!("\r{many}\n{old}a\n");
    let mut body = Body::new(&text);
    body.word_boxes[0] = [10, 10, 590, 30];
    body.line_boxes[0] = body.word_boxes[0];
    body.zone_boxes = vec![union(&body.line_boxes).unwrap()];
    let (bytes, facts) = layered(&[page(600, 400, &text, &body)]);
    let fact = facts[0].text_layer;
    assert_eq!((fact.state, fact.words_drawn), (LayerState::Drawn, 2));
    let got = read_back(&bytes, 0, 400.0 * K);
    let glyphs: Vec<Vec<usize>> = got
        .iter()
        .map(|w| w.runs.iter().map(|r| r.glyphs.len()).collect())
        .collect();
    assert_eq!(
        glyphs,
        [vec![16_383, 16_383, 16_383, 16_383, 2], vec![1, 1, 1]]
    );
    let fonts: Vec<&str> = got[1].runs.iter().map(|r| r.font.as_str()).collect();
    assert_ne!(fonts[0], fonts[1]);
    assert_eq!(fonts[0], fonts[2]);
    assert_eq!(got[0].runs[0].font, fonts[0]);
    let want: Vec<[f64; 4]> = body.word_boxes[..2]
        .iter()
        .map(|b| expect(body.matrix, *b, [K, K]))
        .collect();
    same(&got, &want);
}

/// A pen stroke of 2 pixels' width, black.
fn pen(points: &[[f64; 2]]) -> Mark {
    Mark::Stroke(Stroke {
        tool: Tool::Pen,
        colour: 0,
        width: 2,
        height: 2,
        points: points.to_vec(),
        bounds: MarkRect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    })
}

#[test]
fn the_layer_is_drawn_over_the_picture_and_under_the_marks() {
    let marks = vec![pen(&[[10.0, 50.0], [60.0, 70.0]])];
    let (bytes, facts) = write(
        &[(page(600, 400, TEXT, &Body::new(TEXT)), marks)],
        Budget::new(),
    );
    assert_eq!(facts[0].text_layer.words_drawn, 6);
    assert_eq!(facts[0].marks[0].outcome, Outcome::Drawn);
    let pdf = Pdf::parse(bytes);
    let order: Vec<&str> = events(&content(&pdf, 0))
        .iter()
        .map(|e| match e {
            Event::Image => "picture",
            Event::Text(_) => "word",
            Event::Paint(_) => "mark",
        })
        .collect();
    assert_eq!(
        order,
        [
            "picture", "word", "word", "word", "word", "word", "word", "mark"
        ]
    );
}

/// The content of a picture page's picture (12 numbers and its operator), of the layer's fill,
/// and of a word of `n` characters of one blank font (spec 0001 §8's estimate, as `src/pdf`).
const PICTURE: u64 = 12 * 20 + 100;
const FILL: u64 = 3 * 20 + 100;

fn word(n: u64) -> u64 {
    let glyphs = n + 1;
    let runs = glyphs.div_ceil(16_383);
    Content {
        numbers: 6 + 3 * runs + glyphs,
        glyphs,
        runs: runs + 1,
    }
    .bytes()
}

#[test]
fn the_marks_have_what_the_picture_and_the_layer_leave_of_the_page_content() {
    // One word as long as the page content holds with the picture and the fill, in a box 1 pixel
    // high (so its pen is under 1e6): what it leaves is less than a pen stroke costs.
    let max = limits::MAX_PAGE_CONTENT_BYTES;
    let mut n = (max - PICTURE - FILL) / 40;
    while PICTURE + word(n + 1) + FILL <= max {
        n += 1;
    }
    while PICTURE + word(n) + FILL > max {
        n -= 1;
    }
    let left = max - PICTURE - word(n) - FILL;
    assert!(left < 200, "{left}");
    let text: String = "a".repeat(n as usize);
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 2990, 10]];
    let long = page(3000, 100, &text, &body);
    let stroke = vec![pen(&[[10.0, 20.0], [60.0, 40.0]])];
    // Without the layer the stroke is drawn; with it, left out (`work`): the marks start from the
    // picture and the layer, not from the picture alone.
    let (_, facts) = write(
        &[(bare(3000, 100), stroke.clone()), (long, stroke)],
        Budget::new(),
    );
    assert_eq!(facts[0].marks[0].outcome, Outcome::Drawn);
    let fact = facts[1].text_layer;
    assert_eq!((fact.state, fact.words_drawn), (LayerState::Drawn, 1));
    assert!(
        matches!(
            facts[1].marks[0].outcome,
            Outcome::LeftOut {
                fault: MarkFault::Work,
                ..
            }
        ),
        "{:?}",
        facts[1].marks[0].outcome
    );
    // One character more and the picture, the word and the fill pass the page content (the layer
    // starts from the picture's content, not from 0): the layer is dropped, the stroke drawn.
    let text: String = "a".repeat(n as usize + 1);
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 2990, 10]];
    let stroke = vec![pen(&[[10.0, 20.0], [60.0, 40.0]])];
    let (_, facts) = write(&[(page(3000, 100, &text, &body), stroke)], Budget::new());
    let fact = facts[0].text_layer;
    assert!(
        matches!(fact.state, LayerState::Dropped(d) if d.fault == Fault::Work),
        "{:?}",
        fact.state
    );
    assert_eq!(fact.words_drawn, 0);
    assert_eq!(facts[0].marks[0].outcome, Outcome::Drawn);
}

/// 40 pages, each a word of 65 534 characters and the space after it (65 535 a page), as many of
/// them new as Unicode leaves: the window of each page starts where the last ended, round the list.
fn forty_pages() -> Vec<PageSpec> {
    let all: Vec<char> = (0x4E00u32..=0x10_FFFF)
        .filter_map(char::from_u32)
        .filter(|c| u32::from(*c) & 0xFFFE != 0xFFFE && *c != '\u{FEFF}')
        .collect();
    (0..40)
        .map(|i| {
            let word: String = (0..65_534)
                .map(|k| all[(i * 65_534 + k) % all.len()])
                .collect();
            let text = format!("\r{word}\n");
            let mut body = Body::new(&text);
            body.word_boxes[0] = [10, 10, 590, 30];
            body.line_boxes[0] = body.word_boxes[0];
            body.zone_boxes = vec![union(&body.line_boxes).unwrap()];
            page(600, 400, &text, &body)
        })
        .collect()
}

/// 5.2 s in release (2026-12-12), so ignored; run it with
/// `scripts/cargo.sh test --release --test pdf_text_layer -- --ignored forty_pages`.
#[test]
#[ignore = "5 s in release; run with --ignored forty_pages"]
fn forty_pages_of_65_535_characters_keep_their_layers_a_glyph_counts_once() {
    // Spec 0001 §10.1, "§8's rules": a distinct character counts once, and Unicode has 1 112 064,
    // so the 40 layers' glyphs hold at most 272 MiB of the 512 of objects. Counted at each drawing
    // (2 621 400 x 256 bytes, 640 MiB) the later layers would be dropped.
    let (_, facts) = layered(&forty_pages());
    for (i, f) in facts.iter().enumerate() {
        let fact = f.text_layer;
        assert_eq!(
            (fact.state, fact.words_drawn),
            (LayerState::Drawn, 1),
            "page {i}"
        );
    }
    // With 300 MiB of objects taken first (as by pictures beside the layer), the distinct glyphs
    // pass the 512: a layer is dropped (`work`), the pages are kept.
    let mut budget = Budget::new();
    budget
        .charge_objects(Object::Picture, 300 * 1024 * 1024 / 3_072)
        .unwrap();
    let pages: Vec<(PageSpec, Vec<Mark>)> =
        forty_pages().into_iter().map(|p| (p, vec![])).collect();
    let (_, facts) = write(&pages, budget);
    assert_eq!(facts.len(), 40);
    assert_eq!(facts[0].text_layer.state, LayerState::Drawn);
    let first = facts
        .iter()
        .position(
            |f| matches!(f.text_layer.state, LayerState::Dropped(d) if d.fault == Fault::Work),
        )
        .expect("a layer dropped: work");
    // 212 MiB left is 868 352 distinct glyphs: 13 pages of 65 535 new ones and part of the 14th.
    assert_eq!(first, 13);
}

#[test]
fn a_layer_past_the_pdfs_bytes_is_dropped_work_and_the_page_is_as_without_it() {
    // Room in the PDF for two pictures and a stroke, not for the blank font's file: the layer is
    // dropped (`work`), the page is kept as one with no layer, and the stroke goes on from the
    // picture's content.
    let mut budget = Budget::new();
    budget
        .charge_bytes(limits::MAX_PDF_BYTES - 300_000)
        .unwrap();
    let stroke = vec![pen(&[[10.0, 50.0], [60.0, 70.0]])];
    let (bytes, facts) = write(
        &[
            (page(600, 400, TEXT, &Body::new(TEXT)), stroke.clone()),
            (bare(600, 400), stroke),
        ],
        budget,
    );
    let fact = facts[0].text_layer;
    assert!(
        matches!(fact.state, LayerState::Dropped(d) if d.fault == Fault::Work),
        "{:?}",
        fact.state
    );
    assert_eq!(fact.state.to_string(), "dropped: work");
    assert_eq!(
        (fact.words_drawn, fact.words_moved, fact.words_skipped),
        (0, 0, 0)
    );
    assert_eq!(facts[1].text_layer.state, LayerState::NoText);
    assert_eq!(facts[0].marks[0].outcome, Outcome::Drawn);
    let pdf = Pdf::parse(bytes);
    assert_eq!(content(&pdf, 0), content(&pdf, 1));
}

/// A page whose layer is dropped is the page without one, and its facts say why.
fn dropped(tag: &str, text: &[u8], positions: &[u8], fault: Fault) {
    let spec = bare(600, 400)
        .add(Entry::bytes(37679, 7, text))
        .add(Entry::bytes(37681, 7, positions));
    let (bytes, facts) = layered(&[spec, bare(600, 400)]);
    let fact = facts[0].text_layer;
    assert_eq!(fact.state.to_string(), format!("dropped: {fault}"), "{tag}");
    assert!(
        matches!(fact.state, LayerState::Dropped(d) if d.fault == fault),
        "{tag}"
    );
    assert_eq!(
        (fact.words_drawn, fact.words_moved, fact.words_skipped),
        (0, 0, 0),
        "{tag}"
    );
    assert_eq!(facts[1].text_layer.state, LayerState::NoText);
    let pdf = Pdf::parse(bytes);
    assert_eq!(pdf.pages().len(), 2, "{tag}: the page is kept");
    assert_eq!(
        content(&pdf, 0),
        content(&pdf, 1),
        "{tag}: the page is as one with no layer"
    );
}

#[test]
fn a_fault_drops_the_layer_not_the_page() {
    let tv = text_value(TEXT);
    let good = Body::new(TEXT);
    let with = |f: &dyn Fn(&mut Body)| {
        let mut b = good.clone();
        f(&mut b);
        b.tag()
    };
    dropped("version", &tv, &with(&|b| b.version = 7), Fault::Version);
    dropped(
        "constant",
        &tv,
        &with(&|b| b.constants[0] = 65),
        Fault::Constant,
    );
    dropped("counts", &tv, &with(&|b| b.words += 1), Fault::Counts);
    dropped("tail", &tv, &with(&|b| b.end = vec![0; 3]), Fault::Tail);
    dropped(
        "matrix",
        &tv,
        &with(&|b| b.matrix = [0.5, 0.5, -0.5, 0.5, 0.0, 0.0]),
        Fault::Matrix,
    );
    // Every word's box a long way off the page: over 1 word in 10 outside.
    dropped(
        "outside",
        &tv,
        &with(&|b| b.matrix = [1.0, 0.0, 0.0, 1.0, 50_000.0, 0.0]),
        Fault::Outside,
    );
    dropped("head", &tv, &good.tag()[..10], Fault::Head);
    let mut cut = good.tag();
    let n = cut.len();
    cut[n - 3] ^= 0xFF;
    dropped("zlib", &tv, &cut, Fault::Zlib);
    // No CR in the text: lines but no zone.
    let flat = "ab cd\nef\n";
    dropped(
        "zones",
        &text_value(flat),
        &Body::new(flat).tag(),
        Fault::Zones,
    );
    let mut nul = tv.clone();
    nul[6] = 0;
    dropped("text-nul", &nul, &good.tag(), Fault::TextNul);
    let mut utf8 = tv.clone();
    utf8[6] = 0xFF;
    dropped("text-utf8", &utf8, &good.tag(), Fault::TextUtf8);
    dropped("text-head", &tv[..4], &good.tag(), Fault::TextHead);
}

/// FNV-1a of 64 bits.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The one-page PDF of `bare(600, 400)` as the writer of `origin/main` at 27684d4 (before the
/// layer was drawn) made it through `add_marked_page` with no mark, by [`fnv`], and its length.
/// That writer read neither text tag, so the same pages with the tags made the same PDF.
/// Taken through `versionless` (the whole-file hash it replaced, 0x1d62_e878_8e21_8a79 and 30_622,
/// was proved equal at 0.1.0).
const BEFORE_THE_LAYER: (u64, usize) = (16_469_060_839_935_479_426, 30_607);

#[test]
fn a_page_whose_layer_draws_nothing_is_the_pdf_made_before_the_layer() {
    let skipped = "\u{11}\u{1}";
    let mut version = Body::new(TEXT);
    version.version = 7;
    let tagged = |text: &[u8], positions: &[u8]| {
        bare(600, 400)
            .add(Entry::bytes(37679, 7, text))
            .add(Entry::bytes(37681, 7, positions))
    };
    // No tags; a layer of no word; one whose only word is skipped; one dropped.
    let cases = [
        ("bare", bare(600, 400), "none", 0),
        (
            "empty",
            tagged(&text_value(""), &Body::new("").tag()),
            "none",
            0,
        ),
        (
            "skipped",
            tagged(&text_value(skipped), &Body::new(skipped).tag()),
            "none",
            1,
        ),
        (
            "dropped",
            tagged(&text_value(TEXT), &version.tag()),
            "dropped: version",
            0,
        ),
    ];
    for (name, spec, state, skipped) in cases {
        let (bytes, facts) = layered(&[spec]);
        let fact = facts[0].text_layer;
        assert_eq!(
            (fact.state.to_string().as_str(), fact.words_skipped),
            (state, skipped),
            "{name}"
        );
        // Without what depends on the program's version (`versionless`): the pin holds across
        // releases and still moves at any other change. Set at 0.1.0.
        let bytes = reader::versionless(&bytes);
        assert_eq!((fnv(&bytes), bytes.len()), BEFORE_THE_LAYER, "{name}");
    }
    // `add_page`, which goes through `add_picture_page` with no layer, makes it too.
    let file = build_tiff(&[bare(600, 400)]).bytes;
    let doc = Document::parse(&file).expect("a file");
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let bytes = writer
        .add_page(&doc.pages[0], &mut Decoder::new(&doc), |_| ())
        .unwrap()
        .finish()
        .unwrap();
    let bytes = reader::versionless(&bytes);
    assert_eq!((fnv(&bytes), bytes.len()), BEFORE_THE_LAYER);
}

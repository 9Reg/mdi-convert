//! The marks in the PDF: made-up marks through `Writer::add_marked_page` and
//! `Writer::add_marked_vector_page`, the PDF read back by the tests' own reader. No real data: every
//! mark and pixel is invented.

mod common;
mod enc;
#[path = "common/pdf.rs"]
mod reader;

use std::time::{Duration, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{boxed, create_brush, emf_of, word};
use enc::{Img, Rng, g4};
use mdi_convert::container::Document;
use mdi_convert::date::Moment;
use mdi_convert::draw::{self, Sheet};
use mdi_convert::emf::{Reader, Turn};
use mdi_convert::font::Faces;
use mdi_convert::marks::{Mark, Note, Picture, Rect, Stroke, Tool, jpeg};
use mdi_convert::pdf::{Budget, Grid, Info, MarkFact, Outcome, Writer};
use mdi_convert::raster::Decoder;
use reader::{Pdf, inflate, read_image};

fn info() -> Info<'static> {
    Info {
        created: None,
        // 2026-11-25 09:08:07 UTC.
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    }
}

// ---- made-up marks ----

fn highlighter(colour: u32, points: &[[f64; 2]]) -> Mark {
    Mark::Stroke(Stroke {
        tool: Tool::Highlighter,
        colour,
        width: 3,
        height: 175,
        points: points.to_vec(),
        bounds: Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    })
}

fn pen(colour: u32, points: &[[f64; 2]]) -> Mark {
    pen_of(colour, 15, points)
}

fn pen_of(colour: u32, width: u32, points: &[[f64; 2]]) -> Mark {
    Mark::Stroke(Stroke {
        tool: Tool::Pen,
        colour,
        width,
        height: width,
        points: points.to_vec(),
        bounds: Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    })
}

/// A note of `opacity` over a box of 1/1000 inch: `[left, top, right, bottom]`.
fn note(opacity: u8, [l, t, r, b]: [i32; 4]) -> Mark {
    let bounds = Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    };
    Mark::Note(Note {
        bounds,
        hosted: bounds,
        transform: None,
        fill: 0x00FF_0000,
        opacity,
        rtf: vec![],
    })
}

// ---- the pages ----

/// A bilevel G4 page of `w` x `h` pixels at `dpi`, invented.
fn g4_page(w: usize, h: usize, dpi: u32) -> PageSpec {
    g4_page_at(w, h, [dpi, dpi])
}

/// [`g4_page`] at `dpi` across and down.
fn g4_page_at(w: usize, h: usize, [x, y]: [u32; 2]) -> PageSpec {
    let img = Img::random(&mut Rng::new(7), w, h, 1, 4);
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&img).0;
    page.set(Entry::rational(282, x, 1))
        .set(Entry::rational(283, y, 1))
}

/// One PDF of picture pages, each with its marks, and each page's facts.
fn pictures(pages: &[(PageSpec, Vec<Mark>)]) -> (Vec<u8>, Vec<Vec<MarkFact>>) {
    let specs: Vec<PageSpec> = pages.iter().map(|(p, _)| p.clone()).collect();
    let file = build_tiff(&specs).bytes;
    let doc = Document::parse(&file).expect("a file");
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let mut writer = Writer::new(&info(), Budget::new()).unwrap();
    let mut all = vec![];
    for (page, (_, marks)) in doc.pages.iter().zip(pages) {
        let (w, facts, _) = writer
            .add_marked_page(page, &mut decoder, &mut faces, |_| (), || marks)
            .unwrap();
        writer = w;
        all.push(facts);
    }
    (writer.finish().unwrap(), all)
}

fn picture(marks: &[Mark], w: usize, h: usize, dpi: u32) -> (Vec<u8>, Vec<MarkFact>) {
    let (bytes, mut facts) = pictures(&[(g4_page(w, h, dpi), marks.to_vec())]);
    (bytes, facts.remove(0))
}

/// A vector page of 2480 x 3508 pixels (A4 at 300 dpi) with a filled box.
fn vector_page() -> (draw::Page, Vec<u8>, Grid) {
    let emf = emf_of(&[
        create_brush(1, 0, 0x0000_00FF, 0),
        word(37, 1),
        boxed(43, [50, 50, 300, 200]),
    ]);
    let mut reader = Reader::new();
    let mut walk = reader.records(&emf).unwrap();
    let sheet = Sheet {
        pixels: [2480, 3508],
        width_pt: 595.2,
        height_pt: 841.92,
    };
    let page = draw::draw_page(&mut walk, Turn::None, sheet).unwrap();
    let grid = Grid {
        width: 2480,
        height: 3508,
        dpi_x: 300.0,
        dpi_y: 300.0,
    };
    (page, emf, grid)
}

/// One PDF of vector pages, each with its marks, and each page's facts.
fn vectors(marks: &[&[Mark]]) -> (Vec<u8>, Vec<Vec<MarkFact>>) {
    vectors_at(300.0, marks)
}

/// [`vectors`] with the marks' grid at `dpi_y` down (300 across).
fn vectors_at(dpi_y: f64, marks: &[&[Mark]]) -> (Vec<u8>, Vec<Vec<MarkFact>>) {
    let mut writer = Writer::new(&info(), Budget::new()).unwrap();
    let mut faces = Faces::default();
    let mut all = vec![];
    for marks in marks {
        let (page, emf, grid) = vector_page();
        let grid = Grid { dpi_y, ..grid };
        let (w, _, facts, _) = writer
            .add_marked_vector_page(page, emf, grid, &mut faces, || *marks)
            .unwrap();
        writer = w;
        all.push(facts);
    }
    (writer.finish().unwrap(), all)
}

fn outcomes(facts: &[MarkFact]) -> Vec<Outcome> {
    facts.iter().map(|f| f.outcome).collect()
}

fn content(pdf: &Pdf, n: usize) -> String {
    let page = pdf.pages()[n];
    String::from_utf8(inflate(&pdf.content_of(page).stream)).unwrap()
}

/// A content stream's words: krilla writes no space before a name.
fn words(content: &str) -> Vec<String> {
    content
        .replace('/', " /")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// The painting operators of a content stream, in order.
fn paints(content: &str) -> Vec<String> {
    words(content)
        .into_iter()
        .filter(|w| matches!(w.as_str(), "f" | "f*" | "S" | "B" | "B*" | "Do" | "sh"))
        .collect()
}

/// How many times `what` stands in `bytes`.
fn count(bytes: &[u8], what: &str) -> usize {
    let what = what.as_bytes();
    bytes.windows(what.len()).filter(|w| *w == what).count()
}

/// The points of the path operators (`m`, `l`) of a content stream, in order.
fn points(content: &str) -> Vec<[f64; 2]> {
    let w = words(content);
    let mut out = vec![];
    for (i, word) in w.iter().enumerate() {
        if (word == "m" || word == "l") && i >= 2 {
            out.push([w[i - 2].parse().unwrap(), w[i - 1].parse().unwrap()]);
        }
    }
    out
}

/// The number before `op` in a content stream (its first use).
fn operand(content: &str, op: &str) -> f64 {
    let w = words(content);
    let at = w.iter().position(|x| x == op).expect(op);
    w[at - 1].parse().unwrap()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-3, "{a} is not {b}");
}

const YELLOW: u32 = 0x0000_FFFF;
const RED: u32 = 0x0000_00FF;
/// A page of 300 x 200 pixels at 300 dpi: 72 x 48 points.
const W: usize = 300;
const H: usize = 200;

// ---- order, and what a mark is ----

/// A made-up JPEG of 24 x 16, baseline, three components at 1 x 1.
const BASELINE: &[u8] = include_bytes!("data/jpeg/baseline.jpg");

/// A picture mark of `jpeg` over a box of 1/1000 inch: `[left, top, right, bottom]`.
fn picture_mark(jpeg: &[u8], [l, t, r, b]: [i32; 4]) -> Mark {
    let bounds = Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    };
    Mark::Picture(Picture {
        bounds,
        hosted: bounds,
        transform: None,
        jpeg: jpeg.to_vec(),
    })
}

/// The images of a PDF of `width` pixels, their samples read back.
fn images_of_width(pdf: &Pdf, width: u32) -> Vec<Vec<u8>> {
    pdf.having("/Subtype/Image")
        .into_iter()
        .filter(|o| o.get("/Width") == width.to_string())
        .map(|image| {
            let mut samples = vec![];
            let shape = read_image(pdf, image, |row| samples.extend_from_slice(row));
            assert_eq!((shape.colours, shape.bits), (3, 8));
            samples
        })
        .collect()
}

/// The `cm` just before the last `Do` of a content stream.
fn last_placement(content: &str) -> [f64; 6] {
    let w = words(content);
    let at = w.iter().rposition(|x| x == "Do").unwrap();
    let cm = w[..at].iter().rposition(|x| x == "cm").unwrap();
    std::array::from_fn(|i| w[cm - 6 + i].parse().unwrap())
}

#[test]
fn a_picture_mark_is_its_jpeg_s_own_pixels_over_its_box_on_both_kinds_of_page() {
    let header = jpeg::read_header(BASELINE).unwrap();
    let rgb = jpeg::decode(BASELINE, &header).unwrap();
    // 100 to 180 by 200 to 253 thousandths at 300 dpi: pixels 30 to 54 by 60 to 76, 24 x 16.
    let mark = [picture_mark(BASELINE, [100, 200, 180, 253])];
    let (bytes, facts) = picture(&mark, W, H, 300);
    assert_eq!(outcomes(&facts), [Outcome::Drawn]);
    assert_eq!(facts[0].area, Some([30, 60, 54, 76]));
    assert_eq!(facts[0].unkeyed, None);
    let pdf = Pdf::parse(bytes);
    let c = content(&pdf, 0);
    assert_eq!(paints(&c), ["Do", "Do"]);
    // 24 x 16 px is 5.76 x 3.84 points, its top left 7.2, 14.4 points from the page's: the PDF's
    // y up from the bottom of a page 48 points high is 48 - 14.4 - 3.84.
    placement(&c, [5.76, 3.84, 7.2, 29.76]);
    assert_eq!(images_of_width(&pdf, 24), std::slice::from_ref(&rgb));

    let (bytes, facts) = vectors(&[&mark]);
    assert_eq!(outcomes(&facts[0]), [Outcome::Drawn]);
    assert_eq!(facts[0][0].area, Some([30, 60, 54, 76]));
    let pdf = Pdf::parse(bytes);
    let c = content(&pdf, 0);
    assert_eq!(paints(&c).last().map(String::as_str), Some("Do"));
    // The same box with the page's `cm` popped: the page is 841.92 points high.
    placement(&c, [5.76, 3.84, 7.2, 841.92 - 14.4 - 3.84]);
    assert_eq!(images_of_width(&pdf, 24), [rgb]);
}

/// The last `Do` of `content` is placed by one `cm` of `[w, 0, 0, h, x, y]`.
fn placement(content: &str, [w, h, x, y]: [f64; 4]) {
    let [a, b, c, d, e, f] = last_placement(content);
    assert_eq!((b, c), (0.0, 0.0));
    for (got, want) in [(a, w), (d, h), (e, x), (f, y)] {
        near(got, want);
    }
}

#[test]
fn a_picture_mark_s_box_follows_each_axis_s_own_dpi_on_both_kinds_of_page() {
    // 100 to 180 by 300 to 407 thousandths at 300 dpi across, 150 down: pixels 30 to 54 by 45 to
    // 61 (407 x 0.15 = 61.05), 24 x 16, so 5.76 x 7.68 points at 7.2, 21.6 from the top left.
    let mark = [picture_mark(BASELINE, [100, 300, 180, 407])];
    let (bytes, mut facts) = pictures(&[(g4_page_at(W, H, [300, 150]), mark.to_vec())]);
    let facts = facts.remove(0);
    assert_eq!(outcomes(&facts), [Outcome::Drawn]);
    assert_eq!(facts[0].area, Some([30, 45, 54, 61]));
    assert_eq!(facts[0].unkeyed, None);
    // 200 px at 150 dpi: 96 points high.
    placement(
        &content(&Pdf::parse(bytes), 0),
        [5.76, 7.68, 7.2, 96.0 - 21.6 - 7.68],
    );

    let (bytes, facts) = vectors_at(150.0, &[&mark]);
    assert_eq!(outcomes(&facts[0]), [Outcome::Drawn]);
    assert_eq!(facts[0][0].area, Some([30, 45, 54, 61]));
    placement(
        &content(&Pdf::parse(bytes), 0),
        [5.76, 7.68, 7.2, 841.92 - 21.6 - 7.68],
    );
}

#[test]
fn pictures_and_other_marks_are_drawn_in_document_order() {
    let marks = [
        pen(RED, &[[10.0, 50.0], [60.0, 70.0]]),
        picture_mark(BASELINE, [100, 100, 180, 153]),
        note(255, [100, 100, 300, 200]),
        picture_mark(BASELINE, [300, 300, 380, 353]),
    ];
    let (bytes, facts) = picture(&marks, W, H, 300);
    assert_eq!(outcomes(&facts), [Outcome::Drawn; 4]);
    let c = content(&Pdf::parse(bytes), 0);
    assert_eq!(paints(&c), ["Do", "S", "Do", "f", "Do"]);
}

#[test]
fn marks_come_after_the_picture_in_document_order() {
    let marks = [
        highlighter(YELLOW, &[[10.0, 10.0], [100.0, 12.0]]),
        pen(RED, &[[10.0, 50.0], [60.0, 70.0]]),
        note(255, [100, 100, 300, 200]),
    ];
    let (bytes, facts) = picture(&marks, W, H, 300);
    assert_eq!(outcomes(&facts), [Outcome::Drawn; 3]);
    let pdf = Pdf::parse(bytes);
    let c = content(&pdf, 0);
    // The picture first, then a fill, a stroke, a fill, in the marks' order.
    assert_eq!(paints(&c), ["Do", "f", "S", "f"]);
}

#[test]
fn marks_come_after_the_drawing_on_a_vector_page() {
    let marks = [
        highlighter(YELLOW, &[[10.0, 10.0], [100.0, 12.0]]),
        pen(RED, &[[10.0, 50.0], [60.0, 70.0]]),
        note(255, [100, 100, 300, 200]),
    ];
    let (bytes, facts) = vectors(&[&marks]);
    assert_eq!(outcomes(&facts[0]), [Outcome::Drawn; 3]);
    let c = content(&Pdf::parse(bytes), 0);
    // The box of the drawing (fill and outline), then the marks.
    assert_eq!(paints(&c), ["f*", "S", "f", "S", "f"]);
    let drawing = c.find("f*").unwrap();
    assert!(c[drawing..].contains("1 J 1 j"));
    assert!(!c[..drawing].contains("1 J"));
}

#[test]
fn a_highlighter_is_one_filled_path_in_multiply() {
    // Three points: two hulls, one path.
    let marks = [highlighter(
        YELLOW,
        &[[10.0, 10.0], [100.0, 12.0], [150.0, 40.0]],
    )];
    for bytes in [picture(&marks, W, H, 300).0, vectors(&[&marks]).0] {
        assert_eq!(count(&bytes, "/Multiply"), 1);
        assert_eq!(count(&bytes, "/BM"), 1);
        let pdf = Pdf::parse(bytes);
        let c = content(&pdf, 0);
        let fills = paints(&c).iter().filter(|p| *p == "f").count();
        assert_eq!(fills, 1, "{c}");
        // The highlighter's own path stands after its `gs`.
        let w = words(&c);
        let at = w.iter().position(|x| x == "gs").unwrap();
        let n = |op: &str| w[at..].iter().filter(|x| *x == op).count();
        assert_eq!((n("m"), n("h")), (2, 2), "{c}");
        // The state is drawn under the highlighter's `gs`, in a `q` of its own.
        assert_eq!(c.matches(" gs").count(), 1);
        // The colour is the highlighter's, opaque: yellow (1 1 0).
        assert!(c.contains("1 1 0 scn"), "{c}");
    }
}

#[test]
fn the_multiply_state_is_one_a_pdf_across_pages_and_kinds() {
    let marks = [highlighter(YELLOW, &[[10.0, 10.0], [100.0, 12.0]])];
    let pages = [
        (g4_page(W, H, 300), marks.to_vec()),
        (g4_page(W, H, 300), marks.to_vec()),
        (g4_page(W, H, 300), marks.to_vec()),
    ];
    let bytes = pictures(&pages).0;
    assert_eq!(count(&bytes, "/Multiply"), 1);
    let pdf = Pdf::parse(bytes);
    for n in 0..3 {
        assert_eq!(content(&pdf, n).matches(" gs").count(), 1, "page {n}");
    }
    // Pages of the other kind: still one.
    let bytes = vectors(&[&marks, &marks]).0;
    assert_eq!(count(&bytes, "/Multiply"), 1);
}

#[test]
fn the_multiply_state_is_shared_with_the_vector_pictures() {
    // A picture drawn with SRCAND is written in Multiply (spec 0001 §3b): its state and the
    // highlighter's are one.
    let srcand = 0x0088_00C6;
    let mut bmp = enc::emf::bmp(4, 4, 8);
    bmp.info[40..44].copy_from_slice(&[255, 255, 255, 0]);
    bmp.info[44..48].copy_from_slice(&[128, 128, 128, 0]);
    let emf = emf_of(&[enc::emf::stretch_dibits(srcand, Some(&bmp))]);
    let sheet = Sheet {
        pixels: [2480, 3508],
        width_pt: 595.2,
        height_pt: 841.92,
    };
    let page = |emf: &[u8]| {
        let mut reader = Reader::new();
        let mut walk = reader.records(emf).unwrap();
        draw::draw_page(&mut walk, Turn::None, sheet).unwrap()
    };
    let grid = Grid {
        width: 2480,
        height: 3508,
        dpi_x: 300.0,
        dpi_y: 300.0,
    };
    let write = |marks: &[Mark]| {
        let writer = Writer::new(&info(), Budget::new()).unwrap();
        let (writer, _, facts, _) = writer
            .add_marked_vector_page(page(&emf), emf.clone(), grid, &mut Faces::default(), || {
                marks
            })
            .unwrap();
        (writer.finish().unwrap(), facts)
    };
    let (plain, _) = write(&[]);
    assert_eq!(count(&plain, "/Multiply"), 1, "the picture's state");
    let (marked, facts) = write(&[highlighter(YELLOW, &[[10.0, 10.0], [100.0, 12.0]])]);
    assert_eq!(outcomes(&facts), [Outcome::Drawn]);
    assert_eq!(count(&marked, "/Multiply"), 1, "shared");

    // The marks are drawn after the page's pictures (spec 0001 §3b): the highlighter's fill
    // follows the picture's `Do`, and the page without marks has no fill.
    let fill_after_picture = |pdf: Vec<u8>| {
        let w = words(&content(&Pdf::parse(pdf), 0));
        let picture = w.iter().rposition(|w| w == "Do").expect("the picture");
        w.iter().position(|w| w == "f").map(|f| f > picture)
    };
    assert_eq!(fill_after_picture(plain), None);
    assert_eq!(fill_after_picture(marked), Some(true));
}

#[test]
fn a_pen_is_a_round_stroke_of_the_width_at_any_dpi() {
    // d in HIMETRIC: d x 72 / 2540 points, whatever the dpi (d x 72 / dpi in page pixels).
    for dpi in [100, 300, 600] {
        let marks = [pen_of(RED, 30, &[[10.0, 10.0], [40.0, 30.0], [80.0, 20.0]])];
        let (bytes, facts) = picture(&marks, W, H, dpi);
        assert_eq!(outcomes(&facts), [Outcome::Drawn]);
        let c = content(&Pdf::parse(bytes), 0);
        assert!(c.contains(" 1 J 1 j "), "{c}");
        assert!(c.contains("1 0 0 SCN"), "{c}");
        near(operand(&c, "w"), 30.0 * 72.0 / 2540.0);
        // One subpath, one stroke.
        assert_eq!(paints(&c), ["Do", "S"]);
        assert_eq!(points(&c).len(), 3);
        // No state of any kind: a pen is opaque.
        assert_eq!(c.matches(" gs").count(), 0);
    }
}

#[test]
fn a_pen_dot_is_a_filled_disc_since_krilla_draws_no_path_of_no_size() {
    let marks = [pen_of(RED, 30, &[[50.0, 50.0]])];
    let (bytes, facts) = picture(&marks, W, H, 300);
    assert_eq!(outcomes(&facts), [Outcome::Drawn]);
    let c = content(&Pdf::parse(bytes), 0);
    assert_eq!(paints(&c), ["Do", "f"]);
    assert_eq!(words(&c).iter().filter(|w| *w == "c").count(), 4, "{c}");
}

// ---- coordinates ----

#[test]
fn coordinates_are_pixels_times_72_over_dpi_with_y_down() {
    // dpi 200 across and 400 down, the two tags apart.
    let page = g4_page(W, H, 300)
        .set(Entry::rational(282, 200, 1))
        .set(Entry::rational(283, 400, 1));
    let marks = vec![pen(RED, &[[100.0, 50.0], [150.0, 80.0]])];
    let (bytes, facts) = pictures(&[(page, marks)]);
    assert_eq!(outcomes(&facts[0]), [Outcome::Drawn]);
    let c = content(&Pdf::parse(bytes), 0);
    // The page is 300 / 200 x 72 = 108 across and 200 / 400 x 72 = 36 down; krilla's `cm` turns
    // y down from the top of it, and nothing else is pushed for the mark.
    assert!(c.contains("1 0 0 -1 0 36 cm"), "{c}");
    let got = points(&c);
    let want = [[100.5, 50.5], [150.5, 80.5]];
    assert_eq!(got.len(), 2);
    for (g, w) in got.iter().zip(want) {
        near(g[0], w[0] * 72.0 / 200.0);
        near(g[1], w[1] * 72.0 / 400.0);
    }
}

#[test]
fn a_note_fill_is_its_box_in_points() {
    // 1/1000 inch -> pixels at 300 dpi (x 0.3, rounded) -> points (x 0.24).
    let marks = [note(255, [100, 200, 500, 400])];
    let (bytes, facts) = picture(&marks, W, H, 300);
    assert_eq!(facts[0].area, Some([30, 60, 150, 120]));
    let c = content(&Pdf::parse(bytes), 0);
    let got = points(&c);
    let want = [[30.0, 60.0], [150.0, 60.0], [150.0, 120.0], [30.0, 120.0]];
    assert_eq!(got.len(), 4);
    for (g, w) in got.iter().zip(want) {
        near(g[0], w[0] * 0.24);
        near(g[1], w[1] * 0.24);
    }
    // Opaque: no state.
    assert_eq!(c.matches(" gs").count(), 0);
}

// ---- note fills and their opacity states ----

#[test]
fn a_note_fill_at_opacity_0_writes_nothing() {
    let marks = [note(0, [0, 0, 1000, 1000])];
    let (bytes, facts) = picture(&marks, W, H, 300);
    assert_eq!(outcomes(&facts), [Outcome::Nothing]);
    assert_eq!(count(&bytes, "/ca "), 0);
    let none = picture(&[], W, H, 300).0;
    assert_eq!(bytes, none, "the same PDF as with no marks");
}

#[test]
fn a_note_fill_has_one_ca_state_a_distinct_opacity() {
    let box_ = [0, 0, 500, 500];
    let pages = [
        (
            g4_page(W, H, 300),
            vec![note(128, box_), note(255, box_), note(128, box_)],
        ),
        (g4_page(W, H, 300), vec![note(128, box_), note(0, box_)]),
    ];
    let (bytes, facts) = pictures(&pages);
    assert_eq!(facts[0].len(), 3);
    assert_eq!(
        count(&bytes, "/ca "),
        1,
        "128 once for the PDF; 255 and 0 none"
    );
    // 200 is another opacity: a second state, and its fact is the unkeyed text-fill.
    let pages = [(
        g4_page(W, H, 300),
        vec![
            note(128, box_),
            note(200, box_),
            note(200, box_),
            note(255, box_),
        ],
    )];
    let (bytes, facts) = pictures(&pages);
    assert_eq!(count(&bytes, "/ca "), 2);
    assert_eq!(outcomes(&facts[0]), [Outcome::Drawn; 4]);
    let text_fill = Some(mdi_convert::pdf::MarkUnkeyed::TextFill);
    assert_eq!(
        facts[0].iter().map(|f| f.unkeyed).collect::<Vec<_>>(),
        [None, text_fill, text_fill, None]
    );
    // 255 is drawn with no `gs` at all.
    let c = content(&Pdf::parse(bytes), 0);
    assert_eq!(c.matches(" gs").count(), 3);
    assert_eq!(paints(&c), ["Do", "f", "f", "f", "f"]);
}

#[test]
fn a_note_fill_on_a_vector_page_has_the_same_states() {
    let box_ = [0, 0, 500, 500];
    let marks = [note(128, box_), note(255, box_), note(0, box_)];
    let (bytes, facts) = vectors(&[&marks, &marks]);
    assert_eq!(facts[1].len(), 3);
    assert_eq!(count(&bytes, "/ca "), 1);
}

// ---- what is left out ----

#[test]
fn a_highlighter_colour_with_a_channel_not_0_or_255_writes_nothing_and_says_so() {
    // Green 128: not a colour of the highlighter's two-level palette.
    let marks = [highlighter(0x0000_80FF, &[[10.0, 10.0], [100.0, 12.0]])];
    for (bytes, facts) in [picture(&marks, W, H, 300), {
        let (b, mut f) = vectors(&[&marks]);
        (b, f.remove(0))
    }] {
        let LeftOutOf(fault, detail) = left_out(&facts[0]);
        assert_eq!(fault, "colour");
        assert!(detail.contains("colour"), "{detail}");
        assert_eq!(count(&bytes, "/Multiply"), 0);
        let c = content(&Pdf::parse(bytes), 0);
        assert!(!paints(&c).contains(&"f".to_owned()), "{c}");
        assert_eq!(c.matches(" gs").count(), 0);
    }
    let (bytes, _) = picture(&marks, W, H, 300);
    assert_eq!(bytes, picture(&[], W, H, 300).0);
}

#[test]
fn a_mark_wholly_off_the_page_writes_nothing() {
    let marks = [
        highlighter(YELLOW, &[[-5000.0, 10.0], [-4000.0, 12.0]]),
        pen(RED, &[[10.0, 9000.0], [60.0, 9100.0]]),
        pen(RED, &[[10.0, 9000.0]]),
        note(255, [10_000, 0, 11_000, 1000]),
    ];
    let none: &[Mark] = &[];
    let (bytes, facts) = picture(&marks, W, H, 300);
    assert_eq!(outcomes(&facts), [Outcome::Nothing; 4]);
    assert_eq!(bytes, picture(&[], W, H, 300).0);
    let (bytes, facts) = vectors(&[&marks]);
    assert_eq!(outcomes(&facts[0]), [Outcome::Nothing; 4]);
    assert_eq!(bytes, vectors(&[none]).0);
}

#[test]
fn past_the_pages_drawn_pixels_that_mark_and_the_rest_are_work() {
    // 100 x 100 pixels: the cap is 16 x 10 000. A note over the whole page is 10 000.
    let whole = note(255, [0, 0, 2000, 2000]);
    let mut marks = vec![whole.clone(); 16];
    marks.push(whole.clone());
    marks.push(highlighter(YELLOW, &[[10.0, 10.0]]));
    marks.push(note(0, [0, 0, 100, 100]));
    marks.push(pen(RED, &[[5.0, 5.0], [9.0, 9.0]]));
    let second = vec![whole.clone()];
    let (bytes, facts) = pictures(&[
        (g4_page(100, 100, 300), marks),
        (g4_page(100, 100, 300), second),
    ]);
    assert_eq!(outcomes(&facts[0])[..16], [Outcome::Drawn; 16]);
    for (i, fact) in facts[0].iter().enumerate().skip(16) {
        // The note of opacity 0 draws nothing, past the cap or not: no fault.
        if i == 18 {
            assert_eq!(fact.outcome, Outcome::Nothing);
            continue;
        }
        let LeftOutOf(fault, detail) = left_out(fact);
        assert_eq!(fault, "work");
        assert!(detail.contains("drawn pixels"), "{detail}");
    }
    // The PDF is written, with the 16 notes of the page, and the next page's own cap.
    assert_eq!(outcomes(&facts[1]), [Outcome::Drawn]);
    // No state was charged for the left-out highlighter.
    assert_eq!(count(&bytes, "/Multiply"), 0);
    let pdf = Pdf::parse(bytes);
    assert_eq!(paints(&content(&pdf, 0)).len(), 1 + 16);
    assert_eq!(paints(&content(&pdf, 1)).len(), 1 + 1);
}

#[test]
fn hostile_coordinates_never_reach_krilla() {
    let big = 1.0e300;
    let marks = [
        highlighter(YELLOW, &[[f64::NAN, 10.0], [20.0, 12.0]]),
        highlighter(YELLOW, &[[10.0, 10.0], [f64::INFINITY, 12.0]]),
        highlighter(YELLOW, &[[10.0, 10.0], [big, 12.0]]),
        pen(RED, &[[f64::NAN, 10.0]]),
        pen(RED, &[[10.0, 10.0], [f64::NEG_INFINITY, 40.0]]),
        pen(RED, &[[10.0, 10.0], [-big, 40.0]]),
        // On the page at one end, past a million points at the other.
        pen(RED, &[[10.0, 10.0], [1.0e7, 10.0]]),
        highlighter(YELLOW, &[[10.0, 10.0], [1.0e7, 10.0]]),
        // Finite and huge: wholly off the page.
        pen(RED, &[[1.0e7, 1.0e7]]),
        // The box of a note is cut to the page, however large.
        note(
            255,
            [-1_000_000_000, -1_000_000_000, 1_000_000_000, 1_000_000_000],
        ),
    ];
    for (bytes, facts) in [picture(&marks, W, H, 300), {
        let (b, mut f) = vectors(&[&marks]);
        (b, f.remove(0))
    }] {
        for fact in &facts[..8] {
            assert_eq!(left_out(fact).0, "coordinates", "{fact:?}");
        }
        assert_eq!(facts[8].outcome, Outcome::Nothing);
        assert_eq!(facts[9].outcome, Outcome::Drawn);
        let pdf = Pdf::parse(bytes);
        let c = content(&pdf, 0);
        // The note only; every number finite and within a million points.
        assert_eq!(paints(&c).iter().filter(|p| *p == "f").count(), 1);
        for word in words(&c) {
            if let Ok(n) = word.parse::<f64>() {
                assert!(n.is_finite() && n.abs() <= 1_000_000.0, "{word}");
            }
        }
        assert!(!c.contains("NaN") && !c.contains("inf"));
    }
}

#[test]
fn marks_off_the_page_change_nothing_of_the_pdf_without_marks() {
    // `add_page` and `add_vector_page` are `add_marked_*` with no marks.
    let file = build_tiff(&[g4_page(W, H, 300)]).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let plain = writer
        .add_page(&doc.pages[0], &mut decoder, |_| ())
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(plain, picture(&[], W, H, 300).0);
    let pdf = Pdf::parse(plain.clone());
    assert_eq!(content(&pdf, 0), "q 72 0 0 48 0 0 cm/x0 Do\nQ");
    for what in ["/Multiply", "/ca ", "/ExtGState"] {
        assert_eq!(count(&plain, what), 0, "{what}");
    }

    let (page, emf, _) = vector_page();
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let (writer, _) = writer.add_vector_page(page, &emf).unwrap();
    let none: &[Mark] = &[];
    assert_eq!(writer.finish().unwrap(), vectors(&[none]).0);
}

#[test]
fn a_vector_page_with_marks_needs_a_grid_that_is_one() {
    let (page, emf, grid) = vector_page();
    let marks = [pen(RED, &[[1.0, 1.0], [5.0, 5.0]])];
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let low = Grid {
        dpi_x: 10.0,
        ..grid
    };
    let mut read = false;
    assert!(
        writer
            .add_marked_vector_page(page, emf, low, &mut Faces::default(), || {
                read = true;
                &marks
            })
            .is_err()
    );
    assert!(!read, "refused before the marks are read");
}

// ---- reading a fact ----

struct LeftOutOf(&'static str, &'static str);

/// A left-out fact's fault name and detail.
fn left_out(fact: &MarkFact) -> LeftOutOf {
    match fact.outcome {
        Outcome::LeftOut { fault, detail } => LeftOutOf(fault.as_str(), detail),
        other => panic!("not left out: {other:?}"),
    }
}

#[test]
fn a_picture_page_s_marks_are_read_after_its_picture_is_decoded() {
    let file = build_tiff(&[g4_page(64, 48, 300)]).bytes;
    let doc = Document::parse(&file).expect("a file");
    let mut decoder = Decoder::new(&doc);
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let rows = std::cell::Cell::new(0_usize);
    let seen = std::cell::Cell::new(None);
    let (writer, facts, marks) = writer
        .add_marked_page(
            &doc.pages[0],
            &mut decoder,
            &mut Faces::default(),
            |_| rows.set(rows.get() + 1),
            || {
                seen.set(Some(rows.get()));
                vec![note(255, [0, 0, 100, 100])]
            },
        )
        .unwrap();
    assert!(rows.get() > 0, "the picture decoded row by row");
    // Every row was decoded before `read` was called.
    assert_eq!(seen.get(), Some(rows.get()));
    assert_eq!(marks.len(), 1);
    assert_eq!(facts.len(), 1);
    writer.finish().unwrap();
}

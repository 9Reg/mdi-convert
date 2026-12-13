//! Marks judged by veraPDF: made-up highlighters, pens, note fills (opacity 0, 128, 255 and one
//! other) and notes with text (scaled, overflowing, with a missing glyph) over a picture page and
//! over a vector page (two turns), one PDF a case. Counts and passes only are printed. The marks
//! are invented.

use std::time::{Duration, UNIX_EPOCH};

use mdi_convert::container::Document;
use mdi_convert::date::Moment;
use mdi_convert::draw::{self, Sheet};
use mdi_convert::emf::{Reader, Turn};
use mdi_convert::font::Faces;
use mdi_convert::marks::{Mark, Note, Picture, Rect, Scale, Stroke, Tool};
use mdi_convert::pdf::{Budget, Grid, Info, MarkFact, Outcome, Writer};
use mdi_convert::raster::Decoder;

use crate::common::{PageSpec, build_tiff};
use crate::enc::emf::{boxed, create_brush, create_pen, emf_of, word};
use crate::enc::{Img, Rng, g4};
use crate::outside::vera;

const YELLOW: u32 = 0x0000_FFFF;
const CYAN: u32 = 0x00FF_FF00;
const RED: u32 = 0x0000_00FF;
const BLUE: u32 = 0x00FF_0000;

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: Some("pdf-check"),
    }
}

fn stroke(tool: Tool, colour: u32, width: u32, points: &[[f64; 2]]) -> Mark {
    let height = if tool == Tool::Pen { width } else { 175 };
    let width = if tool == Tool::Pen { width } else { 3 };
    Mark::Stroke(Stroke {
        tool,
        colour,
        width,
        height,
        points: points.to_vec(),
        bounds: Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    })
}

/// A note's fill: `opacity` over a box of 1/1000 inch.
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
        fill: BLUE,
        opacity,
        rtf: vec![],
    })
}

fn highlighters() -> Vec<Mark> {
    let wave = |y: f64, colour| {
        let points: Vec<[f64; 2]> = (0..40)
            .map(|i| [20.0 + 12.0 * f64::from(i), y + 8.0 * f64::from(i % 5)])
            .collect();
        stroke(Tool::Highlighter, colour, 3, &points)
    };
    vec![
        wave(60.0, YELLOW),
        wave(160.0, CYAN),
        stroke(Tool::Highlighter, 0x00FF_00FF, 3, &[[100.0, 300.0]]),
        // A colour off the two levels: not drawn.
        stroke(Tool::Highlighter, 0x0000_80FF, 3, &[[100.0, 340.0], [300.0, 342.0]]),
    ]
}

fn pens() -> Vec<Mark> {
    let curve: Vec<[f64; 2]> = (0..60)
        .map(|i| {
            let t = f64::from(i) / 4.0;
            [40.0 + 20.0 * t, 200.0 + 60.0 * t.sin()]
        })
        .collect();
    vec![
        stroke(Tool::Pen, RED, 15, &curve),
        stroke(Tool::Pen, BLUE, 60, &[[100.0, 100.0], [300.0, 140.0]]),
        // A dot: a disc.
        stroke(Tool::Pen, 0, 40, &[[80.0, 320.0]]),
        // Off the page at one end: cut.
        stroke(Tool::Pen, RED, 15, &[[-400.0, 10.0], [50.0, 10.0]]),
    ]
}

fn fills() -> Vec<Mark> {
    vec![
        note(0, [100, 100, 900, 500]),
        note(128, [100, 600, 900, 1000]),
        note(255, [1000, 100, 1800, 500]),
        note(200, [1000, 600, 1800, 1000]),
    ]
}

/// The RTF of one note of the seen shape: `text` (`\par` inside it breaks a paragraph).
fn rtf(text: &str) -> Vec<u8> {
    format!(
        "{{\\rtf1\\ansi\\ansicpg1252\\deff0{{\\fonttbl{{\\f0\\fnil\\fcharset0 Tahoma;}}}}\
         \\viewkind4\\uc1\\pard\\lang1033\\f0\\fs18 {text}\\par\r\n}}"
    )
    .into_bytes()
}

/// A text note: its fill's `opacity`, its box of 1/1000 inch, its `text` and an optional scale.
fn text_note(opacity: u8, area: [i32; 4], text: &str, scale: Option<Scale>) -> Mark {
    let Mark::Note(mut n) = note(opacity, area) else {
        unreachable!("`note` makes a note")
    };
    n.rtf = rtf(text);
    n.transform = scale;
    Mark::Note(n)
}

/// Notes with text, invented: opacity 0, 128 and 255; scaled (0.581 x 0.792); overflowing the box
/// and the page; with a character no face has (U+4E00); an empty paragraph; a long word wrapped.
fn texts() -> Vec<Mark> {
    let scaled = Scale {
        sx: 0.581,
        dx: 40.0,
        sy: 0.792,
        dy: 60.0,
    };
    vec![
        text_note(0, [100, 100, 900, 400], "made up words at opacity 0", None),
        text_note(
            128,
            [100, 500, 900, 900],
            "first paragraph of the note, long enough to wrap\\par\\par third after an empty one",
            None,
        ),
        text_note(
            255,
            [1000, 100, 1800, 400],
            "opaque mmmmmmmmmmmmmmmmmmmmmmmmmmm",
            None,
        ),
        text_note(
            255,
            [1000, 500, 1800, 900],
            "scaled and still text",
            Some(scaled),
        ),
        text_note(
            255,
            [100, 1100, 900, 1200],
            "a\\par b\\par c\\par d\\par e",
            None,
        ),
        text_note(128, [1000, 1000, 1800, 1300], "a\\u19968?b missing", None),
    ]
}

/// A picture mark of a made-up JPEG over a box of 1/1000 inch: `[left, top, right, bottom]`.
fn picture(jpeg: &[u8], [l, t, r, b]: [i32; 4]) -> Mark {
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

/// Pictures of the made-up JPEGs (24 x 16): at their size, enlarged, grey, CMYK, subsampled,
/// turned by Exif, at the page's edge.
fn pictures() -> Vec<Mark> {
    const DATA: [&[u8]; 5] = [
        include_bytes!("../../../tests/data/jpeg/baseline.jpg"),
        include_bytes!("../../../tests/data/jpeg/grey.jpg"),
        include_bytes!("../../../tests/data/jpeg/cmyk.jpg"),
        include_bytes!("../../../tests/data/jpeg/subsampled.jpg"),
        include_bytes!("../../../tests/data/jpeg/orientation6.jpg"),
    ];
    let [baseline, grey, cmyk, subsampled, turned] = DATA;
    vec![
        picture(baseline, [100, 100, 180, 153]),
        picture(baseline, [200, 100, 600, 400]),
        picture(grey, [700, 100, 780, 153]),
        picture(cmyk, [800, 100, 880, 153]),
        picture(subsampled, [900, 100, 980, 153]),
        picture(turned, [1000, 100, 1080, 153]),
        picture(baseline, [1950, 1300, 2100, 1400]),
    ]
}

fn together() -> Vec<Mark> {
    let mut all = vec![];
    all.extend(highlighters());
    all.extend(pens());
    all.extend(fills());
    all.extend(texts());
    all.extend(pictures());
    all
}

/// A bilevel G4 page of 600 x 400 pixels at 300 dpi (192 x 128 points, invented).
pub fn picture_page() -> PageSpec {
    let img = Img::random(&mut Rng::new(11), 600, 400, 1, 4);
    let mut page = PageSpec::new(4, 600, 400, 0);
    page.strip = g4::encode(&img).0;
    page
}

/// The PDF of a picture page with `marks`, and their facts.
fn on_picture(marks: &[Mark]) -> Option<(Vec<u8>, Vec<MarkFact>)> {
    let file = build_tiff(&[picture_page()]).bytes;
    let doc = Document::parse(&file).ok()?;
    let mut decoder = Decoder::new(&doc);
    let writer = Writer::new(&info(), Budget::new()).ok()?;
    let (writer, facts, _) = writer
        .add_marked_page(
            &doc.pages[0],
            &mut decoder,
            &mut Faces::default(),
            |_| (),
            || marks,
        )
        .ok()?;
    Some((writer.finish().ok()?, facts))
}

fn sheet(turn: Turn) -> (Sheet, Grid) {
    let (w, h) = match turn {
        Turn::Quarter | Turn::ThreeQuarters => (3508, 2480),
        _ => (2480, 3508),
    };
    let grid = Grid {
        width: w,
        height: h,
        dpi_x: 300.0,
        dpi_y: 300.0,
    };
    let sheet = Sheet {
        pixels: [w, h],
        width_pt: f64::from(w) * 0.24,
        height_pt: f64::from(h) * 0.24,
    };
    (sheet, grid)
}

/// The vector pages' drawing under the marks: a red box with a green edge and an ellipse.
pub fn drawing() -> Vec<Vec<u8>> {
    vec![
        create_brush(1, 0, 0x0000_00FF, 0),
        create_pen(2, 0, 3, 0x0000_FF00),
        word(37, 1),
        word(37, 2),
        boxed(43, [50, 50, 300, 200]),
        boxed(42, [400, 400, 900, 700]),
    ]
}

/// The PDF of two vector pages (turned 0 and 90 degrees), a drawing and the `marks` on each.
fn on_vector(marks: &[Mark]) -> Option<(Vec<u8>, Vec<MarkFact>)> {
    let emf = emf_of(&drawing());
    let mut writer = Writer::new(&info(), Budget::new()).ok()?;
    let mut faces = Faces::default();
    let mut all = vec![];
    for turn in [Turn::None, Turn::Quarter] {
        let (sheet, grid) = sheet(turn);
        let mut reader = Reader::new();
        let mut walk = reader.records(&emf).ok()?;
        let page = draw::draw_page(&mut walk, turn, sheet).ok()?;
        let (next, _, facts, _) = writer
            .add_marked_vector_page(page, emf.clone(), grid, &mut faces, || marks)
            .ok()?;
        writer = next;
        all.extend(facts);
    }
    Some((writer.finish().ok()?, all))
}

/// A made-up case: its name, its marks, what its PDF must hold, and how many of its marks are
/// left out on purpose.
pub type Case = (&'static str, fn() -> Vec<Mark>, &'static [&'static [u8]], usize);

/// The made-up cases, each over a picture page and over two vector pages.
pub fn cases() -> [Case; 6] {
    [
        ("highlighters", highlighters, &[b"/Multiply"], 1),
        ("pens", pens, &[b"/Type/Page"], 0),
        ("fills 0, 128, 255 and 200", fills, &[b"/ca "], 0),
        ("notes with text", texts, &[b"/ca ", b"/ToUnicode"], 0),
        ("pictures", pictures, &[b"/Subtype/Image"], 0),
        (
            "all together",
            together,
            &[b"/Multiply", b"/ca ", b"/ToUnicode"],
            1,
        ),
    ]
}

/// Made-up marks on a picture page and on vector pages: one PDF a case, judged by veraPDF.
pub fn run() {
    let cases = cases();
    let (mut pass, mut total) = (0, 0);
    for (name, marks, needs, left_out) in cases {
        let marks = marks();
        let kinds: [(&str, fn(&[Mark]) -> Option<(Vec<u8>, Vec<MarkFact>)>); 2] =
            [("picture page", on_picture), ("vector pages", on_vector)];
        for (kind, write) in kinds {
            total += 1;
            let Some((pdf, facts)) = write(&marks) else {
                println!("marks: {name}, {kind}: not written: FAIL");
                continue;
            };
            let pages = if kind == "picture page" { 1 } else { 2 };
            let out = facts
                .iter()
                .filter(|f| matches!(f.outcome, Outcome::LeftOut { .. }))
                .count();
            if facts.len() != pages * marks.len() || out != pages * left_out {
                println!(
                    "marks: {name}, {kind}: {} facts, {out} left out, wanted {} and {}: FAIL",
                    facts.len(),
                    pages * marks.len(),
                    pages * left_out
                );
                continue;
            }
            let absent = needs
                .iter()
                .filter(|n| !pdf.windows(n.len()).any(|w| w == **n))
                .count();
            if absent > 0 {
                println!("marks: {name}, {kind}: {absent} expected objects not in the PDF: FAIL");
                continue;
            }
            let ok = vera(&pdf);
            pass += u32::from(ok);
            println!(
                "marks: {name}, {kind}, {} marks, {left_out} left out a page, {} bytes: {}",
                marks.len(),
                pdf.len(),
                if ok { "PASS" } else { "FAIL" }
            );
        }
    }
    println!("marks: {pass} of {total} pass");
}

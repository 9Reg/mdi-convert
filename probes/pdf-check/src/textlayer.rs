//! The invisible text layer judged by veraPDF (PDF/A-2u) and poppler (`pdftotext -bbox`): made-up
//! layers on picture pages (an upright page, the three turns, a word of control characters only and
//! one of height 0), one PDF a case. Counts and passes only are printed. The text is invented.

use std::fs;
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use mdi_convert::container::Document;
use mdi_convert::date::Moment;
use mdi_convert::font::Faces;
use mdi_convert::marks::Mark;
use mdi_convert::pdf::{Budget, Info, LayerState, PageFacts, Writer};
use mdi_convert::raster::Decoder;
use mdi_convert::textlayer::Reader;

use crate::common::{Entry, PageSpec, build_tiff};
use crate::enc::textlayer::{Body, text_value, words_of};
use crate::enc::{Img, Rng, g4};
use crate::outside::{OUT, vera};

/// Points a pixel at 300 dpi.
const K: f64 = 72.0 / 300.0;
/// The most poppler's box may be off ours, in points (it takes its own ascent and descent).
const TOLERANCE: f64 = 0.01;

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: Some("pdf-check"),
    }
}

/// A made-up page: its text, its body (boxes and matrix).
struct Layer {
    text: &'static str,
    body: Body,
    /// Pixels down: 600 (square) or 400 (wider than high).
    high: usize,
    /// Expect boxes a quarter of their height too low: poppler must not agree.
    lie: bool,
}

impl Layer {
    fn new(text: &'static str, body: Body) -> Self {
        Layer {
            text,
            body,
            high: 600,
            lie: false,
        }
    }
}

/// A bilevel G4 page of 600 x 600 (or 600 x 400) pixels at 300 dpi with the layer's tags.
fn spec(layer: &Layer) -> PageSpec {
    let img = Img::random(&mut Rng::new(11), 600, layer.high, 1, 4);
    let mut page = PageSpec::new(4, 600, layer.high as u32, 0);
    page.strip = g4::encode(&img).0;
    page.add(Entry::bytes(37679, 7, &text_value(layer.text)))
        .add(Entry::bytes(37681, 7, &layer.body.tag()))
}

fn write(layers: &[Layer]) -> Option<(Vec<u8>, Vec<PageFacts>)> {
    let specs: Vec<PageSpec> = layers.iter().map(spec).collect();
    let file = build_tiff(&specs).bytes;
    let doc = Document::parse(&file).ok()?;
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let mut texts = Reader::new();
    let mut writer = Writer::new(&info(), Budget::new()).ok()?;
    let mut all = vec![];
    for page in &doc.pages {
        let (next, facts, _) = writer
            .add_picture_page(
                page,
                &mut decoder,
                &mut faces,
                |_| (),
                || texts.read_page(page).layer,
                Vec::<Mark>::new,
            )
            .ok()?;
        writer = next;
        all.push(facts);
    }
    Some((writer.finish().ok()?, all))
}

/// The page box of a pixel box `b` (inclusive x0, y0, x1, y1) through the matrix, in points.
fn expect(m: [f32; 6], b: [i64; 4]) -> [f64; 4] {
    let m = m.map(f64::from);
    let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for x in [b[0], b[2] + 1] {
        for y in [b[1], b[3] + 1] {
            let (x, y) = (x as f64, y as f64);
            let (px, py) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
            out = [out[0].min(px), out[1].min(py), out[2].max(px), out[3].max(py)];
        }
    }
    out.map(|v| v * K)
}

/// The words drawn on a page and each one's box in points: the control-only ones are not drawn, a
/// word of no height takes its line's box.
fn drawn(layer: &Layer) -> Vec<(String, [f64; 4])> {
    let body = &layer.body;
    let mut out = vec![];
    for ((word, line), b) in words_of(layer.text).into_iter().zip(&body.word_boxes) {
        let kept: String = word.chars().filter(|c| *c >= ' ').collect();
        if kept.is_empty() {
            continue;
        }
        let own = if b[1] == b[3] || b[0] == b[2] {
            body.line_boxes[line as usize]
        } else {
            *b
        };
        let mut at = expect(body.matrix, own);
        if layer.lie {
            let down = (at[3] - at[1]) / 4.0;
            at[1] += down;
            at[3] += down;
        }
        out.push((kept, at));
    }
    out
}

/// What `pdftotext -bbox` says of page `n` (1-based): each word and its box.
fn poppler(pdf: &[u8], n: usize) -> Option<Vec<(String, [f64; 4])>> {
    let path = format!("{OUT}/x.pdf");
    fs::write(&path, pdf).ok()?;
    let page = n.to_string();
    let out = Command::new("pdftotext")
        .args(["-bbox", "-enc", "UTF-8", "-f", &page, "-l", &page, &path, "-"])
        .output()
        .ok()?;
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut words = vec![];
    for line in said.lines().filter(|l| l.trim_start().starts_with("<word ")) {
        let attr = |name: &str| -> Option<f64> {
            let from = line.find(&format!("{name}=\""))? + name.len() + 2;
            line[from..].split('"').next()?.parse().ok()
        };
        let text = line.split_once('>')?.1.split_once("</word>")?.0.to_owned();
        words.push((
            text,
            [attr("xMin")?, attr("yMin")?, attr("xMax")?, attr("yMax")?],
        ));
    }
    Some(words)
}

/// Made-up layers: one PDF a case, judged by veraPDF, and each page's words by poppler.
///
/// Returns whether every case came out as it was meant to: the one wrong on purpose must FAIL.
pub fn run() -> bool {
    let text = "ab cd\r\nef gh ij\nkl\n";
    let turned = |m: [f32; 6]| {
        let mut body = Body::new(text);
        body.matrix = m;
        Layer::new(text, body)
    };
    let wide = |m: [f32; 6]| Layer {
        high: 400,
        ..turned(m)
    };
    let control = "ab \u{1}\u{2} cd\r\nef\n";
    let mut flat = Body::new("ab cd\r\nef gh\n");
    let b = flat.word_boxes[1];
    flat.word_boxes[1] = [b[0], b[1], b[2], b[1]];
    let cases: [(&str, Vec<Layer>, usize, bool); 6] = [
        (
            "upright",
            vec![Layer::new(text, Body::new(text))],
            6,
            false,
        ),
        (
            "turned 90, 180 and 270 degrees",
            vec![
                turned([0.0, 1.0, -1.0, 0.0, 500.0, 0.0]),
                turned([-1.0, 0.0, 0.0, -1.0, 600.0, 600.0]),
                turned([0.0, -1.0, 1.0, 0.0, 0.0, 600.0]),
            ],
            18,
            false,
        ),
        (
            "turned on a page of 600 x 400",
            vec![
                wide([0.0, 1.0, -1.0, 0.0, 600.0, 0.0]),
                wide([-1.0, 0.0, 0.0, -1.0, 600.0, 400.0]),
                wide([0.0, -1.0, 1.0, 0.0, 0.0, 400.0]),
            ],
            18,
            false,
        ),
        (
            "a word of control characters only",
            vec![Layer::new(control, Body::new(control))],
            3,
            false,
        ),
        (
            "a word of height 0",
            vec![Layer::new("ab cd\r\nef gh\n", flat)],
            4,
            false,
        ),
        (
            "wrong on purpose: boxes a quarter of a height too low",
            vec![Layer {
                lie: true,
                ..Layer::new(text, Body::new(text))
            }],
            6,
            true,
        ),
    ];
    let (mut pass, mut total, mut ok) = (0, 0, true);
    for (name, layers, words, wrong) in cases {
        total += 1;
        let Some((pdf, facts)) = write(&layers) else {
            println!("textlayer: {name}: not written: FAIL");
            ok = false;
            continue;
        };
        let drawn_words: u64 = facts.iter().map(|f| f.text_layer.words_drawn).sum();
        let all_drawn = facts
            .iter()
            .all(|f| f.text_layer.state == LayerState::Drawn);
        if !all_drawn || drawn_words != words as u64 {
            println!("textlayer: {name}: {drawn_words} words drawn, wanted {words}: FAIL");
            ok = false;
            continue;
        }
        let vera = vera(&pdf);
        // Each page's words: found by poppler, each at its box.
        let (mut found, mut worst) = (0, 0.0f64);
        for (i, layer) in layers.iter().enumerate() {
            let want = drawn(layer);
            let got = poppler(&pdf, i + 1).unwrap_or_default();
            for (word, b) in &want {
                // Poppler's word nearest to ours by the centre of its box, whatever its text.
                let centre = |b: &[f64; 4]| ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
                let (cx, cy) = centre(b);
                let near = got.iter().min_by(|(_, p), (_, q)| {
                    let d = |b: &[f64; 4]| {
                        let (x, y) = centre(b);
                        (x - cx).hypot(y - cy)
                    };
                    d(p).total_cmp(&d(q))
                });
                if let Some((t, g)) = near {
                    found += usize::from(t == word);
                    worst = b.iter().zip(g).fold(worst, |w, (a, c)| w.max((a - c).abs()));
                }
            }
        }
        let boxes = found == words && worst <= TOLERANCE;
        // The case wrong on purpose passes the probe by failing the boxes.
        let as_meant = vera && boxes != wrong;
        pass += u32::from(as_meant);
        ok &= as_meant;
        println!(
            "textlayer: {name}, {words} words, {} bytes: veraPDF {}; poppler found {found}, worst box off {worst:.3} pt: {}{}",
            pdf.len(),
            if vera { "PASS" } else { "FAIL" },
            if boxes { "PASS" } else { "FAIL" },
            if wrong { " (wanted: FAIL)" } else { "" }
        );
    }
    println!("textlayer: {pass} of {total} as meant");
    ok
}

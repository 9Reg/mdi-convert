//! A text note's text in the PDF: made-up notes through `Writer::add_marked_page` and
//! `Writer::add_marked_vector_page`, the PDF read back by the tests' own reader (content stream and
//! the font's ToUnicode map). No real data: every note and pixel is invented.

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
use mdi_convert::limits;
use mdi_convert::marks::{Fault, Mark, Note, Rect, Scale, Stroke, Tool};
use mdi_convert::pdf::{Budget, Grid, Info, MarkFact, Outcome, Writer};
use mdi_convert::raster::Decoder;
use reader::{Pdf, inflate};

fn info() -> Info<'static> {
    Info {
        created: None,
        // 2026-11-25 09:08:07 UTC.
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    }
}

// ---- made-up notes ----

/// The RTF of a note whose text is `text` (a paragraph; `\par` inside it breaks one).
fn rtf(text: &str) -> Vec<u8> {
    format!(
        "{{\\rtf1\\ansi\\ansicpg1252\\deff0{{\\fonttbl{{\\f0\\fnil\\fcharset0 Tahoma;}}}}\
         \\viewkind4\\uc1\\pard\\lang1033\\f0\\fs18 {text}\\par\r\n}}"
    )
    .into_bytes()
}

/// A note of `opacity` over a box `[left, top, right, bottom]` of 1/1000 inch, with `rtf`.
fn note_rtf(opacity: u8, [l, t, r, b]: [i32; 4], rtf: Vec<u8>) -> Note {
    let bounds = Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    };
    Note {
        bounds,
        hosted: bounds,
        transform: None,
        fill: 0x00FF_0000,
        opacity,
        rtf,
    }
}

fn note(opacity: u8, area: [i32; 4], text: &str) -> Note {
    note_rtf(opacity, area, rtf(text))
}

/// A note with no text at all.
fn bare(opacity: u8, area: [i32; 4]) -> Note {
    note_rtf(opacity, area, vec![])
}

// ---- the pages ----

/// A bilevel G4 page of `w` x `h` pixels at `dpi`, invented.
fn g4_page(w: usize, h: usize, dpi: u32) -> PageSpec {
    let img = Img::random(&mut Rng::new(7), w, h, 1, 4);
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&img).0;
    page.set(Entry::rational(282, dpi, 1))
        .set(Entry::rational(283, dpi, 1))
}

/// A page of 1200 x 1200 pixels at 300 dpi: 4000 units, 288 points, a side.
const SIDE: usize = 1200;

fn picture(marks: &[Mark]) -> (Vec<u8>, Vec<MarkFact>) {
    let file = build_tiff(&[g4_page(SIDE, SIDE, 300)]).bytes;
    let doc = Document::parse(&file).expect("a file");
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let (writer, facts, _) = writer
        .add_marked_page(&doc.pages[0], &mut decoder, &mut faces, |_| (), || marks)
        .unwrap();
    (writer.finish().unwrap(), facts)
}

/// A vector page of 1200 x 1200 pixels at 300 dpi with a filled box.
fn vector_page() -> (draw::Page, Vec<u8>, Grid) {
    let emf = emf_of(&[
        create_brush(1, 0, 0x0000_00FF, 0),
        word(37, 1),
        boxed(43, [50, 50, 300, 200]),
    ]);
    let mut reader = Reader::new();
    let mut walk = reader.records(&emf).unwrap();
    let sheet = Sheet {
        pixels: [SIDE as u32, SIDE as u32],
        width_pt: 288.0,
        height_pt: 288.0,
    };
    let page = draw::draw_page(&mut walk, Turn::None, sheet).unwrap();
    let grid = Grid {
        width: SIDE as u32,
        height: SIDE as u32,
        dpi_x: 300.0,
        dpi_y: 300.0,
    };
    (page, emf, grid)
}

fn vector(marks: &[Mark]) -> (Vec<u8>, Vec<MarkFact>) {
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let mut faces = Faces::default();
    let (page, emf, grid) = vector_page();
    let (writer, _, facts, _) = writer
        .add_marked_vector_page(page, emf, grid, &mut faces, || marks)
        .unwrap();
    (writer.finish().unwrap(), facts)
}

// ---- reading the PDF back ----

/// One text showing of a content stream: the font it is in, the matrices in force, and its text as
/// the font's ToUnicode map reads it.
#[derive(Debug)]
struct Shown {
    font: String,
    size: f64,
    /// The text matrix (`Tm`).
    tm: [f64; 6],
    /// The `cm`s of the graphics states open, the page's own flip first.
    cms: Vec<[f64; 6]>,
    /// The fill colour (`scn`) in force.
    fill: Vec<f64>,
    /// The graphics state (`gs`) in force, if any.
    gs: Option<String>,
    text: String,
    /// How many operators came before it.
    at: usize,
}

#[derive(Clone, Default)]
struct Gfx {
    cms: Vec<[f64; 6]>,
    fill: Vec<f64>,
    gs: Option<String>,
    font: String,
    size: f64,
}

enum Operand {
    Num(f64),
    Name(String),
    Str(Vec<u8>),
    Array(Vec<Operand>),
}

/// The operands and operators of a content stream (bytes as they are: strings may hold any).
fn tokens(content: &[u8]) -> Vec<Result<Operand, String>> {
    let mut out: Vec<Result<Operand, String>> = vec![];
    let mut arrays: Vec<Vec<Operand>> = vec![];
    let push =
        |arrays: &mut Vec<Vec<Operand>>, o: Operand, out: &mut Vec<_>| match arrays.last_mut() {
            Some(a) => a.push(o),
            None => out.push(Ok(o)),
        };
    let delimiter = |b: u8| b.is_ascii_whitespace() || b"/[]()<>".contains(&b);
    let mut i = 0;
    while i < content.len() {
        let b = content[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'(' {
            let (mut s, mut depth) = (vec![], 1);
            i += 1;
            while depth > 0 {
                let c = content[i];
                i += 1;
                match c {
                    b'\\' => {
                        let e = content[i];
                        i += 1;
                        match e {
                            b'0'..=b'7' => {
                                let mut v = u32::from(e - b'0');
                                for _ in 0..2 {
                                    if let Some(d @ b'0'..=b'7') = content.get(i) {
                                        v = v * 8 + u32::from(d - b'0');
                                        i += 1;
                                    }
                                }
                                s.push(v as u8);
                            }
                            b'n' => s.push(b'\n'),
                            b'r' => s.push(b'\r'),
                            b't' => s.push(b'\t'),
                            b'b' => s.push(8),
                            b'f' => s.push(12),
                            other => s.push(other),
                        }
                    }
                    b'(' => {
                        depth += 1;
                        s.push(c);
                    }
                    b')' => {
                        depth -= 1;
                        if depth > 0 {
                            s.push(c);
                        }
                    }
                    _ => s.push(c),
                }
            }
            push(&mut arrays, Operand::Str(s), &mut out);
        } else if b == b'[' {
            arrays.push(vec![]);
            i += 1;
        } else if b == b']' {
            let a = arrays.pop().expect("an array open");
            push(&mut arrays, Operand::Array(a), &mut out);
            i += 1;
        } else if b == b'/' {
            let end = (i + 1..content.len())
                .find(|&k| delimiter(content[k]))
                .unwrap_or(content.len());
            let name = String::from_utf8_lossy(&content[i + 1..end]).into_owned();
            push(&mut arrays, Operand::Name(name), &mut out);
            i = end;
        } else if b == b'<' || b == b'>' {
            i += 1;
        } else {
            let end = (i..content.len())
                .find(|&k| delimiter(content[k]))
                .unwrap_or(content.len());
            let word = String::from_utf8_lossy(&content[i..end]).into_owned();
            match word.parse::<f64>() {
                Ok(n) => push(&mut arrays, Operand::Num(n), &mut out),
                Err(_) => out.push(Err(word)),
            }
            i = end;
        }
    }
    out
}

fn six(operands: &[Operand]) -> [f64; 6] {
    let n: Vec<f64> = operands
        .iter()
        .filter_map(|o| match o {
            Operand::Num(n) => Some(*n),
            _ => None,
        })
        .collect();
    n.try_into().expect("six numbers")
}

/// The ToUnicode maps of a page's fonts, by resource name: code to text.
fn unicode_maps(pdf: &Pdf, page: &reader::Object) -> Vec<(String, Vec<(u16, String)>)> {
    let res = page.get("/Resources");
    let holder = if res.ends_with(" R") {
        pdf.at(res)
    } else {
        page
    };
    let fonts = holder.get("/Font");
    let mut out = vec![];
    for entry in fonts
        .trim_start_matches("<<")
        .trim_end_matches(">>")
        .split('/')
    {
        if entry.is_empty() {
            continue;
        }
        let (name, reference) = entry.split_once(' ').expect("a font entry");
        let cmap = pdf.at(pdf.at(reference).get("/ToUnicode"));
        let text = String::from_utf8(inflate(&cmap.stream)).unwrap();
        let mut map = vec![];
        let units = |hex: &str| -> String {
            let u: Vec<u16> = (0..hex.len())
                .step_by(4)
                .map(|k| u16::from_str_radix(&hex[k..k + 4], 16).unwrap())
                .collect();
            String::from_utf16_lossy(&u)
        };
        let mut section = "";
        for line in text.lines() {
            if line.ends_with("beginbfchar") {
                section = "char";
            } else if line.ends_with("beginbfrange") {
                section = "range";
            } else if line.starts_with("end") {
                section = "";
            } else if !section.is_empty() {
                let parts: Vec<&str> = line
                    .split_whitespace()
                    .map(|p| p.trim_matches(['<', '>']))
                    .collect();
                let code = |h: &str| u16::from_str_radix(h, 16).unwrap();
                if section == "char" {
                    map.push((code(parts[0]), units(parts[1])));
                } else {
                    let first = units(parts[2]).chars().next().unwrap() as u32;
                    for (k, c) in (code(parts[0])..=code(parts[1])).enumerate() {
                        map.push((c, char::from_u32(first + k as u32).unwrap().to_string()));
                    }
                }
            }
        }
        out.push((name.to_owned(), map));
    }
    out
}

/// Every text showing of the first page, and its operators in order.
fn shown(pdf: &Pdf) -> (Vec<Shown>, Vec<String>) {
    let page = pdf.pages()[0];
    let maps = unicode_maps(pdf, page);
    let bytes = inflate(&pdf.content_of(page).stream);
    let (mut now, mut stack) = (Gfx::default(), vec![]);
    let (mut operands, mut tm) = (vec![], [0.0; 6]);
    let (mut shown, mut ops) = (vec![], vec![]);
    for token in tokens(&bytes) {
        let op = match token {
            Ok(o) => {
                operands.push(o);
                continue;
            }
            Err(op) => op,
        };
        let numbers: Vec<f64> = operands
            .iter()
            .filter_map(|o| match o {
                Operand::Num(n) => Some(*n),
                _ => None,
            })
            .collect();
        match op.as_str() {
            "q" => stack.push(now.clone()),
            "Q" => now = stack.pop().expect("a state saved"),
            "cm" => now.cms.push(six(&operands)),
            "scn" => now.fill = numbers.clone(),
            "gs" => {
                if let Some(Operand::Name(n)) = operands.last() {
                    now.gs = Some(n.clone());
                }
            }
            "Tf" => {
                if let (Some(Operand::Name(n)), Some(size)) = (operands.first(), numbers.first()) {
                    now.font = n.clone();
                    now.size = *size;
                }
            }
            "Tm" => tm = six(&operands),
            "Tj" | "TJ" => {
                let mut codes = vec![];
                let mut take = |o: &Operand| {
                    if let Operand::Str(s) = o {
                        codes.extend_from_slice(s);
                    }
                };
                for o in &operands {
                    match o {
                        Operand::Array(a) => a.iter().for_each(&mut take),
                        other => take(other),
                    }
                }
                let map = &maps
                    .iter()
                    .find(|(n, _)| *n == now.font)
                    .expect("its font")
                    .1;
                let text = codes
                    .chunks(2)
                    .map(|c| {
                        let code = u16::from_be_bytes([c[0], c[1]]);
                        match map.iter().find(|(k, _)| *k == code) {
                            Some((_, t)) => t.clone(),
                            None => "\u{FFFD}".to_owned(),
                        }
                    })
                    .collect();
                shown.push(Shown {
                    font: now.font.clone(),
                    size: now.size,
                    tm,
                    cms: now.cms.clone(),
                    fill: now.fill.clone(),
                    gs: now.gs.clone(),
                    text,
                    at: ops.len(),
                });
            }
            _ => {}
        }
        ops.push(op);
        operands.clear();
    }
    (shown, ops)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-3, "{a} is not {b}");
}

/// The text of every showing, in order.
fn texts(shown: &[Shown]) -> Vec<&str> {
    shown.iter().map(|s| s.text.as_str()).collect()
}

/// A page's one note: `(its fact, what is shown, the operators)`, picture page then vector page.
fn both(note: Note) -> Vec<(MarkFact, Vec<Shown>, Vec<String>)> {
    let marks = [Mark::Note(note)];
    [picture(&marks), vector(&marks)]
        .into_iter()
        .map(|(bytes, mut facts)| {
            let (s, ops) = shown(&Pdf::parse(bytes));
            (facts.remove(0), s, ops)
        })
        .collect()
}

fn fact(f: &MarkFact) -> &mdi_convert::pdf::NoteFact {
    f.note.as_deref().expect("a text note's fact")
}

// ---- the text is there ----

#[test]
fn the_text_is_in_the_pdf_black_after_the_fill_at_every_opacity() {
    for opacity in [0, 128, 255] {
        for (f, s, ops) in both(note(opacity, [100, 100, 1100, 600], "made up words")) {
            assert_eq!(f.outcome, Outcome::Drawn);
            assert!(fact(&f).drawn(), "opacity {opacity}");
            assert_eq!(fact(&f).text.as_deref(), Some("made up words\n"));
            assert_eq!(texts(&s), ["made up words"], "opacity {opacity}");
            let t = &s[0];
            assert_eq!(t.fill, [0.0, 0.0, 0.0], "black");
            assert_eq!(t.gs, None, "opaque: no graphics state");
            near(t.size, 9.0);
            let fills = ops.iter().rposition(|o| o == "f");
            match (opacity, fills) {
                (0, fills) => {
                    // The invisible box has no fill (a vector page's own box has one before).
                    assert!(fills.is_none_or(|k| k < ops.iter().position(|o| o == "BT").unwrap()));
                }
                (_, Some(k)) => assert!(k < t.at, "the text comes after the fill"),
                (_, None) => panic!("opacity {opacity} has a fill"),
            }
        }
    }
}

#[test]
fn the_first_baseline_is_125_units_down_and_each_next_151_further() {
    // Three paragraphs, the middle one empty: it is an empty line, which shows nothing.
    let n = note(255, [100, 100, 1100, 1100], "alpha\\par\\par gamma");
    for (f, s, _) in both(n.clone()) {
        assert_eq!(fact(&f).lines, 3);
        assert_eq!(fact(&f).text.as_deref(), Some("alpha\n\ngamma\n"));
        assert_eq!(texts(&s), ["alpha", "gamma"]);
        // 130 units across, 225 and 527 down: 0.072 point a unit; the page is flipped by its own cm.
        for (shown, y) in s.iter().zip([225.0, 225.0 + 2.0 * 151.0]) {
            assert_eq!(shown.tm[..4], [1.0, 0.0, 0.0, -1.0]);
            near(shown.tm[4], 130.0 * 0.072);
            near(shown.tm[5], y * 0.072);
        }
    }
}

#[test]
fn a_long_word_breaks_between_characters_and_words_at_spaces() {
    // A room of 300 units (the box 360 wide, 30 in each side) holds two m (104 units each), not three.
    let n = note(255, [100, 100, 460, 2000], "mmmmmmmmmmm");
    for (f, s, _) in both(n) {
        assert_eq!(fact(&f).lines, 6);
        assert_eq!(texts(&s), ["mm", "mm", "mm", "mm", "mm", "m"]);
        for (k, shown) in s.iter().enumerate() {
            near(shown.tm[5], (225.0 + 151.0 * k as f64) * 0.072);
        }
    }
    // Each word of "mm mm mm" on its own line: the spaces at a break take no room.
    let n = note(255, [100, 100, 460, 2000], "mm mm mm");
    for (_, s, _) in both(n) {
        assert_eq!(texts(&s), ["mm", "mm", "mm"]);
    }
}

#[test]
fn a_scaled_note_carries_both_factors_in_the_texts_matrix() {
    let mut n = note(255, [100, 100, 1100, 600], "scaled words");
    n.transform = Some(Scale {
        sx: 0.581,
        dx: 40.0,
        sy: 0.792,
        dy: 60.0,
    });
    for (f, s, _) in both(n) {
        assert!(fact(&f).drawn());
        assert_eq!(texts(&s), ["scaled words"]);
        let t = &s[0];
        // krilla multiplies the page's flip (y down, 288 points high) and the note's matrix into
        // the one `cm`; the line is laid out as without it.
        assert_eq!(t.cms.len(), 1, "{:?}", t.cms);
        let m = t.cms[0];
        near(m[0], 0.581);
        near(m[3], -0.792);
        assert_eq!((m[1], m[2]), (0.0, 0.0));
        near(m[4], 40.0 * 0.072);
        near(m[5], 288.0 - 60.0 * 0.072);
        near(t.tm[4], 130.0 * 0.072);
        near(t.tm[5], 225.0 * 0.072);
    }
}

#[test]
fn lines_past_the_box_are_drawn_and_the_overflow_is_reported() {
    let say = |f: &MarkFact| fact(f).overflow.as_ref().map(|o| o.as_str());
    // Four lines in a box of 200 units: the box.
    for (f, s, _) in both(note(255, [100, 100, 1100, 300], "a\\par b\\par c\\par d")) {
        assert_eq!((say(&f), fact(&f).lines), (Some("box"), 4));
        assert_eq!(texts(&s), ["a", "b", "c", "d"]);
    }
    // A box at the page's foot (the page is 4000 units): the lines run off the page.
    for (f, s, _) in both(note(255, [100, 3800, 1100, 3900], "a\\par b\\par c")) {
        assert_eq!(say(&f), Some("page"));
        assert_eq!(texts(&s), ["a", "b", "c"]);
    }
    // One line in a tall box.
    for (f, s, _) in both(note(255, [100, 100, 1100, 1100], "a")) {
        assert_eq!(say(&f), Some("none"));
        assert_eq!(texts(&s), ["a"]);
    }
}

#[test]
fn a_character_the_font_lacks_is_the_missing_glyph_and_reported() {
    // U+4E00 is in no bundled face.
    for (f, s, ops) in both(note(255, [100, 100, 1100, 600], "a\\u19968?b")) {
        assert!(fact(&f).drawn());
        assert_eq!(fact(&f).missing, 1);
        assert_eq!(fact(&f).text.as_deref(), Some("a\u{4E00}b\n"));
        // Three showings: a, the blank font's glyph, b; the frame is one even-odd fill before.
        assert_eq!(s.len(), 3, "{s:?}");
        assert_eq!(texts(&s).concat(), "a\u{4E00}b", "{s:?}");
        assert_ne!(s[0].font, s[1].font, "the blank font draws it");
        let frame = ops.iter().rposition(|o| o == "f*").expect("the frame");
        assert!(frame < s[0].at);
    }
}

// ---- the caps ----

/// A note in a box 3100 units wide whose text is `n - 1` letters and the paragraph's end: `n` characters
/// (a box this wide keeps the lines few and the numbers small).
fn chars(n: usize, area: [i32; 4], letter: &str) -> Note {
    note(255, area, &letter.repeat(n - 1))
}

/// One PDF of picture pages, each with its marks, and each page's facts.
fn pages(marks: &[Vec<Mark>]) -> (Vec<u8>, Vec<Vec<MarkFact>>) {
    pages_of(SIDE, marks)
}

/// As `pages`, each page `side` pixels a side at 300 dpi (a small page is quick to decode).
fn pages_of(side: usize, marks: &[Vec<Mark>]) -> (Vec<u8>, Vec<Vec<MarkFact>>) {
    let spec = g4_page(side, side, 300);
    let file = build_tiff(&vec![spec; marks.len()]).bytes;
    let doc = Document::parse(&file).expect("a file");
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let mut writer = Writer::new(&info(), Budget::new()).unwrap();
    let mut all = vec![];
    for (page, marks) in doc.pages.iter().zip(marks) {
        let (w, facts, _) = writer
            .add_marked_page(page, &mut decoder, &mut faces, |_| (), || marks)
            .unwrap();
        writer = w;
        all.push(facts);
    }
    (writer.finish().unwrap(), all)
}

/// A note's text left out: why, and that its fill stays (a fill is a path painted `f`).
fn left_out(f: &MarkFact, why: &str) {
    let n = fact(f);
    assert!(!n.drawn());
    assert_eq!(n.text, None);
    assert_eq!(n.left_out.map(|(fault, _)| fault), Some(Fault::Work));
    assert_eq!(n.left_out.map(|(_, w)| w), Some(why));
    assert_eq!(
        f.outcome,
        Outcome::LeftOut {
            fault: Fault::Work,
            detail: n.left_out.unwrap().1
        }
    );
}

const PAGE_CAP: usize = limits::MAX_PAGE_NOTE_CHARS as usize;
const FILE_CAP: usize = limits::MAX_FILE_NOTE_CHARS as usize;
const CUT_AT: usize = mdi_convert::marks::rtf::MAX_CHARS;
const PAGE_WHY: &str = "the page's note text (50 000 characters)";
const FILE_WHY: &str = "the file's note text (10 000 000 characters)";
const CUT_WHY: &str = "a note's text past 1 000 000 characters";

#[test]
fn past_the_pages_characters_the_text_is_left_out_and_the_fill_kept() {
    // The first note is exactly the cap (49 999 letters and a paragraph's end): not past it, drawn.
    // The second, two characters, is past it; the next page starts again.
    let marks = vec![
        vec![
            Mark::Note(chars(PAGE_CAP, [0, 0, 3100, 100], "i")),
            Mark::Note(chars(2, [0, 200, 3100, 300], "x")),
        ],
        vec![Mark::Note(chars(2, [0, 200, 3100, 300], "x"))],
    ];
    let (bytes, facts) = pages(&marks);
    assert!(fact(&facts[0][0]).drawn());
    assert_eq!(
        fact(&facts[0][0]).text.as_ref().map(String::len),
        Some(PAGE_CAP)
    );
    left_out(&facts[0][1], PAGE_WHY);
    assert!(fact(&facts[1][0]).drawn(), "a new page, a new total");
    // The page's text holds the first note's letters and not the second's x; both fills are there.
    let (s, ops) = shown(&Pdf::parse(bytes));
    assert_eq!(s.iter().map(|s| s.text.len()).sum::<usize>(), PAGE_CAP - 1);
    assert!(s.iter().all(|s| s.text.chars().all(|c| c == 'i')));
    assert_eq!(ops.iter().filter(|o| *o == "f").count(), 2, "two fills");
}

#[test]
fn one_note_past_the_pages_characters_leaves_out_the_pages_later_text() {
    // 50 001 characters, under the reader's cut: the page's cap, not `cut`; the next note of the
    // page is left out too, and its fill kept.
    let marks = [
        Mark::Note(chars(PAGE_CAP + 1, [0, 0, 3100, 100], "i")),
        Mark::Note(chars(2, [0, 200, 3100, 300], "x")),
    ];
    let (bytes, facts) = picture(&marks);
    left_out(&facts[0], PAGE_WHY);
    left_out(&facts[1], PAGE_WHY);
    let (s, ops) = shown(&Pdf::parse(bytes));
    assert!(s.is_empty());
    assert_eq!(ops.iter().filter(|o| *o == "f").count(), 2);
}

#[test]
fn a_notes_text_past_a_million_characters_is_cut_and_left_alone() {
    // 1 000 001 characters: the reader stops at 1 000 000 and says `cut`; nothing is drawn, and the
    // next note goes on as if the page had no charge.
    const { assert!(CUT_AT > PAGE_CAP) };
    let marks = [
        Mark::Note(chars(CUT_AT + 1, [0, 0, 3100, 100], "i")),
        Mark::Note(chars(2, [0, 200, 3100, 300], "x")),
    ];
    let (bytes, facts) = picture(&marks);
    left_out(&facts[0], CUT_WHY);
    assert!(!fact(&facts[0]).reasons.is_empty());
    assert!(fact(&facts[1]).drawn());
    let (s, ops) = shown(&Pdf::parse(bytes));
    assert_eq!(texts(&s), ["x"]);
    assert_eq!(ops.iter().filter(|o| *o == "f").count(), 2);
}

#[test]
fn a_cut_notes_text_is_work_under_a_scale_of_0_too() {
    // §3c step (2): the reader's `cut` is met before the transform, so a scale of 0 does not hide it.
    let mut cut = chars(CUT_AT + 1, [0, 0, 3100, 100], "i");
    cut.transform = Some(Scale {
        sx: 0.0,
        dx: 0.0,
        sy: 1.0,
        dy: 0.0,
    });
    let (_, facts) = picture(&[Mark::Note(cut)]);
    left_out(&facts[0], CUT_WHY);
}

#[test]
fn past_the_files_characters_no_later_text_is_drawn_but_every_fill_is() {
    // 200 pages of exactly the page's cap: the file's cap, not past it. The next page's note is.
    // The file's cap needs every character drawn, so this is the smallest input that reaches it.
    let full = FILE_CAP / PAGE_CAP;
    assert_eq!(full * PAGE_CAP, FILE_CAP);
    let mut marks: Vec<Vec<Mark>> = (0..full)
        .map(|_| vec![Mark::Note(chars(PAGE_CAP, [0, 0, 3100, 100], "i"))])
        .collect();
    marks.push(vec![Mark::Note(chars(2, [0, 0, 3100, 100], "x"))]);
    // Pages of 16 pixels: their pictures cost next to nothing, the notes' text is what is timed.
    let (bytes, facts) = pages_of(16, &marks);
    for page in &facts[..full] {
        assert!(fact(&page[0]).drawn());
    }
    left_out(&facts[full][0], FILE_WHY);
    let pdf = Pdf::parse(bytes);
    assert_eq!(pdf.pages().len(), full + 1);
}

// ---- pages that have no text are as they were ----

fn pen(points: &[[f64; 2]]) -> Mark {
    Mark::Stroke(Stroke {
        tool: Tool::Pen,
        colour: 0x0000_00FF,
        width: 15,
        height: 15,
        points: points.to_vec(),
        bounds: Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    })
}

/// FNV-1a, 64 bits.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The page's inflated content stream and the whole file, as a length and a hash each.
fn digest(bytes: Vec<u8>) -> String {
    let pdf = Pdf::parse(bytes.clone());
    let page = pdf.pages()[0];
    let c = inflate(&pdf.content_of(page).stream);
    // The file without what depends on the program's version (`versionless`), so the pin holds
    // across releases and still moves at any other change; the pins were set at 0.1.0.
    let bytes = reader::versionless(&bytes);
    format!(
        "content {}:{:016x} file {}:{:016x}",
        c.len(),
        fnv(&c),
        bytes.len(),
        fnv(&bytes)
    )
}

/// Notes with no text (none at all, and an RTF of an empty paragraph), the same fills, in a mix
/// with strokes.
fn textless() -> Vec<Mark> {
    vec![
        pen(&[[100.0, 100.0], [400.0, 700.0]]),
        Mark::Note(bare(0, [100, 100, 1100, 600])),
        Mark::Note(bare(128, [200, 200, 1200, 700])),
        Mark::Note(bare(255, [300, 300, 1300, 800])),
        Mark::Note(note(128, [400, 400, 1400, 900], "")),
        Mark::Note(note(0, [500, 500, 1500, 1000], "")),
        pen(&[[500.0, 100.0], [900.0, 300.0]]),
    ]
}

/// The file hashes are of `versionless` bytes (the whole-file hashes they replaced were proved equal at 0.1.0).
/// What `git archive ffd3915` (the commit before notes' text was drawn) gives for the same pages,
/// by `digest`; the same code ran there with `add_marked_page` and `add_marked_vector_page` as they
/// were (no `faces`).
const AS_BEFORE: [(&str, &str); 4] = [
    (
        "picture, no marks",
        "content 28:83206c244182d963 file 153627:b85a8727e8494c48",
    ),
    (
        "picture, notes with no text",
        "content 501:ea12c48507290c4f file 153965:3cecb15e5fb89a85",
    ),
    (
        "vector, no marks",
        "content 224:f2ad2a66e6dba499 file 5539:77b3e90121f20db1",
    ),
    (
        "vector, notes with no text",
        "content 697:a0c3ab9d81dcd271 file 5761:c88f28a629df90c9",
    ),
];

#[test]
fn pages_with_no_note_text_are_byte_for_byte_as_before_the_text_was_drawn() {
    let digests = [
        digest(pages(&[vec![]]).0),
        digest(pages(&[textless()]).0),
        digest(vector(&[]).0),
        digest(vector(&textless()).0),
    ];
    for ((name, _), now) in AS_BEFORE.iter().zip(&digests) {
        eprintln!("{name}: {now}");
    }
    for ((name, was), now) in AS_BEFORE.iter().zip(&digests) {
        assert_eq!(*was, now, "{name}");
    }
}

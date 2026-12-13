//! The whole-file pre-pass (spec 0001 §3a, "A missing or damaged embedded font"): a missing face's
//! letters are the mirror rule over the codes the whole file's records use of it, so page 1 reads
//! as the codes of a later page make the face. Made-up files through `convert::convert`, the PDF
//! read back by the tests' own reader (the fonts' ToUnicode maps). No real data: every file, text
//! and font name here is invented.

mod common;
mod enc;
#[path = "common/json.rs"]
mod json;
#[path = "common/pdf.rs"]
mod reader;

use std::time::{Duration, UNIX_EPOCH};

use common::{PageSpec, build_tiff};
use enc::emf::{emf_of, text_out, word};
use mdi_convert::container::Document;
use mdi_convert::convert::{Options, Outcome, convert, prepass};
use mdi_convert::date::Moment;
use mdi_convert::font::{Faces, Letters};
use mdi_convert::render::{RenderOptions, Rendered, render};
use reader::{Pdf, inflate};

/// Byte 0xE9 by the mirror rule (b = 0x120 - low byte): é in Windows-1252, È in Mac Roman.
const E9: u16 = 0xF037;
/// Byte 0xC9: É in Windows-1252, … in Mac Roman, a byte only a Mac Roman face draws.
const C9: u16 = 0xF057;

fn options() -> Options {
    Options {
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
        search: None,
    }
}

/// A 34719 page of one text in a face asking for an embedded font (clip precision 128) that the
/// file does not have (no tag 37680): its letters by the mirror rule, in a substitute.
fn page_of(code: u16) -> PageSpec {
    let mut font = enc::emf::font(1, "Made Up Face");
    font[37] = 0x80;
    let emf = emf_of(&[font, word(37, 1), text_out(&[0x41, code], None, 0)]);
    let mut page = PageSpec::new(34719, 100, 100, 0);
    page.strip = enc::emf::strip(&emf);
    page
}

/// Every text the ToUnicode maps of PDF page `i`'s fonts give a code.
fn unicode_texts(pdf: &Pdf, i: usize) -> Vec<String> {
    let page = pdf.pages()[i];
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
        .filter(|e| !e.is_empty())
    {
        let (_, reference) = entry.split_once(' ').expect("a font entry");
        let cmap = pdf.at(pdf.at(reference).get("/ToUnicode"));
        let text = String::from_utf8(inflate(&cmap.stream)).unwrap();
        let mut section = "";
        for line in text.lines() {
            if line.ends_with("beginbfchar") {
                section = "char";
            } else if line.starts_with("end") || line.ends_with("beginbfrange") {
                section = "";
            } else if section == "char" {
                let hex = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .trim_matches(['<', '>']);
                let units: Vec<u16> = (0..hex.len())
                    .step_by(4)
                    .map(|k| u16::from_str_radix(&hex[k..k + 4], 16).unwrap())
                    .collect();
                out.push(String::from_utf16_lossy(&units));
            }
        }
    }
    out
}

/// The file converted: page 1's PDF texts and each vector page's `emf_text`.
fn run(pages: &[PageSpec]) -> (Vec<String>, Vec<String>) {
    let file = build_tiff(pages).bytes;
    let done = convert(&file, options()).expect("no bug");
    assert_eq!(done.outcome, Outcome::Converted);
    let pdf = Pdf::parse(done.pdf.expect("a PDF"));
    let report = json::parse(&done.report).unwrap();
    let texts = report
        .get("pages")
        .arr()
        .iter()
        .filter(|p| p.get("kind").str() == "vector")
        .map(|p| p.get("emf_text").arr()[0].str().to_owned())
        .collect();
    (unicode_texts(&pdf, 0), texts)
}

#[test]
fn alone_page_1_reads_windows_1252() {
    let (unicode, texts) = run(&[page_of(E9)]);
    assert_eq!(texts, ["Aé"]);
    assert!(unicode.iter().any(|t| t == "é"), "{unicode:?}");
    assert!(!unicode.iter().any(|t| t == "È"), "{unicode:?}");
}

#[test]
fn a_later_pages_codes_make_page_1_mac_roman() {
    // Page 2 alone decides the face: by codes seen so far page 1 would be Windows-1252.
    let (unicode, texts) = run(&[page_of(E9), page_of(C9)]);
    assert_eq!(texts, ["AÈ", "A…"]);
    assert!(unicode.iter().any(|t| t == "È"), "{unicode:?}");
    assert!(!unicode.iter().any(|t| t == "é"), "{unicode:?}");
}

#[test]
fn a_picture_page_between_does_not_stop_the_pre_pass() {
    let mut g4 = PageSpec::new(4, 16, 16, 0);
    let img = enc::Img::random(&mut enc::Rng::new(3), 16, 16, 1, 4);
    g4.strip = enc::g4::encode(&img).0;
    let (unicode, texts) = run(&[page_of(E9), g4, page_of(C9)]);
    assert_eq!(texts, ["AÈ", "A…"]);
    assert!(unicode.iter().any(|t| t == "È"), "{unicode:?}");
}

/// Page `code`'s strip cut in half: its inflate refuses.
fn cut_page(code: u16) -> PageSpec {
    let mut bad = page_of(code);
    bad.strip.truncate(bad.strip.len() / 2);
    bad
}

/// The missing face's table after the pre-pass alone over `pages`.
fn prepass_letters(pages: &[PageSpec]) -> Letters {
    let file = build_tiff(pages).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut faces = Faces::default();
    prepass(&doc, &mut faces);
    faces.note_codes(&name("Made Up Face"), [])
}

fn name(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn a_page_the_pre_pass_cannot_walk_is_passed_over_and_the_draw_still_refuses_there() {
    // Page 2's strip is cut: the pre-pass passes over it and reads page 3's C9; the draw refuses
    // the file at page 2, as it did when the pre-pass stopped there.
    let pages = [page_of(E9), cut_page(E9), page_of(C9)];
    assert_eq!(prepass_letters(&pages), Letters::MacRoman);
    assert_eq!(
        prepass_letters(&[page_of(E9), cut_page(E9)]),
        Letters::Windows1252
    );
    let file = build_tiff(&pages).bytes;
    let done = convert(&file, options()).expect("no bug");
    assert_eq!(done.outcome, Outcome::Refused);
    let report = json::parse(&done.report).unwrap();
    let refusal = report.get("refusal");
    assert_eq!(refusal.get("page").u64(), 2);
    assert_eq!(refusal.get("code").str(), "zlib");
    // The same refusal as of the file without page 3, which no pre-pass can change.
    let alone = convert(&build_tiff(&pages[..2]).bytes, options()).expect("no bug");
    assert_eq!(done.refusal, alone.refusal);
}

/// Page `n` of `pages` rendered at 300 dpi: its PNG.
fn png(pages: &[PageSpec], n: u32) -> Vec<u8> {
    let file = build_tiff(pages).bytes;
    let options = RenderOptions {
        page: n,
        dpi: 300,
        search: None,
    };
    match render(&file, options).expect("no bug") {
        Rendered::Png(png) => png,
        other => panic!("{other:?}"),
    }
}

#[test]
fn render_runs_the_pre_pass_and_passes_over_a_page_it_cannot_walk() {
    // Page 1 alone draws byte 0xE9 as é (Windows-1252); with page 3's C9 the face is Mac Roman
    // and page 1 draws È, though page 2 is cut (render draws page 1 and 3 alone and succeeds).
    let good = [page_of(E9), page_of(E9), page_of(C9)];
    let bad = [page_of(E9), cut_page(E9), page_of(C9)];
    let first = png(&good, 1);
    assert_ne!(first, png(&[page_of(E9)], 1), "page 3's codes reach page 1");
    assert_eq!(png(&bad, 1), first);
    assert_eq!(png(&bad, 3), png(&good, 3));
}

/// A 34719 page of the texts `rs` (EMF records).
fn page_of_records(rs: &[Vec<u8>]) -> PageSpec {
    let mut page = PageSpec::new(34719, 100, 100, 0);
    page.strip = enc::emf::strip(&emf_of(rs));
    page
}

/// The missing face "Made Up Face" at handle `h`.
fn missing(h: u32) -> Vec<u8> {
    let mut font = enc::emf::font(h, "Made Up Face");
    font[37] = 0x80;
    font
}

/// Every vector page's `emf_text`, all of them, page by page.
fn all_texts(pages: &[PageSpec]) -> Vec<Vec<String>> {
    let file = build_tiff(pages).bytes;
    let done = convert(&file, options()).expect("no bug");
    assert_eq!(done.outcome, Outcome::Converted);
    let report = json::parse(&done.report).unwrap();
    report
        .get("pages")
        .arr()
        .iter()
        .map(|p| {
            p.get("emf_text")
                .arr()
                .iter()
                .map(|t| t.str().to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn faces_of_no_code_take_no_slot_so_a_missing_face_keeps_one_reading() {
    // 4096 made-up faces asking for an embedded font, each a text of no F0xx code, then the
    // missing face on two pages: it still reads Mac Roman on both.
    let mut rs = vec![];
    for i in 0..4096 {
        let mut filler = enc::emf::font(1, &format!("Filler {i}"));
        filler[37] = 0x80;
        rs.push(filler);
        rs.extend([word(37, 1), text_out(&[0x41], None, 0)]);
        rs.extend([word(37, 0x8000_000D), word(40, 1)]);
    }
    rs.extend([missing(2), word(37, 2), text_out(&[0x41, E9], None, 0)]);
    let second = page_of_records(&[missing(1), word(37, 1), text_out(&[0x41, C9], None, 0)]);
    let texts = all_texts(&[page_of_records(&rs), second]);
    assert_eq!(texts[0].len(), 4097);
    assert_eq!(texts[0].last().map(String::as_str), Some("AÈ"));
    assert_eq!(texts[1], ["A…"]);
}

#[test]
fn a_symbol_or_plain_logfont_of_the_same_name_does_not_change_the_missing_faces_letters() {
    // The missing face's E9, then a LOGFONT of its name that the draw does not take as missing
    // (a symbol one, charset 2; a plain one, clip precision 0) with C9: still Windows-1252.
    let mut symbol = enc::emf::font(2, "Made Up Face");
    symbol[35] = 2;
    symbol[37] = 0x80;
    let plain = enc::emf::font(2, "Made Up Face");
    for other in [symbol, plain] {
        let rs = [
            missing(1),
            word(37, 1),
            text_out(&[0x41, E9], None, 0),
            other,
            word(37, 2),
            text_out(&[C9], None, 0),
        ];
        assert_eq!(all_texts(&[page_of_records(&rs)])[0][0], "Aé");
    }
}

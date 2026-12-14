//! The whole-file driver and its report (spec 0001 §5, §7): made-up files through
//! `convert::convert`, the report read back by a strict JSON reader, the PDF by the tests' own.
//! No real data: every file, text and font name here is invented.

mod common;
mod enc;
#[path = "common/json.rs"]
mod json;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;
#[path = "common/pdf.rs"]
mod reader;

use std::time::{Duration, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{emf_of, font, text_out, word};
use enc::marks::{segment, tag_of_xml, three_nodes};
use enc::textlayer::{Body, text_value};
use enc::{Img, Rng, g4};
use json::Value;
use mdi_convert::convert::{Converted, Options, Outcome, convert};
use mdi_convert::date::Moment;
use mdi_convert::report::sha256::{Sha256, hex};
use ptc_page::ptc_page;
use reader::{Pdf, image_of, page_image_of, read_image};

/// 2026-11-25 09:08:07 UTC.
fn options() -> Options {
    Options {
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
        search: None,
    }
}

fn sha(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex(&h.finish())
}

/// The file converted, and its report parsed (it must be JSON).
fn run(file: &[u8]) -> (Converted, Value) {
    let done = convert(file, options()).expect("no bug");
    let report = json::parse(&done.report).unwrap_or_else(|e| panic!("not JSON: {e}"));
    (done, report)
}

/// A bilevel G4 page of `w` x `h`, invented.
fn g4_page(w: usize, h: usize) -> PageSpec {
    let img = Img::random(&mut Rng::new(7), w, h, 1, 4);
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&img).0;
    page
}

/// A 34719 page of `emf`, 100 x 100 at 300 dpi.
fn vector_page(emf: &[u8]) -> PageSpec {
    let mut page = PageSpec::new(34719, 100, 100, 0);
    page.strip = enc::emf::strip(emf);
    page
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The keys of every page, in §5's order.
const PAGE_KEYS: [&str; 20] = [
    "page",
    "kind",
    "compression",
    "pixels",
    "dpi",
    "turn",
    "text_layer",
    "words_moved",
    "words_skipped",
    "image",
    "marks",
    "emf",
    "unsupported",
    "unkeyed",
    "no_unicode",
    "missing_glyphs",
    "outside_page",
    "emf_text",
    "modi_text",
    "fonts",
];

/// Every top-level key in §5's order.
const TOP_KEYS: [&str; 13] = [
    "report_version",
    "contract",
    "tool",
    "version",
    "input",
    "result",
    "font_search",
    "modi_text_cut",
    "refusal",
    "output",
    "pdf",
    "dates",
    "pages",
];

fn check_top(file: &[u8], report: &Value, result: &str) {
    assert_eq!(report.keys(), TOP_KEYS);
    assert_eq!(report.get("report_version").u64(), 2);
    assert_eq!(report.get("contract").u64(), 1);
    assert_eq!(report.get("tool").str(), "mdi-convert");
    assert_eq!(report.get("version").str(), env!("CARGO_PKG_VERSION"));
    assert_eq!(report.get("result").str(), result);
    let input = report.get("input");
    assert_eq!(input.get("bytes").u64(), file.len() as u64);
    assert_eq!(input.get("sha256").str(), sha(file));
}

#[test]
fn a_vector_page_with_a_text_record_reports_its_text_font_and_records() {
    let emf = emf_of(&[
        font(1, "Arial"),
        word(37, 1),
        text_out(&units("Made up"), None, 0),
    ]);
    let file = build_tiff(&[vector_page(&emf)]).bytes;
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Converted);
    check_top(&file, &report, "converted");
    let pdf = done.pdf.as_ref().expect("a PDF");
    let o = report.get("output");
    assert_eq!(o.get("units").u64(), 1);
    assert_eq!(o.get("bytes").u64(), pdf.len() as u64);
    assert_eq!(o.get("sha256").str(), sha(pdf));
    assert_eq!(report.get("pdf").get("profile").str(), "PDF/A-2u");
    assert!(report.get("font_search").is_null(), "no search given");
    let dates = report.get("dates");
    assert_eq!(dates.get("created_from").str(), "conversion");
    assert_eq!(dates.get("created").str(), "2026-11-25T09:08:07+00:00");
    assert_eq!(dates.get("modified").str(), "2026-11-25T09:08:07+00:00");

    let page = &report.get("pages").arr()[0];
    assert_eq!(page.keys(), PAGE_KEYS);
    assert_eq!(page.get("page").u64(), 1);
    assert_eq!(page.get("kind").str(), "vector");
    assert_eq!(page.get("compression").u64(), 34719);
    assert_eq!(page.get("text_layer").str(), "emf");
    assert!(page.get("image").is_null() && page.get("marks").is_null());
    let e = page.get("emf");
    assert_eq!(e.get("bytes").u64(), emf.len() as u64);
    assert_eq!(e.get("records").u64(), e.get("records_claimed").u64());
    assert_eq!(e.get("records").u64(), 5, "header, font, select, text, EOF");
    let texts: Vec<&str> = page.get("emf_text").arr().iter().map(Value::str).collect();
    assert_eq!(texts, ["Made up"]);
    let fonts = page.get("fonts").arr();
    assert_eq!(fonts.len(), 1);
    assert_eq!(fonts[0].get("emf_name").str(), "Arial");
    assert_eq!(fonts[0].get("found").str(), "substitute");
    assert_eq!(fonts[0].get("used").str(), "Liberation Sans");
    assert!(page.get("modi_text").is_null());
}

/// The SHA-256 of the image of PDF page `i`, read back, and its stream's length.
fn image_back(pdf: &[u8], i: usize) -> (String, u64) {
    let pdf = Pdf::parse(pdf.to_vec());
    let pages = pdf.pages();
    let image = image_of(&pdf, pages[i]);
    let mut h = Sha256::new();
    read_image(&pdf, image, |row| h.update(row));
    (hex(&h.finish()), image.stream.len() as u64)
}

#[test]
fn a_picture_page_s_pixels_hash_is_the_image_read_back() {
    let pages = [
        ptc_page(3, 40, 24, 3),
        ptc_page(5, 33, 17, 1),
        g4_page(61, 17),
    ];
    let file = build_tiff(&pages).bytes;
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Converted);
    check_top(&file, &report, "converted");
    let pdf = done.pdf.expect("a PDF");
    let got = report.get("pages").arr();
    assert_eq!(got.len(), 3);
    for (i, (page, kind)) in got.iter().zip(["ptc", "ptc-grey", "g4"]).enumerate() {
        assert_eq!(page.keys(), PAGE_KEYS);
        assert_eq!(page.get("kind").str(), kind);
        assert!(page.get("emf").is_null() && page.get("emf_text").is_null());
        let image = page.get("image");
        let (hash, stored) = image_back(&pdf, i);
        assert_eq!(image.get("pixels_sha256").str(), hash, "page {}", i + 1);
        assert_eq!(image.get("stored_bytes").u64(), stored, "page {}", i + 1);
        assert_eq!(
            image.get("strip_bytes").u64(),
            pages[i].strip.len() as u64,
            "page {}",
            i + 1
        );
        let (components, bits) = match kind {
            "ptc" => (3, 8),
            "ptc-grey" => (1, 8),
            _ => (1, 1),
        };
        assert_eq!(image.get("components").u64(), components);
        assert_eq!(image.get("bits").u64(), bits);
        assert_eq!(page.get("text_layer").str(), "none");
    }
}

#[test]
fn a_picture_page_with_a_layer_and_marks_reports_both() {
    // Ten words, the fifth's own box wholly off the page: it is drawn in its line's box (moved),
    // and one word in ten outside keeps the layer.
    let text = "made up words of a\r\nlayer on two lines here\n";
    let mut body = Body::new(text);
    body.word_boxes[4] = [1300, 10, 1340, 30];
    let page = g4_page(1200, 1200)
        .add(Entry::bytes(37679, 7, &text_value(text)))
        .add(Entry::bytes(37681, 7, &body.tag()))
        .add(Entry::bytes(
            37686,
            7,
            &tag_of_xml(&segment(&three_nodes())),
        ));
    let file = build_tiff(&[page]).bytes;
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Converted);
    let page = &report.get("pages").arr()[0];
    assert_eq!(page.get("text_layer").str(), "drawn");
    assert_eq!(page.get("modi_text").str(), text);
    let marks = page.get("marks");
    assert_eq!(marks.get("count").u64(), 3);
    assert_eq!(marks.get("drawn").u64(), 2);
    assert_eq!(page.get("words_moved").u64(), 1);
    assert_eq!(page.get("words_skipped").u64(), 0);
    assert_eq!(marks.get("notes").arr().len(), 1, "one text note");
    // The note asks for Tahoma: its font is the page's.
    let fonts = page.get("fonts").arr();
    assert!(fonts.iter().any(|f| f.get("emf_name").str() == "Tahoma"));
    // media_report's check: the page's own image read back among the layer and the marks, and
    // the report has the PDF's pages.
    let back = Pdf::parse(done.pdf.expect("a PDF"));
    let pages = back.pages();
    assert_eq!(report.get("pages").arr().len(), pages.len());
    let content =
        String::from_utf8_lossy(&reader::inflate(&back.content_of(pages[0]).stream)).into_owned();
    assert!(
        content.contains("Tj") || content.contains("TJ"),
        "a layer drawn"
    );
    let mut h = Sha256::new();
    read_image(&back, page_image_of(&back, pages[0]), |row| h.update(row));
    assert_eq!(
        page.get("image").get("pixels_sha256").str(),
        hex(&h.finish())
    );
}

#[test]
fn a_compression_not_known_refuses_the_file_with_page_1() {
    let file = build_tiff(&[PageSpec::new(5, 40, 40, 100)]).bytes;
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Refused);
    assert!(done.pdf.is_none());
    check_top(&file, &report, "refused");
    let refusal = report.get("refusal");
    assert_eq!(refusal.keys(), ["page", "code", "detail"]);
    assert_eq!(refusal.get("code").str(), "compression");
    assert_eq!(refusal.get("page").u64(), 1);
    // Q1 (awaiting 9Reg), built "empty".
    assert!(report.get("pdf").is_null() && report.get("dates").is_null());
    assert!(report.get("pages").arr().is_empty());
    assert!(report.get("modi_text_cut").arr().is_empty());
}

#[test]
fn a_second_page_refused_leaves_no_pdf_and_the_empty_report() {
    // Refused by the container (compression 5) and, past it, by the decoder (a strip of noise):
    // the first page was written either way, and nothing of it is kept.
    let mut noise = g4_page(64, 64);
    noise.strip = (0..300u32).map(|i| (i * 37 % 251) as u8).collect();
    for second in [PageSpec::new(5, 40, 40, 100), noise] {
        let file = build_tiff(&[g4_page(61, 17), second]).bytes;
        let (done, report) = run(&file);
        assert_eq!(done.outcome, Outcome::Refused);
        assert!(done.pdf.is_none());
        check_top(&file, &report, "refused");
        assert_eq!(report.get("refusal").get("page").u64(), 2);
        assert!(report.get("pdf").is_null() && report.get("dates").is_null());
        assert!(report.get("pages").arr().is_empty());
    }
}

#[test]
fn a_file_not_mdi_is_refused_with_no_page() {
    let file = b"not an MDI file, made up".to_vec();
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Refused);
    check_top(&file, &report, "refused");
    assert_eq!(report.get("refusal").get("code").str(), "not-mdi");
    assert!(report.get("refusal").get("page").is_null());
}

#[test]
fn a_page_text_with_control_characters_and_quotes_is_valid_json() {
    let text = "a \"made\" up\\ text\u{1}\u{1f}\t\u{7f}\u{2028}é";
    let page = g4_page(61, 17).add(Entry::bytes(37679, 7, &text_value(text)));
    let file = build_tiff(&[page]).bytes;
    let (_, report) = run(&file);
    assert_eq!(report.get("pages").arr()[0].get("modi_text").str(), text);
}

/// No text of the input in a bug's words: a file whose every tag holds a marker, damaged at
/// every 7th byte, either converts or is refused with a report that is JSON; a bug, if any, does
/// not hold the marker (a bug's words are fixed text of the program).
#[test]
fn a_damaged_file_gives_json_and_a_bug_never_holds_its_text() {
    const MARK: &str = "ZQXJ made up marker";
    let emf = emf_of(&[font(1, MARK), word(37, 1), text_out(&units(MARK), None, 0)]);
    let pic = g4_page(64, 32)
        .add(Entry::bytes(37679, 7, &text_value(MARK)))
        .add(Entry::bytes(37681, 7, &Body::new(MARK).tag()))
        .add(Entry::bytes(
            37686,
            7,
            &tag_of_xml(&segment(&three_nodes())),
        ));
    let file = build_tiff(&[vector_page(&emf), pic]).bytes;
    for at in (0..file.len()).step_by(7) {
        let mut bad = file.clone();
        bad[at] ^= 0x5A;
        match convert(&bad, options()) {
            Ok(done) => {
                let report = json::parse(&done.report)
                    .unwrap_or_else(|e| panic!("byte {at}: not JSON: {e}"));
                assert_eq!(done.pdf.is_some(), done.outcome == Outcome::Converted);
                assert_eq!(
                    report.get("result").str(),
                    match done.outcome {
                        Outcome::Converted => "converted",
                        Outcome::Refused => "refused",
                    }
                );
            }
            // No input reaches a bug (§7): any bug fails, its words or not.
            Err(bug) => panic!("byte {at}: {bug}"),
        }
    }
}

/// `font_search` is the file's, read at its end: with a search of no directory that
/// answers one question, page 1 asks one name. A second vector page asks a second name, past the
/// one question (so the search is `cut`), then its walk fails: the refused report's `font_search`
/// holds that failed page's search, not page 1's alone.
#[test]
fn font_search_is_the_file_s_whether_converted_or_refused() {
    use enc::emf::with32;
    use mdi_convert::font::search::{Dirs, Limits, Search};
    let searching = || Options {
        search: Some(Search::new(
            Dirs::default(),
            Limits {
                queries: 1,
                ..Limits::default()
            },
        )),
        ..options()
    };
    let first = emf_of(&[
        font(1, "Made Up Sans"),
        word(37, 1),
        text_out(&units("Made up"), None, 0),
    ]);
    // A record whose size field is 6: the reader refuses it once the text was drawn.
    let failing = emf_of(&[
        font(1, "Other Made Up"),
        word(37, 1),
        text_out(&units("Made up"), None, 0),
        with32(word(37, 1), 4, 6),
    ]);
    let one = build_tiff(&[vector_page(&first)]).bytes;
    let two = build_tiff(&[vector_page(&first), vector_page(&failing)]).bytes;
    for (file, result, cut) in [(one, "converted", false), (two, "refused", true)] {
        let done = convert(&file, searching()).expect("no bug");
        let report = json::parse(&done.report).unwrap();
        check_top(&file, &report, result);
        let search = report.get("font_search");
        assert_eq!(search.keys(), ["files", "cut"], "{result}");
        assert_eq!(search.get("files").u64(), 0);
        assert_eq!(search.get("cut").bool(), cut, "{result}");
        if cut {
            assert_eq!(report.get("refusal").get("page").u64(), 2);
        }
    }
}

/// The made-up vector page of B1: turned 90, with marks (37686) and 37679, a record the builder
/// leaves unsupported (a pen of 20 under ROP2 6), one wholly off the page, and a picture (123)
/// whose 34720 bands do not decode, which the writer leaves out. The EMF's header is A4 portrait,
/// so the turned page's device does not match it.
fn b1_vector_page() -> PageSpec {
    use enc::emf::{compressed, create_pen, fields, poly16, strip_fields, zlib_seen};
    // A 4 x 4 PTC strip one byte short: its header is read (the builder lists it), its bands are
    // not (the writer leaves it out).
    let strip = ptc_page(3, 4, 4, 3).strip;
    let cut_strip = strip[..strip.len() - 1].to_vec();
    let emf = emf_of(&[
        font(1, "Arial"),
        word(37, 1),
        text_out(&units("Made up"), None, 0),
        create_pen(2, 0, 20, 0),
        word(37, 2),
        word(20, 6),
        poly16(87, &[(-5, 10), (-5, 50)]),
        word(20, 13),
        poly16(86, &[(-100, -100), (-50, -100), (-50, -50)]),
        compressed(81, 48, &cut_strip),
    ]);
    let mut f = fields(emf.len() as u32);
    f[4] = 90;
    let mut page = PageSpec::new(34719, 100, 100, 0);
    page.strip = strip_fields(f, &zlib_seen(&emf));
    page.add(Entry::bytes(37679, 7, &text_value("made up modi")))
        .add(Entry::bytes(
            37686,
            7,
            &tag_of_xml(&segment(&three_nodes())),
        ))
}

/// Area as numbers.
fn area(v: &Value) -> Vec<i64> {
    v.arr().iter().map(|n| n.f64() as i64).collect()
}

/// B1: every fact of the driver's vector page, read from the report.
#[test]
fn a_vector_page_s_every_fact_is_in_its_report() {
    let file = build_tiff(&[b1_vector_page(), g4_page(61, 17)]).bytes;
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Converted);
    let pages = report.get("pages").arr();
    assert_eq!(pages.len(), 2);
    let page = &pages[0];
    assert_eq!(page.get("turn").u64(), 90);
    assert_eq!(page.get("modi_text").str(), "made up modi");
    let e = page.get("emf");
    assert_eq!(area(e.get("device_mismatch")), [2480, 3508]);
    assert_eq!(e.get("records").u64(), 12);
    let marks = page.get("marks");
    assert_eq!(marks.get("count").u64(), 3);
    assert_eq!(marks.get("drawn").u64(), 2);
    assert_eq!(marks.get("notes").arr().len(), 1);
    let unsupported = page.get("unsupported").arr();
    assert_eq!(unsupported.len(), 2);
    assert_eq!(unsupported[0].get("type").u64(), 87);
    assert_eq!(unsupported[0].get("count").u64(), 1);
    assert_eq!(area(unsupported[0].get("area")), [-15, 0, 6, 61]);
    // The picture the writer left out, once, with its box.
    assert_eq!(unsupported[1].get("type").u64(), 123);
    assert_eq!(unsupported[1].get("count").u64(), 1);
    assert_eq!(area(unsupported[1].get("area")), [100, 200, 108, 208]);
    let unkeyed: Vec<&str> = page
        .get("unkeyed")
        .arr()
        .iter()
        .map(|k| k.get("kind").str())
        .collect();
    assert_eq!(unkeyed, ["opaque", "align-top"]);
    assert_eq!(page.get("outside_page").u64(), 1);
    let fonts: Vec<&str> = page
        .get("fonts")
        .arr()
        .iter()
        .map(|f| f.get("emf_name").str())
        .collect();
    assert_eq!(fonts, ["Arial", "Tahoma"]);
    // The picture page after it is its own: no marks, no turn.
    assert!(pages[1].get("marks").is_null());
    assert_eq!(pages[1].get("turn").u64(), 0);
}

/// B1: a vector page whose strip header the reader refuses is a refusal of that page, never a bug.
#[test]
fn a_vector_page_refused_by_its_strip_is_a_refusal() {
    use enc::emf::{fields, strip_fields, zlib_seen};
    let emf = emf_of(&[word(37, 1)]);
    let mut f = fields(emf.len() as u32);
    f[4] = 45;
    let mut bad = PageSpec::new(34719, 100, 100, 0);
    bad.strip = strip_fields(f, &zlib_seen(&emf));
    let file = build_tiff(&[g4_page(61, 17), bad]).bytes;
    let (done, report) = run(&file);
    assert_eq!(done.outcome, Outcome::Refused);
    let refusal = report.get("refusal");
    assert_eq!(refusal.get("code").str(), "strip-header");
    assert_eq!(refusal.get("page").u64(), 2);
}

/// The tests' JSON reader itself (once, here, not in every binary that includes it).
#[test]
fn the_reader_refuses_what_json_refuses() {
    for bad in [
        &b"{\"a\":1,}"[..],
        b"[1,]",
        b"{\"a\":1,\"a\":2}",
        b"\"\x01\"",
        b"\"\\x\"",
        b"01",
        b"1.",
        b"{} {}",
        b"\"\\ud800\"",
        b"nul",
    ] {
        assert!(
            json::parse(bad).is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    let v = json::parse(br#"{"a":[1,-2.5e3,null,true],"b":"\u00e9\ud83d\ude00\n"}"#).unwrap();
    assert_eq!(v.keys(), ["a", "b"]);
    assert_eq!(v.get("b").str(), "\u{e9}\u{1F600}\n");
    assert_eq!(v.get("a").arr()[1].f64(), -2500.0);
}

/// How many values `path` (`a.b[].c`: `[]` is each element of an array) reaches in `v`; a null
/// on the way reaches none.
fn reach(v: &Value, path: &str) -> usize {
    let (head, rest) = path.split_once('.').map_or((path, ""), |(h, r)| (h, r));
    let (key, each) = head.strip_suffix("[]").map_or((head, false), |k| (k, true));
    let Value::Obj(o) = v else { return 0 };
    let Some((_, next)) = o.iter().find(|(k, _)| k == key) else {
        return 0;
    };
    let items: Vec<&Value> = match (each, next) {
        (false, n) => vec![n],
        (true, Value::Arr(a)) => a.iter().collect(),
        (true, _) => return 0,
    };
    if rest.is_empty() {
        return items.len();
    }
    items.into_iter().map(|n| reach(n, rest)).sum()
}

/// Every `report:` path that `--describe` (spec 0001 §4.4) gives as evidence is in a real report:
/// one of a vector page with marks and a picture page.
#[test]
fn every_report_path_describe_names_is_in_a_real_report() {
    let spec = include_str!("../specs/0001-mdi-to-pdf.md");
    let block = spec
        .split("### 4.4 Describe")
        .nth(1)
        .and_then(|s| s.split("```json\n").nth(1))
        .and_then(|s| s.split("```").next())
        .expect("spec 0001 §4.4: its JSON block moved");
    let describe = json::parse(block.as_bytes()).expect("the spec's JSON");
    let (_, report) = run(&build_tiff(&[b1_vector_page(), g4_page(61, 17)]).bytes);
    let mut seen = 0;
    for check in describe.get("checks").arr() {
        for part in check.get("evidence").str().split("; ") {
            let Some(paths) = part.strip_prefix("report: ") else {
                assert!(
                    part.starts_with("command: ") || part.starts_with("renew: "),
                    "{part}"
                );
                continue;
            };
            for path in paths.split(", ") {
                assert!(
                    reach(&report, path) > 0,
                    "{} names {path}",
                    check.get("id").str()
                );
                seen += 1;
            }
        }
    }
    assert!(seen >= 8, "{seen} paths");
}

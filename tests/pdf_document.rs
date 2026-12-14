//! The PDF of picture pages: made-up MDI files through the container, the decoders and the writer, and
//! the PDF read back by the tests' own reader. No real data: every pixel is invented.

mod common;
mod enc;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;
#[path = "common/pdf.rs"]
mod reader;

use std::time::{Duration, UNIX_EPOCH};

use common::{Entry, PageSpec, build_tiff};
use enc::{Img, Rng, blc, blct, fnv, g4};
use mdi_convert::container::{Document, Page, PageKind};
use mdi_convert::date::{LocalTime, Moment};
use mdi_convert::font::Faces;
use mdi_convert::limits::{MAX_FILE_PIXELS, MAX_OBJECT_BYTES, MAX_PDF_BYTES};
use mdi_convert::marks::Mark;
use mdi_convert::pdf::{
    Budget, Cap, ImageFact, Info, Object, OverCap, WriteError, Writer, encode_bitmap, encode_ptc,
};
use mdi_convert::raster::{Bitmap, Decoder, decode_g4, decode_ptc, report_kind};
use mdi_convert::refusal::{Code, Refusal};
use mdi_convert::textlayer::TextLayer;
use ptc_page::ptc_page;
use reader::{Pdf, image_of, read_image, sides};

/// What every PDF is charged, and what each picture page is besides its stream (spec 0001 §8).
const FRAME: u64 = 65_536;
const PAGE: u64 = 1_000 + 600 + 12 * 20 + 100;

/// 2026-11-25 09:08:07 UTC.
fn moment() -> Moment {
    (UNIX_EPOCH + Duration::from_secs(1_795_597_687)).into()
}

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: moment(),
        creator: None,
    }
}

// ---- the pages ----

fn page(code: u32, w: u32, h: u32, strip: Vec<u8>) -> PageSpec {
    let mut page = PageSpec::new(code, w, h, 0);
    page.strip = strip;
    page
}

/// An invented bilevel picture.
fn ink(seed: u64, w: usize, h: usize) -> Img {
    Img::random(&mut Rng::new(seed), w, h, 1, 4)
}

fn g4_page(seed: u64, w: usize, h: usize) -> PageSpec {
    page(4, w as u32, h as u32, g4::encode(&ink(seed, w, h)).0)
}

fn blcr_page(seed: u64, w: usize, h: usize) -> PageSpec {
    let img = ink(seed, w, h);
    page(
        34718,
        w as u32,
        h as u32,
        blc::strip(&img, &blc::natural(&img)),
    )
}

/// A `BLCT` page of 24 x 16 with marks of the page's and the document's shapes.
fn blct_page() -> PageSpec {
    page(34718, 24, 16, blct::good().strip())
}

/// Tag 37680 for a file with [`blct_page`] in it, on its first page.
fn dict() -> Entry {
    Entry::bytes(37680, 7, &blct::good().ole2())
}

/// One page of each kind, all of different sizes.
fn every_kind() -> Vec<PageSpec> {
    vec![
        g4_page(1, 41, 30).add(dict()),
        ptc_page(2, 37, 70, 3),
        blcr_page(3, 50, 131),
        ptc_page(4, 300, 33, 1),
        blct_page(),
    ]
}

// ---- writing ----

fn write_with(
    file: &[u8],
    info: &Info<'_>,
    budget: Budget,
    mut on_row: impl FnMut(&[u8]),
) -> Result<Vec<u8>, WriteError> {
    let doc = Document::parse(file).expect("a file");
    let mut decoder = Decoder::new(&doc);
    let mut writer = Writer::new(info, budget)?;
    for page in &doc.pages {
        writer = writer.add_page(page, &mut decoder, &mut on_row)?;
    }
    writer.finish()
}

fn write(pages: &[PageSpec]) -> Result<Vec<u8>, WriteError> {
    write_with(&build_tiff(pages).bytes, &info(), Budget::new(), |_| ())
}

fn pdf(pages: &[PageSpec]) -> Pdf {
    Pdf::parse(write(pages).expect("a PDF"))
}

// ---- reading back ----

#[derive(Debug, PartialEq)]
struct Samples {
    width: u32,
    height: u32,
    colours: u32,
    bits: u32,
    rows: Vec<u8>,
}

/// The samples of an image, by what its dictionary says.
fn samples(pdf: &Pdf, image: &reader::Object) -> Samples {
    let mut rows = vec![];
    let shape = read_image(pdf, image, |row| rows.extend_from_slice(row));
    Samples {
        width: shape.width,
        height: shape.height,
        colours: shape.colours,
        bits: shape.bits,
        rows,
    }
}

/// The samples a page must have, by the decoder itself.
fn decoded(page: &Page<'_>, decoder: &mut Decoder<'_>) -> Samples {
    let bilevel = |bitmap: &Bitmap| {
        let mut rows = vec![];
        for y in 0..bitmap.height() {
            for from in (0..bitmap.width()).step_by(8) {
                // 1 is white; nothing after the last pixel.
                rows.push((0..8).fold(0u8, |byte, i| {
                    let x = from + i;
                    byte << 1 | u8::from(x < bitmap.width() && !bitmap.get(x, y))
                }));
            }
        }
        (1, 1, rows)
    };
    let (colours, bits, rows) = match page.kind {
        PageKind::G4 => bilevel(&decode_g4(page).unwrap()),
        PageKind::Blc => bilevel(&decoder.decode_blc(page).unwrap()),
        PageKind::Ptc => {
            let mut picture = decode_ptc(page).unwrap();
            let mut rows = vec![];
            while let Some(some) = picture.next_rows().unwrap() {
                rows.extend_from_slice(some);
            }
            (u32::from(page.samples_per_pixel), 8, rows)
        }
        PageKind::Vector => panic!("no picture"),
    };
    Samples {
        width: page.width,
        height: page.height,
        colours,
        bits,
        rows,
    }
}

// ---- the pages of a PDF ----

/// Every page has its size and its samples, in the file's order.
fn check(specs: &[PageSpec]) {
    let file = build_tiff(specs).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let mut given = vec![];
    let written = write_with(&file, &info(), Budget::new(), |row| {
        given.extend_from_slice(row)
    })
    .unwrap();
    let pdf = Pdf::parse(written);
    let pages = pdf.pages();
    assert_eq!(pages.len(), specs.len());
    let mut all = vec![];
    for (page, of) in pages.into_iter().zip(&doc.pages) {
        assert_eq!(sides(page), (of.width_pt as f32, of.height_pt as f32));
        let want = decoded(of, &mut decoder);
        let got = samples(&pdf, image_of(&pdf, page));
        assert!(got == want, "{:?} {} x {}", of.kind, of.width, of.height);
        assert!(want.rows.windows(2).any(|w| w[0] != w[1]), "a flat page");
        all.extend(want.rows);
    }
    assert!(given == all, "the rows given to the caller");
}

#[test]
fn every_kind_has_its_size_and_its_pixels() {
    check(&every_kind());
    for spec in every_kind() {
        check(&[spec.remove(37680).add(dict())]);
    }
}

#[test]
fn each_picture_page_says_its_kind_and_its_image_as_stored() {
    // The report's `kind` and `image` (spec 0001 §5): components and bits by the stream's format,
    // `stored_bytes` the stream's length by the encoder itself.
    let specs = every_kind();
    let file = build_tiff(&specs).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let mut faces = Faces::default();
    let mut writer = Writer::new(&info(), Budget::new()).unwrap();
    let mut got = vec![];
    for page in &doc.pages {
        let (next, facts, _) = writer
            .add_picture_page(
                page,
                &mut decoder,
                &mut faces,
                |_| (),
                || TextLayer::None,
                Vec::<Mark>::new,
            )
            .unwrap();
        writer = next;
        got.push((report_kind(page), facts.image));
    }
    writer.finish().unwrap();
    let fact = |components, bits, stored_bytes| ImageFact {
        components,
        bits,
        stored_bytes,
    };
    let lengths = stream_lengths(&specs);
    let want: Vec<_> = ["g4", "ptc", "blcr", "ptc-grey", "blct"]
        .into_iter()
        .zip([(1, 1), (3, 8), (1, 1), (1, 8), (1, 1)])
        .zip(lengths)
        .map(|((kind, (c, b)), n)| (kind, fact(c, b, n)))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn widths_around_a_byte_s_edge_keep_their_pixels() {
    for w in 24..=33 {
        check(&[
            g4_page(w as u64, w, 13),
            blcr_page(w as u64, w, 20),
            ptc_page(w as u64, w as u32, 17, 3),
            ptc_page(w as u64, w as u32, 16, 1),
        ]);
    }
}

#[test]
fn the_bitmap_page_shows_what_was_encoded() {
    // The decoders aside: the picture the strip was made from.
    let img = ink(77, 45, 19);
    let pdf = pdf(&[page(4, 45, 19, g4::encode(&img).0)]);
    let got = samples(&pdf, image_of(&pdf, pdf.pages()[0]));
    for (y, x) in (0..19).flat_map(|y| (0..45).map(move |x| (y, x))) {
        let white = got.rows[y * 6 + x / 8] >> (7 - x % 8) & 1;
        assert_eq!(white, 1 - img.get(x, y), "{x} {y}");
    }
}

#[test]
fn a_page_is_as_large_as_its_pixels_and_its_dpi_say() {
    // Pixels, and dots per inch as two numbers, across and down.
    type Side = (usize, u32, u32);
    let cases: [(Side, Side, (f32, f32)); 7] = [
        ((300, 300, 1), (150, 300, 1), (72.0, 36.0)),
        ((204, 204, 1), (98, 98, 1), (72.0, 72.0)),
        ((1728, 204, 1), (110, 98, 1), (609.882_3, 80.816_33)),
        // The smallest and the largest side.
        ((25, 600, 1), (10_000, 50, 1), (3.0, 14_400.0)),
        ((10_000, 50, 1), (25, 600, 1), (14_400.0, 3.0)),
        // A third, and a resolution of broken numbers.
        ((100, 216, 1), (101, 2997, 10), (33.333_332, 24.264_265)),
        (
            (77, 1_000_003, 7001),
            (64, 11_811, 100),
            (38.813_427, 39.014_477),
        ),
    ];
    for ((w, wn, wd), (h, hn, hd), want) in cases {
        let spec = g4_page(5, w, h)
            .set(Entry::rational(282, wn, wd))
            .set(Entry::rational(283, hn, hd));
        check(std::slice::from_ref(&spec));
        let pdf = pdf(&[spec]);
        let [page] = pdf.pages()[..] else { panic!() };
        assert_eq!(sides(page), want);
        for (px, n, d, got) in [(w, wn, wd, want.0), (h, hn, hd, want.1)] {
            let exact = px as f64 * 72.0 * f64::from(d) / f64::from(n);
            assert!((f64::from(got) - exact).abs() <= exact * 1e-7, "{exact}");
        }
        // No other box, and no turn.
        for key in ["Box", "/Rotate", "/UserUnit"] {
            let count = usize::from(key == "Box");
            assert_eq!(page.dict.matches(key).count(), count, "{}", page.dict);
        }
    }
}

#[test]
fn equal_pictures_are_one_image_drawn_on_each_page() {
    let mut specs = vec![g4_page(9, 40, 30), g4_page(8, 40, 30), g4_page(9, 40, 30)];
    specs[2] = specs[2].clone().set(Entry::rational(282, 100, 1));
    check(&specs);
    assert_eq!(pdf(&specs).having("/Subtype/Image").len(), 2);
}

#[test]
fn the_pdf_is_a_pdf_a_2u_and_says_no_more() {
    let pdf = pdf(&every_kind());
    let xmp = xmp(&pdf);
    assert_eq!(field(&xmp, "pdfaid:part"), ["2"]);
    assert_eq!(field(&xmp, "pdfaid:conformance"), ["U"]);
    let catalogue = pdf.only("/Type/Catalog");
    for key in [
        "/Lang",
        "/MarkInfo",
        "/StructTreeRoot",
        "/ViewerPreferences",
    ] {
        assert!(!catalogue.dict.contains(key), "{}", catalogue.dict);
    }
    assert!(!xmp.contains("dc:title") && !xmp.contains("dc:language"));
    let info = pdf.only("/CreationDate");
    assert!(!info.dict.contains("/Title"), "{}", info.dict);
    assert!(!info.dict.contains("/Creator("), "{}", info.dict);
    assert!(!xmp.contains("CreatorTool") && !xmp.contains("softwareAgent"));
    let producer = format!("mdi-convert {}", env!("CARGO_PKG_VERSION"));
    assert_eq!(text(info.get("/Producer")), producer);
    assert_eq!(field(&xmp, "pdf:Producer"), [producer]);
    // Content is deflated.
    for page in pdf.pages() {
        assert_eq!(pdf.content_of(page).get("/Filter"), "/FlateDecode");
    }
}

// ---- Info and XMP ----

fn xmp(pdf: &Pdf) -> String {
    String::from_utf8(pdf.only("/Subtype/XML").stream.clone()).unwrap()
}

/// What each element of a name holds.
fn field(xmp: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    xmp.split(&open)
        .skip(1)
        .map(|rest| {
            let text = rest.split(&close).next().unwrap();
            assert!(!text.contains('<'), "{name}");
            [
                ("&lt;", "<"),
                ("&gt;", ">"),
                ("&apos;", "'"),
                ("&quot;", "\""),
                ("&amp;", "&"),
            ]
            .iter()
            .fold(text.to_owned(), |t, (from, to)| t.replace(from, to))
        })
        .collect()
}

/// A text string of the PDF: literal without escapes, or UTF-16 in hex.
fn text(string: &str) -> String {
    let Some(hex) = string.strip_prefix("<FEFF") else {
        let literal = string.strip_prefix('(').unwrap().strip_suffix(')');
        return literal.unwrap().replace("\\(", "(").replace("\\)", ")");
    };
    let hex = hex.strip_suffix('>').unwrap();
    let units: Vec<u16> = (0..hex.len() / 4)
        .map(|i| u16::from_str_radix(&hex[4 * i..4 * i + 4], 16).unwrap())
        .collect();
    String::from_utf16(&units).unwrap()
}

/// The PDF of one page with these dates and this creator.
fn pdf_of(info: &Info<'_>) -> Pdf {
    let file = build_tiff(&[g4_page(6, 40, 30)]).bytes;
    Pdf::parse(write_with(&file, info, Budget::new(), |_| ()).unwrap())
}

/// Created and Modified: Info's, XMP's, and the history's.
fn dates(pdf: &Pdf) -> [String; 6] {
    let (info, xmp) = (pdf.only("/CreationDate"), xmp(pdf));
    let one = |name: &str| {
        let [value] = &field(&xmp, name)[..] else {
            panic!("{name}")
        };
        value.clone()
    };
    let history = field(&xmp, "stEvt:when");
    assert_eq!(field(&xmp, "stEvt:action"), ["saved", "converted"]);
    [
        info.get("/CreationDate").to_owned(),
        one("xmp:CreateDate"),
        history[0].clone(),
        info.get("/ModDate").to_owned(),
        one("xmp:ModifyDate"),
        history[1].clone(),
    ]
}

#[test]
fn created_is_the_page_s_date_or_the_moment_and_modified_the_moment() {
    const NOW: [&str; 3] = [
        "(D:20261125090807Z)",
        "2026-11-25T09:08:07+00:00",
        "2026-11-25T09:08:07+00:00",
    ];
    assert_eq!(moment().to_string(), NOW[1]);
    let own = |tag: Option<&[u8]>| {
        let spec = g4_page(6, 40, 30);
        let spec = match tag {
            Some(value) => spec.add(Entry::bytes(306, 2, value)),
            None => spec,
        };
        // The second page's date is not read.
        let second = g4_page(7, 40, 30).add(Entry::bytes(306, 2, b"1999:12:31 23:59:59\0"));
        let file = build_tiff(&[spec, second]).bytes;
        let doc = Document::parse(&file).unwrap();
        let info = Info {
            created: LocalTime::from_tag(&doc.pages[0].date),
            ..info()
        };
        dates(&Pdf::parse(
            write_with(&file, &info, Budget::new(), |_| ()).unwrap(),
        ))
    };
    let local = |pdf: &'static str, xmp: &'static str| [pdf, xmp, xmp, NOW[0], NOW[1], NOW[2]];
    assert_eq!(
        own(Some(b"2005:03:01 10:22:31\0")),
        local("(D:20050301102231)", "2005-03-01T10:22:31")
    );
    assert_eq!(
        own(Some(b"0001:01:01 00:00:00\0")),
        local("(D:00010101000000)", "0001-01-01T00:00:00")
    );
    assert_eq!(
        own(Some(b"9999:12:31 23:59:59\0")),
        local("(D:99991231235959)", "9999-12-31T23:59:59")
    );
    let both = [NOW[0], NOW[1], NOW[2], NOW[0], NOW[1], NOW[2]];
    assert_eq!(own(None), both);
    assert_eq!(own(Some(b"2005:13:01 10:22:31\0")), both);
    assert_eq!(own(Some(b"2005:03:01 10:22:31Z\0")), both);
}

#[test]
fn the_creator_goes_through_the_filter_and_is_cut() {
    let r = "\u{FFFD}";
    let many: String = ('\u{4E00}'..).take(40_000).collect();
    let cut: String = many.chars().take(1000).collect();
    let cases: Vec<(String, String)> = vec![
        ("lumento RENEW 1.0".into(), "lumento RENEW 1.0".into()),
        ("a\0b".into(), format!("a{r}b")),
        ("\t".into(), r.into()),
        ("\r\n\u{1F}".into(), format!("{r}{r}{r}")),
        ("\u{FEFF}".into(), r.into()),
        ("x\u{FFFE}\u{FFFF}".into(), format!("x{r}{r}")),
        ("\u{1FFFE}\u{10FFFF}".into(), format!("{r}{r}")),
        ("\u{1F600}".into(), "\u{1F600}".into()),
        ("\u{F08C}".into(), "\u{F08C}".into()),
        // PDFDocEncoding has no U+007F: it must not be a byte of a literal string.
        ("\u{7F}\u{80}\u{9F}".into(), "\u{7F}\u{80}\u{9F}".into()),
        ("<&>'\"".into(), "<&>'\"".into()),
        ("a)(b".into(), "a)(b".into()),
        (many, cut),
        ("\0".repeat(2000), r.repeat(1000)),
    ];
    for (given, want) in cases {
        let pdf = pdf_of(&Info {
            creator: Some(&given),
            ..info()
        });
        let info = pdf.only("/CreationDate");
        assert!(info.dict.contains("/Creator"), "{want:?}");
        if want != "a)(b" {
            // The reader does not read a literal string with a parenthesis in it.
            assert!(text(info.get("/Creator")) == want, "{want:?}");
        }
        if !want.bytes().all(|b| (0x20..0x7F).contains(&b)) {
            assert!(info.get("/Creator").starts_with("<FEFF"), "{want:?}");
        }
        let xmp = xmp(&pdf);
        assert!(field(&xmp, "xmp:CreatorTool") == [&*want], "{want:?}");
        assert!(field(&xmp, "stEvt:softwareAgent") == [&*want], "{want:?}");
    }
    let empty = pdf_of(&Info {
        creator: Some(""),
        ..info()
    });
    assert!(!empty.only("/CreationDate").dict.contains("/Creator/"));
    assert!(!xmp(&empty).contains("CreatorTool"));
}

// ---- refusals ----

/// How many rows were given, and the error.
fn refused(specs: &[PageSpec], budget: Budget) -> (usize, WriteError) {
    let mut rows = 0;
    let result = write_with(&build_tiff(specs).bytes, &info(), budget, |_| rows += 1);
    (rows, result.expect_err("no PDF"))
}

fn refusal(error: WriteError) -> Refusal {
    let WriteError::Refused(refusal) = error else {
        panic!("{error}")
    };
    refusal
}

/// The page with its strip's last bytes gone or wrong.
fn damaged(mut spec: PageSpec) -> PageSpec {
    let n = spec.strip.len();
    match spec.entries.iter().find(|e| e.tag == 259).map(|e| &e.data) {
        // 34720: band 0, the first of the strip, is the picture's last rows. Its tile's length.
        Some(code) if code[..2] == 34720u16.to_le_bytes() => {
            let bands = u32::from_le_bytes(spec.strip[60..64].try_into().unwrap()).div_ceil(32);
            let at = 86 + 8 * bands as usize;
            spec.strip[at..at + 2].fill(0);
        }
        _ => spec.strip.truncate(n - 2),
    }
    spec
}

#[test]
fn a_fault_in_the_last_rows_refuses_with_the_page_and_leaves_no_pdf() {
    let cases = [
        (g4_page(1, 41, 30), Code::G4Coder, 0),
        (blcr_page(2, 50, 131), Code::BlcCoder, 0),
        (blct_page(), Code::BlctSections, 0),
        // Rows are given as they are decoded: all that do not need the last band.
        (ptc_page(3, 40, 100, 3), Code::PtcLayout, 74),
        (ptc_page(4, 40, 100, 1), Code::PtcLayout, 74),
    ];
    for (spec, code, given) in cases {
        for before in 0..3 {
            let mut specs: Vec<PageSpec> = (0..before).map(|i| g4_page(50 + i, 40, 30)).collect();
            specs.push(damaged(spec.clone()));
            specs.push(g4_page(60, 40, 30));
            specs[0] = specs[0].clone().add(dict());
            let (rows, error) = refused(&specs, Budget::new());
            let refusal = refusal(error.clone());
            assert_eq!(refusal.code, code, "{refusal}");
            assert_eq!(refusal.page, Some(before as usize + 1));
            assert_eq!(error.to_string(), refusal.to_string());
            assert_eq!(rows, 30 * before as usize + given, "{code:?}");
        }
    }
}

#[test]
fn a_page_without_a_picture_is_an_error_of_its_own() {
    let vector = PageSpec::new(34719, 40, 30, 100);
    let (rows, error) = refused(&[g4_page(1, 40, 30), vector], Budget::new());
    assert_eq!((rows, &error), (30, &WriteError::VectorPage(2)));
    assert_eq!(error.to_string(), "page 2 is a vector page");
    for (spec, code) in [
        (g4_page(1, 40, 30), Code::G4Coder),
        (blcr_page(1, 40, 30), Code::BlcHeader),
        (ptc_page(1, 40, 30, 3), Code::PtcHeader),
    ] {
        let mut spec = spec;
        spec.strip = vec![0];
        let (rows, error) = refused(&[g4_page(1, 40, 30), spec], Budget::new());
        let refusal = refusal(error);
        assert_eq!((rows, refusal.code, refusal.page), (30, code, Some(2)));
    }
}

#[test]
fn no_page_is_a_bug_and_no_pdf() {
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let error = writer.finish().unwrap_err();
    assert_eq!(error, WriteError::Bug("a PDF without pages"));
    assert_eq!(error.to_string(), "bug: a PDF without pages");
}

#[test]
fn a_page_without_a_size_is_a_bug() {
    let file = build_tiff(&[g4_page(1, 40, 30)]).bytes;
    let doc = Document::parse(&file).unwrap();
    for (w, h) in [
        (f64::NAN, 9.0),
        (9.0, 0.0),
        (-1.0, 9.0),
        (9.0, f64::INFINITY),
    ] {
        let mut page = doc.pages[0].clone();
        (page.width_pt, page.height_pt) = (w, h);
        let writer = Writer::new(&info(), Budget::new()).unwrap();
        let error = writer
            .add_page(&page, &mut Decoder::new(&doc), |_| ())
            .unwrap_err();
        assert_eq!(error, WriteError::Bug("a page without a size"));
    }
}

// ---- the sums of §8 ----

/// What the stream of each page is long, by the encoder itself.
fn stream_lengths(specs: &[PageSpec]) -> Vec<u64> {
    let file = build_tiff(specs).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut decoder = Decoder::new(&doc);
    let budget = &mut Budget::new();
    doc.pages
        .iter()
        .map(|page| {
            let stream = match page.kind {
                PageKind::G4 => encode_bitmap(&decode_g4(page).unwrap(), budget, |_| ()),
                PageKind::Blc => encode_bitmap(&decoder.decode_blc(page).unwrap(), budget, |_| ()),
                _ => encode_ptc(decode_ptc(page).unwrap(), budget, |_| ()),
            };
            stream.unwrap().bytes().len() as u64
        })
        .collect()
}

/// A budget with all but `left` bytes of the PDF charged.
fn bytes_left(left: u64) -> Budget {
    let mut budget = Budget::new();
    budget.charge_bytes(MAX_PDF_BYTES - left).unwrap();
    budget
}

fn over_cap(page: Option<usize>, cap: Cap, sum: u64) -> WriteError {
    WriteError::OverCap {
        page,
        over: OverCap { cap, sum },
    }
}

#[test]
fn the_pdf_s_bytes_are_charged_one_by_one() {
    let specs = every_kind();
    let lengths = stream_lengths(&specs);
    let total = FRAME + lengths.iter().map(|n| PAGE + n).sum::<u64>();
    let file = build_tiff(&specs).bytes;
    // At the cap there is a PDF, and it is no longer than what was charged for it.
    let whole = write_with(&file, &info(), bytes_left(total), |_| ()).unwrap();
    assert_eq!(whole, write(&specs).unwrap());
    assert!(whole.len() as u64 <= total, "{} {total}", whole.len());
    // One short of each charge in turn: the page, the rows given, the sum.
    let past = |left: u64, page, rows| {
        assert_eq!(
            refused(&specs, bytes_left(left)),
            (rows, over_cap(page, Cap::PdfBytes, MAX_PDF_BYTES + 1)),
            "{left}"
        );
    };
    past(FRAME - 1, None, 0);
    let (mut left, mut rows) = (FRAME, 0);
    for (i, (length, height)) in lengths.iter().zip([30, 70, 131, 33, 16]).enumerate() {
        // The page, its picture, its content: before a row is decoded.
        for charge in [1000, 600, 340] {
            left += charge;
            past(left - 1, Some(i + 1), rows);
        }
        // Its stream: all its rows were given.
        left += length;
        rows += height;
        let (given, error) = refused(&specs, bytes_left(left - 1));
        assert_eq!(given, rows);
        assert!(
            matches!(error, WriteError::OverCap { page, over } if page == Some(i + 1)
                && over.cap == Cap::PdfBytes && over.sum > MAX_PDF_BYTES),
            "{error}"
        );
    }
    assert_eq!(left, total);
}

#[test]
fn the_objects_are_charged_one_by_one() {
    // 256 bytes a glyph; a page is 4096 and a picture 3072.
    let left = |glyphs: u64| {
        let mut budget = Budget::new();
        budget
            .charge_objects(Object::Glyph, MAX_OBJECT_BYTES / 256 - glyphs)
            .unwrap();
        budget
    };
    let specs = [g4_page(1, 40, 30), ptc_page(2, 40, 30, 3)];
    let file = build_tiff(&specs).bytes;
    assert!(write_with(&file, &info(), left(56), |_| ()).is_ok());
    for (glyphs, page, rows) in [(15, 1, 0), (16 + 11, 1, 0), (28 + 15, 2, 30), (55, 2, 30)] {
        assert_eq!(
            refused(&specs, left(glyphs)),
            (
                rows,
                over_cap(Some(page), Cap::ObjectBytes, MAX_OBJECT_BYTES + 256)
            ),
            "{glyphs}"
        );
    }
}

#[test]
fn a_page_is_charged_before_it_is_decoded() {
    let specs = [damaged(g4_page(1, 40, 30))];
    for left in [FRAME, FRAME + 1000, FRAME + 1600, FRAME + PAGE - 1] {
        let (_, error) = refused(&specs, bytes_left(left));
        assert!(
            matches!(error, WriteError::OverCap { page: Some(1), .. }),
            "{error}"
        );
    }
    let (_, error) = refused(&specs, bytes_left(FRAME + PAGE));
    assert_eq!(refusal(error).code, Code::G4Coder);
}

#[test]
fn over_a_cap_reads_as_the_too_large_refusal_of_its_page() {
    let (_, error) = refused(&[g4_page(1, 40, 30)], bytes_left(FRAME));
    let WriteError::OverCap { page, over } = error.clone() else {
        panic!("{error}")
    };
    let refusal = Refusal::from(over).with_page(page.unwrap());
    assert_eq!(refusal.code, Code::TooLarge);
    assert_eq!(error.to_string(), refusal.to_string());
    let (_, error) = refused(&[g4_page(1, 40, 30)], bytes_left(0));
    assert!(
        error.to_string().starts_with("too-large: pdf bytes"),
        "{error}"
    );
}

#[test]
fn the_charge_covers_the_longest_metadata() {
    // The longest of the three ways a creator is written: UTF-16 in hex, UTF-8, XML escapes.
    for creator in ["\u{10FFFD}", "\"", "\"\"\"\"\u{7F}", "\u{FFFD}", "\\", "("] {
        let creator = creator.repeat(5000);
        let info = Info {
            creator: Some(&creator),
            ..info()
        };
        let file = build_tiff(&[g4_page(1, 40, 30)]).bytes;
        let whole = write_with(&file, &info, Budget::new(), |_| ()).unwrap();
        // Spec 0001 §8's number, far under the charge.
        assert!(whole.len() < 24_000, "{}", whole.len());
    }
}

#[test]
fn the_charge_covers_a_pdf_of_many_small_pages() {
    let specs: Vec<PageSpec> = (0..300).map(|i| g4_page(1000 + i, 25, 13)).collect();
    let pages: u64 = stream_lengths(&specs).iter().map(|n| PAGE + n).sum();
    let whole = write(&specs).unwrap().len() as u64;
    // The frame is not needed for the pages.
    let frame = write(&specs[..1]).unwrap().len() as u64;
    assert!(whole - frame <= pages, "{whole} {frame} {pages}");
}

// ---- the same bytes ----

#[test]
fn the_same_input_gives_the_same_bytes() {
    let specs = every_kind();
    let one = write(&specs).unwrap();
    assert_eq!(one, write(&specs).unwrap());
    // The document's id is of its bytes: another moment is another document.
    let later = Info {
        moment: (UNIX_EPOCH + Duration::from_secs(1_795_597_688)).into(),
        ..info()
    };
    let file = build_tiff(&specs).bytes;
    assert_ne!(
        one,
        write_with(&file, &later, Budget::new(), |_| ()).unwrap()
    );
    // A change of this is a change of every PDF: meant, or a fault. The version is in it, so what
    // depends on it is taken out first (`versionless`): the pin then holds across releases, and
    // still moves at any other change. Pinned at 0.1.0, where the whole-file hash it replaced
    // (18_553, 2_854_850_470_165_635_915) was proved equal.
    let one = reader::versionless(&one);
    assert_eq!(
        (one.len(), fnv(&one)),
        (18_538, 1_890_749_432_969_681_801),
        "this version of mdi-convert (Producer, Info and XMP), krilla, miniz_oxide or the writer \
         changed: look at which, then set the length and the hash"
    );
}

#[test]
fn a_page_side_is_held_to_the_rows_of_the_container() {
    let file = build_tiff(&[g4_page(1, 40, 30)]).bytes;
    let doc = Document::parse(&file).unwrap();
    let add = |w: f64, h: f64| {
        let mut page = doc.pages[0].clone();
        (page.width_pt, page.height_pt) = (w, h);
        let writer = Writer::new(&info(), Budget::new()).unwrap();
        writer.add_page(&page, &mut Decoder::new(&doc), |_| ())
    };
    // At both ends, a side is taken; just past them, it is a bug of the caller's.
    for (w, h) in [(3.0, 14_400.0), (14_400.0, 3.0), (3.0, 3.0)] {
        assert!(add(w, h).is_ok(), "{w} x {h}");
    }
    for (w, h) in [
        (3.0 - 1e-9, 9.0),
        (9.0, 3.0 - 1e-9),
        (14_400.0 + 1e-9, 9.0),
        (9.0, 14_400.0 + 1e-9),
        (1e7, 9.0),
        (3e38, 9.0),
        (1e-40, 9.0),
    ] {
        let error = add(w, h).err();
        assert_eq!(
            error,
            Some(WriteError::Bug("a page without a size")),
            "{w} x {h}"
        );
    }
}

#[test]
fn an_error_gives_the_refusal_it_is() {
    // A refused picture: its code, detail and page, as the container's refusal has them.
    let (_, error) = refused(
        &[g4_page(1, 40, 30), damaged(g4_page(2, 40, 30))],
        Budget::new(),
    );
    let refusal = error.refusal().expect("a refusal");
    assert_eq!(refusal.page, Some(2));
    assert_eq!(error.to_string(), refusal.to_string());

    // A cap: `too-large`, with the page, or none before the first.
    let (_, error) = refused(&[g4_page(1, 40, 30)], bytes_left(FRAME));
    let refusal = error.refusal().expect("a refusal");
    assert_eq!((refusal.code, refusal.page), (Code::TooLarge, Some(1)));
    assert!(refusal.detail.starts_with("pdf bytes"), "{refusal}");
    assert_eq!(error.to_string(), refusal.to_string());
    let (_, error) = refused(&[g4_page(1, 40, 30)], bytes_left(0));
    let refusal = error.refusal().expect("a refusal");
    assert_eq!((refusal.code, refusal.page), (Code::TooLarge, None));
    assert_eq!(error.to_string(), refusal.to_string());

    // What is not a refusal of the file.
    assert_eq!(WriteError::VectorPage(3).refusal(), None);
    assert_eq!(
        WriteError::VectorPage(3).to_string(),
        "page 3 is a vector page"
    );
    assert_eq!(WriteError::Bug("x").refusal(), None);
}

// ---- what the first reviews found unheld ----

#[test]
fn the_creator_is_kept_character_for_character() {
    let cases: Vec<(String, String)> = vec![
        ("  a  ".into(), "  a  ".into()),
        (" ".into(), " ".into()),
        (
            "\u{202E}a\u{202C}\u{200F}\u{200B}\u{2028}".into(),
            "\u{202E}a\u{202C}\u{200F}\u{200B}\u{2028}".into(),
        ),
        (
            "\u{FDD0}\u{E000}\u{FFFC}".into(),
            "\u{FDD0}\u{E000}\u{FFFC}".into(),
        ),
        // A character is neither a UTF-16 unit nor a letter with its accent.
        ("\u{1F600}".repeat(1001), "\u{1F600}".repeat(1000)),
        ("e\u{301}".repeat(501), "e\u{301}".repeat(500)),
    ];
    for (given, want) in cases {
        let pdf = pdf_of(&Info {
            creator: Some(&given),
            ..info()
        });
        let got = text(pdf.only("/CreationDate").get("/Creator"));
        // The test's reader takes a space beside a parenthesis out of a literal string.
        assert!(
            got == want || want.starts_with(' ') || want.ends_with(' '),
            "{want:?}"
        );
        let xmp = xmp(&pdf);
        assert!(field(&xmp, "xmp:CreatorTool") == [&*want], "{want:?}");
        assert!(field(&xmp, "stEvt:softwareAgent") == [&*want], "{want:?}");
    }
}

#[test]
fn a_page_without_a_size_gives_no_row() {
    let file = build_tiff(&[g4_page(1, 40, 30)]).bytes;
    let doc = Document::parse(&file).unwrap();
    let mut page = doc.pages[0].clone();
    page.width_pt = f64::NAN;
    let writer = Writer::new(&info(), Budget::new()).unwrap();
    let mut rows = 0;
    let result = writer.add_page(&page, &mut Decoder::new(&doc), |_| rows += 1);
    assert!(result.is_err());
    assert_eq!(rows, 0);
}

#[test]
fn a_vector_page_is_one_before_any_charge() {
    for before in 0..2 {
        let mut specs: Vec<PageSpec> = (0..before).map(|i| g4_page(i, 40, 30)).collect();
        specs.push(PageSpec::new(34719, 40, 30, 100));
        // The vector page comes when not a byte is left.
        let left = match before {
            0 => FRAME,
            _ => FRAME + PAGE + stream_lengths(&specs[..1])[0],
        };
        let (_, error) = refused(&specs, bytes_left(left));
        assert_eq!(error, WriteError::VectorPage(before as usize + 1));
    }
}

#[test]
fn a_writer_s_debug_shows_its_sums_and_pages() {
    let file = build_tiff(&[g4_page(1, 40, 30)]).bytes;
    let doc = Document::parse(&file).unwrap();
    let info = Info {
        creator: Some("a creator's words"),
        ..info()
    };
    let writer = Writer::new(&info, Budget::new()).unwrap();
    let writer = writer
        .add_page(&doc.pages[0], &mut Decoder::new(&doc), |_| ())
        .unwrap();
    let shown = format!("{writer:?}");
    assert!(
        shown.starts_with("Writer { budget: Budget { pdf_bytes: "),
        "{shown}"
    );
    assert!(shown.ends_with(", pages: 1, .. }"), "{shown}");
    assert!(!shown.contains("creator"), "{shown}");
}

#[test]
fn the_moment_s_ends_are_written() {
    let at = |seconds: u64| -> Moment { (UNIX_EPOCH + Duration::from_secs(seconds)).into() };
    for (seconds, pdf, xmp) in [
        (0, "(D:19700101000000Z)", "1970-01-01T00:00:00+00:00"),
        (
            951_868_799,
            "(D:20000229235959Z)",
            "2000-02-29T23:59:59+00:00",
        ),
        (
            253_402_300_799,
            "(D:99991231235959Z)",
            "9999-12-31T23:59:59+00:00",
        ),
        (
            u64::from(u32::MAX) << 8,
            "(D:99991231235959Z)",
            "9999-12-31T23:59:59+00:00",
        ),
    ] {
        let both = [pdf, xmp, xmp, pdf, xmp, xmp];
        let info = Info {
            moment: at(seconds),
            ..info()
        };
        assert_eq!(dates(&pdf_of(&info)), both);
        let tag = mdi_convert::container::Tag::Present(b"2000:02:29 12:59:31\0");
        let own = pdf_of(&Info {
            created: LocalTime::from_tag(&tag),
            ..info
        });
        let (p, x) = ("(D:20000229125931)", "2000-02-29T12:59:31");
        assert_eq!(dates(&own), [p, x, x, pdf, xmp, xmp]);
    }
}

#[test]
fn a_creator_and_a_date_add_only_themselves() {
    let tag = mdi_convert::container::Tag::Present(b"2005:03:01 10:22:31\0");
    let pdf = pdf_of(&Info {
        created: LocalTime::from_tag(&tag),
        moment: moment(),
        creator: Some("maker"),
    });
    let info = pdf.only("/CreationDate");
    let keys: Vec<&str> = info
        .dict
        .split('/')
        .skip(1)
        .map(|rest| rest.split(['(', '<', ' ']).next().unwrap())
        .collect();
    assert_eq!(keys.len(), 4, "{}", info.dict);
    for key in ["Creator", "Producer", "CreationDate", "ModDate"] {
        assert!(keys.contains(&key), "{}", info.dict);
    }
    let xmp = xmp(&pdf);
    for name in [
        "dc:creator",
        "dc:title",
        "dc:description",
        "dc:subject",
        "pdf:Keywords",
    ] {
        assert!(!xmp.contains(&format!("<{name}")), "{name}");
    }
}

#[test]
fn equal_pictures_are_charged_each() {
    let specs = vec![g4_page(9, 40, 30); 3];
    let length = stream_lengths(&specs[..1])[0];
    let total = FRAME + 3 * (PAGE + length);
    let file = build_tiff(&specs).bytes;
    assert!(write_with(&file, &info(), bytes_left(total), |_| ()).is_ok());
    let (rows, error) = refused(&specs, bytes_left(total - 1));
    assert_eq!(rows, 90);
    assert!(
        matches!(error, WriteError::OverCap { page: Some(3), .. }),
        "{error}"
    );
}

#[test]
fn many_pages_and_a_large_picture_are_written() {
    let one = g4_page(3, 25, 13);
    // The cap of "Pages"; the test's reader would be slow on it.
    assert!(write(&vec![one; 10_000]).is_ok());
    check(&[ptc_page(1, 2400, 2400, 3)]);
}

/// A budget with all but `left` of the file's pixels charged.
fn pixels_left(left: u64) -> Budget {
    let mut budget = Budget::new();
    budget.charge_pixels(MAX_FILE_PIXELS - left).unwrap();
    budget
}

#[test]
fn the_file_s_pixels_are_one_sum_with_the_pages_and_the_atlases() {
    // A picture page by its tags, before it is decoded: at the cap and one past.
    let specs = [g4_page(1, 41, 30)];
    let file = build_tiff(&specs).bytes;
    assert!(write_with(&file, &info(), pixels_left(1230), |_| ()).is_ok());
    let (rows, error) = refused(&specs, pixels_left(1229));
    assert_eq!(
        (rows, error),
        (0, over_cap(Some(1), Cap::Pixels, MAX_FILE_PIXELS + 1))
    );
    // A `BLCT` page's atlases go to the same sum: its tags alone fit, the atlases do not.
    let specs = [blct_page().add(dict())];
    let (_, error) = refused(&specs, pixels_left(24 * 16));
    let refusal = refusal(error);
    assert_eq!(refusal.code, Code::TooLarge);
    assert!(
        refusal.detail.starts_with("pixels of the file"),
        "{refusal}"
    );
    let file = build_tiff(&specs).bytes;
    assert!(write_with(&file, &info(), pixels_left(1 << 20), |_| ()).is_ok());
}

/// A small PDF-shaped file whose Producer is `mdi-convert <version>` (in the Info and in an XMP
/// packet), with a real xref table whose entries end `eol` (`" \n"` or `"\r\n"`).
fn made_up_pdf(version: &str, eol: &str) -> Vec<u8> {
    let head = format!("%PDF-1.7\n1 0 obj\n<</Producer(mdi-convert {version})>>\nendobj\n");
    let xmp = format!("<?xpacket begin?><x>mdi-convert {version}</x>");
    let body = format!(
        "2 0 obj\n<</Length {}>>\nstream\n{xmp}\nendstream\nendobj\n",
        xmp.len()
    );
    let at1 = "%PDF-1.7\n".len();
    let at2 = head.len();
    let start = at2 + body.len();
    format!(
        "{head}{body}xref\n0 3\n0000000000 65535 f{eol}{at1:010} 00000 n{eol}{at2:010} 00000 n{eol}\
         trailer\n<</ID[(abcdefghijklmnopqrstuvwx)()]>>\nstartxref\n{start}\n%%EOF\n"
    )
    .into_bytes()
}

/// `versionless` takes out the version whatever its length, and the xref offsets that move with
/// it, on both line endings of an xref entry; and it still shows any other change.
#[test]
fn versionless_is_the_same_across_versions_of_any_length() {
    for eol in [" \n", "\r\n"] {
        let a = made_up_pdf("0.1.1", eol);
        for other in ["0.1.10", "0.2.0-rc.1", "10.22.333", "0"] {
            let b = made_up_pdf(other, eol);
            assert_ne!(a.len(), b.len());
            assert_eq!(
                reader::versionless(&a),
                reader::versionless(&b),
                "{other}, {eol:?}"
            );
        }
        let mut changed = made_up_pdf("0.1.1", eol);
        let at = changed.windows(3).position(|w| w == b"<x>").unwrap() + 3;
        changed[at] = b'Y';
        assert_ne!(reader::versionless(&a), reader::versionless(&changed));
    }
}

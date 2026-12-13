//! `render` of picture pages without marks (spec 0001 §4.2, mdi-65 S2): made-up pages of each kind at
//! their own dpi equal the decoder's pixels, at another dpi equal S1's area average; the output size
//! rule, the caps, a page past the end, the faults of the container and of the page asked for.

mod common;
mod enc;
#[path = "common/png_read.rs"]
mod png_read;
#[path = "../src/raster/ptc/tests/enc.rs"]
mod ptc_enc;
#[path = "common/ptc_page.rs"]
mod ptc_page;

use common::{Entry, PageSpec, build_tiff};
use enc::{Img, Rng, blc, blct, g4};
use mdi_convert::container::{Document, Page};
use mdi_convert::raster::{self, Colour, Decoder};
use mdi_convert::refusal::Code;
use mdi_convert::render::scale::{Enlarge, Scaler};
use mdi_convert::render::{RenderOptions, Rendered, output_size, render};
use png_read::decode;
use ptc_page::ptc_page;

fn page(code: u32, w: u32, h: u32, strip: Vec<u8>) -> PageSpec {
    let mut page = PageSpec::new(code, w, h, 0);
    page.strip = strip;
    page
}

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

fn blct_page() -> PageSpec {
    page(34718, 24, 16, blct::good().strip())
}

fn dict() -> Entry {
    Entry::bytes(37680, 7, &blct::good().ole2())
}

fn run(file: &[u8], n: u32, dpi: u32) -> Rendered {
    let options = RenderOptions {
        page: n,
        dpi,
        search: None,
    };
    render(file, options).expect("no bug")
}

fn png_of(file: &[u8], n: u32, dpi: u32) -> png_read::Decoded {
    match run(file, n, dpi) {
        Rendered::Png(bytes) => decode(&bytes).expect("a PNG that reads back"),
        other => panic!("not a PNG: {other:?}"),
    }
}

/// The page's own pixels, RGB, as the decoders give them.
fn own_pixels(file: &[u8], n: usize) -> (usize, usize, Vec<u8>) {
    let doc = Document::parse(file).expect("parse");
    let page = &doc.pages[n - 1];
    let (w, h) = (page.width as usize, page.height as usize);
    let mut rgb = Vec::new();
    let grey_or_ink = |rgb: &mut Vec<u8>, v: u8| rgb.extend_from_slice(&[v, v, v]);
    match page.kind {
        mdi_convert::container::PageKind::G4 => {
            let bm = raster::decode_g4(page).expect("g4");
            for y in 0..h {
                for x in 0..w {
                    grey_or_ink(&mut rgb, if bm.get(x as u32, y as u32) { 0 } else { 255 });
                }
            }
        }
        mdi_convert::container::PageKind::Blc => {
            let opened = match doc.ole2 {
                mdi_convert::container::Tag::Present(b) => Some(mdi_convert::ole2::Ole2::open(b)),
                _ => None,
            };
            let bm = Decoder::with_ole2(&doc, opened)
                .decode_blc(page)
                .expect("blc");
            for y in 0..h {
                for x in 0..w {
                    grey_or_ink(&mut rgb, if bm.get(x as u32, y as u32) { 0 } else { 255 });
                }
            }
        }
        mdi_convert::container::PageKind::Ptc => {
            let mut p = raster::decode_ptc(page).expect("ptc");
            let colour = p.colour();
            while let Some(rows) = p.next_rows().expect("rows") {
                match colour {
                    Colour::Rgb => rgb.extend_from_slice(rows),
                    Colour::Grey => rows.iter().for_each(|&v| grey_or_ink(&mut rgb, v)),
                }
            }
        }
        mdi_convert::container::PageKind::Vector => panic!("vector"),
    }
    (w, h, rgb)
}

/// S1's average of `rgb` to `ow` x `oh`.
fn averaged(w: usize, h: usize, rgb: &[u8], ow: usize, oh: usize) -> Vec<u8> {
    let mut s = Scaler::new(w as u32, h as u32, ow as u32, oh as u32, Enlarge::Average).unwrap();
    let mut out = Vec::new();
    for row in rgb.chunks_exact(3 * w) {
        if s.rows_left() == 0 {
            break;
        }
        s.push_row(row).unwrap();
        while let Some(r) = s.next_row() {
            out.extend_from_slice(r);
        }
    }
    assert_eq!(out.len(), 3 * ow * oh);
    out
}

fn kinds() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("g4", build_tiff(&[g4_page(1, 41, 30)]).bytes),
        ("blcr", build_tiff(&[blcr_page(3, 50, 131)]).bytes),
        ("blct", build_tiff(&[blct_page().add(dict())]).bytes),
        ("ptc", build_tiff(&[ptc_page(2, 37, 70, 3)]).bytes),
        ("ptc-grey", build_tiff(&[ptc_page(4, 90, 33, 1)]).bytes),
    ]
}

#[test]
fn each_kind_at_its_own_dpi_is_the_decoders_pixels() {
    for (name, file) in kinds() {
        let (w, h, rgb) = own_pixels(&file, 1);
        let got = png_read::decode_checked(&run_png(&file, 1, 300));
        assert_eq!((got.width, got.height), (w, h), "{name}");
        assert_eq!(got.rows, rgb, "{name}");
        assert_eq!(got.kinds_text(), "IHDR sRGB IDAT IEND", "{name}");
    }
}

fn run_png(file: &[u8], n: u32, dpi: u32) -> Vec<u8> {
    match run(file, n, dpi) {
        Rendered::Png(bytes) => bytes,
        other => panic!("not a PNG: {other:?}"),
    }
}

#[test]
fn each_kind_at_another_dpi_is_the_area_average() {
    for (name, file) in kinds() {
        let (w, h, rgb) = own_pixels(&file, 1);
        // Reduced, enlarged, and a dpi that is not a divisor.
        for dpi in [72, 100, 150, 299, 301, 600, 1000] {
            let got = png_of(&file, 1, dpi);
            let (ow, oh) = (
                (w as f64 * f64::from(dpi) / 300.0).round().max(1.0) as usize,
                (h as f64 * f64::from(dpi) / 300.0).round().max(1.0) as usize,
            );
            assert_eq!((got.width, got.height), (ow, oh), "{name} at {dpi}");
            assert_eq!(got.rows, averaged(w, h, &rgb, ow, oh), "{name} at {dpi}");
        }
    }
}

#[test]
fn the_size_rule_rounds_each_axis_by_its_own_dpi() {
    // 100 x 50 pixels at 300 across and 150 down.
    let file = build_tiff(&[g4_page(5, 100, 50).set(Entry::rational(283, 150, 1))]).bytes;
    let doc = Document::parse(&file).unwrap();
    let p: &Page<'_> = &doc.pages[0];
    assert_eq!(output_size(p, 300), (100, 100));
    assert_eq!(output_size(p, 150), (50, 50));
    assert_eq!(output_size(p, 100), (33, 33));
    assert_eq!(output_size(p, 1), (1, 1));
    let got = png_of(&file, 1, 100);
    assert_eq!((got.width, got.height), (33, 33));
    // A half rounds up: 30 pixels at 300 dpi are 0.5 at 5 dpi and 1.5 at 15.
    let file = build_tiff(&[g4_page(5, 30, 30)]).bytes;
    let doc = Document::parse(&file).unwrap();
    assert_eq!(output_size(&doc.pages[0], 5), (1, 1));
    assert_eq!(output_size(&doc.pages[0], 15), (2, 2));
}

#[test]
fn a_vector_page_is_sized_by_points() {
    let mut p = PageSpec::new(34719, 100, 50, 0);
    p.strip = enc::emf::strip(&enc::emf::emf_of(&[]));
    let file = build_tiff(&[p]).bytes;
    let doc = Document::parse(&file).unwrap();
    // 100 x 50 pixels at 300 dpi: 24 x 12 points.
    assert_eq!(output_size(&doc.pages[0], 72), (24, 12));
    assert_eq!(output_size(&doc.pages[0], 300), (100, 50));
}

#[test]
fn past_20000_a_side_or_120_mpx_is_too_large_before_anything_is_decoded() {
    // The strip is not a G4 strip: reached, it would be `g4-coder`.
    let wide = build_tiff(&[PageSpec::new(4, 3000, 16, 10).dpi(50, 50)]).bytes;
    for (dpi, ok) in [(333, true), (334, false), (2400, false)] {
        let got = run(&wide, 1, dpi);
        match (got, ok) {
            (Rendered::Refused(r), true) => assert_eq!(r.code, Code::G4Coder, "{dpi}"),
            (Rendered::Refused(r), false) => {
                assert_eq!((r.code, r.page), (Code::TooLarge, Some(1)), "{dpi}");
                assert!(r.detail.starts_with("render output "), "{}", r.detail);
            }
            (other, _) => panic!("{dpi}: {other:?}"),
        }
    }
    // 20,000 exactly, down.
    let tall = build_tiff(&[PageSpec::new(4, 100, 10_000, 10)]).bytes;
    assert!(matches!(run(&tall, 1, 600), Rendered::Refused(r) if r.code == Code::G4Coder));
    assert!(matches!(run(&tall, 1, 601), Rendered::Refused(r) if r.code == Code::TooLarge));
    // 120 Mpx: 10,000 x 10,000 at 300 dpi; 330 dpi is 11,000 square, 121 Mpx.
    let big = build_tiff(&[PageSpec::new(4, 10_000, 10_000, 10)]).bytes;
    assert!(matches!(run(&big, 1, 330), Rendered::Refused(r) if r.code == Code::TooLarge));
    assert!(matches!(run(&big, 1, 300), Rendered::Refused(r) if r.code == Code::G4Coder));
    // 12,000 x 10,000 is exactly 120 Mpx.
    let edge = build_tiff(&[PageSpec::new(4, 12_000, 10_000, 10)]).bytes;
    assert!(matches!(run(&edge, 1, 300), Rendered::Refused(r) if r.code == Code::G4Coder));
    assert!(matches!(run(&edge, 1, 301), Rendered::Refused(r) if r.code == Code::TooLarge));
}

#[test]
fn a_page_past_the_last_is_not_a_refusal() {
    let file = build_tiff(&[g4_page(1, 20, 20), g4_page(2, 20, 20)]).bytes;
    assert_eq!(run(&file, 3, 300), Rendered::PastEnd { pages: 2 });
    assert_eq!(run(&file, 10_000, 300), Rendered::PastEnd { pages: 2 });
    assert!(matches!(run(&file, 2, 300), Rendered::Png(_)));
}

#[test]
fn only_the_container_and_the_page_asked_for_are_looked_at() {
    let bad = PageSpec::new(4, 30, 30, 20);
    let file = build_tiff(&[g4_page(1, 30, 30), bad]).bytes;
    assert!(matches!(run(&file, 1, 300), Rendered::Png(_)));
    match run(&file, 2, 300) {
        Rendered::Refused(r) => assert_eq!((r.code, r.page), (Code::G4Coder, Some(2))),
        other => panic!("{other:?}"),
    }
    // The container's own refusal.
    let file = build_tiff(&[PageSpec::new(5, 40, 40, 100)]).bytes;
    match run(&file, 1, 300) {
        Rendered::Refused(r) => assert_eq!(r.code, Code::Compression),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        run(b"not an mdi", 1, 300),
        Rendered::Refused(r) if r.code == Code::NotMdi
    ));
}

#[test]
fn a_ptc_page_whose_rows_are_not_all_wanted_reads_back_the_same() {
    // A reduction to one row never needs the last rows; the output is still the average.
    let file = build_tiff(&[ptc_page(9, 64, 200, 3)]).bytes;
    let (w, h, rgb) = own_pixels(&file, 1);
    let got = png_of(&file, 1, 7);
    let (ow, oh) = (got.width, got.height);
    assert_eq!(got.rows, averaged(w, h, &rgb, ow, oh));
}

//! Made-up files of every kind and shape.

use std::collections::BTreeMap;

use crate::common::{Entry, PageSpec, build_tiff};
use crate::enc::{Img, Rng, blc, blct, g4};
use crate::outside::{Made, judge, make, vera};
use crate::ptc_enc::Geometry;
use crate::ptc_page::{band, of_bands, ptc_page};

fn ink(seed: u64, w: usize, h: usize) -> Img {
    Img::random(&mut Rng::new(seed), w, h, 1, 4)
}

/// Dots per inch that keep a side of `most` pixels under 14 400 points, and a small one over 3.
fn dpi(page: PageSpec, w: u32, h: u32) -> PageSpec {
    let of = |side: u32| {
        if side > 12_000 {
            300
        } else {
            side.clamp(100, 600)
        }
    };
    page.set(Entry::rational(282, of(w), 1))
        .set(Entry::rational(283, of(h), 1))
}

fn g4_page(img: &Img) -> PageSpec {
    let mut page = PageSpec::new(4, img.w as u32, img.h as u32, 0);
    page.strip = g4::encode(img).0;
    dpi(page, img.w as u32, img.h as u32)
}

fn blcr_page(img: &Img) -> PageSpec {
    let mut page = PageSpec::new(34718, img.w as u32, img.h as u32, 0);
    page.strip = blc::strip(img, &blc::natural(img));
    dpi(page, img.w as u32, img.h as u32)
}

/// A page of 24 x 16, and the document's shapes for the first page's tag 37680.
fn blct_page() -> PageSpec {
    let mut page = PageSpec::new(34718, 24, 16, 0);
    page.strip = blct::good().strip();
    page
}

fn dict() -> Entry {
    Entry::bytes(37680, 7, &blct::good().ole2())
}

fn ptc(seed: u64, w: u32, h: u32, comps: u16) -> PageSpec {
    dpi(ptc_page(seed, w, h, comps), w, h)
}

fn date(page: PageSpec, text: &[u8]) -> PageSpec {
    page.set(Entry::bytes(306, 2, text))
}

fn every_kind() -> Vec<PageSpec> {
    vec![
        g4_page(&ink(1, 41, 30)).add(dict()),
        ptc(2, 37, 70, 3),
        blcr_page(&ink(3, 50, 131)),
        ptc(4, 300, 33, 1),
        blct_page(),
    ]
}

/// A file, and Creator as given and as it must be.
type Case = (&'static str, Vec<PageSpec>, Option<(String, String)>);

fn cases() -> Vec<Case> {
    let mut all: Vec<Case> = vec![];
    let mut add = |name, pages| all.push((name, pages, None));
    add("every kind", every_kind());
    for page in every_kind() {
        add("one page", vec![page.remove(37680).add(dict())]);
    }
    for w in 24..=33u32 {
        let of = w as usize;
        add(
            "width",
            vec![
                g4_page(&ink(u64::from(w), of, 13)),
                blcr_page(&ink(u64::from(w), of, 20)),
                ptc(u64::from(w), w, 17, 3),
                ptc(u64::from(w), w, 16, 1),
            ],
        );
    }
    let blank = |w, h, black: bool| Img::from_fn(w, h, |_, _| black);
    for black in [false, true] {
        let img = blank(100, 100, black);
        add("one colour", vec![g4_page(&img), blcr_page(&img)]);
    }
    // A page of a scanner at 300 dpi, of each kind.
    let letter = ink(7, 2550, 3300);
    add(
        "letter, bilevel",
        vec![g4_page(&letter), blcr_page(&letter)],
    );
    add("letter, grey", vec![ptc(8, 2550, 3300, 1)]);
    add("letter, rgb", vec![ptc(9, 2550, 3300, 3)]);
    // A `BLCT` page of some size.
    let d = blct::vector_page(false);
    let mut page = PageSpec::new(34718, d.w as u32, d.h as u32, 0);
    page.strip = d.strip();
    let page = dpi(page, d.w as u32, d.h as u32).add(Entry::bytes(37680, 7, &d.ole2()));
    add("a page of marks", vec![page]);
    // The longest sides.
    let wide = ink(10, 20_000, 120);
    add("wide, bilevel", vec![g4_page(&wide), blcr_page(&wide)]);
    let tall = ink(11, 120, 20_000);
    add("tall, bilevel", vec![g4_page(&tall), blcr_page(&tall)]);
    add(
        "wide, rgb and grey",
        vec![ptc(12, 20_000, 120, 3), ptc(13, 20_000, 120, 1)],
    );
    add(
        "tall, rgb and grey",
        vec![ptc(14, 120, 20_000, 3), ptc(15, 120, 20_000, 1)],
    );
    // 3 points by 14 400, and the other way.
    for (x, y, w, h) in [(600, 50, 25, 10_000), (50, 600, 10_000, 25)] {
        let sides = |page: PageSpec| {
            page.set(Entry::rational(282, x, 1))
                .set(Entry::rational(283, y, 1))
        };
        let img = ink(16, w, h);
        add(
            "3 points by 14 400",
            vec![
                sides(g4_page(&img)),
                sides(blcr_page(&img)),
                sides(ptc_page(17, w as u32, h as u32, 3)),
            ],
        );
    }
    // The largest page: 14 400 points a side, 100 Mpx.
    let lines = Img::from_fn(10_000, 10_000, |x, y| x % 97 == 0 || y % 89 < 3);
    let page = g4_page(&lines)
        .set(Entry::rational(282, 50, 1))
        .set(Entry::rational(283, 50, 1));
    add("14 400 points a side", vec![page]);
    // Colour that does not deflate.
    let geometry = Geometry::new(1200, 1200);
    let mut rng = Rng::new(18);
    let bands: Vec<Vec<u8>> = (0..geometry.bands)
        .map(|_| band(&mut rng, &geometry, 3, (4, 300)))
        .collect();
    add("noise, rgb", vec![of_bands(1200, 1200, 3, &bands)]);
    // Pictures that are equal, and many pages.
    let same = g4_page(&ink(19, 40, 30));
    add(
        "equal pictures",
        vec![same.clone(), g4_page(&ink(20, 40, 30)), same],
    );
    let many = (0..300).map(|i| g4_page(&ink(100 + i, 40, 30)));
    add("300 pages", many.collect());
    // The dates: of the file, and not one.
    for (name, text) in [
        ("a date", &b"2005:03:01 10:22:31\0"[..]),
        ("a leap day", b"2004:02:29 23:59:59\0"),
        ("the first year", b"0001:01:01 00:00:00\0"),
        ("the last year", b"9999:12:31 23:59:59\0"),
        ("30 February", b"2005:02:30 10:22:31\0"),
        ("no NUL", b"2005:03:01 10:22:31"),
    ] {
        add(name, vec![date(every_kind().remove(1), text)]);
    }
    // Creator: of other alphabets, with what XML escapes, and the longest.
    let long = "\u{5b57}".repeat(1500);
    for (given, want) in [
        ("an archive", "an archive"),
        ("a <b> & \"c\" (d) \\ e", "a <b> & \"c\" (d) \\ e"),
        (
            "caf\u{e9} \u{4e2d}\u{6587} \u{1f4c4}",
            "caf\u{e9} \u{4e2d}\u{6587} \u{1f4c4}",
        ),
        (&long, &long[..3000]),
    ] {
        let creator = Some((given.to_owned(), want.to_owned()));
        all.push((
            "a creator",
            vec![date(every_kind().remove(3), b"2005:03:01 10:22:31\0")],
            creator,
        ));
    }
    all
}

/// The PDF with these bytes, found once, put in place of those.
fn broken(pdf: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let found: Vec<usize> = (0..=pdf.len() - from.len())
        .filter(|&i| pdf[i..].starts_with(from))
        .collect();
    assert_eq!(found.len(), 1, "places to break");
    let mut pdf = pdf.to_vec();
    pdf[found[0]..][..to.len()].copy_from_slice(to);
    pdf
}

/// What the programs say of one made-up PDF of every kind, in their own words.
pub fn show() {
    let made = make(&build_tiff(&every_kind()).bytes, None).expect("a PDF");
    let path = format!("{}/show.pdf", crate::outside::OUT);
    std::fs::write(&path, made.pdf).expect("room");
    for (program, args) in [
        ("pdfinfo", &["-rawdates", &path][..]),
        ("pdfimages", &["-list", &path]),
        ("pdfimages", &["-png", "-p", &path, "/out/i"]),
        (
            "sh",
            &[
                "-c",
                "for f in /out/*.png; do echo $f; od -An -tu1 -j16 -N13 $f; done",
            ],
        ),
    ] {
        let out = std::process::Command::new(program)
            .args(args)
            .output()
            .expect("runs");
        print!(
            "{}",
            String::from_utf8_lossy(&[out.stdout, out.stderr].concat())
        );
    }
}

/// The cases whose index is `part` modulo `parts`.
pub fn run(part: usize, parts: usize) {
    let (mut pass, mut size, mut images) = (0, 0, BTreeMap::new());
    let cases: Vec<Case> = cases().into_iter().skip(part).step_by(parts).collect();
    for (name, pages, creator) in &cases {
        let file = build_tiff(pages).bytes;
        let creator = creator.as_ref().map(|(given, want)| (&**given, &**want));
        let made = make(&file, creator).expect("a PDF");
        let verdict = judge(&made);
        size += made.pdf.len();
        for (kind, equal) in &verdict.equal {
            let of: &mut (u32, u32) = images.entry(*kind).or_default();
            of.0 += u32::from(*equal);
            of.1 += 1;
        }
        pass += u32::from(verdict.good());
        if !verdict.good() {
            // Made-up, so all of it may be shown.
            println!("FAULT: {name}: {verdict:?}");
        }
    }
    println!(
        "made up: {pass} of {} PDFs good ({size} bytes)",
        cases.len()
    );
    for (kind, (equal, of)) in images {
        println!("made up: {kind}: {equal} of {of} images are the decoder's");
    }
}

/// The checks are seen to check: each of these must be found.
pub fn broken_ones() {
    let made = make(&build_tiff(&every_kind()).bytes, None).expect("a PDF");
    let whole = judge(&made).good();
    let part = broken(&made.pdf, b"<pdfaid:part>2<", b"<pdfaid:part>3<");
    let id = broken(&made.pdf, b"/ID", b"/IX");
    let output = broken(&made.pdf, b"/GTS_PDFA1", b"/GTS_PDFX1");
    println!(
        "broken: the whole one good {whole}; veraPDF passes it with another part {}, without the file's ID {}, without the output intent {}",
        vera(&part),
        vera(&id),
        vera(&output)
    );
    // One pixel of one page, one date, the creator.
    let mut other = ink(1, 41, 30);
    other.px[40] ^= 1;
    let mut pages = every_kind();
    pages[0] = g4_page(&other).add(dict());
    let one = make(&build_tiff(&pages).bytes, None).expect("a PDF");
    let images = Made {
        pdf: one.pdf,
        ..make(&build_tiff(&every_kind()).bytes, None).expect("a PDF")
    };
    let said = judge(&images);
    let dates = Made {
        created: "D:20050301102232".to_owned(),
        ..images
    };
    println!(
        "broken: with one pixel other, images equal {:?}; with another date looked for, pdfinfo agrees {}",
        said.equal,
        judge(&dates).info
    );
}

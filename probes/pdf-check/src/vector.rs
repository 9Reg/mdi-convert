//! Vector pages judged by veraPDF: made-up pages (every shape kind, dashes, style 6, 25 clip pieces,
//! the meta region's and the clip region's pieces together, each turn, the most points a page may
//! hold, text in an embedded face, in a bundled substitute and on a symbol line) and a sample of real files' vector pages. A real file a step refuses (read, parse, inflate,
//! records, draw, write) is counted by that step and the run goes on. The PDFs live in this
//! container's memory (and its tmpfs for veraPDF); counts and passes only are printed.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::date::Moment;
use mdi_convert::draw::{self, How, Sheet, draw_page_with};
use mdi_convert::emf::{Reader, Record, Turn};
use mdi_convert::font::Faces;
use mdi_convert::font::search::{Dirs, Limits, Search};
use mdi_convert::pdf::{Budget, Info, Writer};

use crate::enc;
use crate::enc::emf::{
    ALPHA, Bmp, COPY, PAT, bare, blt, blt_fixed, bmp, bmp_bitfields, boxed, create_brush,
    create_pen, emf_of, ext_pen, mono_brush, pair as two, poly16, stretch_dibits, word,
};
use crate::enc::font::{inflated, masked, symbol_cmap, tag, with_table};
use crate::outside::vera;
use crate::reader::ttf;
use crate::real::{is_mdi, walk};

pub const TURNS: [Turn; 4] = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];

const SETMETARGN: u32 = 28;
const SELECT: u32 = 37;
const ELLIPSE: u32 = 42;
const RECTANGLE: u32 = 43;
const EXCLUDECLIPRECT: u32 = 29;
const INTERSECTCLIPRECT: u32 = 30;
const POLYBEZIER16: u32 = 85;
const POLYGON16: u32 = 86;
const POLYLINE16: u32 = 87;
const NULL_PEN: u32 = 0x8000_0008;
const SRCAND: u32 = 0x0088_00C6;
const SRCPAINT: u32 = 0x00EE_0086;
const PSDPXAX: u32 = 0x00B8_074A;
const SRCINVERT: u32 = 0x0066_0046;
const SETROP2: u32 = 20;
const BLACK_BRUSH: u32 = 0x8000_0004;
const BLACK: u32 = 0x0000_0000;
const WHITE: u32 = 0x00FF_FFFF;
const GREY: u32 = 0x0080_8080;
const SETTEXTCOLOR: u32 = 24;
/// LOGFONT's escapement in EMR_EXTCREATEFONTINDIRECTW: the handle at 8, the LOGFONT from 12.
const ESCAPEMENT_AT: usize = 20;

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: Some("pdf-check"),
    }
}

/// The header's device is 2480 × 3508; the sheet as turned.
fn sheet(turn: Turn) -> Sheet {
    match turn {
        Turn::Quarter | Turn::ThreeQuarters => Sheet {
            pixels: [3508, 2480],
            width_pt: 842.0,
            height_pt: 595.0,
        },
        _ => Sheet {
            pixels: [2480, 3508],
            width_pt: 595.0,
            height_pt: 842.0,
        },
    }
}

/// Every made-up page is of a document whose tag 37680 holds face "A" (`text_tag`); its EMF beside
/// it, which its pictures' bits are read from.
fn page_of(records: &[Vec<u8>], turn: Turn) -> (draw::Page, Vec<u8>) {
    let emf = emf_of(records);
    let mut reader = Reader::new();
    let mut walk = reader.records(&emf).expect("records");
    let tag = text_tag();
    let mut faces = Faces::open(Some(&tag));
    let page = draw_page_with(&mut walk, turn, sheet(turn), &mut faces).expect("a page");
    (page, emf)
}

/// A made-up tag 37680 of one face, "A", masked as the document's are: a TrueType of 4 glyphs whose
/// (3,0) `cmap` gives F0DF glyph 1, F0DE glyph 2 and F010 glyph 3 (a code with no letter: its text
/// is private use, U+F010). F0DD has none (the missing glyph).
pub fn text_tag() -> Vec<u8> {
    let cmap = symbol_cmap(&[(0xF0DF, 1), (0xF0DE, 2), (0xF010, 3)]);
    let font = with_table(&ttf(4, 0, 1000, "Made"), b"cmap", &cmap);
    tag(&inflated(&[("A", masked(&font))]))
}

/// `r` with EMRTEXT's rectangle (56..72), which ETO_CLIPPED clips to, set to the encoder's box.
fn clipped(mut r: Vec<u8>) -> Vec<u8> {
    for (i, v) in enc::emf::BOX.into_iter().enumerate() {
        enc::emf::put32(&mut r, 56 + 4 * i, v as u32);
    }
    r
}

/// Texts in face "A" in blue, two records: one of found glyphs (one with no letter), one with a
/// missing glyph between found ones; the font turned by `escapement` (tenths of a degree). Then a
/// glyph index (option 0x10) clipped to its box (0x4).
fn texts(escapement: u32) -> Vec<Vec<u8>> {
    let mut font = enc::emf::font(1, "A");
    enc::emf::put32(&mut font, ESCAPEMENT_AT, escapement);
    vec![
        font,
        word(SELECT, 1),
        word(SETTEXTCOLOR, 0x00FF_0000),
        enc::emf::text_out(&[0xF0DF, 0xF010, 0xF0DE], Some(&[30, 30, 30]), 0),
        enc::emf::text_out(&[0xF0DE, 0xF0DD, 0xF0DF], Some(&[30, 30, 30]), 0),
        clipped(enc::emf::text_out(&[2, 1], Some(&[40, 40]), 0x10 | 0x4)),
    ]
}

/// Texts in fonts the document lacks (no font is searched for, so each is the same in any
/// container): "Arial" in its bundled substitute, with Dx and without (at the substitute's own
/// advances); then "Wingdings", charset 2, a symbol line: 6C (a bullet always drawn from the
/// substitute), 9F and 4A (rows of the table), and 01, a code with no row (the missing glyph,
/// its text U+F001).
fn named() -> Vec<Vec<u8>> {
    let words: Vec<u16> = "Ab 12".encode_utf16().collect();
    let mut symbols = enc::emf::font(3, "Wingdings");
    // LOGFONT's charset: the LOGFONT from 12, its byte 23.
    symbols[35] = 2;
    vec![
        enc::emf::font(2, "Arial"),
        word(SELECT, 2),
        word(SETTEXTCOLOR, 0x0000_8000),
        enc::emf::text_out(&words, Some(&[30; 5]), 0),
        enc::emf::text_out(&words, None, 0),
        symbols,
        word(SELECT, 3),
        enc::emf::text_out(&[0xF06C, 0xF09F, 0xF04A, 0xF001], Some(&[40; 4]), 0),
    ]
}

/// The shapes' brush: red.
pub const SHAPES_BRUSH: u32 = 0x0000_00FF;

fn shapes() -> Vec<Vec<u8>> {
    shapes_wrong(0, SHAPES_BRUSH)
}

/// [`shapes`] with its rectangle moved `dx` device pixels right and its brush `brush`: the
/// `render` head's cases that are wrong on purpose.
pub fn shapes_wrong(dx: i32, brush: u32) -> Vec<Vec<u8>> {
    let tri: &[(i16, i16)] = &[(100, 100), (400, 120), (250, 500)];
    vec![
        create_brush(1, 0, brush, 0),
        create_pen(2, 0, 3, 0x0000_FF00),
        word(SELECT, 1),
        word(SELECT, 2),
        boxed(RECTANGLE, [50 + dx, 50, 300 + dx, 200]),
        boxed(ELLIPSE, [400, 400, 900, 700]),
        poly16(POLYGON16, tri),
        poly16(POLYLINE16, &[(10, 900), (1000, 950), (1200, 1400)]),
        poly16(
            POLYBEZIER16,
            &[(10, 1000), (200, 1100), (400, 900), (600, 1000)],
        ),
        word(SELECT, NULL_PEN),
        poly16(POLYGON16, &[(1500, 1500), (2000, 1600), (1700, 2200)]),
    ]
}

fn dashes() -> Vec<Vec<u8>> {
    let mut rs = vec![];
    let pens: [(u32, &[u32]); 5] = [
        (0x0001_0207, &[6, 3]),    // geometric, flat
        (0x0001_0007, &[1, 2]),    // geometric, round: dots
        (0x0000_0007, &[2, 1]),    // cosmetic: x3 at width 1
        (0x0001_0207, &[5, 2, 1]), // an odd count
        (0x0001_0207, &[1; 17]),   // too many: solid
    ];
    for (i, (style, d)) in pens.iter().enumerate() {
        let h = i as u32 + 1;
        let y = 100 + 300 * i as i16;
        rs.extend([
            ext_pen(h, *style, d),
            word(SELECT, h),
            poly16(POLYLINE16, &[(10, y), (1000, y + 50), (1200, y + 250)]),
            poly16(
                POLYBEZIER16,
                &[(1300, y), (1500, y + 200), (1700, y - 100), (2000, y)],
            ),
        ]);
    }
    rs
}

fn style6() -> Vec<Vec<u8>> {
    vec![
        create_brush(1, 0, 0x00FF_FF00, 0),
        word(SELECT, 1),
        create_pen(2, 6, 15, 0x0000_0080),
        word(SELECT, 2),
        boxed(RECTANGLE, [100, 100, 900, 600]),
        boxed(ELLIPSE, [1000, 100, 1800, 600]),
        boxed(RECTANGLE, [100, 800, 110, 805]), // smaller than the pen: filled
    ]
}

/// A box under the rectangle and `pieces` excluded boxes.
fn pieces(n: usize) -> Vec<Vec<u8>> {
    let mut rs = vec![
        create_brush(1, 0, 0x0000_8000, 0),
        word(SELECT, 1),
        boxed(INTERSECTCLIPRECT, [20, 20, 2000, 3000]),
    ];
    for i in 0..n as i32 {
        rs.push(boxed(
            EXCLUDECLIPRECT,
            [40 * i + 30, 30, 40 * i + 50, 60 + 10 * i],
        ));
    }
    rs.push(boxed(RECTANGLE, [0, 0, 1500, 1500]));
    rs.push(boxed(ELLIPSE, [100, 100, 1400, 1400]));
    rs
}

/// A box under the rectangle, `meta` excluded boxes moved into the meta region by SETMETARGN, then
/// `clip` more in the clip region: both regions' pieces are pushed around each drawing.
fn meta_pieces(meta: usize, clip: usize) -> Vec<Vec<u8>> {
    let exclude = |i: i32| boxed(EXCLUDECLIPRECT, [40 * i + 30, 30, 40 * i + 50, 60 + 10 * i]);
    let mut rs = vec![
        create_brush(1, 0, 0x0080_0000, 0),
        word(SELECT, 1),
        boxed(INTERSECTCLIPRECT, [20, 20, 2000, 3000]),
    ];
    rs.extend((0..meta as i32).map(exclude));
    rs.push(bare(SETMETARGN));
    rs.extend((meta as i32..(meta + clip) as i32).map(exclude));
    rs.push(boxed(RECTANGLE, [0, 0, 1500, 1500]));
    rs.push(boxed(ELLIPSE, [100, 100, 1400, 1400]));
    rs
}

/// The most points a page holds (spec 0001 §8: 1 000 000 a page, 65 536 a record): 15 lines of
/// 65 535 points.
fn most_points() -> Vec<Vec<u8>> {
    let mut rs = vec![create_pen(1, 0, 1, 0), word(SELECT, 1)];
    for r in 0..15i32 {
        let pts: Vec<(i16, i16)> = (0..65_535i32)
            .map(|i| ((i % 2400) as i16, (r * 200 + i / 2400 * 7) as i16))
            .collect();
        rs.push(poly16(POLYLINE16, &pts));
    }
    rs
}

/// SRCCOPY pictures of each depth the writer takes: 1, 4, 8 bpp through the table, 24 and 32.
fn pictures() -> Vec<Vec<u8>> {
    [1, 4, 8, 24, 32]
        .iter()
        .map(|&bpp| stretch_dibits(COPY, Some(&bmp(4, 4, bpp))))
        .chain([blt(77, COPY, Some(&bmp(4, 4, 24)))])
        .collect()
}

/// A 4 x 4 DIB at `bpp` whose table begins with `colours` (0x00RRGGBB), the rest black.
fn tabled(bpp: u16, colours: &[u32]) -> Bmp {
    let mut b = bmp(4, 4, bpp);
    let (quads, _) = b.info.as_chunks_mut::<4>();
    for (quad, c) in quads.iter_mut().skip(10).zip(colours) {
        *quad = c.to_le_bytes();
    }
    b
}

/// Image masks of each kind (spec 0001 §3a, "Stencils"): SRCAND of 1 bpp and of 8 bpp black and
/// white, PSDPxax of 1 bpp with a solid red brush.
fn stencils() -> Vec<Vec<u8>> {
    vec![
        stretch_dibits(SRCAND, Some(&tabled(1, &[BLACK, WHITE]))),
        stretch_dibits(SRCAND, Some(&tabled(8, &[WHITE]))),
        create_brush(1, 0, 0x0000_00FF, 0),
        word(SELECT, 1),
        stretch_dibits(PSDPXAX, Some(&tabled(1, &[WHITE, BLACK]))),
    ]
}

/// The pair (spec 0001 §3a): SRCPAINT of 1 bpp, a mask painting white, then SRCAND of 8 bpp of
/// other colours on the same box, the picture in blend mode Multiply; then a SRCAND alone, Multiply
/// too.
fn pair() -> Vec<Vec<u8>> {
    vec![
        stretch_dibits(SRCPAINT, Some(&tabled(1, &[BLACK, WHITE]))),
        stretch_dibits(SRCAND, Some(&tabled(8, &[WHITE, GREY]))),
        stretch_dibits(SRCAND, Some(&tabled(8, &[GREY, WHITE]))),
    ]
}

/// Pattern brushes (CREATEMONOBRUSH): 8 x 8 bottom-up and 7 x 5 top-down cells, in red and blue,
/// on a RECTANGLE, a POLYGON16 with the null pen and a PATCOPY, at origin 0, 0 and at (3, -2).
fn patterns() -> Vec<Vec<u8>> {
    let cell = |w: i32, h: i32| {
        let mut b = bmp(w, h, 1);
        for (i, v) in b.bits.iter_mut().enumerate() {
            *v = if i % 2 == 0 { 0xAA } else { 0x3C };
        }
        b
    };
    vec![
        word(24, 0x0000_00FF),
        word(25, 0x00FF_0000),
        mono_brush(1, &cell(8, 8)),
        word(37, 1),
        boxed(43, [100, 100, 400, 300]),
        mono_brush(2, &cell(7, -5)),
        word(37, 2),
        two(13, 3, -2),
        word(37, 0x8000_0008),
        poly16(86, &[(500, 100), (900, 100), (700, 400)]),
        blt_fixed(76, PAT),
    ]
}

/// ALPHABLEND (spec 0001 §3a, "Alpha"): a bottom-up and a top-down 32 bpp DIB, premultiplied
/// (each channel at most its alpha, alphas 0 to 255), and one whose channels pass their alpha (a
/// hostile picture, clamped).
fn alpha() -> Vec<Vec<u8>> {
    let premultiplied = |h: i32| {
        let mut b = bmp(4, h, 32);
        for (i, px) in b.bits.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let a = (i * 17) as u8;
            *px = [a / 2, a / 3, a, a];
        }
        b
    };
    vec![
        blt(114, ALPHA, Some(&premultiplied(4))),
        blt(114, ALPHA, Some(&premultiplied(-4))),
        blt(114, ALPHA, Some(&bmp(4, 4, 32))),
        // As Windows writes them: compression 3, the masks after the header.
        blt(114, ALPHA, Some(&bmp_bitfields(4, 4))),
    ]
}

/// The SRCINVERT trio (spec 0001 §3a) after `before`: a 24 bpp picture, a black triangle under
/// ROP2 9 with the null pen, the same picture again; drawn as the picture clipped to the triangle.
fn trio(before: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let invert = || stretch_dibits(SRCINVERT, Some(&bmp(4, 4, 24)));
    let mut rs = before;
    rs.extend([
        word(SELECT, BLACK_BRUSH),
        word(SELECT, NULL_PEN),
        word(SETROP2, 9),
        invert(),
        poly16(POLYGON16, &[(100, 200), (108, 200), (104, 208)]),
        invert(),
    ]);
    rs
}

/// The trio under 25 pieces: the rectangle, 25 pieces and the polygon around one drawing.
fn trio_in_pieces() -> Vec<Vec<u8>> {
    let mut clips = pieces(25);
    clips.truncate(clips.len() - 2); // The clip records only, not the two shapes.
    trio(clips)
}

/// The PDF of `pages` (each with its inflated EMF, which its pictures are read from) and the
/// pictures the writer left out, or `None` when the writer refuses one (a cap of §8): never a
/// panic, so a run goes on past it.
fn pdf_of(pages: Vec<(draw::Page, Vec<u8>)>) -> Option<(Vec<u8>, usize)> {
    let mut writer = Writer::new(&info(), Budget::new()).ok()?;
    let mut left = 0;
    for (page, emf) in pages {
        let (next, left_out) = writer.add_vector_page(page, &emf).ok()?;
        writer = next;
        left += left_out.len();
    }
    Some((writer.finish().ok()?, left))
}

/// A made-up case: its name, its records, and what its PDF must hold (a case whose pictures go
/// unsupported or later, nothing drawn and veraPDF still passing, fails; a picture or text case must
/// also draw every record, and a text case needs the face's font file, so a text that waited as a
/// named font fails).
pub type Case = (&'static str, fn() -> Vec<Vec<u8>>, &'static [&'static [u8]]);

/// The made-up cases, each drawn on the four turns.
pub fn cases() -> [Case; 20] {
    const NONE: &[&[u8]] = &[];
    [
        ("pictures", pictures, &[b"/Subtype/Image"]),
        ("patterns", patterns, &[b"/PatternType 1"]),
        ("stencils", stencils, &[b"/ImageMask true"]),
        ("pair and Multiply", pair, &[b"/ImageMask true", b"/Multiply"]),
        ("ALPHABLEND", alpha, &[b"/SMask"]),
        ("SRCINVERT trio", || trio(Vec::new()), &[b"/Subtype/Image"]),
        ("SRCINVERT trio after 25 pieces", trio_in_pieces, &[b"/Subtype/Image"]),
        ("shapes", shapes, NONE),
        ("dashes", dashes, NONE),
        ("style 6", style6, NONE),
        ("1 piece", || pieces(1), NONE),
        ("25 pieces", || pieces(25), NONE),
        ("26 pieces (nothing drawn)", || pieces(26), NONE),
        ("12 meta + 13 clip pieces", || meta_pieces(12, 13), NONE),
        ("12 meta + 14 clip pieces (nothing drawn)", || meta_pieces(12, 14), NONE),
        ("most points", most_points, NONE),
        ("texts, level", || texts(0), &[b"/FontFile2"]),
        ("texts, turned 90 degrees", || texts(900), &[b"/FontFile2"]),
        ("texts, turned 45 degrees", || texts(450), &[b"/FontFile2"]),
        ("named fonts: a substitute and a symbol line", named, &[b"/FontFile2"]),
    ]
}

/// Made-up pages: one PDF a case, each turn a page of it.
pub fn made() {
    let cases = cases();
    let total = cases.len();
    let mut pass = 0;
    for (name, records, needs) in cases {
        let rs = records();
        let pages: Vec<(draw::Page, Vec<u8>)> = TURNS.iter().map(|t| page_of(&rs, *t)).collect();
        let drawn: u64 = pages.iter().map(|(p, _)| p.facts.drawn).sum();
        let kept = pages.iter().map(|(p, _)| p.pieces.len()).max().unwrap_or(0);
        let runs: usize = pages
            .iter()
            .flat_map(|(p, _)| &p.drawings)
            .map(|d| d.texts.len())
            .sum();
        let missing: u64 = pages.iter().map(|(p, _)| p.facts.text.missing_glyphs).sum();
        let no_unicode: u64 = pages.iter().map(|(p, _)| p.facts.text.no_unicode).sum();
        let whole = pages
            .iter()
            .all(|(p, _)| p.facts.unsupported.is_empty() && p.facts.not_drawn_yet.is_empty());
        if !needs.is_empty() && !whole {
            println!("vector made: {name}: a record unsupported or left for later: FAIL");
            continue;
        }
        let Some((pdf, 0)) = pdf_of(pages) else {
            println!("vector made: {name}: not written, or a picture left out: FAIL");
            continue;
        };
        let absent = needs
            .iter()
            .filter(|n| !pdf.windows(n.len()).any(|w| w == **n))
            .count();
        if absent > 0 {
            println!("vector made: {name}: {absent} expected objects not in the PDF: FAIL");
            continue;
        }
        let ok = vera(&pdf);
        pass += u32::from(ok);
        println!(
            "vector made: {name}, 4 turns, {drawn} drawn, {kept} pieces a page, {runs} text runs, {missing} missing glyphs, {no_unicode} no unicode, {} bytes: {}",
            pdf.len(),
            if ok { "PASS" } else { "FAIL" }
        );
    }
    println!("vector made: {pass} of {total} pass");
}

/// Why a real file was skipped: the step that refused it (counts only, never a name).
#[derive(Default)]
struct Skipped {
    read: usize,
    parsed: usize,
    inflated: usize,
    records: usize,
    drawn: usize,
    written: usize,
}

/// A real file's vector pages, drawn, or the step that refused them.
fn drawn_pages(path: &Path, skipped: &mut Skipped) -> Option<Vec<(draw::Page, Vec<u8>)>> {
    drawn_pages_with(path, skipped, &[])
}

/// [`drawn_pages`], the named fonts searched in `font_dirs` (as `--font-dir`; no system folder).
fn drawn_pages_with(
    path: &Path,
    skipped: &mut Skipped,
    font_dirs: &[PathBuf],
) -> Option<Vec<(draw::Page, Vec<u8>)>> {
    let Ok(data) = fs::read(path) else {
        skipped.read += 1;
        return None;
    };
    let Ok(doc) = Document::parse(&data) else {
        skipped.parsed += 1;
        return None;
    };
    // The file's embedded fonts, read once (spec 0001 §3d).
    let mut faces = Faces::open(match doc.ole2 {
        Tag::Present(v) => Some(v),
        Tag::Absent | Tag::Unreadable(_) => None,
    });
    if !font_dirs.is_empty() {
        let dirs = Dirs {
            system: vec![],
            font_dirs: font_dirs.to_vec(),
        };
        faces = faces.searching(Search::new(dirs, Limits::default()));
    }
    let mut reader = Reader::new();
    let mut drawn = vec![];
    for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
        let Ok(strip) = reader.inflate(page) else {
            skipped.inflated += 1;
            return None;
        };
        let turn = strip.header().turn;
        let Ok(mut records) = reader.records(strip.emf()) else {
            skipped.records += 1;
            return None;
        };
        let Ok(list) = draw_page_with(&mut records, turn, Sheet::of(page), &mut faces) else {
            skipped.drawn += 1;
            return None;
        };
        drawn.push((list, strip.emf().to_vec()));
    }
    Some(drawn)
}

/// Every real file's vector pages drawn, one line a page: the file's place in the sorted list, the
/// page's place among its vector pages, and a hash of its drawing list (drawings, facts, font keys).
/// Run on two versions of the code and compared, it counts the pages a change alters. With
/// `/fonts` mounted (`run.sh digest fonts`), its folders are searched for named fonts as
/// `--font-dir`s: macOS's own fonts, so that a symbol font is found as on a Mac. Numbers only.
pub fn digest() {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut all: Vec<PathBuf> = Vec::new();
    walk(Path::new("/media"), &mut all);
    all.sort();
    all.retain(|p| is_mdi(p));
    let fonts: Vec<PathBuf> = fs::read_dir("/fonts")
        .map(|d| {
            let mut v: Vec<PathBuf> = d.flatten().map(|e| e.path()).collect();
            v.sort();
            v
        })
        .unwrap_or_default();
    let mut skipped = Skipped::default();
    let mut pages = 0;
    for (i, path) in all.iter().enumerate() {
        let Some(drawn) = drawn_pages_with(path, &mut skipped, &fonts) else {
            println!("digest: {i} skipped");
            continue;
        };
        for (n, (p, _)) in drawn.iter().enumerate() {
            let mut h = DefaultHasher::new();
            let keys: Vec<_> = p.fonts.iter().map(|f| &f.key).collect();
            format!("{:?}{:?}{keys:?}", p.drawings, p.facts).hash(&mut h);
            println!("digest: {i} {n} {:016x}", h.finish());
            pages += 1;
        }
    }
    println!(
        "digest: {} MDI files, {pages} vector pages, {} font folders",
        all.len(),
        fonts.len()
    );
}

/// A sample of `wanted` real files with vector pages, in turns over the sorted list: each file's
/// vector pages one PDF.
pub fn real(wanted: usize) {
    let mut all: Vec<PathBuf> = Vec::new();
    walk(Path::new("/media"), &mut all);
    all.sort();
    all.retain(|p| is_mdi(p));
    let with: Vec<&PathBuf> = all
        .iter()
        .filter(|p| {
            fs::read(p).ok().is_some_and(|b| {
                Document::parse(&b)
                    .is_ok_and(|d| d.pages.iter().any(|p| p.kind == PageKind::Vector))
            })
        })
        .collect();
    let step = (with.len() / wanted.max(1)).max(1);
    let (mut pass, mut fail, mut pages, mut bytes, mut left) = (0, 0, 0, 0, 0);
    let mut skipped = Skipped::default();
    for path in with.iter().step_by(step).take(wanted) {
        let Some(drawn) = drawn_pages(path, &mut skipped) else {
            continue;
        };
        let count = drawn.len();
        let Some((pdf, left_out)) = pdf_of(drawn) else {
            skipped.written += 1;
            continue;
        };
        pages += count;
        bytes += pdf.len();
        left += left_out;
        if vera(&pdf) {
            pass += 1;
        } else {
            fail += 1;
        }
    }
    let Skipped {
        read,
        parsed,
        inflated,
        records,
        drawn,
        written,
    } = skipped;
    println!(
        "vector real: {pass} pass, {fail} fail, of {} files with vector pages ({pages} pages, {bytes} bytes of PDF, {left} pictures left out)",
        with.len()
    );
    println!(
        "vector real: skipped {} (not read {read}, not parsed {parsed}, not inflated {inflated}, records refused {records}, not drawn {drawn}, not written {written})",
        read + parsed + inflated + records + drawn + written
    );
}

/// Whether a drawing is the pair's first half: SRCPAINT's image mask, painting white (spec 0001 §3a).
fn is_pair_mask(d: &draw::Drawing) -> bool {
    let white = draw::Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    // The pair's SRCPAINT half paints where the table colour is white; a PSDPxax mask under a
    // white brush paints white too, but where it is black: not a pair (169 such masks on the local
    // files, 2026-12-12).
    d.picture.as_ref().is_some_and(
        |p| matches!(p.how, How::Stencil { on, paint } if on == white && paint == white),
    )
}

/// Whether `d` is any mask painting white: the pair's half, or a PSDPxax under a white brush.
fn paints_white(d: &draw::Drawing) -> bool {
    let white = draw::Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    d.picture
        .as_ref()
        .is_some_and(|p| matches!(p.how, How::Stencil { paint, .. } if paint == white))
}

/// Why a white-painting mask is not followed at once by a Multiply picture: what it is (the pair's
/// SRCPAINT half paints where white, `on` white; a PSDPxax under a white brush paints white where
/// black, `on` black) and what drawing follows it.
fn cause(d: &draw::Drawing, next: Option<&draw::Drawing>) -> String {
    let white = draw::Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    let what = match d.picture.as_ref().map(|p| &p.how) {
        Some(How::Stencil { on, .. }) if *on == white => "SRCPAINT half (on white)",
        Some(How::Stencil { .. }) => "mask on black painting white (record {r})",
        _ => "other",
    }
    .replace("{r}", &d.record.to_string());
    let after = match next {
        None => "last drawing".to_string(),
        Some(n) => match n.picture.as_ref().map(|p| &p.how) {
            Some(h) => {
                let name = match h {
                    How::Stencil { on, paint } if *on == white && *paint == white => "white mask",
                    How::Stencil { paint, .. } if *paint == white => "mask painting white",
                    How::Stencil { .. } => "mask",
                    How::Image => "image",
                    How::Multiply => "Multiply",
                    How::Alpha => "alpha",
                    How::Invert { .. } => "invert",
                };
                format!("next a {name} (record {})", n.record)
            }
            None => format!("next record {} without picture", n.record),
        },
    };
    format!("{what}; {after}")
}

/// The SRCPAINT records of 1 bpp in `emf`, drawn or not: BITBLT, STRETCHBLT and STRETCHDIBITS with
/// a DIB of one bit a pixel. A page's count less its pairs drawn is the SRCPAINTs that no SRCAND
/// followed (or that were left out), so "none alone" can fail.
fn srcpaint_1bpp(emf: &[u8]) -> Option<usize> {
    let mut reader = Reader::new();
    let mut walk = reader.records(emf).ok()?;
    let mut n = 0;
    while let Ok(Some(r)) = walk.next_record() {
        let (rop, dib) = match &r {
            Record::BitBlt(b) | Record::StretchBlt(b) => (b.rop, b.dib.as_ref()),
            Record::StretchDiBits(s) => (s.rop, s.dib.as_ref()),
            _ => continue,
        };
        n += usize::from(rop == SRCPAINT && dib.is_some_and(|d| d.bit_count == 1));
    }
    Some(n)
}

/// Every real file's vector pages that hold the SRCPAINT / SRCAND pair: counted (files, pages, pairs,
/// the SRCAND halves drawn in Multiply), and each file's pair pages one PDF, given to veraPDF.
pub fn pairs() {
    let mut all: Vec<PathBuf> = Vec::new();
    walk(Path::new("/media"), &mut all);
    all.sort();
    all.retain(|p| is_mdi(p));
    let mut skipped = Skipped::default();
    let (mut files, mut pages, mut pairs, mut multiply, mut vector_pages) = (0, 0, 0, 0, 0);
    let (mut pass, mut fail, mut bytes, mut left) = (0, 0, 0, 0);
    let mut unpaired: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let (mut seen, mut drawn_pairs, mut unread) = (0, 0, 0);
    for path in &all {
        let Some(drawn) = drawn_pages(path, &mut skipped) else {
            continue;
        };
        vector_pages += drawn.len();
        // Over every vector page: the SRCPAINTs of 1 bpp in the EMF against the pairs drawn, and the
        // census of every white-painting mask (the pair's half and a PSDPxax under a white brush).
        for (p, emf) in &drawn {
            match srcpaint_1bpp(emf) {
                Some(n) => seen += n,
                None => unread += 1,
            }
            drawn_pairs += p.drawings.iter().filter(|d| is_pair_mask(d)).count();
            for (i, d) in p.drawings.iter().enumerate() {
                let next = p.drawings.get(i + 1).and_then(|n| n.picture.as_ref());
                if paints_white(d) && !next.is_some_and(|n| matches!(n.how, How::Multiply)) {
                    *unpaired.entry(cause(d, p.drawings.get(i + 1))).or_insert(0) += 1;
                }
            }
        }
        let with: Vec<(draw::Page, Vec<u8>)> = drawn
            .into_iter()
            .filter(|(p, _)| p.drawings.iter().any(is_pair_mask))
            .collect();
        if with.is_empty() {
            continue;
        }
        files += 1;
        pages += with.len();
        for (p, _) in &with {
            for (i, d) in p.drawings.iter().enumerate() {
                let next = p.drawings.get(i + 1).and_then(|n| n.picture.as_ref());
                if is_pair_mask(d) {
                    pairs += 1;
                    multiply += usize::from(next.is_some_and(|n| matches!(n.how, How::Multiply)));
                }
            }
        }
        let Some((pdf, left_out)) = pdf_of(with) else {
            skipped.written += 1;
            continue;
        };
        bytes += pdf.len();
        left += left_out;
        if vera(&pdf) {
            pass += 1;
        } else {
            fail += 1;
        }
    }
    println!(
        "pairs: {} MDI files, {vector_pages} vector pages drawn; {files} files, {pages} pages hold {pairs} pairs ({multiply} with their SRCAND in Multiply next)",
        all.len()
    );
    println!(
        "pairs: {seen} SRCPAINT records of 1 bpp in the EMFs ({unread} pages' EMFs unread), {drawn_pairs} pairs drawn: {} alone",
        seen.saturating_sub(drawn_pairs)
    );
    let white: usize = unpaired.values().sum();
    println!("pairs: {white} masks painting white with no Multiply next, on every vector page");
    for (why, n) in &unpaired {
        println!("pairs:   {n} {why}");
    }
    println!(
        "pairs: veraPDF {pass} pass, {fail} fail ({bytes} bytes of PDF, {left} pictures left out); skipped files {}",
        skipped.read + skipped.parsed + skipped.inflated + skipped.records + skipped.drawn + skipped.written
    );
}

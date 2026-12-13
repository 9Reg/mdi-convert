//! Check 2 of spec 0001 §3d, the proof, and the fonts that pass both checks drawn by the real writer.

#[path = "common/pdf.rs"]
mod reader;

use std::time::SystemTime;

use mdi_convert::date::Moment;
use mdi_convert::font::{
    self, Blank, Font, Lookup, MAX_RUN_GLYPHS, NotFound, Origin, Proofs, check_face,
};
use mdi_convert::limits::{MAX_FONTS, MAX_PDF_BYTES, MAX_PROOFS};
use mdi_convert::pdf::{Budget, Cap, Info, OverCap, WriteError, Writer};
use reader::ttf;

/// Both checks of a face, as the first proof of a file.
fn prove_face(file: &[u8], index: u32, origin: Origin) -> Result<Font, NotFound> {
    font::prove_face(file, index, origin, &mut Proofs::new())
}

mod build {
    //! Fonts made from the tables of `ttf`, changed: other glyphs, other tables, a collection.

    use std::collections::BTreeMap;

    use super::ttf;

    pub type Tables = BTreeMap<[u8; 4], Vec<u8>>;

    fn be16(b: &[u8], at: usize) -> usize {
        usize::from(u16::from_be_bytes([b[at], b[at + 1]]))
    }

    fn be32(b: &[u8], at: usize) -> usize {
        u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize
    }

    /// The tables of a plain font.
    pub fn tables(font: &[u8]) -> Tables {
        (0..be16(font, 4))
            .map(|i| 12 + 16 * i)
            .map(|e| {
                let (at, len) = (be32(font, e + 8), be32(font, e + 12));
                (
                    font[e..e + 4].try_into().unwrap(),
                    font[at..at + len].to_vec(),
                )
            })
            .collect()
    }

    /// The table `tag` of a plain font.
    pub fn table(font: &[u8], tag: &[u8; 4]) -> Vec<u8> {
        tables(font).remove(tag).unwrap()
    }

    /// A face of `tables` with sfnt version `version`, its offsets counted from `base` in the file.
    pub fn face(version: u32, tables: &Tables, base: usize) -> Vec<u8> {
        let n = tables.len() as u16;
        let e = n.ilog2() as u16;
        let mut out = version.to_be_bytes().to_vec();
        for v in [n, 16 << e, e, 16 * n - (16 << e)] {
            out.extend(v.to_be_bytes());
        }
        let mut at = base + 12 + 16 * tables.len();
        for (tag, data) in tables {
            out.extend(tag);
            for v in [0, at as u32, data.len() as u32] {
                out.extend(v.to_be_bytes());
            }
            at += data.len().next_multiple_of(4);
        }
        for data in tables.values() {
            out.extend(data);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    }

    pub fn font(tables: &Tables) -> Vec<u8> {
        face(0x0001_0000, tables, 0)
    }

    /// A collection of the faces, in their order.
    pub fn ttc(faces: &[Tables]) -> Vec<u8> {
        let mut out = b"ttcf".to_vec();
        out.extend(0x0001_0000u32.to_be_bytes());
        out.extend((faces.len() as u32).to_be_bytes());
        let mut bodies = Vec::new();
        let mut at = 12 + 4 * faces.len();
        for t in faces {
            out.extend((at as u32).to_be_bytes());
            let body = face(0x0001_0000, t, at);
            at += body.len();
            bodies.push(body);
        }
        for body in bodies {
            out.extend(body);
        }
        out
    }

    /// The square glyph of `ttf`.
    pub fn square() -> Vec<u8> {
        table(&ttf(1, 0, 1000, "Made"), b"glyf")
    }

    /// A simple glyph that says it has `points` points, without them.
    pub fn points(points: u16) -> Vec<u8> {
        let mut g = Vec::new();
        for v in [1u16, 0, 0, 500, 500, points - 1, 0] {
            g.extend(v.to_be_bytes());
        }
        g.resize(16, 0);
        g
    }

    /// A composite of `components`, each at 0, 0 with byte arguments.
    pub fn composite(components: &[u16]) -> Vec<u8> {
        let mut g = Vec::new();
        for v in [0xFFFFu16, 0, 0, 500, 500] {
            g.extend(v.to_be_bytes());
        }
        for (i, &c) in components.iter().enumerate() {
            let more = if i + 1 < components.len() { 0x0020 } else { 0 };
            for v in [0x0002 | more, c, 0] {
                g.extend(v.to_be_bytes());
            }
        }
        g.resize(g.len().next_multiple_of(4), 0);
        g
    }

    /// The tables of `ttf` with these glyphs (glyph 0 first) in place of its own.
    pub fn with_glyphs(glyphs: &[Vec<u8>]) -> Tables {
        let mut t = tables(&ttf(1, 0, 1000, "Made"));
        let n = glyphs.len() as u16;
        let (mut glyf, mut loca) = (Vec::new(), vec![0u8; 4]);
        for g in glyphs {
            glyf.extend(g);
            loca.extend((glyf.len() as u32).to_be_bytes());
        }
        t.insert(*b"glyf", glyf);
        t.insert(*b"loca", loca);
        t.get_mut(b"maxp").unwrap()[4..6].copy_from_slice(&n.to_be_bytes());
        t.get_mut(b"hhea").unwrap()[34..36].copy_from_slice(&n.to_be_bytes());
        t.insert(*b"hmtx", [1, 244, 0, 0].repeat(glyphs.len()));
        t
    }

    /// An `OS/2` of version 0, 78 bytes, with this fsType.
    pub fn os2(fs_type: u16) -> Vec<u8> {
        let mut t = vec![0u8; 78];
        t[4..6].copy_from_slice(&400u16.to_be_bytes());
        t[8..10].copy_from_slice(&fs_type.to_be_bytes());
        t[68..70].copy_from_slice(&800u16.to_be_bytes());
        t[70..72].copy_from_slice(&(-200i16).to_be_bytes());
        t
    }
}

use build::{Tables, composite, font, points, square, with_glyphs};

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: Moment::from(SystemTime::UNIX_EPOCH),
        creator: None,
    }
}

/// A PDF of one page drawing glyphs 1 to n − 1 of `font`, as the real writer makes it.
fn try_page_of(font: &Font) -> Result<Vec<u8>, WriteError> {
    let glyphs: Vec<(u16, char, f32)> = (1..font.glyphs())
        .map(|g| {
            (
                g,
                char::from_u32(0x4E00 + u32::from(g) % 20_000).unwrap(),
                0.5,
            )
        })
        .collect();
    let runs: Vec<_> = glyphs
        .chunks(1000)
        .enumerate()
        .map(|(i, chunk)| font.run((10.0, 20.0 + i as f32), 12.0, chunk).unwrap())
        .collect();
    Writer::new(&info(), Budget::new())?
        .add_text_page(595.0, 842.0, &runs)?
        .finish()
}

fn page_of(font: &Font) -> Vec<u8> {
    let pdf = try_page_of(font).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    pdf
}

/// Both checks, then a page of every glyph in the real writer.
fn passes(font: &[u8], index: u32) -> Result<Font, NotFound> {
    let font = prove_face(font, index, Origin::File)?;
    page_of(&font);
    Ok(font)
}

#[test]
fn a_well_formed_font_passes_the_proof_and_draws_in_the_writer() {
    let font = passes(&ttf(300, 3, 1000, "Made"), 0).unwrap();
    assert_eq!((font.glyphs(), font.units_per_em()), (300, 1000));
}

/// A `cmap` of one (3,1) format 4 subtable: 0x09 and 0x41 to glyph 1, 0x42 to glyph 2.
fn cmap_31() -> Vec<u8> {
    let mut t = Vec::new();
    for v in [0u16, 1, 3, 1, 0, 12] {
        t.extend(v.to_be_bytes());
    }
    let deltas = [1u16.wrapping_sub(9), 1u16.wrapping_sub(0x41), 1];
    let words: Vec<u16> = [
        4, 40, 0, 6, 4, 1, 2, 0x09, 0x42, 0xFFFF, 0, 0x09, 0x41, 0xFFFF,
    ]
    .into_iter()
    .chain(deltas)
    .chain([0, 0, 0])
    .collect();
    for v in words {
        t.extend(v.to_be_bytes());
    }
    t
}

#[test]
fn a_proved_font_holds_the_cmap_that_check_1_read() {
    let mut t = with_glyphs(&[square(), square(), square()]);
    t.insert(*b"cmap", cmap_31());
    let font = prove_face(&font(&t), 0, Origin::File).unwrap();
    assert_eq!(font.glyph(0x41, Lookup::Unicode), 1);
    assert_eq!(font.glyph(0x42, Lookup::Unicode), 2);
    assert_eq!(font.glyph(0x43, Lookup::Unicode), 0);
    assert_eq!(font.code(1, Lookup::Unicode), Some(0x41));
    assert_eq!(font.code(2, Lookup::Unicode), Some(0x42));
    assert_eq!(font.code(0, Lookup::Unicode), None);
    assert!(!font.is_symbol_font());
}

#[test]
fn a_run_hands_krilla_only_glyphs_1_to_n_minus_1() {
    let font = prove_face(&ttf(4, 0, 1000, "Made"), 0, Origin::File).unwrap();
    assert!(font.run((0.0, 0.0), 1.0, &[(0, 'a', 0.5)]).is_none());
    assert!(font.run((0.0, 0.0), 1.0, &[(4, 'a', 0.5)]).is_none());
    assert!(font.run((0.0, 0.0), 1.0, &[(3, 'a', 0.5)]).is_some());
    assert!(font.run((0.0, 0.0), 1.0, &[]).is_none());
}

#[test]
fn a_run_refuses_what_the_filter_changes_and_numbers_out_of_range() {
    let font = prove_face(&ttf(4, 0, 1000, "Made"), 0, Origin::File).unwrap();
    for c in ['\0', '\u{1F}', '\u{FEFF}', '\u{FFFE}', '\u{10FFFF}'] {
        assert!(font.run((0.0, 0.0), 1.0, &[(1, c, 0.5)]).is_none(), "{c:?}");
    }
    for v in [f32::NAN, f32::INFINITY, 1.0e6 + 100.0, -2.0e6] {
        assert!(font.run((v, 0.0), 1.0, &[(1, 'a', 0.5)]).is_none());
        assert!(font.run((0.0, 0.0), v, &[(1, 'a', 0.5)]).is_none());
        assert!(font.run((0.0, 0.0), 1.0, &[(1, 'a', v)]).is_none());
    }
    // Each advance alone in range, the pen past it.
    let far = vec![(1, 'a', 900_000.0); 2];
    assert!(font.run((0.0, 0.0), 1.0, &far).is_none());
    let long = vec![(1, 'a', 0.0); MAX_RUN_GLYPHS + 1];
    assert!(font.run((0.0, 0.0), 1.0, &long).is_none());
    assert!(font.run((0.0, 0.0), 1.0, &long[1..]).is_some());
}

/// What every PDF is charged before its pages (the writer's frame: catalogue, Info, XMP, profiles).
const FRAME_BYTES: u64 = 64 << 10;

/// A budget with `room` bytes of the PDF left once the writer's frame is charged.
fn room(room: u64) -> Budget {
    let mut budget = Budget::new();
    budget
        .charge_bytes(MAX_PDF_BYTES - FRAME_BYTES - room)
        .unwrap();
    budget
}

/// Pages of one run each, of glyph 1 of these fonts in turn, by the real writer in `budget`.
fn pages(budget: Budget, fonts: &[&Font]) -> Result<Vec<u8>, WriteError> {
    let mut writer = Writer::new(&info(), budget)?;
    for font in fonts {
        let run = font.run((10.0, 20.0), 12.0, &[(1, 'a', 0.5)]).unwrap();
        writer = writer.add_text_page(595.0, 842.0, &[run])?;
    }
    writer.finish()
}

fn over_pdf_bytes(result: Result<Vec<u8>, WriteError>) -> bool {
    matches!(
        result,
        Err(WriteError::OverCap {
            over: OverCap {
                cap: Cap::PdfBytes,
                ..
            },
            ..
        })
    )
}

#[test]
fn a_new_font_charges_its_whole_rebuilt_file_to_the_pdf_once() {
    let font = prove_face(&ttf(2000, 40, 1000, "Made"), 0, Origin::File).unwrap();
    let file = font.file_bytes();
    assert!(file > 100_000, "{file}");
    // A page of one glyph costs under 10 000 bytes without the font's file, and the file is more.
    assert!(over_pdf_bytes(pages(room(100_000), &[&font])));
    // Two pages of the same font: its file once, so room for one file and the pages is enough.
    assert!(pages(room(file + 20_000), &[&font, &font]).is_ok());
    assert!(over_pdf_bytes(pages(room(file - 1), &[&font])));
}

fn count(pdf: &[u8], what: &[u8]) -> usize {
    pdf.windows(what.len()).filter(|w| *w == what).count()
}

/// Two faces of the same length, `head`, `hhea`, `maxp` and name, one glyph byte apart: two fonts
/// to krilla, so each is drawn with its own outlines (review-fonts-proof F3, krilla's patch).
fn two_faces_one_glyph_byte_apart() -> (Font, Font) {
    let a = with_glyphs(&[square(), square(), square()]);
    let mut b = a.clone();
    let glyf = b.get_mut(b"glyf").unwrap();
    // Glyph 1's second x coordinate, its low byte: 10 bytes of header, end point, instruction
    // length, four flags, then x 0 and this x.
    let at = square().len() + 21;
    glyf[at] ^= 1;
    let (a, b) = (font(&a), font(&b));
    assert_eq!(a.len(), b.len());
    assert_eq!(count_diff(&a, &b), 1);
    (
        prove_face(&a, 0, Origin::File).unwrap(),
        prove_face(&b, 0, Origin::File).unwrap(),
    )
}

fn count_diff(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).filter(|(x, y)| x != y).count()
}

#[test]
fn two_faces_one_glyph_byte_apart_are_two_fonts_in_the_pdf() {
    let (a, b) = two_faces_one_glyph_byte_apart();
    let pdf = pages(Budget::new(), &[&a, &b]).unwrap();
    assert_eq!(count(&pdf, b"/FontFile2"), 2);
    let same = pages(Budget::new(), &[&a, &a]).unwrap();
    assert_eq!(count(&same, b"/FontFile2"), 1);
}

/// One page of glyph 1 of each font, by the real writer.
fn page_of_fonts(fonts: &[Font]) -> Result<Vec<u8>, WriteError> {
    let runs: Vec<_> = fonts
        .iter()
        .map(|f| f.run((10.0, 20.0), 12.0, &[(1, 'a', 0.5)]).unwrap())
        .collect();
    Writer::new(&info(), Budget::new())?
        .add_text_page(595.0, 842.0, &runs)?
        .finish()
}

#[test]
fn a_new_font_and_a_new_glyph_are_charged_and_a_glyph_seen_is_not() {
    let font = prove_face(&ttf(4, 0, 1000, "Made"), 0, Origin::File).unwrap();
    let file = font.file_bytes();
    let page = |room_left: u64, glyphs: &[u16]| {
        let runs: Vec<_> = glyphs
            .iter()
            .map(|&g| font.run((10.0, 20.0), 12.0, &[(g, 'a', 0.5)]).unwrap())
            .collect();
        Writer::new(&info(), room(room_left))?
            .add_text_page(595.0, 842.0, &runs)?
            .finish()
    };
    // Page 1000, a run's content 200, the font 2000 and its file, one glyph 64.
    let one = 1000 + 200 + 2000 + file + 64;
    assert!(page(one, &[1]).is_ok());
    assert!(over_pdf_bytes(page(one - 1, &[1])));
    // A second run of the same glyph: its content (200) only.
    assert!(page(one + 200, &[1, 1]).is_ok());
    // A second glyph: 64 more.
    assert!(over_pdf_bytes(page(one + 200 + 63, &[1, 2])));
    assert!(page(one + 200 + 64, &[1, 2]).is_ok());
}

#[test]
fn a_pdf_takes_1024_fonts_and_refuses_one_more() {
    let fonts: Vec<Font> = (0..=MAX_FONTS)
        .map(|i| prove_face(&ttf(2, 0, 1000, &format!("F{i}")), 0, Origin::File).unwrap())
        .collect();
    let pdf = page_of_fonts(&fonts[..MAX_FONTS]).unwrap();
    assert_eq!(count(&pdf, b"/FontFile2"), MAX_FONTS);
    assert!(matches!(
        page_of_fonts(&fonts),
        Err(WriteError::OverCap {
            page: Some(1),
            over: OverCap {
                cap: Cap::Fonts,
                sum: 1025
            }
        })
    ));
}

#[test]
fn a_file_runs_1024_proofs_and_refuses_one_more() {
    let file = ttf(2, 0, 1000, "Made");
    let mut proofs = Proofs::new();
    for _ in 0..MAX_PROOFS {
        font::prove_face(&file, 0, Origin::File, &mut proofs).unwrap();
    }
    assert_eq!(proofs.run(), MAX_PROOFS);
    assert_eq!(
        font::prove_face(&file, 0, Origin::File, &mut proofs).unwrap_err(),
        NotFound::TooLarge
    );
    assert_eq!(proofs.run(), MAX_PROOFS);
}

#[test]
fn sixty_thousand_distinct_characters_in_the_blank_font_on_a_page_pass_krilla() {
    let mut blank = Blank::new();
    let chars: Vec<char> = ('\u{4E00}'..=char::MAX)
        .filter(|&c| !matches!(u32::from(c), 0xFEFF) && u32::from(c) & 0xFFFE != 0xFFFE)
        .take(60_000)
        .collect();
    let mut glyphs = Vec::new();
    for &c in &chars {
        let (font, glyph) = blank.glyph(c).unwrap();
        assert_eq!(font.glyphs(), 65_535);
        glyphs.push((glyph, c, 0.5));
    }
    assert_eq!(glyphs.last().unwrap().0, 60_000);
    assert_eq!(blank.fonts(), 1);
    let font = blank.glyph(chars[0]).unwrap().0.clone();
    let runs: Vec<_> = glyphs
        .chunks(MAX_RUN_GLYPHS)
        .enumerate()
        .map(|(i, chunk)| {
            font.run((10.0, 20.0 + 10.0 * i as f32), 1.0, chunk)
                .unwrap()
        })
        .collect();
    assert_eq!(runs.len(), 4);
    let pdf = Writer::new(&info(), Budget::new())
        .unwrap()
        .add_text_page(595.0, 842.0, &runs)
        .unwrap()
        .finish()
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn a_font_that_krilla_does_not_read_fails_the_proof() {
    // Check 1 passed; the rebuilt bytes are then cut to their header by hand, so krilla's own reader is
    // what fails.
    let checked = check_face(&ttf(4, 0, 1000, "Made"), 0, Origin::File).unwrap();
    let mut broken = checked;
    broken.bytes.truncate(12);
    assert_eq!(
        Font::prove(broken, &mut Proofs::new()).unwrap_err(),
        NotFound::Proof
    );
}

fn with_os2(fs_type: u16) -> Vec<u8> {
    let mut t = build::tables(&ttf(10, 1, 1000, "Made"));
    t.insert(*b"OS/2", build::os2(fs_type));
    font(&t)
}

#[test]
fn fs_type_4_8_0x100_and_0x200_pass_both_checks_and_2_and_0x102_do_not() {
    for fs_type in [0, 4, 8, 0x100, 0x200, 0x10C] {
        passes(&with_os2(fs_type), 0).unwrap_or_else(|e| panic!("{fs_type:#x}: {e}"));
    }
    for fs_type in [2, 0x102] {
        assert_eq!(passes(&with_os2(fs_type), 0).unwrap_err(), NotFound::FsType);
    }
}

#[test]
fn a_restricted_fs_type_that_check_1_did_not_see_fails_the_proof() {
    // Both are needed: krilla refuses fsType 2 itself, and the proof meets it as NotFound::Proof.
    let mut checked = check_face(&with_os2(0), 0, Origin::File).unwrap();
    let t = build::tables(&checked.bytes);
    let os2 = t.keys().position(|tag| tag == b"OS/2").unwrap();
    let at = u32::from_be_bytes(checked.bytes[12 + 16 * os2 + 8..][..4].try_into().unwrap());
    let at = at as usize + 8;
    checked.bytes[at..at + 2].copy_from_slice(&2u16.to_be_bytes());
    assert_eq!(
        Font::prove(checked, &mut Proofs::new()).unwrap_err(),
        NotFound::Proof
    );
}

/// The rebuilt font's own name ID 6, from its one record.
fn rebuilt_name(font: &[u8]) -> String {
    let checked = check_face(font, 0, Origin::File).unwrap();
    let name = build::table(&checked.bytes, b"name");
    let units: Vec<u16> = name[18..]
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).unwrap()
}

#[test]
fn a_name_of_200_letters_is_cut_to_63_and_one_of_cjk_is_mdifont_and_both_pass() {
    let long: String = "Ab".repeat(100);
    let font = ttf(10, 0, 1000, &long);
    assert_eq!(rebuilt_name(&font), long[..63]);
    passes(&font, 0).unwrap();
    let cjk = ttf(10, 0, 1000, "\u{6F22}\u{5B57}\u{660E}\u{671D}");
    assert_eq!(rebuilt_name(&cjk), "MdiFont");
    passes(&cjk, 0).unwrap();
}

#[test]
fn a_font_named_last_resort_is_not_found() {
    let font = ttf(10, 0, 1000, "LastResort");
    assert_eq!(passes(&font, 0).unwrap_err(), NotFound::LastResort);
}

fn glyphs_font(glyphs: &[Vec<u8>]) -> Vec<u8> {
    font(&with_glyphs(glyphs))
}

/// Glyph 0 a square, glyphs 1 to `levels` each `width` components of the next, the last a square.
fn tower(levels: u16, width: usize) -> Vec<u8> {
    let mut glyphs = vec![square()];
    for k in 1..=levels {
        glyphs.push(composite(&vec![k + 1; width]));
    }
    glyphs.push(square());
    glyphs_font(&glyphs)
}

#[test]
fn a_composite_of_itself_or_of_each_other_is_a_loop() {
    let itself = glyphs_font(&[square(), composite(&[1])]);
    assert_eq!(passes(&itself, 0).unwrap_err(), NotFound::Loop);
    let each = glyphs_font(&[square(), composite(&[2]), composite(&[1])]);
    assert_eq!(passes(&each, 0).unwrap_err(), NotFound::Loop);
}

#[test]
fn eight_deep_passes_both_checks_and_nine_deep_is_not_found() {
    passes(&tower(8, 1), 0).unwrap();
    assert_eq!(passes(&tower(9, 1), 0).unwrap_err(), NotFound::Depth);
}

#[test]
fn forty_components_a_level_over_nine_levels_is_refused_by_check_1() {
    // 40^9 unfolded; the walk reads each list once (its step counter is tested in check.rs), so it
    // is refused before krilla sees it.
    let err = passes(&tower(9, 40), 0).unwrap_err();
    assert!(
        matches!(err, NotFound::Components | NotFound::Depth),
        "{err}"
    );
    let err = passes(&tower(8, 40), 0).unwrap_err();
    assert_eq!(err, NotFound::Components);
}

#[test]
fn two_hundred_fifty_six_components_unfolded_pass_and_257_do_not() {
    let flat = |n: usize| glyphs_font(&[square(), composite(&vec![2; n]), square()]);
    passes(&flat(256), 0).unwrap();
    assert_eq!(passes(&flat(257), 0).unwrap_err(), NotFound::Components);
    // 64 of a glyph of 3: 64 × (1 + 3) = 256; one more component of a square is 257.
    let folded = |extra: bool| {
        let mut top = vec![2; 64];
        if extra {
            top.push(3);
        }
        glyphs_font(&[square(), composite(&top), composite(&[3; 3]), square()])
    };
    passes(&folded(false), 0).unwrap();
    assert_eq!(passes(&folded(true), 0).unwrap_err(), NotFound::Components);
}

#[test]
fn twenty_million_components_and_points_over_the_font_pass_check_1_and_one_more_does_not() {
    // Glyph 0: a square of 4 points; glyph 1: 65 535 points; 304 composites of glyph 1, 65 536 each;
    // the last glyph the points left to reach the cap.
    let base = 4 + 65_535 + 304 * 65_536;
    let make = |total: u32| {
        let mut glyphs = vec![square(), points(65_535)];
        glyphs.extend((0..304).map(|_| composite(&[1])));
        glyphs.push(points((total - base) as u16));
        glyphs_font(&glyphs)
    };
    let at_cap = make(20_000_000);
    check_face(&at_cap, 0, Origin::File).unwrap();
    // Its glyphs have no points behind their counts: the proof decides, and what passes draws.
    match prove_face(&at_cap, 0, Origin::File) {
        Ok(font) => {
            page_of(&font);
        }
        Err(e) => assert_eq!(e, NotFound::Proof),
    }
    assert_eq!(
        check_face(&make(20_000_001), 0, Origin::File).unwrap_err(),
        NotFound::FontTotal
    );
}

/// Check 1 alone on a font of these glyphs.
fn check_glyphs(glyphs: &[Vec<u8>]) -> Result<(), NotFound> {
    check_face(&glyphs_font(glyphs), 0, Origin::File).map(drop)
}

#[test]
fn a_glyph_of_65_535_points_unfolded_passes_check_1_and_65_536_do_not() {
    let two = composite(&[2, 2]);
    assert!(check_glyphs(&[square(), two.clone(), points(32_767), points(1)]).is_ok());
    assert!(check_glyphs(&[square(), composite(&[2, 2, 3]), points(32_767), points(1)]).is_ok());
    assert_eq!(
        check_glyphs(&[square(), two.clone(), points(32_768)]),
        Err(NotFound::Points)
    );
    assert_eq!(
        check_glyphs(&[square(), two, points(40_000)]),
        Err(NotFound::Points)
    );
}

#[test]
fn a_chain_of_60_000_composites_is_refused_without_running_out_of_stack() {
    // The recursion stops at level 9: without the stop this overflows a 256 KiB stack and aborts.
    let chain = tower(60_000, 1);
    let found = std::thread::Builder::new()
        .stack_size(256 << 10)
        .spawn(move || check_face(&chain, 0, Origin::File).map(drop))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(found, Err(NotFound::Depth));
}

/// Where the directory entry of `tag` is in a plain font.
fn entry(font: &[u8], tag: &[u8; 4]) -> usize {
    let n = usize::from(u16::from_be_bytes([font[4], font[5]]));
    (0..n)
        .map(|i| 12 + 16 * i)
        .find(|&e| &font[e..e + 4] == tag)
        .unwrap()
}

#[test]
fn a_table_listed_twice_is_not_found() {
    let mut file = ttf(4, 0, 1000, "Made");
    let at = entry(&file, b"name");
    file[at..at + 4].copy_from_slice(b"glyf");
    assert_eq!(
        check_face(&file, 0, Origin::File).unwrap_err(),
        NotFound::Directory
    );
}

#[test]
fn a_head_of_53_bytes_is_not_found_and_54_pass() {
    let mut t = build::tables(&ttf(4, 0, 1000, "Made"));
    assert_eq!(t[b"head"].len(), 54);
    assert!(check_face(&font(&t), 0, Origin::File).is_ok());
    t.get_mut(b"head").unwrap().truncate(53);
    assert_eq!(
        check_face(&font(&t), 0, Origin::File).unwrap_err(),
        NotFound::There
    );
}

#[test]
fn an_os2_too_short_for_fs_type_is_not_found() {
    let mut t = build::tables(&ttf(4, 0, 1000, "Made"));
    for (len, found) in [(9, Err(NotFound::FsType)), (10, Ok(()))] {
        t.insert(*b"OS/2", build::os2(0)[..len].to_vec());
        assert_eq!(
            check_face(&font(&t), 0, Origin::File).map(drop),
            found,
            "{len}"
        );
    }
}

#[test]
fn an_os2_under_78_bytes_gives_hhea_s_ascent_and_descent() {
    let mut t = build::tables(&ttf(4, 0, 1000, "Made"));
    let mut os2 = build::os2(0);
    os2[74..76].copy_from_slice(&900u16.to_be_bytes());
    os2[76..78].copy_from_slice(&300u16.to_be_bytes());
    t.insert(*b"OS/2", os2.clone());
    let c = check_face(&font(&t), 0, Origin::File).unwrap();
    assert_eq!((c.ascent, c.descent), (900.0, 300.0));
    for len in [77, 76] {
        t.insert(*b"OS/2", os2[..len].to_vec());
        let c = check_face(&font(&t), 0, Origin::File).unwrap();
        assert_eq!((c.ascent, c.descent), (800.0, 200.0), "{len}");
    }
}

#[test]
fn a_name_that_is_last_resort_once_rebuilt_is_not_found() {
    // The file's own name is not `LastResort`; its rebuilt name, letters only, is.
    for name in ["Last Resort", "Last_Resort!"] {
        assert_eq!(
            check_face(&ttf(4, 0, 1000, name), 0, Origin::File).unwrap_err(),
            NotFound::LastResort,
            "{name}"
        );
    }
}

#[test]
fn a_variable_truetype_passes_as_its_default_instance_without_its_variation_tables() {
    let mut t = build::tables(&ttf(10, 1, 1000, "Made"));
    for tag in [b"fvar", b"gvar", b"avar", b"HVAR", b"STAT"] {
        t.insert(*tag, vec![0xA5; 64]);
    }
    let file = font(&t);
    let rebuilt = build::tables(&check_face(&file, 0, Origin::File).unwrap().bytes);
    assert!(
        rebuilt
            .keys()
            .all(|tag| !matches!(tag, b"fvar" | b"gvar" | b"avar" | b"HVAR" | b"STAT"))
    );
    passes(&file, 0).unwrap();
}

#[test]
fn a_cff2_face_is_not_found() {
    let mut t = build::tables(&ttf(10, 0, 1000, "Made"));
    t.insert(*b"CFF2", vec![2, 0, 5, 0, 0]);
    assert_eq!(passes(&font(&t), 0).unwrap_err(), NotFound::Cff);
    t.remove(b"glyf");
    t.remove(b"loca");
    let otto = build::face(u32::from_be_bytes(*b"OTTO"), &t, 0);
    assert_eq!(passes(&otto, 0).unwrap_err(), NotFound::Cff);
}

#[test]
fn the_second_face_of_a_collection_passes_both_checks() {
    let faces: [Tables; 2] = [
        build::tables(&ttf(4, 0, 1000, "One")),
        build::tables(&ttf(300, 2, 2048, "Two")),
    ];
    let file = build::ttc(&faces);
    let second = passes(&file, 1).unwrap();
    assert_eq!((second.glyphs(), second.units_per_em()), (300, 2048));
    assert_eq!(passes(&file, 0).unwrap().glyphs(), 4);
    assert_eq!(passes(&file, 2).unwrap_err(), NotFound::Collection);
}

/// A xorshift generator: the same fonts on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(rng: &mut Rng, seed: &[u8]) -> Vec<u8> {
    let mut f = seed.to_vec();
    if f.len() < 16 {
        return f;
    }
    match rng.below(6) {
        0 => {
            for _ in 0..1 + rng.below(16) {
                let at = rng.below(f.len());
                f[at] = rng.next() as u8;
            }
        }
        1 => {
            // A number of the tables: header and directory left whole.
            let at = (12 + rng.below(f.len() - 14)) & !1;
            let v = match rng.below(4) {
                0 => 0,
                1 => 0xFFFF,
                2 => rng.below(4) as u16,
                _ => rng.next() as u16,
            };
            f[at..at + 2].copy_from_slice(&v.to_be_bytes());
        }
        2 => f.truncate(rng.below(f.len())),
        3 => {
            let (from, to) = (rng.below(f.len()), rng.below(f.len()));
            let len = rng.below(64).min(f.len() - from).min(f.len() - to);
            let piece = f[from..from + len].to_vec();
            f[to..to + len].copy_from_slice(&piece);
        }
        4 => {
            let keep = rng.below(f.len());
            for b in &mut f[keep..] {
                *b = rng.next() as u8;
            }
        }
        _ => {
            f = (0..rng.below(2048)).map(|_| rng.next() as u8).collect();
        }
    }
    f
}

/// The fuzz target: mutated fonts through the rebuild, check 1, the proof and a page of the real
/// writer, which must then make its PDF. `on_pdf` is given each such PDF. Counts: tried, passed
/// check 1, passed both.
fn fuzz(rounds: usize, mut on_pdf: impl FnMut(usize, Vec<u8>)) -> (usize, usize, usize) {
    let mut composite_tables = with_glyphs(&[
        square(),
        composite(&[2, 3]),
        square(),
        composite(&[2, 1, 2]),
        points(12),
        composite(&[3; 6]),
    ]);
    composite_tables.insert(*b"OS/2", build::os2(8));
    let mut variable = build::tables(&ttf(20, 1, 2048, "Var-1"));
    variable.insert(*b"fvar", vec![0; 16]);
    let seeds = [
        ttf(40, 3, 1000, "Fuzz"),
        font(&composite_tables),
        font(&variable),
        build::ttc(&[build::tables(&ttf(3, 0, 1000, "A")), variable.clone()]),
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut tried, mut checked, mut proved) = (0, 0, 0);
    for round in 0..rounds {
        let seed = &seeds[round % seeds.len()];
        let mut file = mutate(&mut rng, seed);
        if rng.below(4) == 0 {
            file = mutate(&mut rng, &file);
        }
        let index = u32::from(round % seeds.len() == 3 && rng.below(2) == 1);
        tried += 1;
        let Ok(c) = check_face(&file, index, Origin::File) else {
            continue;
        };
        checked += 1;
        let Ok(font) = Font::prove(c, &mut Proofs::new()) else {
            continue;
        };
        proved += 1;
        match try_page_of(&font) {
            Ok(pdf) => on_pdf(round, pdf),
            Err(e) => panic!("round {round}: passed both checks, then {e}"),
        }
    }
    (tried, checked, proved)
}

#[test]
fn what_passes_both_checks_never_fails_in_krilla() {
    let (tried, checked, proved) = fuzz(6000, |_, _| ());
    eprintln!("fuzz: {tried} tried, {checked} passed check 1, {proved} passed both and drew");
    assert!(proved > 1000, "{proved}");
}

/// For veraPDF: a PDF of each kind that passes both checks, and of every 20th fuzzed font that does,
/// in `target/font-pdfs` (`cargo test --test font_proof -- --ignored`). Through scripts/cargo.sh,
/// `MDI_COPY_BACK=target/font-pdfs` brings the folder back as `font-pdfs/` at the repo's root, to be
/// moved out and given to veraPDF `--flavour 2u` (2026-11-27: 89 of 89 passed, the `tiny-` three,
/// `two-fonts` and `blank-17` with them).
#[test]
#[ignore = "writes files for veraPDF"]
fn write_a_pdf_of_each_kind_that_passes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/font-pdfs");
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = build::tables(&ttf(10, 1, 1000, "Made"));
    for tag in [b"fvar", b"gvar"] {
        t.insert(*tag, vec![0xA5; 64]);
    }
    let kinds: Vec<(String, Vec<u8>, u32)> = vec![
        ("plain".into(), ttf(300, 3, 1000, "Made"), 0),
        ("fstype-4".into(), with_os2(4), 0),
        ("fstype-8".into(), with_os2(8), 0),
        ("fstype-100".into(), with_os2(0x100), 0),
        ("fstype-200".into(), with_os2(0x200), 0),
        ("name-200".into(), ttf(10, 0, 1000, &"Ab".repeat(100)), 0),
        ("name-cjk".into(), ttf(10, 0, 1000, "\u{6F22}\u{5B57}"), 0),
        ("deep-8".into(), tower(8, 1), 0),
        (
            "flat-256".into(),
            glyphs_font(&[square(), composite(&[2; 256]), square()]),
            0,
        ),
        ("variable".into(), font(&t), 0),
        (
            "ttc-second".into(),
            build::ttc(&[
                build::tables(&ttf(4, 0, 1000, "One")),
                build::tables(&ttf(300, 2, 2048, "Two")),
            ]),
            1,
        ),
    ];
    for (name, file, index) in kinds {
        let font = prove_face(&file, index, Origin::File).unwrap();
        std::fs::write(dir.join(format!("{name}.pdf")), page_of(&font)).unwrap();
    }
    // Two fonts on one page, the two faces one glyph byte apart (review-fonts-proof F3).
    let (a, b) = two_faces_one_glyph_byte_apart();
    let runs = [
        a.run((10.0, 20.0), 12.0, &[(1, 'a', 0.5)]).unwrap(),
        b.run((10.0, 40.0), 12.0, &[(1, 'b', 0.5)]).unwrap(),
    ];
    let pdf = Writer::new(&info(), Budget::new())
        .unwrap()
        .add_text_page(595.0, 842.0, &runs)
        .unwrap()
        .finish()
        .unwrap();
    std::fs::write(dir.join("two-fonts.pdf"), pdf).unwrap();
    // All 17 blank fonts on one page: every character asked for, the first of each font drawn.
    let mut blank = Blank::new();
    let mut firsts: Vec<(Font, u16, char)> = Vec::new();
    for (k, c) in (0..=0x10_FFFF).filter_map(char::from_u32).enumerate() {
        let (font, glyph) = blank.glyph(c).unwrap();
        // The first character of each font that the filter keeps.
        let kept = c >= ' ' && c != '\u{FEFF}' && u32::from(c) & 0xFFFE != 0xFFFE;
        if k / 65_534 == firsts.len() && kept {
            firsts.push((font.clone(), glyph, c));
        }
    }
    assert_eq!(firsts.len(), 17);
    let runs: Vec<_> = firsts
        .iter()
        .enumerate()
        .map(|(i, (f, g, c))| {
            f.run((10.0, 20.0 + 10.0 * i as f32), 12.0, &[(*g, *c, 0.5)])
                .unwrap()
        })
        .collect();
    let pdf = Writer::new(&info(), Budget::new())
        .unwrap()
        .add_text_page(595.0, 842.0, &runs)
        .unwrap()
        .finish()
        .unwrap();
    std::fs::write(dir.join("blank-17.pdf"), pdf).unwrap();
    // Numbers under 1e-6 written as 0 (review-fonts-proof F2: these failed 6.1.13-5 before).
    let font = prove_face(&ttf(4, 0, 1000, "Made"), 0, Origin::File).unwrap();
    let tiny: [((f32, f32), f32, f32); 3] = [
        ((10.0, 20.0), 1e-40, 0.5),
        ((1e-40, 1e-40), 1.0, 0.5),
        ((1e-40, 0.0), 12.0, 1e-40),
    ];
    for (i, (origin, size, advance)) in tiny.into_iter().enumerate() {
        let run = font
            .run(origin, size, &[(1, 'a', advance), (2, 'b', advance)])
            .unwrap();
        let pdf = Writer::new(&info(), Budget::new())
            .unwrap()
            .add_text_page(595.0, 842.0, &[run])
            .unwrap()
            .finish()
            .unwrap();
        std::fs::write(dir.join(format!("tiny-{i}.pdf")), pdf).unwrap();
    }
    let mut blank = Blank::new();
    let glyphs: Vec<(u16, char, f32)> = ('\u{4E00}'..)
        .filter(|&c| c != '\u{FEFF}' && u32::from(c) & 0xFFFE != 0xFFFE)
        .take(60_000)
        .map(|c| (blank.glyph(c).unwrap().1, c, 0.5))
        .collect();
    let font = blank.glyph('\u{4E00}').unwrap().0.clone();
    let runs: Vec<_> = glyphs
        .chunks(MAX_RUN_GLYPHS)
        .enumerate()
        .map(|(i, chunk)| {
            font.run((10.0, 20.0 + 10.0 * i as f32), 1.0, chunk)
                .unwrap()
        })
        .collect();
    let pdf = Writer::new(&info(), Budget::new())
        .unwrap()
        .add_text_page(595.0, 842.0, &runs)
        .unwrap()
        .finish()
        .unwrap();
    std::fs::write(dir.join("blank-60000.pdf"), pdf).unwrap();
    let mut kept = 0;
    fuzz(6000, |round, pdf| {
        kept += 1;
        if kept % 20 == 1 {
            std::fs::write(dir.join(format!("fuzz-{round}.pdf")), pdf).unwrap();
        }
    });
}

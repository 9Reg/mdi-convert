//! A collection's second face through 3d's rebuild (spec 0001 §3d, "The font is rebuilt"; §10.1): a
//! `.ttc` laid out as real ones are (the faces share tables, the second face's directory first, the
//! tables in no order of their tags), found by the search in a `--font-dir`, rebuilt, through both
//! checks and the proof, drawn by `convert`, its text read back. Every font and text is invented.
//!
//! `write_the_pdf_for_verapdf` (ignored) writes `target/font-ttc/ttc-second.pdf`; through
//! scripts/cargo.sh `MDI_COPY_BACK=target/font-ttc` brings it back as `font-ttc/` at the repo's root,
//! for `probes/pdf-check/dir.sh <folder> text` (veraPDF and pdftotext).

mod common;
mod enc;
#[path = "common/json.rs"]
mod json;
#[path = "common/pdf.rs"]
mod reader;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use common::{PageSpec, build_tiff};
use enc::emf::{emf_of, font, text_out, word};
use mdi_convert::convert::{Options, Outcome, convert};
use mdi_convert::date::Moment;
use mdi_convert::font::search::{Dirs, Limits, Search};
use mdi_convert::font::{Lookup, Origin, Proofs, check_face, prove_face};
use reader::ttf;

type Tables = BTreeMap<[u8; 4], Vec<u8>>;

const TEXT: &str = "MADE UP SECOND FACE";

fn be16(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_be_bytes([b[at], b[at + 1]]))
}

fn be32(b: &[u8], at: usize) -> usize {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

/// The tables of a plain font.
fn tables(font: &[u8]) -> Tables {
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

/// A `name` of platform 3 records: family (1), full (4) and PostScript (6) names.
fn name(family: &str, postscript: &str) -> Vec<u8> {
    let rows = [(1u16, family), (4, family), (6, postscript)];
    let mut head = Vec::new();
    let mut strings = Vec::new();
    for v in [0u16, rows.len() as u16, (6 + 12 * rows.len()) as u16] {
        head.extend(v.to_be_bytes());
    }
    for (id, text) in rows {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for v in [3u16, 1, 0x409, id, units.len() as u16, strings.len() as u16] {
            head.extend(v.to_be_bytes());
        }
        strings.extend(units);
    }
    head.extend(strings);
    head
}

/// A `cmap` of one (3, 1) format 4 subtable: U+0020 to U+007E to glyphs 1 to 95.
fn cmap() -> Vec<u8> {
    let words: [u16; 20] = [
        0,
        1,
        3,
        1,
        0,
        12,
        4,
        32,
        0,
        4,
        4,
        1,
        0,
        0x7E,
        0xFFFF,
        0,
        0x20,
        0xFFFF,
        1u16.wrapping_sub(0x20),
        1,
    ];
    let mut t: Vec<u8> = words.iter().flat_map(|v| v.to_be_bytes()).collect();
    t.extend([0; 4]); // idRangeOffset 0, 0
    t
}

/// An `OS/2` of version 0, 78 bytes, weight 400, ascent 800 and descent −200.
fn os2() -> Vec<u8> {
    let mut t = vec![0u8; 78];
    t[4..6].copy_from_slice(&400u16.to_be_bytes());
    t[6..8].copy_from_slice(&5u16.to_be_bytes());
    t[62..64].copy_from_slice(&0x40u16.to_be_bytes()); // fsSelection REGULAR
    t[68..70].copy_from_slice(&800u16.to_be_bytes());
    t[70..72].copy_from_slice(&(-200i16).to_be_bytes());
    t
}

/// The two faces: 100 glyphs each, sharing `glyf`, `loca`, `maxp`, `cmap` and `OS/2` (one copy of
/// each in the file); the first of 1000 units an em and advances of 500, the second of 2048 and 1200.
fn faces() -> [Tables; 2] {
    let shared = tables(&ttf(100, 0, 1000, "Unused"));
    let face = |em: u16, advance: u16, family: &str, postscript: &str| {
        let mut t = tables(&ttf(100, 0, em, postscript));
        for tag in [b"glyf", b"loca", b"maxp"] {
            t.insert(*tag, shared[tag].clone());
        }
        t.insert(*b"cmap", cmap());
        t.insert(*b"OS/2", os2());
        t.insert(*b"name", name(family, postscript));
        let mut hmtx = Vec::new();
        for _ in 0..100 {
            hmtx.extend(advance.to_be_bytes());
            hmtx.extend(0u16.to_be_bytes());
        }
        t.insert(*b"hmtx", hmtx);
        t
    };
    [
        face(1000, 500, "Made First", "MadeFirst"),
        face(2048, 1200, "Made Second", "MadeSecond"),
    ]
}

/// A collection of `faces` as real ones are laid out: the header, the directories in the reverse of
/// the faces' order, then each distinct table once, in the reverse of its tag's order.
fn collection(faces: &[Tables]) -> Vec<u8> {
    let n = faces.len();
    let dir_len = |t: &Tables| 12 + 16 * t.len();
    // Where each face's directory starts.
    let mut dir_at = vec![0usize; n];
    let mut at = 12 + 4 * n;
    for i in (0..n).rev() {
        dir_at[i] = at;
        at += dir_len(&faces[i]);
    }
    // Each distinct table once, its offset in the file.
    let mut pool: Vec<Vec<u8>> = Vec::new();
    let mut offset_of: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    for t in faces {
        for data in t.values().rev() {
            if !offset_of.contains_key(data) {
                offset_of.insert(data.clone(), at);
                at += data.len().next_multiple_of(4);
                pool.push(data.clone());
            }
        }
    }
    let mut out = b"ttcf".to_vec();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend((n as u32).to_be_bytes());
    for &d in &dir_at {
        out.extend((d as u32).to_be_bytes());
    }
    for i in (0..n).rev() {
        let t = &faces[i];
        let k = t.len() as u16;
        let e = k.ilog2() as u16;
        out.extend(0x0001_0000u32.to_be_bytes());
        for v in [k, 16 << e, e, 16 * k - (16 << e)] {
            out.extend(v.to_be_bytes());
        }
        for (tag, data) in t {
            out.extend(tag);
            for v in [0, offset_of[data] as u32, data.len() as u32] {
                out.extend(v.to_be_bytes());
            }
        }
    }
    for data in pool {
        out.extend(&data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[test]
fn the_second_face_is_rebuilt_from_its_own_tables_and_passes_both_checks() {
    let file = collection(&faces());
    // The tables are shared: the file is smaller than its two faces apart.
    let apart: usize = faces()
        .iter()
        .map(|t| {
            t.values()
                .map(|d| d.len().next_multiple_of(4))
                .sum::<usize>()
        })
        .sum();
    assert!(file.len() < apart, "{} {apart}", file.len());
    let checked = check_face(&file, 1, Origin::File).unwrap();
    assert_eq!((checked.glyphs, checked.units_per_em), (100, 2048));
    // The rebuilt font is a plain font of the second face's tables, its name rebuilt from its own.
    let rebuilt = tables(&checked.bytes);
    let second = &faces()[1];
    for tag in [
        b"head", b"hhea", b"hmtx", b"glyf", b"loca", b"maxp", b"OS/2",
    ] {
        assert_eq!(
            rebuilt[tag],
            second[tag],
            "{}",
            String::from_utf8_lossy(tag)
        );
    }
    assert!(!rebuilt.contains_key(b"cmap"));
    let name: Vec<u8> = "MadeSecond"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    assert!(rebuilt[b"name"].ends_with(&name));
    // Rebuilt again, the rebuilt font is itself.
    let again = check_face(&checked.bytes, 0, Origin::File).unwrap();
    assert_eq!(again.bytes, checked.bytes);
    // The proof, and the face's own metrics and map.
    let font = prove_face(&file, 1, Origin::File, &mut Proofs::new()).unwrap();
    assert_eq!(font.advance(1), Some(1200.0));
    assert_eq!(font.glyph(u32::from('A'), Lookup::Unicode), 0x41 - 0x1F);
    let first = prove_face(&file, 0, Origin::File, &mut Proofs::new()).unwrap();
    assert_eq!(
        (first.units_per_em(), first.advance(1)),
        (1000, Some(500.0))
    );
}

/// A folder of its own under the system's temporary folder, removed at its end.
struct Tmp(PathBuf);

impl Tmp {
    fn new() -> Tmp {
        let dir = std::env::temp_dir().join(format!("mdi-font-ttc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Tmp(dir)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("made.ttc"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// `convert` of one vector page whose text names the second face, with the collection in a
/// `--font-dir`: the PDF and the report.
fn converted() -> (Vec<u8>, json::Value) {
    let tmp = Tmp::new();
    std::fs::write(tmp.0.join("made.ttc"), collection(&faces())).unwrap();
    let units: Vec<u16> = TEXT.encode_utf16().collect();
    let emf = emf_of(&[
        font(1, "Made Second"),
        word(37, 1),
        text_out(&units, None, 0),
    ]);
    let mut page = PageSpec::new(34719, 100, 100, 0);
    page.strip = enc::emf::strip(&emf);
    let file = build_tiff(&[page]).bytes;
    let options = Options {
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
        search: Some(Search::new(
            Dirs {
                system: Vec::new(),
                font_dirs: vec![tmp.0.clone()],
            },
            Limits::default(),
        )),
    };
    let done = convert(&file, options).expect("no bug");
    assert_eq!(done.outcome, Outcome::Converted);
    let report = json::parse(&done.report).unwrap();
    (done.pdf.unwrap(), report)
}

#[test]
fn the_second_face_of_a_collection_in_a_font_dir_draws_the_text() {
    let (pdf, report) = converted();
    let fonts = report.get("pages").arr()[0].get("fonts").arr();
    assert_eq!(fonts.len(), 1);
    assert_eq!(fonts[0].get("emf_name").str(), "Made Second");
    assert_eq!(fonts[0].get("found").str(), "font-dir");
    assert_eq!(fonts[0].get("used").str(), "Made Second");
    let text = report.get("pages").arr()[0].get("emf_text").arr();
    assert_eq!(text[0].str(), TEXT);
    let has = |what: &[u8]| pdf.windows(what.len()).any(|w| w == what);
    assert!(has(b"/FontFile2"));
    assert!(has(b"MadeSecond") && !has(b"MadeFirst"));
}

#[test]
#[ignore = "writes a file for veraPDF and pdftotext"]
fn write_the_pdf_for_verapdf() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/font-ttc");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ttc-second.pdf"), converted().0).unwrap();
}

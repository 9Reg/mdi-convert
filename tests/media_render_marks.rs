//! `render` of the keyed marked pages against the converter's keys (not run by default; spec 0001
//! §10.2's marks bar, MDI-FORMAT §13).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_render_marks -- --ignored --nocapture`
//!
//! `<dir>` holds `<name>.mdi` files, each with its key, the converter's TIFF of the same pages, as
//! `<name>.tif` beside it or in `<dir>/keys/` (8 bits, RGB, no compression or LZW, no predictor).
//! Each 34720 page with marks is rendered at its own dpi and compared with the key page of the same
//! number, a pixel at a time; a wrong pixel is counted under the last mark whose box (its
//! `BoundingRect`, 3 pixels wider each way) holds it, or outside every mark. The totals are held
//! to the bar: highlighter at most 5 pixels, pens at most 30,077, note fills 0, outside every mark
//! 0, the picture at most 7,991 samples. Prints counts only, never a name, a text or a pixel.
//!
//! Counted as the bar was measured (`probes/marks/render.c`, a page at a time):
//! - **A page with a pen counts its strokes under pens**: the bar's 30,077 are every wrong pixel of
//!   the 12 pages with a pen, 6 of them with highlighters too, and its 5 those of the pages with
//!   highlighters only. So a wrong pixel under a highlighter's box on a page with a pen is a pen's.
//! - **A note's text is set aside, not scored.** The converter draws none (MDI-FORMAT §13.6), so the
//!   key has none to judge; `render` draws it (spec 0001 §3c). A wrong pixel is the text's when it
//!   is in the box of the note's lines as `render` lays them out (`marks::layout`, through the
//!   node's transform, 3 pixels wider each way; past the note's box where the text runs past it)
//!   **and** it is black at one coverage over the key's pixel, every channel r(key × (255 − α))
//!   (§13.5's r, as the text is put), **and** no stroke's box holds it: strokes are looked up first,
//!   so a stroke drawn too dark inside a note's lines is still the stroke's. A wrong fill under the
//!   text is still a fill's: it is not black over the key's value. The count (`text`) is held to the
//!   local media's 369,279, and the pages measured to 31, so a page that stops being measured (a key
//!   read otherwise, a reader refusing, a size check) fails instead of lowering every count.
//!
//! Without a key the test skips (says so, and passes); without `MDI_TEST_MEDIA` it fails.

use std::fs;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::draw::{NoteFace, note_face};
use mdi_convert::font::Faces;
use mdi_convert::marks::{Mark, Note, PageMarks, Reader, Rect, Tool, layout, rtf};
use mdi_convert::ole2::Ole2;
use mdi_convert::render::{RenderOptions, Rendered, render};

#[path = "common/png_read.rs"]
mod png_read;

/// The bar (spec 0001 §10.2, MDI-FORMAT §13.4 to 13.7).
const HIGHLIGHTER_PIXELS: u64 = 5;
const PEN_PIXELS: u64 = 30_077;
const FILL_PIXELS: u64 = 0;
const PICTURE_SAMPLES: u64 = 7_991;
const OUTSIDE_PIXELS: u64 = 0;
/// What the local media measure: the pages and the note text's pixels set aside.
const PAGES: u64 = 31;
const TEXT_PIXELS: u64 = 369_279;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            walk(&e.path(), out);
        } else if t.is_file() {
            out.push(e.path());
        }
    }
}

// ---- the key: a TIFF page of RGB, LZW or none ----

struct Tiff<'a> {
    data: &'a [u8],
    big: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u32> {
        let b: [u8; 2] = self.data.get(at..at + 2)?.try_into().ok()?;
        Some(u32::from(if self.big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        }))
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.data.get(at..at + 4)?.try_into().ok()?;
        Some(if self.big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    /// The offset of IFD number `n` (from 0).
    fn ifd(&self, n: usize) -> Option<usize> {
        let mut at = self.u32(4)? as usize;
        for _ in 0..n {
            let count = self.u16(at)? as usize;
            at = self.u32(at + 2 + 12 * count)? as usize;
        }
        (at != 0).then_some(at)
    }

    /// All values of `tag` in the IFD at `ifd` (SHORT or LONG).
    fn values(&self, ifd: usize, tag: u32) -> Option<Vec<u32>> {
        let count = self.u16(ifd)? as usize;
        for i in 0..count {
            let e = ifd + 2 + 12 * i;
            if self.u16(e)? != tag {
                continue;
            }
            let (ty, n) = (self.u16(e + 2)?, self.u32(e + 4)? as usize);
            let size = if ty == 3 { 2 } else { 4 };
            let base = if n * size <= 4 {
                e + 8
            } else {
                self.u32(e + 8)? as usize
            };
            return (0..n)
                .map(|k| {
                    if ty == 3 {
                        self.u16(base + 2 * k)
                    } else {
                        self.u32(base + 4 * k)
                    }
                })
                .collect();
        }
        None
    }
}

/// TIFF's LZW (MSB first, early change), up to `cap` bytes.
fn lzw(src: &[u8], cap: usize) -> Vec<u8> {
    let mut table: Vec<(usize, u8)> = Vec::new(); // (prefix code or usize::MAX, byte)
    let reset = |t: &mut Vec<(usize, u8)>| {
        t.clear();
        t.extend((0..258).map(|i| (usize::MAX, i as u8)));
    };
    let expand = |t: &[(usize, u8)], mut code: usize| {
        let mut bytes = Vec::new();
        while code != usize::MAX {
            bytes.push(t[code].1);
            code = t[code].0;
        }
        bytes.reverse();
        bytes
    };
    reset(&mut table);
    let (mut out, mut bit, mut width) = (Vec::new(), 0usize, 9usize);
    let mut old: Option<usize> = None;
    while bit + width <= 8 * src.len() && out.len() < cap {
        let mut code = 0usize;
        for k in 0..width {
            let b = src[(bit + k) / 8] >> (7 - (bit + k) % 8) & 1;
            code = code << 1 | usize::from(b);
        }
        bit += width;
        if code == 257 {
            break;
        }
        if code == 256 {
            reset(&mut table);
            (width, old) = (9, None);
            continue;
        }
        let entry = match old {
            None => expand(&table, code),
            Some(o) if code < table.len() => {
                let e = expand(&table, code);
                table.push((o, e[0]));
                e
            }
            Some(o) => {
                let mut e = expand(&table, o);
                e.push(e[0]);
                table.push((o, e[0]));
                e
            }
        };
        out.extend_from_slice(&entry);
        old = Some(code);
        width = match table.len() {
            0..511 => 9,
            511..1023 => 10,
            1023..2047 => 11,
            _ => 12,
        };
    }
    out.truncate(cap);
    out
}

/// Page `n` (from 0) of a key TIFF as RGB, with its size; `None` when it is not what this reads.
fn key_page(data: &[u8], n: usize) -> Option<(usize, usize, Vec<u8>)> {
    let big = match data.get(..2)? {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let t = Tiff { data, big };
    let ifd = t.ifd(n)?;
    let one = |tag| t.values(ifd, tag).and_then(|v| v.first().copied());
    let (w, h) = (one(256)? as usize, one(257)? as usize);
    let (compression, spp) = (one(259)?, one(277).unwrap_or(1));
    let predictor = one(317).unwrap_or(1);
    if one(258)? != 8 || spp != 3 || predictor > 1 || !(compression == 1 || compression == 5) {
        return None;
    }
    let rows = one(278).map_or(h, |r| (r as usize).min(h)).max(1);
    let (offsets, sizes) = (t.values(ifd, 273)?, t.values(ifd, 279)?);
    let mut out = Vec::with_capacity(w * h * 3);
    for (i, (&o, &l)) in offsets.iter().zip(&sizes).enumerate() {
        let strip = data.get(o as usize..o as usize + l as usize)?;
        let cap = w * 3 * rows.min(h.saturating_sub(i * rows));
        if compression == 5 {
            out.extend(lzw(strip, cap));
        } else {
            out.extend_from_slice(&strip[..cap.min(strip.len())]);
        }
    }
    (out.len() == w * h * 3).then_some((w, h, out))
}

// ---- the measure ----

#[derive(Default, Debug)]
struct Counts {
    highlighter: u64,
    pen: u64,
    fill: u64,
    picture_samples: u64,
    outside: u64,
    /// Wrong pixels set aside as a note's text (not held to a bar).
    text: u64,
    pages: u64,
    pixels: u64,
}

/// A mark's box of 1/1000 inch in pixels, 3 wider each way.
fn pixel_box(r: Rect, dpi: [f64; 2]) -> [i64; 4] {
    let edge = |v: i64, d: f64| (v as f64 * d / 1000.0 + 0.5).floor() as i64;
    let (x, y) = (i64::from(r.x), i64::from(r.y));
    [
        edge(x, dpi[0]) - 3,
        edge(y, dpi[1]) - 3,
        edge(x + i64::from(r.width), dpi[0]) + 3,
        edge(y + i64::from(r.height), dpi[1]) + 3,
    ]
}

/// The box of a note's lines as `render` lays them out (spec 0001 §3c), through the node's
/// transform, in pixels, 3 wider each way; `None` when it lays out none.
fn text_box(n: &Note, face: &NoteFace, dpi: [f64; 2]) -> Option<[i64; 4]> {
    let read = rtf::read(&n.rtf);
    let measured = layout::measure(&read.text, &face.font, face.letters)?;
    let room = f64::from(n.hosted.width) - 2.0 * layout::SIDE;
    let lines = layout::wrap(&measured.glyphs, room)?;
    let [l, t, r, b] = layout::transformed(layout::text_box(&lines, n.hosted)?, n.transform);
    let px = |v: f64, d: f64| v * d / 1000.0;
    Some([
        px(l, dpi[0]).floor() as i64 - 3,
        px(t, dpi[1]).floor() as i64 - 3,
        px(r, dpi[0]).ceil() as i64 + 3,
        px(b, dpi[1]).ceil() as i64 + 3,
    ])
}

/// Whether `got` is black at one coverage α over `key`, as `render` puts a note's text: every
/// channel r(key × (255 − α)), r(a) = ⌊(2a + 255) / 510⌋ (MDI-FORMAT §13.5).
fn black_over(got: &[u8], key: &[u8]) -> bool {
    (1..=255u32).any(|a| {
        (0..3).all(|c| (2 * u32::from(key[c]) * (255 - a) + 255) / 510 == u32::from(got[c]))
    })
}

enum Under {
    Highlighter,
    Pen,
    Fill,
    Picture,
}

fn measure(mdi: &Path, key: &[u8], counts: &mut Counts) {
    let Ok(data) = fs::read(mdi) else { return };
    let Ok(doc) = Document::parse(&data) else {
        return;
    };
    // The note face as `render` finds it: tag 37680's fonts, no search.
    let mut ole2 = match doc.ole2 {
        Tag::Present(bytes) => Some(Ole2::open(bytes)),
        Tag::Absent | Tag::Unreadable(_) => None,
    };
    let mut faces = Faces::of_ole2(ole2.as_mut());
    let face = note_face(&mut faces);
    for (n, page) in doc.pages.iter().enumerate() {
        // The exact pages: 34720 (the decoder has no dither there), at an own dpi that is whole.
        if page.kind != PageKind::Ptc || page.dpi_x != page.dpi_y || page.dpi_x.fract() != 0.0 {
            continue;
        }
        let PageMarks::Read(read) = Reader::new().read_page(page) else {
            continue;
        };
        let Some((kw, kh, keyed)) = key_page(key, n) else {
            continue;
        };
        if (kw, kh) != (page.width as usize, page.height as usize) {
            continue;
        }
        let options = RenderOptions {
            page: n as u32 + 1,
            dpi: page.dpi_x as u32,
            search: None,
        };
        let Ok(Rendered::Png(bytes)) = render(&data, options) else {
            panic!("a keyed page did not render");
        };
        let got = png_read::decode_checked(&bytes);
        assert_eq!((got.width, got.height), (kw, kh));
        let dpi = [page.dpi_x, page.dpi_y];
        let boxes: Vec<([i64; 4], Under)> = read
            .list
            .iter()
            .filter_map(|m| match m {
                Mark::Stroke(s) => Some((
                    pixel_box(s.bounds, dpi),
                    if s.tool == Tool::Pen {
                        Under::Pen
                    } else {
                        Under::Highlighter
                    },
                )),
                Mark::Note(n) => Some((pixel_box(n.bounds, dpi), Under::Fill)),
                Mark::Picture(p) => Some((pixel_box(p.bounds, dpi), Under::Picture)),
                Mark::Unsupported(_) => None,
            })
            .collect();
        let has_pen = read
            .list
            .iter()
            .any(|m| matches!(m, Mark::Stroke(s) if s.tool == Tool::Pen));
        let texts: Vec<[i64; 4]> = read
            .list
            .iter()
            .filter_map(|m| match (m, &face) {
                (Mark::Note(n), Some(face)) => text_box(n, face, dpi),
                _ => None,
            })
            .collect();
        counts.pages += 1;
        counts.pixels += (kw * kh) as u64;
        for y in 0..kh {
            for x in 0..kw {
                let i = (y * kw + x) * 3;
                let wrong = (0..3).filter(|&c| got.rows[i + c] != keyed[i + c]).count() as u64;
                if wrong == 0 {
                    continue;
                }
                let (px, py) = (x as i64, y as i64);
                let inside =
                    |[l, t, r, b]: &[i64; 4]| (*l..*r).contains(&px) && (*t..*b).contains(&py);
                let stroked = boxes
                    .iter()
                    .any(|(b, u)| matches!(u, Under::Highlighter | Under::Pen) && inside(b));
                if !stroked
                    && texts.iter().any(inside)
                    && black_over(&got.rows[i..i + 3], &keyed[i..i + 3])
                {
                    counts.text += 1;
                    continue;
                }
                let under = boxes
                    .iter()
                    .rev()
                    .find(|([l, t, r, b], _)| (*l..*r).contains(&px) && (*t..*b).contains(&py));
                match under.map(|(_, u)| u) {
                    Some(Under::Highlighter) if has_pen => counts.pen += 1,
                    Some(Under::Highlighter) => counts.highlighter += 1,
                    Some(Under::Pen) => counts.pen += 1,
                    Some(Under::Fill) => counts.fill += 1,
                    Some(Under::Picture) => counts.picture_samples += wrong,
                    None => counts.outside += 1,
                }
            }
        }
    }
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA and the converter's keys"]
fn the_keyed_marked_pages_reach_the_marks_bar() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let root = Path::new(&root);
    let mut all = Vec::new();
    walk(root, &mut all);
    all.sort();
    let mut counts = Counts::default();
    let mut keyed_files = 0u32;
    for mdi in all
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mdi"))
    {
        let Some(stem) = mdi.file_stem() else {
            continue;
        };
        let beside = mdi.with_extension("tif");
        let in_keys = root.join("keys").join(stem).with_extension("tif");
        let Some(key) = [beside, in_keys].iter().find_map(|k| fs::read(k).ok()) else {
            continue;
        };
        keyed_files += 1;
        measure(mdi, &key, &mut counts);
    }
    if keyed_files == 0 || counts.pages == 0 {
        println!(
            "skipped: no keyed 34720 page with marks under MDI_TEST_MEDIA ({keyed_files} keys)"
        );
        return;
    }
    println!("{counts:?}");
    assert!(counts.highlighter <= HIGHLIGHTER_PIXELS, "highlighter");
    assert!(counts.pen <= PEN_PIXELS, "pen");
    assert!(counts.fill == FILL_PIXELS, "fills");
    assert!(counts.picture_samples <= PICTURE_SAMPLES, "picture");
    assert!(counts.outside == OUTSIDE_PIXELS, "outside the marks");
    assert_eq!(counts.pages, PAGES, "pages measured");
    assert_eq!(counts.text, TEXT_PIXELS, "the note text set aside");
}

/// The TIFF 6.0 specification's example: 7 7 7 8 8 7 7 6 6 is the codes 256 7 258 8 8 258 6 6 257.
#[test]
fn the_key_reader_s_lzw_reads_the_specification_s_example() {
    let codes = [256usize, 7, 258, 8, 8, 258, 6, 6, 257];
    let (mut bytes, mut acc, mut n) = (Vec::new(), 0u32, 0u32);
    for c in codes {
        acc = acc << 9 | c as u32;
        n += 9;
        while n >= 8 {
            bytes.push((acc >> (n - 8)) as u8);
            n -= 8;
            acc &= (1 << n) - 1;
        }
    }
    if n > 0 {
        bytes.push((acc << (8 - n)) as u8);
    }
    assert_eq!(lzw(&bytes, 100), [7, 7, 7, 8, 8, 7, 7, 6, 6]);
}

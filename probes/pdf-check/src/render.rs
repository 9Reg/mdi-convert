//! `render` (spec 0001 §4.2) against poppler: each made-up case of the `vector` and `marks` heads,
//! and a sample of real pages, is converted to PDF by `convert` and drawn twice, by poppler's
//! `pdftoppm -r d` from the PDF and by `render` from the MDI, at 72, 150 and 300 dpi. Per case and
//! dpi: the pixels off by more than 32 in any channel, the mean absolute difference of the
//! channels, and the pass rule's runs of solid pixels ([`solid`], README "Render"). The cases
//! wrong on purpose (a shape moved 2 output pixels, a colour's channels swapped, marks at the
//! wrong dpi's scale) must fail. Counts only are printed; of a real file never a name or its
//! text, and its PDF lives in this container's tmpfs.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, UNIX_EPOCH};

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::convert::{Options, convert};
use mdi_convert::date::Moment;
use mdi_convert::emf::Turn;
use mdi_convert::marks::{Mark, Rect, Tool};
use mdi_convert::render::{RenderOptions, Rendered, render};

use crate::common::{Entry, PageSpec, build_tiff};
use crate::enc::emf::{emf_of, strip_fields, zlib_seen};
use crate::enc::{Img, g4};
use crate::enc::marks::{
    HIGHLIGHTER, NodeXml, isf, note_bytes, rect, scale, segment, stroke_tags, tag_of_xml,
};
use crate::outside::{OUT, kind};
use crate::png_read::decode;
use crate::real::{is_mdi, walk};
use crate::{marks, vector};

/// The dpis compared.
const DPIS: [u32; 3] = [72, 150, 300];
/// A channel off by more than this is a pixel off.
const OFF: u8 = 32;
/// The pass rule: no page's largest run of solid pixels ([`solid`]) is longer than 1 / this of an
/// inch at the dpi drawn. See README "Render".
const RUN_PER_INCH: u32 = 5;
/// A channel off by more than this, with a pixel's leeway, is a pixel strongly off.
const STRONG: u8 = 128;
/// The made-up pages' dpi: the device of 2480 x 3508 is 595.2 x 842 points.
const PAGE_DPI: u32 = 300;
/// The marks tag.
const MARKS: u16 = 37686;

/// One comparison's counts, summed over pages.
#[derive(Default, Clone, Copy)]
struct Diff {
    /// Pixels compared (the area both have).
    pixels: u64,
    /// Pixels off by more than [`OFF`] in a channel.
    off: u64,
    /// Pixels off with a pixel's leeway: of either drawing, a pixel no pixel of the other within
    /// 1 px of it (its 3 x 3) is within [`OFF`] of in every channel.
    far: u64,
    /// The worst page's `far`.
    worst_far: u64,
    /// The sum of every channel's absolute difference.
    sum: u64,
    /// Pages whose two sizes differ.
    sized: u64,
    /// The most a page's sides differ by, in pixels.
    side: u64,
    /// The worst page's pixels off, per million of its pixels.
    worst_ppm: u64,
    /// Pages compared.
    pages: u64,
    /// Pixels off by more than [`STRONG`] with a pixel's leeway, of either drawing (a pixel counted
    /// once when both are).
    strong: u64,
    /// The largest 8-connected run of `strong` pixels on any page.
    run: u64,
    /// Pixels in a solid patch: see [`solid`].
    solid: u64,
    /// The largest 8-connected run of `solid` pixels on any page.
    solid_run: u64,
}

impl Diff {
    fn add(&mut self, other: Diff) {
        self.pixels += other.pixels;
        self.off += other.off;
        self.far += other.far;
        self.worst_far = self.worst_far.max(other.worst_far);
        self.sum += other.sum;
        self.sized += other.sized;
        self.side = self.side.max(other.side);
        self.worst_ppm = self.worst_ppm.max(other.worst_ppm);
        self.pages += other.pages;
        self.strong += other.strong;
        self.run = self.run.max(other.run);
        self.solid += other.solid;
        self.solid_run = self.solid_run.max(other.solid_run);
    }

    /// The pass rule at `dpi`: no solid run longer than [`RUN_PER_INCH`] allows, and the sizes
    /// within 1 px.
    fn passes(&self, dpi: u32) -> bool {
        self.pages > 0 && self.solid_run <= u64::from(dpi / RUN_PER_INCH) && self.side <= 1
    }

    fn line(&self) -> String {
        let share = 100.0 * self.off as f64 / self.pixels.max(1) as f64;
        let mean = self.sum as f64 / (3 * self.pixels.max(1)) as f64;
        format!(
            "{} pages, {} px, {} off ({share:.4} %, worst page {} ppm), {} off with 1 px leeway (worst page {}), mean {mean:.3}, sizes differ {} (by up to {} px); strong {} (largest run {}); solid {} (largest run {})",
            self.pages, self.pixels, self.off, self.worst_ppm, self.far, self.worst_far, self.sized, self.side,
            self.strong, self.run, self.solid, self.solid_run
        )
    }
}

/// An RGB picture: width, height, 3 bytes a pixel.
struct Rgb {
    width: usize,
    height: usize,
    rows: Vec<u8>,
}

/// The two pictures compared over the area both have.
fn compare(ours: &Rgb, theirs: &Rgb) -> Diff {
    let (w, h) = (ours.width.min(theirs.width), ours.height.min(theirs.height));
    let mut diff = Diff {
        pages: 1,
        pixels: (w * h) as u64,
        ..Diff::default()
    };
    for y in 0..h {
        let a = &ours.rows[y * ours.width * 3..][..w * 3];
        let b = &theirs.rows[y * theirs.width * 3..][..w * 3];
        for (p, q) in a.chunks_exact(3).zip(b.chunks_exact(3)) {
            let mut far = false;
            for (x, y) in p.iter().zip(q) {
                let d = x.abs_diff(*y);
                diff.sum += u64::from(d);
                far |= d > OFF;
            }
            diff.off += u64::from(far);
        }
    }
    let (a, b) = (far(ours, theirs, w, h, OFF), far(theirs, ours, w, h, OFF));
    diff.far = (a.iter().filter(|v| **v).count() + b.iter().filter(|v| **v).count()) as u64;
    let mut strong = far(ours, theirs, w, h, STRONG);
    for (s, t) in strong.iter_mut().zip(far(theirs, ours, w, h, STRONG)) {
        *s |= t;
    }
    diff.strong = strong.iter().filter(|v| **v).count() as u64;
    diff.run = largest_run(&strong, w, h);
    let solid = solid(ours, theirs, &strong, w, h);
    diff.solid = solid.iter().filter(|v| **v).count() as u64;
    diff.solid_run = largest_run(&solid, w, h);
    diff.worst_far = diff.far;
    let side = ours.width.abs_diff(theirs.width).max(ours.height.abs_diff(theirs.height));
    diff.sized = u64::from(side > 0);
    diff.side = side as u64;
    diff.worst_ppm = diff.off * 1_000_000 / diff.pixels.max(1);
    diff
}

/// The pixels of a solid patch: of a 2 x 2 block whose four pixels are each off by more than
/// [`STRONG`] in a channel, in place, and one of them is `strong` (off with a pixel's leeway too).
/// A thing drawn 2 px from its place leaves a strip 2 px wide; a line one drawing has and the other
/// has fainter, or a row one paints past a clip edge, is 1 px wide.
fn solid(ours: &Rgb, theirs: &Rgb, strong: &[bool], w: usize, h: usize) -> Vec<bool> {
    let off = |x: usize, y: usize| {
        let (a, b) = (&ours.rows[(y * ours.width + x) * 3..][..3], &theirs.rows[(y * theirs.width + x) * 3..][..3]);
        a.iter().zip(b).any(|(p, q)| p.abs_diff(*q) > STRONG)
    };
    let mut map = vec![false; w * h];
    for y in 0..h.saturating_sub(1) {
        for x in 0..w.saturating_sub(1) {
            let block = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
            if block.iter().any(|&(u, v)| strong[v * w + u]) && block.iter().all(|&(u, v)| off(u, v)) {
                for (u, v) in block {
                    map[v * w + u] = true;
                }
            }
        }
    }
    map
}

/// The four largest solid runs of two drawings: size, box, and the two colours at the box's
/// first pixel of the run's row.
fn runs_of(ours: &Rgb, theirs: &Rgb) -> String {
    let (w, h) = (ours.width.min(theirs.width), ours.height.min(theirs.height));
    let mut strong = far(ours, theirs, w, h, STRONG);
    for (s, t) in strong.iter_mut().zip(far(theirs, ours, w, h, STRONG)) {
        *s |= t;
    }
    let solid = solid(ours, theirs, &strong, w, h);
    let mut all = runs(&solid, w, h);
    all.sort_by(|a, b| b.0.cmp(&a.0));
    let px = |r: &Rgb, x: usize, y: usize| r.rows[(y * r.width + x) * 3..][..3].to_vec();
    let listed: Vec<String> = all
        .iter()
        .take(4)
        .map(|(n, b)| {
            let x = (b[0]..=b[2]).find(|x| solid[b[1] * w + x]).unwrap_or(b[0]);
            format!(
                "solid run {n} px in {b:?}, ours {:?} theirs {:?}",
                px(ours, x, b[1]),
                px(theirs, x, b[1])
            )
        })
        .collect();
    format!("{} solid runs: {}", all.len(), listed.join("; "))
}

/// The largest 8-connected run of set pixels of `map` (`w` x `h`).
fn largest_run(map: &[bool], w: usize, h: usize) -> u64 {
    runs(map, w, h).iter().map(|r| r.0).max().unwrap_or(0)
}

/// The 8-connected runs of set pixels of `map` (`w` x `h`): size and box (x0, y0, x1, y1).
fn runs(map: &[bool], w: usize, h: usize) -> Vec<(u64, [usize; 4])> {
    let mut seen = vec![false; map.len()];
    let (mut found, mut stack) = (vec![], vec![]);
    for start in 0..map.len() {
        if !map[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut size, mut bx) = (0, [usize::MAX, usize::MAX, 0, 0]);
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i % w, i / w);
            bx = [bx[0].min(x), bx[1].min(y), bx[2].max(x), bx[3].max(y)];
            for v in y.saturating_sub(1)..(y + 2).min(h) {
                for u in x.saturating_sub(1)..(x + 2).min(w) {
                    let j = v * w + u;
                    if map[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        found.push((size, bx));
    }
    found
}

/// The pixels of `a` (over the `w` x `h` both have, row by row) that no pixel of `b` within 1 px
/// matches to within `off` in every channel.
fn far(a: &Rgb, b: &Rgb, w: usize, h: usize, off: u8) -> Vec<bool> {
    let at = |r: &Rgb, x: usize, y: usize| -> [u8; 3] {
        let i = (y * r.width + x) * 3;
        [r.rows[i], r.rows[i + 1], r.rows[i + 2]]
    };
    let near = |p: [u8; 3], q: [u8; 3]| p.iter().zip(q).all(|(u, v)| u.abs_diff(v) <= off);
    let mut map = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = at(a, x, y);
            if near(p, at(b, x, y)) {
                continue;
            }
            let (xs, ys) = (x.saturating_sub(1)..(x + 2).min(w), y.saturating_sub(1)..(y + 2).min(h));
            let matched = ys.clone().any(|v| xs.clone().any(|u| near(p, at(b, u, v))));
            map[y * w + x] = !matched;
        }
    }
    map
}

/// Poppler's drawing of page `n` (from 1) of the PDF at `/out/r.pdf`, at `dpi`.
fn poppler(n: usize, dpi: u32) -> Option<Rgb> {
    let (page, dpi) = (n.to_string(), dpi.to_string());
    let root = format!("{OUT}/p");
    let args = ["-r", &dpi, "-f", &page, "-l", &page, "-singlefile"];
    let status = Command::new("pdftoppm")
        .args(args)
        .arg(format!("{OUT}/r.pdf"))
        .arg(&root)
        .output()
        .ok()?;
    let path = format!("{root}.ppm");
    let bytes = fs::read(&path).ok();
    let _ = fs::remove_file(&path);
    if !status.status.success() {
        return None;
    }
    ppm(&bytes?)
}

/// A binary PPM of 8 bits: "P6", width, height, 255, one white space, the samples.
fn ppm(bytes: &[u8]) -> Option<Rgb> {
    let mut at = 0;
    let mut fields = vec![];
    while fields.len() < 4 {
        while bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        fields.push(std::str::from_utf8(&bytes[start..at]).ok()?.to_owned());
    }
    at += 1;
    let (width, height) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    if fields[0] != "P6" || fields[3] != "255" || bytes.len() != at + 3 * width * height {
        return None;
    }
    Some(Rgb {
        width,
        height,
        rows: bytes[at..].to_vec(),
    })
}

/// `render`'s drawing of page `n` (from 1) of `file` at `dpi`; `Err` with why not.
fn ours(file: &[u8], n: usize, dpi: u32) -> Result<Rgb, &'static str> {
    let options = RenderOptions {
        page: n as u32,
        dpi,
        search: None,
    };
    match render(file, options) {
        Ok(Rendered::Png(png)) => {
            let png = decode(&png).map_err(|_| "a PNG that does not read")?;
            Ok(Rgb {
                width: png.width,
                height: png.height,
                rows: png.rows,
            })
        }
        Ok(Rendered::Refused(_)) => Err("refused"),
        Ok(Rendered::PastEnd { .. }) => Err("past the end"),
        Err(_) => Err("a bug"),
    }
}

/// The PDF of `file` by `convert`, written to `/out/r.pdf`; `None` when refused.
fn pdf(file: &[u8]) -> Option<()> {
    let options = Options {
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
        search: None,
    };
    let pdf = convert(file, options).ok()?.pdf?;
    fs::write(format!("{OUT}/r.pdf"), pdf).ok()
}

/// Pages `pages` (from 1) of `file`, drawn by both at `dpi`: their summed counts, or why not.
fn both(file: &[u8], wrong: Option<&[u8]>, pages: &[usize], dpi: u32) -> Result<Diff, String> {
    let mut diff = Diff::default();
    for &n in pages {
        let ours = ours(wrong.unwrap_or(file), n, dpi).map_err(str::to_owned)?;
        let theirs = poppler(n, dpi).ok_or("poppler drew nothing")?;
        diff.add(compare(&ours, &theirs));
    }
    Ok(diff)
}

/// What the off pixels of one page are: off at each shift of ours (dx, dy in -1..=1), the bands
/// of the largest channel difference (33-64, 65-128, 129-255) and the box they lie in.
fn shape_of(ours: &Rgb, theirs: &Rgb) -> String {
    let (w, h) = (ours.width.min(theirs.width), ours.height.min(theirs.height));
    fn px(r: &Rgb, x: usize, y: usize) -> &[u8] {
        &r.rows[(y * r.width + x) * 3..][..3]
    }
    let worst = |x: usize, y: usize, dx: isize, dy: isize| -> Option<u8> {
        let (ox, oy) = (x.checked_add_signed(dx)?, y.checked_add_signed(dy)?);
        if ox >= ours.width || oy >= ours.height {
            return None;
        }
        let (a, b) = (px(ours, ox, oy), px(theirs, x, y));
        a.iter().zip(b).map(|(p, q)| p.abs_diff(*q)).max()
    };
    let mut shifts = vec![];
    for dy in -1..=1 {
        for dx in -1..=1 {
            let mut off = 0;
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    off += u64::from(worst(x, y, dx, dy).is_some_and(|d| d > OFF));
                }
            }
            shifts.push(format!("({dx},{dy}) {off}"));
        }
    }
    let (mut bands, mut bx) = ([0u64; 3], [usize::MAX, usize::MAX, 0, 0]);
    let (mut darker, mut lighter) = (0u64, 0u64);
    for y in 0..h {
        for x in 0..w {
            let d = worst(x, y, 0, 0).unwrap_or(0);
            if d > OFF {
                bands[usize::from(d > 64) + usize::from(d > 128)] += 1;
                bx = [bx[0].min(x), bx[1].min(y), bx[2].max(x), bx[3].max(y)];
                let sum = |r: &Rgb| r.rows[(y * r.width + x) * 3..][..3].iter().map(|v| u32::from(*v)).sum::<u32>();
                if sum(ours) < sum(theirs) { darker += 1 } else { lighter += 1 }
            }
        }
    }
    let mut strong = far(ours, theirs, w, h, STRONG);
    for (s, t) in strong.iter_mut().zip(far(theirs, ours, w, h, STRONG)) {
        *s |= t;
    }
    let mut big = runs(&strong, w, h);
    big.sort_by(|a, b| b.0.cmp(&a.0));
    let big: Vec<String> = big
        .iter()
        .take(4)
        .map(|(n, b)| {
            let at = |r: &Rgb| px(r, b[0], b[1]).to_vec();
            format!("{n} px in {b:?} ours {:?} theirs {:?}", at(ours), at(theirs))
        })
        .collect();
    format!(
        "shifts {}; bands {bands:?}; ours darker {darker}, lighter {lighter}; box {bx:?}; strong runs {}",
        shifts.join(", "),
        big.join("; ")
    )
}

/// Each made-up case's pages at `dpi`: what their off pixels are (`render-shape`).
pub fn shapes(dpi: usize) {
    let dpi = dpi as u32;
    let mut files: Vec<(String, Vec<u8>, usize)> = vector::cases()
        .iter()
        .map(|(name, records, _)| ((*name).to_owned(), vector_file(&records()), 4))
        .collect();
    for (name, marks, _, _) in marks::cases() {
        for (kind, file, pages) in marks_files(&marks()) {
            files.push((format!("marks: {name}, {kind}"), file, pages));
        }
    }
    for (name, file, pages) in files {
        if pdf(&file).is_none() {
            continue;
        }
        for n in 1..=pages {
            let (Ok(a), Some(b)) = (ours(&file, n, dpi), poppler(n, dpi)) else {
                continue;
            };
            println!("render shape: {name}, page {n}, {dpi} dpi: {}", shape_of(&a, &b));
        }
    }
}

/// Of the `vector` head's case `case` (from 0), page `page` (from 1) at `dpi`: the pixels of the box
/// `[x0, y0, x1, y1]` (inclusive), ours then poppler's, a row a line, `R,G,B` (`render-crop`).
pub fn crop(dpi: usize, case: usize, page: usize, b: [usize; 4]) {
    let (name, records, _) = &vector::cases()[case];
    let file = vector_file(&records());
    pdf(&file).expect("the case's PDF");
    let (a, t) = (ours(&file, page, dpi as u32).expect("drawn"), poppler(page, dpi as u32).expect("drawn"));
    for (who, r) in [("ours", &a), ("poppler", &t)] {
        println!("render crop: {name}, page {page}, {dpi} dpi, {who}:");
        for y in b[1]..=b[3].min(r.height - 1) {
            let row: Vec<String> = (b[0]..=b[2].min(r.width - 1))
                .map(|x| {
                    let p = &r.rows[(y * r.width + x) * 3..][..3];
                    format!("{},{},{}", p[0], p[1], p[2])
                })
                .collect();
            println!("  y {y}: {}", row.join(" "));
        }
    }
}

// ------------------------------------------------------------------------------- made-up files

/// A strip of `emf` turned by `turn`.
fn turned_strip(emf: &[u8], turn: Turn) -> Vec<u8> {
    let mut fields = crate::enc::emf::fields(emf.len() as u32);
    fields[4] = u32::from(turn.degrees());
    strip_fields(fields, &zlib_seen(emf))
}

/// A vector page of `records` on `turn` at 300 dpi: the device's 2480 x 3508, as turned.
fn vector_page(records: &[Vec<u8>], turn: Turn) -> PageSpec {
    let (w, h) = match turn {
        Turn::Quarter | Turn::ThreeQuarters => (3508, 2480),
        _ => (2480, 3508),
    };
    let mut page = PageSpec::new(34719, w, h, 0).dpi(PAGE_DPI, PAGE_DPI);
    page.strip = turned_strip(&emf_of(records), turn);
    page
}

/// A file of the `vector` head's case: a page a turn, face "A" in tag 37680 of the first.
fn vector_file(records: &[Vec<u8>]) -> Vec<u8> {
    let pages: Vec<PageSpec> = (0..)
        .zip(vector::TURNS)
        .map(|(i, t)| match i {
            0 => vector_page(records, t).add(Entry::bytes(37680, 7, &vector::text_tag())),
            _ => vector_page(records, t),
        })
        .collect();
    build_tiff(&pages).bytes
}

/// A Rect as the XML's `BoundingRect` (1/1000 inch).
fn rect_of(r: &Rect) -> String {
    rect(
        i64::from(r.x),
        i64::from(r.y),
        i64::from(r.width),
        i64::from(r.height),
    )
}

/// A made-up mark as the node the reader reads back to it: a stroke's page pixels at 300 dpi are
/// packets of 1/100 pixel under the transform 2540 / 30000 (HIMETRIC a packet).
fn node(mark: &Mark) -> NodeXml {
    match mark {
        Mark::Stroke(s) => {
            let attrs: Vec<(u64, u64)> = match s.tool {
                Tool::Highlighter => HIGHLIGHTER
                    .iter()
                    .map(|&(t, v)| (t, if t == 68 { u64::from(s.colour) } else { v }))
                    .collect(),
                Tool::Pen => vec![
                    (68, u64::from(s.colour)),
                    (69, u64::from(s.width)),
                    (70, u64::from(s.height)),
                    (72, 20),
                    (87, 13),
                ],
            };
            let packets = |i: usize| -> Vec<i64> {
                s.points.iter().map(|p| (p[i] * 100.0).round() as i64).collect()
            };
            let a = 2540.0 / (100.0 * PAGE_DPI as f32);
            NodeXml::ink(&isf(&stroke_tags(
                &attrs,
                [a, a, 0.0, 0.0],
                &packets(0),
                &packets(1),
                0,
            )))
        }
        Mark::Note(n) => {
            let mut node = NodeXml::note(&note_bytes(n.fill, u32::from(n.opacity), &n.rtf));
            node.bounds = rect_of(&n.bounds);
            node.hosted = rect_of(&n.hosted);
            node.transform = n.transform.map(|t| {
                let s = |v: f64| v.to_string();
                scale(&s(t.sx), &s(t.dx), &s(t.sy), &s(t.dy))
            });
            node
        }
        Mark::Picture(p) => {
            let mut node = NodeXml::picture(&p.jpeg);
            node.bounds = rect_of(&p.bounds);
            node.hosted = rect_of(&p.hosted);
            node
        }
        Mark::Unsupported(_) => unreachable!("the made-up cases have none"),
    }
}

/// The `marks` head's case as files, each with the marks tag of `marks`: its picture page (noise),
/// a paper picture page (all white, the same size), and two vector pages (0 and 90 degrees) of its
/// drawing. Poppler smooths a 1-bit image drawn at its own size (README "render"), so the marks are
/// judged on paper; the noise page's numbers are recorded, not judged.
fn marks_files(marks: &[Mark]) -> [(&'static str, Vec<u8>, usize); 3] {
    let nodes: Vec<NodeXml> = marks.iter().map(node).collect();
    let tag = tag_of_xml(&segment(&nodes));
    let picture = marks::picture_page()
        .dpi(PAGE_DPI, PAGE_DPI)
        .add(Entry::bytes(MARKS, 7, &tag));
    let vectors: Vec<PageSpec> = [Turn::None, Turn::Quarter]
        .iter()
        .map(|t| vector_page(&marks::drawing(), *t).add(Entry::bytes(MARKS, 7, &tag)))
        .collect();
    let mut paper = PageSpec::new(4, 600, 400, 0);
    paper.strip = g4::encode(&Img::new(600, 400)).0;
    let paper = paper.add(Entry::bytes(MARKS, 7, &tag));
    [
        ("noise picture page", build_tiff(&[picture]).bytes, 1),
        ("paper picture page", build_tiff(&[paper]).bytes, 1),
        ("vector pages", build_tiff(&vectors).bytes, 2),
    ]
}

/// The case-dpis recorded, not judged, and why (README "Render"). The noise picture pages are
/// recorded at every dpi: poppler smooths a 1-bit image drawn at its own size.
const RECORDED: [(&str, u32, &str); 1] = [(
    "patterns",
    72,
    "a 1-device-px outline (0.24 px) over 1-device-px stripes: a line under a pixel and a cell under a pixel at once",
)];

/// Why case `name` at `dpi` is recorded, not judged; `None` when it is judged.
fn recorded(name: &str, dpi: u32) -> Option<&'static str> {
    if name.ends_with("noise picture page") {
        return Some("poppler smooths a 1-bit image drawn at its own size");
    }
    RECORDED.iter().find(|r| r.0 == name && r.1 == dpi).map(|r| r.2)
}

/// One made-up file at each dpi: a line each, and whether every judged dpi passes.
fn judge(name: &str, file: &[u8], pages: usize) -> bool {
    if pdf(file).is_none() {
        println!("render made: {name}: no PDF: FAIL");
        return false;
    }
    let pages: Vec<usize> = (1..=pages).collect();
    let mut all = true;
    for dpi in DPIS {
        let started = Instant::now();
        match both(file, None, &pages, dpi) {
            Ok(diff) => {
                let ok = diff.passes(dpi);
                let verdict = match recorded(name, dpi) {
                    Some(why) => format!("recorded, not judged ({why})"),
                    None => {
                        all &= ok;
                        (if ok { "PASS" } else { "FAIL" }).to_owned()
                    }
                };
                println!(
                    "render made: {name}, {dpi} dpi: {}, {} ms: {verdict}",
                    diff.line(),
                    started.elapsed().as_millis(),
                );
            }
            Err(why) => {
                all = false;
                println!("render made: {name}, {dpi} dpi: {why}: FAIL");
            }
        }
    }
    all
}

/// The made-up cases, then the cases wrong on purpose: whether every judged case passes and every
/// wrong case fails.
pub fn made() -> bool {
    let (mut pass, mut total) = (0, 0);
    for (name, records, _) in vector::cases() {
        total += 1;
        pass += u32::from(judge(name, &vector_file(&records()), 4));
    }
    for (name, marks, _, _) in marks::cases() {
        let marks = marks();
        for (kind, file, pages) in marks_files(&marks) {
            let name = format!("marks: {name}, {kind}");
            let ok = judge(&name, &file, pages);
            if recorded(&name, DPIS[0]).is_none() {
                total += 1;
                pass += u32::from(ok);
            }
        }
    }
    println!("render made: {pass} of {total} cases pass at every judged dpi");
    let caught = wrong();
    pass == total && caught
}

/// `marks` with every stroke's points scaled by `by` about the page's origin.
fn scaled(marks: &[Mark], by: f64) -> Vec<Mark> {
    let mut marks = marks.to_vec();
    for mark in &mut marks {
        if let Mark::Stroke(s) = mark {
            for p in &mut s.points {
                *p = [p[0] * by, p[1] * by];
            }
        }
    }
    marks
}

/// The `marks` head's case `name` on its two vector pages: as it is, and with its strokes' points
/// scaled by `by`.
fn marks_scaled(name: &str, by: f64) -> (Vec<u8>, Vec<u8>) {
    let marks = marks::cases()
        .into_iter()
        .find(|c| c.0 == name)
        .map(|c| (c.1)())
        .expect("a marks case");
    let [_, _, (_, file, _)] = marks_files(&marks);
    let [_, _, (_, bad, _)] = marks_files(&scaled(&marks, by));
    (file, bad)
}

/// The cases wrong on purpose: render draws a file with one fault, poppler the PDF of the file as
/// it is. Each must fail at every dpi. Then a fault below the rule's grain, recorded: thin pens
/// 3.4 % from their place. Whether every wrong case fails.
fn wrong() -> bool {
    let (mut caught, mut total) = (0, 0);
    let shapes = vector_file(&vector::shapes_wrong(0, vector::SHAPES_BRUSH));
    // A mark at the wrong dpi's scale: drawn as if the page's 300 dpi were 290.
    let (highlighters, highlighters_bad) = marks_scaled("highlighters", 300.0 / 290.0);
    let (pens, pens_bad) = marks_scaled("pens", 300.0 / 290.0);
    for dpi in DPIS {
        // 2 output px at d: round(2 x 300 / d) device px.
        let dx = (2.0 * f64::from(PAGE_DPI) / f64::from(dpi)).round() as i32;
        let cases: [(String, &[u8], Vec<u8>, usize, bool); 4] = [
            (
                format!("shapes, rectangle moved {dx} device px (2 output px)"),
                &shapes,
                vector_file(&vector::shapes_wrong(dx, vector::SHAPES_BRUSH)),
                4,
                true,
            ),
            (
                "shapes, brush's red and blue swapped".to_owned(),
                &shapes,
                vector_file(&vector::shapes_wrong(0, 0x00FF_0000)),
                4,
                true,
            ),
            (
                "highlighters on vector pages, drawn at 300 / 290 of their place".to_owned(),
                &highlighters,
                highlighters_bad.clone(),
                2,
                true,
            ),
            (
                "pens on vector pages, drawn at 300 / 290 of their place".to_owned(),
                &pens,
                pens_bad.clone(),
                2,
                false,
            ),
        ];
        for (name, file, bad, pages, judged) in cases {
            pdf(file).expect("the case's PDF");
            let pages: Vec<usize> = (1..=pages).collect();
            let diff = both(file, Some(&bad), &pages, dpi).expect("drawn");
            let failed = !diff.passes(dpi);
            let verdict = match (judged, failed) {
                (true, true) => "FAIL, as it must",
                (true, false) => "PASS: the check does not check",
                (false, true) => "fails (recorded: lines under 2 px may move unseen)",
                (false, false) => "passes (recorded: lines under 2 px may move unseen)",
            };
            if judged {
                total += 1;
                caught += u32::from(failed);
            }
            println!("render wrong: {name}, {dpi} dpi: {}: {verdict}", diff.line());
        }
    }
    println!("render wrong: {caught} of {total} judged wrong cases fail");
    caught == total
}

// ------------------------------------------------------------------------------------ real pages

/// A page's group: its kind and whether it has a marks tag.
fn group(page: &mdi_convert::container::Page<'_>) -> (&'static str, bool) {
    (kind(page), matches!(page.marks, Tag::Present(_)))
}

/// A sample of `wanted` real pages, vector pages and marked pages, in turns over their groups (kind
/// and marked), each group's pages in an order that is always the same and not the folders'.
pub fn real(wanted: usize) -> bool {
    let mut paths = vec![];
    walk(Path::new("/media"), &mut paths);
    paths.retain(|p| is_mdi(p));
    paths.sort();
    let mut order: Vec<(u64, PathBuf)> = (0u64..)
        .zip(paths)
        .map(|(i, p)| ((i + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15), p))
        .collect();
    order.sort();
    let mut groups: BTreeMap<(&str, bool), VecDeque<(usize, usize)>> = BTreeMap::new();
    let files: Vec<PathBuf> = order.into_iter().map(|(_, p)| p).collect();
    for (f, path) in files.iter().enumerate() {
        let Ok(bytes) = fs::read(path) else { continue };
        let Ok(doc) = Document::parse(&bytes) else { continue };
        for (i, page) in doc.pages.iter().enumerate() {
            let (kind, marked) = group(page);
            if page.kind == PageKind::Vector || marked {
                groups.entry((kind, marked)).or_default().push_back((f, i + 1));
            }
        }
    }
    let sizes: Vec<String> = groups
        .iter()
        .map(|((k, m), v)| format!("{k}{} {}", if *m { " marked" } else { "" }, v.len()))
        .collect();
    println!("render real: pages by group: {}", sizes.join(", "));
    let mut sample: BTreeMap<usize, Vec<(usize, (&str, bool))>> = BTreeMap::new();
    let mut taken = 0;
    while taken < wanted && groups.values().any(|g| !g.is_empty()) {
        for (group, pages) in &mut groups {
            if taken < wanted
                && let Some((f, n)) = pages.pop_front()
            {
                sample.entry(f).or_default().push((n, *group));
                taken += 1;
            }
        }
    }
    let mut by: BTreeMap<((&str, bool), u32), Diff> = BTreeMap::new();
    let mut whole: BTreeMap<u32, Diff> = BTreeMap::new();
    let mut failing: BTreeMap<((&str, bool), u32), u64> = BTreeMap::new();
    let (mut no_pdf, mut not_drawn) = (0, 0);
    let started = Instant::now();
    for (f, pages) in sample {
        let bytes = fs::read(&files[f]).expect("readable");
        if pdf(&bytes).is_none() {
            no_pdf += pages.len();
            continue;
        }
        for (n, group) in pages {
            for dpi in DPIS {
                let (Ok(a), Some(b)) = (ours(&bytes, n, dpi), poppler(n, dpi)) else {
                    not_drawn += 1;
                    continue;
                };
                let diff = compare(&a, &b);
                if !diff.passes(dpi) {
                    *failing.entry((group, dpi)).or_default() += 1;
                    println!(
                        "render real: file {f} page {n} ({}{}), {dpi} dpi: {}; {}",
                        group.0,
                        if group.1 { ", marked" } else { "" },
                        diff.line(),
                        runs_of(&a, &b)
                    );
                }
                by.entry((group, dpi)).or_default().add(diff);
                whole.entry(dpi).or_default().add(diff);
            }
        }
    }
    let _ = fs::remove_file(format!("{OUT}/r.pdf"));
    for (((kind, marked), dpi), diff) in &by {
        let failed = failing.get(&((*kind, *marked), *dpi)).copied().unwrap_or(0);
        let marked = if *marked { ", marked" } else { "" };
        println!(
            "render real: {kind}{marked}, {dpi} dpi: {}; pages failing {failed}",
            diff.line()
        );
    }
    let mut all = true;
    for (dpi, diff) in &whole {
        let ok = failing.iter().all(|((_, d), n)| d != dpi || *n == 0) && diff.pages > 0;
        all &= ok;
        println!(
            "render real: all, {dpi} dpi: {}: {}",
            diff.line(),
            if ok { "PASS" } else { "FAIL" }
        );
    }
    println!(
        "render real: {taken} pages sampled; pages of files without a PDF {no_pdf}, page-dpis not drawn by one {not_drawn}; {} s",
        started.elapsed().as_secs()
    );
    all && no_pdf == 0 && not_drawn == 0
}

//! Check 1's composite caps run (spec 0001 §3d, "Check 1's composite walk"; §10.1): fonts just under
//! every cap, whose glyphs hold the points they say, through check 1, the proof and a page of every
//! glyph in the real writer, each step timed and its most memory asked for counted (a global allocator,
//! so a binary of its own, one test at a time). What passes check 1 must then be bounded in krilla's,
//! skrifa's and the subsetter's time by the walk's own numbers: the time a unit of work (a component or
//! a point unfolded, summed over the font) is printed and held to a bar. Every font is invented.
//!
//! `scripts/cargo.sh test --release --test font_caps -- --ignored --nocapture --test-threads 1`; with
//! `MDI_COPY_BACK=target/font-caps` the PDFs come back as `font-caps/` at the repo's root, to be moved
//! out and given to veraPDF (`probes/pdf-check/dir.sh <folder>`; 2026-12-12: 15 of 15 pass, each cap
//! font with `ttf`'s 1-glyph `maxp`, with every later field at 65 535, and with its real counts).

#[path = "common/pdf.rs"]
mod reader;

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Instant, SystemTime};

use mdi_convert::date::Moment;
use mdi_convert::font::{Font, NotFound, Origin, Proofs, check_face};
use mdi_convert::pdf::{Budget, Info, Writer};
use reader::ttf;

/// The bytes asked for and not yet given back, and their most (a buffer grown or cut is one buffer).
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

fn add(bytes: usize) {
    let now = NOW.fetch_add(bytes, SeqCst) + bytes;
    MOST.fetch_max(now, SeqCst);
}

struct Counting;

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        NOW.fetch_sub(layout.size(), SeqCst);
        add(new);
        unsafe { System.realloc(ptr, layout, new) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// One test at a time: the count is of the whole program.
static ONE: Mutex<()> = Mutex::new(());

const MIB: f64 = 1_048_576.0;
/// §8's [working] room of a font's proof document, MiB.
const PROOF_ROOM: f64 = 384.0;
/// The bar a unit of work (a component or a point unfolded) may take in the proof or the page, ns:
/// 50 times the most measured (Claude's call, 2026-12-12), so that a slower machine passes and an
/// unfolding that is not linear in the walk's numbers does not.
const NS_A_UNIT: f64 = 2_000.0;

/// The most asked for since `base` was held, and it reset to what is held now.
fn most_since(base: usize) -> usize {
    MOST.swap(NOW.load(SeqCst), SeqCst).saturating_sub(base)
}

type Tables = BTreeMap<[u8; 4], Vec<u8>>;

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

/// A plain font of `tables`.
fn font_of(tables: &Tables) -> Vec<u8> {
    let n = tables.len() as u16;
    let e = n.ilog2() as u16;
    let mut out = 0x0001_0000u32.to_be_bytes().to_vec();
    for v in [n, 16 << e, e, 16 * n - (16 << e)] {
        out.extend(v.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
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

/// A simple glyph of one contour through `points` real points: a saw of teeth 200 high and 2 wide,
/// every coordinate written (two bytes each), the box its own.
fn simple(points: u16) -> Vec<u8> {
    let n = usize::from(points);
    let xs: Vec<i16> = (0..n).map(|i| (i / 2) as i16).collect();
    let ys: Vec<i16> = (0..n).map(|i| if i % 2 == 0 { 0 } else { 200 }).collect();
    let mut g = Vec::new();
    let x_max = xs.last().copied().unwrap_or(0);
    let y_max = if n > 1 { 200 } else { 0 };
    for v in [1i16, 0, 0, x_max, y_max] {
        g.extend(v.to_be_bytes());
    }
    g.extend((points - 1).to_be_bytes());
    g.extend(0u16.to_be_bytes());
    g.extend(std::iter::repeat_n(0x01u8, n)); // on the curve, two bytes a coordinate
    let mut last = 0i16;
    for &x in &xs {
        g.extend((x - last).to_be_bytes());
        last = x;
    }
    last = 0;
    for &y in &ys {
        g.extend((y - last).to_be_bytes());
        last = y;
    }
    g.resize(g.len().next_multiple_of(4), 0);
    g
}

/// A composite of `components`, each placed by word arguments at a small offset of its own.
fn composite(components: &[u16]) -> Vec<u8> {
    let mut g = Vec::new();
    for v in [0xFFFFu16, 0, 0, 500, 500] {
        g.extend(v.to_be_bytes());
    }
    for (i, &c) in components.iter().enumerate() {
        let more = if i + 1 < components.len() { 0x0020 } else { 0 };
        // ARG_1_AND_2_ARE_WORDS, ARGS_ARE_XY_VALUES.
        for v in [0x0003 | more, c, (i % 16) as u16, (i / 16) as u16] {
            g.extend(v.to_be_bytes());
        }
    }
    g.resize(g.len().next_multiple_of(4), 0);
    g
}

/// The square of `ttf`, 4 points.
fn square() -> Vec<u8> {
    tables(&ttf(1, 0, 1000, "Made")).remove(b"glyf").unwrap()
}

/// The `maxp` a cap font is given past its glyph count (version 1.0 keeps 13 more fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Maxp {
    /// `ttf`'s own, of its 1-glyph font: 4 points, 1 contour, no component, no hinting.
    One,
    /// Every field after numGlyphs at 65 535: check 1 reads only numGlyphs, so a font that passes it
    /// may say anything here.
    Hostile,
    /// The counts the glyphs really have (points, contours, components, depth; 2 zones; no hinting).
    Real,
}

impl Maxp {
    const ALL: [Maxp; 3] = [Maxp::One, Maxp::Hostile, Maxp::Real];
}

/// Points, contours, components and depth of glyph `g`, composites unfolded (the components of its
/// own top level), as `composite` and `simple` write them.
fn glyph_counts(glyphs: &[Vec<u8>], g: usize) -> (u64, u64, u64, u64) {
    let d = &glyphs[g];
    let contours = i16::from_be_bytes([d[0], d[1]]);
    if contours >= 0 {
        let c = contours as usize;
        let points = if c == 0 {
            0
        } else {
            be16(d, 10 + 2 * (c - 1)) as u64 + 1
        };
        return (points, c as u64, 0, 0);
    }
    let (mut points, mut contours, mut components, mut depth) = (0, 0, 0, 0);
    let mut at = 10;
    loop {
        let flags = be16(d, at);
        let (p, c, _, k) = glyph_counts(glyphs, be16(d, at + 2));
        points += p;
        contours += c;
        components += 1;
        depth = depth.max(k + 1);
        at += 8;
        if flags & 0x0020 == 0 {
            break;
        }
    }
    (points, contours, components, depth)
}

/// The 13 fields after numGlyphs that `maxp` says, for `glyphs`.
fn maxp_fields(glyphs: &[Vec<u8>], maxp: Maxp) -> Option<[u16; 13]> {
    let cap = |v: u64| v.min(65_535) as u16;
    match maxp {
        Maxp::One => None,
        Maxp::Hostile => Some([0xFFFF; 13]),
        Maxp::Real => {
            let mut f = [0u16; 13];
            f[4] = 2; // maxZones
            for g in 0..glyphs.len() {
                let (p, c, n, k) = glyph_counts(glyphs, g);
                let (points, contours) = if n == 0 { (0, 1) } else { (2, 3) };
                f[points] = f[points].max(cap(p));
                f[contours] = f[contours].max(cap(c));
                f[11] = f[11].max(cap(n));
                f[12] = f[12].max(cap(k));
            }
            Some(f)
        }
    }
}

/// A font of `glyphs` (glyph 0 first), named `name`, in place of `ttf`'s own, its `maxp` `ttf`'s.
fn font(glyphs: &[Vec<u8>], name: &str) -> Vec<u8> {
    font_maxp(glyphs, name, Maxp::One)
}

/// [`font`] with its `maxp` past numGlyphs as `maxp` says.
fn font_maxp(glyphs: &[Vec<u8>], name: &str, maxp: Maxp) -> Vec<u8> {
    let mut t = tables(&ttf(1, 0, 1000, name));
    let n = glyphs.len() as u16;
    let (mut glyf, mut loca) = (Vec::new(), vec![0u8; 4]);
    for g in glyphs {
        glyf.extend(g);
        loca.extend((glyf.len() as u32).to_be_bytes());
    }
    t.insert(*b"glyf", glyf);
    t.insert(*b"loca", loca);
    t.get_mut(b"maxp").unwrap()[4..6].copy_from_slice(&n.to_be_bytes());
    if let Some(fields) = maxp_fields(glyphs, maxp) {
        let m = t.get_mut(b"maxp").unwrap();
        assert_eq!(m.len(), 32, "maxp 1.0");
        for (i, v) in fields.iter().enumerate() {
            m[6 + 2 * i..8 + 2 * i].copy_from_slice(&v.to_be_bytes());
        }
    }
    t.get_mut(b"hhea").unwrap()[34..36].copy_from_slice(&n.to_be_bytes());
    t.insert(*b"hmtx", [1, 244, 0, 0].repeat(glyphs.len()));
    font_of(&t)
}

/// The fonts just under the caps: name, file, and the work the walk's numbers say (components and
/// points unfolded, summed over the font).
fn cap_fonts(maxp: Maxp) -> Vec<(&'static str, Vec<u8>, u64)> {
    let font = |glyphs: &[Vec<u8>], name: &str| font_maxp(glyphs, name, maxp);
    let mut fonts = Vec::new();
    // 65 535 points in one simple glyph.
    fonts.push((
        "points-65535",
        font(&[square(), simple(65_535)], "PointsCap"),
        4 + 65_535,
    ));
    // 8 deep, a glyph of 65 535 points at the bottom: each level brings the 65 535 again.
    let mut deep = vec![square()];
    deep.extend((1..=8u16).map(|k| composite(&[k + 1])));
    deep.push(simple(65_535));
    let deep_work = 4 + (1..=8u64).map(|k| k + 65_535).sum::<u64>() + 65_535;
    fonts.push(("deep-8-points", font(&deep, "DeepCap"), deep_work));
    // 20 000 000 over the font: 304 composites of a glyph of 65 535 points, the rest a simple glyph.
    let base = 4 + 65_535 + 304 * 65_536;
    let mut total = vec![square(), simple(65_535)];
    total.extend((0..304).map(|_| composite(&[1])));
    total.push(simple((20_000_000 - base) as u16));
    fonts.push(("total-20m-points", font(&total, "TotalCap"), 20_000_000));
    // 256 components of 255 points, 65 536 a glyph: both glyph caps at once, to the font's total.
    let base = 4 + 255 + 305 * 65_536;
    let mut both = vec![square(), simple(255)];
    both.extend((0..305).map(|_| composite(&[1; 256])));
    both.push(simple((20_000_000 - base) as u16));
    fonts.push(("total-20m-both", font(&both, "BothCap"), 20_000_000));
    // The most components the total allows: composites of 256 squares, 1 280 a glyph.
    let base = 8 + 15_624 * 1_280;
    let mut wide = vec![square(), square()];
    wide.extend((0..15_624).map(|_| composite(&[1; 256])));
    wide.push(simple((20_000_000 - base) as u16));
    fonts.push(("total-20m-components", font(&wide, "WideCap"), 20_000_000));
    fonts
}

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: Moment::from(SystemTime::UNIX_EPOCH),
        creator: None,
    }
}

/// A PDF of one page drawing glyphs 1 to n − 1 of `font` in the real writer, each mapped to a letter
/// of its own (U+4E00 + g mod 20 000), in runs of 1 000.
fn page_of(font: &Font) -> Vec<u8> {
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
        .map(|(i, chunk)| font.run((10.0, 20.0 + i as f32), 1.0, chunk).unwrap())
        .collect();
    Writer::new(&info(), Budget::new())
        .unwrap()
        .add_text_page(595.0, 842.0, &runs)
        .unwrap()
        .finish()
        .unwrap()
}

/// One font through check 1, the proof and the page: (seconds, most MiB asked) of each, printed.
fn run_one(name: &str, file: &[u8], work: u64) -> Vec<u8> {
    let base = NOW.load(SeqCst);
    most_since(base);
    let t = Instant::now();
    let checked = check_face(file, 0, Origin::File).unwrap();
    let (check_s, check_mib) = (t.elapsed().as_secs_f64(), most_since(base) as f64 / MIB);
    let steps = checked.work;
    let glyphs = checked.glyphs;
    assert_eq!(
        checked.total, work,
        "{name}: check 1 counts the work the font is built to"
    );
    let base = NOW.load(SeqCst);
    let t = Instant::now();
    let font = Font::prove(checked, &mut Proofs::new()).unwrap();
    let (proof_s, proof_mib) = (t.elapsed().as_secs_f64(), most_since(base) as f64 / MIB);
    let base = NOW.load(SeqCst);
    let t = Instant::now();
    let pdf = page_of(&font);
    let (page_s, page_mib) = (t.elapsed().as_secs_f64(), most_since(base) as f64 / MIB);
    let ns = |s: f64| s * 1e9 / work as f64;
    println!(
        "{name}: {} bytes, {glyphs} glyphs, work {work}, walk {steps} steps; check 1 {check_s:.3} s \
         {check_mib:.1} MiB; proof {proof_s:.3} s {proof_mib:.1} MiB ({:.1} ns a unit); page \
         {page_s:.3} s {page_mib:.1} MiB ({:.1} ns a unit); PDF {} bytes",
        file.len(),
        ns(proof_s),
        ns(page_s),
        pdf.len()
    );
    assert!(
        proof_mib < PROOF_ROOM,
        "{name}: proof {proof_mib:.1} MiB, room {PROOF_ROOM}"
    );
    assert!(ns(proof_s) < NS_A_UNIT && ns(page_s) < NS_A_UNIT, "{name}");
    pdf
}

#[test]
#[ignore = "a measurement (spec 0001 §3d): run in release with --ignored --nocapture"]
fn fonts_just_under_every_cap_pass_both_checks_and_draw_in_time_of_their_work() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/font-caps");
    std::fs::create_dir_all(&dir).unwrap();
    for maxp in Maxp::ALL {
        println!("maxp {maxp:?}:");
        for (name, file, work) in cap_fonts(maxp) {
            let pdf = run_one(name, &file, work);
            let file = match maxp {
                Maxp::One => format!("{name}.pdf"),
                _ => format!("{name}-maxp-{maxp:?}.pdf").to_lowercase(),
            };
            std::fs::write(dir.join(file), pdf).unwrap();
        }
    }
}

#[test]
fn one_past_each_cap_with_real_points_is_not_found() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let check = |glyphs: &[Vec<u8>]| check_face(&font(glyphs, "Past"), 0, Origin::File).map(drop);
    assert_eq!(
        check(&[square(), composite(&[2, 3]), simple(65_535), simple(1)]),
        Err(NotFound::Points)
    );
    assert_eq!(
        check(&[square(), simple(1), composite(&[1; 257])]),
        Err(NotFound::Components)
    );
    let mut deep = vec![square()];
    deep.extend((1..=9u16).map(|k| composite(&[k + 1])));
    deep.push(simple(3));
    assert_eq!(check(&deep), Err(NotFound::Depth));
    let base = 4 + 65_535 + 304 * 65_536;
    let mut total = vec![square(), simple(65_535)];
    total.extend((0..304).map(|_| composite(&[1])));
    total.push(simple((20_000_001 - base) as u16));
    assert_eq!(check(&total), Err(NotFound::FontTotal));
}

#[test]
fn the_cap_fonts_pass_check_1_with_the_work_they_are_built_to() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for maxp in Maxp::ALL {
        for (name, file, work) in cap_fonts(maxp) {
            let checked = check_face(&file, 0, Origin::File).unwrap_or_else(|e| {
                panic!("{name}, maxp {maxp:?}: {e:?}");
            });
            assert_eq!(checked.total, work, "{name}, maxp {maxp:?}");
        }
    }
}

/// A glyph drawn again costs krilla nothing more: its outline is read once a distinct glyph (measured
/// 2026-12-12: the `total-20m-both` font's 307 glyphs drawn once, 10 and 50 times, 0.25 s each).
#[test]
#[ignore = "a measurement (spec 0001 §3d): run in release with --ignored --nocapture"]
fn a_glyph_drawn_again_adds_no_unfolding() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let fonts = cap_fonts(Maxp::One);
    let (_, file, _) = &fonts[3];
    let font = Font::prove(
        check_face(file, 0, Origin::File).unwrap(),
        &mut Proofs::new(),
    )
    .unwrap();
    let mut seconds = Vec::new();
    for times in [1usize, 50] {
        let glyphs: Vec<(u16, char, f32)> = (0..times)
            .flat_map(|_| 1..font.glyphs())
            .map(|g| (g, char::from_u32(0x4E00 + u32::from(g)).unwrap(), 0.5))
            .collect();
        let runs: Vec<_> = glyphs
            .chunks(1000)
            .enumerate()
            .map(|(i, c)| font.run((10.0, 20.0 + i as f32), 1.0, c).unwrap())
            .collect();
        let t = Instant::now();
        Writer::new(&info(), Budget::new())
            .unwrap()
            .add_text_page(595.0, 842.0, &runs)
            .unwrap()
            .finish()
            .unwrap();
        seconds.push(t.elapsed().as_secs_f64());
        println!(
            "every glyph drawn {times} times: {:.3} s",
            seconds[seconds.len() - 1]
        );
    }
    assert!(seconds[1] < 3.0 * seconds[0] + 0.1, "{seconds:?}");
}

/// The proof of a font at the size cap of a face's tables, 64 MiB of 65 535 glyphs that do not
/// deflate (instructions of noise), within its room of §8 (384 MiB, "Proof document of a font").
#[test]
#[ignore = "a measurement (spec 0001 §8): run in release with --ignored --nocapture"]
fn the_proof_of_a_font_of_64_mib_asks_within_its_room() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // Each glyph: 10 + 2 + 2 bytes, its instructions, 4 flags and 16 of coordinates, on 4 bytes; with
    // `hmtx` and `loca`, 66 853 576 bytes in all.
    let noise = 976;
    let file = ttf(65_535, noise, 1000, "Large");
    assert!(file.len() <= 64 << 20, "{}", file.len());
    let base = NOW.load(SeqCst);
    most_since(base);
    let t = Instant::now();
    let checked = check_face(&file, 0, Origin::File).unwrap();
    let check = (t.elapsed().as_secs_f64(), most_since(base) as f64 / MIB);
    let base = NOW.load(SeqCst);
    let t = Instant::now();
    let font = Font::prove(checked, &mut Proofs::new()).unwrap();
    let proof = (t.elapsed().as_secs_f64(), most_since(base) as f64 / MIB);
    let base = NOW.load(SeqCst);
    let t = Instant::now();
    let pdf = page_of(&font);
    let page = (t.elapsed().as_secs_f64(), most_since(base) as f64 / MIB);
    println!(
        "64 MiB font: {} bytes, check 1 {:.2} s {:.0} MiB; proof {:.2} s {:.0} MiB; page {:.2} s {:.0} \
         MiB; PDF {} bytes",
        file.len(),
        check.0,
        check.1,
        proof.0,
        proof.1,
        page.0,
        page.1,
        pdf.len()
    );
    assert!(proof.1 < PROOF_ROOM, "{proof:?}");
}

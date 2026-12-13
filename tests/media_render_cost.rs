//! The cost of one `render` call on the largest local files, and the largest glyph of the local fonts
//! (mdi-65 S7, plan Q1; spec 0001 §4.2, §9; not run by default).
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh test --release --test media_render_cost -- --ignored --nocapture --test-threads 1`
//!
//! Q1: RENEW starts one process a page, each reading the whole file, its fonts and the pre-pass again.
//! For the largest files (by bytes), the program itself is run: a conversion of the whole file, then
//! `render` of its first, middle and last page at 300 dpi (C4's), each timed as a process. The glyphs:
//! the most points of one glyf glyph, composites unfolded, in the bundled faces and in every embedded
//! font of the files (skrifa refuses 65,532 to 65,535). Prints counts, sizes and seconds only: never a
//! name of a file, a folder or a face, or a page's text.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::font::Embedded;
use skrifa::GlyphId;
use skrifa::raw::tables::glyf::{Glyf, Glyph};
use skrifa::raw::tables::loca::Loca;
use skrifa::raw::{FontRef, TableProvider};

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

fn starts_with_magic(p: &Path) -> bool {
    let mut four = [0u8; 4];
    fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut four))
        .is_ok()
        && four == *b"EP*\0"
}

/// The MDI files of `MDI_TEST_MEDIA`, sorted.
fn media() -> Vec<PathBuf> {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|r| !r.is_empty())
        .expect("MDI_TEST_MEDIA is not set");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    all.retain(|p| starts_with_magic(p));
    assert!(!all.is_empty(), "no MDI file");
    all
}

/// Runs the program with `args`, timed: its exit code and seconds.
fn timed(args: &[&str]) -> (Option<i32>, f64) {
    let start = Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .args(args)
        .output()
        .expect("run mdi-convert");
    (out.status.code(), start.elapsed().as_secs_f64())
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn one_render_call_costs_against_the_whole_file_are_measured() {
    let mut files: Vec<(u64, PathBuf)> = media()
        .into_iter()
        .filter_map(|p| Some((fs::metadata(&p).ok()?.len(), p)))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let dir = std::env::temp_dir().join(format!("mdi-render-cost-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (pdf, png) = (dir.join("out.pdf"), dir.join("out.png"));
    let s = |p: &Path| p.to_str().unwrap().to_string();
    println!("{} files; the {} largest:", files.len(), files.len().min(5));
    for (rank, (size, path)) in files.iter().take(5).enumerate() {
        let bytes = fs::read(path).unwrap();
        let doc = Document::parse(&bytes).expect("parses");
        let pages = doc.pages.len();
        let vector = doc
            .pages
            .iter()
            .filter(|p| p.kind == PageKind::Vector)
            .count();
        drop(doc);
        let input = s(path);
        // The whole file, best of 2.
        let mut whole = f64::MAX;
        let mut code = None;
        for _ in 0..2 {
            let _ = fs::remove_file(&pdf);
            let (c, t) = timed(&[&input, &s(&pdf)]);
            // A run that failed fast is no time of a conversion.
            assert_eq!(
                c,
                Some(0),
                "the conversion of file {} exited {c:?}",
                rank + 1
            );
            code = c;
            whole = whole.min(t);
        }
        let _ = fs::remove_file(&pdf);
        let mut line = format!(
            "  {}: {size} bytes, {pages} pages ({vector} vector), convert exit {code:?} {whole:.2} s;",
            rank + 1
        );
        let mut sum = 0.0;
        let picks = [1, pages.div_ceil(2), pages];
        for page in picks {
            let mut best = f64::MAX;
            let mut code = None;
            for _ in 0..2 {
                let _ = fs::remove_file(&png);
                let (c, t) = timed(&[
                    "render",
                    "--page",
                    &page.to_string(),
                    "--dpi",
                    "300",
                    &input,
                    &s(&png),
                ]);
                assert_eq!(
                    c,
                    Some(0),
                    "render of file {} page {page} exited {c:?}",
                    rank + 1
                );
                code = c;
                best = best.min(t);
            }
            let _ = fs::remove_file(&png);
            sum += best;
            line.push_str(&format!(" render page {page} exit {code:?} {best:.2} s;"));
        }
        let each = sum / picks.len() as f64;
        line.push_str(&format!(
            " mean {each:.2} s a call, {:.2} s for all {pages} pages ({:.2} x the conversion)",
            each * pages as f64,
            each * pages as f64 / whole
        ));
        println!("{line}");
    }
    let _ = fs::remove_dir(&dir);
}

/// The points of glyph `id`, composites unfolded (each component's own points), at most 32 deep.
fn points(
    id: GlyphId,
    loca: &Loca<'_>,
    glyf: &Glyf<'_>,
    seen: &mut HashMap<GlyphId, u64>,
    depth: u32,
) -> u64 {
    if depth > 32 {
        return 0;
    }
    if let Some(&n) = seen.get(&id) {
        return n;
    }
    let n = match loca.get_glyf(id, glyf) {
        Ok(Some(Glyph::Simple(g))) => g.num_points() as u64,
        Ok(Some(Glyph::Composite(c))) => c
            .components()
            .map(|part| points(part.glyph.into(), loca, glyf, seen, depth + 1))
            .sum(),
        _ => 0,
    };
    seen.insert(id, n);
    n
}

/// The most points of a glyph of the font `bytes` (0 for a font without glyf), and its glyphs.
fn most_points(bytes: &[u8]) -> Option<(u64, u32)> {
    let font = FontRef::new(bytes).ok()?;
    let (Ok(loca), Ok(glyf), Ok(maxp)) = (font.loca(None), font.glyf(), font.maxp()) else {
        return Some((0, 0));
    };
    let mut seen = HashMap::new();
    let glyphs = u32::from(maxp.num_glyphs());
    let most = (0..glyphs)
        .map(|g| points(GlyphId::new(g), &loca, &glyf, &mut seen, 0))
        .max()
        .unwrap_or(0);
    Some((most, glyphs))
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn the_local_fonts_largest_glyph_is_measured() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/liberation-fonts");
    let mut bundled = 0u64;
    let mut faces = 0;
    for e in fs::read_dir(&dir).unwrap().flatten() {
        if e.path().extension().is_some_and(|x| x == "ttf") {
            let (most, _) = most_points(&fs::read(e.path()).unwrap()).expect("a font");
            bundled = bundled.max(most);
            faces += 1;
        }
    }
    println!("bundled faces: {faces}, the most points of a glyph: {bundled}");
    assert_eq!(faces, 12);
    let (mut fonts, mut unread, mut no_glyf, mut most) = (0usize, 0usize, 0usize, 0u64);
    let mut over_1000 = 0usize;
    for p in media() {
        let Ok(bytes) = fs::read(&p) else { continue };
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        let Tag::Present(v) = doc.ole2 else { continue };
        let Ok(embedded) = Embedded::open(v) else {
            continue;
        };
        for i in 0..embedded.entries() {
            let Ok(font) = embedded.font(i) else { continue };
            fonts += 1;
            match most_points(&font) {
                None => unread += 1,
                Some((0, 0)) => no_glyf += 1,
                Some((n, _)) => {
                    most = most.max(n);
                    if n > 1000 {
                        over_1000 += 1;
                    }
                }
            }
        }
    }
    println!(
        "embedded fonts: {fonts} (not read {unread}, without glyf {no_glyf}); the most points of a glyph: \
         {most}; fonts with a glyph past 1,000 points: {over_1000}"
    );
}

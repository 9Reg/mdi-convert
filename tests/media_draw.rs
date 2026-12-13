//! Every vector page of the real files drawn and written (not run by default): each page through
//! `draw_page_with` (the file's embedded fonts read once) and `Writer::add_vector_page`, a file's
//! vector pages one PDF built in memory and read back by the tests' own reader.
//!
//! `MDI_TEST_MEDIA=<dir> scripts/cargo.sh --config 'env.MDI_SHARD="k"' --config 'env.MDI_SHARDS="n"' test --release --test media_draw -- --ignored --nocapture`
//!
//! Named fonts: by default no font is searched for, so every font the document lacks is drawn in
//! its bundled substitute and the counts are the same on every machine; those counts are asserted.
//! With `--config 'env.MDI_FONT_SEARCH="1"'` each file searches this machine's fonts (spec 0001
//! §3b) as a conversion does: what it finds differs from machine to machine, so that run prints the
//! fonts by where they were found and the search's files, and asserts only what holds anywhere
//! (nothing later, unsupported, refused or a writer error; the records' outcomes).
//!
//! No refusal, no writer error and no unsupported record is allowed; on each page the records
//! walked equal the header's `records_claimed` or are 2 fewer (MDI-FORMAT §2: `nRecords` is never
//! trusted, and 2 more is the one disagreement measured), and each record is in exactly one outcome (drawn,
//! empty, outside the page, unsupported, later, state, in a path; the header and EOF besides).
//! The rules are held by counts, never by a bound of one set of files. Prints counts only, by
//! record type, kind or tag: never a name, a byte, a text or a pixel of a file.

#[path = "common/pdf.rs"]
mod reader;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use mdi_convert::container::{Document, PageKind, Tag};
use mdi_convert::date::Moment;
use mdi_convert::draw::{FontKey, Sheet, draw_page_with};
use mdi_convert::emf::{Handle, Reader, Record};
use mdi_convert::font::search::{Dirs, Limits, Search};
use mdi_convert::font::{Absent, Faces, Missing};
use mdi_convert::pdf::{Budget, Info, Writer};
use reader::Pdf;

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

fn is_mdi(p: &Path) -> bool {
    let mut four = [0u8; 4];
    fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut four))
        .is_ok()
        && four == *b"EP*\0"
}

#[derive(Default)]
struct Total {
    files: u64,
    pages: u64,
    records: u64,
    drawn: u64,
    empty: u64,
    outside_page: u64,
    state: u64,
    in_path: u64,
    /// Pages whose header's `records_claimed` is 2 more than the records walked (MDI-FORMAT §2),
    /// and pages where it is neither that nor equal.
    claimed_two_more: u64,
    claimed_differs: u64,
    /// Pages whose records are not each in exactly one outcome.
    outcomes_differ: u64,
    /// DELETEOBJECT records; those of the selected pen or brush, and the pages with one.
    deletes: u64,
    selected_deletes: u64,
    pages_selected_deleted: u64,
    /// Records that stroke or fill with the stock pen or brush put in place of a deleted one, and
    /// the pages with one.
    drawn_after_delete: u64,
    pages_drawn_after_delete: u64,
    device_mismatch: u64,
    unsupported: BTreeMap<String, u64>,
    later: BTreeMap<String, u64>,
    unkeyed: BTreeMap<&'static str, u64>,
    refusals: BTreeMap<&'static str, u64>,
    writer_errors: BTreeMap<String, u64>,
    not_read: u64,
    pdf_bytes: u64,
    largest_pdf: u64,
    /// Texts (runs) drawn, their glyphs, and the pages with one; the facts of spec 0001 §5 summed.
    texts: u64,
    glyphs: u64,
    pages_with_text: u64,
    missing_glyphs: u64,
    no_unicode: u64,
    no_advances: u64,
    /// MDI files (any page kind) whose tag 37680 is there, and those where it cannot be read.
    files_with_fonts: u64,
    fonts_unreadable: u64,
    /// Files whose tag 37680 has a fonts stream that cannot be opened (every face missing); a tag
    /// with no fonts stream is a file without embedded fonts, not a fault.
    fonts_unopened: u64,
    /// Faces asked for, a file each: loaded; not in the file (named fonts, spec 0001 §3a: no fonts
    /// stream, or no entry of the name); and missing or refused for any other reason, by reason.
    faces_loaded: u64,
    faces_not_there: u64,
    faces_broken: BTreeMap<String, u64>,
    /// The pages' `fonts` entries (spec 0001 §5) by where the face was found, and the pages whose
    /// entries were cut at 256.
    fonts_found: BTreeMap<String, u64>,
    fonts_cut: u64,
    /// The files' `font_search`: files with one, the font files they opened, and those cut short.
    searches: u64,
    search_files: u64,
    searches_cut: u64,
    /// Text runs and their glyphs by the kind of their font: embedded, named (a machine's font or
    /// a bundled substitute) and blank (the missing glyphs, spec 0001 §3d).
    runs_by_font: BTreeMap<&'static str, (u64, u64)>,
}

/// What a page has selected, as far as `DELETEOBJECT` of a selected object goes: the handle of the
/// pen and brush selected from the table, and whether each is the stock one put in place of a
/// selected object deleted (MDI-FORMAT §3.1).
#[derive(Clone, Copy, Default)]
struct Selected {
    pen: Option<u32>,
    brush: Option<u32>,
    pen_gone: bool,
    brush_gone: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Made {
    Pen,
    Brush,
    Other,
}

/// A second walk of one page, as the builder keeps its pen and brush: how many DELETEOBJECT
/// records it has, how many hit a selected pen or brush, and how many records that stroke or fill
/// drew afterwards with the stock one put in its place (a record in a bracket draws at its
/// FILLPATH or STROKEPATH).
fn after_delete(reader: &mut Reader, emf: &[u8]) -> (u64, u64, u64) {
    let Ok(mut records) = reader.records(emf) else {
        return (0, 0, 0);
    };
    let mut made: HashMap<u32, Made> = HashMap::new();
    let (mut now, mut saves) = (Selected::default(), Vec::<Selected>::new());
    let (mut bracket, mut all, mut deletes, mut draws) = (false, 0u64, 0u64, 0u64);
    while let Ok(Some(r)) = records.next_record() {
        let (pen, brush) = match r {
            Record::CreatePen(h, _) | Record::ExtCreatePen(h, _) => {
                made.insert(h, Made::Pen);
                continue;
            }
            Record::CreateBrushIndirect(h, _) | Record::CreateMonoBrush(h, _, _) => {
                made.insert(h, Made::Brush);
                continue;
            }
            Record::ExtCreateFontIndirectW(h, _) => {
                made.insert(h, Made::Other);
                continue;
            }
            Record::SelectObject(Handle::Stock(n)) => {
                match n {
                    0..=5 | 18 => (now.brush, now.brush_gone) = (None, false),
                    6..=8 | 19 => (now.pen, now.pen_gone) = (None, false),
                    _ => {}
                }
                continue;
            }
            Record::SelectObject(Handle::Object(i)) => {
                match made.get(&i) {
                    Some(Made::Pen) => (now.pen, now.pen_gone) = (Some(i), false),
                    Some(Made::Brush) => (now.brush, now.brush_gone) = (Some(i), false),
                    Some(Made::Other) | None => {}
                }
                continue;
            }
            Record::DeleteObject(h) => {
                all += 1;
                made.remove(&h);
                if now.pen == Some(h) {
                    (now.pen, now.pen_gone) = (None, true);
                    deletes += 1;
                }
                if now.brush == Some(h) {
                    (now.brush, now.brush_gone) = (None, true);
                    deletes += 1;
                }
                for s in &mut saves {
                    s.pen = s.pen.filter(|&p| p != h);
                    s.brush = s.brush.filter(|&b| b != h);
                }
                continue;
            }
            Record::SaveDc => {
                saves.push(now);
                continue;
            }
            Record::RestoreDc(rel) => {
                let n = usize::try_from(i64::from(rel).unsigned_abs()).unwrap_or(usize::MAX);
                if rel < 0 && n <= saves.len() {
                    saves.truncate(saves.len() - n + 1);
                    if let Some(s) = saves.pop() {
                        now = s;
                    }
                }
                continue;
            }
            Record::BeginPath => {
                bracket = true;
                continue;
            }
            Record::EndPath => {
                bracket = false;
                continue;
            }
            Record::StrokePath(_) => (true, false),
            Record::FillPath(_) => (false, true),
            Record::BitBlt(b) if b.rop == 0x00F0_0021 && !bracket => (false, true),
            Record::LineTo(_)
            | Record::Polyline16(..)
            | Record::PolylineTo16(..)
            | Record::PolyBezier16(..)
            | Record::PolyBezierTo16(..)
            | Record::PolyDraw16(_)
                if !bracket =>
            {
                (true, false)
            }
            Record::Rectangle(_)
            | Record::Ellipse(_)
            | Record::Polygon16(..)
            | Record::PolyPolygon16(_)
                if !bracket =>
            {
                (true, true)
            }
            _ => continue,
        };
        draws += u64::from((pen && now.pen_gone) || (brush && now.brush_gone));
    }
    (all, deletes, draws)
}

fn info() -> Info<'static> {
    Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    }
}

/// One file: its vector pages drawn into one PDF; with `search`, the file's named fonts are looked
/// for among this machine's fonts first (one search a file, as a conversion's).
fn one(bytes: &[u8], total: &Mutex<Total>, search: bool) {
    let Ok(doc) = Document::parse(bytes) else {
        total.lock().unwrap().not_read += 1;
        return;
    };
    let mut reader = Reader::new();
    // The second walk's own reader, so the file's totals are the drawing's alone.
    let mut counter = Reader::new();
    // The document's embedded fonts, read once a file (spec 0001 §3d: one font a face and file).
    let tag = match doc.ole2 {
        Tag::Present(v) => Some(v),
        Tag::Absent | Tag::Unreadable(_) => None,
    };
    {
        let mut t = total.lock().unwrap();
        t.files_with_fonts += u64::from(tag.is_some());
        t.fonts_unreadable += u64::from(matches!(doc.ole2, Tag::Unreadable(_)));
    }
    let mut faces = Faces::open(tag);
    if search {
        faces = faces.searching(Search::new(Dirs::platform(vec![]), Limits::default()));
    }
    let mut writer = Some(Writer::new(&info(), Budget::new()).unwrap());
    let mut pages = 0usize;
    for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
        let strip = match reader.inflate(page) {
            Ok(s) => s,
            Err(r) => {
                *total
                    .lock()
                    .unwrap()
                    .refusals
                    .entry(r.code.as_str())
                    .or_default() += 1;
                continue;
            }
        };
        let turn = strip.header().turn;
        let (all_deletes, deletes, after) = after_delete(&mut counter, strip.emf());
        let drawn = reader.records(strip.emf()).and_then(|mut records| {
            let claimed = u64::from(records.header().records_claimed);
            draw_page_with(&mut records, turn, Sheet::of(page), &mut faces).map(|d| (claimed, d))
        });
        let (claimed, mut drawn) = match drawn {
            Ok(d) => d,
            Err(r) => {
                *total
                    .lock()
                    .unwrap()
                    .refusals
                    .entry(r.code.as_str())
                    .or_default() += 1;
                continue;
            }
        };
        let facts = std::mem::take(&mut drawn.facts);
        {
            // Every record walked, the header and EOF included, is in exactly one outcome
            // (spec 0001 §5), and the walk met every record the header claims.
            let unsupported: u64 = facts.unsupported.iter().map(|e| e.count).sum();
            let later: u64 = facts.not_drawn_yet.iter().map(|e| e.2).sum();
            let outcomes = 2
                + facts.drawn
                + facts.empty
                + facts.outside_page
                + unsupported
                + later
                + facts.state
                + facts.in_path;
            let mut t = total.lock().unwrap();
            t.pages += 1;
            // `nRecords` is the walk or 2 more (MDI-FORMAT §2); any other is a page the walk
            // misread.
            t.claimed_two_more += u64::from(claimed == facts.records + 2);
            t.claimed_differs +=
                u64::from(claimed != facts.records && claimed != facts.records + 2);
            t.outcomes_differ += u64::from(facts.records != outcomes);
            t.state += facts.state;
            t.in_path += facts.in_path;
            t.deletes += all_deletes;
            t.selected_deletes += deletes;
            t.pages_selected_deleted += u64::from(deletes > 0);
            t.drawn_after_delete += after;
            t.pages_drawn_after_delete += u64::from(after > 0);
            t.records += facts.records;
            t.drawn += facts.drawn;
            t.empty += facts.empty;
            t.outside_page += facts.outside_page;
            t.device_mismatch += u64::from(facts.device_mismatch.is_some());
            for e in &facts.unsupported {
                let key = e
                    .kind
                    .map_or("over 128".to_owned(), |k| format!("type {k}"));
                *t.unsupported.entry(key).or_default() += e.count;
            }
            for (kind, what, n) in &facts.not_drawn_yet {
                *t.later.entry(format!("{what:?} type {kind}")).or_default() += n;
            }
            for e in &facts.unkeyed {
                *t.unkeyed.entry(e.kind.name()).or_default() += e.count;
            }
            for x in drawn.drawings.iter().flat_map(|d| &d.texts) {
                let kind = match drawn.fonts.get(x.font).map(|f| f.key) {
                    Some(FontKey::Embedded(_)) => "embedded",
                    Some(FontKey::Named(_)) => "named",
                    Some(FontKey::Blank(_)) => "blank",
                    None => "no font",
                };
                let e = t.runs_by_font.entry(kind).or_default();
                e.0 += 1;
                e.1 += x.glyphs.len() as u64;
            }
            let texts = drawn.drawings.iter().flat_map(|d| &d.texts);
            let (runs, glyphs) =
                texts.fold((0u64, 0u64), |(r, g), x| (r + 1, g + x.glyphs.len() as u64));
            t.texts += runs;
            t.glyphs += glyphs;
            t.pages_with_text += u64::from(runs > 0);
            t.missing_glyphs += facts.text.missing_glyphs;
            t.no_unicode += facts.text.no_unicode;
            t.no_advances += facts.text.no_advances;
            for f in &facts.text.fonts {
                *t.fonts_found.entry(format!("{:?}", f.found)).or_default() += 1;
            }
            t.fonts_cut += u64::from(facts.text.fonts_cut);
        }
        let Some(w) = writer.take() else { continue };
        match w.add_vector_page(drawn, strip.emf()) {
            Ok((w, left_out)) => {
                // A record the writer left out (once a record) is unsupported with its
                // box, not drawn: one outcome a record (spec 0001 §5). The builder counted it drawn.
                let mut t = total.lock().unwrap();
                for picture in &left_out {
                    let key = format!("type {} left out by the writer", picture.record);
                    *t.unsupported.entry(key).or_default() += 1;
                }
                t.drawn = t.drawn.saturating_sub(left_out.len() as u64);
                writer = Some(w);
                pages += 1;
            }
            Err(e) => {
                *total
                    .lock()
                    .unwrap()
                    .writer_errors
                    .entry(format!("{e:?}"))
                    .or_default() += 1;
            }
        }
    }
    {
        // The faces the file asked for, by outcome: counts of reasons, never a name.
        let mut t = total.lock().unwrap();
        // The file's `font_search`, read once at its end (spec 0001 §5: it is the file's).
        if let Some(s) = faces.font_search() {
            t.searches += 1;
            t.search_files += s.files;
            t.searches_cut += u64::from(s.cut);
        }
        t.fonts_unopened +=
            u64::from(tag.is_some() && faces.unread().is_some_and(|m| m != Missing::NoStream));
        t.faces_loaded += faces.loaded_count() as u64;
        for why in faces.absent() {
            match why {
                Absent::Missing(Missing::NotThere | Missing::NoStream) => t.faces_not_there += 1,
                other => *t.faces_broken.entry(format!("{other:?}")).or_default() += 1,
            }
        }
    }
    let Some(writer) = writer.filter(|_| pages > 0) else {
        return;
    };
    match writer.finish() {
        Ok(pdf) => {
            let size = pdf.len() as u64;
            let read = Pdf::parse(pdf);
            assert_eq!(read.pages().len(), pages, "pages read back");
            let mut t = total.lock().unwrap();
            t.files += 1;
            t.pdf_bytes += size;
            t.largest_pdf = t.largest_pdf.max(size);
        }
        Err(e) => {
            *total
                .lock()
                .unwrap()
                .writer_errors
                .entry(format!("finish {e:?}"))
                .or_default() += 1;
        }
    }
}

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn every_vector_page_is_drawn_and_written() {
    // A run with no media is a failure, not a pass: an unset or empty variable must be seen.
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let env = |n: &str, d: usize| {
        std::env::var(n)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (shard, shards) = (env("MDI_SHARD", 0), env("MDI_SHARDS", 1).max(1));
    let threads = env("MDI_THREADS", 4).max(1);
    let search = env("MDI_FONT_SEARCH", 0) == 1;
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    all.retain(|p| is_mdi(p));
    let mine: Vec<PathBuf> = all.into_iter().skip(shard).step_by(shards).collect();
    assert!(!mine.is_empty(), "no MDI file in this run");

    let (start, next, total) = (
        Instant::now(),
        AtomicUsize::new(0),
        Mutex::new(Total::default()),
    );
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(path) = mine.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let Ok(bytes) = fs::read(path) else {
                        total.lock().unwrap().not_read += 1;
                        continue;
                    };
                    one(&bytes, &total, search);
                }
            });
        }
    });
    let t = total.into_inner().unwrap();
    println!(
        "shard {shard}/{shards}, font search {}: files with vector pages {}, vector pages {}, in {:.0?}",
        if search { "on" } else { "off" },
        t.files,
        t.pages,
        start.elapsed()
    );
    println!(
        "records {}, drawn {}, empty {}, outside the page {}, state {}, in a path {}, device mismatch pages {}",
        t.records, t.drawn, t.empty, t.outside_page, t.state, t.in_path, t.device_mismatch
    );
    println!(
        "pages whose records_claimed is the walk + 2 {}, otherwise differs {}, pages whose outcomes do not sum to their records {}",
        t.claimed_two_more, t.claimed_differs, t.outcomes_differ
    );
    println!("unsupported by type {:?}", t.unsupported);
    println!("later by kind {:?}", t.later);
    println!("unkeyed by tag {:?}", t.unkeyed);
    println!(
        "DELETEOBJECT {}, of a selected pen or brush {} on {} pages; records drawn after with the stock one {} on {} pages",
        t.deletes,
        t.selected_deletes,
        t.pages_selected_deleted,
        t.drawn_after_delete,
        t.pages_drawn_after_delete
    );
    println!(
        "MDI files with tag 37680 {} (any page kind), unreadable {}; texts drawn {} ({} glyphs) on {} pages; missing glyphs {}, no unicode {}, text records without advances {}",
        t.files_with_fonts,
        t.fonts_unreadable,
        t.texts,
        t.glyphs,
        t.pages_with_text,
        t.missing_glyphs,
        t.no_unicode,
        t.no_advances
    );
    println!(
        "fonts streams not opened {}; faces loaded {}, not in the file {}, missing or refused {:?}",
        t.fonts_unopened, t.faces_loaded, t.faces_not_there, t.faces_broken
    );
    println!(
        "pages' fonts entries by where found {:?}, pages cut at 256 {}; font_search: files {}, font files opened {}, cut {}",
        t.fonts_found, t.fonts_cut, t.searches, t.search_files, t.searches_cut
    );
    println!("text runs and glyphs by font {:?}", t.runs_by_font);
    println!("PDF bytes {}, largest {}", t.pdf_bytes, t.largest_pdf);
    println!(
        "refusals {:?}, writer errors {:?}, files not read {}",
        t.refusals, t.writer_errors, t.not_read
    );
    assert!(t.refusals.is_empty(), "refusals {:?}", t.refusals);
    assert!(
        t.writer_errors.is_empty(),
        "writer errors {:?}",
        t.writer_errors
    );
    assert_eq!(t.not_read, 0, "files not read");
    assert!(t.unsupported.is_empty(), "unsupported {:?}", t.unsupported);
    // Nothing waits: every picture, pattern and text, whatever its font, is drawn.
    assert!(t.later.is_empty(), "later {:?}", t.later);
    assert_eq!(
        t.claimed_differs, 0,
        "pages whose records_claimed is neither the walk nor the walk + 2"
    );
    assert_eq!(
        t.outcomes_differ, 0,
        "pages whose outcomes do not sum to their records"
    );
    // Text (spec 0001 §10.1, "Embedded fonts": 797 of 797 fonts pass and are drawn). Each file's
    // fonts open and every face it asks for of its own is loaded, whether or not the machine's
    // fonts are searched (the document's own face comes first).
    assert_eq!(t.fonts_unopened, 0, "fonts streams not opened");
    assert!(
        t.faces_broken.is_empty(),
        "faces missing or refused {:?}",
        t.faces_broken
    );
    assert!(
        t.faces_loaded == 0 || t.texts > 0,
        "faces loaded {} but no text drawn",
        t.faces_loaded
    );
    if search {
        // What the machine's fonts give differs between machines: nothing more is asserted.
        return;
    }
    // Without the search every named font is a bundled substitute or a symbol line: the same on
    // every machine.
    assert_eq!(t.searches, 0, "files with a font search");
    assert!(
        !t.fonts_found.contains_key("System") && !t.fonts_found.contains_key("FontDir"),
        "fonts found on the machine without a search {:?}",
        t.fonts_found
    );
    if shards == 1 {
        // The whole share, as measured (counts only). Missing glyphs: 297 of glyph indices in a
        // face the document lacks (each the missing glyph, U+FFFD, counted in no_unicode too) and
        // 31 symbol codes (24 Symbol and 2 Wingdings whose row's character Liberation lacks, 5
        // Marlett codes with no row: these 5 also no_unicode, U+F000 + the low byte). Without
        // advances: the 17 390 EMR_SMALLTEXTOUT records, which have no Dx (every EXTTEXTOUTW has).
        assert_eq!(
            (t.missing_glyphs, t.no_unicode, t.no_advances),
            (328, 302, 17_390),
            "missing glyphs, no unicode, text records without advances"
        );
        // 196 834 before named fonts were drawn, plus 51 346 of the 51 544 texts that waited (the
        // other 196 are outside the page, 2 empty).
        assert_eq!(t.drawn, 248_180, "records drawn");
        // 717 pages of embedded text and 517 of named text only (the share's 462, MDI-FORMAT
        // §3.5, and 55 of the other local files); no page has both.
        assert_eq!(t.pages_with_text, 1234, "pages with text drawn");
        assert_eq!(
            (t.texts, t.glyphs),
            (104_868, 1_979_811),
            "texts and glyphs"
        );
        // The embedded runs are as they were before named fonts were drawn. The 51 346 named
        // texts make 51 368 runs: a run ends where the font changes, and a missing glyph is in
        // the blank font (spec 0001 §3d), so a box among letters splits its text; a Tahoma
        // glyph-index or Marlett text is blank runs only, a text of 0 units its box only.
        assert_eq!(
            t.runs_by_font.get("embedded"),
            Some(&(53_500, 1_259_266)),
            "embedded runs and glyphs"
        );
        assert_eq!(
            (t.runs_by_font.get("named"), t.runs_by_font.get("blank")),
            (Some(&(51_332, 720_217)), Some(&(36, 328))),
            "named and blank runs and glyphs"
        );
        assert_eq!(
            (t.faces_loaded, t.faces_not_there),
            (194, 314),
            "faces loaded, faces not in the file"
        );
        // The unkeyed kinds of the named fonts (spec 0001 §3a's table), a count of text records,
        // measured against a second walk of each page that follows SETTEXTALIGN, the selected
        // LOGFONT and SAVEDC/RESTOREDC (2026-12-03). The 51 658 text records of the pages without
        // an embedded face are 51 346 drawn, 196 outside the page and 2 empty, each in one class
        // (51 346 + 196 + 2). Of the 51 346 drawn, 114 are EMR_SMALLTEXTOUT of no character,
        // drawn as their box only: they have no glyph to place. The 196 outside and the 2 empty
        // all have characters, and the 2 empty are not top-aligned.
        let unkeyed = |k: &str| t.unkeyed.get(k).copied().unwrap_or(0);
        // align-top: 36 105 of them are top-aligned (GDI's default; every embedded text is
        // baseline-aligned, so none of the 53 500 embedded runs counts), less the 196 outside the
        // page (the 2 empty are not top-aligned) and the 114 SMALLTEXTOUT of no character, all
        // of them top-aligned.
        assert_eq!(unkeyed("align-top"), 35_795, "align-top");
        // no-advances: the SMALLTEXTOUT with characters in a face whose widths are not equal to
        // its substitute's: 6527 in other text names and Marlett's 5; the other 10 858 of the
        // 17 390 without Dx are in Arial, Times New Roman or Courier New (equal widths). Every
        // SMALLTEXTOUT in the stock font has no character.
        assert_eq!(unkeyed("no-advances"), 6_532, "no-advances");
        // symbol: the texts of Wingdings, Symbol and Marlett (charset 2): the share's 341 (§3a's
        // name count, 62 pages) and 136 of three other folders; every one placed.
        assert_eq!(unkeyed("symbol"), 477, "symbol");
        // font-style: no named face asks for underline, strike-out or a leading `@`, and the
        // bundled substitutes have every weight and slant asked. embedded-font-missing: every
        // embedded face loads, and no named LOGFONT asks for an embedded font (clip precision 128,
        // share 0 pages, §3a).
        assert_eq!(
            (unkeyed("font-style"), unkeyed("embedded-font-missing")),
            (0, 0),
            "font-style, embedded-font-missing"
        );
        // The pages' fonts entries: the embedded faces of the 717 pages of embedded text as
        // before; 1564 substitutes, 1472 for text names and 92 for symbol fonts with a code from
        // Liberation Sans; 4 none, a symbol font none of whose codes a substitute drew (Marlett's
        // page, and 3 pages whose Symbol or Wingdings codes are only codes Liberation lacks).
        let found = |k: &str| t.fonts_found.get(k).copied().unwrap_or(0);
        assert_eq!(
            (
                found("Embedded"),
                found("Substitute"),
                found("None"),
                t.fonts_found.len()
            ),
            (4953, 1564, 4, 3),
            "fonts entries: embedded, substitute, none, kinds"
        );
    }
}

/// ALPHABLEND records of the real files by BLENDFUNCTION (op, flags, source constant alpha,
/// alpha format), bits a pixel and compression (spec 0001 §3a "Alpha"): counts only.
#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn alphablend_counts() {
    let root = std::env::var_os("MDI_TEST_MEDIA")
        .filter(|v| !v.is_empty())
        .expect("MDI_TEST_MEDIA is not set: this test needs the real files");
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.retain(|p| is_mdi(p));
    let mut counts: BTreeMap<([u8; 4], u16, u32), u64> = BTreeMap::new();
    let mut pages = 0u64;
    let mut reader = Reader::new();
    for path in &all {
        let Ok(bytes) = fs::read(path) else { continue };
        let Ok(doc) = Document::parse(&bytes) else {
            continue;
        };
        for page in doc.pages.iter().filter(|p| p.kind == PageKind::Vector) {
            let Ok(strip) = reader.inflate(page) else {
                continue;
            };
            let mut on_page = false;
            let mut walker = Reader::new();
            let Ok(mut records) = walker.records(strip.emf()) else {
                continue;
            };
            while let Ok(Some(r)) = records.next_record() {
                if let Record::AlphaBlend(b) = r {
                    let (bpp, compression) = b
                        .dib
                        .map_or((0, u32::MAX), |d| (d.bit_count, d.compression));
                    *counts
                        .entry((b.rop.to_le_bytes(), bpp, compression))
                        .or_default() += 1;
                    on_page = true;
                }
            }
            pages += u64::from(on_page);
        }
    }
    println!("files {}, pages with ALPHABLEND {pages}", all.len());
    for ((f, bpp, compression), n) in &counts {
        println!(
            "op {} flags {} constant alpha {} format {} bpp {bpp} compression {compression}: {n}",
            f[0], f[1], f[2], f[3]
        );
    }
}

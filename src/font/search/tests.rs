//! The search on made-up font files in temporary directories: every byte invented.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering as Atomic};

use super::index::{CANDIDATE_BYTES, Index, NAME_ENTRY_BYTES, PATH_BYTES};
use super::walk::{Flow, Walker, is_font_name};
use super::*;
use crate::enc::Rng;
use crate::enc::font::{symbol_cmap, with_table};
use crate::font::blank::font_of;
use crate::font::face::tests::{table, utf16};
use crate::font::{Faces, NotFound, face_font};

/// A directory of the test's own, removed with everything in it when dropped.
struct Tmp(PathBuf);

impl Tmp {
    fn new() -> Tmp {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Atomic::Relaxed);
        let dir = std::env::temp_dir().join(format!("mdi-search-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Tmp(dir)
    }

    fn at(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.at(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.at(rel);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A face of 8 empty glyphs named `family` (ID 1) and `full` (ID 4), of the classes and
/// fsSelection given.
fn font(family: &str, full: &str, weight: u16, width: u16, sel: u16) -> Vec<u8> {
    named(&[(1, family), (4, full)], weight, width, sel)
}

/// A face of 8 empty glyphs named by `rows` of (name ID, text), platform 3 encoding 1, of the
/// classes and fsSelection given.
fn named(rows: &[(u16, &str)], weight: u16, width: u16, sel: u16) -> Vec<u8> {
    let base = font_of(1, 8, symbol_cmap(&[(0xF041, 1)])).unwrap();
    let rows: Vec<(u16, u16, u16, Vec<u8>)> = rows
        .iter()
        .map(|(id, text)| (3, 1, *id, utf16(text)))
        .collect();
    let names = table(&rows);
    let mut os2 = vec![0u8; 78];
    os2[4..6].copy_from_slice(&weight.to_be_bytes());
    os2[6..8].copy_from_slice(&width.to_be_bytes());
    os2[62..64].copy_from_slice(&sel.to_be_bytes());
    with_table(&with_table(&base, b"name", &names), b"OS/2", &os2)
}

/// A plain face of weight 400 and width 5.
fn plain(family: &str, full: &str) -> Vec<u8> {
    font(family, full, 400, 5, 0)
}

/// A face named by 4096 ID 1 records (§8: the most read of a face), each a CJK character of its
/// own: 57 350 bytes of `name`.
fn many_names() -> Vec<u8> {
    let texts: Vec<String> = (0..4096u32)
        .map(|i| char::from_u32(0x4E00 + i).unwrap().to_string())
        .collect();
    let rows: Vec<(u16, &str)> = texts.iter().map(|t| (1, t.as_str())).collect();
    named(&rows, 400, 5, 0)
}

/// The face with its `OS/2` fsType set to restricted (3d refuses it).
fn restricted(family: &str, full: &str) -> Vec<u8> {
    let f = plain(family, full);
    let at = entry(&f, b"OS/2").unwrap();
    let off = be32(&f, at + 8) as usize;
    let mut f = f;
    f[off + 8..off + 10].copy_from_slice(&2u16.to_be_bytes());
    f
}

fn be32(d: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(d[at..at + 4].try_into().unwrap())
}

fn be16(d: &[u8], at: usize) -> u16 {
    u16::from_be_bytes(d[at..at + 2].try_into().unwrap())
}

/// Where table `tag`'s directory entry of a plain font is.
fn entry(font: &[u8], tag: &[u8; 4]) -> Option<usize> {
    (0..usize::from(be16(font, 4)))
        .map(|i| 12 + 16 * i)
        .find(|&at| &font[at..at + 4] == tag)
}

/// A collection of `faces`, each laid after the header with its offsets moved.
fn collection(faces: &[Vec<u8>]) -> Vec<u8> {
    let n = faces.len();
    let mut out = b"ttcf".to_vec();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend((n as u32).to_be_bytes());
    let mut at = 12 + 4 * n;
    let mut body = Vec::new();
    for face in faces {
        out.extend((at as u32).to_be_bytes());
        body.extend(moved(face, at));
        at += face.len();
    }
    out.extend(body);
    out
}

/// A collection of `n` faces that all start at the one font `face`.
fn same_faces(face: &[u8], n: usize) -> Vec<u8> {
    let mut out = b"ttcf".to_vec();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend((n as u32).to_be_bytes());
    let at = 12 + 4 * n;
    for _ in 0..n {
        out.extend((at as u32).to_be_bytes());
    }
    out.extend(moved(face, at));
    out
}

/// `face` with its tables' offsets moved by `by`.
fn moved(face: &[u8], by: usize) -> Vec<u8> {
    let mut f = face.to_vec();
    for i in 0..usize::from(be16(face, 4)) {
        let e = 12 + 16 * i + 8;
        let off = be32(face, e) + by as u32;
        f[e..e + 4].copy_from_slice(&off.to_be_bytes());
    }
    f
}

/// One file's conversion as the search is used: a search moved into the file's faces, which own
/// the file's budget.
struct Run {
    faces: Faces,
}

impl Run {
    fn new(system: &[PathBuf], font_dirs: &[PathBuf], limits: Limits) -> Run {
        let dirs = Dirs {
            system: system.to_vec(),
            font_dirs: font_dirs.to_vec(),
        };
        Run {
            faces: Faces::default().searching(Search::new(dirs, limits)),
        }
    }

    /// The file's embedded faces `fonts` (name, font file) and a search of `dir`.
    fn with_embedded(dir: &Path, fonts: Vec<(Vec<u16>, Vec<u8>)>) -> Run {
        let dirs = Dirs {
            system: vec![dir.to_path_buf()],
            font_dirs: Vec::new(),
        };
        Run {
            faces: Faces::of_fonts(fonts).searching(Search::new(dirs, Limits::default())),
        }
    }

    fn search(&self) -> &Search {
        self.faces.search().unwrap()
    }

    fn budget(&mut self) -> &mut Budget {
        self.faces.budget_mut()
    }

    fn of(dir: &Path) -> Run {
        Run::limited(dir, Limits::default())
    }

    fn limited(dir: &Path, limits: Limits) -> Run {
        Run::new(&[dir.to_path_buf()], &[], limits)
    }

    fn find(&mut self, name: &str, bold: bool, italic: bool) -> Option<Found> {
        let q = Query {
            name: name.to_owned(),
            bold,
            italic,
        };
        self.faces.find(&q)
    }

    /// The full name of the font found.
    fn full(&mut self, name: &str, bold: bool, italic: bool) -> Option<String> {
        self.find(name, bold, italic).and_then(|f| f.full_name)
    }
}

/// The font files the walk meets under `root`, relative to it.
fn walked(root: &Path, limits: &Limits) -> (Vec<String>, bool) {
    let mut seen = Vec::new();
    let mut walker = Walker::new(limits);
    walker.root(root, &mut |p| {
        seen.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned());
        Flow::Go
    });
    (seen, walker.cut())
}

#[test]
fn the_limits_are_those_of_section_8() {
    let l = Limits::default();
    assert_eq!((l.depth, l.font_dirs), (8, 64));
    assert_eq!((l.entries, l.files), (100_000, 20_000));
    assert_eq!((l.read, l.names), (1 << 30, 64 << 20));
    assert_eq!((l.name_chars, l.queries), (128, 4096));
    assert_eq!((l.candidates, l.held), (4 << 30, 192 << 20));
    assert_eq!(Origin::File.max_table_bytes(), 64 << 20);
}

#[test]
fn the_platform_directories_come_before_the_font_dirs() {
    let d = Dirs::platform(vec![PathBuf::from("/x")]);
    assert_eq!(d.font_dirs, vec![PathBuf::from("/x")]);
    let first = if cfg!(target_os = "macos") {
        "/System/Library/Fonts"
    } else if cfg!(target_os = "windows") {
        "Fonts"
    } else {
        "/usr/share/fonts"
    };
    assert!(d.system.first().unwrap().ends_with(first));
    assert!((1..=4).contains(&d.system.len()));
}

/// The system's font directories of `platform` with the environment `env`, as strings.
fn dirs_of(platform: Platform, env: &[(&str, &str)]) -> Vec<String> {
    let var = |name: &str| {
        env.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| std::ffi::OsString::from(v))
    };
    system_dirs(platform, var)
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn windows_searches_its_fonts_and_the_users_from_the_environment() {
    let all = [
        ("WINDIR", r"D:\Win"),
        ("SystemRoot", r"E:\Sys"),
        ("LOCALAPPDATA", r"C:\Users\u\AppData\Local\"),
        ("HOME", "/home/u"),
    ];
    assert_eq!(
        dirs_of(Platform::Windows, &all),
        [
            r"D:\Win\Fonts",
            r"C:\Users\u\AppData\Local\Microsoft\Windows\Fonts"
        ]
    );
    // WINDIR not absolute: SystemRoot. Neither: C:\Windows. LOCALAPPDATA not absolute: left out.
    let relative = [
        ("WINDIR", r"Win"),
        ("SystemRoot", "E:/Sys"),
        ("LOCALAPPDATA", r"C:Local"),
    ];
    assert_eq!(dirs_of(Platform::Windows, &relative), [r"E:/Sys\Fonts"]);
    let bare = [
        ("WINDIR", r"\Windows"),
        ("LOCALAPPDATA", r"\\server\share\l"),
    ];
    assert_eq!(
        dirs_of(Platform::Windows, &bare),
        [
            r"C:\Windows\Fonts",
            r"\\server\share\l\Microsoft\Windows\Fonts"
        ]
    );
    assert_eq!(dirs_of(Platform::Windows, &[]), [r"C:\Windows\Fonts"]);
    for not in ["", "C:", r"\\", r"\\\x", "1:\\x", "/x"] {
        assert!(!super::windows_absolute(std::ffi::OsStr::new(not)), "{not}");
    }
    for yes in [r"c:\", "Z:/x", r"\\?\C:\x", "//server/share"] {
        assert!(super::windows_absolute(std::ffi::OsStr::new(yes)), "{yes}");
    }
}

#[test]
fn macos_and_unix_search_their_fonts_and_home_when_it_is_absolute() {
    assert_eq!(
        dirs_of(
            Platform::MacOs,
            &[("HOME", "/Users/u"), ("WINDIR", r"C:\W")]
        ),
        [
            "/System/Library/Fonts",
            "/Library/Fonts",
            "/Users/u/Library/Fonts"
        ]
    );
    assert_eq!(
        dirs_of(Platform::Unix, &[("HOME", "/home/u/")]),
        [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/home/u/.local/share/fonts",
            "/home/u/.fonts"
        ]
    );
    assert_eq!(
        dirs_of(Platform::Unix, &[("HOME", "home/u")]),
        ["/usr/share/fonts", "/usr/local/share/fonts"]
    );
    assert_eq!(dirs_of(Platform::MacOs, &[]).len(), 2);
}

#[test]
fn only_ttf_otf_ttc_otc_in_any_case_are_font_names() {
    for yes in ["a.ttf", "a.OTF", "a.TtC", "a.otc", "..ttf"] {
        assert!(is_font_name(yes.as_bytes()), "{yes}");
    }
    for no in [".ttf", "a.ttf2", "a.dfont", "attf", "a.tt", "", "a.ttf "] {
        assert!(!is_font_name(no.as_bytes()), "{no}");
    }
}

#[test]
fn entries_are_walked_in_byte_order_directories_depth_first() {
    let t = Tmp::new();
    for f in [
        "z.TTF",
        "a/b.ttf",
        "a.otf",
        "c.otc",
        "x.txt",
        "B.ttf",
        "a/a/c.ttc",
    ] {
        t.write(f, b"x");
    }
    t.dir("empty.ttf");
    let (seen, cut) = walked(&t.0, &Limits::default());
    assert_eq!(
        seen,
        ["B.ttf", "a/a/c.ttc", "a/b.ttf", "a.otf", "c.otc", "z.TTF"]
    );
    assert!(!cut);
}

#[test]
fn a_directory_8_deep_is_walked_and_9_deep_is_cut() {
    let t = Tmp::new();
    t.write("1/2/3/4/5/6/7/8/f.ttf", b"x");
    let (seen, cut) = walked(&t.0, &Limits::default());
    assert_eq!(seen, ["1/2/3/4/5/6/7/8/f.ttf"]);
    assert!(!cut);
    t.write("1/2/3/4/5/6/7/8/9/g.ttf", b"x");
    t.write("1/z.ttf", b"x");
    let (seen, cut) = walked(&t.0, &Limits::default());
    assert_eq!(seen, ["1/2/3/4/5/6/7/8/f.ttf", "1/z.ttf"]);
    assert!(cut);
}

#[cfg(unix)]
#[test]
fn a_link_to_a_directory_is_not_followed_and_a_link_to_a_file_is() {
    use std::os::unix::fs::symlink;
    let t = Tmp::new();
    let real = t.write("real/inside.ttf", b"x");
    let root = t.dir("root");
    symlink(t.at("real"), root.join("dir")).unwrap();
    symlink(t.at("real"), root.join("dir.ttf")).unwrap();
    symlink(&real, root.join("file.ttf")).unwrap();
    symlink(t.at("nowhere"), root.join("dangling.ttf")).unwrap();
    let (seen, cut) = walked(&root, &Limits::default());
    assert_eq!(seen, ["file.ttf"]);
    assert!(!cut);
    // A root given as a link is opened.
    let (seen, _) = walked(&root.join("dir"), &Limits::default());
    assert_eq!(seen, ["inside.ttf"]);
}

#[test]
fn at_the_entries_cap_all_are_walked_and_one_past_the_search_stops() {
    let t = Tmp::new();
    for f in ["a.ttf", "b.ttf", "d/c.ttf", "d/e.ttf"] {
        t.write(f, b"x");
    }
    // 3 entries at the top (a, b, d) and 2 in d.
    let limits = Limits {
        entries: 5,
        ..Limits::default()
    };
    assert_eq!(walked(&t.0, &limits).0.len(), 4);
    assert!(!walked(&t.0, &limits).1);
    let limits = Limits {
        entries: 4,
        ..Limits::default()
    };
    let (seen, cut) = walked(&t.0, &limits);
    assert_eq!(seen, ["a.ttf", "b.ttf"]);
    assert!(cut);
}

#[test]
fn the_search_runs_on_the_first_question_and_finds_by_any_name() {
    let t = Tmp::new();
    t.write("f.ttf", &plain("Made Sans", "Made Sans Regular"));
    let mut run = Run::of(&t.0);
    assert_eq!(run.search().stats(), None);
    let found = run.find("  MADE sans ", false, false).unwrap();
    assert_eq!(found.full_name.as_deref(), Some("Made Sans Regular"));
    assert!(!found.style_differs);
    assert_eq!(found.found_in, FoundIn::System);
    assert!(found.font.glyphs() >= 2);
    assert_eq!(
        run.search().stats(),
        Some(Stats {
            files: 1,
            cut: false
        })
    );
    assert!(run.find("made sans regular", false, false).is_some());
    assert!(run.find("made", false, false).is_none());
    assert!(run.find("", false, false).is_none());
    assert_eq!(run.search().faces(), 1);
}

#[test]
fn each_question_and_each_face_is_tried_once() {
    let t = Tmp::new();
    t.write("f.ttf", &plain("Made", "Made Full"));
    let mut run = Run::of(&t.0);
    assert!(run.find("made", false, false).is_some());
    assert!(run.find("Made", false, false).is_some());
    assert!(run.find("made full", false, false).is_some());
    assert!(run.find("made", true, false).unwrap().style_differs);
    assert_eq!(run.faces.budget().proofs(), 1);
    let read = run.search().read;
    assert!(run.find("made full", true, true).is_some());
    assert_eq!(run.search().read, read);
}

#[test]
fn at_the_questions_cap_each_is_answered_and_one_past_is_not() {
    let t = Tmp::new();
    t.write("f.ttf", &plain("Made", "Made Full"));
    let limits = Limits {
        queries: 2,
        ..Limits::default()
    };
    let mut run = Run::limited(&t.0, limits);
    assert!(run.find("made", false, false).is_some());
    assert!(run.find("none", false, false).is_none());
    assert!(!run.search().stats().unwrap().cut);
    assert!(run.find("made", true, false).is_none());
    assert!(run.search().stats().unwrap().cut);
    // Asked before, still answered.
    assert!(run.find("made", false, false).is_some());
}

#[test]
fn at_the_files_cap_all_are_read_and_one_past_the_search_stops() {
    let t = Tmp::new();
    t.write("a.ttf", &plain("A", "A1"));
    t.write("b.ttf", &plain("B", "B1"));
    t.write("c.ttf", &plain("C", "C1"));
    for (files, found_c, cut) in [(3, true, false), (2, false, true)] {
        let limits = Limits {
            files,
            ..Limits::default()
        };
        let mut run = Run::limited(&t.0, limits);
        assert_eq!(run.find("c", false, false).is_some(), found_c);
        assert!(run.find("b", false, false).is_some());
        assert_eq!(run.search().stats(), Some(Stats { files, cut }));
    }
}

/// The index of `dir` under `limits`.
fn index(dir: &Path, limits: &Limits) -> Index {
    Index::build(&[(dir.to_path_buf(), 0)], limits)
}

#[test]
fn at_the_read_cap_all_is_indexed_and_one_byte_past_the_search_stops() {
    let t = Tmp::new();
    t.write("a.ttf", &plain("A", "A1"));
    t.write("b.ttc", &collection(&[plain("B", "B1"), plain("C", "C1")]));
    let all = index(&t.0, &Limits::default());
    assert_eq!(all.candidates.len(), 3);
    let at = Limits {
        read: all.read,
        ..Limits::default()
    };
    let i = index(&t.0, &at);
    assert_eq!((i.candidates.len(), i.cut), (3, false));
    let past = Limits {
        read: all.read - 1,
        ..Limits::default()
    };
    let i = index(&t.0, &past);
    assert_eq!((i.candidates.len(), i.cut), (2, true));
}

#[test]
fn at_the_names_cap_all_are_kept_and_one_byte_past_the_search_stops() {
    let t = Tmp::new();
    t.write("a.ttf", &plain("A", "A1"));
    t.write("b.ttf", &plain("B", "B1"));
    let all = index(&t.0, &Limits::default());
    // Each name ("a", "a1", "b", "b1") its entry and bytes, each face its candidate, each file its
    // path and bytes.
    let path_bytes: u64 = all.paths.iter().map(|p| p.as_os_str().len() as u64).sum();
    assert_eq!(
        all.kept,
        4 * NAME_ENTRY_BYTES + (1 + 2 + 1 + 2) + 2 * CANDIDATE_BYTES + 2 * PATH_BYTES + path_bytes
    );
    let at = Limits {
        names: all.kept,
        ..Limits::default()
    };
    let i = index(&t.0, &at);
    assert_eq!((i.candidates.len(), i.cut), (2, false));
    let past = Limits {
        names: all.kept - 1,
        ..Limits::default()
    };
    let i = index(&t.0, &past);
    assert_eq!((i.candidates.len(), i.cut, i.files), (1, true, 2));
}

#[test]
fn a_collection_of_256_faces_of_4096_names_each_is_indexed_whole() {
    // Review finding 3: the names of a face are deduplicated in a set, so this runs in bounded
    // work; the counts say every name of every face was kept.
    let t = Tmp::new();
    t.write("a.ttc", &same_faces(&many_names(), 256));
    let limits = Limits {
        names: u64::MAX,
        ..Limits::default()
    };
    let i = index(&t.0, &limits);
    assert_eq!((i.candidates.len(), i.cut), (256, false));
    assert_eq!(i.names.len(), 4096);
    assert!(i.names.values().all(|named| named.len() == 256));
}

#[test]
fn names_shared_by_256_faces_are_charged_by_what_the_map_holds() {
    // Review finding 2: 3 bytes a name, but 1 048 576 (name, face) entries in the map. Charged
    // 256 bytes an entry and its name's, the 64 MiB stop the walk part way.
    let t = Tmp::new();
    let path = t.write("a.ttc", &same_faces(&many_names(), 256));
    t.write("b.ttf", &plain("After", "After 1"));
    let i = index(&t.0, &Limits::default());
    assert!(i.cut);
    let faces = i.candidates.len() as u64;
    // Literals, not the constants: 80 a face, 4096 names of 256 and 3 bytes; 48 and the path's.
    let per_face = 80 + 4096 * (256 + 3);
    assert_eq!(per_face, 1_060_944);
    let path = 48 + path.as_os_str().len() as u64;
    assert_eq!(faces, (64 * MIB - path) / per_face);
    // Spec 0001 §8's number.
    assert_eq!(faces, 63);
    assert_eq!(i.kept, 63 * 1_060_944 + path);
    assert!(i.kept <= 64 * MIB);
    // What the map holds is under what was charged: each entry's pair and each key's bytes.
    let entries: u64 = i.names.values().map(|named| named.len() as u64).sum();
    assert_eq!(entries, 4096 * faces);
    assert!(entries * 16 + 4096 * 3 < i.kept);
    // The walk stopped: the file after it is not opened.
    assert_eq!(i.files, 1);
}

#[test]
fn a_name_of_128_characters_is_kept_and_one_of_129_is_not() {
    let t = Tmp::new();
    let long = "x".repeat(128);
    let longer = "y".repeat(129);
    t.write("a.ttf", &plain(&long, &"z".repeat(140)));
    t.write("b.ttf", &plain(&longer, "B"));
    let mut run = Run::of(&t.0);
    let found = run.find(&long, false, false).unwrap();
    assert_eq!(found.full_name.unwrap().chars().count(), 128);
    assert!(run.find(&longer, false, false).is_none());
    assert!(run.find("B", false, false).is_some());
    assert!(!run.search().stats().unwrap().cut);
}

#[test]
fn at_64_font_dirs_all_are_searched_and_one_past_is_left_out() {
    let t = Tmp::new();
    let dirs: Vec<PathBuf> = (0..65).map(|i| t.dir(&format!("d{i}"))).collect();
    t.write("d63/a.ttf", &plain("A", "A1"));
    t.write("d64/b.ttf", &plain("B", "B1"));
    let mut run = Run::new(&[], &dirs[..64], Limits::default());
    assert_eq!(
        run.find("a", false, false).unwrap().found_in,
        FoundIn::FontDir
    );
    assert!(!run.search().stats().unwrap().cut);
    let mut run = Run::new(&[], &dirs, Limits::default());
    assert!(run.find("a", false, false).is_some());
    assert!(run.find("b", false, false).is_none());
    assert!(run.search().stats().unwrap().cut);
}

#[test]
fn at_the_candidates_cap_a_face_loads_and_one_byte_past_the_search_stops() {
    let t = Tmp::new();
    t.write("a.ttf", &plain("A", "A1"));
    let mut run = Run::of(&t.0);
    assert!(run.find("a", false, false).is_some());
    let read = run.search().read;
    assert!(read > 0);
    let at = Limits {
        candidates: read,
        ..Limits::default()
    };
    let mut run = Run::limited(&t.0, at);
    assert!(run.find("a", false, false).is_some());
    assert!(!run.search().stats().unwrap().cut);
    let past = Limits {
        candidates: read - 1,
        ..Limits::default()
    };
    let mut run = Run::limited(&t.0, past);
    assert!(run.find("a", false, false).is_none());
    assert!(run.search().stats().unwrap().cut);
}

#[test]
fn past_the_candidates_cap_no_later_face_loads_however_small() {
    // Review finding 7: a big face passes the 4 GiB (here lowered); a small one asked after it
    // would fit what is left, but §8 says "nor any after it".
    let t = Tmp::new();
    t.write(
        "b.ttf",
        &with_table(&plain("B", "B1"), b"fpgm", &[0; 10_000]),
    );
    t.write("s.ttf", &plain("S", "S1"));
    let mut run = Run::of(&t.0);
    assert!(run.find("s", false, false).is_some());
    let small = run.search().read;
    let limits = Limits {
        candidates: small + 5_000,
        ..Limits::default()
    };
    let mut run = Run::limited(&t.0, limits);
    assert!(run.find("b", false, false).is_none());
    assert!(run.search().stats().unwrap().cut);
    let read = run.search().read;
    assert!(read + small <= limits.candidates);
    assert!(run.find("s", false, false).is_none());
    assert_eq!(run.search().read, read);
    // Asked first, the small face loads: the cap is of the run, in the order asked.
    let mut run = Run::limited(&t.0, limits);
    assert!(run.find("s", false, false).is_some());
}

#[test]
fn at_the_held_cap_a_face_loads_and_one_byte_past_it_is_refused() {
    let t = Tmp::new();
    t.write("a.ttf", &plain("A", "A1"));
    let mut run = Run::of(&t.0);
    assert!(run.find("a", false, false).is_some());
    let held = run.search().held;
    let at = Limits {
        held,
        ..Limits::default()
    };
    let mut run = Run::limited(&t.0, at);
    assert!(run.find("a", false, false).is_some());
    let past = Limits {
        held: held - 1,
        ..Limits::default()
    };
    let mut run = Run::limited(&t.0, past);
    assert!(run.find("a", false, false).is_none());
    // Not a cut of the search: the next candidate would be tried.
    assert!(!run.search().stats().unwrap().cut);
}

/// Whether `f` returns within 10 seconds (else it is left blocked on its thread).
fn returns<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(10)).ok()
}

#[cfg(unix)]
#[test]
fn a_fifo_in_place_of_a_font_file_is_passed_over_without_waiting() {
    // Review finding 6: a path the walk saw as a file (or a link to one) may be a FIFO when it is
    // opened, at the index or at the load much later. An open for reading waits for a writer; it
    // must not, and the opened file must be a regular one.
    let t = Tmp::new();
    let fifo = t.at("x.ttf");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    let at = fifo.clone();
    assert_eq!(
        returns(move || index::Reader::open(&at).is_none()),
        Some(true)
    );
    let at = fifo.clone();
    let loaded = returns(move || {
        let mut spent = 0;
        matches!(
            load::face(&at, 0, &mut spent, u64::MAX),
            Err(Load::Refused(_))
        ) && spent == 0
    });
    assert_eq!(loaded, Some(true));
    // A link to it, which the walk follows to a file only, and the search as a whole.
    std::os::unix::fs::symlink(&fifo, t.at("y.ttf")).unwrap();
    t.write("z.ttf", &plain("Z", "Z 1"));
    let dir = t.0.clone();
    let found = returns(move || {
        let mut run = Run::of(&dir);
        run.find("z", false, false).is_some() && run.search().stats().unwrap().files == 1
    });
    assert_eq!(found, Some(true));
}

#[cfg(unix)]
#[test]
fn a_file_reached_twice_is_indexed_once_at_its_first_path() {
    // Review finding 9: a link (this Mac's /Library/Fonts holds one into /System/Library/Fonts)
    // or a hard link to a file already met is opened, counted, and passed over.
    let t = Tmp::new();
    let sys = t.dir("sys");
    let a = t.write("sys/a.ttf", &plain("Twice", "Twice 1"));
    let dir = t.dir("dir");
    std::os::unix::fs::symlink(&a, dir.join("link.ttf")).unwrap();
    fs::hard_link(&a, dir.join("hard.ttf")).unwrap();
    t.write("dir/other.ttf", &plain("Other", "Other 1"));
    let i = Index::build(&[(sys, 0), (dir, 1)], &Limits::default());
    assert_eq!((i.files, i.candidates.len(), i.paths.len()), (4, 2, 2));
    assert_eq!(i.names["twice"].len(), 1);
    assert_eq!(i.candidates[i.names["twice"][0].0].group, 0);
    assert!(i.paths[0].ends_with("sys/a.ttf"));
}

#[test]
fn tables_of_exactly_64_mib_pass_the_sum_and_one_byte_more_does_not() {
    // Review finding 5. The lengths point past the end of the file: at 64 MiB the sum is passed
    // and the read of the table fails (`Directory`); one byte more is refused by the sum
    // (`TooLarge`) before any table is read.
    let t = Tmp::new();
    let base = with_table(&plain("Sum", "Sum 1"), b"fpgm", &[0; 4]);
    let others: u64 = (0..usize::from(be16(&base, 4)))
        .map(|i| 12 + 16 * i)
        .filter(|&at| &base[at..at + 4] != b"fpgm")
        .filter(|&at| {
            crate::font::sfnt::LOOKED_AT
                .iter()
                .any(|l| l[..] == base[at..at + 4])
        })
        .map(|at| u64::from(be32(&base, at + 12)))
        .sum();
    let fpgm = entry(&base, b"fpgm").unwrap();
    for (extra, want) in [(0, NotFound::Directory), (1, NotFound::TooLarge)] {
        let mut f = base.clone();
        let len = (64 * MIB - others + extra) as u32;
        f[fpgm + 12..fpgm + 16].copy_from_slice(&len.to_be_bytes());
        let path = t.write(&format!("s{extra}.ttf"), &f);
        let mut spent = 0;
        assert!(
            matches!(
                load::face(&path, 0, &mut spent, u64::MAX),
                Err(Load::Refused(got)) if got == want
            ),
            "{extra}"
        );
        assert!(spent < 4096);
    }
}

#[test]
fn a_face_of_tables_over_64_mib_is_refused_unread_and_the_next_is_used() {
    let t = Tmp::new();
    let mut big = with_table(&plain("Big", "Big 1"), b"fpgm", &[0; 4]);
    let at = entry(&big, b"fpgm").unwrap();
    let end = big.len() as u32;
    big[at + 8..at + 12].copy_from_slice(&end.to_be_bytes());
    big[at + 12..at + 16].copy_from_slice(&(64u32 << 20).to_be_bytes());
    let path = t.write("a.ttf", &big);
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(u64::from(end) + (64 << 20)).unwrap();
    t.write("b.ttf", &plain("Big", "Big 2"));
    let mut spent = 0;
    assert!(matches!(
        load::face(&path, 0, &mut spent, u64::MAX),
        Err(Load::Refused(NotFound::TooLarge))
    ));
    assert!(spent < 4096);
    let mut run = Run::of(&t.0);
    assert_eq!(run.full("big", false, false).as_deref(), Some("Big 2"));
}

#[test]
fn a_collection_gives_one_candidate_a_face() {
    let t = Tmp::new();
    t.write(
        "c.ttc",
        &collection(&[
            font("Col", "Col Regular", 400, 5, 0),
            font("Col", "Col Bold", 700, 5, 0x20),
            font("Col", "Col Italic", 400, 5, 0x01),
        ]),
    );
    let mut run = Run::of(&t.0);
    assert_eq!(run.full("col", true, false).as_deref(), Some("Col Bold"));
    assert_eq!(
        run.full("col", false, false).as_deref(),
        Some("Col Regular")
    );
    let f = run.find("col", true, true).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("Col Italic"));
    assert!(f.style_differs);
    assert_eq!(run.search().faces(), 3);
    assert_eq!(run.search().stats().unwrap().files, 1);
}

#[test]
fn a_collection_of_256_faces_is_read_and_one_of_257_passed_over() {
    let t = Tmp::new();
    let face = plain("Many", "Many 1");
    t.write("a.ttc", &same_faces(&face, 256));
    let mut run = Run::of(&t.0);
    assert!(run.find("many", false, false).is_some());
    assert_eq!(run.search().faces(), 256);
    let t = Tmp::new();
    t.write("a.ttc", &same_faces(&face, 257));
    let mut run = Run::of(&t.0);
    assert!(run.find("many", false, false).is_none());
    assert_eq!(run.search().faces(), 0);
    assert_eq!(run.search().stats().unwrap().files, 1);
}

#[test]
fn a_damaged_file_is_passed_over_and_a_refused_face_gives_the_next() {
    let t = Tmp::new();
    let good = plain("Dam", "Dam Good");
    t.write("a.ttf", &[0x00, 0x01, 0x00]);
    t.write("b.ttf", &good[..good.len() / 2]);
    let mut otto = plain("Dam", "Dam Otto");
    otto[..4].copy_from_slice(b"OTTO");
    t.write("c.ttf", &otto);
    t.write(
        "d.ttf",
        &with_table(&plain("Dam", "Dam Cff"), b"CFF ", &[0; 8]),
    );
    t.write("e.ttf", &restricted("Dam", "Dam Restricted"));
    let mut no_glyf = plain("Dam", "Dam No Glyf");
    let g = entry(&no_glyf, b"glyf").unwrap();
    no_glyf[g..g + 4].copy_from_slice(b"glyp");
    t.write("f.ttf", &no_glyf);
    t.write("g.ttf", &good);
    let mut run = Run::of(&t.0);
    assert_eq!(run.full("dam", false, false).as_deref(), Some("Dam Good"));
    // Only the restricted face is a candidate besides the good one; it was tried and refused.
    assert_eq!(run.search().faces(), 2);
    assert_eq!(run.faces.budget().proofs(), 1);
    assert_eq!(
        run.search().stats().unwrap(),
        Stats {
            files: 7,
            cut: false
        }
    );
}

#[test]
fn the_choice_is_the_style_asked_then_the_same_italic_then_any() {
    let t = Tmp::new();
    t.write("1.ttf", &font("S", "S Bold", 700, 5, 0x20));
    t.write("2.ttf", &font("S", "S Italic", 400, 5, 0x01));
    t.write("3.ttf", &font("S", "S Bold Italic", 700, 5, 0x21));
    let mut run = Run::of(&t.0);
    assert_eq!(run.full("s", false, true).as_deref(), Some("S Italic"));
    assert_eq!(run.full("s", true, true).as_deref(), Some("S Bold Italic"));
    // No plain face: the same italic (bold) before any.
    let f = run.find("s", false, false).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("S Bold"));
    assert!(f.style_differs);
    t.write("4.ttf", &font("S", "S Regular", 400, 5, 0));
    let mut run = Run::of(&t.0);
    assert_eq!(run.full("s", false, false).as_deref(), Some("S Regular"));
}

#[test]
fn ties_go_to_the_weight_nearest_then_the_width_nearest_then_the_path_then_the_face() {
    let t = Tmp::new();
    t.write("a.ttf", &font("W", "W 500", 500, 5, 0));
    t.write("b.ttf", &font("W", "W 300", 300, 5, 0));
    // Equal distance from 400: the path decides.
    assert_eq!(
        Run::of(&t.0).full("w", false, false).as_deref(),
        Some("W 500")
    );
    t.write("c.ttf", &font("W", "W 350", 350, 5, 0));
    assert_eq!(
        Run::of(&t.0).full("w", false, false).as_deref(),
        Some("W 350")
    );
    // Bold asked: nearest 700 (style bit set on both).
    t.write("d.ttf", &font("W", "W 600", 600, 5, 0x20));
    t.write("e.ttf", &font("W", "W 900", 900, 5, 0x20));
    assert_eq!(
        Run::of(&t.0).full("w", true, false).as_deref(),
        Some("W 600")
    );

    let t = Tmp::new();
    t.write("a.ttf", &font("V", "V 7", 400, 7, 0));
    t.write("b.ttf", &font("V", "V 4", 400, 4, 0));
    assert_eq!(
        Run::of(&t.0).full("v", false, false).as_deref(),
        Some("V 4")
    );

    // The path's bytes: "a.ttf" before "a/z.ttf" ('.' < '/'), though the walk meets a/ first.
    let t = Tmp::new();
    t.write("a/z.ttf", &plain("P", "P Deep"));
    t.write("a.ttf", &plain("P", "P Top"));
    assert_eq!(
        Run::of(&t.0).full("p", false, false).as_deref(),
        Some("P Top")
    );

    // The face's index in its file.
    let t = Tmp::new();
    t.write(
        "c.ttc",
        &collection(&[plain("I", "I 0"), plain("I", "I 1")]),
    );
    assert_eq!(
        Run::of(&t.0).full("i", false, false).as_deref(),
        Some("I 0")
    );
}

#[test]
fn a_face_without_os2_ranks_by_its_head_style() {
    let t = Tmp::new();
    let base = font_of(1, 8, symbol_cmap(&[(0xF041, 1)])).unwrap();
    let names = table(&[(3, 1, 1, utf16("H")), (3, 1, 4, utf16("H Mac Bold"))]);
    let mut f = with_table(&base, b"name", &names);
    let h = entry(&f, b"head").unwrap();
    let off = be32(&f, h + 8) as usize;
    f[off + 44..off + 46].copy_from_slice(&1u16.to_be_bytes());
    t.write("a.ttf", &font("H", "H 600", 600, 5, 0x20));
    t.write("b.ttf", &f);
    // Bold asked: the face without OS/2 is weight 700.
    let f = Run::of(&t.0).find("h", true, false).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("H Mac Bold"));
    assert!(!f.style_differs);
}

#[test]
fn name_id_1_is_tried_before_16_before_4() {
    let t = Tmp::new();
    t.write("a.ttf", &plain("Other", "Q"));
    t.write("b.ttf", &plain("Q", "Q Regular"));
    assert_eq!(
        Run::of(&t.0).full("q", false, false).as_deref(),
        Some("Q Regular")
    );
    // ID 4 still finds a face when no ID 1 does.
    assert_eq!(
        Run::of(&t.0).full("other", false, false).as_deref(),
        Some("Q")
    );
}

#[test]
fn an_earlier_group_matched_by_id_4_comes_before_a_later_one_matched_by_id_1() {
    // The group before the name ID: a system face named "G" by its full name only comes before a
    // `--font-dir` face whose family is "G".
    let t = Tmp::new();
    let system = t.dir("sys");
    let dir = t.dir("dir");
    t.write("sys/s.ttf", &plain("Other", "G"));
    t.write("dir/a.ttf", &plain("G", "G Dir"));
    let mut run = Run::new(&[system], &[dir], Limits::default());
    let f = run.find("g", false, false).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("G"));
    assert_eq!(f.found_in, FoundIn::System);
}

#[test]
fn in_a_group_the_name_id_comes_before_the_style() {
    // ID 1 "A" regular, and a bold face whose ID 1 is "A Heavy" and ID 16 "A", its path first.
    // Bold asked: the ID 1 face, of another style, is drawn as it is (the "Arial" bold case).
    let t = Tmp::new();
    t.write(
        "a.ttf",
        &named(
            &[(1, "A Heavy"), (16, "A"), (4, "A Heavy Bold")],
            700,
            5,
            0x20,
        ),
    );
    t.write("b.ttf", &plain("A", "A Regular"));
    let mut run = Run::of(&t.0);
    let f = run.find("a", true, false).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("A Regular"));
    assert!(f.style_differs);
}

#[test]
fn name_id_16_is_tried_before_4_whatever_the_path() {
    let t = Tmp::new();
    t.write("a.ttf", &named(&[(1, "Full"), (4, "N")], 400, 5, 0));
    t.write(
        "b.ttf",
        &named(&[(1, "Typo"), (16, "N"), (4, "N 16")], 400, 5, 0),
    );
    assert_eq!(
        Run::of(&t.0).full("n", false, false).as_deref(),
        Some("N 16")
    );
}

#[test]
fn the_system_is_searched_before_each_font_dir_in_order() {
    let t = Tmp::new();
    let system = t.dir("sys");
    let one = t.dir("one");
    let two = t.dir("two");
    t.write("two/a.ttf", &plain("G", "G Two"));
    t.write("one/z.ttf", &font("G", "G One", 900, 9, 0x21));
    let mut run = Run::new(
        std::slice::from_ref(&system),
        &[two.clone(), one.clone()],
        Limits::default(),
    );
    let f = run.find("g", false, false).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("G Two"));
    assert_eq!(f.found_in, FoundIn::FontDir);
    t.write("sys/s.ttf", &font("G", "G Sys", 900, 9, 0x21));
    let mut run = Run::new(&[system], &[two, one], Limits::default());
    let f = run.find("g", false, false).unwrap();
    assert_eq!(f.full_name.as_deref(), Some("G Sys"));
    assert_eq!(f.found_in, FoundIn::System);
    assert!(f.style_differs);
}

#[test]
fn mutated_font_files_never_panic() {
    let t = Tmp::new();
    let good = collection(&[plain("Mut", "Mut A"), font("Mut", "Mut B", 700, 5, 0x20)]);
    let mut rng = Rng::new(51);
    for n in 0..200 {
        let mut f = good.clone();
        for _ in 0..1 + rng.below(8) {
            let at = rng.below(f.len() as u64) as usize;
            f[at] = rng.byte();
        }
        if rng.chance(1, 8) {
            f.truncate(rng.below(f.len() as u64) as usize);
        }
        t.write(&format!("m{n:03}.ttc"), &f);
    }
    let mut run = Run::of(&t.0);
    let _ = run.find("mut", false, false);
    let _ = run.find("mut", true, false);
    let _ = run.find("mut b", true, true);
    assert_eq!(run.search().stats().unwrap().files, 200);
}

/// What a file's search spends: the proofs, and check 1's work.
fn spent(run: &Run) -> (usize, u64) {
    (run.faces.budget().proofs(), run.faces.budget().work())
}

#[test]
fn a_file_whose_work_is_spent_leaves_the_next_files_search_as_if_alone() {
    let t = Tmp::new();
    t.write("f.ttf", &plain("Made", "Made Full"));
    let mut alone = Run::of(&t.0);
    assert_eq!(
        alone.full("made", false, false).as_deref(),
        Some("Made Full")
    );
    // File A: its work spent before it asks.
    let mut a = Run::of(&t.0);
    a.budget().work = MAX_FILE_FONT_WORK;
    assert!(a.find("made", false, false).is_none());
    assert_eq!(a.faces.budget().proofs(), 0);
    // File B: its own search and budget, so the same answer and cost as a file alone.
    let mut b = Run::of(&t.0);
    assert_eq!(b.full("made", false, false).as_deref(), Some("Made Full"));
    assert_eq!(spent(&b), spent(&alone));
}

#[test]
fn a_face_one_files_work_refused_is_found_by_the_next_file() {
    let t = Tmp::new();
    t.write("f.ttf", &plain("Made", "Made Full"));
    let mut alone = Run::of(&t.0);
    let found = alone.find("made", true, false).unwrap();
    assert!(found.style_differs);
    assert!(spent(&alone).1 > 1);
    // File A: 1 step of check 1 left, the face needs more: refused, the work all spent.
    let mut a = Run::of(&t.0);
    a.budget().work = MAX_FILE_FONT_WORK - 1;
    assert!(a.find("made", false, false).is_none());
    assert_eq!(spent(&a), (0, MAX_FILE_FONT_WORK));
    // File B asks another style of the same name: found, as by a file alone.
    let mut b = Run::of(&t.0);
    let found = b.find("made", true, false).unwrap();
    assert_eq!(found.full_name.as_deref(), Some("Made Full"));
    assert!(found.style_differs);
    assert_eq!(spent(&b), spent(&alone));
}

#[test]
fn the_embedded_faces_and_the_search_charge_the_files_one_budget() {
    let t = Tmp::new();
    t.write("f.ttf", &plain("Made", "Made Full"));
    let e: Vec<u16> = "E".encode_utf16().collect();
    let mut run = Run::with_embedded(&t.0, vec![(e.clone(), face_font(&[(0xF0DF, 1)]))]);
    assert_eq!(run.faces.face(&e), Ok(0));
    let (proofs, work) = spent(&run);
    assert_eq!(proofs, 1);
    assert!(run.find("made", false, false).is_some());
    assert_eq!(spent(&run).0, 2);
    assert!(spent(&run).1 > work);
    // What the search spent is gone for the embedded faces too.
    run.budget().work = MAX_FILE_FONT_WORK;
    let f: Vec<u16> = "F".encode_utf16().collect();
    assert_eq!(
        run.faces.face(&f),
        Err(crate::font::Absent::NotFound(NotFound::TooLarge))
    );
}

/// A named font as a text asks for it: charset 0, no pitch or family.
fn wanted(name: &[u16], bold: bool) -> crate::font::Wanted<'_> {
    crate::font::Wanted {
        name,
        charset: 0,
        pitch_and_family: 0,
        bold,
        italic: false,
    }
}

#[test]
fn a_named_font_is_embedded_then_searched_then_substituted() {
    use crate::font::{Drawn, NamedFrom};
    let t = Tmp::new();
    let system = t.dir("sys");
    let dir = t.dir("dir");
    t.write("dir/m.ttf", &plain("Made", "Made Full"));
    let mut run = Run::new(&[system], &[dir], Limits::default());
    let made: Vec<u16> = "@Made".encode_utf16().collect();
    let Some(Drawn::Named(id)) = run.faces.named(&wanted(&made, true)) else {
        panic!()
    };
    let face = run.faces.named_face(id).unwrap();
    assert_eq!(face.from, NamedFrom::FontDir);
    assert!(face.installed() && face.style_differs && !face.widths_equal);
    assert_eq!(face.used.as_deref(), Some("Made Full"));
    let arial: Vec<u16> = "Arial".encode_utf16().collect();
    let Some(Drawn::Named(sub)) = run.faces.named(&wanted(&arial, false)) else {
        panic!()
    };
    assert_eq!(
        run.faces.named_face(sub).unwrap().from,
        NamedFrom::Substitute
    );
    assert_eq!(
        run.faces.font_search(),
        Some(Stats {
            files: 1,
            cut: false
        })
    );
    // The document's own face of the name comes before the machine's.
    let name: Vec<u16> = "Made".encode_utf16().collect();
    let mut run = Run::with_embedded(&t.at("dir"), vec![(name, face_font(&[(0xF0DF, 1)]))]);
    assert_eq!(
        run.faces.named(&wanted(&made, false)),
        Some(Drawn::Embedded(0))
    );
    assert_eq!(run.faces.font_search(), None);
}

/// A run with "Made" in its one `--font-dir`, and the face "X" asked regular in 4096 charsets and
/// pitches.
fn one_name_in_4096_charsets(t: &Tmp) -> Run {
    let system = t.dir("sys");
    let dir = t.dir("dir");
    t.write("dir/m.ttf", &plain("Made", "Made Full"));
    let mut run = Run::new(&[system], &[dir], Limits::default());
    let x: Vec<u16> = "X".encode_utf16().collect();
    for charset in 3..19 {
        for pitch_and_family in 0..=255 {
            let asked = crate::font::Wanted {
                name: &x,
                charset,
                pitch_and_family,
                bold: false,
                italic: false,
            };
            assert!(run.faces.named(&asked).is_some());
        }
    }
    run
}

#[test]
fn the_4096_cap_counts_name_bold_and_italic_not_charset_or_pitch() {
    use crate::font::{Drawn, NamedFrom};
    // Review MAJOR 1: two questions (name, bold, italic) were asked, so "Made" is still searched.
    let t = Tmp::new();
    let mut run = one_name_in_4096_charsets(&t);
    let made: Vec<u16> = "Made".encode_utf16().collect();
    let Some(Drawn::Named(id)) = run.faces.named(&wanted(&made, false)) else {
        panic!()
    };
    assert_eq!(run.faces.named_face(id).unwrap().from, NamedFrom::FontDir);
    assert_eq!(
        run.faces.font_search(),
        Some(Stats {
            files: 1,
            cut: false
        })
    );
    // The name is compared as the search folds it: "MADE" is the same question.
    let upper: Vec<u16> = "MADE".encode_utf16().collect();
    assert_eq!(
        run.faces.named(&wanted(&upper, false)),
        Some(Drawn::Named(id))
    );
}

#[test]
fn one_machine_face_has_one_id_however_it_is_asked() {
    use crate::font::Drawn;
    // Review MINOR 3: each charset, pitch and family and each spelling of one question is one id.
    let t = Tmp::new();
    let system = t.dir("sys");
    let dir = t.dir("dir");
    t.write("dir/m.ttf", &plain("Made", "Made Full"));
    let mut run = Run::new(&[system], &[dir], Limits::default());
    let mut ids = std::collections::HashSet::new();
    for spelling in ["Made", "MADE", "@made", "Made\0x"] {
        let name: Vec<u16> = spelling.encode_utf16().collect();
        for pitch_and_family in [0, 1, 2, 0x12, 0xFF] {
            for charset in [0, 1, 238] {
                let asked = crate::font::Wanted {
                    name: &name,
                    charset,
                    pitch_and_family,
                    bold: false,
                    italic: false,
                };
                let Some(Drawn::Named(id)) = run.faces.named(&asked) else {
                    panic!("{spelling}")
                };
                ids.insert(id);
            }
        }
    }
    assert_eq!(ids.len(), 1);
    // The face's own full name asks the same face: still one id.
    let full: Vec<u16> = "Made Full".encode_utf16().collect();
    let Some(Drawn::Named(id)) = run.faces.named(&wanted(&full, false)) else {
        panic!()
    };
    assert!(ids.contains(&id));
    // Bold asked: the same file drawn as it is, its style differing, is a face of its own.
    let made: Vec<u16> = "Made".encode_utf16().collect();
    let Some(Drawn::Named(bold)) = run.faces.named(&wanted(&made, true)) else {
        panic!()
    };
    assert!(!ids.contains(&bold));
    assert!(run.faces.named_face(bold).unwrap().style_differs);
}

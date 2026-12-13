//! The search for a named font on the machine (spec 0001 §3a, "Named fonts"; §3b, "The search";
//! §8, rows "Font search (3b)" and "System and `--font-dir` fonts").
//!
//! It runs once a conversion (a run converts one file), the first time a font is asked for: the
//! walk ([`walk`]) of the system's font directories and each `--font-dir`, the index ([`index`]) of
//! every face's names and style, then each question (name, bold, italic) answered once: the
//! candidates named so, in 3a's order, the first that 3d's checks and proof take ([`load`]). A
//! [`Search`] is moved into the file's [`Faces`](super::Faces) and charges that file's
//! [`Budget`], so what it keeps (answers, faces loaded) is the file's. Every byte of a font file is
//! hostile.

mod index;
mod load;
mod walk;

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use super::face::{self, Style};
use super::sfnt::Origin;
use super::{Budget, Font};
use crate::limits::{MAX_FILE_FONT_WORK, MAX_PROOFS};
use index::Index;
use load::Load;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// The caps of the search (spec 0001 §8). [`Limits::default`] is §8's; the tests lower them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Directories deep under a directory searched (itself 0): 8.
    pub depth: u32,
    /// `--font-dir` taken: 64.
    pub font_dirs: usize,
    /// Directory entries read in all: 100 000.
    pub entries: u64,
    /// Font files opened: 20 000.
    pub files: u64,
    /// Bytes read by the index: 1 GiB.
    pub read: u64,
    /// Bytes the index holds, its names and paths with the map's entries (see `Index::add`): 64 MiB.
    pub names: u64,
    /// Characters of a name kept: 128; a longer name is not kept.
    pub name_chars: usize,
    /// Questions (name, bold, italic) answered: 4096, each once.
    pub queries: usize,
    /// Bytes of chosen faces read: 4 GiB.
    pub candidates: u64,
    /// Faces loaded, as rebuilt, with check 1's and the maps' bytes a glyph: 192 MiB.
    pub held: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            depth: 8,
            font_dirs: 64,
            entries: 100_000,
            files: 20_000,
            read: GIB,
            names: 64 * MIB,
            name_chars: 128,
            queries: 4_096,
            candidates: 4 * GIB,
            held: 192 * MIB,
        }
    }
}

/// The directories searched: the system's (one group), then each `--font-dir` in its order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dirs {
    /// The system's font directories, in their order.
    pub system: Vec<PathBuf>,
    /// The `--font-dir` given, in their order.
    pub font_dirs: Vec<PathBuf>,
}

impl Dirs {
    /// This platform's font directories ([`system_dirs`], spec 0001 §3b) and `font_dirs`.
    #[must_use]
    pub fn platform(font_dirs: Vec<PathBuf>) -> Dirs {
        let system = system_dirs(Platform::this(), |name| std::env::var_os(name));
        Dirs { system, font_dirs }
    }
}

/// The kind of system whose font directories are searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Platform {
    /// macOS.
    MacOs,
    /// Windows.
    Windows,
    /// Any other: Linux and the other unix systems.
    Unix,
}

impl Platform {
    /// The system this program was built for.
    fn this() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Unix
        }
    }
}

/// The system's font directories on `platform` (spec 0001 §3b), `var` giving each environment
/// variable: on macOS `/System/Library/Fonts`, `/Library/Fonts`, `~/Library/Fonts`; on Windows
/// `%WINDIR%\Fonts` (`WINDIR`, else `SystemRoot`, the first set to an absolute path; neither,
/// `C:\Windows`) and `%LOCALAPPDATA%\Microsoft\Windows\Fonts` (left out unless `LOCALAPPDATA` is
/// absolute); elsewhere `/usr/share/fonts`, `/usr/local/share/fonts`, `~/.local/share/fonts`,
/// `~/.fonts`. `~` is `$HOME` when it is an absolute path, else those under it are left out; on
/// Windows `HOME` is not read. Absolute is the platform's, not the host's, so the list is the
/// same on any host *(Claude's call)*.
pub(super) fn system_dirs(
    platform: Platform,
    var: impl Fn(&str) -> Option<OsString>,
) -> Vec<PathBuf> {
    if platform == Platform::Windows {
        let windows = ["WINDIR", "SystemRoot"]
            .iter()
            .filter_map(|name| var(name))
            .find(|dir| windows_absolute(dir))
            .unwrap_or_else(|| OsString::from(r"C:\Windows"));
        let mut dirs = vec![under(&windows, '\\', "Fonts")];
        if let Some(local) = var("LOCALAPPDATA").filter(|dir| windows_absolute(dir)) {
            dirs.push(under(&local, '\\', r"Microsoft\Windows\Fonts"));
        }
        return dirs;
    }
    let (fixed, home): (&[&str], &[&str]) = if platform == Platform::MacOs {
        (
            &["/System/Library/Fonts", "/Library/Fonts"],
            &["Library/Fonts"],
        )
    } else {
        (
            &["/usr/share/fonts", "/usr/local/share/fonts"],
            &[".local/share/fonts", ".fonts"],
        )
    };
    let mut dirs: Vec<PathBuf> = fixed.iter().map(PathBuf::from).collect();
    if let Some(dir) = var("HOME").filter(|h| h.as_encoded_bytes().first() == Some(&b'/')) {
        dirs.extend(home.iter().map(|sub| under(&dir, '/', sub)));
    }
    dirs
}

/// Whether `dir` is an absolute path on Windows: a drive and its root (`C:\`, `C:/`), or a UNC or
/// device path (`\\server\share`, `\\?\C:\`). `C:x` (relative to the drive's current directory)
/// and `\x` (to the current drive) are not.
fn windows_absolute(dir: &OsStr) -> bool {
    let sep = |b: Option<&u8>| matches!(b, Some(b'\\' | b'/'));
    let b = dir.as_encoded_bytes();
    let drive =
        b.first().is_some_and(u8::is_ascii_alphabetic) && b.get(1) == Some(&b':') && sep(b.get(2));
    let unc = sep(b.first()) && sep(b.get(1)) && b.len() > 2 && !sep(b.get(2));
    drive || unc
}

/// `sub` under `dir`, joined by `sep` unless `dir` ends in a separator: as the platform joins it,
/// on any host.
fn under(dir: &OsStr, sep: char, sub: &str) -> PathBuf {
    let mut path = dir.to_os_string();
    if !matches!(dir.as_encoded_bytes().last(), Some(b'\\' | b'/')) {
        path.push(sep.to_string());
    }
    path.push(sub);
    PathBuf::from(path)
}

/// A font asked for: the LOGFONT name (up to its first NUL, a leading `@` left off: the caller's)
/// and the style asked (spec 0001 §3a: bold = weight ≥ 600, italic = the byte is not 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// The face name.
    pub name: String,
    /// Bold asked.
    pub bold: bool,
    /// Italic asked.
    pub italic: bool,
}

/// Where a font found was found: the report's `fonts[].found`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundIn {
    /// One of the system's directories: `"system"`.
    System,
    /// A `--font-dir`: `"font-dir"`.
    FontDir,
}

/// A font found: proved, ready to draw with.
#[derive(Clone, Debug)]
pub struct Found {
    /// The face, through 3d's checks and proof.
    pub font: Font,
    /// Its full name (name ID 4), at most 128 characters; `None` when it has none.
    pub full_name: Option<String>,
    /// Its style is not the one asked: drawn as it is, reported `font-style` (spec 0001 §3a).
    pub style_differs: bool,
    /// Where it was found.
    pub found_in: FoundIn,
    /// The face's candidate number in this search: the same face, whichever question chose it.
    pub candidate: usize,
}

/// The report's `font_search` (spec 0001 §5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    /// Font files opened.
    pub files: u64,
    /// A limit of §8 cut the search short; what was found is used.
    pub cut: bool,
}

/// A face loaded once: its font and full name.
#[derive(Clone, Debug)]
struct Loaded {
    font: Font,
    full_name: Option<String>,
}

/// The search of one conversion: a run converts one file, and the search lives for it, given to
/// that file's [`Faces`](super::Faces) by [`Faces::searching`](super::Faces::searching), which
/// moves it in. It is asked only through [`Faces::find`](super::Faces::find), with that file's
/// [`Budget`]: so its kept answers and faces, and the caps of [`Limits`], are the file's, never
/// shaped by another file's spending. A second file gets a new `Search`.
#[derive(Debug)]
pub struct Search {
    /// The directories with their groups (0 the system's, 1 + i `--font-dir` i).
    roots: Vec<(PathBuf, usize)>,
    limits: Limits,
    /// Built on the first question.
    index: Option<Index>,
    /// Each question and its answer.
    answers: HashMap<(String, bool, bool), Option<Found>>,
    /// Each candidate tried and what it gave (`None`: refused).
    loaded: HashMap<usize, Option<Loaded>>,
    /// Bytes of chosen faces read (§8: 4 GiB).
    read: u64,
    /// A face's reading would have passed the 4 GiB: no face is loaded after it, however small.
    spent: bool,
    /// Faces loaded, as [`Limits::held`] counts them.
    held: u64,
    /// A limit left something out: past 64 `--font-dir`, 4096 questions, or 4 GiB of candidates.
    cut: bool,
}

impl Search {
    /// A search of `dirs` under `limits`. Nothing is read until [`Search::find`]. A `--font-dir`
    /// past [`Limits::font_dirs`] is left out, and the search is cut.
    #[must_use]
    pub fn new(dirs: Dirs, limits: Limits) -> Search {
        let cut = dirs.font_dirs.len() > limits.font_dirs;
        let mut roots: Vec<(PathBuf, usize)> = dirs.system.into_iter().map(|d| (d, 0)).collect();
        roots.extend(
            dirs.font_dirs
                .into_iter()
                .take(limits.font_dirs)
                .enumerate()
                .map(|(i, d)| (d, i + 1)),
        );
        Search {
            roots,
            limits,
            index: None,
            answers: HashMap::new(),
            loaded: HashMap::new(),
            read: 0,
            spent: false,
            held: 0,
            cut,
        }
    }

    /// The font of `query`, or `None`: the search runs on the first call; each question is answered
    /// once and the answer kept. The candidates named so are tried in 3a's order (see
    /// [`Search::order`]); each goes through 3d's checks and proof, once, and a refused one is passed
    /// over. `budget` is the file's (§8: 1024 proofs, 100 000 000 steps of check 1), the one its
    /// embedded faces charge: only [`Faces::find`](super::Faces::find) calls this.
    /// Past [`Limits::queries`] questions a new one is not answered, and the search is cut.
    pub(super) fn find(&mut self, query: &Query, budget: &mut Budget) -> Option<Found> {
        let roots = &self.roots;
        let limits = &self.limits;
        self.index
            .get_or_insert_with(|| Index::build(roots, limits));
        let name = face::fold(&query.name);
        if name.is_empty() || name.chars().count() > self.limits.name_chars {
            return None;
        }
        let key = (name, query.bold, query.italic);
        if let Some(answer) = self.answers.get(&key) {
            return answer.clone();
        }
        if self.answers.len() >= self.limits.queries {
            self.cut = true;
            return None;
        }
        let answer = self.choose(&key.0, query, budget);
        self.answers.insert(key, answer.clone());
        answer
    }

    /// What the report says of the search: `None` when it has not run (no font was looked for).
    #[must_use]
    pub fn stats(&self) -> Option<Stats> {
        self.index.as_ref().map(|index| Stats {
            files: index.files,
            cut: index.cut || self.cut,
        })
    }

    /// Faces found by the walk (candidates), once it has run.
    #[must_use]
    pub fn faces(&self) -> usize {
        self.index.as_ref().map_or(0, |i| i.candidates.len())
    }

    /// The first candidate named `name` that loads, in 3a's order.
    fn choose(&mut self, name: &str, query: &Query, budget: &mut Budget) -> Option<Found> {
        let order = self.order(name, query);
        for id in order {
            let loaded = match self.loaded.get(&id) {
                Some(done) => done.clone(),
                None => {
                    let fresh = self.load(id, budget)?;
                    self.loaded.insert(id, fresh.clone());
                    fresh
                }
            };
            if let Some(Loaded { font, full_name }) = loaded {
                let candidate = self.index.as_ref()?.candidates.get(id)?;
                return Some(Found {
                    font,
                    full_name,
                    style_differs: candidate.style.bold != query.bold
                        || candidate.style.italic != query.italic,
                    found_in: if candidate.group == 0 {
                        FoundIn::System
                    } else {
                        FoundIn::FontDir
                    },
                    candidate: id,
                });
            }
        }
        None
    }

    /// The candidates named `name` (folded), in 3a's order *(spec 0001 §3a, Claude's call)*: the
    /// system's before each `--font-dir` in its order; by the name ID matched (1, 16, 4); the same
    /// bold and italic, else the same italic, else any; usWeightClass nearest 400 (bold asked:
    /// 700); usWidthClass nearest 5; the path's bytes; the face's index. A face without `OS/2` is
    /// of weight 700 when its style is bold, else 400, and width 5.
    fn order(&self, name: &str, query: &Query) -> Vec<usize> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(named) = index.names.get(name) else {
            return Vec::new();
        };
        let tier = |id: u16| match id {
            1 => 0u8,
            16 => 1,
            _ => 2,
        };
        let key = |&(c, id): &(usize, u16)| {
            index.candidates.get(c).map(|cand| {
                let path = index
                    .paths
                    .get(cand.path)
                    .map(|p| p.as_os_str().as_encoded_bytes())
                    .unwrap_or_default();
                (
                    cand.group,
                    tier(id),
                    style_rank(cand.style, query),
                    path,
                    cand.face,
                )
            })
        };
        let mut named: Vec<(usize, u16)> = named.clone();
        named.sort_by(|a, b| match (key(a), key(b)) {
            (Some(ka), Some(kb)) => (ka.0, ka.1, ka.2)
                .cmp(&(kb.0, kb.1, kb.2))
                .then_with(|| ka.3.cmp(kb.3))
                .then(ka.4.cmp(&kb.4)),
            _ => Ordering::Equal,
        });
        named.into_iter().map(|(c, _)| c).collect()
    }

    /// Candidate `id` read, checked and proved: `Some(None)` when 3d refuses it or §8's 192 MiB
    /// would be passed; `None` when no more can be tried (the candidates' 4 GiB, the file's proofs
    /// or check 1's work are spent). What the file's budget refused is kept, as the file's: the
    /// budget only shrinks, and the search answers one file.
    fn load(&mut self, id: usize, budget: &mut Budget) -> Option<Option<Loaded>> {
        if self.spent || budget.proofs.run() >= MAX_PROOFS || budget.work >= MAX_FILE_FONT_WORK {
            return None;
        }
        let index = self.index.as_ref()?;
        let candidate = index.candidates.get(id)?;
        let path = index.paths.get(candidate.path)?;
        let image = match load::face(path, candidate.face, &mut self.read, self.limits.candidates) {
            Ok(image) => image,
            Err(Load::Refused(_)) => return Some(None),
            Err(Load::Budget) => {
                // §8: the face whose reading passes 4 GiB is not loaded, nor any after it.
                self.spent = true;
                self.cut = true;
                return None;
            }
        };
        let Ok(font) =
            budget.prove_within(image.bytes, Origin::File, &mut self.held, self.limits.held)
        else {
            return Some(None);
        };
        let full_name = image
            .full_name
            .map(|n| n.chars().take(self.limits.name_chars).collect());
        Some(Some(Loaded { font, full_name }))
    }
}

/// The candidate's rank by style for `query` (lower first): the same bold and italic 0, the same
/// italic 1, else 2; then the distance of its weight class to 400 (bold: 700); then of its width
/// class to 5.
fn style_rank(style: Style, query: &Query) -> (u8, u16, u16) {
    let class = if style.bold == query.bold && style.italic == query.italic {
        0
    } else if style.italic == query.italic {
        1
    } else {
        2
    };
    let own = if style.bold { 700 } else { 400 };
    let wanted = if query.bold { 700 } else { 400 };
    let weight = style.weight.unwrap_or(own).abs_diff(wanted);
    let width = style.width.unwrap_or(5).abs_diff(5);
    (class, weight, width)
}

//! The index of the font search (spec 0001 §3b, "The search"): of each font file only the header,
//! the table directory and the tables `name`, `OS/2` and `head` are read; a collection (`ttcf`)
//! gives one candidate a face. The names of the candidates are kept in a map. Every byte of a file
//! is hostile: each read is inside the file and charged to §8's 1 GiB before it is made.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::super::face::{self, Style};
use super::super::name::MAX_NAME_TABLE;
use super::super::sfnt::{self, be16, be32};
use super::Limits;
use super::walk::{Flow, Walker};

/// Bytes of `OS/2` read: up to fsSelection (offset 62) and its two bytes.
const OS2_READ: u64 = 64;
/// Bytes of `head` read: its 54.
const HEAD_READ: u64 = 54;

/// What the index holds for one name of a face besides the name's bytes (spec 0001 §8, "Font
/// search", Claude's call): when the name is new, its key's `String` and its list's `Vec` (24 bytes
/// each) in a slot of the map with its control byte (49), which the map holds at up to 7/8 load
/// (112 just after a grow) and, while it grows, the old table too (56 more); the key's allocation
/// rounded up to a 32-byte malloc chunk (29 over a 3-byte name); the list's first allocation of 4
/// pairs (64). About 270 over the name's bytes at the worst, 160 to 220 at steady state; the 256
/// charged is measured to cover a map's grow peak with the key's minimum chunk (the re-check
/// measured 13% over at steady state with 160, 53% at a grow, 30% with 32-byte chunks). A name seen
/// again costs only its 16-byte pair, so the charge over-counts it: safe. Charged for every name of
/// every face, new or not.
pub(super) const NAME_ENTRY_BYTES: u64 = 256;
/// What the index holds for a candidate: its [`Candidate`] (40 bytes) and room for the list to
/// double.
pub(super) const CANDIDATE_BYTES: u64 = 80;
/// What the index holds for a file's path besides its bytes: its `PathBuf` (24) and room for the
/// list to double.
pub(super) const PATH_BYTES: u64 = 48;

/// `O_NONBLOCK` of `open(2)`: std does not name it and the program has no `libc` crate. Its value
/// is fixed by each system's ABI: 4 on macOS and the BSDs (macOS's checked by compiling
/// `O_NONBLOCK` against the macOS 27.2 SDK's `fcntl.h`), 0o4000 on Linux but on MIPS and SPARC
/// (checked by the FIFO test, which fails with the flag off). Spec 0001 §3b, "The walk".
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const O_NONBLOCK: Option<i32> = Some(0x0004);
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    not(any(
        target_arch = "mips",
        target_arch = "mips64",
        target_arch = "sparc",
        target_arch = "sparc64"
    ))
))]
const O_NONBLOCK: Option<i32> = Some(0o4000);
/// Elsewhere the flag is not set: the walk's own check of the file's type is all there is.
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )),
    not(all(
        any(target_os = "linux", target_os = "android"),
        not(any(
            target_arch = "mips",
            target_arch = "mips64",
            target_arch = "sparc",
            target_arch = "sparc64"
        ))
    ))
))]
const O_NONBLOCK: Option<i32> = None;

/// `path` opened for reading, on unix with `O_NONBLOCK`.
#[cfg(unix)]
fn open_without_waiting(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    if let Some(flag) = O_NONBLOCK {
        options.custom_flags(flag);
    }
    options.open(path)
}

/// `path` opened for reading, as std opens it.
#[cfg(not(unix))]
fn open_without_waiting(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

/// Why a read gave nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// Outside the file, or the file cannot be read: the file or face is passed over.
    Bad,
    /// The read would pass its budget: the search stops (§8).
    Budget,
}

/// A font file open for reading, each read inside it and charged to a budget first.
pub(super) struct Reader {
    file: File,
    len: u64,
    /// The file's device and inode, as the open file's `fstat` gives them (unix only).
    id: Option<(u64, u64)>,
}

/// The device and inode of a file, on unix.
#[cfg(unix)]
fn file_id(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    identity(meta.dev(), meta.ino())
}

/// A file's identity from its device and inode; none when the inode is 0, which some file systems
/// (FUSE, network) report for files that differ: such files are not told apart by it.
#[cfg(unix)]
fn identity(dev: u64, ino: u64) -> Option<(u64, u64)> {
    (ino != 0).then_some((dev, ino))
}

#[cfg(all(test, unix))]
mod identity_tests {
    use super::identity;

    #[test]
    fn an_inode_of_zero_is_no_identity() {
        assert_eq!(identity(7, 0), None);
        assert_eq!(identity(7, 9), Some((7, 9)));
    }
}

/// Elsewhere none: a file reached twice is indexed twice.
#[cfg(not(unix))]
fn file_id(_: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

impl Reader {
    /// The regular file at `path`, or `None`. The path may have changed since the walk looked at it
    /// (a file swapped for a FIFO or a device, or a link's target): it is opened without waiting
    /// (`O_NONBLOCK`, so a FIFO with no writer does not hang the run), and the file opened is
    /// checked to be a regular one (`fstat`) before a byte is read. Of a regular file, reads are
    /// the same with or without the flag.
    pub(super) fn open(path: &Path) -> Option<Reader> {
        let file = open_without_waiting(path).ok()?;
        let meta = file.metadata().ok()?;
        meta.is_file().then(|| Reader {
            file,
            len: meta.len(),
            id: file_id(&meta),
        })
    }

    /// `n` bytes at `off`: [`Fault::Bad`] when they are not all inside the file, [`Fault::Budget`]
    /// when `spent` and `n` pass `cap`. The bytes are charged before they are read.
    pub(super) fn read(
        &mut self,
        off: u64,
        n: u64,
        spent: &mut u64,
        cap: u64,
    ) -> Result<Vec<u8>, Fault> {
        let end = off.checked_add(n).ok_or(Fault::Bad)?;
        if end > self.len {
            return Err(Fault::Bad);
        }
        let total = spent.checked_add(n).ok_or(Fault::Budget)?;
        if total > cap {
            return Err(Fault::Budget);
        }
        *spent = total;
        let size = usize::try_from(n).map_err(|_| Fault::Bad)?;
        self.file
            .seek(SeekFrom::Start(off))
            .map_err(|_| Fault::Bad)?;
        let mut out = vec![0; size];
        self.file.read_exact(&mut out).map_err(|_| Fault::Bad)?;
        Ok(out)
    }
}

/// The faces' offsets of a font file whose first 12 bytes are `header`: 0 for a plain font, else
/// those of the collection's header, as 3d reads it ([`sfnt::collection_faces`]).
pub(super) fn face_offsets(
    reader: &mut Reader,
    header: &[u8],
    spent: &mut u64,
    cap: u64,
) -> Result<Vec<u64>, Fault> {
    let Some(faces) = sfnt::collection_faces(header).map_err(|_| Fault::Bad)? else {
        return Ok(vec![0]);
    };
    let table = reader.read(12, 4 * u64::from(faces), spent, cap)?;
    Ok(table
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u64::from(u32::from_be_bytes(*c)))
        .collect())
}

/// One face found by the search.
#[derive(Clone, Copy, Debug)]
pub(super) struct Candidate {
    /// Its file, in [`Index::paths`].
    pub(super) path: usize,
    /// Its index in the file (0 for a plain font).
    pub(super) face: u32,
    /// Its directory's group: 0 the system's, 1 + i `--font-dir` i.
    pub(super) group: usize,
    /// Its style and classes.
    pub(super) style: Style,
}

/// What the search found.
#[derive(Debug, Default)]
pub(super) struct Index {
    /// The files with at least one candidate.
    pub(super) paths: Vec<PathBuf>,
    /// The candidates, in the order found.
    pub(super) candidates: Vec<Candidate>,
    /// Each folded name and the candidates it names, with the name ID it is (1, 16 or 4).
    pub(super) names: HashMap<String, Vec<(usize, u16)>>,
    /// Font files opened.
    pub(super) files: u64,
    /// Bytes read (§8: 1 GiB).
    pub(super) read: u64,
    /// Bytes the index holds, as [`Index::add`] charges them (§8: 64 MiB of names kept).
    pub(super) kept: u64,
    /// A limit of §8 left something out.
    pub(super) cut: bool,
    /// The device and inode of each file opened (at most §8's 20 000): a file reached again,
    /// through a link or a hard link, is indexed once, at its first path in the walk.
    seen: HashSet<(u64, u64)>,
}

/// A table's place in its file.
type Place = Option<(u64, u64)>;

impl Index {
    /// Walks `roots` in order, each with its group, and indexes every font file met.
    pub(super) fn build(roots: &[(PathBuf, usize)], limits: &Limits) -> Index {
        let mut index = Index::default();
        let mut walker = Walker::new(limits);
        for (root, group) in roots {
            if walker.stopped() {
                break;
            }
            walker.root(root, &mut |path| index.file(path, *group, limits));
        }
        index.cut |= walker.cut();
        index
    }

    /// One font file: its faces indexed, or passed over when it does not parse or was opened before
    /// (the same device and inode: still counted as opened).
    fn file(&mut self, path: &Path, group: usize, limits: &Limits) -> Flow {
        if self.files >= limits.files {
            return Flow::Stop;
        }
        let Some(mut reader) = Reader::open(path) else {
            return Flow::Go;
        };
        self.files += 1;
        if reader.id.is_some_and(|id| !self.seen.insert(id)) {
            return Flow::Go;
        }
        match self.faces(&mut reader, path, group, limits) {
            Ok(()) | Err(Fault::Bad) => Flow::Go,
            Err(Fault::Budget) => Flow::Stop,
        }
    }

    fn faces(
        &mut self,
        reader: &mut Reader,
        path: &Path,
        group: usize,
        limits: &Limits,
    ) -> Result<(), Fault> {
        let header = reader.read(0, 12, &mut self.read, limits.read)?;
        let offsets = face_offsets(reader, &header, &mut self.read, limits.read)?;
        let mut path_id = None;
        for (face, off) in (0u32..).zip(offsets) {
            match self.face(reader, off, limits) {
                Ok(Some((names, style))) => {
                    self.add(path, &mut path_id, face, group, names, style, limits)?;
                }
                Ok(None) | Err(Fault::Bad) => {}
                Err(Fault::Budget) => return Err(Fault::Budget),
            }
        }
        Ok(())
    }

    /// The names and style of the face whose directory starts at `off`; `None` when it cannot be
    /// a candidate: not TrueType outlines (3d would refuse it), or no name kept.
    #[allow(clippy::type_complexity)]
    fn face(
        &mut self,
        reader: &mut Reader,
        off: u64,
        limits: &Limits,
    ) -> Result<Option<(Vec<(u16, String)>, Style)>, Fault> {
        let cap = limits.read;
        let top = reader.read(off, 12, &mut self.read, cap)?;
        if sfnt::truetype_version(be32(&top, 0).ok_or(Fault::Bad)?).is_err() {
            return Ok(None);
        }
        let count = be16(&top, 4).ok_or(Fault::Bad)?;
        let dir_at = off.checked_add(12).ok_or(Fault::Bad)?;
        let dir = reader.read(dir_at, 16 * u64::from(count), &mut self.read, cap)?;
        let (mut name, mut os2, mut head): (Place, Place, Place) = (None, None, None);
        let entries = dir.as_chunks::<16>().0;
        for entry in entries {
            let place = be32(entry, 8)
                .zip(be32(entry, 12))
                .map(|(o, l)| (u64::from(o), u64::from(l)));
            match entry.get(..4) {
                Some(tag) if sfnt::is_cff(tag) => return Ok(None),
                Some(b"name") => name = name.or(place),
                Some(b"OS/2") => os2 = os2.or(place),
                Some(b"head") => head = head.or(place),
                _ => {}
            }
        }
        let Some((name_at, name_len)) = name else {
            return Ok(None);
        };
        let has = |tag: &[u8; 4]| entries.iter().any(|e| e.get(..4) == Some(tag.as_slice()));
        if !sfnt::has_outlines(has) || name_len > MAX_NAME_TABLE as u64 {
            return Ok(None);
        }
        let table = reader.read(name_at, name_len, &mut self.read, cap)?;
        let names: Vec<(u16, String)> = face::names(&table)
            .into_iter()
            .filter(|(_, text)| text.chars().count() <= limits.name_chars)
            .collect();
        drop(table);
        if names.is_empty() {
            return Ok(None);
        }
        let mut part = |place: Place, most: u64| match place {
            Some((at, len)) => reader
                .read(at, len.min(most), &mut self.read, cap)
                .map(Some),
            None => Ok(None),
        };
        let os2 = part(os2, OS2_READ)?;
        let head = part(head, HEAD_READ)?;
        Ok(Some((names, face::style(os2.as_deref(), head.as_deref()))))
    }

    /// A candidate and its names kept, charged to §8's 64 MiB before it is kept, by what the index
    /// holds: each name [`NAME_ENTRY_BYTES`] and its bytes, the candidate [`CANDIDATE_BYTES`], and
    /// once a file [`PATH_BYTES`] and its path's bytes.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        path: &Path,
        path_id: &mut Option<usize>,
        face: u32,
        group: usize,
        names: Vec<(u16, String)>,
        style: Style,
        limits: &Limits,
    ) -> Result<(), Fault> {
        let mut bytes = names.iter().fold(CANDIDATE_BYTES, |sum, (_, t)| {
            sum.saturating_add(NAME_ENTRY_BYTES)
                .saturating_add(t.len() as u64)
        });
        if path_id.is_none() {
            bytes = bytes
                .saturating_add(PATH_BYTES)
                .saturating_add(path.as_os_str().len() as u64);
        }
        let kept = self.kept.saturating_add(bytes);
        if kept > limits.names {
            return Err(Fault::Budget);
        }
        self.kept = kept;
        let path = *path_id.get_or_insert_with(|| {
            self.paths.push(path.to_path_buf());
            self.paths.len() - 1
        });
        let id = self.candidates.len();
        self.candidates.push(Candidate {
            path,
            face,
            group,
            style,
        });
        for (name_id, text) in names {
            self.names.entry(text).or_default().push((id, name_id));
        }
        Ok(())
    }
}

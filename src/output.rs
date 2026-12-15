//! Writing the outputs without ever overwriting (spec 0001 §4.1).
//!
//! Each output is written whole to a temporary file beside its final name and flushed. Then every
//! final name is *claimed* with `create_new` (an empty file, made atomically by the file system or
//! the server, so a name that exists is never touched), and the temporary file is renamed over our
//! own claim. At a final name there is only ever nothing, our empty claim, or the whole file.
//!
//! Nothing is removed or renamed over that this code did not make: every removal and rename names a
//! path made here and checks it is still the file made (its identity: device and inode on unix,
//! birth time where the platform gives it, modified time, and length 0 for a claim). The check is
//! made while this code holds the file open, so its inode cannot be given to another file in the
//! meantime: a file deleted by another process and made again at the name is told apart even when
//! the file system reuses the inode number and the clock has not moved. A file at one of our names
//! that is not proved ours is left alone, and named in [`PublishError::left_behind`].

use std::fmt;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How many temporary names are tried for one file before giving up.
const TEMP_TRIES: u32 = 100;

/// Why `publish` failed. [`Cause::Exists`] is exit 4, [`Cause::Io`] exit 5.
#[derive(Debug)]
pub enum Cause {
    /// A final name exists already (a file, a directory, a link, a dangling link), or the claim
    /// made on it was found replaced by another file. Nothing there was touched.
    Exists,
    /// Any other failure.
    Io(io::Error),
}

/// Whose a file left behind is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Made by this run and proved still the file made, but it could not be removed (a share that
    /// dropped mid-cleanup).
    Ours,
    /// At a name this run made, but not proved to be the file made (another process replaced it,
    /// or its identity could not be read): left untouched.
    NotOurs,
}

/// A file at one of this run's names that is still there after a fault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftBehind {
    /// The temporary file's or the claim's path.
    pub path: PathBuf,
    /// Whether it is the file this run made.
    pub whose: Whose,
}

/// A failed `publish` or `check_absent`.
#[derive(Debug)]
pub struct PublishError {
    /// The path the fault is about.
    pub path: PathBuf,
    /// What went wrong.
    pub cause: Cause,
    /// Every file at a name this run made that is still there after the fault: ours that could not
    /// be removed, and files found not ours (left alone). The caller names them after its own line.
    pub left_behind: Vec<LeftBehind>,
}

impl PublishError {
    fn exists(path: &Path) -> PublishError {
        PublishError {
            path: path.to_path_buf(),
            cause: Cause::Exists,
            left_behind: Vec::new(),
        }
    }

    fn io(path: &Path, e: io::Error) -> PublishError {
        PublishError {
            path: path.to_path_buf(),
            cause: Cause::Io(e),
            left_behind: Vec::new(),
        }
    }

    /// True for the "already exists" fault (exit 4).
    pub fn is_exists(&self) -> bool {
        matches!(self.cause, Cause::Exists)
    }
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Exists => write!(f, "{}: already exists", self.path.display()),
            Cause::Io(e) => write!(f, "cannot write {}: {e}", self.path.display()),
        }
    }
}

impl std::error::Error for PublishError {}

/// The early check: Ok when nothing is at `path` (not even a link, dangling or not). Advisory: the
/// claim made by `publish` decides.
pub fn check_absent(path: &Path) -> Result<(), PublishError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(PublishError::exists(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(PublishError::io(path, e)),
    }
}

/// Writes every `(final path, bytes)`, all or nothing as far as the program can (spec 0001 §4.1):
/// temporary files, then every claim, then every rename. On any fault every file of this run is
/// removed (ours only) and no output is left alone.
pub fn publish(outputs: &[(&Path, &[u8])]) -> Result<(), PublishError> {
    publish_with(outputs, std::process::id(), 0, &mut |_| {})
}

/// `publish` with the process id and first counter of the temporary names given, and a hook run
/// before each output's checks and rename, with the output's position (for tests).
fn publish_with(
    outputs: &[(&Path, &[u8])],
    pid: u32,
    first_k: u32,
    before_rename: &mut dyn FnMut(usize),
) -> Result<(), PublishError> {
    let mut held = Held::default();
    match run(outputs, pid, first_k, before_rename, &mut held) {
        Ok(()) => {
            held.disarm();
            for (path, _) in outputs {
                sync_dir(parent_of(path));
            }
            Ok(())
        }
        Err(mut e) => {
            e.left_behind = held.remove_all();
            Err(e)
        }
    }
}

fn run(
    outputs: &[(&Path, &[u8])],
    pid: u32,
    first_k: u32,
    before_rename: &mut dyn FnMut(usize),
    held: &mut Held,
) -> Result<(), PublishError> {
    // 1. Every output to its own temporary file, whole, flushed. The handle stays open.
    let mut next_k = first_k;
    let mut temps = Vec::with_capacity(outputs.len());
    for (path, bytes) in outputs {
        let (t, tmp) = make_temp(parent_of(path), pid, &mut next_k, held)?;
        let written = held.write(t, bytes);
        // The write moved the modified time: the identity is read again, whatever the write did,
        // so a temporary file that failed half written is still known as ours.
        let read = held.reread(t);
        written.and(read).map_err(|e| PublishError::io(&tmp, e))?;
        temps.push((t, tmp));
    }
    // 2. Every final name claimed: an empty file, atomically; a name that exists is exit 4.
    let mut claims = Vec::with_capacity(outputs.len());
    for (path, _) in outputs {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => PublishError::exists(path),
                _ => PublishError::io(path, e),
            })?;
        let md = file.metadata();
        // Our claim is held before anything else can fail, so it is accounted for on every path.
        let id = md.as_ref().map(identity).ok();
        claims.push(held.add(Owned::new(path, id, true, file)));
        md.map_err(|e| PublishError::io(path, e))?;
    }
    // 3. Each temporary file renamed over our own claim, after both are checked to be ours.
    for (i, (path, _)) in outputs.iter().enumerate() {
        before_rename(i);
        let (Some(&claim), Some((t, tmp))) = (claims.get(i), temps.get(i)) else {
            return Err(PublishError::exists(path));
        };
        if !held.is_ours(claim) {
            // Not ours: nothing is renamed over or removed there; it is named left behind.
            return Err(PublishError::exists(path));
        }
        if !held.is_ours(*t) {
            return Err(PublishError::io(
                tmp,
                io::Error::other("not the temporary file written"),
            ));
        }
        // The claim's handle is closed just before the rename: a file system may refuse to
        // replace a file its client holds open. The temporary file's handle stays open.
        held.close(claim);
        fs::rename(tmp, path).map_err(|e| PublishError::io(path, e))?;
        // The temporary name is gone; the final name now holds the whole file, still ours.
        held.published(claim, *t);
    }
    Ok(())
}

/// The directory an output's temporary file goes in: its own.
fn parent_of(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// Makes the temporary file `.mdi-convert-<pid>-<k>.tmp` in `dir`, with the first free `k` from
/// `*next_k`; a name that exists is passed over, at most 100 times. Returns its place in `held`.
fn make_temp(
    dir: &Path,
    pid: u32,
    next_k: &mut u32,
    held: &mut Held,
) -> Result<(usize, PathBuf), PublishError> {
    for _ in 0..TEMP_TRIES {
        let k = *next_k;
        *next_k = next_k.wrapping_add(1);
        let path = dir.join(format!(".mdi-convert-{pid}-{k}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                let id = file.metadata().map(|m| identity(&m)).ok();
                let idx = held.add(Owned::new(&path, id, false, file));
                return Ok((idx, path));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(PublishError::io(&path, e)),
        }
    }
    Err(PublishError::io(
        &dir.join(format!(".mdi-convert-{pid}-*.tmp")),
        io::Error::other("no free temporary name"),
    ))
}

/// What a file made here looked like: enough to tell it from another file at its name. Each part
/// is compared when both sides have it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Identity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    /// Birth time (statx on Linux, `st_birthtime` on macOS), where the file system gives it.
    created: Option<SystemTime>,
    /// Modified time, to the file system's resolution.
    modified: Option<SystemTime>,
}

fn identity(md: &Metadata) -> Identity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Identity {
            dev: md.dev(),
            ino: md.ino(),
            created: md.created().ok(),
            modified: md.modified().ok(),
        }
    }
    #[cfg(not(unix))]
    {
        Identity {
            created: md.created().ok(),
            modified: md.modified().ok(),
        }
    }
}

/// Two identities are of the same file. An inode of 0 (some FUSE and network file systems) is no
/// identity: the times are left to go on (and, for a claim, length 0). On Windows the birth
/// time is the file's creation time, always given.
fn same(a: &Identity, b: &Identity) -> bool {
    fn both<T: PartialEq>(x: &Option<T>, y: &Option<T>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        }
    }
    #[cfg(unix)]
    let file = a.ino == 0 || b.ino == 0 || (a.dev == b.dev && a.ino == b.ino);
    #[cfg(not(unix))]
    let file = true;
    file && both(&a.created, &b.created) && both(&a.modified, &b.modified)
}

/// A file this code made. It is removed on drop (a panic unwinding too) unless disarmed, and only
/// when the path still holds the file made. Its handle is held until then, so that its inode is
/// not given to another file while the checks are made.
#[derive(Debug)]
struct Owned {
    path: PathBuf,
    /// `None` when the handle's metadata could not be read: then nothing can be proved ours, so
    /// nothing is removed (the path is named left behind, not ours).
    id: Option<Identity>,
    /// A claim is checked to be empty too, until it is renamed over.
    empty: bool,
    armed: bool,
    handle: Option<File>,
}

impl Owned {
    fn new(path: &Path, id: Option<Identity>, empty: bool, handle: File) -> Owned {
        Owned {
            path: path.to_path_buf(),
            id,
            empty,
            armed: true,
            handle: Some(handle),
        }
    }

    /// The path holds, now, the file this code made: not a link, a regular file, the same
    /// identity, and empty if it was a claim.
    fn is_ours(&self) -> bool {
        let (Some(id), Ok(md)) = (&self.id, fs::symlink_metadata(&self.path)) else {
            return false;
        };
        md.is_file() && same(id, &identity(&md)) && (!self.empty || md.len() == 0)
    }

    /// Removes the file if it is ours; the handle is closed after. `Some` when something stays at
    /// the path: ours that could not be removed, or a file not proved ours (left alone).
    fn remove(&mut self) -> Option<Whose> {
        if !self.armed {
            return None;
        }
        self.armed = false;
        let left = match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            _ if !self.is_ours() => Some(Whose::NotOurs),
            _ => match fs::remove_file(&self.path) {
                Ok(()) => None,
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(_) => Some(Whose::Ours),
            },
        };
        self.handle = None;
        left
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

/// Every file of one run, by position: temporary files and claims, in the order made.
#[derive(Default)]
struct Held {
    all: Vec<Owned>,
}

impl Held {
    fn add(&mut self, o: Owned) -> usize {
        self.all.push(o);
        self.all.len() - 1
    }

    fn is_ours(&self, i: usize) -> bool {
        self.all.get(i).is_some_and(Owned::is_ours)
    }

    /// Writes `bytes` whole through file `i`'s handle and flushes it to the disk.
    fn write(&mut self, i: usize, bytes: &[u8]) -> io::Result<()> {
        let Some(file) = self.all.get_mut(i).and_then(|o| o.handle.as_mut()) else {
            return Err(io::Error::other("no handle"));
        };
        file.write_all(bytes)?;
        file.flush()?;
        sync_to_disk(file)
    }

    /// Reads file `i`'s identity again from its own handle (none, and an error, if that fails).
    fn reread(&mut self, i: usize) -> io::Result<()> {
        let Some(o) = self.all.get_mut(i) else {
            return Err(io::Error::other("no handle"));
        };
        let md = o
            .handle
            .as_ref()
            .ok_or_else(|| io::Error::other("no handle"))
            .and_then(File::metadata);
        o.id = md.as_ref().map(identity).ok();
        md.map(|_| ())
    }

    /// Closes file `i`'s handle (its identity was checked while it was open).
    fn close(&mut self, i: usize) {
        if let Some(o) = self.all.get_mut(i) {
            o.handle = None;
        }
    }

    /// Temporary file `t` was renamed over claim `i`: the temporary name is gone, and the final
    /// name holds the temporary file (its identity and its open handle), no longer empty.
    fn published(&mut self, i: usize, t: usize) {
        let moved = self.all.get_mut(t).map(|t| {
            t.armed = false;
            (t.id, t.handle.take())
        });
        if let (Some((id, handle)), Some(c)) = (moved, self.all.get_mut(i)) {
            c.id = id;
            c.handle = handle;
            c.empty = false;
        }
    }

    fn disarm(&mut self) {
        for o in &mut self.all {
            o.armed = false;
        }
    }

    /// Removes everything of this run that is still ours; returns what stays at its names.
    fn remove_all(&mut self) -> Vec<LeftBehind> {
        let mut left = Vec::new();
        for o in self.all.iter_mut().rev() {
            if let Some(whose) = o.remove() {
                left.push(LeftBehind {
                    path: o.path.clone(),
                    whose,
                });
            }
        }
        left
    }
}

/// Best effort, unix only: the directory entry reaches the disk. An error is ignored (`smbfs` may
/// refuse it); Windows std cannot open a directory.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        if let Ok(d) = File::open(dir) {
            let _ = sync_to_disk(&d);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

/// Flushes `file` (or a directory's handle) to the disk: `File::sync_all`, which std on macOS makes
/// `fcntl(F_FULLFSYNC)`. On macOS, when that is refused as unsupported, plain `fsync(2)` instead
/// ([`full_or_plain`]); on other targets `sync_all` alone, unchanged.
fn sync_to_disk(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        full_or_plain(file.sync_all(), || {
            rustix::fs::fsync(file).map_err(io::Error::from)
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        file.sync_all()
    }
}

/// `ENOTSUP` on macOS (`<sys/errno.h>`); std reads it as `ErrorKind::Unsupported`, which also covers
/// `ENOSYS` and `EOPNOTSUPP`, so the number is compared, not the kind.
#[cfg(any(target_os = "macos", test))]
const MACOS_ENOTSUP: i32 = 45;

/// The flush's fallback (spec 0001 §4.1): `first` is the full flush's result; only when
/// it is `ENOTSUP` is `plain` (`fsync(2)`) called and its result returned. Any other error, or
/// success, is returned as it is. macOS `smbfs` refuses `F_FULLFSYNC` (and `F_BARRIERFSYNC`) with
/// `ENOTSUP` (45) while `fsync(2)` works there (`probes/write-beside`, A5, 2026-12-10).
#[cfg(any(target_os = "macos", test))]
fn full_or_plain(first: io::Result<()>, plain: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    match first {
        Err(e) if e.raw_os_error() == Some(MACOS_ENOTSUP) => plain(),
        other => other,
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;

    /// R8: the full flush's `ENOTSUP` is the one error that makes the plain `fsync(2)` call.
    #[test]
    fn the_flush_falls_back_on_enotsup_only() {
        let mut calls = 0;
        let r = full_or_plain(Err(io::Error::from_raw_os_error(MACOS_ENOTSUP)), || {
            calls += 1;
            Ok(())
        });
        assert!(r.is_ok());
        assert_eq!(calls, 1);

        let mut calls = 0;
        let r = full_or_plain(Err(io::Error::from_raw_os_error(MACOS_ENOTSUP)), || {
            calls += 1;
            Err(io::Error::from_raw_os_error(5))
        });
        assert_eq!(r.unwrap_err().raw_os_error(), Some(5));
        assert_eq!(calls, 1);

        let mut calls = 0;
        let r = full_or_plain(Err(io::Error::from_raw_os_error(5)), || {
            calls += 1;
            Ok(())
        });
        assert_eq!(r.unwrap_err().raw_os_error(), Some(5));
        assert_eq!(calls, 0);

        let mut calls = 0;
        let r = full_or_plain(Err(io::Error::from(io::ErrorKind::Unsupported)), || {
            calls += 1;
            Ok(())
        });
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(calls, 0);

        let mut calls = 0;
        let r = full_or_plain(Ok(()), || {
            calls += 1;
            Err(io::Error::other("not called"))
        });
        assert!(r.is_ok());
        assert_eq!(calls, 0);
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let p = std::env::temp_dir().join(format!("mdi-convert-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Dir(p)
        }

        fn p(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn names(&self) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn not_ours(p: &Path) -> LeftBehind {
        LeftBehind {
            path: p.to_path_buf(),
            whose: Whose::NotOurs,
        }
    }

    #[test]
    fn publishes_to_a_new_name_and_leaves_no_temporary_file() {
        let d = Dir::new("out-new");
        let a = d.p("a.pdf");
        let b = d.p("a.json");
        publish(&[(&a, b"pdf"), (&b, b"json")]).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"pdf");
        assert_eq!(fs::read(&b).unwrap(), b"json");
        assert_eq!(d.names(), ["a.json", "a.pdf"]);
    }

    #[test]
    fn an_empty_output_is_published() {
        let d = Dir::new("out-empty");
        let a = d.p("a");
        publish(&[(&a, b"")]).unwrap();
        assert!(fs::read(&a).unwrap().is_empty());
        assert_eq!(d.names(), ["a"]);
    }

    #[test]
    fn a_file_that_exists_is_untouched() {
        let d = Dir::new("out-file");
        let a = d.p("a.pdf");
        fs::write(&a, b"mine").unwrap();
        let e = publish(&[(&a, b"new")]).unwrap_err();
        assert!(e.is_exists());
        assert!(e.left_behind.is_empty());
        assert_eq!(fs::read(&a).unwrap(), b"mine");
        assert_eq!(d.names(), ["a.pdf"]);
    }

    #[test]
    fn a_directory_that_exists_is_untouched() {
        let d = Dir::new("out-dir");
        let a = d.p("a.pdf");
        fs::create_dir(&a).unwrap();
        fs::write(a.join("keep"), b"x").unwrap();
        let e = publish(&[(&a, b"new")]).unwrap_err();
        assert!(e.is_exists());
        assert_eq!(fs::read(a.join("keep")).unwrap(), b"x");
        assert_eq!(d.names(), ["a.pdf"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_and_a_dangling_link_are_untouched() {
        let d = Dir::new("out-link");
        let target = d.p("target");
        fs::write(&target, b"t").unwrap();
        let l = d.p("l.pdf");
        std::os::unix::fs::symlink(&target, &l).unwrap();
        let dl = d.p("dl.pdf");
        std::os::unix::fs::symlink(d.p("nowhere"), &dl).unwrap();
        for p in [&l, &dl] {
            assert!(check_absent(p).unwrap_err().is_exists());
            let e = publish(&[(p, b"new")]).unwrap_err();
            assert!(e.is_exists());
        }
        assert_eq!(fs::read(&target).unwrap(), b"t");
        assert!(!d.p("nowhere").exists());
        assert_eq!(d.names(), ["dl.pdf", "l.pdf", "target"]);
    }

    #[test]
    fn check_absent_passes_a_free_name() {
        let d = Dir::new("out-absent");
        check_absent(&d.p("free")).unwrap();
    }

    #[test]
    fn when_the_second_claim_exists_the_first_is_removed() {
        let d = Dir::new("out-second");
        let a = d.p("a.pdf");
        let b = d.p("a.json");
        fs::write(&b, b"mine").unwrap();
        let e = publish(&[(&a, b"pdf"), (&b, b"json")]).unwrap_err();
        assert!(e.is_exists());
        assert_eq!(e.path, b);
        assert_eq!(fs::read(&b).unwrap(), b"mine");
        assert_eq!(d.names(), ["a.json"]);
    }

    #[test]
    fn the_same_path_twice_is_exists_and_leaves_nothing() {
        let d = Dir::new("out-twice");
        let a = d.p("a.pdf");
        let e = publish(&[(&a, b"1"), (&a, b"2")]).unwrap_err();
        assert!(e.is_exists());
        assert!(d.names().is_empty());
    }

    #[test]
    fn a_parent_that_is_missing_or_a_file_is_an_io_error_and_leaves_nothing() {
        let d = Dir::new("out-parent");
        let ok = d.p("a.pdf");
        let missing = d.p("no/such/b.json");
        let e = publish(&[(&ok, b"1"), (&missing, b"2")]).unwrap_err();
        assert!(!e.is_exists());
        assert!(d.names().is_empty());

        let f = d.p("file");
        fs::write(&f, b"x").unwrap();
        let under = f.join("c.pdf");
        let e = publish(&[(&under, b"3")]).unwrap_err();
        assert!(!e.is_exists());
        assert_eq!(d.names(), ["file"]);
        assert_eq!(fs::read(&f).unwrap(), b"x");
    }

    #[test]
    fn a_claim_replaced_by_another_file_is_neither_renamed_over_nor_removed() {
        let d = Dir::new("out-replaced");
        let a = d.p("a.pdf");
        let other = d.p("other");
        fs::write(&other, b"").unwrap();
        let (a2, other2) = (a.clone(), other.clone());
        let e = publish_with(&[(&a, b"pdf")], 1, 0, &mut |_| {
            fs::rename(&other2, &a2).unwrap();
        })
        .unwrap_err();
        assert!(e.is_exists());
        assert_eq!(e.left_behind, [not_ours(&a)]);
        // The other file is still at the name, and no temporary file is left.
        assert_eq!(d.names(), ["a.pdf"]);
        assert!(fs::read(&a).unwrap().is_empty());
    }

    #[test]
    fn a_claim_that_was_written_to_is_not_ours_any_more() {
        let d = Dir::new("out-written");
        let a = d.p("a.pdf");
        let a2 = a.clone();
        let e = publish_with(&[(&a, b"pdf")], 1, 0, &mut |_| {
            fs::write(&a2, b"someone else").unwrap();
        })
        .unwrap_err();
        assert!(e.is_exists());
        assert_eq!(fs::read(&a).unwrap(), b"someone else");
        assert_eq!(d.names(), ["a.pdf"]);
    }

    #[test]
    fn taken_temporary_names_are_passed_over() {
        let d = Dir::new("out-taken");
        for k in 0..5 {
            fs::write(d.p(&format!(".mdi-convert-9-{k}.tmp")), b"theirs").unwrap();
        }
        let a = d.p("a.pdf");
        publish_with(&[(&a, b"pdf")], 9, 0, &mut |_| {}).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"pdf");
        for k in 0..5 {
            assert_eq!(
                fs::read(d.p(&format!(".mdi-convert-9-{k}.tmp"))).unwrap(),
                b"theirs"
            );
        }
    }

    #[test]
    fn a_hundred_taken_temporary_names_is_an_io_error_and_removes_nothing_of_theirs() {
        let d = Dir::new("out-hundred");
        for k in 0..TEMP_TRIES {
            fs::write(d.p(&format!(".mdi-convert-9-{k}.tmp")), b"theirs").unwrap();
        }
        let a = d.p("a.pdf");
        let e = publish_with(&[(&a, b"pdf")], 9, 0, &mut |_| {}).unwrap_err();
        assert!(!e.is_exists());
        assert_eq!(d.names().len(), TEMP_TRIES as usize);
        assert!(!a.exists());
        assert_eq!(fs::read(d.p(".mdi-convert-9-3.tmp")).unwrap(), b"theirs");
    }

    #[test]
    fn two_outputs_get_two_temporary_names() {
        let d = Dir::new("out-two-temps");
        // Names 0 is taken: the first output takes 1, the second 2.
        fs::write(d.p(".mdi-convert-9-0.tmp"), b"theirs").unwrap();
        let (a, b) = (d.p("a"), d.p("b"));
        publish_with(&[(&a, b"1"), (&b, b"2")], 9, 0, &mut |_| {}).unwrap();
        assert_eq!(d.names(), [".mdi-convert-9-0.tmp", "a", "b"]);
    }

    #[test]
    fn the_guard_removes_only_what_is_ours_on_drop() {
        let d = Dir::new("out-guard");
        let p = d.p("t.tmp");
        let f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .unwrap();
        let id = identity(&f.metadata().unwrap());
        drop(Owned::new(&p, Some(id), true, f));
        assert!(!p.exists());

        // A different file at the name stays.
        let f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .unwrap();
        let id = identity(&f.metadata().unwrap());
        let q = d.p("q");
        fs::write(&q, b"").unwrap();
        fs::rename(&q, &p).unwrap(); // replaces ours: same name, another file
        let mut o = Owned::new(&p, Some(id), true, f);
        assert_eq!(o.remove(), Some(Whose::NotOurs));
        assert!(p.exists());

        // An unknown identity removes nothing, and says so.
        let mut o = Owned::new(&p, None, false, File::open(&p).unwrap());
        assert_eq!(o.remove(), Some(Whose::NotOurs));
        assert!(p.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_guard_never_follows_a_link() {
        let d = Dir::new("out-guard-link");
        let target = d.p("target");
        fs::write(&target, b"").unwrap();
        let id = identity(&fs::metadata(&target).unwrap());
        let l = d.p("l");
        std::os::unix::fs::symlink(&target, &l).unwrap();
        drop(Owned::new(&l, Some(id), true, File::open(&target).unwrap()));
        assert!(target.exists());
        assert!(fs::symlink_metadata(&l).is_ok());
    }

    /// N3: another process deletes our claim and makes its own empty file at the name. Linux
    /// gives it the claim's inode number when the claim's inode is free; ours is held open, so it
    /// is not, and the file is told apart. Neither renamed over nor removed; named, not ours.
    #[cfg(unix)]
    #[test]
    fn a_claim_deleted_and_made_again_at_its_name_is_not_ours() {
        use std::os::unix::fs::MetadataExt;
        let d = Dir::new("out-reused");
        let a = d.p("a.pdf");
        let a2 = a.clone();
        let mut theirs = None;
        let e = publish_with(&[(&a, b"pdf")], 1, 0, &mut |_| {
            fs::remove_file(&a2).unwrap();
            let f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&a2)
                .unwrap();
            theirs = Some(f.metadata().unwrap().ino());
        })
        .unwrap_err();
        assert!(e.is_exists());
        assert_eq!(e.path, a);
        assert_eq!(e.left_behind, [not_ours(&a)]);
        assert_eq!(d.names(), ["a.pdf"]);
        let md = fs::symlink_metadata(&a).unwrap();
        assert_eq!(md.len(), 0);
        assert_eq!(Some(md.ino()), theirs);
    }

    /// N4: the first output is already renamed into place when the second claim is found replaced:
    /// the first is rolled back (it is ours: the temporary file's identity), the other file stays.
    #[test]
    fn an_output_already_renamed_is_rolled_back_when_a_later_claim_is_not_ours() {
        let d = Dir::new("out-rollback");
        let a = d.p("a.pdf");
        let b = d.p("a.json");
        let other = d.p("other");
        fs::write(&other, b"").unwrap();
        let (b2, other2) = (b.clone(), other.clone());
        let e = publish_with(&[(&a, b"pdf"), (&b, b"json")], 1, 0, &mut |i| {
            if i == 1 {
                fs::rename(&other2, &b2).unwrap();
            }
        })
        .unwrap_err();
        assert!(e.is_exists());
        assert_eq!(e.path, b);
        assert_eq!(e.left_behind, [not_ours(&b)]);
        assert_eq!(d.names(), ["a.json"]);
        assert!(fs::read(&b).unwrap().is_empty());
    }

    /// The first output is renamed into place, then another file takes its name, then the second
    /// output's rename is refused: the first is not removed (the path holds another file), and the
    /// error names the second.
    #[test]
    fn an_output_renamed_then_replaced_is_not_removed_when_the_next_rename_fails() {
        let d = Dir::new("out-rollback-replaced");
        let a = d.p("a.pdf");
        let b = d.p("a.json");
        let tmp_b = d.p(".mdi-convert-1-1.tmp");
        let other = d.p("other");
        fs::write(&other, b"theirs").unwrap();
        let (a2, other2, tmp2) = (a.clone(), other.clone(), tmp_b.clone());
        let e = publish_with(&[(&a, b"pdf"), (&b, b"json")], 1, 0, &mut |i| {
            if i == 1 {
                fs::rename(&other2, &a2).unwrap();
                fs::remove_file(&tmp2).unwrap();
                fs::write(&tmp2, b"theirs too").unwrap();
            }
        })
        .unwrap_err();
        assert_eq!(e.path, tmp_b);
        assert_eq!(e.left_behind, [not_ours(&a), not_ours(&tmp_b)]);
        assert_eq!(fs::read(&a).unwrap(), b"theirs");
        assert_eq!(fs::read(&tmp_b).unwrap(), b"theirs too");
        assert!(!b.exists());
    }

    /// N9: the temporary file is checked before it is renamed: another file at its name is
    /// neither renamed into place nor removed.
    #[test]
    fn a_temporary_file_replaced_is_not_renamed_into_place() {
        let d = Dir::new("out-temp-replaced");
        let a = d.p("a.pdf");
        let tmp = d.p(".mdi-convert-1-0.tmp");
        let tmp2 = tmp.clone();
        let e = publish_with(&[(&a, b"pdf")], 1, 0, &mut |_| {
            fs::remove_file(&tmp2).unwrap();
            fs::write(&tmp2, b"theirs").unwrap();
        })
        .unwrap_err();
        assert!(!e.is_exists());
        assert_eq!(e.path, tmp);
        assert_eq!(e.left_behind, [not_ours(&tmp)]);
        assert_eq!(d.names(), [".mdi-convert-1-0.tmp"]);
        assert_eq!(fs::read(&tmp).unwrap(), b"theirs");
    }
}

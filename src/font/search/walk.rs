//! The walk of the font search (spec 0001 §3b, "The search"; §8, "Font search (3b)"): the entries
//! of a directory in byte order of their names, directories by depth first, at most 8 deep; a link
//! to a directory is not followed; regular files named `.ttf`, `.otf`, `.ttc`, `.otc` (any case).

use std::ffi::OsString;
use std::fs;
use std::path::Path;

use super::Limits;

/// The file names the search opens, matched in any case.
const KINDS: [&[u8]; 4] = [b".ttf", b".otf", b".ttc", b".otc"];

/// Whether a file of this name is opened: it ends in one of [`KINDS`], in any case, after at least
/// one other byte.
pub(super) fn is_font_name(name: &[u8]) -> bool {
    KINDS.iter().any(|kind| {
        name.len() > kind.len()
            && name
                .get(name.len() - kind.len()..)
                .is_some_and(|end| end.eq_ignore_ascii_case(kind))
    })
}

/// What the walk does after a file: go on, or stop the whole search (a total of §8 is spent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flow {
    /// Go on.
    Go,
    /// Stop: no entry is read after this one.
    Stop,
}

/// One walk over the search's directories, with its count of entries.
pub(super) struct Walker<'l> {
    limits: &'l Limits,
    /// Directory entries read so far (§8: 100 000 in all).
    entries: u64,
    /// A limit left something out.
    cut: bool,
    /// A total was spent: nothing more is read.
    stopped: bool,
}

impl<'l> Walker<'l> {
    pub(super) fn new(limits: &'l Limits) -> Walker<'l> {
        Walker {
            limits,
            entries: 0,
            cut: false,
            stopped: false,
        }
    }

    /// Whether a limit left something out: a directory past 8 deep, or a total spent.
    pub(super) fn cut(&self) -> bool {
        self.cut
    }

    /// Whether the walk has stopped: nothing more is read.
    pub(super) fn stopped(&self) -> bool {
        self.stopped
    }

    /// Walks `root` (depth 0; opened as given, a link too), calling `file` on each font file in
    /// order. A root that cannot be read gives nothing.
    pub(super) fn root(&mut self, root: &Path, file: &mut dyn FnMut(&Path) -> Flow) {
        self.dir(root, 0, file);
    }

    fn dir(&mut self, dir: &Path, depth: u32, file: &mut dyn FnMut(&Path) -> Flow) {
        if self.stopped {
            return;
        }
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        // The 100 001st entry is not read: the search stops there (§8), nothing of this directory
        // is opened.
        let mut names: Vec<OsString> = Vec::new();
        for entry in read {
            if self.entries >= self.limits.entries {
                self.cut = true;
                self.stopped = true;
                return;
            }
            self.entries += 1;
            if let Ok(entry) = entry {
                names.push(entry.file_name());
            }
        }
        names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
        for name in names {
            if self.stopped {
                return;
            }
            let path = dir.join(&name);
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let kind = meta.file_type();
            if kind.is_dir() {
                if depth >= self.limits.depth {
                    self.cut = true;
                } else {
                    self.dir(&path, depth + 1, file);
                }
            } else if is_font_name(name.as_encoded_bytes())
                && (kind.is_file()
                    || kind.is_symlink() && fs::metadata(&path).is_ok_and(|m| m.is_file()))
                && file(&path) == Flow::Stop
            {
                self.cut = true;
                self.stopped = true;
            }
        }
    }
}

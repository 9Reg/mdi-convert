//! A reader for the compound files (OLE2) inside tags 37680 and 37686 (MDI-FORMAT §15), over a `&[u8]`.
//!
//! Version 3 only (512-byte sectors), no DIFAT sectors. Every number is checked before it is used;
//! every fault is an [`Ole2Error`], which the caller maps: tag 37680 to `blct-dict` (or the document's
//! fonts missing), tag 37686 to "the marks are unread".
//!
//! One visited bit for each sector of the whole file is shared by every chain read (the FAT sectors
//! are marked first), so all chains together read each sector once; the mini sectors have one set
//! of their own, shared by every mini chain. [`Ole2::rewind`] puts both back as `open` left them,
//! so that each reader of one opened file (tag 37680's fonts, then its `DICT`) has its own set, as
//! if it had opened the file itself (spec 0001 §8).

use std::fmt;

use crate::bytes::{slice, u16_at, u32_at};
use crate::limits::{
    MAX_OLE2_BYTES, MAX_OLE2_ENTRIES, MAX_OLE2_FAT_SECTORS, MINI_CUTOFF, MINI_SECTOR, SECTOR,
};

const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
/// The first six bytes of the `DICT` stream (MDI-FORMAT §12).
const DICT_START: [u8; 6] = [0x96, 0x00, b'D', b'I', b'C', b'T'];
/// `InkStream` in UTF-16LE with its zero: 20 bytes.
const INK_NAME: [u8; 20] = *b"I\0n\0k\0S\0t\0r\0e\0a\0m\0\0\0";

/// What went wrong, in broad classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ole2Kind {
    /// The file is over the 7 MiB cap.
    TooLarge,
    /// The file is shorter than the header, one FAT sector and one directory sector.
    TooShort,
    /// A header field is not the accepted value.
    Header,
    /// The FAT list names a sector wrongly.
    Fat,
    /// A chain leaves the file, loops, shares a sector, or has the wrong length.
    Chain,
    /// A directory entry is wrong, or there are too many.
    Directory,
    /// The stream wanted is not there.
    Missing,
    /// Two streams are wanted and only one may be.
    Ambiguous,
    /// A stream's start or size is out of bounds.
    Stream,
}

/// A fault in a compound file: the class, the field and the value met (never text out of the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ole2Error {
    /// The class of fault.
    pub kind: Ole2Kind,
    /// The field or place.
    pub field: &'static str,
    /// The value met there.
    pub value: u64,
}

impl fmt::Display for Ole2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ole2 {:?}: {} = {}", self.kind, self.field, self.value)
    }
}

impl std::error::Error for Ole2Error {}

fn err(kind: Ole2Kind, field: &'static str, value: u64) -> Ole2Error {
    Ole2Error { kind, field, value }
}

/// A directory entry that is a stream (type 2). `Debug` leaves the name out: it is the file's text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    /// Position in the directory.
    pub index: usize,
    /// Size in bytes.
    pub size: u64,
    start: u32,
    name_len: u16,
    name: [u8; 64],
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream")
            .field("index", &self.index)
            .field("size", &self.size)
            .field("start", &self.start)
            .field("name_len", &self.name_len)
            .finish()
    }
}

impl Stream {
    /// The name's bytes as written (UTF-16LE, with its zero).
    #[must_use]
    pub fn name_bytes(&self) -> &[u8] {
        self.name.get(..usize::from(self.name_len)).unwrap_or(&[])
    }
}

/// An opened compound file: header, FAT, directory, mini FAT and mini stream read; streams not yet.
/// `Debug` shows sizes, never bytes.
pub struct Ole2<'a> {
    data: &'a [u8],
    /// Whole sectors in the file.
    sectors: u64,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini_stream: Vec<u8>,
    visited: Vec<bool>,
    /// `visited` as `open` left it (the FAT's, the directory's, the mini FAT's and the mini
    /// stream's sectors), for [`Ole2::rewind`].
    opened: Vec<bool>,
    mini_visited: Vec<bool>,
    streams: Vec<Stream>,
}

#[cfg(test)]
thread_local! {
    /// How many times [`Ole2::open`] ran on this thread: the tests' count of "opened once a file".
    static OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The tests' count of [`Ole2::open`] calls on this thread.
#[cfg(test)]
pub(crate) fn opens() -> usize {
    OPENS.with(std::cell::Cell::get)
}

impl fmt::Debug for Ole2<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ole2")
            .field("bytes", &self.data.len())
            .field("sectors", &self.sectors)
            .field("fat_entries", &self.fat.len())
            .field("mini_fat_entries", &self.mini_fat.len())
            .field("mini_stream_bytes", &self.mini_stream.len())
            .field("streams", &self.streams.len())
            .finish()
    }
}

impl<'a> Ole2<'a> {
    /// Reads the header, the FAT, the directory, the mini FAT and the mini stream.
    ///
    /// # Errors
    ///
    /// An [`Ole2Error`] for any fault of MDI-FORMAT §15.
    pub fn open(data: &'a [u8]) -> Result<Ole2<'a>, Ole2Error> {
        #[cfg(test)]
        OPENS.with(|n| n.set(n.get() + 1));
        let len = data.len() as u64;
        if len > MAX_OLE2_BYTES {
            return Err(err(Ole2Kind::TooLarge, "length", len));
        }
        if len < 3 * SECTOR {
            return Err(err(Ole2Kind::TooShort, "length", len));
        }
        let short = || err(Ole2Kind::TooShort, "header", len);
        if slice(data, 0, 8).ok_or_else(short)? != SIGNATURE {
            return Err(err(Ole2Kind::Header, "signature", 0));
        }
        let u16h = |off: u64| u16_at(data, off).ok_or_else(short);
        let u32h = |off: u64| u32_at(data, off).ok_or_else(short);
        for (field, off, want) in [
            ("major version", 26, 3),
            ("byte order", 28, 0xFFFE),
            ("sector shift", 30, 9),
            ("mini sector shift", 32, 6),
        ] {
            let v = u16h(off)?;
            if v != want {
                return Err(err(Ole2Kind::Header, field, u64::from(v)));
            }
        }
        if u32h(56)? != 4096 {
            return Err(err(Ole2Kind::Header, "mini cutoff", u64::from(u32h(56)?)));
        }
        let sectors = len / SECTOR - 1;
        let fat_count = u32h(44)?;
        if !(1..=MAX_OLE2_FAT_SECTORS).contains(&fat_count) {
            return Err(err(Ole2Kind::Header, "FAT sectors", u64::from(fat_count)));
        }
        if u32h(68)? != END_OF_CHAIN {
            return Err(err(
                Ole2Kind::Header,
                "first DIFAT sector",
                u64::from(u32h(68)?),
            ));
        }
        if u32h(72)? != 0 {
            return Err(err(Ole2Kind::Header, "DIFAT sectors", u64::from(u32h(72)?)));
        }
        let dir_start = u32h(48)?;
        if u64::from(dir_start) >= sectors {
            return Err(err(
                Ole2Kind::Header,
                "first directory sector",
                u64::from(dir_start),
            ));
        }
        let mini_start = u32h(60)?;
        let mini_count = u32h(64)?;
        if u64::from(mini_count) > sectors {
            return Err(err(
                Ole2Kind::Header,
                "mini FAT sectors",
                u64::from(mini_count),
            ));
        }

        let mut ole = Ole2 {
            data,
            sectors,
            fat: Vec::new(),
            mini_fat: Vec::new(),
            mini_stream: Vec::new(),
            visited: vec![false; usize::try_from(sectors).map_err(|_| short())?],
            opened: Vec::new(),
            mini_visited: Vec::new(),
            streams: Vec::new(),
        };
        ole.read_fat(fat_count)?;
        ole.read_directory(dir_start)?;
        ole.read_mini_fat(mini_start, mini_count)?;
        ole.opened.clone_from(&ole.visited);
        Ok(ole)
    }

    /// Forgets the streams read so far: every sector and mini sector a stream's chain marked is
    /// unmarked, and those `open` marked stay. A reader of the file that rewinds first meets the
    /// sectors as a fresh `open` would; within one reader each sector is still read once.
    pub fn rewind(&mut self) {
        self.visited.clone_from(&self.opened);
        self.mini_visited.fill(false);
    }

    fn sector(&self, i: u64) -> Option<&'a [u8]> {
        if i >= self.sectors {
            return None;
        }
        slice(self.data, (i.checked_add(1)?).checked_mul(SECTOR)?, SECTOR)
    }

    /// The FAT sectors of the header's list: the first `count` below the sector count and all different.
    fn read_fat(&mut self, count: u32) -> Result<(), Ole2Error> {
        for k in 0..u64::from(count) {
            let s =
                u32_at(self.data, 76 + 4 * k).ok_or_else(|| err(Ole2Kind::Fat, "FAT list", k))?;
            let slot = usize::try_from(s)
                .ok()
                .and_then(|i| self.visited.get_mut(i))
                .ok_or_else(|| err(Ole2Kind::Fat, "FAT sector outside the file", u64::from(s)))?;
            if std::mem::replace(slot, true) {
                return Err(err(Ole2Kind::Fat, "FAT sector named twice", u64::from(s)));
            }
            let sector = self
                .sector(u64::from(s))
                .ok_or_else(|| err(Ole2Kind::Fat, "FAT sector outside the file", u64::from(s)))?;
            self.fat.extend(
                sector
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c)),
            );
        }
        Ok(())
    }

    /// Follows a chain of the FAT from `start`, marking each sector; returns the sector numbers.
    fn chain(&mut self, start: u32, field: &'static str) -> Result<Vec<u32>, Ole2Error> {
        let mut out = Vec::new();
        let mut s = start;
        while s != END_OF_CHAIN {
            let bad = |v: u32| err(Ole2Kind::Chain, field, u64::from(v));
            let i = usize::try_from(s).map_err(|_| bad(s))?;
            let next = *self.fat.get(i).ok_or_else(|| bad(s))?;
            let seen = self.visited.get_mut(i).ok_or_else(|| bad(s))?;
            if std::mem::replace(seen, true) {
                return Err(bad(s));
            }
            out.push(s);
            s = next;
        }
        Ok(out)
    }

    /// The bytes of the sectors in `list`, whole, in order.
    fn gather(&self, list: &[u32]) -> Result<Vec<u8>, Ole2Error> {
        let mut out = Vec::with_capacity(list.len().saturating_mul(SECTOR as usize));
        for &s in list {
            let b = self
                .sector(u64::from(s))
                .ok_or_else(|| err(Ole2Kind::Chain, "sector outside the file", u64::from(s)))?;
            out.extend_from_slice(b);
        }
        Ok(out)
    }

    fn read_directory(&mut self, start: u32) -> Result<(), Ole2Error> {
        let list = self.chain(start, "directory")?;
        let entries = (list.len() as u64) * (SECTOR / 128);
        if entries > MAX_OLE2_ENTRIES {
            return Err(err(Ole2Kind::Directory, "entries", entries));
        }
        let dir = self.gather(&list)?;
        let mut root: Option<(u32, u64)> = None;
        for (index, e) in dir.as_chunks::<128>().0.iter().enumerate() {
            let at = |o: u64| u32_at(e, o).unwrap_or(0);
            let e: &[u8] = e;
            let ty = e.get(66).copied().unwrap_or(0);
            let name_len = u16_at(e, 64).unwrap_or(0);
            match ty {
                0 => continue,
                1 | 2 | 5 => {
                    if !name_len.is_multiple_of(2) || !(2..=64).contains(&name_len) {
                        return Err(err(Ole2Kind::Directory, "name length", u64::from(name_len)));
                    }
                }
                other => return Err(err(Ole2Kind::Directory, "entry type", u64::from(other))),
            }
            if (index == 0) != (ty == 5) {
                return Err(err(Ole2Kind::Directory, "root entry", index as u64));
            }
            let (start, size) = (at(116), u64::from(at(120)));
            if ty == 5 {
                root = Some((start, size));
            } else if ty == 2 {
                let mut name = [0u8; 64];
                let src = e.get(..64).unwrap_or(&[]);
                if let Some(d) = name.get_mut(..src.len()) {
                    d.copy_from_slice(src);
                }
                self.streams.push(Stream {
                    index,
                    size,
                    start,
                    name_len,
                    name,
                });
            }
        }
        let (rstart, rsize) = root.ok_or_else(|| err(Ole2Kind::Directory, "root entry", 0))?;
        if rsize % MINI_SECTOR != 0 {
            return Err(err(Ole2Kind::Directory, "mini stream size", rsize));
        }
        if rsize > 0 {
            let chain = self.chain(rstart, "mini stream")?;
            if (chain.len() as u64) < rsize.div_ceil(SECTOR) {
                return Err(err(
                    Ole2Kind::Chain,
                    "mini stream chain",
                    chain.len() as u64,
                ));
            }
            let mut bytes = self.gather(&chain)?;
            bytes.truncate(usize::try_from(rsize).unwrap_or(0));
            self.mini_stream = bytes;
        }
        Ok(())
    }

    fn read_mini_fat(&mut self, start: u32, count: u32) -> Result<(), Ole2Error> {
        if count == 0 {
            return Ok(());
        }
        let list = self.chain(start, "mini FAT")?;
        if list.len() as u64 != u64::from(count) {
            return Err(err(Ole2Kind::Chain, "mini FAT chain", list.len() as u64));
        }
        let bytes = self.gather(&list)?;
        self.mini_fat = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        self.mini_visited = vec![false; self.mini_fat.len()];
        Ok(())
    }

    /// Every stream (type 2 entry), in directory order.
    #[must_use]
    pub fn streams(&self) -> &[Stream] {
        &self.streams
    }

    /// The first `n` bytes of a stream, from its start sector alone (or mini sector: 64 bytes);
    /// no sector is marked. A stream under `n` bytes gives `None`; a start out of bounds, or an `n`
    /// that its first sector cannot hold (so the read would run into the next), is a fault.
    ///
    /// # Errors
    ///
    /// A start sector or mini sector outside its table or stream, or `n` over the sector's size.
    pub fn peek(&self, s: &Stream, n: u64) -> Result<Option<&[u8]>, Ole2Error> {
        if s.size < n {
            return Ok(None);
        }
        let bad = || err(Ole2Kind::Stream, "start sector", u64::from(s.start));
        let k = u64::from(s.start);
        let mini = s.size < MINI_CUTOFF;
        if n > if mini { MINI_SECTOR } else { SECTOR } {
            return Err(err(Ole2Kind::Stream, "peek length", n));
        }
        if mini {
            let in_table = usize::try_from(k).is_ok_and(|i| i < self.mini_fat.len());
            let from = k.checked_mul(MINI_SECTOR).ok_or_else(bad)?;
            let to = from.checked_add(MINI_SECTOR).ok_or_else(bad)?;
            if !in_table || to > self.mini_stream.len() as u64 {
                return Err(bad());
            }
            Ok(slice(&self.mini_stream, from, n))
        } else {
            let in_table = usize::try_from(k).is_ok_and(|i| i < self.fat.len());
            if !in_table {
                return Err(bad());
            }
            let sector = self.sector(k).ok_or_else(bad)?;
            Ok(sector.get(..usize::try_from(n).map_err(|_| bad())?))
        }
    }

    /// Reads the whole of a stream. The chain's length is compared with the size before a byte is
    /// copied. A stream can be read once: its sectors stay marked, until [`Ole2::rewind`].
    ///
    /// # Errors
    ///
    /// A fault of the chain: outside the file, looping, shared with another, or the wrong length.
    pub fn read(&mut self, s: &Stream) -> Result<Vec<u8>, Ole2Error> {
        if s.size == 0 {
            return Ok(Vec::new());
        }
        let size = usize::try_from(s.size).map_err(|_| err(Ole2Kind::Stream, "size", s.size))?;
        if s.size >= MINI_CUTOFF {
            let list = self.chain(s.start, "stream")?;
            if list.len() as u64 != s.size.div_ceil(SECTOR) {
                return Err(err(Ole2Kind::Chain, "stream chain", list.len() as u64));
            }
            let mut bytes = self.gather(&list)?;
            bytes.truncate(size);
            return Ok(bytes);
        }
        let mut list = Vec::new();
        let mut k = s.start;
        while k != END_OF_CHAIN {
            let bad = |v: u32| err(Ole2Kind::Chain, "mini stream chain", u64::from(v));
            let i = usize::try_from(k).map_err(|_| bad(k))?;
            let next = *self.mini_fat.get(i).ok_or_else(|| bad(k))?;
            let seen = self.mini_visited.get_mut(i).ok_or_else(|| bad(k))?;
            if std::mem::replace(seen, true) {
                return Err(bad(k));
            }
            list.push(i);
            k = next;
        }
        if list.len() as u64 != s.size.div_ceil(MINI_SECTOR) {
            return Err(err(Ole2Kind::Chain, "mini chain", list.len() as u64));
        }
        let mut out = Vec::with_capacity(list.len().saturating_mul(MINI_SECTOR as usize));
        for i in list {
            let from = (i as u64) * MINI_SECTOR;
            let b = slice(&self.mini_stream, from, MINI_SECTOR).ok_or_else(|| {
                err(
                    Ole2Kind::Chain,
                    "mini sector outside the mini stream",
                    i as u64,
                )
            })?;
            out.extend_from_slice(b);
        }
        out.truncate(size);
        Ok(out)
    }

    /// The `DICT` stream of tag 37680: the one stream whose first six bytes are `96 00 44 49 43 54`.
    ///
    /// # Errors
    ///
    /// `Missing` for none, `Ambiguous` for two or more, or the fault of a peek or the read.
    pub fn read_dict(&mut self) -> Result<Vec<u8>, Ole2Error> {
        let mut found: Option<Stream> = None;
        for s in &self.streams {
            if self.peek(s, 6)? == Some(&DICT_START[..]) {
                if found.is_some() {
                    return Err(err(Ole2Kind::Ambiguous, "DICT streams", 2));
                }
                found = Some(*s);
            }
        }
        let s = found.ok_or_else(|| err(Ole2Kind::Missing, "DICT streams", 0))?;
        self.read(&s)
    }

    /// The `InkStream` of tag 37686: the one stream of that name (compared byte for byte).
    ///
    /// # Errors
    ///
    /// `Missing` for none, `Ambiguous` for two or more, or the fault of the read.
    pub fn read_ink_stream(&mut self) -> Result<Vec<u8>, Ole2Error> {
        let mut named = self.streams.iter().filter(|s| s.name_bytes() == INK_NAME);
        let first = named.next().copied();
        if named.next().is_some() {
            return Err(err(Ole2Kind::Ambiguous, "InkStream entries", 2));
        }
        let s = first.ok_or_else(|| err(Ole2Kind::Missing, "InkStream entries", 0))?;
        self.read(&s)
    }
}

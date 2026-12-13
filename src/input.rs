//! Reading the input whole (spec 0001 §8, "How the input is read").
//!
//! The file is read into memory once; every later step reads only that copy. At most `cap + 1`
//! bytes are read, so a file over the cap is handed on as `cap + 1` bytes and refused by the
//! container as `too-large`. The buffer is reserved once from the file's length and, if the file
//! turns out longer (it grew while read), enlarged in fixed steps up to `cap + 1` and never by
//! doubling: a file that keeps growing never costs twice the cap. A reservation that fails is an
//! error (the input does not fit), not an abort. Never a memory map, never a read by range.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// The bytes asked of the file at a time.
const CHUNK: usize = 64 * 1024;
/// The least a full buffer is enlarged by, so a growing file is not read in tiny steps.
const GROW_STEP: usize = 16 * 1024 * 1024;

/// Reads the file at `path` whole, at most `cap + 1` bytes (spec 0001 §8).
///
/// Only a regular file is read (a link to one is followed): a directory, a FIFO, a device or a
/// socket is an error (`ErrorKind::InvalidInput`), told before it is opened (a FIFO's open would
/// wait for a writer) and again on the opened handle (the name may have changed between). A buffer
/// that cannot be reserved is an error too (`ErrorKind::OutOfMemory`).
pub fn read(path: &Path, cap: u64) -> io::Result<Vec<u8>> {
    regular(&fs::metadata(path)?)?;
    let mut file = File::open(path)?;
    let md = file.metadata()?;
    regular(&md)?;
    let limit = usize::try_from(cap.saturating_add(1)).unwrap_or(usize::MAX);
    let hint = usize::try_from(md.len()).unwrap_or(usize::MAX);
    read_from(&mut file, hint, limit, CHUNK, GROW_STEP)
}

fn regular(md: &fs::Metadata) -> io::Result<()> {
    if md.is_file() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ))
    }
}

/// Reads `r` to its end or to `limit` bytes. The buffer is reserved once for `hint` bytes (+ 1) and,
/// if it fills, enlarged by at least `grow` bytes at a time, exactly, never past `limit`. `chunk`
/// is the bytes asked of `r` at a time.
fn read_from(
    r: &mut impl Read,
    hint: usize,
    limit: usize,
    chunk: usize,
    grow: usize,
) -> io::Result<Vec<u8>> {
    let mut buf: Vec<u8> = Vec::new();
    // One more than the length, so a file that grew is told by a read that returns bytes.
    reserve(&mut buf, hint.saturating_add(1).min(limit))?;
    let mut slot_buf = vec![0u8; chunk.max(1)];
    while buf.len() < limit {
        let want = slot_buf.len().min(limit - buf.len());
        let Some(slot) = slot_buf.get_mut(..want) else {
            break;
        };
        let n = match r.read(slot) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let Some(got) = slot.get(..n) else { break };
        if buf.capacity() - buf.len() < n {
            let step = grow.max(n).min(limit - buf.len());
            reserve(&mut buf, step)?;
        }
        buf.extend_from_slice(got);
    }
    Ok(buf)
}

/// Makes room for `more` bytes beyond the length, exactly, or says it does not fit.
fn reserve(buf: &mut Vec<u8>, more: usize) -> io::Result<()> {
    buf.try_reserve_exact(more).map_err(|_| {
        io::Error::new(
            io::ErrorKind::OutOfMemory,
            "the input does not fit in memory",
        )
    })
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
    use std::path::PathBuf;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let p = std::env::temp_dir().join(format!("mdi-convert-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_over_the_cap_is_read_to_cap_plus_one() {
        let d = Dir::new("input-over");
        let p = d.0.join("big");
        std::fs::write(&p, [7u8; 100]).unwrap();
        assert_eq!(read(&p, 16).unwrap(), vec![7u8; 17]);
    }

    #[test]
    fn a_file_of_exactly_the_cap_is_read_whole() {
        let d = Dir::new("input-exact");
        let p = d.0.join("f");
        std::fs::write(&p, [1u8; 16]).unwrap();
        assert_eq!(read(&p, 16).unwrap(), vec![1u8; 16]);
    }

    #[test]
    fn a_file_under_the_cap_and_an_empty_one() {
        let d = Dir::new("input-under");
        let p = d.0.join("f");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(read(&p, 16).unwrap(), b"abc");
        std::fs::write(&p, b"").unwrap();
        assert!(read(&p, 16).unwrap().is_empty());
    }

    #[test]
    fn a_file_larger_than_one_chunk_is_read_whole() {
        let d = Dir::new("input-chunks");
        let p = d.0.join("f");
        let data: Vec<u8> = (0..(CHUNK * 3 + 5)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&p, &data).unwrap();
        assert_eq!(read(&p, u64::MAX / 2).unwrap(), data);
        // And cut at a cap that falls inside the second chunk.
        let cap = (CHUNK + 10) as u64;
        assert_eq!(read(&p, cap).unwrap(), data[..CHUNK + 11]);
    }

    #[test]
    fn the_buffer_is_not_doubled() {
        let d = Dir::new("input-cap");
        let p = d.0.join("f");
        std::fs::write(&p, vec![0u8; CHUNK * 2]).unwrap();
        let v = read(&p, u64::MAX / 2).unwrap();
        assert_eq!(v.len(), CHUNK * 2);
        assert!(v.capacity() <= CHUNK * 2 + 1);
    }

    #[test]
    fn a_directory_and_a_missing_file_fail() {
        let d = Dir::new("input-dir");
        assert_eq!(
            read(&d.0, 16).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let e = read(&d.0.join("none"), 16).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_reservation_that_cannot_be_made_is_an_error() {
        let mut v: Vec<u8> = Vec::new();
        let e = reserve(&mut v, usize::MAX).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::OutOfMemory);
    }

    /// N1: a device is not read (it would be read to the cap), a FIFO not opened (its open waits
    /// for a writer).
    #[cfg(unix)]
    #[test]
    fn a_device_and_a_fifo_are_not_read() {
        let e = read(Path::new("/dev/zero"), 16).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        let d = Dir::new("input-fifo");
        let fifo = d.0.join("fifo");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        let e = read(&fifo, 16).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }

    /// N5: a reader longer than its length hint makes the buffer grow, in steps of `grow`, never
    /// by doubling, and never past the limit.
    #[test]
    fn a_reader_longer_than_its_hint_grows_by_steps_not_doubling() {
        let data: Vec<u8> = (0..100u8).collect();
        let v = read_from(&mut data.as_slice(), 0, usize::MAX, 4, 8).unwrap();
        assert_eq!(v, data);
        assert!(v.capacity() <= v.len() + 8, "capacity {}", v.capacity());
        let v = read_from(&mut data.as_slice(), 0, 50, 4, 8).unwrap();
        assert_eq!(v, data[..50]);
        assert!(v.capacity() <= 50, "capacity {}", v.capacity());
        // A hint short by one chunk: one step.
        let v = read_from(&mut data.as_slice(), 96, usize::MAX, 4, 8).unwrap();
        assert_eq!(v, data);
        assert!(v.capacity() <= 97 + 8, "capacity {}", v.capacity());
    }
}

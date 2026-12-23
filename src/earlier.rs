//! The moment of an earlier output (spec 0001 §6.2, `--as-earlier`): read from a PDF this program
//! made, so that a conversion can be written again, byte for byte.
//!
//! The file is as hostile as an input: it is searched in pieces, never held whole nor parsed, and
//! anything but what the writer writes gives no moment.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use crate::date::Moment;
use crate::open::open_without_following;

/// The largest file read; a larger one gives no moment (spec 0001 §8). Past the largest PDF the writer
/// makes: 2.5 GiB of streams (row "PDF output"), and what stands around them.
const MAX_BYTES: u64 = 3 * 1024 * 1024 * 1024;
/// The bytes asked of the file at a time.
const PIECE: usize = 64 * 1024;

/// What the writer writes, in Info: the key, `(D:`, the 14 digits of the moment, and `Z)`.
const KEY: &[u8] = b"/ModDate";
const OPEN: &[u8] = b"(D:";
const DIGITS: usize = 14;
const CLOSE: &[u8] = b"Z)";
const FORM: usize = KEY.len() + OPEN.len() + DIGITS + CLOSE.len();

/// The moment the PDF at `path` says it was made, when it is one that this program could have
/// written. `None` for anything else, whatever the cause: the caller takes the clock.
///
/// Only a regular file is read, of at most 3 GiB: a link is not followed, a FIFO is not waited
/// for. Every `/ModDate` in the file must be of the writer's form and name the same moment.
#[must_use]
pub fn moment_of(path: &Path) -> Option<Moment> {
    // Looked up first, so nothing that is not a file is opened at all; the open and the handle's own
    // type then hold if the name changed in between.
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut file = open_without_following(path).ok()?;
    let found = file.metadata().ok()?;
    if !found.is_file() || found.len() > MAX_BYTES {
        return None;
    }
    search(&mut file, MAX_BYTES, PIECE)
}

/// Searches `r` to its end, `piece` bytes at a time, holding `piece + FORM` at most. `None` too when
/// it is longer than `cap` (a file can grow while it is read) or a read fails.
fn search(r: &mut impl Read, cap: u64, piece: usize) -> Option<Moment> {
    let mut moment = None;
    let mut slot = vec![0u8; piece.max(1)];
    // The bytes read and not yet searched as a start: fewer than a form between two reads.
    let mut held: Vec<u8> = Vec::with_capacity(slot.len() + FORM);
    let mut total: u64 = 0;
    loop {
        let n = match r.read(&mut slot) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        total = total.checked_add(n as u64)?;
        if total > cap {
            return None;
        }
        held.extend_from_slice(slot.get(..n)?);
        for form in held.windows(FORM).filter(|w| w.starts_with(KEY)) {
            let one = read_form(form)?;
            if *moment.get_or_insert(one) != one {
                return None;
            }
        }
        held.drain(..held.len().saturating_sub(FORM - 1));
    }
    // A key that starts in the last bytes is cut off by the file's end.
    if held.windows(KEY.len()).any(|w| w == KEY) {
        return None;
    }
    moment
}

/// The moment of one whole form.
fn read_form(form: &[u8]) -> Option<Moment> {
    let digits = form
        .strip_prefix(KEY)?
        .strip_prefix(OPEN)?
        .strip_suffix(CLOSE)?;
    Moment::from_digits(digits.try_into().ok()?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    const GOOD: &[u8] = b"/ModDate(D:20200229123456Z)";
    const MOMENT: &str = "2020-02-29T12:34:56+00:00";

    /// Searched with every size of piece up to past the whole, all of which must agree.
    fn found(bytes: &[u8]) -> Option<String> {
        let by = |piece| search(&mut &*bytes, u64::MAX, piece).map(|m| m.to_string());
        let whole = by(bytes.len() + 1);
        for piece in 1..=bytes.len().min(100) {
            assert_eq!(by(piece), whole, "pieces of {piece}");
        }
        whole
    }

    fn joined(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    #[test]
    fn the_writer_s_form_is_found_wherever_the_pieces_cut_it() {
        assert_eq!(GOOD.len(), FORM);
        assert_eq!(found(GOOD).unwrap(), MOMENT);
        let around = joined(&[b"%PDF /Mod /ModDat", GOOD, b"\n>>\nendobj"]);
        assert_eq!(found(&around).unwrap(), MOMENT);
        let twice = joined(&[GOOD, b" ", GOOD, GOOD]);
        assert_eq!(found(&twice).unwrap(), MOMENT);
        // At every place about the end of the first piece, as a file is read.
        for at in PIECE - FORM - 1..=PIECE + 1 {
            let bytes = joined(&[&vec![b'/'; at], GOOD, b"//"]);
            let moment = search(&mut bytes.as_slice(), MAX_BYTES, PIECE).unwrap();
            assert_eq!(moment.to_string(), MOMENT, "at {at}");
        }
    }

    #[test]
    fn any_other_form_gives_none_even_beside_a_good_one() {
        for bad in [
            &b"/ModDate(D:20200230123456Z)"[..],
            b"/ModDate(D:20200229243456Z)",
            b"/ModDate(D:20200229126056Z)",
            b"/ModDate(D:20200229123460Z)",
            b"/ModDate(D:19691231235959Z)",
            b"/ModDate(D:2020022912345xZ)",
            b"/ModDate(D:20200229123456)",
            b"/ModDate(D:20200229123456+00'00)",
            b"/ModDate(D:20200229123456z)",
            b"/ModDate(D:20200229123456ZZ)",
            b"/ModDate(D:202002291234567Z)",
            b"/ModDate(D:202002291234Z)",
            b"/ModDate (D:20200229123456Z)",
            b"/ModDate(20200229123456Z)",
            b"/ModDate<443A3230>",
            b"/ModDateX(D:20200229123456Z)",
            b"/ModDate/ModDate(D:20200229123456Z)",
            b"/ModDate",
            // Another moment.
            b"/ModDate(D:20200229123457Z)",
        ] {
            let word = String::from_utf8_lossy(bad);
            let room = [b' '; FORM];
            assert_eq!(found(&joined(&[bad, &room, GOOD])), None, "{word}");
            assert_eq!(found(&joined(&[GOOD, bad, &room])), None, "{word}");
            assert_eq!(found(&joined(&[GOOD, bad])), None, "{word}");
        }
    }

    #[test]
    fn a_form_cut_by_the_end_gives_none_and_a_key_cut_there_is_none() {
        for end in 0..FORM {
            assert_eq!(found(&GOOD[..end]), None, "{end}");
            // Short of the whole key it is no `/ModDate`, so the good one before it stands.
            let after = found(&joined(&[GOOD, &GOOD[..end]]));
            assert_eq!(after.is_some(), end < KEY.len(), "{end}");
        }
    }

    #[test]
    fn no_form_gives_none() {
        for none in [
            &b""[..],
            b"%PDF-1.7",
            b"/moddate(D:20200229123456Z)",
            b"/CreationDate(D:20200229123456Z)",
            b"<xmp:ModifyDate>2020-02-29T12:34:56+00:00</xmp:ModifyDate>",
        ] {
            assert_eq!(found(none), None, "{}", String::from_utf8_lossy(none));
        }
    }

    #[test]
    fn past_the_cap_there_is_no_moment_wherever_it_stands() {
        let len = GOOD.len() as u64;
        for piece in [1, 7, 100] {
            assert!(search(&mut &*GOOD, len, piece).is_some());
            assert!(search(&mut &*GOOD, len - 1, piece).is_none());
            let longer = joined(&[GOOD, b" "]);
            assert!(search(&mut longer.as_slice(), len, piece).is_none());
        }
        // Without an end: stopped by the cap, not by memory.
        assert!(search(&mut GOOD.chain(io::repeat(b'/')), 1 << 20, 4096).is_none());
    }

    /// Gives its bytes, then one interruption, then a fault (or the end).
    struct Faulty<'a> {
        bytes: &'a [u8],
        interrupted: bool,
        fails: bool,
    }

    impl Read for Faulty<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.bytes.is_empty() {
                return self.bytes.read(buf);
            }
            if !self.interrupted {
                self.interrupted = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self.fails {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(0)
        }
    }

    #[test]
    fn a_read_that_fails_gives_none_and_one_interrupted_goes_on() {
        let faulty = |fails| {
            let mut r = Faulty {
                bytes: GOOD,
                interrupted: false,
                fails,
            };
            search(&mut r, MAX_BYTES, 10).map(|m| m.to_string())
        };
        assert_eq!(faulty(false).as_deref(), Some(MOMENT));
        assert_eq!(faulty(true), None);
    }
}

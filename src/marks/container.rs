//! MDI-FORMAT §13.1: tag 37686's 20-byte header, its zlib stream, the compound file in it (§15,
//! `crate::ole2`) and the `InkStream`'s prefix and tail around the XML. Every fault here is of the
//! whole tag ([`Unread`]).

use std::ops::Range;

use super::{Fault, MAX_FILE_INFLATED_BYTES, MAX_INFLATED_BYTES, Totals, Unread};
use crate::bytes::{slice, u32_at};
use crate::ole2::Ole2;
use crate::zlib;

/// Bytes of the tag's header: five LE u32.
const HEADER_BYTES: u64 = 20;
/// `InkStream` bytes 0-7.
const PREFIX: [u8; 8] = [0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x50];
/// `InkStream` bytes 16-23.
const MARKER: [u8; 8] = [0x01, 0x20, 0x01, 0x00, 0x78, 0x56, 0x34, 0x12];
/// Bytes before the XML: prefix, FILETIME, marker, length.
const XML_START: u64 = 28;
/// What follows the XML, to the stream's end.
const TAIL: [u8; 5] = [0x00, 0x00, 0x00, 0xff, 0xff];

/// An `InkStream`, checked: its bytes and where the XML is in them.
pub(super) struct InkStream {
    bytes: Vec<u8>,
    xml: Range<usize>,
}

impl InkStream {
    /// The XML's bytes.
    pub(super) fn xml(&self) -> &[u8] {
        self.bytes.get(self.xml.clone()).unwrap_or_default()
    }
}

fn unread(fault: Fault, detail: &'static str) -> Unread {
    Unread { fault, detail }
}

/// The `InkStream` of a tag's bytes. The header's size is held to 7 MiB before anything is
/// inflated; the file's inflated bytes are then charged by what the stream gave, once it is
/// inflated (spec 0001 §8), never by the size the header states; a file total passed sets
/// `totals.over`.
pub(super) fn ink_stream(tag: &[u8], totals: &mut Totals) -> Result<InkStream, Unread> {
    // A tag of under 20 bytes has no header: a header fault.
    let Some((header, packed)) = tag.split_first_chunk::<{ HEADER_BYTES as usize }>() else {
        return Err(unread(
            Fault::Header,
            "header is not 2, size, 1, ffffffff, 0",
        ));
    };
    let field = |i: usize| {
        let rest = header.get(i * 4..)?;
        rest.first_chunk::<4>().copied().map(u32::from_le_bytes)
    };
    let (Some(2), Some(size), Some(1), Some(0xffff_ffff), Some(0)) =
        (field(0), field(1), field(2), field(3), field(4))
    else {
        return Err(unread(
            Fault::Header,
            "header is not 2, size, 1, ffffffff, 0",
        ));
    };
    let size = u64::from(size);
    if size > MAX_INFLATED_BYTES {
        return Err(unread(Fault::Work, "inflated size over 7 MiB"));
    }
    // The size is under 7 MiB, so it is a `usize` on every target.
    let length = usize::try_from(size).map_err(|_| unread(Fault::Work, "inflated size"))?;
    // The zlib header form is not judged *(Claude's call: MDI-FORMAT §13.1 records none; the EMF's
    // 78 01 rule is §2's)*: any valid zlib stream of exactly the size, with nothing after it.
    let result = zlib::inflate_exact(packed, length);
    // Charged by what the stream gave, once inflated, never by the size the header states
    // (spec 0001 §8).
    let gave = match &result {
        Ok(_) | Err(zlib::Fault::Trailing { .. }) => size,
        Err(
            zlib::Fault::Fails { made }
            | zlib::Fault::Short { made }
            | zlib::Fault::Length { made },
        ) => *made,
        Err(zlib::Fault::TooLong) => size.saturating_add(1),
        Err(zlib::Fault::Memory) => 0,
    };
    totals.inflated = totals.inflated.saturating_add(gave);
    if totals.inflated > MAX_FILE_INFLATED_BYTES {
        totals.over = true;
        return Err(unread(
            Fault::Work,
            "inflated bytes of tag 37686 over 1 GiB in the file",
        ));
    }
    let inflated = result.map_err(|f| match f {
        zlib::Fault::Memory => unread(Fault::Work, "no memory to inflate"),
        zlib::Fault::Fails { .. } => unread(Fault::Zlib, "stream fails"),
        zlib::Fault::TooLong => unread(Fault::Zlib, "stream gives over the header's size"),
        zlib::Fault::Short { .. } => unread(Fault::Zlib, "stream cut short"),
        zlib::Fault::Length { .. } => unread(Fault::Zlib, "stream gives another size"),
        zlib::Fault::Trailing { .. } => unread(Fault::Zlib, "bytes after the stream's end"),
    })?;
    let bytes = {
        let mut ole = Ole2::open(&inflated).map_err(|_| unread(Fault::Ole2, "compound file"))?;
        ole.read_ink_stream()
            .map_err(|_| unread(Fault::Ole2, "the one InkStream"))?
    };
    drop(inflated);
    let xml = xml_range(&bytes)?;
    Ok(InkStream { bytes, xml })
}

/// Where the XML is: after the 28 bytes of prefix, FILETIME, marker and length, and followed by
/// exactly the 5-byte tail and the stream's end.
fn xml_range(s: &[u8]) -> Result<Range<usize>, Unread> {
    let bad = |detail| unread(Fault::InkStream, detail);
    if slice(s, 0, 8) != Some(&PREFIX[..]) {
        return Err(bad("prefix is not 00 40 00 00 00 00 00 50"));
    }
    if slice(s, 16, 8) != Some(&MARKER[..]) {
        return Err(bad("bytes 16-23 are not 01 20 01 00 78 56 34 12"));
    }
    let n = u64::from(u32_at(s, 24).ok_or_else(|| bad("no XML length"))?);
    let len = s.len() as u64;
    let end = XML_START
        .checked_add(n)
        .filter(|e| e.checked_add(TAIL.len() as u64) == Some(len))
        .ok_or_else(|| bad("XML length and tail do not end the stream"))?;
    if slice(s, end, TAIL.len() as u64) != Some(&TAIL[..]) {
        return Err(bad("tail is not 00 00 00 ff ff"));
    }
    // Both ends are within the stream's length, a `usize`.
    Ok(XML_START as usize..usize::try_from(end).map_err(|_| bad("XML length"))?)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

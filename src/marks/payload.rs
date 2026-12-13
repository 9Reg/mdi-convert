//! A node's content: its base64 decoded (strict, its size held to 7 MiB before anything is
//! allocated), then by kind: the ISF stream to a stroke (`isf`), the text note's 12-byte header
//! with its RTF kept raw (MDI-FORMAT §13.6), the picture's JPEG kept raw (§13.7).

use super::isf::MAX_COLORREF;
use super::xml::Node;
use super::{Budget, Fault, Kind, MAX_NODE_BYTES, Mark, Note, Picture, Stroke, Unsupported, isf};
use crate::bytes::u32_at;

/// The text note's first u32 (MDI-FORMAT §13.6).
const NOTE_MAGIC: u32 = 12;
/// Bytes of the note's header: magic, fill, opacity.
const NOTE_HEADER: usize = 12;

/// Why base64 is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Base64Fault {
    /// Not strict base64.
    Form,
    /// Decodes to over the cap.
    Size,
    /// The buffer could not be reserved.
    Memory,
}

fn sextet(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Strict base64 (RFC 4648 §4): length a multiple of 4, the 64 letters, `=` only as the last one or
/// two, the unused bits of the last letter 0, nothing else (no blanks, no line breaks) *(Claude's
/// call: "unbroken base64", §13.2)*. The decoded size is computed from the length and held to `cap`
/// before the buffer is reserved.
pub(super) fn base64(text: &[u8], cap: u64) -> Result<Vec<u8>, Base64Fault> {
    if !text.len().is_multiple_of(4) {
        return Err(Base64Fault::Form);
    }
    let pad = text.iter().rev().take_while(|&&c| c == b'=').count();
    if pad > 2 {
        return Err(Base64Fault::Form);
    }
    let size = (text.len() as u64 / 4) * 3 - pad as u64;
    if size > cap {
        return Err(Base64Fault::Size);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(usize::try_from(size).map_err(|_| Base64Fault::Size)?)
        .map_err(|_| Base64Fault::Memory)?;
    let body = text.get(..text.len() - pad).ok_or(Base64Fault::Form)?;
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for &c in body {
        acc = (acc << 6) | sextet(c).ok_or(Base64Fault::Form)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // What is left are the last letter's unused bits: 0 in strict base64.
    if acc != 0 {
        return Err(Base64Fault::Form);
    }
    Ok(out)
}

/// The mark of one node.
pub(super) fn mark(
    node: Result<Node<'_>, Unsupported>,
    dpi: [f64; 2],
    budget: &mut Budget<'_>,
) -> Mark {
    let node = match node {
        Ok(n) => n,
        Err(u) => return Mark::Unsupported(u),
    };
    let bad = |fault, detail| {
        Mark::Unsupported(Unsupported {
            kind: Some(node.kind),
            fault,
            detail,
            bounds: Some(node.bounds),
        })
    };
    // MDI-FORMAT §13.8: base64 that is empty is the node's `base64`, whatever its kind.
    if node.base64.is_empty() {
        return bad(Fault::Base64, "empty base64");
    }
    let bytes = match base64(node.base64, MAX_NODE_BYTES) {
        Ok(b) => b,
        Err(Base64Fault::Form) => return bad(Fault::Base64, "not strict base64"),
        Err(Base64Fault::Size) => return bad(Fault::Work, "base64 decodes to over 7 MiB"),
        Err(Base64Fault::Memory) => return bad(Fault::Work, "no memory for the base64"),
    };
    match node.kind {
        Kind::Ink => match isf::read(&bytes, dpi, budget) {
            Ok(ink) => Mark::Stroke(Stroke {
                tool: ink.tool,
                colour: ink.colour,
                width: ink.width,
                height: ink.height,
                points: ink.points,
                bounds: node.bounds,
            }),
            Err((fault, detail)) => bad(fault, detail),
        },
        Kind::Text => match note_header(&bytes) {
            Ok((fill, opacity)) => {
                let mut rtf = bytes;
                rtf.drain(..NOTE_HEADER);
                // The RTF runs "to a zero byte at its end" (69 of 69): that one byte is dropped.
                // One missing is not a fault *(Claude's call: §13.8 names none; the RTF reader
                // judges what it gets)*.
                if rtf.last() == Some(&0) {
                    rtf.pop();
                }
                Mark::Note(Note {
                    bounds: node.bounds,
                    hosted: node.hosted,
                    transform: node.transform,
                    fill,
                    opacity,
                    rtf,
                })
            }
            Err((fault, detail)) => bad(fault, detail),
        },
        Kind::Picture => Mark::Picture(Picture {
            bounds: node.bounds,
            hosted: node.hosted,
            transform: node.transform,
            jpeg: bytes,
        }),
    }
}

/// The note's fill COLORREF and opacity, after the first u32 12 (MDI-FORMAT §13.6, §13.8): a fault
/// of the header is `text`, a fill whose high byte is not 0 `colour`.
fn note_header(b: &[u8]) -> Result<(u32, u8), (Fault, &'static str)> {
    let text = |detail| (Fault::Text, detail);
    let (Some(magic), Some(fill), Some(opacity)) = (u32_at(b, 0), u32_at(b, 4), u32_at(b, 8))
    else {
        return Err(text("a text node under 12 bytes"));
    };
    if magic != NOTE_MAGIC {
        return Err(text("a text node whose first u32 is not 12"));
    }
    let opacity = u8::try_from(opacity).map_err(|_| text("a text node's opacity over 255"))?;
    if fill > MAX_COLORREF {
        return Err((Fault::Colour, "a fill whose high byte is not 0"));
    }
    Ok((fill, opacity))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

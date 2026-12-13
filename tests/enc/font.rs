//! Encoders for made-up embedded fonts (tag 37680; MDI-FORMAT §4): a (3,0) `cmap`, a TrueType file
//! with it added, an EOT around a font, the inflated entries of a document, the stream and the tag.
//! No real bytes: every font here is invented.

use std::io::Write;

use flate2::{Compression, write::ZlibEncoder};

use crate::common::{build_cfb, dict_stream};

fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A `cmap` of one (3,0) format 4 subtable mapping each code to its glyph.
pub fn symbol_cmap(map: &[(u16, u16)]) -> Vec<u8> {
    let mut map = map.to_vec();
    map.sort_unstable();
    let seg = u16::try_from(map.len() + 1).unwrap();
    let mut ends: Vec<u16> = map.iter().map(|m| m.0).collect();
    ends.push(0xFFFF);
    let starts = ends.clone();
    let mut deltas: Vec<u16> = map.iter().map(|&(c, g)| g.wrapping_sub(c)).collect();
    deltas.push(1);
    let power = 1u16 << (15 - seg.leading_zeros());
    let mut sub = u16s(&[4, 0, 0, 2 * seg, 2 * power, power.trailing_zeros() as u16]);
    sub.extend(u16s(&[2 * seg - 2 * power]));
    sub.extend(u16s(&ends));
    sub.extend(u16s(&[0]));
    sub.extend(u16s(&starts));
    sub.extend(u16s(&deltas));
    sub.extend(u16s(&vec![0; usize::from(seg)]));
    let len = u16::try_from(sub.len()).unwrap();
    sub[2..4].copy_from_slice(&len.to_be_bytes());
    let mut out = u16s(&[0, 1, 3, 0]);
    out.extend(12u32.to_be_bytes());
    out.extend(sub);
    out
}

/// The sfnt `font` with table `tag` (`body`) added, or put in place of its own: the directory laid
/// out anew, the tables in byte order of their tags, each on 4 bytes; checksums 0 (the converter
/// rebuilds the font and writes its own).
pub fn with_table(font: &[u8], tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let be16 = |at: usize| usize::from(u16::from_be_bytes([font[at], font[at + 1]]));
    let be32 = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
    let mut tables: Vec<([u8; 4], Vec<u8>)> = (0..be16(4))
        .map(|i| {
            let at = 12 + 16 * i;
            let (offset, len) = (be32(at + 8), be32(at + 12));
            (
                font[at..at + 4].try_into().unwrap(),
                font[offset..offset + len].to_vec(),
            )
        })
        .filter(|(t, _)| t != tag)
        .collect();
    tables.push((*tag, body.to_vec()));
    tables.sort_by_key(|t| t.0);
    let n = tables.len() as u16;
    let e = 15 - n.leading_zeros() as u16;
    let mut out = font[0..4].to_vec();
    out.extend(u16s(&[n, 16 << e, e, 16 * n - (16 << e)]));
    let mut offset = 12 + 16 * tables.len();
    for (t, body) in &tables {
        out.extend(t);
        out.extend(0u32.to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((body.len() as u32).to_be_bytes());
        offset += body.len().next_multiple_of(4);
    }
    for (_, body) in &tables {
        out.extend(body);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

pub fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// An EOT of version 0x00020002 around `font` (masked when `flags` says so), with every string of
/// the header filled, a root string, a signature and an EUDC font.
pub fn eot(font: &[u8], flags: u32) -> Vec<u8> {
    let mut out = vec![0u8; 8];
    out.extend(0x0002_0002u32.to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend([0u8; 10]); // PANOSE
    out.extend([2, 0]); // charset, italic
    out.extend(400u32.to_le_bytes());
    out.extend(4u16.to_le_bytes()); // fsType
    out.extend(0x504Cu16.to_le_bytes());
    out.extend([0u8; 16 + 8 + 4 + 16]); // ranges, code pages, checksum, reserved
    out.extend([0, 0]); // Padding1
    for s in ["Family", "Style", "Version 1", "Full Name"] {
        let t = utf16le(s);
        out.extend((t.len() as u16).to_le_bytes());
        out.extend(t);
        out.extend([0, 0]); // the padding after it
    }
    let root = utf16le("root");
    out.extend((root.len() as u16).to_le_bytes());
    out.extend(root);
    out.extend([0u8; 4 + 4 + 2]); // checksum, EUDC code page, Padding6
    out.extend(3u16.to_le_bytes()); // SignatureSize
    out.extend([7, 8, 9]);
    out.extend(0u32.to_le_bytes()); // EUDCFlags
    out.extend(2u32.to_le_bytes()); // EUDCFontSize
    out.extend([5, 6]);
    let mut data = font.to_vec();
    if flags & 0x1000_0000 != 0 {
        data.iter_mut().for_each(|b| *b ^= 0x50);
    }
    out.extend(&data);
    let size = out.len() as u32;
    out[0..4].copy_from_slice(&size.to_le_bytes());
    out[4..8].copy_from_slice(&(font.len() as u32).to_le_bytes());
    out
}

/// The masked EOT of `font`, as the document's fonts are.
pub fn masked(font: &[u8]) -> Vec<u8> {
    eot(font, 0x1000_0000)
}

/// One entry at inflated offset `at`: five words, the 332 bytes of EMF with the face name 40 bytes
/// into it, and the EOT 352 bytes after the entry. Offsets count from the stream's start.
pub fn entry(at: usize, face: &str, eot: &[u8]) -> Vec<u8> {
    let w = |v: usize| ((v + 24) as u32).to_le_bytes();
    let mut out = Vec::new();
    out.extend((eot.len() as u32).to_le_bytes());
    out.extend(w(at + 352));
    out.extend(w(at + 352 + eot.len()));
    out.extend(w(at + 20));
    out.extend(332u32.to_le_bytes());
    let mut emf = vec![0u8; 332];
    emf[0..4].copy_from_slice(&0x52u32.to_le_bytes());
    emf[4..8].copy_from_slice(&368u32.to_le_bytes());
    let name = utf16le(face);
    emf[40..40 + name.len()].copy_from_slice(&name);
    out.extend(emf);
    out.extend(eot);
    out
}

pub fn inflated(items: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (face, e) in items {
        out.extend(entry(out.len(), face, e));
    }
    out
}

/// The stream: its header, saying `raw` inflated bytes, and the zlib stream of `data`.
pub fn stream(data: &[u8], raw: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [1u32, 1, raw, 24, u32::MAX, 0] {
        out.extend(v.to_le_bytes());
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(6));
    z.write_all(data).unwrap();
    out.extend(z.finish().unwrap());
    out
}

pub fn tag_of(stream: Vec<u8>) -> Vec<u8> {
    build_cfb(&[("Other", dict_stream(100)), ("Fonts", stream)]).bytes
}

pub fn tag(data: &[u8]) -> Vec<u8> {
    tag_of(stream(data, data.len() as u32))
}

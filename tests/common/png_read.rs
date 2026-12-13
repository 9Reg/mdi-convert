#![allow(dead_code)]
//! A PNG reader for the integration tests (a copy of `src/render/tests/decode.rs` over flate2 alone):
//! signature, chunks with their CRCs (by flate2's own, not ours), inflate, unfilter. It reads 8-bit RGB and nothing else, so that a writer fault shows.

use std::io::Read;

/// The zlib stream `data` inflated to exactly `len` bytes, and nothing after the stream (as
/// `crate::zlib::inflate_exact`, which refuses a trailing byte).
fn inflate_exact(data: &[u8], len: usize) -> Result<Vec<u8>, ()> {
    let mut out = Vec::new();
    let mut z = flate2::read::ZlibDecoder::new(data);
    z.read_to_end(&mut out).map_err(|_| ())?;
    let whole = usize::try_from(z.total_in()).map_err(|_| ())? == data.len();
    if whole && out.len() == len {
        Ok(out)
    } else {
        Err(())
    }
}

/// A PNG read back.
pub struct Decoded {
    pub width: usize,
    pub height: usize,
    /// `3 x width x height` bytes.
    pub rows: Vec<u8>,
    /// The chunk types in order, each `IDAT` once.
    pub kinds: Vec<[u8; 4]>,
    /// The data bytes of each `IDAT`.
    pub idat_sizes: Vec<usize>,
    /// The `sRGB` chunk's data.
    pub srgb: Vec<u8>,
}

fn be32(b: &[u8]) -> Result<u32, String> {
    let a: [u8; 4] = b.try_into().map_err(|_| "short".to_string())?;
    Ok(u32::from_be_bytes(a))
}

/// Reads `png` or says what is wrong with it.
pub fn decode(png: &[u8]) -> Result<Decoded, String> {
    let sig = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.get(..8) != Some(&sig[..]) {
        return Err("signature".into());
    }
    let mut at = 8;
    let mut kinds = Vec::new();
    let mut idat = Vec::new();
    let mut idat_sizes = Vec::new();
    let mut ihdr = Vec::new();
    let mut srgb = Vec::new();
    let mut ended = false;
    while at < png.len() {
        if ended {
            return Err("bytes after IEND".into());
        }
        let len = be32(png.get(at..at + 4).ok_or("length")?)? as usize;
        let kind: [u8; 4] = png
            .get(at + 4..at + 8)
            .ok_or("type")?
            .try_into()
            .map_err(|_| "type")?;
        let data = png.get(at + 8..at + 8 + len).ok_or("data")?;
        let crc = be32(png.get(at + 8 + len..at + 12 + len).ok_or("crc")?)?;
        let mut c = flate2::Crc::new();
        c.update(&kind);
        c.update(data);
        if c.sum() != crc {
            return Err(format!("crc of {}", String::from_utf8_lossy(&kind)));
        }
        match &kind {
            b"IHDR" => ihdr = data.to_vec(),
            b"sRGB" => srgb = data.to_vec(),
            b"IDAT" => {
                idat.extend_from_slice(data);
                idat_sizes.push(len);
                if kinds.last() == Some(&kind) {
                    at += 12 + len;
                    continue;
                }
            }
            b"IEND" => ended = true,
            _ => {}
        }
        kinds.push(kind);
        at += 12 + len;
    }
    if !ended {
        return Err("no IEND".into());
    }
    if ihdr.len() != 13 || ihdr.get(8..) != Some(&[8, 2, 0, 0, 0][..]) {
        return Err("IHDR is not 8-bit RGB, plain".into());
    }
    let width = be32(&ihdr[..4])? as usize;
    let height = be32(&ihdr[4..8])? as usize;
    let stride = 3 * width;
    let raw = inflate_exact(&idat, height * (1 + stride)).map_err(|_| "inflate".to_string())?;
    let mut rows = vec![0u8; stride * height];
    for y in 0..height {
        let line = &raw[y * (1 + stride)..(y + 1) * (1 + stride)];
        let (filter, line) = (line[0], &line[1..]);
        for i in 0..stride {
            let a = if i >= 3 { rows[y * stride + i - 3] } else { 0 };
            let b = if y > 0 { rows[(y - 1) * stride + i] } else { 0 };
            let c = if y > 0 && i >= 3 {
                rows[(y - 1) * stride + i - 3]
            } else {
                0
            };
            let predicted = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i32::from(a) + i32::from(b) - i32::from(c);
                    let (pa, pb, pc) = (
                        (p - i32::from(a)).abs(),
                        (p - i32::from(b)).abs(),
                        (p - i32::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return Err("filter".into()),
            };
            rows[y * stride + i] = line[i].wrapping_add(predicted);
        }
    }
    Ok(Decoded {
        width,
        height,
        rows,
        kinds,
        idat_sizes,
        srgb,
    })
}

impl Decoded {
    /// The chunk types in order, as text.
    pub fn kinds_text(&self) -> String {
        self.kinds
            .iter()
            .map(|k| String::from_utf8_lossy(k).into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// [`decode`], a fault being a panic.
pub fn decode_checked(png: &[u8]) -> Decoded {
    decode(png).expect("a PNG that reads back")
}

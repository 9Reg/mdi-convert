//! A reader of picture streams, written from PNG §9 and ISO 32000-1 §7.4.4.4 and not from the encoder.

use std::io::Read;

use super::super::{ImageFormat, ImageStream};

/// The whole of a zlib stream, its checksum good and no byte after it.
pub fn inflate(bytes: &[u8]) -> Vec<u8> {
    let mut reader = flate2::bufread::ZlibDecoder::new(bytes);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).unwrap();
    assert!(reader.into_inner().is_empty(), "bytes after the stream");
    out
}

/// Bytes of a pixel of an 8-bit format.
pub fn pixel_bytes(format: ImageFormat) -> usize {
    match format {
        ImageFormat::Rgb8 => 3,
        ImageFormat::Grey8 => 1,
        ImageFormat::Bilevel => panic!("1 bit"),
    }
}

/// The predictor of Paeth as PNG §9.4 writes it.
pub fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i32::from(a), i32::from(b), i32::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// What a filter predicts a byte from its neighbours by.
pub fn predicted(filter: u8, a: u8, b: u8, c: u8) -> u8 {
    match filter {
        0 => 0,
        1 => a,
        2 => b,
        3 => ((u32::from(a) + u32::from(b)) / 2) as u8,
        4 => paeth(a, b, c),
        _ => panic!("filter {filter}"),
    }
}

/// The samples of a stream, and for an 8-bit one the filter of each row.
pub fn read_with_filters(stream: &ImageStream) -> (Vec<u8>, Vec<u8>) {
    let raw = inflate(stream.bytes());
    let width = stream.width() as usize;
    if stream.format() == ImageFormat::Bilevel {
        assert_eq!(raw.len(), width.div_ceil(8) * stream.height() as usize);
        return (raw, vec![]);
    }
    let pixel = pixel_bytes(stream.format());
    let stride = width * pixel;
    assert_eq!(raw.len(), (1 + stride) * stream.height() as usize);
    let mut out: Vec<u8> = Vec::with_capacity(raw.len());
    let mut filters = Vec::new();
    for (y, row) in raw.chunks_exact(1 + stride).enumerate() {
        filters.push(row[0]);
        for (x, v) in row[1..].iter().enumerate() {
            let left = |n: usize| n.checked_sub(pixel);
            let a = left(x).map_or(0, |l| out[y * stride + l]);
            let b = if y > 0 { out[(y - 1) * stride + x] } else { 0 };
            let c = match left(x) {
                Some(l) if y > 0 => out[(y - 1) * stride + l],
                _ => 0,
            };
            out.push(v.wrapping_add(predicted(row[0], a, b, c)));
        }
    }
    (out, filters)
}

/// The samples of a stream.
pub fn read(stream: &ImageStream) -> Vec<u8> {
    read_with_filters(stream).0
}

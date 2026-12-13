mod common;
mod enc;
#[path = "common/png_read.rs"]
mod png_read;

use common::{PageSpec, build_tiff};
use enc::{Img, g4};
use mdi_convert::render::{RenderOptions, Rendered, render};

fn crc(kind: &[u8], data: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(kind);
    c.update(data);
    c.sum()
}

/// The writer's PNG with every IDAT joined into one, `extra` appended after the zlib stream.
fn tampered(png: &[u8], extra: &[u8]) -> Vec<u8> {
    let mut out = png[..8].to_vec();
    let mut idat: Vec<u8> = Vec::new();
    let mut at = 8;
    let mut tail: Vec<u8> = Vec::new();
    while at < png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = &png[at + 4..at + 8];
        let chunk = &png[at..at + 12 + len];
        match kind {
            b"IDAT" => idat.extend(&png[at + 8..at + 8 + len]),
            b"IEND" => tail.extend(chunk),
            _ => out.extend(chunk),
        }
        at += 12 + len;
    }
    idat.extend(extra);
    out.extend((idat.len() as u32).to_be_bytes());
    out.extend(b"IDAT");
    out.extend(&idat);
    out.extend(crc(b"IDAT", &idat).to_be_bytes());
    out.extend(tail);
    out
}

#[test]
fn probe_trailing_bytes() {
    for (w, h) in [(40usize, 30usize), (2000, 1500)] {
        let mut page = PageSpec::new(4, w as u32, h as u32, 0);
        page.strip = g4::encode(&Img::new(w, h)).0;
        let file = build_tiff(&[page]).bytes;
        let Rendered::Png(png) = render(&file, RenderOptions { page: 1, dpi: 300, search: None }).unwrap() else { panic!() };
        eprintln!("PROBE {w}x{h} as is: {:?}", png_read::decode(&tampered(&png, b"")).map(|_| ()));
        for extra in [&b"\0"[..], b"\0\0\0\0", b"junk"] {
            eprintln!("PROBE {w}x{h} +{} bytes: {:?}", extra.len(), png_read::decode(&tampered(&png, extra)).map(|_| ()));
        }
    }
}

//! Code 34720's layout, coder and band placement, and whole pages (MDI-FORMAT §10): a made-up
//! encoder, streams derived by hand from the spec's table, every refusal, hostile bytes. No real data: every value
//! is invented.

mod band;
mod coder;
mod enc;
pub(crate) mod layout;
mod media;
mod page;
pub(crate) mod reference;

use std::fmt::Debug;

use crate::container::{IntTag, Page, PageKind, Tag};
use crate::enc::BitWriter;
use crate::refusal::{Code, Refusal};

use super::band::Band;
use super::layout::Header;

/// All-zero bands of a page's components, to decode into.
pub fn bands_of(header: &Header<'_>) -> Vec<Band> {
    (0..header.components())
        .map(|c| Band::new(header.across() / if c == 0 { 1 } else { 2 }))
        .collect()
}

/// Bits written as text ("001 0101"), spaces ignored, padded with zeros to a byte.
pub fn bs(s: &str) -> Vec<u8> {
    let mut w = BitWriter::default();
    for c in s.chars().filter(|c| !c.is_whitespace()) {
        w.put(u64::from(c == '1'), 1);
    }
    w.out
}

/// A page of 34720 with `strip`, a size and a component count, as the container gives it.
pub fn page(strip: &[u8], width: u32, height: u32, comps: u16) -> Page<'_> {
    Page {
        kind: PageKind::Ptc,
        width,
        height,
        bits_per_sample: 8,
        samples_per_pixel: comps,
        photometric: if comps == 3 { 2 } else { 1 },
        dpi_x: 300.0,
        dpi_y: 300.0,
        width_pt: f64::from(width) * 72.0 / 300.0,
        height_pt: f64::from(height) * 72.0 / 300.0,
        strip,
        strip_offset: 8,
        ifd_offset: 0,
        fill_order: IntTag::Absent,
        g4_options: IntTag::Absent,
        date: Tag::Absent,
        text: Tag::Absent,
        positions: Tag::Absent,
        marks: Tag::Absent,
    }
}

/// The result is a refusal of `code` whose detail holds every one of `words`.
pub fn refused<T: Debug>(r: Result<T, Refusal>, code: Code, words: &[&str]) {
    match r {
        Ok(v) => panic!("decoded {v:?}, wanted {code} with {words:?}"),
        Err(e) => {
            assert_eq!(e.code, code, "{e}");
            for w in words {
                assert!(e.detail.contains(w), "detail {:?} lacks {w:?}", e.detail);
            }
        }
    }
}

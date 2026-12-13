//! The picture decoders: the bilevel ones, code 4 (CCITT G4, MDI-FORMAT §14) and 34718 (`BLCR` and
//! `BLCT`, §12), and the colour and grey one, 34720 (`PTC`, §10).
//!
//! A decoder takes a [`Page`] (its strip and tags) and returns a [`Bitmap`], a [`PtcPage`] that gives
//! its rows as they are asked for, or a [`Refusal`] with the §7 code; the caller adds the page number.
//! A code 4 or 34720 page stands alone; a 34718 page is decoded by the [`Decoder`] of its document,
//! which holds what its pages share. Nothing here panics on any
//! input: reads are checked, sums are `u64`, every size is held to §8's caps before anything is
//! allocated, and every loop is bounded by the pixels or the bits read.

mod atlas;
pub(crate) mod bits;
mod blc;
mod blct;
mod bpgr;
mod g4;
mod g4_tables;
mod ptc;

use std::fmt;

use crate::container::{Document, Page, PageKind};
use crate::limits;
use crate::refusal::{Code, Refusal};

// The made-up 34720 strips, for the tests of what takes a `PtcPage`.
pub(crate) use blct::Drawn;
#[cfg(test)]
pub(crate) use ptc::tests as ptc_tests;
pub use ptc::{Colour, PtcPage};

/// A 1-bit image: rows of packed bits, most significant bit first, **1 = black** (ink).
///
/// The PDF writer (spec 0001 §3b) has **1 = white** in a 1-bit image and must invert these bits.
///
/// A row is `(width + 7) / 8` bytes. The bits after `width` in a row's last byte are 0.
/// `Debug` shows the size, never the pixels.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    stride: usize,
    data: Vec<u8>,
}

impl Bitmap {
    /// A white bitmap, its bytes allocated once.
    ///
    /// # Errors
    ///
    /// `too-large` when a side is 0 or the size is past §8's caps for a picture page
    /// ([`limits::picture_size_error`]).
    pub fn new(width: u32, height: u32) -> Result<Bitmap, Refusal> {
        if width == 0 || height == 0 {
            return Err(Refusal::new(
                Code::TooLarge,
                format!("picture page {width} x {height}"),
            ));
        }
        if let Some(what) = limits::picture_size_error(width, height) {
            return Err(Refusal::new(Code::TooLarge, format!("picture page {what}")));
        }
        Bitmap::with_size(width, height)
    }

    /// A white bitmap of a size the caller has held to its own caps (the picture caps do not
    /// apply: an atlas has its own). A side of 0 is the caller's to refuse.
    pub(crate) fn with_size(width: u32, height: u32) -> Result<Bitmap, Refusal> {
        let stride = usize::try_from(u64::from(width).div_ceil(8))
            .map_err(|_| Refusal::new(Code::TooLarge, "bitmap row"))?;
        let len = stride
            .checked_mul(height as usize)
            .ok_or_else(|| Refusal::new(Code::TooLarge, "bitmap bytes"))?;
        Ok(Bitmap {
            width,
            height,
            stride,
            data: vec![0; len],
        })
    }

    /// Pixels across.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Pixels down.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Bytes of one row.
    #[must_use]
    pub fn stride(&self) -> usize {
        self.stride
    }

    /// All rows, one after another.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The row `y`, or `None` past the last.
    #[must_use]
    pub fn row(&self, y: u32) -> Option<&[u8]> {
        let start = (y as usize).checked_mul(self.stride)?;
        self.data.get(start..start.checked_add(self.stride)?)
    }

    /// Whether the pixel is black; white outside the image.
    #[must_use]
    pub fn get(&self, x: u32, y: u32) -> bool {
        x < self.width
            && self
                .row(y)
                .and_then(|r| r.get((x >> 3) as usize))
                .is_some_and(|b| (b >> (7 - (x & 7))) & 1 == 1)
    }

    /// Black pixels in all.
    #[must_use]
    pub fn black_count(&self) -> u64 {
        self.data.iter().map(|b| u64::from(b.count_ones())).sum()
    }

    pub(crate) fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// The row `y` to draw on, or `None` past the last.
    fn row_mut(&mut self, y: u32) -> Option<&mut [u8]> {
        let start = (y as usize).checked_mul(self.stride)?;
        self.data.get_mut(start..start.checked_add(self.stride)?)
    }
}

/// Sets the bits `x0..x1` of a packed row.
fn fill(row: &mut [u8], x0: usize, x1: usize) {
    let mut x = x0;
    while x < x1 {
        let byte = x >> 3;
        let first = x & 7;
        let last = if (x1 - 1) >> 3 == byte {
            (x1 - 1) & 7
        } else {
            7
        };
        let mask = (0xFFu8 >> first) & (0xFFu8 << (7 - last));
        if let Some(b) = row.get_mut(byte) {
            *b |= mask;
        }
        x = (byte + 1) << 3;
    }
}

/// Ors `n` bits of the packed row `src`, from bit `from` on, into the packed row `dst` from bit `at`
/// on.
fn or_bits(dst: &mut [u8], at: u32, src: &[u8], from: u32, n: u32) {
    /// Bits a step: a word has room for them after a shift of 0 to 7, the bit's place in its byte.
    const STEP: u32 = 56;
    let mut done = 0;
    while done < n {
        let (to, from) = (at + done, from + done);
        let take = STEP.min(n - done);
        let ink = src.get((from >> 3) as usize..).unwrap_or_default();
        let bits = (word(ink) << (from & 7)) & !(u64::MAX >> take);
        let page = dst.get_mut((to >> 3) as usize..).unwrap_or_default();
        or_word(page, bits >> (to & 7));
        done += take;
    }
}

/// The first 8 bytes as a big-endian word, 0 for the bytes that are not there.
fn word(bytes: &[u8]) -> u64 {
    let mut all = [0; 8];
    if let Some(b) = bytes.first_chunk() {
        all = *b;
    } else {
        for (to, b) in all.iter_mut().zip(bytes) {
            *to = *b;
        }
    }
    u64::from_be_bytes(all)
}

/// Ors a big-endian word into the first 8 bytes, or as many as there are.
fn or_word(bytes: &mut [u8], word: u64) {
    if let Some(b) = bytes.first_chunk_mut() {
        *b = (u64::from_be_bytes(*b) | word).to_be_bytes();
    } else {
        for (to, b) in bytes.iter_mut().zip(word.to_be_bytes()) {
            *to |= b;
        }
    }
}

impl fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bitmap({} x {})", self.width, self.height)
    }
}

/// Decodes a code 4 page (`page.kind` is [`PageKind::G4`](crate::container::PageKind::G4): the
/// caller routes by kind, and this reads the strip as T.6 whatever the kind says).
///
/// # Errors
///
/// A [`Refusal`] with the code of spec 0001 §7 (`g4-tags`, `g4-coder` or `too-large`; no page
/// number: the caller adds it).
pub fn decode_g4(page: &Page<'_>) -> Result<Bitmap, Refusal> {
    g4::decode(page)
}

/// Opens a 34720 page (`page.kind` is [`PageKind::Ptc`](crate::container::PageKind::Ptc): the caller
/// routes by kind, and this reads the strip as MDI-FORMAT §10 whatever the kind says). Its rows are
/// decoded as they are asked for.
///
/// Nothing is allocated before the strip's header, its band table and the strip's length for its
/// size have passed. Then a window of at most 14.5 MB is, whatever the page's height; the page is
/// never whole in memory. Its pixels are in the file's total since `Document::parse` and are not added
/// here.
///
/// ```no_run
/// # fn f(page: &mdi_convert::container::Page<'_>) -> Result<(), mdi_convert::refusal::Refusal> {
/// use mdi_convert::raster;
///
/// let mut picture = raster::decode_ptc(page)?;
/// println!("{} x {}, {:?}", picture.width(), picture.height(), picture.colour());
/// while let Some(rows) = picture.next_rows()? {
///     // One to sixteen whole rows of the image, from its top.
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// A [`Refusal`] with the code of spec 0001 §7 (`ptc-header`, `ptc-layout` or `too-large`; no page
/// number: the caller adds it). A fault in the bands is [`PtcPage::next_rows`]'s.
pub fn decode_ptc<'a>(page: &Page<'a>) -> Result<PtcPage<'a>, Refusal> {
    ptc::decode(page)
}

/// The page's `kind` in the report (spec 0001 §5): `vector`, `ptc`, `ptc-grey`, `blcr`, `blct` or
/// `g4`. Reads tag 277 of a 34720 page and the token of a 34718 page's image; decodes nothing.
///
/// A 34718 page whose header cannot be read is the decoder's refusal, so this is called once the
/// page is written: such a page has no report. Before that, an unreadable header reads `blcr`.
#[must_use]
pub fn report_kind(page: &Page<'_>) -> &'static str {
    match page.kind {
        PageKind::Vector => "vector",
        PageKind::Ptc if page.samples_per_pixel == 1 => "ptc-grey",
        PageKind::Ptc => "ptc",
        PageKind::Blc => match blc::read_page(page).map(|image| image.token) {
            Ok(blc::Token::Blct) => "blct",
            Ok(blc::Token::Blcr) | Err(_) => "blcr",
        },
        PageKind::G4 => "g4",
    }
}

/// The decoder of one document's 34718 pages, with what they share (spec 0001 §8): the file's totals
/// of pixels, marks and drawn pixels, and the document's shape table (`DICT`), read on the first
/// `BLCT` page that uses it.
///
/// ```no_run
/// # fn f(bytes: &[u8]) -> Result<(), mdi_convert::refusal::Refusal> {
/// use mdi_convert::container::{Document, PageKind};
/// use mdi_convert::raster::Decoder;
///
/// let doc = Document::parse(bytes)?;
/// let mut decoder = Decoder::new(&doc);
/// for page in doc.pages.iter().filter(|p| p.kind == PageKind::Blc) {
///     let bitmap = decoder.decode_blc(page)?;
/// }
/// # Ok(())
/// # }
/// ```
pub struct Decoder<'a> {
    file: blct::File<'a>,
}

impl<'a> Decoder<'a> {
    /// A decoder for the pages of `doc`. Nothing is read or allocated yet.
    #[must_use]
    pub fn new(doc: &Document<'a>) -> Decoder<'a> {
        Decoder {
            file: blct::File::new(doc),
        }
    }

    /// As [`Decoder::new`], with tag 37680's compound file already opened, as [`convert`] does for
    /// the fonts (`None` when the tag is not there or not readable): `DICT` is read from that open,
    /// as from a fresh one, and the tag is not opened again (spec 0001 §8, once a file).
    ///
    /// [`convert`]: crate::convert::convert
    #[must_use]
    pub fn with_ole2(
        doc: &Document<'a>,
        opened: Option<Result<crate::ole2::Ole2<'a>, crate::ole2::Ole2Error>>,
    ) -> Decoder<'a> {
        Decoder {
            file: blct::File::with_ole2(doc, opened),
        }
    }

    /// Decodes a 34718 page (`page.kind` is [`PageKind::Blc`](crate::container::PageKind::Blc): the
    /// caller routes by kind) of this decoder's document.
    ///
    /// The page's own pixels are in the file's total since `Document::parse` and are not added here.
    /// A `BLCT` page adds its `PAGE` image's pixels, its marks and its drawn pixels, and does so again
    /// when it is decoded again: each page is to be decoded once.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] with the code of spec 0001 §7 (`blc-header`, `blc-coder`, `blct-sections`,
    /// `blct-dict`, `blct-positions` or `too-large`; no page number: the caller adds it).
    pub fn decode_blc(&mut self, page: &Page<'_>) -> Result<Bitmap, Refusal> {
        let image = blc::read_page(page)?;
        match image.token {
            blc::Token::Blcr => blc::decode_image(image.data, &image.header),
            blc::Token::Blct => self.file.decode(&image),
        }
    }

    /// As [`Decoder::decode_blc`], with the drawn pixels of a `BLCT` page's shapes (0 for `BLCR`),
    /// which the page's marks add to after it (spec 0001 §8, "Work").
    pub(crate) fn decode_blc_drawn(&mut self, page: &Page<'_>) -> Result<(Bitmap, u64), Refusal> {
        let image = blc::read_page(page)?;
        match image.token {
            blc::Token::Blcr => blc::decode_image(image.data, &image.header).map(|b| (b, 0)),
            blc::Token::Blct => self.file.decode_drawn(&image),
        }
    }

    /// As [`Decoder::decode_blc`], but a `BLCT` page's atlases' pixels go to `charge`, the one total
    /// of the file's pixels that a PDF keeps (`Budget`), and not to this decoder's own. The page's
    /// own pixels are the caller's to charge. Its shapes' drawn pixels go to `drawn`, the PDF's
    /// totals of the page and the file, which the page's marks add to after it (spec 0001 §8, "Work").
    pub(crate) fn decode_blc_charging(
        &mut self,
        page: &Page<'_>,
        charge: &mut blct::ChargePixels<'_>,
        drawn: &mut Drawn,
    ) -> Result<Bitmap, Refusal> {
        let image = blc::read_page(page)?;
        match image.token {
            blc::Token::Blcr => blc::decode_image(image.data, &image.header),
            blc::Token::Blct => self.file.decode_charging(&image, charge, drawn),
        }
    }
}

impl fmt::Debug for Decoder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoder").finish_non_exhaustive()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test
mod tests {
    use super::*;

    #[test]
    fn or_bits_sets_the_source_s_bits_and_no_other() {
        // 20 bytes a row: every place in a byte of both, every length, ends at the row's last bit.
        let src: Vec<u8> = (0..20u32).map(|i| (i * 167 + 91) as u8).collect();
        let bit = |row: &[u8], x: u32| row.get((x >> 3) as usize).unwrap() >> (7 - (x & 7)) & 1;
        for n in 0..=136 {
            for (at, from) in (0..8).flat_map(|a| (0..8).map(move |f| (a, f))) {
                for (at, from) in [(at, from), (160 - n - at, 160 - n - from)] {
                    let mut dst = vec![0u8; 20];
                    *dst.first_mut().unwrap() = 0x80;
                    or_bits(&mut dst, at, &src, from, n);
                    for x in 0..160 {
                        let ink = x >= at && x < at + n && bit(&src, from + x - at) == 1;
                        assert_eq!(bit(&dst, x) == 1, ink || x == 0, "{at} {from} {n} {x}");
                    }
                }
            }
        }
    }

    #[test]
    fn get_is_white_outside_the_image_even_where_the_pad_bits_are_set() {
        let mut bm = Bitmap::new(9, 2).unwrap();
        bm.data_mut().fill(0xFF);
        assert!(bm.get(0, 0) && bm.get(8, 1));
        // Bits 9 .. 15 of a row are pad: set, but outside.
        assert!(!bm.get(9, 0) && !bm.get(15, 1));
        assert!(!bm.get(0, 2) && !bm.get(u32::MAX, 0) && !bm.get(0, u32::MAX));
    }
}

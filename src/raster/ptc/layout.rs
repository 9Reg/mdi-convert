//! Code 34720: the strip's header, band table, tiles and substreams (MDI-FORMAT §10). Spec 0001 §7
//! rows `ptc-header` and `ptc-layout`.
//!
//! [`Header::read`] checks the 86 header bytes against the page's tags, the band table, the
//! bands' and tiles' numbers and the strip's length for them, and allocates nothing: the band table
//! stays in the strip and is read where it is. [`Header::substreams`] walks one band's tiles and
//! gives each substream's count and bits, every length held to the bytes left in its container
//! before it is subtracted.

use crate::bytes::{u16_at, u32_at};
use crate::container::Page;
use crate::refusal::{Code, Refusal};

/// Bytes of the strip header.
pub(crate) const HEADER_LEN: usize = 86;
/// Rows in a band.
pub(crate) const BAND_ROWS: u32 = 16;
/// Spec 0001 §8, row "Bands (34720), and tiles in a band": 1 250 bands.
const MAX_BANDS: u64 = 1_250;
/// The same row: 79 tiles in a band.
const MAX_TILES: u64 = 79;
/// The widest tile.
const MAX_TILE_WIDTH: u32 = 256;
/// The quantiser values seen (the header's 48 and 52).
const QUANTISERS: [u32; 3] = [0xd567, 0x4cd36, 0x8ed91];
/// Header bytes that are not in the table's rows, all 0: `(from, to)`.
const ZERO_BYTES: [(usize, usize); 3] = [(12, 20), (28, 40), (56, 60)];

fn header(detail: String) -> Refusal {
    Refusal::new(Code::PtcHeader, detail)
}

fn layout(detail: String) -> Refusal {
    Refusal::new(Code::PtcLayout, detail)
}

/// One substream of one tile: where its macroblocks stand in its plane, how many coded values it
/// holds and its bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Substream<'a> {
    /// 0 luma, 1 Co, 2 Cg.
    pub component: usize,
    /// The plane's macroblock column the substream's first macroblock stands in.
    pub first: usize,
    /// Macroblocks in the substream (the tile's, halved for chroma).
    pub m: usize,
    /// Coded values, at most [`full_count`].
    pub count: usize,
    /// The bits after the substream's four bytes.
    pub bits: &'a [u8],
}

/// The most coded values a substream of `m` macroblocks holds: 256 m for luma, 128 m for chroma.
pub(crate) fn full_count(component: usize, m: usize) -> usize {
    m * if component == 0 { 256 } else { 128 }
}

/// A strip's header, read and checked. The strip is held, never copied.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Header<'a> {
    strip: &'a [u8],
    width: u32,
    height: u32,
    components: usize,
    quantiser: u32,
    tile_width: u32,
    bands: usize,
    tiles: usize,
}

/// The tile width the table gives for a page `width` across: min(256, `width` rounded up to a
/// multiple of 32).
fn expected_tile_width(width: u32) -> u32 {
    width.div_ceil(32).saturating_mul(32).min(MAX_TILE_WIDTH)
}

impl<'a> Header<'a> {
    /// Reads and checks the header of `page`'s strip: the 86 bytes against the constants and the
    /// page's tags, the band table, and the strip's length against the least its layout needs
    /// (86 + 4 bands + (2 + 4 components) tiles a band). Nothing is allocated.
    ///
    /// # Errors
    ///
    /// `ptc-header`: the strip is under 86 + 4 bands bytes; a constant, the quantiser, the
    /// component pair or the tile width is not one seen; the pair does not match tag 277; a size is
    /// 0 or not the tags'; W = 1 with three components. `ptc-layout`: a band offset breaks its row
    /// of the table; the strip is shorter than its bands and tiles need. `too-large`: past the
    /// rows for bands and tiles of spec 0001 §8 (the container's picture caps keep a page under
    /// them).
    pub(crate) fn read(page: &Page<'a>) -> Result<Header<'a>, Refusal> {
        let strip = page.strip;
        if strip.len() < HEADER_LEN {
            return Err(header(format!(
                "strip is {} bytes, the header is {HEADER_LEN}",
                strip.len()
            )));
        }
        let le32 = |at: usize| u32_at(strip, at as u64).unwrap_or_default();
        let le16 = |at: usize| u16_at(strip, at as u64).unwrap_or_default();
        let want32 = |at: usize, want: u32| -> Result<(), Refusal> {
            match le32(at) {
                v if v == want => Ok(()),
                v => Err(header(format!("byte {at} is {v:#x}, not {want:#x}"))),
            }
        };
        let want16 = |at: usize, want: u16| -> Result<(), Refusal> {
            match le16(at) {
                v if v == want => Ok(()),
                v => Err(header(format!("byte {at} is {v:#x}, not {want:#x}"))),
            }
        };

        if strip.get(..8) != Some(b"PTC+MSHM") {
            return Err(header(format!(
                "token is {:02x?}, not PTC+MSHM",
                strip.get(..8).unwrap_or_default()
            )));
        }
        want32(8, 0x14)?;
        // The strip is held to 256 MiB by the container, so this fits a u32.
        let body = u32::try_from(strip.len() - HEADER_LEN).unwrap_or(u32::MAX);
        want32(20, body)?;
        want32(40, body)?;
        want32(24, 1)?;
        want16(44, 2)?;
        want16(46, 1)?;
        let quantiser = le32(48);
        if le32(52) != quantiser {
            return Err(header(format!(
                "byte 52 is {:#x}, byte 48 is {quantiser:#x}",
                le32(52)
            )));
        }
        if !QUANTISERS.contains(&quantiser) {
            return Err(header(format!("quantiser is {quantiser:#x}, not one seen")));
        }
        let (height, width) = (le32(60), le32(64));
        if height == 0 || width == 0 {
            return Err(header(format!("size is {width} x {height}")));
        }
        if width != page.width {
            return Err(header(format!(
                "width is {width}, tag 256 is {}",
                page.width
            )));
        }
        if height != page.height {
            return Err(header(format!(
                "height is {height}, tag 257 is {}",
                page.height
            )));
        }
        if le32(68) != le32(72) {
            return Err(header(format!(
                "byte 72 is {}, byte 68 is {}",
                le32(72),
                le32(68)
            )));
        }
        want32(76, 8)?;
        let components = le16(80);
        if le16(82) != components {
            return Err(header(format!(
                "byte 82 is {}, byte 80 is {components}",
                le16(82)
            )));
        }
        if components != 1 && components != 3 {
            return Err(header(format!("components are {components}, not 1 or 3")));
        }
        if components != page.samples_per_pixel {
            return Err(header(format!(
                "components are {components}, tag 277 is {}",
                page.samples_per_pixel
            )));
        }
        if width == 1 && components == 3 {
            return Err(header("width 1 with 3 components".to_string()));
        }
        let tile_width = u32::from(le16(84));
        if tile_width != expected_tile_width(width) {
            return Err(header(format!(
                "tile width is {tile_width}, not {} for width {width}",
                expected_tile_width(width)
            )));
        }
        for (from, to) in ZERO_BYTES {
            if let Some((at, x)) = strip
                .get(from..to)
                .and_then(|b| b.iter().enumerate().find(|&(_, &x)| x != 0))
            {
                return Err(header(format!("byte {} is {x:#x}, not 0", from + at)));
            }
        }

        let bands = 2 * u64::from(height.div_ceil(2 * BAND_ROWS));
        let tiles = u64::from(width.div_ceil(tile_width));
        // Not reached through a page: `ptc/mod.rs` refuses a page over 20,000 a side first, which
        // is exactly 1,250 bands and 79 tiles. Kept for a caller of `Header::read` alone: it is
        // the only bound on `tiles`, and `substreams` allocates `tiles * components` slots, which
        // the strip's own length (up to 256 MiB, 12 bytes a tile at least) would allow in the
        // millions.
        if bands > MAX_BANDS || tiles > MAX_TILES {
            return Err(Refusal::new(
                Code::TooLarge,
                format!(
                    "34720 bands {bands} (at most {MAX_BANDS}), tiles in a band {tiles} (at most {MAX_TILES})"
                ),
            ));
        }
        let table_end = HEADER_LEN as u64 + 4 * bands;
        let len = strip.len() as u64;
        if len < table_end {
            return Err(header(format!(
                "strip is {len} bytes, 86 + 4 x {bands} bands is {table_end}"
            )));
        }
        // The offsets, checked where they stand: the first is 0, none is less than the one before,
        // none is past the bytes after the table.
        let room = len - table_end;
        let mut before = 0u32;
        for b in 0..bands {
            let at = HEADER_LEN as u64 + 4 * b;
            let off = u32_at(strip, at).unwrap_or_default();
            if b == 0 && off != 0 {
                return Err(layout(format!("band 0 starts at {off}, not 0")));
            }
            if off < before {
                return Err(layout(format!(
                    "band {b} starts at {off}, band {} at {before}",
                    b - 1
                )));
            }
            if u64::from(off) > room {
                return Err(layout(format!(
                    "band {b} starts at {off}, the bands have {room} bytes"
                )));
            }
            before = off;
        }
        // A tile is at least its length and a substream's four bytes a component.
        let components = usize::from(components);
        let tile_min = 2 + 4 * components as u64;
        let least = table_end.saturating_add(tile_min.saturating_mul(tiles).saturating_mul(bands));
        if len < least {
            return Err(layout(format!(
                "strip is {len} bytes, {bands} bands of {tiles} tiles need {least}"
            )));
        }
        Ok(Header {
            strip,
            width,
            height,
            components,
            quantiser,
            tile_width,
            // Under MAX_BANDS and MAX_TILES.
            bands: bands as usize,
            tiles: tiles as usize,
        })
    }

    /// Pixels across (tag 256).
    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    /// Pixels down (tag 257).
    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    /// Bands, 2 ⌈H / 32⌉: band 0 is the page's bottom.
    pub(crate) fn bands(&self) -> usize {
        self.bands
    }

    /// 1 (grey) or 3 (Y, Co, Cg).
    pub(crate) fn components(&self) -> usize {
        self.components
    }

    /// The header's value at 48: the quantiser, 0xd567, 0x4cd36 or 0x8ed91.
    pub(crate) fn quantiser(&self) -> u32 {
        self.quantiser
    }

    /// Tiles in a band.
    #[cfg(test)]
    pub(crate) fn tiles(&self) -> usize {
        self.tiles
    }

    /// Macroblocks in tile `t` of luma: the tile's width / 16, and in the right-edge tile ⌈w / 16⌉
    /// rounded up to even.
    fn tile_macroblocks(&self, t: usize) -> usize {
        let full = (self.tile_width / 16) as usize;
        if t + 1 < self.tiles {
            return full;
        }
        let used = self
            .width
            .saturating_sub(self.tile_width * (self.tiles as u32 - 1));
        let m = (used.div_ceil(16) as usize).div_ceil(2) * 2;
        m.min(full)
    }

    /// Macroblocks across the luma's plane, an even number (a chroma plane has half).
    pub(crate) fn across(&self) -> usize {
        (self.tile_width / 16) as usize * (self.tiles - 1) + self.tile_macroblocks(self.tiles - 1)
    }

    /// Band `b`'s bytes: from its offset to the next band's, the last to the strip's end.
    fn band_bytes(&self, b: usize) -> Result<&'a [u8], Refusal> {
        let table_end = HEADER_LEN + 4 * self.bands;
        let off = |i: usize| {
            u32_at(self.strip, (HEADER_LEN + 4 * i) as u64).map(|o| table_end + o as usize)
        };
        let start = off(b);
        let end = if b + 1 < self.bands {
            off(b + 1)
        } else {
            Some(self.strip.len())
        };
        start
            .zip(end)
            .and_then(|(s, e)| self.strip.get(s..e))
            .ok_or_else(|| layout(format!("band {b} is not in the strip")))
    }

    /// The substreams of band `b`, tile by tile, each tile's components in order.
    ///
    /// # Errors
    ///
    /// `ptc-layout`: `b` is past the last band; a tile or substream length is outside its bounds; the
    /// band does not hold exactly ⌈W / tile width⌉ tiles or has bytes left; a tile does not hold
    /// exactly its components' substreams or has bytes left; a count is over the full count, or is 0
    /// with bits.
    pub(crate) fn substreams(&self, b: usize) -> Result<Vec<Substream<'a>>, Refusal> {
        if b >= self.bands {
            return Err(layout(format!("band {b}, the strip has {}", self.bands)));
        }
        let mut rest = self.band_bytes(b)?;
        let mut out = Vec::with_capacity(self.tiles * self.components);
        let tile_min = 2 + 4 * self.components;
        for t in 0..self.tiles {
            let len = u16_at(rest, 0).map(usize::from).ok_or_else(|| {
                layout(format!(
                    "band {b} has {t} tiles, the page needs {}",
                    self.tiles
                ))
            })?;
            if len < tile_min || len > rest.len() {
                return Err(layout(format!(
                    "band {b} tile {t}: length {len}, at least {tile_min} and at most {}",
                    rest.len()
                )));
            }
            let (tile, after) = rest.split_at_checked(len).unwrap_or_default();
            rest = after;
            let mut body = tile.get(2..).unwrap_or_default();
            let mb = self.tile_macroblocks(t);
            for component in 0..self.components {
                let sub_len = u16_at(body, 0).map(usize::from).filter(|_| body.len() >= 4);
                let Some(sub_len) = sub_len else {
                    return Err(layout(format!(
                        "band {b} tile {t} holds {component} substreams, the page needs {}",
                        self.components
                    )));
                };
                if sub_len < 4 || sub_len > body.len() {
                    return Err(layout(format!(
                        "band {b} tile {t} substream {component}: length {sub_len}, at least 4 and at most {}",
                        body.len()
                    )));
                }
                let (sub, after) = body.split_at_checked(sub_len).unwrap_or_default();
                body = after;
                let count = usize::from(u16_at(sub, 2).unwrap_or_default());
                let bits = sub.get(4..).unwrap_or_default();
                let (m, first) = if component == 0 {
                    (mb, t * (self.tile_width / 16) as usize)
                } else {
                    (mb / 2, t * (self.tile_width / 32) as usize)
                };
                let full = full_count(component, m);
                if count > full {
                    return Err(layout(format!(
                        "band {b} tile {t} substream {component}: count {count} is over the full count {full}"
                    )));
                }
                if count == 0 && !bits.is_empty() {
                    return Err(layout(format!(
                        "band {b} tile {t} substream {component}: count 0 with {} bytes of bits",
                        bits.len()
                    )));
                }
                out.push(Substream {
                    component,
                    first,
                    m,
                    count,
                    bits,
                });
            }
            if !body.is_empty() {
                return Err(layout(format!(
                    "band {b} tile {t}: {} bytes left after its {} substreams",
                    body.len(),
                    self.components
                )));
            }
        }
        if !rest.is_empty() {
            return Err(layout(format!(
                "band {b}: {} bytes left after its {} tiles",
                rest.len(),
                self.tiles
            )));
        }
        Ok(out)
    }
}

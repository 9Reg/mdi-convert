//! Code 34718, `BLCR`: the context coder of MDI-FORMAT §12. Spec 0001 §7 rows `blc-header` and
//! `blc-coder`.
//!
//! A band of 60 rows is one colour, or coded pixel by pixel. A pixel is the predictor's guess of
//! its context (10 neighbours) xor "this guess is wrong", and the wrong guesses are coded as run
//! lengths, one run counter a context. Only the last two rows are held (a byte a pixel, with a
//! white margin and the pads in them), so a page costs its bitmap and little else.

use super::Bitmap;
use super::bits::BitReader;
use crate::container::Page;
use crate::limits;
use crate::refusal::{Code, Refusal};

/// Strip bytes 0-13 and 16-23 are constants; 14-15 and 30-31 are not read.
const HEAD: [(usize, &[u8]); 2] = [
    (0, &[0x18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff]),
    (16, &[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]),
];
/// Where the image form (`96 00`, token, ...) starts in a page's strip.
const IMAGE_AT: usize = 24;
/// Rows in a band.
const BAND: u32 = 60;
/// An image's bands start here, from its `96 00`.
const BANDS_AT: usize = 16;
/// The predictor's start by the number of black pixels in the context (0 to 10).
const Q_START: [u8; 11] = [7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0];
/// k' rises by this at k = 0..5 (and up) after a run of right guesses ...
const K_UP: [u16; 6] = [3, 3, 4, 5, 6, 8];
/// ... and falls by this at k = 0..6 (and up) after a wrong one.
const K_DOWN: [u16; 7] = [0, 3, 6, 6, 8, 10, 12];
const K_START: u16 = 16;
/// k' is clamped to this. Not equivalent to 225: after 53 words of one context a cap of 225 reads
/// k = 4 where this reads 3 (`a_cap_of_225_to_227_gives_another_picture`); 225 refuses 98 of the
/// 103 local pages.
const K_MAX: u16 = 224;

fn header(detail: String) -> Refusal {
    Refusal::new(Code::BlcHeader, detail)
}

fn coder(detail: String) -> Refusal {
    Refusal::new(Code::BlcCoder, detail)
}

/// One context's state.
#[derive(Clone, Copy)]
struct Ctx {
    /// The predictor, 0..=7: white at 4 and over.
    q: u8,
    k: u16,
    /// Pixels left in the run, -1 when a new word is due.
    run: i32,
    /// The run ends in a wrong guess (a `1` word), not in a right one.
    miss: bool,
}

/// The 1024 contexts, as a fresh page has them.
fn fresh() -> Vec<Ctx> {
    (0..1024u32)
        .map(|c| Ctx {
            q: Q_START
                .get(c.count_ones() as usize)
                .copied()
                .unwrap_or_default(),
            k: K_START,
            run: -1,
            miss: false,
        })
        .collect()
}

fn read_bit(rd: &mut BitReader<'_>, band: u32, what: &str) -> Result<u32, Refusal> {
    let b = rd.peek(1);
    rd.advance(1)
        .ok_or_else(|| coder(format!("band {band}: data ran out in {what}")))?;
    Ok(b)
}

/// Skips to the next byte boundary; the skipped bits must be 0.
fn align(rd: &mut BitReader<'_>, band: u32) -> Result<(), Refusal> {
    let skip = ((8 - rd.pos() % 8) % 8) as u32;
    let bits = rd.peek(skip);
    if bits != 0 {
        return Err(coder(format!(
            "band {band}: pad bits {bits:0width$b}, not 0",
            width = skip as usize
        )));
    }
    rd.advance(skip)
        .ok_or_else(|| coder(format!("band {band}: data ran out in the pad bits")))
}

/// What follows a page's strip header (bytes 0-23): the image form from byte 24.
pub(crate) struct PageImage<'a> {
    pub(crate) token: Token,
    pub(crate) header: Header,
    /// From the image's `96 00` to the strip's end.
    pub(crate) data: &'a [u8],
}

/// Reads a page's strip header and its image's header, and holds the size to the page's tags and
/// the picture caps. No pixel is decoded.
pub(crate) fn read_page<'a>(page: &Page<'a>) -> Result<PageImage<'a>, Refusal> {
    check_head(page.strip)?;
    let data = page.strip.get(IMAGE_AT..).unwrap_or_default();
    let (token, hdr) = read_header(data)?;
    if (hdr.width, hdr.height) != (page.width, page.height) {
        return Err(header(format!(
            "image {} x {}, tags {} x {}",
            hdr.width, hdr.height, page.width, page.height
        )));
    }
    // Held to the caps before anything is made (spec 0001 §8).
    if let Some(what) = limits::picture_size_error(hdr.width, hdr.height) {
        return Err(Refusal::new(Code::TooLarge, format!("picture page {what}")));
    }
    Ok(PageImage {
        token,
        header: hdr,
        data,
    })
}

/// Strip bytes 0-23 against the constants; the first byte that differs is named with its value.
fn check_head(strip: &[u8]) -> Result<(), Refusal> {
    for &(start, want) in &HEAD {
        let end = start + want.len();
        let Some(got) = strip.get(start..end) else {
            return Err(header(format!(
                "strip is {} bytes, bytes {start} to {} are constants",
                strip.len(),
                end - 1
            )));
        };
        if let Some((i, (g, w))) = got.iter().zip(want).enumerate().find(|(_, (g, w))| g != w) {
            return Err(header(format!(
                "strip byte {} is {g:#04x}, not {w:#04x}",
                start + i
            )));
        }
    }
    Ok(())
}

/// Bytes as hex pairs ("96 00").
pub(crate) fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What an image form's token says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    /// `BLCR`: the bands of one image.
    Blcr,
    /// `BLCT`: the sections of a page of marks (only a page's own image).
    Blct,
}

/// What an image form's header says: its size, both at least 1. Nothing is checked against the
/// tags or the caps here, so a caller can charge the pixels before [`decode_image`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Header {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Reads an image form's header: `96 00`, the token, 2 bytes not read, height and width (LE u32).
fn read_header(data: &[u8]) -> Result<(Token, Header), Refusal> {
    if data.get(..2) != Some(&[0x96, 0]) {
        return Err(header(match data.get(..2) {
            Some(b) => format!("image starts {}, not 96 00", hex(b)),
            None => format!("image is {} bytes, 96 00 is its first two", data.len()),
        }));
    }
    let token = match data.get(2..6) {
        Some(b"BLCR") => Token::Blcr,
        Some(b"BLCT") => Token::Blct,
        Some(t) => return Err(header(format!("token is {}, not BLCR or BLCT", hex(t)))),
        None => {
            return Err(header(format!(
                "image is {} bytes, the token is bytes 2 to 5",
                data.len()
            )));
        }
    };
    let le = |at: usize| {
        data.get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| {
                header(format!(
                    "image is {} bytes, the size is bytes {at} to {}",
                    data.len(),
                    at + 3
                ))
            })
    };
    let (height, width) = (le(8)?, le(12)?);
    if height == 0 || width == 0 {
        return Err(coder(format!("image {width} x {height}, a side is 0")));
    }
    Ok((token, Header { width, height }))
}

/// The header of an image inside a `BLCT` page (`RESI`, `PAGE`, `DICT`), which must be `BLCR`: a
/// wrong token or a short header is `blct-sections` there, not `blc-header` (spec 0001 §7); a side
/// of 0 stays `blc-coder`.
pub(crate) fn read_inner_header(data: &[u8]) -> Result<Header, Refusal> {
    let sections = |detail: String| Refusal::new(Code::BlctSections, detail);
    match read_header(data) {
        Ok((Token::Blcr, hdr)) => Ok(hdr),
        Ok((Token::Blct, _)) => Err(sections("token of an inner image is BLCT".into())),
        Err(r) if r.code == Code::BlcHeader => Err(sections(r.detail)),
        Err(r) => Err(r),
    }
}

/// Decodes the bands of a `BLCR` image form whose header was read: they must end on the last byte
/// of `data`. The caller has checked the size against its tags or its own caps: the bitmap is
/// made at that size.
pub(crate) fn decode_image(data: &[u8], hdr: &Header) -> Result<Bitmap, Refusal> {
    let bands = hdr.height.div_ceil(BAND);
    let body = data.get(BANDS_AT..).unwrap_or_default();
    if (body.len() as u64) < u64::from(bands) {
        return Err(coder(format!(
            "{} bytes for {bands} bands, one byte a band at least",
            body.len()
        )));
    }
    let mut bm = Bitmap::with_size(hdr.width, hdr.height)?;
    decode_bands(&mut bm, body)?;
    Ok(bm)
}

/// The decoding state that crosses rows and bands.
struct State {
    ctx: Vec<Ctx>,
    /// Rows -2, -1 and the one being made: a byte a pixel, 2 white bytes either side of the P
    /// pixels (P = the width up to a multiple of 8), pads included.
    r2: Vec<u8>,
    r1: Vec<u8>,
    cur: Vec<u8>,
}

fn decode_bands(bm: &mut Bitmap, body: &[u8]) -> Result<(), Refusal> {
    let (w, h) = (bm.width() as usize, bm.height());
    let padded = w.next_multiple_of(8);
    let mut st = State {
        ctx: fresh(),
        r2: vec![0; padded + 4],
        r1: vec![0; padded + 4],
        cur: vec![0; padded + 4],
    };
    let mut rd = BitReader::new(body);
    for band in 0..h.div_ceil(BAND) {
        let (y0, y1) = (band * BAND, ((band + 1) * BAND).min(h));
        let mode =
            read_bit(&mut rd, band, "a band mode")? << 1 | read_bit(&mut rd, band, "a band mode")?;
        // Per row of the band, row 0 first: one colour (and which), as the flags say.
        let mut flat = [false; BAND as usize];
        let mut black = [false; BAND as usize];
        match mode {
            0b10 => {
                let white = read_bit(&mut rd, band, "a band colour")? == 1;
                flat.fill(true);
                black.fill(!white);
            }
            0b01 => {
                // Row 59 first, also for the rows a short last band does not have.
                for f in flat.iter_mut().rev() {
                    *f = read_bit(&mut rd, band, "row flags")? == 1;
                }
                for b in black.iter_mut().rev() {
                    *b = read_bit(&mut rd, band, "row flags")? == 0;
                }
            }
            0b00 => {}
            _ => return Err(coder(format!("band {band}: mode 11"))),
        }
        for c in &mut st.ctx {
            c.run = -1;
        }
        for (i, y) in (y0..y1).enumerate() {
            if flat.get(i) == Some(&true) {
                let colour = u8::from(black.get(i) == Some(&true));
                st.cur
                    .get_mut(2..2 + padded)
                    .unwrap_or_default()
                    .fill(colour);
            } else {
                coded_row(&mut st, &mut rd, w, padded, band)?;
            }
            put_row(bm, y, &st.cur, w);
            std::mem::swap(&mut st.r2, &mut st.r1);
            std::mem::swap(&mut st.r1, &mut st.cur);
        }
        // A `1` word's wrong guess must come before the band ends (a `0` word may run past it:
        // every coded band of the local pages ends so).
        if let Some((i, c)) = st
            .ctx
            .iter()
            .enumerate()
            .find(|(_, c)| c.miss && c.run >= 0)
        {
            return Err(coder(format!(
                "band {band}: context {i} ends the band with a `1` word, {} right guesses left and a wrong one due",
                c.run
            )));
        }
        // Every band ends on a byte boundary, one-colour bands after their colour bit too.
        align(&mut rd, band)?;
    }
    if rd.pos() != rd.len_bits() {
        return Err(coder(format!(
            "{} bytes after the last band",
            (rd.len_bits() - rd.pos()) / 8
        )));
    }
    Ok(())
}

/// Packs a row's first `w` pixels into the bitmap; its pad bits stay 0.
fn put_row(bm: &mut Bitmap, y: u32, cur: &[u8], w: usize) {
    let stride = bm.stride();
    let start = y as usize * stride;
    let row = bm.data_mut().get_mut(start..start + stride);
    let px = cur.get(2..2 + w);
    if let (Some(row), Some(px)) = (row, px) {
        for (byte, eight) in row.iter_mut().zip(px.chunks(8)) {
            *byte = eight
                .iter()
                .enumerate()
                .fold(0, |a, (i, &p)| a | p << (7 - i));
        }
    }
}

/// One coded row into `st.cur`: `w` pixels, then the pads up to `padded`.
fn coded_row(
    st: &mut State,
    rd: &mut BitReader<'_>,
    w: usize,
    padded: usize,
    band: u32,
) -> Result<(), Refusal> {
    // Pixel x is at index x + 2. The windows hold row -2's x-1..x+1, row -1's x-2..x+2 and the two
    // pixels to the left, and slide by one pixel a step.
    let px = |row: &[u8], i: usize| u32::from(row.get(i).copied().unwrap_or(0));
    let mut w2 = px(&st.r2, 1) << 2 | px(&st.r2, 2) << 1 | px(&st.r2, 3);
    let mut w1 = (0..5).fold(0, |a, i| a << 1 | px(&st.r1, i));
    let mut left = 0u32;
    let mut last = 0u8;
    for x in 0..padded {
        let c = (w2 << 7 | w1 << 2 | left) as usize;
        let cx = st
            .ctx
            .get_mut(c)
            .ok_or_else(|| coder(format!("band {band}: context out of range")))?;
        let val = if x < w {
            if cx.run < 0 {
                let k = u32::from(cx.k >> 4);
                if read_bit(rd, band, "a run word")? == 0 {
                    cx.run = 1 << k;
                    cx.miss = false;
                    let up = K_UP.get(k.min(5) as usize).copied().unwrap_or_default();
                    cx.k = (cx.k + up).min(K_MAX);
                } else {
                    let n = rd.peek(k);
                    rd.advance(k)
                        .ok_or_else(|| coder(format!("band {band}: data ran out in a run word")))?;
                    cx.run = n as i32;
                    cx.miss = true;
                    let down = K_DOWN.get(k.min(6) as usize).copied().unwrap_or_default();
                    // The floor is a net: from k' = 16 no run of words takes k' under 13.
                    cx.k = cx.k.saturating_sub(down);
                }
            }
            let mut wrong = false;
            if cx.miss && cx.run == 0 {
                wrong = true;
                cx.run = -1;
            } else {
                cx.run -= 1;
                if !cx.miss && cx.run == 0 {
                    cx.run = -1;
                }
            }
            u8::from(cx.q < 4) ^ u8::from(wrong)
        } else {
            last
        };
        // A pad (x >= w) copies the row's last pixel; it moves its predictor, not a counter.
        cx.q = if val == 1 {
            cx.q.saturating_sub(1)
        } else {
            (cx.q + 1).min(7)
        };
        last = val;
        if let Some(p) = st.cur.get_mut(x + 2) {
            *p = val;
        }
        left = (left << 1 | u32::from(val)) & 3;
        w2 = (w2 << 1 | px(&st.r2, x + 4)) & 7;
        w1 = (w1 << 1 | px(&st.r1, x + 5)) & 31;
    }
    Ok(())
}

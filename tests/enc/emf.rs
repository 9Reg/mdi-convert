//! Encoders for made-up vector pages (MDI-FORMAT §2, §3): the strip of a 34719 page, an EMF
//! header, one builder for each record type the reader parses, and EOF. Every number is invented.
//!
//! A builder gives a good record. A test breaks one field of it with [`put32`] or [`resize`]
//! (a size is patched with the record, never the other way round), so one fault is made at a time.
//! Offsets named in the builders are those of `[MS-EMF]` and of `src/emf/walk.rs`.

use super::file_with;

/// Bytes of the strip header: seven `u32`.
pub const STRIP_HEADER: usize = 28;
/// Bytes of the EMF header the builder writes (MDI-FORMAT §2: 132 on every page).
pub const HEADER_LEN: usize = 132;
/// `" EMF"`, at offset 40 of the header.
pub const SIGNATURE: u32 = 0x464D_4520;

/// The header's offsets.
pub mod at {
    pub const SIZE: usize = 4;
    pub const SIGNATURE: usize = 40;
    pub const N_BYTES: usize = 48;
    pub const N_RECORDS: usize = 52;
    pub const N_HANDLES: usize = 56;
    pub const N_DESCRIPTION: usize = 60;
    pub const OFF_DESCRIPTION: usize = 64;
    pub const N_PAL: usize = 68;
    pub const DEVICE: usize = 72;
    pub const MILLIMETERS: usize = 80;
    pub const CB_PIXEL_FORMAT: usize = 88;
    pub const OFF_PIXEL_FORMAT: usize = 92;
    pub const MICROMETERS: usize = 100;
}

/// Writes `v` at `at` of `b`.
pub fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Writes `v` at `at` of `b`.
pub fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

/// The `u32` at `at`.
pub fn get32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// `n` up to a multiple of 4.
pub fn up4(n: usize) -> usize {
    (n + 3) & !3
}

/// A record of `kind` whose body (after the 8-byte head) is `body`; its size is exact.
pub fn rec(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut v = kind.to_le_bytes().to_vec();
    v.extend(((8 + body.len()) as u32).to_le_bytes());
    v.extend(body);
    v
}

/// A record of `kind` and `len` bytes, the body zero.
pub fn blank(kind: u32, len: usize) -> Vec<u8> {
    rec(kind, &vec![0; len - 8])
}

/// `r` cut or zero-extended to `len` bytes, its size field the new length.
pub fn resize(mut r: Vec<u8>, len: usize) -> Vec<u8> {
    r.resize(len, 0);
    put32(&mut r, 4, len as u32);
    r
}

/// `r` with `v` at `at` (a field broken).
pub fn with32(mut r: Vec<u8>, at: usize, v: u32) -> Vec<u8> {
    put32(&mut r, at, v);
    r
}

fn words(vals: &[u32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn rect(r: [i32; 4]) -> Vec<u8> {
    r.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A box that is never 0 (the bounds of records that have one).
pub const BOX: [i32; 4] = [10, 20, 300, 400];

// ---------------------------------------------------------------- simple records

/// 9, 10, 11, 12, 13, 27, 54: a point or a size, 16 bytes.
pub fn pair(kind: u32, a: i32, b: i32) -> Vec<u8> {
    rec(kind, &words(&[a as u32, b as u32]))
}

/// 17 to 22, 24, 25, 48, 58, 98, 100, 115, 37, 40: one value, 12 bytes.
pub fn word(kind: u32, v: u32) -> Vec<u8> {
    rec(kind, &v.to_le_bytes())
}

/// 28, 33, 59, 60, 61: no body, 8 bytes.
pub fn bare(kind: u32) -> Vec<u8> {
    rec(kind, &[])
}

/// 29, 30, 42, 43, 62, 64: a box, 24 bytes.
pub fn boxed(kind: u32, r: [i32; 4]) -> Vec<u8> {
    rec(kind, &rect(r))
}

/// 34.
pub fn restore_dc(rel: i32) -> Vec<u8> {
    word(34, rel as u32)
}

/// 35, 32 bytes.
pub fn set_world(m: [f32; 6]) -> Vec<u8> {
    rec(
        35,
        &m.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>(),
    )
}

/// 36, 36 bytes.
pub fn modify_world(m: [f32; 6], mode: u32) -> Vec<u8> {
    let mut b: Vec<u8> = m.iter().flat_map(|v| v.to_le_bytes()).collect();
    b.extend(mode.to_le_bytes());
    rec(36, &b)
}

/// 38, 28 bytes.
pub fn create_pen(handle: u32, style: u32, width: i32, color: u32) -> Vec<u8> {
    rec(38, &words(&[handle, style, width as u32, 0, color]))
}

/// 39, 24 bytes.
pub fn create_brush(handle: u32, style: u32, color: u32, hatch: u32) -> Vec<u8> {
    rec(39, &words(&[handle, style, color, hatch]))
}

/// 70: the data, padded to 4.
pub fn comment(data: &[u8]) -> Vec<u8> {
    let mut b = (data.len() as u32).to_le_bytes().to_vec();
    b.extend(data);
    b.resize(4 + up4(data.len()), 0);
    rec(70, &b)
}

/// 106: the escape and its data, padded to 4.
pub fn escape(code: u32, data: &[u8]) -> Vec<u8> {
    let mut b = words(&[code, data.len() as u32]);
    b.extend(data);
    b.resize(8 + up4(data.len()), 0);
    rec(106, &b)
}

/// 109, 16 bytes.
pub fn ufi(checksum: u32, index: u32) -> Vec<u8> {
    rec(109, &words(&[checksum, index]))
}

/// 119: `n` universal fonts, 8 bytes each, and optionally the 8 bytes after them.
pub fn linked_ufis(n: u32, tail: bool) -> Vec<u8> {
    let mut b = n.to_le_bytes().to_vec();
    b.resize(4 + 8 * n as usize + if tail { 8 } else { 0 }, 0);
    rec(119, &b)
}

/// 14: size 20, no palette, the size again at 16.
pub fn eof() -> Vec<u8> {
    rec(14, &words(&[0, 16, 20]))
}

// ---------------------------------------------------------------- bitmaps

/// A made-up DIB: the info (40-byte header and the colour table) and the bits.
#[derive(Clone)]
pub struct Bmp {
    pub info: Vec<u8>,
    pub bits: Vec<u8>,
}

/// An uncompressed DIB of `w` x `h` at `bpp`, with a table for 8 bits and under, stride x |h| bits.
pub fn bmp(w: i32, h: i32, bpp: u16) -> Bmp {
    let table = if bpp <= 8 { 4usize << bpp } else { 0 };
    let mut info = words(&[40, w as u32, h as u32]);
    info.extend(1u16.to_le_bytes());
    info.extend(bpp.to_le_bytes());
    info.extend(words(&[0, 0, 0, 0, 0, 0]));
    info.resize(40 + table, 0);
    let stride = (w as usize * bpp as usize).div_ceil(32) * 4;
    let bits = (0..stride * h.unsigned_abs() as usize)
        .map(|i| (i % 251) as u8)
        .collect();
    Bmp { info, bits }
}

/// A 32 bpp DIB of `w` x `h` as Windows writes it with compression 3 (`BI_BITFIELDS`): the 40-byte
/// header, then its three masks (red 00FF0000, green 0000FF00, blue 000000FF) where a table would
/// be, so `cbBmi` is 52; the bits as [`bmp`]'s.
pub fn bmp_bitfields(w: i32, h: i32) -> Bmp {
    let mut b = bmp(w, h, 32);
    put32(&mut b.info, 16, 3);
    b.info
        .extend(words(&[0x00FF_0000, 0x0000_FF00, 0x0000_00FF]));
    b
}

/// Appends `b` after the `fixed` bytes of `r` and writes the four words (offBmi, cbBmi, offBits,
/// cbBits) at `words_at`; the record is padded to 4 and its size set.
pub fn attach(mut r: Vec<u8>, fixed: usize, words_at: usize, b: &Bmp) -> Vec<u8> {
    r.truncate(fixed);
    let off_bits = fixed + b.info.len();
    put32(&mut r, words_at, fixed as u32);
    put32(&mut r, words_at + 4, b.info.len() as u32);
    put32(&mut r, words_at + 8, off_bits as u32);
    put32(&mut r, words_at + 12, b.bits.len() as u32);
    r.extend(&b.info);
    r.extend(&b.bits);
    let n = up4(r.len());
    resize(r, n)
}

/// The 80-byte fixed part of 81: SRCCOPY, usage 0, a source of 4 x 4 and a destination of 8 x 8.
pub fn stretch_dibits_fixed(rop: u32) -> Vec<u8> {
    let mut r = blank(81, 80);
    r[8..24].copy_from_slice(&rect(BOX));
    r[24..32].copy_from_slice(&words(&[100, 200]));
    r[32..40].copy_from_slice(&words(&[0, 0]));
    r[40..48].copy_from_slice(&words(&[4, 4]));
    put32(&mut r, 68, rop);
    r[72..80].copy_from_slice(&words(&[8, 8]));
    r
}

/// 81 with the DIB `b` (or none), `rop` SRCCOPY (0x00CC0020) or PATCOPY (0x00F00021).
pub fn stretch_dibits(rop: u32, b: Option<&Bmp>) -> Vec<u8> {
    let r = stretch_dibits_fixed(rop);
    match b {
        Some(b) => attach(r, 80, 48, b),
        None => r,
    }
}

/// The fixed part of 76 (100 bytes), 77 or 114 (108): a box, a destination of 8 x 8, the identity
/// source transform.
pub fn blt_fixed(kind: u32, rop: u32) -> Vec<u8> {
    let len = if kind == 76 { 100 } else { 108 };
    let mut r = blank(kind, len);
    r[8..24].copy_from_slice(&rect(BOX));
    r[24..32].copy_from_slice(&words(&[100, 200]));
    r[32..40].copy_from_slice(&words(&[8, 8]));
    put32(&mut r, 40, rop);
    let identity = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
    for (i, v) in identity.iter().enumerate() {
        r[52 + 4 * i..56 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    if len == 108 {
        r[100..108].copy_from_slice(&words(&[4, 4]));
    }
    r
}

/// 76, 77 or 114 with the DIB `b` (or none).
pub fn blt(kind: u32, rop: u32, b: Option<&Bmp>) -> Vec<u8> {
    let r = blt_fixed(kind, rop);
    let fixed = r.len();
    match b {
        Some(b) => attach(r, fixed, 84, b),
        None => r,
    }
}

/// 93: handle, usage, a 1 bpp cell.
pub fn mono_brush(handle: u32, b: &Bmp) -> Vec<u8> {
    let r = blank(93, 32);
    let mut r = attach(r, 32, 16, b);
    put32(&mut r, 8, handle);
    r
}

/// 123 (MDI-FORMAT §3.3): the embedded `kind` (81 or 77) whose original bits were `cb_bits`, and
/// the 34720 `payload` (made-up bytes here).
pub fn compressed(kind: u32, cb_bits: u32, payload: &[u8]) -> Vec<u8> {
    let part = if kind == 81 { 80 } else { 108 };
    let mut m = if kind == 81 {
        stretch_dibits_fixed(0x00CC_0020)
    } else {
        blt_fixed(77, 0x00CC_0020)
    };
    put32(&mut m, 4, part as u32 + 40 + cb_bits);
    let w = if kind == 81 { 48 } else { 84 };
    for (i, v) in [part as u32, 40, part as u32 + 40, cb_bits]
        .into_iter()
        .enumerate()
    {
        put32(&mut m, w + 4 * i, v);
    }
    let mut b = words(&[
        kind,
        2,
        32,
        part as u32,
        32 + part as u32,
        payload.len() as u32,
    ]);
    b.extend(m);
    b.extend(payload);
    rec(123, &b)
}

// ---------------------------------------------------------------- fonts and text

/// 82, 332 bytes: a face of `face` (UTF-16, terminated), weight 400.
pub fn font(handle: u32, face: &str) -> Vec<u8> {
    let mut r = blank(82, 332);
    put32(&mut r, 8, handle);
    put32(&mut r, 12, (-40i32) as u32);
    put32(&mut r, 28, 400);
    for (i, u) in face.encode_utf16().enumerate().take(31) {
        r[40 + 2 * i..42 + 2 * i].copy_from_slice(&u.to_le_bytes());
    }
    r
}

/// 82 of 368 + 4 `axes` bytes, with the design vector's signature.
pub fn font_dv(handle: u32, axes: u32) -> Vec<u8> {
    let mut r = resize(font(handle, "Test"), 368 + 4 * axes as usize);
    put32(&mut r, 360, 0x0800_7664);
    put32(&mut r, 364, axes);
    r
}

/// 84: `units` at 76; Dx (one a unit, two with option 0x2000) after them when given.
pub fn text_out(units: &[u16], dx: Option<&[i32]>, options: u32) -> Vec<u8> {
    let mut r = blank(84, 76);
    r[8..24].copy_from_slice(&rect(BOX));
    put32(&mut r, 24, 1);
    r[28..36].copy_from_slice(&[0, 0, 0x80, 0x3f, 0, 0, 0x80, 0x3f]);
    r[36..44].copy_from_slice(&words(&[50, 60]));
    put32(&mut r, 44, units.len() as u32);
    put32(&mut r, 48, 76);
    put32(&mut r, 52, options);
    for u in units {
        r.extend(u.to_le_bytes());
    }
    r.resize(up4(r.len()), 0);
    if let Some(dx) = dx {
        let off = r.len() as u32;
        put32(&mut r, 72, off);
        for d in dx {
            r.extend(d.to_le_bytes());
        }
    }
    let n = r.len();
    resize(r, n)
}

/// 108 with 16-bit units and a box (options 0), or without one (0x100).
pub fn small_text_wide(units: &[u16], boxed: bool) -> Vec<u8> {
    let mut s = Vec::new();
    for u in units {
        s.extend(u.to_le_bytes());
    }
    small_text(if boxed { 0 } else { 0x100 }, units.len() as u32, &s)
}

/// 108 with 8-bit units (0x200) and a box, or without one (0x100 more).
pub fn small_text_narrow(units: &[u8], boxed: bool) -> Vec<u8> {
    small_text(
        0x200 | if boxed { 0 } else { 0x100 },
        units.len() as u32,
        units,
    )
}

/// 108: `n` units in `options`' width, the bytes `s` after the box (or without it).
pub fn small_text(options: u32, n: u32, s: &[u8]) -> Vec<u8> {
    let at = if options & 0x100 == 0 { 52 } else { 36 };
    let mut r = blank(108, at);
    r[8..16].copy_from_slice(&words(&[50, 60]));
    put32(&mut r, 16, n);
    put32(&mut r, 20, options);
    put32(&mut r, 24, 1);
    r[28..36].copy_from_slice(&[0, 0, 0x80, 0x3f, 0, 0, 0x80, 0x3f]);
    if at == 52 {
        r[36..52].copy_from_slice(&rect(BOX));
    }
    r.extend(s);
    let len = up4(r.len());
    resize(r, len)
}

// ---------------------------------------------------------------- polygons, regions, pens

fn points(pts: &[(i16, i16)]) -> Vec<u8> {
    pts.iter()
        .flat_map(|&(x, y)| {
            let mut v = x.to_le_bytes().to_vec();
            v.extend(y.to_le_bytes());
            v
        })
        .collect()
}

/// `n` points on a line.
pub fn line_of(n: usize) -> Vec<(i16, i16)> {
    (0..n)
        .map(|i| ((i % 1000) as i16, (i / 1000) as i16))
        .collect()
}

/// 85 to 89: bounds, the count, the points.
pub fn poly16(kind: u32, pts: &[(i16, i16)]) -> Vec<u8> {
    let mut b = rect(BOX);
    b.extend((pts.len() as u32).to_le_bytes());
    b.extend(points(pts));
    rec(kind, &b)
}

/// 91.
pub fn polypolygon16(polys: &[&[(i16, i16)]]) -> Vec<u8> {
    let n: usize = polys.iter().map(|p| p.len()).sum();
    let mut b = rect(BOX);
    b.extend(words(&[polys.len() as u32, n as u32]));
    for p in polys {
        b.extend((p.len() as u32).to_le_bytes());
    }
    for p in polys {
        b.extend(points(p));
    }
    rec(91, &b)
}

/// 92: points, then one type byte each, padded to 4.
pub fn polydraw16(pts: &[(i16, i16)], types: &[u8]) -> Vec<u8> {
    let mut b = rect(BOX);
    b.extend((pts.len() as u32).to_le_bytes());
    b.extend(points(pts));
    b.extend(types);
    b.resize(20 + 4 * pts.len() + up4(types.len()), 0);
    rec(92, &b)
}

/// 75 with `rects` as the region (none: no data, which only mode 5 takes).
pub fn clip_rgn(mode: u32, rects: &[[i32; 4]]) -> Vec<u8> {
    if rects.is_empty() {
        return rec(75, &words(&[0, mode]));
    }
    let n = rects.len();
    let mut b = words(&[32 + 16 * n as u32, mode, 32, 1, n as u32, 16 * n as u32]);
    b.extend(rect(BOX));
    for r in rects {
        b.extend(rect(*r));
    }
    rec(75, &b)
}

/// 95, 56 + 4 n bytes: a solid pen of 3, the dashes after the fixed part.
pub fn ext_pen(handle: u32, style: u32, dashes: &[u32]) -> Vec<u8> {
    // As Windows writes it: no bitmap, both offsets at the end of the record (56 + 4 n), both sizes 0.
    let end = 56 + 4 * dashes.len() as u32;
    let mut b = words(&[
        handle,
        end,
        0,
        end,
        0,
        style,
        3,
        0,
        0x0001_0203,
        0,
        dashes.len() as u32,
    ]);
    b.extend(words(dashes));
    b.extend([0; 4]);
    rec(95, &b)
}

// ---------------------------------------------------------------- the EMF and the strip

/// The header: 132 bytes, `handles` objects in the table, the two counts as given.
pub fn header(handles: u16, n_bytes: u32, n_records: u32) -> Vec<u8> {
    let mut h = blank(1, HEADER_LEN);
    h[8..24].copy_from_slice(&rect([0, 0, 2479, 3507]));
    h[24..40].copy_from_slice(&rect([0, 0, 21000, 29700]));
    put32(&mut h, at::SIGNATURE, SIGNATURE);
    put32(&mut h, 44, 0x10000);
    put32(&mut h, at::N_BYTES, n_bytes);
    put32(&mut h, at::N_RECORDS, n_records);
    // An empty description still has its offset in the header (`strict.py`: 108 or more).
    put32(&mut h, at::OFF_DESCRIPTION, 108);
    put16(&mut h, at::N_HANDLES, handles);
    h[at::DEVICE..at::DEVICE + 8].copy_from_slice(&words(&[2480, 3508]));
    h[at::MILLIMETERS..at::MILLIMETERS + 8].copy_from_slice(&words(&[210, 297]));
    h[at::MICROMETERS..at::MICROMETERS + 8].copy_from_slice(&words(&[210_000, 297_000]));
    h
}

/// One EMF: the header, the records, EOF.
#[derive(Clone)]
pub struct Emf {
    pub handles: u16,
    pub recs: Vec<Vec<u8>>,
}

impl Default for Emf {
    fn default() -> Emf {
        Emf::new()
    }
}

impl Emf {
    /// A header with a table of 32 handles and no records.
    pub fn new() -> Emf {
        Emf {
            handles: 32,
            recs: Vec::new(),
        }
    }

    /// The same with the records `rs`.
    pub fn of(rs: &[Vec<u8>]) -> Emf {
        Emf {
            handles: 32,
            recs: rs.to_vec(),
        }
    }

    pub fn handles(mut self, n: u16) -> Emf {
        self.handles = n;
        self
    }

    pub fn with(mut self, r: Vec<u8>) -> Emf {
        self.recs.push(r);
        self
    }

    /// Header and records, no EOF (its counts are the whole's).
    pub fn raw(&self) -> Vec<u8> {
        let mut v = header(self.handles, 0, 0);
        for r in &self.recs {
            v.extend(r);
        }
        v
    }

    /// The whole EMF, `nBytes` and `nRecords` true.
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = self.raw();
        v.extend(eof());
        let n = v.len() as u32;
        put32(&mut v, at::N_BYTES, n);
        put32(&mut v, at::N_RECORDS, self.recs.len() as u32 + 2);
        v
    }
}

/// An EMF of `body` (records laid one after another, `n` of them) between the header and EOF, with
/// a table of `handles`; `nBytes` and `nRecords` are true.
pub fn emf_body(handles: u16, body: &[u8], n: usize) -> Vec<u8> {
    let mut v = header(handles, 0, 0);
    v.extend(body);
    v.extend(eof());
    let len = v.len() as u32;
    put32(&mut v, at::N_BYTES, len);
    put32(&mut v, at::N_RECORDS, n as u32 + 2);
    v
}

/// An EMF of `n` copies of the record `r`.
pub fn emf_n(r: &[u8], n: usize) -> Vec<u8> {
    emf_body(32, &r.repeat(n), n)
}

/// `v` with `nBytes` set to its length (after bytes were added or cut).
pub fn fix_n_bytes(mut v: Vec<u8>) -> Vec<u8> {
    let len = v.len() as u32;
    put32(&mut v, at::N_BYTES, len);
    v
}

/// The whole EMF of `rs`.
pub fn emf_of(rs: &[Vec<u8>]) -> Vec<u8> {
    Emf::of(rs).bytes()
}

/// A strip of seven fields `f` and the zlib stream `packed`.
pub fn strip_fields(f: [u32; 7], packed: &[u8]) -> Vec<u8> {
    let mut v = words(&f);
    v.extend(packed);
    v
}

/// The good fields for an inflated length `len`: 2, 123, len, 3, 0, 0xFFFFFFFF, 0.
pub fn fields(len: u32) -> [u32; 7] {
    [2, 123, len, 3, 0, u32::MAX, 0]
}

/// The strip of `emf`: header and its zlib stream.
pub fn strip(emf: &[u8]) -> Vec<u8> {
    strip_fields(fields(emf.len() as u32), &zlib_seen(emf))
}

/// A one-page 34719 file of `emf`.
pub fn file(emf: &[u8]) -> Vec<u8> {
    file_with(34719, 100, 100, &strip(emf), |p| p)
}

/// Every record of `emf`, or the refusal.
pub fn walk(
    emf: &[u8],
) -> Result<Vec<mdi_convert::emf::Record<'_>>, mdi_convert::refusal::Refusal> {
    let mut reader = mdi_convert::emf::Reader::new();
    let mut records = reader.records(emf)?;
    let mut out = Vec::new();
    while let Some(r) = records.next_record()? {
        out.push(r);
    }
    Ok(out)
}

pub const COPY: u32 = 0x00CC_0020;
pub const PAT: u32 = 0x00F0_0021;
/// The BLENDFUNCTION word of a premultiplied ALPHABLEND (MDI-FORMAT §3.4): AC_SRC_OVER 0,
/// SourceConstantAlpha 255, AlphaFormat AC_SRC_ALPHA 1. Its byte 2 is 0xFF, which no raster
/// operation of a source-reading kind has, so only "ALPHABLEND always reads a source" takes it.
pub const ALPHA: u32 = 0x01FF_0000;

/// One good record of every type of the supported set but HEADER and EOF, the objects made before
/// they are used, the saves and the path bracket in order.
pub fn every_type() -> Vec<Vec<u8>> {
    let units = [0x41u16, 0x42, 0x43];
    let tri = [(0i16, 0i16), (10, 0), (10, 10)];
    vec![
        pair(9, 100, 200),
        pair(10, 0, 0),
        pair(11, 100, 200),
        pair(12, 0, 0),
        pair(13, 0, 0),
        word(17, 8),
        word(18, 2),
        word(19, 1),
        word(20, 13),
        word(21, 1),
        word(22, 0x18),
        word(24, 0x0000_0000),
        word(25, 0x00FF_FFFF),
        pair(27, 5, 6),
        bare(28),
        boxed(29, BOX),
        boxed(30, BOX),
        bare(33),
        restore_dc(-1),
        set_world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        modify_world([2.0, 0.0, 0.0, 2.0, 1.0, 1.0], 4),
        create_pen(1, 0, 3, 0),
        create_brush(2, 0, 0x00FF_0000, 0),
        font(3, "Test"),
        ext_pen(4, 0x0001_0000, &[3, 4]),
        mono_brush(5, &bmp(8, 8, 1)),
        word(37, 1),
        word(37, 0x8000_0007),
        word(40, 1),
        boxed(42, BOX),
        boxed(43, BOX),
        word(48, 0x8000_000f),
        pair(54, 7, 8),
        word(58, 10),
        bare(59),
        poly16(87, &tri),
        bare(61),
        bare(60),
        boxed(62, BOX),
        bare(59),
        poly16(86, &tri),
        bare(60),
        boxed(64, BOX),
        bare(59),
        poly16(86, &tri),
        bare(60),
        word(67, 1),
        comment(b"GDIC"),
        clip_rgn(1, &[BOX, BOX]),
        blt(76, PAT, None),
        blt(77, COPY, Some(&bmp(4, 4, 24))),
        stretch_dibits(COPY, Some(&bmp(4, 4, 8))),
        text_out(&units, Some(&[5, 6, 7]), 0),
        poly16(85, &[(0, 0), (1, 1), (2, 2), (3, 3)]),
        poly16(88, &tri),
        poly16(89, &tri),
        polypolygon16(&[&tri, &tri]),
        polydraw16(&tri, &[6, 2, 3]),
        word(98, 1),
        word(100, 0x8000_0014),
        escape(150, b"abcde"),
        small_text_wide(&units, true),
        ufi(1, 2),
        blt(114, ALPHA, Some(&bmp(4, 4, 32))),
        word(115, 0),
        linked_ufis(2, false),
        compressed(81, 4 * 4 * 3, b"payload"),
    ]
}

/// A zlib stream with the one header a vector page has (`78 01`, MDI-FORMAT §2; the fastest level).
pub fn zlib_seen(raw: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(raw).expect("in memory");
    e.finish().expect("in memory")
}

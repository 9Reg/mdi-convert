//! A `BLCT` page encoder written from MDI-FORMAT §12 ("`BLCT`, the token variant"), the tests'
//! inverse of `raster::blct`. A page is described by its shapes, its marks (source `PAGE` or
//! `DICT`, index, gap, bottom, line start), its header position and its residue; every section
//! is then built from that description in a struct of plain fields, so that a test can break one
//! field and nothing else. `draw` is the reference: a per-pixel drawing of the description that
//! shares no code with the decoder. No real bytes: every shape and pixel is invented.

use std::io::Write;

use flate2::{Compression, write::ZlibEncoder};

use super::{Img, Rng, atlas, bpgr};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Src {
    Page,
    Dict,
}

/// One mark: which shape, and where by §12's rules (gap from the end of the mark before, or from
/// the line's x at a line start; bottom row from the line's y).
#[derive(Clone, Debug)]
pub struct Mark {
    pub src: Src,
    pub index: usize,
    pub gap: i32,
    pub bottom: i32,
    /// `Some((x, dy))` starts a line: its absolute x and its step in y. The first mark always
    /// starts a line (at the header's x and y; the value is not used).
    pub line: Option<(i32, i32)>,
}

/// A mark's place, absolute, for `Desc::layout`.
#[derive(Clone, Debug)]
pub struct Spot {
    pub src: Src,
    pub index: usize,
    pub left: i64,
    pub bottom: i64,
    /// Starts a line (the first spot always does).
    pub line: bool,
    /// At a line start: the gap from the line's x (0 on every real page).
    pub gap0: i32,
}

#[derive(Clone)]
pub struct Desc {
    pub w: usize,
    pub h: usize,
    pub page_shapes: Vec<Img>,
    pub dict_shapes: Vec<Img>,
    pub marks: Vec<Mark>,
    pub x0: u16,
    pub y0: u16,
    /// What is black on the page and not a shape.
    pub residue: Img,
    pub id: [u8; 16],
    /// `PTRS` flag 1: block 2 names the `PAGE` shapes; 0: the 1 marks use 0, 1, 2 .. in order.
    pub flag1: bool,
}

pub const ID: [u8; 16] = *b"made-up doc id!!";

impl Desc {
    pub fn new(w: usize, h: usize) -> Desc {
        Desc {
            w,
            h,
            page_shapes: Vec::new(),
            dict_shapes: Vec::new(),
            marks: Vec::new(),
            x0: 0,
            y0: 0,
            residue: Img::new(w, h),
            id: ID,
            flag1: true,
        }
    }

    pub fn shape(&self, src: Src, index: usize) -> &Img {
        match src {
            Src::Page => &self.page_shapes[index],
            Src::Dict => &self.dict_shapes[index],
        }
    }

    pub fn shape_count(&self, src: Src) -> usize {
        match src {
            Src::Page => self.page_shapes.len(),
            Src::Dict => self.dict_shapes.len(),
        }
    }

    /// Sets the marks, the header position and the line steps so that each mark stands at its spot.
    pub fn layout(&mut self, spots: &[Spot]) {
        self.marks.clear();
        let (mut y, mut prev_end) = (0i64, 0i64);
        for (k, s) in spots.iter().enumerate() {
            let w = self.shape(s.src, s.index).w as i64;
            let line = k == 0 || s.line;
            let mark = if line {
                // The line's y is a little off the bottom, so that bottoms are not all 0.
                let mut off = (s.index % 3) as i64 - 1;
                let new_y = s.bottom - off;
                let new_y = if new_y < 0 {
                    off = s.bottom;
                    0
                } else {
                    new_y
                };
                let x = s.left - i64::from(s.gap0);
                let step = new_y - y;
                y = new_y;
                let line = if k == 0 {
                    self.x0 = x as u16;
                    self.y0 = new_y as u16;
                    None
                } else {
                    Some((x as i32, step as i32))
                };
                Mark {
                    src: s.src,
                    index: s.index,
                    gap: s.gap0,
                    bottom: off as i32,
                    line: line.or(Some((0, 0))),
                }
            } else {
                Mark {
                    src: s.src,
                    index: s.index,
                    gap: (s.left - prev_end) as i32,
                    bottom: (s.bottom - y) as i32,
                    line: None,
                }
            };
            prev_end = s.left + w;
            self.marks.push(mark);
        }
    }

    /// All the sections, built from the description.
    pub fn parts(&self) -> Parts {
        let atlas_bytes = |shapes: &[Img]| atlas::bytes(&atlas::build(shapes, 0));
        let mut page = vec![1];
        page.extend(atlas_bytes(&self.page_shapes));
        Parts {
            head24: strip_head(),
            token: *b"BLCT",
            h: self.h as u32,
            w: self.w as u32,
            word16: [0x96, 0, 6, 0],
            id: self.id,
            page_no: 0,
            word40: 0,
            count: 5,
            offsets: None,
            names: [*b"BITV", *b"PTRS", *b"RESI", *b"PAGE", *b"POSI"],
            lens: [None; 5],
            bodies: [
                Bitv::of(self).bytes(),
                Ptrs::of(self).bytes(),
                atlas::bytes(&self.residue),
                page,
                Posi::of(self).bytes(),
            ],
            tail: Vec::new(),
        }
    }

    pub fn strip(&self) -> Vec<u8> {
        self.parts().strip()
    }

    /// The `DICT` stream, and the OLE2 file that holds it.
    pub fn dict(&self) -> Vec<u8> {
        DictSpec::of(&self.id, &self.dict_shapes).bytes()
    }

    pub fn ole2(&self) -> Vec<u8> {
        ole2(&self.dict())
    }

    /// The page as pixels, drawn plainly, pixel by pixel.
    pub fn draw(&self) -> Img {
        let mut out = self.residue.clone();
        for (src, index, left, bottom) in self.places() {
            let s = self.shape(src, index);
            for y in 0..s.h {
                for x in 0..s.w {
                    if s.get(x, y) == 1 {
                        let (px, py) = (left + x as i64, bottom - (s.h - 1 - y) as i64);
                        assert!(
                            (0..self.w as i64).contains(&px) && (0..self.h as i64).contains(&py),
                            "a mark leaves the page"
                        );
                        out.px[py as usize * self.w + px as usize] = 1;
                    }
                }
            }
        }
        out
    }

    /// (source, index, left column, bottom row) of each mark, by §12's rules, in i64.
    pub fn places(&self) -> Vec<(Src, usize, i64, i64)> {
        let mut out = Vec::new();
        let (mut x, mut y) = (0i64, 0i64);
        let mut page_k = 0usize;
        let mut end = 0i64;
        for (k, m) in self.marks.iter().enumerate() {
            let starts = k == 0 || m.line.is_some();
            if starts {
                if k == 0 {
                    x = i64::from(self.x0);
                    y = i64::from(self.y0);
                } else if let Some((lx, dy)) = m.line {
                    x = i64::from(lx);
                    y += i64::from(dy);
                }
                end = x;
            }
            let left = end + i64::from(m.gap);
            let index = match (m.src, self.flag1) {
                (Src::Page, false) => {
                    page_k += 1;
                    page_k - 1
                }
                _ => m.index,
            };
            end = left + self.shape(m.src, index).w as i64;
            out.push((m.src, index, left, y + i64::from(m.bottom)));
        }
        out
    }
}

pub fn strip_head() -> Vec<u8> {
    let mut s = vec![0x18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0, 0];
    s.extend([0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
    s
}

/// A page's sections and header fields, as plain data.
#[derive(Clone)]
pub struct Parts {
    /// Strip bytes 0-23.
    pub head24: Vec<u8>,
    pub token: [u8; 4],
    pub h: u32,
    pub w: u32,
    /// Image bytes 16-19.
    pub word16: [u8; 4],
    pub id: [u8; 16],
    pub page_no: u32,
    pub word40: u32,
    pub count: u32,
    /// The five offsets; `None`: from the sections' sizes, the first 68.
    pub offsets: Option<[u32; 5]>,
    pub names: [[u8; 4]; 5],
    /// A section's length field; `None`: its body (less the 4 of `BITV`'s count).
    pub lens: [Option<u32>; 5],
    pub bodies: [Vec<u8>; 5],
    /// Bytes after the last section.
    pub tail: Vec<u8>,
}

impl Parts {
    /// The image form: `96 00 BLCT` .. to the last section.
    pub fn image(&self) -> Vec<u8> {
        let mut sections = Vec::new();
        let mut starts = [0u32; 5];
        for (i, start) in starts.iter_mut().enumerate() {
            *start = 68 + sections.len() as u32;
            sections.extend(self.names[i]);
            let own = self.bodies[i].len() as u32;
            let default = if &self.names[i] == b"BITV" {
                own.wrapping_sub(4)
            } else {
                own
            };
            sections.extend(self.lens[i].unwrap_or(default).to_le_bytes());
            sections.extend(&self.bodies[i]);
        }
        sections.extend(&self.tail);
        let mut v = vec![0x96, 0];
        v.extend(self.token);
        v.extend([0, 0]);
        v.extend(self.h.to_le_bytes());
        v.extend(self.w.to_le_bytes());
        v.extend(self.word16);
        v.extend(self.id);
        v.extend(self.page_no.to_le_bytes());
        v.extend(self.word40.to_le_bytes());
        v.extend(self.count.to_le_bytes());
        for o in self.offsets.unwrap_or(starts) {
            v.extend(o.to_le_bytes());
        }
        v.extend(sections);
        v
    }

    pub fn strip(&self) -> Vec<u8> {
        let mut s = self.head24.clone();
        s.extend(self.image());
        s
    }

    /// Where each section starts in the image form, as `image` puts them.
    pub fn starts(&self) -> [u32; 5] {
        let mut out = [68u32; 5];
        for i in 1..5 {
            out[i] = out[i - 1] + 8 + self.bodies[i - 1].len() as u32;
        }
        out
    }

    /// Swaps two sections (name, length and body together).
    pub fn swap(&mut self, a: usize, b: usize) {
        self.names.swap(a, b);
        self.lens.swap(a, b);
        self.bodies.swap(a, b);
    }
}

/// Bits, MSB first, the last byte padded with zeros.
pub fn pack(bits: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; bits.len().div_ceil(8)];
    for (i, &b) in bits.iter().enumerate() {
        if b {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

/// `BITV`'s body: u32 N, the bits.
#[derive(Clone)]
pub struct Bitv {
    pub n: u32,
    pub bits: Vec<bool>,
    /// Or-ed into the last byte (a spare bit set).
    pub spare: u8,
    pub tail: Vec<u8>,
}

impl Bitv {
    pub fn of(d: &Desc) -> Bitv {
        let bits: Vec<bool> = d.marks.iter().map(|m| m.src == Src::Page).collect();
        Bitv {
            n: bits.len() as u32,
            bits,
            spare: 0,
            tail: Vec::new(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut v = self.n.to_le_bytes().to_vec();
        v.extend(pack(&self.bits));
        if let Some(l) = v.last_mut() {
            *l |= self.spare;
        }
        v.extend(&self.tail);
        v
    }
}

pub fn zlib(raw: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(raw).expect("in memory");
    e.finish().expect("in memory")
}

/// A zlib block of `PTRS`: u32 raw size, u32 packed size, the data.
pub fn zblock(raw: &[u8]) -> Vec<u8> {
    zblock_with(raw.len() as u32, &zlib(raw))
}

pub fn zblock_with(raw_size: u32, packed: &[u8]) -> Vec<u8> {
    let mut v = raw_size.to_le_bytes().to_vec();
    v.extend((packed.len() as u32).to_le_bytes());
    v.extend(packed);
    v
}

/// An index: a byte below 255, or 255 and a big-endian u16 added to it.
pub fn index_bytes(indexes: &[usize]) -> Vec<u8> {
    let mut out = Vec::new();
    for &i in indexes {
        if i < 255 {
            out.push(i as u8);
        } else {
            assert!(i <= 255 + 65_535);
            out.push(255);
            out.extend(((i - 255) as u16).to_be_bytes());
        }
    }
    out
}

/// `PTRS`' body.
#[derive(Clone)]
pub struct Ptrs {
    pub zeros: u32,
    pub flag: u8,
    pub ones: Option<u32>,
    /// Each a whole block (`zblock`).
    pub blocks: Vec<Vec<u8>>,
    pub tail: Vec<u8>,
}

impl Ptrs {
    pub fn of(d: &Desc) -> Ptrs {
        let dict: Vec<usize> = d
            .marks
            .iter()
            .filter(|m| m.src == Src::Dict)
            .map(|m| m.index)
            .collect();
        let page: Vec<usize> = d
            .marks
            .iter()
            .filter(|m| m.src == Src::Page)
            .map(|m| m.index)
            .collect();
        let mut blocks = vec![zblock(&index_bytes(&dict))];
        if d.flag1 {
            blocks.push(zblock(&index_bytes(&page)));
        }
        Ptrs {
            zeros: dict.len() as u32,
            flag: u8::from(d.flag1),
            ones: d.flag1.then_some(page.len() as u32),
            blocks,
            tail: Vec::new(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut v = self.zeros.to_le_bytes().to_vec();
        v.push(self.flag);
        if let Some(o) = self.ones {
            v.extend(o.to_le_bytes());
        }
        for b in &self.blocks {
            v.extend(b);
        }
        v.extend(&self.tail);
        v
    }
}

/// A `BPGR` stream of `values`, in as few planes as hold them (the rule of the 12 streams seen; 0
/// planes for zeros only), at least `min_planes`.
pub fn stream(values: &[i32], min_planes: u32) -> Vec<u8> {
    let top = values.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
    let planes = (32 - top.leading_zeros()).max(min_planes);
    bpgr::encode(values, planes)
}

/// `POSI`'s body.
#[derive(Clone)]
pub struct Posi {
    pub x: u16,
    pub y: u16,
    pub n: u32,
    pub lines: u32,
    pub n2: u32,
    pub bits: Vec<bool>,
    pub spare: u8,
    /// Gaps, bottoms, line x, line y.
    pub streams: [Vec<u8>; 4],
    pub tail: Vec<u8>,
}

impl Posi {
    pub fn of(d: &Desc) -> Posi {
        let starts: Vec<bool> = d
            .marks
            .iter()
            .enumerate()
            .map(|(k, m)| k == 0 || m.line.is_some())
            .collect();
        let gaps: Vec<i32> = d.marks.iter().map(|m| m.gap).collect();
        let bottoms: Vec<i32> = d.marks.iter().map(|m| m.bottom).collect();
        let steps: Vec<(i32, i32)> = d.marks.iter().skip(1).filter_map(|m| m.line).collect();
        let lx: Vec<i32> = steps.iter().map(|s| s.0).collect();
        let ly: Vec<i32> = steps.iter().map(|s| s.1).collect();
        Posi {
            x: d.x0,
            y: d.y0,
            n: d.marks.len() as u32,
            lines: starts.iter().filter(|&&b| b).count() as u32,
            n2: d.marks.len() as u32,
            bits: starts,
            spare: 0,
            streams: [
                stream(&gaps, 1),
                stream(&bottoms, 1),
                stream(&lx, 1),
                stream(&ly, 1),
            ],
            tail: Vec::new(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut v = self.x.to_le_bytes().to_vec();
        v.extend(self.y.to_le_bytes());
        v.extend(self.n.to_le_bytes());
        v.extend(self.lines.to_le_bytes());
        v.extend(self.n2.to_le_bytes());
        let mut bits = pack(&self.bits);
        if let Some(l) = bits.last_mut() {
            *l |= self.spare;
        }
        v.extend(bits);
        for s in &self.streams {
            v.extend(s);
        }
        v.extend(&self.tail);
        v
    }
}

/// The `DICT` stream: `96 00 DICT`, 2 bytes, the id, u32 32, u32 length, u16 3, u16 1, an atlas.
#[derive(Clone)]
pub struct DictSpec {
    pub start: [u8; 8],
    pub id: [u8; 16],
    pub w24: u32,
    /// `None`: the stream's size less 32.
    pub length: Option<u32>,
    pub w32: u16,
    pub w34: u16,
    pub atlas: Vec<u8>,
    pub tail: Vec<u8>,
}

impl DictSpec {
    pub fn of(id: &[u8; 16], shapes: &[Img]) -> DictSpec {
        DictSpec {
            start: [0x96, 0, b'D', b'I', b'C', b'T', 0, 0],
            id: *id,
            w24: 32,
            length: None,
            w32: 3,
            w34: 1,
            atlas: atlas::bytes(&atlas::build(shapes, 0)),
            tail: Vec::new(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let total = 36 + self.atlas.len() + self.tail.len();
        let mut v = self.start.to_vec();
        v.extend(self.id);
        v.extend(self.w24.to_le_bytes());
        v.extend(self.length.unwrap_or(total as u32 - 32).to_le_bytes());
        v.extend(self.w32.to_le_bytes());
        v.extend(self.w34.to_le_bytes());
        v.extend(&self.atlas);
        v.extend(&self.tail);
        v
    }
}

/// An OLE2 file whose one stream is `stream` (named as the real ones are).
pub fn ole2(stream: &[u8]) -> Vec<u8> {
    crate::common::build_cfb(&[("prop2", stream.to_vec())]).bytes
}

/// A file of 34718 pages `(strip, width, height)`; the first carries tag 37680 when `ole2` is given.
pub fn file(pages: &[(Vec<u8>, u32, u32)], ole2: Option<&[u8]>) -> Built {
    file_tag(
        pages,
        ole2.map(|o| crate::common::Entry::bytes(37680, 7, o)),
    )
}

/// The same with any entry as tag 37680 of the first page.
pub fn file_tag(pages: &[(Vec<u8>, u32, u32)], tag: Option<crate::common::Entry>) -> Built {
    use crate::common::{Entry, PageSpec, build_tiff};
    // A resolution that keeps every side inside the 3 to 14400 points and 50 to 2400 dpi of the
    // page-size rule.
    let max = pages.iter().map(|p| p.1.max(p.2)).max().unwrap_or(1);
    let dpi = (max / 200 + 1).max(50);
    let least = dpi / 24 + 1;
    let specs: Vec<PageSpec> = pages
        .iter()
        .enumerate()
        .map(|(i, (strip, w, h))| {
            let mut p = PageSpec::new(34718, (*w).max(least), (*h).max(least), 0);
            p.strip = strip.clone();
            let p = p
                .set(Entry::rational(282, dpi, 1))
                .set(Entry::rational(283, dpi, 1));
            match (i, &tag) {
                (0, Some(e)) => p.add(e.clone()),
                _ => p,
            }
        })
        .collect();
    Built {
        bytes: build_tiff(&specs).bytes,
        sizes: pages.iter().map(|p| (p.1, p.2)).collect(),
    }
}

/// A file built by `file`, and the real sizes of its pages: a side under 3 points does not pass
/// `Document::parse`, so the tags of a tiny page are larger and `doc` sets the real size after.
pub struct Built {
    pub bytes: Vec<u8>,
    pub sizes: Vec<(u32, u32)>,
}

impl Built {
    pub fn doc(&self) -> mdi_convert::container::Document<'_> {
        let mut doc = mdi_convert::container::Document::parse(&self.bytes).expect("a file");
        for (p, s) in doc.pages.iter_mut().zip(&self.sizes) {
            (p.width, p.height) = *s;
        }
        doc
    }

    /// Every page, in order, through one `Decoder`.
    pub fn run(&self) -> Vec<Result<mdi_convert::raster::Bitmap, mdi_convert::refusal::Refusal>> {
        let doc = self.doc();
        let mut dec = mdi_convert::raster::Decoder::new(&doc);
        doc.pages.iter().map(|p| dec.decode_blc(p)).collect()
    }
}

/// A random shape of `w` x `h` whose last row has a black pixel.
pub fn shape(rng: &mut Rng, w: usize, h: usize) -> Img {
    let mut s = Img::random(rng, w, h, 1, 2);
    let x = rng.below(w as u64) as usize;
    s.px[(h - 1) * w + x] = 1;
    s
}

/// A random page: `np` page shapes, `nd` dict shapes, `n` marks in lines, noise for a residue.
pub fn random(seed: u64, w: usize, h: usize, np: usize, nd: usize, n: usize) -> Desc {
    let mut rng = Rng::new(seed);
    let mut d = Desc::new(w, h);
    let (sw, sh) = (w.min(9), h.min(7));
    for _ in 0..np {
        let (a, b) = (
            1 + rng.below(sw as u64) as usize,
            1 + rng.below(sh as u64) as usize,
        );
        d.page_shapes.push(shape(&mut rng, a, b));
    }
    for _ in 0..nd.max(1) {
        let (a, b) = (
            1 + rng.below(sw as u64) as usize,
            1 + rng.below(sh as u64) as usize,
        );
        d.dict_shapes.push(shape(&mut rng, a, b));
    }
    d.residue = Img::random(&mut rng, w, h, 1, 12);
    d.flag1 = rng.chance(1, 2);
    let mut spots: Vec<Spot> = Vec::new();
    let mut page_k = 0;
    let mut cursor = 0i64;
    for k in 0..n {
        let from_page = np > 0 && (d.flag1 || page_k < np) && rng.chance(1, 2);
        let (src, index) = if from_page {
            let i = if d.flag1 {
                rng.below(np as u64) as usize
            } else {
                page_k
            };
            page_k += 1;
            (Src::Page, i)
        } else {
            (Src::Dict, rng.below(d.dict_shapes.len() as u64) as usize)
        };
        let s = d.shape(src, index);
        let (sw, sh) = (s.w as i64, s.h as i64);
        let new_line = k == 0 || cursor + sw > w as i64 || rng.chance(1, 4);
        if new_line {
            cursor = rng.below((w as i64 - sw + 1) as u64) as i64;
        } else {
            // a negative or positive gap, kept inside the page
            let room = w as i64 - sw - cursor;
            let gap = rng.below((room.min(6) + 1) as u64) as i64
                - i64::from(cursor > 0 && rng.chance(1, 3));
            cursor += gap;
        }
        let bottom = sh - 1 + rng.below((h as i64 - sh + 1) as u64) as i64;
        spots.push(Spot {
            src,
            index,
            left: cursor,
            bottom,
            line: new_line,
            gap0: i32::from(new_line && cursor > 0 && rng.chance(1, 5)),
        });
        cursor += sw;
    }
    d.layout(&spots);
    d
}

/// A zlib stream of stored blocks: no compressor, so its bytes are the same in every version of
/// every library (header 78 01, one final stored block, the Adler-32 check sum).
pub fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    assert!(raw.len() <= 0xffff);
    let mut v = vec![0x78, 0x01, 0x01];
    v.extend((raw.len() as u16).to_le_bytes());
    v.extend((!(raw.len() as u16)).to_le_bytes());
    v.extend(raw);
    let (mut a, mut b) = (1u32, 0u32);
    for &x in raw {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    v.extend(((b << 16) | a).to_be_bytes());
    v
}

/// The made-up page of the fixed vector: 70 x 50, `flag1` as given, 43 marks, from tables of 800
/// (`DICT`) and 700 (`PAGE`) shapes of 1 to 9 x 1 to 7, so that the indexes reach both of the
/// word form's bytes. With flag 0 the page marks use the page's shapes 0, 1, 2 .. in order.
pub fn vector_page(flag1: bool) -> Desc {
    let mut rng = Rng::new(11);
    let (w, h) = (70usize, 50usize);
    let mut d = Desc::new(w, h);
    let table = |rng: &mut Rng, n: usize| -> Vec<Img> {
        (0..n)
            .map(|i| shape(rng, 1 + (i * 5) % 9, 1 + (i / 3) % 7))
            .collect()
    };
    d.dict_shapes = table(&mut rng, 800);
    d.page_shapes = table(&mut rng, 700);
    d.residue = Img::random(&mut rng, w, h, 1, 12);
    d.flag1 = flag1;
    let dict_picks = [0, 3, 254, 255, 256, 513, 700, 799, 5, 513];
    let page_picks = [0, 2, 255, 300, 600, 699, 1, 256];
    let mut spots: Vec<Spot> = Vec::new();
    let mut page_k = 0;
    let mut cursor = 0i64;
    for k in 0..43usize {
        let from_page = rng.chance(1, 2);
        let (src, index) = if from_page {
            let i = if flag1 {
                page_picks[rng.below(page_picks.len() as u64) as usize]
            } else {
                page_k
            };
            page_k += 1;
            (Src::Page, i)
        } else {
            (
                Src::Dict,
                dict_picks[rng.below(dict_picks.len() as u64) as usize],
            )
        };
        let s = d.shape(src, index);
        let (sw, sh) = (s.w as i64, s.h as i64);
        let new_line = k == 0 || cursor + sw > w as i64 || rng.chance(1, 4);
        if new_line {
            cursor = rng.below((w as i64 - sw + 1) as u64) as i64;
        } else {
            // a negative or a positive gap, kept inside the page
            let room = w as i64 - sw - cursor;
            let gap = rng.below((room.min(6) + 1) as u64) as i64
                - i64::from(cursor > 0 && rng.chance(1, 3));
            cursor += gap;
        }
        let bottom = sh - 1 + rng.below((h as i64 - sh + 1) as u64) as i64;
        spots.push(Spot {
            src,
            index,
            left: cursor,
            bottom,
            line: new_line,
            gap0: i32::from(new_line && cursor > 0 && rng.chance(1, 5)),
        });
        cursor += sw;
    }
    d.layout(&spots);
    d
}

/// The sections of the vector page `d`, with the page number given and the index blocks of
/// `PTRS` as stored zlib blocks.
pub fn vector_parts(d: &Desc, page_no: u32) -> Parts {
    let mut p = d.parts();
    p.page_no = page_no;
    let mut ptrs = Ptrs::of(d);
    let stored = |raw: &[u8]| zblock_with(raw.len() as u32, &zlib_stored(raw));
    let by = |src: Src| -> Vec<usize> {
        d.marks
            .iter()
            .filter(|m| m.src == src)
            .map(|m| m.index)
            .collect()
    };
    ptrs.blocks[0] = stored(&index_bytes(&by(Src::Dict)));
    if d.flag1 {
        ptrs.blocks[1] = stored(&index_bytes(&by(Src::Page)));
    }
    p.bodies[1] = ptrs.bytes();
    p
}

/// A spot with a gap of 0 at a line start.
pub fn spot(src: Src, index: usize, left: i64, bottom: i64, line: bool) -> Spot {
    Spot {
        src,
        index,
        left,
        bottom,
        line,
        gap0: 0,
    }
}

/// A page of 24 x 16: six marks in two lines, three of the page's shapes (used in order, so flag 0
/// reads the same page) and two of the document's.
pub fn good() -> Desc {
    let mut rng = Rng::new(21);
    let mut d = Desc::new(24, 16);
    for (a, b) in [(3, 4), (1, 2), (5, 1)] {
        d.page_shapes.push(shape(&mut rng, a, b));
    }
    for (a, b) in [(2, 3), (4, 4)] {
        d.dict_shapes.push(shape(&mut rng, a, b));
    }
    d.residue = Img::from_fn(24, 16, |x, y| (x + 2 * y) % 9 == 0);
    d.layout(&[
        spot(Src::Page, 0, 1, 5, true),
        spot(Src::Dict, 1, 6, 5, false),
        spot(Src::Page, 1, 12, 6, false),
        spot(Src::Dict, 0, 2, 12, true),
        spot(Src::Page, 2, 6, 13, false),
        spot(Src::Dict, 1, 16, 14, false),
    ]);
    d
}

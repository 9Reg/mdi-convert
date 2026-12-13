//! Code 34718, `BLCT`: a page as a residue image and marks, each a copy of a shape (MDI-FORMAT §12,
//! "`BLCT`, the token variant"). Spec 0001 §7 rows `blct-sections`, `blct-dict`, `blct-positions`.
//!
//! The page's sections say which shape each mark is (`BITV`, `PTRS`), where it stands (`POSI`), and
//! hold the page's own shapes (`PAGE`) and everything else that is black (`RESI`). The other shapes
//! are the document's (`DICT`, in tag 37680). What costs little is read first, and the atlases'
//! pixels, the marks and the drawn pixels are added to §8's totals before the work is done (`RESI`'s
//! are the page's own, added by its tags when the document was read).
//!
//! A page holds for each mark its index, a `u32`, and at most four `i32` of `POSI`, and a sign byte
//! while the last stream is read: 21 bytes at the peak (§8); inflating the indexes before needs 7. A
//! mark's place is never stored.

use std::iter;

use flate2::{Decompress, FlushDecompress, Status};

use super::atlas::{self, Atlas};
use super::blc::{self, PageImage, hex};
use super::{Bitmap, bpgr, or_bits};
use crate::container::{Document, Tag};
use crate::limits;
use crate::ole2::{Ole2, Ole2Error};
use crate::refusal::{Code, Refusal};

/// The five sections, in the order they must have.
const SECTIONS: [&str; 5] = ["BITV", "PTRS", "RESI", "PAGE", "POSI"];
/// The first section's offset, from the image's `96 00`: the header ends there.
const FIRST_SECTION: u32 = 68;
/// Bytes of `BLCR`'s own header, which `BLCT`'s starts with.
const IMAGE_HEAD: usize = 16;
/// Where `DICT`'s length counts from.
const DICT_HEAD: usize = 32;
/// The least a whole `DICT` has: 36 bytes and the header of its image.
const DICT_MIN: usize = 36 + 16;

fn sections(detail: impl Into<String>) -> Refusal {
    Refusal::new(Code::BlctSections, detail)
}

fn no_dict(detail: impl Into<String>) -> Refusal {
    Refusal::new(Code::BlctDict, detail)
}

fn positions(detail: impl Into<String>) -> Refusal {
    Refusal::new(Code::BlctPositions, detail)
}

/// What the `BLCT` pages of one document share.
pub(crate) struct File<'a> {
    ole2: Tag<'a>,
    /// Tag 37680's compound file, once opened: given by the caller that opened it for the fonts
    /// too (spec 0001 §8, once a file), else opened here when `DICT` is first wanted.
    opened: Option<Result<Ole2<'a>, Ole2Error>>,
    totals: Totals,
    /// The file's pixels when this decoder keeps them itself ([`File::decode`]): the picture pages'
    /// by their tags, then each atlas's.
    pixels: u64,
    /// `DICT`, or why there is none: read on the first page that has a 0 mark, once.
    dict: Option<Result<Dict, Refusal>>,
}

/// Adds an atlas's pixels (width, height) to the file's, or refuses: the one place they go.
pub(crate) type ChargePixels<'c> = dyn FnMut(u32, u32) -> Result<(), Refusal> + 'c;

impl<'a> File<'a> {
    pub(crate) fn new(doc: &Document<'a>) -> File<'a> {
        File::with_ole2(doc, None)
    }

    /// As [`File::new`], with tag 37680's compound file already opened (`opened`: `None` when it
    /// was not, which is so when the tag is not [`Tag::Present`]).
    pub(crate) fn with_ole2(
        doc: &Document<'a>,
        opened: Option<Result<Ole2<'a>, Ole2Error>>,
    ) -> File<'a> {
        File {
            ole2: doc.ole2,
            opened,
            totals: Totals { marks: 0, drawn: 0 },
            pixels: doc.picture_pixels(),
            dict: None,
        }
    }

    /// Decodes a page whose strip and image headers [`blc::read_page`] has read, adding its atlases'
    /// pixels to this decoder's own total. The page's own pixels are in that total since
    /// `Document::parse`.
    pub(crate) fn decode(&mut self, image: &PageImage<'_>) -> Result<Bitmap, Refusal> {
        self.decode_drawn(image).map(|(bitmap, _)| bitmap)
    }

    /// As [`File::decode`], with the page's shapes' drawn pixels (spec 0001 §8, "Work"), which the
    /// page's marks add to after it.
    pub(crate) fn decode_drawn(&mut self, image: &PageImage<'_>) -> Result<(Bitmap, u64), Refusal> {
        let mut pixels = self.pixels;
        let mut drawn = Drawn {
            page: 0,
            file: self.totals.drawn,
        };
        let result =
            self.decode_charging(image, &mut |w, h| add_pixels(&mut pixels, w, h), &mut drawn);
        self.pixels = pixels;
        self.totals.drawn = drawn.file;
        result.map(|bitmap| (bitmap, drawn.page))
    }

    /// As [`File::decode`], but the atlases' pixels go to `charge` (the PDF's one total of the file,
    /// spec 0001 §8) and not to this decoder's, and the shapes' drawn pixels to `drawn` (the PDF's
    /// totals, which the page's marks add to after it) and not to this decoder's.
    pub(crate) fn decode_charging(
        &mut self,
        image: &PageImage<'_>,
        charge: &mut ChargePixels<'_>,
        drawn: &mut Drawn,
    ) -> Result<Bitmap, Refusal> {
        let head = Head::read(image.data)?;
        let [bitv, ptrs, resi, page, posi] = head.sections;
        let own = read_bitv(bitv, &mut self.totals)?;
        let pointers = Pointers::read(ptrs, &own)?;
        let posi = Positions::read(posi, own.len)?;

        // A page with no mark of DICT's shapes does not need it, so it is not read.
        let dict = if pointers.dict.is_empty() {
            None
        } else {
            let dict = self
                .dict
                .get_or_insert_with(|| Dict::read(self.ole2, &mut self.opened, charge));
            let dict = dict.as_ref().map_err(Refusal::clone)?;
            if dict.id != head.id {
                // Not shown: an id may say where and when it was made.
                return Err(sections("BLCT: document id is not DICT's"));
            }
            Some(&dict.atlas)
        };
        let mut page = Cursor::new("PAGE", page);
        page.expect_u8(1, "first byte")?;
        let shapes = read_atlas(page.rest, charge)?;

        let hdr = blc::read_inner_header(resi)?;
        if hdr != image.header {
            return Err(sections(format!(
                "RESI is {} x {}, the page {} x {}",
                hdr.width, hdr.height, image.header.width, image.header.height
            )));
        }
        // This is the page's bitmap: its pixels are in the file's total by the page's tags.
        let mut bm = blc::decode_image(resi, &hdr)?;
        let tables = Tables {
            dict,
            page: &shapes,
        };
        draw(&mut bm, &tables, &own, &pointers, &posi, drawn)?;
        Ok(bm)
    }
}

/// The drawn pixels of spec 0001 §8, one total a page and one a file ("Work": `BLCT`'s shapes and
/// the page's marks are "added to the page's and the file's totals"). A `BLCT` page adds its shapes
/// first, from a page total of 0; the PDF writer then adds the page's marks to the same two.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Drawn {
    /// The page's, against 16 × its pixels.
    pub(crate) page: u64,
    /// The file's, against 20 000 000 000.
    pub(crate) file: u64,
}

/// The file's totals of spec 0001 §8 that `BLCT` pages add to.
struct Totals {
    marks: u64,
    drawn: u64,
}

/// Adds an image's pixels to the file's `total` (a decoder's own, [`File::decode`]).
fn add_pixels(total: &mut u64, width: u32, height: u32) -> Result<(), Refusal> {
    add(
        total,
        u64::from(width) * u64::from(height),
        limits::MAX_FILE_PIXELS,
        "pixels of the file",
    )
}

impl Totals {
    fn add_marks(&mut self, n: u32) -> Result<(), Refusal> {
        add(
            &mut self.marks,
            u64::from(n),
            limits::MAX_BLCT_FILE_MARKS,
            "BLCT marks of the file",
        )
    }
}

/// Adds to a total, or refuses when it would pass its cap.
fn add(total: &mut u64, n: u64, cap: u64, what: &str) -> Result<(), Refusal> {
    let sum = total.saturating_add(n);
    if sum > cap {
        return Err(Refusal::new(
            Code::TooLarge,
            format!("{what} {sum}, at most {cap}"),
        ));
    }
    *total = sum;
    Ok(())
}

/// Reads fields one after another; a fault names the section and the field.
struct Cursor<'a> {
    section: &'static str,
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(section: &'static str, rest: &'a [u8]) -> Cursor<'a> {
        Cursor { section, rest }
    }

    fn bytes(&mut self, n: usize, field: &str) -> Result<&'a [u8], Refusal> {
        let (taken, rest) = self.rest.split_at_checked(n).ok_or_else(|| {
            sections(format!(
                "{}: {field} is {n} bytes, {} are left",
                self.section,
                self.rest.len()
            ))
        })?;
        self.rest = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], Refusal> {
        let mut out = [0; N];
        out.copy_from_slice(self.bytes(N, field)?);
        Ok(out)
    }

    fn u8(&mut self, field: &str) -> Result<u8, Refusal> {
        self.array(field).map(u8::from_le_bytes)
    }

    fn u16(&mut self, field: &str) -> Result<u16, Refusal> {
        self.array(field).map(u16::from_le_bytes)
    }

    fn u32(&mut self, field: &str) -> Result<u32, Refusal> {
        self.array(field).map(u32::from_le_bytes)
    }

    fn expect_u8(&mut self, want: u8, field: &str) -> Result<(), Refusal> {
        let got = self.u8(field)?;
        self.expect(got.into(), want.into(), field)
    }

    fn expect_u16(&mut self, want: u16, field: &str) -> Result<(), Refusal> {
        let got = self.u16(field)?;
        self.expect(got.into(), want.into(), field)
    }

    fn expect_u32(&mut self, want: u32, field: &str) -> Result<(), Refusal> {
        let got = self.u32(field)?;
        self.expect(got, want, field)
    }

    fn expect(&self, got: u32, want: u32, field: &str) -> Result<(), Refusal> {
        if got == want {
            return Ok(());
        }
        Err(sections(format!(
            "{}: {field} is {got}, not {want}",
            self.section
        )))
    }

    /// `n` bits (`n` at least 1), most significant first, and the zero bits up to a byte.
    fn bits(&mut self, n: u32, field: &str) -> Result<Bits<'a>, Refusal> {
        let data = self.bytes(n.div_ceil(8) as usize, field)?;
        let spare = (8 - (n % 8)) % 8;
        if data.last().is_some_and(|b| b.trailing_zeros() < spare) {
            return Err(sections(format!(
                "{}: a bit after the {n} of {field} is set",
                self.section
            )));
        }
        Ok(Bits { data, len: n })
    }
}

/// A list of `len` bits, its spare bits 0.
struct Bits<'a> {
    data: &'a [u8],
    len: u32,
}

impl Bits<'_> {
    fn iter(&self) -> impl Iterator<Item = bool> {
        self.data
            .iter()
            .flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1 == 1))
            .take(self.len as usize)
    }

    /// How many are 1 (at most `len`).
    fn ones(&self) -> u32 {
        self.data.iter().map(|b| b.count_ones()).sum()
    }
}

/// What a page's header says: the document id and where the sections are.
struct Head<'a> {
    id: [u8; 16],
    /// The content of each section, in the order of [`SECTIONS`].
    sections: [&'a [u8]; 5],
}

impl<'a> Head<'a> {
    /// Reads what follows `BLCR`'s header in an image that starts at `data[0]`.
    fn read(data: &'a [u8]) -> Result<Head<'a>, Refusal> {
        let mut c = Cursor::new("BLCT", data.get(IMAGE_HEAD..).unwrap_or_default());
        // `96 00`, then two bytes that are 6 on every page seen and not used.
        c.expect_u16(0x96, "word at 16")?;
        c.u16("word at 18")?;
        let id = c.array("document id")?;
        c.u32("page number")?; // not read
        c.expect_u32(0, "word at 40")?;
        c.expect_u32(5, "section count")?;
        let mut starts = [0u32; 5];
        for s in &mut starts {
            *s = c.u32("section offsets")?;
        }
        if starts[0] != FIRST_SECTION {
            return Err(sections(format!(
                "BLCT: the first section is at {}, not {FIRST_SECTION}",
                starts[0]
            )));
        }
        let mut out: [&[u8]; 5] = [&[]; 5];
        let ends = starts.iter().skip(1).map(|&e| e as usize);
        let ends = ends.chain(iter::once(data.len()));
        for (((name, slot), &start), end) in SECTIONS.iter().zip(&mut out).zip(&starts).zip(ends) {
            // A range that does not increase, or leaves the strip, is `None`.
            let start = start as usize;
            let whole = if start < end {
                data.get(start..end)
            } else {
                None
            };
            let whole = whole.ok_or_else(|| {
                sections(format!(
                    "BLCT: section {name} from {start} to {end}, the image is {} bytes",
                    data.len()
                ))
            })?;
            *slot = content(name, whole)?;
        }
        Ok(Head { id, sections: out })
    }
}

/// The content of a section: its letters and its length checked against the offsets.
fn content<'a>(name: &'static str, whole: &'a [u8]) -> Result<&'a [u8], Refusal> {
    let mut c = Cursor::new(name, whole);
    let letters = c.bytes(4, "name")?;
    if letters != name.as_bytes() {
        return Err(sections(format!(
            "BLCT: section {name} is named {}",
            hex(letters)
        )));
    }
    let length = u64::from(c.u32("length")?);
    // BITV's length leaves out its count, a u32.
    let left_out = if name == "BITV" { 4 } else { 0 };
    if length + left_out != c.rest.len() as u64 {
        return Err(sections(format!(
            "{name}: length {length}, by the offsets {}",
            c.rest.len() as u64
        )));
    }
    Ok(c.rest)
}

/// `BITV`: a bit a mark, 1 = a shape of the page's own table. Its count is held to the caps.
fn read_bitv<'a>(data: &'a [u8], totals: &mut Totals) -> Result<Bits<'a>, Refusal> {
    let mut c = Cursor::new("BITV", data);
    let n = c.u32("count")?;
    if n == 0 {
        return Err(sections("BITV: count is 0"));
    }
    if n > limits::MAX_BLCT_PAGE_MARKS {
        return Err(Refusal::new(
            Code::TooLarge,
            format!(
                "BLCT marks of a page {n}, at most {}",
                limits::MAX_BLCT_PAGE_MARKS
            ),
        ));
    }
    let bits = c.bits(n, "marks")?;
    if !c.rest.is_empty() {
        return Err(sections(format!(
            "BITV: {} bytes after {n} marks",
            c.rest.len()
        )));
    }
    totals.add_marks(n)?;
    Ok(bits)
}

/// `PTRS`: the shape of each mark.
struct Pointers {
    /// The `DICT` index of each 0 mark.
    dict: Vec<u32>,
    /// The `PAGE` index of each 1 mark; `None`: they are 0, 1, 2 and so on.
    page: Option<Vec<u32>>,
}

impl Pointers {
    fn read(data: &[u8], own: &Bits<'_>) -> Result<Pointers, Refusal> {
        let mut c = Cursor::new("PTRS", data);
        let ones = own.ones();
        let zeros = own.len.saturating_sub(ones);
        c.expect_u32(zeros, "count of BITV's zeros")?;
        let has_page = match c.u8("flag")? {
            0 => false,
            1 => true,
            f => return Err(sections(format!("PTRS: flag is {f}, not 0 or 1"))),
        };
        if has_page {
            c.expect_u32(ones, "count of BITV's ones")?;
        }
        let dict = read_indexes(&mut c, zeros, "block 1")?;
        let page = if has_page {
            Some(read_indexes(&mut c, ones, "block 2")?)
        } else {
            None
        };
        if !c.rest.is_empty() {
            return Err(sections(format!(
                "PTRS: {} bytes after the last block",
                c.rest.len()
            )));
        }
        Ok(Pointers { dict, page })
    }
}

/// One zlib block of `PTRS` (u32 raw size, u32 packed size, data): the indexes of `n` marks.
fn read_indexes(c: &mut Cursor<'_>, n: u32, block: &str) -> Result<Vec<u32>, Refusal> {
    let raw = c.u32(block)?;
    let cap = limits::MAX_BLCT_BLOCK_BYTES_PER_MARK * u64::from(n);
    if u64::from(raw) > cap {
        return Err(Refusal::new(
            Code::TooLarge,
            format!("PTRS: {block} of {n} marks is {raw} bytes inflated, at most {cap}"),
        ));
    }
    let packed = c.u32(block)?;
    let packed = c.bytes(packed as usize, block)?;
    let raw = inflate(packed, raw as usize, block)?;
    parse_indexes(&raw, n, block)
}

/// A zlib stream that is all of `packed` and inflates to `raw` bytes.
fn inflate(packed: &[u8], raw: usize, block: &str) -> Result<Vec<u8>, Refusal> {
    // One byte more, so that a stream longer than `raw` shows in `made` (a full buffer would refuse it
    // as well; no test tells the two apart).
    let mut out = vec![0; raw.saturating_add(1)];
    let mut z = Decompress::new(true);
    let status = z
        .decompress(packed, &mut out, FlushDecompress::Finish)
        .map_err(|_| sections(format!("PTRS: {block} is not zlib")))?;
    let (used, made) = (z.total_in(), z.total_out());
    if status != Status::StreamEnd || made != raw as u64 || used != packed.len() as u64 {
        return Err(sections(format!(
            "PTRS: {block} gives {made} bytes of {raw} and uses {used} of {}, end {}",
            packed.len(),
            status == Status::StreamEnd
        )));
    }
    out.truncate(raw);
    Ok(out)
}

/// `n` indexes: a byte below 255, or 255 and a big-endian u16 that is added to it.
fn parse_indexes(raw: &[u8], n: u32, block: &str) -> Result<Vec<u32>, Refusal> {
    let mut out = Vec::with_capacity(n as usize);
    let mut rest = raw;
    while out.len() < n as usize {
        let (index, after) = match rest {
            [255, hi, lo, after @ ..] => (255 + u32::from(u16::from_be_bytes([*hi, *lo])), after),
            [byte @ 0..=254, after @ ..] => (u32::from(*byte), after),
            _ => {
                return Err(sections(format!(
                    "PTRS: {block} ends in index {} of {n}",
                    out.len()
                )));
            }
        };
        out.push(index);
        rest = after;
    }
    if !rest.is_empty() {
        return Err(sections(format!(
            "PTRS: {block} has {} bytes after its {n} indexes",
            rest.len()
        )));
    }
    Ok(out)
}

/// `POSI`: where the marks stand.
struct Positions<'a> {
    x: u16,
    y: u16,
    /// A bit a mark: 1 = it starts a line. The first is 1.
    starts: Bits<'a>,
    /// Of each mark.
    gaps: Vec<i32>,
    bottoms: Vec<i32>,
    /// Of each line after the first.
    line_x: Vec<i32>,
    line_y: Vec<i32>,
}

impl<'a> Positions<'a> {
    /// Reads the section for a page of `n` marks, `BITV`'s count.
    fn read(data: &'a [u8], n: u32) -> Result<Positions<'a>, Refusal> {
        let mut c = Cursor::new("POSI", data);
        let (x, y) = (c.u16("x")?, c.u16("y")?);
        c.expect_u32(n, "count")?;
        let lines = c.u32("line count")?;
        c.expect_u32(n, "second count")?;
        let starts = c.bits(n, "line bits")?;
        if !starts.iter().next().unwrap_or(false) {
            return Err(sections("POSI: the first line bit is 0"));
        }
        // At least 1, then: the first bit is.
        c.expect(starts.ones(), lines, "count of the line bits' ones")?;
        let mut rest = c.rest;
        let mut stream = |what: &str, n: usize| -> Result<Vec<i32>, Refusal> {
            let s = bpgr::decode(rest, n)
                .map_err(|r| Refusal::new(r.code, format!("POSI: {what}: {}", r.detail)))?;
            rest = rest.get(s.used..).unwrap_or_default();
            Ok(s.values)
        };
        let marks = n as usize;
        let steps = (lines as usize).saturating_sub(1);
        let gaps = stream("gaps", marks)?;
        let bottoms = stream("bottoms", marks)?;
        let line_x = stream("line x", steps)?;
        let line_y = stream("line y", steps)?;
        if !rest.is_empty() {
            return Err(positions(format!(
                "POSI: {} bytes after the last stream",
                rest.len()
            )));
        }
        Ok(Positions {
            x,
            y,
            starts,
            gaps,
            bottoms,
            line_x,
            line_y,
        })
    }
}

/// `DICT`: the document's shape table.
struct Dict {
    id: [u8; 16],
    atlas: Atlas,
}

impl Dict {
    /// `DICT` of tag 37680, read from `opened` (opened here first when it is `None`), as from a
    /// fresh open ([`Ole2::rewind`]).
    fn read<'a>(
        tag: Tag<'a>,
        opened: &mut Option<Result<Ole2<'a>, Ole2Error>>,
        charge: &mut ChargePixels<'_>,
    ) -> Result<Dict, Refusal> {
        let file = match tag {
            Tag::Present(b) => b,
            Tag::Absent => return Err(no_dict("tag 37680 is missing")),
            Tag::Unreadable(why) => return Err(no_dict(format!("tag 37680: {why}"))),
        };
        let data = match opened.get_or_insert_with(|| Ole2::open(file)) {
            Ok(ole) => {
                ole.rewind();
                ole.read_dict()
            }
            Err(e) => Err(*e),
        }
        .map_err(|e| no_dict(format!("tag 37680: {e}")))?;
        if data.len() < DICT_MIN {
            return Err(sections(format!(
                "DICT is {} bytes, at least {DICT_MIN} where a page is BLCT",
                data.len()
            )));
        }
        let mut c = Cursor::new("DICT", &data);
        c.bytes(8, "start")?; // `96 00 DICT`, by which it was found, and 2 bytes not used
        let id = c.array("document id")?;
        c.expect_u32(32, "word at 24")?;
        let length = c.u32("length")? as usize;
        let want = data.len().saturating_sub(DICT_HEAD);
        if length != want {
            return Err(sections(format!(
                "DICT: length {length}, by the stream {want}"
            )));
        }
        c.u16("word at 32")?; // 3 in the one file seen that has an image, 0 without; open
        c.expect_u8(1, "byte 34")?; // 1: an image follows
        c.expect_u8(0, "byte 35")?;
        let atlas = read_atlas(c.rest, charge)?;
        Ok(Dict { id, atlas })
    }
}

/// An atlas, its pixels added to the file's before its bands are decoded.
fn read_atlas(data: &[u8], charge: &mut ChargePixels<'_>) -> Result<Atlas, Refusal> {
    let hdr = atlas::read_header(data)?;
    charge(hdr.width(), hdr.height())?;
    atlas::decode(data, &hdr)
}

/// The two shape tables of a page.
struct Tables<'a> {
    /// `None` on a page without a 0 mark.
    dict: Option<&'a Atlas>,
    page: &'a Atlas,
}

/// Places every mark in turn and draws it onto `bm` (MDI-FORMAT §12, "Positions"). Places are
/// `i64`: a value is below 2^16, so a sum of 10^6 of them stays far inside. Each mark's pixels are
/// added to `drawn`, the page's and the file's, before it is drawn.
fn draw(
    bm: &mut Bitmap,
    tables: &Tables<'_>,
    own: &Bits<'_>,
    pointers: &Pointers,
    posi: &Positions<'_>,
    drawn: &mut Drawn,
) -> Result<(), Refusal> {
    let page_pixels = u64::from(bm.width()) * u64::from(bm.height());
    let page_cap = limits::MAX_DRAWN_PER_PAGE_PIXEL * page_pixels;

    let mut dict_indexes = pointers.dict.iter().copied();
    let mut page_indexes = pointers.page.as_ref().map(|p| p.iter().copied());
    let mut in_order = 0u32..;
    // Line 0 starts at the header's x and y; each later one steps y and sets x.
    let steps = posi.line_x.iter().zip(&posi.line_y);
    let mut lines = iter::once((i64::from(posi.x), 0))
        .chain(steps.map(|(&x, &dy)| (i64::from(x), i64::from(dy))));
    let (mut x, mut y) = (0, i64::from(posi.y));

    let marks = own.iter().zip(posi.starts.iter());
    let offsets = posi.gaps.iter().zip(&posi.bottoms);
    for (k, ((own, starts), (&gap, &bottom))) in marks.zip(offsets).enumerate() {
        let (atlas, name, index) = if own {
            let index = match &mut page_indexes {
                Some(p) => p.next(),
                None => in_order.next(),
            };
            (Some(tables.page), "PAGE", index)
        } else {
            (tables.dict, "DICT", dict_indexes.next())
        };
        // The counts were checked, so there is a table, an index and a line for every mark.
        let (atlas, index) = atlas
            .zip(index)
            .ok_or_else(|| sections(format!("mark {k} has no index")))?;
        let index = index as usize;
        let shape = atlas.shape(index).ok_or_else(|| {
            sections(format!(
                "mark {k} is {name} shape {index} of {}",
                atlas.shapes().len()
            ))
        })?;
        if starts {
            let (line_x, dy) = lines
                .next()
                .ok_or_else(|| sections(format!("mark {k} starts a line too many")))?;
            x = line_x;
            y += dy;
        }
        let left = x + i64::from(gap);
        let bottom = y + i64::from(bottom);
        x = left + i64::from(shape.width);
        let top = bottom - i64::from(shape.height) + 1;
        let inside = x <= i64::from(bm.width()) && bottom < i64::from(bm.height());
        let (Ok(left), Ok(top), true) = (u32::try_from(left), u32::try_from(top), inside) else {
            return Err(positions(format!(
                "mark {k}, {} x {}, at column {left}, last row {bottom}, leaves the page of {} x {}",
                shape.width,
                shape.height,
                bm.width(),
                bm.height()
            )));
        };
        // A page narrower than the floor charges its own width: a row of a mark costs at most 1/16
        // of the page's own row, so a narrow page is not refused for one mark of its own height.
        let floor = limits::MIN_DRAWN_ROW_PIXELS.min(u64::from(bm.width()));
        let row_cost = u64::from(shape.width).max(floor);
        let pixels = row_cost * u64::from(shape.height);
        add(
            &mut drawn.page,
            pixels,
            page_cap,
            "BLCT drawn pixels of a page",
        )?;
        add(
            &mut drawn.file,
            pixels,
            limits::MAX_FILE_DRAWN_PIXELS,
            "drawn pixels of the file",
        )?;
        for y in 0..shape.height {
            // Both rows exist: the box is inside the page and a shape inside its atlas.
            if let (Some(page), Some(ink)) = (bm.row_mut(top + y), atlas.row(y)) {
                or_bits(page, left, ink, shape.column, shape.width);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // tests
mod tests {
    use super::*;
    use flate2::{Compress, Compression, FlushCompress};

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0; data.len() + 64];
        let mut z = Compress::new(Compression::default(), true);
        let status = z.compress(data, &mut out, FlushCompress::Finish).unwrap();
        assert_eq!(status, Status::StreamEnd);
        out.truncate(usize::try_from(z.total_out()).unwrap());
        out
    }

    #[test]
    fn an_index_is_a_byte_or_255_and_a_big_endian_word() {
        let raw = [0, 254, 255, 0, 0, 255, 1, 0, 255, 0xff, 0xff];
        assert_eq!(
            parse_indexes(&raw, 5, "block 1").unwrap(),
            [0, 254, 255, 511, 65_790]
        );
        // The last index, 255 and a word, is cut at each place; then a byte is left over.
        for end in 8..11 {
            let r = parse_indexes(&raw[..end], 5, "block 1").unwrap_err();
            assert_eq!(r.code, Code::BlctSections);
        }
        let r = parse_indexes(&raw, 4, "block 1").unwrap_err();
        assert_eq!(r.code, Code::BlctSections);
        assert!(parse_indexes(&[], 0, "block 1").unwrap().is_empty());
    }

    #[test]
    fn a_zlib_block_gives_its_raw_size_from_all_of_its_data() {
        let data: Vec<u8> = (0..2_000u32).map(|i| (i * 7 % 251) as u8).collect();
        for data in [&data[..], &data[..1], &[]] {
            let packed = zlib(data);
            let len = data.len();
            assert_eq!(inflate(&packed, len, "block 1").unwrap(), data);
            let refused = |packed: &[u8], raw: usize| {
                inflate(packed, raw, "block 1").unwrap_err().code == Code::BlctSections
            };
            assert!(refused(&packed, len + 1));
            assert!(len == 0 || refused(&packed, len - 1));
            assert!(refused(&packed[..packed.len() - 1], len));
            assert!(refused(&[&packed[..], &[0]].concat(), len));
            let mut damaged = packed.clone();
            *damaged.last_mut().unwrap() ^= 1; // its check sum
            assert!(refused(&damaged, len));
        }
        assert!(inflate(&[], 0, "block 1").is_err());
    }

    #[test]
    fn a_total_is_refused_past_its_cap_and_stays_as_it_was() {
        let mut t = 7;
        assert!(add(&mut t, 3, 10, "x").is_ok());
        assert_eq!(add(&mut t, 1, 10, "x").unwrap_err().code, Code::TooLarge);
        assert!(add(&mut t, u64::MAX, 10, "x").is_err());
        assert_eq!(t, 10);
    }

    #[test]
    fn the_methods_of_totals_hold_the_pixels_and_marks_of_the_file_at_their_caps() {
        // On the type: `Totals`' own methods, `add_pixels` and the caps of `limits`. (The file's
        // drawn pixels have no method: they are held in `draw`, tested below through `draw`.)
        let mut pixels = limits::MAX_FILE_PIXELS - 5;
        let mut t = Totals {
            marks: limits::MAX_BLCT_FILE_MARKS - 1,
            drawn: 0,
        };
        add_pixels(&mut pixels, 5, 1).unwrap();
        let r = add_pixels(&mut pixels, 1, 1).unwrap_err();
        assert_eq!(r.code, Code::TooLarge);
        assert!(
            r.detail
                .contains("pixels of the file 20000000001, at most 20000000000")
        );
        t.add_marks(1).unwrap();
        let r = t.add_marks(1).unwrap_err();
        assert_eq!(r.code, Code::TooLarge);
        assert!(
            r.detail
                .contains("BLCT marks of the file 10000001, at most 10000000")
        );
        // a refused add leaves the total as it was; sizes of u32 x u32 do not wrap
        assert_eq!(
            (pixels, t.marks, t.drawn),
            (limits::MAX_FILE_PIXELS, limits::MAX_BLCT_FILE_MARKS, 0)
        );
        let mut fresh = 0;
        assert!(add_pixels(&mut fresh, u32::MAX, u32::MAX).is_err());
        assert_eq!(fresh, 0);
    }

    /// Two marks of one 1 x 1 black shape, at the page's left edge, on a page of 4 x 4, drawn with
    /// the file's counter at `drawn`: the result and the bitmap.
    fn two_marks_from(drawn: u64) -> (Result<(), Refusal>, u64, Bitmap) {
        // A BLCR image of 2 x 2: the shape's column (black at the top) and its marker column.
        let bytes = [
            150u8, 0, 66, 76, 67, 82, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 34,
        ];
        let hdr = atlas::read_header(&bytes).unwrap();
        let atlas = atlas::decode(&bytes, &hdr).unwrap();
        assert_eq!(atlas.shapes().len(), 1);
        let tables = Tables {
            dict: None,
            page: &atlas,
        };
        let own = Bits {
            data: &[0xc0],
            len: 2,
        };
        let pointers = Pointers {
            dict: vec![],
            page: Some(vec![0, 0]),
        };
        // the first mark starts a line, the second follows it at gap 0
        let posi = Positions {
            x: 0,
            y: 1,
            starts: Bits {
                data: &[0x80],
                len: 2,
            },
            gaps: vec![0, 0],
            bottoms: vec![0, 0],
            line_x: vec![],
            line_y: vec![],
        };
        let mut bm = Bitmap::new(4, 4).unwrap();
        let mut drawn = Drawn {
            page: 0,
            file: drawn,
        };
        let r = draw(&mut bm, &tables, &own, &pointers, &posi, &mut drawn);
        (r, drawn.file, bm)
    }

    #[test]
    fn the_drawn_pixels_of_the_file_are_held_through_draw_at_the_cap_and_one_past() {
        // A mark of 1 x 1 on a page 4 wide costs 4 (the page's width, under 64).
        let cap = limits::MAX_FILE_DRAWN_PIXELS;
        let (r, drawn, bm) = two_marks_from(cap - 8);
        r.unwrap();
        assert_eq!((drawn, bm.black_count()), (cap, 2), "ends at the cap");
        let (r, drawn, bm) = two_marks_from(cap - 7);
        let e = r.unwrap_err();
        assert_eq!(e.code, Code::TooLarge);
        assert_eq!(
            e.detail,
            "drawn pixels of the file 20000000001, at most 20000000000"
        );
        // refused on the second mark: the first was added and drawn, the second not
        assert_eq!((drawn, bm.black_count()), (cap - 3, 1));
    }

    #[test]
    fn the_drawn_pixels_of_the_file_are_summed_over_its_pages() {
        let d = crate::enc::blct::good();
        let built = crate::enc::blct::file(&[(d.strip(), 24, 16)], Some(&d.ole2()));
        let doc = built.doc();
        let image = blc::read_page(&doc.pages[0]).unwrap();
        let mut file = File::new(&doc);
        assert_eq!(file.totals.drawn, 0, "a file starts with nothing drawn");
        file.decode(&image).unwrap();
        let page = file.totals.drawn;
        assert!(page > 0, "the file's counter takes the page's pixels");
        // The file has room for one more page, exactly.
        let cap = limits::MAX_FILE_DRAWN_PIXELS;
        file.totals.drawn = cap - page;
        file.decode(&image).unwrap();
        assert_eq!(file.totals.drawn, cap, "ends at the cap");
        // Its first mark, 3 x 4 on a page 24 wide, costs 24 x 4 = 96: one past.
        let e = file.decode(&image).unwrap_err();
        assert_eq!(e.code, Code::TooLarge);
        assert_eq!(
            e.detail,
            "drawn pixels of the file 20000000096, at most 20000000000"
        );
    }

    #[test]
    fn spare_bits_must_be_0() {
        for n in 1..=8 {
            let full = [0xffu8 << (8 - n)];
            let bits = Cursor::new("BITV", &full).bits(n, "marks").unwrap();
            assert_eq!((bits.ones(), bits.iter().count()), (n, n as usize));
            if n < 8 {
                let over = [full[0] | 0x80 >> n];
                assert!(Cursor::new("BITV", &over).bits(n, "marks").is_err());
                assert!(Cursor::new("BITV", &[1]).bits(n, "marks").is_err());
            }
        }
        let nine = [0xff, 0x80];
        assert_eq!(Cursor::new("BITV", &nine).bits(9, "m").unwrap().ones(), 9);
        assert!(Cursor::new("BITV", &nine[..1]).bits(9, "m").is_err());
    }
}

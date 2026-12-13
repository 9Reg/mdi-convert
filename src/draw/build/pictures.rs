//! The picture records of a vector page into the list (spec 0001 §3a, MDI-FORMAT §3.3, §3.4):
//! SRCCOPY pictures and record 123 as images; SRCAND, PSDPxax and SRCPAINT as masks, SRCAND of
//! 8 bpp in blend mode Multiply, ALPHABLEND with a soft mask, and the SRCINVERT trio as the
//! picture clipped to its polygon. Every other raster operation is left for later.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::{
    ALPHABLEND, BITBLT, Builder, COMPRESSED, Drawn, Later, Notes, POLYGON16, STRETCHBLT,
    STRETCHDIBITS, Trace, coord, krilla_takes, number,
};
use crate::draw::clip::ClipState;
use crate::draw::list::{Path, Rgb, Rule, Segment};
use crate::draw::picture::{
    Bits, Cut, How, Picture, Source, Unreadable, cut, read_dib, read_strip,
};
use crate::draw::state::{Brush, Pen};
use crate::emf::{Blt, Dib, Embedded, Point, Record, Size, StretchDiBits};

/// The raster operation `SRCCOPY`.
pub(super) const SRCCOPY: u32 = 0x00CC_0020;
/// `SRCAND`: the destination AND the source.
pub(super) const SRCAND: u32 = 0x0088_00C6;
/// `SRCPAINT`: the destination OR the source.
pub(super) const SRCPAINT: u32 = 0x00EE_0086;
/// `PSDPxax`: the brush where the source is black, the destination where it is white.
pub(super) const PSDPXAX: u32 = 0x00B8_074A;
/// `SRCINVERT`: the destination XOR the source.
pub(super) const SRCINVERT: u32 = 0x0066_0046;
/// The one BLENDFUNCTION ALPHABLEND is drawn with (spec 0001 §3a): op `AC_SRC_OVER` (0), flags 0,
/// constant alpha 255, format `AC_SRC_ALPHA` (1), its four bytes in that order from the lowest.
pub(super) const SOURCE_ALPHA: u32 = u32::from_le_bytes([0, 0, 255, 1]);

const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
const WHITE: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};

/// A picture record's fields, read alike from its four forms.
struct Ask<'a> {
    kind: u32,
    dest: Point,
    dest_size: Size,
    src: Point,
    src_size: Size,
    rop: u32,
    usage: u32,
    /// The source transform is the identity (STRETCHDIBITS has none).
    identity: bool,
    bits: Samples<'a>,
}

/// Where the record's samples are.
enum Samples<'a> {
    Dib(Option<Dib<'a>>),
    Strip(&'a [u8]),
}

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn of_blt<'a>(kind: u32, b: &Blt<'a>) -> Ask<'a> {
    Ask {
        kind,
        dest: b.dest,
        dest_size: b.dest_size,
        src: b.src,
        src_size: b.src_size,
        rop: b.rop,
        usage: b.usage,
        identity: b.xform_src.m == IDENTITY,
        bits: Samples::Dib(b.dib),
    }
}

fn of_stretch<'a>(s: &StretchDiBits<'a>) -> Ask<'a> {
    Ask {
        kind: STRETCHDIBITS,
        dest: s.dest,
        dest_size: s.dest_size,
        src: s.src,
        src_size: s.src_size,
        rop: s.rop,
        usage: s.usage,
        identity: true,
        bits: Samples::Dib(s.dib),
    }
}

impl Builder {
    /// BITBLT (but PATCOPY), STRETCHBLT, STRETCHDIBITS and record 123.
    pub(super) fn picture(&mut self, record: &Record<'_>) {
        let ask = match record {
            Record::BitBlt(b) => of_blt(BITBLT, b),
            Record::StretchBlt(b) => of_blt(STRETCHBLT, b),
            Record::StretchDiBits(s) => of_stretch(s),
            Record::AlphaBlend(b) => of_blt(ALPHABLEND, b),
            Record::Compressed(c) => {
                let mut ask = match &c.embedded {
                    Embedded::StretchDiBits(s) => of_stretch(s),
                    Embedded::StretchBlt(b) => of_blt(STRETCHBLT, b),
                };
                ask.kind = COMPRESSED;
                ask.bits = Samples::Strip(c.payload());
                ask
            }
            _ => return,
        };
        let depth = match &ask.bits {
            Samples::Dib(Some(dib)) => Some(dib.bit_count),
            Samples::Dib(None) | Samples::Strip(_) => None,
        };
        // A held SRCPAINT is the pair's first half only when an 8 bpp SRCAND comes next; the
        // trio's first two wait for a SRCINVERT; a lone first SRCINVERT waits for its polygon.
        let picture = ask.kind != ALPHABLEND;
        let takes = match self.held.as_deref().map(|h| &h.waits) {
            Some(Waits::Srcand(_)) => picture && (ask.rop, depth) == (SRCAND, Some(8)),
            Some(Waits::Srcinvert(..)) => picture && ask.rop == SRCINVERT,
            Some(Waits::Polygon(_)) | None => false,
        };
        if !takes {
            self.release_held();
        }
        // ALPHABLEND's `rop` is its BLENDFUNCTION, never a raster operation.
        if ask.kind == ALPHABLEND {
            return self.alpha(&ask, depth);
        }
        // The rows of spec 0001 §3a: every other raster operation or depth is the next steps'.
        match (ask.rop, depth) {
            (SRCCOPY, _) => self.picture_as(&ask, How::Image),
            (SRCAND, Some(1)) => self.picture_as(
                &ask,
                How::Stencil {
                    on: BLACK,
                    paint: BLACK,
                },
            ),
            (SRCAND, Some(8)) => self.srcand(&ask),
            (PSDPXAX, Some(1)) => self.brushed(&ask),
            (SRCPAINT, Some(1)) => self.srcpaint(&ask),
            (SRCINVERT, _) => self.srcinvert(&ask),
            _ => self.later(ask.kind, Later::Picture),
        }
    }

    /// ALPHABLEND: drawn with a soft mask only for BLENDFUNCTION (0, 0, 255, `AC_SRC_ALPHA`) on 32
    /// bpp; any other is unsupported with its box *(Claude's call: the 4 records of the share are
    /// these)*.
    fn alpha(&mut self, ask: &Ask<'_>, depth: Option<u16>) {
        let Some(ready) = self.ready(ask) else {
            return;
        };
        if ask.rop != SOURCE_ALPHA || depth != Some(32) {
            return self.unsupported(ask.kind, Some(ready.area));
        }
        self.put(ask.kind, ready, How::Alpha);
    }

    /// A picture painted as `how`, when it can be read and placed.
    fn picture_as(&mut self, ask: &Ask<'_>, how: How) {
        if let Some(ready) = self.ready(ask) {
            self.put(ask.kind, ready, how);
        }
    }

    /// PSDPxax of 1 bpp: a mask painting the brush's colour where the source is black (spec 0001
    /// §3a). A pattern brush has no one colour and no key: left for later; the null brush or a
    /// hatched one is unsupported with the box *(Claude's call: the row names a solid brush)*.
    fn brushed(&mut self, ask: &Ask<'_>) {
        if matches!(self.state.brush, Brush::Pattern(_)) {
            return self.later(ask.kind, Later::Pattern);
        }
        let Some(mut ready) = self.ready(ask) else {
            return;
        };
        let Brush::Solid(color) = self.state.brush else {
            return self.unsupported(ask.kind, Some(ready.area));
        };
        ready.notes.color |= color.unkeyed;
        let how = How::Stencil {
            on: BLACK,
            paint: color.rgb,
        };
        self.put(ask.kind, ready, how);
    }

    /// SRCAND of 8 bpp. After a held SRCPAINT on the same device box, the pair (spec 0001 §3a): the
    /// SRCPAINT's white mask, then this picture in blend mode Multiply, neither reported. With no
    /// SRCPAINT before it (`srcand`): a mask painting black when the colours it uses are only black
    /// and white, else the picture in blend mode Multiply.
    fn srcand(&mut self, ask: &Ask<'_>) {
        let held = self.held.take();
        let Samples::Dib(Some(dib)) = &ask.bits else {
            // Defence only: the router sends a SRCAND of 8 bpp, which has a DIB.
            self.release(held);
            return self.later(ask.kind, Later::Picture);
        };
        let Some(mut ready) = self.ready(ask) else {
            return self.release(held);
        };
        match held.map(|h| h.waits) {
            Some(Waits::Srcand(first)) if first.ready.area == ready.area => {
                self.put_held(first);
                return self.put(ask.kind, ready, How::Multiply);
            }
            Some(other) => self.release_waits(other),
            None => {}
        }
        let how = match only_black_and_white(&ready.source, dib.bits()) {
            Some(true) => How::Stencil {
                on: BLACK,
                paint: BLACK,
            },
            Some(false) => How::Multiply,
            // Defence only: `read_dib` checked a row for every stored row.
            None => return self.unsupported(ask.kind, Some(ready.area)),
        };
        ready.notes.srcand = true;
        self.put(ask.kind, ready, how);
    }

    /// SRCPAINT of 1 bpp: the pair's first half, held until the next drawing record (spec 0001
    /// §3a). With no SRCAND after it, unsupported with its box *(Claude's call)*.
    fn srcpaint(&mut self, ask: &Ask<'_>) {
        if let Some(ready) = self.ready(ask) {
            let first = self.half(ask.kind, ready, 0);
            self.hold(Waits::Srcand(first));
        }
    }

    /// SRCINVERT: the trio's last when the two before it are held and it is the same picture on
    /// the same box under the same clip (spec 0001 §3a): the picture clipped to the polygon, the
    /// three records drawn as one. Else the held records are released and this one is held as a
    /// trio's first.
    fn srcinvert(&mut self, ask: &Ask<'_>) {
        let held = self.held.take();
        let Some(ready) = self.ready(ask) else {
            return self.release(held);
        };
        let hash = sample_hash(&ask.bits);
        match held.map(|h| h.waits) {
            Some(Waits::Srcinvert(first, polygon))
                if first.same(&ready, hash) && polygon.clip == self.state.clip =>
            {
                return self.put_trio(ask.kind, ready, first, *polygon);
            }
            Some(other) => self.release_waits(other),
            None => {}
        }
        let first = self.half(ask.kind, ready, hash);
        self.hold(Waits::Polygon(first));
    }

    /// A POLYGON16 drawn at once under ROP2 9 (spec 0001 §3a): the trio's polygon when a first
    /// SRCINVERT is held, the brush is solid black, the pen null, and the clip the first's. Any
    /// other is unsupported with its box, and the held records are released.
    pub(super) fn trio_polygon(&mut self, segments: Option<Vec<Segment>>) {
        let held = self.held.take();
        let Some(segments) = segments.filter(|_| self.matrix_ok && self.saves.skipped() == 0)
        else {
            self.release(held);
            return self.unsupported(POLYGON16, None);
        };
        if !Trace::draws(&segments) {
            self.release(held);
            return self.empty();
        }
        let path = Path(segments);
        let area = path.bounds();
        let black = match self.state.brush {
            Brush::Solid(c) if c.rgb == BLACK => Some(c.unkeyed),
            _ => None,
        };
        let first = match held.map(|h| h.waits) {
            Some(Waits::Polygon(first)) => Some(first),
            Some(other) => {
                self.release_waits(other);
                None
            }
            None => None,
        };
        let fits = matches!(self.state.pen, Pen::Null) && krilla_takes(&path);
        match (first, black) {
            (Some(mut first), Some(unkeyed)) if fits && first.clip == self.state.clip => {
                first.ready.notes.color |= unkeyed;
                let polygon = Polygon {
                    path,
                    rule: self.state.rule,
                    area,
                    clip: self.state.clip.clone(),
                };
                self.hold(Waits::Srcinvert(first, Box::new(polygon)));
            }
            (first, _) => {
                if let Some(first) = first {
                    self.release_waits(Waits::Polygon(first));
                }
                self.unsupported(POLYGON16, area);
            }
        }
    }

    /// The trio into the list: one drawing of the last SRCINVERT's picture clipped to the
    /// polygon, reported for what any of the three is (the first's notes hold the polygon's
    /// brush). The first SRCINVERT and the polygon share its outcome: drawn, outside the page,
    /// empty, or else each unsupported with its own box.
    fn put_trio(&mut self, kind: u32, mut ready: Ready, first: Half, polygon: Polygon) {
        ready.notes |= first.ready.notes;
        let facts = &self.page.facts;
        let before = (facts.drawn, facts.outside_page, facts.empty);
        let how = How::Invert {
            polygon: polygon.path,
            rule: polygon.rule,
        };
        self.put(kind, ready, how);
        let facts = &mut self.page.facts;
        if facts.drawn != before.0 {
            facts.drawn = facts.drawn.saturating_add(2);
        } else if facts.outside_page != before.1 {
            facts.outside_page = facts.outside_page.saturating_add(2);
        } else if facts.empty != before.2 {
            facts.empty = facts.empty.saturating_add(2);
        } else {
            self.unsupported(first.kind, Some(first.ready.area));
            self.unsupported(POLYGON16, polygon.area);
        }
    }

    /// A record's picture to hold, with the clip in force and its samples' hash.
    fn half(&self, kind: u32, ready: Ready, hash: u64) -> Half {
        Half {
            kind,
            ready,
            clip: self.state.clip.clone(),
            hash,
        }
    }

    /// Holds `waits`, taken by the record now being read.
    fn hold(&mut self, waits: Waits) {
        self.held = Some(Box::new(Held {
            record: self.page.facts.records,
            waits,
        }));
    }

    /// The held SRCPAINT into the list, as its mask painting white, under the clip in force when
    /// it came: state records between the two halves may have changed it.
    fn put_held(&mut self, held: Half) {
        let now = std::mem::replace(&mut self.state.clip, held.clip);
        let how = How::Stencil {
            on: WHITE,
            paint: WHITE,
        };
        self.put(held.kind, held.ready, how);
        self.state.clip = now;
    }

    /// Records held and not completed: each unsupported with its box.
    fn release(&mut self, held: Option<Box<Held>>) {
        if let Some(h) = held {
            self.release_waits(h.waits);
        }
    }

    fn release_waits(&mut self, waits: Waits) {
        let (first, polygon) = match waits {
            Waits::Srcand(first) | Waits::Polygon(first) => (first, None),
            Waits::Srcinvert(first, polygon) => (first, Some(polygon)),
        };
        self.unsupported(first.kind, Some(first.ready.area));
        if let Some(p) = polygon {
            self.unsupported(POLYGON16, p.area);
        }
    }

    /// Releases the held records, if any.
    pub(super) fn release_held(&mut self) {
        let held = self.held.take();
        self.release(held);
    }

    /// `ready` into the list, painted as `how`. A mask is exact at any size: only an image that
    /// shrinks is `scaled` (spec 0001 §3a, "1 bpp masks are exact"). Past §8's bytes as written
    /// (a 1 bpp picture drawn in colour is 3 bytes a pixel), unsupported with its box.
    fn put(&mut self, kind: u32, ready: Ready, how: How) {
        let Ready {
            source,
            place,
            area,
            mut notes,
        } = ready;
        if !how.fits(source.crop) {
            return self.unsupported(kind, Some(area));
        }
        notes.scaled = !matches!(how, How::Stencil { .. }) && shrinks(&source, place);
        let picture = Picture {
            source,
            how,
            place,
            area,
        };
        let drawn = Drawn {
            picture: Some(Box::new(picture)),
            ..Drawn::default()
        };
        self.place(kind, Some(area), drawn, notes);
    }

    /// A picture record read and placed (spec 0001 §3a, SRCCOPY row and "Source rectangle"):
    /// `None` when it is counted already (unsupported, or empty).
    fn ready(&mut self, ask: &Ask<'_>) -> Option<Ready> {
        let kind = ask.kind;
        if !self.matrix_ok || self.saves.skipped() > 0 {
            self.unsupported(kind, None);
            return None;
        }
        let (place, area) = self.placed(kind, ask.dest, ask.dest_size)?;
        // A source transform other than the identity is not drawn *(Claude's call: MDI-FORMAT §3.3
        // sees none)*.
        if !ask.identity {
            self.unsupported(kind, Some(area));
            return None;
        }
        let source = match &ask.bits {
            Samples::Dib(Some(dib)) => read_dib(dib, ask.usage, self.emf),
            Samples::Dib(None) => Err(Unreadable),
            Samples::Strip(payload) if ask.usage == 0 => read_strip(payload, self.emf),
            Samples::Strip(_) => Err(Unreadable),
        };
        let Ok(source) = source else {
            self.unsupported(kind, Some(area));
            return None;
        };
        let mut notes = Notes::default();
        let source = match cut(source.width, source.height, ask.src, ask.src_size) {
            Cut::Empty => {
                self.empty();
                return None;
            }
            Cut::Unsupported => {
                self.unsupported(kind, Some(area));
                return None;
            }
            Cut::Inside(crop) => {
                // Record 123 with ySrc > 0: no key tells (MDI-FORMAT §3.3).
                notes.source = kind == COMPRESSED && crop.y > 0;
                source.cropped(crop)
            }
            Cut::Whole(crop) => {
                notes.source = true;
                source.cropped(crop)
            }
        };
        Some(Ready {
            source,
            place,
            area,
            notes,
        })
    }

    /// Where a destination of `dest`, `size` (logical) lies: the unit square's matrix to device
    /// pixels and the box of its four corners. `None` when the record is counted already: a size
    /// under 0 or a corner that fails the number check is unsupported with no box (spec 0001 §3d),
    /// a size of 0 or a flat map or matrix draws nothing.
    fn placed(&mut self, kind: u32, dest: Point, size: Size) -> Option<([f32; 6], [i64; 4])> {
        if size.cx < 0 || size.cy < 0 {
            self.unsupported(kind, None);
            return None;
        }
        if size.cx == 0 || size.cy == 0 || self.mapper().flat() {
            self.empty();
            return None;
        }
        let (x, y) = (f64::from(dest.x), f64::from(dest.y));
        let (x1, y1) = (x + f64::from(size.cx), y + f64::from(size.cy));
        let mapper = self.mapper();
        let corners = [(x, y), (x1, y), (x, y1), (x1, y1)].map(|p| mapper.point(p));
        let [Some(o), Some(a), Some(b), Some(d)] = corners else {
            self.unsupported(kind, None);
            return None;
        };
        let xs = [o.0, a.0, b.0, d.0];
        let ys = [o.1, a.1, b.1, d.1];
        let low = |v: [f64; 4]| v.iter().copied().fold(f64::INFINITY, f64::min).floor() as i64;
        let high = |v: [f64; 4]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil() as i64;
        let area = [low(xs), low(ys), high(xs), high(ys)];
        // The corners are checked device values: their differences are finite, and each entry
        // is checked as krilla gets it (spec 0001 §3d).
        let entries = [a.0 - o.0, a.1 - o.1, b.0 - o.0, b.1 - o.1, o.0, o.1].map(number);
        let [Some(pa), Some(pb), Some(pc), Some(pd), Some(pe), Some(pf)] = entries else {
            self.unsupported(kind, None);
            return None;
        };
        let place = [pa, pb, pc, pd, pe, pf].map(coord);
        let [m0, m1, m2, m3, ..] = place.map(f64::from);
        if m0 * m3 - m1 * m2 == 0.0 {
            self.empty();
            return None;
        }
        Some((place, area))
    }
}

/// Records held back by the builder (spec 0001 §3a: the pair, the SRCINVERT trio).
#[derive(Debug, Clone)]
pub(super) struct Held {
    /// The page's record count when the last of them was taken: the record that held it.
    record: u64,
    /// What is held, and what would complete it.
    waits: Waits,
}

impl Held {
    /// The page's record count when it was taken.
    pub(super) fn record(&self) -> u64 {
        self.record
    }
}

/// What is held, by what it waits for.
#[derive(Debug, Clone)]
enum Waits {
    /// A SRCPAINT, the pair's first half: its SRCAND.
    Srcand(Half),
    /// A SRCINVERT, the trio's first: the polygon.
    Polygon(Half),
    /// A SRCINVERT and the polygon: the second SRCINVERT.
    Srcinvert(Half, Box<Polygon>),
}

/// A picture record held.
#[derive(Debug, Clone)]
struct Half {
    /// Its record type.
    kind: u32,
    /// Its picture, read and placed.
    ready: Ready,
    /// The clip state when it came.
    clip: ClipState,
    /// The hash of its samples' bytes (SRCINVERT; 0 for a SRCPAINT).
    hash: u64,
}

impl Half {
    /// Whether `ready`, whose samples hash to `hash`, is the same picture on the same place: the trio's
    /// last SRCINVERT. The spans differ (two records); everything else is equal.
    fn same(&self, ready: &Ready, hash: u64) -> bool {
        let (a, b) = (&self.ready.source, &ready.source);
        let samples = match (&a.bits, &b.bits) {
            (
                Bits::Dib {
                    stride: sa,
                    pixels: pa,
                    ..
                },
                Bits::Dib {
                    stride: sb,
                    pixels: pb,
                    ..
                },
            ) => sa == sb && pa == pb,
            (Bits::Strip { .. }, Bits::Strip { .. }) => true,
            _ => false,
        };
        samples
            && self.hash == hash
            && (a.width, a.height, a.top_down, a.crop) == (b.width, b.height, b.top_down, b.crop)
            && self.ready.place == ready.place
            && self.ready.area == ready.area
    }
}

/// The trio's polygon, held.
#[derive(Debug, Clone)]
struct Polygon {
    /// Closed, in device pixels.
    path: Path,
    /// The fill mode in force.
    rule: Rule,
    /// Its points' box.
    area: Option<[i64; 4]>,
    /// The clip state when it came.
    clip: ClipState,
}

/// A 64-bit hash of a record's samples (the DIB's bits, or the strip), to tell two pictures apart:
/// bounded by the record's bytes.
fn sample_hash(bits: &Samples<'_>) -> u64 {
    let bytes = match bits {
        Samples::Dib(Some(dib)) => dib.bits(),
        Samples::Dib(None) => &[],
        Samples::Strip(payload) => payload,
    };
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// A picture read and placed, not yet in the list.
#[derive(Debug, Clone)]
struct Ready {
    source: Source,
    /// The unit square to device pixels.
    place: [f32; 6],
    /// The destination's box in device pixels.
    area: [i64; 4],
    notes: Notes,
}

/// Whether every pixel of `source`'s crop is black or white, read from the DIB's `bits`: `None`
/// when a row is not there. The walk is bounded by the record's bytes (the bits are inside it), so
/// it needs no charge of its own.
fn only_black_and_white(source: &Source, bits: &[u8]) -> Option<bool> {
    let mut row = Vec::new();
    for i in 0..source.crop.h {
        source.rgb_row_in(bits, i, &mut row)?;
        let (samples, _) = row.as_chunks::<3>();
        if !samples
            .iter()
            .all(|c| *c == [0, 0, 0] || *c == [255, 255, 255])
        {
            return Some(false);
        }
    }
    Some(true)
}

/// Whether a picture of 8 bits or more is drawn smaller than its source on an axis (`scaled`).
fn shrinks(source: &Source, place: [f32; 6]) -> bool {
    let [a, b, c, d, ..] = place.map(f64::from);
    source.bits_a_pixel() >= 8
        && (a.hypot(b) < f64::from(source.crop.w) || c.hypot(d) < f64::from(source.crop.h))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::super::tests::check_counts;
    use super::super::{Sheet, draw_page};
    use super::*;
    use crate::draw::list::{Page, Unkeyed};
    use crate::draw::picture::{Bits, Crop, Pixels};
    use crate::emf::{Reader, Turn};
    use crate::enc::emf as enc;

    fn page(rs: &[Vec<u8>]) -> Page {
        page_and_emf(rs).0
    }

    /// The page of `rs`, every record in one count, and the EMF its pictures' spans are in.
    fn page_and_emf(rs: &[Vec<u8>]) -> (Page, Vec<u8>) {
        let e = enc::emf_of(rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let sheet = Sheet {
            pixels: [2480, 3508],
            width_pt: 595.2,
            height_pt: 841.92,
        };
        let page = draw_page(&mut records, Turn::None, sheet).unwrap();
        check_counts(&page);
        (page, e)
    }

    fn only(page: &Page) -> &Picture {
        assert_eq!(page.facts.drawn, 1, "{:?}", page.facts);
        page.drawings[0].picture.as_deref().unwrap()
    }

    /// STRETCHDIBITS of `b`, its source `src` of `size`, to 8 x 8 at (100, 200).
    fn stretch(b: &enc::Bmp, src: [u32; 2], size: [u32; 2]) -> Vec<u8> {
        let mut r = enc::stretch_dibits_fixed(SRCCOPY);
        for (i, v) in src.into_iter().chain(size).enumerate() {
            enc::put32(&mut r, 32 + 4 * i, v);
        }
        enc::attach(r, 80, 48, b)
    }

    /// A strip header of `w` x `h` and `comps` components (the bands are the writer's).
    fn strip(w: u32, h: u32, comps: u16) -> Vec<u8> {
        let mut s = vec![0u8; 86];
        enc::put32(&mut s, 60, h);
        enc::put32(&mut s, 64, w);
        enc::put16(&mut s, 80, comps);
        s
    }

    #[test]
    fn a_srccopy_stretchdibits_is_an_image_on_its_destination() {
        let page = page(&[stretch(&enc::bmp(4, 4, 24), [0, 0], [4, 4])]);
        let p = only(&page);
        assert_eq!(p.how, How::Image);
        assert_eq!(p.place, [8.0, 0.0, 0.0, 8.0, 100.0, 200.0]);
        assert_eq!(p.area, [100, 200, 108, 208]);
        assert!(matches!(
            p.source.bits,
            Bits::Dib {
                pixels: Pixels::Bgr24,
                stride: 12,
                ..
            }
        ));
        assert!(page.facts.unkeyed.is_empty());
        assert!(page.drawings[0].shapes.is_empty());
    }

    #[test]
    fn a_bitblt_with_a_dib_is_its_own_size_and_a_stretchblt_through_the_world_transform() {
        let page = page(&[
            enc::blt(76, SRCCOPY, Some(&enc::bmp(8, 8, 32))),
            enc::set_world([2.0, 0.0, 0.0, 3.0, 1.0, 1.0]),
            enc::blt(77, SRCCOPY, Some(&enc::bmp(4, 4, 8))),
        ]);
        assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
        let first = page.drawings[0].picture.as_deref().unwrap();
        assert_eq!(first.place, [8.0, 0.0, 0.0, 8.0, 100.0, 200.0]);
        let second = page.drawings[1].picture.as_deref().unwrap();
        assert_eq!(second.place, [16.0, 0.0, 0.0, 24.0, 201.0, 601.0]);
        assert_eq!(second.area, [201, 601, 217, 625]);
    }

    #[test]
    fn a_picture_of_8_bits_or_more_shrunk_is_scaled_and_1_bit_is_not() {
        let page = page(&[
            stretch(&enc::bmp(16, 16, 8), [0, 0], [16, 16]),
            stretch(&enc::bmp(16, 16, 1), [0, 0], [16, 16]),
        ]);
        assert_eq!(page.facts.drawn, 2);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Scaled), 1);
        assert_eq!(page.facts.unkeyed[0].area, Some([100, 200, 108, 208]));
    }

    #[test]
    fn a_source_inside_is_cropped_and_one_past_the_dib_whole_or_unsupported() {
        let page = page(&[
            stretch(&enc::bmp(4, 6, 24), [1, 2], [3, 4]),
            // The 5 STRETCHDIBITS: xSrc 0, ySrc past, the DIB's own size.
            stretch(&enc::bmp(4, 6, 24), [0, 5], [4, 6]),
            stretch(&enc::bmp(4, 6, 24), [1, 5], [4, 6]),
        ]);
        assert_eq!(page.facts.drawn, 2);
        let crop = |i: usize| page.drawings[i].picture.as_deref().unwrap().source.crop;
        assert_eq!(
            crop(0),
            Crop {
                x: 1,
                y: 2,
                w: 3,
                h: 4
            }
        );
        assert_eq!(
            crop(1),
            Crop {
                x: 0,
                y: 0,
                w: 4,
                h: 6
            }
        );
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Source), 1);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported[0].area, Some([100, 200, 108, 208]));
    }

    #[test]
    fn sizes_under_0_are_unsupported_without_a_box_and_0_draws_nothing() {
        let b = enc::bmp(4, 4, 24);
        let page = page(&[
            enc::with32(stretch(&b, [0, 0], [4, 4]), 72, (-8i32) as u32),
            enc::with32(stretch(&b, [0, 0], [4, 4]), 76, 0),
            stretch(&b, [0, 0], [0, 4]),
            stretch(&b, [u32::MAX, 0], [4, 4]),
        ]);
        assert_eq!(page.facts.empty, 2);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        // The negative destination has no box; the negative source has its destination's.
        assert_eq!(page.facts.unsupported[0].area, Some([100, 200, 108, 208]));
        assert_eq!(page.facts.drawn, 0);
    }

    #[test]
    fn a_dib_the_reader_refuses_and_a_turned_source_are_unsupported_with_their_box() {
        let mut turned = enc::blt(77, SRCCOPY, Some(&enc::bmp(4, 4, 24)));
        turned[52..56].copy_from_slice(&2.0f32.to_le_bytes());
        let page = page(&[stretch(&enc::bmp(4, 4, 16), [0, 0], [4, 4]), turned]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported_count(STRETCHBLT), 1);
        assert!(page.facts.unsupported.iter().all(|e| e.area.is_some()));
        assert_eq!(page.facts.drawn, 0);
    }

    #[test]
    fn record_123_reads_its_size_from_the_strip_and_its_place_from_the_embedded_record() {
        let page = page(&[
            enc::compressed(81, 48, &strip(4, 4, 3)),
            enc::compressed(77, 48, &strip(4, 4, 3)),
            // One component, and a strip shorter than its header.
            enc::compressed(81, 48, &strip(4, 4, 1)),
            enc::compressed(81, 48, &strip(4, 4, 3)[..85]),
            // A size past the cap.
            enc::compressed(81, 48, &strip(20_001, 4, 3)),
        ]);
        assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
        let p = only_at(&page, 0);
        assert_eq!((p.source.width, p.source.height), (4, 4));
        assert!(matches!(p.source.bits, Bits::Strip { span } if span.len == 86));
        assert!(!p.source.top_down);
        assert_eq!(page.facts.unsupported_count(COMPRESSED), 3);
        assert!(page.facts.unkeyed.is_empty());
    }

    fn only_at(page: &Page, i: usize) -> &Picture {
        page.drawings[i].picture.as_deref().unwrap()
    }

    #[test]
    fn record_123_with_ysrc_over_0_counts_from_the_bottom_and_is_reported_source() {
        // Source (0, 2) of 4 x 4 in a strip of 4 x 8: rows 2 to 5 from the bottom, 2 to 5 from the
        // top in the decoded image.
        let mut r = enc::compressed(81, 48, &strip(4, 8, 3));
        enc::put32(&mut r, 32 + 36, 2);
        let page = page(&[r]);
        let p = only(&page);
        assert_eq!(p.source.crop.y, 2);
        assert_eq!(p.source.top_row(), Some(2));
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Source), 1);
    }

    #[test]
    fn other_raster_operations_and_depths_are_left_for_later() {
        const NOTSRCCOPY: u32 = 0x0033_0008;
        let page = page(&[
            masked(&enc::bmp(4, 4, 1), NOTSRCCOPY),
            masked(&enc::bmp(4, 4, 4), SRCAND),
            masked(&enc::bmp(4, 4, 24), SRCAND),
            masked(&enc::bmp(4, 4, 8), SRCPAINT),
            masked(&enc::bmp(4, 4, 8), PSDPXAX),
        ]);
        assert_eq!(
            page.facts.not_drawn_yet,
            vec![(STRETCHDIBITS, Later::Picture, 5)]
        );
        assert_eq!(page.facts.drawn, 0);
    }

    const BLACK_REF: u32 = 0x0000_0000;
    const WHITE_REF: u32 = 0x00FF_FFFF;
    const GREY_REF: u32 = 0x0080_8080;

    /// A DIB of `w` x `h` (`h` under 0: top-down) at 1 or 8 bpp whose table is `table` (COLORREF
    /// order, blue first in the file) and whose pixels are index 0 but the first pixel of the first
    /// stored row, which is index 1.
    fn marked(w: i32, h: i32, bpp: u16, table: &[u32]) -> enc::Bmp {
        let mut b = enc::bmp(w, h, bpp);
        for (i, &c) in table.iter().enumerate() {
            let [r, g, bl, _] = c.to_le_bytes();
            b.info[40 + 4 * i..44 + 4 * i].copy_from_slice(&[bl, g, r, 0]);
        }
        b.bits.fill(0);
        b.bits[0] = if bpp == 1 { 0x80 } else { 1 };
        b
    }

    /// STRETCHDIBITS of all of `b` with `rop`, to 8 x 8 at (100, 200).
    fn masked(b: &enc::Bmp, rop: u32) -> Vec<u8> {
        let w = enc::get32(&b.info, 4);
        let h = (enc::get32(&b.info, 8) as i32).unsigned_abs();
        enc::with32(stretch(b, [0, 0], [w, h]), 68, rop)
    }

    /// The RGB samples of output row `i` of `p`.
    fn row(p: &Picture, emf: &[u8], i: u32) -> Vec<u8> {
        let mut out = Vec::new();
        p.source.rgb_row(emf, i, &mut out).unwrap();
        out
    }

    #[test]
    fn each_stencil_kind_top_down_and_bottom_up_at_widths_1_7_8_and_9() {
        let black = Rgb { r: 0, g: 0, b: 0 };
        let red = Rgb { r: 255, g: 0, b: 0 };
        let solid_red = enc::create_brush(1, 0, 0x0000_00FF, 0);
        let kinds = [(SRCAND, 1, black), (SRCAND, 8, black), (PSDPXAX, 1, red)];
        for (rop, bpp, paint) in kinds {
            for w in [1, 7, 8, 9] {
                for h in [3, -3] {
                    let b = marked(w, h, bpp, &[BLACK_REF, WHITE_REF]);
                    let (page, emf) =
                        page_and_emf(&[solid_red.clone(), enc::word(37, 1), masked(&b, rop)]);
                    let p = only(&page);
                    let at = format!("{rop:#x} {bpp} bpp, {w} x {h}");
                    assert_eq!(p.how, How::Stencil { on: black, paint }, "{at}");
                    assert_eq!((p.source.crop.w, p.source.crop.h), (w as u32, 3), "{at}");
                    assert_eq!(p.source.top_down, h < 0, "{at}");
                    // The marked pixel is the first stored row's: the top when top-down, the
                    // bottom when bottom-up.
                    let marked_row = if h < 0 { 0 } else { 2 };
                    for i in 0..3 {
                        let first = &row(p, &emf, i)[..3];
                        let white = i == marked_row;
                        assert_eq!(first == [255, 255, 255], white, "{at} row {i}");
                    }
                    assert!(page.facts.unsupported.is_empty(), "{at}");
                    let srcand = u64::from(bpp == 8);
                    assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), srcand, "{at}");
                }
            }
        }
    }

    #[test]
    fn srcand_of_8_bits_and_other_colours_is_multiply_and_reported_srcand() {
        let b = marked(4, 4, 8, &[WHITE_REF, GREY_REF]);
        let page = page(&[masked(&b, SRCAND)]);
        assert_eq!(only(&page).how, How::Multiply);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), 1);
        assert_eq!(page.facts.unkeyed[0].area, Some([100, 200, 108, 208]));
        // Only the colours used count: grey in the table, never in the pixels.
        let mut b = marked(4, 4, 8, &[BLACK_REF, WHITE_REF, GREY_REF]);
        b.info[32..36].copy_from_slice(&3u32.to_le_bytes());
        let page = super::tests::page(&[masked(&b, SRCAND)]);
        assert!(matches!(only(&page).how, How::Stencil { .. }));
    }

    #[test]
    fn a_mask_shrunk_is_not_scaled_and_multiply_is() {
        let grey = marked(16, 16, 8, &[WHITE_REF, GREY_REF]);
        let page = page(&[
            masked(&marked(16, 16, 8, &[BLACK_REF, WHITE_REF]), SRCAND),
            masked(&grey, SRCAND),
        ]);
        assert_eq!(page.facts.drawn, 2);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Scaled), 1);
        assert_eq!(
            page.drawings[1].picture.as_deref().unwrap().how,
            How::Multiply
        );
    }

    /// The pair's halves: SRCPAINT of a 1 bpp DIB of `w` x `w`, SRCAND of an 8 bpp one of another
    /// colour, both on 8 x 8 at (100, 200).
    fn paint(w: i32) -> Vec<u8> {
        masked(&marked(w, w, 1, &[BLACK_REF, WHITE_REF]), SRCPAINT)
    }

    fn and(w: i32) -> Vec<u8> {
        masked(&marked(w, w, 8, &[WHITE_REF, GREY_REF]), SRCAND)
    }

    const WHITE_ON_WHITE: How = How::Stencil {
        on: WHITE,
        paint: WHITE,
    };

    #[test]
    fn the_pair_is_a_white_mask_then_multiply_and_not_reported() {
        // The mask and the picture may differ in size; the device box is what pairs them.
        for (paint_side, and_side) in [(4, 4), (9, 8)] {
            let page = page(&[paint(paint_side), and(and_side)]);
            assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
            let first = only_at(&page, 0);
            assert_eq!(first.how, WHITE_ON_WHITE);
            assert_eq!(first.source.crop.w, paint_side as u32);
            assert_eq!(only_at(&page, 1).how, How::Multiply);
            assert_eq!(page.drawings[0].record, STRETCHDIBITS);
            assert!(page.facts.unkeyed.is_empty());
            assert!(page.facts.unsupported.is_empty());
        }
    }

    #[test]
    fn a_pair_on_two_boxes_is_no_pair() {
        let other_box = enc::with32(and(4), 72, 16);
        let page = page(&[paint(4), other_box]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported[0].area, Some([100, 200, 108, 208]));
        assert_eq!(only(&page).how, How::Multiply);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), 1);
    }

    #[test]
    fn state_records_may_stand_between_the_halves_and_the_mask_keeps_its_clip() {
        let page = page(&[
            paint(4),
            enc::word(24, 0x0000_00FF),
            enc::boxed(30, [0, 0, 104, 204]),
            and(4),
        ]);
        assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
        assert_eq!(only_at(&page, 0).how, WHITE_ON_WHITE);
        assert_eq!(only_at(&page, 1).how, How::Multiply);
        // The mask under the page's clip, the picture under the narrowed one.
        assert_ne!(page.drawings[0].clip, page.drawings[1].clip);
        assert_eq!(page.clips[page.drawings[0].clip].rect, None);
        assert!(page.clips[page.drawings[1].clip].rect.is_some());
    }

    #[test]
    fn a_drawing_record_between_breaks_the_pair_and_a_srcpaint_alone_is_unsupported() {
        let page = page(&[paint(4), enc::pair(54, 3, 3), and(4)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported[0].area, Some([100, 200, 108, 208]));
        assert_eq!(page.facts.drawn, 2);
        assert_eq!(page.drawings[0].record, 54);
        assert_eq!(only_at(&page, 1).how, How::Multiply);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), 1);
        // Another picture breaks it too, a second SRCPAINT among them.
        let page = super::tests::page(&[paint(4), paint(4), masked(&enc::bmp(4, 4, 1), SRCAND)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.drawn, 1);
        // A SRCAND of 1 bpp is no second half.
        let one = masked(&marked(4, 4, 1, &[BLACK_REF, WHITE_REF]), SRCAND);
        let page = super::tests::page(&[paint(4), one]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(
            only(&page).how,
            How::Stencil {
                on: BLACK,
                paint: BLACK
            }
        );
    }

    #[test]
    fn a_srcpaint_last_in_the_page_is_released_at_the_end() {
        let page = page(&[enc::word(24, 0), paint(4)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported[0].area, Some([100, 200, 108, 208]));
        assert_eq!(page.facts.drawn, 0);
    }

    #[test]
    fn psdpxax_paints_a_solid_brush_and_not_another() {
        let b = marked(4, 4, 1, &[BLACK_REF, WHITE_REF]);
        let page = page(&[
            // The null brush, a hatched one, a pattern one.
            enc::create_brush(1, 1, 0, 0),
            enc::word(37, 1),
            masked(&b, PSDPXAX),
            enc::create_brush(2, 2, 0, 0),
            enc::word(37, 2),
            masked(&b, PSDPXAX),
            enc::mono_brush(3, &enc::bmp(8, 8, 1)),
            enc::word(37, 3),
            masked(&b, PSDPXAX),
        ]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert!(page.facts.unsupported.iter().all(|e| e.area.is_some()));
        assert_eq!(
            page.facts.not_drawn_yet,
            vec![(STRETCHDIBITS, Later::Pattern, 1)]
        );
        // The stock brush (white) paints white.
        let page = super::tests::page(&[masked(&b, PSDPXAX)]);
        let white = Rgb {
            r: 255,
            g: 255,
            b: 255,
        };
        assert!(matches!(only(&page).how, How::Stencil { paint, .. } if paint == white));
    }

    /// ALPHABLEND of `b` with BLENDFUNCTION `blend`, 4 x 4 source to 8 x 8 at (100, 200).
    fn alpha_blend(blend: u32, b: &enc::Bmp) -> Vec<u8> {
        enc::blt(114, blend, Some(b))
    }

    #[test]
    fn alphablend_of_32_bits_with_source_alpha_is_drawn_with_its_alpha() {
        assert_eq!(SOURCE_ALPHA, enc::ALPHA);
        let page = page(&[
            alpha_blend(enc::ALPHA, &enc::bmp(4, 4, 32)),
            alpha_blend(enc::ALPHA, &enc::bmp(4, -4, 32)),
        ]);
        assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
        for (i, top_down) in [false, true].into_iter().enumerate() {
            let p = only_at(&page, i);
            assert_eq!(p.how, How::Alpha);
            assert_eq!(p.area, [100, 200, 108, 208]);
            assert_eq!(p.source.top_down, top_down);
            assert!(matches!(
                p.source.bits,
                Bits::Dib {
                    pixels: Pixels::Bgrx32,
                    ..
                }
            ));
        }
        assert!(page.facts.unkeyed.is_empty());
        assert!(page.facts.not_drawn_yet.is_empty());
    }

    #[test]
    fn alphablend_of_another_blendfunction_depth_or_a_turned_source_is_unsupported_with_its_box() {
        let byte = |i: usize, v: u8| {
            let mut f = enc::ALPHA.to_le_bytes();
            f[i] = v;
            u32::from_le_bytes(f)
        };
        let mut records: Vec<Vec<u8>> = [byte(0, 1), byte(1, 1), byte(2, 128), byte(3, 0)]
            .into_iter()
            .map(|blend| alpha_blend(blend, &enc::bmp(4, 4, 32)))
            .collect();
        // A BLENDFUNCTION equal to a raster operation is still no raster operation.
        records.push(alpha_blend(SRCCOPY, &enc::bmp(4, 4, 32)));
        records.push(alpha_blend(enc::ALPHA, &enc::bmp(4, 4, 24)));
        let mut turned = alpha_blend(enc::ALPHA, &enc::bmp(4, 4, 32));
        turned[52..56].copy_from_slice(&2.0f32.to_le_bytes());
        records.push(turned);
        let page = page(&records);
        assert_eq!(page.facts.unsupported_count(ALPHABLEND), 7);
        assert!(
            page.facts
                .unsupported
                .iter()
                .all(|e| e.area == Some([100, 200, 108, 208]))
        );
        assert_eq!(page.facts.drawn, 0);
    }

    #[test]
    fn alphablend_breaks_a_held_pair() {
        let page = page(&[
            paint(4),
            alpha_blend(enc::ALPHA, &enc::bmp(4, 4, 32)),
            and(4),
        ]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(only_at(&page, 0).how, How::Alpha);
    }

    // The SRCINVERT trio (spec 0001 §3a).

    /// SELECTOBJECT of the stock black brush, the stock null pen, and ROP2 9.
    fn under_mask() -> [Vec<u8>; 3] {
        [
            enc::word(37, 0x8000_0004),
            enc::word(37, 0x8000_0008),
            enc::word(20, 9),
        ]
    }

    /// SRCINVERT of a 24 bpp picture, 4 x 4 to 8 x 8 at (100, 200).
    fn invert() -> Vec<u8> {
        masked(&enc::bmp(4, 4, 24), SRCINVERT)
    }

    /// The polygon over the picture's box.
    fn polygon() -> Vec<u8> {
        enc::poly16(86, &[(100, 200), (108, 200), (104, 208)])
    }

    const PICTURE_BOX: Option<[i64; 4]> = Some([100, 200, 108, 208]);

    /// The page of `rs` after [`under_mask`].
    fn masked_page(rs: &[Vec<u8>]) -> Page {
        let mut all = under_mask().to_vec();
        all.extend_from_slice(rs);
        page(&all)
    }

    fn assert_trio(page: &Page) {
        assert_eq!(page.facts.drawn, 3, "{:?}", page.facts);
        assert_eq!(page.drawings.len(), 1);
        assert_eq!(page.drawings[0].record, STRETCHDIBITS);
        assert!(page.drawings[0].shapes.is_empty());
        let p = page.drawings[0].picture.as_deref().unwrap();
        let How::Invert { polygon, rule } = &p.how else {
            panic!("{:?}", p.how);
        };
        assert_eq!(*rule, Rule::EvenOdd);
        assert_eq!(polygon.bounds(), PICTURE_BOX);
        assert_eq!(p.area, [100, 200, 108, 208]);
        assert!(page.facts.unsupported.is_empty(), "{:?}", page.facts);
    }

    #[test]
    fn the_trio_is_the_picture_clipped_to_the_polygon_as_one_drawing() {
        let page = masked_page(&[invert(), polygon(), invert()]);
        assert_trio(&page);
        assert!(page.facts.unkeyed.is_empty());
        assert!(page.facts.not_drawn_yet.is_empty());
        // Charged: its matrix and image, the polygon's 6 numbers and its run, beside the page's 6.
        assert_eq!((page.numbers, page.runs), (6 + 6 + 6, 2));
    }

    #[test]
    fn state_records_may_stand_between_the_three() {
        let colour = || enc::word(24, 0x0000_00FF);
        let page = masked_page(&[invert(), colour(), polygon(), colour(), invert()]);
        assert_trio(&page);
        // Setting ROP2 13 again before the last SRCINVERT is a state record too.
        let page = masked_page(&[invert(), polygon(), enc::word(20, 13), invert()]);
        assert_trio(&page);
    }

    #[test]
    fn a_drawing_record_between_breaks_the_trio_each_held_record_unsupported_with_its_box() {
        let line = || enc::pair(54, 3, 3);
        // Between the first and the polygon: the line (under ROP2 13, the null pen: it draws
        // nothing), the polygon has no first; the last SRCINVERT is held as a first, then
        // released at the end.
        let page = masked_page(&[
            enc::word(20, 13),
            invert(),
            line(),
            enc::word(20, 9),
            polygon(),
            invert(),
        ]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert!(page.facts.unsupported.iter().all(|e| e.area.is_some()));
        assert_eq!((page.facts.drawn, page.facts.empty), (0, 1));
        // Between the polygon and the last SRCINVERT.
        let page = masked_page(&[invert(), polygon(), enc::word(20, 13), line(), invert()]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert_eq!((page.facts.drawn, page.facts.empty), (0, 1));
        let boxes: Vec<_> = page.facts.unsupported.iter().map(|e| e.area).collect();
        assert!(boxes.iter().all(|a| *a == PICTURE_BOX), "{boxes:?}");
    }

    #[test]
    fn held_records_last_in_the_page_are_released_at_the_end() {
        let page = masked_page(&[invert(), polygon()]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert_eq!(page.facts.drawn, 0);
        let page = masked_page(&[invert()]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported[0].area, PICTURE_BOX);
    }

    #[test]
    fn another_picture_box_or_clip_breaks_the_trio() {
        // Another box (cxDest 16): the two held are unsupported, the third held and released.
        let moved = enc::with32(invert(), 72, 16);
        let page = masked_page(&[invert(), polygon(), moved]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert_eq!(page.facts.drawn, 0);
        // Other bits, the same shape.
        let mut b = enc::bmp(4, 4, 24);
        b.bits[0] ^= 1;
        let page = masked_page(&[invert(), polygon(), masked(&b, SRCINVERT)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.drawn, 0);
        // Another depth.
        let page = masked_page(&[invert(), polygon(), masked(&enc::bmp(4, 4, 32), SRCINVERT)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        // A clip narrowed between them (INTERSECTCLIPRECT), either side of the polygon.
        let clip = || enc::boxed(30, [0, 0, 104, 204]);
        for rs in [
            [invert(), clip(), polygon(), invert()],
            [invert(), polygon(), clip(), invert()],
        ] {
            let page = masked_page(&rs);
            assert_eq!(
                page.facts.unsupported_count(STRETCHDIBITS),
                2,
                "{:?}",
                page.facts
            );
            assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
            assert_eq!(page.facts.drawn, 0);
        }
    }

    #[test]
    fn a_polygon_not_black_or_with_a_pen_is_unsupported_and_breaks_the_trio() {
        let grey = enc::word(37, 0x8000_0003);
        let black_pen = enc::word(37, 0x8000_0007);
        for change in [grey, black_pen] {
            let page = masked_page(&[invert(), change, polygon(), invert()]);
            assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
            assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
            assert!(page.facts.unsupported.iter().all(|e| e.area.is_some()));
            assert_eq!(page.facts.drawn, 0);
        }
    }

    #[test]
    fn the_trio_and_a_held_srcpaint_break_each_other() {
        // A SRCPAINT held: the SRCINVERT releases it, the trio is drawn.
        let page = masked_page(&[paint(4), invert(), polygon(), invert()]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.drawn, 3);
        assert!(matches!(only_at(&page, 0).how, How::Invert { .. }));
        // A first SRCINVERT held: the pair after it is drawn, the SRCINVERT unsupported.
        let page = masked_page(&[invert(), paint(4), and(4)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.drawn, 2);
        assert_eq!(only_at(&page, 0).how, WHITE_ON_WHITE);
        // The trio's first two held: an 8 bpp SRCAND is no last SRCINVERT.
        let page = masked_page(&[invert(), polygon(), and(4)]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert_eq!(only(&page).how, How::Multiply);
    }

    #[test]
    fn hostile_trios_are_counted_never_drawn_on_a_guess() {
        // A polygon past the point bound (32767 x 100): unsupported with no box, the first
        // released; the last SRCINVERT (100 x 8 px at 100 x (100, 200)) is held and released.
        let far = enc::poly16(86, &[(1, 2), (32_767, 2), (1, 32_767)]);
        let world = enc::set_world([100.0, 0.0, 0.0, 100.0, 0.0, 0.0]);
        let page = masked_page(&[invert(), world, far, invert()]);
        assert_eq!(page.facts.drawn, 0, "{:?}", page.facts);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert!(page.facts.unsupported.iter().any(|e| e.area.is_none()));
        // A polygon of one point draws nothing: the first released, the last held and released.
        let dot = enc::poly16(86, &[(100, 200)]);
        let page = masked_page(&[invert(), dot, invert()]);
        assert_eq!(page.facts.empty, 1);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        // A picture past the page: the three are outside it together.
        let outside = |r: Vec<u8>| enc::with32(enc::with32(r, 24, 30_000), 28, 30_000);
        let far_polygon = enc::poly16(86, &[(30_000, 30_000), (30_008, 30_000), (30_004, 30_008)]);
        let page = masked_page(&[outside(invert()), far_polygon, outside(invert())]);
        assert_eq!(page.facts.outside_page, 3, "{:?}", page.facts);
        assert!(page.facts.unsupported.is_empty());
        // A SRCINVERT with a size under 0 is unsupported (with no box) and breaks a held trio.
        let negative = enc::with32(invert(), 72, (-8i32).cast_unsigned());
        let page = masked_page(&[invert(), polygon(), negative]);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert_eq!(page.facts.drawn, 0);
    }

    /// Records between held halves that draw nothing at once: a state record counted
    /// unsupported (SETPOLYFILLMODE 3), and a bracket's path records.
    fn no_drawing() -> [Vec<Vec<u8>>; 2] {
        [
            vec![enc::word(19, 3)],
            vec![
                enc::bare(59),
                enc::pair(27, 0, 0),
                enc::pair(54, 10, 10),
                enc::bare(60),
            ],
        ]
    }

    #[test]
    fn a_record_that_draws_nothing_at_once_keeps_the_pair_and_the_trio_held() {
        for between in no_drawing() {
            let mut rs = vec![paint(4)];
            rs.extend(between.iter().cloned());
            rs.push(and(4));
            let page = page(&rs);
            assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
            assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 0);
            assert_eq!(only_at(&page, 1).how, How::Multiply);
            for at in [1, 2] {
                let mut rs = vec![invert(), polygon(), invert()];
                rs.splice(at..at, between.iter().cloned());
                let page = masked_page(&rs);
                assert_eq!(page.facts.drawn, 3, "{:?}", page.facts);
                assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 0);
            }
        }
        // The bracket's FILLPATH draws: it breaks the pair.
        let filled = page(&[
            paint(4),
            enc::bare(59),
            enc::pair(27, 0, 0),
            enc::pair(54, 10, 10),
            enc::bare(60),
            enc::boxed(62, [0, 0, 10, 10]),
            and(4),
        ]);
        assert_eq!(filled.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(filled.facts.unkeyed_count(Unkeyed::Srcand), 1);
        // A record the walk does not read (ROUNDRECT, 44) may draw: it breaks the pair too.
        let unread = page(&[paint(4), enc::blank(44, 32), and(4)]);
        assert_eq!(unread.facts.unsupported_count(44), 1);
        assert_eq!(unread.facts.unsupported_count(STRETCHDIBITS), 1);
    }

    #[test]
    fn a_mask_is_charged_its_fill_colour_beside_its_matrix() {
        let page = page(&[masked(&marked(4, 4, 1, &[BLACK_REF, WHITE_REF]), SRCAND)]);
        assert!(matches!(only(&page).how, How::Stencil { .. }));
        // The page's 6, the matrix's 6 and the fill colour's 3 (spec 0001 §8: 20 bytes a number).
        assert_eq!((page.numbers, page.runs), (6 + 6 + 3, 1));
    }

    #[test]
    fn the_trio_keeps_the_notes_of_each_record_it_holds() {
        // PALETTEINDEX(0): black in its low bytes, but no key says it is (spec 0001 §3a, `color`).
        let brush = [enc::create_brush(5, 0, 0x0100_0000, 0), enc::word(37, 5)];
        let mut rs = brush.to_vec();
        rs.extend([invert(), polygon(), invert()]);
        let page = masked_page(&rs);
        assert_trio(&page);
        assert_eq!(
            page.facts.unkeyed_count(Unkeyed::Color),
            1,
            "{:?}",
            page.facts
        );
        // Only the first SRCINVERT's source lies past its DIB (`source`), the same whole DIB as
        // the last's: the trio reports it.
        let past = enc::with32(stretch(&enc::bmp(4, 4, 24), [0, 4], [4, 4]), 68, SRCINVERT);
        let page = masked_page(&[past, polygon(), invert()]);
        assert_eq!(page.facts.drawn, 3, "{:?}", page.facts);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Source), 1);
    }

    #[test]
    fn the_pair_keeps_the_notes_of_each_half() {
        // A SRCPAINT whose source lies past its DIB: its own drawing reports `source`.
        let b = marked(4, 4, 1, &[BLACK_REF, WHITE_REF]);
        let first = enc::with32(stretch(&b, [0, 4], [4, 4]), 68, SRCPAINT);
        let page = page(&[first, and(4)]);
        assert_eq!(page.facts.drawn, 2, "{:?}", page.facts);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Source), 1);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), 0);
    }

    // Pictures drawn in colour, held to §8's bytes as written (spec 0001 §8).

    /// 20 000 x 4 473 x 3 bytes is the most under 256 MiB of a side of 20 000; 4 474 rows pass it.
    const MOST_ROWS: i32 = 4_473;

    #[test]
    fn a_1_bpp_srccopy_is_held_to_its_bytes_as_written_in_colour() {
        let srccopy = |h| masked(&enc::bmp(20_000, h, 1), SRCCOPY);
        let at = page(&[srccopy(MOST_ROWS)]);
        assert_eq!(only(&at).how, How::Image);
        let past = page(&[srccopy(MOST_ROWS + 1)]);
        assert_eq!(past.facts.drawn, 0);
        assert_eq!(past.facts.unsupported_count(STRETCHDIBITS), 1);
        assert_eq!(past.facts.unsupported[0].area, PICTURE_BOX);
    }

    #[test]
    fn a_1_bpp_trio_is_held_to_its_bytes_as_written_in_colour() {
        let invert = |h| masked(&enc::bmp(20_000, h, 1), SRCINVERT);
        let page = masked_page(&[invert(MOST_ROWS), polygon(), invert(MOST_ROWS)]);
        assert_trio(&page);
        let page = masked_page(&[invert(MOST_ROWS + 1), polygon(), invert(MOST_ROWS + 1)]);
        assert_eq!(page.facts.drawn, 0);
        assert_eq!(page.facts.unsupported_count(STRETCHDIBITS), 2);
        assert_eq!(page.facts.unsupported_count(POLYGON16), 1);
        assert!(page.facts.unsupported.iter().all(|e| e.area == PICTURE_BOX));
    }

    #[test]
    fn a_1_bpp_mask_stays_at_a_bit_a_pixel() {
        let page = page(&[masked(&enc::bmp(20_000, 20_000, 1), SRCAND)]);
        assert!(matches!(only(&page).how, How::Stencil { .. }));
    }

    #[test]
    fn a_text_between_the_pair_breaks_it_and_a_srcpaint_alone_is_unsupported() {
        // A text is a drawing record, drawn or not (a zero-unit one draws nothing).
        for text in [
            enc::small_text_wide(&[0x41], true),
            enc::text_out(&[0x41], None, 0),
            enc::small_text_wide(&[], false),
        ] {
            let page = page(&[paint(4), text, and(4)]);
            assert_eq!(
                page.facts.unsupported_count(STRETCHDIBITS),
                1,
                "{:?}",
                page.facts
            );
            assert_eq!(page.facts.unsupported[0].area, Some([100, 200, 108, 208]));
            // The text with characters is drawn too, in the stock font's substitute.
            let pictures: Vec<&Picture> = page
                .drawings
                .iter()
                .filter_map(|d| d.picture.as_deref())
                .collect();
            assert_eq!(pictures.len(), 1);
            assert_eq!(pictures[0].how, How::Multiply);
            assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), 1);
        }
    }

    #[test]
    fn a_text_in_a_bracket_between_the_pair_breaks_it_too() {
        let page = page(&[
            paint(4),
            enc::bare(59),
            enc::small_text_wide(&[0x41], true),
            enc::bare(60),
            and(4),
        ]);
        assert_eq!(
            page.facts.unsupported_count(STRETCHDIBITS),
            1,
            "{:?}",
            page.facts
        );
        assert_eq!(only(&page).how, How::Multiply);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Srcand), 1);
    }

    #[test]
    fn a_text_in_a_bracket_between_the_trio_breaks_it_too() {
        let bracketed = || {
            [
                enc::bare(59),
                enc::small_text_wide(&[0x41], true),
                enc::bare(60),
            ]
        };
        let mut records = vec![invert()];
        records.extend(bracketed());
        records.extend([polygon(), invert()]);
        let page = masked_page(&records);
        assert_eq!(
            page.facts.unsupported_count(STRETCHDIBITS),
            2,
            "{:?}",
            page.facts
        );
        assert_eq!(
            page.facts.unsupported_count(POLYGON16),
            1,
            "{:?}",
            page.facts
        );
        let mut records = vec![invert(), polygon()];
        records.extend(bracketed());
        records.push(invert());
        let page = masked_page(&records);
        assert_eq!(
            page.facts.unsupported_count(STRETCHDIBITS),
            2,
            "{:?}",
            page.facts
        );
        assert_eq!(
            page.facts.unsupported_count(POLYGON16),
            1,
            "{:?}",
            page.facts
        );
    }

    #[test]
    fn a_text_between_the_trio_breaks_it() {
        let text = || enc::small_text_wide(&[0x41], true);
        let page = masked_page(&[invert(), text(), polygon(), invert()]);
        assert_eq!(
            page.facts.unsupported_count(STRETCHDIBITS),
            2,
            "{:?}",
            page.facts
        );
        assert_eq!(
            page.facts.unsupported_count(POLYGON16),
            1,
            "{:?}",
            page.facts
        );
        let page = masked_page(&[invert(), polygon(), enc::word(20, 13), text(), invert()]);
        assert_eq!(
            page.facts.unsupported_count(STRETCHDIBITS),
            2,
            "{:?}",
            page.facts
        );
        assert_eq!(
            page.facts.unsupported_count(POLYGON16),
            1,
            "{:?}",
            page.facts
        );
    }
}

//! The marks of a page (tag 37686, MDI-FORMAT §13): read into a checked, typed list, in document
//! order. Nothing here draws, parses a note's RTF or decodes a picture's JPEG.
//!
//! A [`Reader`] holds what a file's pages share: the totals of spec 0001 §8 (inflated bytes, marks,
//! points). Marks and points are charged before the work they guard; inflated bytes by what each
//! tag gave once it is inflated, its header's size held to 7 MiB first. [`Reader::read_page`]
//! turns one page's tag into [`PageMarks`]:
//!
//! - [`PageMarks::Unread`]: the tag cannot be read at all (MDI-FORMAT §13.8, "for the whole tag"):
//!   the report's `count` is null and `unsupported` names the [`Fault`].
//! - [`PageMarks::Read`]: one [`Mark`] a node. A node with a form not seen is
//!   [`Mark::Unsupported`], with its fault; the others are still read. A fault in a mark never
//!   refuses the page (spec 0001 §7).
//!
//! The modules: `container` (§13.1: header, zlib, OLE2, `InkStream`), `xml` (§13.2), `payload`
//! (base64, the note's header, §13.6 and 13.7), `isf` (§13.3), `rtf` (the note's text, read on
//! demand from `Note.rtf`; spec 0001 §3c).
//!
//! ```no_run
//! # fn f(page: &mdi_convert::container::Page<'_>) {
//! use mdi_convert::marks::{Mark, PageMarks, Reader};
//!
//! let mut reader = Reader::new();
//! if let PageMarks::Read(marks) = reader.read_page(page) {
//!     for mark in &marks.list {
//!         if let Mark::Unsupported(u) = mark {
//!             println!("{}", u.fault.as_str());
//!         }
//!     }
//! }
//! # }
//! ```

pub(crate) mod area;
mod container;
mod isf;
pub mod jpeg;
pub mod layout;
mod payload;
pub mod rtf;
mod xml;

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

use std::fmt;

use crate::container::{Page, Tag};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Row "Tag 37686, packed; inflated": 7 MiB inflated (header field 2).
pub const MAX_INFLATED_BYTES: u64 = 7 * MIB;
/// Row "Over the file: inflated bytes of tag 37686": 1 GiB.
pub const MAX_FILE_INFLATED_BYTES: u64 = GIB;
/// Row "XML in it; one node's decoded base64": 7 MiB of one node's decoded base64.
pub const MAX_NODE_BYTES: u64 = 7 * MIB;
/// Row "Marks; points in all, per page": 100 000 marks.
pub const MAX_PAGE_MARKS: u64 = 100_000;
/// Row "Marks; points in all, per page": 1 000 000 points.
pub const MAX_PAGE_POINTS: u64 = 1_000_000;
/// Row "Over the file: ... marks": 1 000 000.
pub const MAX_FILE_MARKS: u64 = 1_000_000;
/// Row "Over the file: ... points": 10 000 000.
pub const MAX_FILE_POINTS: u64 = 10_000_000;
/// Row "Nodes' XML depth": 64.
pub const MAX_XML_DEPTH: usize = 64;
/// Row "Nodes' XML depth": past 64 inside a node, its end tags are still matched, on a stack of
/// names held to 4096 (64 KiB); past it the whole tag is `work`.
pub const MAX_XML_NAMES: usize = 4096;
/// MDI-FORMAT §13.8: a point over 2^24 page pixels from 0 in either direction is a fault.
pub const MAX_POINT_PIXELS: f64 = 16_777_216.0;

/// Why a tag or a node is not read: the report's name for it (spec 0001 §5, `unsupported`).
/// *(Claude's call: spec 0001 names `isf`, `coordinates` and `work`; the others are named here.)*
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fault {
    /// The whole tag: the container found it unreadable (twice, its type, outside the file, over
    /// 7 MiB packed, or past the file's sum of text and marks tags).
    Tag,
    /// The whole tag: its 20-byte header is not `2, size, 1, ffffffff, 0`.
    Header,
    /// The whole tag: the zlib stream is not one stream of exactly the header's size.
    Zlib,
    /// The whole tag: the compound file (MDI-FORMAT §15) or its one `InkStream`.
    Ole2,
    /// The whole tag: the `InkStream`'s prefix, length or tail.
    InkStream,
    /// The whole tag: the XML is not of the shape seen (lexer, root, `Content`); or one node: an
    /// element, attribute or text out of the node's shape.
    Xml,
    /// One node: its content is not `InkStroke`, `Text` or `Image`, or its `Guid` is not that kind's.
    Kind,
    /// One node: a number of `BoundingRect` or `HostedBoundingRect`.
    Box,
    /// One node: a `ScalarTransform` value, or a transform on an ink node.
    Transform,
    /// One node: the root's `EmusPerHostUnit` is not 914.4 (so every node has it).
    Units,
    /// One node: the content is not `base64:` and strict base64.
    Base64,
    /// One node: a text note's header (first u32 not 12, opacity over 255, under 12 bytes).
    Text,
    /// One node: its ISF stream (MDI-FORMAT §13.3, §13.8 "for one stroke").
    Isf,
    /// One node: a point over 2^24 page pixels from 0.
    Coordinates,
    /// One node: a COLORREF (a stroke's colour, a note's fill) whose high byte is not 0, a form not
    /// seen (the high byte selects a palette mode, so its low bytes are not red, green, blue).
    Colour,
    /// One picture: its JPEG does not decode, or is not of the shape the pre-scan reads
    /// ([`jpeg`]).
    Jpeg,
    /// The whole tag or one node: a cap of spec 0001 §8 is passed.
    Work,
}

impl Fault {
    /// The name in the report.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Fault::Tag => "tag",
            Fault::Header => "header",
            Fault::Zlib => "zlib",
            Fault::Ole2 => "ole2",
            Fault::InkStream => "ink-stream",
            Fault::Xml => "xml",
            Fault::Kind => "kind",
            Fault::Box => "box",
            Fault::Transform => "transform",
            Fault::Units => "units",
            Fault::Base64 => "base64",
            Fault::Text => "text",
            Fault::Isf => "isf",
            Fault::Coordinates => "coordinates",
            Fault::Colour => "colour",
            Fault::Jpeg => "jpeg",
            Fault::Work => "work",
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A tag that cannot be read at all: the fault and the rule met (never text of the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread {
    /// The report's name.
    pub fault: Fault,
    /// The rule met, in words.
    pub detail: &'static str,
}

/// The marks of one page.
#[derive(Debug, Clone, PartialEq)]
pub enum PageMarks {
    /// The page has no tag 37686 (the report's `marks` is null).
    Absent,
    /// The tag is there and cannot be read (`count` null).
    Unread(Unread),
    /// One mark a node, in document order.
    Read(Marks),
}

impl AsRef<[Mark]> for PageMarks {
    /// The marks to draw: the list of a read tag; none of an absent or unread one. So a page's
    /// marks go to the writer whole and come back for the report (`report::group::marks_report`).
    fn as_ref(&self) -> &[Mark] {
        match self {
            PageMarks::Read(m) => &m.list,
            PageMarks::Absent | PageMarks::Unread(_) => &[],
        }
    }
}

/// The nodes of a readable tag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marks {
    /// One mark a node, in document order, up to the page's cap of marks.
    pub list: Vec<Mark>,
    /// Nodes past a cap of the page (or the file) after the list: not read, each `work`.
    pub past_cap: u64,
}

impl Marks {
    /// The report's `count`: every node of `Content`.
    #[must_use]
    pub fn count(&self) -> u64 {
        (self.list.len() as u64).saturating_add(self.past_cap)
    }
}

/// A box of the XML, in units of 1/1000 inch: whole numbers below 2^31 in size, width and height
/// not negative (MDI-FORMAT §13.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width, at least 0.
    pub width: i32,
    /// Height, at least 0.
    pub height: i32,
}

impl Rect {
    /// The right edge, `x` + `width`, in an `i64` so it cannot overflow.
    #[must_use]
    pub fn right(&self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    /// The bottom edge, `y` + `height`, in an `i64` so it cannot overflow.
    #[must_use]
    pub fn bottom(&self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }
}

/// A node's `ScalarTransform`: x' = `sx` x + `dx`, y' = `sy` y + `dy` (Mat1, Mat3, Mat5, Mat6; the
/// others checked to be 0 and Mat9 1). Each finite, at most 10^6 in size; `sx`, `sy` above 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    /// Mat1.
    pub sx: f64,
    /// Mat3.
    pub dx: f64,
    /// Mat5.
    pub sy: f64,
    /// Mat6.
    pub dy: f64,
}

/// What a node holds, by its content element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `InkStroke`.
    Ink,
    /// `Text`.
    Text,
    /// `Image`.
    Picture,
}

/// The two kinds of stroke of MDI-FORMAT §13.3, each by all its attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Width 3, height 175, tip 1 (rectangle), flags 20, ROP 9 (§13.4).
    Highlighter,
    /// Width 15, height 15, no tip (ball), flags 20, ROP 13 (§13.5).
    Pen,
}

/// One ink stroke (MDI-FORMAT §13.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Highlighter or pen.
    pub tool: Tool,
    /// COLORREF: red in the low byte, high byte 0; 0 (black) where the block has none.
    pub colour: u32,
    /// Tip width, HIMETRIC (1/100 mm).
    pub width: u32,
    /// Tip height, HIMETRIC.
    pub height: u32,
    /// The points in page pixels, `[x, y]`: the packet values through the ISF transform, times
    /// dpi / 2540, in double precision; none further than 2^24 from 0. At least one.
    pub points: Vec<[f64; 2]>,
    /// The node's `BoundingRect` (not needed to draw).
    pub bounds: Rect,
}

/// One text note (MDI-FORMAT §13.6). The RTF is not parsed here.
#[derive(Clone, PartialEq)]
pub struct Note {
    /// `BoundingRect`: the fill's box.
    pub bounds: Rect,
    /// `HostedBoundingRect`: the box the text is laid out in, before the transform.
    pub hosted: Rect,
    /// The node's transform, if it has one.
    pub transform: Option<Scale>,
    /// The fill, a COLORREF: red in the low byte, high byte 0.
    pub fill: u32,
    /// The fill's opacity, 0..255.
    pub opacity: u8,
    /// The RTF bytes after the 12-byte header, without the one zero byte that ends them.
    pub rtf: Vec<u8>,
}

impl fmt::Debug for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Note")
            .field("bounds", &self.bounds)
            .field("hosted", &self.hosted)
            .field("transform", &self.transform)
            .field("fill", &self.fill)
            .field("opacity", &self.opacity)
            .field("rtf_bytes", &self.rtf.len())
            .finish()
    }
}

/// One picture (MDI-FORMAT §13.7). The JPEG is not decoded here.
#[derive(Clone, PartialEq)]
pub struct Picture {
    /// `BoundingRect`: where it is drawn.
    pub bounds: Rect,
    /// `HostedBoundingRect`.
    pub hosted: Rect,
    /// The node's transform, if it has one.
    pub transform: Option<Scale>,
    /// The decoded base64: a whole JPEG, unchecked.
    pub jpeg: Vec<u8>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picture")
            .field("bounds", &self.bounds)
            .field("hosted", &self.hosted)
            .field("transform", &self.transform)
            .field("jpeg_bytes", &self.jpeg.len())
            .finish()
    }
}

/// A node not read: the kind if its content element was one of the three, the fault, the rule met
/// in words, and its `BoundingRect` if that was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    /// The kind, when the content element names one.
    pub kind: Option<Kind>,
    /// The report's name.
    pub fault: Fault,
    /// The rule met, in words (never text of the file).
    pub detail: &'static str,
    /// The node's `BoundingRect`, when it was read.
    pub bounds: Option<Rect>,
}

/// One node of `Content`, in document order.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// An ink stroke.
    Stroke(Stroke),
    /// A text note.
    Note(Note),
    /// A picture.
    Picture(Picture),
    /// A node not read.
    Unsupported(Unsupported),
}

impl Mark {
    /// The kind and the `BoundingRect` of any mark, as an [`Unsupported`] would carry them.
    #[must_use]
    pub fn kind_and_bounds(&self) -> (Option<Kind>, Option<Rect>) {
        match self {
            Mark::Stroke(s) => (Some(Kind::Ink), Some(s.bounds)),
            Mark::Note(n) => (Some(Kind::Text), Some(n.bounds)),
            Mark::Picture(p) => (Some(Kind::Picture), Some(p.bounds)),
            Mark::Unsupported(u) => (u.kind, u.bounds),
        }
    }
}

/// The file's totals of spec 0001 §8, and whether one is passed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Totals {
    inflated: u64,
    marks: u64,
    points: u64,
    /// A file total was passed: this page's marks and every later page's are left out (`work`).
    over: bool,
}

/// One page's counts, charged against the page's caps and the file's totals together.
#[derive(Debug)]
pub(crate) struct Budget<'t> {
    totals: &'t mut Totals,
    marks: u64,
    points: u64,
    /// A page cap was passed: this node and the rest of the page's are left out (`work`).
    page_over: bool,
}

impl Budget<'_> {
    /// Charges one mark; `false` (nothing charged) when a cap is passed.
    fn take_mark(&mut self) -> bool {
        if self.page_over || self.totals.over {
            return false;
        }
        let page = self.marks.saturating_add(1);
        let file = self.totals.marks.saturating_add(1);
        if page > MAX_PAGE_MARKS {
            self.page_over = true;
            return false;
        }
        if file > MAX_FILE_MARKS {
            self.totals.over = true;
            return false;
        }
        self.marks = page;
        self.totals.marks = file;
        true
    }

    /// Charges `n` points before a stroke's arrays are decoded; `false` when a cap is passed.
    pub(crate) fn take_points(&mut self, n: u64) -> bool {
        if self.page_over || self.totals.over {
            return false;
        }
        let page = self.points.saturating_add(n);
        let file = self.totals.points.saturating_add(n);
        if page > MAX_PAGE_POINTS {
            self.page_over = true;
            return false;
        }
        if file > MAX_FILE_POINTS {
            self.totals.over = true;
            return false;
        }
        self.points = page;
        self.totals.points = file;
        true
    }
}

/// The reader of one file's marks. Nothing is allocated before a page is asked for.
#[derive(Debug, Default)]
pub struct Reader {
    totals: Totals,
}

impl Reader {
    /// A reader with nothing charged yet.
    #[must_use]
    pub fn new() -> Reader {
        Reader::default()
    }

    /// The marks of `page`, its points in the page's pixels (tags 282, 283).
    pub fn read_page(&mut self, page: &Page<'_>) -> PageMarks {
        self.read(page.marks, page.dpi_x, page.dpi_y)
    }

    /// The marks of a tag 37686 as the container gives it, points at `dpi_x` by `dpi_y`.
    pub fn read(&mut self, tag: Tag<'_>, dpi_x: f64, dpi_y: f64) -> PageMarks {
        let bytes = match tag {
            Tag::Absent => return PageMarks::Absent,
            Tag::Unreadable(why) => {
                return PageMarks::Unread(Unread {
                    fault: Fault::Tag,
                    detail: why.as_str(),
                });
            }
            Tag::Present(b) => b,
        };
        // A file total passed on an earlier page: this page is not read at all *(Claude's call:
        // spec 0001 §8 leaves the marks of all later pages out; their count is not wanted either)*.
        if self.totals.over {
            return PageMarks::Unread(Unread {
                fault: Fault::Work,
                detail: "a file total of the marks was passed on an earlier page",
            });
        }
        let stream = match container::ink_stream(bytes, &mut self.totals) {
            Ok(s) => s,
            Err(u) => return PageMarks::Unread(u),
        };
        let mut budget = Budget {
            totals: &mut self.totals,
            marks: 0,
            points: 0,
            page_over: false,
        };
        let mut marks = Marks::default();
        let read = xml::read(stream.xml(), |node| {
            if !budget.take_mark() {
                // Past a cap of the page or the file: counted, not read (spec 0001 §8, `work`).
                marks.past_cap = marks.past_cap.saturating_add(1);
                return;
            }
            marks
                .list
                .push(payload::mark(node, [dpi_x, dpi_y], &mut budget));
        });
        if let Err((fault, detail)) = read {
            return PageMarks::Unread(Unread { fault, detail });
        }
        // A file total passed on this page: every mark of it is left out (spec 0001 §8), its count
        // kept.
        if budget.totals.over {
            for m in &mut marks.list {
                let (kind, bounds) = m.kind_and_bounds();
                *m = Mark::Unsupported(Unsupported {
                    kind,
                    fault: Fault::Work,
                    detail: "a file total of the marks is passed on this page",
                    bounds,
                });
            }
        }
        PageMarks::Read(marks)
    }
}

//! The container (MDI-FORMAT §1, §5; spec 0001 §3 steps 1 and 2): the whole file, as `&[u8]`, into pages.
//!
//! [`Document::parse`] walks the IFD chain, reads each page's tags, then checks the file as a whole
//! (no two ranges overlap; the pixel total). Nothing is decoded. The order of checks, which fixes the
//! code a file with several faults gets:
//!
//! 1. the magic (`not-mdi`), the file size (`too-large`);
//! 2. the chain, IFD by IFD, each page completely before the next IFD is read: the IFD
//!    (`bad-container`, or `too-large` past the entry or page caps), then the page's tags as
//!    [`page::read`] orders them;
//! 3. overlaps of the header, the IFDs and the strips (`bad-container`);
//! 4. the pixels of all picture pages (`too-large`).

mod ifd;
mod page;

use std::fmt;

use crate::bytes::{u16_at, u32_at};
use crate::limits;
use crate::refusal::{Code, Refusal};

/// The first four bytes of an MDI: `EP*\0`.
pub const MAGIC: [u8; 4] = *b"EP*\0";

/// A page's kind: its tag 259 (MDI-FORMAT §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageKind {
    /// 34719, a vector drawing (EMF).
    Vector,
    /// 34720, colour or grey picture, lossy.
    Ptc,
    /// 34718, bilevel picture (`BLCR` or `BLCT`).
    Blc,
    /// Code 4, CCITT G4.
    G4,
}

impl PageKind {
    /// The tag 259 value.
    #[must_use]
    pub fn code(self) -> u16 {
        match self {
            PageKind::Vector => 34719,
            PageKind::Ptc => 34720,
            PageKind::Blc => 34718,
            PageKind::G4 => 4,
        }
    }
}

/// Why the container found a tag unreadable ([`Tag::Unreadable`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The tag is in the IFD twice.
    Twice,
    /// The tag is of another type.
    Type,
    /// The value lies outside the file.
    Outside,
    /// The value is over its tag's cap (spec 0001 §8).
    OverCap,
    /// The value passes the file's sum of tags 37679, 37681 and 37686 (spec 0001 §8).
    OverSum,
}

impl Reason {
    /// The reason in words, as reported.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Twice => "twice",
            Reason::Type => "type",
            Reason::Outside => "outside the file",
            Reason::OverCap => "over its cap",
            Reason::OverSum => "over the sum of the text and marks tags",
        }
    }

    /// A cap of spec 0001 §8 (over the tag's cap or the file's sum), not a fault of the tag's form.
    #[must_use]
    pub fn is_cap(self) -> bool {
        matches!(self, Reason::OverCap | Reason::OverSum)
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A tag whose fault does not refuse the file (306, 37679, 37681, 37686).
///
/// `Debug` shows the length of a value, never its bytes: they are the page's text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tag<'a> {
    /// The page has no such tag.
    Absent,
    /// The tag is there but cannot be read; the page is kept. The reason names the fault.
    Unreadable(Reason),
    /// The tag's value bytes, inside the file.
    Present(&'a [u8]),
}

impl fmt::Debug for Tag<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tag::Absent => f.write_str("Absent"),
            Tag::Unreadable(why) => write!(f, "Unreadable({:?})", why.as_str()),
            Tag::Present(b) => write!(f, "Present({} bytes)", b.len()),
        }
    }
}

/// An integer tag the container keeps but does not judge (266 and 293: the code 4 decoder does).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntTag {
    /// The page has no such tag.
    Absent,
    /// The tag's one value, of type 3 or 4.
    Present(u32),
    /// The tag is there but is not one integer: `"twice"`, `"type"`, `"count"` or
    /// `"outside the file"`.
    Unreadable(&'static str),
}

impl<'a> Tag<'a> {
    /// The value, if the tag is there and readable.
    #[must_use]
    pub fn bytes(&self) -> Option<&'a [u8]> {
        match self {
            Tag::Present(b) => Some(b),
            _ => None,
        }
    }
}

/// One page, its container checks passed. Nothing in the strip has been read.
///
/// `Debug` shows lengths and offsets, never the strip's or a tag's bytes.
#[derive(Clone, PartialEq)]
pub struct Page<'a> {
    /// Tag 259.
    pub kind: PageKind,
    /// Tag 256, pixels across.
    pub width: u32,
    /// Tag 257, pixels down.
    pub height: u32,
    /// Tag 258 (all samples equal).
    pub bits_per_sample: u16,
    /// Tag 277.
    pub samples_per_pixel: u16,
    /// Tag 262.
    pub photometric: u16,
    /// Tag 282 as dots per inch.
    pub dpi_x: f64,
    /// Tag 283 as dots per inch.
    pub dpi_y: f64,
    /// Page width in points: pixels across × 72 / tag 282.
    pub width_pt: f64,
    /// Page height in points: pixels down × 72 / tag 283.
    pub height_pt: f64,
    /// The strip (tags 273 and 279), inside the file.
    pub strip: &'a [u8],
    /// Where the strip starts in the file.
    pub strip_offset: u64,
    /// Where this page's IFD starts in the file.
    pub ifd_offset: u64,
    /// Tag 266, the fill order; the container does not judge it (code 4: `g4-tags`).
    pub fill_order: IntTag,
    /// Tag 293, the group 4 options; the container does not judge it (code 4: `g4-tags`).
    pub g4_options: IntTag,
    /// Tag 306, the date.
    pub date: Tag<'a>,
    /// Tag 37679, page text.
    pub text: Tag<'a>,
    /// Tag 37681, text positions.
    pub positions: Tag<'a>,
    /// Tag 37686, marks (still packed).
    pub marks: Tag<'a>,
}

impl fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page")
            .field("kind", &self.kind)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bits_per_sample", &self.bits_per_sample)
            .field("samples_per_pixel", &self.samples_per_pixel)
            .field("photometric", &self.photometric)
            .field("dpi_x", &self.dpi_x)
            .field("dpi_y", &self.dpi_y)
            .field("width_pt", &self.width_pt)
            .field("height_pt", &self.height_pt)
            .field("strip_bytes", &self.strip.len())
            .field("strip_offset", &self.strip_offset)
            .field("ifd_offset", &self.ifd_offset)
            .field("fill_order", &self.fill_order)
            .field("g4_options", &self.g4_options)
            .field("date", &self.date)
            .field("text", &self.text)
            .field("positions", &self.positions)
            .field("marks", &self.marks)
            .finish()
    }
}

/// A parsed container. `Debug` shows lengths, never bytes (see [`Page`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Document<'a> {
    /// The pages, in the order of the IFD chain.
    pub pages: Vec<Page<'a>>,
    /// Tag 37680 of the first page: an OLE2 file with `DICT` and the fonts. A fault makes it
    /// unreadable; only a `BLCT` page turns that into `blct-dict` (the caller maps it).
    pub ole2: Tag<'a>,
}

fn bad(detail: String) -> Refusal {
    Refusal::new(Code::BadContainer, detail)
}

/// A byte range of the file that must not share a byte with another: what, where.
#[derive(Clone, Copy)]
struct Range {
    start: u64,
    end: u64,
    what: &'static str,
}

/// Checks that no two non-empty ranges share a byte, in O(n log n): sorted by start, a range
/// overlaps an earlier one exactly when it starts before the largest end so far.
fn check_overlaps(mut ranges: Vec<Range>) -> Result<(), Refusal> {
    ranges.retain(|r| r.end > r.start);
    ranges.sort_by_key(|r| (r.start, r.end));
    // An overlap returns at once, so the range before is the only one that can reach this one.
    let mut before: Option<Range> = None;
    for r in ranges {
        if let Some(w) = before
            && r.start < w.end
        {
            return Err(bad(format!(
                "{} at {} overlaps {} at {}",
                r.what, r.start, w.what, w.start
            )));
        }
        before = Some(r);
    }
    Ok(())
}

impl<'a> Document<'a> {
    /// Reads the container of a whole file. See the module's order of checks.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] with the code of spec 0001 §7 for the first condition met.
    pub fn parse(data: &'a [u8]) -> Result<Document<'a>, Refusal> {
        if data.get(..4) != Some(&MAGIC[..]) {
            return Err(Refusal::new(
                Code::NotMdi,
                "first four bytes are not EP*\\0",
            ));
        }
        let len = data.len() as u64;
        if len > limits::MAX_INPUT_BYTES {
            return Err(Refusal::new(
                Code::TooLarge,
                format!("input file {len} bytes"),
            ));
        }
        let first =
            u32_at(data, 4).ok_or_else(|| bad(format!("file of {len} bytes has no header")))?;

        let mut ranges = vec![Range {
            start: 0,
            end: 8,
            what: "header",
        }];
        let mut pages: Vec<Page<'a>> = Vec::new();
        let mut ole2 = Tag::Absent;
        let mut budget = page::TagBudget::new(len);
        let mut off = u64::from(first);
        let mut previous: Option<u64> = None;
        while off != 0 {
            let number = pages.len() + 1;
            if previous.is_some_and(|p| off <= p) {
                return Err(
                    bad(format!("IFD at {off} is not above the one before")).with_page(number)
                );
            }
            if off < 8 {
                return Err(bad(format!("IFD at {off} is over the header")).with_page(number));
            }
            if pages.len() >= limits::MAX_PAGES {
                return Err(Refusal::new(
                    Code::TooLarge,
                    format!("more than {} pages", limits::MAX_PAGES),
                ));
            }
            let n = u16_at(data, off)
                .ok_or_else(|| bad(format!("IFD at {off} outside the file")).with_page(number))?;
            if n > limits::MAX_IFD_ENTRIES {
                return Err(
                    Refusal::new(Code::TooLarge, format!("IFD at {off} has {n} entries"))
                        .with_page(number),
                );
            }
            let end = off + 2 + 12 * u64::from(n) + 4; // off < 2^32 and n < 2^16: no overflow
            let next = u32_at(data, end - 4).ok_or_else(|| {
                bad(format!(
                    "IFD at {off} with {n} entries cut by the file's end"
                ))
                .with_page(number)
            })?;
            let entries = ifd::Entries::scan(data, off, n)
                .ok_or_else(|| bad(format!("IFD at {off} unreadable")).with_page(number))?;
            if pages.is_empty() {
                ole2 = page::ole_tag(data, &entries);
            }
            let page =
                page::read(data, off, &entries, &mut budget).map_err(|r| r.with_page(number))?;
            ranges.push(Range {
                start: off,
                end,
                what: "IFD",
            });
            ranges.push(Range {
                start: page.strip_offset,
                end: page.strip_offset + page.strip.len() as u64,
                what: "strip",
            });
            pages.push(page);
            previous = Some(off);
            off = u64::from(next);
        }
        if pages.is_empty() {
            return Err(bad("the file has no IFD".to_string()));
        }
        check_overlaps(ranges)?;

        let doc = Document { pages, ole2 };
        if doc.picture_pixels() > limits::MAX_FILE_PIXELS {
            return Err(Refusal::new(
                Code::TooLarge,
                format!(
                    "picture pages over {} pixels in all",
                    limits::MAX_FILE_PIXELS
                ),
            ));
        }
        Ok(doc)
    }

    /// The pixels of every picture page by its tags: the part of §8's file total that
    /// [`parse`](Document::parse) holds to the cap. A decoder that meets more images (the atlases
    /// of `BLCT`) starts from this sum.
    #[must_use]
    pub(crate) fn picture_pixels(&self) -> u64 {
        self.pages
            .iter()
            .filter(|p| p.kind != PageKind::Vector)
            .map(|p| u64::from(p.width) * u64::from(p.height))
            .fold(0, u64::saturating_add)
    }
}

#[cfg(test)]
mod reason_tests {
    use super::Reason;

    /// The words are the report's (0001 §5) and the text layer picks `work` by `is_cap` (§3b).
    #[test]
    fn reasons_read_as_before_and_only_the_caps_are_caps() {
        let all = [
            (Reason::Twice, "twice", false),
            (Reason::Type, "type", false),
            (Reason::Outside, "outside the file", false),
            (Reason::OverCap, "over its cap", true),
            (
                Reason::OverSum,
                "over the sum of the text and marks tags",
                true,
            ),
        ];
        for (reason, words, cap) in all {
            assert_eq!(reason.as_str(), words);
            assert_eq!(reason.to_string(), words);
            assert_eq!(reason.is_cap(), cap, "{words}");
        }
    }
}

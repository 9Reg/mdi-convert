//! One page from its IFD: the tags it needs, checked in the order that gives spec 0001 §7's code.

use super::ifd::{Entries, Entry, Fault, Slot};
use super::{IntTag, Page, PageKind, Reason, Tag, bad};
use crate::limits;
use crate::refusal::{Code, Refusal};

/// The bytes of tags 37679, 37681 and 37686 taken so far, against the file's size (spec 0001 §8).
pub(super) struct TagBudget {
    taken: u64,
    file_len: u64,
}

impl TagBudget {
    pub fn new(file_len: u64) -> Self {
        TagBudget { taken: 0, file_len }
    }
}

/// A tag that must be there, once, of type 3 or 4: its entry, or the refusal.
fn entry_of(entries: &Entries, tag: u16) -> Result<Entry, Refusal> {
    match entries.get(tag) {
        Slot::One(e) => Ok(e),
        Slot::Twice => Err(bad(format!("tag {tag} twice"))),
        Slot::Absent => Err(bad(format!("tag {tag} missing"))),
    }
}

/// The detail of an entry that cannot be read as asked: the field and the value met.
fn why(tag: u16, e: &Entry, f: Fault, count: u32, what: &str) -> String {
    match f {
        Fault::Type => format!("tag {tag}: type {}, {what} wanted", e.ty),
        Fault::Count => format!("tag {tag}: count {}, {count} wanted", e.count),
        Fault::Outside => match e.location() {
            Some((at, size)) => {
                format!("tag {tag}: value of {size} bytes at {at} outside the file")
            }
            None => format!("tag {tag}: type {} is not known", e.ty),
        },
    }
}

const INT: &str = "an integer of type 3 or 4";

/// A required integer tag.
fn uint(data: &[u8], entries: &Entries, tag: u16) -> Result<u32, Refusal> {
    let e = entry_of(entries, tag)?;
    e.uint(data).map_err(|f| bad(why(tag, &e, f, 1, INT)))
}

/// A required resolution: `None` when the tag is absent (the page size cannot be had).
fn rational(data: &[u8], entries: &Entries, tag: u16) -> Result<Option<(u32, u32)>, Refusal> {
    match entries.get(tag) {
        Slot::Absent => Ok(None),
        Slot::Twice => Err(bad(format!("tag {tag} twice"))),
        Slot::One(e) => e
            .rational(data)
            .map(Some)
            .map_err(|f| bad(why(tag, &e, f, 1, "a rational (type 5)"))),
    }
}

/// An integer tag that is only kept: what is read, or why it is not (tags 266 and 293).
fn int_tag(data: &[u8], entries: &Entries, tag: u16) -> IntTag {
    match entries.get(tag) {
        Slot::Absent => IntTag::Absent,
        Slot::Twice => IntTag::Unreadable("twice"),
        Slot::One(e) => match e.uint(data) {
            Ok(v) => IntTag::Present(v),
            Err(Fault::Type) => IntTag::Unreadable("type"),
            Err(Fault::Count) => IntTag::Unreadable("count"),
            Err(Fault::Outside) => IntTag::Unreadable("outside the file"),
        },
    }
}

/// A tag that a fault only makes unreadable.
fn optional<'a>(
    data: &'a [u8],
    entries: &Entries,
    tag: u16,
    ty: u16,
    cap: u64,
    budget: Option<&mut TagBudget>,
) -> Tag<'a> {
    let e = match entries.get(tag) {
        Slot::Absent => return Tag::Absent,
        Slot::Twice => return Tag::Unreadable(Reason::Twice),
        Slot::One(e) => e,
    };
    if e.ty != ty {
        return Tag::Unreadable(Reason::Type);
    }
    let Some(bytes) = e.bytes(data) else {
        return Tag::Unreadable(Reason::Outside);
    };
    let size = bytes.len() as u64;
    if size > cap {
        return Tag::Unreadable(Reason::OverCap);
    }
    if let Some(b) = budget {
        match b.taken.checked_add(size) {
            Some(sum) if sum <= b.file_len => b.taken = sum,
            _ => return Tag::Unreadable(Reason::OverSum),
        }
    }
    Tag::Present(bytes)
}

/// The tag 37680 of a page, with its cap; the document keeps the first page's.
pub(super) fn ole_tag<'a>(data: &'a [u8], entries: &Entries) -> Tag<'a> {
    optional(data, entries, 37680, 7, limits::MAX_OLE2_BYTES, None)
}

fn kind_of(code: u32) -> Option<PageKind> {
    match code {
        34719 => Some(PageKind::Vector),
        34720 => Some(PageKind::Ptc),
        34718 => Some(PageKind::Blc),
        4 => Some(PageKind::G4),
        _ => None,
    }
}

/// Whether (258, 277, 262) is the row of MDI-FORMAT §1 for the kind.
fn row_ok(kind: PageKind, bits: u32, samples: u32, photometric: u32) -> bool {
    match kind {
        PageKind::G4 => (bits, samples, photometric) == (1, 1, 0),
        PageKind::Blc => (bits, samples, photometric) == (1, 1, 1),
        PageKind::Ptc => matches!((bits, samples, photometric), (8, 3, 2) | (8, 1, 1)),
        PageKind::Vector => (bits, samples, photometric) == (8, 3, 2),
    }
}

/// A resolution as numerator and denominator (dpi), if its tag gives one within the caps.
fn dpi(tag: u16, r: Option<(u32, u32)>) -> Result<(u64, u64), Refusal> {
    let size = |d: String| Refusal::new(Code::PageSize, d);
    let Some((num, den)) = r else {
        return Err(size(format!("tag {tag} missing")));
    };
    let (n, d) = (u64::from(num), u64::from(den));
    if d == 0 {
        return Err(size(format!("tag {tag}: denominator 0")));
    }
    let low = d * limits::MIN_DPI;
    let high = d * limits::MAX_DPI;
    if n < low || n > high {
        return Err(size(format!(
            "tag {tag} = {num}/{den}: outside 50 to 2400 dpi"
        )));
    }
    Ok((n, d))
}

/// A page side in points, `px` pixels at `n / d` dpi, held to 3 to 14 400 points in whole numbers
/// (`px * 72 * d` against `n` times the bound), so the bound itself is accepted whatever the dpi.
fn side_points(name: &str, px: u32, (n, d): (u64, u64)) -> Result<f64, Refusal> {
    let scaled = u128::from(px) * 72 * u128::from(d);
    let n128 = u128::from(n);
    let low = u128::from(limits::MIN_SIDE_POINTS) * n128;
    let high = u128::from(limits::MAX_SIDE_POINTS) * n128;
    if scaled < low || scaled > high {
        return Err(Refusal::new(
            Code::PageSize,
            format!("page {name} of {px} pixels at {n}/{d} dpi: outside 3 to 14400 points"),
        ));
    }
    // scaled <= 14400 * n < 2^64, and n is not 0 (it is at least 50 d, d at least 1)
    let scaled = u64::try_from(scaled).unwrap_or(u64::MAX);
    Ok(scaled as f64 / n as f64)
}

/// Reads and checks one page. Order of checks: tag 259 (the compression code), the other tags it
/// reads (each fault `bad-container`), the kind's row, tag 278, the strip, the page size, the
/// picture caps.
pub(super) fn read<'a>(
    data: &'a [u8],
    ifd_offset: u64,
    entries: &Entries,
    budget: &mut TagBudget,
) -> Result<Page<'a>, Refusal> {
    let code = uint(data, entries, 259)?;
    let kind = kind_of(code).ok_or_else(|| Refusal::new(Code::Compression, code.to_string()))?;
    let width = uint(data, entries, 256)?;
    let height = uint(data, entries, 257)?;
    let samples = uint(data, entries, 277)?;
    // Tag 258 has one value for each sample (MDI-FORMAT §1); a count other than 1 or 3 is refused
    // below with the row, as a count of 277's value.
    let e258 = entry_of(entries, 258)?;
    if !(1..=3).contains(&samples) {
        return Err(bad(format!(
            "tag 277 = {samples}: not 1 to 3 samples, so no tag 258 to match"
        )));
    }
    let bits = e258.uints(data, samples).map_err(|f| {
        bad(format!(
            "{} (tag 277 = {samples})",
            why(258, &e258, f, samples, "an integer of type 3 or 4")
        ))
    })?;
    let photometric = uint(data, entries, 262)?;
    let offset = uint(data, entries, 273)?;
    let length = uint(data, entries, 279)?;
    let rows = match entries.get(278) {
        Slot::Absent => None,
        _ => Some(uint(data, entries, 278)?),
    };
    let x_res = rational(data, entries, 282)?;
    let y_res = rational(data, entries, 283)?;
    let unit = match entries.get(296) {
        Slot::Absent => None,
        _ => Some(uint(data, entries, 296)?),
    };

    let bits_all_equal = bits
        .iter()
        .take(samples as usize)
        .all(|&b| b == bits.first().copied().unwrap_or(0));
    let bits_value = bits.first().copied().unwrap_or(0);
    if !bits_all_equal || !row_ok(kind, bits_value, samples, photometric) {
        return Err(bad(format!(
            "tags 258, 277, 262 = {bits_value}, {samples}, {photometric}: not the row of code {code}"
        )));
    }
    if let Some(r) = rows
        && r < height
    {
        return Err(bad(format!("tag 278 = {r} under the height {height}")));
    }
    let strip =
        crate::bytes::slice(data, u64::from(offset), u64::from(length)).ok_or_else(|| {
            bad(format!(
                "strip of {length} bytes at {offset} outside the file"
            ))
        })?;

    let dpi_x = dpi(282, x_res)?;
    let dpi_y = dpi(283, y_res)?;
    match unit {
        Some(2) => {}
        Some(u) => {
            return Err(Refusal::new(
                Code::PageSize,
                format!("tag 296 = {u}, not 2"),
            ));
        }
        None => return Err(Refusal::new(Code::PageSize, "tag 296 missing")),
    }
    let width_pt = side_points("width", width, dpi_x)?;
    let height_pt = side_points("height", height, dpi_y)?;
    if kind != PageKind::Vector {
        if let Some(what) = limits::picture_size_error(width, height) {
            return Err(Refusal::new(Code::TooLarge, format!("picture page {what}")));
        }
        if u64::from(length) > limits::MAX_PICTURE_STRIP_BYTES {
            return Err(Refusal::new(
                Code::TooLarge,
                format!("picture page strip bytes {length}"),
            ));
        }
    }

    Ok(Page {
        kind,
        width,
        height,
        bits_per_sample: u16::try_from(bits_value).unwrap_or(0),
        samples_per_pixel: u16::try_from(samples).unwrap_or(0),
        photometric: u16::try_from(photometric).unwrap_or(0),
        dpi_x: dpi_x.0 as f64 / dpi_x.1 as f64,
        dpi_y: dpi_y.0 as f64 / dpi_y.1 as f64,
        width_pt,
        height_pt,
        strip,
        strip_offset: u64::from(offset),
        ifd_offset,
        fill_order: int_tag(data, entries, 266),
        g4_options: int_tag(data, entries, 293),
        date: optional(data, entries, 306, 2, u64::MAX, None),
        text: optional(
            data,
            entries,
            37679,
            7,
            limits::MAX_TEXT_TAG_BYTES,
            Some(&mut *budget),
        ),
        positions: optional(
            data,
            entries,
            37681,
            7,
            limits::MAX_TEXT_TAG_BYTES,
            Some(&mut *budget),
        ),
        marks: optional(
            data,
            entries,
            37686,
            7,
            limits::MAX_MARKS_TAG_BYTES,
            Some(&mut *budget),
        ),
    })
}

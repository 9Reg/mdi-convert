//! One IFD: its entries, in one pass, kept for the tags a page reads (MDI-FORMAT §1, "Reading a tag").

use crate::bytes::{slice, u16_at, u32_at};

/// The tags that are kept; every other tag of an IFD is skipped unseen. Whether a fault in one
/// refuses the file or only makes the tag unreadable is decided by the page reader, tag by tag.
pub(super) const TAGS: [u16; 19] = [
    256, 257, 258, 259, 262, 266, 273, 277, 278, 279, 282, 283, 293, 296, 306, 37679, 37680, 37681,
    37686,
];

const SLOTS: usize = TAGS.len();

/// The slot of a tag, or `None` for a tag that is not looked at.
fn slot_of(tag: u16) -> Option<usize> {
    TAGS.iter().position(|&t| t == tag)
}

/// One 12-byte entry.
#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub ty: u16,
    pub count: u32,
    /// The entry's four value bytes.
    raw: [u8; 4],
    /// Where those four bytes lie in the file.
    inline_at: u64,
}

/// What an IFD holds of one tag.
#[derive(Clone, Copy)]
pub(super) enum Slot {
    Absent,
    One(Entry),
    Twice,
}

/// The tags of one IFD that are looked at.
pub(super) struct Entries {
    slots: [Slot; SLOTS],
}

/// Bytes of one value of a TIFF type, `None` for a type this reader does not know.
fn type_size(ty: u16) -> Option<u64> {
    match ty {
        1 | 2 | 6 | 7 => Some(1),
        3 | 8 => Some(2),
        4 | 9 | 11 => Some(4),
        5 | 10 | 12 => Some(8),
        _ => None,
    }
}

impl Entries {
    /// Reads the `n` entries of the IFD at `ifd`; the caller has checked that they lie in the file.
    pub fn scan(data: &[u8], ifd: u64, n: u16) -> Option<Entries> {
        let mut slots = [Slot::Absent; SLOTS];
        for i in 0..u64::from(n) {
            let at = ifd.checked_add(2)?.checked_add(i.checked_mul(12)?)?;
            let tag = u16_at(data, at)?;
            let Some(k) = slot_of(tag) else { continue };
            let inline_at = at.checked_add(8)?;
            let entry = Entry {
                ty: u16_at(data, at.checked_add(2)?)?,
                count: u32_at(data, at.checked_add(4)?)?,
                raw: slice(data, inline_at, 4)?.try_into().ok()?,
                inline_at,
            };
            let slot = slots.get_mut(k)?;
            *slot = match slot {
                Slot::Absent => Slot::One(entry),
                _ => Slot::Twice,
            };
        }
        Some(Entries { slots })
    }

    /// The slot of `tag`, which must be one of [`TAGS`].
    pub fn get(&self, tag: u16) -> Slot {
        slot_of(tag)
            .and_then(|k| self.slots.get(k))
            .copied()
            .unwrap_or(Slot::Absent)
    }
}

/// Why an entry's value cannot be read as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    /// The type is not one asked for (or not a type this reader knows).
    Type,
    /// The count is not the one asked for.
    Count,
    /// The value is not all inside the file.
    Outside,
}

impl Entry {
    /// Where the value lies and how many bytes it has: in the entry when it is 4 bytes or less, else
    /// at the offset in the entry. `None` for a type not known.
    pub fn location(&self) -> Option<(u64, u64)> {
        let size = type_size(self.ty)?.checked_mul(u64::from(self.count))?;
        let at = if size <= 4 {
            self.inline_at
        } else {
            u64::from(u32::from_le_bytes(self.raw))
        };
        Some((at, size))
    }

    /// The value's bytes, or `None` when they are not all inside the file.
    pub fn bytes<'a>(&self, data: &'a [u8]) -> Option<&'a [u8]> {
        let (at, size) = self.location()?;
        slice(data, at, size)
    }

    /// `count` integers of type 3 or 4 (the caller names the count, 1 to 3).
    pub fn uints(&self, data: &[u8], count: u32) -> Result<[u32; 3], Fault> {
        if !matches!(self.ty, 3 | 4) {
            return Err(Fault::Type);
        }
        if self.count != count || count == 0 || count > 3 {
            return Err(Fault::Count);
        }
        let b = self.bytes(data).ok_or(Fault::Outside)?;
        let mut out = [0u32; 3];
        if self.ty == 3 {
            for (o, c) in out.iter_mut().zip(b.as_chunks::<2>().0) {
                *o = u32::from(u16::from_le_bytes(*c));
            }
        } else {
            for (o, c) in out.iter_mut().zip(b.as_chunks::<4>().0) {
                *o = u32::from_le_bytes(*c);
            }
        }
        Ok(out)
    }

    /// One integer of type 3 or 4, count 1.
    pub fn uint(&self, data: &[u8]) -> Result<u32, Fault> {
        self.uints(data, 1).map(|v| v[0])
    }

    /// One RATIONAL (type 5, count 1) as numerator and denominator.
    pub fn rational(&self, data: &[u8]) -> Result<(u32, u32), Fault> {
        if self.ty != 5 {
            return Err(Fault::Type);
        }
        if self.count != 1 {
            return Err(Fault::Count);
        }
        let b = self.bytes(data).ok_or(Fault::Outside)?;
        let word = |at: usize| {
            b.get(at..at + 4)
                .and_then(|w| <[u8; 4]>::try_from(w).ok())
                .map(u32::from_le_bytes)
        };
        word(0).zip(word(4)).ok_or(Fault::Outside)
    }
}

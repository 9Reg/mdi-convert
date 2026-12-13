//! Bounds-checked reads from the input. Offsets and lengths are `u64` and every sum is checked, so a
//! hostile number can only make a read return `None`.

/// `len` bytes at `start`, or `None` when any part lies outside `data`.
pub(crate) fn slice(data: &[u8], start: u64, len: u64) -> Option<&[u8]> {
    let end = start.checked_add(len)?;
    data.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
}

/// The little-endian `u16` at `off`.
pub(crate) fn u16_at(data: &[u8], off: u64) -> Option<u16> {
    Some(u16::from_le_bytes(slice(data, off, 2)?.try_into().ok()?))
}

/// The little-endian `u32` at `off`.
pub(crate) fn u32_at(data: &[u8], off: u64) -> Option<u32> {
    Some(u32::from_le_bytes(slice(data, off, 4)?.try_into().ok()?))
}

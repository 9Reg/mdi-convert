//! A bit reader over a byte slice, MSB first. Every read is checked: past the end it is `None`.

/// Reads bits from `data`, most significant bit of each byte first.
pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    /// The next bit, counted from the start of `data`.
    pos: u64,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        BitReader { data, pos: 0 }
    }

    /// Bits in all.
    pub(crate) fn len_bits(&self) -> u64 {
        self.data.len() as u64 * 8
    }

    /// The next bit's number.
    pub(crate) fn pos(&self) -> u64 {
        self.pos
    }

    /// The bit at `p`, 0 past the end.
    fn bit_at(&self, p: u64) -> u32 {
        usize::try_from(p >> 3)
            .ok()
            .and_then(|i| self.data.get(i))
            .map_or(0, |b| u32::from((b >> (7 - (p & 7) as u32)) & 1))
    }

    /// The next `n` (at most 32) bits without moving, zeros past the end.
    pub(crate) fn peek(&self, n: u32) -> u32 {
        let mut v = 0u32;
        for i in 0..u64::from(n) {
            v = (v << 1) | self.bit_at(self.pos + i);
        }
        v
    }

    /// Moves on `n` bits; `None` (and no move) when that passes the end.
    pub(crate) fn advance(&mut self, n: u32) -> Option<()> {
        let to = self.pos.checked_add(u64::from(n))?;
        if to > self.len_bits() {
            return None;
        }
        self.pos = to;
        Some(())
    }
}

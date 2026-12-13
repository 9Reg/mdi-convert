//! The area average of MDI-FORMAT §13.7, for a composed page at another dpi (spec 0001 §4.2) and for a
//! mark's picture. RGB, 8 bits a channel, one row in at a time and one row out when its target row is
//! done: no source row is kept, only one u32 sum for each target column and channel.
//!
//! In one direction, N source pixels to n:
//! - s = floor(N x 65536 / n); target pixel q covers [q s, (q + 1) s) in 1/65536 source pixels (what is
//!   left past n s is not used). F = floor(2^32 / s).
//! - A source pixel j holds `65536 j ..= 65536 (j + 1)`; the part of it in q is weighed by the
//!   difference of `floor(u F / 65536)` at the part's two ends, u the units from the pixel's start. A
//!   pixel wholly in q gets F; one cut once, `floor(o F / 65536)` for the left piece and F less that
//!   for the right (§13.7); the same rule when a pixel holds a target (an enlarged direction).
//! - Value = (sum of weight x sample + 32768) >> 16: x first, to 8 bits, then y from that. A weight
//!   sum W is at most 65536 and a sample at most 255, so a u32 sum cannot overflow.
//! - A target's W falls short of 65536 at large reductions (F is rounded down). Where the shortfall
//!   65536 - W is over 128 the value is (2 sum + W) / (2 W) instead (ruled by 9Reg, 2026-12-10): a
//!   uniform value v stays v (sum = v W), and 2 sum + W <= 511 W <= 511 x 65536 fits a u32. At 128 or
//!   less the first rule is kept bit for bit (it keeps v exact while v x shortfall <= 32768).
//!
//! [`Enlarge::Nearest`] is the mark's picture (§13.7): a direction with n > N takes source
//! floor((2 q + 1) N / (2 n)); the other direction keeps its average. An axis whose size is unchanged
//! is copied.

/// What an enlarged direction does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enlarge {
    /// The same area average (a page at a higher dpi).
    Average,
    /// The nearest sample (a mark's picture).
    Nearest,
}

/// Why a scaler could not be made or fed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleError {
    /// A size of 0, or an enlargement over 65,536 times.
    Size,
    /// The rows could not be reserved.
    Memory,
    /// A row of the wrong length, a row before the last was drained, or too many rows.
    Bug(&'static str),
}

/// One direction's numbers.
#[derive(Debug, Clone, Copy)]
struct Axis {
    /// Source and target pixels.
    from: u64,
    to: u64,
    s: u64,
    f: u64,
    mode: Mode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Copy,
    Average,
    Nearest,
}

impl Axis {
    fn new(from: u32, to: u32, enlarge: Enlarge) -> Result<Axis, ScaleError> {
        if from == 0 || to == 0 {
            return Err(ScaleError::Size);
        }
        let (from, to) = (u64::from(from), u64::from(to));
        let s = (from * 65_536) / to;
        if s == 0 {
            return Err(ScaleError::Size);
        }
        let mode = if from == to {
            Mode::Copy
        } else if to > from && enlarge == Enlarge::Nearest {
            Mode::Nearest
        } else {
            Mode::Average
        };
        Ok(Axis {
            from,
            to,
            s,
            f: (1u64 << 32) / s,
            mode,
        })
    }

    /// The source pixel the nearest sample of target `q` is.
    fn nearest(&self, q: u64) -> u64 {
        ((2 * q + 1) * self.from / (2 * self.to)).min(self.from - 1)
    }

    /// The weight of source pixel `j` in the units `[lo, hi)` (both inside the pixel).
    fn weight(&self, j: u64, lo: u64, hi: u64) -> u64 {
        let base = j * 65_536;
        (((hi - base) * self.f) >> 16) - (((lo - base) * self.f) >> 16)
    }
}

/// The shortfall of a weight sum from 65536 past which a value is divided by the sum (9Reg, 2026-12-10).
const SHORTFALL: u32 = 128;

/// A target's value from its weighted sum `sum` and its weight sum `w`.
fn value(sum: u32, w: u32) -> u8 {
    if w > 0 && 65_536u32.saturating_sub(w) > SHORTFALL {
        // sum <= 255 w and w <= 65536: 2 sum + w <= 511 x 65536, and the quotient is at most 255.
        (((2 * u64::from(sum) + u64::from(w)) / (2 * u64::from(w))).min(255)) as u8
    } else {
        ((sum.saturating_add(32_768)) >> 16) as u8
    }
}

/// The average of a picture's rows, fed from the top.
pub struct Scaler {
    x: Axis,
    y: Axis,
    /// The x pass of the source row last fed.
    xrow: Vec<u8>,
    /// The sums of the open target row.
    acc: Vec<u32>,
    /// The weight sum of the open target row.
    wsum: u32,
    out: Vec<u8>,
    in_width: usize,
    /// Source rows fed, and the next target row.
    fed: u64,
    q: u64,
    drained: bool,
}

impl Scaler {
    /// A scaler of `in_width` x `in_height` to `out_width` x `out_height`.
    pub fn new(
        in_width: u32,
        in_height: u32,
        out_width: u32,
        out_height: u32,
        enlarge: Enlarge,
    ) -> Result<Scaler, ScaleError> {
        let x = Axis::new(in_width, out_width, enlarge)?;
        let y = Axis::new(in_height, out_height, enlarge)?;
        let channels_out =
            usize::try_from(3 * u64::from(out_width)).map_err(|_| ScaleError::Size)?;
        let mut xrow = Vec::new();
        xrow.try_reserve_exact(channels_out)
            .map_err(|_| ScaleError::Memory)?;
        xrow.resize(channels_out, 0);
        let mut out = Vec::new();
        out.try_reserve_exact(channels_out)
            .map_err(|_| ScaleError::Memory)?;
        out.resize(channels_out, 0);
        let mut acc = Vec::new();
        if y.mode == Mode::Average {
            acc.try_reserve_exact(channels_out)
                .map_err(|_| ScaleError::Memory)?;
            acc.resize(channels_out, 0);
        }
        Ok(Scaler {
            x,
            y,
            xrow,
            acc,
            wsum: 0,
            out,
            in_width: usize::try_from(in_width).map_err(|_| ScaleError::Size)?,
            fed: 0,
            q: 0,
            drained: true,
        })
    }

    /// Source rows still wanted (no more than this many are used).
    pub fn rows_wanted(&self) -> u64 {
        if self.q >= self.y.to {
            return self.fed;
        }
        match self.y.mode {
            Mode::Average => (self.y.to * self.y.s).div_ceil(65_536),
            _ => self.y.from,
        }
    }

    /// The target rows still to come.
    pub fn rows_left(&self) -> u64 {
        self.y.to - self.q
    }

    /// Feeds the next source row (`3 x in_width` bytes). Its target rows are then taken with
    /// [`Scaler::next_row`] until it gives `None`, before the next row is fed.
    pub fn push_row(&mut self, row: &[u8]) -> Result<(), ScaleError> {
        if !self.drained {
            return Err(ScaleError::Bug("a row was fed before the last was drained"));
        }
        if self.in_width.checked_mul(3) != Some(row.len()) {
            return Err(ScaleError::Bug("a row's length is not the picture's"));
        }
        if self.fed >= self.y.from {
            return Err(ScaleError::Bug("a row past the picture's height"));
        }
        self.x_pass(row);
        self.drained = false;
        Ok(())
    }

    /// The next target row that the row fed completes, or `None` when it has no more.
    pub fn next_row(&mut self) -> Option<&[u8]> {
        let j = self.fed;
        let ready = self.next_ready(j);
        if !ready {
            self.drained = true;
            self.fed += 1;
            return None;
        }
        Some(&self.out)
    }

    fn next_ready(&mut self, j: u64) -> bool {
        if self.drained || self.q >= self.y.to {
            return false;
        }
        let y = self.y;
        match y.mode {
            Mode::Copy | Mode::Nearest => {
                let from = if y.mode == Mode::Copy {
                    self.q
                } else {
                    y.nearest(self.q)
                };
                if from != j {
                    return false;
                }
                self.out.copy_from_slice(&self.xrow);
                self.q += 1;
                true
            }
            Mode::Average => {
                let end = (j + 1) * 65_536;
                let lo = self.q * y.s;
                if lo >= end {
                    return false;
                }
                let hi = lo + y.s;
                let w = y.weight(j, lo.max(j * 65_536), hi.min(end)) as u32;
                self.wsum += w;
                for (a, &v) in self.acc.iter_mut().zip(&self.xrow) {
                    *a += w * u32::from(v);
                }
                if hi > end {
                    return false;
                }
                let wsum = self.wsum;
                for (o, a) in self.out.iter_mut().zip(self.acc.iter_mut()) {
                    *o = value(*a, wsum);
                    *a = 0;
                }
                self.wsum = 0;
                self.q += 1;
                true
            }
        }
    }

    /// The x pass of one source row into `xrow`.
    fn x_pass(&mut self, row: &[u8]) {
        let x = self.x;
        match x.mode {
            Mode::Copy => {
                self.xrow.copy_from_slice(row);
            }
            Mode::Nearest => {
                for (q, to) in self.xrow.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let j = usize::try_from(x.nearest(q as u64)).unwrap_or(0);
                    if let Some(from) = row.get(3 * j..3 * j + 3) {
                        to.copy_from_slice(from);
                    }
                }
            }
            Mode::Average => {
                for (q, to) in self.xrow.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let lo = q as u64 * x.s;
                    let hi = lo + x.s;
                    let mut sums = [0u32; 3];
                    let mut wsum = 0u32;
                    let mut j = lo >> 16;
                    while j * 65_536 < hi {
                        let base = j * 65_536;
                        let w = x.weight(j, lo.max(base), hi.min(base + 65_536)) as u32;
                        wsum += w;
                        let at = usize::try_from(j).unwrap_or(usize::MAX).saturating_mul(3);
                        if let Some(px) = row.get(at..at.saturating_add(3)) {
                            for (sum, &v) in sums.iter_mut().zip(px) {
                                *sum += w * u32::from(v);
                            }
                        }
                        j += 1;
                    }
                    for (t, sum) in to.iter_mut().zip(sums) {
                        *t = value(sum, wsum);
                    }
                }
            }
        }
    }
}

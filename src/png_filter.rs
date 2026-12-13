//! The PNG row filters (PNG §9.2, filter method 0) and the choice of one a row (§12.8): the least sum of
//! the filtered bytes as absolute values of signed ones; of equal sums the filter of the lowest number.

/// Filters the rows of one picture, from its top.
pub(crate) struct Filter {
    /// Bytes of a pixel: what "to the left" is away by.
    pixel: usize,
    /// The row above and the row, each behind one pixel of zeros. The row above the first is zeros.
    above: Vec<u8>,
    row: Vec<u8>,
    /// The best filtered row so far, and the one being tried, each behind its filter's number.
    best: Vec<u8>,
    trial: Vec<u8>,
}

impl Filter {
    /// For rows of `row` bytes, of pixels of `pixel` bytes.
    pub(crate) fn new(row: usize, pixel: usize) -> Filter {
        Filter {
            pixel,
            above: vec![0; pixel + row],
            row: vec![0; pixel + row],
            best: vec![0; 1 + row],
            trial: vec![0; 1 + row],
        }
    }

    /// The filter's number and the filtered bytes of the next row.
    pub(crate) fn row(&mut self, samples: &[u8]) -> &[u8] {
        std::mem::swap(&mut self.above, &mut self.row);
        for (to, s) in self.row.iter_mut().skip(self.pixel).zip(samples) {
            *to = *s;
        }
        let mut least = self.try_filter(0, |x, _, _, _| x);
        std::mem::swap(&mut self.best, &mut self.trial);
        let mut consider = |filter: &mut Filter, sum: u32| {
            if sum < least {
                least = sum;
                std::mem::swap(&mut filter.best, &mut filter.trial);
            }
        };
        let sum = self.try_filter(1, |x, a, _, _| x.wrapping_sub(a));
        consider(self, sum);
        let sum = self.try_filter(2, |x, _, b, _| x.wrapping_sub(b));
        consider(self, sum);
        let sum = self.try_filter(3, |x, a, b, _| x.wrapping_sub(average(a, b)));
        consider(self, sum);
        let sum = self.try_filter(4, |x, a, b, c| x.wrapping_sub(paeth(a, b, c)));
        consider(self, sum);
        &self.best
    }

    /// Filters the row into `trial` by `f` of a byte and its neighbours at the left, above and above
    /// left; returns the sum. A row is at most 20 000 pixels of 3 bytes, so 7 680 000 fits.
    #[inline(always)]
    fn try_filter(&mut self, number: u8, f: impl Fn(u8, u8, u8, u8) -> u8) -> u32 {
        let Some((tag, out)) = self.trial.split_first_mut() else {
            return u32::MAX;
        };
        *tag = number;
        let here = self.row.get(self.pixel..).unwrap_or_default();
        let up = self.above.get(self.pixel..).unwrap_or_default();
        // The left neighbours are the same rows, one pixel earlier. Slices of one length, no branch
        // and no checked arithmetic: the loop is made of vectors.
        let mut sum = 0u32;
        for ((((out, &x), &a), &b), &c) in out
            .iter_mut()
            .zip(here)
            .zip(&self.row)
            .zip(up)
            .zip(&self.above)
        {
            let v = f(x, a, b, c);
            *out = v;
            sum = sum.wrapping_add(u32::from(v.cast_signed().unsigned_abs()));
        }
        sum
    }
}

/// `(a + b) / 2` rounded down, in 8 bits.
#[inline(always)]
pub(crate) fn average(a: u8, b: u8) -> u8 {
    (a & b).wrapping_add((a ^ b) >> 1)
}

/// PNG's Paeth predictor of left, above and above left: the one nearest to `a + b - c`, and of equally
/// near ones the first in that order. In 8 bits.
#[inline(always)]
pub(crate) fn paeth(a: u8, b: u8, c: u8) -> u8 {
    // The distances: |p - a| = |b - c|, |p - b| = |a - c|, and |p - c| = |(a - c) + (b - c)|, the sum of
    // the two where they have one sign, else their difference. Past 255 it is over both.
    let to_a = b.abs_diff(c);
    let to_b = a.abs_diff(c);
    let to_c = if (a >= c) == (b >= c) {
        to_a.saturating_add(to_b)
    } else {
        to_a.abs_diff(to_b)
    };
    let nearer = if to_b <= to_c { b } else { c };
    if (to_a <= to_b) & (to_a <= to_c) {
        a
    } else {
        nearer
    }
}

//! One zlib stream that is all of its input and inflates to exactly a stated length: the strip of a
//! vector page (MDI-FORMAT §2) and tag 37686 (§13.1). Each caller holds the stated length to its own
//! cap of spec 0001 §8 before calling, and maps the [`Fault`] to its own report.

use flate2::{Decompress, FlushDecompress, Status};

/// What inflating adds to the output buffer at a time, at most: the buffer grows with what the stream
/// gives, never to the stated length on the stated word alone.
const GROW: usize = 1 << 20;
/// The most output a byte of deflate can give, rounded up (the best ratio is 1032 to 1).
const DEFLATE_RATIO: usize = 1032;

/// Why a stream is not one zlib stream of the stated length with nothing after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The output buffer could not be reserved.
    Memory,
    /// The stream is not valid deflate after `made` bytes of output.
    Fails { made: u64 },
    /// The stream gives more than the stated length.
    TooLong,
    /// The input ends before the stream does, after `made` bytes of output.
    Short { made: u64 },
    /// The stream ends after `made` bytes, not the stated length.
    Length { made: u64 },
    /// `extra` bytes follow the stream's end.
    Trailing { extra: u64 },
}

/// `packed` as one zlib stream of exactly `length` bytes inflated and nothing after it. The output
/// never holds more than `length + 1` bytes (the one more shows a stream that is too long).
pub(crate) fn inflate_exact(packed: &[u8], length: usize) -> Result<Vec<u8>, Fault> {
    let cap = length.saturating_add(1);
    let mut out: Vec<u8> = Vec::new();
    // One allocation, sized from the stated length (held to the caller's cap) and never past what
    // the stream can give: deflate's best ratio is about 1032 to 1. The step loop below is only for
    // what is left.
    let first = cap.min(
        packed
            .len()
            .saturating_mul(DEFLATE_RATIO)
            .saturating_add(64),
    );
    out.try_reserve_exact(first).map_err(|_| Fault::Memory)?;
    let mut z = Decompress::new(true);
    let mut status = Status::Ok;
    while status != Status::StreamEnd && out.len() < cap {
        if out.len() == out.capacity() {
            let room = (cap - out.len()).min(GROW.max(out.len()));
            out.try_reserve_exact(room).map_err(|_| Fault::Memory)?;
        }
        let (made, used) = (z.total_out(), z.total_in());
        let start = usize::try_from(used).unwrap_or(usize::MAX);
        let input = packed.get(start..).unwrap_or_default();
        status = z
            // `None`, not `Finish`: the output grows by steps, and miniz fails a `Finish` call
            // that a full buffer cut short (measured on 47 pages over 1 MiB).
            .decompress_vec(input, &mut out, FlushDecompress::None)
            .map_err(|_| Fault::Fails { made })?;
        if z.total_out() == made && z.total_in() == used && status != Status::StreamEnd {
            break;
        }
    }
    let (made, used) = (z.total_out(), z.total_in());
    if status != Status::StreamEnd {
        return Err(if out.len() >= cap {
            Fault::TooLong
        } else {
            Fault::Short { made }
        });
    }
    if made != length as u64 {
        return Err(Fault::Length { made });
    }
    if used != packed.len() as u64 {
        return Err(Fault::Trailing {
            extra: (packed.len() as u64).saturating_sub(used),
        });
    }
    Ok(out)
}

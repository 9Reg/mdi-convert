//! A `BPGR` stream encoder written from MDI-FORMAT §12 ("A `BPGR` stream"), the inverse of
//! `raster::bpgr`. It is built from the spec's words: for each plane it lists the values that are
//! already non-zero (the refinement bits) and the ones that are not (the runs), and a run word is
//! chosen by looking ahead in that list, where the decoder reads one word at a time.

use super::BitWriter;

/// The 20 header bytes: `u16 20`, `u16 110`, `BPGR`, `u32 2`, `u32 B`, `u32 count`.
pub fn head(planes: u32, count: u32) -> Vec<u8> {
    let mut h = Vec::new();
    h.extend(20u16.to_le_bytes());
    h.extend(110u16.to_le_bytes());
    h.extend(b"BPGR");
    h.extend(2u32.to_le_bytes());
    h.extend(planes.to_le_bytes());
    h.extend(count.to_le_bytes());
    h
}

/// A whole stream: the header, the byte equal to `planes`, then `bits` (padded as given).
pub fn with_bits(planes: u32, count: u32, bits: &[u8]) -> Vec<u8> {
    let mut s = head(planes, count);
    s.push(planes as u8);
    s.extend(bits);
    s
}

/// The stream of `values` in `planes` planes; every magnitude must be below 2^planes.
pub fn encode(values: &[i32], planes: u32) -> Vec<u8> {
    assert!(
        values
            .iter()
            .all(|v| u64::from(v.unsigned_abs()) < 1 << planes),
        "a magnitude does not fit {planes} planes"
    );
    let mut w = BitWriter::default();
    for p in (0..planes).rev() {
        // A value is already non-zero in plane p when a bit above p is set.
        let known = |v: i32| v.unsigned_abs() >> (p + 1) != 0;
        for &v in values.iter().filter(|&&v| known(v)) {
            w.put(u64::from((v.unsigned_abs() >> p) & 1), 1);
        }
        let zeros: Vec<i32> = values.iter().copied().filter(|&v| !known(v)).collect();
        let mut c = 8u32;
        let mut i = 0usize;
        while i < zeros.len() {
            let k = c >> 2;
            // The next zero value that turns on in this plane, counted from i.
            let next = zeros[i..].iter().position(|v| v.unsigned_abs() >> p == 1);
            match next {
                Some(r) if (r as u64) < 1 << k => {
                    w.put(1, 1);
                    w.put(u64::from(zeros[i + r] < 0), 1);
                    w.put(r as u64, k);
                    i += r + 1;
                    if k > 0 {
                        c = c.saturating_sub(5);
                    }
                }
                _ => {
                    w.put(0, 1);
                    i += 1 << k;
                    c += if k > 0 { 3 } else { 2 };
                }
            }
        }
        w.align();
    }
    with_bits(planes, values.len() as u32, &w.out)
}

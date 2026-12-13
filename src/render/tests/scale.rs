//! The area average (MDI-FORMAT §13.7): numbers worked by hand, the rule's words written out naively
//! and compared on random pictures, the extremes, the identity, the nearest mode.

use crate::enc::Rng;
use crate::render::scale::{Enlarge, ScaleError, Scaler};

/// Runs a whole picture of `w` x `h` RGB through a scaler: its rows out, and how many came from each
/// source row.
fn run(pic: &[u8], w: u32, h: u32, ow: u32, oh: u32, mode: Enlarge) -> (Vec<u8>, Vec<usize>) {
    let mut s = Scaler::new(w, h, ow, oh, mode).unwrap();
    let mut out = Vec::new();
    let mut per = Vec::new();
    for row in pic.chunks_exact(3 * w as usize) {
        s.push_row(row).unwrap();
        let mut n = 0;
        while let Some(r) = s.next_row() {
            assert_eq!(r.len(), 3 * ow as usize);
            out.extend_from_slice(r);
            n += 1;
        }
        per.push(n);
    }
    (out, per)
}

fn random(rng: &mut Rng, w: u32, h: u32) -> Vec<u8> {
    (0..3 * w * h).map(|_| rng.byte()).collect()
}

/// One direction by the rule's words, one channel: the weights of the pieces of every source pixel, a
/// whole one F, a cut one floor(o F / 65536) to the target before the edge and F less that after,
/// summed per target, then rounded.
fn naive_line(src: &[u8], n: usize) -> Vec<u8> {
    let nn = src.len() as u64;
    let s = nn * 65_536 / n as u64;
    let f = (1u64 << 32) / s;
    let mut sums = vec![0u64; n];
    for (j, &v) in src.iter().enumerate() {
        let (start, end) = (j as u64 * 65_536, (j as u64 + 1) * 65_536);
        // The target edges inside this pixel, then the pieces between consecutive cuts.
        let mut cuts = vec![start];
        for q in 1..=n as u64 {
            let e = q * s;
            if e > start && e < end {
                cuts.push(e);
            }
        }
        cuts.push(end);
        let used = n as u64 * s;
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a >= used {
                continue;
            }
            let q = (a / s) as usize;
            // Weight: F for the whole pixel; else the cumulative rule from the pixel's start.
            let cum = |x: u64| (x - start) * f / 65_536;
            let w = if a == start && b == end {
                f
            } else {
                cum(b) - cum(a)
            };
            sums[q] += w * u64::from(v);
        }
    }
    sums.iter().map(|&t| ((t + 32_768) >> 16) as u8).collect()
}

/// A picture by `naive_line`, x first (to 8 bits) and then y.
pub(super) fn naive(pic: &[u8], w: usize, h: usize, ow: usize, oh: usize) -> Vec<u8> {
    let mut mid = vec![0u8; 3 * ow * h];
    for y in 0..h {
        for c in 0..3 {
            let line: Vec<u8> = (0..w).map(|x| pic[3 * (y * w + x) + c]).collect();
            for (x, v) in naive_line(&line, ow).into_iter().enumerate() {
                mid[3 * (y * ow + x) + c] = v;
            }
        }
    }
    let mut out = vec![0u8; 3 * ow * oh];
    for x in 0..ow {
        for c in 0..3 {
            let line: Vec<u8> = (0..h).map(|y| mid[3 * (y * ow + x) + c]).collect();
            for (y, v) in naive_line(&line, oh).into_iter().enumerate() {
                out[3 * (y * ow + x) + c] = v;
            }
        }
    }
    out
}

#[test]
fn three_pixels_to_two_by_hand() {
    // s = 98304, F = 43690; pixel 1 is cut 32768 / 32768: weights 21845 each side.
    let (out, per) = run(
        &[100, 100, 100, 200, 200, 200, 50, 50, 50],
        3,
        1,
        2,
        1,
        Enlarge::Average,
    );
    assert_eq!(out, [133, 133, 133, 100, 100, 100]);
    assert_eq!(per, [1]);
}

#[test]
fn equal_size_is_copied() {
    let mut rng = Rng::new(1);
    for (w, h) in [(1, 1), (7, 5), (64, 3)] {
        let pic = random(&mut rng, w, h);
        for mode in [Enlarge::Average, Enlarge::Nearest] {
            let (out, per) = run(&pic, w, h, w, h, mode);
            assert_eq!(out, pic);
            assert!(per.iter().all(|&n| n == 1));
        }
    }
}

#[test]
fn reductions_match_the_rule_written_out() {
    let mut rng = Rng::new(2);
    for (w, h, ow, oh) in [
        (3, 3, 2, 2),
        (10, 7, 3, 4),
        (17, 13, 5, 1),
        (9, 9, 8, 8),
        (31, 5, 7, 5),
        (5, 31, 5, 3),
        (100, 100, 33, 17),
    ] {
        let pic = random(&mut rng, w, h);
        let (out, _) = run(&pic, w, h, ow, oh, Enlarge::Average);
        assert_eq!(
            out,
            naive(&pic, w as usize, h as usize, ow as usize, oh as usize),
            "{w}x{h} to {ow}x{oh}"
        );
    }
}

#[test]
fn enlargements_match_the_same_arithmetic() {
    let mut rng = Rng::new(3);
    for (w, h, ow, oh) in [
        (1, 1, 5, 4),
        (2, 3, 7, 5),
        (4, 4, 9, 6),
        (3, 5, 4, 20),
        (6, 2, 6, 9),
    ] {
        let pic = random(&mut rng, w, h);
        let (out, _) = run(&pic, w, h, ow, oh, Enlarge::Average);
        assert_eq!(
            out,
            naive(&pic, w as usize, h as usize, ow as usize, oh as usize),
            "{w}x{h} to {ow}x{oh}"
        );
    }
}

#[test]
fn a_flat_colour_stays_flat_where_the_rule_keeps_its_weights_whole() {
    // The weights of a direction sum to at most 65536 and to at least 65536 - r - 1 for a reduction of
    // r times (F is floor(2^32 / s)): up to 100 times the flat colour is exact, and at the extremes it
    // is flat and loses only what that bound says. 255 gives the largest sums: none may overflow.
    for v in [0u8, 128, 255] {
        for (w, h, ow, oh) in [
            (20_000, 2, 1, 1),
            (1, 1, 20_000, 3),
            (3, 1_000, 20_000, 1),
            (20_000, 1, 19_999, 2),
            (7, 7, 20_000, 1),
            (1, 3, 1, 20_000),
            (100, 100, 1, 1),
            (99, 5, 1, 5),
        ] {
            let pic = vec![v; 3 * (w * h) as usize];
            let (out, _) = run(&pic, w, h, ow, oh, Enlarge::Average);
            assert_eq!(out.len(), 3 * (ow * oh) as usize);
            let r = u32::max(w / ow, h / oh) + 1;
            let least = u32::from(v) - (u32::from(v) * 2 * r).div_ceil(65_536).min(u32::from(v));
            assert!(
                out.iter()
                    .all(|&b| u32::from(b) >= least.saturating_sub(1) && b <= v && b == out[0]),
                "{v}: {w}x{h} to {ow}x{oh}: {:?}",
                &out[..3]
            );
            if r <= 101 {
                assert!(out.iter().all(|&b| b == v), "{v}: {w}x{h} to {ow}x{oh}");
            }
        }
    }
}

#[test]
fn twenty_thousand_to_one_averages_the_row() {
    let w = 20_000u32;
    let mut pic = Vec::new();
    for x in 0..w {
        let v = if x % 2 == 0 { 0u8 } else { 255 };
        pic.extend_from_slice(&[v, v, v]);
    }
    let (out, per) = run(&pic, w, 1, 1, 1, Enlarge::Average);
    assert_eq!(per, [1]);
    // Half 255 is 127.5. F = floor(2^32 / s) is 3 here, so the weights sum to 60,000 of 65,536 (117 by
    // the old rule); the shortfall is over 128, so the sum is divided by the weights': (2 x 255 x 10,000
    // x 3 + 60,000) / 120,000 = 128 (ruled by 9Reg, 2026-12-10).
    assert_eq!(out[0], 128);
    assert_eq!(out[0], out[1]);
    assert_eq!(out[1], out[2]);
}

#[test]
fn one_to_twenty_thousand_gives_each_target_its_pixel_or_a_mean_of_two() {
    let pic = [10u8, 20, 30, 250, 240, 230];
    let (out, per) = run(&pic, 2, 1, 20_000, 1, Enlarge::Average);
    assert_eq!(per, [1]);
    assert_eq!(out.len(), 60_000);
    // The first and last pixels are the pictures' own; between them values only rise.
    assert_eq!(&out[..3], &[10, 20, 30]);
    assert_eq!(&out[out.len() - 3..], &[250, 240, 230]);
    assert!(
        out.chunks_exact(3)
            .collect::<Vec<_>>()
            .windows(2)
            .all(|p| p[0][0] <= p[1][0])
    );
}

#[test]
fn a_tall_picture_gives_its_rows_when_they_are_done() {
    // 6 rows to 2: the first target row is done on the third source row, the second on the sixth.
    let pic = vec![9u8; 3 * 6];
    let (_, per) = run(&pic, 1, 6, 1, 2, Enlarge::Average);
    assert_eq!(per, [0, 0, 1, 0, 0, 1]);
    // 1 row to 3: all three at once.
    let (_, per) = run(&[9, 9, 9], 1, 1, 1, 3, Enlarge::Average);
    assert_eq!(per, [3]);
    // 5 rows to 2: s = 163840, so the first target ends in the third row's second half.
    let (_, per) = run(&[9u8; 15], 1, 5, 1, 2, Enlarge::Average);
    assert_eq!(per.iter().sum::<usize>(), 2);
}

#[test]
fn nearest_takes_the_sample_of_the_rule_where_enlarged() {
    // 2 to 5: floor((2q + 1) 2 / 10) = 0, 0, 1, 1, 1.
    let pic = [1u8, 1, 1, 2, 2, 2];
    let (out, _) = run(&pic, 2, 1, 5, 1, Enlarge::Nearest);
    assert_eq!(out, [1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2]);
    // The same in y, rows one after the other.
    let pic = [1u8, 1, 1, 2, 2, 2];
    let (out, per) = run(&pic, 1, 2, 1, 5, Enlarge::Nearest);
    assert_eq!(out, [1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2]);
    assert_eq!(per, [2, 3]);
    // Average mode is the mean of two there, not a sample: the middle target differs.
    let (avg, _) = run(&[0, 0, 0, 255, 255, 255], 2, 1, 3, 1, Enlarge::Average);
    let (near, _) = run(&[0, 0, 0, 255, 255, 255], 2, 1, 3, 1, Enlarge::Nearest);
    assert_eq!(near, [0, 0, 0, 255, 255, 255, 255, 255, 255]);
    assert_ne!(avg, near);
}

#[test]
fn nearest_keeps_the_average_in_the_other_direction() {
    // x enlarged 2 to 4 (nearest), y reduced 4 to 2 (averaged): the same as the two passes by hand.
    let mut rng = Rng::new(4);
    let pic = random(&mut rng, 2, 4);
    let (out, _) = run(&pic, 2, 4, 4, 2, Enlarge::Nearest);
    // The x pass by the nearest rule: 2 to 4 is source 0, 0, 1, 1.
    let mut wide = Vec::new();
    for row in pic.chunks_exact(6) {
        for src in [0usize, 0, 1, 1] {
            wide.extend_from_slice(&row[3 * src..3 * src + 3]);
        }
    }
    let (expect, _) = run(&wide, 4, 4, 4, 2, Enlarge::Average);
    assert_eq!(out, expect);
}

#[test]
fn reductions_are_the_same_in_both_modes() {
    let mut rng = Rng::new(6);
    let pic = random(&mut rng, 23, 19);
    let a = run(&pic, 23, 19, 9, 5, Enlarge::Average).0;
    let n = run(&pic, 23, 19, 9, 5, Enlarge::Nearest).0;
    assert_eq!(a, n);
}

#[test]
fn what_the_scaler_refuses() {
    assert_eq!(
        Scaler::new(0, 1, 1, 1, Enlarge::Average).err(),
        Some(ScaleError::Size)
    );
    assert_eq!(
        Scaler::new(1, 1, 0, 1, Enlarge::Average).err(),
        Some(ScaleError::Size)
    );
    assert_eq!(
        Scaler::new(1, 1, 1, 0, Enlarge::Average).err(),
        Some(ScaleError::Size)
    );
    // An enlargement past 65,536 times has no weight: refused, not divided by zero.
    assert_eq!(
        Scaler::new(1, 1, 70_000, 1, Enlarge::Average).err(),
        Some(ScaleError::Size)
    );
    assert!(Scaler::new(u32::MAX, u32::MAX, 1, 1, Enlarge::Average).is_ok());
    let mut s = Scaler::new(2, 2, 1, 1, Enlarge::Average).unwrap();
    assert!(matches!(s.push_row(&[0; 5]), Err(ScaleError::Bug(_))));
    s.push_row(&[0; 6]).unwrap();
    // A second row before the first was drained.
    assert!(matches!(s.push_row(&[0; 6]), Err(ScaleError::Bug(_))));
    while s.next_row().is_some() {}
    s.push_row(&[0; 6]).unwrap();
    while s.next_row().is_some() {}
    assert!(matches!(s.push_row(&[0; 6]), Err(ScaleError::Bug(_))));
}

/// The weighting as it was before 9Reg's ruling of 2026-12-10 (a private copy, the test's oracle): one
/// channel of a line of `n_in` samples read at `stride`, to `n` targets, each (sum + 32768) >> 16.
fn old_line(src: &[u8], stride: usize, n_in: usize, n: usize) -> Vec<u8> {
    let s = n_in as u64 * 65_536 / n as u64;
    let f = (1u64 << 32) / s;
    (0..n as u64)
        .map(|q| {
            let (lo, hi) = (q * s, q * s + s);
            let mut sum = 0u64;
            let mut j = lo >> 16;
            while j * 65_536 < hi {
                let base = j * 65_536;
                let (a, b) = (lo.max(base), hi.min(base + 65_536));
                let w = (((b - base) * f) >> 16) - (((a - base) * f) >> 16);
                sum += w * u64::from(src[j as usize * stride]);
                j += 1;
            }
            ((sum + 32_768) >> 16) as u8
        })
        .collect()
}

/// A whole picture by `old_line`, x then y, all channels.
fn old_rule(pic: &[u8], w: usize, h: usize, ow: usize, oh: usize) -> Vec<u8> {
    let mut mid = vec![0u8; 3 * ow * h];
    for y in 0..h {
        for c in 0..3 {
            let row = &pic[3 * y * w + c..];
            for (x, v) in old_line(row, 3, w, ow).into_iter().enumerate() {
                mid[3 * (y * ow + x) + c] = v;
            }
        }
    }
    let mut out = vec![0u8; 3 * ow * oh];
    for x in 0..ow {
        for c in 0..3 {
            let col = &mid[3 * x + c..];
            for (y, v) in old_line(col, 3 * ow, h, oh).into_iter().enumerate() {
                out[3 * (y * ow + x) + c] = v;
            }
        }
    }
    out
}

#[test]
fn a_uniform_value_is_exact_at_every_reduction_on_both_axes() {
    for v in [0u8, 128, 255] {
        for r in [1u32, 2, 100, 2_000, 20_000] {
            for (w, h) in [(r, 1), (1, r), (r, 3), (3, r)] {
                let pic = vec![v; 3 * (w * h) as usize];
                let (ow, oh) = (w.div_ceil(r), h.div_ceil(r));
                let (out, _) = run(&pic, w, h, ow, oh, Enlarge::Average);
                assert_eq!(out.len(), 3 * (ow * oh) as usize);
                assert!(out.iter().all(|&b| b == v), "{v}: {w}x{h} to {ow}x{oh}");
            }
        }
    }
}

#[test]
fn the_keys_sizes_give_the_old_rules_samples() {
    let (w, h, ow, oh) = (912u32, 1216u32, 438u32, 558u32);
    let mut rng = Rng::new(0x6b65_7931);
    let pic = random(&mut rng, w, h);
    let (out, _) = run(&pic, w, h, ow, oh, Enlarge::Average);
    let old = old_rule(&pic, w as usize, h as usize, ow as usize, oh as usize);
    assert_eq!(out.len(), 3 * 438 * 558);
    assert_eq!(out.len(), 733_212);
    assert_eq!(out, old);
}

/// The N for which one target of N pixels has the weight sum 65536 - `shortfall`: N F = N floor(65536 / N)
/// = 65536 - (65536 mod N).
fn n_with_shortfall(shortfall: u32) -> u32 {
    (shortfall + 1..=65_536)
        .find(|n| 65_536 % n == shortfall)
        .unwrap()
}

#[test]
fn a_shortfall_of_128_keeps_the_old_rule_and_129_is_divided() {
    let n128 = n_with_shortfall(128);
    let n129 = n_with_shortfall(129);
    let mut rng = Rng::new(0x1280_0129);
    for (n, divided) in [(n128, false), (n129, true)] {
        for along_x in [true, false] {
            let (w, h) = if along_x { (n, 1) } else { (1, n) };
            // Random samples: at 128 the old rule's, bit for bit.
            let pic = random(&mut rng, w, h);
            let (out, _) = run(&pic, w, h, 1, 1, Enlarge::Average);
            let old = old_rule(&pic, w as usize, h as usize, 1, 1);
            if !divided {
                assert_eq!(out, old, "N = {n}");
            }
            // 255 throughout: the old rule loses 1 at 129 (255 x 129 > 32768), the divided value does not.
            let white = vec![255u8; 3 * n as usize];
            let (out, _) = run(&white, w, h, 1, 1, Enlarge::Average);
            let old = old_rule(&white, w as usize, h as usize, 1, 1);
            assert_eq!(old, vec![if divided { 254 } else { 255 }; 3], "N = {n}");
            assert_eq!(out, vec![255; 3], "N = {n}");
        }
    }
}

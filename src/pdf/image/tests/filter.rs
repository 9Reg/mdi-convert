//! The filters, and the choice of one a row, against the rule written out naively.

use super::read::{self, predicted, read_with_filters};
use super::{Look, encode, samples};
use crate::enc::Rng;
use crate::pdf::{Budget, ImageFormat};
use crate::png_filter::{Filter, average, paeth};

/// The five sums of a row of pixels of `pixel` bytes, by the rule's words.
fn sums(pixel: usize, above: &[u8], row: &[u8]) -> [u32; 5] {
    [0, 1, 2, 3, 4].map(|filter| {
        (0..row.len())
            .map(|x| {
                let left = |line: &[u8]| if x >= pixel { line[x - pixel] } else { 0 };
                let v = row[x].wrapping_sub(predicted(filter, left(row), above[x], left(above)));
                if v < 128 {
                    u32::from(v)
                } else {
                    256 - u32::from(v)
                }
            })
            .sum()
    })
}

/// The first filter of the least sum.
fn chosen(sums: [u32; 5]) -> u8 {
    let least = *sums.iter().min().unwrap();
    sums.iter().position(|s| *s == least).unwrap() as u8
}

/// Every row's filter is the rule's; returns how often each was chosen.
fn check(pixel: usize, stride: usize, samples: &[u8]) -> [u32; 5] {
    let mut filter = Filter::new(stride, pixel);
    let mut above = vec![0; stride];
    let mut count = [0; 5];
    for row in samples.chunks_exact(stride) {
        let want = chosen(sums(pixel, &above, row));
        let filtered = filter.row(row);
        assert_eq!(filtered[0], want);
        for (x, v) in filtered[1..].iter().enumerate() {
            let left = |line: &[u8]| if x >= pixel { line[x - pixel] } else { 0 };
            let p = predicted(want, left(row), above[x], left(&above));
            assert_eq!(*v, row[x].wrapping_sub(p), "byte {x}");
        }
        count[usize::from(want)] += 1;
        above = row.to_vec();
    }
    count
}

#[test]
fn average_and_paeth_are_png_s_for_every_byte() {
    for a in 0..=255 {
        for b in 0..=255 {
            assert_eq!(average(a, b), predicted(3, a, b, 0));
            for c in 0..=255 {
                assert_eq!(paeth(a, b, c), read::paeth(a, b, c), "{a} {b} {c}");
            }
        }
    }
}

#[test]
fn each_filter_is_chosen_where_its_sum_is_least() {
    for pixel in [1, 3] {
        for width in [1usize, 2, 15, 16, 17, 100] {
            let stride = width * pixel;
            let mut rng = Rng::new(stride as u64);
            let mut picture = Vec::new();
            let mut total = [0; 5];
            // 400 rows, each made to suit one filter: by it from noise of few values.
            for y in 0..400 {
                let suits = (y / 4 % 5) as u8;
                let above: Vec<u8> = match y {
                    0 => vec![0; stride],
                    _ => picture[(y - 1) * stride..].to_vec(),
                };
                let mut row: Vec<u8> = Vec::new();
                for x in 0..stride {
                    let left = |line: &[u8]| if x >= pixel { line[x - pixel] } else { 0 };
                    let p = predicted(suits, left(&row), above[x], left(&above));
                    let noise = rng.below(5) as u8;
                    row.push(p.wrapping_add(noise.wrapping_sub(2)));
                }
                if y % 20 == 19 {
                    // Noise, so that the rows below are not all alike.
                    row.fill_with(|| rng.byte());
                }
                picture.extend_from_slice(&row);
            }
            for (sum, n) in total.iter_mut().zip(check(pixel, stride, &picture)) {
                *sum += n;
            }
            if width >= 15 {
                assert!(total.iter().all(|n| *n > 0), "{pixel} {width} {total:?}");
            }
        }
    }
}

#[test]
fn the_choice_is_the_rule_s_on_noise_slopes_and_flat_rows() {
    for pixel in [1, 3] {
        for width in [1, 3, 64, 501] {
            for look in [Look::Flat(0), Look::Flat(130), Look::Noise, Look::Scan] {
                check(
                    pixel,
                    width * pixel,
                    &samples(look, 3, width * pixel, 40, pixel),
                );
            }
        }
    }
}

#[test]
fn of_equal_sums_the_lowest_number_is_chosen() {
    // Rows of grey: the sums, by hand, are equal for the filters named, and the first is chosen.
    type Case<'a> = (&'a [&'a [u8]], u8, &'a [usize]);
    let cases: [Case<'_>; 6] = [
        // All zeros: every filter gives zeros.
        (&[&[0, 0, 0]], 0, &[0, 1, 2, 3, 4]),
        // The first row: up is none, Paeth is sub.
        (&[&[10, 10, 10]], 1, &[1, 4]),
        (&[&[200, 0, 0]], 0, &[0, 2]),
        // Equal to the row above, flat: up and Paeth give zeros.
        (&[&[50, 51, 52], &[50, 51, 52]], 2, &[2, 4]),
        // Sub and up alike, average and Paeth worse.
        (&[&[0, 9, 0], &[0, 0, 9]], 0, &[0, 1]),
        // 128 is 128, not 127 nor 0.
        (&[&[128, 128, 128]], 1, &[1, 4]),
    ];
    for (rows, want, equal) in cases {
        let width = rows[0].len();
        let mut filter = Filter::new(width, 1);
        let mut above = vec![0; width];
        let mut last = (9, [0; 5]);
        for row in rows {
            last = (filter.row(row)[0], sums(1, &above, row));
            above = row.to_vec();
        }
        let least = *last.1.iter().min().unwrap();
        let ties: Vec<usize> = (0..5).filter(|f| last.1[*f] == least).collect();
        assert_eq!((last.0, &ties[..]), (want, equal), "{rows:?} {:?}", last.1);
    }
}

#[test]
fn the_filters_of_a_picture_are_in_its_stream() {
    let grey = samples(Look::Scan, 8, 200, 60, 1);
    let stream = encode(ImageFormat::Grey8, 200, &grey, &mut Budget::new()).unwrap();
    let (read, filters) = read_with_filters(&stream);
    assert!(read == grey);
    let mut above = vec![0; 200];
    for (row, filter) in grey.chunks(200).zip(&filters) {
        assert_eq!(*filter, chosen(sums(1, &above, row)));
        above = row.to_vec();
    }
    assert!(filters.iter().any(|f| *f == filters[0]) && filters.iter().any(|f| *f != filters[0]));
}

#[test]
fn the_widest_row_s_sum_fits() {
    // 20 000 RGB pixels of 128: the largest sum of filter 0, and no other filter's row.
    let row = vec![128; 60_000];
    let mut filter = Filter::new(60_000, 3);
    assert_eq!(filter.row(&row)[0], 1);
    assert_eq!(sums(3, &vec![0; 60_000], &row)[0], 7_680_000);
    assert_eq!(filter.row(&row)[0], 2);
}

#[test]
fn the_widest_row_s_sum_is_not_cut() {
    // Pixels of 80 and 120 in turn: none and up 6 000 000 (over 2^22), sub and Paeth 2 400 040,
    // average about 3 000 000.
    let row: Vec<u8> = (0..60_000)
        .map(|x| if x / 3 % 2 == 0 { 80 } else { 120 })
        .collect();
    let mut filter = Filter::new(60_000, 3);
    assert_eq!(filter.row(&row)[0], 1);
}

#[test]
fn the_widest_rows_read_back() {
    for (format, pixel) in [(ImageFormat::Rgb8, 3), (ImageFormat::Grey8, 1)] {
        // A row of noise, and one that Paeth fits best.
        let stride = 20_000 * pixel;
        let mut want = samples(Look::Noise, 4, stride, 1, pixel);
        for x in 0..stride {
            let (a, c) = match x.checked_sub(pixel) {
                Some(left) => (want[stride + left], want[left]),
                None => (0, 0),
            };
            want.push(read::paeth(a, want[x], c).wrapping_add((x % 3) as u8));
        }
        let stream = encode(format, 20_000, &want, &mut Budget::new()).unwrap();
        let (read, filters) = read_with_filters(&stream);
        assert!(read == want && filters[1] == 4, "{filters:?}");
    }
}

#[test]
fn a_byte_of_minus_128_counts_128_in_the_sum() {
    // Raw, 1 + 128 = 129 is more than sub's 1 + 127 = 128; with 128 counted as 127 they tie and the
    // lower number, raw, would be chosen.
    let row = [1, 128];
    assert_eq!(sums(1, &[0, 0], &row)[..2], [129, 128]);
    assert_eq!(Filter::new(2, 1).row(&row)[0], 1);
    // The same through the rule on every row of three from the bytes around the sign.
    let around = [0u8, 1, 127, 128, 129, 255];
    for a in around {
        for b in around {
            for c in around {
                check(1, 3, &[a, b, c]);
            }
        }
    }
}

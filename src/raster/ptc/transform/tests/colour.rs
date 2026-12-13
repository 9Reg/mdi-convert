//! The upsampling and the colour, on numbers worked out by hand.

use crate::raster::ptc::transform::colour::{Upsampler, grey_row, rgb_row};

fn upsampled(chroma: &[i32], width: usize) -> Vec<i32> {
    Upsampler::new(width).upsample(chroma).to_vec()
}

#[test]
fn a_chroma_row_is_drawn_on_twice_as_many_pixels() {
    // (3 x 10 + 10 + 2) >> 2 = 10; (30 + 25 + 2) >> 2 = 14; (75 + 10 + 2) >> 2 = 21;
    // (75 - 4 + 2) >> 2 = 18; (-12 + 25 + 2) >> 2 = 3; (-12 - 4 + 2) >> 2 = -14 >> 2 = -4.
    assert_eq!(upsampled(&[10, 25, -4], 6), [10, 14, 21, 18, 3, -4]);
}

#[test]
fn the_last_pixel_of_an_odd_row_is_the_last_sample() {
    // Five pixels: two samples, 25 the last, though a third is there.
    assert_eq!(upsampled(&[10, 25, -4], 5), [10, 14, 21, 25, 25]);
}

#[test]
fn spare_chroma_columns_are_cut_before_they_are_mixed() {
    assert_eq!(upsampled(&[10, 25, -4, 99], 4), [10, 14, 21, 25]);
}

#[test]
fn one_chroma_column_is_both_ends() {
    assert_eq!(upsampled(&[-7, 50], 2), [-7, -7]);
    assert_eq!(upsampled(&[-7, 50], 3), [-7, -7, -7]);
}

#[test]
fn a_quarter_is_rounded_to_nearest_with_ties_up() {
    // Over 4: 1 + 2, 3 + 2 (and 3 + 1 + 2 at the end); 2 + 2, 6 + 2; -1 + 2, -3 + 2; -2 + 2, -6 + 2;
    // -3 + 2, -9 + 2.
    assert_eq!(upsampled(&[0, 1], 4), [0, 0, 1, 1]);
    assert_eq!(upsampled(&[0, 2], 4), [0, 1, 2, 2]);
    assert_eq!(upsampled(&[0, -1], 4), [0, 0, -1, -1]);
    assert_eq!(upsampled(&[0, -2], 4), [0, 0, -1, -2]);
    assert_eq!(upsampled(&[0, -3], 4), [0, -1, -2, -3]);
}

#[test]
fn an_upsampler_forgets_the_row_before() {
    let mut up = Upsampler::new(5);
    assert_eq!(up.upsample(&[900, -900, 3]), [900, 450, -450, -900, -900]);
    assert_eq!(up.upsample(&[10, 25, -4]), [10, 14, 21, 25, 25]);
}

#[test]
fn values_at_the_cap_do_not_overflow() {
    let cap = 1 << 28;
    assert_eq!(upsampled(&[cap, cap], 4), [cap; 4]);
    assert_eq!(upsampled(&[-cap, -cap], 4), [-cap; 4]);
    let mut pixel = [7; 3];
    for (y, co, cg, to) in [
        (cap, cap, cap, [255, 255, 0]),
        (cap, cap, -cap, [255, 128, 255]),
        (cap, -cap, cap, [0, 255, 255]),
        (-cap, cap, cap, [0, 128, 0]),
        (-cap, cap, -cap, [255, 0, 0]),
        (-cap, -cap, cap, [0, 128, 0]),
        (-cap, -cap, -cap, [0, 0, 255]),
    ] {
        rgb_row(&[y], &[co], &[cg], &mut pixel);
        assert_eq!(pixel, to, "{y} {co} {cg}");
    }
}

#[test]
fn a_pixel_s_colour_from_its_three_values() {
    let mut pixels = [0; 6];
    // R = 1000 + 300 - 200 = 1100 (4.3: 132), G = 1000 + 200 = 1200 (4.7: 132),
    // B = 1000 - 300 - 200 = 500 (1.95: 129). R = -600 - 513 + 256 = -857 (-3.3: -4, 124),
    // G = -600 - 256 = -856 (124), B = -600 + 513 + 256 = 169 (0: 128).
    rgb_row(&[1000, -600], &[300, -513], &[200, -256], &mut pixels);
    assert_eq!(pixels, [132, 132, 129, 124, 124, 128]);
}

#[test]
fn a_level_is_floored_and_clipped_once() {
    let mut pixels = [9; 10];
    grey_row(
        &[
            0, 255, 256, -1, -256, -257, 32_511, 32_512, -32_768, -32_769,
        ],
        &mut pixels,
    );
    assert_eq!(pixels, [128, 128, 129, 127, 127, 126, 254, 255, 0, 0]);
    // Past the range on the way, in it at the end: Y + Co is over 255, less Cg it is not.
    let mut pixel = [0; 3];
    rgb_row(&[30_000], &[30_000], &[30_000], &mut pixel);
    assert_eq!(pixel, [245, 255, 10]);
}

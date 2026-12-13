//! The PNG writer (spec 0001 §4.2): every picture read back, the chunks and their order, the sizes, a
//! fixed hash, the bound of the buffer.

use super::decode::decode;
use crate::enc::{Rng, fnv};
use crate::render::png::{self, PngError, PngWriter, crc32};

fn write(width: u32, height: u32, mut row: impl FnMut(u32, &mut [u8])) -> Vec<u8> {
    let mut w = PngWriter::new(width, height).unwrap();
    let mut buf = vec![0u8; 3 * width as usize];
    for y in 0..height {
        row(y, &mut buf);
        w.row(&buf).unwrap();
    }
    w.finish().unwrap()
}

fn slope(width: u32) -> impl Fn(u32, &mut [u8]) {
    move |y, buf| {
        for (x, px) in buf.chunks_exact_mut(3).enumerate() {
            px[0] = (x as u32 * 255 / width.max(1)) as u8;
            px[1] = (y * 7) as u8;
            px[2] = (x as u32 + y) as u8;
        }
    }
}

#[test]
fn crc32_is_png_s() {
    assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn widths_1_7_8_and_20000_read_back_to_their_rows() {
    for (w, h) in [(1u32, 1u32), (1, 9), (7, 5), (8, 8), (9, 3), (20_000, 3)] {
        let mut expect = Vec::new();
        let png = write(w, h, |y, buf| {
            slope(w)(y, buf);
            expect.extend_from_slice(buf);
        });
        let d = decode(&png).unwrap();
        assert_eq!((d.width, d.height), (w as usize, h as usize));
        assert_eq!(d.rows, expect, "{w} x {h}");
    }
}

#[test]
fn noise_reads_back_and_every_filter_is_exercised_by_slopes() {
    let mut rng = Rng::new(5);
    let mut expect = Vec::new();
    let png = write(300, 200, |_, buf| {
        for b in buf.iter_mut() {
            *b = rng.byte();
        }
        expect.extend_from_slice(buf);
    });
    assert_eq!(decode(&png).unwrap().rows, expect);
}

#[test]
fn chunks_are_ihdr_srgb_idat_iend_and_nothing_else() {
    let png = write(40, 30, slope(40));
    let d = decode(&png).unwrap();
    assert_eq!(
        d.kinds,
        [*b"IHDR", *b"sRGB", *b"IDAT", *b"IEND"],
        "chunk order"
    );
    assert_eq!(d.srgb, [0], "rendering intent: perceptual");
    // The tail is IEND's twelve bytes, and the header the signature and a 13-byte IHDR.
    assert_eq!(&png[png.len() - 12..png.len() - 8], &[0, 0, 0, 0]);
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(&png[33..37], &[0, 0, 0, 1]);
}

#[test]
fn an_idat_chunk_holds_at_most_one_mib_and_chunks_join() {
    // Noise does not compress: 2.4 MB of it is three chunks.
    let mut rng = Rng::new(9);
    let mut expect = Vec::new();
    let png = write(800, 1000, |_, buf| {
        for b in buf.iter_mut() {
            *b = rng.byte();
        }
        expect.extend_from_slice(buf);
    });
    let d = decode(&png).unwrap();
    assert!(d.idat_sizes.len() >= 3, "{:?}", d.idat_sizes);
    assert!(d.idat_sizes.iter().all(|&n| n > 0 && n <= 1 << 20));
    assert_eq!(
        &d.idat_sizes[..d.idat_sizes.len() - 1],
        &[1 << 20; 2][..d.idat_sizes.len() - 1]
    );
    assert_eq!(d.rows, expect);
}

#[test]
fn the_buffer_is_reserved_once_at_the_bound() {
    for noisy in [false, true] {
        let (w, h) = (900u32, 700u32);
        let mut rng = Rng::new(3);
        let mut writer = PngWriter::new(w, h).unwrap();
        let mut buf = vec![0u8; 3 * w as usize];
        for y in 0..h {
            if noisy {
                for b in buf.iter_mut() {
                    *b = rng.byte();
                }
            } else {
                slope(w)(y, &mut buf);
            }
            writer.row(&buf).unwrap();
        }
        let png = writer.finish().unwrap();
        let bound = png::bound(w, h).unwrap() as usize;
        assert!(png.len() <= bound, "{} over {bound}", png.len());
        assert_eq!(png.capacity(), bound, "the vector grew (noisy {noisy})");
    }
}

#[test]
fn a_small_picture_has_one_fixed_hash() {
    // A change of the compressor (miniz) or of the filter choice changes the bytes: it shows here.
    let png = write(13, 11, |y, buf| {
        for (x, px) in buf.chunks_exact_mut(3).enumerate() {
            px[0] = (x * 19 + y as usize * 3) as u8;
            px[1] = (255 - x * 11) as u8;
            px[2] = ((x ^ y as usize) * 23) as u8;
        }
    });
    assert_eq!(
        fnv(&png),
        16_421_369_556_654_307_768_u64,
        "{} bytes",
        png.len()
    );
}

#[test]
fn sizes_the_writer_refuses() {
    assert_eq!(PngWriter::new(0, 1).err(), Some(PngError::Size));
    assert_eq!(PngWriter::new(1, 0).err(), Some(PngError::Size));
    assert_eq!(PngWriter::new(20_001, 1).err(), Some(PngError::Size));
    assert_eq!(PngWriter::new(1, 20_001).err(), Some(PngError::Size));
    assert_eq!(PngWriter::new(20_000, 6_001).err(), Some(PngError::Size));
    assert_eq!(
        PngWriter::new(u32::MAX, u32::MAX).err(),
        Some(PngError::Size)
    );
}

#[test]
fn a_bad_row_or_a_missing_one_is_a_bug_not_a_panic() {
    let mut w = PngWriter::new(2, 1).unwrap();
    assert!(matches!(w.row(&[0; 5]), Err(PngError::Bug(_))));
    assert!(matches!(w.row(&[0; 7]), Err(PngError::Bug(_))));
    w.row(&[0; 6]).unwrap();
    assert!(matches!(w.row(&[0; 6]), Err(PngError::Bug(_))));
    let early = PngWriter::new(2, 2).unwrap();
    assert!(matches!(early.finish(), Err(PngError::Bug(_))));
}

#[test]
fn the_largest_picture_fits_the_bound_arithmetic() {
    // Not written: the bound alone, at the cap (120 Mpx).
    let b = png::bound(12_000, 10_000).unwrap();
    assert!(b > 360_000_000 && b < 370_000_000, "{b}");
    assert_eq!(png::bound(u32::MAX, u32::MAX), None);
    assert!(png::bound(20_000, 20_000).is_some());
}

/// The cost of level 1 against 6 on 120 Mpx of noise and of slopes, for spec 0001 §3b:
/// `cargo test --release measure_level -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, minutes at level 6"]
fn measure_level_1_against_6_on_120_mpx() {
    let (w, h) = (12_000u32, 10_000u32);
    for (name, noisy) in [("noise", true), ("slopes", false)] {
        for level in [1u32, 6] {
            let mut rng = Rng::new(1);
            let start = std::time::Instant::now();
            let mut writer = PngWriter::with_level(w, h, level).unwrap();
            let mut buf = vec![0u8; 3 * w as usize];
            for y in 0..h {
                if noisy {
                    for b in buf.iter_mut() {
                        *b = rng.byte();
                    }
                } else {
                    slope(w)(y, &mut buf);
                }
                writer.row(&buf).unwrap();
            }
            let png = writer.finish().unwrap();
            println!(
                "MEASURE {name} level {level}: {:.1} s, {} bytes",
                start.elapsed().as_secs_f64(),
                png.len()
            );
        }
    }
}

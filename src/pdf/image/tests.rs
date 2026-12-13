//! Picture streams, read back by a reader of their own ([`read`]). No real data: every picture is made
//! up.

mod filter;
mod media;
mod read;

use super::*;
use crate::enc::{Rng, fnv};
use crate::raster::decode_ptc;
use crate::raster::ptc_tests::page;
use crate::raster::ptc_tests::reference::{full, random_symbols, strip_of};
use crate::refusal::Code;
use read::{inflate, read};

const FORMATS: [ImageFormat; 3] = [ImageFormat::Rgb8, ImageFormat::Grey8, ImageFormat::Bilevel];
const QUANTISER: u32 = 0xd567;

/// What a made-up picture's samples are.
#[derive(Clone, Copy, Debug)]
enum Look {
    Flat(u8),
    Noise,
    /// Slopes, with a little noise: the samples a scan has.
    Scan,
}

/// A made-up picture's samples, `stride` bytes a row of pixels of `pixel` bytes.
fn samples(look: Look, seed: u64, stride: usize, height: usize, pixel: usize) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    (0..height)
        .flat_map(|y| (0..stride).map(move |x| (x, y)))
        .map(|(x, y)| match look {
            Look::Flat(v) => v,
            Look::Noise => rng.byte(),
            Look::Scan => {
                let slope = (x / pixel) / 3 + y / 2 + 40 * (x % pixel);
                (slope as u8).wrapping_add((rng.below(4)) as u8)
            }
        })
        .collect()
}

/// Encodes 8-bit samples given as rows.
fn encode(
    format: ImageFormat,
    width: u32,
    samples: &[u8],
    budget: &mut Budget,
) -> Result<ImageStream, EncodeError> {
    let stride = format.row_bytes(width);
    let height = (samples.len() / stride) as u32;
    let mut encoder = Encoder::new(format, width, height, budget);
    for row in samples.chunks_exact(stride) {
        encoder.row(row)?;
    }
    encoder.finish(budget)
}

/// A bitmap of random bits, its pad bits 0 as the decoders leave them.
fn bitmap(seed: u64, width: u32, height: u32) -> Bitmap {
    let mut rng = Rng::new(seed);
    let mut bitmap = Bitmap::new(width, height).unwrap();
    let stride = bitmap.stride();
    for row in bitmap.data_mut().chunks_exact_mut(stride) {
        row.fill_with(|| rng.byte());
        row[stride - 1] &= (0xFF00u16 >> ((width - 1) % 8 + 1)) as u8;
    }
    bitmap
}

#[test]
fn eight_bit_pictures_read_back_to_their_samples() {
    let mut seed = 0;
    for (format, pixel) in [(ImageFormat::Rgb8, 3), (ImageFormat::Grey8, 1)] {
        for width in (1..=17).chain([63, 64, 65, 255, 1000]) {
            for height in [1, 2, 3, 5, 33] {
                for look in [Look::Flat(0), Look::Flat(255), Look::Noise, Look::Scan] {
                    seed += 1;
                    let stride = format.row_bytes(width);
                    let want = samples(look, seed, stride, height, pixel);
                    let stream = encode(format, width, &want, &mut Budget::new()).unwrap();
                    assert_eq!(
                        (stream.width(), stream.height(), stream.format()),
                        (width, height as u32, format)
                    );
                    let label = format!("{format:?} {width} x {height} {look:?}");
                    assert!(read(&stream) == want, "{label}");
                }
            }
        }
    }
}

#[test]
fn bilevel_pictures_are_inverted_with_their_pad_bits_0() {
    for width in 1..=17 {
        for height in 1..=5 {
            let ink = bitmap(u64::from(width * 10 + height), width, height);
            let mut rows = Vec::new();
            let mut budget = Budget::new();
            let stream =
                encode_bitmap(&ink, &mut budget, |row| rows.extend_from_slice(row)).unwrap();
            assert_eq!(
                (stream.width(), stream.height(), stream.format()),
                (width, height, ImageFormat::Bilevel)
            );
            // No predictor: the inflated bytes are the rows, and what `on_row` was given.
            let raw = inflate(stream.bytes());
            assert_eq!(raw, rows);
            let stride = width.div_ceil(8);
            assert_eq!(raw.len(), (stride * height) as usize);
            for y in 0..height {
                for x in 0..8 * stride {
                    let bit = raw[(y * stride + x / 8) as usize] >> (7 - x % 8) & 1 == 1;
                    assert_eq!(
                        bit,
                        x < width && !ink.get(x, y),
                        "{width} x {height}: {x} {y}"
                    );
                }
            }
            // Set pad bits in the bitmap change nothing.
            let mut dirty = ink.clone();
            let dirty_stride = dirty.stride();
            for row in dirty.data_mut().chunks_exact_mut(dirty_stride) {
                row[dirty_stride - 1] |= !((0xFF00u16 >> ((width - 1) % 8 + 1)) as u8);
            }
            assert_eq!(
                encode_bitmap(&dirty, &mut Budget::new(), |_| ()),
                Ok(stream)
            );
        }
    }
}

#[test]
fn white_paper_is_ones() {
    let paper = Bitmap::new(16, 2).unwrap();
    let stream = encode_bitmap(&paper, &mut Budget::new(), |_| ()).unwrap();
    assert_eq!(inflate(stream.bytes()), [0xFF; 4]);
}

/// A page's pixels by the decoder alone.
fn decoded(strip: &[u8], width: u32, height: u32, comps: u16) -> Vec<u8> {
    let page = page(strip, width, height, comps);
    let mut picture = decode_ptc(&page).unwrap();
    let mut out = Vec::new();
    while let Some(rows) = picture.next_rows().unwrap() {
        out.extend_from_slice(rows);
    }
    out
}

#[test]
fn a_34720_page_s_stream_reads_back_to_the_decoder_s_pixels() {
    for (comps, format) in [(1, ImageFormat::Grey8), (3, ImageFormat::Rgb8)] {
        for (width, height) in [(2, 1), (40, 100), (257, 17), (64, 33)] {
            let (strip, _) = strip_of(width, height, comps, QUANTISER, |m, chroma| {
                let mut rng = Rng::new(u64::from(width) + m as u64 + u64::from(chroma));
                random_symbols(&mut rng, m, chroma)
            });
            let want = decoded(&strip, width, height, comps);
            let page = page(&strip, width, height, comps);
            let (mut rows, mut budget) = (Vec::new(), Budget::new());
            let stream = encode_ptc(decode_ptc(&page).unwrap(), &mut budget, |row| {
                assert_eq!(row.len(), format.row_bytes(width));
                rows.extend_from_slice(row);
            })
            .unwrap();
            assert_eq!(
                (stream.width(), stream.height(), stream.format()),
                (width, height, format)
            );
            assert!(read(&stream) == want && rows == want, "{width} x {height}");
            // Its bytes, and nothing else, are charged.
            let mut only_bytes = Budget::new();
            only_bytes
                .charge_bytes(stream.bytes().len() as u64)
                .unwrap();
            assert_eq!(budget, only_bytes);
        }
    }
}

#[test]
fn a_refused_row_in_the_middle_is_passed_on_and_leaves_the_sums() {
    let (mut strip, _) = strip_of(40, 100, 3, QUANTISER, |_, _| vec![]);
    // 8 bands; band 0, the image's bottom, is the first after the table: its tile's length.
    let at = 86 + 4 * 8;
    strip[at..at + 2].copy_from_slice(&0u16.to_le_bytes());
    let page = page(&strip, 40, 100, 3);
    let mut budget = Budget::new();
    budget.charge_bytes(12_345).unwrap();
    let before = budget.clone();
    let mut rows = 0;
    match encode_ptc(decode_ptc(&page).unwrap(), &mut budget, |_| rows += 1) {
        Err(EncodeError::Refused(refusal)) => {
            assert_eq!(refusal.code, Code::PtcLayout);
            assert!(refusal.detail.contains("band 0 tile 0"), "{refusal}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(rows, 74);
    assert_eq!(budget, before);
}

#[test]
fn a_page_whose_rows_were_taken_before_is_a_bug_and_no_short_picture() {
    let (strip, _) = strip_of(40, 100, 1, QUANTISER, |_, _| vec![]);
    let page = page(&strip, 40, 100, 1);
    let mut picture = decode_ptc(&page).unwrap();
    picture.next_rows().unwrap().unwrap();
    let mut budget = Budget::new();
    let error = encode_ptc(picture, &mut budget, |_| ()).unwrap_err();
    assert!(matches!(error, EncodeError::Bug(_)), "{error}");
    assert_eq!(budget, Budget::new());
}

#[test]
fn a_row_of_another_length_is_a_bug() {
    for format in FORMATS {
        let row = format.row_bytes(20);
        for len in [0, row - 1, row + 1] {
            let mut encoder = Encoder::new(format, 20, 1, &Budget::new());
            let error = encoder.row(&vec![0; len]).unwrap_err();
            assert!(matches!(error, EncodeError::Bug(_)), "{error}");
        }
        // And a row too many.
        let mut encoder = Encoder::new(format, 20, 1, &Budget::new());
        encoder.row(&vec![0; row]).unwrap();
        encoder.row(&vec![0; row]).unwrap();
        let error = encoder.finish(&mut Budget::new()).unwrap_err();
        assert!(matches!(error, EncodeError::Bug(_)), "{error}");
    }
}

/// A budget with `room` bytes of PDF left.
fn room(room: u64) -> Budget {
    let mut budget = Budget::new();
    budget.charge_bytes(limits::MAX_PDF_BYTES - room).unwrap();
    budget
}

#[test]
fn the_cap_is_met_at_the_exact_byte() {
    for (format, pixel) in [(ImageFormat::Rgb8, 3), (ImageFormat::Grey8, 1)] {
        for look in [Look::Flat(9), Look::Scan, Look::Noise] {
            let want = samples(look, 5, 300 * pixel, 300, pixel);
            let free = encode(format, 300, &want, &mut Budget::new()).unwrap();
            let len = free.bytes().len() as u64;
            let mut budget = room(len);
            assert_eq!(encode(format, 300, &want, &mut budget), Ok(free));
            assert_eq!(budget.pdf_bytes(), limits::MAX_PDF_BYTES);
            for short in [1, 2, len] {
                let mut budget = room(len - short);
                let before = budget.clone();
                match encode(format, 300, &want, &mut budget) {
                    Err(EncodeError::OverCap(over)) => {
                        assert_eq!(Refusal::from(over).code, Code::TooLarge);
                        assert!(over.sum > limits::MAX_PDF_BYTES);
                    }
                    other => panic!("{other:?}"),
                }
                assert_eq!(budget, before);
            }
        }
    }
}

#[test]
fn past_the_cap_no_row_is_read_and_no_buffer_made() {
    let mut rng = Rng::new(21);
    let (strip, _) = strip_of(600, 2000, 3, 0x8ed91, |m, chroma| {
        (0..full(chroma, m))
            .map(|_| (rng.below(200) as i32 - 100) | 1)
            .collect()
    });
    let page = page(&strip, 600, 2000, 3);
    let free = encode_ptc(decode_ptc(&page).unwrap(), &mut Budget::new(), |_| ()).unwrap();
    assert!(free.bytes().len() > 600_000, "{free:?}");
    for left in [0, 1, CHUNK as u64] {
        let mut budget = room(left);
        let mut rows = 0;
        let end = encode_ptc(decode_ptc(&page).unwrap(), &mut budget, |_| rows += 1);
        assert!(matches!(end, Err(EncodeError::OverCap(_))), "{end:?}");
        // About 350 bytes a row come out, a block at a time.
        assert!(rows < 400, "{rows} rows of 2000");
        let encoder = Encoder::new(ImageFormat::Rgb8, 600, 2000, &budget);
        assert_eq!(encoder.sink.bytes.capacity() as u64, left);
    }
}

#[test]
fn a_bilevel_page_is_held_to_the_cap_too() {
    let ink = bitmap(3, 2000, 2000);
    let free = encode_bitmap(&ink, &mut Budget::new(), |_| ()).unwrap();
    let len = free.bytes().len() as u64;
    let mut budget = room(len);
    assert_eq!(encode_bitmap(&ink, &mut budget, |_| ()), Ok(free));
    let mut budget = room(len - 1);
    let before = budget.clone();
    let mut rows = 0;
    let end = encode_bitmap(&ink, &mut room(10), |_| rows += 1);
    assert!(matches!(end, Err(EncodeError::OverCap(_))), "{end:?}");
    assert!(rows < 400, "{rows} rows of 2000");
    let end = encode_bitmap(&ink, &mut budget, |_| ());
    assert!(matches!(end, Err(EncodeError::OverCap(_))), "{end:?}");
    assert_eq!(budget, before);
}

#[test]
fn the_buffer_is_made_once_and_handed_over() {
    // Noise does not compress: the longest stream there is.
    let want = samples(Look::Noise, 1, 3000, 1000, 3);
    let mut encoder = Encoder::new(ImageFormat::Rgb8, 1000, 1000, &Budget::new());
    let made = (encoder.sink.bytes.as_ptr(), encoder.sink.bytes.capacity());
    assert_eq!(made.1, 3_001_000 + 5_861 + 1_024);
    for row in want.chunks(3000) {
        encoder.row(row).unwrap();
    }
    encoder.sink.put(&[], FlushCompress::Finish).unwrap();
    assert!(encoder.sink.bytes.len() > 3_000_000);
    assert_eq!(
        (encoder.sink.bytes.as_ptr(), encoder.sink.bytes.capacity()),
        made
    );
    // Handed over with nothing to spare, and not copied.
    let stream = encode(ImageFormat::Rgb8, 1000, &want, &mut Budget::new()).unwrap();
    let at = stream.bytes().as_ptr();
    let bytes = stream.into_bytes();
    assert_eq!((bytes.as_ptr(), bytes.capacity()), (at, bytes.len()));
}

#[test]
fn no_stream_is_longer_than_the_buffer_made_for_it() {
    // Bytes that fit deflate badly, at lengths about the ends of its blocks.
    let mut rng = Rng::new(77);
    let mut sources: Vec<Vec<u8>> = vec![(0..400_000).map(|_| rng.byte()).collect()];
    // A match of 3 now and then: a block that shrank too little.
    for every in [40u64, 400] {
        let mut v = sources[0].clone();
        let mut at = 100_000;
        while at + 3 < v.len() {
            let from = at - 1 - rng.below(30_000) as usize;
            v.copy_within(from..from + 3, at);
            at += 3 + rng.below(every) as usize;
        }
        sources.push(v);
    }
    // Fewer values: 7 bits and 6 bits of noise.
    for mask in [0xFE, 0xFC, 0x7F] {
        sources.push(sources[0].iter().map(|b| b & mask).collect());
    }
    for source in &sources {
        for len in [
            0, 1, 2, 31, 47, 48, 49, 300, 31_743, 31_744, 31_745, 32_768, 65_535, 65_536, 65_537,
            400_000,
        ] {
            let mut sink = Sink::new(len as u64, &Budget::new());
            for part in source[..len].chunks(3001) {
                sink.put(part, FlushCompress::None).unwrap();
            }
            sink.put(&[], FlushCompress::Finish).unwrap();
            assert!(inflate(&sink.bytes) == source[..len]);
            let most = longest(len as u64);
            assert!(sink.bytes.len() as u64 <= most, "{len}");
            // The margin: a tenth of the room over the raw bytes, and the zlib header and checksum.
            let over = sink.bytes.len().saturating_sub(len);
            assert!(over <= len / 5120 + 70, "{len}: {over}");
        }
    }
}

#[test]
fn equal_samples_give_equal_bytes_fixed_by_hash() {
    let mut hashes = Vec::new();
    for (format, pixel) in [(ImageFormat::Rgb8, 3), (ImageFormat::Grey8, 1)] {
        for look in [Look::Flat(200), Look::Noise, Look::Scan] {
            let want = samples(look, 9, 301 * pixel, 203, pixel);
            let stream = encode(format, 301, &want, &mut Budget::new()).unwrap();
            assert_eq!(
                encode(format, 301, &want, &mut room(1 << 20)),
                Ok(stream.clone())
            );
            hashes.push((stream.bytes().len(), fnv(stream.bytes())));
        }
    }
    let ink = bitmap(4, 301, 203);
    let stream = encode_bitmap(&ink, &mut Budget::new(), |_| ()).unwrap();
    hashes.push((stream.bytes().len(), fnv(stream.bytes())));
    let blank = Bitmap::new(2480, 3508).unwrap();
    let stream = encode_bitmap(&blank, &mut Budget::new(), |_| ()).unwrap();
    hashes.push((stream.bytes().len(), fnv(stream.bytes())));
    // The bytes of flate2 1.1.11 over miniz_oxide 0.9.1. A change of them is a change of every PDF.
    let want: [(usize, u64); 8] = [
        (560, 0x10ae_d2f0_9ddb_60d8),
        (183_548, 0x1035_dfe6_2c21_133b),
        (73_700, 0xe27c_f562_0ab4_0f29),
        (408, 0xb87a_c80d_4134_8f4e),
        (61_322, 0x855c_f219_a719_0234),
        (24_597, 0x091e_9ae6_2e69_3da8),
        (7_725, 0x0ed5_9374_2e43_2577),
        (1_076, 0xf28a_a014_9033_105a),
    ];
    assert_eq!(hashes, want, "{hashes:#x?}");
}

#[test]
fn a_stream_s_end_that_does_not_fit_in_a_chunk_is_written_whole() {
    let source = samples(Look::Noise, 2, 5000, 20, 1);
    let deflated = |chunk: usize| {
        let mut sink = Sink::new(100_000, &Budget::new());
        sink.chunk = vec![0; chunk];
        for part in source.chunks(5000) {
            sink.put(part, FlushCompress::None).unwrap();
        }
        sink.put(&[], FlushCompress::Finish).unwrap();
        assert_eq!(sink.sums.pdf_bytes(), sink.bytes.len() as u64);
        sink.bytes
    };
    let whole = deflated(CHUNK);
    assert!(inflate(&whole) == source);
    for chunk in [1, 7, 4096] {
        assert!(deflated(chunk) == whole, "chunks of {chunk}");
    }
}

#[test]
fn debug_shows_sizes_and_no_byte() {
    let stream = encode(ImageFormat::Grey8, 3, &[1; 6], &mut Budget::new()).unwrap();
    let want = format!("ImageStream(3 x 2, Grey8, {} bytes)", stream.bytes().len());
    assert_eq!(format!("{stream:?}"), want);
}

#[test]
fn errors_say_what_they_are() {
    let over = OverCap {
        cap: crate::pdf::Cap::PdfBytes,
        sum: 2_684_354_561,
    };
    let refusal = Refusal::new(Code::PtcCoder, "band 1");
    for (error, want) in [
        (EncodeError::from(over), over.to_string()),
        (EncodeError::from(refusal.clone()), refusal.to_string()),
        (EncodeError::Bug("x"), "bug: x".to_string()),
    ] {
        assert_eq!(error.to_string(), want);
    }
}

#[test]
fn the_buffer_is_made_for_the_picture_s_own_shape() {
    for (format, width, height, raw) in [
        (ImageFormat::Rgb8, 1000, 7, 21_007),
        (ImageFormat::Grey8, 7, 1000, 8_000),
        (ImageFormat::Bilevel, 20_000, 3, 7_500),
        (ImageFormat::Bilevel, 9, 2000, 4_000),
    ] {
        let encoder = Encoder::new(format, width, height, &Budget::new());
        let want = raw + raw / 512 + 1024;
        assert_eq!(
            encoder.sink.bytes.capacity(),
            want,
            "{format:?} {width} x {height}"
        );
    }
}

#[test]
fn bytes_past_the_cap_are_charged_before_they_are_kept() {
    let noise = samples(Look::Noise, 6, 200_000, 1, 1);
    let mut sink = Sink::new(noise.len() as u64, &room(70_000));
    let made = (sink.bytes.as_ptr(), sink.bytes.capacity());
    assert!(sink.put(&noise, FlushCompress::None).is_err());
    assert!(sink.bytes.len() <= 70_000, "{}", sink.bytes.len());
    assert_eq!((sink.bytes.as_ptr(), sink.bytes.capacity()), made);
}

#[test]
fn on_row_has_the_row_that_is_refused() {
    let ink = bitmap(3, 2000, 2000);
    // The rows the encoder alone takes before its first refusal.
    let mut encoder = Encoder::new(ImageFormat::Bilevel, 2000, 2000, &room(10));
    let taken = ink
        .data()
        .chunks(250)
        .take_while(|row| {
            encoder
                .row(&row.iter().map(|b| !b).collect::<Vec<_>>())
                .is_ok()
        })
        .count();
    let mut rows = 0;
    encode_bitmap(&ink, &mut room(10), |_| rows += 1).unwrap_err();
    assert_eq!(rows, taken + 1);

    let mut rng = Rng::new(21);
    let (strip, _) = strip_of(600, 600, 3, 0x8ed91, |m, chroma| {
        (0..full(chroma, m))
            .map(|_| (rng.below(200) as i32 - 100) | 1)
            .collect()
    });
    let want = decoded(&strip, 600, 600, 3);
    let mut encoder = Encoder::new(ImageFormat::Rgb8, 600, 600, &room(10));
    let taken = want
        .chunks(1800)
        .take_while(|row| encoder.row(row).is_ok())
        .count();
    assert!(taken < 600, "{taken}");
    let page = page(&strip, 600, 600, 3);
    let mut rows = 0;
    encode_ptc(decode_ptc(&page).unwrap(), &mut room(10), |_| rows += 1).unwrap_err();
    assert_eq!(rows, taken + 1);
}

#[test]
fn a_chunk_is_64_kib() {
    assert_eq!(CHUNK, 65_536);
}

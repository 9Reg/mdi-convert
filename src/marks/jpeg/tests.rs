//! A picture mark's JPEG on made-up files: the pre-scan's shape, §8's caps at and one past, the
//! Exif orientation, the decoder's strict mode, and hostile bytes. The JPEGs in `tests/data/jpeg/`
//! are 24 × 16 of one pattern, made by `probes/marks/jpeg_fixtures.py` (Pillow); no real picture is
//! here.

use super::*;
use crate::enc::Rng;

const BASELINE: &[u8] = include_bytes!("../../../tests/data/jpeg/baseline.jpg");
const PROGRESSIVE: &[u8] = include_bytes!("../../../tests/data/jpeg/progressive.jpg");
const SUBSAMPLED: &[u8] = include_bytes!("../../../tests/data/jpeg/subsampled.jpg");
const GREY: &[u8] = include_bytes!("../../../tests/data/jpeg/grey.jpg");
const CMYK: &[u8] = include_bytes!("../../../tests/data/jpeg/cmyk.jpg");
const ORIENTATION_1: &[u8] = include_bytes!("../../../tests/data/jpeg/orientation1.jpg");
const ORIENTATION_6: &[u8] = include_bytes!("../../../tests/data/jpeg/orientation6.jpg");

const ALL: [&[u8]; 7] = [
    BASELINE,
    PROGRESSIVE,
    SUBSAMPLED,
    GREY,
    CMYK,
    ORIENTATION_1,
    ORIENTATION_6,
];

const W: usize = 24;
const H: usize = 16;

/// The fixtures' pattern at (x, y).
fn pattern(x: usize, y: usize) -> [i32; 3] {
    [10 * x as i32, 15 * y as i32, 5 * (x + y) as i32]
}

/// The largest difference of a decoded 24 × 16 RGB from the pattern (only channel `only` when set).
fn off_pattern(rgb: &[u8], only: Option<usize>) -> i32 {
    assert_eq!(rgb.len(), W * H * 3);
    let mut most = 0;
    for (i, px) in rgb.as_chunks::<3>().0.iter().enumerate() {
        let want = pattern(i % W, i / W);
        for c in 0..3 {
            let w = want[only.unwrap_or(c)];
            most = most.max((i32::from(px[c]) - w).abs());
        }
    }
    most
}

fn header(jpeg: &[u8]) -> Header {
    read_header(jpeg).unwrap()
}

fn decoded(jpeg: &[u8]) -> Vec<u8> {
    decode(jpeg, &header(jpeg)).unwrap()
}

/// Both steps; the first miss.
fn both(jpeg: &[u8]) -> Result<Vec<u8>, Miss> {
    decode(jpeg, &read_header(jpeg)?)
}

/// The offset of the frame header's marker (`ff c0..c2`) in a fixture.
fn sof_at(jpeg: &[u8]) -> usize {
    jpeg.windows(2)
        .position(|w| w[0] == 0xFF && (0xC0..=0xC2).contains(&w[1]))
        .unwrap()
}

/// A fixture with its frame's height and width set.
fn sized(jpeg: &[u8], width: u16, height: u16) -> Vec<u8> {
    let mut b = jpeg.to_vec();
    let s = sof_at(&b);
    b[s + 5..s + 7].copy_from_slice(&height.to_be_bytes());
    b[s + 7..s + 9].copy_from_slice(&width.to_be_bytes());
    b
}

/// The offset of the first Exif APP1's TIFF bytes.
fn tiff_at(jpeg: &[u8]) -> usize {
    jpeg.windows(6).position(|w| w == b"Exif\0\0").unwrap() + 6
}

/// The end of the first scan's header: where its entropy data starts.
fn entropy_at(jpeg: &[u8]) -> usize {
    let sos = jpeg.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    sos + 2 + usize::from(u16::from_be_bytes([jpeg[sos + 2], jpeg[sos + 3]]))
}

/// A made-up stream: start, an 8 × 8 grey baseline frame, `scans` scans of one component each
/// followed by `entropy`, end. Not a picture that decodes: the pre-scan's shape only.
fn scans(n: usize, entropy: &[u8]) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8];
    b.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
    for _ in 0..n {
        b.extend_from_slice(&[0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 63, 0]);
        b.extend_from_slice(entropy);
    }
    b.extend_from_slice(&[0xFF, 0xD9]);
    b
}

/// A miss's fault.
fn fault(r: Result<Header, Miss>) -> Fault {
    r.unwrap_err().0
}

#[test]
fn a_baseline_picture_decodes_to_its_pattern() {
    let h = header(BASELINE);
    assert_eq!((h.width, h.height, h.components), (24, 16, 3));
    assert!(!h.progressive && !h.subsampled);
    assert_eq!(h.scans, 1);
    assert_eq!(h.orientation, Orientation::Absent);
    assert_eq!(h.unkeyed(), None);
    assert_eq!(h.output_bytes(), 24 * 16 * 3);
    // 3 × 24 × 16, whole MCUs; doubled, with the crate's buffers and the output.
    assert_eq!(h.padded_samples, 3 * 24 * 16);
    assert_eq!(
        h.working_bytes(),
        2 * 3 * 24 * 16 + h.buffer_bytes + 24 * 16 * 3
    );
    let rgb = decoded(BASELINE);
    assert!(off_pattern(&rgb, None) <= 6, "{}", off_pattern(&rgb, None));
}

#[test]
fn a_progressive_picture_decodes_as_its_baseline_twin() {
    let h = header(PROGRESSIVE);
    assert!(h.progressive);
    assert!(h.scans > 1 && h.scans <= MAX_SCANS);
    assert_eq!(h.unkeyed(), None);
    assert_eq!(decoded(PROGRESSIVE), decoded(BASELINE));
}

#[test]
fn a_subsampled_picture_is_unkeyed_and_drawn() {
    let h = header(SUBSAMPLED);
    assert!(h.subsampled);
    assert_eq!(h.unkeyed(), Some(Unkeyed::Subsampled));
    // 4:2:0: MCUs of 16 × 16, so 16 rows; luma 32 × 16 across 2 MCUs, chroma 16 × 8 each.
    assert_eq!(h.padded_samples, 32 * 16 + 2 * 16 * 8);
    let rgb = decoded(SUBSAMPLED);
    assert!(off_pattern(&rgb, None) <= 16, "{}", off_pattern(&rgb, None));
}

#[test]
fn a_grey_picture_is_unkeyed_and_its_sample_in_all_three_channels() {
    let h = header(GREY);
    assert_eq!(h.components, 1);
    assert_eq!(h.unkeyed(), Some(Unkeyed::Components));
    assert_eq!(h.output_bytes(), 24 * 16 * 3);
    let rgb = decoded(GREY);
    assert!(
        rgb.as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2])
    );
    assert!(
        off_pattern(&rgb, Some(0)) <= 6,
        "{}",
        off_pattern(&rgb, Some(0))
    );
}

#[test]
fn a_four_component_picture_is_unkeyed_and_decodes_to_rgb() {
    let h = header(CMYK);
    assert_eq!(h.components, 4);
    assert_eq!(h.unkeyed(), Some(Unkeyed::Components));
    assert_eq!(decoded(CMYK).len(), 24 * 16 * 3);
}

#[test]
fn exif_orientation_1_is_keyed_and_6_is_not() {
    let one = header(ORIENTATION_1);
    assert_eq!(one.orientation, Orientation::Value(1));
    assert_eq!(one.unkeyed(), None);
    let six = header(ORIENTATION_6);
    assert_eq!(six.orientation, Orientation::Value(6));
    assert_eq!(six.unkeyed(), Some(Unkeyed::Orientation));
    // Drawn as stored, not turned: the same pixels as the baseline.
    assert_eq!(decoded(ORIENTATION_6), decoded(BASELINE));
    assert_eq!(decoded(ORIENTATION_1), decoded(BASELINE));
}

#[test]
fn a_damaged_exif_is_unkeyed_and_the_picture_still_decodes() {
    // The fixture (big-endian, `MM`) and a little-endian (`II`) one built here.
    let little_one = little_endian(1);
    for (base, little) in [(ORIENTATION_1, false), (&little_one[..], true)] {
        let t = tiff_at(base);
        assert_eq!(&base[t..t + 2] == b"II", little);
        let at = |o: usize| if little { o } else { o + 1 };
        // Each damage on its own: the byte order, the 42, IFD0 past the segment, the tag's type,
        // its count.
        let mut damages: Vec<Vec<u8>> = Vec::new();
        let mut b = base.to_vec();
        b[t..t + 2].copy_from_slice(b"XY");
        damages.push(b);
        let mut b = base.to_vec();
        b[t + at(2)] = 41;
        damages.push(b);
        let mut b = base.to_vec();
        b[t + 4..t + 8].copy_from_slice(&[0x7F; 4]);
        damages.push(b);
        let ifd = t + 8;
        let entry = ifd + 2;
        let mut b = base.to_vec();
        assert_eq!(b[entry + at(0)], 0x12);
        b[entry + 2 + at(0)] = 4;
        damages.push(b);
        let mut b = base.to_vec();
        b[entry + 4 + if little { 0 } else { 3 }] = 2;
        damages.push(b);
        // A count of entries running past the segment.
        let mut b = base.to_vec();
        b[ifd..ifd + 2].copy_from_slice(&[0xFF, 0xFF]);
        b[entry + at(0)] = 0x13;
        damages.push(b);
        for b in &damages {
            let h = header(b);
            assert_eq!(h.orientation, Orientation::Damaged, "little {little}");
            assert_eq!(h.unkeyed(), Some(Unkeyed::Orientation));
            assert_eq!(decoded(b), decoded(BASELINE));
        }
        // An Exif without the tag is as none.
        let mut b = base.to_vec();
        b[entry + at(0)] = 0x13;
        assert_eq!(header(&b).orientation, Orientation::Absent);
        assert_eq!(header(&b).unkeyed(), None);
    }
}

/// BASELINE with a little-endian (`II`) Exif APP1 of one IFD0 entry, the orientation `value`.
fn little_endian(value: u16) -> Vec<u8> {
    let mut app = vec![0xFF, 0xE1, 0, 34];
    app.extend_from_slice(b"Exif\0\0II");
    app.extend_from_slice(&42u16.to_le_bytes());
    app.extend_from_slice(&8u32.to_le_bytes());
    app.extend_from_slice(&1u16.to_le_bytes());
    app.extend_from_slice(&0x0112u16.to_le_bytes());
    app.extend_from_slice(&3u16.to_le_bytes());
    app.extend_from_slice(&1u32.to_le_bytes());
    app.extend_from_slice(&value.to_le_bytes());
    app.extend_from_slice(&[0; 2 + 4]);
    assert_eq!(app.len(), 2 + 34);
    let mut b = BASELINE.to_vec();
    b.splice(2..2, app);
    b
}

#[test]
fn a_little_endian_exif_is_read() {
    // Values whose two bytes differ, so that reading them in the other order is caught.
    for (value, unkeyed) in [(1, None), (6, Some(Unkeyed::Orientation))] {
        let b = little_endian(value);
        let h = header(&b);
        assert_eq!(h.orientation, Orientation::Value(value));
        assert_eq!(h.unkeyed(), unkeyed);
        assert_eq!(decoded(&b), decoded(BASELINE));
    }
}

#[test]
fn only_the_first_exif_is_read() {
    // A second Exif APP1 of orientation 6 after the first (of 1) does not count.
    let t = tiff_at(ORIENTATION_6);
    let app1 = t - 6 - 4;
    let len = usize::from(u16::from_be_bytes([
        ORIENTATION_6[app1 + 2],
        ORIENTATION_6[app1 + 3],
    ]));
    let second = &ORIENTATION_6[app1..app1 + 2 + len];
    let t1 = tiff_at(ORIENTATION_1);
    let end1 = t1 - 6 - 4 + 2 + len;
    let mut b = ORIENTATION_1[..end1].to_vec();
    b.extend_from_slice(second);
    b.extend_from_slice(&ORIENTATION_1[end1..]);
    assert_eq!(header(&b).orientation, Orientation::Value(1));
}

#[test]
fn a_hundred_scans_pass_the_pre_scan_and_101_are_work() {
    let h = header(&scans(100, &[0x12, 0x34]));
    assert_eq!(h.scans, 100);
    assert_eq!(
        read_header(&scans(101, &[0x12, 0x34])),
        Err((Fault::Work, "over 100 scans"))
    );
    // A hundred scans that do not decode are `jpeg`, not `work`.
    assert_eq!(both(&scans(100, &[0x12, 0x34])).unwrap_err().0, Fault::Jpeg);
}

#[test]
fn sos_looking_bytes_are_not_counted() {
    // In entropy data: stuffed ff 00 then da, restart markers then da, fill bytes before a
    // restart; in a comment and an APP1: whole ff da markers.
    let entropy = [
        0xFF, 0x00, 0xDA, 0x01, 0xFF, 0xD3, 0xDA, 0xFF, 0x00, 0xFF, 0xD7, 0xDA,
    ];
    assert_eq!(header(&scans(100, &entropy)).scans, 100);
    let mut b = scans(100, &entropy);
    let mut junk = Vec::new();
    for _ in 0..200 {
        junk.extend_from_slice(&[0xFF, 0xDA, 0, 8]);
    }
    for marker in [0xFE, 0xE1] {
        let mut seg = vec![0xFF, marker];
        seg.extend_from_slice(&((junk.len() + 2) as u16).to_be_bytes());
        seg.extend_from_slice(&junk);
        b.splice(2..2, seg);
    }
    assert_eq!(header(&b).scans, 100);
}

#[test]
fn the_sides_at_20_000_pass_and_one_past_are_work() {
    for (w, h) in [(20_000, 1), (1, 20_000)] {
        let b = sized(GREY, w, h);
        let head = header(&b);
        assert_eq!((head.width, head.height), (u32::from(w), u32::from(h)));
        // Its scan data is the 24 × 16 picture's, read on with zero bits at the end marker (see
        // `decode`): whatever the decoder makes of it, it is no cap.
        assert!(!matches!(decode(&b, &head), Err((Fault::Work, _))));
    }
    for (w, h) in [(20_001, 1), (1, 20_001), (65_535, 65_535)] {
        assert_eq!(
            read_header(&sized(GREY, w, h)),
            Err((Fault::Work, "a side over 20 000 pixels"))
        );
    }
}

#[test]
fn the_output_at_256_mib_passes_and_one_row_past_is_work() {
    // Grey, so the coefficients (2 × 20 000 × 4480) stay under 768 MiB with the output.
    let at = header(&sized(GREY, 20_000, 4473));
    assert_eq!(at.output_bytes(), 268_380_000);
    assert!(at.output_bytes() <= MAX_OUTPUT_BYTES);
    assert!(at.output_bytes() + 20_000 * 3 > MAX_OUTPUT_BYTES);
    assert_eq!(
        read_header(&sized(GREY, 20_000, 4474)),
        Err((Fault::Work, "its pixels over 256 MiB"))
    );
}

#[test]
fn the_working_bytes_at_768_mib_pass_and_one_past_are_work() {
    // The rule on a header: 2 × 1 output of 6 bytes, padded samples to the line, then one more.
    let mut h = header(BASELINE);
    (h.width, h.height) = (2, 1);
    h.buffer_bytes = 2;
    h.padded_samples = (MAX_WORKING_BYTES - 6 - 2) / 2;
    assert_eq!(h.working_bytes(), MAX_WORKING_BYTES);
    assert_eq!(h.within_caps(), Ok(()));
    h.buffer_bytes += 1;
    assert_eq!(h.within_caps(), Err(WORKING));
    h.buffer_bytes -= 1;
    h.padded_samples += 1;
    assert_eq!(h.within_caps(), Err(WORKING));
    // decode checks it again before the decoder runs.
    assert_eq!(decode(BASELINE, &h), Err(WORKING));
    // A file: three components 1 × 1 of 20 000 wide hold rows of 2 × (3 × 20 000 × 35 + 8 × 20 000)
    // = 4 520 000 bytes, and the rest (APPn, 64 KiB, 1 MiB). 20 000 × 4449 (padded to 4456) passes
    // the output but not the room: 2 × 3 × 20 000 × 4456 + 4 520 000 + 20 000 × 4449 × 3 is over
    // 805 306 368.
    let apps = app_bytes(BASELINE);
    assert_eq!(
        read_header(&sized(BASELINE, 20_000, 4449)),
        Err((Fault::Work, "its coefficients and pixels over 768 MiB"))
    );
    // With the 1 MiB margin, 4448 (556 MCU rows) is over too: 805 160 000 + 1 048 576 + the rest;
    // and so is 4441, the first row of that MCU row: 804 740 000 + 1 048 576 + the rest.
    for rows in [4448, 4441] {
        assert_eq!(
            read_header(&sized(BASELINE, 20_000, rows)),
            Err((Fault::Work, "its coefficients and pixels over 768 MiB"))
        );
    }
    // One MCU row fewer, 4440 (555), passes:
    // 2 × 3 × 20 000 × 4440 + 4 520 000 + 20 000 × 4440 × 3 = 803 720 000, the margin and the rest.
    let at = header(&sized(BASELINE, 20_000, 4440));
    assert_eq!(at.buffer_bytes, 4_520_000 + apps + (1 << 20));
    assert_eq!(at.working_bytes(), 803_720_000 + apps + (1 << 20));
}

/// The charge besides the rows: the APPn segments before the first scan (3 × their payload bytes
/// and 128 each) and the decoder's own 64 KiB.
fn app_bytes(jpeg: &[u8]) -> u64 {
    let (mut at, mut sum) = (2, 0);
    while jpeg[at + 1] != 0xDA {
        let len = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
        if (0xE0..=0xEF).contains(&jpeg[at + 1]) {
            sum += 3 * (len as u64 - 2) + 128;
        }
        at += 2 + len;
    }
    sum + 65_536
}

#[test]
fn the_decoder_s_rows_and_metadata_are_charged() {
    // 24 × 16, three components 1 × 1: stride 24, 24 × 35 rows each and 8 of scratch:
    // 2 × (3 × 840 + 192) = 5424 bytes.
    assert_eq!(
        header(BASELINE).buffer_bytes,
        5424 + app_bytes(BASELINE) + (1 << 20)
    );
    // 4:2:0 (Y 2 × 2, the chroma 1 × 1, 2 MCUs across): Y stride 32, 32 × (36 + 2 + 16) = 1728;
    // each chroma stride 16, r 4, 16 × (18 + 4 + 64) = 1376; scratch 8 × 32 = 256:
    // 2 × 4736 = 9472 bytes.
    let s = header(SUBSAMPLED);
    assert_eq!(s.sampling, (2, 2));
    assert_eq!(s.buffer_bytes, 9472 + app_bytes(SUBSAMPLED) + (1 << 20));
    // An APPn of 1 000 bytes more is 3 000 + 128 more.
    let mut app = vec![0xFF, 0xE5, 0x03, 0xEA];
    app.resize(4 + 1000, 0);
    assert_eq!(
        header(&before_frame(&app)).buffer_bytes,
        header(BASELINE).buffer_bytes + 3128
    );
}

#[test]
fn a_picture_cut_at_any_byte_is_jpeg() {
    for jpeg in ALL {
        for n in 0..jpeg.len() {
            assert_eq!(fault(read_header(&jpeg[..n])), Fault::Jpeg, "cut at {n}");
        }
    }
}

#[test]
fn strict_mode_refuses_a_file_cut_in_its_scan_data() {
    // The decoder alone (the pre-scan is passed by with the whole file's header): scan data cut,
    // no end marker. Strict mode stops with an error; non-strict would fill the rest with grey.
    for jpeg in ALL {
        let h = header(jpeg);
        let end = jpeg.len() - 2;
        let mut passed = Vec::new();
        for n in entropy_at(jpeg)..end {
            match decode(&jpeg[..n], &h) {
                Ok(_) => passed.push(end - n),
                Err(miss) => assert_eq!(miss.0, Fault::Jpeg, "cut at {n}"),
            }
        }
        // Measured: at most 20 bytes short pass (the crate reads ahead with zero bytes at the end).
        assert!(passed.iter().all(|&short| short <= 20), "{passed:?}");
    }
}

#[test]
fn a_scan_cut_and_ended_by_a_marker_decodes_as_damaged_data_does() {
    // Not caught (see `decode`): the crate reads zero bits at a marker, strict or not. Every
    // such cut is `jpeg` or decodes to the full size; none panics.
    for jpeg in ALL {
        let mut passed = 0;
        for n in entropy_at(jpeg)..jpeg.len() - 2 {
            let mut b = jpeg[..n].to_vec();
            b.extend_from_slice(&[0xFF, 0xD9]);
            match both(&b) {
                Ok(rgb) => {
                    assert_eq!(rgb.len(), W * H * 3);
                    passed += 1;
                }
                Err(miss) => {
                    assert_eq!(miss.0, Fault::Jpeg, "cut at {n}");
                    assert_ne!(miss, DECODER_PANIC);
                }
            }
        }
        assert!(passed > 0);
    }
}

#[test]
fn shapes_not_read_are_named() {
    assert_eq!(read_header(&[]), Err(NO_START));
    assert_eq!(read_header(b"GIF89a"), Err(NO_START));
    assert_eq!(read_header(&[0xFF, 0xD8, 0xFF, 0xD9]), Err(NO_SCAN));
    // A scan before the frame.
    let mut b = vec![
        0xFF, 0xD8, 0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 63, 0, 0x12, 0xFF, 0xD9,
    ];
    assert_eq!(read_header(&b), Err(SCAN_FIRST));
    // Two frames.
    b = BASELINE.to_vec();
    let s = sof_at(&b);
    let len = usize::from(u16::from_be_bytes([b[s + 2], b[s + 3]]));
    let frame = b[s..s + 2 + len].to_vec();
    b.splice(s..s, frame);
    assert_eq!(read_header(&b), Err(TWO_FRAMES));
    // Lossless, hierarchical, arithmetic.
    for m in [0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF] {
        b = BASELINE.to_vec();
        b[s + 1] = m;
        assert_eq!(read_header(&b), Err(PROCESS), "{m:x}");
    }
    // 12 bits.
    b = BASELINE.to_vec();
    b[s + 4] = 12;
    assert_eq!(read_header(&b), Err(PRECISION));
    // A side of 0 (a DNL file).
    assert_eq!(read_header(&sized(BASELINE, 24, 0)), Err(EMPTY));
    assert_eq!(read_header(&sized(BASELINE, 0, 16)), Err(EMPTY));
    // A sampling factor of 0 or 5, or a horizontal one of 3 (the crate wants a power of two; a
    // vertical 3 it reads).
    for hv in [0x01, 0x10, 0x51, 0x15, 0x31] {
        b = BASELINE.to_vec();
        b[s + 11] = hv;
        assert_eq!(read_header(&b), Err(SAMPLING), "{hv:x}");
    }
    // A segment length under 2, and one past the end.
    b = BASELINE.to_vec();
    b[s + 2..s + 4].copy_from_slice(&[0, 1]);
    assert_eq!(read_header(&b), Err(SEGMENT));
    b[s + 2..s + 4].copy_from_slice(&[0xFF, 0xFF]);
    assert_eq!(fault(read_header(&b)), Fault::Jpeg);
    // A restart or a second start outside a scan; bytes between segments.
    for m in [0xD0, 0xD8, 0x01] {
        b = BASELINE.to_vec();
        b.splice(2..2, [0xFF, m]);
        assert_eq!(read_header(&b), Err(OUT_OF_PLACE), "{m:x}");
    }
    b = BASELINE.to_vec();
    b.insert(2, 0);
    assert_eq!(read_header(&b), Err(BETWEEN));
    // Fill bytes before a marker are allowed; bytes after the end are not read.
    b = BASELINE.to_vec();
    b.splice(2..2, [0xFF, 0xFF, 0xFF]);
    b.extend_from_slice(b"after the end");
    assert_eq!(decoded(&b), decoded(BASELINE));
}

#[test]
fn hostile_bytes_never_panic_and_always_name_a_reason() {
    let mut rng = Rng::new(59);
    let mut kept = 0;
    for round in 0..3000 {
        let mut b = ALL[round % ALL.len()].to_vec();
        for _ in 0..=rng.below(4) {
            let i = rng.below(b.len() as u64) as usize;
            b[i] = rng.below(256) as u8;
        }
        match both(&b) {
            Ok(rgb) => {
                let h = header(&b);
                assert_eq!(rgb.len() as u64, h.output_bytes());
                kept += 1;
            }
            Err((fault, detail)) => {
                assert!(matches!(fault, Fault::Jpeg | Fault::Work));
                // The crate's own error, never a panic caught.
                assert_ne!(detail, DECODER_PANIC.1, "round {round}");
            }
        }
    }
    // Most single-byte changes in entropy data still decode (to other pixels).
    assert!(kept > 0);
}

/// BASELINE with `extra` put before its frame.
fn before_frame(extra: &[u8]) -> Vec<u8> {
    let mut b = BASELINE.to_vec();
    let s = sof_at(&b);
    b.splice(s..s, extra.iter().copied());
    b
}

#[test]
fn markers_are_found_where_the_crate_finds_them() {
    // `ff 00` and `ff ff` before a marker are fill to the crate and to us: the same picture.
    let b = before_frame(&[0xFF, 0x00, 0xFF, 0xFF, 0x00]);
    assert_eq!(decoded(&b), decoded(BASELINE));
    // A `00` right before the marker byte, or a stray byte: the crate reads on, we refuse.
    let mut b = BASELINE.to_vec();
    let s = sof_at(&b);
    b.splice(s + 1..s + 1, [0x00]);
    assert_eq!(read_header(&b), Err(BETWEEN));
    // The review's hidden frame (scaled down): `ff 00 ff c0` was a segment of marker 00 to the old
    // pre-scan and a frame to the crate; now it is a frame to both.
    let mut chunk = vec![0xFF, 0x00, 0xFF, 0xC0, 0, 17, 8, 0, 8, 0, 24, 3];
    chunk.extend_from_slice(&[1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    for n in [3, 101] {
        let mut extra = chunk.clone();
        for _ in 0..n {
            extra.extend_from_slice(&[0xFF, 0x00, 0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 63, 0]);
            extra.extend_from_slice(&[0; 30]);
        }
        let want = if n > 100 { SCANS } else { TWO_FRAMES };
        assert_eq!(read_header(&before_frame(&extra)), Err(want), "{n}");
    }
    // Reserved markers, processes not drawn, an Adobe transform after a scan.
    for m in [0x02, 0xBF, 0xF0, 0xFD] {
        assert_eq!(read_header(&before_frame(&[0xFF, m, 0, 2])), Err(RESERVED));
    }
    for m in [0xC8, 0xCC, 0xDC, 0xDE, 0xDF] {
        assert_eq!(read_header(&before_frame(&[0xFF, m, 0, 2])), Err(PROCESS));
    }
    let mut b = PROGRESSIVE.to_vec();
    let end = b.len() - 2;
    b.splice(
        end..end,
        *b"\xFF\xEE\x00\x0EAdobe\x00\x64\x00\x00\x00\x00\x01",
    );
    assert_eq!(read_header(&b), Err(LATE_COLOUR));
}

#[test]
fn a_thousand_and_24_segments_pass_and_one_more_is_work() {
    // Extended-XMP APP1s that never complete: the crate walks them all after every header marker.
    let mut seg = vec![0xFF, 0xE1, 0, 77];
    seg.extend_from_slice(b"http://ns.adobe.com/xmp/extension/\0");
    seg.extend_from_slice(&[b'0'; 32]);
    seg.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1]);
    let own = 9; // BASELINE's segments, its scan included
    let at_cap = before_frame(&seg.repeat(MAX_SEGMENTS as usize - own));
    let rgb = both(&at_cap).unwrap();
    assert_eq!(rgb, decoded(BASELINE));
    let over = before_frame(&seg.repeat(MAX_SEGMENTS as usize - own + 1));
    assert_eq!(read_header(&over), Err(SEGMENTS));
}

/// An extended-XMP APP1 of `data` at `offset` of `total` bytes (one GUID for all).
fn extended_xmp(total: u32, offset: u32, data: &[u8]) -> Vec<u8> {
    let len = u16::try_from(2 + 35 + 32 + 8 + data.len()).unwrap();
    let mut seg = vec![0xFF, 0xE1];
    seg.extend_from_slice(&len.to_be_bytes());
    seg.extend_from_slice(b"http://ns.adobe.com/xmp/extension/\0");
    seg.extend_from_slice(&[b'0'; 32]);
    seg.extend_from_slice(&total.to_be_bytes());
    seg.extend_from_slice(&offset.to_be_bytes());
    seg.extend_from_slice(data);
    seg
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn the_segment_cap_s_worst_time_is_measured() {
    // At the cap, the segments the crate does most work on: extended-XMP APP1s that never complete
    // (the review's, offset 1 of 1), ones of contiguous offsets that the crate walks in full after
    // every marker (1 byte each, and 7 000 bytes each: about the 7 MiB a picture may be), and
    // Huffman tables (BASELINE's first, again and again).
    let n = MAX_SEGMENTS as usize - 9;
    let never: Vec<u8> = extended_xmp(1, 1, &[]).repeat(n);
    let walked = |size: usize| -> Vec<u8> {
        let data = vec![0x20; size];
        (0..n)
            .flat_map(|i| extended_xmp(u32::MAX, u32::try_from(i * size).unwrap(), &data))
            .collect()
    };
    let dht = BASELINE.windows(2).position(|w| w == [0xFF, 0xC4]).unwrap();
    let dht_len = usize::from(u16::from_be_bytes([BASELINE[dht + 2], BASELINE[dht + 3]]));
    let tables = BASELINE[dht..dht + 2 + dht_len].repeat(n);
    for (name, extra) in [
        ("extended XMP, never complete", never),
        ("extended XMP, walked, 1 byte", walked(1)),
        ("extended XMP, walked, 7000 bytes", walked(7000)),
        ("Huffman tables", tables),
    ] {
        let b = before_frame(&extra);
        let mut worst = std::time::Duration::ZERO;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let rgb = both(&b).unwrap();
            worst = worst.max(start.elapsed());
            assert_eq!(rgb, decoded(BASELINE));
        }
        println!(
            "{name}: {} bytes, {} segments, worst of 5 {:.2} ms",
            b.len(),
            n + 9,
            worst.as_secs_f64() * 1000.0
        );
    }
}

/// `count` Huffman tables of `symbols` codes each (1, or 256), DC and AC in turn, all of index 3
/// (BASELINE uses 0 and 1), packed into as few segments as they fit.
fn dense_tables(count: usize, symbols: usize) -> (Vec<u8>, usize) {
    let mut table = vec![0u8; 17 + symbols];
    if symbols == 1 {
        table[1] = 1; // one code of 1 bit
    } else {
        table[8] = 255; // 255 codes of 8 bits and one of 9
        table[9] = 1;
    }
    let size = table.len();
    let per_segment = (65_535 - 2) / size;
    let (mut b, mut segments, mut left) = (Vec::new(), 0, count);
    while left > 0 {
        let n = left.min(per_segment);
        b.extend_from_slice(&[0xFF, 0xC4]);
        b.extend_from_slice(&u16::try_from(2 + n * size).unwrap().to_be_bytes());
        for i in 0..n {
            table[0] = if i % 2 == 0 { 0x03 } else { 0x13 };
            b.extend_from_slice(&table);
        }
        segments += 1;
        left -= n;
    }
    (b, segments)
}

/// The Huffman tables of a file's DHT segments, as the pre-scan counts them.
fn tables_in(b: &[u8]) -> u32 {
    let mut sum = 0;
    let mut at = 2;
    while b[at + 1] != 0xDA {
        let len = usize::from(u16::from_be_bytes([b[at + 2], b[at + 3]]));
        if b[at + 1] == 0xC4 {
            sum += huffman_tables(&b[at + 4..at + 2 + len]).unwrap();
        }
        at += 2 + len;
    }
    sum
}

#[test]
fn a_thousand_and_24_huffman_tables_pass_and_one_more_is_work() {
    let own = tables_in(BASELINE) as usize;
    assert_eq!(own, 4);
    for symbols in [1, 256] {
        let (tables, _) = dense_tables(MAX_HUFFMAN_TABLES as usize - own, symbols);
        let at_cap = before_frame(&tables);
        assert_eq!(both(&at_cap).unwrap(), decoded(BASELINE));
        let (tables, _) = dense_tables(MAX_HUFFMAN_TABLES as usize - own + 1, symbols);
        assert_eq!(read_header(&before_frame(&tables)), Err(TABLES));
    }
    // A DHT walked as the crate walks it: codes past the segment, or bytes left after its last
    // table, are the crate's error, so `jpeg`.
    let mut one = vec![0x03, 1];
    one.extend_from_slice(&[0; 15]);
    one.push(0);
    // 255 + 2 codes: one over what a table may hold.
    let mut over_256 = vec![0x00, 255, 2];
    over_256.extend_from_slice(&[0; 14]);
    over_256.extend_from_slice(&[0; 257]);
    for (payload, want) in [
        (one.clone(), Ok(1)),
        ([one.clone(), one.clone()].concat(), Ok(2)),
        (one[..17].to_vec(), Err(HUFFMAN)),
        ([&one[..], &[0x13]].concat(), Err(HUFFMAN)),
        ([&one[..], &[0; 16]].concat(), Err(HUFFMAN)),
        (Vec::new(), Ok(0)),
        // What the crate refuses before it builds a table: a class over 1, an index of 4 or
        // more, over 256 codes. A thousand and 25 of them are still `jpeg`, not `work`.
        ([&[0x23][..], &one[1..]].concat(), Err(HUFFMAN)),
        ([&[0x04][..], &one[1..]].concat(), Err(HUFFMAN)),
        ([&[0x1F][..], &one[1..]].concat(), Err(HUFFMAN)),
        ([&[0x13][..], &one[1..]].concat(), Ok(1)),
        (over_256, Err(HUFFMAN)),
        (
            std::iter::repeat_n([&[0x20][..], &one[1..]].concat(), 1025)
                .flatten()
                .collect(),
            Err(HUFFMAN),
        ),
    ] {
        assert_eq!(huffman_tables(&payload), want);
        let mut seg = vec![0xFF, 0xC4];
        seg.extend_from_slice(&(payload.len() as u16 + 2).to_be_bytes());
        seg.extend_from_slice(&payload);
        let got = read_header(&before_frame(&seg)).map(|_| ());
        assert_eq!(got, want.map(|_| ()));
    }
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn dense_huffman_tables_are_timed() {
    // At the cap: tables of one code (18 bytes each) and of 256 codes (273 bytes, the most work
    // each). Before the cap, 400 400 of one code (3 640 a segment) and 26 400 of 256.
    let at_cap = MAX_HUFFMAN_TABLES as usize - tables_in(BASELINE) as usize;
    for (count, symbols) in [(at_cap, 1), (at_cap, 256)] {
        let (tables, segments) = dense_tables(count, symbols);
        let b = before_frame(&tables);
        let mut worst = std::time::Duration::ZERO;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let rgb = both(&b).unwrap();
            worst = worst.max(start.elapsed());
            assert_eq!(rgb, decoded(BASELINE));
        }
        println!(
            "{count} tables of {symbols} codes: {} bytes, {segments} segments, worst of 5 {:.1} ms",
            b.len(),
            worst.as_secs_f64() * 1000.0
        );
    }
}

#[path = "../../../tests/common/jpeg_forge.rs"]
mod forge;

use forge::{Scan, generic_script, ycbcr_script};

/// A progressive forge of `script` at 20 000 wide and `rows`.
fn scripted(mix: &[(u8, u8)], rows: u16, script: Vec<Scan>) -> Vec<u8> {
    let mut f = forge::Forge::new(20_000, rows, mix, true);
    f.script = script;
    f.bytes()
}

/// A standard script: its name, sampling, scans, the most rows the other caps allow at 20 000 wide
/// and its scan work there.
type Standard = (&'static str, &'static [(u8, u8)], Vec<Scan>, u16, u64);

/// The standard scripts at 20 000 wide: (name, sampling, script, the most rows the other caps
/// allow, its scan work there).
fn standard_scripts() -> Vec<Standard> {
    const ONE: &[(u8, u8)] = &[(1, 1)];
    const THREE: &[(u8, u8)] = &[(1, 1), (1, 1), (1, 1)];
    const S420: &[(u8, u8)] = &[(2, 2), (1, 1), (1, 1)];
    const FOUR: &[(u8, u8)] = &[(1, 1), (1, 1), (1, 1), (1, 1)];
    vec![
        // With K = 1 a block a scan: Y 2 + 6 + 59 + 64 + 2 + 64 = 197, Cb and Cr 2 + 64 + 2 + 64
        // = 132: 461 × 2 500 × 555 blocks.
        ("YCbCr 1 x 1", THREE, ycbcr_script(), 4440, 639_637_500),
        // 4 × 197 + 2 × 132 = 1 052 an MCU, 1 250 × 280 MCUs.
        ("YCbCr 4:2:0", S420, ycbcr_script(), 4473, 368_200_000),
        // 197 a block, 2 500 × 560 blocks.
        ("grey", ONE, generic_script(1), 4473, 275_800_000),
        // 197 a block of each component: 3 × 197 × 2 500 × 555; 4 × 197 × 2 500 × 453.
        (
            "3 components, other",
            THREE,
            generic_script(3),
            4440,
            820_012_500,
        ),
        ("4 components", FOUR, generic_script(4), 3624, 892_410_000),
    ]
}

#[test]
fn libjpeg_s_progressive_scripts_pass_at_the_largest_size() {
    for (name, mix, script, rows, work) in standard_scripts() {
        let top = forge::tallest(|h| read_header(&scripted(mix, h, script.clone())).is_ok());
        assert_eq!(top, rows, "{name}");
        let h = header(&scripted(mix, rows, script.clone()));
        assert_eq!(h.scan_work, work, "{name}");
        assert!(h.scan_work <= MAX_SCAN_WORK);
        // One row more is the room's or the output's cap, not the scans'.
        let over = read_header(&scripted(mix, rows + 1, script));
        assert!(matches!(over, Err(WORKING | OUTPUT)), "{name}");
    }
}

#[test]
fn the_scan_work_at_the_cap_passes_and_one_past_is_work() {
    // Each block of each scan costs SCAN_BLOCK_COST + its coefficients. Grey, 20 000 × 2 880:
    // 2 500 × 360 = 900 000 blocks. A DC scan (2), 15 AC scans of 63 (64 each) and one of 1 to 39
    // (40): 1 002 a block, the cap exactly.
    let grey = |width, height, scans: usize, last: u8| {
        let mut script = vec![Scan(vec![0], 0, 0, 0)];
        script.extend((0..scans).map(|_| Scan(vec![0], 1, 63, 0)));
        script.push(Scan(vec![0], 1, last, 0));
        let mut f = forge::Forge::new(width, height, &[(1, 1)], true);
        f.script = script;
        f.bytes()
    };
    let h = header(&grey(20_000, 2_880, 15, 39));
    assert_eq!(h.scan_work, MAX_SCAN_WORK);
    // 901 800 001 = 149 × 1 369 blocks (1 192 × 10 952) × 4 421: a DC scan (2), 69 AC scans of 63
    // (4 416) and one of 1 to 2 (3).
    assert_eq!(read_header(&grey(1_192, 10_952, 69, 2)), Err(SCAN_WORK));
    // The same less one coefficient of the last scan passes.
    let h = header(&grey(1_192, 10_952, 69, 1));
    assert_eq!(h.scan_work, MAX_SCAN_WORK + 1 - 149 * 1_369);
}

#[test]
fn a_scan_s_work_is_its_blocks_times_its_coefficients() {
    let k = SCAN_BLOCK_COST;
    // 24 × 16, 3 components 1 × 1: 3 × 6 blocks; BASELINE's one scan codes 64 a block.
    assert_eq!(header(BASELINE).scan_work, 18 * (k + 64));
    // 4:2:0 at 24 × 16: 2 MCUs, Y 8 blocks, Cb and Cr 2 each.
    assert_eq!(header(SUBSAMPLED).scan_work, 12 * (k + 64));
    // A progressive scan of one component counts its blocks only; a DC scan 1 a block; Ss after
    // Se or Se past 63 as 64 a block; a component the frame has not, over all its blocks.
    let f = |mix: &[(u8, u8)], script: Vec<Scan>| {
        let mut f = forge::Forge::new(24, 16, mix, true);
        f.script = script;
        header(&f.bytes()).scan_work
    };
    let s420 = &[(2, 2), (1, 1), (1, 1)];
    assert_eq!(f(s420, vec![Scan(vec![0, 1, 2], 0, 0, 0)]), 12 * (k + 1));
    assert_eq!(f(s420, vec![Scan(vec![1], 1, 63, 0)]), 2 * (k + 63));
    assert_eq!(f(s420, vec![Scan(vec![0], 6, 63, 0)]), 8 * (k + 58));
    assert_eq!(f(s420, vec![Scan(vec![0], 9, 8, 0)]), 8 * (k + 64));
    assert_eq!(f(s420, vec![Scan(vec![0], 1, 64, 0)]), 8 * (k + 64));
    assert_eq!(f(s420, vec![Scan(vec![7], 1, 63, 0)]), 12 * (k + 63));
    // A scan naming one component twice (the crate refuses it) counts its blocks twice.
    assert_eq!(f(s420, vec![Scan(vec![1, 1], 0, 0, 0)]), 4 * (k + 1));
    // A baseline file of several scans: each scan is 64 a block over its components.
    let baseline = |script: Vec<Scan>| {
        let mut f = forge::Forge::new(24, 16, &[(1, 1), (1, 1), (1, 1)], false);
        f.script = script;
        header(&f.bytes()).scan_work
    };
    let one = Scan(vec![0], 0, 63, 0);
    assert_eq!(baseline(vec![one.clone()]), 6 * (k + 64));
    assert_eq!(
        baseline(vec![one.clone(), Scan(vec![1, 2], 0, 63, 0), one]),
        (6 + 12 + 6) * (k + 64)
    );
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn the_scan_work_cap_s_worst_time_is_measured() {
    // At the cap, every coefficient decoded (`dense`: each AC code run 0, size 1), at the largest
    // size: a DC scan, then AC scans of 1 to 63 of one component each in turn, the last cut to the
    // cap. First scans only (`refine` false), or each component's first scan at Al 13 and then
    // its refinements (Ah 13, Al 12, down to Ah 1, Al 0), which read a correction bit for every
    // coefficient already set.
    for mix in [
        &[(1, 1)][..],
        &[(1, 1), (1, 1), (1, 1)],
        &[(2, 2), (1, 1), (1, 1)],
        &[(1, 1), (1, 1), (1, 1), (1, 1)],
    ] {
        for refine in [false, true] {
            let at = |h: u16, script: &[Scan]| {
                let mut f = forge::Forge::new(20_000, h, mix, true);
                (f.script, f.dense) = (script.to_vec(), true);
                f.bytes()
            };
            let n = mix.len() as u8;
            let dc = vec![Scan((0..n).collect(), 0, 0, 0)];
            let top = forge::tallest(|h| read_header(&at(h, &dc)).is_ok());
            let work = |script: &[Scan]| read_header(&at(top, script)).map(|h| h.scan_work);
            let mut script = dc;
            for step in 0..=13u8 {
                for c in 0..n {
                    let a = match (refine, step) {
                        (false, _) => 0,
                        (true, 0) => 0x0D,
                        (true, s) => ((14 - s) << 4) | (13 - s),
                    };
                    let mut k = 63;
                    script.push(Scan(vec![c], 1, k, a));
                    while work(&script).is_err() && k > 1 {
                        k -= 1;
                        script.last_mut().unwrap().2 = k;
                    }
                    if work(&script).is_err() {
                        script.pop();
                    }
                }
            }
            let b = at(top, &script);
            let h = header(&b);
            let (mut worst, mut best) = (std::time::Duration::ZERO, std::time::Duration::MAX);
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let rgb = decode(&b, &h).unwrap();
                let took = start.elapsed();
                (worst, best) = (worst.max(took), best.min(took));
                assert_eq!(rgb.len() as u64, h.output_bytes());
            }
            println!(
                "{mix:?} 20000 x {top}, refine {refine}, {} scans, work {}: worst of 3 {:.2} s, best {:.2} s, load {}",
                h.scans,
                h.scan_work,
                worst.as_secs_f64(),
                best.as_secs_f64(),
                load()
            );
        }
    }
}

/// The host's load average (`/proc/loadavg`, its first three figures), or `?` where there is none.
fn load() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|_| "?".into())
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn the_scan_work_cap_s_per_block_shapes_are_timed() {
    // Shapes at the cap that the per-block cost is set by: 100 DC scans of all components, and a
    // DC scan then 99 AC refinements of Ss = Se = 1 (Ah 1, Al 0), each code a coefficient. Each at
    // the tallest frame the caps allow (20 000 wide), worst of 3.
    for n in [1u8, 3, 4] {
        let mix = vec![(1, 1); usize::from(n)];
        for shape in ["DC x 100", "DC + AC refine 1..1"] {
            let script: Vec<Scan> = (0..100)
                .map(|i| match shape {
                    "DC x 100" => Scan((0..n).collect(), 0, 0, 0),
                    _ if i == 0 => Scan((0..n).collect(), 0, 0, 0),
                    _ => Scan(vec![(i % n as usize) as u8], 1, 1, 0x10),
                })
                .collect();
            let at = |h: u16| {
                let mut f = forge::Forge::new(20_000, h, &mix, true);
                (f.script, f.dense) = (script.clone(), true);
                f.bytes()
            };
            let top = forge::tallest(|h| read_header(&at(h)).is_ok());
            let b = at(top);
            let h = header(&b);
            let (mut worst, mut best) = (std::time::Duration::ZERO, std::time::Duration::MAX);
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let rgb = decode(&b, &h).unwrap();
                let took = start.elapsed();
                (worst, best) = (worst.max(took), best.min(took));
                assert_eq!(rgb.len() as u64, h.output_bytes());
            }
            println!(
                "{n} components, {shape}, 20000 x {top}, {} scans, work {}: worst of 3 {:.2} s, best {:.2} s, load {}",
                h.scans,
                h.scan_work,
                worst.as_secs_f64(),
                best.as_secs_f64(),
                load()
            );
        }
    }
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn libjpeg_s_scripts_and_a_minimal_progressive_frame_are_timed() {
    // Over zero bits, each AC code an end of block (`dense` false) and, as a worst, a coefficient.
    for (name, mix, script, rows, _) in standard_scripts() {
        for dense in [false, true] {
            let mut f = forge::Forge::new(20_000, rows, mix, true);
            (f.script, f.dense) = (script.clone(), dense);
            let b = f.bytes();
            let h = header(&b);
            let start = std::time::Instant::now();
            let rgb = decode(&b, &h).unwrap();
            let took = start.elapsed();
            assert_eq!(rgb.len() as u64, h.output_bytes());
            println!(
                "{name} 20000 x {rows}, {} scans, work {}, dense {dense}: {:.2} s",
                h.scans,
                h.scan_work,
                took.as_secs_f64()
            );
        }
    }
    // A DC scan and one AC scan of each component, three components, as tall as the caps allow.
    let mix = &[(1, 1), (1, 1), (1, 1)];
    let top =
        forge::tallest(|h| read_header(&forge::Forge::new(20_000, h, mix, true).bytes()).is_ok());
    for dense in [false, true] {
        let mut f = forge::Forge::new(20_000, top, mix, true);
        f.dense = dense;
        let b = f.bytes();
        let h = header(&b);
        let start = std::time::Instant::now();
        decode(&b, &h).unwrap();
        println!(
            "minimal 20000 x {top}, {} scans, work {}, dense {dense}: {:.2} s",
            h.scans,
            h.scan_work,
            start.elapsed().as_secs_f64()
        );
    }
}

/// Where each marker of `b` starts (an `ff` then a byte other than `00` and `ff`).
fn marker_offsets(b: &[u8]) -> Vec<usize> {
    (0..b.len().saturating_sub(1))
        .filter(|&i| b[i] == 0xFF && b[i + 1] != 0x00 && b[i + 1] != 0xFF)
        .collect()
}

/// One structural change to `b`: a byte changed, a marker put in, a segment taken out or copied
/// elsewhere, a segment's length changed.
fn mutate(b: &mut Vec<u8>, rng: &mut Rng) {
    let markers = marker_offsets(b);
    let pick = |rng: &mut Rng, v: &[usize]| v[rng.below(v.len() as u64) as usize];
    match rng.below(6) {
        0 => {
            let i = rng.below(b.len() as u64) as usize;
            b[i] = rng.byte();
        }
        1 => {
            // A marker, with a length and bytes or bare.
            let i = rng.below(b.len() as u64 + 1) as usize;
            let mut seg = vec![0xFF, rng.byte()];
            if rng.chance(3, 4) {
                let len = rng.below(24) as usize;
                seg.extend_from_slice(&(len as u16).to_be_bytes());
                seg.extend((0..len.saturating_sub(2)).map(|_| rng.byte()));
            }
            b.splice(i..i, seg);
        }
        2 | 3 if markers.len() > 1 => {
            // From one marker to the next: taken out, or copied to another marker.
            let k = rng.below(markers.len() as u64 - 1) as usize;
            let (from, to) = (markers[k], markers[k + 1]);
            let seg: Vec<u8> = b[from..to].to_vec();
            if rng.chance(1, 2) {
                b.drain(from..to);
            } else {
                let at = pick(rng, &markers);
                b.splice(at..at, seg);
            }
        }
        4 if !markers.is_empty() => {
            // A length: random, or a few bytes off.
            let at = pick(rng, &markers) + 2;
            if at + 2 <= b.len() {
                let old = u16::from_be_bytes([b[at], b[at + 1]]);
                let new = if rng.chance(1, 2) {
                    (rng.next_u64() & 0xFFFF) as u16
                } else {
                    old.wrapping_add(rng.below(9) as u16).wrapping_sub(4)
                };
                b[at..at + 2].copy_from_slice(&new.to_be_bytes());
            }
        }
        _ if !markers.is_empty() => {
            // A frame's or a scan's byte: its sizes, components, factors, selectors.
            let at = pick(rng, &markers) + 4 + rng.below(8) as usize;
            if at < b.len() {
                b[at] = rng.byte();
            }
        }
        _ => {}
    }
}

/// `rounds` rounds of 1 to 4 changes to the fixtures: the count of panics (never), of pictures
/// decoded to their size, of each reason, and the slowest input.
fn structural_fuzz(seed: u64, rounds: usize) {
    let mut rng = Rng::new(seed);
    let (mut panics, mut ok) = (0, 0);
    let mut reasons = std::collections::BTreeMap::<&str, usize>::new();
    let mut slowest = (std::time::Duration::ZERO, String::new());
    for round in 0..rounds {
        let mut b = ALL[round % ALL.len()].to_vec();
        for _ in 0..=rng.below(4) {
            mutate(&mut b, &mut rng);
        }
        let start = std::time::Instant::now();
        let got = std::panic::catch_unwind(|| match read_header(&b) {
            Ok(h) => (Some(h), decode(&b, &h)),
            Err(miss) => (None, Err(miss)),
        });
        let took = start.elapsed();
        let Ok((h, got)) = got else {
            panics += 1;
            continue;
        };
        match got {
            Ok(rgb) => {
                assert_eq!(rgb.len() as u64, h.unwrap().output_bytes(), "round {round}");
                ok += 1;
            }
            Err(miss) if miss == DECODER_PANIC => panics += 1,
            Err((_, detail)) => *reasons.entry(detail).or_default() += 1,
        }
        if took > slowest.0 {
            let shape = h.map_or("no header".into(), |h| {
                format!(
                    "{} x {}, {} components, progressive {}, {} scans",
                    h.width, h.height, h.components, h.progressive, h.scans
                )
            });
            slowest = (took, format!("{} bytes, {shape}", b.len()));
        }
    }
    println!("seed {seed}: {rounds} rounds, {panics} panics, {ok} decoded to their size");
    for (detail, n) in &reasons {
        println!("seed {seed}:   {n} {detail}");
    }
    println!(
        "seed {seed}: slowest {:.1} ms: {}",
        slowest.0.as_secs_f64() * 1000.0,
        slowest.1
    );
    assert_eq!(panics, 0);
}

#[test]
#[ignore = "a measurement (spec 0001 §9): run in release with --ignored --nocapture"]
fn a_structural_fuzz_never_panics() {
    structural_fuzz(59, 200_000);
}

/// An Adobe APP14 of colour transform `t`.
fn adobe_segment(t: u8) -> Vec<u8> {
    let mut app = b"\xFF\xEE\x00\x0EAdobe\x00\x64\x00\x00\x00\x00".to_vec();
    app.push(t);
    app
}

/// BASELINE with an Adobe APP14 of colour transform `t` before its frame.
fn adobe(t: u8) -> Vec<u8> {
    before_frame(&adobe_segment(t))
}

/// BASELINE with its components' ids `R`, `G`, `B`, in its frame and its scan.
fn rgb_ids() -> Vec<u8> {
    let mut b = BASELINE.to_vec();
    let s = sof_at(&b);
    let sos = b.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    for (i, id) in b"RGB".iter().enumerate() {
        b[s + 10 + 3 * i] = *id;
        b[sos + 5 + 2 * i] = *id;
    }
    b
}

#[test]
fn an_rgb_coded_picture_is_unkeyed_and_drawn() {
    // As the crate reads it: an Adobe transform 0 (its CMYK, 3 components made RGB) or ids R, G, B
    // is copied with no YCbCr to RGB.
    for b in [adobe(0), rgb_ids()] {
        let h = header(&b);
        assert!(h.rgb);
        assert_eq!(h.unkeyed(), Some(Unkeyed::Colour));
        let rgb = both(&b).unwrap();
        assert_eq!(rgb.len(), W * H * 3);
        assert_ne!(rgb, decoded(BASELINE));
    }
    // Ids R, G, B win over a transform 2, as in the crate.
    let mut b = rgb_ids();
    let s = sof_at(&b);
    b.splice(s..s, adobe_segment(2));
    assert!(header(&b).rgb);
    assert_eq!(both(&b).map(|v| v.len()), Ok(W * H * 3));
    // Transform 1 is YCbCr, as none: keyed, the same pixels.
    let b = adobe(1);
    assert!(!header(&b).rgb);
    assert_eq!(header(&b).unkeyed(), None);
    assert_eq!(decoded(&b), decoded(BASELINE));
    // The last transform holds.
    let mut b = adobe(0);
    let s = sof_at(&b);
    b.splice(s..s, adobe_segment(1));
    assert!(!header(&b).rgb);
    // Transform 2 on 3 components is the crate's YCCK, 4 components: another size. A transform
    // past 2, or an Adobe segment too short for one, is the crate's error.
    assert_eq!(both(&adobe(2)), Err(OTHER_SIZE));
    assert_eq!(both(&adobe(3)), Err(HEADERS));
    assert_eq!(
        both(&before_frame(b"\xFF\xEE\x00\x0BAdobe\x00\x64\x00\x00")),
        Err(HEADERS)
    );
}

#[test]
fn each_comparison_with_the_decoder_s_reading_is_held() {
    let size = W * H * 3;
    // The size: the sides swapped, the same output bytes.
    let mut h = header(BASELINE);
    (h.width, h.height) = (16, 24);
    assert_eq!(decode(BASELINE, &h), Err(OTHER_SIZE));
    // The frame's components: 4 against the crate's 3 (its colour YCCK, of 4).
    let mut h = header(&adobe(2));
    h.components = 4;
    assert_eq!(decode(&adobe(2), &h), Err(OTHER_SIZE));
    // The colour's components: YCCK (4) against the frame's 3.
    assert_eq!(decode(&adobe(2), &header(&adobe(2))), Err(OTHER_SIZE));
    // The output's bytes.
    assert_eq!(
        decode_checked(BASELINE, &header(BASELINE), size - 3),
        Err(OTHER_SIZE)
    );
    // The frame's kind, either way.
    let mut h = header(PROGRESSIVE);
    h.progressive = false;
    assert_eq!(decode(PROGRESSIVE, &h), Err(OTHER_FRAME));
    let mut h = header(BASELINE);
    h.progressive = true;
    assert_eq!(decode(BASELINE, &h), Err(OTHER_FRAME));
    // The largest sampling factors.
    let mut h = header(SUBSAMPLED);
    h.sampling = (1, 1);
    assert_eq!(decode(SUBSAMPLED, &h), Err(OTHER_FRAME));
    let mut h = header(BASELINE);
    h.sampling = (3, 1);
    assert_eq!(decode(BASELINE, &h), Err(OTHER_FRAME));
    // The colour, either way.
    let mut h = header(BASELINE);
    h.rgb = true;
    assert_eq!(decode(BASELINE, &h), Err(OTHER_COLOUR));
    let mut h = header(&adobe(0));
    h.rgb = false;
    assert_eq!(decode(&adobe(0), &h), Err(OTHER_COLOUR));
    // Headers the crate cannot read: a quantization table of number 15.
    let mut b = BASELINE.to_vec();
    let dqt = b.windows(2).position(|w| w == [0xFF, 0xDB]).unwrap();
    b[dqt + 4] = 0x0F;
    assert_eq!(read_header(&b).map(|_| ()), Ok(()));
    assert_eq!(both(&b), Err(HEADERS));
}

#[test]
fn sample_ratio_names_each_pair_as_the_crate_does() {
    assert_eq!(sample_ratio((1, 1)), SampleRatios::None);
    assert_eq!(sample_ratio((1, 2)), SampleRatios::V);
    assert_eq!(sample_ratio((2, 1)), SampleRatios::H);
    assert_eq!(sample_ratio((2, 2)), SampleRatios::HV);
    assert_eq!(sample_ratio((4, 3)), SampleRatios::Generic(4, 3));
}

#[test]
fn no_memory_for_the_pixels_is_named() {
    assert_eq!(output_buffer(usize::MAX), Err(MEMORY));
}

#[test]
fn the_unkeyed_rules_are_in_order() {
    let mut h = header(SUBSAMPLED);
    h.components = 1;
    h.orientation = Orientation::Value(3);
    assert_eq!(h.unkeyed(), Some(Unkeyed::Orientation));
    h.orientation = Orientation::Absent;
    assert_eq!(h.unkeyed(), Some(Unkeyed::Components));
    h.components = 3;
    h.rgb = true;
    assert_eq!(h.unkeyed(), Some(Unkeyed::Colour));
    h.rgb = false;
    assert_eq!(h.unkeyed(), Some(Unkeyed::Subsampled));
    for (u, name) in [
        (Unkeyed::Orientation, "orientation"),
        (Unkeyed::Components, "components"),
        (Unkeyed::Colour, "colour"),
        (Unkeyed::Subsampled, "subsampled"),
    ] {
        assert_eq!(u.as_str(), name);
    }
}

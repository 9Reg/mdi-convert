//! Whole pages, from the strip to the pixels: against the whole plane at once
//! (`transform/tests/reference.rs`) fed with the coefficients the strip was made of.

use super::enc::{Sub, strip, tile};
use super::reference::{full, random_symbols, strip_of};
use super::{bs, page, refused};
use crate::common::{Entry, PageSpec, build_tiff};
use crate::container::{Document, Page, PageKind};
use crate::enc::Rng;
use crate::raster::ptc::band::Band;
use crate::raster::ptc::layout::{Header, Substream};
use crate::raster::ptc::transform::tests as transform;
use crate::raster::{Colour, decode_ptc};
use crate::refusal::{Code, Refusal};

/// The three quantisers a header may have (MDI-FORMAT §10).
const QUANTISERS: [u32; 3] = [0xd567, 0x4cd36, 0x8ed91];

/// Every row of a page. Each chunk is whole rows, one to sixteen, and nothing follows the last, nor
/// an error.
fn decoded(page: &Page<'_>) -> Result<Vec<u8>, Refusal> {
    let mut picture = decode_ptc(page)?;
    assert_eq!(
        (picture.width(), picture.height()),
        (page.width, page.height)
    );
    let samples = picture.colour().samples();
    assert_eq!(samples, usize::from(page.samples_per_pixel));
    let stride = picture.stride();
    assert_eq!(stride, page.width as usize * samples);
    let mut out = Vec::new();
    loop {
        match picture.next_rows() {
            Ok(Some(rows)) => {
                assert!(rows.len() % stride == 0 && (1..=16).contains(&(rows.len() / stride)));
                out.extend_from_slice(rows);
            }
            end => {
                let end = end.map(|_| ());
                assert!(matches!(picture.next_rows(), Ok(None)));
                end?;
                break;
            }
        }
    }
    assert_eq!(out.len(), stride * page.height as usize);
    Ok(out)
}

/// The pixels of a page of these coefficients, `planes` by band then component, by the whole plane.
fn whole_plane(w: u32, h: u32, quantiser: u32, planes: &[Vec<Band>]) -> Vec<u8> {
    let comps = planes[0].len();
    transform::reference::pixels(&transform::Page {
        shape: transform::shape(w as usize, h as usize, comps == 3, quantiser as i32),
        bands: (0..comps)
            .map(|c| planes.iter().map(|b| b[c].values.clone()).collect())
            .collect(),
    })
}

/// A page of random substreams decodes to the whole plane's pixels.
fn check_random(seed: u64, w: u32, h: u32, comps: u16, quantiser: u32) {
    let mut rng = Rng::new(seed);
    let (strip, planes) = strip_of(w, h, comps, quantiser, |m, chroma| {
        random_symbols(&mut rng, m, chroma)
    });
    let pixels = decoded(&page(&strip, w, h, comps)).unwrap();
    assert!(
        pixels == whole_plane(w, h, quantiser, &planes),
        "{w} x {h}, {comps} components, {quantiser:#x}"
    );
}

#[test]
fn a_page_decodes_to_the_whole_plane_s_pixels_at_every_quantiser() {
    for (i, quantiser) in QUANTISERS.into_iter().enumerate() {
        for comps in [1, 3] {
            check_random(10 + i as u64, 70, 50, comps, quantiser);
        }
    }
}

#[test]
fn the_window_s_memory_at_the_caps() {
    // 20,000 across, three components, no value coded: every allocation is at its largest.
    let (strip, _) = strip_of(20_000, 40, 3, QUANTISERS[0], |_, _| vec![]);
    let page = page(&strip, 20_000, 40, 3);
    let mut picture = decode_ptc(&page).unwrap();
    assert_eq!(picture.pixels.allocated(), 14_400_016);
    while picture.next_rows().unwrap().is_some() {
        assert_eq!(picture.pixels.allocated(), 14_400_016);
    }
    // While a band is decoded: the substreams of 79 tiles, and one substream's values, whose list
    // grows to at most twice its length.
    let substreams = picture.header.substreams(0).unwrap();
    assert_eq!(substreams.len(), 79 * 3);
    let scratch = substreams.capacity() * size_of::<Substream<'_>>() + 2 * 4096 * 4;
    assert!(scratch < 64 << 10, "{scratch}");
    assert!(14_400_016 + scratch < 64 << 20);
}

#[test]
fn every_size_of_the_list_decodes_to_the_whole_plane_s_pixels() {
    let mut seed = 100;
    for w in [2, 16, 31, 32, 63, 64, 65, 255, 256, 257] {
        for h in [1, 15, 16, 17, 31, 32, 33] {
            for comps in [1, 3] {
                seed += 1;
                check_random(seed, w, h, comps, QUANTISERS[seed as usize % 3]);
            }
        }
    }
    // One pixel across: grey, and refused in colour.
    check_random(7, 1, 33, 1, QUANTISERS[1]);
    let (strip, _) = strip_of(1, 33, 3, QUANTISERS[0], |_, _| vec![]);
    refused(
        decode_ptc(&page(&strip, 1, 33, 3)),
        Code::PtcHeader,
        &["width 1"],
    );
}

#[test]
fn the_largest_values_and_dc_sums_decode_to_the_whole_plane_s_pixels() {
    // The largest values that follow one another: 2^22 - 1 is 4095 ones, then 10 ones, after a value
    // that takes kr to 10. 16 at a substream's start, of one sign (their sum is the largest DC a
    // stream holds) or of random signs, and 20 in its second segment; a tile's 65,535 bytes hold no
    // more.
    let mut rng = Rng::new(3);
    for (w, random) in [(256, false), (256, true), (300, true)] {
        let (strip, planes) = strip_of(w, 20, 3, QUANTISERS[2], |m, _| {
            (0..16 * m + 20)
                .map(|i| {
                    let v = match i {
                        // 4095 ones with kr 1: kr is 10 after it.
                        _ if i == 0 || i == 16 * m => 8192,
                        // 4095 ones with kr 10.
                        _ if i < 16 || i > 16 * m => (1 << 22) - 1,
                        _ => 0,
                    };
                    if random && rng.chance(1, 2) { -v } else { v }
                })
                .collect()
        });
        if !random {
            let dc = planes[0][0].values.iter().copied().max();
            assert_eq!(dc, Some(8192 + 15 * ((1 << 22) - 1)));
        }
        let pixels = decoded(&page(&strip, w, 20, 3)).unwrap();
        assert!(pixels == whole_plane(w, 20, QUANTISERS[2], &planes));
    }
}

#[test]
fn a_fault_in_the_lowest_band_is_met_after_the_rows_above_it() {
    let (mut strip, _) = strip_of(40, 100, 3, QUANTISERS[0], |_, _| vec![]);
    // 8 bands; band 0, the image's bottom, is the first after the table: its tile's length.
    let at = 86 + 4 * 8;
    strip[at..at + 2].copy_from_slice(&0u16.to_le_bytes());
    let page = page(&strip, 40, 100, 3);
    let mut picture = decode_ptc(&page).unwrap();
    let mut rows = 0;
    let refusal = loop {
        match picture.next_rows() {
            Ok(Some(some)) => rows += some.len() / picture.stride(),
            Ok(None) => panic!("not refused"),
            Err(refusal) => break refusal,
        }
    };
    assert_eq!(refusal.code, Code::PtcLayout);
    assert!(refusal.detail.contains("band 0 tile 0"), "{refusal}");
    // Bands 7 to 1 complete 6 + 6 x 16 rows of the plane, 28 of them above the image.
    assert_eq!(rows, 102 - 28);
    assert!(matches!(picture.next_rows(), Ok(None)));
}

#[test]
fn a_coder_fault_in_any_component_of_any_band_refuses_the_page() {
    // §10: the coder refuses a left-over 1 bit. One DC of 1 (`1 0 0 0 0`) is a good substream; with
    // three more bits, the last set, it is not. 32 x 32 is two bands of one tile; the fault is put
    // in each component of each band, and the page must meet it through `next_rows`.
    let none = || Sub {
        count: 0,
        bits: vec![],
    };
    for comps in [1u16, 3] {
        for band in 0..2 {
            for bad in 0..usize::from(comps) {
                let page_with = |bits: &str| {
                    let mut subs = vec![none(); usize::from(comps)];
                    subs[bad] = Sub {
                        count: 1,
                        bits: bs(bits),
                    };
                    let mut bands = vec![tile(&vec![none(); usize::from(comps)]); 2];
                    bands[band] = tile(&subs);
                    strip(32, 32, comps, QUANTISERS[0], &bands)
                };
                let good = page_with("1 0 0 0 0");
                assert!(decoded(&page(&good, 32, 32, comps)).is_ok());
                let faulty = page_with("1 0 0 0 0 001");
                refused(
                    decoded(&page(&faulty, 32, 32, comps)),
                    Code::PtcCoder,
                    &["a bit left at the end is 1"],
                );
            }
        }
    }
}

/// What the whole page does with a strip: the code of the refusal, `None` when every row decoded.
fn outcome(strip: &[u8], w: u32, h: u32, comps: u16) -> Option<Code> {
    decoded(&page(strip, w, h, comps)).err().map(|r| r.code)
}

/// Sets the strip's two lengths to what it has.
fn relength(strip: &mut [u8]) {
    let body = (strip.len() as u32 - 86).to_le_bytes();
    strip[20..24].copy_from_slice(&body);
    strip[40..44].copy_from_slice(&body);
}

/// A strip of a page of 40 x 40, of random substreams.
fn small(seed: u64, comps: u16) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    strip_of(40, 40, comps, QUANTISERS[1], |m, chroma| {
        random_symbols(&mut rng, m, chroma)
    })
    .0
}

#[test]
fn a_strip_cut_at_every_byte_or_with_any_header_or_table_byte_changed() {
    // 40 x 40 has 4 bands: the header is 86 bytes, the table 16 more. The undamaged strip decodes;
    // a cut strip, whose length fields (20 and 40) are not its own, is `ptc-header`; with them made
    // right it is `ptc-header` inside the table and `ptc-layout` past it; a changed header byte is
    // `ptc-header` and a changed table byte `ptc-layout`. A resolution changed at both places is
    // the one change that decodes.
    let table_end = 86 + 4 * 4;
    for comps in [1, 3] {
        let strip = small(21, comps);
        assert_eq!(outcome(&strip, 40, 40, comps), None);
        for cut in 0..strip.len() {
            let mut s = strip[..cut].to_vec();
            let got = outcome(&s, 40, 40, comps);
            assert_eq!(got, Some(Code::PtcHeader), "cut at {cut}");
            if cut >= 86 {
                relength(&mut s);
                let want = if cut < table_end {
                    Code::PtcHeader
                } else {
                    Code::PtcLayout
                };
                let got = outcome(&s, 40, 40, comps);
                assert_eq!(got, Some(want), "cut at {cut}, lengths right");
            }
        }
        for at in 0..table_end {
            for v in [0, 255, strip[at].wrapping_add(1)] {
                if v == strip[at] {
                    continue;
                }
                let mut s = strip.clone();
                s[at] = v;
                let want = if at < 86 {
                    Code::PtcHeader
                } else {
                    Code::PtcLayout
                };
                assert_eq!(
                    outcome(&s, 40, 40, comps),
                    Some(want),
                    "byte {at} set to {v}"
                );
            }
        }
        let mut s = strip.clone();
        for at in [68, 72] {
            s[at..at + 4].copy_from_slice(&2835u32.to_le_bytes());
        }
        assert_eq!(outcome(&s, 40, 40, comps), None);
    }
}

#[test]
fn every_length_and_count_set_to_its_edges_and_the_bits_replaced() {
    // One tile a band, four bands.
    let (same, layout, coder) = fields_at_their_edges(22, 40, 40);
    assert!(
        same > 10 && layout > 100 && coder > 10,
        "{same} {layout} {coder}"
    );
}

#[test]
fn the_same_on_a_page_of_several_tiles_a_band_and_several_bands() {
    // 300 x 70: six bands of two tiles, the second 44 across (4 luma macroblocks), so a field of
    // each tile position, of each band and of each component is set.
    let (same, layout, coder) = fields_at_their_edges(23, 300, 70);
    assert!(
        same > 100 && layout > 500 && coder > 100,
        "{same} {layout} {coder}"
    );
}

/// Every length and count of a made-up page of `w` x `h` pixels, in one component and in three,
/// set in turn to 0, 1, the value it has, its cap and one more, and 65,535; and the bits of every
/// substream replaced by all 0, all 1 and random bytes. A length field that is not the strip's own
/// is `ptc-layout`, as is a count over the full count or a count of 0 with bits; the bits of a
/// substream set to all 0, all 1 or random are `ptc-coder`; a field set to the value it has
/// decodes. A tile's length is capped by the bytes left in its band, a substream's by the bytes
/// left in its tile, a count by the full count. Returns how many strips decoded, how many were
/// `ptc-layout` and how many `ptc-coder`.
fn fields_at_their_edges(seed: u64, w: u32, h: u32) -> (usize, usize, usize) {
    let mut rng = Rng::new(31);
    let (mut same, mut layout, mut coder) = (0, 0, 0);
    for comps in [1u16, 3] {
        let mut values = Rng::new(seed);
        let strip = strip_of(w, h, comps, QUANTISERS[1], |m, chroma| {
            random_symbols(&mut values, m, chroma)
        })
        .0;
        let parsed = page(&strip, w, h, comps);
        let header = Header::read(&parsed).unwrap();
        let mut note = |s: &[u8], want: &[Option<Code>], what: &str| {
            let got = outcome(s, w, h, comps);
            assert!(want.contains(&got), "{what}: {got:?}, wanted {want:?}");
            match got {
                None => same += 1,
                Some(Code::PtcLayout) => layout += 1,
                _ => coder += 1,
            }
        };
        // Every field at its place: a tile's length, then each substream's length and count.
        let mut at = 86 + 4 * header.bands();
        for b in 0..header.bands() {
            let subs = header.substreams(b).unwrap();
            let tiles: Vec<&[Substream<'_>]> = subs.chunks(usize::from(comps)).collect();
            let lens: Vec<usize> = tiles
                .iter()
                .map(|t| 2 + t.iter().map(|s| 4 + s.bits.len()).sum::<usize>())
                .collect();
            let band_end = at + lens.iter().sum::<usize>();
            for (t, (tile_subs, tile_len)) in tiles.iter().zip(&lens).enumerate() {
                let tile_end = at + tile_len;
                // (place, the value it has, the least it may be, its cap, whether a count)
                let mut places =
                    vec![(at, *tile_len, 2 + 4 * tile_subs.len(), band_end - at, false)];
                at += 2;
                for s in *tile_subs {
                    let count = strip[at + 2] as usize | (strip[at + 3] as usize) << 8;
                    places.push((at, 4 + s.bits.len(), 4, tile_end - at, false));
                    places.push((at + 2, count, 0, full(s.component > 0, s.m), true));
                    for bits in 0..4 {
                        let mut c = strip.clone();
                        for byte in &mut c[at + 4..at + 4 + s.bits.len()] {
                            *byte = match bits {
                                0 => 0,
                                1 => 255,
                                _ => rng.byte(),
                            };
                        }
                        // No bits, nothing changed: the strip as it was. All 0 and all 1 are
                        // refused; random bytes of a short substream may be a stream.
                        let want: &[Option<Code>] = if s.bits.is_empty() {
                            &[None]
                        } else if bits < 2 {
                            &[Some(Code::PtcCoder)]
                        } else {
                            &[None, Some(Code::PtcCoder)]
                        };
                        let what = format!("band {b} tile {t} bits of {at} to {bits}");
                        note(&c, want, &what);
                    }
                    at += 4 + s.bits.len();
                }
                for (place, have, least, cap, is_count) in places {
                    for v in [0, 1, least, have, cap, cap + 1, 65_535] {
                        let mut c = strip.clone();
                        c[place..place + 2].copy_from_slice(&(v as u16).to_le_bytes());
                        let want: &[Option<Code>] = if v == have {
                            &[None]
                        } else if !is_count || v > cap {
                            &[Some(Code::PtcLayout)]
                        } else {
                            // Another count of the same bits: the layout when it is 0 with bits,
                            // else the coder, whose end test the bits do not meet.
                            &[Some(Code::PtcLayout), Some(Code::PtcCoder)]
                        };
                        let what = format!("band {b} tile {t}: field at {place} set to {v}");
                        note(&c, want, &what);
                    }
                }
            }
            assert_eq!(at, band_end);
        }
        assert_eq!(at, strip.len());
    }
    (same, layout, coder)
}

/// A made-up MDI of one 34720 page of `strip`: tags of `w` x `h` pixels and `comps` samples of 8
/// bits (grey is photometric 1), through the container and `decode_ptc`: the pixels of its rows.
fn through_the_container(strip: &[u8], w: u32, h: u32, comps: u16) -> Result<Vec<u8>, Refusal> {
    let mut spec = PageSpec::new(34720, w, h, 0);
    spec.strip = strip.to_vec();
    if comps == 1 {
        spec = spec
            .set(Entry::shorts(258, &[8]))
            .set(Entry::short(262, 1))
            .set(Entry::short(277, 1));
    }
    let built = build_tiff(&[spec]);
    let doc = Document::parse(&built.bytes)?;
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(doc.pages[0].kind, PageKind::Ptc);
    decoded(&doc.pages[0])
}

#[test]
fn a_made_up_mdi_of_a_34720_page_decodes_to_the_whole_plane_s_pixels() {
    // The container reads the page's tags, `decode_ptc` the strip: colour and grey, at each
    // quantiser, a page of one tile and of two, odd sizes.
    for (i, (w, h)) in [(70, 50), (131, 33), (300, 40)].into_iter().enumerate() {
        for comps in [1u16, 3] {
            let quantiser = QUANTISERS[(i + usize::from(comps)) % 3];
            let mut rng = Rng::new(40 + i as u64);
            let (strip, planes) = strip_of(w, h, comps, quantiser, |m, chroma| {
                random_symbols(&mut rng, m, chroma)
            });
            let pixels = through_the_container(&strip, w, h, comps).unwrap();
            assert!(
                pixels == whole_plane(w, h, quantiser, &planes),
                "{w} x {h}, {comps} components, {quantiser:#x}"
            );
        }
    }
}

#[test]
fn a_header_that_disagrees_with_the_page_s_tags_is_refused() {
    // A strip of 70 x 50 in colour, under tags that say another width, height or sample count; and
    // one in grey under the tags of colour.
    let (colour, _) = strip_of(70, 50, 3, QUANTISERS[0], |_, _| vec![]);
    let (grey, _) = strip_of(70, 50, 1, QUANTISERS[0], |_, _| vec![]);
    for (strip, w, h, comps, words) in [
        (&colour, 71, 50, 3, ["width is 70", "tag 256 is 71"]),
        (&colour, 70, 51, 3, ["height is 50", "tag 257 is 51"]),
        (&colour, 70, 50, 1, ["components are 3", "tag 277 is 1"]),
        (&grey, 70, 50, 3, ["components are 1", "tag 277 is 3"]),
    ] {
        refused(
            through_the_container(strip, w, h, comps),
            Code::PtcHeader,
            &words,
        );
    }
}

/// A strip of a page of 131 x 40 that makes mid-range pixels (no saturated plane), `comps`
/// components: a DC of 30 first and small differences, LP and HP values of a third of the places,
/// a count that ends in the HP. Made by the tests' encoder from a fixed seed.
fn vector_strip(comps: u16) -> Vec<u8> {
    let mut rng = Rng::new(0x34720 + u64::from(comps));
    strip_of(131, 40, comps, QUANTISERS[1], |m, chroma| {
        let count = 16 * m + 6 * m + 3;
        let mut v: Vec<i32> = (0..count)
            .map(|i| match i {
                0 if chroma => 3,
                0 => 20,
                _ if i < m => rng.below(9) as i32 - 4,
                _ if !rng.chance(1, 3) => 0,
                _ => (1 + rng.below(3) as i32) * if rng.chance(1, 2) { 1 } else { -1 },
            })
            .collect();
        if !chroma && v.last() == Some(&0) {
            v[count - 1] = 1;
        }
        if chroma {
            v[count - 1] = -1;
        }
        v
    })
    .0
}

#[test]
fn a_strip_decodes_to_pixels_whose_hash_is_another_program_s() {
    // The hashes (FNV-1a-64 of the rows, top first; RGB, or grey) are those of a C program, not of
    // this decoder or of the whole-plane reference of these tests: `ptcfull.h` of
    // `probes/ptc-34720/` (commit a59c6a0 of this repository), built with clang and driven on the
    // strip wrapped in the smallest TIFF it reads (tags 259, 273 and 279 only). This decoder's
    // pixels were not looked at before the C program's were taken. A change of the quantiser, of
    // the order of the passes, of the chroma's upsampling or of the colour changes a hash: 1 per
    // cent of the grey pixels and 3 of the colour ones are 0 or 255.
    // The strip's own hash is fixed too, so it is the strip the C program read.
    for (comps, bytes, hash) in [
        (1u16, 0x6a05_23b0_ec72_6db1, 0x96a9_f6ca_44d2_dc5d),
        (3, 0xae53_3999_187d_0d84, 0x628c_c090_1614_91a9),
    ] {
        let strip = vector_strip(comps);
        assert_eq!(crate::enc::fnv(&strip), bytes, "strip, {comps} components");
        let pixels = decoded(&page(&strip, 131, 40, comps)).unwrap();
        assert_eq!(pixels.len(), 131 * 40 * usize::from(comps));
        assert_eq!(crate::enc::fnv(&pixels), hash, "{comps} components");
    }
}

#[test]
fn a_page_s_size_past_the_picture_caps_is_refused_before_its_strip_is_read() {
    for (w, h) in [(20_001, 1), (1, 20_001), (20_000, 6_001)] {
        refused(
            decode_ptc(&page(&[], w, h, 1)),
            Code::TooLarge,
            &["picture page"],
        );
    }
}

#[test]
#[ignore = "a worst-case time; run in release"]
fn a_page_at_the_pixel_cap_in_few_bytes_and_in_many_values() {
    // 120 Mpx with no value, then 12 Mpx with every value coded (a tenth of the page).
    for (h, dense) in [(6_000, false), (600, true)] {
        let (strip, _) = strip_of(20_000, h, 3, QUANTISERS[2], |m, chroma| {
            let n = if dense { full(chroma, m) } else { 0 };
            (0..n).map(|i| if i % 2 == 0 { 3 } else { -2 }).collect()
        });
        let start = std::time::Instant::now();
        let page = page(&strip, 20_000, h, 3);
        let mut picture = decode_ptc(&page).unwrap();
        while picture.next_rows().unwrap().is_some() {}
        let took = start.elapsed();
        println!("20000 x {h}, {} strip bytes: {took:.2?}", strip.len());
        assert!(took.as_secs_f64() < 10.0);
    }
}

#[test]
fn a_page_says_its_size_and_colour_and_debug_shows_no_pixel() {
    for (comps, colour, text) in [
        (1, Colour::Grey, "PtcPage(40 x 20, Grey)"),
        (3, Colour::Rgb, "PtcPage(40 x 20, Rgb)"),
    ] {
        let (strip, _) = strip_of(40, 20, comps, QUANTISERS[0], |_, _| vec![]);
        let page = page(&strip, 40, 20, comps);
        let picture = decode_ptc(&page).unwrap();
        assert_eq!(picture.colour(), colour);
        assert_eq!(format!("{picture:?}"), text);
    }
}

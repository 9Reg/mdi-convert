//! ISF streams of MDI-FORMAT §13.3, made up by `tests/enc/marks.rs` from the spec: round trips of
//! both tools and every transform tag, every fault of §13.8 "for one stroke" by its detail, the
//! caps of spec 0001 §8 at their limit and one past, and hostile bytes.

#![allow(clippy::needless_range_loop)] // The tables are named by their number, as §13.3 does.

use super::{Error, Ink, array, read};
use crate::enc::marks::{
    HIGHLIGHTER, PEN, TABLES, array as enc_array, attr_block, bases as enc_bases, code_of,
    highlighter_isf, isf, pen_isf, pen_tags, put_code, sized_tag, stroke_bytes, stroke_tags,
    transform_tag, value_tag, varint_bytes,
};
use crate::enc::{BitWriter, Rng};
use crate::marks::{
    Budget, Fault, MAX_FILE_POINTS, MAX_PAGE_POINTS, MAX_POINT_PIXELS, Tool, Totals,
};

const DPI: [f64; 2] = [300.0, 200.0];

fn read_at(d: &[u8], dpi: [f64; 2]) -> Result<Ink, Error> {
    let mut totals = Totals::default();
    let mut budget = Budget {
        totals: &mut totals,
        marks: 0,
        points: 0,
        page_over: false,
    };
    read(d, dpi, &mut budget)
}

fn ok(d: &[u8]) -> Ink {
    match read_at(d, DPI) {
        Ok(i) => i,
        Err(e) => panic!("refused: {e:?}"),
    }
}

fn fails(d: &[u8], fault: Fault, detail: &str) {
    match read_at(d, DPI) {
        Ok(i) => panic!("read {} points, wanted {fault} ({detail})", i.points.len()),
        Err((f, d)) => assert_eq!((f, d), (fault, detail)),
    }
}

fn isf_fails(d: &[u8], detail: &str) {
    fails(d, Fault::Isf, detail);
}

/// The page pixel of a packet value through scale `a` and shift `e` at `dpi`, in the keyed probe's
/// order (`probes/marks/marksin.py`: s = dpi / 2540, then (a x + e) × s).
fn px(a: f64, e: f64, v: i64, dpi: f64) -> f64 {
    (a * v as f64 + e) * (dpi / 2540.0)
}

#[test]
fn points_are_scaled_in_the_keyed_probes_order() {
    // Review F9: the reader computed (a v + e) × dpi / 2540, which differs in the last bit from the
    // probe's (a v + e) × (dpi / 2540) for some values. Take values where the two differ, at both
    // axes' dpi, and check the reader gives the probe's.
    let other = |v: i64, dpi: f64| v as f64 * dpi / 2540.0;
    let differ = |dpi: f64| -> Vec<i64> {
        (1..100_000)
            .filter(|&v| px(1.0, 0.0, v, dpi) != other(v, dpi))
            .take(5)
            .collect()
    };
    let (xs, ys) = (differ(DPI[0]), differ(DPI[1]));
    assert_eq!((xs.len(), ys.len()), (5, 5));
    let ink = ok(&isf(&plain(&PEN, &xs, &ys)));
    for (i, p) in ink.points.iter().enumerate() {
        assert_eq!(p[0], px(1.0, 0.0, xs[i], DPI[0]));
        assert_eq!(p[1], px(1.0, 0.0, ys[i], DPI[1]));
        assert_ne!(p[0], other(xs[i], DPI[0]));
    }
}

/// A stroke of X and Y only (no tag 5) and transform 16 of 1:1, attributes `attrs`.
fn plain(attrs: &[(u64, u64)], xs: &[i64], ys: &[i64]) -> Vec<Vec<u8>> {
    vec![
        sized_tag(3, &attr_block(attrs)),
        transform_tag(16, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        sized_tag(
            10,
            &stroke_bytes(xs.len() as u64, &[enc_array(2, xs), enc_array(2, ys)]),
        ),
    ]
}

/// The pen's tags with the tag starting with `tag` replaced by `with`.
fn pen_with(tag: u8, with: Vec<u8>) -> Vec<u8> {
    let tags: Vec<Vec<u8>> = pen_tags()
        .into_iter()
        .map(|t| if t[0] == tag { with.clone() } else { t })
        .collect();
    isf(&tags)
}

fn pen_without(tag: u8) -> Vec<u8> {
    let tags: Vec<Vec<u8>> = pen_tags().into_iter().filter(|t| t[0] != tag).collect();
    isf(&tags)
}

// ---------------------------------------------------------------- the encoder against the spec

#[test]
fn encoder_bases_are_the_spec_table() {
    // MDI-FORMAT §13.3's base column, so the encoder is the spec's and not the reader's.
    let spec: [&[u64]; 8] = [
        &[0, 1, 2, 4, 12, 44, 172, 2220, 34988, 8423596],
        &[0, 1, 2, 3, 5, 13, 141, 2189, 34957, 8423565],
        &[0, 1, 2, 3, 4, 6, 14, 142, 8334, 2105486],
        &[0, 1, 3, 5, 9, 25, 153, 2201, 34969, 8423577],
        &[0, 1, 5, 13, 29, 157, 2205, 34973, 8423581],
        &[0, 1, 9, 41, 169, 2217, 34985, 8423593],
        &[0, 1, 33, 161, 2209, 34977, 8423585],
        &[0, 1, 65, 193, 2241, 35009, 8423617],
    ];
    for (t, want) in spec.iter().enumerate() {
        assert_eq!(enc_bases(t), want.to_vec(), "table {t}");
        assert_eq!(
            super::bases(TABLES[t])[..want.len()],
            want[..],
            "reader, table {t}"
        );
    }
}

// ---------------------------------------------------------------- round trips

#[test]
fn pen_round_trip() {
    let ink = ok(&pen_isf());
    assert_eq!(ink.tool, Tool::Pen);
    assert_eq!((ink.colour, ink.width, ink.height), (255, 15, 15));
    let want: Vec<[f64; 2]> = [(10, 5), (20, 5), (35, -7)]
        .iter()
        .map(|&(x, y)| [px(1.0, 0.0, x, 300.0), px(1.0, 0.0, y, 200.0)])
        .collect();
    assert_eq!(ink.points, want);
}

#[test]
fn highlighter_round_trip_through_its_transform() {
    let ink = ok(&highlighter_isf());
    assert_eq!(ink.tool, Tool::Highlighter);
    assert_eq!((ink.colour, ink.width, ink.height), (65535, 3, 175));
    assert_eq!(
        ink.points,
        vec![
            [px(2.0, 4.0, 1000, 300.0), px(3.0, 5.0, -300, 200.0)],
            [px(2.0, 4.0, 2000, 300.0), px(3.0, 5.0, 400, 200.0)],
        ]
    );
}

#[test]
fn pen_without_colour_is_black() {
    let ink = ok(&isf(&plain(&PEN[1..], &[1], &[2])));
    assert_eq!((ink.tool, ink.colour), (Tool::Pen, 0));
}

#[test]
fn every_transform_tag_round_trips() {
    // 16: a b c d e f; 17: a (= d); 18: a, d; 20: e, f (a = d = 1); 21: a, d, e, f (§13.3).
    let cases: [(u64, &[f32], [f64; 4]); 5] = [
        (16, &[2.0, 0.0, 0.0, 0.5, 7.0, -3.0], [2.0, 0.5, 7.0, -3.0]),
        (17, &[1.5], [1.5, 1.5, 0.0, 0.0]),
        (18, &[2.0, 4.0], [2.0, 4.0, 0.0, 0.0]),
        (20, &[-9.0, 11.0], [1.0, 1.0, -9.0, 11.0]),
        (21, &[0.25, 8.0, 1.0, 2.0], [0.25, 8.0, 1.0, 2.0]),
    ];
    for (tag, values, [a, d, e, f]) in cases {
        let mut tags = plain(&PEN, &[100, -50], &[7, 70]);
        tags[1] = transform_tag(tag, values);
        let ink = ok(&isf(&tags));
        assert_eq!(
            ink.points,
            vec![
                [px(a, e, 100, 300.0), px(d, f, 7, 200.0)],
                [px(a, e, -50, 300.0), px(d, f, 70, 200.0)],
            ],
            "tag {tag}"
        );
    }
}

#[test]
fn negative_zero_shear_is_zero() {
    let mut tags = plain(&PEN, &[1], &[1]);
    tags[1] = transform_tag(16, &[1.0, -0.0, -0.0, 1.0, 0.0, 0.0]);
    ok(&isf(&tags));
}

#[test]
fn table_of_blocks_and_its_index() {
    let table: Vec<u8> = [attr_block(&HIGHLIGHTER), attr_block(&PEN)]
        .iter()
        .flat_map(|b| {
            let mut v = varint_bytes(b.len() as u64);
            v.extend(b);
            v
        })
        .collect();
    for (index, tool) in [
        (None, Tool::Highlighter),
        (Some(0), Tool::Highlighter),
        (Some(1), Tool::Pen),
    ] {
        let mut tags = plain(&PEN, &[1, 2], &[3, 4]);
        tags[0] = sized_tag(2, &table);
        if let Some(i) = index {
            tags.insert(1, value_tag(9, i));
        }
        assert_eq!(ok(&isf(&tags)).tool, tool, "index {index:?}");
    }
    let mut tags = plain(&PEN, &[1, 2], &[3, 4]);
    tags[0] = sized_tag(2, &table);
    tags.insert(1, value_tag(9, 2));
    isf_fails(&isf(&tags), "an attribute index at or past its table");
    // A bad block in the table is a fault even when the index does not name it.
    let mut bad = table.clone();
    bad.extend(varint_bytes(2));
    bad.extend([73, 1]);
    tags[0] = sized_tag(2, &bad);
    tags[1] = value_tag(9, 0);
    isf_fails(&isf(&tags), "an unknown attribute");
}

#[test]
fn index_of_a_single_block_and_of_the_transform() {
    let mut tags = plain(&PEN, &[1], &[1]);
    tags.insert(0, value_tag(9, 0));
    tags.insert(0, value_tag(23, 0));
    ok(&isf(&tags));
    let mut tags = plain(&PEN, &[1], &[1]);
    tags.insert(0, value_tag(9, 1));
    isf_fails(&isf(&tags), "an attribute index at or past its table");
    let mut tags = plain(&PEN, &[1], &[1]);
    tags.insert(0, value_tag(23, 1));
    isf_fails(&isf(&tags), "a transform index at or past its table");
}

#[test]
fn skipped_tags_are_skipped() {
    // 29, 25, 30 and 0: a length and bytes, never read.
    let mut tags = plain(&PEN, &[3], &[4]);
    for t in [29, 25, 30, 0] {
        tags.insert(0, sized_tag(t, &[0xff; 9]));
    }
    ok(&isf(&tags));
}

// ---------------------------------------------------------------- the arrays

/// Codes `c` (second differences) to values, as §13.3 integrates them.
fn integrate(codes: &[i64]) -> Vec<i64> {
    let (mut v, mut d) = (0i64, 0i64);
    codes
        .iter()
        .map(|&c| {
            d += c;
            v += d;
            v
        })
        .collect()
}

fn decode(bytes: &[u8], n: u64) -> Result<(Vec<i64>, usize), Error> {
    let mut got = Vec::new();
    let used = array(&bytes[1..], n, bytes[0], |v| {
        got.push(v);
        Ok(())
    })?;
    Ok((got, used))
}

#[test]
fn every_code_length_of_every_table() {
    for t in 0..TABLES.len() {
        let bits = TABLES[t];
        let base = enc_bases(t);
        for q in 1..bits.len() {
            let span = 1i64 << (bits[q] - 1);
            for m in [base[q] as i64, base[q] as i64 + span - 1] {
                // Kept below 2^31: c, -c, -c, c gives the values c, c, 0, 0.
                let m = m.min((1 << 31) - 1);
                for c in [m, -m] {
                    let codes = [c, -c, -c, c, 0];
                    let values = integrate(&codes);
                    for (k, &cc) in codes.iter().enumerate() {
                        assert_eq!(code_of(t, cc).0, if cc == 0 { 0 } else { q }, "{k}");
                    }
                    let bytes = enc_array(t, &values);
                    let (got, used) = decode(&bytes, 5).unwrap();
                    assert_eq!(got, values, "table {t} q {q} c {c}");
                    assert_eq!(used, bytes.len() - 1);
                }
            }
        }
    }
}

#[test]
fn random_arrays_round_trip() {
    let mut rng = Rng::new(37686);
    for t in 0..TABLES.len() {
        for _ in 0..20 {
            let n = 1 + rng.below(300) as usize;
            let mut values = Vec::with_capacity(n);
            let mut v = 0i64;
            for _ in 0..n {
                v += rng.below(2001) as i64 - 1000;
                values.push(v);
            }
            let bytes = enc_array(t, &values);
            assert_eq!(decode(&bytes, n as u64).unwrap(), (values, bytes.len() - 1));
        }
    }
}

#[test]
fn value_below_2_31_at_its_limit_and_one_past() {
    for (v, good) in [
        ((1i64 << 31) - 1, true),
        (1 << 31, false),
        (-(1i64 << 31) + 1, true),
        (-(1i64 << 31), false),
    ] {
        let bytes = enc_array(0, &[v]);
        match decode(&bytes, 1) {
            Ok((got, _)) => assert!(good && got == vec![v], "{v}"),
            Err(e) => assert!(!good && e == (Fault::Isf, "a value of 2^31 or more"), "{v}"),
        }
    }
    // One code of magnitude 2^31: the value is 2^31.
    let (q, v) = code_of(0, 1 << 31);
    assert_eq!(q, 9);
    let mut w = BitWriter::default();
    put_code(&mut w, 0, q, v);
    let mut b2 = vec![0x80];
    b2.extend(w.out);
    assert_eq!(decode(&b2, 1), Err((Fault::Isf, "a value of 2^31 or more")));
    // 2^30, then a code 0: d stays 2^30 and the second value is 2^31, reached by the sum.
    let values = [(1i64 << 30), (1 << 31) - 1];
    let ok_bytes = enc_array(0, &values);
    assert_eq!(decode(&ok_bytes, 2).unwrap().0, values.to_vec());
    let mut w = BitWriter::default();
    let (q, v) = code_of(0, 1 << 30);
    put_code(&mut w, 0, q, v);
    put_code(&mut w, 0, 0, 0);
    let mut b3 = vec![0x80];
    b3.extend(w.out);
    assert_eq!(decode(&b3, 2), Err((Fault::Isf, "a value of 2^31 or more")));
}

#[test]
fn algorithm_bytes_outside_80_87() {
    for algo in [0x00, 0x40, 0x7f, 0x88, 0xbf, 0xc0, 0xc2, 0xff] {
        assert_eq!(
            array(&[0], 1, algo, |_| Ok(())),
            Err((Fault::Isf, "an algorithm byte outside 80-87")),
            "{algo:02x}"
        );
    }
}

#[test]
fn prefix_longer_than_the_table() {
    for t in 0..TABLES.len() {
        let len = TABLES[t].len();
        // len - 1 ones and the zero: the longest code, read.
        let mut w = BitWriter::default();
        put_code(&mut w, t, len - 1, 0);
        let mut d = vec![0x80 | t as u8];
        d.extend(&w.out);
        assert!(decode(&d, 1).is_ok(), "table {t}");
        // len ones: past the table.
        let mut w = BitWriter::default();
        for _ in 0..len {
            w.put(1, 1);
        }
        w.put(0, 40);
        let mut d = vec![0x80 | t as u8];
        d.extend(&w.out);
        assert_eq!(
            decode(&d, 1),
            Err((Fault::Isf, "a prefix longer than the table")),
            "table {t}"
        );
    }
}

#[test]
fn array_past_the_stroke_and_spare_bits() {
    let values = [5i64, -9, 300, 2];
    let bytes = enc_array(3, &values);
    // Each cut: past the stroke (in the prefix or in the bits after it).
    for cut in 1..bytes.len() {
        assert_eq!(
            decode(&bytes[..cut], 4),
            Err((Fault::Isf, "an array past the stroke")),
            "cut {cut}"
        );
    }
    // One code more than there is: 8 zero codes fill a byte; a ninth is past it.
    assert_eq!(decode(&[0x80, 0], 8).unwrap(), (vec![0; 8], 1));
    assert_eq!(
        decode(&[0x80, 0], 9),
        Err((Fault::Isf, "an array past the stroke"))
    );
    // The codes leave spare bits; each one set is a fault.
    let mut w = BitWriter::default();
    put_code(&mut w, 0, 0, 0);
    assert_eq!(w.n, 1);
    for bit in 0..7 {
        let d = [0x80, 1 << bit];
        assert_eq!(
            decode(&d, 1),
            Err((Fault::Isf, "a spare bit set")),
            "bit {bit}"
        );
    }
    assert_eq!(decode(&[0x80, 0], 1).unwrap(), (vec![0], 1));
}

// ---------------------------------------------------------------- the stream's faults

#[test]
fn stream_header_faults() {
    let good = pen_isf();
    let mut v = good.clone();
    v[0] = 1;
    isf_fails(&v, "a version other than 0");
    // The length one more and one less than the bytes that follow.
    for delta in [-1i64, 1] {
        let tags = pen_tags().concat();
        let mut s = varint_bytes(0);
        s.extend(varint_bytes((tags.len() as i64 + delta) as u64));
        s.extend(&tags);
        isf_fails(&s, "a stream length other than the bytes that follow");
    }
    isf_fails(&[], "a varint past its container");
    isf_fails(&[0, 0x80], "a varint past its container");
    isf_fails(
        &[0, 0x80, 0x80, 0x80, 0x80, 0x80, 0],
        "a varint over 5 bytes",
    );
    // A five-byte varint is read.
    isf_fails(&[0, 0x80, 0x80, 0x80, 0x80, 0x00], "no stroke");
}

#[test]
fn unknown_tags() {
    for t in [
        1u64,
        4,
        6,
        7,
        8,
        11,
        12,
        19,
        22,
        24,
        26,
        27,
        28,
        31,
        32,
        100,
        1 << 20,
    ] {
        let mut tags = pen_tags();
        tags.insert(2, value_tag(t, 0));
        isf_fails(&isf(&tags), "an unknown tag");
    }
}

#[test]
fn every_tag_seen_once_twice() {
    let tags = pen_tags();
    for (i, t) in tags.iter().enumerate() {
        let mut two = tags.clone();
        two.insert(i, t.clone());
        isf_fails(&isf(&two), "a tag twice that is seen once");
    }
    // 9 and 23 twice.
    for t in [9, 23] {
        let mut two = pen_tags();
        two.insert(0, value_tag(t, 0));
        two.insert(0, value_tag(t, 0));
        isf_fails(&isf(&two), "a tag twice that is seen once");
    }
    // Claude's call 8: tags 2 and 3 are one source, and the transforms are one tag.
    let mut two = pen_tags();
    let table = {
        let b = attr_block(&PEN);
        let mut v = varint_bytes(b.len() as u64);
        v.extend(b);
        v
    };
    two.insert(0, sized_tag(2, &table));
    isf_fails(&isf(&two), "a tag twice that is seen once");
    for t in [
        (17, &[1.0f32][..]),
        (18, &[1.0, 1.0]),
        (20, &[0.0, 0.0]),
        (21, &[1.0, 1.0, 0.0, 0.0]),
    ] {
        let mut two = pen_tags();
        two.insert(0, transform_tag(t.0, t.1));
        isf_fails(&isf(&two), "a tag twice that is seen once");
    }
}

#[test]
fn packet_properties() {
    for bytes in [&[57u8][..], &[0], &[56, 56], &[], &[56, 0]] {
        isf_fails(
            &pen_with(5, sized_tag(5, bytes)),
            "a packet property other than the one byte 56",
        );
    }
    // Gap: an absent tag 5 is X and Y only (call 8): the pen's three arrays are one too many.
    isf_fails(&pen_without(5), "bytes left after the last array");
}

#[test]
fn transform_faults() {
    let tags = |t: Vec<u8>| {
        let mut v = plain(&PEN, &[1], &[1]);
        v[1] = t;
        isf(&v)
    };
    for (tag, values) in [
        (16, vec![1.0f32, 0.0, 0.0, 1.0, 0.0]),
        (17, vec![]),
        (18, vec![1.0]),
        (20, vec![1.0]),
        (21, vec![1.0, 1.0, 0.0]),
    ] {
        // The stroke's tag bytes follow: cut the stream after the transform instead.
        let s = isf(&[sized_tag(3, &attr_block(&PEN)), transform_tag(tag, &values)]);
        isf_fails(&s, "a transform past the stream");
    }
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for at in 0..6 {
            let mut v = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
            v[at] = bad;
            isf_fails(
                &tags(transform_tag(16, &v)),
                "a transform number not finite",
            );
        }
    }
    for (b, c) in [(1.0f32, 0.0f32), (0.0, -1.0), (1e-30, 0.0)] {
        isf_fails(
            &tags(transform_tag(16, &[1.0, b, c, 1.0, 0.0, 0.0])),
            "a transform that turns or shears",
        );
    }
    for t in [
        transform_tag(16, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        transform_tag(16, &[1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
        transform_tag(17, &[-0.0]),
        transform_tag(18, &[1.0, 0.0]),
        transform_tag(21, &[-2.0, 1.0, 0.0, 0.0]),
    ] {
        isf_fails(&tags(t), "a transform scale not above 0");
    }
}

#[test]
fn attribute_faults() {
    isf_fails(
        &pen_with(3, sized_tag(3, &[87, 1, 2])),
        "a ROP past its block",
    );
    isf_fails(
        &pen_with(3, sized_tag(3, &[68])),
        "a varint past its container",
    );
    let mut extra = PEN.to_vec();
    extra.push((73, 1));
    isf_fails(&isf(&plain(&extra, &[1], &[1])), "an unknown attribute");
    let mut twice = PEN.to_vec();
    twice.push((69, 15));
    isf_fails(&isf(&plain(&twice, &[1], &[1])), "an attribute twice");
    let mut colour = PEN.to_vec();
    colour[0].1 = 1 << 32;
    fails(
        &isf(&plain(&colour, &[1], &[1])),
        Fault::Colour,
        "a colour whose high byte is not 0",
    );
}

#[test]
fn tools_are_matched_whole() {
    // Each value of each kind but the colour, changed or left out: neither tool (§13.8 "tip, ROP,
    // flag, width or height values other than the kinds of 13.3").
    for kind in [&HIGHLIGHTER[..], &PEN[..]] {
        for i in 1..kind.len() {
            let mut changed = kind.to_vec();
            changed[i].1 += 1;
            isf_fails(
                &isf(&plain(&changed, &[1], &[1])),
                "attributes of neither highlighter nor pen",
            );
            let mut left_out = kind.to_vec();
            left_out.remove(i);
            isf_fails(
                &isf(&plain(&left_out, &[1], &[1])),
                "attributes of neither highlighter nor pen",
            );
        }
    }
    // The pen with a tip.
    let mut tipped = PEN.to_vec();
    tipped.push((71, 1));
    isf_fails(
        &isf(&plain(&tipped, &[1], &[1])),
        "attributes of neither highlighter nor pen",
    );
}

#[test]
fn a_colour_whose_high_byte_is_not_0_is_a_colour_fault() {
    // Review F7: a COLORREF's high byte selects a palette mode, so 0x01000005 is not red 5; it was
    // drawn as read. Now 0xFFFFFF is read and one past it is the node's `colour`.
    let mut a = PEN.to_vec();
    a[0].1 = 0x00ff_ffff;
    assert_eq!(ok(&isf(&plain(&a, &[1], &[1]))).colour, 0x00ff_ffff);
    for c in [0x0100_0000u64, 0xff00_00ff, 0xffff_ffff] {
        a[0].1 = c;
        fails(
            &isf(&plain(&a, &[1], &[1])),
            Fault::Colour,
            "a colour whose high byte is not 0",
        );
    }
}

#[test]
fn missing_parts() {
    isf_fails(&pen_without(3), "no attribute block before the stroke");
    isf_fails(&pen_without(16), "no transform before the stroke");
    isf_fails(&pen_without(10), "no stroke");
    // After the stroke is too late (no default is taken).
    let mut late = pen_tags();
    let attrs = late.remove(1);
    late.push(attrs);
    isf_fails(&isf(&late), "no attribute block before the stroke");
    let mut late = pen_tags();
    let tr = late.remove(4);
    late.push(tr);
    isf_fails(&isf(&late), "no transform before the stroke");
}

#[test]
fn stroke_faults() {
    let stroke = |b: Vec<u8>| pen_with(10, sized_tag(10, &b));
    isf_fails(&stroke(vec![]), "a varint past its container");
    isf_fails(&stroke(stroke_bytes(0, &[])), "a stroke of 0 points");
    // n = 1: three arrays of one zero code each (2 bytes each).
    let one = enc_array(2, &[0]);
    assert_eq!(one.len(), 2);
    ok(&stroke(stroke_bytes(
        1,
        &[one.clone(), one.clone(), one.clone()],
    )));
    // Too few bytes for three arrays is the count's fault; enough bytes, used up by a long code,
    // and the third array is missing.
    isf_fails(
        &stroke(stroke_bytes(1, &[one.clone(), one.clone()])),
        "more points than the stroke's arrays can hold",
    );
    let long = enc_array(2, &[100_000]);
    assert!(long.len() >= 4);
    isf_fails(
        &stroke(stroke_bytes(1, &[long, one.clone()])),
        "an array missing",
    );
    let mut extra = stroke_bytes(1, &[one.clone(), one.clone(), one.clone()]);
    extra.push(0);
    isf_fails(&stroke(extra), "bytes left after the last array");
    let mut algo = stroke_bytes(1, &[one.clone(), one.clone(), one.clone()]);
    algo[3] = 0x88;
    isf_fails(&stroke(algo), "an algorithm byte outside 80-87");
    let mut spare = stroke_bytes(1, &[one.clone(), one.clone(), one.clone()]);
    spare[6] = 1;
    isf_fails(&stroke(spare), "a spare bit set");
    // A stroke's length past the stream.
    let mut long = pen_tags();
    let last = long.len() - 1;
    long[last] = vec![10, 50, 1];
    isf_fails(&isf(&long), "a length past its container");
}

#[test]
fn points_against_bits_at_the_limit_and_one_past() {
    // Spec 0001 §8 "Points of a stroke": the stroke's bits. Review F3: held to n ≤ bits, a stroke
    // could claim three times the points its arrays can hold. Each array is its algorithm byte
    // and at least one bit a code, to a byte: three arrays of 2 bytes hold at most 8 points.
    let arrays = [enc_array(2, &[0]), enc_array(2, &[0]), enc_array(2, &[0])];
    assert_eq!(arrays.iter().map(Vec::len).sum::<usize>(), 6);
    let s = |n| pen_with(10, sized_tag(10, &stroke_bytes(n, &arrays)));
    // At the limit: 8 codes of 0 in each array's one byte.
    assert_eq!(ok(&s(8)).points, vec![[0.0, 0.0]; 8]);
    let past = "more points than the stroke's arrays can hold";
    isf_fails(&s(9), past);
    // n ≤ bits (48) passed before, though the arrays cannot hold them.
    isf_fails(&s(48), past);
    isf_fails(&s(u64::from(u32::MAX) * 8), past);
}

#[test]
fn only_points_that_can_be_there_are_charged() {
    // Review F3: a stroke of zero bytes was charged its points, then failed. Now neither the
    // claim past the arrays (as the review's 400 000 over 50 000 bytes) nor a stroke whose first
    // algorithm byte is not 80-87 charges anything.
    let claim = |n: u64, bytes: usize| {
        let mut s = varint_bytes(n);
        s.extend(vec![0u8; bytes]);
        pen_with(10, sized_tag(10, &s))
    };
    for (d, detail) in [
        (
            claim(400_000, 50_000),
            "more points than the stroke's arrays can hold",
        ),
        (claim(1000, 3 * 126), "an algorithm byte outside 80-87"),
    ] {
        let mut totals = Totals::default();
        let mut budget = Budget {
            totals: &mut totals,
            marks: 0,
            points: 0,
            page_over: false,
        };
        assert_eq!(read(&d, DPI, &mut budget), Err((Fault::Isf, detail)));
        assert_eq!(budget.points, 0, "{detail}");
        assert_eq!(totals.points, 0, "{detail}");
    }
}

#[test]
fn coordinates_at_2_24_and_past() {
    // dpi 2540, transform 1:1: a pixel is a packet value.
    let dpi = [2540.0, 2540.0];
    let lim = MAX_POINT_PIXELS as i64;
    for (x, y, good) in [
        (lim, 0, true),
        (-lim, lim, true),
        (lim + 1, 0, false),
        (0, -lim - 1, false),
    ] {
        let s = isf(&plain(&PEN, &[x], &[y]));
        match read_at(&s, dpi) {
            Ok(i) => assert!(good && i.points == vec![[x as f64, y as f64]], "{x} {y}"),
            Err(e) => assert!(
                !good && e == (Fault::Coordinates, "a point over 2^24 pixels from 0"),
                "{x} {y}"
            ),
        }
    }
    // Tested on the double: 2^24 at a dpi a hair over 2540 is past it.
    let s = isf(&plain(&PEN, &[lim], &[0]));
    assert_eq!(
        read_at(&s, [2540.0001, 2540.0]).map(|_| ()),
        Err((Fault::Coordinates, "a point over 2^24 pixels from 0"))
    );
    // NaN and infinity from the page's dpi.
    for d in [f64::NAN, f64::INFINITY] {
        let s = isf(&plain(&PEN, &[1], &[0]));
        assert_eq!(
            read_at(&s, [d, 300.0]).map(|_| ()),
            Err((Fault::Coordinates, "a point over 2^24 pixels from 0"))
        );
    }
}

/// A pen stroke of `n` points, every code 0 (one bit a point).
fn zero_stroke(n: usize) -> Vec<u8> {
    let zeros = |_| {
        let mut a = vec![0x80];
        a.resize(1 + n.div_ceil(8), 0);
        a
    };
    let arrays: Vec<Vec<u8>> = (0..3).map(zeros).collect();
    pen_with(10, sized_tag(10, &stroke_bytes(n as u64, &arrays)))
}

#[test]
fn page_points_at_the_cap_and_one_past() {
    let n = MAX_PAGE_POINTS as usize;
    assert_eq!(ok(&zero_stroke(n)).points.len(), n);
    fails(
        &zero_stroke(n + 1),
        Fault::Work,
        "points over the page's or the file's cap",
    );
    // Charged against what the page already has.
    for (had, good) in [(MAX_PAGE_POINTS - 3, true), (MAX_PAGE_POINTS - 2, false)] {
        let mut totals = Totals::default();
        let mut b = Budget {
            totals: &mut totals,
            marks: 0,
            points: had,
            page_over: false,
        };
        let r = read(&pen_isf(), DPI, &mut b);
        assert_eq!(r.is_ok(), good, "{had}");
        assert_eq!(b.page_over, !good);
        assert_eq!(b.points, if good { MAX_PAGE_POINTS } else { had });
    }
}

#[test]
fn file_points_at_the_cap_and_one_past() {
    for (had, good) in [(MAX_FILE_POINTS - 3, true), (MAX_FILE_POINTS - 2, false)] {
        let mut totals = Totals {
            points: had,
            ..Totals::default()
        };
        let mut b = Budget {
            totals: &mut totals,
            marks: 0,
            points: 0,
            page_over: false,
        };
        let r = read(&pen_isf(), DPI, &mut b);
        match r {
            Ok(_) => assert!(good),
            Err(e) => {
                assert!(!good && e == (Fault::Work, "points over the page's or the file's cap"))
            }
        }
        assert_eq!(totals.over, !good);
        assert_eq!(totals.points, if good { MAX_FILE_POINTS } else { had });
    }
}

#[test]
fn stroke_tags_of_any_table() {
    for t in 0..TABLES.len() {
        let s = isf(&stroke_tags(
            &PEN,
            [1.0, 1.0, 0.0, 0.0],
            &[3, 1, 4, 1, 5],
            &[9, 2, 6, 5, 3],
            t,
        ));
        assert_eq!(ok(&s).points.len(), 5, "table {t}");
    }
}

#[test]
fn cut_and_changed_at_every_byte_never_panics() {
    for s in [pen_isf(), highlighter_isf()] {
        for cut in 0..s.len() {
            assert!(read_at(&s[..cut], DPI).is_err(), "cut {cut}");
        }
        let mut rng = Rng::new(s.len() as u64);
        for at in 0..s.len() {
            for v in [0u8, 0xff, 0x80, 0x7f, s[at] ^ 1, rng.byte()] {
                let mut c = s.clone();
                c[at] = v;
                // Any result but a panic; a fault is of the stroke.
                if let Err((f, _)) = read_at(&c, DPI) {
                    assert!(
                        matches!(f, Fault::Isf | Fault::Coordinates | Fault::Work),
                        "{f}"
                    );
                }
            }
        }
    }
}

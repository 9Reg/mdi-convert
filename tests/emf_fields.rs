//! The field rules of the EMF record walk (MDI-FORMAT §3): one test for each arm of
//! `Records::record` and each helper (`ext_select_clip_rgn`, `ext_create_pen`, `ext_text_out`,
//! `small_text_out`, `compressed`, `dib`, `polydraw_types`). Each gives a good record that parses to
//! the right fields and bad ones that become `Unsupported` with their reason (never a refusal); then
//! the state a page carries: live handles, SAVEDC and RESTOREDC depth, path brackets. One fault at a
//! time: a good record is built, one field is broken. No real data.

mod common;
mod enc;

use enc::emf::*;
use mdi_convert::emf::{
    ColorRef, Embedded, Handle, Point, Record, Rect, SUPPORTED, Size, Why, XForm,
};

const COPY: u32 = 0x00CC_0020;
const PAT: u32 = 0x00F0_0021;

fn boxr() -> Rect {
    Rect {
        left: BOX[0],
        top: BOX[1],
        right: BOX[2],
        bottom: BOX[3],
    }
}

fn tri() -> Vec<(i16, i16)> {
    vec![(0, 0), (10, 0), (10, 10)]
}

/// The EMF of `rs`, every record of which must be taken.
#[track_caller]
fn taken(rs: &[Vec<u8>]) -> Vec<u8> {
    let e = emf_of(rs);
    let recs = walk(&e).expect("walks");
    assert_eq!(recs.len(), rs.len());
    for (i, r) in recs.iter().enumerate() {
        assert!(!matches!(r, Record::Unsupported(_)), "record {i}: {r:?}");
    }
    e
}

/// `rs` walks, the earlier records are taken and the last is skipped for `want`: its type, size and
/// offset are the record's own.
#[track_caller]
fn skipped(rs: &[Vec<u8>], want: Why) {
    let e = emf_of(rs);
    let recs = walk(&e).expect("a fault of a record is a skip, not a refusal");
    assert_eq!(recs.len(), rs.len());
    for r in &recs[..recs.len() - 1] {
        assert!(!matches!(r, Record::Unsupported(_)), "{r:?}");
    }
    let Some(Record::Unsupported(u)) = recs.last().copied() else {
        panic!("taken: {:?}", recs.last());
    };
    let last = rs.last().expect("a record");
    let offset: usize = HEADER_LEN + rs[..rs.len() - 1].iter().map(Vec::len).sum::<usize>();
    assert_eq!(
        (u.kind, u.size, u.offset),
        (get32(last, 0), get32(last, 4), offset as u64)
    );
    assert_eq!(u.why, want, "{u:?}");
}

/// The one record `r` skipped for `want`.
#[track_caller]
fn bad(r: Vec<u8>, want: Why) {
    skipped(&[r], want);
}

/// The first record of `rs` after the `n` setup ones.
#[track_caller]
fn check(rs: &[Vec<u8>], at: usize, want: Record<'_>) {
    let e = taken(rs);
    let recs = walk(&e).expect("walks");
    assert_eq!(recs[at], want);
}

// ---------------------------------------------------------------- the arms

#[test]
fn points_and_sizes_set_the_window_viewport_origin_and_lines() {
    let rs = [
        pair(9, 1, -2),
        pair(10, 3, 4),
        pair(11, 5, 6),
        pair(12, -7, 8),
        pair(13, 9, 10),
        pair(27, 11, 12),
        pair(54, 13, 14),
    ];
    let e = taken(&rs);
    let r = walk(&e).expect("walks");
    assert_eq!(r[0], Record::SetWindowExtEx(Size { cx: 1, cy: -2 }));
    assert_eq!(r[1], Record::SetWindowOrgEx(Point { x: 3, y: 4 }));
    assert_eq!(r[2], Record::SetViewportExtEx(Size { cx: 5, cy: 6 }));
    assert_eq!(r[3], Record::SetViewportOrgEx(Point { x: -7, y: 8 }));
    assert_eq!(r[4], Record::SetBrushOrgEx(Point { x: 9, y: 10 }));
    assert_eq!(r[5], Record::MoveToEx(Point { x: 11, y: 12 }));
    assert_eq!(r[6], Record::LineTo(Point { x: 13, y: 14 }));
    for kind in [9, 10, 11, 12, 13, 27, 54] {
        for len in [8, 12, 20, 24] {
            bad(resize(pair(kind, 1, 2), len), Why::Size);
        }
    }
    // A size that is not a multiple of 4 is a size fault for any type but 123.
    bad(resize(pair(9, 1, 2), 15), Why::Size);
}

#[test]
fn modes_are_held_to_the_ranges_of_ms_emf() {
    type Mk = fn(u32) -> Record<'static>;
    let table: [(u32, u32, u32, &str, Mk); 6] = [
        (17, 1, 8, "map mode", Record::SetMapMode),
        (18, 1, 2, "background mode", Record::SetBkMode),
        (19, 1, 2, "fill mode", Record::SetPolyFillMode),
        (20, 1, 16, "ROP2", Record::SetRop2),
        (21, 1, 4, "stretch mode", Record::SetStretchBltMode),
        (98, 1, 4, "ICM mode", Record::SetIcmMode),
    ];
    for (kind, lo, hi, field, mk) in table {
        for v in lo..=hi {
            check(&[word(kind, v)], 0, mk(v));
        }
        for v in [0, hi + 1, u32::MAX] {
            bad(word(kind, v), Why::Value(field));
        }
        bad(resize(word(kind, lo), 8), Why::Size);
        bad(resize(word(kind, lo), 16), Why::Size);
    }
}

#[test]
fn values_read_as_stored_take_any_value() {
    type Mk = fn(u32) -> Record<'static>;
    let table: [(u32, Mk); 7] = [
        (22, Record::SetTextAlign),
        (24, |v| Record::SetTextColor(ColorRef(v))),
        (25, |v| Record::SetBkColor(ColorRef(v))),
        (48, Record::SelectPalette),
        (58, Record::SetMiterLimit),
        (100, Record::SetColorSpace),
        (115, Record::SetLayout),
    ];
    for (kind, mk) in table {
        for v in [0, 1, 0x18, 0x0400_0000, 0x0472_4c25, u32::MAX] {
            check(&[word(kind, v)], 0, mk(v));
        }
        bad(resize(word(kind, 0), 8), Why::Size);
        bad(resize(word(kind, 0), 16), Why::Size);
    }
}

#[test]
fn bare_records_are_8_bytes() {
    let e = taken(&[bare(28), bare(33), bare(61)]);
    let r = walk(&e).expect("walks");
    assert_eq!(
        (r[0], r[1], r[2]),
        (Record::SetMetaRgn, Record::SaveDc, Record::CloseFigure)
    );
    for kind in [28, 33, 59, 60, 61] {
        bad(resize(bare(kind), 12), Why::Size);
        bad(resize(bare(kind), 16), Why::Size);
    }
}

#[test]
fn boxes_are_24_bytes() {
    let rs = [
        boxed(29, BOX),
        boxed(30, BOX),
        boxed(42, BOX),
        boxed(43, BOX),
    ];
    let e = taken(&rs);
    let r = walk(&e).expect("walks");
    assert_eq!(r[0], Record::ExcludeClipRect(boxr()));
    assert_eq!(r[1], Record::IntersectClipRect(boxr()));
    assert_eq!(r[2], Record::Ellipse(boxr()));
    assert_eq!(r[3], Record::Rectangle(boxr()));
    for kind in [29, 30, 42, 43, 62, 64] {
        bad(resize(boxed(kind, BOX), 20), Why::Size);
        bad(resize(boxed(kind, BOX), 28), Why::Size);
    }
    // Edges as stored: not ordered, not checked.
    let flipped = [300, 400, 10, 20];
    let e = taken(&[boxed(43, flipped)]);
    let Record::Rectangle(b) = walk(&e).expect("walks")[0] else {
        panic!("not a rectangle");
    };
    assert_eq!((b.left, b.bottom), (300, 20));
}

#[test]
fn world_transforms_are_finite_and_at_most_1e7() {
    let id = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
    check(
        &[set_world(id)],
        0,
        Record::SetWorldTransform(XForm { m: id }),
    );
    let scale = [0.5f32, 0.0, 0.0, 0.25, 12.5, -3.0];
    check(
        &[modify_world(scale, 4)],
        0,
        Record::ModifyWorldTransform(XForm { m: scale }, 4),
    );
    // 1e7 is at the cap; past it, NaN and infinity are not taken.
    let mut m = id;
    m[4] = 1e7;
    check(&[set_world(m)], 0, Record::SetWorldTransform(XForm { m }));
    for v in [
        1.000_000_1e7f32,
        -1.1e7,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        for i in 0..6 {
            let mut m = id;
            m[i] = v;
            bad(set_world(m), Why::Value("transform"));
            bad(modify_world(m, 1), Why::Value("transform"));
        }
    }
    for mode in 1..=4 {
        check(
            &[modify_world(id, mode)],
            0,
            Record::ModifyWorldTransform(XForm { m: id }, mode),
        );
    }
    for mode in [0, 5, u32::MAX] {
        bad(modify_world(id, mode), Why::Value("transform mode"));
    }
    bad(resize(set_world(id), 28), Why::Size);
    bad(resize(set_world(id), 36), Why::Size);
    bad(resize(modify_world(id, 1), 32), Why::Size);
    bad(resize(modify_world(id, 1), 40), Why::Size);
}

#[test]
fn a_comment_is_its_data_padded_to_4() {
    for n in [0usize, 1, 3, 4, 5, 100] {
        let data = vec![7u8; n];
        check(&[comment(&data)], 0, Record::Comment(&data));
    }
    // A count that disagrees with the size either way.
    let mut c = comment(b"abcd");
    put32(&mut c, 8, 5);
    bad(c.clone(), Why::Size);
    put32(&mut c, 8, 0);
    bad(c.clone(), Why::Size);
    put32(&mut c, 8, 9);
    bad(c.clone(), Why::Size);
    put32(&mut c, 8, u32::MAX);
    bad(c, Why::Size);
    // Up to 3 bytes of padding are the record's: counts 1 to 4 fit a size of 16.
    for n in 1..=4 {
        let mut c = comment(b"abcd");
        put32(&mut c, 8, n);
        taken(&[c]);
    }
    bad(resize(comment(b""), 8), Why::Size);
}

#[test]
fn an_escape_is_its_code_and_data_padded_to_4() {
    for n in [0usize, 1, 5, 8] {
        let data = vec![9u8; n];
        check(&[escape(150, &data)], 0, Record::ExtEscape(150, &data));
    }
    let mut c = escape(151, b"abcdefgh");
    put32(&mut c, 12, 9);
    bad(c.clone(), Why::Size);
    put32(&mut c, 12, u32::MAX);
    bad(c, Why::Size);
    bad(resize(escape(1, b""), 12), Why::Size);
    // A record longer than its data padded: the data end 4 bytes before the record does.
    bad(resize(escape(150, b"abcd"), 24), Why::Size);
    bad(resize(escape(150, b"abcde"), 32), Why::Size);
}

#[test]
fn ufi_records_have_their_sizes() {
    check(&[ufi(0xdead, 7)], 0, Record::ForceUfiMapping(0xdead, 7));
    bad(resize(ufi(1, 2), 12), Why::Size);
    bad(resize(ufi(1, 2), 20), Why::Size);
    for n in [0u32, 1, 5] {
        check(&[linked_ufis(n, false)], 0, Record::SetLinkedUfis(n));
        check(&[linked_ufis(n, true)], 0, Record::SetLinkedUfis(n));
    }
    // 12 + 8 n, or 8 more; anything else is a size fault.
    let r = linked_ufis(2, false);
    for extra in [4usize, 12] {
        bad(resize(r.clone(), r.len() + extra), Why::Size);
    }
    taken(&[resize(r.clone(), r.len() + 8)]);
    bad(resize(linked_ufis(2, false), 8), Why::Size);
    let mut r = linked_ufis(2, false);
    put32(&mut r, 8, 3);
    bad(r, Why::Size);
}

// ---------------------------------------------------------------- unknown types and sizes

#[test]
fn a_type_outside_the_supported_set_is_skipped_and_listed() {
    let rs = [bare(28), blank(3, 12), bare(33), blank(55, 24), bare(28)];
    let e = emf_of(&rs);
    let recs = walk(&e).expect("walks");
    assert_eq!(recs.len(), 5);
    let skipped: Vec<_> = recs
        .iter()
        .filter_map(|r| match r {
            Record::Unsupported(u) => Some((u.kind, u.size, u.offset, u.why)),
            _ => None,
        })
        .collect();
    assert_eq!(
        skipped,
        [(3, 12, 140, Why::Type), (55, 24, 140 + 12 + 8, Why::Type),]
    );
    // The records around them are taken.
    assert_eq!(recs[0], Record::SetMetaRgn);
    assert_eq!(recs[2], Record::SaveDc);
    assert_eq!(recs[4], Record::SetMetaRgn);
}

#[test]
fn every_type_not_in_the_set_is_unsupported_whatever_its_size() {
    let mut n = 0;
    for kind in (0..=200u32).chain([0x1000, 0xFFFF, u32::MAX]) {
        if SUPPORTED.contains(&kind) {
            continue;
        }
        n += 1;
        for len in [8usize, 12, 40] {
            bad(blank(kind, len), Why::Type);
        }
        // The size rule of the walk (8 or more, in the stream) comes first; the type is skipped
        // even when its size is not a multiple of 4.
        bad(blank(kind, 13), Why::Type);
    }
    assert!(n > 100);
}

#[test]
fn a_size_that_is_not_a_multiple_of_4_is_a_size_fault_but_for_123() {
    for kind in [28, 33, 37, 40, 84, 108] {
        bad(blank(kind, 9), Why::Size);
    }
    // Records after one that is odd are on odd offsets and are walked all the same.
    let c = compressed(81, 48, &[1, 2, 3]);
    assert_eq!(c.len() % 4, 3);
    let e = taken(&[c, bare(33), pair(27, 1, 2)]);
    let r = walk(&e).expect("walks");
    assert_eq!(r[1], Record::SaveDc);
    assert_eq!(r[2], Record::MoveToEx(Point { x: 1, y: 2 }));
}

// ---------------------------------------------------------------- saves and paths

#[test]
fn savedc_is_capped_at_256_and_restoredc_stays_within_the_saves() {
    let mut rs: Vec<Vec<u8>> = vec![bare(33); 256];
    taken(&rs);
    rs.push(bare(33));
    skipped(&rs, Why::Saves);
    // A skipped SAVEDC is counted, so the RESTOREDC that undoes it stays paired (spec 0001 §8,
    // review-draw-walk F3): 257 restores follow, and the 258th is out.
    rs.extend(vec![restore_dc(-1); 257]);
    skipped_at(&rs, 256, Why::Saves);
    // One restore more than the saves: skipped, the 257th save the only other skip.
    rs.push(restore_dc(-1));
    let e = emf_of(&rs);
    let recs = walk(&e).expect("walks");
    let skips: Vec<usize> = (0..recs.len())
        .filter(|&i| matches!(recs[i], Record::Unsupported(_)))
        .collect();
    assert_eq!(skips, [256, rs.len() - 1]);
}

#[test]
fn a_restoredc_of_every_save_the_skipped_one_included_is_read() {
    // recheck-draw-tests MAJOR 4: 257 saves, the last skipped; RESTOREDC -257 undoes them all.
    let mut rs: Vec<Vec<u8>> = vec![bare(33); 257];
    rs.push(restore_dc(-257));
    skipped_at(&rs, 256, Why::Saves);
    let e = emf_of(&rs);
    let recs = walk(&e).expect("walks");
    assert_eq!(recs[257], Record::RestoreDc(-257));
}

/// `rs` walks; record `i` is skipped for `want` and no other is.
#[track_caller]
fn skipped_at(rs: &[Vec<u8>], i: usize, want: Why) {
    let e = emf_of(rs);
    let recs = walk(&e).expect("walks");
    for (j, r) in recs.iter().enumerate() {
        match (j == i, r) {
            (true, Record::Unsupported(u)) => assert_eq!(u.why, want),
            (false, Record::Unsupported(u)) => panic!("record {j} skipped: {u:?}"),
            (true, r) => panic!("record {i} taken: {r:?}"),
            (false, _) => {}
        }
    }
}

#[test]
fn restoredc_is_negative_and_within_the_saves() {
    check(&[bare(33), restore_dc(-1)], 1, Record::RestoreDc(-1));
    check(
        &[bare(33), bare(33), bare(33), restore_dc(-3)],
        3,
        Record::RestoreDc(-3),
    );
    check(
        &[bare(33), bare(33), restore_dc(-2), bare(33), restore_dc(-1)],
        4,
        Record::RestoreDc(-1),
    );
    // No save; zero; positive (an absolute level); past the saves; the most negative.
    bad(restore_dc(-1), Why::Saves);
    for rel in [0, 1, 5, i32::MAX] {
        skipped(&[bare(33), restore_dc(rel)], Why::Saves);
    }
    skipped(&[bare(33), bare(33), restore_dc(-3)], Why::Saves);
    skipped(&[bare(33), restore_dc(i32::MIN)], Why::Saves);
    // Once restored, the saves are gone.
    skipped(&[bare(33), restore_dc(-1), restore_dc(-1)], Why::Saves);
    // A skipped RESTOREDC does not change the depth.
    skipped_at(&[bare(33), restore_dc(-2), restore_dc(-1)], 1, Why::Saves);
}

#[test]
fn a_path_bracket_does_not_nest_and_ends_only_what_began() {
    taken(&[bare(59), bare(60)]);
    // BEGINPATH inside one, ENDPATH with none or after the path was closed.
    skipped(&[bare(59), bare(59)], Why::Path);
    bad(bare(60), Why::Path);
    skipped(&[bare(59), bare(60), bare(60)], Why::Path);
    // A closed bracket may be followed by another.
    taken(&[bare(59), bare(60), bare(59), bare(60)]);
    // A skipped record does not move the bracket: the second BEGINPATH is skipped, ENDPATH closes.
    skipped_at(
        &[bare(59), bare(59), bare(60), boxed(62, BOX)],
        1,
        Why::Path,
    );
}

#[test]
fn fillpath_strokepath_and_selectclippath_need_a_closed_path_and_use_it_up() {
    for (kind, mk) in [
        (62u32, boxed(62, BOX)),
        (64, boxed(64, BOX)),
        (67, word(67, 1)),
    ] {
        // No bracket; one still open; one already used.
        bad(mk.clone(), Why::Path);
        skipped(&[bare(59), mk.clone()], Why::Path);
        skipped(&[bare(59), bare(60), mk.clone(), mk.clone()], Why::Path);
        let e = taken(&[bare(59), bare(60), mk.clone()]);
        let recs = walk(&e).expect("walks");
        match (kind, recs[2]) {
            (62, Record::FillPath(b)) | (64, Record::StrokePath(b)) => assert_eq!(b, boxr()),
            (67, Record::SelectClipPath(1)) => {}
            (k, r) => panic!("{k}: {r:?}"),
        }
        // The use is not made by a record that is skipped for its size.
        let wrong = resize(mk.clone(), mk.len() + 4);
        skipped_at(&[bare(59), bare(60), wrong, mk.clone()], 2, Why::Size);
    }
    // One path serves one use: a fill, then a clip needs another bracket.
    skipped(
        &[bare(59), bare(60), boxed(62, BOX), word(67, 1)],
        Why::Path,
    );
}

#[test]
fn selectclippath_takes_modes_1_to_5() {
    for mode in 1..=5 {
        check(
            &[bare(59), bare(60), word(67, mode)],
            2,
            Record::SelectClipPath(mode),
        );
    }
    for mode in [0, 6, u32::MAX] {
        skipped(
            &[bare(59), bare(60), word(67, mode)],
            Why::Value("clip mode"),
        );
    }
    // The mode is read before the path is: a bad mode is a value fault even with no path.
    bad(word(67, 0), Why::Value("clip mode"));
    bad(resize(word(67, 1), 8), Why::Size);
}

#[test]
fn restoredc_inside_an_open_path_is_a_path_fault() {
    skipped(&[bare(33), bare(59), restore_dc(-1)], Why::Path);
    // Not taken, so the save is still there once the path is closed.
    taken(&[bare(33), bare(59), bare(60), restore_dc(-1)]);
    skipped_at(
        &[bare(33), bare(59), restore_dc(-1), bare(60), restore_dc(-1)],
        2,
        Why::Path,
    );
}

// ---------------------------------------------------------------- handles

#[test]
fn an_object_is_made_free_inside_the_table_and_not_0() {
    // The table of the test pages has 32 entries: 1 to 31.
    for h in [1, 2, 31] {
        check(
            &[create_pen(h, 0, 3, 0)],
            0,
            Record::CreatePen(
                h,
                mdi_convert::emf::LogPen {
                    style: 0,
                    width: 3,
                    color: ColorRef(0),
                },
            ),
        );
    }
    for h in [0, 32, 33, 1000, u32::MAX] {
        bad(create_pen(h, 0, 3, 0), Why::Handle);
        bad(create_brush(h, 0, 0, 0), Why::Handle);
        bad(font(h, "Test"), Why::Handle);
        bad(ext_pen(h, 0, &[]), Why::Handle);
        bad(mono_brush(h, &bmp(8, 8, 1)), Why::Handle);
    }
    // In use: made twice, by the same record type or another.
    skipped(
        &[create_pen(5, 0, 3, 0), create_pen(5, 0, 3, 0)],
        Why::Handle,
    );
    skipped(
        &[create_pen(5, 0, 3, 0), create_brush(5, 0, 0, 0)],
        Why::Handle,
    );
    skipped(&[create_brush(5, 0, 0, 0), font(5, "Test")], Why::Handle);
    // A table of one entry (the reserved 0) holds nothing; of 2, handle 1 only.
    for (table, h, ok) in [
        (1u16, 1u32, false),
        (2, 1, true),
        (2, 2, false),
        (0, 1, false),
    ] {
        let e = Emf::of(&[create_brush(h, 0, 0, 0)]).handles(table).bytes();
        let recs = walk(&e).expect("walks");
        assert_eq!(
            !matches!(recs[0], Record::Unsupported(_)),
            ok,
            "table {table}, handle {h}"
        );
    }
}

#[test]
fn a_record_that_is_skipped_does_not_take_its_handle() {
    // A bad pen style, a bad brush style, a bad face, a pen with a bad size: the handle stays free.
    let rs = [
        create_pen(3, 0x10, 3, 0),
        create_brush(3, 7, 0, 0),
        resize(create_pen(3, 0, 3, 0), 32),
        create_pen(3, 0, 3, 0),
    ];
    let e = emf_of(&rs);
    let recs = walk(&e).expect("walks");
    assert!(matches!(recs[0], Record::Unsupported(_)));
    assert!(matches!(recs[1], Record::Unsupported(_)));
    assert!(matches!(recs[2], Record::Unsupported(_)));
    assert!(matches!(recs[3], Record::CreatePen(3, _)));
}

#[test]
fn selectobject_names_a_stock_object_or_a_live_one() {
    for n in (0..=19).filter(|&n| n != 9) {
        check(
            &[word(37, 0x8000_0000 | n)],
            0,
            Record::SelectObject(Handle::Stock(n)),
        );
    }
    for n in [9, 20, 100, 0x7fff_ffff] {
        bad(word(37, 0x8000_0000 | n), Why::Value("stock object"));
    }
    check(
        &[create_pen(4, 0, 3, 0), word(37, 4)],
        1,
        Record::SelectObject(Handle::Object(4)),
    );
    // Free, 0, outside the table, deleted.
    for h in [1, 0, 31, 32, 5000] {
        bad(word(37, h), Why::Handle);
    }
    skipped(
        &[create_pen(4, 0, 3, 0), word(40, 4), word(37, 4)],
        Why::Handle,
    );
    bad(resize(word(37, 0x8000_0000), 8), Why::Size);
    bad(resize(word(37, 0x8000_0000), 16), Why::Size);
}

#[test]
fn deleteobject_needs_a_live_handle_and_frees_it() {
    check(
        &[create_brush(6, 0, 0, 0), word(40, 6)],
        1,
        Record::DeleteObject(6),
    );
    for h in [0, 6, 32] {
        bad(word(40, h), Why::Handle);
    }
    // Twice; and a stock object is not a handle.
    skipped(
        &[create_pen(6, 0, 3, 0), word(40, 6), word(40, 6)],
        Why::Handle,
    );
    bad(word(40, 0x8000_0007), Why::Handle);
    // The handle is free again.
    let rs = [
        create_pen(6, 0, 3, 0),
        word(40, 6),
        create_brush(6, 0, 0, 0),
        word(37, 6),
    ];
    let e = taken(&rs);
    assert!(matches!(
        walk(&e).expect("walks")[2],
        Record::CreateBrushIndirect(6, _)
    ));
    bad(resize(word(40, 6), 8), Why::Size);
}

#[test]
fn every_handle_of_the_largest_table_can_be_made() {
    // nHandles is a u16: 65,535 live objects at most, under the cap of 65,536 objects.
    let n = u32::from(u16::MAX);
    let mut body = Vec::new();
    for h in 1..n {
        body.extend(create_brush(h, 1, 0, 0));
    }
    let e = emf_body(u16::MAX, &body, n as usize - 1);
    let recs = walk(&e).expect("walks");
    assert_eq!(recs.len(), n as usize - 1);
    assert!(
        recs.iter()
            .all(|r| matches!(r, Record::CreateBrushIndirect(..)))
    );
    // The table's last index is 65,534; a table of 65,535 has no handle 65,535.
    let e = emf_body(u16::MAX, &create_brush(n, 1, 0, 0), 1);
    assert!(matches!(
        walk(&e).expect("walks")[0],
        Record::Unsupported(_)
    ));
}

// ---------------------------------------------------------------- pens, brushes, fonts

#[test]
fn createpen_style_is_0_to_8_and_no_other_bit() {
    for style in 0..=8u32 {
        taken(&[create_pen(1, style, 0, 0x00FF_00FF)]);
    }
    for style in [9u32, 15, 0x10, 0x100, 0x1000, 0x8000_0000, u32::MAX] {
        bad(create_pen(1, style, 3, 0), Why::Value("pen style"));
    }
    let e = taken(&[create_pen(1, 7, -5, 0x0102_0304)]);
    let Record::CreatePen(h, p) = walk(&e).expect("walks")[0] else {
        panic!("not a pen");
    };
    assert_eq!(
        (h, p.style, p.width, p.color),
        (1, 7, -5, ColorRef(0x0102_0304))
    );
    bad(resize(create_pen(1, 0, 3, 0), 24), Why::Size);
    bad(resize(create_pen(1, 0, 3, 0), 32), Why::Size);
}

#[test]
fn createbrushindirect_style_is_0_to_2() {
    for style in 0..=2u32 {
        let e = taken(&[create_brush(2, style, 0x0000_FF00, 5)]);
        let Record::CreateBrushIndirect(h, b) = walk(&e).expect("walks")[0] else {
            panic!("not a brush");
        };
        assert_eq!(
            (h, b.style, b.color, b.hatch),
            (2, style, ColorRef(0xFF00), 5)
        );
    }
    for style in [3u32, 4, 5, 0x8000_0000, u32::MAX] {
        bad(create_brush(2, style, 0, 0), Why::Value("brush style"));
    }
    bad(resize(create_brush(2, 0, 0, 0), 20), Why::Size);
    bad(resize(create_brush(2, 0, 0, 0), 28), Why::Size);
}

#[test]
fn ext_create_pen_is_56_plus_4_n_bytes() {
    for dashes in [&[][..], &[3], &[3, 4], &[1, 2, 3, 4, 5, 6, 7]] {
        let e = taken(&[ext_pen(3, 0x0001_0007, dashes)]);
        let Record::ExtCreatePen(h, p) = walk(&e).expect("walks")[0] else {
            panic!("not a pen");
        };
        assert_eq!(
            (h, p.style, p.width, p.color, p.hatch),
            (3, 0x0001_0007, 3, ColorRef(0x0001_0203), 0)
        );
        assert_eq!(p.dashes.iter().collect::<Vec<_>>(), dashes);
        assert!(!p.bitmap);
        assert_eq!(ext_pen(3, 0, dashes).len(), 56 + 4 * dashes.len());
    }
    // The count and the size disagree, either way; under 56 bytes.
    for n in [1u32, 2, 100, u32::MAX] {
        bad(with32(ext_pen(3, 0, &[]), 48, n), Why::Size);
    }
    bad(with32(ext_pen(3, 0, &[1, 2]), 48, 1), Why::Size);
    bad(with32(ext_pen(3, 0, &[1, 2]), 48, 3), Why::Size);
    bad(resize(ext_pen(3, 0, &[]), 52), Why::Size);
    bad(resize(ext_pen(3, 0, &[]), 16), Why::Size);
}

#[test]
fn ext_create_pen_style_has_its_type_cap_and_join() {
    // Pen type 0 to 8 (low nibble), cap 0 / 0x100 / 0x200, join 0 / 0x1000 / 0x2000, nothing above
    // bit 20.
    for style in [
        0u32,
        8,
        0x0001_0000,
        0x100,
        0x200,
        0x1000,
        0x2000,
        0x1_2207,
        0x1f_2208,
    ] {
        let ok = style & !0x1f_ffff == 0
            && style & 0xf <= 8
            && matches!(style & 0xf00, 0 | 0x100 | 0x200)
            && matches!(style & 0xf000, 0 | 0x1000 | 0x2000);
        if ok {
            taken(&[ext_pen(3, style, &[])]);
        } else {
            bad(ext_pen(3, style, &[]), Why::Value("pen style"));
        }
    }
    for style in [
        9u32,
        0xf,
        0x300,
        0x400,
        0xf00,
        0x3000,
        0x4000,
        0xf000,
        0x20_0000,
        0x8000_0000,
    ] {
        bad(ext_pen(3, style, &[]), Why::Value("pen style"));
    }
}

#[test]
fn ext_create_pen_bitmap_parts_lie_in_the_record() {
    // A part of size 0 is no part, whatever its offset: the four words may be anything with 0 sizes.
    for off in [0u32, 12, 56, 60, u32::MAX] {
        for at in [12usize, 20] {
            let r = with32(ext_pen(3, 0, &[1]), at, off);
            let e = taken(&[r]);
            let Record::ExtCreatePen(_, p) = walk(&e).expect("walks")[0] else {
                panic!("not a pen");
            };
            assert!(!p.bitmap);
        }
    }
    // A part with a size lies at or past the dashes and inside the record (the record ends at the
    // dashes, so none can): the offset 0 and one in the fixed part (R4), past the end, the info
    // under 40 bytes.
    let r = ext_pen(3, 0x0001_0005, &[1]);
    let n = r.len() as u32;
    for (off, len) in [
        (0, 1000),
        (0, 4),
        (12, 4),
        (52, 4),
        (n - 4, 5),
        (n, 4),
        (u32::MAX, 8),
    ] {
        let mut b = r.clone();
        put32(&mut b, 12, off);
        put32(&mut b, 16, len);
        bad(b, Why::Size);
        let mut b = r.clone();
        put32(&mut b, 20, off);
        put32(&mut b, 24, len);
        bad(b, Why::Size);
    }
}

#[test]
fn ext_create_font_is_332_bytes_or_368_and_4_a_design_axis() {
    let e = taken(&[font(3, "Test")]);
    let Record::ExtCreateFontIndirectW(h, f) = walk(&e).expect("walks")[0] else {
        panic!("not a font");
    };
    assert_eq!((h, f.height, f.weight), (3, -40, 400));
    assert_eq!(
        f.face().collect::<Vec<_>>(),
        "Test".encode_utf16().collect::<Vec<_>>()
    );
    for axes in [0u32, 1, 16] {
        taken(&[font_dv(3, axes)]);
    }
    for len in [8usize, 328, 336, 340, 364, 367] {
        bad(resize(font(3, "Test"), len), Why::Size);
    }
    bad(resize(font(3, "Test"), 372), Why::Value("design vector"));
    bad(resize(font(3, "Test"), 400), Why::Value("design vector"));
    // 368 bytes and over need the design vector: its signature, at most 16 axes, 4 bytes each.
    bad(
        with32(font_dv(3, 2), 360, 0x0800_7665),
        Why::Value("design vector"),
    );
    bad(with32(font_dv(3, 2), 360, 0), Why::Value("design vector"));
    bad(with32(font_dv(3, 17), 364, 17), Why::Value("design vector"));
    bad(
        with32(font_dv(3, 2), 364, u32::MAX),
        Why::Value("design vector"),
    );
    bad(with32(font_dv(3, 2), 364, 1), Why::Size);
    bad(with32(font_dv(3, 2), 364, 3), Why::Size);
    bad(resize(font_dv(3, 2), 368 + 4 * 2 + 4), Why::Size);
}

#[test]
fn a_face_name_ends_inside_its_32_units() {
    // 31 letters and the end: taken; 32 letters: no end.
    let name31 = "x".repeat(31);
    let e = taken(&[font(3, &name31)]);
    let Record::ExtCreateFontIndirectW(_, f) = walk(&e).expect("walks")[0] else {
        panic!("not a font");
    };
    assert_eq!(f.face().count(), 31);
    let mut r = font(3, &name31);
    for i in 0..32 {
        put16(&mut r, 40 + 2 * i, 0x41);
    }
    bad(r, Why::Value("face name"));
    // An end anywhere (here on the first unit) is an end.
    let mut r = font(3, "ab");
    put16(&mut r, 40, 0);
    let e = taken(&[r]);
    let Record::ExtCreateFontIndirectW(_, f) = walk(&e).expect("walks")[0] else {
        panic!("not a font");
    };
    assert_eq!(f.face().count(), 0);
}

// ---------------------------------------------------------------- polygons

#[test]
fn the_16_bit_polygons_carry_their_points() {
    let pts = [(1i16, -2i16), (300, 400), (-32768, 32767), (0, 0)];
    let e = taken(&[
        poly16(86, &pts),
        poly16(87, &pts),
        poly16(89, &pts),
        poly16(85, &pts),
        poly16(88, &pts[..3]),
    ]);
    let r = walk(&e).expect("walks");
    let pts_of = |p: mdi_convert::emf::Points16<'_>| p.iter().collect::<Vec<_>>();
    let (Record::Polygon16(b, p), Record::Polyline16(_, q)) = (r[0], r[1]) else {
        panic!("types");
    };
    assert_eq!(b, boxr());
    assert_eq!(pts_of(p), pts);
    assert_eq!(pts_of(q), pts);
    let Record::PolylineTo16(_, p) = r[2] else {
        panic!("type");
    };
    assert_eq!(p.len(), 4);
    assert!(matches!(r[3], Record::PolyBezier16(_, p) if p.len() == 4));
    assert!(matches!(r[4], Record::PolyBezierTo16(_, p) if p.len() == 3));
}

#[test]
fn the_point_count_of_a_bezier_is_3_n_plus_1_or_3_n() {
    for n in 1..=12usize {
        let pts = line_of(n);
        let one = |kind: u32| {
            let e = emf_of(&[poly16(kind, &pts)]);
            matches!(walk(&e).expect("walks")[0], Record::Unsupported(_))
        };
        assert_eq!(one(85), n % 3 != 1, "POLYBEZIER16 of {n}");
        assert_eq!(one(88), n % 3 != 0, "POLYBEZIERTO16 of {n}");
        for kind in [86, 87, 89] {
            assert!(!one(kind), "{kind} of {n}");
        }
    }
    for kind in 85..=89 {
        bad(poly16(kind, &[]), Why::Value("point count"));
    }
}

#[test]
fn a_polygon_record_is_28_plus_4_n_bytes() {
    for kind in 85..=89u32 {
        let r = poly16(kind, &line_of(4));
        for len in [8usize, 24, 28, 40, 48] {
            bad(resize(r.clone(), len), Why::Size);
        }
        bad(with32(r.clone(), 24, 3), Why::Size);
        bad(with32(r.clone(), 24, 5), Why::Size);
        bad(with32(r.clone(), 24, u32::MAX), Why::Size);
    }
}

#[test]
fn polypolygon16_counts_sum_to_the_points() {
    let a = tri();
    let b = vec![(5i16, 5i16), (6, 6)];
    let e = taken(&[polypolygon16(&[&a, &b])]);
    let Record::PolyPolygon16(p) = walk(&e).expect("walks")[0] else {
        panic!("not a polypolygon");
    };
    assert_eq!(p.counts.iter().collect::<Vec<_>>(), [3, 2]);
    assert_eq!(p.points.len(), 5);
    // The points follow the counts: every figure starts where the last one ended.
    assert_eq!(
        p.points.iter().collect::<Vec<_>>(),
        [(0, 0), (10, 0), (10, 10), (5, 5), (6, 6)]
    );
    assert_eq!(p.bounds, boxr());
    let r = polypolygon16(&[&a, &b]);
    // A count that does not add up (either way) is a size fault, as is a size that does not fit.
    bad(with32(r.clone(), 32, 4), Why::Size);
    bad(with32(r.clone(), 32, 2), Why::Size);
    bad(with32(r.clone(), 28, 6), Why::Size);
    bad(with32(r.clone(), 24, 3), Why::Size);
    bad(with32(r.clone(), 24, u32::MAX), Why::Size);
    bad(with32(r.clone(), 28, u32::MAX), Why::Size);
    bad(resize(r.clone(), 28), Why::Size);
    bad(resize(r, 36), Why::Size);
    // Counts of u32::MAX each cannot wrap the sum.
    let mut r = polypolygon16(&[&a, &b]);
    put32(&mut r, 32, u32::MAX);
    put32(&mut r, 36, u32::MAX);
    bad(r, Why::Size);
}

#[test]
fn polydraw_types_are_move_line_and_triples_of_curve() {
    let (m, l, b, close) = (6u8, 2u8, 4u8, 1u8);
    let good: &[&[u8]] = &[
        &[m],
        &[m, l],
        &[m, l | close],
        &[m, l, l, l | close],
        &[m, b, b, b],
        &[m, b, b, b | close],
        &[m, b, b, b, b, b, b | close],
        &[m, b, b, b, l, m, l | close],
        &[l],
        &[b, b, b],
    ];
    for t in good {
        let pts = line_of(t.len());
        let e = taken(&[polydraw16(&pts, t)]);
        let Record::PolyDraw16(p) = walk(&e).expect("walks")[0] else {
            panic!("not a polydraw");
        };
        assert_eq!(p.types(), *t);
        assert_eq!(p.points.len(), t.len());
    }
    let bads: &[&[u8]] = &[
        &[0],
        &[1],
        &[m, 0],
        &[m, 8],
        &[m, l | 8],
        &[0x80],
        &[m | close],
        &[m, m | close],
        &[b],
        &[b, b],
        &[m, b, b],
        &[m, b, b, b, b],
        &[b | close, b, b],
        &[b, b | close, b],
        &[b, l, b],
        &[b, b, l],
        &[b, m, b],
        &[m, 7],
        &[m, 3 | 8],
    ];
    for t in bads {
        bad(polydraw16(&line_of(t.len()), t), Why::Value("point type"));
    }
    bad(polydraw16(&[], &[]), Why::Value("point count"));
}

#[test]
fn a_polydraw16_record_is_28_plus_4_n_plus_n_padded() {
    let r = polydraw16(&line_of(3), &[6, 2, 2]);
    assert_eq!(r.len(), 28 + 12 + 4);
    for len in [8usize, 28, 36, 40, 48] {
        bad(resize(r.clone(), len), Why::Size);
    }
    bad(with32(r.clone(), 24, 4), Why::Size);
    bad(with32(r.clone(), 24, 2), Why::Size);
    bad(with32(r, 24, u32::MAX), Why::Size);
    // Types 5 long are padded to 8.
    let t = [6u8, 2, 2, 2, 2];
    assert_eq!(polydraw16(&line_of(5), &t).len(), 28 + 20 + 8);
    taken(&[polydraw16(&line_of(5), &t)]);
}

// ---------------------------------------------------------------- regions

#[test]
fn ext_select_clip_rgn_is_a_header_and_n_boxes() {
    let boxes = [[1, 2, 3, 4], [5, 6, 7, 8], [-1, -2, 3, 4]];
    for mode in 1..=5u32 {
        let e = taken(&[clip_rgn(mode, &boxes)]);
        let Record::ExtSelectClipRgn(m, Some(region)) = walk(&e).expect("walks")[0] else {
            panic!("no region");
        };
        assert_eq!(m, mode);
        assert_eq!(region.bound, boxr());
        assert_eq!(region.len(), 3);
        let got: Vec<_> = region
            .rects()
            .map(|r| [r.left, r.top, r.right, r.bottom])
            .collect();
        assert_eq!(got, boxes);
    }
    // No data: only mode 5 (reset).
    check(&[clip_rgn(5, &[])], 0, Record::ExtSelectClipRgn(5, None));
    for mode in [1, 2, 3, 4] {
        bad(clip_rgn(mode, &[]), Why::Value("region mode"));
    }
    for mode in [0, 6, u32::MAX] {
        bad(clip_rgn(mode, &boxes), Why::Value("region mode"));
        bad(clip_rgn(mode, &[]), Why::Value("region mode"));
    }
}

#[test]
fn ext_select_clip_rgn_checks_every_size_of_its_header() {
    let good = clip_rgn(1, &[BOX, BOX]);
    // The header's size, its type, the box count against the data, the size of the boxes (0 or 16
    // each).
    bad(with32(good.clone(), 16, 28), Why::Size);
    bad(with32(good.clone(), 16, 36), Why::Size);
    bad(with32(good.clone(), 20, 2), Why::Size);
    bad(with32(good.clone(), 20, 0), Why::Size);
    bad(with32(good.clone(), 24, 1), Why::Size);
    bad(with32(good.clone(), 24, 3), Why::Size);
    bad(with32(good.clone(), 24, u32::MAX), Why::Size);
    bad(with32(good.clone(), 28, 16), Why::Size);
    bad(with32(good.clone(), 28, 33), Why::Size);
    // 0 is accepted for the size of the boxes.
    taken(&[with32(good.clone(), 28, 0)]);
    // The data's size against the record's, either way; a record under 16 bytes.
    bad(with32(good.clone(), 8, 60), Why::Size);
    bad(with32(good.clone(), 8, 68), Why::Size);
    bad(with32(good.clone(), 8, 0), Why::Size);
    bad(with32(good.clone(), 8, u32::MAX), Why::Size);
    bad(resize(good.clone(), 12), Why::Size);
    bad(resize(good.clone(), good.len() + 4), Why::Size);
    bad(resize(clip_rgn(5, &[]), 12), Why::Size);
    bad(resize(clip_rgn(5, &[]), 20), Why::Size);
}

// ---------------------------------------------------------------- pictures

fn dibs() -> Bmp {
    bmp(4, 4, 24)
}

/// A STRETCHDIBITS with `b` as it is, its offsets true.
fn sd(b: &Bmp) -> Vec<u8> {
    stretch_dibits(COPY, Some(b))
}

#[test]
fn stretchdibits_carries_its_fixed_part_and_its_bitmap() {
    let b = bmp(4, 4, 8);
    let e = taken(&[stretch_dibits(COPY, Some(&b))]);
    let Record::StretchDiBits(s) = walk(&e).expect("walks")[0] else {
        panic!("not a stretchdibits");
    };
    assert_eq!(s.bounds, boxr());
    assert_eq!(
        (s.dest, s.src),
        (Point { x: 100, y: 200 }, Point { x: 0, y: 0 })
    );
    assert_eq!(
        (s.src_size, s.dest_size),
        (Size { cx: 4, cy: 4 }, Size { cx: 8, cy: 8 })
    );
    assert_eq!((s.usage, s.rop), (0, COPY));
    let d = s.dib.expect("a bitmap");
    assert_eq!(
        (d.width, d.height, d.bit_count, d.compression),
        (4, 4, 8, 0)
    );
    assert_eq!(d.table().len(), 1024);
    assert_eq!(d.bits(), &b.bits[..]);
    // PATCOPY reads no source: none, and the fixed size; the same with a source is a fault.
    let e = taken(&[stretch_dibits(PAT, None)]);
    assert!(matches!(walk(&e).expect("walks")[0], Record::StretchDiBits(s) if s.dib.is_none()));
    bad(
        stretch_dibits(PAT, Some(&b)),
        Why::Value("raster operation"),
    );
    bad(stretch_dibits(COPY, None), Why::Value("raster operation"));
    bad(resize(stretch_dibits(PAT, None), 84), Why::Size);
    bad(resize(stretch_dibits(COPY, None), 76), Why::Size);
}

#[test]
fn a_raster_operation_reads_a_source_when_its_bits_say_so() {
    // (rop, reads a source): SRCCOPY, SRCPAINT, SRCAND, SRCINVERT, NOTSRCCOPY, PATCOPY, PATINVERT,
    // BLACKNESS, WHITENESS, DSTINVERT, the PSDPxax of MDI-FORMAT §3.4.
    let table = [
        (0x00CC_0020u32, true),
        (0x00EE_0086, true),
        (0x0088_00C6, true),
        (0x0066_0046, true),
        (0x0033_0008, true),
        (0x00F0_0021, false),
        (0x005A_0049, false),
        (0x0000_0042, false),
        (0x00FF_0062, false),
        (0x0055_0009, false),
        (0x00B8_074A, true),
    ];
    let b = bmp(4, 4, 24);
    for (rop, reads) in table {
        let (with, without) = (stretch_dibits(rop, Some(&b)), stretch_dibits(rop, None));
        if reads {
            taken(&[with]);
            bad(without, Why::Value("raster operation"));
        } else {
            taken(&[without]);
            bad(with, Why::Value("raster operation"));
        }
    }
}

#[test]
fn blt_records_carry_their_fixed_part_and_bitmap() {
    let b = bmp(4, 4, 32);
    for kind in [77u32, 114] {
        let e = taken(&[blt(kind, if kind == 77 { COPY } else { ALPHA }, Some(&b))]);
        let r = walk(&e).expect("walks")[0];
        let (Record::StretchBlt(x) | Record::AlphaBlend(x)) = r else {
            panic!("not a blt: {r:?}");
        };
        assert_eq!(x.bounds, boxr());
        assert_eq!(
            (x.dest, x.dest_size),
            (Point { x: 100, y: 200 }, Size { cx: 8, cy: 8 })
        );
        assert_eq!(x.src, Point { x: 0, y: 0 });
        assert_eq!(
            x.xform_src,
            XForm {
                m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
            }
        );
        assert_eq!(x.src_size, Size { cx: 4, cy: 4 });
        assert_eq!(x.dib.expect("a bitmap").bit_count, 32);
    }
    // BITBLT has no source size: the destination's.
    let e = taken(&[blt(76, COPY, Some(&b))]);
    let Record::BitBlt(x) = walk(&e).expect("walks")[0] else {
        panic!("not a bitblt");
    };
    assert_eq!(x.src_size, x.dest_size);
    // ALPHABLEND always has a bitmap; a record with a source rop and none, or PATCOPY with one.
    bad(blt(114, ALPHA, None), Why::Value("raster operation"));
    bad(blt(77, COPY, None), Why::Value("raster operation"));
    bad(blt(76, PAT, Some(&b)), Why::Value("raster operation"));
    taken(&[blt(76, PAT, None), blt(77, PAT, None)]);
    // The fixed size: 100 for BITBLT, 108 for the other two.
    bad(resize(blt(76, PAT, None), 108), Why::Size);
    bad(resize(blt(76, PAT, None), 96), Why::Size);
    bad(resize(blt(77, PAT, None), 100), Why::Size);
    bad(resize(blt(114, PAT, None), 112), Why::Size);
    bad(resize(blt(77, PAT, None), 8), Why::Size);
}

#[test]
fn a_blt_without_a_bitmap_reads_its_usage_as_0() {
    // Words 84 to 96 all 0: no bitmap, whatever the usage field holds (it would be out of range).
    let r = with32(blt(76, PAT, None), 80, 9);
    taken(&[r]);
    // With a bitmap, the usage is held to 0 to 2.
    let b = bmp(4, 4, 24);
    for u in 0..=2 {
        taken(&[with32(blt(77, COPY, Some(&b)), 80, u)]);
    }
    for u in [3u32, 9, u32::MAX] {
        bad(
            with32(blt(77, COPY, Some(&b)), 80, u),
            Why::Value("colour usage"),
        );
        bad(
            with32(stretch_dibits(COPY, Some(&b)), 64, u),
            Why::Value("colour usage"),
        );
    }
}

#[test]
fn a_dib_lies_in_its_record_and_is_in_order() {
    let b = dibs();
    let good = sd(&b);
    let n = good.len() as u32;
    // Words: offBmi 48, cbBmi 52, offBits 56, cbBits 60.
    let cases: [(&str, usize, u32); 9] = [
        ("info before the fixed part", 48, 76),
        ("info under 40 bytes", 52, 39),
        ("info past the record", 52, n),
        ("bits before the info ends", 56, 100),
        ("bits past the record", 60, n),
        ("bits short of the record's end", 60, 40),
        ("bits ending before the record does", 60, 0),
        ("bits offset past the record", 56, n + 4),
        ("everything huge", 56, u32::MAX),
    ];
    for (_what, at, v) in cases {
        bad(with32(good.clone(), at, v), Why::Size);
    }
    // The bits end the record, padded to 4: a record 4 or more bytes longer is a size fault.
    bad(resize(good.clone(), good.len() + 4), Why::Size);
    // Padding of up to 3 bytes is the record's.
    for n in [1usize, 2, 3, 5, 6, 7] {
        let mut odd = bmp(3, 3, 8);
        put32(&mut odd.info, 16, 1);
        odd.bits.truncate(n);
        let r = sd(&odd);
        assert_eq!(r.len() % 4, 0);
        taken(&[r]);
    }
}

#[test]
fn a_dib_header_is_40_bytes_of_one_plane_and_a_known_bit_count() {
    let mut b = dibs();
    let at = |b: &Bmp, off: usize, v: u32| {
        let mut c = b.clone();
        put32(&mut c.info, off, v);
        c
    };
    for h in [0u32, 12, 39, 41, 56, 108, u32::MAX] {
        bad(sd(&at(&b, 0, h)), Why::Value("bitmap header size"));
    }
    for planes in [0u16, 2, 65535] {
        let mut c = b.clone();
        put16(&mut c.info, 12, planes);
        bad(sd(&c), Why::Value("bitmap planes"));
    }
    for bpp in [0u16, 2, 3, 5, 12, 15, 48, 64] {
        let mut c = b.clone();
        put16(&mut c.info, 14, bpp);
        bad(sd(&c), Why::Value("bit count"));
    }
    for bpp in [1u16, 4, 8, 16, 24, 32] {
        let c = bmp(4, 4, bpp);
        let e = taken(&[sd(&c)]);
        let Record::StretchDiBits(s) = walk(&e).expect("walks")[0] else {
            panic!("not a stretchdibits");
        };
        assert_eq!(s.dib.expect("a bitmap").bit_count, bpp);
    }
    // A width under 1, a height of 0.
    for w in [0u32, (-1i32) as u32, i32::MIN as u32] {
        bad(sd(&at(&b, 4, w)), Why::Value("bitmap size"));
    }
    bad(sd(&at(&b, 8, 0)), Why::Value("bitmap size"));
    // A negative height is rows from the top: taken, the same bits.
    b = at(&b, 8, (-4i32) as u32);
    let e = taken(&[sd(&b)]);
    let Record::StretchDiBits(s) = walk(&e).expect("walks")[0] else {
        panic!("not a stretchdibits");
    };
    assert_eq!(s.dib.expect("a bitmap").height, -4);
}

#[test]
fn an_uncompressed_dib_has_bits_for_every_row() {
    // Compression 0 and 3: stride x height bytes at least; the others are not measured.
    for (w, h, bpp) in [
        (4i32, 4i32, 24u16),
        (5, 3, 24),
        (33, 2, 1),
        (1, 1, 32),
        (7, 7, 8),
        (9, 5, 4),
    ] {
        let b = bmp(w, h, bpp);
        for compression in [0u32, 3] {
            let mut full = b.clone();
            put32(&mut full.info, 16, compression);
            taken(&[sd(&full)]);
            let mut short = full.clone();
            short.bits.truncate(short.bits.len() - 4);
            bad(sd(&short), Why::Size);
            let mut tall = full.clone();
            put32(&mut tall.info, 8, (h + 1) as u32);
            bad(sd(&tall), Why::Size);
        }
        // RLE and the like: any length of bits at all.
        for compression in [1u32, 2, 4, 5] {
            let mut rle = b.clone();
            put32(&mut rle.info, 16, compression);
            rle.bits.truncate(4);
            taken(&[sd(&rle)]);
        }
    }
}

#[test]
fn a_picture_is_held_to_20000_a_side_and_256_mib_decoded() {
    let tiny = |w: i32, h: i32, bpp: u16| {
        // The geometry of a picture with RLE bits of 4 bytes (compression 1 is not measured).
        let mut b = bmp(1, 1, bpp);
        put32(&mut b.info, 4, w as u32);
        put32(&mut b.info, 8, h as u32);
        put32(&mut b.info, 16, 1);
        b.bits.truncate(4);
        sd(&b)
    };
    taken(&[tiny(20_000, 1, 8)]);
    taken(&[tiny(1, 20_000, 8)]);
    taken(&[tiny(1, -20_000, 8)]);
    bad(tiny(20_001, 1, 8), Why::Limit("picture side"));
    bad(tiny(1, 20_001, 8), Why::Limit("picture side"));
    bad(tiny(1, -20_001, 8), Why::Limit("picture side"));
    // 256 MiB decoded: 32 bits is 4 bytes a pixel, the others 3, 1 bit is a bit.
    taken(&[tiny(8192, 8192, 32)]);
    bad(tiny(8192, 8193, 32), Why::Limit("picture bytes"));
    taken(&[tiny(10_000, 8947, 24)]);
    bad(tiny(10_000, 8948, 24), Why::Limit("picture bytes"));
    taken(&[tiny(10_000, 8947, 8)]);
    bad(tiny(10_000, 8948, 8), Why::Limit("picture bytes"));
    taken(&[tiny(20_000, 20_000, 1)]);
    // The side is checked before the size.
    bad(tiny(20_001, 20_001, 32), Why::Limit("picture side"));
}

#[test]
fn createmonobrush_takes_a_1_bit_cell_of_1024_a_side() {
    let e = taken(&[mono_brush(3, &bmp(8, 8, 1))]);
    let Record::CreateMonoBrush(h, usage, d) = walk(&e).expect("walks")[0] else {
        panic!("not a mono brush");
    };
    assert_eq!((h, usage, d.width, d.height, d.bit_count), (3, 0, 8, 8, 1));
    for bpp in [4u16, 8, 24, 32] {
        bad(
            mono_brush(3, &bmp(8, 8, bpp)),
            Why::Value("pattern bit count"),
        );
    }
    // 1024 is at the cap (a bottom-up or a top-down cell); 1025 is past it.
    taken(&[mono_brush(3, &bmp(1024, 1024, 1))]);
    taken(&[mono_brush(3, &bmp(1024, -1024, 1))]);
    bad(mono_brush(3, &bmp(1025, 8, 1)), Why::Limit("pattern cell"));
    bad(mono_brush(3, &bmp(8, 1025, 1)), Why::Limit("pattern cell"));
    bad(mono_brush(3, &bmp(8, -1025, 1)), Why::Limit("pattern cell"));
    // No bitmap at all, a size that is not 32 + the bitmap, a usage of 3.
    bad(blank(93, 32), Why::Size);
    bad(resize(mono_brush(3, &bmp(8, 8, 1)), 100), Why::Size);
    let mut r = mono_brush(3, &bmp(8, 8, 1));
    put32(&mut r, 12, 3);
    bad(r, Why::Value("colour usage"));
    // The usage is the table's: 0 to 2.
    let mut r = mono_brush(3, &bmp(8, 8, 1));
    put32(&mut r, 12, 1);
    let e = taken(&[r]);
    assert!(matches!(
        walk(&e).expect("walks")[0],
        Record::CreateMonoBrush(3, 1, _)
    ));
}

// ---------------------------------------------------------------- record 123

#[test]
fn compressed_gives_its_embedded_part_and_its_payload() {
    let payload = [1u8, 2, 3, 4, 5, 6, 7];
    for (kind, part) in [(81u32, 80usize), (77, 108)] {
        let r = compressed(kind, 4 * 4 * 3, &payload);
        // MDI-FORMAT §3.3: size = 32 + part + payload.
        assert_eq!(r.len(), 32 + part + payload.len());
        let e = taken(&[r]);
        let Record::Compressed(c) = walk(&e).expect("walks")[0] else {
            panic!("not a compressed");
        };
        assert_eq!(c.payload(), payload);
        assert_eq!(c.cb_bits, 48);
        match (kind, c.embedded) {
            (81, Embedded::StretchDiBits(s)) => {
                assert_eq!((s.rop, s.usage, s.dib), (COPY, 0, None));
                assert_eq!(s.dest_size, Size { cx: 8, cy: 8 });
            }
            (77, Embedded::StretchBlt(b)) => {
                assert_eq!((b.rop, b.usage, b.dib), (COPY, 0, None));
                assert_eq!(b.src_size, Size { cx: 4, cy: 4 });
            }
            (k, other) => panic!("{k}: {other:?}"),
        }
    }
}

#[test]
fn compressed_head_fields_are_checked() {
    let good = compressed(81, 48, b"abcd");
    // The embedded type is 81 with a part of 80, or 77 with 108.
    for (kind, part) in [
        (76u32, 80u32),
        (81, 108),
        (77, 80),
        (82, 80),
        (0, 0),
        (u32::MAX, 80),
    ] {
        let mut r = with32(good.clone(), 8, kind);
        put32(&mut r, 20, part);
        bad(r, Why::Value("embedded type"));
    }
    // 2 and 32.
    for (at, v) in [(12usize, 1u32), (12, 3), (16, 0), (16, 33)] {
        bad(with32(good.clone(), at, v), Why::Value("record 123 head"));
    }
    // The payload at 32 + the part, ending the record, not empty.
    for (at, v) in [
        (24usize, 111u32),
        (24, 113),
        (28, 3),
        (28, 5),
        (28, u32::MAX),
    ] {
        bad(with32(good.clone(), at, v), Why::Size);
    }
    bad(compressed(81, 48, b""), Why::Size);
    for len in [8usize, 20, 28, 31] {
        bad(resize(good.clone(), len), Why::Size);
    }
    // A payload of one byte is a payload.
    taken(&[compressed(77, 48, b"x")]);
}

#[test]
fn compressed_embedded_record_is_the_original_without_its_bitmap() {
    let good = compressed(81, 48, b"abcd");
    // At 32: the type again, then the size = part + 40 + cbBits, and the offsets (part, 40,
    // part + 40) at 48 to 56 of the embedded record.
    bad(with32(good.clone(), 32, 77), Why::Value("embedded type"));
    bad(with32(good.clone(), 32, 0), Why::Value("embedded type"));
    bad(with32(good.clone(), 36, 80 + 40 + 47), Why::Size);
    bad(with32(good.clone(), 36, 80 + 40 + 49), Why::Size);
    bad(with32(good.clone(), 36, 80), Why::Size);
    bad(with32(good.clone(), 80, 79), Why::Size);
    bad(with32(good.clone(), 84, 41), Why::Size);
    bad(with32(good.clone(), 84, 39), Why::Size);
    bad(with32(good.clone(), 88, 121), Why::Size);
    // cbBits is taken from the record, not from the payload: any value that agrees with the size.
    for cb in [0u32, 1, 4_000_000] {
        let mut r = compressed(81, cb, b"abcd");
        put32(&mut r, 36, 120 + cb);
        taken(&[r]);
    }
    // The 77 form: its size field and offsets at 84 of the embedded record.
    let g77 = compressed(77, 48, b"abcd");
    bad(with32(g77.clone(), 36, 108 + 40 + 49), Why::Size);
    bad(with32(g77.clone(), 116, 107), Why::Size);
    bad(with32(g77.clone(), 120, 44), Why::Size);
    bad(with32(g77.clone(), 124, 149), Why::Size);
}

// ---------------------------------------------------------------- text

#[test]
fn exttextout_has_its_string_and_advances() {
    let units = [0x41u16, 0x42, 0x43];
    let e = taken(&[text_out(&units, Some(&[5, 6, 7]), 0x4)]);
    let Record::ExtTextOutW(t) = walk(&e).expect("walks")[0] else {
        panic!("not a text");
    };
    assert_eq!(t.bounds, boxr());
    assert_eq!((t.graphics_mode, t.options), (1, 4));
    assert_eq!(t.reference, Point { x: 50, y: 60 });
    assert_eq!(t.units().collect::<Vec<_>>(), units);
    assert_eq!(t.unit_count(), 3);
    assert_eq!(t.dx().collect::<Vec<_>>(), [5, 6, 7]);
    assert!(t.has_dx());
    assert_eq!((t.ex_scale, t.ey_scale), (1.0, 1.0));
    // No advances: the offset is 0.
    let e = taken(&[text_out(&units, None, 0)]);
    let Record::ExtTextOutW(t) = walk(&e).expect("walks")[0] else {
        panic!("not a text");
    };
    assert!(!t.has_dx());
    assert_eq!(t.dx().count(), 0);
    // ETO_PDY: two advances a unit.
    let e = taken(&[text_out(&units, Some(&[1, 2, 3, 4, 5, 6]), 0x2000)]);
    let Record::ExtTextOutW(t) = walk(&e).expect("walks")[0] else {
        panic!("not a text");
    };
    assert_eq!(t.dx().count(), 6);
    // No characters (the opaque box of MDI-FORMAT §3.5).
    taken(&[text_out(&[], None, 0x2)]);
}

#[test]
fn exttextout_graphics_mode_options_and_the_string_are_checked() {
    let good = text_out(&[0x41, 0x42], Some(&[5, 6]), 0);
    for mode in [1u32, 2] {
        taken(&[with32(good.clone(), 24, mode)]);
    }
    for mode in [0u32, 3, u32::MAX] {
        bad(with32(good.clone(), 24, mode), Why::Value("graphics mode"));
    }
    // Options: the bits of [MS-EMF] (0x13fd6) only.
    for bit in 0..32 {
        let opt = 1u32 << bit;
        let r = with32(good.clone(), 52, opt);
        if opt & 0x13fd6 == 0 {
            bad(r, Why::Value("text options"));
        } else if opt == 0x2000 {
            // PDY doubles the advances the record must hold: this one has too few.
            bad(r, Why::Size);
        } else {
            taken(&[r]);
        }
    }
    // The string: before the fixed part, past the record, the count too big.
    bad(with32(good.clone(), 48, 72), Why::Size);
    bad(with32(good.clone(), 48, 0), Why::Size);
    bad(with32(good.clone(), 48, good.len() as u32 - 2), Why::Size);
    bad(with32(good.clone(), 48, u32::MAX), Why::Size);
    bad(with32(good.clone(), 44, 1000), Why::Size);
    bad(with32(good.clone(), 44, u32::MAX), Why::Size);
    bad(resize(good.clone(), 72), Why::Size);
}

#[test]
fn exttextout_advances_lie_in_the_record_aligned_and_at_most_100000() {
    let good = text_out(&[0x41, 0x42], Some(&[5, 6]), 0);
    let n = good.len() as u32;
    let off = get32(&good, 72);
    // Before the fixed part, not a multiple of 4, too few bytes after it.
    for v in [4u32, 72, off + 2, off + 1, n - 4, n, u32::MAX] {
        bad(with32(good.clone(), 72, v), Why::Size);
    }
    // 100,000 is at the limit; past it, and a very negative one, are the other way round: only a
    // value over it is refused.
    let at = |d: i32| text_out(&[0x41], Some(&[d]), 0);
    taken(&[at(100_000)]);
    taken(&[at(0)]);
    taken(&[at(-5)]);
    taken(&[at(i32::MIN)]);
    bad(at(100_001), Why::Value("Dx"));
    bad(at(i32::MAX), Why::Value("Dx"));
    // One bad advance among many.
    bad(
        text_out(&[1, 2, 3], Some(&[1, 2, 200_000]), 0),
        Why::Value("Dx"),
    );
}

#[test]
fn smalltextout_has_a_box_unless_0x100_and_one_or_two_bytes_a_unit() {
    let wide = [0x41u16, 0x142, 0x43];
    let e = taken(&[small_text_wide(&wide, true), small_text_wide(&wide, false)]);
    let r = walk(&e).expect("walks");
    let (Record::SmallTextOut(a), Record::SmallTextOut(b)) = (r[0], r[1]) else {
        panic!("not small texts");
    };
    assert_eq!(a.bounds, Some(boxr()));
    assert_eq!(b.bounds, None);
    assert_eq!(a.units().collect::<Vec<_>>(), wide);
    assert_eq!(b.units().collect::<Vec<_>>(), wide);
    assert_eq!((a.unit_count(), a.graphics_mode, a.options), (3, 1, 0));
    assert_eq!(b.options, 0x100);
    assert_eq!(a.reference, Point { x: 50, y: 60 });
    // One byte a unit (0x200): the code point of its value.
    let narrow = [0x41u8, 0xE9, 0x20, 0xFF];
    let e = taken(&[
        small_text_narrow(&narrow, true),
        small_text_narrow(&narrow, false),
    ]);
    let r = walk(&e).expect("walks");
    for rec in [r[0], r[1]] {
        let Record::SmallTextOut(t) = rec else {
            panic!("not a small text");
        };
        assert_eq!(t.units().collect::<Vec<_>>(), [0x41, 0xE9, 0x20, 0xFF]);
        assert_eq!(t.unit_count(), 4);
    }
    // No characters.
    taken(&[small_text(0, 0, &[]), small_text(0x300, 0, &[])]);
}

#[test]
fn smalltextout_size_is_its_fixed_part_and_the_string_padded_to_4() {
    // Wide with a box: 52 + 2 n; narrow without: 36 + n; each padded.
    for n in 0..9usize {
        let wide = vec![0x41u16; n];
        assert_eq!(small_text_wide(&wide, true).len(), (52 + 2 * n + 3) & !3);
        assert_eq!(
            small_text_narrow(&vec![0x41u8; n], false).len(),
            (36 + n + 3) & !3
        );
        taken(&[
            small_text_wide(&wide, true),
            small_text_narrow(&vec![0x41u8; n], false),
        ]);
    }
    let good = small_text_wide(&[1, 2, 3, 4], true);
    bad(with32(good.clone(), 16, 5), Why::Size);
    bad(with32(good.clone(), 16, 2), Why::Size);
    bad(with32(good.clone(), 16, u32::MAX), Why::Size);
    bad(resize(good.clone(), 40), Why::Size);
    bad(resize(good.clone(), 32), Why::Size);
    // The option bits change the size the count needs.
    bad(with32(good.clone(), 20, 0x100), Why::Size);
    bad(with32(good.clone(), 20, 0x200), Why::Size);
}

#[test]
fn smalltextout_graphics_mode_and_options_are_checked() {
    let good = small_text_wide(&[1, 2], true);
    for mode in [0u32, 3, u32::MAX] {
        bad(with32(good.clone(), 24, mode), Why::Value("graphics mode"));
    }
    taken(&[with32(good.clone(), 24, 2)]);
    for bit in [0u32, 3, 15, 17, 31] {
        bad(
            with32(good.clone(), 20, 1 << bit),
            Why::Value("text options"),
        );
    }
    // The scales are read as stored.
    let e = taken(&[good]);
    let Record::SmallTextOut(t) = walk(&e).expect("walks")[0] else {
        panic!("not a small text");
    };
    assert_eq!((t.ex_scale, t.ey_scale), (1.0, 1.0));
}

// ---------------------------------------------------------------- fields read back (review F8 to F14)

/// `r` with the `f32` `v` at `at`.
fn with_f32(r: Vec<u8>, at: usize, v: f32) -> Vec<u8> {
    with32(r, at, v.to_bits())
}

#[test]
fn every_field_of_a_logfont_is_read_from_its_own_offset() {
    // LogFont at 12: height, width, escapement, orientation, weight, then eight bytes: italic,
    // underline, strike-out, charset, output precision, clip precision, quality, pitch and family.
    let mut r = font(3, "Test");
    put32(&mut r, 12, (-41i32) as u32);
    put32(&mut r, 16, 7);
    put32(&mut r, 20, 900);
    put32(&mut r, 24, 1800);
    put32(&mut r, 28, 700);
    put32(&mut r, 32, 1 | 2 << 8 | 3 << 16 | 4 << 24);
    put32(&mut r, 36, 5 | 128 << 8 | 6 << 16 | 0x22 << 24);
    let e = taken(&[r]);
    let Record::ExtCreateFontIndirectW(h, f) = walk(&e).expect("walks")[0] else {
        panic!("not a font");
    };
    assert_eq!(h, 3);
    assert_eq!(
        (f.height, f.width, f.escapement, f.orientation, f.weight),
        (-41, 7, 900, 1800, 700)
    );
    assert_eq!(
        (f.italic, f.underline, f.strike_out, f.charset),
        (1, 2, 3, 4)
    );
    assert_eq!(
        (
            f.out_precision,
            f.clip_precision,
            f.quality,
            f.pitch_and_family
        ),
        (5, 128, 6, 0x22)
    );
    assert_eq!(f.face().count(), 4);
}

#[test]
fn exttextout_rectangle_is_read_at_56() {
    let r = text_out(&[0x41], Some(&[5]), 0);
    let mut r = r;
    for (i, v) in [1u32, 2, 3, 4].into_iter().enumerate() {
        put32(&mut r, 56 + 4 * i, v);
    }
    let e = taken(&[r]);
    let Record::ExtTextOutW(t) = walk(&e).expect("walks")[0] else {
        panic!("not a text");
    };
    assert_eq!(
        t.rectangle,
        Rect {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4
        }
    );
    assert_eq!(t.bounds, boxr());
}

#[test]
fn the_scales_of_the_text_records_are_read_from_their_own_offsets() {
    let r = with_f32(with_f32(text_out(&[0x41], None, 0), 28, 1.5), 32, 2.5);
    let e = taken(&[r]);
    let Record::ExtTextOutW(t) = walk(&e).expect("walks")[0] else {
        panic!("not a text");
    };
    assert_eq!((t.ex_scale, t.ey_scale), (1.5, 2.5));
    let r = with_f32(with_f32(small_text_wide(&[0x41], true), 28, 1.5), 32, 2.5);
    let e = taken(&[r]);
    let Record::SmallTextOut(t) = walk(&e).expect("walks")[0] else {
        panic!("not a small text");
    };
    assert_eq!((t.ex_scale, t.ey_scale), (1.5, 2.5));
}

#[test]
fn the_advances_offset_is_aligned_on_its_own() {
    // The advances fit the record; only the offset is not a multiple of 4.
    let good = text_out(&[0x41, 0x42], Some(&[5, 6]), 0);
    let off = get32(&good, 72);
    let longer = resize(good.clone(), good.len() + 4);
    taken(&[with32(longer.clone(), 72, off)]);
    for v in [off + 1, off + 2, off + 3] {
        bad(with32(longer.clone(), 72, v), Why::Size);
    }
}

#[test]
fn a_blt_reads_its_background_colour_at_76_and_its_usage_at_80() {
    let b = bmp(4, 4, 24);
    for (kind, rop) in [(76u32, COPY), (77, COPY), (114, ALPHA)] {
        let r = with32(blt(kind, rop, Some(&b)), 76, 0x0012_3456);
        let e = taken(&[r]);
        let (Record::BitBlt(x) | Record::StretchBlt(x) | Record::AlphaBlend(x)) =
            walk(&e).expect("walks")[0]
        else {
            panic!("not a blt");
        };
        assert_eq!(x.bk_color_src, ColorRef(0x0012_3456), "kind {kind}");
        assert_eq!(x.usage, 0, "kind {kind}");
        let r = with32(blt(kind, rop, Some(&b)), 80, 2);
        let e = taken(&[r]);
        let (Record::BitBlt(x) | Record::StretchBlt(x) | Record::AlphaBlend(x)) =
            walk(&e).expect("walks")[0]
        else {
            panic!("not a blt");
        };
        assert_eq!((x.bk_color_src, x.usage), (ColorRef(0), 2), "kind {kind}");
    }
}

#[test]
fn bits_that_start_inside_the_end_of_the_table_are_a_size_fault() {
    // offBits 4 under the end of the info (and cbBits 4 more, so the record still ends with the
    // bits): they overlap the info by one word.
    let good = sd(&dibs());
    let off_bits = get32(&good, 56);
    let cb_bits = get32(&good, 60);
    assert_eq!(off_bits, get32(&good, 48) + get32(&good, 52));
    let r = with32(with32(good.clone(), 56, off_bits - 4), 60, cb_bits + 4);
    bad(r, Why::Size);
    // The same layout starting where the info ends is the good record.
    taken(&[good]);
}

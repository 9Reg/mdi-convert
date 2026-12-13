//! Code 34718, `BLCT`: every refusal of MDI-FORMAT §12's list, each with its code and, where it names a
//! value, the value; then hostile strips and `DICT` streams (cut at every byte, every byte changed).
//! One fault at a time: a good page is built, one field is broken. No real data.

mod common;
mod enc;

use common::Entry;
use enc::blct::{
    Bitv, Desc, DictSpec, Parts, Posi, Ptrs, Src, file, file_tag, good, ole2, shape, spot, stream,
    zblock, zblock_with, zlib,
};
use enc::bpgr::with_bits;
use enc::{Img, Rng, atlas};
use mdi_convert::raster::{Bitmap, Decoder};
use mdi_convert::refusal::{Code, Refusal};

const S: Code = Code::BlctSections;
const P: Code = Code::BlctPositions;
const D: Code = Code::BlctDict;
const T: Code = Code::TooLarge;
const C: Code = Code::BlcCoder;
const H: Code = Code::BlcHeader;

fn dec(d: &Desc, strip: Vec<u8>) -> Result<Bitmap, Refusal> {
    file(&[(strip, d.w as u32, d.h as u32)], Some(&d.ole2()))
        .run()
        .remove(0)
}

/// `d`'s page with one section field broken.
fn with(d: &Desc, f: impl FnOnce(&mut Parts)) -> Result<Bitmap, Refusal> {
    let mut p = d.parts();
    f(&mut p);
    dec(d, p.strip())
}

/// The page of `d` against a `DICT` stream that is `f` of the good one.
fn with_dict(d: &Desc, f: impl FnOnce(&mut DictSpec)) -> Result<Bitmap, Refusal> {
    let mut s = DictSpec::of(&d.id, &d.dict_shapes);
    f(&mut s);
    dec_dict(d, &s.bytes())
}

fn dec_dict(d: &Desc, stream: &[u8]) -> Result<Bitmap, Refusal> {
    file(&[(d.strip(), d.w as u32, d.h as u32)], Some(&ole2(stream)))
        .run()
        .remove(0)
}

#[track_caller]
fn refuse(r: Result<Bitmap, Refusal>, code: Code, detail: &str) {
    assert!(!detail.is_empty(), "say what the refusal names");
    let e = r.expect_err("refused");
    assert_eq!(e.code, code, "{}", e.detail);
    assert!(
        e.detail.contains(detail),
        "detail {:?} lacks {detail:?}",
        e.detail
    );
}

type Case = (&'static str, Code, &'static str, fn(&mut Parts));

fn c(name: &'static str, code: Code, detail: &'static str, f: fn(&mut Parts)) -> Case {
    (name, code, detail, f)
}

fn run_cases(d: &Desc, cases: &[Case]) {
    for (name, code, detail, f) in cases {
        let r = with(d, f);
        let e = r.expect_err(name);
        assert_eq!(e.code, *code, "{name}: {}", e.detail);
        assert!(
            e.detail.contains(detail),
            "{name}: {:?} lacks {detail:?}",
            e.detail
        );
    }
}

#[test]
fn the_good_page_is_good() {
    let d = good();
    assert_eq!(dec(&d, d.strip()).unwrap().black_count(), {
        d.draw().px.iter().filter(|&&p| p == 1).count() as u64
    });
    // fields no rule reads: bytes 18-19 (6), the page number, the DICT's u16 at 32 and bytes 6-7
    with(&d, |p| p.word16[2..].copy_from_slice(&[7, 0xff])).unwrap();
    with(&d, |p| p.page_no = 2).unwrap();
    with(&d, |p| p.page_no = u32::MAX).unwrap();
    with_dict(&d, |s| s.w32 = 0).unwrap();
    with_dict(&d, |s| s.w32 = 65_535).unwrap();
    with_dict(&d, |s| s.start[6..].copy_from_slice(&[9, 9])).unwrap();
    // flag 0 and flag 1 of a page whose 1 marks use 0, 1, 2 in order are the same page
    let mut e = d.clone();
    e.flag1 = false;
    assert!(dec(&e, e.strip()).unwrap() == dec(&d, d.strip()).unwrap());
}

#[test]
fn header_and_section_table() {
    let d = good();
    let cases = [
        c("word at 16 low", S, "word at 16 is 149", |p| {
            p.word16[0] = 0x95
        }),
        c("word at 16 high", S, "word at 16", |p| p.word16[1] = 1),
        c("word at 40", S, "word at 40 is 1, not 0", |p| p.word40 = 1),
        c("word at 40 high", S, "word at 40", |p| p.word40 = 1 << 31),
        c("4 sections", S, "section count is 4, not 5", |p| {
            p.count = 4
        }),
        c("6 sections", S, "section count is 6, not 5", |p| {
            p.count = 6
        }),
        c("0 sections", S, "section count is 0", |p| p.count = 0),
        c("first at 67", S, "first section is at 67", |p| {
            let mut o = p.starts();
            o[0] = 67;
            p.offsets = Some(o);
        }),
        c("first at 69", S, "first section is at 69", |p| {
            let mut o = p.starts();
            o[0] = 69;
            p.offsets = Some(o);
        }),
        c("equal offsets", S, "section BITV from", |p| {
            let mut o = p.starts();
            o[1] = o[0];
            p.offsets = Some(o);
        }),
        c("decreasing offsets", S, "section PTRS from", |p| {
            let mut o = p.starts();
            o[2] = o[1] - 1;
            p.offsets = Some(o);
        }),
        c("offset 3 before 2", S, "section RESI from", |p| {
            let mut o = p.starts();
            o[3] = o[2] - 10;
            p.offsets = Some(o);
        }),
        c("last offset at the end", S, "PAGE: length", |p| {
            let mut o = p.starts();
            o[4] = p.image().len() as u32;
            p.offsets = Some(o);
        }),
        // PAGE's length takes in POSI, so that POSI's own range (empty) is the one that is refused
        c("an empty last section", S, "section POSI from", |p| {
            let mut o = p.starts();
            o[4] = p.image().len() as u32;
            p.offsets = Some(o);
            p.lens[3] = Some((p.bodies[3].len() + 8 + p.bodies[4].len()) as u32);
        }),
        c("an offset past the end", S, "section PTRS from", |p| {
            let mut o = p.starts();
            o[2] = u32::MAX;
            p.offsets = Some(o);
        }),
        c("last offset past the end", S, "section PAGE from", |p| {
            let mut o = p.starts();
            o[4] = p.image().len() as u32 + 1;
            p.offsets = Some(o);
        }),
        c(
            "a byte left in PTRS",
            S,
            "PTRS: 1 bytes after the last block",
            |p| {
                let mut o = p.starts();
                (o[1], o[2], o[3], o[4]) = (o[1], o[2] + 1, o[3] + 1, o[4] + 1);
                p.offsets = Some(o);
                p.bodies[1].push(0);
            },
        ),
        c("a gap before section 5", S, "length", |p| {
            let mut o = p.starts();
            o[4] += 1;
            p.offsets = Some(o);
        }),
        c("bytes after the last section", S, "POSI: length", |p| {
            p.tail = vec![0]
        }),
        c("section 1 named", S, "section BITV is named", |p| {
            p.names[0][0] ^= 1
        }),
        c("section 2 named", S, "section PTRS is named", |p| {
            p.names[1][3] ^= 0x20
        }),
        c("section 3 named", S, "section RESI is named", |p| {
            p.names[2][1] = b'e'
        }),
        c("section 4 named", S, "section PAGE is named", |p| {
            p.names[3] = *b"page"
        }),
        c("section 5 named", S, "section POSI is named", |p| {
            p.names[4] = [0; 4]
        }),
        c("order 1 2", S, "named", |p| p.swap(0, 1)),
        c("order 2 3", S, "named", |p| p.swap(1, 2)),
        c("order 3 4", S, "named", |p| p.swap(2, 3)),
        c("order 4 5", S, "named", |p| p.swap(3, 4)),
        c("order 1 5", S, "named", |p| p.swap(0, 4)),
        c("order BITV last", S, "named", |p| {
            p.names.rotate_left(1);
            p.bodies.rotate_left(1);
            p.lens.rotate_left(1);
        }),
    ];
    run_cases(&d, &cases);
    // A section's length one less, one more, 0 and 2^32 - 1, each of the five.
    for i in 0..5 {
        let len = |p: &Parts| p.bodies[i].len() as u32 - if i == 0 { 4 } else { 0 };
        for delta in [-1i64, 1] {
            let r = with(&d, |p| p.lens[i] = Some((i64::from(len(p)) + delta) as u32));
            refuse(r, S, "length");
        }
        refuse(with(&d, |p| p.lens[i] = Some(0)), S, "length");
        refuse(with(&d, |p| p.lens[i] = Some(u32::MAX)), S, "length");
    }
    // The page's own image header: size against the tags (BLCR's rule), token.
    refuse(with(&d, |p| p.h += 1), H, "tags");
    refuse(with(&d, |p| p.w -= 1), H, "tags");
    refuse(
        with(&d, |p| p.token = *b"BLCX"),
        H,
        "token is 42 4c 43 58, not BLCR or BLCT",
    );
}

#[test]
fn bitv() {
    let d = good();
    let b = Bitv::of(&d);
    let set = |f: fn(&mut Bitv)| {
        let mut b = b.clone();
        f(&mut b);
        with(&d, |p| p.bodies[0] = b.bytes())
    };
    refuse(
        set(|b| {
            b.n = 0;
            b.bits.clear();
        }),
        S,
        "count is 0",
    );
    refuse(set(|b| b.spare = 1), S, "a bit after the 6");
    refuse(set(|b| b.spare = 0x80 >> 6), S, "a bit after the 6");
    refuse(set(|b| b.n = 9), S, "marks is 2 bytes, 1 are left");
    refuse(set(|b| b.tail = vec![0]), S, "1 bytes after 6 marks");
    // The page's marks: the cap is at 1,000,000; past it nothing is read.
    refuse(
        set(|b| {
            b.n = 1_000_001;
            b.bits.clear();
        }),
        T,
        "BLCT marks of a page 1000001, at most 1000000",
    );
    refuse(
        set(|b| {
            b.n = u32::MAX;
            b.bits.clear();
        }),
        T,
        "4294967295",
    );
    // At the cap the section is read, and the counts of the other sections then disagree.
    refuse(
        set(|b| {
            b.n = 1_000_000;
            b.bits = vec![false; 1_000_000];
        }),
        S,
        "count of BITV's zeros is 3, not 1000000",
    );
    // A mark's source flipped: the counts of PTRS no longer agree
    refuse(set(|b| b.bits[0] = !b.bits[0]), S, "count of BITV's zeros");
}

#[test]
fn ptrs() {
    let d = good();
    let p0 = Ptrs::of(&d);
    assert_eq!((p0.zeros, p0.ones, p0.flag), (3, Some(3), 1));
    let set = |f: fn(&mut Ptrs)| {
        let mut p = p0.clone();
        f(&mut p);
        with(&d, |s| s.bodies[1] = p.bytes())
    };
    refuse(
        set(|p| p.zeros += 1),
        S,
        "count of BITV's zeros is 4, not 3",
    );
    refuse(
        set(|p| p.zeros -= 1),
        S,
        "count of BITV's zeros is 2, not 3",
    );
    refuse(
        set(|p| p.ones = Some(4)),
        S,
        "count of BITV's ones is 4, not 3",
    );
    refuse(
        set(|p| p.ones = Some(2)),
        S,
        "count of BITV's ones is 2, not 3",
    );
    refuse(set(|p| p.flag = 2), S, "flag is 2, not 0 or 1");
    refuse(set(|p| p.flag = 255), S, "flag is 255");
    // flag 0: no count of ones, one block; the bytes of flag 1 then are bytes after the block
    refuse(set(|p| p.flag = 0), S, "PTRS: block 1 is not zlib");
    refuse(
        set(|p| {
            p.flag = 0;
            p.ones = None;
        }),
        S,
        "bytes after the last block",
    );
    refuse(
        set(|p| p.blocks.truncate(1)),
        S,
        "block 2 is 4 bytes, 0 are left",
    );
    refuse(set(|p| p.blocks.clear()), S, "block 1");
    refuse(
        set(|p| p.blocks.push(zblock(&[0]))),
        S,
        "bytes after the last block",
    );
    refuse(set(|p| p.tail = vec![0]), S, "1 bytes after the last block");
    refuse(
        set(|p| p.tail = vec![0; 8]),
        S,
        "8 bytes after the last block",
    );

    // Each of the two blocks: raw size, packed size, bytes over, not zlib, cut, the check sum.
    let raw = [vec![0u8, 1, 2], vec![0, 1, 2]];
    #[allow(clippy::needless_range_loop)]
    for b in 0..2 {
        let put = |blk: Vec<u8>| {
            let mut p = p0.clone();
            p.blocks[b] = blk;
            with(&d, |s| s.bodies[1] = p.bytes())
        };
        let z = zlib(&raw[b]);
        let n = raw[b].len() as u32;
        let name = format!("block {}", b + 1);
        refuse(put(zblock_with(n + 1, &z)), S, &name);
        refuse(put(zblock_with(n - 1, &z)), S, &name);
        refuse(put(zblock_with(0, &z)), S, &name);
        refuse(put(zblock_with(n, &[&z[..], &[0]].concat())), S, &name);
        refuse(put(zblock_with(n, &z[..z.len() - 1])), S, &name);
        refuse(put(zblock_with(n, &z[..2])), S, &name);
        refuse(
            put(zblock_with(n, &[0xde, 0xad, 0xbe, 0xef, 1, 2, 3])),
            S,
            &name,
        );
        refuse(put(zblock_with(n, &[])), S, &name);
        let mut bad = z.clone();
        *bad.last_mut().unwrap() ^= 1;
        refuse(put(zblock_with(n, &bad)), S, &name);
        // the packed size field one more and one less, the data as it is
        let mut blk = zblock(&raw[b]);
        blk[4] += 1;
        refuse(
            put(blk.clone()),
            S,
            ["gives 3 bytes of 3 and uses", "are left"][b],
        );
        blk[4] -= 2;
        refuse(put(blk), S, "end false");
        // more indexes than marks, fewer, and 255 cut
        refuse(put(zblock(&[0, 1, 2, 0])), S, "bytes after its 3 indexes");
        refuse(put(zblock(&[0, 1])), S, "ends in index 2 of 3");
        refuse(put(zblock(&[0, 1, 255, 0])), S, "ends in index 2 of 3");
        refuse(put(zblock(&[0, 1, 255])), S, "ends in index 2 of 3");
        refuse(put(zblock(&[])), S, "ends in index 0 of 3");
        // an inflated block of more than 3 bytes a mark
        refuse(
            put(zblock(&[0; 10])),
            T,
            &format!("block {} of 3 marks is 10 bytes inflated, at most 9", b + 1),
        );
    }
    // 3 bytes a mark is the cap, and met: three 255-and-word indexes
    let mut e = d.clone();
    e.page_shapes = (0..258).map(|_| shape(&mut Rng::new(1), 1, 1)).collect();
    e.dict_shapes = e.page_shapes.clone();
    e.layout(&[
        spot(Src::Dict, 256, 1, 5, true),
        spot(Src::Dict, 257, 3, 5, false),
        spot(Src::Dict, 255, 5, 5, false),
        spot(Src::Page, 0, 6, 5, false),
        spot(Src::Page, 1, 7, 5, false),
        spot(Src::Page, 2, 8, 5, false),
    ]);
    dec(&e, e.strip()).unwrap();
}

#[test]
fn an_index_one_past_each_atlas() {
    let d = good();
    for k in 0..6 {
        let mut e = d.clone();
        let src = e.marks[k].src;
        let n = e.shape_count(src);
        e.marks[k].index = n;
        // flag 0 ignores a page mark's index: the shapes are 0, 1, 2 in order
        if src == Src::Page {
            e.flag1 = true;
        }
        let name = if src == Src::Page { "PAGE" } else { "DICT" };
        refuse(
            dec(&e, e.strip()),
            S,
            &format!("mark {k} is {name} shape {n} of {n}"),
        );
        e.marks[k].index = n + 300;
        refuse(dec(&e, e.strip()), S, &format!("shape {}", n + 300));
    }
    // flag 0: a 4th mark of the page's table, which has 3 shapes
    let mut e = d.clone();
    e.flag1 = false;
    e.layout(&[
        spot(Src::Page, 0, 1, 5, true),
        spot(Src::Page, 1, 6, 5, false),
        spot(Src::Page, 2, 12, 6, false),
        spot(Src::Page, 2, 12, 12, false),
    ]);
    refuse(dec(&e, e.strip()), S, "mark 3 is PAGE shape 3 of 3");
}

#[test]
fn posi() {
    let d = good();
    let p0 = Posi::of(&d);
    assert_eq!((p0.n, p0.lines), (6, 2));
    let set = |f: fn(&mut Posi)| {
        let mut p = p0.clone();
        f(&mut p);
        with(&d, |s| s.bodies[4] = p.bytes())
    };
    refuse(set(|p| p.n += 1), S, "count is 7, not 6");
    refuse(set(|p| p.n -= 1), S, "count is 5, not 6");
    refuse(set(|p| p.n2 += 1), S, "second count is 7, not 6");
    refuse(set(|p| p.n2 = 0), S, "second count is 0");
    refuse(
        set(|p| p.lines += 1),
        S,
        "count of the line bits' ones is 2, not 3",
    );
    refuse(
        set(|p| p.lines -= 1),
        S,
        "count of the line bits' ones is 2, not 1",
    );
    refuse(
        set(|p| p.lines = 0),
        S,
        "count of the line bits' ones is 2, not 0",
    );
    refuse(set(|p| p.lines = 7), S, "count of the line bits' ones");
    refuse(
        set(|p| p.lines = u32::MAX),
        S,
        "count of the line bits' ones",
    );
    refuse(set(|p| p.spare = 1), S, "a bit after the 6");
    refuse(set(|p| p.spare = 2), S, "a bit after the 6");
    // The first line bit is 0 (the count of ones is right)
    refuse(
        set(|p| {
            p.bits[0] = false;
            p.bits[1] = true;
        }),
        S,
        "the first line bit is 0",
    );
    refuse(
        set(|p| {
            p.bits = vec![false; 6];
            p.lines = 0;
        }),
        S,
        "the first line bit is 0",
    );
    // L = N: every mark a line, with 5 steps; L = 1: no step at all (positive)
    // A stream of the wrong count: N - 1 or N + 1 gaps, L - 1 + 1 line x ..
    refuse(set(|p| p.streams[0] = stream(&[0; 5], 1)), P, "POSI: gaps");
    refuse(set(|p| p.streams[0] = stream(&[0; 7], 1)), P, "POSI: gaps");
    refuse(
        set(|p| p.streams[1] = stream(&[0; 5], 1)),
        P,
        "POSI: bottoms",
    );
    refuse(
        set(|p| p.streams[1] = stream(&[0; 7], 1)),
        P,
        "POSI: bottoms",
    );
    refuse(
        set(|p| p.streams[2] = stream(&[0; 2], 1)),
        P,
        "POSI: line x",
    );
    refuse(set(|p| p.streams[2] = stream(&[], 1)), P, "POSI: line x");
    refuse(
        set(|p| p.streams[3] = stream(&[0; 2], 1)),
        P,
        "POSI: line y",
    );
    refuse(set(|p| p.streams[3] = stream(&[], 1)), P, "POSI: line y");
    // bytes after the fourth stream, one and many
    refuse(
        set(|p| p.tail = vec![0]),
        P,
        "POSI: 1 bytes after the last stream",
    );
    refuse(set(|p| p.tail = vec![0; 40]), P, "40 bytes after");
    // a stream missing: the next is read as it, and the last runs out
    refuse(set(|p| p.streams[3].clear()), P, "POSI");
    refuse(set(|p| p.streams[0].clear()), P, "POSI");
    // B (planes) 17, past the cap of 16
    refuse(
        set(|p| p.streams[0] = enc::bpgr::with_bits(17, 6, &[0; 12])),
        P,
        "B is 17",
    );
    // every byte of every stream's header changed by one bit, and the byte equal to B
    for s in 0..4 {
        for at in 0..21 {
            for bit in [0x01u8, 0x80] {
                let mut p = p0.clone();
                p.streams[s][at] ^= bit;
                let r = with(&d, |x| x.bodies[4] = p.bytes());
                let e = r.expect_err(&format!("stream {s} byte {at}"));
                assert_eq!(e.code, P, "stream {s} byte {at}: {}", e.detail);
            }
        }
    }
    // L is read before L - 1 is formed: L = 0 with a first bit 1 does not underflow (above)
}

#[test]
fn a_mark_that_leaves_the_page() {
    let d = good();
    for k in [0usize, 3] {
        // marks 0 and 3 start the lines; the others follow them
        let (_, idx, left, bottom) = d.places()[k];
        let s = d.shape(d.marks[k].src, idx);
        let (w, h) = (s.w as i64, s.h as i64);
        let (pw, ph) = (d.w as i64, d.h as i64);
        let moves: [(&str, i64, i64); 4] = [
            ("left", -1 - left, 0),
            ("right", pw - w + 1 - left, 0),
            ("top", 0, -(bottom - h + 1) - 1),
            ("bottom", 0, ph - bottom),
        ];
        for (name, dx, dy) in moves {
            let mut e = d.clone();
            e.marks[k].gap += dx as i32;
            e.marks[k].bottom += dy as i32;
            // later marks of a line follow the moved one; keep the check on mark k
            let r = dec(&e, e.strip());
            let err = r.expect_err(name);
            assert_eq!(err.code, P, "{name}: {}", err.detail);
            assert!(
                err.detail.contains("leaves the page"),
                "{name}: {}",
                err.detail
            );
            assert!(
                err.detail.contains(&format!("mark {k},")),
                "{name}: {}",
                err.detail
            );
            // one less: the box is inside
            let mut e = d.clone();
            let step = |v: i64| {
                if v > 0 {
                    v - 1
                } else if v < 0 {
                    v + 1
                } else {
                    0
                }
            };
            e.marks[k].gap += step(dx) as i32;
            e.marks[k].bottom += step(dy) as i32;
            // the marks after it on the line keep their places (their gaps are from its end): the
            // whole page decodes, so one less is inside
            if let Some(next) = e.marks.get_mut(k + 1).filter(|m| m.line.is_none()) {
                next.gap -= step(dx) as i32;
            }
            let bm = dec(&e, e.strip()).unwrap_or_else(|r| panic!("{name}: {}", r.detail));
            assert_eq!(
                bm.black_count(),
                e.draw().px.iter().filter(|&&p| p == 1).count() as u64,
                "{name}"
            );
        }
    }
    // a gap or step of 65,535 either way: a refusal, not a wrap
    for v in [65_535i32, -65_535] {
        let mut e = good();
        e.marks[2].gap = v;
        assert_eq!(dec(&e, e.strip()).unwrap_err().code, P);
        let mut e = good();
        e.marks[2].bottom = v;
        assert_eq!(dec(&e, e.strip()).unwrap_err().code, P);
        let mut e = good();
        e.marks[3].line = Some((v, v));
        assert_eq!(dec(&e, e.strip()).unwrap_err().code, P);
    }
    // a header x and y past the page
    let mut e = good();
    e.x0 = 65_535;
    assert_eq!(dec(&e, e.strip()).unwrap_err().code, P);
    let mut e = good();
    e.y0 = 65_535;
    assert_eq!(dec(&e, e.strip()).unwrap_err().code, P);
}

/// A page `w` wide whose bytes hold more columns than it has (its row is padded to a byte): one
/// mark of 3 x 4 at column `left`, bottom row 5.
fn one_mark_on(w: usize, left: i64) -> Desc {
    let mut rng = Rng::new(5);
    let mut d = Desc::new(w, 16);
    d.page_shapes.push(shape(&mut rng, 3, 4));
    d.dict_shapes.push(shape(&mut rng, 2, 2));
    d.layout(&[spot(Src::Page, 0, left, 5, true)]);
    d
}

#[test]
fn a_mark_that_ends_in_the_pad_columns_is_refused() {
    // 20 columns are held in 24 and 9 in 16: a 3-wide mark at 18 ends at 21, in the pad; the last
    // place that is inside is 17, ending at the page's edge.
    for w in [20usize, 9, 17] {
        let w_ = w as i64;
        let d = one_mark_on(w, w_ - 3);
        let bm = dec(&d, d.strip()).unwrap();
        assert_eq!(
            bm.black_count(),
            d.draw().px.iter().filter(|&&p| p == 1).count() as u64
        );
        let e = one_mark_on(w, w_ - 2);
        refuse(
            dec(&e, e.strip()),
            P,
            &format!(
                "mark 0, 3 x 4, at column {}, last row 5, leaves the page of {w} x 16",
                w_ - 2
            ),
        );
    }
}

#[test]
fn resi_and_page() {
    let d = good();
    let resi_of = |w: usize, h: usize| atlas::bytes(&Img::new(w, h));
    refuse(
        with(&d, |p| p.bodies[2] = resi_of(25, 16)),
        S,
        "RESI is 25 x 16, the page 24 x 16",
    );
    refuse(
        with(&d, |p| p.bodies[2] = resi_of(24, 15)),
        S,
        "RESI is 24 x 15, the page 24 x 16",
    );
    refuse(
        with(&d, |p| p.bodies[2] = resi_of(16, 24)),
        S,
        "RESI is 16 x 24",
    );
    refuse(
        with(&d, |p| p.bodies[2][2..6].copy_from_slice(b"BLCT")),
        S,
        "token",
    );
    refuse(
        with(&d, |p| p.bodies[2][2..6].copy_from_slice(b"XLCR")),
        S,
        "token is 58 4c 43 52, not BLCR or BLCT",
    );
    refuse(
        with(&d, |p| p.bodies[2][0] = 0x95),
        S,
        "image starts 95 00, not 96 00",
    );
    refuse(
        with(&d, |p| p.bodies[2][1] = 1),
        S,
        "image starts 96 01, not 96 00",
    );
    refuse(
        with(&d, |p| p.bodies[2].truncate(10)),
        S,
        "image is 10 bytes, the size is bytes 8 to 11",
    );
    // the bands: one byte over, one byte short, a pad bit set
    refuse(
        with(&d, |p| p.bodies[2].push(0)),
        C,
        "1 bytes after the last band",
    );
    refuse(
        with(&d, |p| {
            let _ = p.bodies[2].pop();
        }),
        C,
        "band 0: data ran out in a run word",
    );
    refuse(
        with(&d, |p| p.bodies[2].truncate(16)),
        C,
        "0 bytes for 1 bands, one byte a band at least",
    );
    // a PAGE: its first byte, the atlas inside
    refuse(
        with(&d, |p| p.bodies[3][0] = 0),
        S,
        "first byte is 0, not 1",
    );
    refuse(
        with(&d, |p| p.bodies[3][0] = 2),
        S,
        "first byte is 2, not 1",
    );
    refuse(with(&d, |p| p.bodies[3].clear()), S, "first byte");
    refuse(
        with(&d, |p| p.bodies[3][3..7].copy_from_slice(b"BLCT")),
        S,
        "token",
    );
    refuse(
        with(&d, |p| p.bodies[3][3..7].copy_from_slice(b"BLCX")),
        S,
        "token is 42 4c 43 58, not BLCR or BLCT",
    );
    refuse(
        with(&d, |p| p.bodies[3].push(0)),
        C,
        "1 bytes after the last band",
    );
    refuse(
        with(&d, |p| {
            let _ = p.bodies[3].pop();
        }),
        C,
        "band 0: data ran out in a run word",
    );
}

/// Atlases that break a rule of §12, as `PAGE` and as `DICT`: the same code from both.
#[test]
fn broken_atlases() {
    let d = good();
    let one_img = atlas::build(&d.dict_shapes[..1], 0);
    let (w, h) = (one_img.w, one_img.h);
    let one = |a: usize| format!("an atlas of {a} columns");
    let after = |n: usize| {
        format!(
            "{n} columns after the last marker (column {}), an atlas of {}",
            w - 1,
            w + n
        )
    };
    // (name, the image, the refusal's detail)
    let cases: Vec<(&str, Img, String)> = vec![
        (
            "height 1",
            Img::from_fn(4, 1, |x, _| x == 3),
            "atlas 4 x 1, the height is under 2".into(),
        ),
        // one blank column after the last marker, then three that are black in the top row
        (
            "a blank column after the last marker",
            Img::from_fn(w + 1, h, |x, y| x < w && one_img.get(x, y) == 1),
            after(1),
        ),
        (
            "black columns after the last marker",
            Img::from_fn(w + 3, h, |x, y| {
                (x < w && one_img.get(x, y) == 1) || (x >= w && y == 0)
            }),
            after(3),
        ),
        // two markers side by side: a shape of no columns
        (
            "no columns",
            Img::from_fn(3, 2, |x, y| (y == 0 && x == 0) || (y == 1 && x >= 1)),
            "a shape of no columns: markers at columns 1 and 2".into(),
        ),
        (
            "no black row",
            Img::from_fn(2, 2, |x, y| y == 1 && x == 1),
            "shape 0, columns 0 to 0, has no black pixel above the marker row".into(),
        ),
        (
            "marker column black",
            Img::from_fn(w, h, |x, y| {
                one_img.get(x, y) == 1 || (x == w - 1 && y == 0)
            }),
            format!(
                "the marker column {} is black at row 0, above the last row",
                w - 1
            ),
        ),
        (
            "no marker",
            Img::from_fn(w, h, |x, y| one_img.get(x, y) == 1 && x < w - 1),
            format!("no marker in the last row of {}", one(w)),
        ),
        (
            "blank",
            Img::new(5, 4),
            format!("no marker in the last row of {}", one(5)),
        ),
    ];
    for (name, img, detail) in &cases {
        let bytes = atlas::bytes(img);
        let r = with(&d, |p| {
            p.bodies[3] = [&[1u8][..], &bytes].concat();
        });
        refuse(r, S, detail);
        let mut ds = DictSpec::of(&d.id, &d.dict_shapes);
        ds.atlas = bytes.clone();
        let e = dec_dict(&d, &ds.bytes()).expect_err(name);
        assert_eq!(e.code, S, "DICT {name}: {}", e.detail);
        assert!(e.detail.contains(detail), "DICT {name}: {}", e.detail);
    }
    // a header of 0 columns or 0 rows: the coder's, from both
    for (name, wh) in [("width 0", (0u32, 5u32)), ("height 0", (5, 0))] {
        let mut bytes = atlas::bytes(&one_img);
        bytes[8..12].copy_from_slice(&wh.1.to_le_bytes());
        bytes[12..16].copy_from_slice(&wh.0.to_le_bytes());
        let r = with(&d, |p| p.bodies[3] = [&[1u8][..], &bytes].concat());
        refuse(r, C, "a side is 0");
        let mut ds = DictSpec::of(&d.id, &d.dict_shapes);
        ds.atlas = bytes;
        let e = dec_dict(&d, &ds.bytes()).expect_err(name);
        assert_eq!(e.code, C, "DICT {name}: {}", e.detail);
        assert!(
            e.detail.contains("a side is 0"),
            "DICT {name}: {}",
            e.detail
        );
    }
    // the caps by the header alone: nothing is allocated or decoded
    let header = |w: u32, h: u32| {
        let mut v = vec![0x96, 0, b'B', b'L', b'C', b'R', 0, 0];
        v.extend(h.to_le_bytes());
        v.extend(w.to_le_bytes());
        v
    };
    for (w, h, detail) in [
        (4_194_305u32, 2u32, "atlas 4194305 x 2"),
        (3, 20_001, "atlas 3 x 20001"),
        (6_001, 20_000, "atlas pixels 120020000"),
        (u32::MAX, u32::MAX, "atlas 4294967295 x 4294967295"),
    ] {
        let hdr = header(w, h);
        refuse(
            with(&d, |p| p.bodies[3] = [&[1u8][..], &hdr].concat()),
            T,
            detail,
        );
        let mut ds = DictSpec::of(&d.id, &d.dict_shapes);
        ds.atlas = hdr.clone();
        refuse(dec_dict(&d, &ds.bytes()), T, detail);
    }
    // one past the shapes an index can name: 65,792 (an image of 1 x 1 shapes)
    let many = |n: usize| {
        Img::from_fn(2 * n, 2, |x, y| {
            y == 1 && x % 2 == 1 || (y == 0 && x % 2 == 0)
        })
    };
    refuse(
        with(&d, |p| {
            p.bodies[3] = [&[1u8][..], &atlas::bytes(&many(65_792))].concat()
        }),
        T,
        "65791",
    );
    with(&d, |p| {
        p.bodies[3] = [&[1u8][..], &atlas::bytes(&many(65_791))].concat()
    })
    .unwrap();
}

#[test]
fn dict() {
    let d = good();
    let page = (d.strip(), d.w as u32, d.h as u32);
    let ole = d.ole2();
    let tag = |e: Option<Entry>| file_tag(std::slice::from_ref(&page), e).run().remove(0);
    refuse(tag(None), D, "tag 37680 is missing");
    // unreadable: another type, a count that does not fit, past the 7 MiB cap
    refuse(tag(Some(Entry::bytes(37680, 1, &ole))), D, "tag 37680");
    refuse(tag(Some(Entry::bytes(37680, 3, &ole))), D, "tag 37680");
    refuse(
        tag(Some(Entry::raw(37680, 7, 1 << 30, [0; 4]))),
        D,
        "tag 37680",
    );
    refuse(
        tag(Some(Entry::bytes(
            37680,
            7,
            &vec![0u8; 7 * 1024 * 1024 + 1],
        ))),
        D,
        "tag 37680",
    );
    // not an OLE2 file: nothing, junk, a header and no more, a cut file
    refuse(tag(Some(Entry::bytes(37680, 7, &[]))), D, "tag 37680");
    refuse(
        tag(Some(Entry::bytes(37680, 7, &[0x55; 700]))),
        D,
        "tag 37680",
    );
    refuse(
        tag(Some(Entry::bytes(37680, 7, &ole[..512]))),
        D,
        "tag 37680",
    );
    refuse(
        tag(Some(Entry::bytes(37680, 7, &ole[..ole.len() - 1]))),
        D,
        "tag 37680",
    );
    // an OLE2 file with no DICT stream, with one that starts like it but one byte off, with two
    let dict = d.dict();
    let stream_in = |streams: &[(&str, Vec<u8>)]| {
        let f = common::build_cfb(streams).bytes;
        tag(Some(Entry::bytes(37680, 7, &f)))
    };
    refuse(
        stream_in(&[("prop2", vec![1; 100])]),
        D,
        "tag 37680: ole2 Missing: DICT streams = 0",
    );
    refuse(
        stream_in(&[]),
        D,
        "tag 37680: ole2 Missing: DICT streams = 0",
    );
    let mut off = dict.clone();
    off[5] = b'U';
    refuse(
        stream_in(&[("prop2", off)]),
        D,
        "tag 37680: ole2 Missing: DICT streams = 0",
    );
    refuse(
        stream_in(&[("prop2", dict.clone()), ("prop3", dict.clone())]),
        D,
        "tag 37680: ole2 Ambiguous: DICT streams = 2",
    );
    // a DICT under another stream's name is found by content
    stream_in(&[("other", vec![1; 3]), ("zz", dict.clone())]).unwrap();
    // the empty form of 35 bytes (an id of zeros), and the short sizes: 36 + 16 is the least
    for n in [0usize, 6, 35, 36, 51] {
        let mut s = common::DICT_HEAD.to_vec();
        s.resize(n.max(6), 0);
        let r = dec_dict(&d, &s[..n.max(6)]);
        refuse(r, S, &format!("DICT is {} bytes", n.max(6)));
    }
    // 35 bytes whose id is the page's: still refused, by its size
    let mut s = dict[..35].to_vec();
    s[8..24].copy_from_slice(&d.id);
    refuse(dec_dict(&d, &s), S, "DICT is 35 bytes");
    // length, constants, id, atlas
    refuse(
        with_dict(&d, |s| s.length = Some(dict.len() as u32 - 31)),
        S,
        "DICT: length",
    );
    refuse(
        with_dict(&d, |s| s.length = Some(dict.len() as u32 - 33)),
        S,
        "DICT: length",
    );
    refuse(with_dict(&d, |s| s.length = Some(0)), S, "DICT: length");
    refuse(
        with_dict(&d, |s| s.length = Some(u32::MAX)),
        S,
        "DICT: length",
    );
    refuse(with_dict(&d, |s| s.w24 = 31), S, "word at 24 is 31, not 32");
    refuse(with_dict(&d, |s| s.w24 = 33), S, "word at 24 is 33");
    refuse(with_dict(&d, |s| s.w34 = 0), S, "byte 34 is 0, not 1");
    refuse(with_dict(&d, |s| s.w34 = 2), S, "byte 34 is 2");
    refuse(with_dict(&d, |s| s.w34 = 0x101), S, "byte 35 is 1, not 0");
    refuse(
        with_dict(&d, |s| s.id[0] ^= 1),
        S,
        "document id is not DICT's",
    );
    refuse(
        with_dict(&d, |s| s.id[15] ^= 0x80),
        S,
        "document id is not DICT's",
    );
    refuse(
        with_dict(&d, |s| s.atlas[2..6].copy_from_slice(b"BLCT")),
        S,
        "token",
    );
    refuse(
        with_dict(&d, |s| s.atlas.truncate(10)),
        S,
        "DICT is 46 bytes, at least 52 where a page is BLCT",
    );
    refuse(
        with_dict(&d, |s| s.tail = vec![0]),
        C,
        "1 bytes after the last band",
    );
    refuse(
        with_dict(&d, |s| {
            let _ = s.atlas.pop();
        }),
        C,
        "band 0: data ran out in a run word",
    );
    // the page's id changed instead
    refuse(with(&d, |p| p.id[7] ^= 1), S, "document id is not DICT's");
    // the id of a failed page is not in the detail
    let r = with(&d, |p| p.id = *b"SECRET-ID-123456");
    // the whole detail, so that no spelling of the id (text, hex) is in it
    assert_eq!(r.unwrap_err().detail, "BLCT: document id is not DICT's");
}

#[test]
fn a_refused_dict_is_kept_for_the_later_pages() {
    let d = good();
    let strip = d.strip();
    let plain = Img::random(&mut Rng::new(4), 30, 20, 1, 3);
    let blcr = enc::blc::strip(&plain, &enc::blc::natural(&plain));
    let pages = [
        (strip.clone(), 24, 16),
        (blcr, 30, 20),
        (strip.clone(), 24, 16),
        (strip.clone(), 24, 16),
    ];
    // the DICT's atlas is broken: every BLCT page gets the same refusal, a BLCR page decodes
    for (name, o, code, detail) in [
        ("no tag", None, D, "tag 37680 is missing"),
        (
            "35 bytes",
            Some(ole2(&d.dict()[..35])),
            S,
            "DICT is 35 bytes",
        ),
    ] {
        let out = file(&pages, o.as_deref()).run();
        for i in [0, 2, 3] {
            let e = out[i].as_ref().expect_err(name);
            assert_eq!(
                (e.code, e.detail.contains(detail)),
                (code, true),
                "{name} {i}: {}",
                e.detail
            );
        }
        assert!(out[1].is_ok());
    }
    // a page with no 0 mark does not read it: any id, then the refusal of the first page that does
    let mut ones = good();
    ones.layout(&[spot(Src::Page, 0, 1, 5, true)]);
    let mut p = ones.parts();
    p.id[0] ^= 1;
    let pages = [
        (p.strip(), 24, 16),
        (strip.clone(), 24, 16),
        (p.strip(), 24, 16),
    ];
    let out = file(&pages, None).run();
    assert!(out[0].is_ok() && out[2].is_ok());
    assert_eq!(out[1].as_ref().unwrap_err().code, D);
    // a page refused before the DICT is read leaves it to the next: the good DICT then serves
    let mut bad = d.parts();
    bad.word40 = 1;
    let pages = [(bad.strip(), 24, 16), (strip.clone(), 24, 16)];
    let out = file(&pages, Some(&d.ole2())).run();
    assert_eq!(out[0].as_ref().unwrap_err().code, S);
    assert!(out[1].is_ok());
    // a good first page, then the DICT being used for a page of another id
    let mut other = d.parts();
    other.id[0] ^= 1;
    let out = file(
        &[(strip.clone(), 24, 16), (other.strip(), 24, 16)],
        Some(&d.ole2()),
    )
    .run();
    assert!(out[0].is_ok());
    assert_eq!(out[1].as_ref().unwrap_err().code, S);
}

/// `BPGR`'s own faults (spec §12's list), through a page: a fault of a stream of `POSI` is
/// `blct-positions` and the detail says which stream. The rest of the list is in
/// `src/raster/bpgr/tests.rs`, and the coder's faults in `tests/blc.rs`.
#[test]
fn faults_of_a_stream_of_posi_are_positions() {
    // 3 marks of the page's own on one line: 3 gaps, 3 bottoms, no line steps
    let mut d = good();
    d.layout(&[
        spot(Src::Page, 0, 1, 5, true),
        spot(Src::Page, 1, 6, 5, false),
        spot(Src::Page, 2, 12, 5, false),
    ]);
    let stream_of = |i: usize, s: Vec<u8>| {
        let mut p = Posi::of(&d);
        p.streams[i] = s;
        with(&d, |parts| parts.bodies[4] = p.bytes())
    };
    // a pad bit set (1 plane, 3 values: `0` and 7 pad bits)
    refuse(
        stream_of(0, with_bits(1, 3, &[0x01])),
        P,
        "POSI: gaps: plane 0: pad bits 0000001, not 0",
    );
    // the same in the second stream, with the next streams after it
    refuse(
        stream_of(1, with_bits(1, 3, &[0x01])),
        P,
        "POSI: bottoms: plane 0: pad bits 0000001, not 0",
    );
    // a run that points past the last zero value: 2 values, `1` 0 and r = 3
    let mut two = good();
    two.layout(&[
        spot(Src::Page, 0, 1, 5, true),
        spot(Src::Page, 1, 6, 5, false),
    ]);
    let mut p = Posi::of(&two);
    p.streams[0] = with_bits(1, 2, &[0b1011_0000]);
    refuse(
        with(&two, |parts| parts.bodies[4] = p.bytes()),
        P,
        "POSI: gaps: plane 0: a run of 3 zeros points past the last zero value (0 of 2 dealt with)",
    );
    // bits that run out: the last stream of the section has no bits (two lines, one step)
    let g = good();
    let mut p = Posi::of(&g);
    p.streams[3] = with_bits(1, 1, &[]);
    refuse(
        with(&g, |parts| parts.bodies[4] = p.bytes()),
        P,
        "POSI: line y: plane 0: data ran out in a run word",
    );
}

#[test]
fn a_block_of_no_marks_holds_no_bytes() {
    // one PAGE mark and no DICT mark: block 1 names 0 marks, so it may inflate to 0 bytes, not 1
    let mut d = good();
    d.layout(&[spot(Src::Page, 0, 1, 5, true)]);
    let put = |blk: Vec<u8>| {
        let mut p = Ptrs::of(&d);
        p.blocks[0] = blk;
        with(&d, |s| s.bodies[1] = p.bytes())
    };
    put(zblock(&[])).unwrap();
    refuse(
        put(zblock(&[0])),
        T,
        "PTRS: block 1 of 0 marks is 1 bytes inflated, at most 0",
    );
}

/// A small page: its strip is a few hundred bytes.
fn small() -> Desc {
    let mut rng = Rng::new(5);
    let mut d = Desc::new(10, 7);
    d.page_shapes.push(shape(&mut rng, 2, 3));
    d.dict_shapes.push(shape(&mut rng, 3, 2));
    d.layout(&[
        spot(Src::Page, 0, 1, 3, true),
        spot(Src::Dict, 0, 5, 3, false),
        spot(Src::Dict, 0, 2, 6, true),
    ]);
    d
}

/// What one hostile strip or `DICT` gives: a refusal's code, or a page of the right size.
fn survive(d: &Desc, strip: Vec<u8>, ole: &[u8]) -> Result<Bitmap, Code> {
    let f = file(&[(strip, d.w as u32, d.h as u32)], Some(ole));
    let doc = f.doc();
    let mut dec = Decoder::new(&doc);
    match dec.decode_blc(&doc.pages[0]) {
        Ok(bm) => {
            assert_eq!((bm.width(), bm.height()), (10, 7));
            Ok(bm)
        }
        Err(e) => {
            assert!(
                [H, C, S, D, P, T].contains(&e.code),
                "unexpected code {:?}",
                e.code
            );
            Err(e.code)
        }
    }
}

/// The four changes made to each byte.
fn changed(v: &[u8], at: usize, how: u8) -> Vec<u8> {
    let mut s = v.to_vec();
    match how {
        0 => s[at] ^= 0xFF,
        1 => s[at] ^= 0x01,
        2 => s[at] = s[at].wrapping_add(1),
        _ => s[at] = 0,
    }
    s
}

#[test]
fn a_strip_cut_at_every_byte_and_changed_at_every_byte() {
    let d = small();
    let (strip, ole) = (d.strip(), d.ole2());
    assert!(strip.len() < 700, "{}", strip.len());
    let whole = survive(&d, strip.clone(), &ole).expect("the page is good");
    // The strip's 24 bytes and the image's 16 are what says it is a page of this kind; a cut inside
    // them is the header's. A BLCT image cut after them has sections that do not agree.
    for n in 0..strip.len() {
        let code = survive(&d, strip[..n].to_vec(), &ole).expect_err("a cut strip");
        assert_eq!(code, if n < 40 { H } else { S }, "cut at {n}");
    }
    let (mut refused, mut pages, mut same) = (0, 0, 0);
    for at in 0..strip.len() {
        for how in 0..4u8 {
            match survive(&d, changed(&strip, at, how), &ole) {
                Err(_) => refused += 1,
                Ok(bm) => {
                    pages += 1;
                    same += usize::from(bm == whole);
                }
            }
        }
    }
    // Most changes are refused; of the pages that are not, most are the same page (a byte no rule
    // reads) and the others differ.
    assert!(refused > 3 * pages, "{refused} refused, {pages} pages");
    assert!(pages > same, "{pages} pages, {same} the same");
    assert_eq!(refused + pages, 4 * strip.len());
}

#[test]
fn the_dict_stream_cut_and_changed_at_every_byte() {
    let d = small();
    let (strip, dict) = (d.strip(), d.dict());
    assert!(dict.len() < 400, "{}", dict.len());
    // a stream that is not a whole DICT is not read as one: no DICT in the file, or one too short
    for n in 0..dict.len() {
        let code = survive(&d, strip.clone(), &ole2(&dict[..n])).expect_err("a cut DICT");
        assert!([D, S, C, T].contains(&code), "cut at {n}: {code:?}");
    }
    let (mut refused, mut pages) = (0, 0);
    for at in 0..dict.len() {
        for how in 0..4u8 {
            match survive(&d, strip.clone(), &ole2(&changed(&dict, at, how))) {
                Err(_) => refused += 1,
                Ok(_) => pages += 1,
            }
        }
    }
    assert!(refused > pages, "{refused} refused, {pages} pages");
    assert_eq!(refused + pages, 4 * dict.len());
}

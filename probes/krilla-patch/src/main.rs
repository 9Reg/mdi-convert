// Throwaway probe of vendor/krilla (spec 0001 §9): what the patch writes, checked by programs outside krilla.
//   krilla-patch make DIR   writes DIR/pdf/*.pdf (all must pass veraPDF) and DIR/wrong/*.pdf (all must fail it)
//   krilla-patch check DIR  reads every PDF back with poppler and compares with what was put in
//   krilla-patch memory LABEL [PAGES MB]  what the allocator is asked for by pages of incompressible images
// Made-up data only.
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use krilla::color::rgb;
use krilla::configure::{Archival, ConfigurationBuilder, Validator};
use krilla::geom::{PathBuilder, Rect, Size, Transform};
use krilla::image::{EncodedFormat, Image, Stencil};
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Pattern};
use krilla::surface::Surface;
use krilla::{Document, SerializeSettings};
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;

mod memory;

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x100000001b3))
}

fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut r = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    (0..n)
        .map(|_| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r >> 24) as u8
        })
        .collect()
}

fn zlib(raw: &[u8], level: u32) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::new(level));
    e.write_all(raw).unwrap();
    e.finish().unwrap()
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i32::from(a), i32::from(b), i32::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// PNG's five row filters, 0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth; `f(row)` the filter of a row.
fn filtered(raw: &[u8], stride: usize, bpp: usize, f: impl Fn(usize) -> u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + raw.len() / stride);
    for r in 0..raw.len() / stride {
        let ft = f(r);
        out.push(ft);
        for i in 0..stride {
            let at = |dr: usize, di: usize| if r >= dr && i >= di { raw[(r - dr) * stride + i - di] } else { 0 };
            let (a, b, c) = (at(0, bpp), at(1, 0), at(1, bpp));
            let pred = match ft {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                _ => paeth(a, b, c),
            };
            out.push(raw[r * stride + i].wrapping_sub(pred));
        }
    }
    out
}

/// What an image must give back, its samples row after row, a row padded to a whole byte.
#[derive(Clone)]
struct Samples {
    raw: Vec<u8>,
    w: u32,
    h: u32,
    ch: usize,
    bits: usize,
}

impl Samples {
    fn stride(&self) -> usize {
        (self.w as usize * self.ch * self.bits).div_ceil(8)
    }
}

fn pixels(seed: u64, w: u32, h: u32, ch: usize) -> Samples {
    let n = noise(seed, w as usize * h as usize * ch);
    let raw = n
        .iter()
        .enumerate()
        .map(|(i, v)| ((i / ch % w as usize) as u8).wrapping_mul(9) ^ (v & 0x1f))
        .collect();
    Samples { raw, w, h, ch, bits: 8 }
}

fn bits(seed: u64, w: u32, h: u32) -> Samples {
    let stride = (w as usize).div_ceil(8);
    let mut raw = noise(seed, stride * h as usize);
    for row in raw.chunks_mut(stride) {
        if w % 8 != 0 {
            let last = row.len() - 1;
            row[last] &= 0xffu8 << (8 - w % 8); // the padding bits are 0
        }
    }
    Samples { raw, w, h, ch: 1, bits: 1 }
}

fn encoded(s: &Samples, f: impl Fn(usize) -> u8) -> Image {
    let (format, data) = match (s.ch, s.bits) {
        (3, 8) => (EncodedFormat::Rgb8, filtered(&s.raw, s.stride(), 3, f)),
        (1, 8) => (EncodedFormat::Luma8, filtered(&s.raw, s.stride(), 1, f)),
        _ => (EncodedFormat::Luma1, s.raw.clone()),
    };
    let len = data.len() as u64;
    Image::from_encoded(zlib(&data, 6).into(), s.w, s.h, format, len).unwrap()
}

fn noon() -> DateTime {
    DateTime::new(2026).month(11).day(24).hour(12)
}

fn settings(valid: bool) -> SerializeSettings {
    let mut s = SerializeSettings::default();
    if valid {
        s.configuration = ConfigurationBuilder::new().set_validator(Validator::A(Archival::A2_U)).finish().unwrap();
    }
    s
}

fn pdf(valid: bool, meta: Metadata, size: (f32, f32), pages: usize, draw: impl Fn(usize, &mut Surface)) -> Vec<u8> {
    let mut d = Document::new_with(settings(valid));
    d.set_metadata(meta);
    for i in 0..pages {
        let mut p = d.start_page_with(PageSettings::from_wh(size.0, size.1).unwrap());
        let mut s = p.surface();
        draw(i, &mut s);
        s.finish();
        p.finish();
    }
    d.finish().expect("krilla finished")
}

fn titled() -> Metadata {
    Metadata::new().title("made up".into()).creation_date(noon())
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> krilla::geom::Path {
    let mut b = PathBuilder::new();
    b.push_rect(Rect::from_xywh(x, y, w, h).unwrap());
    b.finish().unwrap()
}

fn color(r: u8, g: u8, b: u8) -> rgb::Color {
    rgb::Color::new(r, g, b)
}

enum Check {
    /// The images in the order of the pages, the number of image objects in the PDF.
    Images(Vec<Samples>, usize),
    /// A stencil of these bits, painted by `Paint`.
    Stencil(Samples, Paint),
    Dates,
}

#[derive(Clone, Copy)]
enum Paint {
    Solid([u8; 3]),
    Half([u8; 3]),
    /// Left half of an 8 pt cell, right half.
    Cell([u8; 3], [u8; 3]),
}

const RED: [u8; 3] = [200, 30, 60];
const GREEN: [u8; 3] = [0, 160, 0];
const BLUE: [u8; 3] = [0, 0, 200];
/// A stencil pixel is this many points.
const BLOCK: f32 = 4.0;

struct Case {
    name: String,
    pdf: Vec<u8>,
    check: Check,
}

fn image_cases() -> Vec<Case> {
    let mut out = vec![];
    let mut seed = 1;
    let mut push = |name: String, s: Samples, f: &dyn Fn(usize) -> u8| {
        seed += 1;
        let image = encoded(&s, f);
        let size = (s.w as f32 * BLOCK, s.h as f32 * BLOCK);
        let bytes = pdf(true, titled(), size, 1, |_, surf| surf.draw_image(image.clone(), Size::from_wh(size.0, size.1).unwrap()));
        out.push(Case { name, pdf: bytes, check: Check::Images(vec![s], 1) });
    };
    for (name, ch) in [("rgb8", 3), ("luma8", 1)] {
        for f in 0..5u8 {
            push(format!("{name}_filter{f}"), pixels(10 + u64::from(f), 13, 11, ch), &move |_| f);
        }
        push(format!("{name}_mixed"), pixels(20, 13, 11, ch), &|r| (r % 5) as u8);
    }
    for w in [1, 7, 8, 9, 100] {
        push(format!("luma1_w{w}"), bits(30 + u64::from(w), w, 6), &|_| 0);
    }
    // The same Image on two pages: one object.
    let s = pixels(40, 13, 11, 1);
    let image = encoded(&s, |r| (r % 5) as u8);
    let size = (52.0, 44.0);
    let bytes = pdf(true, titled(), size, 2, |_, surf| surf.draw_image(image.clone(), Size::from_wh(size.0, size.1).unwrap()));
    out.push(Case { name: "shared".into(), pdf: bytes, check: Check::Images(vec![s.clone(), s], 1) });
    // About a page at 300 dpi.
    let s = pixels(50, 2500, 3300, 3);
    let image = encoded(&s, |r| (r % 5) as u8);
    let size = (600.0, 792.0);
    let bytes = pdf(true, titled(), size, 1, |_, surf| surf.draw_image(image.clone(), Size::from_wh(size.0, size.1).unwrap()));
    out.push(Case { name: "large".into(), pdf: bytes, check: Check::Images(vec![s], 1) });
    out
}

fn stencil_cases() -> Vec<Case> {
    let mut out = vec![];
    for (name, paint) in [
        ("stencil_solid", Paint::Solid(RED)),
        ("stencil_pattern", Paint::Cell(GREEN, BLUE)),
        ("stencil_opacity", Paint::Half(RED)),
    ] {
        let s = bits(60, 9, 5);
        let len = s.raw.len() as u64;
        let stencil = Stencil::from_encoded(zlib(&s.raw, 6).into(), s.w, s.h, len).unwrap();
        let size = (s.w as f32 * BLOCK, s.h as f32 * BLOCK);
        let bytes = pdf(true, titled(), size, 1, |_, surf| {
            let fill = |paint: krilla::paint::Paint, opacity: f32| {
                Some(Fill { paint, opacity: NormalizedF32::new(opacity).unwrap(), ..Default::default() })
            };
            match paint {
                Paint::Solid(c) => surf.set_fill(fill(color(c[0], c[1], c[2]).into(), 1.0)),
                Paint::Half(c) => surf.set_fill(fill(color(c[0], c[1], c[2]).into(), 0.5)),
                Paint::Cell(a, b) => {
                    let mut sb = surf.stream_builder();
                    let mut inner = sb.surface();
                    inner.set_fill(fill(color(a[0], a[1], a[2]).into(), 1.0));
                    inner.draw_path(&rect(0.0, 0.0, 4.0, 8.0));
                    inner.set_fill(fill(color(b[0], b[1], b[2]).into(), 1.0));
                    inner.draw_path(&rect(4.0, 0.0, 4.0, 8.0));
                    inner.finish();
                    let cell = Pattern { stream: sb.finish(), transform: Transform::identity(), width: 8.0, height: 8.0 };
                    surf.set_fill(fill(cell.into(), 1.0));
                }
            }
            surf.draw_stencil(stencil.clone(), Size::from_wh(size.0, size.1).unwrap());
        });
        out.push(Case { name: name.into(), pdf: bytes, check: Check::Stencil(s, paint) });
    }
    out
}

fn dated(meta: Metadata) -> Vec<u8> {
    pdf(true, meta, (50.0, 50.0), 1, |_, _| {})
}

fn zoned() -> DateTime {
    noon().day(25).utc_offset_hour(-3).utc_offset_minute(30)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn make(dir: &Path) {
    std::fs::create_dir_all(dir.join("pdf")).unwrap();
    std::fs::create_dir_all(dir.join("wrong")).unwrap();
    let mut cases = image_cases();
    cases.extend(stencil_cases());
    cases.push(Case {
        name: "dates".into(),
        pdf: dated(Metadata::new().title("made up".into()).creation_date(noon().without_utc_offset()).modification_date(zoned())),
        check: Check::Dates,
    });
    for c in &cases {
        std::fs::write(dir.join("pdf").join(format!("{}.pdf", c.name)), &c.pdf).unwrap();
    }
    // Wrong on purpose. (1) krilla's validator off.
    let s = pixels(70, 13, 11, 1);
    let image = encoded(&s, |_| 0);
    let size = (52.0, 44.0);
    let bytes = pdf(false, titled(), size, 1, |_, surf| surf.draw_image(image.clone(), Size::from_wh(size.0, size.1).unwrap()));
    std::fs::write(dir.join("wrong/validator_off.pdf"), bytes).unwrap();
    // (2) XMP says part 3 of PDF/A, a byte of the same length.
    let mut bytes = std::fs::read(dir.join("pdf/dates.pdf")).unwrap();
    let at = find(&bytes, b"<pdfaid:part>2").expect("the part in XMP");
    bytes[at + 13] = b'3';
    std::fs::write(dir.join("wrong/xmp_part_3.pdf"), bytes).unwrap();
    // Not wrong for veraPDF, written down as such: Info's created date one second off from XMP's.
    std::fs::create_dir_all(dir.join("differs")).unwrap();
    let mut bytes = std::fs::read(dir.join("pdf/dates.pdf")).unwrap();
    let at = find(&bytes, b"(D:20261124120000)").expect("a zoneless created date in Info");
    bytes[at + 16] = b'1';
    std::fs::write(dir.join("differs/info_not_xmp.pdf"), bytes).unwrap();
}

struct Png {
    w: u32,
    h: u32,
    depth: u8,
    ch: usize,
    rows: Vec<u8>,
}

fn read_png(b: &[u8]) -> Result<Png, String> {
    if b.len() < 8 || b[..8] != [137, 80, 78, 71, 13, 10, 26, 10] {
        return Err("not a PNG".into());
    }
    let (mut pos, mut idat, mut head) = (8, vec![], None);
    while pos + 8 <= b.len() {
        let len = u32::from_be_bytes(b[pos..pos + 4].try_into().unwrap()) as usize;
        let data = &b[pos + 8..pos + 8 + len];
        match &b[pos + 4..pos + 8] {
            b"IHDR" => head = Some((u32::from_be_bytes(data[0..4].try_into().unwrap()), u32::from_be_bytes(data[4..8].try_into().unwrap()), data[8], data[9], data[12])),
            b"IDAT" => idat.extend_from_slice(data),
            _ => {}
        }
        pos += 12 + len;
    }
    let (w, h, depth, ct, interlace) = head.ok_or("no IHDR")?;
    let ch = match ct {
        0 => 1,
        2 => 3,
        _ => return Err(format!("PNG colour type {ct}")),
    };
    if interlace != 0 {
        return Err("interlaced".into());
    }
    let mut inflated = vec![];
    ZlibDecoder::new(&idat[..]).read_to_end(&mut inflated).map_err(|e| e.to_string())?;
    let stride = (w as usize * ch * depth as usize).div_ceil(8);
    let bpp = (ch * depth as usize / 8).max(1);
    if inflated.len() != (stride + 1) * h as usize {
        return Err("PNG data of the wrong length".into());
    }
    let mut rows = vec![0u8; stride * h as usize];
    for r in 0..h as usize {
        let ft = inflated[r * (stride + 1)];
        for i in 0..stride {
            let x = inflated[r * (stride + 1) + 1 + i];
            let at = |dr: usize, di: usize| if r >= dr && i >= di { rows[(r - dr) * stride + i - di] } else { 0 };
            let (a, b, c) = (at(0, bpp), at(1, 0), at(1, bpp));
            let pred = match ft {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => return Err("bad PNG filter".into()),
            };
            rows[r * stride + i] = x.wrapping_add(pred);
        }
    }
    Ok(Png { w, h, depth, ch, rows })
}

/// None if the PNG holds exactly the samples, else why not. A 1-bit row is compared by its pixels.
fn same(png: &Png, s: &Samples) -> Option<String> {
    // pdfimages writes a grey image with an ICC profile as RGB: each grey sample three times.
    if (s.ch, s.bits, png.ch, png.depth) == (1, 8, 3, 8) && (png.w, png.h) == (s.w, s.h) {
        let grey = Png { w: png.w, h: png.h, depth: 8, ch: 1, rows: png.rows.iter().step_by(3).copied().collect() };
        let triples = png.rows.chunks(3).all(|t| t[0] == t[1] && t[1] == t[2]);
        return same(&grey, s).or((!triples).then(|| "R, G and B differ".to_string()));
    }
    if (png.w, png.h, png.ch, usize::from(png.depth)) != (s.w, s.h, s.ch, s.bits) {
        return Some(format!("PNG {}x{} {} channels {} bits", png.w, png.h, png.ch, png.depth));
    }
    if s.bits == 8 {
        return (png.rows != s.raw).then(|| format!("{} samples differ", png.rows.iter().zip(&s.raw).filter(|(a, b)| a != b).count()));
    }
    let stride = s.stride();
    let mut bad = 0;
    for y in 0..s.h as usize {
        for x in 0..s.w as usize {
            let bit = |v: &[u8]| v[y * stride + x / 8] >> (7 - x % 8) & 1;
            bad += usize::from(bit(&png.rows) != bit(&s.raw));
        }
    }
    (bad > 0).then(|| format!("{bad} pixels differ"))
}

/// The samples to hash: one byte each (a grey one of three taken once), a 1-bit pixel a byte, no padding.
fn canon(rows: &[u8], s: &Samples, ch: usize) -> Vec<u8> {
    if s.bits == 8 {
        return rows.iter().step_by(if s.ch == 1 && ch == 3 { 3 } else { 1 }).copied().collect();
    }
    let stride = s.stride();
    (0..s.h as usize).flat_map(|y| (0..s.w as usize).map(move |x| (y, x))).map(|(y, x)| rows[y * stride + x / 8] >> (7 - x % 8) & 1).collect()
}

fn run(cmd: &str, args: &[&str]) -> String {
    let o = Command::new(cmd).args(args).output().unwrap_or_else(|e| panic!("{cmd}: {e}"));
    assert!(o.status.success(), "{cmd} {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn ppm(b: &[u8]) -> (usize, usize, &[u8]) {
    let mut fields = vec![];
    let mut pos = 0;
    while fields.len() < 4 {
        while b[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let from = pos;
        while !b[pos].is_ascii_whitespace() {
            pos += 1;
        }
        fields.push(String::from_utf8_lossy(&b[from..pos]).into_owned());
    }
    (fields[1].parse().unwrap(), fields[2].parse().unwrap(), &b[pos + 1..])
}

fn check_images(dir: &Path, name: &str, want: &[Samples], objects: usize, tmp: &Path) -> String {
    let file = dir.join("pdf").join(format!("{name}.pdf"));
    let file = file.to_str().unwrap();
    let prefix = tmp.join(name);
    run("pdfimages", &["-png", file, prefix.to_str().unwrap()]);
    let mut notes = vec![];
    let mut ok = true;
    for (i, s) in want.iter().enumerate() {
        let png = tmp.join(format!("{name}-{i:03}.png"));
        let got = std::fs::read(&png).map_err(|e| e.to_string()).and_then(|b| read_png(&b));
        let (verdict, hash) = match got {
            Ok(p) => (same(&p, s), fnv(&canon(&p.rows, s, p.ch))),
            Err(e) => (Some(e), 0),
        };
        ok &= verdict.is_none();
        notes.push(format!("image {i}: want fnv {:016x} got {hash:016x} {}", fnv(&canon(&s.raw, s, s.ch)), verdict.unwrap_or_else(|| "same".into())));
    }
    let extra = tmp.join(format!("{name}-{:03}.png", want.len()));
    if extra.exists() {
        ok = false;
        notes.push("more images than pages".into());
    }
    let list = run("pdfimages", &["-list", file]);
    let rows: Vec<Vec<&str>> = list.lines().skip(2).map(|l| l.split_whitespace().collect()).collect();
    let ids: Vec<String> = rows.iter().map(|r| format!("{} {}", r[10], r[11])).collect();
    let mut distinct = ids.clone();
    distinct.sort();
    distinct.dedup();
    let bytes = std::fs::read(file).unwrap();
    let in_file = bytes.windows(14).filter(|w| *w == b"/Subtype/Image").count();
    if in_file != objects || distinct.len() != objects {
        ok = false;
    }
    notes.push(format!("image objects in the file {in_file} (want {objects}), distinct in the list {}", distinct.len()));
    if let Some(r) = rows.first() {
        notes.push(format!("poppler: {} {} {} bpc, {} enc", r[5], r[6], r[7], r[8]));
    }
    format!("{name}\t{}\t{}", if ok { "PASS" } else { "FAIL" }, notes.join("; "))
}

fn paint_at(paint: Paint, x_pt: f32) -> ([u8; 3], u8) {
    match paint {
        Paint::Solid(c) => (c, 1),
        // 50 % on white, to within one.
        Paint::Half(c) => ([0, 1, 2].map(|i| ((u16::from(c[i]) + 255) / 2) as u8), 1),
        Paint::Cell(a, b) => (if (x_pt / 4.0) as usize % 2 == 0 { a } else { b }, 1),
    }
}

fn check_stencil(dir: &Path, name: &str, s: &Samples, paint: Paint, tmp: &Path) -> String {
    let file = dir.join("pdf").join(format!("{name}.pdf"));
    let file = file.to_str().unwrap();
    let mut notes = vec![];
    let mut ok = true;
    // Whole-number scales: a stencil pixel is BLOCK x scale device pixels.
    for scale in [1usize, 3] {
        let dpi = (72 * scale).to_string();
        let prefix = tmp.join(format!("{name}-{scale}"));
        run("pdftoppm", &["-r", &dpi, file, prefix.to_str().unwrap()]);
        let got = std::fs::read(tmp.join(format!("{name}-{scale}-1.ppm"))).unwrap();
        let (w, h, px) = ppm(&got);
        let block = BLOCK as usize * scale;
        if (w, h) != (s.w as usize * block, s.h as usize * block) {
            ok = false;
            notes.push(format!("scale {scale}: {w}x{h} pixels"));
            continue;
        }
        let (mut worst, mut off, mut painted) = (0i32, 0usize, 0usize);
        for y in 0..h {
            for x in 0..w {
                let bit = s.raw[(y / block) * s.stride() + x / block / 8] >> (7 - (x / block) % 8) & 1;
                painted += usize::from(bit == 1);
                let want = if bit == 1 { paint_at(paint, (x as f32 + 0.5) / scale as f32).0 } else { [255; 3] };
                let d = (0..3).map(|i| (i32::from(px[(y * w + x) * 3 + i]) - i32::from(want[i])).abs()).max().unwrap();
                worst = worst.max(d);
                off += usize::from(d > 1);
            }
        }
        ok &= off == 0;
        notes.push(format!("scale {scale}: {w}x{h} px, {painted} painted, {off} pixels off by more than 1, largest difference {worst}"));
    }
    format!("{name}\t{}\t{}", if ok { "PASS" } else { "FAIL" }, notes.join("; "))
}

fn check_dates(dir: &Path) -> String {
    let file = dir.join("pdf/dates.pdf");
    let file = file.to_str().unwrap();
    let bytes = std::fs::read(file).unwrap();
    let raw = |key: &[u8]| {
        let at = find(&bytes, key).unwrap() + key.len();
        String::from_utf8_lossy(&bytes[at..at + 40]).split(')').next().unwrap().to_string()
    };
    let (c, m) = (raw(b"/CreationDate("), raw(b"/ModDate("));
    let iso = run("pdfinfo", &["-isodates", file]);
    let line = |key: &str| iso.lines().find(|l| l.starts_with(key)).unwrap_or("").split_once(':').map(|x| x.1.trim().to_string()).unwrap_or_default();
    let (ci, mi) = (line("CreationDate"), line("ModDate"));
    let ok = c == "D:20261124120000" && m == "D:20261125120000-03'30" && ci.starts_with("2026-11-24T12:00:00") && mi.starts_with("2026-11-25T12:00:00-03");
    format!("dates\t{}\tInfo in the file: created ({c}) modified ({m}); pdfinfo -isodates: created {ci}, modified {mi}", if ok { "PASS" } else { "FAIL" })
}

fn check(dir: &Path) {
    let tmp = dir.join("img");
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cases = image_cases();
    cases.extend(stencil_cases());
    let mut lines = vec![];
    for c in &cases {
        // The PDFs on disk are the ones that veraPDF reads: the program makes the same bytes again.
        let on_disk = std::fs::read(dir.join("pdf").join(format!("{}.pdf", c.name))).unwrap();
        assert!(on_disk == c.pdf, "{} is not what `make` wrote", c.name);
        lines.push(match &c.check {
            Check::Images(want, objects) => check_images(dir, &c.name, want, *objects, &tmp),
            Check::Stencil(s, p) => check_stencil(dir, &c.name, s, *p, &tmp),
            Check::Dates => unreachable!(),
        });
    }
    lines.push(check_dates(dir));
    for l in &lines {
        println!("{l}");
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = || Path::new(&a[2]).to_path_buf();
    match a.get(1).map(String::as_str) {
        Some("make") => make(&dir()),
        Some("check") => check(&dir()),
        Some("memory") => memory::run(&a[2], a.get(3).map_or(20, |v| v.parse().unwrap()), a.get(4).map_or(10, |v| v.parse().unwrap())),
        _ => eprintln!("krilla-patch make DIR | check DIR | memory LABEL [PAGES MB]"),
    }
}

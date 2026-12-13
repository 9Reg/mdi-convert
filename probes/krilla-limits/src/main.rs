// Throwaway probe: which inputs make krilla 0.8.2 fail or panic under PDF/A-2u? See README.md.
// `list` prints case names; `run NAME OUT FONTS` runs one; `font FILE INDEX OUT` one font;
// `fuzz FILE SEEDS OUT` mutated fonts; `geo OUT FONTS` the coordinate matrix; `cost FONTS` timings.
use krilla::blend::BlendMode;
use krilla::color::{luma, rgb};
use krilla::configure::{Archival, ConfigurationBuilder, Validator};
use krilla::geom::{Path, PathBuilder, Point, Rect, Size, Transform};
use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace};
use krilla::mask::{Mask, MaskType};
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::{Document, SerializeSettings};
use skrifa::{FontRef, MetadataProvider};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;
use std::time::Instant;
mod held;
mod share;

static STAGE: Mutex<&'static str> = Mutex::new("start");
static PANIC: Mutex<String> = Mutex::new(String::new());
fn stage(s: &'static str) {
    *STAGE.lock().unwrap() = s;
}

fn doc() -> Document {
    let cfg = ConfigurationBuilder::new().set_validator(Validator::A(Archival::A2_U)).finish().unwrap();
    let mut d = Document::new_with(SerializeSettings { configuration: cfg, ..Default::default() });
    d.set_metadata(Metadata::new().title("t".into()).creation_date(DateTime::new(2026).month(11).day(24).hour(1).minute(2).second(3)));
    d
}

fn page(f: impl FnOnce(&mut Surface)) -> Result<Vec<u8>, String> {
    let mut d = doc();
    stage("draw");
    let mut p = d.start_page_with(PageSettings::from_wh(595.0, 842.0).unwrap());
    let mut s = p.surface();
    f(&mut s);
    stage("page-end");
    s.finish();
    p.finish();
    stage("finish");
    d.finish().map_err(|e| {
        let s = format!("{e:?}");
        s.chars().take(160).collect()
    })
}

/// Run under catch_unwind. Returns a one-line verdict and the PDF.
fn guarded(f: impl FnOnce() -> Result<Vec<u8>, String>) -> (String, Option<Vec<u8>>) {
    stage("start");
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => (format!("ok {} bytes", v.len()), Some(v)),
        Ok(Err(e)) => (format!("ERR at {}: {e}", STAGE.lock().unwrap()), None),
        Err(_) => (format!("PANIC at {}: {}", STAGE.lock().unwrap(), PANIC.lock().unwrap()), None),
    }
}

fn load(p: &str) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn sans(d: &str) -> Vec<u8> {
    load(&format!("{d}/LiberationSans-Regular.ttf"))
}
fn kf(b: &[u8]) -> Font {
    Font::new(b.to_vec().into(), 0).unwrap()
}
fn gid(b: &[u8], c: char) -> u32 {
    FontRef::new(b).unwrap().charmap().map(c).map(|g| g.to_u32()).unwrap_or(0)
}
fn black() -> Fill {
    Fill { paint: rgb::Color::new(0, 0, 0).into(), opacity: NormalizedF32::ONE, rule: FillRule::NonZero }
}
fn clear() -> Fill {
    Fill { opacity: NormalizedF32::ZERO, ..black() }
}
/// Draw glyphs (gid, its text), each `adv` em apart.
fn run(s: &mut Surface, f: &Font, x: f32, y: f32, size: f32, adv: f32, gs: &[(u32, &str)]) {
    let mut t = String::new();
    let mut ks = vec![];
    for (g, c) in gs {
        let a = t.len();
        t.push_str(c);
        ks.push(KrillaGlyph::new(GlyphId::new(*g), adv, 0.0, 0.0, 0.0, a..t.len(), None));
    }
    s.draw_glyphs(Point::from_xy(x, y), &ks, f.clone(), &t, size, false);
}
fn word<'a>(b: &[u8], w: &'a str) -> Vec<(u32, &'a str)> {
    w.char_indices().map(|(i, c)| (gid(b, c), &w[i..i + c.len_utf8()])).collect()
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, y + h);
    pb.line_to(x, y + h);
    pb.close();
    pb.finish().unwrap()
}
fn boxed(x: f32, y: f32, w: f32, h: f32) -> Path {
    let mut pb = PathBuilder::new();
    for (x, y, w, h) in [(x, y, w, h), (x + 0.8, y + 0.8, w - 1.6, h - 1.6)] {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
    }
    pb.finish().unwrap()
}

#[derive(Clone, Hash)]
struct Img {
    w: u32,
    h: u32,
    rgb: bool,
    c: std::sync::Arc<Vec<u8>>,
    a: Option<std::sync::Arc<Vec<u8>>>,
}
impl CustomImage for Img {
    fn color_channel(&self) -> &[u8] { &self.c }
    fn alpha_channel(&self) -> Option<&[u8]> { self.a.as_ref().map(|v| v.as_slice()) }
    fn bits_per_component(&self) -> BitsPerComponent { BitsPerComponent::Eight }
    fn size(&self) -> (u32, u32) { (self.w, self.h) }
    fn icc_profile(&self) -> Option<&[u8]> { None }
    fn color_space(&self) -> ImageColorspace { if self.rgb { ImageColorspace::Rgb } else { ImageColorspace::Luma } }
}
/// A made-up 1 bpp pattern: text-like strokes. true = paint.
fn bit(x: u32, y: u32) -> bool {
    let v = (x / 3).wrapping_mul(2654435761) ^ (y / 4).wrapping_mul(40503);
    (y / 8) % 3 != 2 && (v >> 13) & 7 < 2
}
fn stencil_img(w: u32, h: u32) -> Img {
    let a: Vec<u8> = (0..w * h).map(|i| if bit(i % w, i / w) { 255 } else { 0 }).collect();
    Img { w, h, rgb: false, c: vec![0; (w * h) as usize].into(), a: Some(a.into()) }
}
#[cfg(feature = "patched")]
fn pack(w: u32, h: u32) -> Vec<u8> {
    use std::io::Write;
    let row = w.div_ceil(8) as usize;
    let mut v = vec![0u8; row * h as usize];
    for y in 0..h { for x in 0..w { if bit(x, y) { v[y as usize * row + x as usize / 8] |= 0x80 >> (x % 8) } } }
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    e.write_all(&v).unwrap();
    e.finish().unwrap()
}

fn nest(s: &mut Surface, n: usize, f: impl FnOnce(&mut Surface)) {
    for i in 0..n { s.push_clip_path(&rect(i as f32, i as f32, 400.0, 400.0), &FillRule::NonZero) }
    f(s);
    for _ in 0..n { s.pop() }
}
fn sq(s: &mut Surface) {
    s.set_fill(Some(black()));
    s.draw_path(&rect(50.0, 50.0, 50.0, 50.0));
}

const UNI: &[(&str, u32)] = &[
    ("0000", 0), ("0001", 1), ("0009", 9), ("000A", 10), ("000D", 13), ("001F", 0x1f), ("007F", 0x7f), ("0085", 0x85), ("00A0", 0xa0), ("00AD", 0xad),
    ("200B", 0x200b), ("202E", 0x202e), ("2028", 0x2028), ("E000", 0xe000), ("F000", 0xf000), ("F041", 0xf041), ("F0FF", 0xf0ff), ("FDD0", 0xfdd0), ("FEFF", 0xfeff), ("FFFD", 0xfffd),
    ("FFFE", 0xfffe), ("FFFF", 0xffff), ("1FFFE", 0x1fffe), ("10FFFD", 0x10fffd), ("10FFFF", 0x10ffff), ("1F600", 0x1f600),
];

fn names() -> Vec<String> {
    let mut v: Vec<String> = [
        "base", "n_notdef", "n_notdef_clear", "n_notdef_outlined", "n_box_space", "n_box_clear_fffd", "n_box_clear_char", "n_box_left_out", "n_box_f0xx", "n_box_blank", "n_space_first",
        "u_empty", "u_two_maps", "u_second_0000", "u_second_FEFF", "u_second_empty", "u_multi", "u_notdef_second",
        "q_unbalanced", "q_extra_pop", "q_unbalanced_return", "q_transform60", "q_blend60", "q_opacity60", "q_iso20x20", "q_iso_in28", "q_mask_in27", "q_onepath28rects",
        "s_16383", "s_16384", "s_40000", "s_title40000", "s_title_0000", "s_title_FEFF",
        "g_high", "g_65535", "g_65536",
        "i_opacity0", "i_opacity0_fillstroke", "i_clip0", "i_clipzero", "i_blank", "i_blank_scaled", "i_blank_bmp",
        "m_soft", "m_soft_rgb", "m_unpremul",
    ].iter().map(|s| s.to_string()).collect();
    for (n, _) in UNI { v.push(format!("u_{n}")) }
    for n in [26, 27, 28, 29, 30] { v.push(format!("q_clip{n}")); v.push(format!("q_clip{n}_nodraw")); v.push(format!("q_clip{n}_image")); v.push(format!("q_clip{n}_transform")) }
    if cfg!(feature = "patched") { for s in ["p_mode3", "p_stencil", "p_stencil_pdfa", "p_matte", "p_clips40"] { v.push(s.into()) } }
    v
}

fn case(n: &str, fd: &str) -> Result<Vec<u8>, String> {
    let b = sans(fd);
    let f = kf(&b);
    let (a, sp) = (gid(&b, 'A'), gid(&b, ' '));
    if let Some(u) = n.strip_prefix("u_").and_then(|k| UNI.iter().find(|x| x.0 == k)) {
        let c = char::from_u32(u.1).unwrap().to_string();
        return page(|s| { s.set_fill(Some(black())); run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(gid(&b, 'x'), "x"), (a, &c), (gid(&b, 'y'), "y")]) });
    }
    if let Some(r) = n.strip_prefix("q_clip") {
        let k: usize = r.split('_').next().unwrap().parse().unwrap();
        let how = r.split('_').nth(1).unwrap_or("");
        return page(|s| nest(s, k, |s| match how {
            "nodraw" => {}
            "image" => s.draw_image(Image::from_rgba8(vec![200; 16], 2, 2), Size::from_wh(50.0, 50.0).unwrap()),
            "transform" => { s.push_transform(&Transform::from_translate(3.0, 3.0)); sq(s); s.pop() }
            _ => sq(s),
        }));
    }
    let ab = word(&b, "AB");
    let cd = word(&b, "CD");
    // n_*: "AB" + one missing character U+4E2D + "CD"; its place is x = 80, 14 wide
    let around = |s: &mut Surface, mid: &mut dyn FnMut(&mut Surface)| {
        s.set_fill(Some(black()));
        run(s, &f, 50.0, 100.0, 20.0, 0.75, &ab);
        mid(s);
        s.set_fill(Some(black()));
        run(s, &f, 96.0, 100.0, 20.0, 0.75, &cd);
    };
    let blank = || load(&format!("{fd}/blank.ttf"));
    match n {
        "base" => page(|s| around(s, &mut |_| {})),
        "n_notdef" => page(|s| around(s, &mut |s| run(s, &f, 80.0, 100.0, 20.0, 0.75, &[(0, "中")]))),
        "n_notdef_clear" => page(|s| around(s, &mut |s| { s.set_fill(Some(clear())); run(s, &f, 80.0, 100.0, 20.0, 0.75, &[(0, "中")]) })),
        "n_notdef_outlined" => page(|s| around(s, &mut |s| {
            s.draw_glyphs(Point::from_xy(80.0, 100.0), &[KrillaGlyph::new(GlyphId::new(0), 0.75, 0.0, 0.0, 0.0, 0..3, None)], f.clone(), "中", 20.0, true)
        })),
        "n_box_space" => page(|s| around(s, &mut |s| {
            run(s, &f, 50.0, 200.0, 20.0, 0.5, &word(&b, "a b"));
            s.draw_path(&boxed(80.0, 86.0, 12.0, 14.0));
            run(s, &f, 80.0, 100.0, 20.0, 0.75, &[(sp, "中")])
        })),
        "n_space_first" => page(|s| around(s, &mut |s| {
            run(s, &f, 80.0, 100.0, 20.0, 0.75, &[(sp, "中")]);
            run(s, &f, 50.0, 200.0, 20.0, 0.5, &word(&b, "a b c"));
        })),
        "n_box_clear_char" | "n_box_clear_fffd" | "n_box_f0xx" => {
            let t = match n { "n_box_clear_char" => "中", "n_box_f0xx" => "\u{f08c}", _ => "\u{fffd}" };
            page(|s| around(s, &mut |s| {
                s.draw_path(&boxed(80.0, 86.0, 12.0, 14.0));
                s.set_fill(Some(clear()));
                run(s, &f, 80.0, 100.0, 20.0, 0.75, &[(gid(&b, '?'), t)])
            }))
        }
        "n_box_left_out" => page(|s| around(s, &mut |s| s.draw_path(&boxed(80.0, 86.0, 12.0, 14.0)))),
        "n_box_blank" => page(|s| around(s, &mut |s| {
            s.draw_path(&boxed(80.0, 86.0, 12.0, 14.0));
            run(s, &kf(&blank()), 80.0, 100.0, 20.0, 0.75, &[(1, "中")])
        })),
        "u_empty" => page(|s| { s.set_fill(Some(black())); run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(a, ""), (gid(&b, 'y'), "y")]) }),
        "u_multi" => page(|s| run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(a, "fiffl"), (gid(&b, 'y'), "y")])),
        "u_two_maps" | "u_second_0000" | "u_second_FEFF" | "u_second_empty" => {
            let t = match n { "u_two_maps" => "Z", "u_second_0000" => "\0", "u_second_FEFF" => "\u{feff}", _ => "" };
            page(|s| run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(a, "A"), (gid(&b, 'y'), "y"), (a, t), (gid(&b, 'z'), "z")]))
        }
        "u_notdef_second" => page(|s| run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(0, "q")])),
        "q_unbalanced" => page(|s| s.push_clip_path(&rect(0.0, 0.0, 9.0, 9.0), &FillRule::NonZero)),
        "q_extra_pop" => page(|s| s.pop()),
        "q_unbalanced_return" => {
            let mut d = doc();
            let r = (|| -> Result<(), String> {
                let mut p = d.start_page();
                let mut s = p.surface();
                stage("early return");
                s.push_transform(&Transform::from_translate(1.0, 1.0));
                Err("our own error".into())
            })();
            r.map(|_| vec![])
        }
        "q_transform60" => page(|s| { for _ in 0..60 { s.push_transform(&Transform::from_translate(0.5, 0.5)) } sq(s); for _ in 0..60 { s.pop() } }),
        "q_blend60" => page(|s| { for _ in 0..60 { s.push_blend_mode(BlendMode::Multiply) } sq(s); for _ in 0..60 { s.pop() } }),
        "q_opacity60" => page(|s| { let o = NormalizedF32::new(0.9).unwrap(); for _ in 0..60 { s.push_opacity(o) } sq(s); for _ in 0..60 { s.pop() } }),
        "q_iso20x20" => page(|s| nest(s, 20, |s| { s.push_isolated(); nest(s, 20, sq); s.pop() })),
        "q_iso_in28" => page(|s| nest(s, 27, |s| { s.push_isolated(); nest(s, 27, |s| { s.push_isolated(); nest(s, 27, sq); s.pop() }); s.pop() })),
        "q_mask_in27" => page(|s| nest(s, 27, |s| {
            let mut sb = s.stream_builder();
            let mut ms = sb.surface();
            ms.set_fill(Some(Fill { paint: luma::Color::new(255).into(), ..black() }));
            nest(&mut ms, 27, |ms| ms.draw_path(&rect(0.0, 0.0, 300.0, 300.0)));
            ms.finish();
            let st = sb.finish();
            s.push_mask(Mask::new(st, MaskType::Luminosity));
            nest(s, 27, sq);
            s.pop();
        })),
        "q_onepath28rects" => page(|s| {
            // union of many rects is one path; the intersection of N rects is one rect (arithmetic)
            let mut pb = PathBuilder::new();
            for i in 0..1000 { pb.push_rect(Rect::from_xywh(i as f32, i as f32 / 2.0, 0.8, 300.0).unwrap()) }
            s.push_clip_path(&pb.finish().unwrap(), &FillRule::NonZero);
            sq(s);
            s.pop();
        }),
        "s_16383" | "s_16384" | "s_40000" => {
            let k: usize = n[2..].parse().unwrap();
            let adv = skrifa::instance::Size::unscaled();
            let nat = FontRef::new(&b).unwrap().glyph_metrics(adv, skrifa::instance::LocationRef::default()).advance_width(skrifa::GlyphId::new(a)).unwrap() / 2048.0;
            page(|s| run(s, &f, 50.0, 100.0, 1.0, nat, &vec![(a, "A"); k]))
        }
        "s_title40000" | "s_title_0000" | "s_title_FEFF" => {
            let t = match n { "s_title_0000" => "a\0b\u{1}".to_string(), "s_title_FEFF" => "\u{feff}a\u{fffe}\u{ffff}".into(), _ => "x".repeat(40000) };
            let mut d = doc();
            d.set_metadata(Metadata::new().title(t).creation_date(DateTime::new(2026)));
            let mut p = d.start_page();
            sq(&mut p.surface());
            p.finish();
            stage("finish");
            d.finish().map_err(|e| format!("{e:?}"))
        }
        "g_high" => page(|s| run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(60000, "A")])),
        "g_65535" => page(|s| run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(65535, "A")])),
        "g_65536" => page(|s| run(s, &f, 50.0, 100.0, 20.0, 0.7, &[(65536, "A")])),
        "i_opacity0" => page(|s| { s.set_fill(Some(clear())); run(s, &f, 50.0, 100.0, 20.0, 0.7, &word(&b, "Hidden")) }),
        "i_opacity0_fillstroke" => page(|s| {
            s.set_fill(Some(clear()));
            s.set_stroke(Some(Stroke { opacity: NormalizedF32::ZERO, ..Default::default() }));
            run(s, &f, 50.0, 100.0, 20.0, 0.7, &word(&b, "Hidden"))
        }),
        "i_clip0" => page(|s| { s.push_clip_path(&rect(-10.0, -10.0, 1.0, 1.0), &FillRule::NonZero); run(s, &f, 50.0, 100.0, 20.0, 0.7, &word(&b, "Hidden")); s.pop() }),
        "i_clipzero" => page(|s| { s.push_clip_path(&rect(5.0, 5.0, 0.0, 0.0), &FillRule::NonZero); run(s, &f, 50.0, 100.0, 20.0, 0.7, &word(&b, "Hidden")); s.pop() }),
        // blank.ttf: every glyph empty; glyph k stands for the k-th distinct character
        "i_blank" => page(|s| { s.set_fill(Some(black())); run(s, &kf(&blank()), 50.0, 100.0, 20.0, 0.5, &[(1, "H"), (2, "i"), (3, "d"), (3, "d"), (4, "e"), (5, "n"), (6, "中"), (7, "😀"), (8, " "), (9, "x")]) }),
        "i_blank_scaled" => page(|s| {
            s.push_transform(&Transform::from_row(1.7, 0.0, 0.0, 1.0, 50.0, 100.0));
            run(s, &kf(&blank()), 0.0, 0.0, 20.0, 0.5, &[(1, "H"), (2, "i"), (3, "d"), (3, "d"), (4, "e"), (5, "n"), (8, " ")]);
            s.pop();
        }),
        "i_blank_bmp" => {
            // 60 000 distinct characters, one blank glyph each
            let mut chars = (0x100u32..0xD800).chain(0xF900..0xFDD0).chain(0x10000..0x13000).filter_map(char::from_u32).take(60000);
            let bf = kf(&blank());
            let mut g = 0;
            page(|s| for row in 0..600 {
                let cs: Vec<String> = chars.by_ref().take(100).map(String::from).collect();
                let gs: Vec<(u32, &str)> = cs.iter().map(|c| { g += 1; (g, c.as_str()) }).collect();
                run(s, &bf, 1.0, row as f32, 1.0, 1.0, &gs);
            })
        }
        "m_soft" | "m_soft_rgb" => page(|s| {
            let im = if n == "m_soft" { Image::from_custom(stencil_img(400, 300), false).unwrap() } else {
                let v: Vec<u8> = (0..400 * 300).flat_map(|i| [0, 0, 0, if bit(i % 400, i / 400) { 255 } else { 0 }]).collect();
                Image::from_rgba8(v, 400, 300)
            };
            s.draw_path(&rect(40.0, 40.0, 100.0, 100.0));
            s.draw_image(im, Size::from_wh(400.0, 300.0).unwrap())
        }),
        "m_unpremul" => page(|s| s.draw_image(Image::from_rgba8((0..256 * 256u32).flat_map(|i| { let (a, p) = (i / 256, (i % 256).min(i / 256)); let u = if a == 0 { 0 } else { ((p * 255 + a / 2) / a) as u8 }; [u, u, u, a as u8] }).collect(), 256, 256), Size::from_wh(256.0, 256.0).unwrap())),
        #[cfg(feature = "patched")]
        "p_mode3" => page(|s| { s.set_invisible_text(true); run(s, &f, 50.0, 100.0, 20.0, 0.7, &word(&b, "Hidden")); s.set_invisible_text(false); run(s, &f, 50.0, 200.0, 20.0, 0.7, &word(&b, "Seen")) }),
        #[cfg(feature = "patched")]
        "p_stencil" => page(|s| {
            let im = Image::from_encoded_stencil(pack(400, 300), 400, 300);
            s.set_fill(Some(Fill { paint: rgb::Color::new(200, 30, 30).into(), ..black() }));
            s.draw_stencil(im, Size::from_wh(400.0, 300.0).unwrap())
        }),
        #[cfg(feature = "patched")]
        "p_stencil_pdfa" => page(|s| { nest(s, 27, |s| s.draw_stencil(Image::from_encoded_stencil(pack(5000, 5000), 5000, 5000), Size::from_wh(595.0, 595.0).unwrap())) }),
        #[cfg(feature = "patched")]
        "p_matte" => page(|s| s.draw_image(Image::from_rgba8_premultiplied((0..256 * 256u32).flat_map(|i| { let (a, p) = (i / 256, (i % 256).min(i / 256) as u8); [p, p, p, a as u8] }).collect(), 256, 256), Size::from_wh(256.0, 256.0).unwrap())),
        #[cfg(feature = "patched")]
        "p_clips40" => page(|s| {
            let ps: Vec<(Path, FillRule)> = (0..40).map(|i| (rect(i as f32, i as f32, 400.0, 400.0), if i % 2 == 0 { FillRule::NonZero } else { FillRule::EvenOdd })).collect();
            s.push_clip_paths(&ps);
            sq(s);
            s.pop();
        }),
        _ => Err(format!("no case {n}")),
    }
}

fn font_gids(b: &[u8], idx: u32) -> Vec<(u32, &'static str)> {
    let Ok(r) = FontRef::from_index(b, idx) else { return vec![(1, "a"), (2, "b")] };
    let m: Vec<_> = ["H", "e", "l", "o", "A", "a", "x", "1"].iter().filter_map(|c| r.charmap().map(c.chars().next().unwrap()).map(|g| (g.to_u32(), *c))).filter(|g| g.0 != 0).collect();
    if m.is_empty() { vec![(1, "a"), (2, "b"), (3, "c")] } else { m }
}
fn font_pdf(b: &[u8], idx: u32, gs: &[(u32, &str)]) -> Result<Vec<u8>, String> {
    stage("Font::new");
    let f = Font::new(b.to_vec().into(), idx).ok_or("Font::new None")?;
    page(|s| { s.set_fill(Some(black())); run(s, &f, 50.0, 100.0, 20.0, 0.7, gs) })
}

/// The check proposed for 0001: what a font must pass before krilla sees it in the real document.
fn proof(b: &[u8], idx: u32) -> Result<usize, String> {
    let r = catch_unwind(AssertUnwindSafe(|| {
        let f = Font::new(b.to_vec().into(), idx).ok_or("Font::new None")?;
        if !(16.0..=16384.0).contains(&f.units_per_em()) { return Err("upem".to_string()) }
        let n = FontRef::from_index(b, idx).map_err(|e| e.to_string())?.glyph_names().num_glyphs();
        let t: Vec<(u32, String)> = (1..n.min(65535)).map(|g| (g, char::from_u32(0x4e00 + g % 20000).unwrap().to_string())).collect();
        let gs: Vec<(u32, &str)> = t.iter().map(|x| (x.0, x.1.as_str())).collect();
        page(|s| { s.set_fill(Some(black())); for c in gs.chunks(1000) { run(s, &f, 1.0, 1.0, 1.0, 0.5, c) } }).map(|_| n as usize)
    }));
    r.unwrap_or_else(|_| Err(format!("panic {}", PANIC.lock().unwrap())))
}

/// Our own sfnt checks: tables inside the file and once each, sizes that agree, glyph ids below numGlyphs.
fn strict(b: &[u8], gs: &[(u32, &str)]) -> bool {
    let u16at = |o: usize| b.get(o..o + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize);
    let u32at = |o: usize| b.get(o..o + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]) as usize);
    (|| -> Option<bool> {
        let mut t: std::collections::HashMap<&[u8], &[u8]> = Default::default();
        for i in 0..u16at(4)? {
            let e = 12 + 16 * i;
            let (o, l) = (u32at(e + 8)?, u32at(e + 12)?);
            if t.insert(b.get(e..e + 4)?, b.get(o..o.checked_add(l)?)?).is_some() { return Some(false) }
        }
        let be = |x: &[u8], o: usize| x.get(o..o + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize);
        let (head, hhea, maxp, hmtx) = (t.get(&b"head"[..])?, t.get(&b"hhea"[..])?, t.get(&b"maxp"[..])?, t.get(&b"hmtx"[..])?);
        let (n, hm, upem) = (be(maxp, 4)?, be(hhea, 34)?, be(head, 18)?);
        if head.len() < 54 || n < 2 || hm == 0 || hm > n || !(16..=16384).contains(&upem) || hmtx.len() < 4 * hm + 2 * (n - hm) { return Some(false) }
        if gs.iter().any(|g| g.0 == 0 || g.0 as usize >= n) { return Some(false) }
        if let Some(os2) = t.get(&b"OS/2"[..]) { if be(os2, 8)? & 0xf == 2 { return Some(false) } }
        if let (Some(loca), Some(glyf)) = (t.get(&b"loca"[..]), t.get(&b"glyf"[..])) {
            let long = be(head, 50)?;
            if long > 1 { return Some(false) }
            let mut p = 0;
            for i in 0..=n {
                let v = if long == 1 { be(loca, 4 * i)? << 16 | be(loca, 4 * i + 2)? } else { 2 * be(loca, 2 * i)? };
                if v < p || v > glyf.len() { return Some(false) }
                p = v;
            }
        } else if !t.contains_key(&b"CFF "[..]) { return Some(false) }
        Some(true)
    })().unwrap_or(false)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
}

fn fuzz(file: &str, seeds: u64, out: &str) {
    let orig = load(file);
    let gs = font_gids(&orig, 0);
    let mut tally: std::collections::BTreeMap<String, (u64, String)> = Default::default();
    let mut slow = (0u128, 0u64);
    let mut missed: std::collections::BTreeMap<String, u64> = Default::default();
    let nt = u16::from_be_bytes([orig[4], orig[5]]) as usize;
    for seed in 1..=seeds {
        let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15));
        let mut b = orig.clone();
        let kind = match seed % 4 {
            0 => { let n = r.next() as usize % b.len(); b.truncate(n); "cut" }
            1 => { for _ in 0..1 + r.next() % 20 { let i = r.next() as usize % b.len(); b[i] = r.next() as u8 } "bytes" }
            // a table's first bytes, where the structure is
            2 => { let t = r.next() as usize % nt; let o = u32::from_be_bytes(orig[12 + 16 * t + 8..][..4].try_into().unwrap()) as usize; for _ in 0..1 + r.next() % 6 { let i = o + r.next() as usize % 64; if i < b.len() { b[i] = [0, 0xff, 0x7f, 0x80, r.next() as u8][r.next() as usize % 5] } } "table" }
            _ => { for _ in 0..1 + r.next() % 3 { let i = r.next() as usize % (12 + 16 * nt); b[i] = r.next() as u8 } "directory" }
        };
        let t = Instant::now();
        let (v, pdf) = guarded(|| font_pdf(&b, 0, &gs));
        let ms = t.elapsed().as_millis();
        if ms > slow.0 { slow = (ms, seed) }
        if pdf.is_none() && seed % 7 == 0 && proof(&b, 0).is_ok() { *missed.entry("fails but proof passes".into()).or_default() += 1 }
        if let Some(p) = &pdf { if seed % 25 < 3 { std::fs::write(format!("{out}/fuzz-{seed}-{}.pdf", strict(&b, &gs)), p).unwrap() } }
        let st = strict(&b, &gs);
        if st && pdf.is_none() { *missed.entry("strict passes, krilla fails".into()).or_default() += 1; if proof(&b, 0).is_ok() { *missed.entry("strict and proof pass, krilla fails".into()).or_default() += 1 } }
        if !st && pdf.is_some() { *missed.entry("strict refuses, krilla ok".into()).or_default() += 1 }
        let key = if pdf.is_some() { format!("{kind}: ok") } else { format!("{kind}: {}", v.replace("Font {..}", "")) };
        let e = tally.entry(key).or_insert((0, String::new()));
        e.0 += 1;
        if e.1.is_empty() { e.1 = format!("seed {seed}") }
    }
    for (k, (n, s)) in tally { println!("{n:6}  {k}  ({s})") }
    println!("slowest {} ms (seed {}); proof on every 7th failing: {missed:?}", slow.0, slow.1);
}

fn geo(out: &str, fd: &str) {
    let b = sans(fd);
    let f = kf(&b);
    let vals: &[(&str, f32)] = &[("nan", f32::NAN), ("inf", f32::INFINITY), ("3e38", 3e38), ("1e38", 1e38), ("1e30", 1e30), ("1e19", 1e19), ("1e12", 1e12), ("2^31", 2147483648.0), ("1e9", 1e9), ("2^24+2", 16777218.0), ("1e6", 1e6), ("16384", 16384.0), ("1e-7", 1e-7), ("1e-38", 1e-38), ("1e-45", 1e-45)];
    let ops = ["fill", "fill_neg", "stroke", "stroke_w", "dash", "dash_phase", "clip", "tr_scale_fill", "tr_scale_stroke", "tr_scale_clip", "tr_move_fill", "tr_move_clip", "tr2_fill", "tr2_clip", "text_x", "text_size", "text_adv", "text_off", "tr_text", "image", "tr_image", "grp_fill", "grp_stroke", "grp_text", "grp_tr_image", "mask_fill", "pattern_tr"];
    // one combination a process: a panic between push and pop aborts (Surface's Drop asserts)
    let only = std::env::var("GEO").unwrap_or_default();
    if only.is_empty() {
        for op in ops { for (vn, _) in vals { println!("{op},{vn}") } }
        return;
    }
    for op in ops {
        let mut line = String::new();
        for (vn, v) in vals {
            let v = *v;
            if only != format!("{op},{vn}") { continue }
            let path = |v: f32| { let mut pb = PathBuilder::new(); pb.move_to(0.0, 0.0); pb.line_to(v, 0.0); pb.line_to(v, v); pb.line_to(10.0, 20.0); pb.close(); pb.finish() };
            let st = Stroke { width: 2.0, ..Default::default() };
            let scale = Transform::from_row(v, 0.0, 0.0, v, 0.0, 0.0);
            let mv = Transform::from_row(1.0, 0.0, 0.0, 1.0, v, v);
            let im = || Image::from_rgba8(vec![200; 16], 2, 2);
            let wd = word(&b, "Hi");
            let half = NormalizedF32::new(0.5).unwrap();
            let mut none = false;
            let (r, pdf) = guarded(|| page(|s| {
                s.set_fill(Some(black()));
                let grp = op.starts_with("grp_");
                if grp { s.push_opacity(half) }
                match op {
                    "fill" | "grp_fill" | "fill_neg" => match path(if op == "fill_neg" { -v } else { v }) { Some(p) => s.draw_path(&p), None => none = true },
                    "stroke" | "grp_stroke" => { s.set_fill(None); s.set_stroke(Some(st.clone())); match path(v) { Some(p) => s.draw_path(&p), None => none = true } }
                    "stroke_w" => { s.set_fill(None); s.set_stroke(Some(Stroke { width: v, ..Default::default() })); s.draw_path(&rect(50.0, 50.0, 50.0, 50.0)) }
                    "dash" | "dash_phase" => { s.set_fill(None); let d = if op == "dash" { StrokeDash { array: vec![v, 3.0], offset: 0.0 } } else { StrokeDash { array: vec![3.0, 3.0], offset: v } }; s.set_stroke(Some(Stroke { dash: Some(d), ..Default::default() })); s.draw_path(&rect(50.0, 50.0, 50.0, 50.0)) }
                    "clip" => match path(v) { Some(p) => { s.push_clip_path(&p, &FillRule::NonZero); sq(s); s.pop() } None => none = true },
                    "tr_scale_fill" => { s.push_transform(&scale); sq(s); s.pop() }
                    "tr_scale_stroke" => { s.push_transform(&scale); s.set_fill(None); s.set_stroke(Some(st.clone())); s.draw_path(&rect(50.0, 50.0, 50.0, 50.0)); s.pop() }
                    "tr_scale_clip" => { s.push_transform(&scale); s.push_clip_path(&rect(50.0, 50.0, 50.0, 50.0), &FillRule::NonZero); sq(s); s.pop(); s.pop() }
                    "tr_move_fill" => { s.push_transform(&mv); sq(s); s.pop() }
                    "tr_move_clip" => { s.push_transform(&mv); s.push_clip_path(&rect(50.0, 50.0, 50.0, 50.0), &FillRule::NonZero); sq(s); s.pop(); s.pop() }
                    "tr2_fill" => { s.push_transform(&scale); s.push_transform(&scale); sq(s); s.pop(); s.pop() }
                    "tr2_clip" => { s.push_transform(&scale); s.push_transform(&scale); s.push_clip_path(&rect(50.0, 50.0, 50.0, 50.0), &FillRule::NonZero); s.pop(); s.pop(); s.pop() }
                    "text_x" => run(s, &f, v, v, 20.0, 0.5, &wd),
                    "text_size" | "grp_text" => run(s, &f, 50.0, 50.0, v, 0.5, &wd),
                    "text_adv" => run(s, &f, 50.0, 50.0, 20.0, v, &wd),
                    "text_off" => { let ks = [KrillaGlyph::new(GlyphId::new(wd[0].0), 0.5, v, v, 0.0, 0..1, None), KrillaGlyph::new(GlyphId::new(wd[1].0), 0.5, 0.0, 0.0, 0.0, 1..2, None)]; s.draw_glyphs(Point::from_xy(50.0, 50.0), &ks, f.clone(), "Hi", 20.0, false) }
                    "tr_text" => { s.push_transform(&scale); run(s, &f, 50.0, 50.0, 20.0, 0.5, &wd); s.pop() }
                    "image" => match Size::from_wh(v, v) { Some(z) => s.draw_image(im(), z), None => none = true },
                    "tr_image" | "grp_tr_image" => { s.push_transform(&scale); s.draw_image(im(), Size::from_wh(10.0, 10.0).unwrap()); s.pop() }
                    "mask_fill" => {
                        let mut sb = s.stream_builder();
                        let mut ms = sb.surface();
                        ms.set_fill(Some(black()));
                        match path(v) { Some(p) => ms.draw_path(&p), None => none = true }
                        ms.finish();
                        let t = sb.finish();
                        s.push_mask(Mask::new(t, MaskType::Alpha));
                        sq(s);
                        s.pop()
                    }
                    "pattern_tr" => {
                        let mut sb = s.stream_builder();
                        let mut ps = sb.surface();
                        ps.draw_path(&rect(0.0, 0.0, 2.0, 2.0));
                        ps.finish();
                        let t = sb.finish();
                        let pat = krilla::paint::Pattern { stream: t, transform: scale, width: 8.0, height: 8.0 };
                        s.set_fill(Some(Fill { paint: pat.into(), opacity: NormalizedF32::ONE, rule: FillRule::NonZero }));
                        s.draw_path(&rect(50.0, 50.0, 50.0, 50.0))
                    }
                    _ => unreachable!(),
                }
                if grp { s.pop() }
            }));
            let c = if none { "none" } else if let Some(p) = pdf { std::fs::write(format!("{out}/geo-{op}-{vn}.pdf"), p).unwrap(); "ok" } else if r.starts_with("PANIC") { eprintln!("{op} {vn}: {r}"); "PANIC" } else { eprintln!("{op} {vn}: {r}"); "ERR" };
            line += &format!(" {vn}={c}");
        }
        if !line.is_empty() { println!("{op}{line}") }
    }
}

fn rss() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().filter(|l| l.starts_with("VmHWM")).collect()
}

fn cost(what: &str, fd: &str) {
    let b = sans(fd);
    let f = kf(&b);
    let t = Instant::now();
    let lines = |s: &mut Surface| { s.set_fill(Some(black())); for y in 0..60 { run(s, &f, 40.0, 40.0 + 12.0 * y as f32, 10.0, 0.55, &word(&b, "The quick brown fox jumps over the lazy dog 0123456789 again")) } };
    match what {
        "pages1doc" => { let mut d = doc(); for _ in 0..200 { let mut p = d.start_page(); lines(&mut p.surface()); p.finish() } println!("200 pages, one document: {} bytes", d.finish().unwrap().len()) }
        "pages_own" => { let mut n = 0; for _ in 0..200 { n += page(lines).unwrap().len() } println!("200 pages, each its own document: {n} bytes") }
        "soft5000" => println!("5000x5000 as 8-bit grey + 8-bit soft mask: {} bytes", page(|s| s.draw_image(Image::from_custom(stencil_img(5000, 5000), false).unwrap(), Size::from_wh(595.0, 595.0).unwrap())).unwrap().len()),
        "rgba5000" => println!("5000x5000 as RGBA: {} bytes", page(|s| s.draw_image(Image::from_rgba8((0..25_000_000u32).flat_map(|i| [0, 0, 0, if bit(i % 5000, i / 5000) { 255 } else { 0 }]).collect(), 5000, 5000), Size::from_wh(595.0, 595.0).unwrap())).unwrap().len()),
        #[cfg(feature = "patched")]
        "stencil5000" => println!("5000x5000 as a 1-bit stencil (patched): {} bytes", page(|s| s.draw_stencil(Image::from_encoded_stencil(pack(5000, 5000), 5000, 5000), Size::from_wh(595.0, 595.0).unwrap())).unwrap().len()),
        "baseline" => println!("nothing"),
        file => println!("proof of {file}: {:?}", proof(&load(file), 0)),
    }
    println!("  {} ms, {}", t.elapsed().as_millis(), rss());
}

fn main() {
    std::panic::set_hook(Box::new(|i| {
        let m = i.payload().downcast_ref::<String>().cloned().or(i.payload().downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        let l = i.location().map(|l| format!("{}:{}", l.file().rsplit("registry/").next().unwrap().rsplitn(4, '/').collect::<Vec<_>>().into_iter().rev().skip(1).collect::<Vec<_>>().join("/"), l.line())).unwrap_or_default();
        *PANIC.lock().unwrap() = format!("{l} {}", m.chars().take(90).collect::<String>());
    }));
    let a: Vec<String> = std::env::args().collect();
    match a[1].as_str() {
        "list" => names().iter().for_each(|n| println!("{n}")),
        "run" => {
            let (v, pdf) = guarded(|| case(&a[2], &a[4]));
            if let Some(p) = pdf { std::fs::write(format!("{}/{}.pdf", a[3], a[2]), p).unwrap() }
            println!("{}\t{v}", a[2]);
        }
        "font" => {
            let b = load(&a[2]);
            let idx = a[3].parse().unwrap();
            let gs = font_gids(&b, idx);
            let nm = std::path::Path::new(&a[2]).file_stem().unwrap().to_string_lossy().to_string();
            let (v, pdf) = guarded(|| font_pdf(&b, idx, &gs));
            if let Some(p) = pdf { std::fs::write(format!("{}/f-{nm}-{idx}.pdf", a[4]), p).unwrap() }
            println!("{nm} [{idx}]\t{v}\tproof: {}", proof(&b, idx).map(|n| format!("pass ({n} glyphs)")).unwrap_or_else(|e| e.chars().take(110).collect()));
        }
        "share-font" => share::child(&a[2], &a[3], &a[4]),
        "share-fonts" => share::parent(&a[2], a[3].parse().unwrap(), &a[4], &a[5]),
        "fuzz" => fuzz(&a[2], a[3].parse().unwrap(), &a[4]),
        "geo" => geo(&a[2], &a[3]),
        "held" => held::main(&a[2], a[3].parse().unwrap()),
        "cost" => cost(&a[2], &a[3]),
        _ => panic!("?"),
    }
}

// Throwaway probe: can krilla be mdi-convert's PDF writer? See README.md.
use krilla::color::rgb;
use krilla::configure::{Archival, ConfigurationBuilder, Validator};
use krilla::geom::{PathBuilder, Point, Size, Transform};
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::{Document, SerializeSettings};
use skrifa::instance::{LocationRef, Size as FSize};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const W: f32 = 842.0;
const H: f32 = 595.0;

struct Face {
    data: Arc<Vec<u8>>,
}
impl Face {
    fn load(p: &Path) -> Face {
        Face { data: Arc::new(std::fs::read(p).unwrap_or_else(|e| panic!("{p:?}: {e}"))) }
    }
    fn krilla(&self) -> Font {
        Font::new(self.data.clone().into(), 0).expect("font")
    }
    fn fref(&self) -> FontRef<'_> {
        FontRef::new(&self.data).unwrap()
    }
}

/// One laid-out glyph: id, char, requested x (pt, relative to run start), natural advance (pt).
struct G {
    gid: u32,
    ch: char,
    x: f32,
    adv: f32, // requested advance to next glyph
    nat: f32, // natural advance
}

/// Lay out `text` glyph by glyph (1 char = 1 glyph; no shaping, as for EMF).
/// `scale`: factor on the natural advance. `pull`: (char index, pt) moves that glyph left by pt
/// (the previous advance shrinks, its own grows, so later glyphs stay put).
fn layout(f: &Face, text: &str, size: f32, scale: f32, pull: Option<(usize, f32)>) -> Vec<G> {
    let fr = f.fref();
    let upem = fr.head().unwrap().units_per_em() as f32;
    let cm = fr.charmap();
    let gm = fr.glyph_metrics(FSize::unscaled(), LocationRef::default());
    let mut gs: Vec<G> = Vec::new();
    let mut x = 0.0;
    for ch in text.chars() {
        let gid = cm.map(ch).unwrap_or_else(|| panic!("no glyph for {ch:?}"));
        let nat = gm.advance_width(gid).unwrap() / upem * size;
        gs.push(G { gid: gid.to_u32(), ch, x, adv: nat * scale, nat });
        x += nat * scale;
    }
    if let Some((i, d)) = pull {
        gs[i].x -= d;
        gs[i - 1].adv -= d;
        gs[i].adv += d;
    }
    gs
}

struct Run {
    face: usize,
    size: f32,
    x: f32,
    y: f32,
    text: String,
    glyphs: Vec<G>,
}

struct Scene {
    tri: krilla::geom::Path,
    curve: krilla::geom::Path,
    diamond: krilla::geom::Path,
    img: Vec<u8>, // 64x64 RGBA
    runs: Vec<Run>,
}

#[derive(Clone, Copy)]
enum Op { M(f32, f32), L(f32, f32), C(f32, f32, f32, f32, f32, f32), Z }
const TRI: &[Op] = &[Op::M(50.0, 50.0), Op::L(200.0, 50.0), Op::L(125.0, 150.0), Op::Z];
const CURVE: &[Op] = &[Op::M(250.0, 150.0), Op::C(300.0, 40.0, 380.0, 40.0, 430.0, 150.0)];
const DIAMOND: &[Op] = &[Op::M(600.0, 50.0), Op::L(670.0, 120.0), Op::L(600.0, 190.0), Op::L(530.0, 120.0), Op::Z];
fn kpath(ops: &[Op]) -> krilla::geom::Path {
    let mut pb = PathBuilder::new();
    for o in ops {
        match *o {
            Op::M(x, y) => pb.move_to(x, y),
            Op::L(x, y) => pb.line_to(x, y),
            Op::C(a, b, c, d, x, y) => pb.cubic_to(a, b, c, d, x, y),
            Op::Z => pb.close(),
        }
    }
    pb.finish().unwrap()
}
fn tspath(ops: &[Op]) -> ts::Path {
    let mut pb = ts::PathBuilder::new();
    for o in ops {
        match *o {
            Op::M(x, y) => pb.move_to(x, y),
            Op::L(x, y) => pb.line_to(x, y),
            Op::C(a, b, c, d, x, y) => pb.cubic_to(a, b, c, d, x, y),
            Op::Z => pb.close(),
        }
    }
    pb.finish().unwrap()
}

fn scene(faces: &[Face]) -> Scene {
    let mut img = Vec::new();
    for y in 0..64u32 {
        for x in 0..64u32 {
            img.extend_from_slice(&[(x * 4) as u8, (y * 4) as u8, 128, 255]);
        }
    }
    let s = "Hello Wörld";
    let a = "Café – Größe €";
    let mut runs = Vec::new();
    // 0: Liberation Sans natural advances
    runs.push(Run { face: 0, size: 18.0, x: 50.0, y: 380.0, text: s.into(), glyphs: layout(&faces[0], s, 18.0, 1.0, None) });
    // 1: Liberation Serif natural
    runs.push(Run { face: 1, size: 18.0, x: 50.0, y: 410.0, text: s.into(), glyphs: layout(&faces[1], s, 18.0, 1.0, None) });
    // 2: advances +30%, 'G' of Größe pulled left 5 pt
    let gi = a.chars().position(|c| c == 'G').unwrap();
    runs.push(Run { face: 0, size: 18.0, x: 50.0, y: 450.0, text: a.into(), glyphs: layout(&faces[0], a, 18.0, 1.3, Some((gi, 5.0))) });
    // 3: advances x2.5 so poppler reports one word per glyph; 'Y' pulled left 7 pt
    let b = "GLYPHS";
    runs.push(Run { face: 0, size: 18.0, x: 50.0, y: 490.0, text: b.into(), glyphs: layout(&faces[0], b, 18.0, 2.5, Some((2, 7.0))) });
    // 4: requested font missing -> Liberation Sans substituted
    let c = "Requested: Arial Narrow Missing; embedded: Liberation Sans";
    runs.push(Run { face: 0, size: 12.0, x: 50.0, y: 530.0, text: c.into(), glyphs: layout(&faces[0], c, 12.0, 1.0, None) });
    // 5: natural advances, non-ASCII sample, for an exact pdftotext round trip
    runs.push(Run { face: 0, size: 12.0, x: 50.0, y: 570.0, text: a.into(), glyphs: layout(&faces[0], a, 12.0, 1.0, None) });
    Scene {
        tri: kpath(TRI),
        curve: kpath(CURVE),
        diamond: kpath(DIAMOND),
        img,
        runs,
    }
}

fn fill(r: u8, g: u8, b: u8) -> Fill {
    Fill { paint: rgb::Color::new(r, g, b).into(), opacity: NormalizedF32::ONE, rule: FillRule::NonZero }
}

fn draw_krilla(sc: &Scene, faces: &[Face], s: &mut Surface) {
    s.set_stroke(None);
    s.set_fill(Some(fill(200, 50, 50)));
    s.draw_path(&sc.tri);
    s.set_fill(None);
    s.set_stroke(Some(Stroke {
        paint: rgb::Color::new(20, 40, 220).into(),
        width: 6.0,
        ..Default::default()
    }));
    s.draw_path(&sc.curve);
    s.set_stroke(None);
    // clip + fill
    s.push_clip_path(&sc.diamond, &FillRule::NonZero);
    s.set_fill(Some(fill(30, 160, 60)));
    let mut pb = PathBuilder::new();
    pb.push_rect(krilla::geom::Rect::from_xywh(500.0, 20.0, 200.0, 200.0).unwrap());
    s.draw_path(&pb.finish().unwrap());
    s.pop();
    // image 64x64 -> 128x128 pt at (50,200)
    s.push_transform(&Transform::from_translate(50.0, 200.0));
    let im = krilla::image::Image::from_rgba8(sc.img.clone(), 64, 64);
    s.draw_image(im, Size::from_wh(128.0, 128.0).unwrap());
    s.pop();
    // text
    s.set_fill(Some(fill(0, 0, 0)));
    for r in &sc.runs {
        let font = faces[r.face].krilla();
        let upem = faces[r.face].fref().head().unwrap().units_per_em() as f32;
        let _ = upem;
        let mut byte = 0;
        let glyphs: Vec<KrillaGlyph> = r
            .glyphs
            .iter()
            .map(|g| {
                let n = g.ch.len_utf8();
                let kg = KrillaGlyph::new(GlyphId::new(g.gid), g.adv / r.size, 0.0, 0.0, 0.0, byte..byte + n, None);
                byte += n;
                kg
            })
            .collect();
        s.draw_glyphs(Point::from_xy(r.x, r.y), &glyphs, font, &r.text, r.size, false);
    }
}

fn build_pdf(sc: &Scene, faces: &[Face], date: Option<DateTime>, validate: bool) -> Result<Vec<u8>, String> {
    let mut b = ConfigurationBuilder::new();
    if validate {
        b = b.set_validator(Validator::A(Archival::A2_U));
    }
    let cfg = b.finish().map_err(|e| format!("{e:?}"))?;
    let mut doc = Document::new_with(SerializeSettings { configuration: cfg, ..Default::default() });
    let mut md = Metadata::new()
        .creator("lumento RENEW 1.0".into())
        .producer("mdi-convert 0.1.0".into())
        .title("krilla probe".into());
    if let Some(d) = date {
        md = md.creation_date(d);
    }
    doc.set_metadata(md);
    let mut page = doc.start_page_with(PageSettings::from_wh(W, H).unwrap());
    let mut s = page.surface();
    draw_krilla(sc, faces, &mut s);
    s.finish();
    page.finish();
    doc.finish().map_err(|e| format!("{e:?}"))
}

// ---- tiny-skia ----
use tiny_skia as ts;
struct Pen(ts::PathBuilder, f32, f32, f32); // builder, origin x, baseline y, scale
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) { self.0.move_to(self.1 + x, self.2 - y) }
    fn line_to(&mut self, x: f32, y: f32) { self.0.line_to(self.1 + x, self.2 - y) }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) { self.0.quad_to(self.1 + a, self.2 - b, self.1 + x, self.2 - y) }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(self.1 + a, self.2 - b, self.1 + c, self.2 - d, self.1 + x, self.2 - y)
    }
    fn close(&mut self) { self.0.close() }
}

fn paint(r: u8, g: u8, b: u8) -> ts::Paint<'static> {
    let mut p = ts::Paint::default();
    p.set_color_rgba8(r, g, b, 255);
    p.anti_alias = true;
    p
}

fn render_ts(sc: &Scene, faces: &[Face], dpi: f32) -> ts::Pixmap {
    let k = dpi / 72.0;
    let (pw, ph) = ((W * k).round() as u32, (H * k).round() as u32);
    let mut pm = ts::Pixmap::new(pw, ph).unwrap();
    pm.fill(ts::Color::WHITE);
    let t = ts::Transform::from_scale(k, k);
    pm.fill_path(&tspath(TRI), &paint(200, 50, 50), ts::FillRule::Winding, t, None);
    let st = ts::Stroke { width: 6.0, ..Default::default() };
    pm.stroke_path(&tspath(CURVE), &paint(20, 40, 220), &st, t, None);
    // clip via mask
    let mut mask = ts::Mask::new(pw, ph).unwrap();
    mask.fill_path(&tspath(DIAMOND), ts::FillRule::Winding, true, t);
    pm.fill_rect(ts::Rect::from_xywh(500.0, 20.0, 200.0, 200.0).unwrap(), &paint(30, 160, 60), t, Some(&mask));
    // image
    let ip = ts::Pixmap::from_vec(sc.img.clone(), ts::IntSize::from_wh(64, 64).unwrap()).unwrap();
    let it = t.pre_translate(50.0, 200.0).pre_scale(2.0, 2.0);
    pm.draw_pixmap(0, 0, ip.as_ref(), &ts::PixmapPaint::default(), it, None);
    // text: glyph outlines via skrifa
    for r in &sc.runs {
        let fr = faces[r.face].fref();
        let og = fr.outline_glyphs();
        for g in &r.glyphs {
            let mut pen = Pen(ts::PathBuilder::new(), r.x + g.x, r.y, 1.0);
            og.get(skrifa::GlyphId::new(g.gid))
                .unwrap()
                .draw(DrawSettings::unhinted(FSize::new(r.size), LocationRef::default()), &mut pen)
                .unwrap();
            if let Some(p) = pen.0.finish() {
                pm.fill_path(&p, &paint(0, 0, 0), ts::FillRule::Winding, t, None);
            }
        }
    }
    pm
}

fn compare(a: &str, b: &str) {
    let a = ts::Pixmap::load_png(a).unwrap();
    let b = ts::Pixmap::load_png(b).unwrap();
    println!("sizes: {}x{} vs {}x{}", a.width(), a.height(), b.width(), b.height());
    let (w, h) = (a.width().min(b.width()), a.height().min(b.height()));
    let (mut diff, mut nonwhite_a, mut nonwhite_b) = (0u64, 0u64, 0u64);
    for y in 0..h {
        for x in 0..w {
            let pa = a.pixel(x, y).unwrap().demultiply();
            let pb = b.pixel(x, y).unwrap().demultiply();
            let (ca, cb) = ([pa.red(), pa.green(), pa.blue()], [pb.red(), pb.green(), pb.blue()]);
            if ca.iter().zip(&cb).any(|(p, q)| (*p as i32 - *q as i32).abs() > 32) {
                diff += 1;
            }
            if ca != [255; 3] { nonwhite_a += 1 }
            if cb != [255; 3] { nonwhite_b += 1 }
        }
    }
    let n = (w * h) as f64;
    println!("non-white pixels: tiny-skia {} ({:.2}%), pdftoppm {} ({:.2}%)", nonwhite_a, nonwhite_a as f64 / n * 100.0, nonwhite_b, nonwhite_b as f64 / n * 100.0);
    println!("differing >32 in any channel: {} of {} = {:.3}%", diff, w * h, diff as f64 / n * 100.0);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("compare") {
        return compare(&args[2], &args[3]);
    }
    let out = PathBuf::from(&args[1]);
    let fonts = PathBuf::from(&args[2]);
    let faces = [
        Face::load(&fonts.join("LiberationSans-Regular.ttf")),
        Face::load(&fonts.join("LiberationSerif-Regular.ttf")),
    ];
    let sc = scene(&faces);

    // main PDF: PDF/A-2u, zone-less creation date (krilla cannot express it; see README)
    let d_local = DateTime::new(2005).month(3).day(1).hour(10).minute(22).second(31);
    let d_off = DateTime::new(2026).month(11).day(22).hour(14).minute(5).second(9).utc_offset_hour(1).utc_offset_minute(0);
    std::fs::write(out.join("main.pdf"), build_pdf(&sc, &faces, Some(d_local), true).unwrap()).unwrap();
    std::fs::write(out.join("offset.pdf"), build_pdf(&sc, &faces, Some(d_off), true).unwrap()).unwrap();
    match build_pdf(&sc, &faces, None, true) {
        Ok(b) => { std::fs::write(out.join("nodate.pdf"), b).unwrap(); println!("nodate: krilla finish OK") }
        Err(e) => println!("nodate: krilla finish ERR {e}"),
    }
    // no validator, for comparing
    std::fs::write(out.join("plain.pdf"), build_pdf(&sc, &faces, Some(d_local), false).unwrap()).unwrap();

    // expected glyph positions
    let mut js = String::from("[\n");
    for (i, r) in sc.runs.iter().enumerate() {
        let chars: Vec<String> = r.glyphs.iter().map(|g| format!("[\"{}\",{:.4},{:.4}]", g.ch, r.x + g.x, g.nat)).collect();
        let _ = write!(js, "{{\"run\":{i},\"text\":\"{}\",\"y\":{},\"size\":{},\"glyphs\":[{}]}}{}\n", r.text, r.y, r.size, chars.join(","), if i + 1 < sc.runs.len() { "," } else { "" });
    }
    js.push(']');
    std::fs::write(out.join("expected.json"), js).unwrap();

    render_ts(&sc, &faces, 150.0).save_png(out.join("tiny-skia.png")).unwrap();
    println!("wrote {}", out.display());
}

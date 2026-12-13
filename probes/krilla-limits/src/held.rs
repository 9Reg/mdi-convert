// `held KIND N`: what krilla holds of N objects of one kind, by a counting allocator (bytes asked for, not resident).
// Prints: bytes held when the pages are done, the peak while `finish` runs, the PDF's bytes, each with the baseline (no object, same pages) taken off, and divided by N.
use super::*;
use krilla::paint::Pattern;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
pub struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { PEAK.fetch_max(LIVE.fetch_add(l.size(), Relaxed) + l.size(), Relaxed); System.alloc(l) }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { LIVE.fetch_sub(l.size(), Relaxed); System.dealloc(p, l) }
}
#[global_allocator]
static A: Counting = Counting;

/// The blank font of 0001 3d, its n glyphs and its name given.
fn blank(n: u16, nm: &str) -> Vec<u8> {
    let w = |v: &[i64], s: usize| -> Vec<u8> { v.iter().flat_map(|x| x.to_be_bytes()[8 - s..].to_vec()).collect() };
    let nmb: Vec<u8> = nm.encode_utf16().flat_map(|c| c.to_be_bytes()).collect();
    let mut t: Vec<(&[u8; 4], Vec<u8>)> = vec![];
    t.push((b"cmap", [w(&[0, 1, 3, 1], 2), w(&[12], 4), w(&[4, 24, 0, 2, 2, 0, 0, 0xFFFF, 0, 0xFFFF, 1, 0], 2)].concat()));
    t.push((b"glyf", vec![0; 4]));
    t.push((b"head", [w(&[0x10000, 0x10000, 0, 0x5F0F3CF5], 4), w(&[3, 1000], 2), w(&[0, 0], 8), w(&[0, -200, 500, 800, 0, 8, 2, 0, 0], 2)].concat()));
    t.push((b"hhea", [w(&[0x10000], 4), w(&[800, -200, 0, 500, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1], 2)].concat()));
    t.push((b"hmtx", [w(&[500, 0], 2), vec![0; 2 * (n as usize - 1)]].concat()));
    t.push((b"loca", vec![0; 2 * (n as usize + 1)]));
    t.push((b"maxp", [w(&[0x10000], 4), w(&[n as i64, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0], 2)].concat()));
    t.push((b"name", [w(&[0, 1, 18, 3, 1, 0x409, 6, nmb.len() as i64, 0], 2), nmb].concat()));
    t.push((b"post", w(&[0x30000, 0, 0, 0, 0, 0, 0, 0], 4)));
    t[8].1[8..12].copy_from_slice(&[0xFF, 0x9C, 0, 50]);
    let mut out = w(&[1, 0, 9, 128, 3, 16], 2);
    let mut off = 12 + 16 * 9;
    for (tag, d) in &t { out.extend(*tag); out.extend(w(&[0, off, d.len() as i64], 4)); off += d.len().div_ceil(4) as i64 * 4; }
    for (_, d) in &t { out.extend(d); out.resize(out.len().div_ceil(4) * 4, 0); }
    out
}

fn px(i: usize, alpha: bool) -> Image {
    let b = (i as u32).to_le_bytes();
    Image::from_custom(Img { w: 2, h: 1, rgb: true, c: vec![b[0], b[1], b[2], 1, 2, 3].into(), a: alpha.then(|| vec![b[3], b[0]].into()) }, false).unwrap()
}

/// N objects, `per` a page.
fn build(kind: &str, n: usize, per: usize, on: bool) -> Document {
    let mut d = doc();
    let mut rest = n;
    let mut k = 0usize;
    let one = kf(&blank(1000, "One"));
    let mut big = vec![];
    while rest > 0 {
        let m = per.min(rest);
        rest -= m;
        let mut p = d.start_page_with(PageSettings::from_wh(595.0, 842.0).unwrap());
        let mut s = p.surface();
        if on {
            s.set_fill(Some(black()));
            if kind == "glyphs" { // distinct glyphs of 65534-glyph fonts, one page a font
                let f = kf(&blank(65535, &format!("F{k}")));
                let t: Vec<(u32, String)> = (1..=m as u32).map(|g| (g, char::from_u32(0x4e00 + g % 20000).unwrap().to_string())).collect();
                let gs: Vec<(u32, &str)> = t.iter().map(|x| (x.0, x.1.as_str())).collect();
                for c in gs.chunks(1000) { run(&mut s, &f, 1.0, 1.0, 1.0, 0.5, c) }
                big.push(f);
            }
            if kind == "draws" { for c in 0..m / 1000 { let gs: Vec<(u32, &str)> = (0..1000).map(|g| (1 + g % 999, "a")).collect(); run(&mut s, &one, c as f32, 1.0, 1.0, 0.123456 + c as f32 * 0.001, &gs) } }
            let mut r = 88172645463325252u64 + k as u64; // noise no deflater shrinks
            let mut noise = || { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r };
            if kind == "bigimage" { // m bytes of noise
                let c: Vec<u8> = (0..m).map(|_| noise() as u8).collect();
                let im = Image::from_custom(Img { w: m as u32, h: 1, rgb: false, c: c.into(), a: None }, false).unwrap();
                s.draw_image(im, Size::from_wh(9.0, 9.0).unwrap());
            }
            if kind == "bigcontent" { for _ in 0..m { s.draw_path(&rect((noise() % 1_000_000) as f32 / 1e3, (noise() % 1_000_000) as f32 / 1e3, (noise() % 100_000) as f32 / 1e3 + 1.0, (noise() % 100_000) as f32 / 1e3 + 1.0)) } }
            for i in 0..m {
                let id = k * per + i;
                let (x, y) = ((id % 500) as f32 + 0.123, (id / 500 % 800) as f32 + 0.456);
                match kind {
                    "image" => s.draw_image(px(id, false), Size::from_wh(1.5, 1.5).unwrap()),
                    "alpha" => s.draw_image(px(id, true), Size::from_wh(1.5, 1.5).unwrap()),
                    "same" => s.draw_image(px(0, false), Size::from_wh(1.5, 1.5).unwrap()),
                    "blend" => { s.push_blend_mode(BlendMode::Multiply); s.draw_path(&rect(x, y, 3.0, 2.0)); s.pop() }
                    "opacity" => { s.set_fill(Some(Fill { opacity: NormalizedF32::new((id % 200_000) as f32 / 200_000.0).unwrap(), ..black() })); s.draw_path(&rect(x, y, 3.0, 2.0)) }
                    "path" => s.draw_path(&rect(x, y, 3.0, 2.0)),
                    "clip" => { s.push_clip_path(&rect(x, y, 5.0, 5.0), &FillRule::NonZero); s.draw_path(&rect(x, y, 3.0, 2.0)); s.pop() }
                    "text" => run(&mut s, &one, x, y, 7.0, 0.5, &[(1 + (id % 900) as u32, "a")]),
                    "font" => { let f = kf(&blank(3, &format!("G{id}"))); run(&mut s, &f, x, y, 7.0, 0.5, &[(1, "a")]); big.push(f) }
                    "pattern" => {
                        let mut sb = s.stream_builder();
                        { let mut q = sb.surface(); q.set_fill(Some(black())); q.draw_path(&rect(id as f32 / 1e5, 0.0, 1.0, 1.0)); q.finish(); }
                        let st = sb.finish();
                        let p = Pattern { stream: st, transform: Transform::from_translate(id as f32 / 1000.0, 0.0), width: 8.0, height: 8.0 };
                        s.set_fill(Some(Fill { paint: p.into(), opacity: NormalizedF32::ONE, rule: FillRule::NonZero }));
                        s.draw_path(&rect(x, y, 3.0, 2.0));
                    }
                    "mask" => {
                        let mut sb = s.stream_builder();
                        { let mut q = sb.surface(); q.set_fill(Some(black())); q.draw_path(&rect(id as f32 / 1e5, 0.0, 1.0, 1.0)); q.finish(); }
                        let st = sb.finish();
                        s.push_mask(Mask::new(st, MaskType::Luminosity)); s.draw_path(&rect(x, y, 3.0, 2.0)); s.pop()
                    }
                    "page" | "glyphs" | "draws" | "bigimage" | "bigcontent" => {}
                    _ => panic!("?"),
                }
            }
        }
        s.finish();
        p.finish();
        k += 1;
    }
    std::mem::forget(big);
    d
}
fn measure(kind: &str, n: usize, per: usize, on: bool) -> (usize, usize, usize, u128) {
    let l0 = LIVE.load(Relaxed);
    let t = Instant::now();
    let d = build(kind, n, per, on);
    let live = LIVE.load(Relaxed) - l0;
    PEAK.store(LIVE.load(Relaxed), Relaxed);
    let pdf = d.finish().unwrap();
    (live, PEAK.load(Relaxed) - l0, pdf.len(), t.elapsed().as_millis())
}
pub fn main(kind: &str, n: usize) {
    let per = match kind { "page" => 1, "glyphs" => 65534, "draws" => 100_000, "bigimage" => 5_000_000, "bigcontent" => 100_000, _ => 1000 };
    let (a, b, c, ms) = measure(kind, n, per, true);
    let (x, y, z, _) = if kind == "page" { (0, 0, 0, 0) } else { measure(kind, n, per, false) };
    let f = |v: usize, w: usize| (v as f64 - w as f64) / n as f64;
    println!("{kind:8} n {n:8}  held {:9.1}  peak in finish {:9.1}  pdf {:9.1}  a piece; {ms} ms", f(a, x), f(b, y), f(c, z));
}

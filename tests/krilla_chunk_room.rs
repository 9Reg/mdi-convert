//! A stream's chunk is made with room for the stream (spec 0001 §8, "The chunk's second half"), so it
//! is never grown with the stream in it. Every request of the program is counted, so this file holds
//! one test only (its last part is a font again, with a map longer than the font).

#[path = "common/pdf.rs"]
mod reader;

use krilla::color::luma;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Pattern};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::{Document, SerializeSettings};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

/// The largest request, new or grown, and the largest grown one.
static MOST: AtomicUsize = AtomicUsize::new(0);
static GROWN: AtomicUsize = AtomicUsize::new(0);
/// The size that each grown buffer had, the first LOG of them, so that a buffer can be told by its size.
const LOG: usize = 1 << 16;
static GREW: AtomicUsize = AtomicUsize::new(0);
static FROM: [AtomicUsize; LOG] = [const { AtomicUsize::new(0) }; LOG];

struct Counting;

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        MOST.fetch_max(layout.size(), SeqCst);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        MOST.fetch_max(new, SeqCst);
        GROWN.fetch_max(new, SeqCst);
        let at = GREW.fetch_add(1, SeqCst);
        if at < LOG {
            FROM[at].store(layout.size(), SeqCst);
        }
        unsafe { System.realloc(ptr, layout, new) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// What `f` asks for at most, and what it grows a buffer to at most.
fn asked(f: impl FnOnce()) -> (usize, usize) {
    MOST.store(0, SeqCst);
    GROWN.store(0, SeqCst);
    GREW.store(0, SeqCst);
    f();
    (MOST.load(SeqCst), GROWN.load(SeqCst))
}

/// Was a buffer of exactly `size` bytes grown during the last `asked`?
fn was_grown_from(size: usize) -> bool {
    let n = GREW.load(SeqCst).min(LOG);
    FROM[..n].iter().any(|f| f.load(SeqCst) == size)
}

/// Content streams are written as they are, so that no deflater's buffer is in the way.
fn document() -> Document {
    Document::new_with(SerializeSettings {
        compress_content_streams: false,
        ..Default::default()
    })
}

/// Over 1 MB of content.
fn much(s: &mut Surface) {
    let mut b = PathBuilder::new();
    for i in 0..30_000 {
        let at = i as f32 / 7.0;
        b.push_rect(Rect::from_xywh(at, at, 3.3333, 4.4444).unwrap());
    }
    s.draw_path(&b.finish().unwrap());
}

fn on_a_page(d: &mut Document, f: impl FnOnce(&mut Surface)) {
    let mut p = d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap());
    let mut s = p.surface();
    f(&mut s);
    s.finish();
    p.finish();
}

#[derive(Hash, Clone)]
struct Noise(Vec<u8>, Vec<u8>);

impl CustomImage for Noise {
    fn color_channel(&self) -> &[u8] {
        &self.0
    }
    fn alpha_channel(&self) -> Option<&[u8]> {
        Some(&self.1)
    }
    fn bits_per_component(&self) -> BitsPerComponent {
        BitsPerComponent::Eight
    }
    fn size(&self) -> (u32, u32) {
        (1000, 1000)
    }
    fn icc_profile(&self) -> Option<&[u8]> {
        None
    }
    fn color_space(&self) -> ImageColorspace {
        ImageColorspace::Luma
    }
}

const GLYPHS: u16 = 4000;
const CHARS: usize = 40; // of text for a glyph, three bytes each

/// A page with one glyph run: glyph i + 1 of the font for the CHARS characters of `text` at i.
fn with_text(font: Font, text: &str) -> Document {
    let glyphs: Vec<_> = (0..GLYPHS as usize)
        .map(|i| {
            let id = GlyphId::new(i as u32 + 1);
            let n = 3 * CHARS;
            KrillaGlyph::new(id, 0.5, 0.0, 0.0, 0.0, n * i..n * (i + 1), None)
        })
        .collect();
    let mut d = document();
    on_a_page(&mut d, |s| {
        s.set_fill(Some(Fill {
            paint: luma::Color::black().into(),
            ..Default::default()
        }));
        s.draw_glyphs(Point::from_xy(0.0, 9.0), &glyphs, font, text, 9.0, false);
    });
    d
}

#[test]
fn a_chunk_is_never_grown_with_its_stream_in_it() {
    const MB: usize = 1_000_000;
    let small = MB / 10;

    // An image and its mask, one chunk for both.
    let noise = reader::ttf(2, 60_000, 1000, "n").repeat(9);
    let image = Noise(noise[..MB].to_vec(), noise[7..MB + 7].to_vec());
    let image = Image::from_custom(image, false).unwrap();
    on_a_page(&mut document(), |s| {
        let size = Size::from_wh(50.0, 50.0).unwrap();
        let (most, grown) = asked(|| s.draw_image(image, size));
        assert!((2 * MB * 9 / 10..3 * MB).contains(&most), "image: {most}");
        assert!(grown < small, "image: {grown}");
    });

    // A page's content.
    let mut d = document();
    let mut p = d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap());
    let mut s = p.surface();
    much(&mut s);
    s.finish();
    let (most, grown) = asked(|| p.finish());
    assert!((MB..3 * MB).contains(&most), "page: {most}");
    assert!(grown < small, "page: {grown}");

    // An empty page asks for little.
    let mut d = document();
    let p = d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap());
    let (most, _) = asked(|| p.finish());
    assert!(most < 8192, "empty page: {most}");

    // A form (the group's content).
    on_a_page(&mut document(), |s| {
        s.push_isolated();
        much(s);
        let (most, grown) = asked(|| s.pop());
        assert!((MB..3 * MB).contains(&most), "form: {most}");
        assert!(grown < small, "form: {grown}");
    });

    // A pattern's cell.
    on_a_page(&mut document(), |s| {
        let mut b = s.stream_builder();
        let mut inner = b.surface();
        much(&mut inner);
        inner.finish();
        let cell = Pattern {
            stream: b.finish(),
            transform: Transform::identity(),
            width: 9.0,
            height: 9.0,
        };
        s.set_fill(Some(Fill {
            paint: cell.into(),
            opacity: NormalizedF32::ONE,
            ..Default::default()
        }));
        let mut b = PathBuilder::new();
        b.push_rect(Rect::from_xywh(0.0, 0.0, 9.0, 9.0).unwrap());
        let path = b.finish().unwrap();
        let (most, grown) = asked(|| s.draw_path(&path));
        assert!((MB..3 * MB).contains(&most), "pattern: {most}");
        assert!(grown < small, "pattern: {grown}");
    });

    // A font's subset of about 0.8 MB compressed and a ToUnicode map of 0.7 MB, at the document's end.
    // There other buffers are grown too, and the file's is asked for at 1.1 times the sum, so the bound
    // lies under what the chunk would be doubled to (2.9 MB).
    let font = reader::ttf(GLYPHS + 1, 190, 1000, "Made");
    let one = |c: char| c.to_string().repeat(CHARS);
    let text: String = ('\u{4e00}'..).take(GLYPHS as usize).map(one).collect();
    let d = with_text(Font::new(font.into(), 0).unwrap(), &text);
    let (most, _) = asked(|| drop(d.finish().unwrap()));
    assert!((MB..22 * small).contains(&most), "font: {most}");

    // The same with a ToUnicode map that is longer than the font (compressed): the chunk of the two
    // streams has room for both, so the buffer that would have the font's length and 1024 bytes is never
    // grown. (The bound above cannot tell: the map's own buffers are larger than the chunk.)
    let font = reader::ttf(GLYPHS + 1, 0, 1000, "Made");
    let mut r = 88172645463325252u64;
    let text: String = (0..GLYPHS as usize * CHARS)
        .map(|_| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            char::from_u32(0x4e00 + (r % 20_000) as u32).unwrap()
        })
        .collect();
    let d = with_text(Font::new(font.into(), 0).unwrap(), &text);
    let mut bytes = vec![];
    asked(|| bytes = d.finish().unwrap());
    let p = reader::Pdf::parse(bytes);
    // The map is not deflated here (content streams are left as they are); the font is.
    let flate = p.having("/Filter/FlateDecode");
    let font = flate.iter().map(|o| o.stream.len()).max().unwrap();
    let map = p.only("/Type/CMap").stream.len();
    assert!(
        map > 5 * font,
        "the map {map} is not much longer than the font {font}"
    );
    assert!(
        !was_grown_from(font + 1024),
        "a chunk with room for the font only"
    );
}

//! What vendor/krilla-0.8.2.patch adds (spec 0001 §9), read back from the finished PDF's bytes. The
//! PDF/A-2u validator of krilla is on wherever the test does not need it off.

#[path = "common/pdf.rs"]
mod reader;

use flate2::{Compression, write::ZlibEncoder};
use krilla::color::{luma, rgb};
use krilla::configure::{Archival, ConfigurationBuilder, PdfVersion, Validator};
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::{
    BitsPerComponent, CustomImage, EncodedFormat, EncodedImageError, Image, ImageColorspace,
    Stencil,
};
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, LinearGradient, Paint, Pattern, SpreadMethod, Stop};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::{Document, SerializeSettings};
use reader::{Pdf, ttf};
use std::io::Write;

/// PDF/A-2u, with content streams left readable.
fn settings() -> SerializeSettings {
    SerializeSettings {
        configuration: ConfigurationBuilder::new()
            .set_validator(Validator::A(Archival::A2_U))
            .finish()
            .unwrap(),
        compress_content_streams: false,
        ..Default::default()
    }
}

fn noon() -> DateTime {
    DateTime::new(2026).month(11).day(24).hour(12)
}

fn document(settings: SerializeSettings, pages: usize, draw: impl Fn(&mut Surface)) -> Pdf {
    let mut d = Document::new_with(settings);
    d.set_metadata(Metadata::new().title("t".into()).creation_date(noon()));
    for _ in 0..pages {
        let mut p = d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap());
        let mut s = p.surface();
        draw(&mut s);
        s.finish();
        p.finish();
    }
    Pdf::parse(d.finish().expect("a valid PDF/A"))
}

fn pdf(draw: impl Fn(&mut Surface)) -> Pdf {
    document(settings(), 1, draw)
}

fn zlib(raw: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::new(6));
    e.write_all(raw).unwrap();
    e.finish().unwrap()
}

/// Filter bytes 1 (Sub) and 0, so that a stream inflated and filtered again would differ.
const RGB: [u8; 20] = [
    1, 9, 8, 7, 1, 1, 1, 2, 2, 2, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255,
];
const GREY: [u8; 8] = [1, 10, 1, 1, 0, 30, 20, 10];
/// 9 columns: two bytes a row.
const BITS: [u8; 4] = [0b1010_1010, 0x80, 0x55, 0];

fn encoded(raw: &[u8], w: u32, h: u32, f: EncodedFormat) -> Image {
    Image::from_encoded(zlib(raw).into(), w, h, f, raw.len() as u64).unwrap()
}

fn stencil() -> Stencil {
    Stencil::from_encoded(zlib(&BITS).into(), 9, 2, 4).unwrap()
}

fn size() -> Size {
    Size::from_wh(40.0, 20.0).unwrap()
}

fn fill(paint: impl Into<Paint>, opacity: f32) -> Option<Fill> {
    Some(Fill {
        paint: paint.into(),
        opacity: NormalizedF32::new(opacity).unwrap(),
        ..Default::default()
    })
}

fn red() -> Paint {
    rgb::Color::new(200, 0, 0).into()
}

/// The rectangle that a stencil of `size()` covers.
fn rect() -> krilla::geom::Path {
    let mut b = PathBuilder::new();
    b.push_rect(Rect::from_xywh(0.0, 0.0, 40.0, 20.0).unwrap());
    b.finish().unwrap()
}

#[derive(Hash, Clone)]
struct Custom(BitsPerComponent, ImageColorspace);

impl CustomImage for Custom {
    fn color_channel(&self) -> &[u8] {
        &[0; 3]
    }
    fn alpha_channel(&self) -> Option<&[u8]> {
        None
    }
    fn bits_per_component(&self) -> BitsPerComponent {
        self.0
    }
    fn size(&self) -> (u32, u32) {
        match self.1 {
            ImageColorspace::Rgb => (1, 1),
            _ => (3, 1),
        }
    }
    fn icc_profile(&self) -> Option<&[u8]> {
        None
    }
    fn color_space(&self) -> ImageColorspace {
        self.1
    }
}

#[test]
fn an_encoded_image_is_written_as_it_is() {
    use EncodedFormat::*;
    for (raw, w, format, colors, bits) in [
        (&RGB[..], 3, Rgb8, 3, 8),
        (&GREY[..], 3, Luma8, 1, 8),
        (&BITS[..], 9, Luma1, 1, 1),
    ] {
        let space = match format {
            Rgb8 => ImageColorspace::Rgb,
            _ => ImageColorspace::Luma,
        };
        let p = pdf(|s| {
            s.draw_image(encoded(raw, w, 2, format), size());
            let own = Image::from_custom(Custom(BitsPerComponent::Eight, space), false);
            s.draw_image(own.unwrap(), size());
        });
        let images = p.having("/Subtype/Image");
        assert_eq!(images.len(), 2, "{format:?}");
        let (i, own) = (images[0], images[1]);
        assert_eq!(i.stream, zlib(raw), "{format:?}");
        assert_eq!(i.get("/Filter"), "/FlateDecode");
        assert_eq!(i.get("/Width"), w.to_string());
        assert_eq!(i.get("/Height"), "2");
        let parms = match format {
            Luma1 => String::new(),
            _ => format!("<</Predictor 15/Colors {colors}/BitsPerComponent {bits}/Columns {w}>>"),
        };
        assert_eq!(i.get("/DecodeParms"), parms);
        assert!(i.dict.contains(&format!("/BitsPerComponent {bits}")));
        assert!(i.get("/ColorSpace").ends_with(" R"), "{}", i.dict);
        assert_eq!(i.get("/ColorSpace"), own.get("/ColorSpace"), "krilla's own");
        for absent in ["/Interpolate", "/SMask", "/ImageMask", "/Decode["] {
            assert!(!i.dict.contains(absent), "{absent}: {}", i.dict);
        }
    }
}

#[test]
fn a_stencil_is_an_image_mask_in_the_fill_color() {
    let p = pdf(|s| {
        s.set_fill(fill(red(), 1.0));
        s.draw_stencil(stencil(), size());
    });
    let i = p.only("/Subtype/Image");
    assert_eq!(i.stream, zlib(&BITS));
    assert_eq!(i.get("/ImageMask"), "true");
    assert_eq!(i.get("/Decode"), "[1 0]");
    assert_eq!(i.get("/BitsPerComponent"), "1");
    for absent in ["/ColorSpace", "/Interpolate", "/DecodeParms", "/SMask"] {
        assert!(!i.dict.contains(absent), "{absent}: {}", i.dict);
    }
    assert!(p.having("/N 1").is_empty(), "no grey profile for a stencil");
    let c = p.content();
    let want = " 0.78431374 0 0 scn 40 0 0 -20 0 20 cm/x0 Do";
    assert!(c.contains(want), "{c}");
    assert!(!c.contains(" gs"), "opaque: {c}");
    assert_eq!(stencil().size(), (9, 2));
}

#[test]
fn a_stencil_without_a_fill_is_black() {
    let p = pdf(|s| s.draw_stencil(stencil(), size()));
    assert!(p.content().contains(" cs 0 scn"), "{}", p.content());
}

#[test]
fn the_opacity_of_a_stencil() {
    let p = pdf(|s| {
        s.set_fill(fill(red(), 0.5));
        s.draw_stencil(stencil(), size());
    });
    assert!(p.content().contains(" gs"));
    assert_eq!(p.only("/ca ").get("/ca"), "0.5");
}

fn pattern(s: &mut Surface) -> Paint {
    let mut b = s.stream_builder();
    let mut inner = b.surface();
    inner.draw_path(&rect());
    inner.finish();
    Pattern {
        stream: b.finish(),
        transform: Transform::from_translate(3.0, 4.0),
        width: 8.0,
        height: 8.0,
    }
    .into()
}

fn gradient() -> Paint {
    let stop = |at, opacity| Stop {
        offset: NormalizedF32::new(at).unwrap(),
        color: rgb::Color::new(1, 2, 3).into(),
        opacity: NormalizedF32::new(opacity).unwrap(),
    };
    LinearGradient {
        x1: 0.0,
        y1: 0.0,
        x2: 40.0,
        y2: 0.0,
        transform: Transform::identity(),
        spread_method: SpreadMethod::Pad,
        stops: vec![stop(0.0, 1.0), stop(1.0, 0.25)],
        anti_alias: false,
    }
    .into()
}

#[test]
fn a_pattern_lies_under_a_stencil_as_under_a_path() {
    for opacity in [1.0, 0.5] {
        let p = pdf(|s| {
            s.push_transform(&Transform::from_translate(7.0, 5.0));
            let paint = pattern(s);
            s.set_fill(fill(paint, opacity));
            s.draw_path(&rect());
            s.draw_stencil(stencil(), size());
            s.pop();
        });
        // One object for both: same matrix, same opacity inside the pattern.
        p.only("/PatternType 1");
        assert!(!p.content().contains(" gs"), "{}", p.content());
    }
}

#[test]
fn a_gradient_lies_under_a_stencil_as_under_a_path() {
    let count = |both: bool| {
        let p = pdf(|s| {
            s.set_fill(fill(gradient(), 1.0));
            s.draw_path(&rect());
            if both {
                s.draw_stencil(stencil(), size());
            }
        });
        (
            p.having("/PatternType 2").len(),
            p.having("/Type/Mask").len(),
        )
    };
    assert_eq!(count(false), (1, 1));
    assert_eq!(count(true), (1, 1));
}

#[test]
fn a_group_covers_its_stencil() {
    let p = pdf(|s| {
        s.push_isolated();
        s.draw_stencil(stencil(), size());
        s.pop();
    });
    assert_eq!(p.only("/Subtype/Form").get("/BBox"), "[0 0 40 20]");
}

#[test]
fn images_are_told_apart_and_shared() {
    use EncodedFormat::*;
    let data = zlib(&BITS);
    let image = |w, h, f, len| Image::from_encoded(data.clone().into(), w, h, f, len).unwrap();
    let one = image(9, 2, Luma1, 4);
    assert_eq!(one, image(9, 2, Luma1, 4));
    assert_ne!(one, image(10, 2, Luma1, 4), "width");
    assert_ne!(one, image(9, 3, Luma1, 6), "height");
    assert_ne!(one, image(9, 2, Luma8, 20), "format");
    assert_ne!(one, encoded(&[1, 2, 3, 4], 9, 2, Luma1), "data");

    let p = document(settings(), 2, |s| s.draw_image(one.clone(), size()));
    assert_eq!(p.having("/Type/Page/").len(), 2);
    p.only("/Subtype/Image");

    let p = pdf(|s| {
        s.draw_image(one.clone(), size());
        s.draw_stencil(stencil(), size());
        s.draw_stencil(stencil(), size());
    });
    assert_eq!(p.having("/Subtype/Image").len(), 2, "a stencil is no image");
}

#[test]
fn the_parameters_follow_the_filters() {
    let mut ascii = settings();
    ascii.ascii_compatible = true;
    let p = document(ascii, 1, |s| {
        s.draw_image(encoded(&GREY, 3, 2, EncodedFormat::Luma8), size())
    });
    let i = p.only("/Subtype/Image");
    assert_eq!(i.get("/Filter"), "[/ASCIIHexDecode/FlateDecode]");
    assert_eq!(
        i.get("/DecodeParms"),
        "[null<</Predictor 15/Colors 1/BitsPerComponent 8/Columns 3>>]"
    );
}

#[test]
fn one_bit_needs_an_encoded_image_but_no_newer_pdf() {
    let custom = Custom(BitsPerComponent::One, ImageColorspace::Luma);
    assert!(Image::from_custom(custom, false).is_err());
    let old = SerializeSettings {
        configuration: ConfigurationBuilder::new()
            .with_version(PdfVersion::Pdf14)
            .finish()
            .unwrap(),
        ..Default::default()
    };
    let p = document(old, 1, |s| {
        s.draw_image(encoded(&BITS, 9, 2, EncodedFormat::Luma1), size())
    });
    p.only("/Subtype/Image");
}

#[test]
fn what_from_encoded_refuses() {
    use EncodedFormat::*;
    use EncodedImageError::*;
    let new = |data: &[u8], w, h, f, len| {
        let image = Image::from_encoded(data.to_vec().into(), w, h, f, len).map(|_| ());
        if f == Luma1 {
            let s = Stencil::from_encoded(data.to_vec().into(), w, h, len).map(|_| ());
            assert_eq!(s, image, "a stencil is checked the same");
        }
        image
    };
    let good = zlib(&BITS);
    const MAX: u32 = i32::MAX as u32;
    assert_eq!(new(&good, 9, 2, Luma1, 4), Ok(()));

    for (w, h) in [(0, 2), (9, 0), (MAX + 1, 2), (9, MAX + 1)] {
        assert_eq!(new(&good, w, h, Luma1, 4), Err(Size), "{w} {h}");
    }
    // The largest sides are no error of size, and do not overflow.
    let most = u64::from(MAX) * (3 * u64::from(MAX) + 1);
    assert_eq!(new(&good, MAX, MAX, Rgb8, 4), Err(DecodedLength(most)));

    for (w, f, right) in [(9, Luma1, 4), (8, Luma1, 2), (9, Luma8, 20), (9, Rgb8, 56)] {
        assert_eq!(new(&good, w, 2, f, right), Ok(()), "{f:?}");
        for wrong in [right - 1, right + 1] {
            let e = Err(DecodedLength(right));
            assert_eq!(new(&good, w, 2, f, wrong), e, "{f:?}");
        }
    }

    // Each header has one thing wrong, its check bits (a multiple of 31) included in the others.
    for bad in [
        &[][..],
        &[0x78],
        &[0x77, 0x85], // not deflate
        &[0x88, 0x1c], // a window of 64 KiB
        &[0x78, 0x9d], // the check bits
        &[0x78, 0xbb], // a preset dictionary
    ] {
        assert_eq!(new(bad, 9, 2, Luma1, 4), Err(Header), "{bad:x?}");
    }
    assert_eq!(new(&[0x78, 0x9c], 9, 2, Luma1, 4), Ok(()));

    // 1032 bytes for a byte, at most.
    let row = |data: &[u8], len: u32| new(data, len * 8, 1, Luma1, u64::from(len));
    assert_eq!(row(&[0x78, 0x9c], 2064), Ok(()));
    assert_eq!(row(&[0x78, 0x9c], 2065), Err(TooShort));

    // One byte more than a PDF stream can have here; the memory is asked for, not touched.
    let mut long = vec![0u8; i32::MAX as usize + 1];
    long[..2].copy_from_slice(&[0x78, 0x9c]);
    let e = Image::from_encoded(long.into(), 9, 2, Luma1, 4);
    assert_eq!(e.unwrap_err(), TooLong);
}

fn dated(m: Metadata) -> Pdf {
    let mut d = Document::new_with(settings());
    d.set_metadata(m);
    d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap())
        .finish();
    Pdf::parse(d.finish().unwrap())
}

/// Created, modified, saved and converted must be what is given here; Info must say the same.
fn assert_dates(p: &Pdf, info: [&str; 2], xmp: [&str; 2]) {
    let i = p.only("/CreationDate");
    assert_eq!(i.get("/CreationDate"), format!("({})", info[0]));
    assert_eq!(i.get("/ModDate"), format!("({})", info[1]));
    let x = String::from_utf8(p.only("/Subtype/XML").stream.clone()).unwrap();
    for (tag, want) in [("xmp:CreateDate", xmp[0]), ("xmp:ModifyDate", xmp[1])] {
        assert!(x.contains(&format!("<{tag}>{want}</{tag}>")), "{tag}: {x}");
    }
    let when: Vec<_> = x.split("<stEvt:when>").skip(1).collect();
    assert_eq!(when.len(), 2);
    for (w, want) in when.iter().zip(xmp) {
        assert!(w.starts_with(&format!("{want}<")), "{want}: {w}");
    }
}

#[test]
fn dates() {
    let zoned = noon().day(25).utc_offset_hour(-3).utc_offset_minute(30);
    let local = noon().without_utc_offset();
    let (z, l) = ("D:20261124120000Z", "D:20261124120000");
    let (xz, xl) = ("2026-11-24T12:00:00Z", "2026-11-24T12:00:00");
    let (m, xm) = ("D:20261125120000-03'30", "2026-11-25T12:00:00-03:30");
    let new = Metadata::new;

    let p = dated(new().creation_date(noon()));
    assert_dates(&p, [z, z], [xz, xz]);
    let p = dated(new().creation_date(noon()).modification_date(zoned));
    assert_dates(&p, [z, m], [xz, xm]);
    let p = dated(new().creation_date(local).modification_date(zoned));
    assert_dates(&p, [l, m], [xl, xm]);
    let p = dated(new().creation_date(local));
    assert_dates(&p, [l, l], [xl, xl]);

    // The last call counts.
    assert_eq!(zoned.without_utc_offset(), local.day(25));
    assert_eq!(local.utc_offset_hour(0), noon().utc_offset_hour(0));
}

#[test]
fn a_modification_date_alone() {
    let finish = |s: SerializeSettings| {
        let mut d = Document::new_with(s);
        d.set_metadata(Metadata::new().modification_date(noon()));
        d.start_page().finish();
        d.finish()
    };
    let e = finish(settings()).expect_err("PDF/A needs the created date");
    assert!(format!("{e:?}").contains("MissingDocumentDate"), "{e:?}");

    let p = Pdf::parse(finish(SerializeSettings::default()).unwrap());
    let i = p.only("/ModDate");
    assert_eq!(i.get("/ModDate"), "(D:20261124120000Z)");
    assert_eq!(i.get("/CreationDate"), "");
    let x = p.only("/Subtype/XML");
    let x = String::from_utf8_lossy(&x.stream);
    assert!(x.contains("<xmp:ModifyDate>2026-11-24T12:00:00Z<"));
    assert!(!x.contains("xmp:CreateDate"));
}

fn text(s: &mut Surface, font: &Font) {
    let glyph = KrillaGlyph::new(GlyphId::new(1), 0.5, 0.0, 0.0, 0.0, 0..1, None);
    let at = Point::from_xy(10.0, 50.0);
    s.draw_glyphs(at, &[glyph], font.clone(), "a", 10.0, false);
}

#[test]
fn a_long_name_is_cut_at_a_character() {
    // Two bytes a character, and krilla keeps at most 109 bytes: 54 characters.
    let font = Font::new(ttf(2, 8, 1000, &"é".repeat(100)).into(), 0).unwrap();
    let p = pdf(|s| text(s, &font));
    let name = p.only("/FontFile2").get("/FontName").to_string();
    assert!(
        name.ends_with(&format!("+{}", "#C3#A9".repeat(54))),
        "{name}"
    );
}

#[test]
fn a_font_without_a_box_is_an_error() {
    let font = Font::new(ttf(2, 8, 0, "Made").into(), 0).unwrap();
    let mut d = Document::new_with(settings());
    d.set_metadata(Metadata::new().creation_date(noon()));
    let mut p = d.start_page_with(PageSettings::from_wh(100.0, 100.0).unwrap());
    let mut s = p.surface();
    s.set_fill(fill(luma::Color::black(), 1.0));
    text(&mut s, &font);
    s.finish();
    p.finish();
    let e = d.finish().expect_err("no bounding box");
    assert!(format!("{e:?}").contains("bounding box"), "{e:?}");
}

#[test]
fn no_decoder_and_no_c_in_the_lock_file() {
    let lock = include_str!("../Cargo.lock");
    let names = ["zlib-rs", "libz", "png", "gif", "image-webp", "imagesize"];
    // No decoder, no threads, no text shaper, no PDF reader or writer of hayro, no C compiler.
    let more = ["comemo", "rayon", "rustybuzz", "hayro-write", "cc"];
    for name in names {
        assert!(!lock.contains(&format!("name = \"{name}")), "{name}");
    }
    for name in more {
        assert!(!lock.contains(&format!("name = \"{name}\"")), "{name}");
    }
    // No `-sys` crate but two that hold no C: rustix (macOS only, spec 0001 §9) names them for its
    // Linux and Windows backends, which none of our targets builds. Both are Rust declarations
    // only (9Reg, 2026-12-10: "if it's not C, then it should be allowed").
    let no_c = ["linux-raw-sys", "windows-sys"];
    let sys: Vec<&str> = lock
        .lines()
        .filter_map(|l| l.strip_prefix("name = \""))
        .filter_map(|n| n.strip_suffix('"'))
        .filter(|n| n.ends_with("-sys"))
        .collect();
    for name in &sys {
        assert!(no_c.contains(name), "a C library: {name}");
    }
    // `zune-jpeg` is ours (a mark's picture, spec 0001 §9), not krilla's: one copy, the pinned
    // version, a dependency of mdi-convert alone.
    assert_eq!(lock.matches("name = \"zune-jpeg\"").count(), 1);
    assert!(lock.contains("name = \"zune-jpeg\"\nversion = \"0.5.15\"\n"));
    assert_eq!(lock.matches(" \"zune-jpeg\",\n").count(), 1);
    let ours = lock
        .split("[[package]]")
        .find(|p| p.contains("name = \"mdi-convert\"\n"));
    assert!(ours.unwrap().contains(" \"zune-jpeg\",\n"));
}

/// What `stream` holds, so that the claim made of it is checked too.
fn inflated(stream: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut v = vec![];
    flate2::read::ZlibDecoder::new(stream)
        .read_to_end(&mut v)
        .unwrap();
    v
}

#[test]
fn an_encoded_image_says_its_own_bits() {
    for (raw, format) in [
        (&RGB[..], EncodedFormat::Rgb8),
        (&GREY[..], EncodedFormat::Luma8),
    ] {
        let p = pdf(|s| s.draw_image(encoded(raw, 3, 2, format), size()));
        let i = p.only("/Subtype/Image");
        // Once in the parameters of the filter, once for the image.
        assert_eq!(
            i.dict.matches("/BitsPerComponent 8").count(),
            2,
            "{}",
            i.dict
        );
        assert_eq!(inflated(&i.stream), raw);
    }
}

#[test]
fn a_soft_mask_is_whole() {
    // Two pixels wide, one high, so that the sides are told apart.
    let data = vec![255, 1, 2, 128, 3, 4, 5, 0];
    let p = pdf(|s| s.draw_image(Image::from_rgba8(data.clone(), 2, 1), size()));
    let images = p.having("/Subtype/Image");
    assert_eq!(images.len(), 2);
    let (mask, image): (Vec<&reader::Object>, Vec<_>) =
        images.into_iter().partition(|i| i.get("/SMask").is_empty());
    let (mask, image) = (mask[0], image[0]);
    assert!(image.get("/SMask").ends_with(" R"));
    assert_eq!(inflated(&image.stream), [255, 1, 2, 3, 4, 5]);
    assert_eq!(inflated(&mask.stream), [128, 0]);
    assert_eq!(mask.get("/ColorSpace"), "/DeviceGray");
    for i in [mask, image] {
        assert_eq!(i.get("/Filter"), "/FlateDecode");
        assert_eq!((i.get("/Width"), i.get("/Height")), ("2", "1"));
        assert_eq!(i.get("/BitsPerComponent"), "8");
    }
    let opaque = vec![255, 1, 2, 255, 3, 4, 5, 255];
    let p = pdf(|s| s.draw_image(Image::from_rgba8(opaque.clone(), 2, 1), size()));
    p.only("/Subtype/Image");
}

#[test]
fn an_encoded_image_is_not_transparent() {
    let a1 = SerializeSettings {
        configuration: ConfigurationBuilder::new()
            .set_validator(Validator::A(Archival::A1_B))
            .finish()
            .unwrap(),
        ..Default::default()
    };
    let p = document(a1, 1, |s| {
        s.draw_image(encoded(&BITS, 9, 2, EncodedFormat::Luma1), size());
        s.draw_stencil(stencil(), size());
    });
    assert_eq!(p.having("/Subtype/Image").len(), 2);
}

#[test]
fn krilla_lets_go_of_the_stream() {
    let data = std::sync::Arc::new(zlib(&BITS));
    let held = std::sync::Arc::downgrade(&data);
    pdf(|s| {
        let data = held.upgrade().unwrap();
        let i = Image::from_encoded(data.into(), 9, 2, EncodedFormat::Luma1, 4).unwrap();
        s.draw_image(i, size());
        assert_eq!(held.strong_count(), 1, "the caller's own only");
    });
    drop(data);
}

#[test]
fn a_long_name_keeps_all_the_bytes_it_may() {
    let font = Font::new(ttf(2, 8, 1000, &"x".repeat(200)).into(), 0).unwrap();
    let p = pdf(|s| text(s, &font));
    let name = p.only("/FontFile2").get("/FontName");
    assert!(name.ends_with(&format!("+{}", "x".repeat(109))), "{name}");
    // The first glyph after .notdef is in the map.
    let map = String::from_utf8_lossy(&p.only("/Type/CMap").stream).into_owned();
    assert!(map.contains("<0001> <0061>"), "{map}");
}

#[test]
fn more_zones() {
    let d = noon();
    for (date, info, xmp) in [
        (d.utc_offset_hour(0), "Z", "+00:00"),
        (
            d.utc_offset_hour(5).utc_offset_minute(45),
            "+05'45",
            "+05:45",
        ),
        (d.without_utc_offset().utc_offset_minute(30), "", ""),
    ] {
        let (i, x) = (
            format!("D:20261124120000{info}"),
            format!("2026-11-24T12:00:00{xmp}"),
        );
        let p = dated(Metadata::new().creation_date(date));
        assert_dates(&p, [&i, &i], [&x, &x]);
    }
}

#[test]
fn the_longest_stream_is_not_too_long() {
    const MAX: u32 = i32::MAX as u32;
    // Not hashed, because what it would have to hold is more than it can.
    let mut long = vec![0u8; MAX as usize];
    long[..2].copy_from_slice(&[0x78, 0x9c]);
    let len = 1000 * (3 * u64::from(MAX) + 1);
    let e = Image::from_encoded(long.into(), MAX, 1000, EncodedFormat::Rgb8, len);
    assert_eq!(e.unwrap_err(), EncodedImageError::TooShort);
}

#[test]
fn a_wide_image_has_its_parameters() {
    let raw = vec![0; 2 * 3001];
    let p = pdf(|s| s.draw_image(encoded(&raw, 3000, 2, EncodedFormat::Luma8), size()));
    let parms = "<</Predictor 15/Colors 1/BitsPerComponent 8/Columns 3000>>";
    assert_eq!(p.only("/Subtype/Image").get("/DecodeParms"), parms);
}

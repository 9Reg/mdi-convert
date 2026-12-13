//! A vector page's pictures into the PDF (spec 0001 §3a, §3d, §8): each made at its turn in the
//! page's walk from the bits the list names in the page's EMF, handed to krilla and dropped, so one
//! is held at a time.
//!
//! Nothing here touches the page's surface: the caller draws what it gets, and a picture that
//! cannot be made comes back as a value, never an early return between a push and its pop.

use krilla::geom::Transform;
use std::sync::Arc;

use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace, Stencil};

use super::ImageStream;
use super::budget::{Budget, Object};
use super::document::{WriteError, image, stencil};
use super::image::{EncodeError, ImageFormat, Part, encode_ptc_part, encode_rows};
use crate::draw::{Bits, How, Picture, Rgb, Source, Tile, strip_page};
use crate::raster::decode_ptc;
use crate::refusal::{Code, Refusal};

/// A picture the writer left out (a record 123 strip that does not decode, or a picture past the
/// file's pixels of §8): reported `unsupported`
/// with its box, as a record the builder could not draw (spec 0001 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftOut {
    /// The record type.
    pub record: u32,
    /// The destination's box, device pixels `[left, top, right, bottom]`.
    pub area: [i64; 4],
}

/// Why a picture is not drawn.
#[derive(Debug)]
pub(super) enum Missed {
    /// Its strip does not decode, or its pixels are past the file's: the page goes on without it.
    LeftOut,
    /// The PDF cannot go on (a cap of §8, a bug).
    Stop(WriteError),
}

/// The list's bits out of range of the page's EMF: a caller's bug, never an input's.
const BROKEN: EncodeError = EncodeError::Bug("a picture's bits outside its page's EMF");

/// A picture past §8's bytes as written in the list: the builder never lists one.
const PAST_BYTES: EncodeError = EncodeError::Bug("a picture past its bytes as written");

/// The matrix of a picture: the unit square to device pixels.
pub(super) fn transform(place: [f32; 6]) -> Transform {
    let [a, b, c, d, e, f] = place;
    Transform::from_row(a, b, c, d, e, f)
}

/// Whether the list's matrix is one `draw_page` makes: every entry checked (spec 0001 §3d) and a
/// determinant other than 0.
pub(super) fn place_ok(place: [f32; 6], checked: impl Fn(f32) -> bool) -> bool {
    let [a, b, c, d, ..] = place.map(f64::from);
    place.iter().all(|&v| checked(v)) && a * d - b * c != 0.0
}

/// A picture made for krilla, and how it is drawn (spec 0001 §3a).
pub(super) enum Made {
    /// An image in its own colours, with its soft mask for ALPHABLEND.
    Image(Image),
    /// An image mask, painted in this colour where its bit is 1.
    Stencil(Stencil, Rgb),
    /// An image drawn in blend mode Multiply.
    Multiply(Image),
}

/// What krilla draws of `picture`, its samples read from `emf` (page `page`'s inflated EMF),
/// charged to `budget`: the file's pixels, one picture object and its stream's bytes, and for
/// Multiply its state unless `multiply` says it is charged already (krilla writes one for the PDF).
pub(super) fn image_of(
    picture: &Picture,
    emf: &[u8],
    budget: &mut Budget,
    multiply: &mut bool,
    page: usize,
) -> Result<Made, Missed> {
    let stop = |error| Missed::Stop(WriteError::of_picture(error, page));
    let source = &picture.source;
    // The builder lists no picture past §8's bytes as written: a list that does is a bug, caught
    // before any stream is reserved.
    if !picture.how.fits(source.crop) {
        return Err(stop(PAST_BYTES));
    }
    // §8: the file's pixels by the picture's header, before it is decoded (again each time); past
    // them the picture is unsupported and the page goes on.
    budget
        .charge_pixels(u64::from(source.width) * u64::from(source.height))
        .map_err(|_| Missed::LeftOut)?;
    budget
        .charge_objects(Object::Picture, 1)
        .map_err(|over| stop(over.into()))?;
    if picture.how == How::Multiply && !*multiply {
        budget
            .charge_objects(Object::State, 1)
            .map_err(|over| stop(over.into()))?;
        *multiply = true;
    }
    let missed = |error: Option<EncodeError>| error.map_or(Missed::LeftOut, stop);
    Ok(match &picture.how {
        &How::Stencil { on, paint } => {
            let stream = mask_stream(source, emf, on, budget).map_err(stop)?;
            Made::Stencil(stencil(stream).map_err(stop)?, paint)
        }
        // The trio's polygon is the drawing's own clip (vector.rs): the picture is an image.
        How::Image | How::Invert { .. } => {
            Made::Image(colours(source, emf, budget).map_err(missed)?)
        }
        How::Multiply => Made::Multiply(colours(source, emf, budget).map_err(missed)?),
        How::Alpha => Made::Image(with_alpha(source, emf, budget).map_err(stop)?),
    })
}

/// krilla's image of a pattern brush's cell (spec 0001 §3a, CREATEMONOBRUSH), its rows read from
/// `emf` (page `page`'s inflated EMF), charged to `budget` at each use: the cell's pixels in the
/// file's (past them the fill is left out, §8), the tiling pattern and the image as objects, and the
/// image's stream bytes. The caller puts it in the pattern's stream.
pub(super) fn cell_image(
    tile: &Tile,
    emf: &[u8],
    budget: &mut Budget,
    page: usize,
) -> Result<Image, Missed> {
    let stop = |error| Missed::Stop(WriteError::of_picture(error, page));
    let cell = &tile.cell;
    if !How::Image.fits(cell.crop) {
        return Err(stop(PAST_BYTES));
    }
    budget
        .charge_pixels(u64::from(cell.width) * u64::from(cell.height))
        .map_err(|_| Missed::LeftOut)?;
    for object in [Object::Pattern, Object::Picture] {
        budget
            .charge_objects(object, 1)
            .map_err(|over| stop(over.into()))?;
    }
    if !matches!(cell.bits, Bits::Dib { .. }) {
        return Err(stop(EncodeError::Bug("a pattern cell that is no DIB")));
    }
    colours(cell, emf, budget).map_err(|error| error.map_or(Missed::LeftOut, stop))
}

/// krilla's image of `source` in its own colours. `Err(None)`: a strip that does not decode, and
/// the picture is left out; `Err(Some(_))`: the PDF cannot go on.
fn colours(source: &Source, emf: &[u8], budget: &mut Budget) -> Result<Image, Option<EncodeError>> {
    let stream = match &source.bits {
        Bits::Dib { .. } => encode_rows(
            ImageFormat::Rgb8,
            source.crop.w,
            source.crop.h,
            budget,
            |i, out| source.rgb_row(emf, i, out).ok_or(BROKEN),
        )
        .map_err(Some)?,
        Bits::Strip { span } => {
            let strip = span.of(emf).ok_or(Some(BROKEN))?;
            strip_stream(source, strip, budget)?
        }
    };
    image(stream).map_err(Some)
}

/// The colour of a channel `p` stored multiplied by the alpha `a` (spec 0001 §3a, "Alpha"):
/// u = min(255, (255 p + ⌊a / 2⌋) ÷ a), whole-number division; 0 for a = 0. A hostile p > a is
/// clamped to 255.
#[must_use]
pub(crate) fn unpremultiplied(p: u8, a: u8) -> u8 {
    let (p, a) = (u32::from(p), u32::from(a));
    (255 * p + a / 2)
        .checked_div(a)
        .map_or(0, |u| u8::try_from(u.min(255)).unwrap_or(u8::MAX))
}

/// An ALPHABLEND picture for krilla's `from_custom`: its RGB samples and its alpha apart, 8 bits
/// each, rows top first (spec 0001 §3a, "Alpha"). Moved into `Arc`s, never copied, so the clone krilla hashes is cheap.
#[derive(Debug, Clone, Hash)]
struct WithAlpha {
    size: (u32, u32),
    colour: Arc<Vec<u8>>,
    alpha: Arc<Vec<u8>>,
}

impl CustomImage for WithAlpha {
    fn color_channel(&self) -> &[u8] {
        &self.colour
    }

    fn alpha_channel(&self) -> Option<&[u8]> {
        Some(&self.alpha)
    }

    fn bits_per_component(&self) -> BitsPerComponent {
        BitsPerComponent::Eight
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn icc_profile(&self) -> Option<&[u8]> {
        None
    }

    fn color_space(&self) -> ImageColorspace {
        ImageColorspace::Rgb
    }
}

/// krilla's image of an ALPHABLEND `source` (32 bpp, premultiplied): each channel un-premultiplied,
/// with a soft mask of the alpha, charged first as a soft-masked picture (spec 0001 §8). krilla
/// deflates both channels in `from_custom`, so they are dropped when it returns.
fn with_alpha(source: &Source, emf: &[u8], budget: &mut Budget) -> Result<Image, EncodeError> {
    let (width, height) = (source.crop.w, source.crop.h);
    budget.charge_soft_masked(u64::from(width) * u64::from(height))?;
    let (colour, alpha) = alpha_channels(source, emf)?;
    let picture = WithAlpha {
        size: (width, height),
        colour: Arc::new(colour),
        alpha: Arc::new(alpha),
    };
    Image::from_custom(picture, false)
        .map_err(|_| EncodeError::Bug("a picture with alpha that krilla does not take"))
}

/// The RGB samples, un-premultiplied, and the alpha of an ALPHABLEND `source`, rows top first. Both
/// are held at once (4 bytes a pixel, capped by the walk's picture bytes); a memory the system
/// does not give is `too-large`. Their lengths are checked, since krilla asserts them.
fn alpha_channels(source: &Source, emf: &[u8]) -> Result<(Vec<u8>, Vec<u8>), EncodeError> {
    let pixels = u64::from(source.crop.w) * u64::from(source.crop.h);
    let too_large = || {
        EncodeError::Refused(Refusal::new(
            Code::TooLarge,
            format!("a picture with alpha of {pixels} pixels"),
        ))
    };
    let n = usize::try_from(pixels).map_err(|_| too_large())?;
    let (mut colour, mut alpha) = (Vec::new(), Vec::new());
    colour
        .try_reserve_exact(n.checked_mul(3).ok_or_else(too_large)?)
        .map_err(|_| too_large())?;
    alpha.try_reserve_exact(n).map_err(|_| too_large())?;
    let mut row = Vec::new();
    for i in 0..source.crop.h {
        source.bgra_row(emf, i, &mut row).ok_or(BROKEN)?;
        for &[b, g, r, a] in row.as_chunks::<4>().0 {
            colour.extend([r, g, b].map(|p| unpremultiplied(p, a)));
            alpha.push(a);
        }
    }
    if alpha.len() != n || colour.len() != n.saturating_mul(3) {
        return Err(EncodeError::Bug(
            "an ALPHABLEND picture of another size than its crop",
        ));
    }
    Ok((colour, alpha))
}

/// The stream of `source`'s image mask (spec 0001 §3a, "Stencils"): rows top first, bit 1 where
/// the pixel's table colour is `on`, high bit first, each row padded with 0 to a byte. Only a DIB
/// is a mask (the builder makes no other).
fn mask_stream(
    source: &Source,
    emf: &[u8],
    on: Rgb,
    budget: &mut Budget,
) -> Result<ImageStream, EncodeError> {
    if !matches!(source.bits, Bits::Dib { .. }) {
        return Err(EncodeError::Bug("an image mask of a strip"));
    }
    let mut rgb = Vec::new();
    encode_rows(
        ImageFormat::Bilevel,
        source.crop.w,
        source.crop.h,
        budget,
        |i, out| {
            source.rgb_row(emf, i, &mut rgb).ok_or(BROKEN)?;
            mask_row(&rgb, on, out);
            Ok(())
        },
    )
}

/// The packed mask row of the RGB samples `rgb`: bit 1 where a pixel is `on`, high bit first, the
/// last byte padded with 0.
fn mask_row(rgb: &[u8], on: Rgb, out: &mut Vec<u8>) {
    let on = [on.r, on.g, on.b];
    let (pixels, _) = rgb.as_chunks::<3>();
    out.clear();
    out.extend(pixels.chunks(8).map(|eight| {
        eight
            .iter()
            .zip((0..8).rev())
            .filter(|(p, _)| **p == on)
            .fold(0u8, |byte, (_, bit)| byte | 1 << bit)
    }));
}

/// The stream of record 123's strip, its crop only. `Err(None)`: the strip does not decode, and
/// the picture is left out; `Err(Some(_))`: the PDF cannot go on.
fn strip_stream(
    source: &Source,
    strip: &[u8],
    budget: &mut Budget,
) -> Result<ImageStream, Option<EncodeError>> {
    let page = strip_page(source.width, source.height, strip);
    let top = source.top_row().ok_or(Some(BROKEN))?;
    let part = Part {
        x: source.crop.x,
        top,
        width: source.crop.w,
        height: source.crop.h,
    };
    let picture = decode_ptc(&page).map_err(|_| None)?;
    encode_ptc_part(picture, part, budget).map_err(|error| match error {
        EncodeError::Refused(_) => None,
        other => Some(other),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::date::Moment;
    use crate::draw::{Page, Paint, Segment, Sheet, draw_page};
    use crate::emf::{Reader, Turn};
    use crate::enc::emf as enc;
    use crate::limits;
    use crate::pdf::{Info, Writer};
    use crate::raster::ptc_tests::layout::blank;

    const SRCAND: u32 = 0x0088_00C6;
    const SRCPAINT: u32 = 0x00EE_0086;
    const PSDPXAX: u32 = 0x00B8_074A;
    const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
    const WHITE: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    const GREY: Rgb = Rgb {
        r: 128,
        g: 128,
        b: 128,
    };
    const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };

    /// The page of `records` and its EMF.
    fn page_of(records: &[Vec<u8>]) -> (Page, Vec<u8>) {
        let emf = enc::emf_of(records);
        let mut reader = Reader::new();
        let mut walk = reader.records(&emf).unwrap();
        let sheet = Sheet {
            pixels: [2480, 3508],
            width_pt: 595.2,
            height_pt: 841.92,
        };
        (draw_page(&mut walk, Turn::None, sheet).unwrap(), emf)
    }

    /// Index 1 or 0 of the pixel at column `x`, row `y` counted from the picture's top: a pattern
    /// that differs from row to row and across a byte.
    fn index(x: u32, y: u32) -> u8 {
        u8::from((x + 2 * y).is_multiple_of(3))
    }

    /// A DIB of `w` x `h` (`h` under 0: top-down) at 1 or 8 bpp, `table` its colours, its pixels
    /// [`index`] as seen from the top.
    fn dib(w: i32, h: i32, bpp: u16, table: &[Rgb]) -> enc::Bmp {
        let mut b = enc::bmp(w, h, bpp);
        for (i, c) in table.iter().enumerate() {
            b.info[40 + 4 * i..44 + 4 * i].copy_from_slice(&[c.b, c.g, c.r, 0]);
        }
        let rows = h.unsigned_abs();
        let stride = b.bits.len() / rows as usize;
        b.bits.fill(0);
        for y in 0..rows {
            let stored = if h < 0 { y } else { rows - 1 - y } as usize;
            for x in 0..w as u32 {
                let v = index(x, y);
                let at = stored * stride;
                if bpp == 1 {
                    b.bits[at + x as usize / 8] |= v << (7 - x % 8);
                } else {
                    b.bits[at + x as usize] = v;
                }
            }
        }
        b
    }

    /// STRETCHDIBITS of all of `b` with `rop`, to 8 x 8 at (100, 200).
    fn drawn(b: &enc::Bmp, rop: u32) -> Vec<u8> {
        let mut r = enc::stretch_dibits_fixed(rop);
        let (w, h) = (
            enc::get32(&b.info, 4),
            (enc::get32(&b.info, 8) as i32).unsigned_abs(),
        );
        enc::put32(&mut r, 40, w);
        enc::put32(&mut r, 44, h);
        enc::attach(r, 80, 48, b)
    }

    fn inflate(bytes: &[u8]) -> Vec<u8> {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::bufread::ZlibDecoder::new(bytes)
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn each_stencil_kind_top_down_and_bottom_up_packs_its_bits_at_widths_1_7_8_and_9() {
        let solid_red = enc::create_brush(1, 0, 0x0000_00FF, 0);
        let and = |w| drawn(&dib(w, w, 8, &[WHITE, GREY]), SRCAND);
        // Records before, the mask's rop, bpp, the table, on, paint.
        type Kind<'a> = (&'a [Vec<u8>], u32, u16, [Rgb; 2], Rgb, Rgb);
        let kinds: [Kind<'_>; 4] = [
            (&[], SRCAND, 1, [BLACK, WHITE], BLACK, BLACK),
            (&[], SRCAND, 8, [WHITE, BLACK], BLACK, BLACK),
            (
                &[solid_red, enc::word(37, 1)],
                PSDPXAX,
                1,
                [WHITE, BLACK],
                BLACK,
                RED,
            ),
            (&[], SRCPAINT, 1, [BLACK, WHITE], WHITE, WHITE),
        ];
        for (before, rop, bpp, table, on, paint) in &kinds {
            for w in [1, 7, 8, 9] {
                for h in [3, -3] {
                    let at = format!("{rop:#x} {bpp} bpp, {w} x {h}");
                    let mut records = before.to_vec();
                    records.push(drawn(&dib(w, h, *bpp, table), *rop));
                    if *rop == SRCPAINT {
                        records.push(and(4));
                    }
                    let (page, emf) = page_of(&records);
                    let picture = page.drawings[0].picture.as_deref().unwrap();
                    assert_eq!(
                        picture.how,
                        How::Stencil {
                            on: *on,
                            paint: *paint
                        },
                        "{at}"
                    );
                    let mut budget = Budget::new();
                    let stream = mask_stream(&picture.source, &emf, *on, &mut budget).unwrap();
                    assert_eq!(stream.format(), ImageFormat::Bilevel, "{at}");
                    assert_eq!((stream.width(), stream.height()), (w as u32, 3), "{at}");
                    let bits = inflate(stream.bytes());
                    let row_bytes = (w as usize).div_ceil(8);
                    assert_eq!(bits.len(), row_bytes * 3, "{at}");
                    for y in 0..3u32 {
                        let mut want = vec![0u8; row_bytes];
                        for x in 0..w as u32 {
                            if table[usize::from(index(x, y))] == *on {
                                want[x as usize / 8] |= 0x80 >> (x % 8);
                            }
                        }
                        let row = &bits[y as usize * row_bytes..][..row_bytes];
                        assert_eq!(row, want, "{at} row {y}");
                    }
                    let mut multiply = false;
                    match image_of(picture, &emf, &mut budget, &mut multiply, 1) {
                        Ok(Made::Stencil(_, painted)) => assert_eq!(painted, *paint, "{at}"),
                        _ => panic!("{at}: not a stencil"),
                    }
                    assert!(!multiply, "{at}");
                }
            }
        }
    }

    #[test]
    fn multiply_is_an_image_whose_state_is_charged_once() {
        let (page, emf) = page_of(&[
            drawn(&dib(4, 4, 8, &[WHITE, GREY]), SRCAND),
            drawn(&dib(5, 5, 8, &[GREY, WHITE]), SRCAND),
        ]);
        let mut budget = Budget::new();
        let mut multiply = false;
        let mut objects = vec![budget.objects()];
        for drawing in &page.drawings {
            let picture = drawing.picture.as_deref().unwrap();
            assert_eq!(picture.how, How::Multiply);
            let made = image_of(picture, &emf, &mut budget, &mut multiply, 1);
            assert!(matches!(made, Ok(Made::Multiply(_))));
            objects.push(budget.objects());
        }
        assert!(multiply);
        // The first: a picture and the state; the second: a picture.
        let [picture, state] = [limits::PICTURE_COST[2], limits::STATE_COST[2]];
        assert_eq!(objects, [0, picture + state, 2 * picture + state]);
    }

    fn count(pdf: &[u8], what: &[u8]) -> usize {
        pdf.windows(what.len()).filter(|w| *w == what).count()
    }

    /// The states of blend mode Multiply in `pdf`: a `/BM` for each, and no other blend mode.
    fn multiply_states(pdf: &[u8]) -> usize {
        let states = count(pdf, b"/Multiply");
        assert_eq!(count(pdf, b"/BM"), states);
        states
    }

    #[test]
    fn the_pair_is_written_as_a_white_mask_and_an_image_in_multiply() {
        let (pdf, left_out) = write(&[
            drawn(&dib(9, 9, 1, &[BLACK, WHITE]), SRCPAINT),
            drawn(&dib(8, 8, 8, &[WHITE, GREY]), SRCAND),
        ]);
        assert!(left_out.is_empty());
        let none = write(&[enc::boxed(43, [0, 0, 9, 9])]).0;
        assert_eq!(count(&pdf, b"/ImageMask true"), 1);
        // Each picture's `/Image` subtype, the mask's `/ImageMask` key apart.
        let pictures = |pdf: &[u8]| images(pdf) - count(pdf, b"/ImageMask");
        assert_eq!(pictures(&pdf), pictures(&none) + 2);
        assert_eq!(multiply_states(&pdf), 1);
        assert_eq!(count(&none, b"/BM"), 0);
    }

    #[test]
    fn a_stencil_alone_and_a_srccopy_picture_are_drawn_without_a_blend() {
        let (pdf, left_out) = write(&[
            drawn(&dib(7, -3, 1, &[BLACK, WHITE]), SRCAND),
            enc::stretch_dibits(enc::COPY, Some(&enc::bmp(4, 4, 8))),
        ]);
        assert!(left_out.is_empty());
        assert_eq!(count(&pdf, b"/ImageMask true"), 1);
        assert_eq!(count(&pdf, b"/BM"), 0);
    }

    #[test]
    fn multiply_alone_is_drawn_in_its_blend_mode() {
        let (pdf, left_out) = write(&[
            drawn(&dib(4, 4, 8, &[WHITE, GREY]), SRCAND),
            drawn(&dib(4, 4, 8, &[GREY, WHITE]), SRCAND),
        ]);
        assert!(left_out.is_empty());
        assert_eq!(count(&pdf, b"/ImageMask"), 0);
        // One state for the PDF, however many pictures use it.
        assert_eq!(multiply_states(&pdf), 1);
    }

    /// The PDF of a page of `records` and the pictures the writer left out.
    fn write(records: &[Vec<u8>]) -> (Vec<u8>, Vec<LeftOut>) {
        write_from(Budget::new(), records)
    }

    /// As [`write`], into a PDF that has already charged `budget`.
    fn write_from(budget: Budget, records: &[Vec<u8>]) -> (Vec<u8>, Vec<LeftOut>) {
        let emf = enc::emf_of(records);
        let mut reader = Reader::new();
        let mut walk = reader.records(&emf).unwrap();
        let sheet = Sheet {
            pixels: [2480, 3508],
            width_pt: 595.2,
            height_pt: 841.92,
        };
        let page = draw_page(&mut walk, Turn::None, sheet).unwrap();
        let info = Info {
            created: None,
            moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
            creator: None,
        };
        let writer = Writer::new(&info, budget).unwrap();
        let (writer, left_out) = writer.add_vector_page(page, &emf).unwrap();
        (writer.finish().unwrap(), left_out)
    }

    fn images(pdf: &[u8]) -> usize {
        pdf.windows(6).filter(|w| w == b"/Image").count()
    }

    #[test]
    fn a_srccopy_picture_reaches_the_pdf_as_an_image() {
        let (pdf, left_out) = write(&[enc::stretch_dibits(enc::COPY, Some(&enc::bmp(4, 4, 8)))]);
        assert!(left_out.is_empty());
        assert_eq!(
            images(&pdf),
            images(&write(&[enc::boxed(43, [0, 0, 9, 9])]).0) + 1
        );
    }

    #[test]
    fn a_picture_s_pixels_count_to_the_file_s_at_the_cap_and_one_past() {
        // A 4 x 4 picture: 16 pixels of the file's 20 billion, by its header.
        let at = |used: u64| {
            let mut budget = Budget::new();
            budget.charge_pixels(used).unwrap();
            write_from(
                budget,
                &[enc::stretch_dibits(enc::COPY, Some(&enc::bmp(4, 4, 8)))],
            )
        };
        let none = images(&write(&[enc::boxed(43, [0, 0, 9, 9])]).0);
        let (pdf, left_out) = at(limits::MAX_FILE_PIXELS - 16);
        assert!(left_out.is_empty(), "at the cap");
        assert_eq!(images(&pdf), none + 1);
        let (pdf, left_out) = at(limits::MAX_FILE_PIXELS - 15);
        assert_eq!(images(&pdf), none, "one past: left out, the page goes on");
        assert_eq!(left_out.len(), 1);
        assert_eq!(left_out[0].record, 81);
    }

    #[test]
    fn a_listed_picture_past_its_bytes_as_written_stops_before_anything_is_charged() {
        let (page, emf) = page_of(&[enc::stretch_dibits(enc::COPY, Some(&enc::bmp(4, 4, 1)))]);
        let mut picture = page.drawings[0].picture.as_deref().unwrap().clone();
        // 20 000 x 4 474 x 3 bytes: past 256 MiB, a list the builder never makes.
        picture.source.crop.w = 20_000;
        picture.source.crop.h = 4_474;
        let mut budget = Budget::new();
        let made = image_of(&picture, &emf, &mut budget, &mut false, 1);
        assert!(matches!(made, Err(Missed::Stop(_))));
        assert_eq!(budget.pixels(), 0);
    }

    /// A RECTANGLE of (0, 0) to (20, 20) filled with an 8 x 8 pattern brush from `origin`.
    fn patterned(origin: (i32, i32)) -> Vec<Vec<u8>> {
        vec![
            enc::mono_brush(1, &dib(8, 8, 1, &[])),
            enc::word(37, 1),
            enc::pair(13, origin.0, origin.1),
            enc::boxed(43, [0, 0, 20, 20]),
        ]
    }

    #[test]
    fn a_pattern_fill_is_a_tiling_pattern_of_one_image_charged_at_its_use() {
        let (page, emf) = page_of(&patterned((3, -2)));
        let Paint::Pattern(tile, _) = &page.drawings[0].shapes[0].paint else {
            panic!("a pattern");
        };
        let mut budget = Budget::new();
        assert!(cell_image(tile, &emf, &mut budget, 1).is_ok());
        let [pattern, picture] = [limits::PATTERN_COST[2], limits::PICTURE_COST[2]];
        assert_eq!(budget.objects(), pattern + picture);
        assert_eq!(budget.pixels(), 64);

        let (pdf, left_out) = write(&patterned((3, -2)));
        assert!(left_out.is_empty());
        assert_eq!(count(&pdf, b"/PatternType 1"), 1);
        assert_eq!(count(&pdf, b"/Subtype/Image"), 1);
    }

    #[test]
    fn a_pattern_fill_past_the_file_s_pixels_is_left_out_with_its_box() {
        let at = |used: u64| {
            let mut budget = Budget::new();
            budget.charge_pixels(used).unwrap();
            write_from(budget, &patterned((0, 0)))
        };
        let (pdf, left_out) = at(limits::MAX_FILE_PIXELS - 64);
        assert!(left_out.is_empty(), "at the cap");
        assert_eq!(count(&pdf, b"/PatternType 1"), 1);
        let (pdf, left_out) = at(limits::MAX_FILE_PIXELS - 63);
        assert_eq!(count(&pdf, b"/PatternType 1"), 0, "one past");
        assert_eq!(
            left_out,
            vec![LeftOut {
                record: 43,
                area: [0, 0, 21, 21]
            }]
        );
    }

    #[test]
    fn a_record_whose_pattern_fills_three_shapes_past_the_cap_is_left_out_once() {
        // One record, three pattern shapes (made up: the builder makes one a record today), each
        // past the file's pixels: one `LeftOut`, the box of all three.
        let (mut page, emf) = page_of(&patterned((0, 0)));
        let first = page.drawings[0].shapes[0].clone();
        let moved = |dx: f32, dy: f32| {
            let mut shape = first.clone();
            for segment in &mut shape.path.0 {
                match segment {
                    Segment::MoveTo(p) | Segment::LineTo(p) => {
                        p.x += dx;
                        p.y += dy;
                    }
                    Segment::CubicTo(a, b, c) => {
                        for p in [a, b, c] {
                            p.x += dx;
                            p.y += dy;
                        }
                    }
                    Segment::Close => {}
                }
            }
            shape
        };
        page.drawings[0].shapes = vec![first.clone(), moved(30.0, 0.0), moved(0.0, 40.0)];
        let mut budget = Budget::new();
        budget.charge_pixels(limits::MAX_FILE_PIXELS - 63).unwrap();
        let info = Info {
            created: None,
            moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
            creator: None,
        };
        let writer = Writer::new(&info, budget).unwrap();
        let (writer, left_out) = writer.add_vector_page(page, &emf).unwrap();
        let pdf = writer.finish().unwrap();
        assert_eq!(count(&pdf, b"/PatternType 1"), 0);
        assert_eq!(
            left_out,
            vec![LeftOut {
                record: 43,
                area: [0, 0, 51, 61]
            }]
        );
    }

    #[test]
    fn record_123_decodes_and_a_strip_that_does_not_is_left_out_with_its_box() {
        let good = blank(4, 4, 3);
        let mut bad = good.clone();
        bad.truncate(good.len() - 4);
        let (pdf, left_out) = write(&[
            enc::compressed(81, 48, &good),
            enc::compressed(81, 48, &bad),
        ]);
        assert_eq!(
            images(&pdf),
            images(&write(&[enc::boxed(43, [0, 0, 9, 9])]).0) + 1
        );
        assert_eq!(
            left_out,
            vec![LeftOut {
                record: 123,
                area: [100, 200, 108, 208]
            }]
        );
    }

    #[test]
    fn alpha_of_all_65_536_pairs_p_at_most_a_reads_back_exactly() {
        for a in 0..=255u8 {
            for p in 0..=255u8 {
                let u = unpremultiplied(p, a);
                if a == 0 {
                    assert_eq!(u, 0, "a = 0 shows nothing");
                } else if p <= a {
                    let back = (f64::from(u) * f64::from(a) / 255.0).round();
                    assert_eq!(back, f64::from(p), "p {p}, a {a}, u {u}");
                } else {
                    assert_eq!(u, 255, "p {p} > a {a} is clamped");
                }
            }
        }
    }

    /// ALPHABLEND (0, 0, 255, AC_SRC_ALPHA) of a 256 x 256 32 bpp DIB (`top_down` or bottom-up)
    /// whose pixel at column p, row a counted from the picture's top holds p in blue, p / 2 in
    /// green, 0 in red and the alpha a: every pair (p, a).
    /// ALPHABLEND of every pair of alpha and colour, compression 0 or, as every one of the share,
    /// 3 (`bitfields`).
    fn every_pair(top_down: bool, bitfields: bool) -> Vec<u8> {
        let h = if top_down { -256 } else { 256 };
        let mut b = if bitfields {
            enc::bmp_bitfields(256, h)
        } else {
            enc::bmp(256, h, 32)
        };
        for (i, px) in b.bits.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, stored) = ((i % 256) as u8, i / 256);
            let a = if top_down { stored } else { 255 - stored } as u8;
            *px = [x, x / 2, 0, a];
        }
        // The whole DIB as the source.
        let mut r = enc::blt(114, enc::ALPHA, Some(&b));
        enc::put32(&mut r, 100, 256);
        enc::put32(&mut r, 104, 256);
        r
    }

    #[test]
    fn alphablend_top_down_and_bottom_up_is_un_premultiplied_rows_top_first() {
        for (top_down, bitfields) in [(false, false), (true, false), (false, true), (true, true)] {
            let (page, emf) = page_of(&[every_pair(top_down, bitfields)]);
            let picture = page.drawings[0].picture.as_deref().unwrap();
            assert_eq!(picture.how, How::Alpha);
            let made = image_of(picture, &emf, &mut Budget::new(), &mut false, 1);
            assert!(matches!(made, Ok(Made::Image(_))), "bitfields {bitfields}");
            let (colour, alpha) = alpha_channels(&picture.source, &emf).unwrap();
            assert_eq!((colour.len(), alpha.len()), (3 * 65_536, 65_536));
            for a in 0..=255u8 {
                for p in 0..=255u8 {
                    let at = usize::from(a) * 256 + usize::from(p);
                    assert_eq!(alpha[at], a, "top_down {top_down}");
                    let want = [0, p / 2, p].map(|v| unpremultiplied(v, a));
                    assert_eq!(colour[3 * at..3 * at + 3], want, "top_down {top_down}");
                }
            }
        }
    }

    #[test]
    fn a_32_bpp_srccopy_of_compression_0_or_3_is_its_colours_and_the_high_byte_not_read() {
        for bitfields in [false, true] {
            let mut b = if bitfields {
                enc::bmp_bitfields(3, 2)
            } else {
                enc::bmp(3, 2, 32)
            };
            // Bottom-up: the stored rows are the picture's last first; the high byte differs.
            for (i, px) in b.bits.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let i = i as u8;
                *px = [i, 10 + i, 20 + i, 99 - i];
            }
            let (page, emf) = page_of(&[drawn(&b, enc::COPY)]);
            let picture = page.drawings[0].picture.as_deref().unwrap();
            assert_eq!(picture.how, How::Image, "bitfields {bitfields}");
            assert!(matches!(
                picture.source.bits,
                Bits::Dib {
                    pixels: crate::draw::Pixels::Bgrx32,
                    ..
                }
            ));
            let mut row = Vec::new();
            picture.source.rgb_row(&emf, 0, &mut row).unwrap();
            assert_eq!(row, [23, 13, 3, 24, 14, 4, 25, 15, 5]);
            let made = image_of(picture, &emf, &mut Budget::new(), &mut false, 1);
            assert!(matches!(made, Ok(Made::Image(_))), "bitfields {bitfields}");
            let (pdf, left_out) = write(&[drawn(&b, enc::COPY)]);
            assert!(left_out.is_empty());
            assert_eq!(
                images(&pdf),
                images(&write(&[enc::boxed(43, [0, 0, 9, 9])]).0) + 1
            );
        }
    }

    #[test]
    fn alphablend_is_written_as_an_image_with_a_soft_mask_charged_soft_masked() {
        let record = enc::blt(114, enc::ALPHA, Some(&enc::bmp(4, 4, 32)));
        let (page, emf) = page_of(std::slice::from_ref(&record));
        let picture = page.drawings[0].picture.as_deref().unwrap();
        let mut budget = Budget::new();
        let mut multiply = false;
        let before = budget.clone();
        let made = image_of(picture, &emf, &mut budget, &mut multiply, 1);
        assert!(matches!(made, Ok(Made::Image(_))));
        assert!(!multiply);
        let mut want = before;
        want.charge_pixels(16).unwrap();
        want.charge_objects(Object::Picture, 1).unwrap();
        want.charge_soft_masked(16).unwrap();
        assert_eq!(budget, want);

        let (pdf, left_out) = write(&[record]);
        assert!(left_out.is_empty());
        assert_eq!(count(&pdf, b"/SMask"), 1);
        // As the share's are: compression 3, the masks after the header.
        let bitfields = enc::blt(114, enc::ALPHA, Some(&enc::bmp_bitfields(4, 4)));
        let (pdf, left_out) = write(&[bitfields]);
        assert!(left_out.is_empty());
        assert_eq!(count(&pdf, b"/SMask"), 1);
        assert_eq!(
            count(&write(&[enc::boxed(43, [0, 0, 9, 9])]).0, b"/SMask"),
            0
        );
    }
}

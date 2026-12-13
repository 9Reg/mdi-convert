//! Pictures of a vector page in `render` (spec 0001 §3a, §8; mdi-65 D2): the crop's pixels made
//! into a pixmap, and the picture's box (the unit square under `place`) filled with it as a pattern,
//! sampled nearest (PDF images are not interpolated, §10.1), under the drawing's clip as a shape is.
//!
//! Each `How` as the writer draws it (`src/pdf/picture.rs`): an image and the trio's picture opaque
//! in their own colours; Multiply the same in blend mode Multiply; a stencil its paint where the
//! pixel's table colour is `on` and nothing elsewhere; ALPHABLEND its premultiplied pixels as they
//! are stored, a channel over its alpha clamped to it (§3a "Alpha"). Record 123's strip is decoded
//! by the decoder of picture pages through [`draw::strip_page`], rows down to the crop's last; a
//! strip that does not decode is left out, as in the PDF, and counted apart ([`super::Drawn`]).
//!
//! Charged before the work (§8, `render` of a vector page): the box's points walked, its pixels on
//! the page at the shaded weight ([`crate::render::charge::SHADED_PIXEL_WEIGHT`]: a picture is drawn
//! as a pattern) and [`SHADER`] a tile (mdi-68 re-check B N4), then its source pixels decoded, at each draw: a DIB's crop at [`SOURCE_PIXEL`], a
//! strip's rows decoded, its whole width, at [`STRIP_PIXEL`] (mdi-68 re-check B N3). The pixmap is 4
//! bytes a pixel of the crop, reserved first: at most [`MAX_PIXELS`]; it is dropped after its draw.

use tiny_skia::{
    BlendMode, FillRule, FilterQuality, IntSize, Paint, Path, PathBuilder, Pattern, Pixmap,
    SpreadMode, Transform,
};

use super::{BROKEN, Drawer, OVER, VectorError, inside, map_box, number, rule_of};
use crate::draw::{self, Bits, Crop, How, Picture, Rule, Source, Tile};
use crate::limits::{MAX_EMF_PICTURE_BYTES, MAX_PATTERN_CELL_SIDE};
use crate::raster::{Colour, decode_ptc};
use crate::render::charge::{SHADER, SOURCE_PIXEL, STRIP_PIXEL, box_pixels, tiles};
use crate::render::cut;

/// The most pixels of a picture's pixmap *(Claude's call)*: a crop of 256 MiB as RGB (§8, "One
/// embedded image of an EMF"), so 341 MiB at 4 bytes a pixel. Only a stencil, 1 bit a pixel as
/// written, can pass it: such a page is `too-large`.
pub const MAX_PIXELS: u64 = MAX_EMF_PICTURE_BYTES / 3;

/// What became of a picture.
pub(super) enum Outcome {
    /// Drawn, or nothing of it is on the page.
    Drawn,
    /// A strip that does not decode: left out.
    LeftOut,
}

/// A pixmap of `w` x `h`, all transparent, its bytes reserved first.
pub(super) fn new_pixmap(w: u32, h: u32) -> Result<Pixmap, VectorError> {
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(VectorError::TooLarge(
            "a picture past the pixels render holds",
        ));
    }
    let size = IntSize::from_wh(w, h).ok_or(VectorError::Bug("a picture of no size"))?;
    let bytes = usize::try_from(u64::from(w) * u64::from(h) * 4)
        .map_err(|_| VectorError::Bug("a picture past the caps"))?;
    let mut data = Vec::new();
    data.try_reserve_exact(bytes)
        .map_err(|_| VectorError::Memory)?;
    data.resize(bytes, 0);
    Pixmap::from_vec(data, size).ok_or(VectorError::Bug("a pixmap of the picture's size"))
}

/// Row `i` of `pixmap`'s bytes (premultiplied RGBA); `None` past them.
fn row_of(pixmap: &mut Pixmap, i: u32) -> Option<&mut [u8]> {
    let w = pixmap.width() as usize * 4;
    let start = (i as usize).checked_mul(w)?;
    pixmap.data_mut().get_mut(start..start.checked_add(w)?)
}

/// Puts the RGB samples `rgb` into `row` opaque.
fn put_opaque(row: &mut [u8], rgb: &[u8]) {
    for (p, &[r, g, b]) in row
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgb.as_chunks::<3>().0)
    {
        *p = [r, g, b, 255];
    }
}

/// The pixmap of a DIB `source` painted so, its rows read from `emf`. A row not in `emf` is a list
/// `draw_page` does not make.
pub(super) fn dib_pixmap(source: &Source, how: &How, emf: &[u8]) -> Result<Pixmap, VectorError> {
    const OUTSIDE: VectorError = VectorError::Bug("a picture's bits outside its page's EMF");
    let mut pixmap = new_pixmap(source.crop.w, source.crop.h)?;
    let mut rgb = Vec::new();
    for i in 0..source.crop.h {
        match how {
            How::Alpha => source.bgra_row(emf, i, &mut rgb).ok_or(OUTSIDE)?,
            _ => source.rgb_row(emf, i, &mut rgb).ok_or(OUTSIDE)?,
        }
        let row = row_of(&mut pixmap, i).ok_or(OUTSIDE)?;
        match how {
            How::Image | How::Multiply | How::Invert { .. } => put_opaque(row, &rgb),
            &How::Stencil { on, paint } => {
                let on = [on.r, on.g, on.b];
                let pixels = row.as_chunks_mut::<4>().0.iter_mut();
                for (p, c) in pixels.zip(rgb.as_chunks::<3>().0) {
                    if *c == on {
                        *p = [paint.r, paint.g, paint.b, 255];
                    }
                }
            }
            How::Alpha => {
                // Blue, green, red, alpha; premultiplied, a channel over its alpha clamped to it.
                let pixels = row.as_chunks_mut::<4>().0.iter_mut();
                for (p, &[b, g, r, a]) in pixels.zip(rgb.as_chunks::<4>().0) {
                    *p = [r.min(a), g.min(a), b.min(a), a];
                }
            }
        }
    }
    Ok(pixmap)
}

/// The pixmap of record 123's strip `source`, its crop, opaque; `None` when the strip does not
/// decode.
fn strip_pixmap(source: &Source, strip: &[u8]) -> Result<Option<Pixmap>, VectorError> {
    const OUTSIDE: VectorError = VectorError::Bug("a strip's crop outside its picture");
    let top = source.top_row().ok_or(OUTSIDE)?;
    let crop = source.crop;
    let end = top.checked_add(crop.h).ok_or(OUTSIDE)?;
    if u64::from(crop.x) + u64::from(crop.w) > u64::from(source.width) || end > source.height {
        return Err(OUTSIDE);
    }
    let mut pixmap = new_pixmap(crop.w, crop.h)?;
    let page = draw::strip_page(source.width, source.height, strip);
    let Ok(mut decoded) = decode_ptc(&page) else {
        return Ok(None);
    };
    if decoded.colour() != Colour::Rgb
        || decoded.width() != source.width
        || decoded.height() != source.height
    {
        return Err(VectorError::Bug("a strip of another shape than its tags"));
    }
    let stride = decoded.stride().max(1);
    // Inside the row: x and w are inside the width.
    let columns = crop.x as usize * 3..(crop.x as usize + crop.w as usize) * 3;
    let mut at = 0u32;
    while at < end {
        let rows = match decoded.next_rows() {
            Ok(Some(rows)) => rows,
            Ok(None) => return Err(OUTSIDE),
            Err(_) => return Ok(None),
        };
        for samples in rows.chunks_exact(stride) {
            if (top..end).contains(&at) {
                let rgb = samples.get(columns.clone()).ok_or(OUTSIDE)?;
                let row = row_of(&mut pixmap, at - top).ok_or(OUTSIDE)?;
                put_opaque(row, rgb);
            }
            at += 1;
        }
    }
    Ok(Some(pixmap))
}

/// The unit square under `place` (device pixels) as a closed path, and its extent.
fn unit_box(place: [f32; 6]) -> Result<(Path, [f64; 4]), VectorError> {
    let [a, b, c, d, e, f] = place.map(f64::from);
    let corner = |u: f64, v: f64| [a * u + c * v + e, b * u + d * v + f];
    let corners = [
        corner(0.0, 0.0),
        corner(1.0, 0.0),
        corner(1.0, 1.0),
        corner(0.0, 1.0),
    ];
    let mut builder = PathBuilder::new();
    let mut extent = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (i, [x, y]) in corners.into_iter().enumerate() {
        // Each entry within 1e6: a corner within 3e6, exact enough in f32.
        if i == 0 {
            builder.move_to(x as f32, y as f32);
        } else {
            builder.line_to(x as f32, y as f32);
        }
        extent = [
            extent[0].min(x),
            extent[1].min(y),
            extent[2].max(x),
            extent[3].max(y),
        ];
    }
    builder.close();
    // A determinant other than 0: the box has area, so the path is made.
    Ok((builder.finish().ok_or(BROKEN)?, extent))
}

/// The picture's place checked as the writer checks it: every entry a number the list holds, a
/// determinant other than 0.
fn place_ok(place: [f32; 6]) -> bool {
    let [a, b, c, d, ..] = place.map(f64::from);
    place.iter().all(|&v| number(f64::from(v))) && a * d - b * c != 0.0
}

/// The source's crop inside its picture, of some size: what the builder lists.
fn crop_ok(source: &Source) -> bool {
    let c = source.crop;
    c.w > 0
        && c.h > 0
        && u64::from(c.x) + u64::from(c.w) <= u64::from(source.width)
        && u64::from(c.y) + u64::from(c.h) <= u64::from(source.height)
}

/// A tile as the writer takes it (`src/pdf/vector.rs`, `tile_ok`): a DIB cell 1 ..= 1024 pixels a
/// side, cropped to the whole of it, its origin a number inside the cell.
fn tile_ok(tile: &Tile) -> bool {
    let cell = &tile.cell;
    let (w, h) = (cell.width, cell.height);
    let side = 1..=MAX_PATTERN_CELL_SIDE;
    let inside = |v: f32, side: u32| number(f64::from(v)) && v >= 0.0 && v < side as f32;
    side.contains(&w)
        && side.contains(&h)
        && cell.crop == Crop { x: 0, y: 0, w, h }
        && matches!(cell.bits, Bits::Dib { .. })
        && inside(tile.origin.x, w)
        && inside(tile.origin.y, h)
}

impl Drawer {
    /// The fill of a pattern brush (spec 0001 §3a, CREATEMONOBRUSH): `path` (device pixels, of
    /// extent `extent`, its points charged by the caller) filled with `tile`'s cell, 1 device pixel
    /// a sample, repeated from the tile's origin in device pixels, as the writer's tiling pattern
    /// (`src/pdf/vector.rs`, `pattern_fill`). Charged before the work: the path's box as a fill's
    /// but at the shaded weight ([`crate::render::charge::SHADED_PIXEL_WEIGHT`]) and [`SHADER`] a
    /// tile (mdi-68 re-check B N4), then the cell's
    /// pixels decoded at each use, at [`SOURCE_PIXEL`] (mdi-68 re-check B N3: the cell is decoded
    /// again for each fill).
    #[allow(clippy::too_many_arguments)] // one fill, its paint and where it goes
    pub(super) fn tiled(
        &mut self,
        path: &Path,
        extent: [f64; 4],
        tile: &Tile,
        rule: Rule,
        emf: &[u8],
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&tiny_skia::Mask>,
    ) -> Result<(), VectorError> {
        if !tile_ok(tile) {
            return Err(BROKEN);
        }
        let bounds = map_box(self.map, extent);
        self.meter
            .shaded(box_pixels(bounds, self.width, self.height))
            .map_err(|_| OVER)?;
        self.meter
            .charge(SHADER * tiles(self.width, self.height))
            .map_err(|_| OVER)?;
        let cell = &tile.cell;
        self.meter
            .charge(u64::from(cell.width) * u64::from(cell.height) * SOURCE_PIXEL)
            .map_err(|_| OVER)?;
        let image = dib_pixmap(cell, &How::Image, emf)?;
        let paint = Paint {
            shader: Pattern::new(
                image.as_ref(),
                SpreadMode::Repeat,
                FilterQuality::Nearest,
                1.0,
                Transform::from_translate(tile.origin.x, tile.origin.y),
            ),
            anti_alias: true,
            ..Paint::default()
        };
        self.patterned(path, bounds, paint, rule_of(rule), area, pixmap, mask)
    }

    /// `picture` drawn: its box filled with its pixels, cut to `area` when not inside it, through
    /// `mask`; its samples read from `emf`.
    pub(super) fn picture(
        &mut self,
        picture: &Picture,
        emf: &[u8],
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&tiny_skia::Mask>,
    ) -> Result<Outcome, VectorError> {
        let source = &picture.source;
        if !place_ok(picture.place) || !crop_ok(source) || !picture.how.fits(source.crop) {
            return Err(BROKEN);
        }
        let (path, extent) = unit_box(picture.place)?;
        let bounds = map_box(self.map, extent);
        self.meter
            .path(cut::walked(&path, self.map))
            .map_err(|_| OVER)?;
        self.meter
            .shaded(box_pixels(bounds, self.width, self.height))
            .map_err(|_| OVER)?;
        self.meter
            .charge(SHADER * tiles(self.width, self.height))
            .map_err(|_| OVER)?;
        // No product wraps: a strip's sides are each under 20,000 (§8, `read_strip`); a DIB's
        // are not capped so, but its crop is within a picture's 256 MiB as written (`How::fits`
        // above, under 2^31 pixels at 1 bit a pixel), so w x h x 20 is under 2^36.
        let decoded = match &source.bits {
            Bits::Dib { .. } => u64::from(source.crop.w) * u64::from(source.crop.h) * SOURCE_PIXEL,
            // Every row down to the crop's last is decoded, the whole width.
            Bits::Strip { .. } => {
                let top = source.top_row().ok_or(BROKEN)?;
                u64::from(source.width) * (u64::from(top) + u64::from(source.crop.h)) * STRIP_PIXEL
            }
        };
        self.meter.charge(decoded).map_err(|_| OVER)?;
        let image = match &source.bits {
            Bits::Dib { .. } => dib_pixmap(source, &picture.how, emf)?,
            Bits::Strip { span } => {
                if !matches!(picture.how, How::Image) {
                    return Err(VectorError::Bug("a strip drawn otherwise than as an image"));
                }
                let strip = span
                    .of(emf)
                    .ok_or(VectorError::Bug("a picture's bits outside its page's EMF"))?;
                match strip_pixmap(source, strip)? {
                    Some(image) => image,
                    None => return Ok(Outcome::LeftOut),
                }
            }
        };
        // Image pixels to device pixels: the unit square's map after 1 / the crop's size.
        let [a, b, c, d, e, f] = picture.place;
        let ts = Transform::from_row(a, b, c, d, e, f)
            .pre_scale(1.0 / source.crop.w as f32, 1.0 / source.crop.h as f32);
        let paint = Paint {
            shader: Pattern::new(
                image.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Nearest,
                1.0,
                ts,
            ),
            blend_mode: if picture.how == How::Multiply {
                BlendMode::Multiply
            } else {
                BlendMode::SourceOver
            },
            anti_alias: true,
            ..Paint::default()
        };
        self.patterned(&path, bounds, paint, FillRule::Winding, area, pixmap, mask)?;
        Ok(Outcome::Drawn)
    }

    /// `path` (device pixels, of output bounds `bounds`) filled with `paint`, whose shader is in
    /// device pixels: as it is when inside `area`, else cut to it, the shader taken to output
    /// pixels first (tiny-skia moves a shader by the fill's transform, and a cut path's is the
    /// identity: `painter.rs`, `fill_path`). Charged by the caller but for the cut's points and the scan.
    #[allow(clippy::too_many_arguments)] // one fill, its paint and where it goes
    pub(super) fn patterned(
        &mut self,
        path: &Path,
        bounds: [f64; 4],
        mut paint: Paint<'_>,
        rule: FillRule,
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&tiny_skia::Mask>,
    ) -> Result<(), VectorError> {
        if inside(bounds, area) {
            // Its box is at the shaded weight: only its edges' rows are charged more.
            if self.scan(path, self.map, true, true)? {
                pixmap.fill_path(path, &paint, rule, self.transform, mask);
            }
            return Ok(());
        }
        paint.shader.transform(self.transform);
        self.cut_fill(path, area, &paint, rule, pixmap, mask, true)
    }
}

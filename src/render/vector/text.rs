//! A drawing's text runs (spec 0001 §4.2; mdi-65 D2, D3): each glyph's outline read by skrifa from the
//! proved font's bytes, unhinted, and filled non-zero in the run's colour, through the drawing's box
//! and mask as a shape is.
//!
//! Written from the list's definition of a run (`draw::Text`), not from the writer's placing: glyph i
//! sits at `origin + axes · (sum of the advances before it, 0)`, its outline scaled by
//! `size / unitsPerEm`, y up in the font. A run in a blank font is not drawn: its glyphs are empty
//! (spec 0001 §3d), so it has no ink.
//!
//! **The charge** (§8, the `render` of a vector page row): each glyph drawn costs
//! [`GLYPH`](crate::render::charge::GLYPH) and [`GLYPH_POINT`](crate::render::charge::GLYPH_POINT) a
//! point of its outline, unfolded (skrifa reads it again each time, mdi-68 F3), and the pixels of its box (one em square at its pen, or its outline's box if
//! that is larger) cut to the page, at the slow weight under a mask
//! ([`crate::render::charge::SLOW_PIXEL_WEIGHT`]), both before it is filled; a glyph cut to its box
//! is charged its points again ([`Drawer::cut_fill`]). The points of a (font, glyph) are counted
//! once, by walking its outline with a counting pen, and kept (one `u32` a glyph of a font, made at
//! the font's first glyph drawn), so a glyph drawn a million times is `too-large` in time of the
//! charge. The first walk of a glyph comes before its charge: past the total, at most one glyph's
//! points (65,535, the check of §3d) are walked unpaid.
//!
//! A glyph skrifa will not draw (no outline, an error part-way, a buffer past [`MAX_MEMORY`]) is
//! drawn as nothing, its counted points still charged: the PDF then differs and the cross-check
//! shows it (the safe side).

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, Hinting, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider, OutlineGlyphCollection};
use tiny_skia::{FillRule, Path, PathBuilder, Pixmap};

use super::{BROKEN, Drawer, OVER, VectorError, inside, map_box, paint_of};
use crate::draw::{self, FontKey, PageFont};
use crate::render::charge::box_pixels;

/// The most bytes skrifa's scratch for one glyph may take *(Claude's call)*: its glyf scaler needs
/// some 20 bytes a point and the check of §3d holds a glyph to 65,535 points unfolded, so a buffer
/// past this is a font that check did not see, and the glyph is drawn as nothing.
pub(in crate::render) const MAX_MEMORY: usize = 16 << 20;

/// A glyph's count not yet walked.
const UNKNOWN: u32 = u32::MAX;
/// Set on a count whose glyph skrifa will not draw.
const FAILS: u32 = 1 << 31;

/// One font's outlines and its glyphs' point counts.
struct Face<'p> {
    outlines: Option<OutlineGlyphCollection<'p>>,
    /// Font units to an em.
    per_em: f64,
    /// By glyph id: [`UNKNOWN`], or the points walked, with [`FAILS`] set when it will not draw.
    counts: Vec<u32>,
}

/// The outlines of a page's fonts, opened at each font's first glyph drawn, and skrifa's scratch.
pub(super) struct Outlines<'p> {
    fonts: &'p [PageFont],
    faces: Vec<Option<Face<'p>>>,
    memory: Vec<u8>,
}

impl<'p> Outlines<'p> {
    /// None opened yet.
    ///
    /// # Errors
    ///
    /// [`VectorError::Memory`] when the slots cannot be reserved.
    pub(super) fn new(fonts: &'p [PageFont]) -> Result<Outlines<'p>, VectorError> {
        let mut faces = Vec::new();
        faces
            .try_reserve_exact(fonts.len())
            .map_err(|_| VectorError::Memory)?;
        faces.resize_with(fonts.len(), || None);
        Ok(Outlines {
            fonts,
            faces,
            memory: Vec::new(),
        })
    }

    /// The face of font `index`, opened at its first use.
    fn face(&mut self, index: usize) -> Result<&mut Face<'p>, VectorError> {
        let fonts = self.fonts;
        let slot = self.faces.get_mut(index).ok_or(BROKEN)?;
        if slot.is_none() {
            let font = &fonts.get(index).ok_or(BROKEN)?.font;
            let n = usize::from(font.glyphs());
            let mut counts = Vec::new();
            counts
                .try_reserve_exact(n)
                .map_err(|_| VectorError::Memory)?;
            counts.resize(n, UNKNOWN);
            let outlines = FontRef::new(font.bytes()).ok().map(|f| f.outline_glyphs());
            *slot = Some(Face {
                outlines,
                per_em: f64::from(font.units_per_em()),
                counts,
            });
        }
        slot.as_mut().ok_or(BROKEN)
    }
}

/// Counts the points of an outline: 1 an on-curve point, 2 a quadratic, 3 a cubic.
#[derive(Default)]
struct Counter(u64);

impl OutlinePen for Counter {
    fn move_to(&mut self, _: f32, _: f32) {
        self.0 = self.0.saturating_add(1);
    }
    fn line_to(&mut self, _: f32, _: f32) {
        self.0 = self.0.saturating_add(1);
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 = self.0.saturating_add(2);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 = self.0.saturating_add(3);
    }
    fn close(&mut self) {}
}

/// The run's map of a glyph's font units to device pixels: `[a, b, c, d, e, f]`, x' = a x + c y + e.
pub(in crate::render) type Map = [f64; 6];

/// Builds the outline in device pixels under a [`Map`]; `bad` once a point is not finite.
pub(in crate::render) struct Builder {
    pub(in crate::render) map: Map,
    pub(in crate::render) path: PathBuilder,
    pub(in crate::render) bad: bool,
}

impl Builder {
    fn at(&mut self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.map;
        let (x, y) = (f64::from(x), f64::from(y));
        let (u, v) = (a * x + c * y + e, b * x + d * y + f);
        if !(u.is_finite() && v.is_finite() && (u as f32).is_finite() && (v as f32).is_finite()) {
            self.bad = true;
            return (0.0, 0.0);
        }
        (u as f32, v as f32)
    }
}

impl OutlinePen for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (cx, cy) = self.at(cx, cy);
        let (x, y) = self.at(x, y);
        self.path.quad_to(cx, cy, x, y);
    }
    fn curve_to(&mut self, c0x: f32, c0y: f32, c1x: f32, c1y: f32, x: f32, y: f32) {
        let (c0x, c0y) = self.at(c0x, c0y);
        let (c1x, c1y) = self.at(c1x, c1y);
        let (x, y) = self.at(x, y);
        self.path.cubic_to(c0x, c0y, c1x, c1y, x, y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// Draws `glyph` of `outlines` with `pen`, unhinted, in font units, with `memory` as skrifa's scratch
/// (grown to what it asks, within [`MAX_MEMORY`]); false when it will not draw.
pub(in crate::render) fn walk(
    outlines: &OutlineGlyphCollection<'_>,
    glyph: u16,
    memory: &mut Vec<u8>,
    pen: &mut impl OutlinePen,
) -> Result<bool, VectorError> {
    let Some(outline) = outlines.get(GlyphId::new(u32::from(glyph))) else {
        return Ok(false);
    };
    let need = outline.draw_memory_size(Hinting::None);
    if need > MAX_MEMORY {
        return Ok(false);
    }
    if memory.len() < need {
        memory
            .try_reserve_exact(need - memory.len())
            .map_err(|_| VectorError::Memory)?;
        memory.resize(need, 0);
    }
    let buffer = memory.get_mut(..need).ok_or(BROKEN)?;
    let settings =
        DrawSettings::unhinted(Size::unscaled(), LocationRef::default()).with_memory(Some(buffer));
    Ok(outline.draw(settings, pen).is_ok())
}

/// The bounds of `path` as `[left, top, right, bottom]`.
fn bounds(path: &Path) -> [f64; 4] {
    let r = path.bounds();
    [r.left(), r.top(), r.right(), r.bottom()].map(f64::from)
}

impl Drawer {
    /// The glyphs of `text`, in order, through `area` and `mask`.
    pub(super) fn text(
        &mut self,
        text: &draw::Text,
        fonts: &mut Outlines<'_>,
        area: [f64; 4],
        pixmap: &mut Pixmap,
        mask: Option<&tiny_skia::Mask>,
    ) -> Result<(), VectorError> {
        let font = fonts.fonts.get(text.font).ok_or(BROKEN)?;
        if let FontKey::Blank(_) = font.key {
            return Ok(());
        }
        let glyphs = font.font.glyphs();
        if !(text.size.is_finite() && text.size > 0.0) {
            return Err(BROKEN);
        }
        let size = f64::from(text.size);
        let [a, b, c, d] = text.axes.unwrap_or([1.0, 0.0, 0.0, 1.0]).map(f64::from);
        let (ox, oy) = (f64::from(text.origin.x), f64::from(text.origin.y));
        if ![a, b, c, d, ox, oy].iter().all(|v| v.is_finite()) {
            return Err(BROKEN);
        }
        let paint = paint_of(text.color);
        fonts.face(text.font)?;
        let Outlines { faces, memory, .. } = fonts;
        let face = faces
            .get_mut(text.font)
            .and_then(Option::as_mut)
            .ok_or(BROKEN)?;
        let s = size / face.per_em;
        let mut pen = 0.0f64;
        for g in &text.glyphs {
            if g.id == 0 || g.id >= glyphs || !g.advance.is_finite() {
                return Err(BROKEN);
            }
            // This glyph's pen along the run's x; font units (y up) to the run (y down) to device.
            let at = pen;
            pen += f64::from(g.advance);
            let map: Map = [a * s, b * s, -c * s, -d * s, ox + a * at, oy + b * at];
            let slot = face.counts.get_mut(usize::from(g.id)).ok_or(BROKEN)?;
            if *slot == UNKNOWN {
                let mut counter = Counter::default();
                let drawn = match &face.outlines {
                    Some(o) => walk(o, g.id, memory, &mut counter)?,
                    None => false,
                };
                // Far under 2^31: the check of §3d holds a glyph to 65,535 points.
                let n = u32::try_from(counter.0.min(u64::from(FAILS - 1))).unwrap_or(FAILS - 1);
                *slot = if drawn { n } else { n | FAILS };
            }
            let count = *slot;
            if count & FAILS != 0 {
                // Not walked again: its counted points only.
                self.meter
                    .points(u64::from(count & !FAILS))
                    .map_err(|_| OVER)?;
                continue;
            }
            self.meter.glyph(u64::from(count)).map_err(|_| OVER)?;
            // One em square at the pen, from the baseline up, in device pixels.
            let corners = [[0.0, 0.0], [size, 0.0], [0.0, -size], [size, -size]]
                .map(|[x, y]| [ox + a * (at + x) + c * y, oy + b * (at + x) + d * y]);
            let em_box = [
                corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
                corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
                corners
                    .iter()
                    .map(|p| p[0])
                    .fold(f64::NEG_INFINITY, f64::max),
                corners
                    .iter()
                    .map(|p| p[1])
                    .fold(f64::NEG_INFINITY, f64::max),
            ];
            let em_pixels = box_pixels(map_box(self.map, em_box), self.width, self.height);
            let Some(outlines) = &face.outlines else {
                continue;
            };
            let mut builder = Builder {
                map,
                path: PathBuilder::new(),
                bad: false,
            };
            if !walk(outlines, g.id, memory, &mut builder)? {
                continue;
            }
            if builder.bad {
                return Err(BROKEN);
            }
            let Some(path) = builder.path.finish() else {
                self.meter
                    .pixels(em_pixels, mask.is_some())
                    .map_err(|_| OVER)?;
                continue;
            };
            let outline = map_box(self.map, bounds(&path));
            let ink = box_pixels(outline, self.width, self.height);
            self.meter
                .pixels(em_pixels.max(ink), mask.is_some())
                .map_err(|_| OVER)?;
            self.fill(
                &path,
                inside(outline, area),
                area,
                &paint,
                FillRule::Winding,
                pixmap,
                mask,
            )?;
        }
        Ok(())
    }
}

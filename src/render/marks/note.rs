//! A text note's text over its fill (spec 0001 §3c; mdi-65 D3, D4): the same lines the PDF writer
//! lays out ([`crate::marks::layout`], shared), each glyph's outline read unhinted by skrifa from the
//! face the writer chooses ([`crate::draw::note_face`]) and filled black over the page, its
//! anti-aliased coverage blended by r() (§13.5).
//!
//! **Which** text is drawn follows the writer's order (`src/pdf/marks.rs`, `note_text`): a fill left
//! out leaves its text out; a text the reader cut is left out; the node's transform is decided first
//! ([`layout::placing`]: a scale of 0 hides the text, a number out of range leaves it out); a cap an
//! earlier mark passed leaves out a text with a character; then the page's 50,000 characters (past
//! them, this note's text and every later one's); then the face, the measure and the wrap, and the
//! pens' range ([`layout::pens_in_range`]). A text no line of which holds a character draws nothing
//! and the note's outcome is its fill's. The file's totals (its 10,000,000 characters, its blank
//! fonts, the PDF's content) are not carried: a page is drawn as if alone (mdi-65 D4).
//!
//! **Where:** a unit (1/1000 inch) is where the PDF puts it, `u × 0.072` points through the node's
//! transform as krilla gets it, and a point is `dpi / 72` pixels of the sheet (the page's dpi on a
//! picture page, d on a vector page): the writer's place at the canvas's pixels. A glyph's outline
//! is scaled to 9 points (125 units an em) at its pen on the line's baseline, y up in the font. A
//! missing glyph that has a frame is the frame ([`layout::frame_boxes`], even-odd); its character,
//! in the writer's blank font, has no ink and is not drawn.
//!
//! **The charge** *(Claude's call)*, before anything of the text is drawn: each glyph 16 a point of
//! its outline, unfolded (counted once a glyph of the face and kept, as on a vector page), and the
//! pixels of its box on the page (of its em square from the baseline up and its outline's box,
//! each cut to the page, the more pixels: the fill walks the outline's box on the page, wherever
//! the em square is); each frame 16 × its 8 points and its box's pixels. The boxes' pixels go to the
//! page's drawn pixels (its 16 × cap, spec 0001 §8 "a note's text in `render` each glyph's box"), the
//! whole to the notes' work of the page, 512 × its pixels and at most 20 Gpx (§8's `render` row).
//! Past either the text is left out and the page's later marks too, as past any cap of the marks.
//! A glyph's first walk comes before its charge, so past the total at most one glyph's points are
//! walked unpaid. The coverage is held in bands of at most [`MASK_BYTES`], reserved first.

use skrifa::{FontRef, MetadataProvider, OutlineGlyphCollection};
use tiny_skia::{FillRule, IntSize, Mask, Path, PathBuilder, Transform};

use super::{Canvas, Cost, Fate, MASK_BYTES, MarkError, Pass, blend};
use crate::draw::NoteFace;
use crate::font::Faces;
use crate::limits;
use crate::marks::Note;
use crate::marks::layout::{self, EM, Glyph, Line, POINTS_PER_UNIT, Placing, SIDE};
use crate::marks::rtf;
use crate::render::charge::box_pixels;
use crate::render::vector::VectorError;
use crate::render::vector::text::{Builder, Map, walk};

/// Work a point walked (§8's `render` row).
const POINT: u64 = 16;
/// The points of a missing glyph's frame: two boxes of 4.
const FRAME_POINTS: u64 = 8;
/// The notes' work of a page: this many units a pixel of the canvas (§8's `render` row).
const WORK_PER_PIXEL: u64 = 512;
/// ... and at most this.
const MAX_WORK: u64 = 20_000_000_000;
/// Points an inch: a point is `dpi / 72` pixels.
const POINTS_PER_INCH: f64 = 72.0;
/// The memory a note's text could not have.
const MEMORY: MarkError = MarkError::Memory("the memory of a note's text could not be reserved");

/// A glyph of the face: its points and outline box, once walked.
#[derive(Clone, Copy)]
struct Entry {
    /// Its points, unfolded; `None` until walked.
    points: Option<u32>,
    /// Whether skrifa draws it.
    draws: bool,
    /// Its outline's box in font units, `[x0, y0, x1, y1]`, y up; `None` for no point.
    bounds: Option<[f32; 4]>,
}

/// Counts an outline's points (1 an on-curve point, 2 a quadratic, 3 a cubic) and its box.
struct Measure {
    points: u64,
    bounds: Option<[f32; 4]>,
}

impl Measure {
    fn see(&mut self, n: u64, xy: &[(f32, f32)]) {
        self.points = self.points.saturating_add(n);
        for &(x, y) in xy {
            self.bounds = Some(match self.bounds {
                None => [x, y, x, y],
                Some([a, b, c, d]) => [a.min(x), b.min(y), c.max(x), d.max(y)],
            });
        }
    }
}

impl skrifa::outline::OutlinePen for Measure {
    fn move_to(&mut self, x: f32, y: f32) {
        self.see(1, &[(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.see(1, &[(x, y)]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.see(2, &[(cx, cy), (x, y)]);
    }
    fn curve_to(&mut self, c0x: f32, c0y: f32, c1x: f32, c1y: f32, x: f32, y: f32) {
        self.see(3, &[(c0x, c0y), (c1x, c1y), (x, y)]);
    }
    fn close(&mut self) {}
}

/// The notes' text of one page: the face (chosen at the first text that needs it, as the writer's
/// once a page), its glyphs' counts, the characters and work spent.
pub(super) struct Notes<'f> {
    faces: &'f mut Faces,
    face: Option<Option<NoteFace>>,
    /// By glyph id of the face, made at its first text.
    entries: Vec<Entry>,
    chars: u64,
    chars_over: bool,
    work: u64,
    work_cap: u64,
    /// skrifa's scratch.
    memory: Vec<u8>,
}

/// How one glyph of a text is drawn.
#[derive(Clone, Copy)]
enum Ink {
    /// Its outline, glyph `id` under its map, and its em square from the baseline up (canvas
    /// pixels).
    Outline(u16, Map, [f64; 4]),
    /// A missing glyph's frame, its two boxes in canvas pixels.
    Frame([[f64; 4]; 2]),
}

/// A unit's place on the canvas: the PDF's points through the node's transform, then dpi / 72.
#[derive(Clone, Copy)]
struct Place {
    /// `[sx, sy, dx, dy]` as krilla gets them (dx, dy in points).
    t: [f64; 4],
    /// Pixels a point across and down.
    k: [f64; 2],
}

impl Place {
    fn x(&self, u: f64) -> f64 {
        (self.t[0] * u * POINTS_PER_UNIT + self.t[2]) * self.k[0]
    }
    fn y(&self, u: f64) -> f64 {
        (self.t[1] * u * POINTS_PER_UNIT + self.t[3]) * self.k[1]
    }
    /// The box of `[l, t, r, b]` units, in pixels, each side its min and max.
    fn units_box(&self, [l, t, r, b]: [f64; 4]) -> [f64; 4] {
        let (x0, x1, y0, y1) = (self.x(l), self.x(r), self.y(t), self.y(b));
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
    }
}

impl<'f> Notes<'f> {
    /// No text drawn yet on a page of `pixels` pixels, its faces `faces`.
    pub(super) fn new(faces: &'f mut Faces, pixels: u64) -> Notes<'f> {
        Notes {
            faces,
            face: None,
            entries: Vec::new(),
            chars: 0,
            chars_over: false,
            work: 0,
            work_cap: WORK_PER_PIXEL.saturating_mul(pixels).min(MAX_WORK),
            memory: Vec::new(),
        }
    }

    /// The face, chosen once a page; its glyphs' entries made with it.
    fn face(&mut self) -> Result<Option<NoteFace>, MarkError> {
        if self.face.is_none() {
            let face = crate::draw::note_face(self.faces);
            if let Some(f) = &face {
                let n = usize::from(f.font.glyphs());
                self.entries.try_reserve_exact(n).map_err(|_| MEMORY)?;
                self.entries.resize(
                    n,
                    Entry {
                        points: None,
                        draws: false,
                        bounds: None,
                    },
                );
            }
            self.face = Some(face);
        }
        Ok(self.face.clone().flatten())
    }

    /// The text of note `n` over `canvas`, after its fill's `fill`: the note's outcome.
    pub(super) fn text(
        &mut self,
        canvas: &mut Canvas,
        n: &Note,
        fill: Fate,
        pass: &mut Pass,
    ) -> Result<Fate, MarkError> {
        if fill == Fate::LeftOut {
            return Ok(Fate::LeftOut);
        }
        // One note's text held at a time, as the writer's.
        let read = rtf::read(&n.rtf);
        if read.reasons.contains(&rtf::Plain::Cut) {
            return Ok(Fate::LeftOut);
        }
        let t = match layout::placing(n.transform) {
            Placing::Plain => [1.0, 1.0, 0.0, 0.0],
            Placing::Scaled(t) => t.map(f64::from),
            Placing::Hidden => return Ok(Fate::Nothing),
            Placing::OutOfRange => return Ok(Fate::LeftOut),
        };
        if pass.stopped && read.text.chars().any(|c| c != '\n') {
            return Ok(Fate::LeftOut);
        }
        let chars = self
            .chars
            .saturating_add(u64::try_from(read.chars).unwrap_or(u64::MAX));
        if self.chars_over || chars > limits::MAX_PAGE_NOTE_CHARS {
            self.chars_over = true;
            return Ok(Fate::LeftOut);
        }
        let Some(face) = self.face()? else {
            return Ok(Fate::LeftOut);
        };
        let Some(measured) = layout::measure(&read.text, &face.font, face.letters) else {
            return Ok(Fate::LeftOut);
        };
        drop(read);
        let room = f64::from(n.hosted.width) - 2.0 * SIDE;
        let Some(lines) = layout::wrap(&measured.glyphs, room) else {
            return Ok(Fate::LeftOut);
        };
        if !layout::pens_in_range(&measured.glyphs, &lines, n.hosted, n.transform) {
            return Ok(Fate::LeftOut);
        }
        let place = Place {
            t,
            k: [
                pass.sheet.dpi_x / POINTS_PER_INCH,
                pass.sheet.dpi_y / POINTS_PER_INCH,
            ],
        };
        let outlines = FontRef::new(face.font.bytes())
            .ok()
            .map(|f| f.outline_glyphs());
        let per_em = f64::from(face.font.units_per_em());
        let size = (canvas.width, canvas.height);
        let (w, h) = (
            u32::try_from(size.0).map_err(|_| MarkError::Bug("a canvas past the caps"))?,
            u32::try_from(size.1).map_err(|_| MarkError::Bug("a canvas past the caps"))?,
        );
        // Counted whole before anything is drawn.
        let mut drawn = Cost {
            drawn: pass.drawn,
            time: pass.time,
        };
        let (mut work, mut any) = (self.work, false);
        let mut over = false;
        self.each(&measured.glyphs, &lines, n, place, per_em, |me, ink| {
            any = true;
            let Some(ink) = ink else {
                return Ok(true);
            };
            let (points, px) = me.cost(ink, outlines.as_ref(), w, h)?;
            drawn = Cost {
                drawn: drawn.drawn.saturating_add(px),
                time: drawn.time.saturating_add(px),
            };
            work = work
                .saturating_add(points.saturating_mul(POINT))
                .saturating_add(px);
            if drawn.drawn > pass.cap || drawn.time > pass.time_cap || work > me.work_cap {
                over = true;
                return Ok(false);
            }
            Ok(true)
        })?;
        if over {
            pass.stopped = true;
            return Ok(Fate::LeftOut);
        }
        // Built (charged) now: the characters, the pixels and the work.
        self.chars = chars;
        if !any {
            return Ok(fill);
        }
        pass.charge(drawn);
        self.work = work;
        self.each(&measured.glyphs, &lines, n, place, per_em, |me, ink| {
            if let Some(ink) = ink {
                me.draw(canvas, ink, outlines.as_ref())?;
            }
            Ok(true)
        })?;
        Ok(Fate::Drawn)
    }

    /// Calls `f` with each glyph of `lines` in order, the ink it has (`None`: none, a space's or a
    /// missing glyph's character), until it returns `false`.
    fn each(
        &mut self,
        glyphs: &[Glyph],
        lines: &[Line],
        n: &Note,
        place: Place,
        per_em: f64,
        mut f: impl FnMut(&mut Self, Option<Ink>) -> Result<bool, MarkError>,
    ) -> Result<(), MarkError> {
        let s = if per_em > 0.0 { EM / per_em } else { 0.0 };
        let left = layout::left(n.hosted);
        for (k, line) in lines.iter().enumerate() {
            let Some(chars) = glyphs.get(line.start..line.end).filter(|g| !g.is_empty()) else {
                continue;
            };
            let baseline = layout::baseline(n.hosted, k);
            let mut pen = left;
            for g in chars {
                let ink = if g.missing() {
                    g.framed.then(|| {
                        Ink::Frame(
                            layout::frame_boxes(pen, baseline)
                                .map(|[l, r, b, t]| place.units_box([l, t, r, b])),
                        )
                    })
                } else if g.id == 0 {
                    None
                } else {
                    // Font units (y up) to units on the line, then to the canvas.
                    let [sx, sy, dx, dy] = place.t;
                    let [kx, ky] = place.k;
                    Some(Ink::Outline(
                        g.id,
                        [
                            kx * sx * POINTS_PER_UNIT * s,
                            0.0,
                            0.0,
                            -ky * sy * POINTS_PER_UNIT * s,
                            kx * (sx * pen * POINTS_PER_UNIT + dx),
                            ky * (sy * baseline * POINTS_PER_UNIT + dy),
                        ],
                        place.units_box([pen, baseline - EM, pen + EM, baseline]),
                    ))
                };
                if !f(self, ink)? {
                    return Ok(());
                }
                pen += g.advance;
            }
        }
        Ok(())
    }

    /// The points and the pixels one glyph is charged on a canvas of `w` × `h`: a glyph's points
    /// walked once and kept, and of its em square and its outline's box, each cut to the canvas,
    /// the more pixels (the fill's work is its outline's box on the canvas, wherever the em square
    /// is); a frame's 8 points and its outer box's pixels.
    fn cost(
        &mut self,
        ink: Ink,
        outlines: Option<&OutlineGlyphCollection<'_>>,
        w: u32,
        h: u32,
    ) -> Result<(u64, u64), MarkError> {
        let (id, map, em) = match ink {
            Ink::Frame([outer, _]) => return Ok((FRAME_POINTS, box_pixels(outer, w, h))),
            Ink::Outline(id, map, em) => (id, map, em),
        };
        let em_px = box_pixels(em, w, h);
        let Some(entry) = self.entries.get(usize::from(id)).copied() else {
            return Ok((0, em_px));
        };
        let entry = match (entry.points, outlines) {
            (Some(_), _) | (None, None) => entry,
            (None, Some(o)) => {
                let mut m = Measure {
                    points: 0,
                    bounds: None,
                };
                let draws = walk(o, id, &mut self.memory, &mut m).map_err(vector_error)?;
                let made = Entry {
                    points: Some(u32::try_from(m.points).unwrap_or(u32::MAX)),
                    draws,
                    bounds: m.bounds,
                };
                if let Some(slot) = self.entries.get_mut(usize::from(id)) {
                    *slot = made;
                }
                made
            }
        };
        let px = match entry.bounds {
            Some(b) if entry.draws => em_px.max(box_pixels(map_box(map, b.map(f64::from)), w, h)),
            _ => em_px,
        };
        Ok((u64::from(entry.points.unwrap_or(0)), px))
    }

    /// Draws one glyph black over `canvas`.
    fn draw(
        &mut self,
        canvas: &mut Canvas,
        ink: Ink,
        outlines: Option<&OutlineGlyphCollection<'_>>,
    ) -> Result<(), MarkError> {
        match ink {
            Ink::Frame(boxes) => {
                let mut pb = PathBuilder::new();
                for [l, t, r, b] in boxes {
                    let Some(rect) =
                        tiny_skia::Rect::from_ltrb(l as f32, t as f32, r as f32, b as f32)
                    else {
                        return Ok(());
                    };
                    pb.push_rect(rect);
                }
                if let Some(path) = pb.finish() {
                    cover(canvas, &path, FillRule::EvenOdd)?;
                }
            }
            Ink::Outline(id, map, _) => {
                let draws = self.entries.get(usize::from(id)).is_some_and(|e| e.draws);
                let Some(o) = outlines.filter(|_| draws) else {
                    return Ok(());
                };
                let mut builder = Builder {
                    map,
                    path: PathBuilder::new(),
                    bad: false,
                };
                if !walk(o, id, &mut self.memory, &mut builder).map_err(vector_error)?
                    || builder.bad
                {
                    return Ok(());
                }
                if let Some(path) = builder.path.finish() {
                    cover(canvas, &path, FillRule::Winding)?;
                }
            }
        }
        Ok(())
    }
}

/// A vector text's error as a mark's.
fn vector_error(e: VectorError) -> MarkError {
    match e {
        VectorError::Memory => MEMORY,
        VectorError::TooLarge(what) | VectorError::Bug(what) => MarkError::Bug(what),
    }
}

/// The box `[x0, y0, x1, y1]` (font units) under `map` (no shear: b and c are 0).
fn map_box(map: Map, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    let [a, _, _, d, e, f] = map;
    let (u0, u1, v0, v1) = (a * x0 + e, a * x1 + e, d * y0 + f, d * y1 + f);
    [u0.min(u1), v0.min(v1), u0.max(u1), v0.max(v1)]
}

/// Fills `path` (canvas pixels) black over `canvas` at its anti-aliased coverage, by r(); its box
/// on the canvas in bands of at most [`MASK_BYTES`], each reserved first.
fn cover(canvas: &mut Canvas, path: &Path, rule: FillRule) -> Result<(), MarkError> {
    let b = path.bounds();
    let (w, h) = (canvas.width as f64, canvas.height as f64);
    let l = f64::from(b.left()).floor().max(0.0);
    let t = f64::from(b.top()).floor().max(0.0);
    let r = f64::from(b.right()).ceil().min(w);
    let bo = f64::from(b.bottom()).ceil().min(h);
    if !(l < r && t < bo) {
        return Ok(());
    }
    // Within the canvas, so within 2^32 and exact.
    let (l, t, r, bo) = (l as u32, t as u32, r as u32, bo as u32);
    let width = r - l;
    let band = u32::try_from((MASK_BYTES / u64::from(width)).max(1)).unwrap_or(u32::MAX);
    let mut top = t;
    while top < bo {
        let rows = band.min(bo - top);
        let size = IntSize::from_wh(width, rows).ok_or(MarkError::Bug("a band of no size"))?;
        let bytes = usize::try_from(u64::from(width) * u64::from(rows))
            .map_err(|_| MarkError::Bug("a band past the caps"))?;
        let mut data = Vec::new();
        data.try_reserve_exact(bytes).map_err(|_| MEMORY)?;
        data.resize(bytes, 0);
        let mut mask = Mask::from_vec(data, size).ok_or(MarkError::Bug("a band's mask"))?;
        let shift = Transform::from_translate(-(l as f32), -(top as f32));
        mask.fill_path(path, rule, true, shift);
        for (i, row) in mask.data().chunks_exact(width as usize).enumerate() {
            let y = i64::from(top) + i as i64;
            for (j, &a) in row.iter().enumerate() {
                if a == 0 {
                    continue;
                }
                if let Some(px) = canvas.pixel(i64::from(l) + j as i64, y) {
                    blend(px, 0, u32::from(a));
                }
            }
        }
        top += rows;
    }
    Ok(())
}

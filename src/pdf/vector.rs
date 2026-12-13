//! A vector page into the PDF (spec 0001 §3d, §6, §8): the drawing list of [`crate::draw`] under the
//! page's matrix, which krilla writes with each path (`q <matrix> cm … Q` around each shape; clip
//! paths it writes already transformed, with no `cm`), each drawing under its clip rectangle and
//! pieces, popped after it.
//!
//! Everything krilla gets is built and checked before the page starts, but the marks, which are
//! read, charged and built in the open page once the drawing is written (by code that neither
//! returns early nor pushes, `marks::prepare`): from `start_page` to the
//! page's `finish` nothing returns, and between a push and its pop nothing returns early, unwraps,
//! indexes or panics (spec 0001 §3d; krilla panics at a page or a push left open).

use krilla::blend::BlendMode;
use krilla::color::rgb;
use krilla::geom::{Path as KrillaPath, PathBuilder, Size, Transform};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Pattern, Stroke, StrokeDash};
use krilla::surface::Surface;

use super::budget::{Content, Object};
use super::document::{WriteError, Writer, page_size};
use super::marks::{self, Grid, MarkFact};
use super::picture::{LeftOut, Made, Missed, cell_image, image_of, place_ok, transform};
use super::text::{self, Placed};
use crate::draw::{self, Cap, How, Join, Paint, Path, Rgb, Rule, Segment, Tile};
use crate::font::Faces;
use crate::limits::{MAX_CLIP_PIECES, MAX_PATTERN_CELL_SIDE};
use crate::marks::Mark;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests;

/// A vector page's marks once drawn: one fact a mark, and the marks as read. `None` for a page
/// without marks.
type Marked<M> = Option<(Vec<MarkFact>, M)>;

/// Spec 0001 §3d: every number krilla gets is finite and at most this in size.
const MAX_NUMBER: f32 = 1_000_000.0;

/// A page whose list breaks what [`draw_page`](crate::draw::draw_page) holds to: a caller's bug
/// (the page's fields are public), never an input's.
pub(super) const BROKEN_LIST: WriteError = WriteError::Bug("a vector page's list out of range");

/// One shape as krilla draws it: the path, and its fill or its stroke, or a pattern brush's fill
/// made at its turn (it needs the page's surface).
struct Painted {
    path: KrillaPath,
    fill: Option<Fill>,
    stroke: Option<Stroke>,
    pattern: Option<Tiled>,
}

/// A fill with a pattern brush, as the list has it: the tile, the rule, and the shape's box for the
/// report when it is left out.
struct Tiled {
    tile: Box<Tile>,
    rule: FillRule,
    area: [i64; 4],
}

/// A clip piece of the list as the writer holds it: built only when a clip names it.
enum Built {
    /// No clip names it: never built, nor its numbers checked (nothing of it is written).
    Unnamed,
    /// krilla's path and rule, or `None` for a piece krilla does not take.
    Built(Option<(KrillaPath, FillRule)>),
}

/// One drawing as krilla draws it: the clips to push, oldest first (the rectangle, then the pieces),
/// its shapes, then its texts, then its picture.
struct Prepared<'a> {
    clips: Vec<(&'a KrillaPath, FillRule)>,
    /// The record's own clip, pushed after `clips`: the SRCINVERT trio's polygon.
    own_clip: Option<(KrillaPath, FillRule)>,
    shapes: Vec<Painted>,
    texts: Vec<Placed>,
    /// The record, for a picture left out.
    record: u32,
    /// The picture painted after the shapes and texts, made at its turn.
    picture: Option<Box<draw::Picture>>,
}

impl Writer {
    /// Adds the next page, a vector page drawn by [`draw_page`](crate::draw::draw_page): its
    /// drawings, in order, each under its clip. The page and its content by the list's estimate
    /// (`numbers`, `glyphs`, `runs`) are charged first; then every path, fill, stroke and text run
    /// is built (spec 0001 §3d), and the fonts and distinct glyphs of the runs charged; then the page
    /// is written: each drawing's shapes, then its texts, then its picture. `page.facts` are not
    /// looked at: take them for the report first.
    ///
    /// `emf` is the page's inflated EMF, which its pictures' bits are read from; each picture is
    /// made at its turn and dropped. A record 123 strip that does not decode, and a picture or a
    /// pattern brush's fill past the file's pixels (§8), is left out and handed back ([`LeftOut`]):
    /// the caller adds it to `unsupported` with its box (spec 0001 §3a).
    ///
    /// A drawing whose clip rectangle is empty, or whose clip piece krilla does not take (a path of
    /// fewer than two points: a piece of no area with two or more is taken, and clips everything
    /// away in the PDF), draws nothing and is left out; a shape krilla does not take (which `draw_page`
    /// never lists) is left out *(Claude's call: both clip everything away, so leaving the drawing
    /// out is what the page shows)*.
    ///
    /// # Errors
    ///
    /// [`WriteError::OverCap`] at a cap of §8; [`WriteError::Bug`] for a page without a size, or a
    /// list `draw_page` does not make (an index out of range, more than 25 pieces, a number not
    /// finite or over 1 000 000, a `cm` of determinant 0, a stroke width not over 0, a dash array of
    /// no length). The writer
    /// is gone.
    pub fn add_vector_page(
        self,
        page: draw::Page,
        emf: &[u8],
    ) -> Result<(Writer, Vec<LeftOut>), WriteError> {
        self.vector_page(page, emf, None::<(Grid, &mut Faces, fn() -> Vec<Mark>)>)
            .map(|(writer, left_out, _)| (writer, left_out))
    }

    /// As [`Writer::add_vector_page`], with the page's marks drawn over its drawing (MDI-FORMAT
    /// §3.6: over the turned page), in order, in the page's pixels of `grid` (`Grid::of` the
    /// container's page: `draw::Page` has no dpi). One [`MarkFact`] a mark of what `read` gives;
    /// the marks are handed back after them.
    ///
    /// The page's marks are read (`read` is called), charged, built and drawn after its pictures,
    /// in the open page once the walk is done and `emf`, the list and the pictures are freed (spec
    /// 0001 §8, the vector page's memory row); `read` is not called when a picture stopped the PDF.
    /// `read` runs while the page is open, so it must not panic (§3d): a mark it cannot read is
    /// its own fault, not a panic.
    /// The marks' content goes on from what the drawing's estimate left of the page's 64 MiB
    /// *(Claude's call)*; a mark past a cap of §8 is left out (`work`), never a refusal. `faces` is
    /// the file's, the one `page` was drawn with ([`draw::draw_page_with`]): a text note's Tahoma
    /// is the face a vector text asking Tahoma gets (spec 0001 §3c).
    ///
    /// # Errors
    ///
    /// As [`Writer::add_vector_page`]; [`WriteError::Bug`] for a grid the container does not make,
    /// before anything is charged.
    pub fn add_marked_vector_page<M: AsRef<[Mark]>>(
        self,
        page: draw::Page,
        emf: Vec<u8>,
        grid: Grid,
        faces: &mut Faces,
        read: impl FnOnce() -> M,
    ) -> Result<(Writer, Vec<LeftOut>, Vec<MarkFact>, M), WriteError> {
        if !grid.ok() {
            return Err(WriteError::Bug("a page's pixels or dpi out of range"));
        }
        let (writer, left_out, marks) = self.vector_page(page, emf, Some((grid, faces, read)))?;
        match marks {
            Some((facts, marks)) => Ok((writer, left_out, facts, marks)),
            // `vector_page` reads the marks of every page it writes.
            None => Err(WriteError::Bug("a vector page's marks not read")),
        }
    }

    /// The vector page, with its marks when `marks` is given: `emf` is dropped once the walk is
    /// done, before the marks are read.
    fn vector_page<E: AsRef<[u8]>, M: AsRef<[Mark]>>(
        mut self,
        page: draw::Page,
        emf: E,
        marks: Option<(Grid, &mut Faces, impl FnOnce() -> M)>,
    ) -> Result<(Writer, Vec<LeftOut>, Marked<M>), WriteError> {
        let number = self.pages + 1;
        let size = page_size(page.width_pt, page.height_pt)?;
        self.marks.start_page();
        let over = |over| WriteError::OverCap {
            page: Some(number),
            over,
        };
        let content = Content {
            numbers: page.numbers,
            glyphs: page.glyphs,
            runs: page.runs,
        };
        self.budget.charge_objects(Object::Page, 1).map_err(over)?;
        self.budget.charge_content(content).map_err(over)?;

        let matrix = page.matrix;
        // A singular `cm` is never written (spec 0001 §3d): the builder gives such a page none.
        let [a, b, c, d, ..] = matrix.map(f64::from);
        if !matrix.iter().all(|&v| checked(v)) || a * d - b * c == 0.0 {
            return Err(BROKEN_LIST);
        }
        let [a, b, c, d, e, f] = matrix;
        let cm = Transform::from_row(a, b, c, d, e, f);

        // The rectangles of the clips, each built once; `None` for an empty one. The clips' pieces
        // are checked against the list and marked here, so a drawing's clip is whole or the page is
        // a bug.
        let mut named = vec![false; page.pieces.len()];
        let mut rects = Vec::with_capacity(page.clips.len());
        for clip in &page.clips {
            if clip.pieces.len() > MAX_CLIP_PIECES {
                return Err(BROKEN_LIST);
            }
            for &i in &clip.pieces {
                *named.get_mut(i).ok_or(BROKEN_LIST)? = true;
            }
            rects.push(match clip.rect {
                Some(r) => rect_path(r)?.map(Some),
                None => Some(None),
            });
        }
        // The pieces a clip names, each built as it is taken out of the list (whose copy goes
        // then), so the list is not held twice (spec 0001 §8's memory row); a piece no clip names
        // is dropped unbuilt (review-draw-clip-writer F4: states RESTOREDC or a mode 5 undid leave
        // theirs in the list).
        let mut pieces = Vec::with_capacity(named.len());
        for (piece, named) in page.pieces.into_iter().zip(named) {
            pieces.push(if named {
                Built::Built(krilla_path(&piece.path)?.map(|p| (p, fill_rule(piece.rule))))
            } else {
                Built::Unnamed
            });
        }

        let mut prepared = Vec::with_capacity(page.drawings.len());
        for drawing in page.drawings {
            let (Some(clip), Some(rect)) = (page.clips.get(drawing.clip), rects.get(drawing.clip))
            else {
                return Err(BROKEN_LIST);
            };
            let Some(rect) = rect else {
                continue; // An empty rectangle: nothing shows.
            };
            let mut clips = Vec::with_capacity(clip.pieces.len() + 1);
            if let Some(rect) = rect {
                clips.push((rect, FillRule::NonZero));
            }
            let mut whole = true;
            for i in &clip.pieces {
                match pieces.get(*i) {
                    Some(Built::Built(Some((path, rule)))) => clips.push((path, *rule)),
                    Some(Built::Built(None)) => whole = false,
                    Some(Built::Unnamed) | None => return Err(BROKEN_LIST),
                }
            }
            if !whole {
                continue; // A piece krilla does not take (too few points): nothing shows.
            }
            let mut shapes = Vec::with_capacity(drawing.shapes.len());
            for shape in drawing.shapes {
                let Some(path) = krilla_path(&shape.path)? else {
                    continue;
                };
                let (fill, stroke) = match shape.paint {
                    Paint::Fill(color, rule) => (
                        Some(Fill {
                            paint: rgb_of(color).into(),
                            opacity: NormalizedF32::ONE,
                            rule: fill_rule(rule),
                        }),
                        None,
                    ),
                    Paint::Stroke(s) => (None, Some(stroke_of(s)?)),
                    Paint::Pattern(tile, rule) => {
                        let area = shape.path.bounds().ok_or(BROKEN_LIST)?;
                        if !tile_ok(&tile) {
                            return Err(BROKEN_LIST);
                        }
                        shapes.push(Painted {
                            path,
                            fill: None,
                            stroke: None,
                            pattern: Some(Tiled {
                                tile,
                                rule: fill_rule(rule),
                                area,
                            }),
                        });
                        continue;
                    }
                };
                shapes.push(Painted {
                    path,
                    fill,
                    stroke,
                    pattern: None,
                });
            }
            let mut texts = Vec::with_capacity(drawing.texts.len());
            for text in &drawing.texts {
                texts.push(text::place(text, &page.fonts, &matrix)?);
            }
            let mut own_clip = None;
            if let Some(p) = &drawing.picture {
                if !place_ok(p.place, checked) {
                    return Err(BROKEN_LIST);
                }
                // The trio's polygon: the drawing's own clip, after the pieces (spec 0001 §3d,
                // "Clips"). The builder checked that krilla takes it.
                if let How::Invert { polygon, rule } = &p.how {
                    let path = krilla_path(polygon)?.ok_or(BROKEN_LIST)?;
                    own_clip = Some((path, fill_rule(*rule)));
                }
            }
            prepared.push(Prepared {
                clips,
                own_clip,
                shapes,
                texts,
                record: drawing.record,
                picture: drawing.picture,
            });
        }
        // The texts' fonts and distinct glyphs, each charged once in the document.
        self.charge_runs(
            prepared
                .iter()
                .flat_map(|d| d.texts.iter().map(Placed::run)),
        )
        .map_err(over)?;

        // A picture is drawn in the unit square under its own matrix.
        let unit = Size::from_wh(1.0, 1.0).ok_or(BROKEN_LIST)?;
        let mut left_out = Vec::new();
        let mut stopped = None;

        // From here to the page's `finish` nothing may return, and every push is popped. A
        // picture is made at its turn, before its drawing's clips are pushed; what stops the PDF
        // is kept and returned after the page's `finish`.
        let mut out = self.document.start_page_with(PageSettings::new(size));
        let mut surface = out.surface();
        surface.push_transform(&cm);
        for drawing in &prepared {
            // What of the record is left out: one `LeftOut` a record, its box the union of the
            // picture's and the shapes' (spec 0001 §5, one outcome a record).
            let mut missed: Option<[i64; 4]> = None;
            let image = match (&drawing.picture, &stopped) {
                (Some(p), None) => {
                    match image_of(
                        p,
                        emf.as_ref(),
                        &mut self.budget,
                        &mut self.multiply,
                        number,
                    ) {
                        Ok(image) => Some((image, transform(p.place))),
                        Err(Missed::LeftOut) => {
                            missed = Some(union(missed, p.area));
                            None
                        }
                        Err(Missed::Stop(error)) => {
                            stopped = Some(error);
                            None
                        }
                    }
                }
                _ => None,
            };
            // Each shape's fill: a pattern's made now, before the clips are pushed; `None` for a
            // shape left out.
            let mut fills = Vec::with_capacity(drawing.shapes.len());
            for shape in &drawing.shapes {
                fills.push(match (&shape.pattern, &stopped) {
                    (None, _) => Some(shape.fill.clone()),
                    (Some(_), Some(_)) => None,
                    (Some(t), None) => {
                        match cell_image(&t.tile, emf.as_ref(), &mut self.budget, number) {
                            Ok(image) => Some(Some(pattern_fill(&mut surface, image, t, unit))),
                            Err(Missed::LeftOut) => {
                                missed = Some(union(missed, t.area));
                                None
                            }
                            Err(Missed::Stop(error)) => {
                                stopped = Some(error);
                                None
                            }
                        }
                    }
                });
            }
            if let Some(area) = missed {
                left_out.push(LeftOut {
                    record: drawing.record,
                    area,
                });
            }
            for (path, rule) in &drawing.clips {
                surface.push_clip_path(path, rule);
            }
            if let Some((path, rule)) = &drawing.own_clip {
                surface.push_clip_path(path, rule);
            }
            for (shape, fill) in drawing.shapes.iter().zip(fills) {
                let Some(fill) = fill else {
                    continue;
                };
                surface.set_fill(fill);
                surface.set_stroke(shape.stroke.clone());
                surface.draw_path(&shape.path);
            }
            for text in &drawing.texts {
                text.draw(&mut surface);
            }
            if let Some((made, place)) = image {
                surface.push_transform(&place);
                match made {
                    Made::Image(image) => surface.draw_image(image, unit),
                    Made::Stencil(stencil, paint) => {
                        surface.set_fill(Some(Fill {
                            paint: rgb_of(paint).into(),
                            opacity: NormalizedF32::ONE,
                            rule: FillRule::NonZero,
                        }));
                        surface.draw_stencil(stencil, unit);
                    }
                    Made::Multiply(image) => {
                        surface.push_blend_mode(BlendMode::Multiply);
                        surface.draw_image(image, unit);
                        surface.pop();
                    }
                }
                surface.pop();
            }
            if drawing.own_clip.is_some() {
                surface.pop();
            }
            for _ in &drawing.clips {
                surface.pop();
            }
        }
        surface.pop();
        // The drawing is written: its list, built paths and EMF go before the marks are read (spec
        // 0001 §8, the vector page's memory row). Only plain drops here: the page is open.
        drop(prepared);
        drop(pieces);
        drop(rects);
        drop((page.clips, page.fonts, page.facts));
        drop(emf);
        // The marks, read now, charged after the pictures, in points with the page's `cm` popped;
        // not when a picture stopped the PDF. `prepare` pushes nothing; its bug (§7) is returned
        // once the page is finished.
        let mut bug = None;
        let marked = match (marks, &stopped) {
            (Some((grid, faces, read)), None) => {
                let marks = read();
                let prepared = marks::prepare(
                    marks.as_ref(),
                    grid,
                    content.bytes(),
                    marks::Writing {
                        budget: &mut self.budget,
                        totals: &mut self.marks,
                        multiply: &mut self.multiply,
                        fonts: &mut self.fonts,
                        faces,
                    },
                );
                match prepared {
                    Ok((ready, facts)) => {
                        marks::draw(&mut surface, &ready);
                        Some((facts, marks))
                    }
                    Err(what) => {
                        bug = Some(WriteError::Bug(what));
                        None
                    }
                }
            }
            _ => None,
        };
        surface.finish();
        out.finish();
        if let Some(error) = stopped.or(bug) {
            return Err(error);
        }

        self.pages = number;
        Ok((self, left_out, marked))
    }
}

/// Whether krilla may be given `v` (spec 0001 §3d, "Numbers"). `draw_page` writes no value under
/// 1e-6 but 0: its points are rounded to 1/1000.
pub(super) fn checked(v: f32) -> bool {
    v.is_finite() && v.abs() <= MAX_NUMBER
}

/// krilla's path of a list's path: `Ok(None)` when krilla does not take it (fewer than two
/// points; a path of two or more points and no area is taken).
///
/// # Errors
///
/// [`BROKEN_LIST`] for a number out of range.
fn krilla_path(path: &Path) -> Result<Option<KrillaPath>, WriteError> {
    let mut b = PathBuilder::new();
    let ok = |p: &draw::Pt| checked(p.x) && checked(p.y);
    for s in &path.0 {
        match s {
            Segment::MoveTo(p) if ok(p) => b.move_to(p.x, p.y),
            Segment::LineTo(p) if ok(p) => b.line_to(p.x, p.y),
            Segment::CubicTo(p1, p2, p) if ok(p1) && ok(p2) && ok(p) => {
                b.cubic_to(p1.x, p1.y, p2.x, p2.y, p.x, p.y);
            }
            Segment::Close => b.close(),
            _ => return Err(BROKEN_LIST),
        }
    }
    Ok(b.finish())
}

/// The path of a clip rectangle, right and bottom out: `Ok(None)` when it is empty.
///
/// # Errors
///
/// [`BROKEN_LIST`] for a side out of range.
fn rect_path(r: [i64; 4]) -> Result<Option<KrillaPath>, WriteError> {
    let limit = MAX_NUMBER as i64;
    if r.iter().any(|v| v.abs() > limit) {
        return Err(BROKEN_LIST);
    }
    let [l, t, rt, bo] = r;
    if l >= rt || t >= bo {
        return Ok(None);
    }
    // Every side is at most 1e6: exact in f32.
    let [l, t, rt, bo] = [l as f32, t as f32, rt as f32, bo as f32];
    let mut b = PathBuilder::new();
    b.move_to(l, t);
    b.line_to(rt, t);
    b.line_to(rt, bo);
    b.line_to(l, bo);
    b.close();
    Ok(b.finish())
}

/// Whether a tile is one `draw_page` makes: a cell of 1 ..= 1024 pixels a side, its origin inside
/// the cell (spec 0001 §3a: the brush origin modulo the cell).
fn tile_ok(tile: &Tile) -> bool {
    let side = 1..=MAX_PATTERN_CELL_SIDE;
    let (w, h) = (tile.cell.width, tile.cell.height);
    let inside = |v: f32, side: u32| checked(v) && v >= 0.0 && v < side as f32;
    side.contains(&w) && side.contains(&h) && inside(tile.origin.x, w) && inside(tile.origin.y, h)
}

/// The fill of a pattern brush (spec 0001 §3a, CREATEMONOBRUSH): a tiling pattern in device pixels
/// whose stream is the cell's `image` drawn in w x h, its top left corner at the tile's origin.
/// Nothing here returns early: it is called while the page is open.
fn pattern_fill(surface: &mut Surface<'_>, image: Image, tiled: &Tiled, unit: Size) -> Fill {
    // At most 1024 a side (`tile_ok`): exact in f32.
    let (w, h) = (tiled.tile.cell.width as f32, tiled.tile.cell.height as f32);
    let mut builder = surface.stream_builder();
    let mut cell = builder.surface();
    cell.push_transform(&Transform::from_scale(w, h));
    cell.draw_image(image, unit);
    cell.pop();
    cell.finish();
    let stream = builder.finish();
    let origin = tiled.tile.origin;
    Fill {
        paint: Pattern {
            stream,
            transform: Transform::from_translate(origin.x, origin.y),
            width: w,
            height: h,
        }
        .into(),
        opacity: NormalizedF32::ONE,
        rule: tiled.rule,
    }
}

fn fill_rule(rule: Rule) -> FillRule {
    match rule {
        Rule::EvenOdd => FillRule::EvenOdd,
        Rule::NonZero => FillRule::NonZero,
    }
}

pub(super) fn rgb_of(c: Rgb) -> rgb::Color {
    rgb::Color::new(c.r, c.g, c.b)
}

/// krilla's stroke of a list's stroke. The dash's phase is 0: PDF starts the array afresh at each
/// figure, as GDI does (MDI-FORMAT §3.2), and carries it round corners.
///
/// # Errors
///
/// [`BROKEN_LIST`] for a width not over 0, a number out of range, a negative dash entry or a dash
/// array that sums to 0 (PDF forbids it).
fn stroke_of(s: draw::Stroke) -> Result<Stroke, WriteError> {
    if !checked(s.width) || s.width <= 0.0 || !checked(s.miter_limit) || s.miter_limit < 1.0 {
        return Err(BROKEN_LIST);
    }
    let dash = match s.dash {
        None => None,
        Some(array) => {
            if !array.iter().all(|&v| checked(v) && v >= 0.0) || array.iter().sum::<f32>() <= 0.0 {
                return Err(BROKEN_LIST);
            }
            Some(StrokeDash { array, offset: 0.0 })
        }
    };
    Ok(Stroke {
        paint: rgb_of(s.color).into(),
        width: s.width,
        miter_limit: s.miter_limit,
        line_cap: match s.cap {
            Cap::Butt => LineCap::Butt,
            Cap::Round => LineCap::Round,
            Cap::Square => LineCap::Square,
        },
        line_join: match s.join {
            Join::Miter => LineJoin::Miter,
            Join::Round => LineJoin::Round,
            Join::Bevel => LineJoin::Bevel,
        },
        opacity: NormalizedF32::ONE,
        dash,
    })
}

/// The box of both: `area` when there is no box yet.
fn union(so_far: Option<[i64; 4]>, area: [i64; 4]) -> [i64; 4] {
    match so_far {
        Some(a) => [
            a[0].min(area[0]),
            a[1].min(area[1]),
            a[2].max(area[2]),
            a[3].max(area[3]),
        ],
        None => area,
    }
}

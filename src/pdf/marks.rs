//! The marks of a page into the PDF (spec 0001 §3b "Marks", §3d, §8; MDI-FORMAT §13.4 to 13.6), over
//! the page's picture or drawing, in document order, as paths: never into the picture.
//!
//! - A highlighter stroke: its hulls (§13.4) as one filled path, nonzero, in blend mode Multiply. A
//!   colour with a channel other than 0 or 255 is not drawn (`colour`).
//! - A pen stroke: a stroked line through its points moved by half a pixel, round caps and joins,
//!   width §13.5's d, opaque.
//! - A text note: its fill (§13.6), a box at the note's opacity; 0 draws nothing; an opacity
//!   other than 0, 128 and 255 is drawn and `unkeyed` (`text-fill`). Then its text (spec 0001 §3c),
//!   black and opaque whatever the fill's opacity, as real text, in Tahoma or its replacement,
//!   wrapped in `HostedBoundingRect` and under the node's transform ([`note_draw`]).
//! - A picture: its JPEG decoded and given to krilla as an image over its box, opaque ([`picture`]).
//!
//! Marks are in page pixels (tags 256, 257 at 282, 283): x × 72 / dpi_x, y × 72 / dpi_y points, so no
//! transform is pushed. Everything is charged and built before krilla gets any of it ([`prepare`]:
//! no early return, no push, no panic, so on a vector page it runs in the open page, after the
//! drawing); [`draw`] only hands krilla what was built, in the open page, and returns nothing.
//!
//! Charges, per mark and before its work (spec 0001 §8, "The charge rule"): its drawn pixels (each
//! segment's box cut to the page; a pen's also its two discs' boxes; a note's its box), against the
//! file's 20 000 000 000 and then 16 × the page's pixels (one total each, which a `BLCT` page's
//! shapes add to first: [`Drawn`]); then its content by the estimate, against
//! the page's 64 MiB, which the page's picture or drawing uses first, and the PDF's bytes; then a blend or opacity state, once a PDF. Past any of them
//! the mark and the rest of the page are left out (`work`), never a refusal; past the file's pixels,
//! every later mark of the file too. All are checked first and added only when the mark is built
//! (§8, "Cost of an object": to all sums or to none): a mark not drawn keeps no charge.

mod geom;
mod note_draw;
mod note_text;
mod picture;

pub use note_text::NoteFact;

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

use krilla::blend::BlendMode;
use krilla::color::rgb;
use krilla::geom::{Path as KrillaPath, PathBuilder};
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Stroke};
use krilla::surface::Surface;

use self::geom::{PxBox, cut, hull, pen_box, pixels, tip, union};
use self::note_draw::{MEMORY, Text};
use self::note_text::CharCharge;
use super::budget::{Budget, Content, Object};
use super::fonts::{FontPlan, Fonts};
use crate::container::Page;
use crate::draw::NoteFace;
use crate::font::Faces;
use crate::limits;
use crate::marks::area::{self, highlighter_colour_drawn, pen_moved, segments};
use crate::marks::layout::{self, SIDE};
use crate::marks::rtf::{self, NoteText};
use crate::marks::{Fault, Mark, Note, Rect, Stroke as Ink, Tool};
use crate::raster::Drawn;

/// HIMETRIC to points: 72 / 2540.
const POINTS_PER_HIMETRIC: f64 = 72.0 / 2540.0;
/// A disc as four cubics: the control points' distance from the end points, over the radius.
const KAPPA: f64 = 0.552_284_749_830_793_4;
/// Numbers of a mark besides its vertices: its colour (3) and a width or an opacity.
const MARK_NUMBERS: u64 = 4;
/// Numbers a highlighter's hull is charged, from above: 8 vertices of 2.
const HULL_NUMBERS: u64 = 16;
/// Numbers a pen's segment is charged: its end point, and a move to its start when it opens a run.
const SEGMENT_NUMBERS: u64 = 4;
/// Numbers of a note's box, or of a pen's disc, from above: 13 points of 2.
const SHAPE_NUMBERS: u64 = 26;

/// The page the marks are on: its pixels (tags 256, 257) and its dpi (tags 282, 283).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Pixels across.
    pub width: u32,
    /// Pixels down.
    pub height: u32,
    /// Dots per inch across.
    pub dpi_x: f64,
    /// Dots per inch down.
    pub dpi_y: f64,
}

impl Grid {
    /// The grid of a page as the container read it.
    #[must_use]
    pub fn of(page: &Page<'_>) -> Grid {
        Grid {
            width: page.width,
            height: page.height,
            dpi_x: page.dpi_x,
            dpi_y: page.dpi_y,
        }
    }

    /// Whether it is one the container makes: a side of at least a pixel, the dpi of §8.
    pub(super) fn ok(&self) -> bool {
        let dpi = limits::MIN_DPI as f64..=limits::MAX_DPI as f64;
        self.width > 0 && self.height > 0 && dpi.contains(&self.dpi_x) && dpi.contains(&self.dpi_y)
    }
}

/// A kind of "drawn by a rule no key has checked" of a mark (spec 0001 §3b, §5 `marks.unkeyed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkUnkeyed {
    /// A note's fill of an opacity other than 0, 128 and 255: `text-fill`.
    TextFill,
    /// A picture whose Exif orientation is not 1, or whose Exif is damaged: drawn as stored.
    PictureOrientation,
    /// A picture of not 3 components (grey, CMYK, YCCK).
    PictureComponents,
    /// A picture with a component sampled less than another (the decoder's upsampling).
    PictureSubsampled,
    /// A picture whose colour transform no key has checked (an RGB-transform JPEG).
    PictureColour,
    /// A picture with fewer pixels than its box in either direction: enlarged by the viewer.
    PictureEnlarged,
}

impl MarkUnkeyed {
    /// The kind's name in the report.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            MarkUnkeyed::TextFill => "text-fill",
            MarkUnkeyed::PictureOrientation => "picture-orientation",
            MarkUnkeyed::PictureComponents => "picture-components",
            MarkUnkeyed::PictureSubsampled => "picture-subsampled",
            MarkUnkeyed::PictureColour => "picture-colour",
            MarkUnkeyed::PictureEnlarged => "picture-enlarged",
        }
    }
}

/// What became of one mark of the list (spec 0001 §5, `marks`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Drawn: a stroke, a note's fill; by a rule no key has checked when [`MarkFact::unkeyed`] says
    /// so.
    Drawn,
    /// Nothing of it shows: a mark none of whose ink is on the page, a note's fill of opacity 0 under
    /// a text of no character, a note whose text a scale of 0 hides. Not a fault, and not counted
    /// as drawn.
    Nothing,
    /// Not drawn (`unsupported`): `colour` (a highlighter's colour not of 0 and 255), `coordinates`
    /// (a number krilla may not get, spec 0001 §3d) or `work` (a cap of §8).
    LeftOut {
        /// The report's name.
        fault: Fault,
        /// The rule met, in words (never text of the file).
        detail: &'static str,
    },
    /// A node the reader could not read ([`Mark::Unsupported`]): its fault stands.
    Unread,
}

/// One mark's fact for the report: what became of it, and its ink's box in page pixels
/// (`[left, top, right, bottom]`, right and bottom out, not cut to the page), `None` when it cannot
/// be known. For a note the box is the fill's and the outcome its text's (spec 0001 §5): `Drawn`,
/// `LeftOut` with why (the fill's own when it is left out), or `Nothing` when a scale of 0 hides it;
/// the fill's for a text of no character. Its painted fill's rule is [`MarkFact::unkeyed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkFact {
    /// What became of it.
    pub outcome: Outcome,
    /// Its box.
    pub area: Option<[i64; 4]>,
    /// A text note's text (spec 0001 §5, `notes`); `None` for every other mark.
    pub note: Option<Box<NoteFact>>,
    /// Ink of it in the PDF drawn by a rule no key has checked (§5 `marks.unkeyed`, its box
    /// [`MarkFact::area`]), whatever the outcome: a note's fill painted at an opacity other than
    /// 128 and 255 is `text-fill` even when its text is left out.
    pub unkeyed: Option<MarkUnkeyed>,
}

/// What the writer keeps of the marks across a file's pages.
#[derive(Debug, Clone)]
pub(super) struct Totals {
    /// The drawn pixels of the page and the file (§8, "Work": one total each), which a `BLCT`
    /// page's shapes add to before its marks.
    pub(super) drawn: Drawn,
    /// The file's drawn pixels were passed by a mark: every later mark is `work`.
    over: bool,
    /// The fill opacities whose state is charged, each once a PDF.
    opacities: [bool; 256],
    /// The characters of notes' text drawn, the page's and the file's.
    notes: note_text::NoteChars,
    /// The file's pictures' decoded bytes (§8, "Every decode"), each added once its picture's checks pass,
    /// decoded or not (0001 §3c).
    pictures: u64,
}

impl Default for Totals {
    fn default() -> Totals {
        Totals {
            drawn: Drawn::default(),
            over: false,
            opacities: [false; 256],
            notes: note_text::NoteChars::default(),
            pictures: 0,
        }
    }
}

impl Totals {
    /// A new page: its drawn pixels and notes' characters start at 0, the file's go on.
    pub(super) fn start_page(&mut self) {
        self.drawn.page = 0;
        self.notes.start_page();
    }
}

/// One mark as krilla draws it, all its numbers checked.
pub(super) enum Ready {
    /// A filled path: a highlighter's hulls (in blend mode Multiply), a note's box, a pen's disc.
    Fill {
        path: KrillaPath,
        fill: Fill,
        multiply: bool,
    },
    /// A pen's stroked line.
    Stroke { path: KrillaPath, stroke: Stroke },
    /// A text note whose text is drawn: its fill, if drawn, then its text.
    Note {
        fill: Option<(KrillaPath, Fill)>,
        text: Box<Text>,
    },
    /// A picture: its image, moved to its box's top left and drawn at the box's size in points.
    Picture {
        image: krilla::image::Image,
        at: krilla::geom::Transform,
        size: krilla::geom::Size,
    },
}

/// What the writer lends the marks of a page: its budget, its totals across pages, whether blend
/// mode Multiply's state is charged, its fonts and glyphs charged, and the file's faces.
pub(super) struct Writing<'a> {
    pub(super) budget: &'a mut Budget,
    pub(super) totals: &'a mut Totals,
    pub(super) multiply: &'a mut bool,
    pub(super) fonts: &'a mut Fonts,
    pub(super) faces: &'a mut Faces,
}

/// Why a mark was not drawn.
type Miss = (Fault, &'static str);

const COORDINATES: Miss = (
    Fault::Coordinates,
    "a number past 1 000 000 points (spec 0001 §3d)",
);
const COLOUR: Miss = (
    Fault::Colour,
    "a highlighter colour with a channel other than 0 or 255",
);
const PAGE_PIXELS: Miss = (Fault::Work, "the page's drawn pixels (16 x its pixels)");
const FILE_PIXELS: Miss = (Fault::Work, "the file's drawn pixels (20 000 000 000)");
const CONTENT: Miss = (Fault::Work, "the page content (64 MiB)");
const PDF: Miss = (Fault::Work, "a cap of the PDF (spec 0001 §8)");

/// The state a mark is drawn under, charged once a PDF (`Object::State`).
#[derive(Clone, Copy)]
enum State {
    /// None: opaque, normal blend.
    None,
    /// Blend mode Multiply (a highlighter).
    Multiply,
    /// A fill opacity (a note); 255 needs none.
    Opacity(u8),
}

/// A mark's charges, checked against every cap and not yet added ([`Sheet::check`]).
struct Charge {
    /// The page's drawn pixels with the mark's.
    page: u64,
    /// The file's drawn pixels with the mark's.
    file: u64,
    /// The page's marks' content with the mark's.
    content: u64,
    /// The budget with the mark's content and state.
    budget: Budget,
    /// The state charged with it, if not yet in the PDF.
    state: Option<State>,
}

/// The page being prepared: its sizes, its sums, and what was passed.
struct Sheet<'a> {
    grid: Grid,
    width: i64,
    height: i64,
    /// Points a pixel, across and down.
    scale: [f64; 2],
    /// 16 × the page's pixels.
    cap: u64,
    /// The page's content bytes by the estimate: its picture's or drawing's, then the marks'.
    content: u64,
    /// A cap passed: every later mark of the page is left out, with this.
    stop: Option<Miss>,
    budget: &'a mut Budget,
    totals: &'a mut Totals,
    multiply: &'a mut bool,
    fonts: &'a mut Fonts,
    faces: &'a mut Faces,
    /// The notes' face, chosen at the page's first note whose text is built (`Some(None)`: none).
    face: Option<Option<NoteFace>>,
    /// A bug of this program met while building a mark: [`prepare`] ends with it.
    bug: Option<&'static str>,
}

/// A note's text's charges, checked against every cap and not yet added ([`Sheet::check_content`],
/// [`Sheet::check_fonts`]).
struct TextCharge {
    /// The page's marks' content with the text's.
    content: u64,
    /// The budget with the text's content, fonts and glyphs.
    budget: Budget,
    /// The fonts and glyphs it adds to the writer's.
    plan: FontPlan,
}

/// A note's face not had: the bundled one failed to load (its tests rule it out).
const NO_FACE: Miss = (Fault::Work, "the note's font (Tahoma or its replacement)");

#[cfg(test)]
thread_local! {
    /// Makes every picture's build a bug, so a test reaches the run's end (0001 §7).
    static FORCED_PICTURE_BUG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test seam: while on, every picture built by [`prepare`] on this thread is a bug.
#[cfg(test)]
pub(super) fn force_picture_bug(on: bool) {
    FORCED_PICTURE_BUG.set(on);
}

/// Charges and builds the marks of a page, in order: one [`Ready`] a mark drawn with ink, one
/// [`MarkFact`] a mark of `marks`. `grid` is [`Grid::ok`]. `w.multiply` is the writer's: whether
/// blend mode Multiply's state is charged. The page's drawn pixels go on from `totals.drawn.page`:
/// what the page's `BLCT` shapes drew ([`Totals::start_page`] at the page's start). Their content
/// goes on from `content`, the page's picture's or drawing's by the estimate ([`Content::bytes`],
/// already in `budget`): the page has one 64 MiB *(Claude's call)*. A note's text is charged after
/// its fill: its characters (the page's and the file's), its content, then its fonts and glyphs on
/// the same trial budget, all added together once it is built.
///
/// No push and no panic: on a vector page this runs in the open page (§3d), whose caller finishes
/// it before it returns this function's `Err`.
///
/// # Errors
///
/// A bug of this program met while building a mark (a picture's stream, §7): the run ends.
pub(super) fn prepare(
    marks: &[Mark],
    grid: Grid,
    content: u64,
    w: Writing<'_>,
) -> Result<(Vec<Ready>, Vec<MarkFact>), &'static str> {
    let (width, height) = (i64::from(grid.width), i64::from(grid.height));
    let mut sheet = Sheet {
        grid,
        width,
        height,
        scale: [72.0 / grid.dpi_x, 72.0 / grid.dpi_y],
        cap: limits::MAX_DRAWN_PER_PAGE_PIXEL
            .saturating_mul(u64::from(grid.width))
            .saturating_mul(u64::from(grid.height)),
        content,
        stop: w.totals.over.then_some(FILE_PIXELS),
        budget: w.budget,
        totals: w.totals,
        multiply: w.multiply,
        fonts: w.fonts,
        faces: w.faces,
        face: None,
        bug: None,
    };
    // At most one a mark, its slots taken once (§8, the marks' memory row: never grown by doubling).
    let mut ready = Vec::with_capacity(marks.len());
    let mut facts = Vec::with_capacity(marks.len());
    for mark in marks {
        let (mut note, mut unkeyed) = (None, None);
        let (fact, made) = match mark {
            Mark::Unsupported(u) => {
                let area = u.bounds.and_then(|r| sheet.xml_box(r));
                (
                    Fact {
                        outcome: Outcome::Unread,
                        area,
                    },
                    None,
                )
            }
            Mark::Picture(p) => {
                let (fact, made, rule) = sheet.picture(p);
                unkeyed = rule;
                (fact, made)
            }
            Mark::Stroke(s) => match s.tool {
                Tool::Highlighter => sheet.highlighter(s),
                Tool::Pen => sheet.pen(s),
            },
            Mark::Note(n) => {
                let (fact, made, text, fill) = sheet.note(n);
                note = Some(Box::new(text));
                unkeyed = fill;
                (fact, made)
            }
        };
        if let Some(what) = sheet.bug {
            return Err(what);
        }
        facts.push(MarkFact {
            outcome: fact.outcome,
            area: fact.area,
            note,
            unkeyed,
        });
        if let Some(made) = made {
            ready.push(made);
        }
    }
    Ok((ready, facts))
}

/// Hands krilla the marks, in order. Called while the page is open: nothing here returns early, and
/// each push (a highlighter's blend mode, a note's transform) is popped at once.
pub(super) fn draw(surface: &mut Surface<'_>, ready: &[Ready]) {
    for mark in ready {
        match mark {
            Ready::Fill {
                path,
                fill,
                multiply,
            } => {
                surface.set_stroke(None);
                surface.set_fill(Some(fill.clone()));
                if *multiply {
                    surface.push_blend_mode(BlendMode::Multiply);
                    surface.draw_path(path);
                    surface.pop();
                } else {
                    surface.draw_path(path);
                }
            }
            Ready::Stroke { path, stroke } => {
                surface.set_fill(None);
                surface.set_stroke(Some(stroke.clone()));
                surface.draw_path(path);
            }
            Ready::Note { fill, text } => {
                if let Some((path, fill)) = fill {
                    surface.set_stroke(None);
                    surface.set_fill(Some(fill.clone()));
                    surface.draw_path(path);
                }
                text.draw(surface);
            }
            Ready::Picture { image, at, size } => {
                surface.push_transform(at);
                surface.draw_image(image.clone(), *size);
                surface.pop();
            }
        }
    }
    surface.set_fill(None);
    surface.set_stroke(None);
}

/// One mark's fact while it is prepared: its outcome and its box.
struct Fact {
    outcome: Outcome,
    area: Option<PxBox>,
}

impl Fact {
    fn left_out((fault, detail): Miss, area: Option<PxBox>) -> (Fact, Option<Ready>) {
        (
            Fact {
                outcome: Outcome::LeftOut { fault, detail },
                area,
            },
            None,
        )
    }

    fn nothing(area: Option<PxBox>) -> (Fact, Option<Ready>) {
        (
            Fact {
                outcome: Outcome::Nothing,
                area,
            },
            None,
        )
    }
}

/// krilla's colour of a COLORREF: red in the low byte.
fn colour(c: u32) -> rgb::Color {
    let [r, g, b, _] = c.to_le_bytes();
    rgb::Color::new(r, g, b)
}

impl Sheet<'_> {
    /// A number in points krilla may get (spec 0001 §3d), from page pixels along an axis.
    fn number(&self, v: f64, axis: usize) -> Option<f32> {
        let scale = self.scale.get(axis)?;
        points(v * scale)
    }

    /// A point of page pixels in points.
    fn point(&self, [x, y]: [f64; 2]) -> Option<(f32, f32)> {
        Some((self.number(x, 0)?, self.number(y, 1)?))
    }

    /// A box of the XML (1/1000 inch) in page pixels, as a note's or a picture's (§13.6, 13.7).
    fn xml_box(&self, r: Rect) -> Option<PxBox> {
        self.area().xml_box(r)
    }

    /// The page as the shared decision of which marks are drawn sees it ([`area`]).
    fn area(&self) -> area::Sheet {
        area::Sheet {
            width: self.width,
            height: self.height,
            dpi_x: self.grid.dpi_x,
            dpi_y: self.grid.dpi_y,
        }
    }

    /// Checks a mark's charges against every cap, in order, and charges nothing (§8, "Cost of an
    /// object": to all sums or to none): its drawn pixels, the file's total first, then the page's;
    /// its content by the estimate (`numbers` and one run), against the page's 64 MiB, then the PDF's
    /// bytes; then its state, if not yet charged. Past one: `Err`, and the rest of the page (past the
    /// file's pixels, of the file) is left out. [`Sheet::commit`] adds what was checked, once the
    /// mark is built.
    fn check(&mut self, pixels: u64, numbers: u64, state: State) -> Result<Charge, Miss> {
        let file = self.totals.drawn.file.saturating_add(pixels);
        if file > limits::MAX_FILE_DRAWN_PIXELS {
            self.totals.over = true;
            return Err(self.stopped(FILE_PIXELS));
        }
        let page = self.totals.drawn.page.saturating_add(pixels);
        if page > self.cap {
            return Err(self.stopped(PAGE_PIXELS));
        }
        let content = Content {
            numbers: numbers.saturating_add(MARK_NUMBERS),
            glyphs: 0,
            runs: 1,
        };
        let sum = self.content.saturating_add(content.bytes());
        if sum > limits::MAX_PAGE_CONTENT_BYTES {
            return Err(self.stopped(CONTENT));
        }
        // Budget is four sums: a trial copy, put back only by `commit`, before krilla gets anything.
        let mut budget = self.budget.clone();
        if budget.charge_content(content).is_err() {
            return Err(self.stopped(PDF));
        }
        let state = match state {
            State::Multiply if !*self.multiply => Some(State::Multiply),
            State::Opacity(o) if o != u8::MAX && !self.opacity_seen(o) => Some(State::Opacity(o)),
            State::Multiply | State::Opacity(_) | State::None => None,
        };
        if state.is_some() && budget.charge_objects(Object::State, 1).is_err() {
            return Err(self.stopped(PDF));
        }
        Ok(Charge {
            page,
            file,
            content: sum,
            budget,
            state,
        })
    }

    /// Adds a checked charge: the mark is built and drawn.
    fn commit(&mut self, charge: Charge) {
        self.totals.drawn = Drawn {
            page: charge.page,
            file: charge.file,
        };
        self.content = charge.content;
        *self.budget = charge.budget;
        match charge.state {
            Some(State::Multiply) => *self.multiply = true,
            Some(State::Opacity(o)) => {
                if let Some(seen) = self.totals.opacities.get_mut(usize::from(o)) {
                    *seen = true;
                }
            }
            Some(State::None) | None => {}
        }
    }

    /// Whether the state of a fill opacity is charged in this PDF.
    fn opacity_seen(&self, opacity: u8) -> bool {
        self.totals
            .opacities
            .get(usize::from(opacity))
            .copied()
            .unwrap_or(false)
    }

    /// Notes a cap passed: this mark and the rest of the page are `work`.
    fn stopped(&mut self, miss: Miss) -> Miss {
        self.stop = Some(miss);
        miss
    }

    /// A highlighter stroke (§13.4).
    fn highlighter(&mut self, s: &Ink) -> (Fact, Option<Ready>) {
        let (w, h) = self.area().tip_sides(s);
        let at = |p| tip(p, w, h);
        // The walk that is charged: each segment's box (its two tips'), cut to the page.
        let Some(area::Footprint { area, cost, kept }) = area::highlighter(s, &self.area()) else {
            return Fact::left_out(COORDINATES, None);
        };
        // No pixel on the page draws nothing, whatever the colour and whatever was passed before:
        // no fault over ink nobody sees.
        if kept == 0 {
            return Fact::nothing(area);
        }
        if let Some(miss) = self.stop {
            return Fact::left_out(miss, area);
        }
        if !highlighter_colour_drawn(s.colour) {
            return Fact::left_out(COLOUR, area);
        }
        let numbers = kept.saturating_mul(HULL_NUMBERS);
        let charge = match self.check(cost, numbers, State::Multiply) {
            Ok(charge) => charge,
            Err(miss) => return Fact::left_out(miss, area),
        };
        // Built under the checked charge, added only once built: a mark not drawn keeps none.
        let mut builder = PathBuilder::new();
        for (p, q) in segments(&s.points) {
            let (Some(a), Some(b)) = (at(p), at(q)) else {
                return Fact::left_out(COORDINATES, area);
            };
            if cut(union(Some(a), b), self.width, self.height).is_none() {
                continue;
            }
            let mut first = true;
            for [x, y] in hull(a, b) {
                let Some((x, y)) = self.point([x as f64, y as f64]) else {
                    return Fact::left_out(COORDINATES, area);
                };
                if first {
                    builder.move_to(x, y);
                    first = false;
                } else {
                    builder.line_to(x, y);
                }
            }
            builder.close();
        }
        let Some(path) = builder.finish() else {
            return Fact::left_out(COORDINATES, area);
        };
        let fill = Fill {
            paint: colour(s.colour).into(),
            opacity: NormalizedF32::ONE,
            rule: FillRule::NonZero,
        };
        self.commit(charge);
        (
            Fact {
                outcome: Outcome::Drawn,
                area,
            },
            Some(Ready::Fill {
                path,
                fill,
                multiply: true,
            }),
        )
    }

    /// A pen stroke (§13.5).
    fn pen(&mut self, s: &Ink) -> (Fact, Option<Ready>) {
        let d = f64::from(s.width);
        let (rx, ry) = self.area().pen_radii(s);
        let moved = pen_moved;
        // The walk that is charged: each segment's box and its two discs' boxes, cut to the page.
        let Some(area::Footprint { area, cost, kept }) = area::pen(s, &self.area()) else {
            return Fact::left_out(COORDINATES, None);
        };
        if kept == 0 {
            return Fact::nothing(area);
        }
        if let Some(miss) = self.stop {
            return Fact::left_out(miss, area);
        }
        let numbers = kept
            .saturating_mul(SEGMENT_NUMBERS)
            .saturating_add(SHAPE_NUMBERS);
        let charge = match self.check(cost, numbers, State::None) {
            Ok(charge) => charge,
            Err(miss) => return Fact::left_out(miss, area),
        };
        // Built under the checked charge, added only once built: a mark not drawn keeps none.
        let Some(width) = points(d * POINTS_PER_HIMETRIC) else {
            return Fact::left_out(COORDINATES, area);
        };
        // A run of kept segments is one subpath; a segment off the page ends it.
        let mut builder = PathBuilder::new();
        let mut open = false;
        let mut first: Option<(f32, f32)> = None;
        let mut one_point = true;
        for (p, q) in segments(&s.points) {
            let (p, q) = (moved(p), moved(q));
            let on = pen_box(p, q, rx, ry).and_then(|b| cut(b, self.width, self.height));
            if on.is_none() {
                open = false;
                continue;
            }
            let (Some(a), Some(b)) = (self.point(p), self.point(q)) else {
                return Fact::left_out(COORDINATES, area);
            };
            let start = *first.get_or_insert(a);
            one_point &= a == start && b == start;
            if !open {
                builder.move_to(a.0, a.1);
                open = true;
            }
            builder.line_to(b.0, b.1);
        }
        let paint = colour(s.colour);
        let made = match first {
            // krilla draws nothing for a path of no size (`content.rs`): a dot is a filled disc.
            Some(c) if one_point => disc(c, width / 2.0).map(|path| Ready::Fill {
                path,
                fill: Fill {
                    paint: paint.into(),
                    opacity: NormalizedF32::ONE,
                    rule: FillRule::NonZero,
                },
                multiply: false,
            }),
            _ => builder.finish().map(|path| Ready::Stroke {
                path,
                stroke: Stroke {
                    paint: paint.into(),
                    width,
                    miter_limit: 4.0,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    opacity: NormalizedF32::ONE,
                    dash: None,
                },
            }),
        };
        let Some(made) = made else {
            return Fact::left_out(COORDINATES, area);
        };
        self.commit(charge);
        (
            Fact {
                outcome: Outcome::Drawn,
                area,
            },
            Some(made),
        )
    }

    /// A text note (§13.6): its fill, then its text (spec 0001 §3c), in one [`Ready`]: a fill alone
    /// is [`Ready::Fill`], a text drawn [`Ready::Note`]. A fill left out leaves its text out too; a
    /// text not drawn leaves the fill drawn and charged. The outcome is the text's: `Drawn`, `LeftOut`
    /// with why, or `Nothing` for a text a scale of 0 hides; the fill's for a text of no character.
    /// Last, the fill's rule when it is painted by one no key has checked, whatever the text's
    /// outcome (§5 `marks.unkeyed`).
    fn note(&mut self, n: &Note) -> (Fact, Option<Ready>, NoteFact, Option<MarkUnkeyed>) {
        let (fact, fill) = self.fill(n);
        // Painted, the fill is in the PDF whatever becomes of the text.
        let unkeyed = fill.as_ref().and_then(|_| fill_rule(n.opacity));
        // One note's text held at a time: read here, dropped at the note's end.
        let read = rtf::read(&n.rtf);
        if let Outcome::LeftOut { fault, detail } = fact.outcome {
            return (fact, fill, NoteFact::left_out(&read, (fault, detail)), None);
        }
        let text = match self.note_text(n, &read) {
            Ok(text) => text,
            Err(miss) => {
                let (fault, detail) = miss;
                let fact = Fact {
                    outcome: Outcome::LeftOut { fault, detail },
                    area: fact.area,
                };
                return (fact, fill, NoteFact::left_out(&read, miss), unkeyed);
            }
        };
        // The outcome is the text's (§5: a text note counts when its text is): drawn, `Drawn`
        // whatever the fill; hidden by a scale of 0, `Nothing` (no fault, not counted) whatever the
        // fill. A text of no character has nothing to show: the outcome is the fill's.
        let outcome = match (&text.0, text.1.drawn()) {
            (Some(_), _) => Outcome::Drawn,
            (None, false) => Outcome::Nothing,
            (None, true) => fact.outcome,
        };
        let fact = Fact {
            outcome,
            area: fact.area,
        };
        match text {
            (Some(drawn), note) => {
                let fill = match fill {
                    Some(Ready::Fill { path, fill, .. }) => Some((path, fill)),
                    _ => None,
                };
                (fact, Some(Ready::Note { fill, text: drawn }), note, unkeyed)
            }
            (None, note) => (fact, fill, note, unkeyed),
        }
    }

    /// A note's text read as `read`, charged and built (spec 0001 §3c; §8 "Text of notes drawn"):
    /// `Ok` with the text, or `None` when nothing of it is drawn (no character on a line, a scale of
    /// 0), and its fact; `Err` with why it is left out. Every check that can refuse the text comes
    /// before the work it would spare: the reader's `cut`, the transform and an earlier cap before anything is laid
    /// out, the characters before the font is measured, the content counted before a run is built
    /// (§8, "Cost of an object"). Charged only when built, to all sums or none.
    fn note_text(
        &mut self,
        n: &Note,
        read: &NoteText,
    ) -> Result<(Option<Box<Text>>, NoteFact), Miss> {
        // (2) A text the reader cut is `work`, whatever the transform: the reader has said it.
        if read.reasons.contains(&rtf::Plain::Cut) {
            return Err(note_text::CUT);
        }
        match note_draw::transform(n.transform) {
            // A scale of 0 hides the text: nothing of it is laid out, charged or reported as drawn.
            Err(None) => return Ok((None, NoteFact::hidden(read))),
            Err(Some(miss)) => return Err(miss),
            Ok(_) => {}
        }
        // A cap passed by an earlier mark: a text with a character (one on a line, whatever the
        // wrap) is left out with it, before it is measured. A text of breaks only draws nothing
        // and is not, as ink nobody sees is never a fault.
        if let Some(miss) = self.stop
            && read.text.chars().any(|c| c != '\n')
        {
            return Err(miss);
        }
        let chars = self.totals.notes.check(read)?;
        let face = self.note_face().ok_or(NO_FACE)?;
        let measured = layout::measure(&read.text, &face.font, face.letters).ok_or(MEMORY)?;
        let room = f64::from(n.hosted.width) - 2.0 * SIDE;
        let lines = layout::wrap(&measured.glyphs, room).ok_or(MEMORY)?;
        let page = [
            f64::from(self.grid.width) * 1000.0 / self.grid.dpi_x,
            f64::from(self.grid.height) * 1000.0 / self.grid.dpi_y,
        ];
        let overflow = layout::overflow(&lines, n.hosted, n.transform, page);
        // The fact's text, had before anything is charged: memory not had leaves no charge.
        let shown = shown_text(&measured.glyphs)?;
        let (glyphs, hosted, scale) = (&measured.glyphs, n.hosted, n.transform);
        let built = match note_draw::count(glyphs, &lines, hosted, scale, &face, self.faces)? {
            Some(counted) => {
                // The content first, then the runs, then their fonts and glyphs on the same trial.
                let (content, budget) = self.check_content(counted.content)?;
                let text =
                    note_draw::build(glyphs, &lines, hosted, scale, &face, self.faces, counted)?
                        .ok_or(COORDINATES)?;
                let charge = self.check_fonts(&text, content, budget)?;
                self.commit_text(charge, chars);
                Some(Box::new(text))
            }
            // A text of no character charges its few breaks.
            None => {
                self.totals.notes.commit(chars);
                None
            }
        };
        let note = NoteFact {
            text: Some(shown),
            left_out: None,
            overflow: Some(overflow),
            reasons: read.reasons.clone(),
            lines: lines.len() as u64,
            missing: measured.missing,
            no_unicode: measured.no_unicode,
            font: Some(face.font_use.clone()),
            embedded_missing: face.embedded_missing,
        };
        Ok((built, note))
    }

    /// The notes' face, chosen once a page (spec 0001 §3c: Tahoma, in §3a's order).
    fn note_face(&mut self) -> Option<NoteFace> {
        if self.face.is_none() {
            self.face = Some(crate::draw::note_face(self.faces));
        }
        self.face.clone().flatten()
    }

    /// Checks a note's text's `content`, counted before it is built, against the page's 64 MiB
    /// and the PDF's content, charging nothing: the page's content with it, and a trial budget
    /// charged with it. Past one: `Err`, and the rest of the page is left out.
    fn check_content(&mut self, content: Content) -> Result<(u64, Budget), Miss> {
        let sum = self.content.saturating_add(content.bytes());
        if sum > limits::MAX_PAGE_CONTENT_BYTES {
            return Err(self.stopped(CONTENT));
        }
        let mut budget = self.budget.clone();
        if budget.charge_content(content).is_err() {
            return Err(self.stopped(PDF));
        }
        Ok((sum, budget))
    }

    /// Checks a built text's fonts and glyphs on the trial `budget` of [`Sheet::check_content`],
    /// charging nothing. Past one: `Err`, and the rest of the page is left out.
    fn check_fonts(
        &mut self,
        text: &Text,
        content: u64,
        mut budget: Budget,
    ) -> Result<TextCharge, Miss> {
        let mut plan = FontPlan::default();
        if self
            .fonts
            .plan(&mut budget, text.runs(), &mut plan)
            .is_err()
        {
            return Err(self.stopped(PDF));
        }
        Ok(TextCharge {
            content,
            budget,
            plan,
        })
    }

    /// Adds a checked text's charges: its content, its fonts and glyphs, its characters.
    fn commit_text(&mut self, charge: TextCharge, chars: CharCharge) {
        self.content = charge.content;
        *self.budget = charge.budget;
        self.fonts.add(charge.plan);
        self.totals.notes.commit(chars);
    }

    /// A text note's fill (§13.6): `Nothing` at opacity 0 or off the page, else `Drawn` (its rule,
    /// keyed or not, is [`fill_rule`]'s).
    fn fill(&mut self, n: &Note) -> (Fact, Option<Ready>) {
        let Some(whole) = self.xml_box(n.bounds) else {
            return Fact::left_out(COORDINATES, None);
        };
        let area = Some(whole);
        let on = cut(whole, self.width, self.height);
        let Some(on) = on.filter(|_| n.opacity > 0) else {
            return Fact::nothing(area);
        };
        if let Some(miss) = self.stop {
            return Fact::left_out(miss, area);
        }
        let charge = match self.check(pixels(Some(on)), SHAPE_NUMBERS, State::Opacity(n.opacity)) {
            Ok(charge) => charge,
            Err(miss) => return Fact::left_out(miss, area),
        };
        // Built under the checked charge, added only once built: a mark not drawn keeps none.
        let [l, t, rt, b] = on;
        let corners = [[l, t], [rt, t], [rt, b], [l, b]];
        let mut builder = PathBuilder::new();
        for (i, [x, y]) in corners.into_iter().enumerate() {
            let Some((x, y)) = self.point([x as f64, y as f64]) else {
                return Fact::left_out(COORDINATES, area);
            };
            if i == 0 {
                builder.move_to(x, y);
            } else {
                builder.line_to(x, y);
            }
        }
        builder.close();
        let (Some(path), Some(opacity)) = (
            builder.finish(),
            NormalizedF32::new(f32::from(n.opacity) / 255.0),
        ) else {
            return Fact::left_out(COORDINATES, area);
        };
        let fill = Fill {
            paint: colour(n.fill).into(),
            opacity,
            rule: FillRule::NonZero,
        };
        self.commit(charge);
        (
            Fact {
                outcome: Outcome::Drawn,
                area,
            },
            Some(Ready::Fill {
                path,
                fill,
                multiply: false,
            }),
        )
    }
}

/// The rule a note's fill painted at `opacity` is drawn by when no key has checked it: any opacity
/// but 128 and 255 (0 paints nothing) is `text-fill` (spec 0001 §3b).
fn fill_rule(opacity: u8) -> Option<MarkUnkeyed> {
    match opacity {
        128 | 255 => None,
        _ => Some(MarkUnkeyed::TextFill),
    }
}

/// The filtered text of `glyphs`, for a note's fact: its memory had at once, `Err` when it cannot be.
fn shown_text(glyphs: &[layout::Glyph]) -> Result<String, Miss> {
    let bytes = glyphs
        .iter()
        .fold(0usize, |n, g| n.saturating_add(g.c.len_utf8()));
    #[cfg(test)]
    if no_memory::for_shown() {
        return Err(MEMORY);
    }
    let mut shown = String::new();
    shown.try_reserve_exact(bytes).map_err(|_| MEMORY)?;
    shown.extend(glyphs.iter().map(|g| g.c));
    Ok(shown)
}

/// A number krilla may get (spec 0001 §3d): finite, at most 1 000 000 in size; under 1e-6 and not 0
/// it is 0.
pub(super) fn points(v: f64) -> Option<f32> {
    layout::points(v)
}

/// A filled disc of `radius` points about `c`, as four cubics: `None` when a number is out of range.
fn disc((cx, cy): (f32, f32), radius: f32) -> Option<KrillaPath> {
    let (cx, cy, r) = (f64::from(cx), f64::from(cy), f64::from(radius));
    let k = r * KAPPA;
    let p = |x: f64, y: f64| Some((points(x)?, points(y)?));
    let (right, bottom, left, top) = (
        p(cx + r, cy)?,
        p(cx, cy + r)?,
        p(cx - r, cy)?,
        p(cx, cy - r)?,
    );
    let mut b = PathBuilder::new();
    b.move_to(right.0, right.1);
    for (c1, c2, end) in [
        (p(cx + r, cy + k)?, p(cx + k, cy + r)?, bottom),
        (p(cx - k, cy + r)?, p(cx - r, cy + k)?, left),
        (p(cx - r, cy - k)?, p(cx - k, cy - r)?, top),
        (p(cx + k, cy - r)?, p(cx + r, cy - k)?, right),
    ] {
        b.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
    }
    b.close();
    b.finish()
}

/// The tests' failed allocation of a note's fact's text, on this thread.
#[cfg(test)]
mod no_memory {
    use std::cell::Cell;

    thread_local! {
        static SHOWN: Cell<bool> = const { Cell::new(false) };
    }

    /// The next fact's text is not had (once).
    pub(super) fn fail_shown() {
        SHOWN.with(|s| s.set(true));
    }

    /// Whether this fact's text is not had, and the failure spent.
    pub(super) fn for_shown() -> bool {
        SHOWN.with(|s| s.replace(false))
    }
}

//! What a vector page becomes (spec 0001 §3a, §3d): a list of drawings in device pixels, each with
//! the clip it is drawn under, and the facts of the page for the report (§5). Plain values: no
//! krilla type is here, so the step from records to drawings is tested without a PDF.

/// A point in device pixels, checked (spec 0001 §3d) and rounded to 1/1000.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pt {
    /// x, to the right.
    pub x: f32,
    /// y, down.
    pub y: f32,
}

/// One step of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// Starts a figure.
    MoveTo(Pt),
    /// A straight line.
    LineTo(Pt),
    /// A cubic Bézier: two control points and the end.
    CubicTo(Pt, Pt, Pt),
    /// Closes the figure.
    Close,
}

/// A path in device pixels.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Path(pub Vec<Segment>);

impl Path {
    /// Numbers the content stream holds for it (spec 0001 §8, the content estimate).
    #[must_use]
    pub fn numbers(&self) -> u64 {
        self.0
            .iter()
            .map(|s| match s {
                Segment::MoveTo(_) | Segment::LineTo(_) => 2,
                Segment::CubicTo(..) => 6,
                Segment::Close => 0,
            })
            .sum()
    }

    /// The box of its points, `[left, top, right, bottom]` in whole device pixels, outward; `None`
    /// for a path with no point.
    #[must_use]
    pub fn bounds(&self) -> Option<[i64; 4]> {
        // Every value is checked to 1e6: the casts are exact enough and cannot wrap.
        self.extent().map(|[l, t, r, bo]| {
            [
                l.floor() as i64,
                t.floor() as i64,
                r.ceil() as i64,
                bo.ceil() as i64,
            ]
        })
    }

    /// The box of its points, `[left, top, right, bottom]`, as they are; `None` for a path with no
    /// point.
    #[must_use]
    pub fn extent(&self) -> Option<[f32; 4]> {
        let mut b: Option<[f32; 4]> = None;
        let mut add = |p: &Pt| {
            b = Some(match b {
                None => [p.x, p.y, p.x, p.y],
                Some([l, t, r, bo]) => [l.min(p.x), t.min(p.y), r.max(p.x), bo.max(p.y)],
            });
        };
        for s in &self.0 {
            match s {
                Segment::MoveTo(p) | Segment::LineTo(p) => add(p),
                Segment::CubicTo(a, c, p) => {
                    add(a);
                    add(c);
                    add(p);
                }
                Segment::Close => {}
            }
        }
        b
    }
}

/// A colour: the low 24 bits of a `COLORREF` (MDI-FORMAT §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

/// A fill rule (MDI-FORMAT §3.2: fill mode 1 is even-odd, 2 non-zero).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Even-odd (`ALTERNATE`).
    EvenOdd,
    /// Non-zero (`WINDING`).
    NonZero,
}

/// A line cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    /// Flat at the end.
    Butt,
    /// Round.
    Round,
    /// Square, half the width past the end.
    Square,
}

/// A line join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Mitered, to the miter limit.
    Miter,
    /// Round.
    Round,
    /// Bevelled.
    Bevel,
}

/// A stroke, its numbers in device pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Colour.
    pub color: Rgb,
    /// Width, at least one device pixel.
    pub width: f32,
    /// Cap.
    pub cap: Cap,
    /// Join.
    pub join: Join,
    /// Miter limit, at least 1.
    pub miter_limit: f32,
    /// The dash array (device pixels, dash first, phase 0: PDF starts it afresh at each figure);
    /// `None` for a solid line.
    pub dash: Option<Vec<f32>>,
}

/// How a shape is painted: one of the two, never both.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    /// Filled by the rule.
    Fill(Rgb, Rule),
    /// Stroked.
    Stroke(Stroke),
    /// Filled by the rule with a pattern brush's cell, tiled (spec 0001 §3a, CREATEMONOBRUSH).
    Pattern(Box<super::picture::Tile>, Rule),
}

/// A path and its paint.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The path.
    pub path: Path,
    /// Its paint.
    pub paint: Paint,
}

impl Shape {
    /// Numbers of the content stream: the path's, the colour's, a stroke's width, miter limit and
    /// dash entries; a pattern's matrix and its cell's, in the pattern's own stream.
    #[must_use]
    pub fn numbers(&self) -> u64 {
        let paint = match &self.paint {
            Paint::Fill(..) => 3,
            Paint::Pattern(..) => 12,
            Paint::Stroke(s) => 5 + s.dash.as_ref().map_or(0, |d| d.len() as u64 + 1),
        };
        self.path.numbers() + paint
    }
}

/// A clip piece (spec 0001 §3d "Clips"): one path with its rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The path, device pixels.
    pub path: Path,
    /// Its rule.
    pub rule: Rule,
}

/// The clip a drawing is drawn under: the rectangle when it is smaller than the page's box, then the
/// pieces, oldest first (indices into [`Page::pieces`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clip {
    /// `[left, top, right, bottom]` in device pixels, right and bottom out; `None` when it is the
    /// page's box or larger.
    pub rect: Option<[i64; 4]>,
    /// The pieces.
    pub pieces: Vec<usize>,
}

/// One drawing record as it goes into the PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    /// The record type that drew it.
    pub record: u32,
    /// Index into [`Page::clips`].
    pub clip: usize,
    /// Its shapes, painted in order.
    pub shapes: Vec<Shape>,
    /// Its picture, painted after the shapes.
    pub picture: Option<Box<super::picture::Picture>>,
    /// Its text runs, painted in order after the shapes.
    pub texts: Vec<Text>,
}

/// A kind of "drawn by a rule no key has checked" (spec 0001 §3a's table, §5 `unkeyed`) that the
/// geometry draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unkeyed {
    /// Field 5 = 180: `rot-180`.
    Rot180,
    /// A dashed pen by a fallback: `dash`.
    Dash,
    /// Pen style 6: `inside-frame`.
    InsideFrame,
    /// A `COLORREF` whose high byte is not one MDI-FORMAT §3.1 keys: `color`.
    Color,
    /// A picture of 8 bits a pixel or more drawn smaller than it is stored: `scaled`.
    Scaled,
    /// A source past the DIB drawn whole, record 123 with `ySrc` over 0: `source`.
    Source,
    /// An 8 bpp SRCAND with no SRCPAINT before it: drawn as a mask (black and white) or in blend mode
    /// Multiply: `srcand`.
    Srcand,
    /// A pattern brush drawn at a brush origin other than 0, 0: `pattern`.
    Pattern,
    /// The opaque background of a text: `opaque`.
    Opaque,
    /// A font height over 0, or 0: `font-size`.
    FontSize,
    /// SMALLTEXTOUT under map mode 8: `text-scale`.
    TextScale,
    /// LOGFONT width not 0: `font-width`.
    FontWidth,
    /// A high letter of the two encodings: `letter`.
    Letter,
    /// Glyph indices: `glyph-index`.
    GlyphIndex,
    /// A text without Dx drawn at a font's advances that are not the named font's own (neither
    /// embedded, nor installed, nor a substitute of equal widths): `no-advances`.
    NoAdvances,
    /// Align top at a substitute's ascent (the named font not installed): `align-top`.
    AlignTop,
    /// A style the found font lacks, an underline, a strike-out, or a face name that begins `@`,
    /// none of them drawn: `font-style`.
    FontStyle,
    /// A face whose embedded font is missing or damaged, its letters in a substitute:
    /// `embedded-font-missing`.
    EmbeddedFontMissing,
    /// Codes of a symbol font: `symbol`.
    Symbol,
}

impl Unkeyed {
    /// The kind's name in the report.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Unkeyed::Rot180 => "rot-180",
            Unkeyed::Dash => "dash",
            Unkeyed::InsideFrame => "inside-frame",
            Unkeyed::Color => "color",
            Unkeyed::Scaled => "scaled",
            Unkeyed::Source => "source",
            Unkeyed::Srcand => "srcand",
            Unkeyed::Pattern => "pattern",
            Unkeyed::Opaque => "opaque",
            Unkeyed::FontSize => "font-size",
            Unkeyed::TextScale => "text-scale",
            Unkeyed::FontWidth => "font-width",
            Unkeyed::Letter => "letter",
            Unkeyed::GlyphIndex => "glyph-index",
            Unkeyed::NoAdvances => "no-advances",
            Unkeyed::AlignTop => "align-top",
            Unkeyed::FontStyle => "font-style",
            Unkeyed::EmbeddedFontMissing => "embedded-font-missing",
            Unkeyed::Symbol => "symbol",
        }
    }
}

/// What a record that this third of the drawing leaves to the next is (pictures, pattern brushes,
/// text). Counted by record type in [`Facts::not_drawn_yet`]; one place replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Later {
    /// A picture that no rule draws: a raster operation and bit depth the pictures builder has no
    /// rule for (its router's last arm), or a SRCAND whose bits are not a DIB (defence only).
    Picture,
    /// A fill or a line with a pattern brush or pen.
    Pattern,
}

/// One entry of `unsupported` or `unkeyed`: how many, and the box of all of them in device pixels
/// (`None` when none of them had a box).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<K> {
    /// The record type (`None`: the types over 128, which share one entry) or the kind.
    pub kind: K,
    /// How many.
    pub count: u64,
    /// `[left, top, right, bottom]`, device pixels of the EMF, before the turn, right and bottom
    /// out: the drawing's ink (spec 0001 §5).
    pub area: Option<[i64; 4]>,
}

/// The page's facts for the report (spec 0001 §5). They feed, of a vector page: `emf.records`
/// (`records`), `emf.device_mismatch`, `unsupported`, `unkeyed` and `outside_page`. `drawn`,
/// `empty`, `in_path`, `state` and `not_drawn_yet` are counts for tests and for the next thirds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Facts {
    /// Records walked, `HEADER` and `EOF` included (spec 0001 §5: it equals `records_claimed` on a
    /// page whose `nRecords` is right).
    pub records: u64,
    /// Drawing records that are in the list.
    pub drawn: u64,
    /// Drawing records that draw nothing: an empty clip, a zero determinant, an empty box.
    pub empty: u64,
    /// Records added to an open path.
    pub in_path: u64,
    /// State records, and those that draw nothing by MDI-FORMAT §3.1 ("Not drawn").
    pub state: u64,
    /// `unsupported`: one entry a record type (types over 128 share `None`), in the order first met.
    pub unsupported: Vec<Entry<Option<u32>>>,
    /// `unkeyed`: one entry a kind, in the order first met.
    pub unkeyed: Vec<Entry<Unkeyed>>,
    /// Records left to the next thirds, by type and what they are, in the order first met.
    pub not_drawn_yet: Vec<(u32, Later, u64)>,
    /// `outside_page`: drawings whose box misses the page.
    pub outside_page: u64,
    /// `emf.device_mismatch`: the EMF header's device size when it is not the page's.
    pub device_mismatch: Option<[i32; 2]>,
    /// The text's facts.
    pub text: TextFacts,
}

/// The largest type with its own entry in `unsupported` (§5).
const MAX_TYPE_ENTRY: u32 = 128;

/// The key of a record type in `unsupported` (§5): itself, or `None` for the types over 128, which
/// share one entry.
pub(crate) fn type_key(kind: u32) -> Option<u32> {
    (kind <= MAX_TYPE_ENTRY).then_some(kind)
}

fn merge(area: Option<[i64; 4]>, more: Option<[i64; 4]>) -> Option<[i64; 4]> {
    match (area, more) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

impl Facts {
    pub(crate) fn add_unsupported(&mut self, kind: u32, area: Option<[i64; 4]>) {
        let key = type_key(kind);
        match self.unsupported.iter_mut().find(|e| e.kind == key) {
            Some(e) => {
                e.count = e.count.saturating_add(1);
                e.area = merge(e.area, area);
            }
            None => self.unsupported.push(Entry {
                kind: key,
                count: 1,
                area,
            }),
        }
    }

    pub(crate) fn add_unkeyed(&mut self, kind: Unkeyed, area: Option<[i64; 4]>) {
        match self.unkeyed.iter_mut().find(|e| e.kind == kind) {
            Some(e) => {
                e.count = e.count.saturating_add(1);
                e.area = merge(e.area, area);
            }
            None => self.unkeyed.push(Entry {
                kind,
                count: 1,
                area,
            }),
        }
    }

    pub(crate) fn add_later(&mut self, kind: u32, what: Later) {
        match self
            .not_drawn_yet
            .iter_mut()
            .find(|(k, w, _)| *k == kind && *w == what)
        {
            Some((_, _, n)) => *n = n.saturating_add(1),
            None => self.not_drawn_yet.push((kind, what, 1)),
        }
    }

    /// How many records of `kind` are unsupported (types over 128: all of them).
    #[must_use]
    pub fn unsupported_count(&self, kind: u32) -> u64 {
        let key = type_key(kind);
        self.unsupported
            .iter()
            .find(|e| e.kind == key)
            .map_or(0, |e| e.count)
    }

    /// How many drawings are reported unkeyed as `kind`.
    #[must_use]
    pub fn unkeyed_count(&self, kind: Unkeyed) -> u64 {
        self.unkeyed
            .iter()
            .find(|e| e.kind == kind)
            .map_or(0, |e| e.count)
    }
}

/// A vector page drawn: what [`Writer::add_vector_page`](crate::pdf::Writer::add_vector_page)
/// writes, and the facts for the report.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    /// The page's width in points, as turned (tags 256, 282, spec 0001 §3).
    pub width_pt: f64,
    /// The page's height in points, as turned (tags 257, 283).
    pub height_pt: f64,
    /// The EMF's device size in pixels.
    pub device: [i32; 2],
    /// The page's `cm`, PDF's order: device pixels to the turned page's points (the stretch, each axis
    /// its own factor, then the turn clockwise by field 5).
    pub matrix: [f32; 6],
    /// The clip pieces of the page.
    pub pieces: Vec<Piece>,
    /// The clips drawings are under.
    pub clips: Vec<Clip>,
    /// The drawings, in order.
    pub drawings: Vec<Drawing>,
    /// The facts for the report.
    pub facts: Facts,
    /// Numbers the content stream holds, by the estimate (spec 0001 §8).
    pub numbers: u64,
    /// Operator runs of the content stream, by the estimate.
    pub runs: u64,
    /// Glyphs of the content stream, by the estimate.
    pub glyphs: u64,
    /// The fonts the texts name, by index.
    pub fonts: Vec<PageFont>,
}

/// One glyph of a text run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// Its id in the run's font: 1 to n − 1, never 0 (spec 0001 §3d).
    pub id: u16,
    /// Its text: one character, filtered (§3d).
    pub text: char,
    /// The advance to the next glyph, in the run's own x (device pixels along the run before its
    /// axes' stretch).
    pub advance: f32,
}

/// A run of glyphs of one font (spec 0001 §3a: "Unicode string, font, per-glyph positions"), in
/// device pixels: at `origin`, along x of `axes`, each glyph at the sum of the advances before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// Index into [`Page::fonts`].
    pub font: usize,
    /// The fill colour.
    pub color: Rgb,
    /// Device pixels an em.
    pub size: f32,
    /// The first glyph's origin on the baseline.
    pub origin: Pt,
    /// The run's own axes about `origin`, `[a, b, c, d]` (x along the baseline, y down): the
    /// escapement's turn and a glyph's stretch; `None` for none.
    pub axes: Option<[f32; 4]>,
    /// The glyphs, at most 16 383.
    pub glyphs: Vec<Glyph>,
}

/// What a page's font is in the document: an embedded face (its index among the document's
/// faces), a named font's machine font or bundled substitute (its index among
/// [`crate::font::Faces::named_face`]'s), or a blank font of spec 0001 §3d (the first is 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontKey {
    /// A face of tag 37680.
    Embedded(usize),
    /// A machine's font or a bundled substitute.
    Named(usize),
    /// A blank font.
    Blank(usize),
}

/// A font a page's texts name: the proved font, told apart by its key.
#[derive(Debug, Clone)]
pub struct PageFont {
    /// What it is.
    pub key: FontKey,
    /// The font, proved (spec 0001 §3d).
    pub font: crate::font::Font,
}

impl PartialEq for PageFont {
    fn eq(&self, other: &PageFont) -> bool {
        self.key == other.key
    }
}

/// Where a face drawn was found (spec 0001 §5, `fonts[].found`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// The document's own (tag 37680).
    Embedded,
    /// One of the system's font directories: `"system"`.
    System,
    /// A `--font-dir`: `"font-dir"`.
    FontDir,
    /// A bundled Liberation face: `"substitute"`.
    Substitute,
    /// A symbol font not found none of whose codes a Liberation face drew: `"none"`.
    None,
}

impl Found {
    /// The name in the report's `fonts[].found`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Found::Embedded => "embedded",
            Found::System => "system",
            Found::FontDir => "font-dir",
            Found::Substitute => "substitute",
            Found::None => "none",
        }
    }
}

/// One entry of `fonts` (spec 0001 §5): the face asked for, its style asked, where it was found
/// and the font drawn. The face name is the file's: never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct FontUse {
    /// The LOGFONT's face name, UTF-16 up to its first NUL.
    pub face: Vec<u16>,
    /// Weight 600 or more.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Where it was found.
    pub found: Found,
    /// `used`: the full name (name ID 4) of the font drawn, at most [`MAX_USED_CHARS`] characters;
    /// `None` for an embedded face (its name is not read) and for a symbol font none of whose
    /// codes a substitute drew.
    pub used: Option<String>,
}

/// The characters of `fonts[].used` kept (spec 0001 §5: "A name in `used` is cut at 128
/// characters").
pub const MAX_USED_CHARS: usize = 128;

/// The entries of a page's `fonts` (spec 0001 §5); past them, [`TextFacts::fonts_cut`] stands for
/// the report's one entry with `emf_name` null.
pub const MAX_PAGE_FONTS: usize = 256;

impl FontUse {
    /// A name for `used`, cut at [`MAX_USED_CHARS`] characters.
    #[must_use]
    pub fn used_name(name: &str) -> String {
        name.chars().take(MAX_USED_CHARS).collect()
    }
}

impl std::fmt::Debug for FontUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontUse")
            .field("bold", &self.bold)
            .field("italic", &self.italic)
            .field("found", &self.found)
            .field("used", &self.used)
            .finish_non_exhaustive()
    }
}

/// The text facts of a page for the report (spec 0001 §5).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct TextFacts {
    /// `no_unicode`: codes without a Unicode letter, and characters the filter changed.
    pub no_unicode: u64,
    /// `missing_glyphs`: glyphs a font lacks.
    pub missing_glyphs: u64,
    /// `emf_text`: one string a text record of at least one unit, drawn or not, filtered, in
    /// drawing order; `None` (null) for glyph indices without an embedded face (spec 0001 §3a,
    /// §5). Page text: never printed.
    pub emf_text: Vec<Option<String>>,
    /// `fonts`: one entry a (face, bold, italic, found, used), at most [`MAX_PAGE_FONTS`].
    pub fonts: Vec<FontUse>,
    /// A font past [`MAX_PAGE_FONTS`] was drawn: the report adds one entry, `emf_name` null.
    pub fonts_cut: bool,
    /// Text records without Dx: drawn at their fonts' advances, or (under `TA_UPDATECP`, whose
    /// move needs Dx) left unsupported. A count for the tests, not in the report.
    pub no_advances: u64,
}

impl TextFacts {
    /// Adds a text's font to `fonts` once (spec 0001 §5): a (face, bold, italic, found, used)
    /// already there adds nothing; past [`MAX_PAGE_FONTS`] entries a new one sets `fonts_cut`.
    pub fn add_font(&mut self, font: FontUse) {
        if self.fonts.contains(&font) {
            return;
        }
        if self.fonts.len() < MAX_PAGE_FONTS {
            self.fonts.push(font);
        } else {
            self.fonts_cut = true;
        }
    }
}

impl std::fmt::Debug for TextFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextFacts")
            .field("no_unicode", &self.no_unicode)
            .field("missing_glyphs", &self.missing_glyphs)
            .field("emf_text", &self.emf_text.len())
            .field("fonts", &self.fonts.len())
            .field("fonts_cut", &self.fonts_cut)
            .field("no_advances", &self.no_advances)
            .finish()
    }
}

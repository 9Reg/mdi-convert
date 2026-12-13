//! A text record's places (spec 0001 §3a "Text", MDI-FORMAT §3.5): its size, its baseline, each
//! glyph's advance, the cell box of the opaque background, the missing glyph's box, and the runs it
//! becomes in the drawing list. Pure arithmetic on the record, the state and a face's metrics; which
//! glyph a code is, is [`crate::font`]'s.

use super::geom::{Affine, number, snap};
use super::list::{
    FontKey, FontUse, Found, Glyph, PageFont, Paint, Path, Pt, Rgb, Rule, Segment, Shape, Text,
};
use super::state::{Color, FontSpec};
use crate::font::{
    Absent, Asked, Drawn, Faces, Font, Letter, Letters, Lookup, Missing, NamedFrom, NotFound,
    Substitute, Wanted, is_high, letter as letter_of, substitute_text, symbol, symbol_always,
};

/// `TA_UPDATECP`: the reference is the current point, which the text moves.
pub(super) const TA_UPDATECP: u32 = 1;
/// `TA_BASELINE`: the reference is on the baseline (else, at 0, the cell's top).
const TA_BASELINE: u32 = 0x18;
/// `ETO_CLIPPED`: the record's box clips the text.
pub(super) const ETO_CLIPPED: u32 = 0x4;
/// `ETO_GLYPH_INDEX`: the units are the font's glyph ids.
pub(super) const ETO_GLYPH_INDEX: u32 = 0x10;
/// A run of more glyphs is several (spec 0001 §3d: a string of 32 767 bytes).
pub(super) const MAX_RUN_GLYPHS: usize = crate::font::MAX_RUN_GLYPHS;
/// 12 points, the size of a height of 0 *(Claude's call, spec 0001 §3a)*.
const DEFAULT_POINTS: f64 = 12.0;

/// The missing glyph's box, in ems (spec 0001 §3d): x 0.05 to 0.45, from the baseline to 0.70, a
/// frame 0.05 wide.
const BOX_LEFT: f64 = 0.05;
const BOX_RIGHT: f64 = 0.45;
const BOX_TOP: f64 = 0.70;
const BOX_FRAME: f64 = 0.05;

/// What stands for a letter the PDF may not hold.
const REPLACEMENT: char = '\u{FFFD}';

/// A face's metrics in font units, as check 1 gives them (usWinAscent and usWinDescent, with its
/// fallbacks).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Metrics {
    pub(crate) units_per_em: f64,
    pub(crate) ascent: f64,
    pub(crate) descent: f64,
}

/// What a text record gives the layout: the reference (logical), the options, the align in force
/// and the advances (logical, one a glyph; `None` without Dx).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Source {
    pub(super) reference: (f64, f64),
    pub(super) align: u32,
    pub(super) dx: Option<Vec<i32>>,
    /// Without Dx, each glyph's advance in ems of its drawn font, one a glyph ([`build`] reads
    /// them from the fonts); `None` from the record.
    pub(super) ems: Option<Vec<f64>>,
    /// SMALLTEXTOUT: `text-scale` under map mode 8.
    pub(super) small: bool,
}

/// The device context the layout reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Context {
    /// Logical to device pixels.
    pub(super) map: Affine,
    /// The largest device value (the page's `cm` keeps it under 1e6 points).
    pub(super) bound: f64,
    /// The current point, logical.
    pub(super) current: (f64, f64),
    /// Points a device pixel down the page's unturned y (the `cm`'s y column).
    pub(super) points_per_pixel: f64,
    /// Map mode 8 is in force.
    pub(super) map_mode_8: bool,
    /// The page's `cm` as the writer gets it, for the writer's own check of each run.
    pub(super) cm: [f32; 6],
}

/// Why a text is not laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    /// Unsupported: the map, an align, Dx.
    Unsupported,
    /// A number fails (spec 0001 §3d): unsupported, `area` null.
    Number,
}

/// Unkeyed kinds the layout meets (spec 0001 §3a's table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Notes {
    pub(super) font_size: bool,
    pub(super) text_scale: bool,
    pub(super) font_width: bool,
}

/// A text laid out, in device pixels: the baseline's start, its direction, the glyphs' advances.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Layout {
    /// Device pixels an em.
    pub(super) size: f64,
    /// The first glyph's origin on the baseline.
    pub(super) origin: (f64, f64),
    /// The unit vector along the baseline, and the one down from it (y down).
    pub(super) along: (f64, f64),
    pub(super) down: (f64, f64),
    /// A glyph's width over its height's scale (map mode 8: x scale / y scale).
    pub(super) stretch: f64,
    /// Each glyph's advance along the baseline, device pixels.
    pub(super) advances: Vec<f64>,
    pub(super) notes: Notes,
    /// The glyphs draw: neither the size nor the axes' determinant is 0 as the writer gets them
    /// (spec 0001 §3d). When they do not, the record's background is still drawn (re-check NEW-1).
    pub(super) glyphs_draw: bool,
}

/// A device value checked (spec 0001 §3d): finite, within the page's bound.
fn value(v: f64, bound: f64) -> Option<f64> {
    let v = number(v)?;
    (v.abs() <= bound).then_some(v)
}

/// The size of `spec` in device pixels (MDI-FORMAT §3.5): `|h|` times the y scale; over 0 the cell
/// height, `h` × unitsPerEm / (ascent + descent), times the y scale; 0, twelve points.
fn size(spec: &FontSpec, m: Metrics, y_scale: f64, ctx: &Context, notes: &mut Notes) -> f64 {
    let h = f64::from(spec.height);
    if spec.height < 0 {
        -h * y_scale
    } else if spec.height > 0 {
        notes.font_size = true;
        h * m.units_per_em / (m.ascent + m.descent) * y_scale
    } else {
        notes.font_size = true;
        DEFAULT_POINTS / ctx.points_per_pixel
    }
}

/// The sine and cosine of an escapement in tenths of a degree, right angles exact.
fn turn(escapement: i32) -> (f64, f64) {
    let (sin, cos) = (f64::from(escapement) / 10.0).to_radians().sin_cos();
    (exact(sin), exact(cos))
}

/// Where `TA_UPDATECP` moves the current point `from` (logical): by the sum of the Dx along the
/// escapement, whether or not the text draws, as GDI moves it *(Claude's call)*. `None` when the
/// advances are not known: no Dx, or not one a unit (`ETO_PDY`).
pub(super) fn moved(
    from: (f64, f64),
    dx: Option<&[i32]>,
    units: usize,
    escapement: i32,
) -> Option<(f64, f64)> {
    let dx = dx.filter(|d| d.len() == units)?;
    let sum: f64 = dx.iter().map(|&v| f64::from(v)).sum();
    let (sin, cos) = turn(escapement);
    Some((from.0 + sum * cos, from.1 - sum * sin))
}

/// Lays out a text of `units` glyphs in `spec`'s face of metrics `m`; the source's Dx, else its
/// advances in ems, are one a glyph.
pub(super) fn lay_out(
    src: &Source,
    units: usize,
    spec: &FontSpec,
    m: Metrics,
    ctx: &Context,
) -> Result<Layout, Fault> {
    let mut notes = Notes::default();
    // Text is never mirrored or turned by the map on the share (MDI-FORMAT §3.5): a turned map or a
    // negative scale is unsupported *(Claude's call for the turned one)*.
    let [a, b, c, d, ..] = ctx.map.0;
    if b != 0.0 || c != 0.0 || a <= 0.0 || d <= 0.0 {
        return Err(Fault::Unsupported);
    }
    if src.align & !TA_UPDATECP & !TA_BASELINE != 0
        || !matches!(src.align & TA_BASELINE, 0 | TA_BASELINE)
    {
        // Right, centre, bottom: none on the share (MDI-FORMAT §3.5) *(Claude's call)*.
        return Err(Fault::Unsupported);
    }
    let (x_scale, y_scale) = (a, d);
    if src.small && ctx.map_mode_8 {
        notes.text_scale = true;
    }
    notes.font_width = spec.width != 0;
    let size = size(spec, m, y_scale, ctx, &mut notes);
    let size = value(size, ctx.bound).ok_or(Fault::Number)?;
    // A negative size (a face whose ascent and descent sum under 0) would mirror the glyphs
    // (review-text-build F9) *(Claude's call: unsupported)*.
    if size < 0.0 {
        return Err(Fault::Unsupported);
    }
    // Advances: Dx times the x scale (Dx wins when there are both). Without Dx, the drawn font's
    // unrounded advance times the size, stretched as the glyph is (spec 0001 §3a, "Text without
    // Dx"): an em is `size` pixels high and `size × stretch` wide.
    let stretch = x_scale / y_scale;
    let advances: Vec<f64> = match (&src.dx, &src.ems) {
        (Some(dx), _) if dx.len() == units => dx.iter().map(|&v| f64::from(v) * x_scale).collect(),
        (None, Some(ems)) if ems.len() == units => {
            ems.iter().map(|&em| em * size * stretch).collect()
        }
        _ => return Err(Fault::Unsupported),
    };
    let (sin, cos) = turn(spec.escapement);
    let along = (cos, -sin);
    let down = (sin, cos);
    // The reference, device, a whole pixel (MDI-FORMAT §3.1).
    let logical = if src.align & TA_UPDATECP != 0 {
        ctx.current
    } else {
        src.reference
    };
    let (rx, ry) = ctx.map.apply(logical.0, logical.1);
    let (rx, ry) = (
        snap(value(rx, ctx.bound).ok_or(Fault::Number)?),
        snap(value(ry, ctx.bound).ok_or(Fault::Number)?),
    );
    // Align top: the baseline is round(usWinAscent × size / unitsPerEm) below (MDI-FORMAT §3.5).
    let drop = if src.align & TA_BASELINE == 0 {
        (m.ascent * size / m.units_per_em).round()
    } else {
        0.0
    };
    let origin = (rx + down.0 * drop, ry + down.1 * drop);
    let mut layout = Layout {
        size,
        origin,
        along,
        down,
        stretch,
        advances,
        notes,
        glyphs_draw: false,
    };
    // A size or axes the writer gets as 0 or singular draw no glyph (spec 0001 §3d).
    layout.glyphs_draw = !crate::pdf::draws_nothing(size as f32, layout.axes());
    layout.check(ctx.bound).ok_or(Fault::Number)?;
    Ok(layout)
}

/// 0, 1 and −1 as they are, where the sine or cosine of a right angle is off by an ulp.
fn exact(v: f64) -> f64 {
    let r = v.round();
    if (v - r).abs() < 1e-12 { r } else { v }
}

/// A device coordinate rounded to 1/1000 as an `f32` (spec 0001 §3d, §8), checked first. Only
/// device coordinates are: a quantity of a run's own space (an advance, the size) is scaled by the
/// run's axes, which would magnify or zero an absolute 1/1000, so it keeps `f32`'s own precision,
/// as the axes do (re-check NEW-2).
fn coord(v: f64) -> f32 {
    ((v * 1000.0).round() / 1000.0) as f32
}

impl Layout {
    /// The device point at `x` along the baseline and `y` down from it, from the origin.
    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.origin.0 + x * self.along.0 + y * self.down.0,
            self.origin.1 + x * self.along.1 + y * self.down.1,
        )
    }

    /// Every number krilla gets is within the bound: each pen position, the size, each advance and,
    /// when the glyphs draw, it in ems (spec 0001 §3d, "Numbers"). The writer's own check of each
    /// run (pens in the run's space, the axes' product with the `cm`) is run on the runs as listed
    /// ([`build`]).
    fn check(&self, bound: f64) -> Option<()> {
        value(self.origin.0, bound)?;
        value(self.origin.1, bound)?;
        let mut pen = 0.0;
        for &adv in &self.advances {
            value(adv, bound)?;
            if self.glyphs_draw {
                value(adv / self.size / self.stretch, bound)?;
            }
            pen += adv;
            let (x, y) = self.at(pen, 0.0);
            value(x, bound)?;
            value(y, bound)?;
        }
        value(self.stretch, bound)?;
        Some(())
    }

    /// The cell box, from the origin along the advances, `ascent` above the baseline and `descent`
    /// below it (font units of `m`), as a closed path; and its box in whole device pixels, outward.
    /// `None` when a corner is past `bound`.
    pub(super) fn cell(&self, m: Metrics, bound: f64) -> Option<(Path, [i64; 4])> {
        let up = m.ascent * self.size / m.units_per_em;
        let below = m.descent * self.size / m.units_per_em;
        let wide: f64 = self.advances.iter().sum();
        let corners = [
            self.at(0.0, -up),
            self.at(wide, -up),
            self.at(wide, below),
            self.at(0.0, below),
        ];
        let path = quad(corners, bound)?;
        let area = path.bounds()?;
        Some((path, area))
    }

    /// The missing glyph's frame for the glyph whose pen starts at `x0` along the baseline (spec
    /// 0001 §3d), even-odd: the box and the one a frame inside it. `None` when a corner is past
    /// `bound`.
    pub(super) fn missing_box(&self, x0: f64, bound: f64) -> Option<Path> {
        let s = self.size;
        let outer = [BOX_LEFT, BOX_RIGHT, 0.0, -BOX_TOP];
        let inner = [
            BOX_LEFT + BOX_FRAME,
            BOX_RIGHT - BOX_FRAME,
            -BOX_FRAME,
            -BOX_TOP + BOX_FRAME,
        ];
        let mut segments = Vec::with_capacity(10);
        for [l, r, b, t] in [outer, inner] {
            let corner = |x: f64, y: f64| self.at(x0 + x * s * self.stretch, y * s);
            let q = quad(
                [corner(l, b), corner(r, b), corner(r, t), corner(l, t)],
                bound,
            )?;
            segments.extend(q.0);
        }
        Some(Path(segments))
    }

    /// The run's axes: the escapement's turn and the stretch; `None` for neither. Matrix entries
    /// are kept to `f32`'s own precision, not rounded to 1/1000 as coordinates are, so a small
    /// stretch keeps its value *(Claude's call, review-text-build F2: 1/1000 would turn a stretch of
    /// 0.0015 into 0.002, a third off)*.
    fn axes(&self) -> Option<[f32; 4]> {
        let k = self.stretch;
        let axes = [k * self.along.0, k * self.along.1, self.down.0, self.down.1];
        (axes != [1.0, 0.0, 0.0, 1.0]).then(|| axes.map(|v| v as f32))
    }

    /// The runs of glyphs `picks` (one a glyph, in order): a new run where the font changes and
    /// every [`MAX_RUN_GLYPHS`], each at its first glyph's origin (a device coordinate). A glyph's
    /// advance is in the run's own x (device pixels over the stretch) and, with the size, kept to
    /// `f32`'s precision, never rounded to 1/1000 (see [`coord`]).
    pub(super) fn runs(&self, picks: &[Pick], color: Rgb) -> Vec<Text> {
        let mut out: Vec<Text> = Vec::new();
        let axes = self.axes();
        let mut pen = 0.0;
        for (pick, &advance) in picks.iter().zip(&self.advances) {
            let glyph = Glyph {
                id: pick.id,
                text: pick.text,
                advance: (advance / self.stretch) as f32,
            };
            match out.last_mut() {
                Some(run) if run.font == pick.font && run.glyphs.len() < MAX_RUN_GLYPHS => {
                    run.glyphs.push(glyph);
                }
                _ => {
                    let (x, y) = self.at(pen, 0.0);
                    out.push(Text {
                        font: pick.font,
                        color,
                        size: self.size as f32,
                        origin: Pt {
                            x: coord(x),
                            y: coord(y),
                        },
                        axes,
                        glyphs: vec![glyph],
                    });
                }
            }
            pen += advance;
        }
        out
    }
}

/// A glyph chosen for a unit: its font (an index into the page's fonts), id and text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pick {
    pub(super) font: usize,
    pub(super) id: u16,
    pub(super) text: char,
}

/// A closed four-sided path of device points, each within `bound` and rounded to 1/1000.
fn quad(corners: [(f64, f64); 4], bound: f64) -> Option<Path> {
    let mut segments = Vec::with_capacity(5);
    for (i, (x, y)) in corners.into_iter().enumerate() {
        let p = Pt {
            x: coord(value(x, bound)?),
            y: coord(value(y, bound)?),
        };
        segments.push(if i == 0 {
            Segment::MoveTo(p)
        } else {
            Segment::LineTo(p)
        });
    }
    segments.push(Segment::Close);
    Some(Path(segments))
}

/// One glyph of a text: how many units it is (two for a surrogate pair), its glyph id (0: the
/// missing glyph of spec 0001 §3d), the character looked up, the one the filter made of it, and the
/// font it is drawn from when that is not the text's own (a symbol row's character, drawn from
/// Liberation Sans in a found symbol font's text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Char {
    pub(super) units: usize,
    pub(super) glyph: u16,
    pub(super) looked: char,
    pub(super) text: char,
    /// `None`: the text's own font ([`Face::key`]); else a [`FontKey::Named`].
    pub(super) font: Option<FontKey>,
}

/// What a text's face says of how exact it is, for spec 0001 §3a's unkeyed kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct FaceFlags {
    /// A machine's font of another style than asked (`font-style`).
    pub(super) style_differs: bool,
    /// A substitute of the named font's widths: a text without Dx is exact.
    pub(super) widths_equal: bool,
    /// The named font itself, from the system or a `--font-dir`: its advances and ascent are its
    /// own.
    pub(super) installed: bool,
    /// Codes of a symbol font, drawn by the symbol rows or the font's symbol lookup (`symbol`).
    pub(super) symbol: bool,
    /// A face whose embedded font is missing or damaged, its letters in a substitute
    /// (`embedded-font-missing`).
    pub(super) embedded_missing: bool,
}

/// A text's characters in the face they are drawn in: the embedded face, a machine's font, or a
/// bundled substitute (spec 0001 §3a, "Text and fonts").
#[derive(Debug, Clone)]
pub(super) struct Face {
    /// The text's font: [`FontKey::Embedded`] or [`FontKey::Named`].
    pub(super) key: FontKey,
    pub(super) font: Font,
    /// One a glyph, in order.
    pub(super) chars: Vec<Char>,
    /// Characters with no letter, or that the filter changed.
    pub(super) no_unicode: u64,
    /// A letter byte 0x80 to 0xFF was met (`letter`).
    pub(super) letter: bool,
    /// The report's `fonts[].found`.
    pub(super) found: Found,
    /// The report's `fonts[].used`: the full name of the font drawn; `None` for an embedded face
    /// (name ID 4 not read yet), a machine's font without one, or a symbol font none of whose codes
    /// a substitute drew.
    pub(super) used: Option<String>,
    /// How exact the face is: the unkeyed kinds ([`build`]).
    pub(super) flags: FaceFlags,
}

impl Face {
    /// Whether the text is drawn in its embedded face.
    pub(super) fn is_embedded(&self) -> bool {
        matches!(self.key, FontKey::Embedded(_))
    }
}

/// A text record's characters: its filtered string (`emf_text`, spec 0001 §5) and each glyph in
/// its face.
#[derive(Debug, Clone)]
pub(super) struct Read {
    /// `None`: glyph indices without an embedded face, which have no letter (spec 0001 §3a's
    /// table: `emf_text` is null for them).
    pub(super) text: Option<String>,
    /// `None` only when a bundled face failed to load, which its tests rule out.
    pub(super) face: Option<Face>,
}

/// lfCharSet `SYMBOL_CHARSET`.
const SYMBOL_CHARSET: u8 = 2;

/// lfClipPrecision `CLIP_EMBEDDED`: the face asks for an embedded font (MDI-FORMAT §3.5, §4).
const CLIP_EMBEDDED: u8 = 0x80;

/// The glyphs and string of a text as they are read, one character at a time.
struct Reader {
    chars: Vec<Char>,
    text: String,
    no_unicode: u64,
    letter: bool,
}

impl Reader {
    fn new(units: usize) -> Reader {
        Reader {
            chars: Vec::with_capacity(units),
            text: String::with_capacity(units),
            no_unicode: 0,
            letter: false,
        }
    }

    /// One glyph: `looked` filtered as its text, counted in `no_unicode` when the filter changed it.
    fn push(&mut self, units: usize, glyph: u16, looked: char, font: Option<FontKey>) {
        let text = crate::pdf::filter(looked);
        if text != looked {
            self.no_unicode += 1;
        }
        self.text.push(text);
        self.chars.push(Char {
            units,
            glyph,
            looked,
            text,
            font,
        });
    }

    /// A glyph with no letter: its text `looked` (a private-use code or U+FFFD), counted.
    fn push_none(&mut self, units: usize, glyph: u16, looked: char, font: Option<FontKey>) {
        self.no_unicode += 1;
        self.push(units, glyph, looked, font);
    }

    /// Glyph indices without an embedded face (spec 0001 §3a's table, Tahoma): each the missing
    /// glyph, its text U+FFFD; the record has no string.
    fn glyph_indices(mut self, units: &[u16]) -> Reader {
        for _ in units {
            self.push_none(1, 0, REPLACEMENT, None);
        }
        self
    }

    /// The record read: these glyphs in `face` (whose own are replaced), and the string unless the
    /// units are glyph indices without an embedded face.
    fn finish(self, text: bool, face: Face) -> Read {
        Read {
            text: text.then_some(self.text),
            face: Some(Face {
                chars: self.chars,
                no_unicode: self.no_unicode,
                letter: self.letter,
                ..face
            }),
        }
    }
}

/// A face with no glyphs read yet: `key`, `font`, where it was found.
fn face_of(key: FontKey, font: Font, found: Found, used: Option<String>, flags: FaceFlags) -> Face {
    Face {
        key,
        font,
        chars: Vec::new(),
        no_unicode: 0,
        letter: false,
        found,
        used,
        flags,
    }
}

/// The face name as compared: one leading `@` left off (spec 0001 §3a, "Named fonts"); the
/// [`FontSpec`]'s is cut at its first NUL.
fn compared(face: &[u16]) -> &[u16] {
    face.strip_prefix(&[u16::from(b'@')]).unwrap_or(face)
}

/// Whether a face not drawn from tag 37680 is *embedded-missing* rather than named (spec 0001 §3a,
/// "A missing or damaged embedded font") *(Claude's call)*: tag 37680 has the face and it was
/// refused (a check of §3d broke, or the entry's EOT or sfnt is damaged), or the LOGFONT asks for an
/// embedded font (clip precision 0x80, as every embedded face of the share does) and is not a symbol
/// font. A face refused as [`NotFound::TooLarge`] is told by its LOGFONT alone, as a name past
/// §8's 4096 is refused so without being looked up.
fn embedded_missing(absent: Absent, spec: &FontSpec) -> bool {
    let refused = match absent {
        Absent::NotFound(n) => n != NotFound::TooLarge,
        Absent::Missing(m) => matches!(
            m,
            Missing::EotSize
                | Missing::EotVersion
                | Missing::EotMagic
                | Missing::EotCompressed
                | Missing::Sfnt(_)
        ),
    };
    refused || asks_embedded(spec)
}

/// Whether the LOGFONT `spec` asks for an embedded font (clip precision 0x80) and is not a symbol
/// font: [`embedded_missing`]'s test of the LOGFONT alone.
fn asks_embedded(spec: &FontSpec) -> bool {
    spec.clip_precision & CLIP_EMBEDDED != 0 && spec.charset != SYMBOL_CHARSET
}

/// Whether the draw could take a text in `spec` as *embedded-missing* and note its codes
/// ([`embedded_missing`], [`Faces::note_codes`]), told without loading a font, so the whole-file
/// pre-pass notes only such records (spec 0001 §3a) *(Claude's call)*: the LOGFONT asks for an
/// embedded font and is not a symbol font, or tag 37680's directory has the face (which the draw
/// takes as missing for any LOGFONT if its font is refused). A face of the directory that loads is
/// never missing, so its set is never read.
pub(super) fn may_note_codes(spec: &FontSpec, faces: &Faces) -> bool {
    asks_embedded(spec) || faces.in_tag(spec.face())
}

/// The report's `found` of a named face.
fn found_of(from: NamedFrom) -> Found {
    match from {
        NamedFrom::System => Found::System,
        NamedFrom::FontDir => Found::FontDir,
        NamedFrom::Substitute => Found::Substitute,
    }
}

/// The UTF-16 `units` decoded: each code and how many units it took. A pair is one code; a lone
/// surrogate is its own unit's value (spec 0001 §3d).
fn decoded(units: &[u16]) -> impl Iterator<Item = (u32, usize)> + '_ {
    char::decode_utf16(units.iter().copied()).map(|r| match r {
        Ok(c) => (u32::from(c), c.len_utf16()),
        Err(e) => (u32::from(e.unpaired_surrogate()), 1),
    })
}

/// The string of a text read without a face: the UTF-16 decoded, a lone surrogate U+FFFD, then the
/// filter; glyph indices have none (spec 0001 §3a: `emf_text` null).
fn plain(units: &[u16], glyph_indices: bool) -> Option<String> {
    (!glyph_indices).then(|| {
        char::decode_utf16(units.iter().copied())
            .map(|r| crate::pdf::filter(r.unwrap_or(REPLACEMENT)))
            .collect()
    })
}

/// Reads a text's `units` in the selected font `spec` (spec 0001 §3a "Text and fonts", §3d), a
/// stock font (`None`) as Arial: a glyph and a letter each character (a surrogate pair one, a lone
/// surrogate U+FFFD), and the filtered string. The face is, in this order: the embedded face of the
/// name; a substitute of the letters of a face whose embedded font is missing or damaged
/// ([`embedded_missing`]); the named font's machine font or substitute ([`Faces::named`]); for a
/// symbol font none of these, the symbol rows drawn from Liberation Sans.
pub(super) fn read(
    units: &[u16],
    glyph_indices: bool,
    spec: Option<&FontSpec>,
    faces: &mut Faces,
) -> Read {
    let stock = FontSpec::stock();
    let spec = spec.unwrap_or(&stock);
    let text_name = String::from_utf16_lossy(compared(spec.face()));
    let asked = asked_of(spec, &text_name);
    match choose(spec, &asked, faces) {
        Choice::Embedded(id) => embedded(units, glyph_indices, id, faces),
        Choice::Missing => missing_embedded(units, glyph_indices, &asked, spec.face(), faces),
        Choice::Named(id) => named(units, glyph_indices, &asked, id, faces),
        Choice::SymbolLine => symbol_line(units, glyph_indices, &asked, faces),
    }
}

/// The font `spec` asks for, its name `text_name` (the face compared, as a string).
fn asked_of<'a>(spec: &FontSpec, text_name: &'a str) -> Asked<'a> {
    Asked {
        name: text_name,
        charset: spec.charset,
        pitch_and_family: spec.pitch_and_family,
        bold: spec.weight >= 600,
        italic: spec.italic,
    }
}

/// The face a font is drawn in, as [`choose`] finds it.
enum Choice {
    /// The document's embedded face ([`Faces::loaded`]).
    Embedded(usize),
    /// Tag 37680 has the face and refused it, or the LOGFONT asks for an embedded font it lacks
    /// ([`embedded_missing`]): its letters in a substitute.
    Missing,
    /// A machine's font or a bundled substitute ([`Faces::named_face`]).
    Named(usize),
    /// The substitute table's symbol line: no face.
    SymbolLine,
}

/// The face `spec` (asking `asked`) is drawn in, in §3a's order: the embedded face of the name;
/// [`Choice::Missing`]; the named font's machine font or substitute ([`Faces::named`]); the symbol
/// line. One path for every text of a vector page and a text note's ([`note_face`]).
fn choose(spec: &FontSpec, asked: &Asked<'_>, faces: &mut Faces) -> Choice {
    let absent = match faces.face(spec.face()) {
        Ok(id) => return Choice::Embedded(id),
        Err(absent) => absent,
    };
    if embedded_missing(absent, spec) {
        return Choice::Missing;
    }
    let wanted = Wanted {
        name: spec.face(),
        charset: spec.charset,
        pitch_and_family: spec.pitch_and_family,
        bold: asked.bold,
        italic: asked.italic,
    };
    match faces.named(&wanted) {
        Some(Drawn::Embedded(id)) => Choice::Embedded(id),
        Some(Drawn::Named(id)) => Choice::Named(id),
        None => Choice::SymbolLine,
    }
}

/// The face a text note's text is drawn in (spec 0001 §3c: Tahoma, 9 points, "replaced and
/// reported as everywhere"): what [`choose`] finds for [`FontSpec::note`], and its `fonts` entry.
#[derive(Clone)]
pub struct NoteFace {
    /// The face's key in the page's fonts, as a vector page's text names it.
    pub key: FontKey,
    /// The face.
    pub font: Font,
    /// How a character is looked up: `None` by Unicode (a machine's font or a substitute); the
    /// table of an embedded face's letters, whose characters are the mirror rule's codes
    /// ([`crate::font::letter_code`]).
    pub letters: Option<Letters>,
    /// The page's `fonts` entry (spec 0001 §5), as a vector page's text records it.
    pub font_use: FontUse,
    /// Tag 37680 has Tahoma and refused it: drawn in its substitute (`embedded-font-missing`, as a
    /// vector page's text reports it).
    pub embedded_missing: bool,
}

/// The face a text note's text is drawn in, in §3a's order as every text's ([`choose`]): the
/// document's embedded Tahoma (its glyphs by the mirror rule backwards); if tag 37680 has Tahoma
/// and refused it, the substitute (Liberation Sans); else the machine's Tahoma (the search, its
/// question answered once a file), else the substitute. `None` only when the bundled face failed
/// to load, which its tests rule out.
pub fn note_face(faces: &mut Faces) -> Option<NoteFace> {
    let spec = FontSpec::note();
    let text_name = String::from_utf16_lossy(compared(spec.face()));
    let asked = asked_of(&spec, &text_name);
    let font_use = |found: Found, used: Option<&str>| FontUse {
        face: spec.face().to_vec(),
        bold: asked.bold,
        italic: asked.italic,
        found,
        used: used.map(FontUse::used_name),
    };
    let named = |id: usize, faces: &Faces, embedded_missing: bool| {
        let nf = faces.named_face(id)?;
        Some(NoteFace {
            key: FontKey::Named(id),
            font: nf.font.clone(),
            letters: None,
            font_use: font_use(found_of(nf.from), nf.used.as_deref()),
            embedded_missing,
        })
    };
    match choose(&spec, &asked, faces) {
        Choice::Embedded(id) => {
            let loaded = faces.loaded(id)?;
            Some(NoteFace {
                key: FontKey::Embedded(id),
                font: loaded.font.clone(),
                letters: Some(loaded.letters),
                font_use: font_use(Found::Embedded, None),
                embedded_missing: false,
            })
        }
        Choice::Missing => {
            let id = faces.substitute_face(substitute_text(&asked))?;
            named(id, faces, true)
        }
        Choice::Named(id) => named(id, faces, false),
        Choice::SymbolLine => None,
    }
}

/// No face could be had (a bundled face failed to load, which its tests rule out): the string
/// alone.
fn faceless(units: &[u16], glyph_indices: bool) -> Read {
    Read {
        text: plain(units, glyph_indices),
        face: None,
    }
}

/// A text in embedded face `id`: each code looked up as it is, its letter the mirror rule's; glyph
/// indices are the face's glyphs, their letter the cmap backwards.
fn embedded(units: &[u16], glyph_indices: bool, id: usize, faces: &Faces) -> Read {
    let Some((font, letters)) = faces.loaded(id).map(|l| (l.font.clone(), l.letters)) else {
        return faceless(units, glyph_indices);
    };
    let mut r = Reader::new(units.len());
    let codes: Box<dyn Iterator<Item = (u32, usize)>> = if glyph_indices {
        Box::new(units.iter().map(|&u| (u32::from(u), 1)))
    } else {
        Box::new(decoded(units))
    };
    for (value, width) in codes {
        let (glyph, code) = if glyph_indices {
            let glyph = u16::try_from(value).unwrap_or(0);
            (glyph, font.code(glyph, Lookup::Embedded))
        } else {
            r.letter |= is_high(value);
            (font.glyph(value, Lookup::Embedded), Some(value))
        };
        // A glyph id without a code has no letter: U+FFFD *(Claude's call)*.
        match code.map(|code| letter_of(code, letters)) {
            Some(Letter::Char(c)) => r.push(width, glyph, c, None),
            Some(Letter::None(u)) => {
                r.push_none(width, glyph, char::from_u32(u).unwrap_or(REPLACEMENT), None);
            }
            None => r.push_none(width, glyph, REPLACEMENT, None),
        }
    }
    let face = face_of(
        FontKey::Embedded(id),
        font,
        Found::Embedded,
        None,
        FaceFlags::default(),
    );
    r.finish(true, face)
}

/// A text in a face whose embedded font is missing or damaged (spec 0001 §3a): each code's letter
/// by the mirror rule, its table by the codes noted of the face ([`Faces::note_codes`]), drawn from
/// the face's text substitute by its Unicode; no letter (an undefined byte) is the missing glyph,
/// its text U+F000 + the low byte; a glyph index is the missing glyph, its text U+FFFD. `name` is
/// the LOGFONT's as read: [`Faces::note_codes`] leaves its one `@` off.
fn missing_embedded(
    units: &[u16],
    glyph_indices: bool,
    asked: &Asked<'_>,
    name: &[u16],
    faces: &mut Faces,
) -> Read {
    let Some(id) = faces.substitute_face(substitute_text(asked)) else {
        return faceless(units, glyph_indices);
    };
    let letters = (!glyph_indices).then(|| faces.note_codes(name, decoded(units).map(|(v, _)| v)));
    let Some(nf) = faces.named_face(id) else {
        return faceless(units, glyph_indices);
    };
    let font = nf.font.clone();
    let flags = FaceFlags {
        widths_equal: nf.widths_equal,
        embedded_missing: true,
        ..FaceFlags::default()
    };
    let face = face_of(
        FontKey::Named(id),
        font,
        Found::Substitute,
        nf.used.clone(),
        flags,
    );
    let Some(letters) = letters else {
        return Reader::new(units.len())
            .glyph_indices(units)
            .finish(false, face);
    };
    let mut r = Reader::new(units.len());
    for (value, width) in decoded(units) {
        r.letter |= is_high(value);
        match letter_of(value, letters) {
            Letter::Char(c) => {
                let glyph = face.font.glyph(u32::from(c), Lookup::Unicode);
                r.push(width, glyph, c, None);
            }
            Letter::None(u) => {
                r.push_none(width, 0, char::from_u32(u).unwrap_or(REPLACEMENT), None);
            }
        }
    }
    r.finish(true, face)
}

/// A text in named face `id`, a machine's font or a substitute (spec 0001 §3a, "Named fonts"):
/// Unicode text each character's glyph by the Unicode lookup; a symbol font's codes (charset 2, or
/// a font whose only Windows subtable is (3,0)) by [`symbol_codes`].
fn named(
    units: &[u16],
    glyph_indices: bool,
    asked: &Asked<'_>,
    id: usize,
    faces: &mut Faces,
) -> Read {
    let Some(nf) = faces.named_face(id) else {
        return faceless(units, glyph_indices);
    };
    let symbol = asked.charset == SYMBOL_CHARSET || nf.font.is_symbol_font();
    let flags = FaceFlags {
        style_differs: nf.style_differs,
        widths_equal: nf.widths_equal,
        installed: nf.installed(),
        symbol: symbol && !glyph_indices,
        embedded_missing: false,
    };
    let face = face_of(
        FontKey::Named(id),
        nf.font.clone(),
        found_of(nf.from),
        nf.used.clone(),
        flags,
    );
    if glyph_indices {
        return Reader::new(units.len())
            .glyph_indices(units)
            .finish(false, face);
    }
    let mut r = Reader::new(units.len());
    if symbol {
        symbol_codes(&mut r, units, asked, Some(&face.font), faces);
    } else {
        for (value, width) in decoded(units) {
            match char::from_u32(value) {
                Some(c) => r.push(width, face.font.glyph(value, Lookup::Unicode), c, None),
                // A lone surrogate: U+FFFD (spec 0001 §3d).
                None => {
                    let glyph = face.font.glyph(u32::from(REPLACEMENT), Lookup::Unicode);
                    r.push_none(width, glyph, REPLACEMENT, None);
                }
            }
        }
    }
    r.finish(true, face)
}

/// A symbol font that is not found (the substitute table's symbol line, spec 0001 §3a): its codes
/// by the symbol rows, drawn from Liberation Sans in the style asked. `found` is `substitute` when
/// a unit drew from it, else `none` *(Claude's call: per record)*.
fn symbol_line(units: &[u16], glyph_indices: bool, asked: &Asked<'_>, faces: &mut Faces) -> Read {
    let Some(id) = faces.substitute_face(Substitute::symbols(asked.bold, asked.italic)) else {
        return faceless(units, glyph_indices);
    };
    let Some(nf) = faces.named_face(id) else {
        return faceless(units, glyph_indices);
    };
    let flags = FaceFlags {
        symbol: !glyph_indices,
        ..FaceFlags::default()
    };
    let used = nf.used.clone();
    let mut face = face_of(
        FontKey::Named(id),
        nf.font.clone(),
        Found::None,
        None,
        flags,
    );
    if glyph_indices {
        return Reader::new(units.len())
            .glyph_indices(units)
            .finish(false, face);
    }
    let mut r = Reader::new(units.len());
    if symbol_codes(&mut r, units, asked, None, faces) {
        face.found = Found::Substitute;
        face.used = used;
    }
    r.finish(true, face)
}

/// The codes of a symbol font (spec 0001 §3a, "Symbol fonts that are not there", "Which cmap is
/// read"), read into `r`. In a `found` font, a code is its own glyph by the symbol lookup and its
/// text the row's character, else U+F000 + the low byte, except a low byte 20 or 00 to 1F: the
/// space or the control itself, as below; Wingdings 6C and 6E and Monotype Sorts 6C
/// are always the row's character from Liberation Sans. Without a font, every code is its row's
/// character from Liberation Sans if it has it, else the missing glyph with that character as its
/// text; a code with no row is the missing glyph, its text U+F000 + the low byte, except a low byte
/// 20 (a space, its text U+0020) or 00 to 1F (a control, its text U+FFFD by the filter): looked up
/// as itself, it has no box (spec 0001 §3d, none for whitespace or a control). A unit outside 0
/// to FF and F000 to F0FF is no symbol code: the missing glyph, its own character as its text.
/// Whether a unit was drawn from Liberation Sans.
fn symbol_codes(
    r: &mut Reader,
    units: &[u16],
    asked: &Asked<'_>,
    found: Option<&Font>,
    faces: &mut Faces,
) -> bool {
    let mut symbols: Option<Option<usize>> = None;
    let mut drew = false;
    for (value, width) in decoded(units) {
        let Some(unit) = u16::try_from(value)
            .ok()
            .filter(|&u| u <= 0xFF || (0xF000..=0xF0FF).contains(&u))
        else {
            match char::from_u32(value) {
                Some(c) => r.push(width, 0, c, None),
                None => r.push_none(width, 0, REPLACEMENT, None),
            }
            continue;
        };
        let private = char::from_u32(0xF000 + u32::from(unit & 0xFF)).unwrap_or(REPLACEMENT);
        let row = symbol(asked.name, unit);
        if let Some(font) = found.filter(|_| !symbol_always(asked.name, unit)) {
            let glyph = font.glyph(u32::from(unit), Lookup::Symbol);
            match (row, unit.to_le_bytes()[0]) {
                (Some(c), _) => r.push(width, glyph, c, None),
                // A space or a control with no row: its own character, as for a font not found,
                // so that the words around it stay apart *(Claude's call)*.
                (None, low @ 0..=0x20) => r.push(width, glyph, char::from(low), None),
                (None, _) => r.push_none(width, glyph, private, None),
            }
            continue;
        }
        let Some(c) = row else {
            // A space or a control with no row is what GDI draws for it: a blank, no box (§3d).
            match unit.to_le_bytes()[0] {
                low @ 0..=0x20 => r.push(width, 0, char::from(low), None),
                _ => r.push_none(width, 0, private, None),
            }
            continue;
        };
        let id = *symbols.get_or_insert_with(|| {
            faces.substitute_face(Substitute::symbols(asked.bold, asked.italic))
        });
        let glyph = id
            .and_then(|id| faces.named_face(id))
            .map_or(0, |nf| nf.font.glyph(u32::from(c), Lookup::Unicode));
        drew |= glyph != 0;
        // In a found font's text the character is drawn from another font than the text's.
        let font = id.filter(|_| found.is_some()).map(FontKey::Named);
        r.push(width, glyph, c, font);
    }
    drew
}

/// A text record as the builder hands it over: its units, its layout's source and context, its
/// paints.
#[derive(Debug, Clone)]
pub(super) struct Request<'a> {
    /// The UTF-16 units, or glyph ids.
    pub(super) units: &'a [u16],
    pub(super) glyph_indices: bool,
    pub(super) source: Source,
    pub(super) context: Context,
    pub(super) color: Color,
    /// The background of mode 2: the cell box in this colour.
    pub(super) cell: Option<Color>,
    /// `ETO_OPAQUE` with characters: this device box, in this colour; `None` in the box when the
    /// rectangle could not be mapped.
    pub(super) boxed: Option<(Color, Option<[f64; 4]>)>,
    /// The record's own bounds (rclBounds), the area of an unsupported text whose cell is not known
    /// (spec 0001 §5: the area "when that can be known").
    pub(super) area: Option<[i64; 4]>,
}

/// Why a text record is not drawn here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Unsupported, with the box when it is known.
    Unsupported(Option<[i64; 4]>),
    /// Draws nothing.
    Empty,
}

/// A number of the record fails (spec 0001 §3d, "Numbers"): unsupported, `area` null.
const NUMBER: Outcome = Outcome::Unsupported(None);

/// What a text record's unkeyed kinds are (spec 0001 §3a's table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct TextNotes {
    pub(super) layout: Notes,
    pub(super) color: bool,
    pub(super) opaque: bool,
    pub(super) letter: bool,
    pub(super) glyph_index: bool,
    /// Without Dx, at advances not the named font's own: `no-advances`.
    pub(super) no_advances: bool,
    /// Align top at a substitute's ascent: `align-top`.
    pub(super) align_top: bool,
    /// A style differs, underline, strike-out, a leading `@`: `font-style`.
    pub(super) font_style: bool,
    /// `embedded-font-missing`.
    pub(super) embedded_missing: bool,
    /// `symbol`.
    pub(super) symbol: bool,
}

impl TextNotes {
    /// The kinds a text's face and LOGFONT give (spec 0001 §3a's table), for a record with or
    /// without Dx and its align. A face drawn at its own metrics (embedded, or the named font
    /// installed) is exact; a substitute of equal widths is exact for the advances only.
    fn of_face(face: &Face, spec: &FontSpec, has_dx: bool, align: u32) -> TextNotes {
        let f = face.flags;
        let own = face.is_embedded() || f.installed;
        TextNotes {
            no_advances: !has_dx && !own && !f.widths_equal,
            align_top: align & TA_BASELINE == 0 && !own,
            font_style: f.style_differs || spec.underline || spec.strike_out || spec.at_sign(),
            embedded_missing: f.embedded_missing,
            symbol: f.symbol,
            ..TextNotes::default()
        }
    }
}

/// A text record built: its shapes (the background, then the missing glyphs' boxes), its runs, its
/// box and what the report counts of it.
#[derive(Debug, Clone)]
pub(super) struct Built {
    pub(super) shapes: Vec<Shape>,
    pub(super) texts: Vec<Text>,
    pub(super) area: Option<[i64; 4]>,
    pub(super) notes: TextNotes,
    pub(super) no_unicode: u64,
    pub(super) missing: u64,
    /// The font its glyphs are drawn in; `None` when they draw nothing.
    pub(super) font: Option<FontUse>,
    /// Laid out at its fonts' advances, without Dx ([`TextFacts::no_advances`]).
    ///
    /// [`TextFacts::no_advances`]: super::list::TextFacts::no_advances
    pub(super) font_advances: bool,
}

/// The index of the font of `key` among the page's fonts, added when new.
fn page_font(fonts: &mut Vec<PageFont>, key: FontKey, font: Option<&Font>) -> Option<usize> {
    if let Some(i) = fonts.iter().position(|f| f.key == key) {
        return Some(i);
    }
    fonts.push(PageFont {
        key,
        font: font?.clone(),
    });
    Some(fonts.len() - 1)
}

/// A filled shape of `path`.
fn fill(path: Path, color: Rgb, rule: Rule) -> Shape {
    Shape {
        path,
        paint: Paint::Fill(color, rule),
    }
}

/// The box of `b` as a path, `None` when a number fails.
fn box_path([l, t, r, b]: [f64; 4], bound: f64) -> Option<Path> {
    quad([(l, t), (r, t), (r, b), (l, b)], bound)
}

/// The smallest box holding both.
fn union(a: Option<[i64; 4]>, b: Option<[i64; 4]>) -> Option<[i64; 4]> {
    match (a, b) {
        (Some([al, at, ar, ab]), Some([bl, bt, br, bb])) => {
            Some([al.min(bl), at.min(bt), ar.max(br), ab.max(bb)])
        }
        (a, None) => a,
        (None, b) => b,
    }
}

/// The Dx of `dx` (one a unit) summed a glyph of `chars`: a surrogate pair's advance is its two Dx
/// (spec 0001 §3d). `None` when they are not one a unit or a sum overflows.
fn merged(dx: &[i32], chars: &[Char]) -> Option<Vec<i32>> {
    let mut it = dx.iter();
    let mut out = Vec::with_capacity(chars.len());
    for ch in chars {
        let mut sum = 0i32;
        for _ in 0..ch.units {
            sum = sum.checked_add(*it.next()?)?;
        }
        out.push(sum);
    }
    it.next().is_none().then_some(out)
}

/// Builds the text of `req`, read as `face` in the selected font `spec` (spec 0001 §3a "Text",
/// MDI-FORMAT §3.5): the layout, the runs, the background and the missing glyphs' boxes. The fonts
/// the runs name are added to `fonts`. Every run is checked as the writer checks it
/// ([`crate::pdf::takes`]), so nothing listed makes the writer fail.
pub(super) fn build(
    req: &Request<'_>,
    spec: &FontSpec,
    face: &Face,
    faces: &mut Faces,
    fonts: &mut Vec<PageFont>,
) -> Result<Built, Outcome> {
    let font = &face.font;
    let source = match req.source.dx.as_deref() {
        Some(dx) if dx.len() != req.units.len() => return Err(Outcome::Unsupported(req.area)),
        Some(dx) => Source {
            dx: Some(merged(dx, &face.chars).ok_or(NUMBER)?),
            ems: None,
            ..req.source.clone()
        },
        None => Source {
            dx: None,
            ems: Some(ems(face, faces)),
            ..req.source.clone()
        },
    };
    let font_advances = source.dx.is_none();
    let m = Metrics {
        units_per_em: f64::from(font.units_per_em()),
        ascent: f64::from(font.ascent()),
        descent: f64::from(font.descent()),
    };
    let ctx = &req.context;
    let layout = lay_out(&source, face.chars.len(), spec, m, ctx).map_err(|f| match f {
        Fault::Unsupported => Outcome::Unsupported(req.area),
        Fault::Number => NUMBER,
    })?;
    let (cell, cell_area) = layout.cell(m, ctx.bound).ok_or(NUMBER)?;
    // The box drawn: the background's, then the glyphs' cell when they draw.
    let mut area = None;
    let mut notes = TextNotes {
        layout: layout.notes,
        color: req.color.unkeyed,
        glyph_index: req.glyph_indices,
        letter: face.letter,
        ..TextNotes::of_face(face, spec, !font_advances, source.align)
    };
    let mut shapes = Vec::new();
    // The background first: the record's box, then the cell (MDI-FORMAT §3.5) *(Claude's call)*.
    if let Some((color, boxed)) = req.boxed {
        let b = boxed.ok_or(NUMBER)?;
        let path = box_path(b, ctx.bound).ok_or(NUMBER)?;
        area = union(area, path.bounds());
        shapes.push(fill(path, color.rgb, Rule::NonZero));
        notes.opaque = true;
        notes.color |= color.unkeyed;
    }
    // The cell has the size's height: none when the size is 0.
    if let Some(color) = req.cell.filter(|_| number(layout.size) != Some(0.0)) {
        area = union(area, Some(cell_area));
        shapes.push(fill(cell, color.rgb, Rule::NonZero));
        notes.opaque = true;
        notes.color |= color.unkeyed;
    }
    // Glyphs that draw nothing (spec 0001 §3d): the background alone; the record is `empty` only
    // when it has none (re-check NEW-1).
    if !layout.glyphs_draw {
        if shapes.is_empty() {
            return Err(Outcome::Empty);
        }
        return Ok(Built {
            shapes,
            texts: Vec::new(),
            area,
            notes,
            no_unicode: 0,
            missing: 0,
            font: None,
            font_advances,
        });
    }
    let area = union(area, Some(cell_area));
    let own = page_font(fonts, face.key, Some(font)).ok_or(Outcome::Unsupported(area))?;
    let mut picks = Vec::with_capacity(face.chars.len());
    let mut missing = 0u64;
    // Each blank font's index among the page's, found once a record, not once a missing glyph
    // (re-check: `page_font` scans the page's fonts). At most 17 blank fonts (spec 0001 §3d).
    let mut blanks: Vec<(usize, usize)> = Vec::new();
    // The other fonts a character names (a symbol row's Liberation Sans): key, index, glyphs.
    let mut others: Vec<(FontKey, usize, u16)> = Vec::new();
    // The pen before each glyph, a running sum (review-text-build F3).
    let mut pen = 0.0;
    for (ch, &advance) in face.chars.iter().zip(&layout.advances) {
        let (index, glyphs) = match ch.font.filter(|&k| k != face.key) {
            None => (own, font.glyphs()),
            Some(key) => match others.iter().find(|&&(k, ..)| k == key) {
                Some(&(_, i, n)) => (i, n),
                None => {
                    let other = font_of(key, faces);
                    let n = other.map_or(0, Font::glyphs);
                    let i = page_font(fonts, key, other).ok_or(Outcome::Unsupported(area))?;
                    others.push((key, i, n));
                    (i, n)
                }
            },
        };
        let pick = if ch.glyph != 0 && ch.glyph < glyphs {
            Pick {
                font: index,
                id: ch.glyph,
                text: ch.text,
            }
        } else {
            // The missing glyph (spec 0001 §3d): its box in the text's colour, none for whitespace
            // or a control as looked up before the filter; the character in the blank font.
            missing += 1;
            if !ch.looked.is_whitespace() && !ch.looked.is_control() {
                let frame = layout.missing_box(pen, ctx.bound).ok_or(NUMBER)?;
                shapes.push(fill(frame, req.color.rgb, Rule::EvenOdd));
            }
            let (n, id) = faces.blank(ch.text).ok_or(Outcome::Unsupported(area))?;
            let font = match blanks.iter().find(|&&(k, _)| k == n) {
                Some(&(_, i)) => i,
                None => {
                    let i = page_font(fonts, FontKey::Blank(n), faces.blank_font(n))
                        .ok_or(Outcome::Unsupported(area))?;
                    blanks.push((n, i));
                    i
                }
            };
            Pick {
                font,
                id,
                text: ch.text,
            }
        };
        picks.push(pick);
        pen += advance;
    }
    let texts = layout.runs(&picks, req.color.rgb);
    // The writer's own check on each run as it will get it (rounded): one function, so the two
    // cannot drift (review-text-writer F1).
    if !texts.iter().all(|t| crate::pdf::takes(t, fonts, &ctx.cm)) {
        return Err(NUMBER);
    }
    Ok(Built {
        shapes,
        texts,
        area,
        notes,
        no_unicode: face.no_unicode,
        missing,
        font: Some(FontUse {
            face: spec.face().to_vec(),
            bold: spec.weight >= 600,
            italic: spec.italic,
            found: face.found,
            used: face.used.as_deref().map(FontUse::used_name),
        }),
        font_advances,
    })
}

/// A missing glyph's advance without Dx, in ems (spec 0001 §3d).
const MISSING_EMS: f64 = 0.5;

/// Each glyph's advance in ems of the font it is drawn from (its own, else the text's): the
/// font's unrounded `hmtx` advance over its unitsPerEm; a glyph the font lacks (0, or past
/// numGlyphs, as [`build`] tells the missing glyph) is [`MISSING_EMS`]. One a char, so as many as
/// the text has glyphs (capped with its units by the builder).
fn ems(face: &Face, faces: &Faces) -> Vec<f64> {
    face.chars
        .iter()
        .map(|ch| {
            let font = match ch.font.filter(|&k| k != face.key) {
                None => Some(&face.font),
                Some(key) => font_of(key, faces),
            };
            font.filter(|_| ch.glyph != 0)
                .and_then(|f| {
                    let upem = f64::from(f.units_per_em());
                    let adv = f64::from(f.advance(ch.glyph)?);
                    (upem > 0.0).then(|| adv / upem)
                })
                .unwrap_or(MISSING_EMS)
        })
        .collect()
}

/// The font of `key` in `faces`.
fn font_of(key: FontKey, faces: &Faces) -> Option<&Font> {
    match key {
        FontKey::Embedded(id) => faces.loaded(id).map(|l| &l.font),
        FontKey::Named(id) => faces.named_face(id).map(|n| &n.font),
        FontKey::Blank(n) => faces.blank_font(n),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use crate::emf::LogFont;

    const M: Metrics = Metrics {
        units_per_em: 1000.0,
        ascent: 900.0,
        descent: 300.0,
    };

    fn spec(height: i32, width: i32, escapement: i32) -> FontSpec {
        let face = [0u8; 64];
        FontSpec::of(&LogFont {
            height,
            width,
            escapement,
            orientation: escapement,
            weight: 400,
            italic: 0,
            underline: 0,
            strike_out: 0,
            charset: 1,
            out_precision: 0,
            clip_precision: 128,
            quality: 0,
            pitch_and_family: 0,
            face: &face,
        })
    }

    fn ctx(scale: (f64, f64)) -> Context {
        Context {
            map: Affine([scale.0, 0.0, 0.0, scale.1, 0.0, 0.0]),
            bound: 100_000.0,
            current: (7.0, 9.0),
            points_per_pixel: 0.24,
            map_mode_8: true,
            cm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }

    fn src(align: u32, dx: &[i32]) -> Source {
        Source {
            reference: (100.0, 200.0),
            align,
            dx: Some(dx.to_vec()),
            ems: None,
            small: false,
        }
    }

    #[test]
    fn a_negative_height_is_the_em_times_the_y_scale() {
        let l = lay_out(
            &src(0x18, &[10, 20]),
            2,
            &spec(-40, 0, 0),
            M,
            &ctx((1.0, 1.0)),
        )
        .unwrap();
        assert_eq!(l.size, 40.0);
        assert_eq!(l.origin, (100.0, 200.0));
        assert_eq!(l.advances, vec![10.0, 20.0]);
        assert_eq!(l.notes, Notes::default());
        let l = lay_out(&src(0x18, &[10]), 1, &spec(-40, 0, 0), M, &ctx((0.5, 0.25))).unwrap();
        assert_eq!((l.size, l.advances[0], l.stretch), (10.0, 5.0, 2.0));
        assert_eq!(l.origin, (50.0, 50.0));
        // Through the runs: the advance in the run's own x, the stretch in the axes
        // (review-text-tests 8).
        let pick = Pick {
            font: 0,
            id: 1,
            text: 'A',
        };
        let runs = l.runs(&[pick], Rgb::default());
        assert_eq!(runs[0].glyphs[0].advance, 2.5);
        assert_eq!(runs[0].axes, Some([2.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn a_positive_height_is_the_cell_and_0_is_twelve_points() {
        // 120 × 1000 / 1200: not the 50 of a height of 0 (review-text-tests 8).
        let l = lay_out(&src(0x18, &[1]), 1, &spec(120, 0, 0), M, &ctx((1.0, 1.0))).unwrap();
        assert_eq!(l.size, 100.0);
        assert!(l.notes.font_size);
        let l = lay_out(&src(0x18, &[1]), 1, &spec(0, 0, 0), M, &ctx((1.0, 1.0))).unwrap();
        assert_eq!(l.size, 50.0);
        assert!(l.notes.font_size);
    }

    #[test]
    fn a_negative_size_is_unsupported_and_one_under_1e_6_draws_no_glyph() {
        // review-text-build F9: ascent + descent under 0 makes a positive height negative.
        let flipped = Metrics {
            units_per_em: 1000.0,
            ascent: -500.0,
            descent: 100.0,
        };
        let c = ctx((1.0, 1.0));
        let s = src(0x18, &[1]);
        assert_eq!(
            lay_out(&s, 1, &spec(12, 0, 0), flipped, &c),
            Err(Fault::Unsupported)
        );
        // 1e-7 px an em is 0 to the writer (spec 0001 §3d): laid out, as its background still
        // draws (re-check NEW-1); 1e-4 px is not 0, and draws (re-check NEW-2).
        let none = ctx((1e-8, 1e-8));
        let l = lay_out(&s, 1, &spec(-10, 0, 0), M, &none).unwrap();
        assert!(!l.glyphs_draw);
        let tiny = ctx((1e-5, 1e-5));
        let l = lay_out(&s, 1, &spec(-10, 0, 0), M, &tiny).unwrap();
        assert!(l.glyphs_draw);
    }

    #[test]
    fn align_top_drops_the_baseline_by_the_rounded_ascent() {
        // 900 × 33 / 1000 = 29.7: 30 pixels.
        let l = lay_out(&src(0, &[1]), 1, &spec(-33, 0, 0), M, &ctx((1.0, 1.0))).unwrap();
        assert_eq!(l.origin, (100.0, 230.0));
    }

    #[test]
    fn update_cp_starts_at_the_current_point_and_moves_it_by_the_advances() {
        let l = lay_out(
            &src(0x19, &[3, 4]),
            2,
            &spec(-10, 0, 0),
            M,
            &ctx((2.0, 2.0)),
        )
        .unwrap();
        assert_eq!(l.origin, (14.0, 18.0));
        assert_eq!(moved((7.0, 9.0), Some(&[3, 4]), 2, 0), Some((14.0, 9.0)));
        // Up the page at 90 degrees; unknown advances (none, or two a unit) do not move it.
        assert_eq!(moved((7.0, 9.0), Some(&[3, 4]), 2, 900), Some((7.0, 2.0)));
        assert_eq!(moved((7.0, 9.0), None, 2, 0), None);
        assert_eq!(moved((7.0, 9.0), Some(&[3, 0, 4, 0]), 2, 0), None);
    }

    #[test]
    fn other_aligns_turned_maps_and_mirrors_are_unsupported() {
        for align in [2, 6, 8, 0x100] {
            assert_eq!(
                lay_out(&src(align, &[1]), 1, &spec(-10, 0, 0), M, &ctx((1.0, 1.0))),
                Err(Fault::Unsupported)
            );
        }
        for scale in [(-1.0, 1.0), (1.0, -1.0)] {
            assert_eq!(
                lay_out(&src(0x18, &[1]), 1, &spec(-10, 0, 0), M, &ctx(scale)),
                Err(Fault::Unsupported)
            );
        }
        let mut turned = ctx((1.0, 1.0));
        turned.map.0[1] = 0.5;
        assert_eq!(
            lay_out(&src(0x18, &[1]), 1, &spec(-10, 0, 0), M, &turned),
            Err(Fault::Unsupported)
        );
    }

    #[test]
    fn dx_must_be_one_a_unit_and_numbers_within_the_bound() {
        let c = ctx((1.0, 1.0));
        let f = spec(-10, 0, 0);
        assert_eq!(
            lay_out(&src(0x18, &[1]), 2, &f, M, &c),
            Err(Fault::Unsupported)
        );
        let mut none = src(0x18, &[]);
        none.dx = None;
        assert_eq!(lay_out(&none, 0, &f, M, &c), Err(Fault::Unsupported));
        assert_eq!(
            lay_out(&src(0x18, &[i32::MAX]), 1, &f, M, &c),
            Err(Fault::Number)
        );
        assert_eq!(
            lay_out(&src(0x18, &[1]), 1, &spec(-200_000, 0, 0), M, &c),
            Err(Fault::Number)
        );
    }

    #[test]
    fn notes_width_and_smalltextout_under_map_mode_8() {
        let mut s = src(0x18, &[1]);
        s.small = true;
        let l = lay_out(&s, 1, &spec(-10, 5, 0), M, &ctx((1.0, 1.0))).unwrap();
        assert!(l.notes.font_width && l.notes.text_scale && !l.notes.font_size);
        let mut c = ctx((1.0, 1.0));
        c.map_mode_8 = false;
        let l = lay_out(&s, 1, &spec(-10, 0, 0), M, &c).unwrap();
        assert!(!l.notes.text_scale && !l.notes.font_width);
    }

    #[test]
    fn escapement_turns_the_baseline_counter_clockwise() {
        let l = lay_out(&src(0, &[10]), 1, &spec(-10, 0, 900), M, &ctx((1.0, 1.0))).unwrap();
        assert_eq!((l.along, l.down), ((0.0, -1.0), (1.0, 0.0)));
        // Align top: the baseline 9 pixels right of the reference, the text going up.
        assert_eq!(l.origin, (109.0, 200.0));
        let runs = l.runs(
            &[Pick {
                font: 0,
                id: 3,
                text: 'a',
            }],
            Rgb::default(),
        );
        assert_eq!(runs[0].axes, Some([0.0, -1.0, 1.0, 0.0]));
        // 45 degrees (review-text-tests 8): the baseline up and right, the axes the turn alone,
        // and TA_UPDATECP moves by the Dx along it.
        let l = lay_out(
            &src(0x18, &[10]),
            1,
            &spec(-10, 0, 450),
            M,
            &ctx((1.0, 1.0)),
        )
        .unwrap();
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!((l.along.0 - h).abs() < 1e-12 && (l.along.1 + h).abs() < 1e-12);
        let pick = Pick {
            font: 0,
            id: 3,
            text: 'a',
        };
        let axes = l.runs(&[pick], Rgb::default())[0].axes.unwrap();
        let want = [h, -h, h, h].map(|v| v as f32);
        assert_eq!(axes, want);
        let (x, y) = moved((7.0, 9.0), Some(&[10]), 1, 450).unwrap();
        assert!((x - (7.0 + 10.0 * h)).abs() < 1e-9 && (y - (9.0 - 10.0 * h)).abs() < 1e-9);
    }

    #[test]
    fn runs_split_at_a_font_change_each_at_its_first_glyph() {
        let l = lay_out(
            &src(0x18, &[10, 20, 30]),
            3,
            &spec(-10, 0, 0),
            M,
            &ctx((1.0, 1.0)),
        )
        .unwrap();
        let p = |font, id| Pick {
            font,
            id,
            text: 'x',
        };
        let runs = l.runs(&[p(0, 1), p(1, 1), p(1, 2)], Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].origin, Pt { x: 100.0, y: 200.0 });
        assert_eq!(runs[1].origin, Pt { x: 110.0, y: 200.0 });
        assert_eq!(runs[1].glyphs.len(), 2);
        assert_eq!(runs[1].glyphs[1].advance, 30.0);
        assert_eq!((runs[0].axes, runs[0].size), (None, 10.0));
        assert_eq!(runs[0].color, Rgb { r: 1, g: 2, b: 3 });
    }

    #[test]
    fn a_long_text_is_several_runs() {
        let n = MAX_RUN_GLYPHS + 1;
        let l = lay_out(
            &src(0x18, &vec![1; n]),
            n,
            &spec(-10, 0, 0),
            M,
            &ctx((1.0, 1.0)),
        )
        .unwrap();
        let picks = vec![
            Pick {
                font: 0,
                id: 1,
                text: 'x',
            };
            n
        ];
        let runs = l.runs(&picks, Rgb::default());
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[1].glyphs.len(), 1);
        assert_eq!(runs[1].origin.x, 100.0 + MAX_RUN_GLYPHS as f32);
    }

    #[test]
    fn the_cell_and_the_missing_box() {
        let l = lay_out(
            &src(0x18, &[10, 10]),
            2,
            &spec(-100, 0, 0),
            M,
            &ctx((1.0, 1.0)),
        )
        .unwrap();
        let (path, area) = l.cell(M, 100_000.0).unwrap();
        assert_eq!(area, [100, 110, 120, 230]);
        assert_eq!(path.0.len(), 5);
        let b = l.missing_box(10.0, 100_000.0).unwrap();
        assert_eq!(b.bounds(), Some([115, 130, 155, 200]));
        assert_eq!(b.0.len(), 10);
    }

    fn named(face: &str) -> FontSpec {
        let mut bytes = [0u8; 64];
        for (i, u) in face.encode_utf16().enumerate() {
            bytes[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        let mut s = FontSpec::of(&LogFont {
            height: -40,
            width: 0,
            escapement: 0,
            orientation: 0,
            weight: 400,
            italic: 0,
            underline: 0,
            strike_out: 0,
            charset: 1,
            out_precision: 0,
            clip_precision: 128,
            quality: 0,
            pitch_and_family: 0,
            face: &bytes,
        });
        s.height = -40;
        s
    }

    fn request<'a>(units: &'a [u16], dx: Option<Vec<i32>>) -> Request<'a> {
        Request {
            units,
            glyph_indices: false,
            source: Source {
                dx,
                ..src(0x18, &[])
            },
            context: ctx((1.0, 1.0)),
            color: Color::default(),
            cell: None,
            boxed: None,
            area: None,
        }
    }

    fn faces() -> Faces {
        let a: Vec<u16> = "A".encode_utf16().collect();
        Faces::of_fonts(vec![(
            a,
            crate::font::face_font(&[(0xF0DF, 1), (0xF0A0, 2)]),
        )])
    }

    #[test]
    fn an_embedded_text_is_its_glyphs_and_a_missing_one_the_blank_fonts_with_its_box() {
        let mut faces = faces();
        let mut fonts = Vec::new();
        // 'A' (F0DF) has glyph 1; 'B' (F0DE) has none.
        let units = [0xF0DF, 0xF0DE];
        let req = request(&units, Some(vec![10, 20]));
        let (text, b) = read_and_build(&req, "A", &mut faces, &mut fonts);
        let b = b.unwrap();
        assert_eq!(text.as_deref(), Some("AB"));
        assert_eq!((b.missing, b.no_unicode), (1, 0));
        assert_eq!(b.shapes.len(), 1);
        assert_eq!(b.texts.len(), 2);
        assert_eq!(b.texts[0].glyphs[0].id, 1);
        assert_eq!(b.texts[1].origin, Pt { x: 110.0, y: 200.0 });
        let keys: Vec<FontKey> = fonts.iter().map(|f| f.key).collect();
        assert_eq!(keys, [FontKey::Embedded(0), FontKey::Blank(0)]);
        assert!(!b.notes.letter && !b.notes.opaque);
        // A high byte (b 0x80, F0A0) is reported `letter`.
        let units = [0xF0A0];
        let req = request(&units, Some(vec![10]));
        let b = read_and_build(&req, "A", &mut faces, &mut fonts).1.unwrap();
        assert!(b.notes.letter);
        assert_eq!(fonts.len(), 2);
    }

    /// The record of `req` read and built in face `face`, which must be embedded.
    fn read_and_build(
        req: &Request<'_>,
        face: &str,
        faces: &mut Faces,
        fonts: &mut Vec<PageFont>,
    ) -> (Option<String>, Result<Built, Outcome>) {
        let spec = named(face);
        let r = read(req.units, req.glyph_indices, Some(&spec), faces);
        let built = build(req, &spec, r.face.as_ref().unwrap(), faces, fonts);
        (r.text, built)
    }

    #[test]
    fn an_embedded_text_without_dx_is_drawn_at_its_own_advances() {
        let mut faces = faces();
        let mut fonts = Vec::new();
        // 'A' (F0DF) is glyph 1; 'B' (F0DE) the missing glyph, half an em.
        let units = [0xF0DF, 0xF0DE];
        let req = request(&units, None);
        let b = read_and_build(&req, "A", &mut faces, &mut fonts).1.unwrap();
        let font = &faces.loaded(0).unwrap().font;
        let em = f64::from(font.advance(1).unwrap()) / f64::from(font.units_per_em());
        assert!(b.font_advances);
        assert_eq!(b.texts[0].glyphs[0].advance, (40.0 * em) as f32);
        assert_eq!(b.texts[1].origin.x, coord(100.0 + 40.0 * em));
        assert_eq!(b.texts[1].glyphs[0].advance, 20.0);
        // An embedded face is the named font's own: exact.
        assert!(!b.notes.no_advances && !b.notes.align_top);
        let units = [0xF0DF];
        let mut req = request(&units, Some(vec![10]));
        req.boxed = Some((Color::default(), None));
        let mut fonts = Vec::new();
        let bad = read_and_build(&req, "A", &mut faces, &mut fonts).1;
        // A number failing: `area` null (spec 0001 §3d).
        assert_eq!(bad.err(), Some(Outcome::Unsupported(None)));
        assert!(fonts.len() <= 1);
    }

    /// Face `face` asked with `charset` and clip precision `clip`.
    fn asking(face: &str, charset: u8, clip: u8) -> FontSpec {
        let mut s = named(face);
        s.charset = charset;
        s.clip_precision = clip;
        s
    }

    /// Each glyph's id, and the text.
    fn glyphs_of(r: &Read) -> Vec<u16> {
        r.face
            .as_ref()
            .unwrap()
            .chars
            .iter()
            .map(|c| c.glyph)
            .collect()
    }

    fn texts_of(r: &Read) -> String {
        r.face
            .as_ref()
            .unwrap()
            .chars
            .iter()
            .map(|c| c.text)
            .collect()
    }

    #[test]
    fn a_stock_font_is_arial_in_its_substitute_of_equal_widths() {
        let mut faces = faces();
        let units = [0x41, 0xF0DF];
        let r = read(&units, false, None, &mut faces);
        assert_eq!(r.text.as_deref(), Some("A\u{F0DF}"));
        let face = r.face.as_ref().unwrap();
        assert!(matches!(face.key, FontKey::Named(_)));
        assert!(!face.is_embedded());
        assert_eq!(face.found, Found::Substitute);
        assert_eq!(face.used.as_deref(), Some("Liberation Sans"));
        assert!(face.flags.widths_equal && !face.flags.installed && !face.flags.symbol);
        let g = glyphs_of(&r);
        // 'A' is Liberation's; a private-use code is the missing glyph.
        assert!(g[0] != 0 && g[1] == 0, "{g:?}");
        assert_eq!(face.no_unicode, 0);
    }

    #[test]
    fn a_named_font_not_found_is_its_substitutes_unicode_text() {
        let mut faces = faces();
        // A lone surrogate is U+FFFD, counted.
        let units = [0x48, 0x69, 0xD800];
        let r = read(
            &units,
            false,
            Some(&asking("Courier New", 0, 0)),
            &mut faces,
        );
        let face = r.face.as_ref().unwrap();
        assert_eq!(face.used.as_deref(), Some("Liberation Mono"));
        assert!(face.flags.widths_equal && !face.flags.embedded_missing);
        assert_eq!(r.text.as_deref(), Some("Hi\u{FFFD}"));
        assert_eq!(face.no_unicode, 1);
        assert!(glyphs_of(&r)[..2].iter().all(|&g| g != 0));
        // A name of no listed width is a substitute all the same, its widths not equal.
        let r = read(&units, false, Some(&asking("Z", 0, 0)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert_eq!(face.used.as_deref(), Some("Liberation Sans"));
        assert!(!face.flags.widths_equal);
        // Glyph indices: each the missing glyph, text U+FFFD, no string (spec 0001 §3a, Tahoma).
        let r = read(&[5, 6], true, Some(&asking("Tahoma", 0, 0)), &mut faces);
        assert_eq!(r.text, None);
        assert_eq!(glyphs_of(&r), [0, 0]);
        assert_eq!(texts_of(&r), "\u{FFFD}\u{FFFD}");
        assert_eq!(r.face.as_ref().unwrap().no_unicode, 2);
    }

    #[test]
    fn a_missing_embedded_face_is_its_letters_in_a_substitute() {
        let mut faces = faces();
        // Clip precision 128 asks for an embedded font; "Z" is not in the tag. F0DF is 'A', F0A0
        // byte 0x80 (Windows-1252 €), F09F byte 0x81 (no letter), 0x42 its own letter.
        let units = [0xF0DF, 0xF0A0, 0xF09F, 0x42];
        let r = read(&units, false, Some(&asking("Z", 1, 128)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert!(face.flags.embedded_missing);
        assert!(matches!(face.key, FontKey::Named(_)));
        assert_eq!(face.found, Found::Substitute);
        assert_eq!(face.used.as_deref(), Some("Liberation Sans"));
        assert_eq!(r.text.as_deref(), Some("A\u{20AC}\u{F09F}B"));
        assert!(face.letter);
        assert_eq!(face.no_unicode, 1);
        let g = glyphs_of(&r);
        assert!(g[0] != 0 && g[1] != 0 && g[2] == 0 && g[3] != 0, "{g:?}");
        // The table follows the codes noted of the face: F057 (byte 0xC9) and none of 0x80 to
        // 0x9F make it Mac Roman, so byte 0xC1 (F05F) is ¡ in a later record, `@` left off.
        let r = read(&[0xF057], false, Some(&asking("Q", 1, 128)), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{2026}"));
        let r = read(&[0xF05F], false, Some(&asking("@Q", 1, 128)), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{A1}"));
        // Z met byte 0x80: Windows-1252, where 0xC9 is É.
        let r = read(&[0xF057], false, Some(&asking("Z", 1, 128)), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{C9}"));
        // A glyph index has no letter: the missing glyph, U+FFFD, no string.
        let r = read(&[7], true, Some(&asking("Z", 1, 128)), &mut faces);
        assert_eq!(glyphs_of(&r), [0]);
        assert_eq!(r.text, None);
    }

    #[test]
    fn a_face_named_with_two_at_signs_is_not_the_face_with_none() {
        // Review MINOR 4: one `@` is left off, once, for the codes noted too. "@@Q" is face "@Q";
        // its byte 0x80 (Windows-1252 only) must not make "Q" Windows-1252.
        let mut faces = faces();
        let r = read(&[0xF0A0], false, Some(&asking("@@Q", 1, 128)), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{20AC}"));
        let r = read(&[0xF057], false, Some(&asking("Q", 1, 128)), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{2026}"));
        let r = read(&[0xF057], false, Some(&asking("@Q", 1, 128)), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{2026}"));
    }

    #[test]
    fn past_4096_fonts_asked_a_text_of_an_embedded_face_is_drawn_in_it() {
        // Review MAJOR 2: neither drawn in a substitute nor told `embedded-font-missing`.
        let e: Vec<u16> = "E".encode_utf16().collect();
        let mut faces = Faces::of_fonts(vec![(e, crate::font::face_font(&[(0xF0DF, 1)]))]);
        for i in 0..=crate::limits::MAX_FACE_NAMES {
            let name = format!("F{i}");
            assert!(
                read(&[0x41], false, Some(&asking(&name, 0, 0)), &mut faces)
                    .face
                    .is_some()
            );
        }
        let r = read(&[0xF0DF], false, Some(&asking("E", 0, 0)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert!(face.is_embedded() && !face.flags.embedded_missing);
        assert_eq!(glyphs_of(&r), [1]);
        // A name not in the tag, past the cap, asking an embedded font, is missing as before it.
        let r = read(&[0xF0DF], false, Some(&asking("Z", 1, 128)), &mut faces);
        assert!(r.face.as_ref().unwrap().flags.embedded_missing);
        assert_eq!(r.text.as_deref(), Some("A"));
    }

    #[test]
    fn a_face_the_tag_has_but_refuses_is_missing_whatever_its_logfont() {
        let z: Vec<u16> = "Z".encode_utf16().collect();
        let mut faces = Faces::of_fonts(vec![(z, vec![0u8; 12])]);
        let r = read(&[0xF0DF], false, Some(&asking("Z", 0, 0)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert!(face.flags.embedded_missing);
        assert_eq!(r.text.as_deref(), Some("A"));
        // Not in the tag and asking no embedded font: a named font.
        let r = read(&[0xF0DF], false, Some(&asking("Y", 0, 0)), &mut faces);
        assert!(!r.face.as_ref().unwrap().flags.embedded_missing);
        assert_eq!(r.text.as_deref(), Some("\u{F0DF}"));
        // A symbol font asking for an embedded one is still a symbol font.
        let r = read(
            &[0x6C],
            false,
            Some(&asking("Wingdings", 2, 128)),
            &mut faces,
        );
        let face = r.face.as_ref().unwrap();
        assert!(face.flags.symbol && !face.flags.embedded_missing);
    }

    #[test]
    fn a_symbol_font_not_found_is_drawn_by_its_rows() {
        let mut faces = faces();
        // 6C, F06E: the bullet and square; 8C a row Liberation lacks; 41 no row; 2022 no symbol
        // code.
        let units = [0x6C, 0xF06E, 0x8C, 0x41, 0x2022];
        let r = read(&units, false, Some(&asking("Wingdings", 2, 0)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert!(face.flags.symbol);
        assert_eq!(face.found, Found::Substitute);
        assert_eq!(face.used.as_deref(), Some("Liberation Sans"));
        assert_eq!(
            r.text.as_deref(),
            Some("\u{25CF}\u{25A0}\u{278A}\u{F041}\u{2022}")
        );
        let g = glyphs_of(&r);
        assert!(g[0] != 0 && g[1] != 0, "{g:?}");
        assert_eq!(g[2..], [0, 0, 0]);
        assert_eq!(face.no_unicode, 1);
        assert!(face.chars.iter().all(|c| c.font.is_none()));
        // A font of the symbol line with no row: every code the missing glyph, `found` none.
        let r = read(&[0x41], false, Some(&asking("Marlett", 2, 0)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert_eq!((face.found, face.used.as_deref()), (Found::None, None));
        assert_eq!(r.text.as_deref(), Some("\u{F041}"));
        // Bold and italic draw from that style of Liberation Sans.
        let mut bold = asking("Wingdings", 2, 0);
        bold.weight = 700;
        let r = read(&[0x6C], false, Some(&bold), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert_eq!(face.used.as_deref(), Some("Liberation Sans Bold"));
    }

    #[test]
    fn a_space_tab_or_cr_of_a_symbol_font_with_no_row_is_blank_not_a_box() {
        let mut faces = faces();
        let mut fonts = Vec::new();
        // Wingdings has no row for 20 or F020: two blanks between the bullets, no box.
        let units = [0x6C, 0x20, 0x6C, 0xF020];
        let spec = asking("Wingdings", 2, 0);
        let r = read(&units, false, Some(&spec), &mut faces);
        assert_eq!(r.text.as_deref(), Some("\u{25CF} \u{25CF} "));
        let (req, face) = (request(&units, Some(vec![10; 4])), r.face.unwrap());
        let b = build(&req, &spec, &face, &mut faces, &mut fonts).unwrap();
        assert_eq!((b.missing, b.no_unicode, b.shapes.len()), (2, 0, 0));
        // Marlett has no rows: a space, tab and CR are blanks (the controls' text U+FFFD by the
        // filter), a letter is a box.
        let units = [0x20, 0x09, 0x0D, 0x41];
        let spec = asking("Marlett", 2, 0);
        let r = read(&units, false, Some(&spec), &mut faces);
        assert_eq!(r.text.as_deref(), Some(" \u{FFFD}\u{FFFD}\u{F041}"));
        let (req, face) = (request(&units, Some(vec![10; 4])), r.face.unwrap());
        let b = build(&req, &spec, &face, &mut faces, &mut fonts).unwrap();
        assert_eq!((b.missing, b.no_unicode, b.shapes.len()), (4, 3, 1));
    }

    #[test]
    fn a_text_name_asking_charset_2_is_symbol_codes_in_its_substitute() {
        let mut faces = faces();
        let r = read(&[0x41], false, Some(&asking("Arial", 2, 0)), &mut faces);
        let face = r.face.as_ref().unwrap();
        assert!(face.flags.symbol && face.flags.widths_equal);
        assert_eq!(face.used.as_deref(), Some("Liberation Sans"));
        // Liberation's (1,0) at the low byte: 'A'; the text is the private-use code.
        assert_ne!(glyphs_of(&r)[0], 0);
        assert_eq!(r.text.as_deref(), Some("\u{F041}"));
        assert_eq!(face.no_unicode, 1);
    }

    #[test]
    fn a_found_symbol_fonts_codes_are_its_own_but_the_bullets_are_liberations() {
        let mut faces = faces();
        let liberation = Substitute::symbols(false, false)
            .face()
            .unwrap()
            .font()
            .clone();
        let asked = Asked {
            name: "Wingdings",
            charset: 2,
            pitch_and_family: 0,
            bold: false,
            italic: false,
        };
        let mut r = Reader::new(7);
        // 4A: the font's own glyph (Liberation's 'J' by (1,0)), text its row's U+263A; 6C the
        // bullet from the bundled face; 7B no row: its own glyph, text U+F07B. 20, F020 and 09 have
        // no row: the space and the tab themselves (the tab U+FFFD by the filter), so the words
        // around them do not run together. 2022 is no symbol code (spec 0001 §3a, "Which cmap is
        // read"): the missing glyph, its own character as its text.
        let drew = symbol_codes(
            &mut r,
            &[0x4A, 0x6C, 0x7B, 0x20, 0xF020, 0x09, 0x2022],
            &asked,
            Some(&liberation),
            &mut faces,
        );
        assert!(drew);
        assert_eq!(r.text, "\u{263A}\u{25CF}\u{F07B}  \u{FFFD}\u{2022}");
        assert_eq!(r.chars[6].glyph, 0);
        assert_eq!(r.no_unicode, 2);
        assert_eq!(r.chars[3].glyph, liberation.glyph(0x20, Lookup::Symbol));
        assert!(r.chars[..3].iter().all(|c| c.glyph != 0));
        assert_eq!(r.chars[0].font, None);
        assert!(matches!(r.chars[1].font, Some(FontKey::Named(_))));
        assert_eq!(r.chars[0].glyph, liberation.glyph(0x4A, Lookup::Unicode));
    }

    #[test]
    fn a_character_of_another_font_is_drawn_from_it() {
        let mut faces = faces();
        let mut fonts = Vec::new();
        let arial = Asked {
            name: "Arial",
            charset: 2,
            pitch_and_family: 0,
            bold: false,
            italic: false,
        };
        // Arial's substitute (widths equal) and the symbols' face are two ids of one file.
        let own = faces.substitute_face(substitute_text(&arial)).unwrap();
        let font = faces.named_face(own).unwrap().font.clone();
        let wingdings = Asked {
            name: "Wingdings",
            ..arial
        };
        let mut r = Reader::new(2);
        symbol_codes(&mut r, &[0x41, 0x6C], &wingdings, Some(&font), &mut faces);
        let face = r.finish(
            true,
            face_of(
                FontKey::Named(own),
                font,
                Found::System,
                None,
                FaceFlags::default(),
            ),
        );
        let face = face.face.unwrap();
        let req = request(&[0x41, 0x6C], Some(vec![10, 10]));
        let b = build(&req, &named("Wingdings"), &face, &mut faces, &mut fonts).unwrap();
        let keys: Vec<FontKey> = fonts.iter().map(|f| f.key).collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], FontKey::Named(own));
        assert!(matches!(keys[1], FontKey::Named(n) if n != own));
        assert_eq!(b.missing, 0);
        assert_eq!(b.font.unwrap().found, Found::System);
        let runs: Vec<(usize, usize)> = b.texts.iter().map(|t| (t.font, t.glyphs.len())).collect();
        assert_eq!(runs, [(0, 1), (1, 1)]);
        // Without Dx the bullet's advance is its own font's, not the text's.
        let req = request(&[0x41, 0x6C], None);
        let b = build(&req, &named("Wingdings"), &face, &mut faces, &mut fonts).unwrap();
        let bullet = face.chars[1];
        let other = font_of(bullet.font.unwrap(), &faces).unwrap();
        let em = f64::from(other.advance(bullet.glyph).unwrap()) / f64::from(other.units_per_em());
        assert_eq!(b.texts[1].glyphs[0].advance, (40.0 * em) as f32);
    }

    #[test]
    fn without_dx_the_advances_are_the_ems_times_the_size_and_stretch() {
        let mut s = src(0x18, &[]);
        s.dx = None;
        s.ems = Some(vec![0.5, 0.25]);
        let c = ctx((0.5, 0.25));
        // Size 10, stretch 2: an em is 20 pixels wide.
        let l = lay_out(&s, 2, &spec(-40, 0, 0), M, &c).unwrap();
        assert_eq!(l.advances, vec![10.0, 5.0]);
        // Dx wins when there are both.
        s.dx = Some(vec![4, 4]);
        let l = lay_out(&s, 2, &spec(-40, 0, 0), M, &c).unwrap();
        assert_eq!(l.advances, vec![2.0, 2.0]);
        // Advances not one a glyph, Dx or ems, are unsupported; Dx of the wrong count does not
        // fall back to the ems.
        s.dx = Some(vec![4]);
        assert_eq!(
            lay_out(&s, 2, &spec(-40, 0, 0), M, &c),
            Err(Fault::Unsupported)
        );
        s.dx = None;
        s.ems = Some(vec![0.5]);
        assert_eq!(
            lay_out(&s, 2, &spec(-40, 0, 0), M, &c),
            Err(Fault::Unsupported)
        );
    }

    #[test]
    fn a_substitutes_text_without_dx_is_at_its_advances_and_align_top_at_its_ascent() {
        let mut faces = faces();
        let mut fonts = Vec::new();
        // 'A' and a private-use code Liberation lacks (the missing glyph).
        let units = [0x41, 0xF0DF];
        let mut req = request(&units, None);
        req.source.align = 0;
        let spec = asking("Arial", 0, 0);
        let r = read(&units, false, Some(&spec), &mut faces);
        let face = r.face.unwrap();
        let b = build(&req, &spec, &face, &mut faces, &mut fonts).unwrap();
        let f = &face.font;
        let upem = f64::from(f.units_per_em());
        let a = f64::from(f.advance(f.glyph(0x41, Lookup::Unicode)).unwrap()) / upem;
        assert_eq!(b.texts[0].glyphs[0].advance, (40.0 * a) as f32);
        assert_eq!(b.texts[1].glyphs[0].advance, 20.0);
        assert_eq!(b.texts[1].origin.x, coord(100.0 + 40.0 * a));
        // Align top: the baseline round(usWinAscent × size / unitsPerEm) of Liberation below.
        let drop = (f64::from(f.ascent()) * 40.0 / upem).round();
        assert_eq!(b.texts[0].origin.y, coord(200.0 + drop));
        // Arial's substitute has its widths: exact without Dx, but its ascent is not Arial's.
        assert!(b.font_advances && !b.notes.no_advances && b.notes.align_top);
        // Verdana's has other widths: `no-advances`, unless the record has Dx.
        let spec = asking("Verdana", 0, 0);
        let r = read(&units, false, Some(&spec), &mut faces);
        let face = r.face.unwrap();
        let b = build(&req, &spec, &face, &mut faces, &mut fonts).unwrap();
        assert!(b.font_advances && b.notes.no_advances);
        req.source.dx = Some(vec![10, 10]);
        let b = build(&req, &spec, &face, &mut faces, &mut fonts).unwrap();
        assert!(!b.font_advances && !b.notes.no_advances);
    }

    /// The unkeyed kinds of `units` read and built, with Dx, at the baseline, in `spec`.
    fn notes_of(units: &[u16], spec: &FontSpec, faces: &mut Faces) -> TextNotes {
        let mut fonts = Vec::new();
        let r = read(units, false, Some(spec), faces);
        let req = request(units, Some(vec![10; units.len()]));
        build(&req, spec, r.face.as_ref().unwrap(), faces, &mut fonts)
            .unwrap()
            .notes
    }

    #[test]
    fn the_face_and_its_logfont_give_their_unkeyed_kinds() {
        let mut faces = faces();
        let arial = asking("Arial", 0, 0);
        assert_eq!(notes_of(&[0x41], &arial, &mut faces), TextNotes::default());
        // Underline, strike-out and a leading `@` are not drawn: `font-style`.
        let mut s = arial;
        s.underline = true;
        assert!(notes_of(&[0x41], &s, &mut faces).font_style);
        let mut s = arial;
        s.strike_out = true;
        assert!(notes_of(&[0x41], &s, &mut faces).font_style);
        assert!(notes_of(&[0x41], &asking("@Arial", 0, 0), &mut faces).font_style);
        let n = notes_of(&[0xF0DF], &asking("Z", 1, 128), &mut faces);
        assert!(n.embedded_missing && !n.symbol);
        let n = notes_of(&[0x6C], &asking("Wingdings", 2, 0), &mut faces);
        assert!(n.symbol && !n.embedded_missing && !n.font_style);
        // A machine's font of another style; the named font installed is exact without Dx and at
        // align top.
        let font = Substitute::symbols(false, false)
            .face()
            .unwrap()
            .font()
            .clone();
        let flags = FaceFlags {
            style_differs: true,
            installed: true,
            ..FaceFlags::default()
        };
        let face = face_of(FontKey::Named(0), font, Found::System, None, flags);
        let n = TextNotes::of_face(&face, &arial, false, 0);
        assert!(n.font_style && !n.no_advances && !n.align_top);
    }

    fn tahoma() -> Vec<u16> {
        "Tahoma".encode_utf16().collect()
    }

    #[test]
    fn a_notes_tahoma_not_found_is_liberation_sans_once_a_file() {
        let mut faces = faces();
        let n = note_face(&mut faces).unwrap();
        assert!(matches!(n.key, FontKey::Named(_)));
        assert_eq!(n.letters, None);
        assert!(!n.embedded_missing);
        let u = &n.font_use;
        assert_eq!(u.face, tahoma());
        assert!(!u.bold && !u.italic);
        assert_eq!(u.found, Found::Substitute);
        assert_eq!(u.used.as_deref(), Some("Liberation Sans"));
        // The same face as a vector page's text asking Tahoma, and the same again.
        let r = read(&[0x41], false, Some(&named("Tahoma")), &mut faces);
        assert_eq!(r.face.unwrap().key, n.key);
        assert_eq!(note_face(&mut faces).unwrap().key, n.key);
    }

    #[test]
    fn a_notes_tahoma_is_the_documents_embedded_face_first() {
        let mut faces = Faces::of_fonts(vec![(tahoma(), crate::font::face_font(&[(0xF0DF, 1)]))]);
        let n = note_face(&mut faces).unwrap();
        assert!(matches!(n.key, FontKey::Embedded(_)));
        assert_eq!(n.letters, Some(Letters::Windows1252));
        assert_eq!(n.font_use.found, Found::Embedded);
        assert_eq!(n.font_use.used, None);
        assert_eq!(n.font_use.face, tahoma());
    }

    #[test]
    fn a_notes_tahoma_the_tag_refuses_is_its_substitute_and_embedded_missing() {
        let mut faces = Faces::of_fonts(vec![(tahoma(), vec![0u8; 12])]);
        let n = note_face(&mut faces).unwrap();
        assert!(n.embedded_missing);
        assert_eq!(n.letters, None);
        assert_eq!(n.font_use.found, Found::Substitute);
        assert_eq!(n.font_use.used.as_deref(), Some("Liberation Sans"));
        // As a vector page's text of that face is.
        let r = read(&[0x41], false, Some(&named("Tahoma")), &mut faces);
        let face = r.face.unwrap();
        assert!(face.flags.embedded_missing);
        assert_eq!(face.key, n.key);
    }
}

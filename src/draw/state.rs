//! The device context of a vector page (MDI-FORMAT §3.1 "State", "Stock objects", "Objects"; §3.2
//! for pens): the starting state, the object table, pens and brushes as the drawing reads them, and
//! what `SAVEDC` keeps.

use super::clip::ClipState;
use super::geom::Transforms;
use super::list::{Cap, Join, Rgb, Rule};
use super::picture::Cell;
use crate::emf::{ColorRef, ExtPen, LogBrush, LogPen};
use crate::limits::MAX_SAVES;

/// Dash entries kept in a pen (spec 0001 §8 "Vector records": 16; more are drawn solid, `dash`).
pub(crate) const MAX_DASHES: usize = 16;

/// A colour as a record gives it (MDI-FORMAT §3.1): its low 24 bits, and whether its high byte is
/// one no key has checked (spec 0001 §3a: `color`). High bytes 0 and 2, and 0x04000000, are keyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Color {
    pub(crate) rgb: Rgb,
    pub(crate) unkeyed: bool,
}

impl Color {
    pub(crate) fn of(c: ColorRef) -> Color {
        let v = c.0;
        let [r, g, b, high] = v.to_le_bytes();
        Color {
            rgb: Rgb { r, g, b },
            // *(Claude's call: MDI-FORMAT §3.1 names 0x04724c25; any other high byte than the keyed
            // ones is the same case)*
            unkeyed: !matches!(high, 0 | 2) && v != 0x0400_0000,
        }
    }

    const fn grey(v: u8) -> Color {
        Color {
            rgb: Rgb { r: v, g: v, b: v },
            unkeyed: false,
        }
    }
}

/// How a pen's width is taken (MDI-FORMAT §3.2 "A pen's device width").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Width {
    /// One device pixel: a cosmetic pen, a stock pen, width 0.
    Pixel,
    /// Logical units, times the x scale, rounded, at least 1.
    Logical(f64),
}

/// A pen's line style (MDI-FORMAT §3.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Style {
    /// Style 0.
    Solid,
    /// Style 6: inside the frame on RECTANGLE and ELLIPSE, solid elsewhere.
    InsideFrame,
    /// Style 7: the entries in device pixels; `too_many` past 16 (drawn solid, `dash`).
    Dash {
        entries: [u32; MAX_DASHES],
        len: usize,
        too_many: bool,
    },
}

/// A pen that draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PenSpec {
    pub(crate) color: Color,
    pub(crate) width: Width,
    pub(crate) style: Style,
    pub(crate) cap: Cap,
    pub(crate) join: Join,
}

/// The pen in the context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Pen {
    /// Style 5, stock 8.
    Null,
    Draws(PenSpec),
    /// A pen of a value no key has (another style, a hatched brush): a line drawn with it is
    /// unsupported *(Claude's call: MDI-FORMAT §3, "a value outside the ones below")*.
    Unsupported(&'static str),
    /// A pen with a pattern: the next third's.
    Pattern,
}

/// The brush in the context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Brush {
    Null,
    Solid(Color),
    /// A hatched brush: a fill with it is unsupported *(Claude's call: none on the share)*.
    Unsupported(&'static str),
    /// `CREATEMONOBRUSH`: its cell, checked (spec 0001 §3a; a cell that is not is `Unsupported`).
    Pattern(Cell),
}

/// An entry of the object table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Object {
    Pen(Pen),
    Brush(Brush),
    /// A font: its LOGFONT, or none for a stock font.
    Font(Option<FontSpec>),
}

/// The LOGFONT of `EXTCREATEFONTINDIRECTW` as the text reads it (MDI-FORMAT §3.5), held by value:
/// the record's bytes are gone when the text is drawn. `Debug` shows no face name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FontSpec {
    pub(crate) height: i32,
    pub(crate) width: i32,
    /// Tenths of a degree, counter-clockwise.
    pub(crate) escapement: i32,
    pub(crate) weight: i32,
    pub(crate) italic: bool,
    /// lfCharSet: 2 is a symbol font (spec 0001 §3a).
    pub(crate) charset: u8,
    /// lfPitchAndFamily: the substitute table's pitch and family.
    pub(crate) pitch_and_family: u8,
    /// lfClipPrecision: bit 0x80 asks for an embedded font (MDI-FORMAT §3.5, §4).
    pub(crate) clip_precision: u8,
    /// lfUnderline not 0: not drawn, `font-style` (spec 0001 §3a's table).
    pub(crate) underline: bool,
    /// lfStrikeOut not 0: not drawn, `font-style`.
    pub(crate) strike_out: bool,
    face: [u16; FACE_UNITS],
    face_len: usize,
}

/// A LOGFONT's face holds at most 32 UTF-16 units.
const FACE_UNITS: usize = 32;

/// lfCharSet `DEFAULT_CHARSET`, the stock font's.
const DEFAULT_CHARSET: u8 = 1;

impl FontSpec {
    /// The font of a text drawn in a stock font: Arial, height 0 (12 pt, `font-size`), weight 400
    /// (MDI-FORMAT §3.5).
    pub(crate) fn stock() -> FontSpec {
        FontSpec::plain("Arial", DEFAULT_CHARSET)
    }

    /// The font a text note is drawn in (spec 0001 §3c): Tahoma, ANSI as its RTF's font table
    /// gives it (`\fcharset0`), weight 400, no embedded font asked for *(Claude's call: a note has
    /// no LOGFONT)*.
    pub(crate) fn note() -> FontSpec {
        FontSpec::plain("Tahoma", 0)
    }

    /// Face `name` (at most 32 units kept), weight 400, upright, of `charset`, nothing else set.
    fn plain(name: &str, charset: u8) -> FontSpec {
        let mut face = [0u16; FACE_UNITS];
        let mut face_len = 0;
        for (slot, u) in face.iter_mut().zip(name.encode_utf16()) {
            *slot = u;
            face_len += 1;
        }
        FontSpec {
            height: 0,
            width: 0,
            escapement: 0,
            weight: 400,
            italic: false,
            charset,
            pitch_and_family: 0,
            clip_precision: 0,
            underline: false,
            strike_out: false,
            face,
            face_len,
        }
    }

    pub(crate) fn of(f: &crate::emf::LogFont<'_>) -> FontSpec {
        let mut face = [0u16; FACE_UNITS];
        let mut face_len = 0;
        for (slot, u) in face.iter_mut().zip(f.face()) {
            *slot = u;
            face_len += 1;
        }
        FontSpec {
            height: f.height,
            width: f.width,
            escapement: f.escapement,
            weight: f.weight,
            italic: f.italic != 0,
            charset: f.charset,
            pitch_and_family: f.pitch_and_family,
            clip_precision: f.clip_precision,
            underline: f.underline != 0,
            strike_out: f.strike_out != 0,
            face,
            face_len,
        }
    }

    /// The face name, up to its first NUL.
    pub(crate) fn face(&self) -> &[u16] {
        self.face.get(..self.face_len).unwrap_or_default()
    }

    /// The face name begins `@` (a vertical font): drawn upright, the name without it,
    /// `font-style` (spec 0001 §3a's table).
    pub(crate) fn at_sign(&self) -> bool {
        self.face().first() == Some(&u16::from(b'@'))
    }
}

impl std::fmt::Debug for FontSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSpec")
            .field("height", &self.height)
            .field("escapement", &self.escapement)
            .finish_non_exhaustive()
    }
}

/// `CREATEPEN`: style 0, 5, 6 or 7 by its low 4 bits; round caps and joins, as GDI's pens of
/// `CreatePen` *(Claude's call)*; a width of 0 or less is one device pixel *(Claude's call for less)*.
pub(crate) fn log_pen(p: LogPen) -> Pen {
    let color = Color::of(p.color);
    let width = if p.width <= 0 {
        Width::Pixel
    } else {
        Width::Logical(f64::from(p.width))
    };
    let style = match p.style & 0xf {
        0 => Style::Solid,
        5 => return Pen::Null,
        6 => Style::InsideFrame,
        // Style 7 needs EXTCREATEPEN's entries.
        _ => return Pen::Unsupported("pen style"),
    };
    Pen::Draws(PenSpec {
        color,
        width,
        style,
        cap: Cap::Round,
        join: Join::Round,
    })
}

/// `EXTCREATEPEN`: a cosmetic pen is one device pixel; a geometric one has its width, caps and
/// joins. A pattern pen is the next third's; a brush style other than solid or null, or a line style
/// other than 0, 5, 6, 7, is unsupported.
pub(crate) fn ext_pen(p: &ExtPen<'_>) -> Pen {
    const GEOMETRIC: u32 = 0x1_0000;
    if p.bitmap || matches!(p.brush_style, 3 | 5 | 6) {
        return Pen::Pattern;
    }
    match p.brush_style {
        0 => {}
        1 => return Pen::Null,
        _ => return Pen::Unsupported("pen brush"),
    }
    let style = match p.style & 0xf {
        0 => Style::Solid,
        5 => return Pen::Null,
        6 => Style::InsideFrame,
        7 => {
            let mut entries = [0u32; MAX_DASHES];
            for (slot, v) in entries.iter_mut().zip(p.dashes.iter()) {
                *slot = v;
            }
            Style::Dash {
                entries,
                len: p.dashes.len().min(MAX_DASHES),
                too_many: p.solid_dash,
            }
        }
        _ => return Pen::Unsupported("pen style"),
    };
    let geometric = p.style & 0xf_0000 == GEOMETRIC;
    let width = if !geometric || p.width == 0 {
        Width::Pixel
    } else {
        Width::Logical(f64::from(p.width))
    };
    // A cosmetic line has no caps or joins of its own: butt and miter, so a line from pixel centre to
    // pixel centre is drawn between them *(Claude's call)*.
    let (cap, join) = if geometric {
        (
            match p.style & 0xf00 {
                0x100 => Cap::Square,
                0x200 => Cap::Butt,
                _ => Cap::Round,
            },
            match p.style & 0xf000 {
                0x1000 => Join::Bevel,
                0x2000 => Join::Miter,
                _ => Join::Round,
            },
        )
    } else {
        (Cap::Butt, Join::Miter)
    };
    Pen::Draws(PenSpec {
        color: Color::of(p.color),
        width,
        style,
        cap,
        join,
    })
}

/// `CREATEBRUSHINDIRECT`: 0 solid, 1 null, 2 hatched.
pub(crate) fn log_brush(b: LogBrush) -> Brush {
    match b.style {
        0 => Brush::Solid(Color::of(b.color)),
        1 => Brush::Null,
        _ => Brush::Unsupported("hatched brush"),
    }
}

/// A cosmetic pen of one colour, as the stock pens are.
fn stock_pen(v: u8) -> Pen {
    Pen::Draws(PenSpec {
        color: Color::grey(v),
        width: Width::Pixel,
        style: Style::Solid,
        cap: Cap::Butt,
        join: Join::Miter,
    })
}

/// A stock object (MDI-FORMAT §3.1): brushes 0 to 5, pens 6 to 8, fonts 10 to 14, 16, 17; another
/// number is ignored (`None`).
pub(crate) fn stock(n: u32) -> Option<Object> {
    Some(match n {
        0 => Object::Brush(Brush::Solid(Color::grey(0xff))),
        1 => Object::Brush(Brush::Solid(Color::grey(0xc0))),
        2 => Object::Brush(Brush::Solid(Color::grey(0x80))),
        3 => Object::Brush(Brush::Solid(Color::grey(0x40))),
        4 => Object::Brush(Brush::Solid(Color::grey(0))),
        5 => Object::Brush(Brush::Null),
        6 => Object::Pen(stock_pen(0xff)),
        7 => Object::Pen(stock_pen(0)),
        8 => Object::Pen(Pen::Null),
        10..=14 | 16 | 17 => Object::Font(None),
        _ => return None,
    })
}

/// What `SAVEDC` keeps and `RESTOREDC` brings back (MDI-FORMAT §3.1's table).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct State {
    /// The selected pen and brush, held by value: `RESTOREDC` brings back the objects saved, not
    /// what is at their handles now (MDI-FORMAT §3.1 "RESTOREDC and the selected objects").
    pub(crate) pen: Pen,
    pub(crate) brush: Brush,
    /// The object handles the pen and brush were selected from: `None` for a stock object, or
    /// once that object is deleted.
    pub(crate) pen_handle: Option<u32>,
    pub(crate) brush_handle: Option<u32>,
    /// The selected font (`None`: a stock font, which names no face) and its handle, as the pen's.
    pub(crate) font: Option<FontSpec>,
    pub(crate) font_handle: Option<u32>,
    pub(crate) rule: Rule,
    pub(crate) rop2: u32,
    pub(crate) bk_mode: u32,
    pub(crate) bk_color: Color,
    pub(crate) text_color: Color,
    /// `SETBRUSHORGEX`, device pixels: where a pattern brush's cells start (MDI-FORMAT §3.1: 0, 0);
    /// saved with the rest, as GDI's DC state *(Claude's call)*.
    pub(crate) brush_origin: (i32, i32),
    pub(crate) text_align: u32,
    /// `SETSTRETCHBLTMODE`, the pictures' (MDI-FORMAT §3.1: starts as 1).
    pub(crate) stretch_mode: u32,
    pub(crate) miter_limit: u32,
    /// Logical units.
    pub(crate) current: (f64, f64),
    pub(crate) transforms: Transforms,
    pub(crate) clip: ClipState,
}

impl State {
    /// The state a page starts in (MDI-FORMAT §3.1): fill mode 1, ROP2 13, background opaque and
    /// white, text black, text align 0, stretch mode 1, miter limit 10, pen stock 7, brush stock 0,
    /// current point 0, 0, map mode 1, no clip. The font is stock 13, which names no face.
    pub(crate) fn start(device: [i64; 2]) -> State {
        State {
            pen: stock_pen(0),
            brush: Brush::Solid(Color::grey(0xff)),
            pen_handle: None,
            brush_handle: None,
            font: None,
            font_handle: None,
            rule: Rule::EvenOdd,
            rop2: 13,
            bk_mode: 2,
            bk_color: Color::grey(0xff),
            text_color: Color::grey(0),
            brush_origin: (0, 0),
            text_align: 0,
            stretch_mode: 1,
            miter_limit: 10,
            current: (0.0, 0.0),
            transforms: Transforms::default(),
            clip: ClipState::page(device),
        }
    }

    /// Object `h` is deleted. A pen or brush selected from it gives way to the stock one a page
    /// starts with, `BLACK_PEN` or `WHITE_BRUSH` (`[MS-EMF]` §3.1.1.1 item 6; MDI-FORMAT §3.1).
    pub(crate) fn delete(&mut self, h: u32) {
        let start = State::start([0, 0]);
        if self.pen_handle == Some(h) {
            self.pen = start.pen;
            self.pen_handle = None;
        }
        if self.brush_handle == Some(h) {
            self.brush = start.brush;
            self.brush_handle = None;
        }
        if self.font_handle == Some(h) {
            self.font = None;
            self.font_handle = None;
        }
    }

    /// Object `h` is deleted while this state is saved: the state keeps its objects, as they were
    /// saved (MDI-FORMAT §3.1 "RESTOREDC and the selected objects"), but no longer their handle, so
    /// a later delete of a new object made at `h` leaves them.
    pub(crate) fn forget(&mut self, h: u32) {
        if self.pen_handle == Some(h) {
            self.pen_handle = None;
        }
        if self.brush_handle == Some(h) {
            self.brush_handle = None;
        }
        if self.font_handle == Some(h) {
            self.font_handle = None;
        }
    }
}

/// The states `SAVEDC` kept and `RESTOREDC` brings back (spec 0001 §8, "Vector records"): at most
/// [`MAX_SAVES`]; past them a save is skipped and counted, so that each `RESTOREDC` still undoes its
/// own `SAVEDC`, and the state at the first skipped one is kept. One rule for the builder's whole
/// [`State`] and the pre-pass's font alone (`codes.rs`), so the two select alike.
#[derive(Debug, Clone)]
pub(crate) struct Saves<S> {
    saves: Vec<S>,
    /// SAVEDCs past the cap not yet undone: while there is one, nothing is drawn.
    skipped: usize,
    /// The state at the first of them, which the RESTOREDC that undoes it brings back.
    skipped_state: Option<Box<S>>,
}

impl<S: Clone> Saves<S> {
    pub(crate) fn new() -> Saves<S> {
        Saves {
            saves: Vec::new(),
            skipped: 0,
            skipped_state: None,
        }
    }

    /// `SAVEDC` of `state`: `true` when kept, `false` when past the cap and skipped.
    pub(crate) fn save(&mut self, state: &S) -> bool {
        if self.saves.len() < MAX_SAVES as usize {
            self.saves.push(state.clone());
            return true;
        }
        self.skip(state);
        false
    }

    /// A SAVEDC past the cap (the reader gives one so too): counted, `state` kept if it is the
    /// first.
    pub(crate) fn skip(&mut self, state: &S) {
        if self.skipped == 0 {
            self.skipped_state = Some(Box::new(state.clone()));
        }
        self.skipped = self.skipped.saturating_add(1);
    }

    /// `RESTOREDC` of `rel` into `state`: `rel` is negative and within the saves, the skipped ones
    /// first; another changes nothing and is `false` (unsupported).
    pub(crate) fn restore(&mut self, rel: i32, state: &mut S) -> bool {
        let n = usize::try_from(i64::from(rel).unsigned_abs()).unwrap_or(usize::MAX);
        if rel >= 0 || n > self.saves.len().saturating_add(self.skipped) {
            return false;
        }
        if n <= self.skipped {
            self.skipped -= n;
            if self.skipped == 0
                && let Some(s) = self.skipped_state.take()
            {
                *state = *s;
            }
            return true;
        }
        let n = n - self.skipped;
        self.skipped = 0;
        self.skipped_state = None;
        self.saves.truncate(self.saves.len() - n + 1);
        if let Some(s) = self.saves.pop() {
            *state = s;
        }
        true
    }

    /// SAVEDCs past the cap not yet undone.
    pub(crate) fn skipped(&self) -> usize {
        self.skipped
    }

    /// The states kept, at most [`MAX_SAVES`]; the state at the first skipped save is held apart
    /// and not counted.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.saves.len()
    }

    /// `f` on every state kept, the skipped one's too (a `DELETEOBJECT`'s `forget`).
    pub(crate) fn each_mut(&mut self, mut f: impl FnMut(&mut S)) {
        for s in &mut self.saves {
            f(s);
        }
        if let Some(s) = &mut self.skipped_state {
            f(s);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    #[test]
    fn colours_are_the_low_24_bits_and_odd_high_bytes_are_unkeyed() {
        let c = Color::of(ColorRef(0x0412_3456));
        assert_eq!(
            c.rgb,
            Rgb {
                r: 0x56,
                g: 0x34,
                b: 0x12
            }
        );
        assert!(c.unkeyed);
        assert!(Color::of(ColorRef(0x0472_4c25)).unkeyed);
        assert!(!Color::of(ColorRef(0x0400_0000)).unkeyed);
        assert!(!Color::of(ColorRef(0x0200_00ff)).unkeyed);
        assert!(!Color::of(ColorRef(0x00ff_ffff)).unkeyed);
    }

    #[test]
    fn stock_objects_are_those_of_the_table_and_another_is_ignored() {
        assert_eq!(stock(4), Some(Object::Brush(Brush::Solid(Color::grey(0)))));
        assert_eq!(stock(5), Some(Object::Brush(Brush::Null)));
        assert_eq!(stock(8), Some(Object::Pen(Pen::Null)));
        assert_eq!(stock(13), Some(Object::Font(None)));
        assert_eq!(stock(15), None);
        assert_eq!(stock(19), None);
        let Some(Object::Pen(Pen::Draws(p))) = stock(6) else {
            panic!("stock 6 is a pen")
        };
        assert_eq!(p.width, Width::Pixel);
        assert_eq!(
            p.color.rgb,
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
    }

    #[test]
    fn create_pen_styles_widths_and_caps() {
        let pen = |style, width| {
            log_pen(LogPen {
                style,
                width,
                color: ColorRef(0xff),
            })
        };
        assert_eq!(pen(5, 3), Pen::Null);
        assert_eq!(pen(1, 3), Pen::Unsupported("pen style"));
        let Pen::Draws(p) = pen(6, 4) else {
            panic!("style 6 draws")
        };
        assert_eq!(
            (p.style, p.width),
            (Style::InsideFrame, Width::Logical(4.0))
        );
        assert_eq!((p.cap, p.join), (Cap::Round, Join::Round));
        let Pen::Draws(p) = pen(0, 0) else {
            panic!("style 0 draws")
        };
        assert_eq!(p.width, Width::Pixel);
    }

    #[test]
    fn brushes() {
        let b = |style| {
            log_brush(LogBrush {
                style,
                color: ColorRef(0x00_00ff00),
                hatch: 0,
            })
        };
        assert_eq!(b(1), Brush::Null);
        assert_eq!(b(2), Brush::Unsupported("hatched brush"));
        let Brush::Solid(c) = b(0) else {
            panic!("solid")
        };
        assert_eq!(c.rgb, Rgb { r: 0, g: 255, b: 0 });
    }

    #[test]
    fn the_start_state_is_the_table_s() {
        let s = State::start([100, 100]);
        assert_eq!(s.rule, Rule::EvenOdd);
        assert_eq!((s.rop2, s.bk_mode, s.miter_limit), (13, 2, 10));
        assert_eq!(s.brush, Brush::Solid(Color::grey(255)));
        assert_eq!(s.pen, stock_pen(0));
        assert_eq!(Some(Object::Pen(s.pen)), stock(7));
        assert_eq!(Some(Object::Brush(s.brush)), stock(0));
        assert_eq!((s.text_align, s.stretch_mode), (0, 1));
        assert_eq!(s.bk_color, Color::grey(255));
        assert_eq!(s.text_color, Color::grey(0));
        assert_eq!(s.current, (0.0, 0.0));
        assert_eq!(s.transforms, Transforms::default());
        assert_eq!(s.clip, ClipState::page([100, 100]));
        assert_eq!(
            s.clip.in_force(),
            super::super::clip::InForce::Draw(super::super::list::Clip::default())
        );
    }

    #[test]
    fn every_stock_number_is_its_object_or_nothing() {
        let grey = |v| Some(Object::Brush(Brush::Solid(Color::grey(v))));
        assert_eq!(stock(0), grey(0xff));
        assert_eq!(stock(1), grey(0xc0));
        assert_eq!(stock(2), grey(0x80));
        assert_eq!(stock(3), grey(0x40));
        assert_eq!(stock(7), Some(Object::Pen(stock_pen(0))));
        for n in [10, 11, 12, 14, 16, 17] {
            assert_eq!(stock(n), Some(Object::Font(None)), "{n}");
        }
        for n in [9, 15, 18, 0x14, u32::MAX] {
            assert_eq!(stock(n), None, "{n}");
        }
    }

    #[test]
    fn create_pen_of_a_negative_or_extreme_width() {
        let pen = |width| {
            log_pen(LogPen {
                style: 0,
                width,
                color: ColorRef(0),
            })
        };
        let Pen::Draws(p) = pen(i32::MIN) else {
            panic!("draws")
        };
        assert_eq!(p.width, Width::Pixel);
        let Pen::Draws(p) = pen(i32::MAX) else {
            panic!("draws")
        };
        assert_eq!(p.width, Width::Logical(f64::from(i32::MAX)));
        // Style 7 has no entries in CREATEPEN; 8 and the rest are not keyed.
        for style in [7, 8, 0xf] {
            assert_eq!(
                log_pen(LogPen {
                    style,
                    width: 1,
                    color: ColorRef(0)
                }),
                Pen::Unsupported("pen style")
            );
        }
    }

    /// An `EXTCREATEPEN` with `dashes` as the reader gives it (its dash entries are the reader's),
    /// changed by `f`, then taken as a pen.
    fn walked(dashes: &[u32], f: impl FnOnce(&mut ExtPen<'_>)) -> Pen {
        use crate::enc::emf;
        let e = emf::emf_of(&[emf::ext_pen(1, 0, dashes)]);
        let recs = emf::walk(&e).unwrap();
        let Some(crate::emf::Record::ExtCreatePen(_, p)) = recs.first() else {
            panic!("a pen")
        };
        let mut p = *p;
        f(&mut p);
        ext_pen(&p)
    }

    fn ext(style: u32, width: u32, brush_style: u32, dashes: &[u32]) -> Pen {
        walked(dashes, |p| {
            p.style = style;
            p.width = width;
            p.brush_style = brush_style;
            p.color = ColorRef(0x0200_0080);
        })
    }

    #[test]
    fn a_cosmetic_ext_pen_is_one_pixel_with_butt_caps_and_miter_joins() {
        // Cosmetic (type 0) with a width and cap bits: they are not read.
        let Pen::Draws(p) = ext(0x0000_1100, 9, 0, &[]) else {
            panic!("draws")
        };
        assert_eq!(
            (p.width, p.cap, p.join),
            (Width::Pixel, Cap::Butt, Join::Miter)
        );
        assert_eq!(
            p.color.rgb,
            Rgb {
                r: 0x80,
                g: 0,
                b: 0
            }
        );
        assert!(!p.color.unkeyed);
    }

    #[test]
    fn a_geometric_ext_pen_has_its_width_caps_and_joins() {
        let cases = [
            (0x1_0000, Cap::Round, Join::Round),
            (0x1_0100, Cap::Square, Join::Round),
            (0x1_0200, Cap::Butt, Join::Round),
            (0x1_1000, Cap::Round, Join::Bevel),
            (0x1_2200, Cap::Butt, Join::Miter),
        ];
        for (style, cap, join) in cases {
            let Pen::Draws(p) = ext(style, u32::MAX, 0, &[]) else {
                panic!("draws")
            };
            assert_eq!((p.cap, p.join), (cap, join), "{style:#x}");
            assert_eq!(p.width, Width::Logical(f64::from(u32::MAX)));
            assert_eq!(p.style, Style::Solid);
        }
        let Pen::Draws(p) = ext(0x1_0006, 0, 0, &[]) else {
            panic!("draws")
        };
        assert_eq!((p.width, p.style), (Width::Pixel, Style::InsideFrame));
    }

    #[test]
    fn ext_pen_dashes_are_kept_to_16_and_more_are_marked() {
        let Pen::Draws(p) = ext(0x1_0007, 2, 0, &[1, 2]) else {
            panic!("draws")
        };
        let Style::Dash {
            entries,
            len,
            too_many,
        } = p.style
        else {
            panic!("dashed")
        };
        assert_eq!((&entries[..len], too_many), (&[1, 2][..], false));

        // 17 entries: the reader marks the pen; the first 16 are kept.
        let many: Vec<u32> = (1..=17).collect();
        let Pen::Draws(p) = ext(0x7, 0, 0, &many) else {
            panic!("draws")
        };
        let Style::Dash {
            entries,
            len,
            too_many,
        } = p.style
        else {
            panic!("dashed")
        };
        assert_eq!(len, 16);
        assert_eq!(entries[15], 16);
        assert!(too_many);
    }

    #[test]
    fn ext_pen_brushes_and_styles_that_do_not_draw_a_line() {
        assert_eq!(ext(0x1_0000, 1, 1, &[]), Pen::Null);
        assert_eq!(ext(0x1_0005, 1, 0, &[]), Pen::Null);
        assert_eq!(ext(0x1_0000, 1, 2, &[]), Pen::Unsupported("pen brush"));
        assert_eq!(ext(0x1_0000, 1, 7, &[]), Pen::Unsupported("pen brush"));
        assert_eq!(ext(0x1_0001, 1, 0, &[]), Pen::Unsupported("pen style"));
        assert_eq!(ext(0x1_0008, 1, 0, &[]), Pen::Unsupported("pen style"));
        for brush in [3, 5, 6] {
            assert_eq!(ext(0x1_0000, 1, brush, &[]), Pen::Pattern);
        }
        let with_bitmap = walked(&[], |p| p.bitmap = true);
        assert_eq!(with_bitmap, Pen::Pattern);
    }

    #[test]
    fn colours_of_every_high_byte() {
        for high in 0..=255u32 {
            let c = Color::of(ColorRef(high << 24 | 0x0012_3456));
            assert_eq!(c.unkeyed, !matches!(high, 0 | 2), "{high:#x}");
        }
        assert!(Color::of(ColorRef(0x0400_0001)).unkeyed);
        assert_eq!(Color::of(ColorRef(0x0400_0000)).rgb, Rgb::default());
    }

    #[test]
    fn restoredc_brings_back_the_clip_and_the_rest() {
        use super::super::clip::InForce;
        use crate::emf::Rect;
        let mut pieces = Vec::new();
        let mut s = State::start([2480, 3508]);
        s.clip.intersect_rect(
            Rect {
                left: 10,
                top: 10,
                right: 100,
                bottom: 100,
            },
            s.transforms.map(),
        );
        let saved = s.clone();
        s.pen = Pen::Null;
        s.brush = Brush::Null;
        s.rule = Rule::NonZero;
        s.current = (5.0, 5.0);
        s.clip.select_region(3, None, &mut pieces);
        assert_eq!(s.clip.in_force(), InForce::Over);
        s = saved.clone();
        assert_eq!(s, saved);
        let InForce::Draw(c) = s.clip.in_force() else {
            panic!("drawn")
        };
        assert_eq!(c.rect, Some([10, 10, 100, 100]));
    }
}

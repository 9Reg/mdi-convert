//! The text of a text note (MDI-FORMAT §13.6, spec 0001 §3c "Reading the RTF" and "Another RTF"):
//! the RTF bytes read into paragraphs of text, and whether the note is of the one shape seen.
//! Nothing here lays out or draws.
//!
//! [`read`] never fails and never panics: every byte is hostile. It makes one pass over the input
//! (each byte once; `\binN` jumps), keeps its groups on an explicit stack of at most 64 frames,
//! and its output is at most [`MAX_CHARS`] characters (at most 4 bytes each, the 4 MiB of spec 0001
//! §8's memory row "notes' text"), so it allocates nothing the output does not hold.
//!
//! **Where the character totals are charged** *(Claude's call)*: by the drawing, not here. The
//! reader holds one note to [`MAX_CHARS`] (its own cap, at or over the page's row "Text of notes
//! drawn, per page": past it the text stops, [`Plain::Cut`] is set, and the drawing leaves the
//! note `drawn` false). The drawing charges [`NoteText::chars`] to the page's total (50 000)
//! and the file's (10 000 000, "note text") before it lays the note out, as it charges marks and
//! points, and leaves a note out (`work`) that would pass one.
//!
//! **The text:** [`NoteText::text`] holds each paragraph that a break ends followed by `\n`; the
//! last paragraph, when text follows the last break (or there is no break), has no `\n`, so
//! `a\par` is `a\n` and `a` is `a` (`chars` differs by one, the paragraphs are the same);
//! [`NoteText::paragraphs`]
//! splits it. A paragraph ends at `par` (and `line row sect page`, a `\` before a line end, and a
//! `\u10` or `\'0a`, *(Claude's call)*, so no paragraph holds a `\n`); the last `par` opens no
//! empty line; an empty paragraph is an empty line. Text after the last break is a paragraph.
//!
//! **The shape** *(Claude's call, from MDI-FORMAT §13.6)*: a note is not [`NoteText::plain`] only
//! when it HAS the shape: every one of these holds, and each that fails sets its [`Plain`] reason.
//! The note:
//!
//! - has the parts that decide how the text is drawn and what it means, not merely none foreign:
//!   `\ansicpg1252` (the code page of the bytes) in the root group, a font table (Tahoma, with an
//!   `\f0` entry) as a group directly in it, and `\f0` and `\fs18` (Tahoma, 9 points) in force at
//!   every character of text ([`Plain::Missing`], [`Plain::Font`]); black is the default colour, so
//!   a `\cf1` needs the colour table ([`Plain::Colour`]). `{\rtf1 hello}` is `plain`, and a part
//!   inside a skipped destination (`{\*\generator\fonttbl Tahoma;}`) is not the part;
//! - begins `{\rtf1` and its groups close at its end, with nothing after the root group but line
//!   ends ([`Plain::Header`], [`Plain::Structure`]; text after the root group closes, or in a
//!   second root group, is scanned for the reasons but not drawn, as the root's `}` ends the
//!   document in S66);
//! - is no more than three groups deep ([`Plain::Depth`]);
//! - has every control word seen one of `rtf1 ansi ansicpg1252 deff0 deflang1031|1033 fonttbl f0
//!   fnil fcharset0 colortbl red0 green0 blue0 generator viewkind4 uc1 pard cf1 fs18
//!   lang1031|1033 par`, with that value or none as listed, and `\*` only first in a group and
//!   before `\generator` ([`Plain::Word`]);
//! - has no control symbol but `\'hh` ([`Plain::Symbol`]);
//! - has no raw byte of 0x7F or over, or under 0x20 (a tab too), but a line end, and no `\'hh` of
//!   0x7F or under 0x20 but `\'0a` ([`Plain::Byte`]);
//! - has no byte of code page 1252 without a character ([`Plain::Hole`]);
//! - has the font table's text exactly `Tahoma;` ([`Plain::Font`]) and the colour table's `;;`
//!   (black, with the red, green and blue 0: [`Plain::Colour`]).
//!
//! Raw line ends (Riched20 writes them) and words skipped as the fallback of a `\uN` are not
//! looked at. The text of a note outside the shape is read all the same.

/// One note's text stops at 1 000 000 characters (4 MiB, the marks' memory row "notes' text"), at
/// or over the page's row "Text of notes drawn, per page" (50 000), which a longer note passes.
pub const MAX_CHARS: usize = 1_000_000;
/// Row "Groups": deeper than 64 the rest of the note is skipped.
pub const MAX_DEPTH: usize = 64;
/// Groups deep the seen shape reaches (MDI-FORMAT §13.6: "at most three").
const SHAPE_DEPTH: usize = 3;
/// The longest control word kept (spec 0001 §3c).
const MAX_WORD: usize = 32;
/// The most digits of a control word's parameter; any further digit is text. Ten digits are at
/// most 9 999 999 999, which an `i64` holds, so a parameter never overflows or is clamped.
const MAX_DIGITS: usize = 10;
/// The text of a font or colour table that is kept to compare: longer is not the shape.
const MAX_TABLE_TEXT: usize = 16;

/// Why a note is not of the shape seen (it is `plain`, spec 0001 §5). The text is read all the
/// same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Plain {
    /// It does not begin `{\rtf1`.
    Header,
    /// Groups left open, a `}` or text outside the root group, a second root group.
    Structure,
    /// More than three groups deep (the seen shape's most).
    Depth,
    /// More than 64 groups deep: the rest of the note is skipped.
    TooDeep,
    /// A control word, or a value of one, outside the shape (or a `\*` not before `\generator`).
    Word,
    /// A control symbol other than `\'hh`, or a `\'` without two hex digits.
    Symbol,
    /// A raw byte of 0x7F or over, or a control below 0x20 (a tab too) other than a line end; a
    /// `\'hh` of a byte below 0x20 (but `\'0a`) or of 0x7F.
    Byte,
    /// A byte of code page 1252 with no character (81 8D 8F 90 9D), now U+FFFD.
    Hole,
    /// The font table is not exactly `Tahoma;` with an `\f0` entry.
    Font,
    /// The colour table is not exactly two empty-or-black entries (`;;`).
    Colour,
    /// A part of the shape is missing: no `\ansicpg1252`, or text where `\f0` or `\fs18` (Tahoma,
    /// 9 points) is not in force.
    Missing,
    /// The text reached [`MAX_CHARS`]: the rest is dropped.
    Cut,
}

impl Plain {
    const ALL: [Plain; 12] = [
        Plain::Header,
        Plain::Structure,
        Plain::Depth,
        Plain::TooDeep,
        Plain::Word,
        Plain::Symbol,
        Plain::Byte,
        Plain::Hole,
        Plain::Font,
        Plain::Colour,
        Plain::Missing,
        Plain::Cut,
    ];

    /// The name the report may give it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Plain::Header => "header",
            Plain::Structure => "structure",
            Plain::Depth => "depth",
            Plain::TooDeep => "too-deep",
            Plain::Word => "word",
            Plain::Symbol => "symbol",
            Plain::Byte => "byte",
            Plain::Hole => "hole",
            Plain::Font => "font",
            Plain::Colour => "colour",
            Plain::Missing => "missing",
            Plain::Cut => "cut",
        }
    }

    fn bit(self) -> u16 {
        1u16 << (self as u32)
    }
}

/// A note's text, read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteText {
    /// Each paragraph that a break ends, followed by `\n`; a last paragraph with no break after it
    /// has none: "a, an empty one, b" is `a\n\nb\n` with a `\par` after b and `a\n\nb` without.
    pub text: String,
    /// The characters of `text`, each `\n` one: what the drawing charges (at most [`MAX_CHARS`]).
    pub chars: usize,
    /// Why the note is `plain`, each once, in [`Plain`]'s order; empty is the shape seen.
    pub reasons: Vec<Plain>,
}

impl NoteText {
    /// The paragraphs: one line each, the last `par` opening none.
    pub fn paragraphs(&self) -> impl Iterator<Item = &str> {
        self.text.split_terminator('\n')
    }

    /// True when the note is not of the shape seen (the report's `plain`).
    #[must_use]
    pub fn plain(&self) -> bool {
        !self.reasons.is_empty()
    }
}

/// What a skipped group is collecting the text of, to check it against the shape.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Table {
    Font,
    Colour,
}

#[derive(Clone, Copy)]
struct Frame {
    /// `\ucN`: the units of fallback after each `\uN`, 0..=10, kept per group.
    uc: u8,
    /// The group is not text: nothing in it is output.
    skip: bool,
    /// `\f0` is in force (set in this group or one around it).
    f0: bool,
    /// `\fs18` (9 points) is in force.
    fs18: bool,
}

struct Reader<'a> {
    rtf: &'a [u8],
    pos: usize,
    out: String,
    chars: usize,
    mask: u16,
    stack: Vec<Frame>,
    /// Items of the fallback of the last `\uN` still to skip.
    fallback: u32,
    /// A high surrogate waiting for its low one.
    high: Option<u16>,
    /// No token yet in the open group (the place `\*` means a destination).
    fresh: bool,
    /// `\*` was just read: the next word must be `generator`.
    after_star: bool,
    /// A root group was opened.
    rooted: bool,
    /// The root group has closed: the rest of the note is scanned, not drawn.
    done: bool,
    cut: bool,
    /// `\ansicpgN`, a font table, a colour table and a `\cf1` were read (outside a fallback).
    seen_cpg: bool,
    seen_font: bool,
    seen_colour: bool,
    seen_cf1: bool,
    /// The font or colour table being read: its depth, kind and text.
    table: Option<(usize, Table)>,
    table_text: Vec<u8>,
    table_over: bool,
    /// The font table holds an `\f0` entry.
    table_f0: bool,
}

/// Reads a note's RTF (`Note.rtf`) into its text. Never fails; see the module's doc.
#[must_use]
pub fn read(rtf: &[u8]) -> NoteText {
    let mut r = Reader {
        rtf,
        pos: 0,
        out: String::new(),
        chars: 0,
        mask: 0,
        stack: Vec::new(),
        fallback: 0,
        high: None,
        fresh: false,
        after_star: false,
        rooted: false,
        done: false,
        cut: false,
        seen_cpg: false,
        seen_font: false,
        seen_colour: false,
        seen_cf1: false,
        table: None,
        table_text: Vec::new(),
        table_over: false,
        table_f0: false,
    };
    r.run();
    let mask = r.mask;
    NoteText {
        text: r.out,
        chars: r.chars,
        reasons: Plain::ALL
            .into_iter()
            .filter(|p| mask & p.bit() != 0)
            .collect(),
    }
}

impl Reader<'_> {
    fn flag(&mut self, p: Plain) {
        self.mask |= p.bit();
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        self.rtf.get(self.pos.saturating_add(ahead)).copied()
    }

    fn skipping(&self) -> bool {
        self.done || self.stack.last().is_some_and(|f| f.skip)
    }

    fn run(&mut self) {
        if !self.rtf.starts_with(b"{\\rtf1") {
            self.flag(Plain::Header);
        }
        while let Some(b) = self.peek(0) {
            self.pos = self.pos.saturating_add(1);
            if self.stack.is_empty() && !matches!(b, b'{' | b'\r' | b'\n') {
                self.flag(Plain::Structure);
            }
            if self.after_star
                && !matches!(b, b'\r' | b'\n')
                && !(b == b'\\' && self.peek(0).is_some_and(|c| c.is_ascii_alphabetic()))
            {
                // A `\*` not followed by a control word: not the shape.
                self.flag(Plain::Word);
                self.after_star = false;
            }
            let was_fresh = self.fresh;
            if !matches!(b, b'\r' | b'\n') {
                self.fresh = false;
            }
            match b {
                b'{' => self.open(),
                b'}' => self.close(),
                b'\\' => self.backslash(was_fresh),
                b'\r' | b'\n' => {}
                _ => self.raw(b),
            }
            if self.cut || self.mask & Plain::TooDeep.bit() != 0 {
                break;
            }
        }
        if !self.stack.is_empty() && !self.cut && self.mask & Plain::TooDeep.bit() == 0 {
            self.flag(Plain::Structure);
        }
        if self.after_star {
            self.flag(Plain::Word);
        }
        if !self.seen_cpg {
            self.flag(Plain::Missing);
        }
        if !self.seen_font {
            self.flag(Plain::Font);
        }
        if self.seen_cf1 && !self.seen_colour {
            self.flag(Plain::Colour);
        }
        self.flush_high();
    }

    fn open(&mut self) {
        self.fallback = 0;
        if self.stack.is_empty() {
            if self.rooted {
                self.flag(Plain::Structure);
            }
            self.rooted = true;
        }
        let parent = self.stack.last().copied();
        if self.stack.len() >= MAX_DEPTH {
            self.flag(Plain::TooDeep);
            return;
        }
        self.stack.push(parent.unwrap_or(Frame {
            uc: 1,
            skip: false,
            f0: false,
            fs18: false,
        }));
        if self.stack.len() > SHAPE_DEPTH {
            self.flag(Plain::Depth);
        }
        self.fresh = true;
        self.after_star = false;
    }

    fn close(&mut self) {
        self.fallback = 0;
        self.after_star = false;
        let depth = self.stack.len();
        if let Some((d, kind)) = self.table
            && d == depth
        {
            let want: &[u8] = match kind {
                Table::Font => b"Tahoma;",
                Table::Colour => b";;",
            };
            if self.table_over || self.table_text != want || (kind == Table::Font && !self.table_f0)
            {
                self.flag(match kind {
                    Table::Font => Plain::Font,
                    Table::Colour => Plain::Colour,
                });
            }
            self.table = None;
            self.table_text.clear();
            self.table_over = false;
            self.table_f0 = false;
        }
        if self.stack.pop().is_none() {
            self.flag(Plain::Structure);
        } else if self.stack.is_empty() {
            // The root group closed: the document ends here (S66), nothing after it is drawn.
            self.flush_high();
            self.done = true;
        }
    }

    /// A byte of the text that is not a line end, `{`, `}` or `\`.
    fn raw(&mut self, b: u8) {
        if self.table.is_some() {
            if self.table_text.len() < MAX_TABLE_TEXT {
                self.table_text.push(b);
            } else {
                self.table_over = true;
            }
        }
        if self.fallback > 0 {
            self.fallback -= 1;
            return;
        }
        if !(0x20..0x7F).contains(&b) {
            self.flag(Plain::Byte);
        }
        let ch = match b {
            b'\t' => ' ',
            0x80..=0x9F => self.cp1252(b),
            _ => char::from(b),
        };
        self.put(ch);
    }

    fn cp1252(&mut self, b: u8) -> char {
        match b {
            0x80 => '\u{20AC}',
            0x82 => '\u{201A}',
            0x83 => '\u{0192}',
            0x84 => '\u{201E}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02C6}',
            0x89 => '\u{2030}',
            0x8A => '\u{0160}',
            0x8B => '\u{2039}',
            0x8C => '\u{0152}',
            0x8E => '\u{017D}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02DC}',
            0x99 => '\u{2122}',
            0x9A => '\u{0161}',
            0x9B => '\u{203A}',
            0x9C => '\u{0153}',
            0x9E => '\u{017E}',
            0x9F => '\u{0178}',
            // 81 8D 8F 90 9D
            _ => {
                self.flag(Plain::Hole);
                '\u{FFFD}'
            }
        }
    }

    /// One character of text; `\n` is a break. Nothing in a skipped group.
    fn put(&mut self, ch: char) {
        if self.skipping() {
            return;
        }
        self.flush_high();
        self.push(ch);
    }

    fn push(&mut self, ch: char) {
        if self.chars >= MAX_CHARS {
            self.cut = true;
            self.flag(Plain::Cut);
            return;
        }
        if !self.stack.is_empty() && !self.stack.last().is_some_and(|f| f.f0 && f.fs18) {
            self.flag(Plain::Missing);
        }
        self.out.push(ch);
        self.chars += 1;
    }

    fn flush_high(&mut self) {
        if self.high.take().is_some() {
            self.push('\u{FFFD}');
        }
    }

    fn unit(&mut self, u: u16) {
        if self.skipping() {
            return;
        }
        match (self.high, u) {
            (Some(h), 0xDC00..=0xDFFF) => {
                self.high = None;
                let v = 0x10000u32
                    .saturating_add(u32::from(h).saturating_sub(0xD800).saturating_mul(0x400))
                    .saturating_add(u32::from(u).saturating_sub(0xDC00));
                self.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
            }
            (_, 0xD800..=0xDBFF) => {
                self.flush_high();
                self.high = Some(u);
            }
            (_, 0xDC00..=0xDFFF) => {
                self.flush_high();
                self.push('\u{FFFD}');
            }
            _ => {
                self.flush_high();
                self.push(char::from_u32(u32::from(u)).unwrap_or('\u{FFFD}'));
            }
        }
    }

    fn backslash(&mut self, was_fresh: bool) {
        let Some(c) = self.peek(0) else { return };
        if c.is_ascii_alphabetic() {
            self.word();
            return;
        }
        self.pos = self.pos.saturating_add(1);
        if c == b'*' && was_fresh && !self.after_star {
            // A destination: the group is not text. Not counted as an item; the next word is
            // checked against `generator`.
            if let Some(f) = self.stack.last_mut() {
                f.skip = true;
            }
            self.fresh = true;
            self.after_star = true;
            return;
        }
        let fallback = self.fallback > 0;
        let mut byte = None;
        if c == b'\''
            && let (Some(h), Some(l)) = (self.peek(0), self.peek(1))
            && let (Some(h), Some(l)) = (hex(h), hex(l))
        {
            self.pos = self.pos.saturating_add(2);
            byte = Some(h.saturating_mul(16).saturating_add(l));
        }
        if fallback {
            self.fallback -= 1;
            return;
        }
        match c {
            b'\'' => match byte {
                Some(b) => {
                    if (b < 0x20 && b != 0x0A) || b == 0x7F {
                        self.flag(Plain::Byte);
                    }
                    let ch = if (0x80..=0x9F).contains(&b) {
                        self.cp1252(b)
                    } else {
                        char::from(b)
                    };
                    self.put(ch);
                }
                None => self.flag(Plain::Symbol),
            },
            b'{' | b'}' | b'\\' => {
                self.flag(Plain::Symbol);
                self.put(char::from(c));
            }
            b'~' => {
                self.flag(Plain::Symbol);
                self.put('\u{00A0}');
            }
            b'_' => {
                self.flag(Plain::Symbol);
                self.put('-');
            }
            b'\r' | b'\n' => {
                self.flag(Plain::Symbol);
                if c == b'\r' && self.peek(0) == Some(b'\n') {
                    self.pos = self.pos.saturating_add(1);
                }
                self.put('\n');
            }
            _ => self.flag(Plain::Symbol),
        }
    }

    fn word(&mut self) {
        let start = self.pos;
        while self.peek(0).is_some_and(|b| b.is_ascii_alphabetic()) {
            self.pos = self.pos.saturating_add(1);
        }
        let name = self.rtf.get(start..self.pos).unwrap_or_default();
        let name = if name.len() <= MAX_WORD { name } else { &[] };
        let negative =
            self.peek(0) == Some(b'-') && self.peek(1).is_some_and(|b| b.is_ascii_digit());
        if negative {
            self.pos = self.pos.saturating_add(1);
        }
        let mut value: Option<i64> = None;
        // At most MAX_DIGITS digits are the parameter; the 11th on is text (the word ends there).
        let mut digits = 0usize;
        while digits < MAX_DIGITS
            && let Some(d) = self.peek(0).filter(u8::is_ascii_digit)
        {
            digits += 1;
            self.pos = self.pos.saturating_add(1);
            let v = value
                .unwrap_or(0)
                .saturating_mul(10)
                .saturating_add(i64::from(d.saturating_sub(b'0')));
            value = Some(v);
        }
        if negative {
            value = value.map(|v| -v);
        }
        if self.peek(0) == Some(b' ') {
            self.pos = self.pos.saturating_add(1);
        }
        if name == b"bin" {
            // N bytes as they are, at most what is left, always (a fallback's too).
            let n = usize::try_from(value.unwrap_or(0).max(0)).unwrap_or(usize::MAX);
            self.pos = self.pos.saturating_add(n).min(self.rtf.len());
        }
        let star = std::mem::take(&mut self.after_star);
        if self.fallback > 0 {
            self.fallback -= 1;
            return;
        }
        let name = std::str::from_utf8(name).unwrap_or("");
        if !in_shape(name, value) || (star && name != "generator") {
            self.flag(Plain::Word);
        }
        self.apply(name, value);
    }

    fn apply(&mut self, name: &str, value: Option<i64>) {
        match name {
            "par" | "line" | "row" | "sect" | "page" => self.put('\n'),
            "tab" | "cell" => self.put(' '),
            "emdash" => self.put('\u{2014}'),
            "endash" => self.put('\u{2013}'),
            "bullet" => self.put('\u{2022}'),
            "lquote" => self.put('\u{2018}'),
            "rquote" => self.put('\u{2019}'),
            "ldblquote" => self.put('\u{201C}'),
            "rdblquote" => self.put('\u{201D}'),
            "emspace" => self.put('\u{2003}'),
            "enspace" => self.put('\u{2002}'),
            // The code page counts in the root group itself, not in a group inside it.
            "ansicpg" => self.seen_cpg |= self.stack.len() == 1 && !self.skipping(),
            "cf" => self.seen_cf1 |= value == Some(1),
            "f" | "fs" => {
                let on = value == Some(if name == "f" { 0 } else { 18 });
                if name == "f" && on && matches!(self.table, Some((_, Table::Font))) {
                    self.table_f0 = true;
                }
                if let Some(f) = self.stack.last_mut() {
                    if name == "f" {
                        f.f0 = on;
                    } else {
                        f.fs18 = on;
                    }
                }
            }
            "uc" => {
                let uc = u8::try_from(value.unwrap_or(0).clamp(0, 10)).unwrap_or(0);
                if let Some(f) = self.stack.last_mut() {
                    f.uc = uc;
                }
            }
            "u" => {
                let uc = self.stack.last().map_or(1, |f| f.uc);
                if let Some(n) = value {
                    let n = if n < 0 { n.saturating_add(65_536) } else { n };
                    if let Ok(u) = u16::try_from(n) {
                        self.unit(u);
                    }
                }
                self.fallback = u32::from(uc);
            }
            "fonttbl" | "colortbl" => {
                // A table counts only as a group of its own directly in the root group: inside
                // a skipped destination (`{\*\generator\fonttbl ...}`) a reader ignores it.
                let counts = self.stack.len() == 2 && !self.skipping();
                self.skip_group();
                if counts && name == "fonttbl" {
                    self.seen_font = true;
                } else if counts {
                    self.seen_colour = true;
                }
                if counts && self.table.is_none() {
                    let kind = if name == "fonttbl" {
                        Table::Font
                    } else {
                        Table::Colour
                    };
                    self.table = Some((self.stack.len(), kind));
                    self.table_text.clear();
                    self.table_over = false;
                    self.table_f0 = false;
                }
            }
            "stylesheet" | "info" | "header" | "headerl" | "headerr" | "headerf" | "footer"
            | "footerl" | "footerr" | "footerf" | "pict" | "object" | "listtable"
            | "listoverridetable" | "revtbl" | "rsidtbl" | "generator" | "xmlnstbl"
            | "themedata" | "colorschememapping" | "latentstyles" | "datastore" => {
                self.skip_group();
            }
            _ => {}
        }
    }

    fn skip_group(&mut self) {
        if let Some(f) = self.stack.last_mut() {
            f.skip = true;
        }
    }
}

/// The words and values of the one shape seen (MDI-FORMAT §13.6).
fn in_shape(name: &str, value: Option<i64>) -> bool {
    matches!(
        (name, value),
        ("rtf", Some(1))
            | (
                "ansi" | "fonttbl" | "colortbl" | "generator" | "fnil" | "pard" | "par",
                None
            )
            | ("ansicpg", Some(1252))
            | (
                "deff" | "f" | "fcharset" | "red" | "green" | "blue",
                Some(0)
            )
            | ("deflang" | "lang", Some(1031 | 1033))
            | ("viewkind", Some(4))
            | ("uc" | "cf", Some(1))
            | ("fs", Some(18))
    )
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b.saturating_sub(b'0')),
        b'a'..=b'f' => Some(b.saturating_sub(b'a').saturating_add(10)),
        b'A'..=b'F' => Some(b.saturating_sub(b'A').saturating_add(10)),
        _ => None,
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

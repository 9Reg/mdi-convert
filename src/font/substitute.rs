//! The bundled substitutes of spec 0001 §3a ("Named fonts", "Symbol fonts that are not there", "A
//! missing or damaged embedded font"): which of the 12 Liberation faces (S87, `vendor/liberation-fonts/`)
//! draws a font that is not found, and the character a symbol font's code stands for.
//!
//! The faces are built into the program. §3d's rules hold for every font that is *not* bundled; a
//! bundled face still goes through the rebuild and check 1 (one path for every font, which gives its
//! `cmap` and metrics), once a process at its first use, and its proof is a test, not run in a
//! conversion *(Claude's call)*.

use std::sync::OnceLock;

use super::face::fold;
use super::{Font, Origin, check_face};

/// The three families of the bundled faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Liberation Sans (metrics of Arial).
    Sans,
    /// Liberation Serif (metrics of Times New Roman).
    Serif,
    /// Liberation Mono (metrics of Courier New).
    Mono,
}

impl Family {
    fn index(self) -> usize {
        match self {
            Family::Sans => 0,
            Family::Serif => 1,
            Family::Mono => 2,
        }
    }
}

/// What a text asks for, as its LOGFONT gives it (MDI-FORMAT §3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked<'a> {
    /// The face: the LOGFONT name up to its first NUL, a leading `@` left off (§3a).
    pub name: &'a str,
    /// lfCharSet: 2 is a symbol font.
    pub charset: u8,
    /// lfPitchAndFamily: pitch in the low 2 bits (1 fixed), family in the high 4 (1 roman, 3 modern).
    pub pitch_and_family: u8,
    /// Bold asked: LOGFONT weight ≥ 600.
    pub bold: bool,
    /// Italic asked: the italic byte is not 0.
    pub italic: bool,
}

impl Asked<'_> {
    fn pitch(&self) -> u8 {
        self.pitch_and_family & 0x3
    }

    fn family(&self) -> u8 {
        self.pitch_and_family >> 4
    }
}

/// Faces asked for that are drawn in Liberation Sans (§3a, the substitute table's first line).
pub const SANS_NAMES: [&str; 27] = [
    "Arial",
    "Helvetica",
    "Tahoma",
    "Verdana",
    "MS Sans Serif",
    "Microsoft Sans Serif",
    "Segoe UI",
    "Calibri",
    "Trebuchet MS",
    "Arial Narrow",
    "Arial Black",
    "Arial Unicode MS",
    "Arial Rounded MT Bold",
    "Century Gothic",
    "Franklin Gothic Medium",
    "Franklin Gothic Book",
    "Gill Sans MT",
    "Tw Cen MT",
    "Candara",
    "Corbel",
    "Lucida Sans",
    "Lucida Sans Unicode",
    "MS Reference Sans Serif",
    "Comic Sans MS",
    "Impact",
    "System",
    "Agency FB",
];

/// Faces asked for that are drawn in Liberation Serif (§3a, second line).
pub const SERIF_NAMES: [&str; 15] = [
    "Times New Roman",
    "Times",
    "Georgia",
    "Cambria",
    "Cambria Math",
    "Constantia",
    "Garamond",
    "Palatino Linotype",
    "Book Antiqua",
    "Bookman Old Style",
    "Century",
    "Century Schoolbook",
    "MS Serif",
    "Sylfaen",
    "Rockwell",
];

/// Faces asked for that are drawn in Liberation Mono (§3a, third line).
pub const MONO_NAMES: [&str; 7] = [
    "Courier New",
    "Courier",
    "Lucida Console",
    "Consolas",
    "MS Gothic",
    "OCR A Extended",
    "OCR-B",
];

/// Symbol fonts: no substitute, the symbol rows of §3a instead (fourth line).
pub const SYMBOL_NAMES: [&str; 11] = [
    "Wingdings",
    "Wingdings 2",
    "Wingdings 3",
    "Webdings",
    "Symbol",
    "Monotype Sorts",
    "ZapfDingbats",
    "Marlett",
    "MT Extra",
    "MS Outlook",
    "Bookshelf Symbol 7",
];

/// The faces whose widths Liberation's equal (§3a): their substitute's advances are exact.
pub const EQUAL_WIDTH_NAMES: [&str; 6] = [
    "Arial",
    "Times New Roman",
    "Courier New",
    "Helvetica",
    "Times",
    "Courier",
];

/// The lfCharSet of a symbol font.
const SYMBOL_CHARSET: u8 = 2;

/// Whether `name` equals one of `names`, both as the Name rule of §3a compares them (case-folded,
/// spaces at the ends left off).
fn listed(name: &str, names: &[&str]) -> bool {
    let name = fold(name);
    !name.is_empty() && names.iter().any(|n| fold(n) == name)
}

/// The family of the substitute table's lines other than the symbol line, for `asked`: the name
/// lines, then pitch 1 or family 3 Mono, family 1 Serif, else Sans.
fn text_family(asked: &Asked<'_>) -> Family {
    if listed(asked.name, &SANS_NAMES) {
        Family::Sans
    } else if listed(asked.name, &SERIF_NAMES) {
        Family::Serif
    } else if listed(asked.name, &MONO_NAMES) || asked.pitch() == 1 || asked.family() == 3 {
        Family::Mono
    } else if asked.family() == 1 {
        Family::Serif
    } else {
        Family::Sans
    }
}

/// Whether the substitute table's symbol line is the first that fits `asked`: the Sans, Serif and
/// Mono name lines come before it, so it fits a name they do not list that is charset 2 or a listed
/// symbol name. This is the table's test, not the choice of cmap ("Which cmap is read" goes by
/// charset 2 or a font's own subtables).
#[must_use]
fn is_symbol(asked: &Asked<'_>) -> bool {
    let text_name = listed(asked.name, &SANS_NAMES)
        || listed(asked.name, &SERIF_NAMES)
        || listed(asked.name, &MONO_NAMES);
    !text_name && (asked.charset == SYMBOL_CHARSET || listed(asked.name, &SYMBOL_NAMES))
}

/// The substitute of a named font that is not found (§3a): the first line of the table that fits.
/// `None` where that is the symbol line ([`is_symbol`]): its codes go by [`symbol`], drawn in
/// [`Substitute::symbols`]. A listed Sans, Serif or Mono name has its line whatever its charset.
#[must_use]
pub fn substitute(asked: &Asked<'_>) -> Option<Substitute> {
    if is_symbol(asked) {
        return None;
    }
    Some(substitute_text(asked))
}

/// The substitute that draws the letters of a missing or damaged embedded font (§3a): the table for
/// the face's name, pitch and family; the symbol line is passed over, as the letters are text and a
/// text font always has a substitute *(Claude's call)*.
#[must_use]
pub fn substitute_text(asked: &Asked<'_>) -> Substitute {
    // The symbol line is skipped, so a listed symbol name is no line at all and falls to pitch and
    // family; charset is not read.
    Substitute {
        family: text_family(asked),
        bold: asked.bold,
        italic: asked.italic,
        widths_equal: listed(asked.name, &EQUAL_WIDTH_NAMES),
    }
}

/// One of the 12 bundled faces, chosen for a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Substitute {
    family: Family,
    bold: bool,
    italic: bool,
    widths_equal: bool,
}

/// A bundled face loaded: the font as krilla's, and the steps check 1's composite walk took on it,
/// which a file charges to its 100 000 000 (spec 0001 §8) at the face's first use in it.
#[derive(Debug)]
pub struct Bundled {
    font: Font,
    work: u64,
}

impl Bundled {
    /// The face, after the rebuild and check 1.
    #[must_use]
    pub fn font(&self) -> &Font {
        &self.font
    }

    /// The steps of check 1's composite walk. A bundled face is the last resort and is never
    /// refused for the file's budget: the caller charges this with saturation (what is left is
    /// taken, not refused) and draws the face all the same (spec 0001 §3d, §8).
    #[must_use]
    pub fn work(&self) -> u64 {
        self.work
    }
}

/// The 12 faces: the file's bytes and its full name (name ID 4), by [`face_index`].
const FACES: [(&[u8], &str); 12] = [
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSans-Regular.ttf"),
        "Liberation Sans",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSans-Italic.ttf"),
        "Liberation Sans Italic",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSans-Bold.ttf"),
        "Liberation Sans Bold",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSans-BoldItalic.ttf"),
        "Liberation Sans Bold Italic",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSerif-Regular.ttf"),
        "Liberation Serif",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSerif-Italic.ttf"),
        "Liberation Serif Italic",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSerif-Bold.ttf"),
        "Liberation Serif Bold",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationSerif-BoldItalic.ttf"),
        "Liberation Serif Bold Italic",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationMono-Regular.ttf"),
        "Liberation Mono",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationMono-Italic.ttf"),
        "Liberation Mono Italic",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationMono-Bold.ttf"),
        "Liberation Mono Bold",
    ),
    (
        include_bytes!("../../vendor/liberation-fonts/LiberationMono-BoldItalic.ttf"),
        "Liberation Mono Bold Italic",
    ),
];

/// The bundled faces loaded, each at its first use and then for the process.
static LOADED: [OnceLock<Option<Bundled>>; 12] = [const { OnceLock::new() }; 12];

/// The place of a face in [`FACES`]: 4 a family, then italic, then bold.
fn face_index(family: Family, bold: bool, italic: bool) -> usize {
    family.index() * 4 + usize::from(bold) * 2 + usize::from(italic)
}

impl Substitute {
    /// The face that draws a symbol font's characters (§3a: "the character from Liberation Sans"), in
    /// the style asked *(Claude's call: all 12 have the same characters)*. Widths are never equal.
    #[must_use]
    pub fn symbols(bold: bool, italic: bool) -> Substitute {
        Substitute {
            family: Family::Sans,
            bold,
            italic,
            widths_equal: false,
        }
    }

    /// Liberation Sans, Serif or Mono.
    #[must_use]
    pub fn family(&self) -> Family {
        self.family
    }

    /// Bold: the style asked, which every family has.
    #[must_use]
    pub fn bold(&self) -> bool {
        self.bold
    }

    /// Italic: the style asked, which every family has.
    #[must_use]
    pub fn italic(&self) -> bool {
        self.italic
    }

    /// Whether the face asked for has the substitute's widths (§3a: Arial, Times New Roman, Courier
    /// New, Helvetica, Times, Courier): a text without Dx is then exact, else `no-advances`.
    #[must_use]
    pub fn widths_equal(&self) -> bool {
        self.widths_equal
    }

    /// The face's full name (name ID 4), the report's `fonts[].used`.
    #[must_use]
    pub fn full_name(&self) -> &'static str {
        self.entry().1
    }

    /// The face's file as it is bundled.
    #[must_use]
    pub fn bytes(&self) -> &'static [u8] {
        self.entry().0
    }

    /// The face rebuilt and through check 1, made at its first use in the process. `None` if it
    /// failed, which the tests rule out.
    #[must_use]
    pub fn face(&self) -> Option<&'static Bundled> {
        let i = face_index(self.family, self.bold, self.italic);
        LOADED.get(i)?.get_or_init(|| load(self.bytes())).as_ref()
    }

    /// The face's place among the 12 (under 12): one id a bundled face and file in
    /// [`Faces`](super::Faces), and its check-1 work charged once.
    #[must_use]
    pub(crate) fn index(&self) -> usize {
        face_index(self.family, self.bold, self.italic)
    }

    fn entry(&self) -> (&'static [u8], &'static str) {
        let i = face_index(self.family, self.bold, self.italic);
        // `face_index` is under 12 by its making; the default is never taken.
        FACES.get(i).copied().unwrap_or_default()
    }
}

/// The rebuild and check 1 of a bundled face, without the proof.
fn load(bytes: &[u8]) -> Option<Bundled> {
    let checked = check_face(bytes, 0, Origin::File).ok()?;
    let work = checked.work;
    Some(Bundled {
        font: Font::of_checked(checked)?,
        work,
    })
}

/// The symbol fonts of §3a whose codes have rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rows {
    Wingdings,
    MonotypeSorts,
    Symbol,
}

/// Wingdings' rows (§3a; S80 but 6C and 6E).
const WINGDINGS: [(u8, u16); 33] = [
    (0x6C, 0x25CF),
    (0x6E, 0x25A0),
    (0x4A, 0x263A),
    (0x52, 0x263C),
    (0x9E, 0x2219),
    (0x9F, 0x2022),
    (0xA7, 0x25AA),
    (0x71, 0x2751),
    (0x72, 0x2752),
    (0x74, 0x29EB),
    (0x75, 0x25C6),
    (0x76, 0x2756),
    (0xFC, 0x2713),
    (0x81, 0x2780),
    (0x82, 0x2781),
    (0x83, 0x2782),
    (0x84, 0x2783),
    (0x85, 0x2784),
    (0x86, 0x2785),
    (0x87, 0x2786),
    (0x88, 0x2787),
    (0x89, 0x2788),
    (0x8A, 0x2789),
    (0x8C, 0x278A),
    (0x8D, 0x278B),
    (0x8E, 0x278C),
    (0x8F, 0x278D),
    (0x90, 0x278E),
    (0x91, 0x278F),
    (0x92, 0x2790),
    (0x93, 0x2791),
    (0x94, 0x2792),
    (0x95, 0x2793),
];

/// Monotype Sorts' row (§3a).
const MONOTYPE_SORTS: [(u8, u16); 1] = [(0x6C, 0x25CF)];

/// Symbol's 189 codes as S79 gives them (`specs/SYMBOL-TABLE.md`), before §3a's rule for the
/// corporate-use values ([`symbol_value`]).
#[rustfmt::skip]
const SYMBOL: [(u8, u16); 189] = [
    (0x20, 0x0020), (0x21, 0x0021), (0x22, 0x2200), (0x23, 0x0023), (0x24, 0x2203), (0x25, 0x0025),
    (0x26, 0x0026), (0x27, 0x220B), (0x28, 0x0028), (0x29, 0x0029), (0x2A, 0x2217), (0x2B, 0x002B),
    (0x2C, 0x002C), (0x2D, 0x2212), (0x2E, 0x002E), (0x2F, 0x002F), (0x30, 0x0030), (0x31, 0x0031),
    (0x32, 0x0032), (0x33, 0x0033), (0x34, 0x0034), (0x35, 0x0035), (0x36, 0x0036), (0x37, 0x0037),
    (0x38, 0x0038), (0x39, 0x0039), (0x3A, 0x003A), (0x3B, 0x003B), (0x3C, 0x003C), (0x3D, 0x003D),
    (0x3E, 0x003E), (0x3F, 0x003F), (0x40, 0x2245), (0x41, 0x0391), (0x42, 0x0392), (0x43, 0x03A7),
    (0x44, 0x0394), (0x45, 0x0395), (0x46, 0x03A6), (0x47, 0x0393), (0x48, 0x0397), (0x49, 0x0399),
    (0x4A, 0x03D1), (0x4B, 0x039A), (0x4C, 0x039B), (0x4D, 0x039C), (0x4E, 0x039D), (0x4F, 0x039F),
    (0x50, 0x03A0), (0x51, 0x0398), (0x52, 0x03A1), (0x53, 0x03A3), (0x54, 0x03A4), (0x55, 0x03A5),
    (0x56, 0x03C2), (0x57, 0x03A9), (0x58, 0x039E), (0x59, 0x03A8), (0x5A, 0x0396), (0x5B, 0x005B),
    (0x5C, 0x2234), (0x5D, 0x005D), (0x5E, 0x22A5), (0x5F, 0x005F), (0x60, 0xF8E5), (0x61, 0x03B1),
    (0x62, 0x03B2), (0x63, 0x03C7), (0x64, 0x03B4), (0x65, 0x03B5), (0x66, 0x03C6), (0x67, 0x03B3),
    (0x68, 0x03B7), (0x69, 0x03B9), (0x6A, 0x03D5), (0x6B, 0x03BA), (0x6C, 0x03BB), (0x6D, 0x00B5),
    (0x6E, 0x03BD), (0x6F, 0x03BF), (0x70, 0x03C0), (0x71, 0x03B8), (0x72, 0x03C1), (0x73, 0x03C3),
    (0x74, 0x03C4), (0x75, 0x03C5), (0x76, 0x03D6), (0x77, 0x03C9), (0x78, 0x03BE), (0x79, 0x03C8),
    (0x7A, 0x03B6), (0x7B, 0x007B), (0x7C, 0x007C), (0x7D, 0x007D), (0x7E, 0x223C), (0xA0, 0x20AC),
    (0xA1, 0x03D2), (0xA2, 0x2032), (0xA3, 0x2264), (0xA4, 0x2044), (0xA5, 0x221E), (0xA6, 0x0192),
    (0xA7, 0x2663), (0xA8, 0x2666), (0xA9, 0x2665), (0xAA, 0x2660), (0xAB, 0x2194), (0xAC, 0x2190),
    (0xAD, 0x2191), (0xAE, 0x2192), (0xAF, 0x2193), (0xB0, 0x00B0), (0xB1, 0x00B1), (0xB2, 0x2033),
    (0xB3, 0x2265), (0xB4, 0x00D7), (0xB5, 0x221D), (0xB6, 0x2202), (0xB7, 0x2022), (0xB8, 0x00F7),
    (0xB9, 0x2260), (0xBA, 0x2261), (0xBB, 0x2248), (0xBC, 0x2026), (0xBD, 0xF8E6), (0xBE, 0xF8E7),
    (0xBF, 0x21B5), (0xC0, 0x2135), (0xC1, 0x2111), (0xC2, 0x211C), (0xC3, 0x2118), (0xC4, 0x2297),
    (0xC5, 0x2295), (0xC6, 0x2205), (0xC7, 0x2229), (0xC8, 0x222A), (0xC9, 0x2283), (0xCA, 0x2287),
    (0xCB, 0x2284), (0xCC, 0x2282), (0xCD, 0x2286), (0xCE, 0x2208), (0xCF, 0x2209), (0xD0, 0x2220),
    (0xD1, 0x2207), (0xD2, 0xF6DA), (0xD3, 0xF6D9), (0xD4, 0xF6DB), (0xD5, 0x220F), (0xD6, 0x221A),
    (0xD7, 0x22C5), (0xD8, 0x00AC), (0xD9, 0x2227), (0xDA, 0x2228), (0xDB, 0x21D4), (0xDC, 0x21D0),
    (0xDD, 0x21D1), (0xDE, 0x21D2), (0xDF, 0x21D3), (0xE0, 0x25CA), (0xE1, 0x2329), (0xE2, 0xF8E8),
    (0xE3, 0xF8E9), (0xE4, 0xF8EA), (0xE5, 0x2211), (0xE6, 0xF8EB), (0xE7, 0xF8EC), (0xE8, 0xF8ED),
    (0xE9, 0xF8EE), (0xEA, 0xF8EF), (0xEB, 0xF8F0), (0xEC, 0xF8F1), (0xED, 0xF8F2), (0xEE, 0xF8F3),
    (0xEF, 0xF8F4), (0xF1, 0x232A), (0xF2, 0x222B), (0xF3, 0x2320), (0xF4, 0xF8F5), (0xF5, 0x2321),
    (0xF6, 0xF8F6), (0xF7, 0xF8F7), (0xF8, 0xF8F8), (0xF9, 0xF8F9), (0xFA, 0xF8FA), (0xFB, 0xF8FB),
    (0xFC, 0xF8FC), (0xFD, 0xF8FD), (0xFE, 0xF8FE),
];

/// Symbol's value of `low` by §3a: D2 to D4 and E2 to E4 (the registered, copyright and trade mark
/// signs, serif and sans) are 00AE, 00A9, 2122; another corporate-use value (F6D9 to F6DB, F8E5 to
/// F8FE) is no character.
fn symbol_value(low: u8) -> Option<u16> {
    match low {
        0xD2 | 0xE2 => return Some(0x00AE),
        0xD3 | 0xE3 => return Some(0x00A9),
        0xD4 | 0xE4 => return Some(0x2122),
        _ => {}
    }
    let value = row(&SYMBOL, low)?;
    let corporate = (0xF6D9..=0xF6DB).contains(&value) || (0xF8E5..=0xF8FE).contains(&value);
    (!corporate).then_some(value)
}

fn row(rows: &[(u8, u16)], low: u8) -> Option<u16> {
    rows.iter().find(|&&(c, _)| c == low).map(|&(_, v)| v)
}

/// Which rows a symbol face has, by its name as the Name rule compares it.
fn rows_of(name: &str) -> Option<Rows> {
    let name = fold(name);
    [
        ("wingdings", Rows::Wingdings),
        ("monotype sorts", Rows::MonotypeSorts),
        ("symbol", Rows::Symbol),
    ]
    .into_iter()
    .find(|&(n, _)| n == name)
    .map(|(_, r)| r)
}

/// The character a symbol font's code stands for (§3a's symbol rows): for Wingdings, Monotype Sorts
/// and Symbol, by `face` as the Name rule compares it, the row of the unit's low byte. `None` when the
/// face or the code has no row, or the unit is not a symbol code (outside 0 to FF and F000 to F0FF).
///
/// The caller draws the character from [`Substitute::symbols`] where that face has it, else the
/// missing glyph with the character as its text; and, for a symbol font that is found, uses it as
/// the text of the code. For `None` the caller gives a code with no row the text U+F000 + the low
/// byte (a low byte 20 or 00 to 1F: the space or the control itself), and a unit that is no symbol
/// code the missing glyph with its own character as its text (spec 0001 §3a, "Which cmap is read").
#[must_use]
pub fn symbol(face: &str, unit: u16) -> Option<char> {
    if unit > 0xFF && !(0xF000..=0xF0FF).contains(&unit) {
        return None;
    }
    let low = u8::try_from(unit & 0xFF).ok()?;
    let value = match rows_of(face)? {
        Rows::Wingdings => row(&WINGDINGS, low)?,
        Rows::MonotypeSorts => row(&MONOTYPE_SORTS, low)?,
        Rows::Symbol => symbol_value(low)?,
    };
    char::from_u32(u32::from(value))
}

/// Whether `unit` of `face` is drawn from the bundled face whether or not the font is there
/// (§3a's table: Wingdings 6C and 6E, Monotype Sorts 6C, as U+25CF and U+25A0): its [`symbol`]
/// character in [`Substitute::symbols`].
#[must_use]
pub fn symbol_always(face: &str, unit: u16) -> bool {
    if unit > 0xFF && !(0xF000..=0xF0FF).contains(&unit) {
        return false;
    }
    let low = unit & 0xFF;
    match rows_of(face) {
        Some(Rows::Wingdings) => low == 0x6C || low == 0x6E,
        Some(Rows::MonotypeSorts) => low == 0x6C,
        _ => false,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use crate::font::name::{self, Record};
    use crate::font::sfnt::{be16, be32, directory};
    use crate::font::{Lookup, Proofs, prove_face};

    fn asked(name: &str, charset: u8, pitch_and_family: u8) -> Asked<'_> {
        Asked {
            name,
            charset,
            pitch_and_family,
            bold: false,
            italic: false,
        }
    }

    fn family_of(name: &str) -> Option<Family> {
        substitute(&asked(name, 0, 0)).map(|s| s.family())
    }

    fn all() -> Vec<Substitute> {
        let mut out = Vec::new();
        for family in [Family::Sans, Family::Serif, Family::Mono] {
            for bold in [false, true] {
                for italic in [false, true] {
                    out.push(Substitute {
                        family,
                        bold,
                        italic,
                        widths_equal: false,
                    });
                }
            }
        }
        out
    }

    fn sans() -> &'static Font {
        Substitute::symbols(false, false).face().unwrap().font()
    }

    #[test]
    fn every_name_of_the_table_gets_its_line() {
        for (names, want) in [
            (&SANS_NAMES[..], Some(Family::Sans)),
            (&SERIF_NAMES[..], Some(Family::Serif)),
            (&MONO_NAMES[..], Some(Family::Mono)),
            (&SYMBOL_NAMES[..], None),
        ] {
            for name in names {
                // A family that says otherwise, and a fixed pitch, do not move a listed name.
                for pf in [0x00, 0x11, 0x31, 0x41] {
                    assert_eq!(
                        substitute(&asked(name, 0, pf)).map(|s| s.family()),
                        want,
                        "{name} {pf:#x}"
                    );
                }
            }
        }
        assert_eq!(SANS_NAMES.len() + SERIF_NAMES.len() + MONO_NAMES.len(), 49);
    }

    #[test]
    fn names_are_compared_case_folded_with_the_ends_trimmed() {
        assert_eq!(family_of("  times new roman "), Some(Family::Serif));
        assert_eq!(family_of("COURIER NEW"), Some(Family::Mono));
        assert_eq!(family_of("wInGdInGs"), None);
        // Inner spaces count: not a listed name, so the last line.
        assert_eq!(family_of("TimesNew Roman"), Some(Family::Sans));
        assert_eq!(family_of("Courier  New"), Some(Family::Sans));
        assert_eq!(family_of(""), Some(Family::Sans));
    }

    #[test]
    fn the_name_lines_come_before_the_symbol_line() {
        // Spec 0001 §3a, "the first line that fits": a listed text name is its line at charset 2.
        for (name, family) in [
            ("Arial", Family::Sans),
            ("Times New Roman", Family::Serif),
            ("Courier New", Family::Mono),
        ] {
            let s = substitute(&asked(name, 2, 0)).unwrap();
            assert_eq!(s.family(), family, "{name}");
            assert!(!is_symbol(&asked(name, 2, 0)), "{name}");
        }
        // An unlisted name at charset 2 reaches the symbol line, before pitch and family.
        assert!(substitute(&asked("Unlisted", 2, 0x31)).is_none());
        assert!(is_symbol(&asked("Unlisted", 2, 0x31)));
        // A listed symbol name is the symbol line at any charset.
        assert!(substitute(&asked("Wingdings", 0, 0)).is_none());
        assert!(substitute(&asked("Wingdings", 2, 0)).is_none());
        assert!(substitute(&asked("Arial", 1, 0)).is_some());
        assert!(is_symbol(&asked("Marlett", 0, 0)));
        assert!(!is_symbol(&asked("Wingdings 4", 0, 0)));
    }

    #[test]
    fn an_unlisted_name_goes_by_pitch_then_family() {
        let f = |pf| substitute(&asked("Unlisted Face", 0, pf)).unwrap().family();
        // Pitch 1 (fixed), any family.
        for family in 0..16u8 {
            assert_eq!(f((family << 4) | 1), Family::Mono, "{family}");
        }
        // Family 3 (modern), any pitch.
        for pitch in 0..4u8 {
            assert_eq!(f(0x30 | pitch), Family::Mono, "{pitch}");
        }
        // Family 1 (roman), pitch 0 or 2 (variable) or 3.
        for pitch in [0, 2, 3] {
            assert_eq!(f(0x10 | pitch), Family::Serif, "{pitch}");
        }
        // Any other.
        for family in [0u8, 2, 4, 5, 6, 15] {
            for pitch in [0, 2, 3] {
                assert_eq!(f((family << 4) | pitch), Family::Sans, "{family} {pitch}");
            }
        }
    }

    #[test]
    fn widths_are_equal_for_the_six_names_only() {
        for name in EQUAL_WIDTH_NAMES {
            assert!(
                substitute(&asked(name, 0, 0)).unwrap().widths_equal(),
                "{name}"
            );
            assert!(substitute_text(&asked(name, 0, 0)).widths_equal(), "{name}");
        }
        for name in SANS_NAMES.iter().chain(&SERIF_NAMES).chain(&MONO_NAMES) {
            let equal = substitute(&asked(name, 0, 0)).unwrap().widths_equal();
            assert_eq!(equal, EQUAL_WIDTH_NAMES.contains(name), "{name}");
        }
        assert!(
            !substitute(&asked("Unlisted", 0, 0x31))
                .unwrap()
                .widths_equal()
        );
        assert!(!Substitute::symbols(true, true).widths_equal());
    }

    #[test]
    fn the_style_asked_picks_one_of_the_four_faces() {
        for (bold, italic, suffix) in [
            (false, false, ""),
            (true, false, " Bold"),
            (false, true, " Italic"),
            (true, true, " Bold Italic"),
        ] {
            for (name, family) in [("Arial", "Sans"), ("Times", "Serif"), ("Consolas", "Mono")] {
                let s = substitute(&Asked {
                    bold,
                    italic,
                    ..asked(name, 0, 0)
                })
                .unwrap();
                assert_eq!((s.bold(), s.italic()), (bold, italic));
                assert_eq!(s.full_name(), format!("Liberation {family}{suffix}"));
            }
        }
    }

    #[test]
    fn an_embedded_face_always_has_a_substitute() {
        // The symbol line is passed over and charset is not read.
        assert_eq!(
            substitute_text(&asked("Symbol", 2, 0x10)).family(),
            Family::Serif
        );
        assert_eq!(
            substitute_text(&asked("Wingdings", 2, 0)).family(),
            Family::Sans
        );
        assert_eq!(
            substitute_text(&asked("private face", 2, 0x31)).family(),
            Family::Mono
        );
        assert_eq!(
            substitute_text(&asked("Georgia", 0, 0x31)).family(),
            Family::Serif
        );
    }

    /// The name ID 4 records of platform 3 of a face.
    fn full_names(bytes: &[u8]) -> Vec<String> {
        let dir = directory(bytes, 0, Origin::File).unwrap();
        name::records(dir.get(b"name").unwrap())
            .iter()
            .filter(|r| r.platform == 3 && r.id == 4)
            .filter_map(Record::text)
            .collect()
    }

    #[test]
    fn each_face_is_the_file_its_full_name_says() {
        for s in all() {
            let names = full_names(s.bytes());
            assert!(!names.is_empty());
            assert!(names.iter().all(|n| n == s.full_name()), "{names:?}");
        }
    }

    /// Spec 0001 §3d: the bundled fonts are not checked in a conversion, so all 12 go through the
    /// directory, the rebuild, check 1 and the proof here.
    #[test]
    fn all_12_faces_pass_check_1_and_the_proof() {
        let mut proofs = Proofs::new();
        for s in all() {
            let font = prove_face(s.bytes(), 0, Origin::File, &mut proofs).unwrap();
            let loaded = s.face().unwrap();
            assert_eq!(font.glyphs(), loaded.font().glyphs(), "{}", s.full_name());
            assert_eq!(font.file_bytes(), loaded.font().file_bytes());
            assert!(loaded.work() > 0);
            assert!(!loaded.font().is_symbol_font());
        }
        assert_eq!(proofs.run(), 12);
    }

    #[test]
    fn a_face_is_loaded_once() {
        let s = substitute(&asked("Arial", 0, 0)).unwrap();
        assert!(std::ptr::eq(s.face().unwrap(), s.face().unwrap()));
    }

    /// Spec 0001 §3a, "Text without Dx": the font's advance is its `hmtx` entry, a glyph past
    /// numberOfHMetrics the last one; read here from each bundled file as it is, apart from the
    /// font's own reading of its rebuilt bytes.
    #[test]
    fn a_glyphs_advance_is_its_hmtx_entry_in_all_12() {
        for (bytes, _) in FACES {
            let dir = directory(bytes, 0, Origin::File).unwrap();
            let h = be16(dir.get(b"hhea").unwrap(), 34).unwrap();
            let hmtx = dir.get(b"hmtx").unwrap();
            let font = load(bytes).unwrap().font;
            let n = font.glyphs();
            for g in 0..n {
                let i = usize::from(g.min(h - 1));
                let want = f32::from(be16(hmtx, 4 * i).unwrap());
                assert_eq!(font.advance(g), Some(want), "glyph {g}");
            }
            assert_eq!(font.advance(n), None);
            assert_eq!(font.advance(u16::MAX), None);
        }
        // Arial's metrics: 'A' is 1366 of 2048 in Liberation Sans.
        let sans = substitute(&asked("Arial", 0, 0)).unwrap();
        let font = sans.face().unwrap().font();
        let a = font.glyph(u32::from('A'), Lookup::Unicode);
        assert_eq!(font.advance(a), Some(1366.0));
    }

    /// A font whose numberOfHMetrics is 1 gives every glyph the one advance.
    #[test]
    fn one_long_metric_is_every_glyphs_advance() {
        let mut blank = crate::font::Blank::new();
        let (font, id) = blank.glyph('x').unwrap();
        assert_eq!(font.advance(id), Some(500.0));
        assert_eq!(font.advance(1), Some(500.0));
    }

    /// The (platform, encoding, format) of each subtable of a face's `cmap`.
    fn subtables(bytes: &[u8]) -> Vec<(u16, u16, u16)> {
        let dir = directory(bytes, 0, Origin::File).unwrap();
        let cmap = dir.get(b"cmap").unwrap();
        let count = usize::from(be16(cmap, 2).unwrap());
        (0..count)
            .map(|i| {
                let at = 4 + 8 * i;
                let offset = usize::try_from(be32(cmap, at + 4).unwrap()).unwrap();
                (
                    be16(cmap, at).unwrap(),
                    be16(cmap, at + 2).unwrap(),
                    be16(cmap, offset).unwrap(),
                )
            })
            .collect()
    }

    /// Spec 0001 §3a, "Which cmap is read": the 12 Liberation fonts have (0,3), (1,0) format 6 and
    /// (3,1).
    #[test]
    fn all_12_have_the_cmaps_the_spec_says() {
        for s in all() {
            assert_eq!(
                subtables(s.bytes()),
                [(0, 3, 4), (1, 0, 6), (3, 1, 4)],
                "{}",
                s.full_name()
            );
        }
    }

    #[test]
    fn wingdings_rows() {
        let want: [(u16, u32); 13] = [
            (0x6C, 0x25CF),
            (0x6E, 0x25A0),
            (0x4A, 0x263A),
            (0x52, 0x263C),
            (0x9E, 0x2219),
            (0x9F, 0x2022),
            (0xA7, 0x25AA),
            (0x71, 0x2751),
            (0x72, 0x2752),
            (0x74, 0x29EB),
            (0x75, 0x25C6),
            (0x76, 0x2756),
            (0xFC, 0x2713),
        ];
        for (code, c) in want {
            assert_eq!(
                symbol("Wingdings", code).map(u32::from),
                Some(c),
                "{code:#x}"
            );
            assert_eq!(symbol("wingdings", 0xF000 | code).map(u32::from), Some(c));
        }
        for i in 0..10u16 {
            assert_eq!(
                symbol("Wingdings", 0x81 + i),
                char::from_u32(0x2780 + u32::from(i))
            );
            assert_eq!(
                symbol("Wingdings", 0x8C + i),
                char::from_u32(0x278A + u32::from(i))
            );
        }
        assert_eq!(symbol("Wingdings", 0x8B), None);
        assert_eq!(symbol("Wingdings", 0x41), None);
        assert_eq!(WINGDINGS.len(), 13 + 20);
    }

    #[test]
    fn monotype_sorts_has_one_row_and_other_symbol_fonts_none() {
        assert_eq!(symbol("Monotype Sorts", 0x6C), Some('\u{25CF}'));
        assert_eq!(symbol("Monotype Sorts", 0x6E), None);
        for name in SYMBOL_NAMES {
            if !matches!(name, "Wingdings" | "Monotype Sorts" | "Symbol") {
                assert!((0..=0xFFu16).all(|c| symbol(name, c).is_none()), "{name}");
            }
        }
        assert_eq!(symbol("Arial", 0x6C), None);
    }

    #[test]
    fn a_unit_outside_the_symbol_codes_has_no_row() {
        for unit in [0x016C, 0x2022, 0xEF6C, 0xF16C, 0xFF6C] {
            assert_eq!(symbol("Wingdings", unit), None, "{unit:#x}");
            assert_eq!(symbol("Symbol", unit), None, "{unit:#x}");
        }
        assert_eq!(symbol("Symbol", 0xF041), Some('\u{0391}'));
    }

    #[test]
    fn the_bullet_rows_are_always_drawn_from_the_substitute() {
        for unit in [0x6C, 0x6E, 0xF06C, 0xF06E] {
            assert!(symbol_always("wingdings ", unit), "{unit:#x}");
        }
        assert!(symbol_always("Monotype Sorts", 0x6C));
        assert!(!symbol_always("Monotype Sorts", 0x6E));
        for (name, unit) in [
            ("Wingdings", 0x4A),
            ("Wingdings", 0x016C),
            ("Wingdings", 0x226C),
            ("Symbol", 0x6C),
            ("Arial", 0x6C),
        ] {
            assert!(!symbol_always(name, unit), "{name} {unit:#x}");
        }
    }

    #[test]
    fn symbol_has_its_189_codes_with_the_corporate_rule() {
        assert!(SYMBOL.windows(2).all(|w| w[0].0 < w[1].0));
        let mut some = 0;
        for code in 0..=0xFFu16 {
            if symbol("Symbol", code).is_some() {
                some += 1;
            }
        }
        // 189, less the 23 corporate-use codes that are the box.
        assert_eq!(some, 166);
        for (code, c) in [(0xD2, 0xAE), (0xD3, 0xA9), (0xD4, 0x2122)] {
            assert_eq!(symbol("Symbol", code).map(u32::from), Some(c));
            assert_eq!(symbol("Symbol", code + 0x10).map(u32::from), Some(c));
        }
        for code in [0x60, 0xBD, 0xBE, 0xE6, 0xEF, 0xF4, 0xF6, 0xFE] {
            assert_eq!(symbol("Symbol", code), None, "{code:#x}");
        }
        // Codes S79 does not give.
        for code in [0x1F, 0x7F, 0x80, 0x9F, 0xF0, 0xFF] {
            assert_eq!(symbol("Symbol", code), None, "{code:#x}");
        }
        assert_eq!(symbol("Symbol", 0x20), Some(' '));
        assert_eq!(symbol("Symbol", 0x44), Some('\u{0394}'));
        assert_eq!(symbol("Symbol", 0xB7), Some('\u{2022}'));
    }

    /// Whether every one of the 12 faces has `c`, or none: §3a says all 12 are alike.
    fn in_liberation(c: char) -> bool {
        let has: Vec<bool> = all()
            .iter()
            .map(|s| {
                s.face()
                    .unwrap()
                    .font()
                    .glyph(u32::from(c), Lookup::Unicode)
                    != 0
            })
            .collect();
        assert!(has.iter().all(|&h| h == has[0]), "{:04X}", u32::from(c));
        has[0]
    }

    /// §3a's "Drawn" column: yes for the first two Wingdings rows, a box for the others.
    #[test]
    fn liberation_draws_what_the_wingdings_rows_say() {
        for code in [0x6C, 0x6E, 0x4A, 0x52, 0x9E, 0x9F, 0xA7] {
            assert!(
                in_liberation(symbol("Wingdings", code).unwrap()),
                "{code:#x}"
            );
        }
        assert!(in_liberation(symbol("Monotype Sorts", 0x6C).unwrap()));
        let boxes = [0x71u16, 0x72, 0x74, 0x75, 0x76, 0xFC]
            .into_iter()
            .chain(0x81..=0x8A)
            .chain(0x8C..=0x95);
        for code in boxes {
            assert!(
                !in_liberation(symbol("Wingdings", code).unwrap()),
                "{code:#x}"
            );
        }
    }

    /// §3a: Symbol's codes are drawn by Liberation for 130 of 189; the rest are the box.
    #[test]
    fn liberation_draws_130_of_symbols_189_codes() {
        let drawn = SYMBOL
            .iter()
            .filter_map(|&(code, _)| symbol("Symbol", u16::from(code)))
            .filter(|&c| in_liberation(c))
            .count();
        assert_eq!(drawn, 130);
    }

    /// §3a: dagger and double dagger need no row, as all 12 have them.
    #[test]
    fn all_12_have_the_daggers() {
        assert!(in_liberation('\u{2020}'));
        assert!(in_liberation('\u{2021}'));
    }

    #[test]
    fn letters_a_substitute_lacks_have_no_glyph() {
        let font = sans();
        for c in ['\u{4E00}', '\u{0915}', '\u{1F600}', '\u{2751}', '\u{E000}'] {
            assert_eq!(font.glyph(u32::from(c), Lookup::Unicode), 0, "{c:?}");
        }
        for c in ['A', 'z', 'é', '€', '\u{0416}', '\u{03A9}'] {
            assert_ne!(font.glyph(u32::from(c), Lookup::Unicode), 0, "{c:?}");
        }
    }

    #[test]
    fn a_substitute_draws_in_the_writer() {
        let font = sans();
        let g = font.glyph(u32::from('A'), Lookup::Unicode);
        let run = font.run((10.0, 20.0), 12.0, &[(g, 'A', 0.6)]).unwrap();
        assert_eq!(run.len(), 1);
    }

    // The tables below are checked against the spec's text, not against the code's own lists.

    const SPEC: &str = include_str!("../../specs/0001-mdi-to-pdf.md");
    const SYMBOL_TABLE: &str = include_str!("../../specs/SYMBOL-TABLE.md");

    /// The first cells of the rows of §3a's "first line that fits" table, split by ", ", and the
    /// last cell of each row.
    fn spec_lines() -> Vec<(String, String)> {
        let after = SPEC
            .split("The first line that fits:")
            .nth(1)
            .expect("spec 0001 §3a: the words \"The first line that fits:\" moved");
        after
            .lines()
            .map(str::trim)
            .skip_while(|l| !l.starts_with('|'))
            .take_while(|l| l.starts_with('|')) // to the table's end
            .skip(2) // the header and its rule
            .map(|l| {
                let cells: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
                assert_eq!(cells.len(), 2, "{l}");
                (cells[0].to_string(), cells[1].to_string())
            })
            .collect()
    }

    fn names_of(cell: &str) -> Vec<String> {
        cell.split(", ").map(str::to_string).collect()
    }

    #[test]
    fn the_name_lists_are_the_specs() {
        let lines = spec_lines();
        assert_eq!(lines.len(), 7);
        assert_eq!(lines[0].1, "Sans");
        assert_eq!(lines[1].1, "Serif");
        assert_eq!(lines[2].1, "Mono");
        assert_eq!(names_of(&lines[0].0), SANS_NAMES);
        assert_eq!(names_of(&lines[1].0), SERIF_NAMES);
        assert_eq!(names_of(&lines[2].0), MONO_NAMES);
        let symbol_cell = lines[3]
            .0
            .strip_prefix("charset 2, or ")
            .expect("spec 0001 §3a: the symbol line no longer begins \"charset 2, or \"");
        assert_eq!(names_of(symbol_cell), SYMBOL_NAMES);
        assert!(lines[3].1.starts_with("none"));
        // The last three lines, and no row added or lost (the table is read to its end).
        assert_eq!(
            lines[4],
            (
                "pitch 1 (fixed), or family 3".to_string(),
                "Mono".to_string()
            )
        );
        assert_eq!(
            lines[5],
            ("family 1 (roman)".to_string(), "Serif".to_string())
        );
        assert_eq!(lines[6], ("any other".to_string(), "Sans".to_string()));
    }

    #[test]
    fn the_equal_width_names_are_the_specs() {
        let after = SPEC
            .split("Widths are equal only for ")
            .nth(1)
            .expect("spec 0001 §3a: the sentence \"Widths are equal only for\" moved");
        let sentence = after
            .split(';')
            .next()
            .expect("spec 0001 §3a: the equal-widths sentence has no end");
        let sentence = sentence
            .replace(" *(Claude's call)*", "")
            .replace(" and ", ", ");
        assert_eq!(names_of(&sentence), EQUAL_WIDTH_NAMES);
    }

    #[test]
    fn the_symbol_rows_are_the_spec_tables() {
        let block = SYMBOL_TABLE
            .split("```")
            .nth(1)
            .expect("specs/SYMBOL-TABLE.md: the code block moved");
        let words: Vec<&str> = block.split_whitespace().collect();
        assert_eq!(words.len(), 189 * 2);
        let mut rows = std::collections::BTreeMap::new();
        for pair in words.chunks(2) {
            let code =
                u8::from_str_radix(pair[0], 16).expect("specs/SYMBOL-TABLE.md: a code is not hex");
            let value = u32::from_str_radix(pair[1], 16)
                .expect("specs/SYMBOL-TABLE.md: a value is not hex");
            rows.insert(code, value);
        }
        assert_eq!(rows.len(), 189);
        for code in 0..=0xFFu8 {
            // The corporate-use values are the box, but D2 to D4 and E2 to E4 (the spec's rule).
            let want = match (code, rows.get(&code)) {
                (0xD2 | 0xE2, _) => Some(0x00AE),
                (0xD3 | 0xE3, _) => Some(0x00A9),
                (0xD4 | 0xE4, _) => Some(0x2122),
                (_, Some(v)) if (0xF6D9..=0xF6DB).contains(v) || (0xF8E5..=0xF8FE).contains(v) => {
                    None
                }
                (_, v) => v.copied(),
            };
            let got = symbol("Symbol", u16::from(code)).map(u32::from);
            assert_eq!(got, want, "{code:#x}");
            let got = symbol("Symbol", 0xF000 + u16::from(code)).map(u32::from);
            assert_eq!(got, want, "{code:#x}");
        }
    }
}

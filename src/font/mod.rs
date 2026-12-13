//! The font layer (spec 0001 §3d and §3a): every font that reaches krilla first passes this
//! program's own checks. So far: the sfnt directory and its layout, the rebuild, check 1 with its
//! composite walk, the `cmap` order, the proof (check 2) and the [`Font`] it gives, and the blank
//! font ([`Blank`]), the document's embedded fonts ([`Faces`]), the bundled substitutes
//! ([`substitute()`], [`symbol()`]), and the search of the machine's
//! fonts by name and style ([`search`]).
//!
//! Every byte of a font is hostile, from an MDI or from disk alike: every read is bounds-checked and
//! a font that breaks a rule is [`NotFound`], never a panic.

// The proof, the blank font and the embedded fonts, which use these, are not written yet.
#![allow(dead_code)]

use std::fmt;

mod blank;
mod check;
mod cmap;
mod embedded;
mod face;
mod faces;
mod letter;
mod macroman;
mod name;
mod proof;
pub mod search;
mod sfnt;
mod substitute;

pub use blank::{Blank, MAX_BLANK_FONTS};
pub use cmap::Lookup;
pub use embedded::{Embedded, Missing};
#[cfg(test)]
pub(crate) use faces::tests::face_font;
pub use faces::{Absent, Budget, Drawn, Faces, Loaded, NamedFace, NamedFrom, Wanted};
pub use letter::{Letter, Letters, code as letter_code, is_high, letter};
pub use proof::{Font, MAX_RUN_GLYPHS, Proofs, Run};
pub(crate) use proof::{RunRoom, draw, quietly};
pub use sfnt::Origin;
pub use substitute::{
    Asked, Bundled, Family, Substitute, substitute, substitute_text, symbol, symbol_always,
};

/// Why a face is not found (spec 0001 §3d): the rule it breaks. No text of the font is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotFound {
    /// The directory: a table looked at outside the file or there twice, or cut short.
    Directory,
    /// A face index that the file (a collection, or not) does not have.
    Collection,
    /// Not TrueType outlines: another sfnt version, or no `glyf` or `loca`.
    NotTrueType,
    /// CFF or CFF2 outlines.
    Cff,
    /// Over a cap of spec 0001 §8: the face's tables, their number, its `cmap`, or the file's
    /// proofs.
    TooLarge,
    /// `head` (54 bytes), `hhea`, `maxp`, `hmtx`, `glyf` or `loca` missing.
    There,
    /// unitsPerEm outside 16 to 16384.
    UnitsPerEm,
    /// indexToLocFormat neither 0 nor 1.
    LocaFormat,
    /// numGlyphs under 2.
    NumGlyphs,
    /// numberOfHMetrics outside 1 to n, or `hmtx` too short.
    HorizontalMetrics,
    /// `loca` short, falling, or past `glyf`.
    Loca,
    /// `OS/2` fsType restricted (& 0xF is 2), or `OS/2` too short to hold it.
    FsType,
    /// A name ID 6 reads `LastResort`.
    LastResort,
    /// A composite's list runs past its glyph.
    ComponentList,
    /// A component of glyph id n or over.
    ComponentIndex,
    /// A glyph met again while its list is walked.
    Loop,
    /// A glyph over 8 deep.
    Depth,
    /// A glyph of over 256 components, unfolded.
    Components,
    /// A glyph of over 65 535 points, unfolded.
    Points,
    /// A font of over 20 000 000 components and points, unfolded.
    FontTotal,
    /// Check 2: krilla does not read the font, does not make the proof's PDF, or panics.
    Proof,
}

impl fmt::Display for NotFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let words = match self {
            NotFound::Directory => "font directory",
            NotFound::Collection => "font collection index",
            NotFound::NotTrueType => "not TrueType outlines",
            NotFound::Cff => "CFF outlines",
            NotFound::TooLarge => "font over a cap",
            NotFound::There => "font table missing",
            NotFound::UnitsPerEm => "font unitsPerEm",
            NotFound::LocaFormat => "font indexToLocFormat",
            NotFound::NumGlyphs => "font numGlyphs",
            NotFound::HorizontalMetrics => "font horizontal metrics",
            NotFound::Loca => "font loca",
            NotFound::FsType => "font fsType",
            NotFound::LastResort => "font named LastResort",
            NotFound::ComponentList => "composite glyph list",
            NotFound::ComponentIndex => "composite glyph component",
            NotFound::Loop => "composite glyph loop",
            NotFound::Depth => "composite glyph depth",
            NotFound::Components => "composite glyph components",
            NotFound::Points => "glyph points",
            NotFound::FontTotal => "font components and points",
            NotFound::Proof => "font proof",
        };
        f.write_str(words)
    }
}

impl std::error::Error for NotFound {}

/// What check 1 found of a face: the rebuilt font's bytes and its metrics. The proof is not run yet.
#[derive(Debug)]
pub struct Checked {
    /// The rebuilt font, as krilla would be given it.
    pub bytes: Vec<u8>,
    /// numGlyphs n: a glyph id handed to krilla is 1 to n − 1.
    pub glyphs: u16,
    /// unitsPerEm.
    pub units_per_em: u16,
    /// Ascent and descent in font units, with check 1's fallbacks.
    pub ascent: f32,
    /// Below the baseline, positive down.
    pub descent: f32,
    /// Steps of the composite walk.
    pub work: u64,
    /// Check 1's font total: every glyph's components and points, composites unfolded, summed.
    pub total: u64,
    /// The face's `cmap`, read once here (spec 0001 §3a, "A subtable is read once a face").
    cmap: cmap::Cmap,
}

/// The directory check on `file` as it came, the rebuild, and check 1 on the rebuilt font.
///
/// # Errors
///
/// The [`NotFound`] of the first rule broken.
pub fn check_face(file: &[u8], index: u32, origin: Origin) -> Result<Checked, NotFound> {
    check_face_within(file, index, origin, u64::MAX).0
}

/// [`check_face`] with at most `budget` steps of check 1's composite walk (what is left of the
/// file's 100 000 000, spec 0001 §8; past it [`NotFound::TooLarge`]), and the steps spent, whether
/// the face passes or not: a font that fails still spends its work.
pub(crate) fn check_face_within(
    file: &[u8],
    index: u32,
    origin: Origin,
    budget: u64,
) -> (Result<Checked, NotFound>, u64) {
    let mut spent = 0;
    let result = checked_within(file, index, origin, budget, &mut spent);
    (result, spent)
}

fn checked_within(
    file: &[u8],
    index: u32,
    origin: Origin,
    budget: u64,
    spent: &mut u64,
) -> Result<Checked, NotFound> {
    let dir = sfnt::directory(file, index, origin)?;
    let bytes = check::rebuild(&dir)?;
    let (m, work) = check::check_within(&bytes, budget);
    *spent = work;
    let m = m?;
    let cmap = cmap::Cmap::read(dir.get(b"cmap"), m.glyphs)?;
    Ok(Checked {
        bytes,
        glyphs: m.glyphs,
        units_per_em: m.units_per_em,
        ascent: m.ascent,
        descent: m.descent,
        work: m.work,
        total: m.total,
        cmap,
    })
}

/// Both checks of a face, in their order: [`check_face`], then the proof ([`Font::prove`]).
///
/// # Errors
///
/// The [`NotFound`] of the first rule broken; [`NotFound::TooLarge`] when `proofs` is full.
pub fn prove_face(
    file: &[u8],
    index: u32,
    origin: Origin,
    proofs: &mut Proofs,
) -> Result<Font, NotFound> {
    Font::prove(check_face(file, index, origin)?, proofs)
}

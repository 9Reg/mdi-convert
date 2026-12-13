//! The blank font of spec 0001 §3d ("The missing glyph"): made at run time from nine tables, 65 535
//! empty glyphs, and the k-th distinct character of a document drawn in it gets glyph k.

use std::collections::HashMap;

use super::Font;
use super::sfnt::{Tag, layout};

/// Glyphs of a blank font, glyph 0 among them.
const GLYPHS: u16 = u16::MAX;
/// Characters a blank font holds: glyphs 1 to 65 534.
const CHARS_A_FONT: u32 = GLYPHS as u32 - 1;
/// Blank fonts a document may open: 17 × 65 534 is over Unicode's 1 112 064 characters.
pub const MAX_BLANK_FONTS: usize = 17;
/// The em, the ascent and the descent (positive down) of a blank font.
const UNITS_PER_EM: u16 = 1000;
/// See [`UNITS_PER_EM`].
const EXTENT: (f32, f32) = (800.0, 200.0);

/// The blank fonts of one document and the glyph each distinct character has in them.
#[derive(Debug, Default)]
pub struct Blank {
    fonts: Vec<Font>,
    glyphs: HashMap<char, (u8, u16)>,
}

impl Blank {
    /// No blank font yet: the first is made when a character first needs it.
    #[must_use]
    pub fn new() -> Blank {
        Blank::default()
    }

    /// The blank font and glyph of `c`: the k-th distinct character asked for (k from 1) has glyph
    /// (k − 1) mod 65 534 + 1 of font ⌊(k − 1) / 65 534⌋ + 1 (`MdiBlank`, `MdiBlank2`, ...).
    ///
    /// `None` past the 17th font, which Unicode's characters cannot reach, or if krilla did not read a
    /// blank font, which the tests rule out.
    pub fn glyph(&mut self, c: char) -> Option<(&Font, u16)> {
        let (font, glyph) = self.place(c)?;
        Some((self.font(font)?, glyph))
    }

    /// The blank font (0 first) and glyph of `c`, as [`Blank::glyph`] gives them.
    pub fn place(&mut self, c: char) -> Option<(usize, u16)> {
        let (font, glyph) = match self.glyphs.get(&c) {
            Some(&found) => found,
            None => {
                let k = u32::try_from(self.glyphs.len()).ok()?;
                let font = u8::try_from(k / CHARS_A_FONT).ok()?;
                let glyph = u16::try_from(k % CHARS_A_FONT + 1).ok()?;
                if usize::from(font) >= MAX_BLANK_FONTS {
                    return None;
                }
                if usize::from(font) == self.fonts.len() {
                    let bytes = blank_font(font.checked_add(1)?)?;
                    self.fonts
                        .push(Font::ours(bytes, GLYPHS, UNITS_PER_EM, EXTENT)?);
                }
                self.glyphs.insert(c, (font, glyph));
                (font, glyph)
            }
        };
        Some((usize::from(font), glyph))
    }

    /// Blank font `n` (0 first), once a character made it.
    #[must_use]
    pub fn font(&self, n: usize) -> Option<&Font> {
        self.fonts.get(n)
    }

    /// The blank fonts opened so far.
    #[must_use]
    pub fn fonts(&self) -> usize {
        self.fonts.len()
    }
}

/// Blank font `number` (from 1), its nine tables laid out as a rebuilt font's. Its name ID 6 is
/// `MdiBlank`, then `MdiBlank2` and on.
pub(super) fn blank_font(number: u8) -> Option<Vec<u8>> {
    font_of(number, GLYPHS, cmap())
}

/// A font of `glyphs` empty glyphs and the `cmap` table `cmap`, laid out as the blank font is; the
/// tests' fonts are made by it too.
pub(super) fn font_of(number: u8, glyphs: u16, cmap: Vec<u8>) -> Option<Vec<u8>> {
    let tables: [(Tag, Vec<u8>); 9] = [
        (*b"cmap", cmap),
        (*b"glyf", vec![0; 4]),
        (*b"head", head()),
        (*b"hhea", hhea()),
        (*b"hmtx", hmtx(glyphs)),
        (*b"loca", vec![0; 2 * (usize::from(glyphs) + 1)]),
        (*b"maxp", maxp(glyphs)),
        (*b"name", name(number)),
        (*b"post", post()),
    ];
    let borrowed: Vec<(Tag, &[u8])> = tables.iter().map(|(t, d)| (*t, d.as_slice())).collect();
    layout(&borrowed)
}

fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// An i16 as it is stored.
const fn i(v: i16) -> u16 {
    u16::from_be_bytes(v.to_be_bytes())
}

fn head() -> Vec<u8> {
    let mut out = Vec::with_capacity(54);
    for v in [0x1_0000u32, 0x1_0000, 0, 0x5F0F_3CF5] {
        out.extend(v.to_be_bytes());
    }
    out.extend(u16s(&[3, UNITS_PER_EM]));
    out.extend([0; 16]); // created, modified
    out.extend(u16s(&[0, i(-200), 500, 800, 0, 8, 2, 0, 0]));
    out
}

fn hhea() -> Vec<u8> {
    let mut out = 0x1_0000u32.to_be_bytes().to_vec();
    out.extend(u16s(&[800, i(-200), 0, 500]));
    out.extend(u16s(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1]));
    out
}

fn maxp(glyphs: u16) -> Vec<u8> {
    let mut out = 0x1_0000u32.to_be_bytes().to_vec();
    out.extend(u16s(&[glyphs, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]));
    out
}

fn hmtx(glyphs: u16) -> Vec<u8> {
    let mut out = u16s(&[500, 0]);
    out.resize(4 + 2 * usize::from(glyphs.saturating_sub(1)), 0);
    out
}

fn post() -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    for v in [0x3_0000u32, 0] {
        out.extend(v.to_be_bytes());
    }
    out.extend(u16s(&[i(-100), 50]));
    out.extend([0; 20]);
    out
}

fn name(number: u8) -> Vec<u8> {
    let text = if number <= 1 {
        "MdiBlank".to_owned()
    } else {
        format!("MdiBlank{number}")
    };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let length = u16::try_from(2 * utf16.len()).unwrap_or(0);
    let mut out = u16s(&[0, 1, 18, 3, 1, 0x409, 6, length, 0]);
    out.extend(u16s(&utf16));
    out
}

fn cmap() -> Vec<u8> {
    let mut out = u16s(&[0, 1, 3, 1]);
    out.extend(12u32.to_be_bytes());
    out.extend(u16s(&[4, 24, 0, 2, 2, 0, 0, 0xFFFF, 0, 0xFFFF, 1, 0]));
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::super::{Checked, Origin, check, check_face};
    use super::*;

    #[test]
    fn the_nine_tables_have_the_sizes_of_the_spec() {
        assert_eq!(head().len(), 54);
        assert_eq!(hhea().len(), 36);
        assert_eq!(maxp(GLYPHS).len(), 32);
        assert_eq!(post().len(), 32);
        assert_eq!(hmtx(GLYPHS).len(), 4 + 2 * 65_534);
        assert_eq!(cmap().len(), 12 + 24);
        assert_eq!(name(1).len(), 18 + 16);
        assert_eq!(name(2).len(), 18 + 18);
        // About 260 KB.
        let size = blank_font(1).unwrap().len();
        assert!((260_000..270_000).contains(&size), "{size}");
    }

    #[test]
    fn every_blank_font_passes_check_1_as_it_stands_and_rebuilt() {
        for number in [1, 2, 17] {
            let bytes = blank_font(number).unwrap();
            let m = check::check(&bytes).unwrap();
            assert_eq!((m.glyphs, m.units_per_em), (65_535, 1000));
            assert_eq!((m.ascent, m.descent), EXTENT);
            let rebuilt = check_face(&bytes, 0, Origin::File).unwrap();
            assert_eq!(rebuilt.glyphs, 65_535);
        }
    }

    #[test]
    fn the_blank_font_as_it_stands_passes_the_proof() {
        for number in [1, 2] {
            let bytes = blank_font(number).unwrap();
            let checked = Checked {
                bytes,
                glyphs: GLYPHS,
                units_per_em: UNITS_PER_EM,
                ascent: EXTENT.0,
                descent: EXTENT.1,
                work: 0,
                total: 0,
                cmap: Default::default(),
            };
            let mut proofs = super::super::Proofs::new();
            assert_eq!(Font::prove(checked, &mut proofs).unwrap().glyphs(), GLYPHS);
        }
    }

    #[test]
    fn the_kth_distinct_character_has_glyph_k_and_the_65535th_opens_a_second_font() {
        let mut blank = Blank::new();
        assert_eq!(blank.glyph('a').unwrap().1, 1);
        assert_eq!(blank.glyph('b').unwrap().1, 2);
        assert_eq!(blank.glyph('a').unwrap().1, 1);
        let mut chars = ('\u{100}'..=char::MAX).filter(|&c| crate::pdf::filter(c) == c);
        for k in 3..=65_534u32 {
            let (_, glyph) = blank.glyph(chars.next().unwrap()).unwrap();
            assert_eq!(u32::from(glyph), k);
        }
        assert_eq!(blank.fonts(), 1);
        assert_eq!(blank.glyph(chars.next().unwrap()).unwrap().1, 1);
        assert_eq!(blank.fonts(), 2);
        assert_eq!(blank.glyph('b').unwrap().1, 2);
    }

    #[test]
    fn every_character_of_unicode_fits_17_blank_fonts() {
        let mut blank = Blank::new();
        let mut last = None;
        for c in '\0'..=char::MAX {
            last = Some(blank.glyph(c).unwrap().1);
        }
        assert_eq!(blank.fonts(), MAX_BLANK_FONTS);
        // 1 112 064 = 16 × 65 534 + 63 520.
        assert_eq!(last, Some(63_520));
    }
}

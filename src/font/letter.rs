//! The letter of an embedded font's code (MDI-FORMAT §3.5, "The letter of an embedded-font code"):
//! the mirror rule. A code F020 to F0FF stands for byte b = 0x120 − its low byte; b 0x21 to 0x7E is
//! ASCII, b 0x80 to 0xFF is Mac Roman or Windows-1252, chosen once a face.

use super::cmap::Lookup;
use super::{Font, macroman};

/// The first code of the private-use block the mirror rule reads.
const PRIVATE: u32 = 0xF000;

/// The table a face's high bytes (0x80 to 0xFF) are read by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Letters {
    /// Mac OS Roman (S86).
    MacRoman,
    /// Windows-1252.
    Windows1252,
}

/// What a code's letter is: a character, or none, when it stands for its own private-use code
/// U+F000 + the low byte (spec 0001 §3a), or a lone surrogate, which U+FFFD stands for (§3d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Letter {
    /// The letter.
    Char(char),
    /// No letter: the code U+F000 + the low byte stands for it, or U+FFFD for a lone surrogate.
    None(u32),
}

/// The characters of Windows-1252's 0x80 to 0x9F; 0 where the byte has none. 0xA0 to 0xFF are
/// Latin-1's.
const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, //
    0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, //
    0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, //
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178, //
];

/// The Windows-1252 character of byte `b`, if it has one (0x20 to 0x7E, 0x80 to 0xFF but 81, 8D,
/// 8F, 90, 9D).
fn windows_1252(b: u8) -> Option<char> {
    match b {
        0x20..=0x7E | 0xA0..=0xFF => Some(char::from(b)),
        0x80..=0x9F => CP1252_HIGH
            .get(usize::from(b - 0x80))
            .copied()
            .filter(|&u| u != 0)
            .and_then(|u| char::from_u32(u32::from(u))),
        _ => None,
    }
}

/// The code of an embedded face that stands for byte `b` by the mirror rule; `None` for a byte
/// under 0x21, which no code of F020 to F0FF stands for.
fn code_of(b: u8) -> Option<u32> {
    let low = 0x120u32.checked_sub(u32::from(b))?;
    (low <= 0xFF).then_some(PRIVATE + low)
}

impl Letters {
    /// The table of `font` (MDI-FORMAT §3.5): Mac Roman when the face has a glyph for the code of
    /// any of C9, D0 to D5, DE, DF and for none of 80 to 9F, else Windows-1252 *(Claude's call: "draws"
    /// is read as "the cmap gives a glyph")*.
    #[must_use]
    pub fn of(font: &Font) -> Letters {
        let has = |b: u8| code_of(b).is_some_and(|c| font.glyph(c, Lookup::Embedded) != 0);
        Letters::choose(has)
    }

    /// The table of a face whose embedded font is missing or damaged (spec 0001 §3a): the same rule
    /// put to `codes`, the codes the file's records use of the face, in place of the glyphs the
    /// font draws *(Claude's call)*.
    #[must_use]
    pub fn of_codes(codes: impl IntoIterator<Item = u32>) -> Letters {
        let mut used = [false; 256];
        for code in codes {
            if let Some(slot) = code_byte(code).and_then(|b| used.get_mut(usize::from(b))) {
                *slot = true;
            }
        }
        Letters::choose(|b| used.get(usize::from(b)).copied().unwrap_or(false))
    }

    /// The rule on `has`, whether the face has a glyph for byte b's code.
    fn choose(has: impl Fn(u8) -> bool) -> Letters {
        let mac_only = [0xC9, 0xDE, 0xDF].into_iter().chain(0xD0..=0xD5).any(&has);
        if mac_only && !(0x80..=0x9F).any(&has) {
            Letters::MacRoman
        } else {
            Letters::Windows1252
        }
    }
}

/// Whether `code`'s byte is 0x80 to 0xFF, whose letter is the rule's and not keyed: reported
/// `letter` *(Claude's call: the 20 undecided codes of MDI-FORMAT §3.5 are not listed, so every high
/// byte is)*.
#[must_use]
pub fn is_high(code: u32) -> bool {
    (PRIVATE..=PRIVATE + 0xFF).contains(&code) && byte(code).is_some_and(|b| b >= 0x80)
}

/// Byte b of `code` when it is a code of the mirror rule (F000 to F0FF), `None` else or over 0xFF.
fn code_byte(code: u32) -> Option<u8> {
    (PRIVATE..=PRIVATE + 0xFF)
        .contains(&code)
        .then(|| byte(code))
        .flatten()
}

/// Byte b of a code F000 to F0FF: 0x120 − the low byte, `None` over 0xFF.
fn byte(code: u32) -> Option<u8> {
    u8::try_from(0x120u32.checked_sub(code & 0xFF)?).ok()
}

/// The letter of `code`, a unit of an embedded face, read by `letters`. A code outside F000 to F0FF
/// is its own letter *(Claude's call: the share has none)*.
#[must_use]
pub fn letter(code: u32, letters: Letters) -> Letter {
    if !(PRIVATE..=PRIVATE + 0xFF).contains(&code) {
        // A lone surrogate (a pair is joined before it is looked up) is no character: U+FFFD
        // (spec 0001 §3d), never a private-use code that a real unit could be too.
        return char::from_u32(code).map_or(Letter::None(0xFFFD), Letter::Char);
    }
    let none = Letter::None(PRIVATE + (code & 0xFF));
    // F020 is the space: its b, 0x100, is no byte.
    if code == PRIVATE + 0x20 {
        return Letter::Char(' ');
    }
    let Some(b) = byte(code) else {
        return none;
    };
    let c = match (b, letters) {
        (0x21..=0x7E, _) => Some(char::from(b)),
        (0x80..=0xFF, Letters::MacRoman) if b != 0xF0 => macroman::to_char(b),
        (0x80..=0xFF, Letters::Windows1252) => windows_1252(b),
        _ => None,
    };
    c.map_or(none, Letter::Char)
}

/// The code of an embedded face whose letter ([`letter`]) is `c`: the mirror rule backwards, so a
/// text of characters (a note's, spec 0001 §3c) is drawn in the face as its own records are. The
/// space is F020; `None` for a character no byte of `letters` stands for (the missing glyph).
#[must_use]
pub fn code(c: char, letters: Letters) -> Option<u32> {
    if c == ' ' {
        return Some(PRIVATE + 0x20);
    }
    let b = match u32::from(c) {
        u @ 0x21..=0x7E => u8::try_from(u).ok(),
        _ => match letters {
            Letters::MacRoman => macroman::from_char(c).filter(|&b| b >= 0x80 && b != 0xF0),
            Letters::Windows1252 => (0x80..=0xFF_u8).find(|&b| windows_1252(b) == Some(c)),
        },
    }?;
    code_of(b)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    fn of_byte(b: u8, letters: Letters) -> Letter {
        letter(code_of(b).unwrap(), letters)
    }

    /// Spec 0001 §3a, "A missing or damaged embedded font": the by-font test put to the codes used.
    #[test]
    fn the_codes_used_choose_the_table_as_glyphs_do() {
        let codes =
            |bytes: &[u8]| -> Vec<u32> { bytes.iter().map(|&b| code_of(b).unwrap()).collect() };
        for b in [0xC9, 0xD0, 0xD5, 0xDE, 0xDF] {
            assert_eq!(Letters::of_codes(codes(&[0x41, b])), Letters::MacRoman);
            assert_eq!(Letters::of_codes(codes(&[b, 0x80])), Letters::Windows1252);
            assert_eq!(Letters::of_codes(codes(&[b, 0x9F])), Letters::Windows1252);
        }
        assert_eq!(
            Letters::of_codes(codes(&[0x41, 0xE9])),
            Letters::Windows1252
        );
        assert_eq!(Letters::of_codes([]), Letters::Windows1252);
        // Codes outside the mirror rule's block, F020 and lone units are no byte.
        let others = [0x00C9, 0xF020, 0xF100, 0x10_0000 + 0x57];
        assert_eq!(Letters::of_codes(others), Letters::Windows1252);
    }

    #[test]
    fn a_characters_code_is_the_mirror_rule_backwards() {
        for letters in [Letters::MacRoman, Letters::Windows1252] {
            for code in 0xF020..=0xF0FF_u32 {
                if let Letter::Char(c) = letter(code, letters) {
                    assert_eq!(super::code(c, letters), Some(code), "{code:X}");
                }
            }
        }
        assert_eq!(code('A', Letters::Windows1252), Some(0xF0DF));
        assert_eq!(code('\u{20AC}', Letters::Windows1252), code_of(0x80));
        // No byte stands for these: a control, a character of neither table, the other table's.
        assert_eq!(code('\n', Letters::Windows1252), None);
        assert_eq!(code('\u{4E00}', Letters::MacRoman), None);
        assert_eq!(code('\u{F8FF}', Letters::Windows1252), None);
        assert_eq!(code('\u{2026}', Letters::MacRoman), code_of(0xC9));
    }

    #[test]
    fn the_mirror_rule_reads_ascii_and_f020_is_the_space() {
        assert_eq!(letter(0xF020, Letters::Windows1252), Letter::Char(' '));
        // b = 0x120 − 0xDF = 0x41.
        assert_eq!(letter(0xF0DF, Letters::Windows1252), Letter::Char('A'));
        assert_eq!(letter(0xF0FF, Letters::MacRoman), Letter::Char('!'));
        assert_eq!(of_byte(0x7E, Letters::MacRoman), Letter::Char('~'));
        for b in 0x21..=0x7E_u8 {
            assert_eq!(of_byte(b, Letters::MacRoman), Letter::Char(char::from(b)));
        }
    }

    #[test]
    fn codes_without_a_letter_are_their_own_private_use_code() {
        // 7F; the low byte 00 to 1F (b over FF).
        assert_eq!(of_byte(0x7F, Letters::Windows1252), Letter::None(0xF0A1));
        assert_eq!(letter(0xF000, Letters::Windows1252), Letter::None(0xF000));
        assert_eq!(letter(0xF01F, Letters::MacRoman), Letter::None(0xF01F));
        for b in [0x81, 0x8D, 0x8F, 0x90, 0x9D] {
            let code = code_of(b).unwrap();
            assert_eq!(of_byte(b, Letters::Windows1252), Letter::None(code));
            assert!(matches!(of_byte(b, Letters::MacRoman), Letter::Char(_)));
        }
        assert_eq!(
            of_byte(0xF0, Letters::MacRoman),
            Letter::None(code_of(0xF0).unwrap())
        );
        assert_eq!(of_byte(0xF0, Letters::Windows1252), Letter::Char('ð'));
    }

    #[test]
    fn high_bytes_follow_the_faces_table() {
        assert_eq!(of_byte(0x80, Letters::Windows1252), Letter::Char('€'));
        assert_eq!(of_byte(0x80, Letters::MacRoman), Letter::Char('Ä'));
        assert_eq!(of_byte(0xE9, Letters::Windows1252), Letter::Char('é'));
        assert_eq!(of_byte(0x8E, Letters::MacRoman), Letter::Char('é'));
        assert_eq!(of_byte(0xA0, Letters::Windows1252), Letter::Char('\u{A0}'));
    }

    #[test]
    fn a_code_outside_the_block_is_its_own_letter() {
        assert_eq!(letter(0x41, Letters::Windows1252), Letter::Char('A'));
        assert_eq!(letter(0x20AC, Letters::MacRoman), Letter::Char('€'));
        // A lone surrogate is no character: U+FFFD stands for it, not U+F000 + its low byte.
        assert_eq!(letter(0xD800, Letters::MacRoman), Letter::None(0xFFFD));
        assert_eq!(letter(0xDC3D, Letters::Windows1252), Letter::None(0xFFFD));
        // A pair, joined, is its own letter.
        assert_eq!(
            letter(0x1F600, Letters::MacRoman),
            Letter::Char('\u{1F600}')
        );
    }

    #[test]
    fn only_bytes_80_to_ff_are_high() {
        assert!(is_high(code_of(0x80).unwrap()));
        assert!(is_high(code_of(0xFF).unwrap()));
        assert!(!is_high(code_of(0x7F).unwrap()));
        assert!(!is_high(0xF020));
        assert!(!is_high(0xF000));
        assert!(!is_high(0x00E9));
    }

    #[test]
    fn mac_roman_needs_one_of_its_marks_and_none_of_80_to_9f() {
        assert_eq!(Letters::choose(|_| false), Letters::Windows1252);
        for mark in [0xC9, 0xD0, 0xD5, 0xDE, 0xDF] {
            assert_eq!(
                Letters::choose(|b| b == mark),
                Letters::MacRoman,
                "{mark:#X}"
            );
            assert_eq!(
                Letters::choose(|b| b == mark || b == 0x9F),
                Letters::Windows1252
            );
        }
        assert_eq!(Letters::choose(|b| b == 0xD6), Letters::Windows1252);
        assert_eq!(Letters::choose(|b| b >= 0xA0), Letters::MacRoman);
    }

    #[test]
    fn every_byte_has_one_code_and_back() {
        for b in 0x21..=0xFF_u8 {
            let code = code_of(b).unwrap();
            assert_eq!(byte(code), Some(b));
        }
        assert_eq!(code_of(0x20), None);
    }
}

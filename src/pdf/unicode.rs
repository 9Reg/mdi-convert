//! The one filter of every character the PDF holds (spec 0001 §3d, "The filter"): Info and XMP, and the
//! text of every glyph.

/// What stands for a character the PDF may not hold.
const REPLACEMENT: char = '\u{FFFD}';

/// The character the PDF holds for `c`: U+FFFD for U+0000 to U+001F, U+FEFF and the last two of each of
/// the 17 planes; every other is itself. A lone surrogate is no `char`: what decodes UTF-16 makes it
/// U+FFFD.
pub(super) fn filter(c: char) -> char {
    match c {
        '\0'..='\u{1F}' | '\u{FEFF}' => REPLACEMENT,
        _ if u32::from(c) & 0xFFFE == 0xFFFE => REPLACEMENT,
        _ => c,
    }
}

/// The text of glyphs from UTF-16 `units` (spec 0001 §3d, "The filter"): one character for each
/// character the units hold, so a surrogate pair is one and a lone surrogate is U+FFFD, each then
/// through [`filter`]. The one filter is reused, not copied.
// The glyph text of the document's fonts, which uses it, is not written yet.
#[allow(dead_code)]
pub(crate) fn glyph_text(units: &[u16]) -> Vec<char> {
    char::decode_utf16(units.iter().copied())
        .map(|c| filter(c.unwrap_or(REPLACEMENT)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(units: &[u16]) -> Vec<u32> {
        glyph_text(units).into_iter().map(u32::from).collect()
    }

    #[test]
    fn glyph_text_changes_what_the_filter_changes_to_fffd() {
        for unit in [0x0000, 0x0009, 0x001F, 0xFEFF, 0xFFFE, 0xFFFF] {
            assert_eq!(text(&[unit]), [0xFFFD], "{unit:#X}");
        }
        // Each plane's last two, as a pair.
        assert_eq!(text(&[0xD83F, 0xDFFE]), [0xFFFD]);
        assert_eq!(text(&[0xDBFF, 0xDFFF]), [0xFFFD]);
        // 0x0020 is the first that stays; 0x007F and 0x00A0 stay.
        assert_eq!(
            text(&[0x20, 0x7F, 0xA0, 0xFFFD, 0xFFFD]),
            [0x20, 0x7F, 0xA0, 0xFFFD, 0xFFFD]
        );
    }

    #[test]
    fn glyph_text_is_one_character_for_a_surrogate_pair_and_fffd_for_a_lone_one() {
        // U+10000, U+10FFFF is the last of plane 16 and filtered; U+10FFFD stays.
        assert_eq!(text(&[0xD800, 0xDC00]), [0x10000]);
        assert_eq!(text(&[0xDBFF, 0xDFFD]), [0x10FFFD]);
        assert_eq!(text(&[0xDBFF, 0xDFFF]), [0xFFFD]);
        // U+1FFFE as a pair is one U+FFFD, not two.
        assert_eq!(text(&[0xD83F, 0xDFFE, 0x41]), [0xFFFD, 0x41]);
        // A lone high, a lone low, a high then a non-low, a low then a high.
        assert_eq!(text(&[0xD800]), [0xFFFD]);
        assert_eq!(text(&[0xDC00]), [0xFFFD]);
        assert_eq!(text(&[0xD800, 0x41]), [0xFFFD, 0x41]);
        assert_eq!(text(&[0xDC00, 0xD800, 0xDC00]), [0xFFFD, 0x10000]);
        assert_eq!(text(&[0xD800, 0xD800]), [0xFFFD, 0xFFFD]);
    }

    #[test]
    fn glyph_text_keeps_the_private_use_code_of_a_symbol_font() {
        assert_eq!(text(&[0xF08C, 0x41]), [0xF08C, 0x41]);
        assert_eq!(glyph_text(&[]), Vec::<char>::new());
    }

    #[test]
    fn the_filter_changes_these_characters_and_no_other() {
        let changed: Vec<u32> = ('\0'..=char::MAX)
            .filter(|&c| filter(c) != c)
            .map(u32::from)
            .collect();
        let mut want: Vec<u32> = (0..0x20).chain([0xFEFF]).collect();
        want.extend((0..17).flat_map(|plane| [plane << 16 | 0xFFFE, plane << 16 | 0xFFFF]));
        assert_eq!(changed, want);
        assert!(
            want.into_iter()
                .filter_map(char::from_u32)
                .all(|c| filter(c) == '\u{FFFD}')
        );
    }
}

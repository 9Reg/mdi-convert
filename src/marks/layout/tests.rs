//! The note layout on made-up glyphs: every character 10 units wide, a space 5.

use super::*;

/// The text as glyphs: a letter 10 units, a space 5, `\n` 0.
fn glyphs(text: &str) -> Vec<Glyph> {
    text.chars()
        .map(|c| Glyph {
            c,
            id: u16::from(c != '\n'),
            advance: match c {
                '\n' => 0.0,
                ' ' => 5.0,
                _ => 10.0,
            },
            framed: false,
        })
        .collect()
}

/// The lines of `text` in `room`, as strings.
fn lines(text: &str, room: f64) -> Vec<String> {
    let g = glyphs(text);
    wrap(&g, room)
        .unwrap()
        .iter()
        .map(|l| g[l.start..l.end].iter().map(|g| g.c).collect())
        .collect()
}

#[test]
fn a_line_holds_as_many_words_as_fit() {
    // "ab cd" is 45 units: it fits 45, not 44.
    assert_eq!(lines("ab cd ef\n", 45.0), ["ab cd", "ef"]);
    assert_eq!(lines("ab cd ef\n", 44.0), ["ab", "cd", "ef"]);
    assert_eq!(lines("ab cd ef\n", 1000.0), ["ab cd ef"]);
}

#[test]
fn spaces_at_a_break_take_no_room_and_are_in_neither_line() {
    // Three spaces at the break: "ab" then "cd", the spaces gone; the room is only "ab"'s.
    assert_eq!(lines("ab   cd\n", 20.0), ["ab", "cd"]);
    let g = glyphs("ab   cd\n");
    let l = wrap(&g, 20.0).unwrap();
    assert_eq!((l[0].width, l[1].start, l[1].width), (20.0, 5, 20.0));
    // A paragraph's own spaces at its start and end stay.
    assert_eq!(lines("  ab  \n", 100.0), ["  ab  "]);
}

#[test]
fn a_word_wider_than_the_room_breaks_between_characters() {
    assert_eq!(lines("abcdefg\n", 30.0), ["abc", "def", "g"]);
    // At least one character a line, whatever the room.
    assert_eq!(lines("abc\n", 5.0), ["a", "b", "c"]);
    assert_eq!(lines("abc\n", -10.0), ["a", "b", "c"]);
    // A word that does not fit after another goes to the next line first, then breaks.
    assert_eq!(lines("a bcdef\n", 30.0), ["a", "bcd", "ef"]);
    // After a paragraph's leading spaces, a long word starts on the same line.
    assert_eq!(lines(" abcd\n", 25.0), [" ab", "cd"]);
}

#[test]
fn a_word_that_fits_the_room_never_breaks_after_a_paragraph_s_leading_spaces() {
    // Five spaces (25) and a word of 8 letters (80) in a room of 100: the word fits alone, so
    // the spaces are a line and the word the next, whole.
    assert_eq!(lines("     aaaaaaaa\n", 100.0), ["     ", "aaaaaaaa"]);
    // Spaces and word together fit: one line, as before.
    assert_eq!(lines("  aaaaaaaa\n", 100.0), ["  aaaaaaaa"]);
    // The word wider than the room alone still starts on the spaces' line.
    assert_eq!(lines("     aaaaaaaaaaa\n", 100.0), ["     aaaaaaa", "aaaa"]);
    // A later word after the spaces' line breaks as words do.
    assert_eq!(
        lines("     aaaaaaaa bb\n", 100.0),
        ["     ", "aaaaaaaa", "bb"]
    );
}

#[test]
fn spaces_at_a_paragraph_s_end_are_in_its_line_but_not_in_its_width() {
    let g = glyphs("ab   \n   \n");
    let l = wrap(&g, 1000.0).unwrap();
    assert_eq!((l[0].start, l[0].end, l[0].width), (0, 5, 20.0));
    // A line of spaces only is 0 wide.
    assert_eq!((l[1].end - l[1].start, l[1].width), (3, 0.0));
    // Its pen still runs over them: the full widths hold the end spaces, and the pens' box too.
    assert_eq!((l[0].full(&g), l[1].full(&g)), (35.0, 15.0));
    let hosted = rect(0, 0, 1000, 1000);
    assert_eq!(text_box(&l, hosted).map(|b| b[2]), Some(30.0 + 20.0));
    assert_eq!(pen_box(&g, &l, hosted).map(|b| b[2]), Some(30.0 + 35.0));
    // "a" and 40 spaces of 30 units in a box 500 wide: only the "a" shows, and fits.
    let mut wide = glyphs("a");
    wide.extend(std::iter::repeat_n(
        Glyph {
            c: ' ',
            id: 1,
            advance: 30.0,
            framed: false,
        },
        40,
    ));
    let l = wrap(&wide, 440.0).unwrap();
    assert_eq!((l.len(), l[0].end, l[0].width), (1, 41, 10.0));
    let page = [9000.0, 11000.0];
    assert_eq!(
        overflow(&l, rect(0, 0, 500, 500), None, page),
        Overflow::None
    );
    assert_eq!(
        overflow(&l, rect(8000, 0, 500, 500), None, page),
        Overflow::None
    );
}

#[test]
fn paragraphs_and_empty_paragraphs_are_lines() {
    assert_eq!(lines("a\n\nb\n", 100.0), ["a", "", "b"]);
    // The last paragraph needs no `\n`; no text is no line.
    assert_eq!(lines("a\nb", 100.0), ["a", "b"]);
    assert!(lines("", 100.0).is_empty());
    assert_eq!(lines("\n", 100.0), [""]);
    // A paragraph of spaces is one line of them.
    assert_eq!(lines("   \n", 10.0), ["   "]);
}

#[test]
fn a_no_break_space_does_not_break() {
    assert_eq!(lines("ab\u{a0}cd\n", 30.0), ["ab\u{a0}", "cd"]);
}

#[test]
fn a_long_word_is_read_once_a_line_not_whole() {
    // 200 000 letters in one character a line: linear, or this test takes hours.
    let g = vec![
        Glyph {
            c: 'x',
            id: 1,
            advance: 10.0,
            framed: false,
        };
        200_000
    ];
    assert_eq!(wrap(&g, 1.0).unwrap().len(), 200_000);
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn the_text_box_is_its_lines_with_characters() {
    let g = glyphs("ab\n\ncd\n\n");
    let l = wrap(&g, 1000.0).unwrap();
    assert_eq!(l.len(), 4);
    // Lines 0 and 2 hold characters: baselines 125 and 427 below the top, 26 below the last.
    assert_eq!(
        text_box(&l, rect(100, 200, 500, 500)),
        Some([130.0, 200.0, 150.0, 200.0 + 427.0 + 26.0])
    );
    assert_eq!(
        text_box(&wrap(&glyphs("\n\n"), 10.0).unwrap(), rect(0, 0, 1, 1)),
        None
    );
}

#[test]
fn overflow_is_none_box_or_page() {
    let page = [8500.0, 11000.0];
    let two = wrap(&glyphs("ab\ncd\n"), 1000.0).unwrap();
    // Two lines need 302 units of height: 302 fits, 301 does not.
    assert_eq!(
        overflow(&two, rect(0, 0, 200, 302), None, page),
        Overflow::None
    );
    assert_eq!(
        overflow(&two, rect(0, 0, 200, 301), None, page),
        Overflow::Box
    );
    // Wider than the box: 30 + 20 is past 49.
    assert_eq!(
        overflow(&two, rect(0, 0, 49, 400), None, page),
        Overflow::Box
    );
    // Past the page's bottom, or moved off it by the transform.
    assert_eq!(
        overflow(&two, rect(0, 10_800, 200, 302), None, page),
        Overflow::Page
    );
    let away = Scale {
        sx: 1.0,
        dx: 9000.0,
        sy: 1.0,
        dy: 0.0,
    };
    assert_eq!(
        overflow(&two, rect(0, 0, 200, 400), Some(away), page),
        Overflow::Page
    );
    // Scaled down into the page, it is judged in its own box before the transform.
    let half = Scale {
        sx: 0.5,
        dx: 0.0,
        sy: 0.5,
        dy: 0.0,
    };
    assert_eq!(
        overflow(&two, rect(0, 10_800, 200, 302), Some(half), page),
        Overflow::None
    );
    // No line with a character: none.
    assert_eq!(overflow(&[], rect(0, 0, 0, 0), None, page), Overflow::None);
}

#[test]
fn measure_filters_then_looks_up_and_counts_what_is_missing() {
    let font = crate::font::substitute_text(&crate::font::Asked {
        name: "Tahoma",
        charset: 0,
        pitch_and_family: 0,
        bold: false,
        italic: false,
    });
    assert_eq!(font.full_name(), "Liberation Sans");
    let font = font.face().unwrap().font();
    // A, a control (U+FFFD after the filter), a private-use character the font lacks, a
    // no-break space, a break.
    let m = measure("A\u{1}\u{E000}\u{a0}\n", font, None).unwrap();
    assert_eq!(m.glyphs.len(), 5);
    let per_em = f64::from(font.units_per_em());
    let a = font.glyph(0x41, Lookup::Unicode);
    assert!(a != 0);
    assert_eq!(
        m.glyphs[0].advance,
        f64::from(font.advance(a).unwrap()) / per_em * EM
    );
    assert_eq!(m.glyphs[1].c, '\u{FFFD}');
    assert_eq!(m.no_unicode, 1);
    let pua = m.glyphs[2];
    assert_eq!((pua.id, pua.advance, pua.framed), (0, 62.5, true));
    assert!(pua.missing());
    assert!(!m.glyphs[4].missing());
    assert_eq!(m.glyphs[4].advance, 0.0);
    // The control is framed only if the font lacks U+FFFD, and then never: it is a control.
    assert!(!m.glyphs[1].framed);
    assert_eq!(
        m.missing,
        u64::from(m.glyphs[1].id == 0) + 1 + u64::from(m.glyphs[3].id == 0)
    );
}

#[test]
fn in_an_embedded_face_a_character_is_the_code_whose_letter_it_is() {
    // The face draws 'A' (code F0DF by the mirror rule) as glyph 1 and nothing at U+0041.
    let name: Vec<u16> = "Tahoma".encode_utf16().collect();
    let mut faces =
        crate::font::Faces::of_fonts(vec![(name.clone(), crate::font::face_font(&[(0xF0DF, 1)]))]);
    let id = faces.face(&name).unwrap();
    let loaded = faces.loaded(id).unwrap();
    let m = measure("AB", &loaded.font, Some(loaded.letters)).unwrap();
    assert_eq!((m.glyphs[0].id, m.glyphs[1].id), (1, 0));
    assert_eq!(m.missing, 1);
    // Looked up by Unicode, the same face has neither.
    let m = measure("AB", &loaded.font, None).unwrap();
    assert_eq!(m.missing, 2);
}

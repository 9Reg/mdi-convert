//! The note's RTF reader on made-up notes: the rules of spec 0001 §3c one by one, the shape of
//! MDI-FORMAT §13.6, and hostile bytes. No real text is here.

use super::{MAX_CHARS, MAX_DEPTH, NoteText, Plain, read};
use crate::enc::Rng;

/// A note in the one shape seen, with `body` after `\lang1031 `.
fn shaped(body: &str) -> Vec<u8> {
    format!(
        "{{\\rtf1\\ansi\\ansicpg1252\\deff0\\deflang1031{{\\fonttbl{{\\f0\\fnil\\fcharset0 Tahoma;}}}}\
         {{\\colortbl ;\\red0\\green0\\blue0;}}{{\\*\\generator Riched20 x;}}\\viewkind4\\uc1\\pard\\cf1\\f0\\fs18\\lang1031 {body}}}"
    )
    .into_bytes()
}

fn paras(rtf: &[u8]) -> Vec<String> {
    read(rtf).paragraphs().map(str::to_owned).collect()
}

fn body(b: &str) -> Vec<String> {
    paras(&shaped(b))
}

fn reasons(rtf: &[u8]) -> Vec<Plain> {
    read(rtf).reasons
}

#[test]
fn the_seen_shape_is_not_plain() {
    let n = read(&shaped("Hello\\par world\\par"));
    assert_eq!(n.reasons, vec![]);
    assert!(!n.plain());
    assert_eq!(n.paragraphs().collect::<Vec<_>>(), ["Hello", "world"]);
    assert_eq!(n.chars, 12);
}

#[test]
fn the_shape_allows_lang_1033_raw_line_ends_and_two_hex_bytes() {
    let rtf = b"{\\rtf1\\ansi\\ansicpg1252\\deff0\\deflang1033\r\n{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}\r\n\
        {\\colortbl ;\\red0\\green0\\blue0;}\r\n{\\*\\generator Riched20 x;}\\viewkind4\\uc1\r\n\\pard\\cf1\\f0\\fs18\\lang1033 caf\\'e9 \\'80\\par\r\n}";
    let n = read(rtf);
    assert_eq!(n.reasons, vec![]);
    assert_eq!(n.text, "caf\u{e9} \u{20ac}\n");
}

#[test]
fn each_departure_from_the_shape_is_a_reason() {
    let cases: [(&[u8], Plain); 14] = [
        (b"plain text", Plain::Header),
        (b"{\\rtf2 x}", Plain::Header),
        (b"{\\rtf1 x", Plain::Structure),
        (b"{\\rtf1 x}}", Plain::Structure),
        (b"{\\rtf1 x}y", Plain::Structure),
        (b"{\\rtf1 x}{\\rtf1 y}", Plain::Structure),
        (b"{\\rtf1{{{x}}}}", Plain::Depth),
        (b"{\\rtf1\\b x}", Plain::Word),
        (b"{\\rtf1\\fs20 x}", Plain::Word),
        (b"{\\rtf1\\ansicpg1252 {\\*\\foo x}}", Plain::Word),
        (b"{\\rtf1 a\\~b}", Plain::Symbol),
        (b"{\\rtf1 \x01}", Plain::Byte),
        (b"{\\rtf1 \xe9}", Plain::Byte),
        (b"{\\rtf1 \\'81}", Plain::Hole),
    ];
    for (rtf, want) in cases {
        assert!(
            reasons(rtf).contains(&want),
            "{:?}: {:?}",
            String::from_utf8_lossy(rtf),
            reasons(rtf)
        );
    }
}

#[test]
fn font_and_colour_tables_are_checked() {
    let font = b"{\\rtf1{\\fonttbl{\\f0\\fnil\\fcharset0 Arial;}}}";
    assert!(reasons(font).contains(&Plain::Font));
    let colour = b"{\\rtf1{\\colortbl ;\\red0\\green0\\blue0;\\red0\\green0\\blue0;}}";
    assert!(reasons(colour).contains(&Plain::Colour));
    let red = b"{\\rtf1{\\colortbl ;\\red255\\green0\\blue0;}}";
    assert!(reasons(red).contains(&Plain::Word));
    let long = b"{\\rtf1{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;Tahoma;Tahoma;Tahoma;}}}";
    assert!(reasons(long).contains(&Plain::Font));
}

/// The seen shape with one part taken out (`from` replaced by `to`).
fn shaped_without(from: &str, to: &str) -> Vec<u8> {
    let s = String::from_utf8(shaped("hello\\par")).unwrap();
    assert!(s.contains(from), "{from}");
    s.replacen(from, to, 1).into_bytes()
}

#[test]
fn a_note_without_the_shapes_parts_is_plain() {
    assert_eq!(reasons(&shaped("hello\\par")), vec![]);
    // Nothing foreign, but not the shape either.
    let n = read(b"{\\rtf1 hello}");
    assert_eq!(n.text, "hello");
    assert!(n.reasons.contains(&Plain::Missing) && n.reasons.contains(&Plain::Font));
    assert_eq!(reasons(&shaped_without("\\fs18", "")), vec![Plain::Missing]);
    assert_eq!(
        reasons(&shaped_without("\\f0\\fs18", "\\fs18")),
        vec![Plain::Missing]
    );
    assert_eq!(
        reasons(&shaped_without("\\ansicpg1252", "")),
        vec![Plain::Missing]
    );
    assert_eq!(
        reasons(&shaped_without(
            "{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}",
            ""
        )),
        vec![Plain::Font]
    );
    // Black is the default: no colour table is fine without `\cf1`, not with it.
    let no_table = shaped_without("{\\colortbl ;\\red0\\green0\\blue0;}", "");
    assert_eq!(reasons(&no_table), vec![Plain::Colour]);
    let no_cf = String::from_utf8(no_table)
        .unwrap()
        .replacen("\\cf1", "", 1);
    assert_eq!(reasons(no_cf.as_bytes()), vec![]);
    // A size or font that is set to another value, or only after the text, is not in force.
    assert!(reasons(&shaped_without("\\fs18", "\\fs20")).contains(&Plain::Missing));
    assert!(reasons(&shaped("a\\fs20 b")).contains(&Plain::Missing));
    // In force by the group around.
    assert_eq!(reasons(&shaped("{a}")), vec![]);
    // No text, nothing to draw in the wrong size.
    assert_eq!(reasons(&shaped_without("\\fs18", "")), vec![Plain::Missing]);
}

#[test]
fn reasons_come_once_in_order() {
    let n = read(b"x\\b\\i\\'81\\'8d{{{{y}}}}");
    assert_eq!(
        n.reasons,
        vec![
            Plain::Header,
            Plain::Structure,
            Plain::Depth,
            Plain::Word,
            Plain::Hole,
            Plain::Font,
            Plain::Missing
        ]
    );
    assert!(Plain::Cut.as_str() == "cut" && Plain::TooDeep.as_str() == "too-deep");
}

#[test]
fn paragraphs_the_last_par_opens_no_empty_line() {
    assert_eq!(body("a\\par"), ["a"]);
    assert_eq!(body("a\\par b"), ["a", "b"]);
    assert_eq!(body("a"), ["a"]);
    assert_eq!(body(""), Vec::<String>::new());
}

#[test]
fn only_a_paragraph_ended_by_a_break_is_followed_by_a_newline() {
    let a = read(&shaped("a\\par"));
    let b = read(&shaped("a"));
    assert_eq!((a.text.as_str(), a.chars), ("a\n", 2));
    assert_eq!((b.text.as_str(), b.chars), ("a", 1));
    assert!(a.paragraphs().eq(b.paragraphs()));
    assert_eq!(read(&shaped("a\\par\\par b")).text, "a\n\nb");
}

#[test]
fn an_empty_paragraph_is_an_empty_line() {
    assert_eq!(body("a\\par\\par b\\par"), ["a", "", "b"]);
    assert_eq!(body("\\par"), [""]);
    assert_eq!(body("\\par\\par"), ["", ""]);
}

#[test]
fn breaks_are_par_line_row_sect_page() {
    assert_eq!(
        body("a\\line b\\row c\\sect d\\page e"),
        ["a", "b", "c", "d", "e"]
    );
}

#[test]
fn a_backslash_before_a_line_end_is_par() {
    assert_eq!(paras(b"{\\rtf1 a\\\nb\\\r\nc\\\rd}"), ["a", "b", "c", "d"]);
}

#[test]
fn raw_line_ends_are_nothing_and_a_raw_tab_is_a_space() {
    assert_eq!(paras(b"{\\rtf1 a\r\nb\nc\rd\te}"), ["abcd e"]);
}

#[test]
fn a_raw_tab_and_a_raw_delete_make_the_note_plain() {
    assert_eq!(reasons(&shaped("a\tb\\par")), vec![Plain::Byte]);
    assert_eq!(reasons(&shaped("a\x7fb\\par")), vec![Plain::Byte]);
    assert_eq!(reasons(&shaped("a\r\nb\\par")), vec![]);
    assert_eq!(body("a\tb\\par"), ["a b"]);
}

#[test]
fn parts_inside_a_skipped_destination_do_not_stand_in_for_the_real_ones() {
    let cpg = shaped_without("\\ansicpg1252", "{\\*\\generator\\ansicpg1252 x;}");
    assert_eq!(reasons(&cpg), vec![Plain::Missing]);
    // Not at the root either, in a group of its own.
    let cpg = shaped_without("\\ansicpg1252", "{\\ansicpg1252}");
    assert!(reasons(&cpg).contains(&Plain::Missing));
    let font = shaped_without(
        "{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}",
        "{\\*\\generator\\fonttbl Tahoma;}",
    );
    assert!(reasons(&font).contains(&Plain::Font));
    let colour = shaped_without(
        "{\\colortbl ;\\red0\\green0\\blue0;}",
        "{\\*\\generator\\colortbl ;;}",
    );
    assert_eq!(reasons(&colour), vec![Plain::Colour]);
    // A table after the root has closed is not one either.
    let late = shaped_without("{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}", "");
    let late = [late.as_slice(), b"{\\fonttbl{\\f0 Tahoma;}}"].concat();
    assert!(reasons(&late).contains(&Plain::Font));
}

#[test]
fn a_font_table_needs_an_f0_entry() {
    let from = "{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}";
    assert_eq!(reasons(&shaped("a\\par")), vec![]);
    for to in ["{\\fonttbl Tahoma;}", "{\\fonttbl{\\fnil Tahoma;}}"] {
        assert_eq!(
            reasons(&shaped_without(from, to)),
            vec![Plain::Font],
            "{to}"
        );
    }
    // `\f1` is not font 0.
    let f1 = shaped_without(from, "{\\fonttbl{\\f1\\fnil Tahoma;}}");
    assert!(reasons(&f1).contains(&Plain::Font));
}

#[test]
fn an_escaped_control_byte_makes_the_note_plain_as_the_raw_byte_does() {
    for esc in ["\\'00", "\\'09", "\\'0d", "\\'1f", "\\'7f", "\\'7F"] {
        let n = read(&shaped(&format!("a{esc}b\\par")));
        assert_eq!(n.reasons, vec![Plain::Byte], "{esc}");
    }
    // The line break the reader gives 0x0A, and a printable byte, are the shape.
    let n = read(&shaped("a\\'0ab\\'20c\\'e9\\par"));
    assert_eq!(n.reasons, vec![]);
    assert_eq!(n.paragraphs().collect::<Vec<_>>(), ["a", "b c\u{e9}"]);
}

#[test]
fn a_star_not_before_a_control_word_or_before_another_destination_is_a_departure() {
    assert_eq!(reasons(&shaped("{\\*\\generator g;}z")), vec![]);
    for body in [
        "{\\*abc}z",
        "{\\*}z",
        "{\\*\\'41\\generator g;}z",
        "{\\*{\\generator g;}}z",
        "{\\*~}z",
        "{\\*\\foo x;}z",
        "{\\*\\info x;}z",
    ] {
        assert!(
            reasons(&shaped(body)).contains(&Plain::Word),
            "{body}: {:?}",
            reasons(&shaped(body))
        );
    }
    // A `\*` at the very end.
    assert!(reasons(b"{\\rtf1{\\*").contains(&Plain::Word));
}

#[test]
fn a_bad_hex_escape_skips_only_the_backslash_and_quote() {
    assert_eq!(body("\\'4gz"), ["4gz"]);
    assert_eq!(body("\\'g4z"), ["g4z"]);
    assert_eq!(body("{\\'4}z"), ["4z"]);
    assert_eq!(body("a\\'"), ["a"]);
    assert_eq!(body("a\\'4"), ["a4"]);
    assert_eq!(body("\\'41"), ["A"]);
    assert_eq!(reasons(&shaped("\\'4gz")), vec![Plain::Symbol]);
}

#[test]
fn groups_nest_and_uc_is_kept_per_group() {
    // uc2 in the inner group does not outlive it.
    assert_eq!(body("{\\uc2\\u65 xxA}\\u66 xB"), ["AABB"]);
}

#[test]
fn depth_64_is_read_and_depth_65_ends_the_note() {
    let mut ok = b"{\\rtf1 a".to_vec();
    for _ in 0..(MAX_DEPTH - 1) {
        ok.extend_from_slice(b"{b");
    }
    ok.extend_from_slice(&[b'}'; 64]);
    let n = read(&ok);
    assert!(n.text.starts_with('a') && n.text.matches('b').count() == 63);
    assert!(!n.reasons.contains(&Plain::TooDeep));
    // One more: "the rest of the note is skipped".
    let mut deep = b"{\\rtf1 a".to_vec();
    for _ in 0..MAX_DEPTH {
        deep.extend_from_slice(b"{b");
    }
    deep.extend_from_slice(b"ZZZ");
    let n = read(&deep);
    assert_eq!(n.text.matches('b').count(), 63);
    assert!(!n.text.contains('Z'));
    assert!(n.reasons.contains(&Plain::TooDeep));
}

#[test]
fn a_million_open_groups_do_not_recurse() {
    let rtf = vec![b'{'; 1_000_000];
    assert!(read(&rtf).reasons.contains(&Plain::TooDeep));
}

#[test]
fn a_word_of_32_letters_is_read_and_one_of_33_is_ignored() {
    let w32 = "q".repeat(32);
    let w33 = "q".repeat(33);
    assert_eq!(body(&format!("a\\{w32} b")), ["ab"]);
    // Attached to the next letter a word is longer than 32 and is all of it, text and all.
    assert_eq!(body(&format!("a\\{w32}b")), ["a"]);
    assert_eq!(body(&format!("a\\{w33}b")), ["a"]);
    // The 33-letter word is whole: its first 32 letters are not a word and its last is no text.
    assert_eq!(body(&format!("a\\{w33} b")), ["ab"]);
    assert_eq!(body(&format!("a\\{w33}1 b")), ["ab"]);
    // A name that ends where the letters end: the next is text.
    assert_eq!(body("a\\parx"), ["a"]);
}

#[test]
fn a_word_takes_one_trailing_space_and_a_minus_only_before_a_digit() {
    assert_eq!(body("a\\b  b"), ["a b"]);
    assert_eq!(body("a\\b-b"), ["a-b"]);
    assert_eq!(body("a\\b-5 b"), ["ab"]);
}

#[test]
fn ten_digits_are_the_parameter_and_the_eleventh_is_text() {
    // The largest parameter, ten nines, is read whole and exactly.
    assert_eq!(paras(b"{\\rtf1 a\\bin9999999999 b}"), ["a"]);
    assert_eq!(body("\\u9999999999 ?b"), ["b"]);
    // \bin with 11 digits skips what is left, not a wrapped few bytes.
    assert_eq!(paras(b"{\\rtf1 a\\bin99999999999 bcdef}"), ["a"]);
    assert_eq!(paras(b"{\\rtf1 a\\bin9999999999 bcdef}"), ["a"]);
    // The 11th digit is text, and is the \u's fallback (one item), as the word ends at ten.
    assert_eq!(body("a\\u00000065536 ?b"), ["a\u{1999} ?b"]);
    assert_eq!(body("a\\u12345678901 ?b"), ["a ?b"]);
    // Ten digits with leading zeros still read as the number.
    assert_eq!(body("\\u0000000065 ?"), ["A"]);
}

#[test]
fn the_eleventh_digit_is_text_and_a_long_zero_run_does_not_pass_as_the_shape() {
    // `\fs18` with leading zeros: 10 digits are the parameter (fs1), the 11th is text.
    let n = read(&shaped_without("\\fs18", "\\fs00000000018"));
    assert!(n.reasons.contains(&Plain::Word));
    assert!(n.text.starts_with('8'), "{:?}", n.text);
    // Ten zeros are the parameter 0; the digit after them is text.
    assert_eq!(body("\\par\\cf00000000001 x"), ["", "1 x"]);
    // A long run of digits after a word is text, capped by the note's cap, not read as a number.
    let mut rtf = b"{\\rtf1 \\fs".to_vec();
    rtf.extend(std::iter::repeat_n(b'7', 50));
    rtf.push(b'}');
    let n = read(&rtf);
    assert_eq!(n.chars, 40);
    assert!(n.reasons.contains(&Plain::Word));
}

#[test]
fn symbols_that_are_text() {
    assert_eq!(body("\\{a\\}\\\\"), ["{a}\\"]);
    assert_eq!(body("a\\~b"), ["a\u{a0}b"]);
    assert_eq!(body("a\\_b"), ["a-b"]);
    assert_eq!(body("a\\-b"), ["ab"]);
    assert_eq!(body("a\\'e4b"), ["a\u{e4}b"]);
    assert_eq!(body("a\\'zzb \\'4"), ["azzb 4"]);
    assert_eq!(body("a\\#b\\%c"), ["abc"]);
    assert_eq!(paras(b"{\\rtf1 a\\"), ["a"]);
}

#[test]
fn words_that_are_text() {
    assert_eq!(body("a\\tab b\\cell c"), ["a b c"]);
    assert_eq!(
        body(
            "\\emdash \\endash \\bullet \\lquote \\rquote \\ldblquote \\rdblquote \\emspace \\enspace "
        ),
        ["\u{2014}\u{2013}\u{2022}\u{2018}\u{2019}\u{201c}\u{201d}\u{2003}\u{2002}"]
    );
    assert_eq!(body("a\\b\\i0\\foo123 b"), ["ab"]);
}

#[test]
fn code_page_1252() {
    assert_eq!(
        paras(b"{\\rtf1 \x80\x85\x9f\xa0\xe9\xff}"),
        ["\u{20ac}\u{2026}\u{178}\u{a0}\u{e9}\u{ff}"]
    );
    for b in [0x81u8, 0x8d, 0x8f, 0x90, 0x9d] {
        let mut rtf = b"{\\rtf1 ".to_vec();
        rtf.push(b);
        rtf.push(b'}');
        let n = read(&rtf);
        assert_eq!(n.text, "\u{fffd}");
        assert!(n.reasons.contains(&Plain::Hole));
        let n = read(format!("{{\\rtf1 \\'{b:02x}}}").as_bytes());
        assert_eq!(n.text, "\u{fffd}");
        assert!(n.reasons.contains(&Plain::Hole));
    }
    // Every other byte has a character, and the five are the only holes.
    let mut holes = 0;
    for b in 0x80..=0xFFu8 {
        let n = read(&[b'{', b'\\', b'r', b't', b'f', b'1', b' ', b, b'}']);
        if n.text == "\u{fffd}" {
            holes += 1;
        }
    }
    assert_eq!(holes, 5);
}

#[test]
fn unicode_signed_range_and_fallback() {
    assert_eq!(body("\\u65 ?"), ["A"]);
    assert_eq!(body("\\u8364 ?"), ["\u{20ac}"]);
    // Negative: N + 65536.
    assert_eq!(body("\\u-3 ?"), ["\u{fffd}"]);
    assert_eq!(body("\\u-4064 ?"), ["\u{f020}"]);
    // Out of range: dropped, the fallback still skipped.
    assert_eq!(body("a\\u65536 ?b"), ["ab"]);
    assert_eq!(body("a\\u-65537 ?b"), ["ab"]);
    assert_eq!(body("a\\u65535 ?b"), ["a\u{ffff}b"]);
    assert_eq!(body("a\\u-65536 ?b"), ["a\u{0}b"]);
    // \uc0: no fallback; \uc1: one; \uc10 and \uc11 (cut to 10).
    assert_eq!(body("\\uc0\\u65 BC"), ["ABC"]);
    assert_eq!(body("\\uc1\\u65 BC"), ["AC"]);
    assert_eq!(body("\\uc10\\u65 0123456789C"), ["AC"]);
    assert_eq!(body("\\uc11\\u65 0123456789C"), ["AC"]);
    assert_eq!(body("\\uc-5\\u65 BC"), ["ABC"]);
    // Ten nines are the parameter (cut to 10); the 11th nine is text.
    assert_eq!(body("\\uc99999999999\\u65 0123456789C"), ["9AC"]);
}

#[test]
fn fallback_counts_each_item_and_stops_at_a_group_edge() {
    // A raw byte, \'hh, a word and a symbol count one each; raw line ends do not.
    assert_eq!(body("\\uc4\\u65 a\r\n\\'41\\foo\\~B"), ["AB"]);
    assert_eq!(body("\\uc2\\u65 \\bin3 xyzQB"), ["AB"]);
    // A \binN with its bytes counts one, and its bytes are as they are (a brace among them).
    assert_eq!(body("\\uc1\\u65 \\bin3 }}}B"), ["AB"]);
    // A group edge ends the count: the group's own text follows.
    assert_eq!(body("\\uc3\\u65 {BC}D"), ["ABCD"]);
    assert_eq!(body("{\\uc3\\u65 B}CD"), ["ACD"]);
    assert_eq!(body("{\\uc3\\u65 }CD"), ["ACD"]);
    // The fallback of a \u that ends the note does not run past the end.
    assert_eq!(paras(b"{\\rtf1 \\uc5\\u65 "), ["A"]);
}

#[test]
fn surrogates() {
    // One character from a pair, the fallback skipped between.
    assert_eq!(body("\\u-10179 ?\\u-8704 ?"), ["\u{1F600}"]);
    assert_eq!(body("\\uc0\\u-10179\\u-8704"), ["\u{1F600}"]);
    // A high one alone, at the end, before text, before another high, before a non-low unit.
    assert_eq!(body("\\u-10179 ?"), ["\u{fffd}"]);
    assert_eq!(body("\\u-10179 ?a"), ["\u{fffd}a"]);
    assert_eq!(
        body("\\u-10179 ?\\u-10179 ?\\u-8704 ?"),
        ["\u{fffd}\u{1F600}"]
    );
    assert_eq!(body("\\u-10179 ?\\u65 ?"), ["\u{fffd}A"]);
    assert_eq!(body("\\u-10179 ?\\par"), ["\u{fffd}"]);
    // A low one alone.
    assert_eq!(body("\\u-8704 ?"), ["\u{fffd}"]);
    assert_eq!(body("\\u-8704 ?\\u-10179 ?"), ["\u{fffd}\u{fffd}"]);
    // A pair is two units to the plain count but one character.
    assert_eq!(read(&shaped("\\u-10179 ?\\u-8704 ?")).chars, 1);
}

#[test]
fn bin_skips_its_bytes_and_at_most_what_is_left() {
    assert_eq!(body("a{\\bin4 {\\}b}c"), ["ac"]);
    assert_eq!(body("a\\bin0 b"), ["ab"]);
    assert_eq!(body("a\\bin-3 b"), ["ab"]);
    // Past the end: all that is left, no panic.
    assert_eq!(paras(b"{\\rtf1 a\\bin1000 bcd"), ["a"]);
    assert_eq!(paras(b"{\\rtf1 a\\bin"), ["a"]);
    // The one space after the word is not a byte of it.
    assert_eq!(body("a\\bin1 XYb"), ["aYb"]);
}

#[test]
fn destinations_are_skipped_with_everything_inside() {
    for dest in [
        "fonttbl",
        "colortbl",
        "stylesheet",
        "info",
        "header",
        "headerl",
        "headerr",
        "headerf",
        "footer",
        "footerl",
        "footerr",
        "footerf",
        "pict",
        "object",
        "listtable",
        "listoverridetable",
        "revtbl",
        "rsidtbl",
        "generator",
        "xmlnstbl",
        "themedata",
        "colorschememapping",
        "latentstyles",
        "datastore",
    ] {
        let n =
            paras(format!("{{\\rtf1 a{{\\{dest} hidden\\par {{more\\par}}\\u65 ?}}b}}").as_bytes());
        assert_eq!(n, ["ab"], "{dest}");
    }
    // Any group that begins \*.
    assert_eq!(paras(b"{\\rtf1 a{\\*\\whatever hidden\\par}b}"), ["ab"]);
    assert_eq!(paras(b"{\\rtf1 a{\\*\\foo{\\bar x\\par}y}b}"), ["ab"]);
    // \* elsewhere than first is no destination.
    assert_eq!(paras(b"{\\rtf1 a{x\\*y}b}"), ["axyb"]);
    // The group's end is found past an escaped brace and a \bin.
    assert_eq!(paras(b"{\\rtf1 a{\\*\\x \\}\\{ \\bin2 }}}b}"), ["ab"]);
    // The next group after a skipped one is text again.
    assert_eq!(paras(b"{\\rtf1 {\\info x}b{\\pict y}c}"), ["bc"]);
}

#[test]
fn text_is_read_whatever_the_shape() {
    let n = read(b"just some text\\par more");
    assert!(n.plain());
    assert_eq!(
        n.paragraphs().collect::<Vec<_>>(),
        ["just some text", "more"]
    );
}

#[test]
fn the_text_stops_at_the_cap_and_says_so() {
    let mut rtf = b"{\\rtf1 ".to_vec();
    rtf.extend(std::iter::repeat_n(b'a', MAX_CHARS + 10));
    rtf.push(b'}');
    let n = read(&rtf);
    assert_eq!(n.chars, MAX_CHARS);
    assert_eq!(n.text.len(), MAX_CHARS);
    assert!(n.reasons.contains(&Plain::Cut));
    let mut rtf = b"{\\rtf1 ".to_vec();
    rtf.extend(std::iter::repeat_n(b'a', MAX_CHARS));
    rtf.push(b'}');
    assert!(!read(&rtf).reasons.contains(&Plain::Cut));
}

#[test]
fn a_cut_note_is_cut_only_not_structure() {
    let long = "a".repeat(MAX_CHARS + 1);
    let n = read(&shaped(&format!("{long}\\par")));
    assert_eq!(n.reasons, vec![Plain::Cut]);
    assert_eq!(n.chars, MAX_CHARS);
    // The note ends where the text stops, so open groups there are the cut's, not a fault; an
    // uncut note with an open group is.
    assert!(read(b"{\\rtf1 {x").reasons.contains(&Plain::Structure));
}

#[test]
fn nothing_after_the_root_group_is_drawn() {
    for (rtf, want) in [
        (&b"{\\rtf1 a}bc"[..], "a"),
        (b"{\\rtf1 a}{x}", "a"),
        (b"{\\rtf1 a}{\\rtf1 b\\par c}", "a"),
        (b"{\\rtf1 a\\par}\\par z", "a\n"),
        (b"{\\rtf1 a}}b", "a"),
        (b"{\\rtf1 a}\r\n", "a"),
    ] {
        let n = read(rtf);
        assert_eq!(n.text, want, "{:?}", String::from_utf8_lossy(rtf));
        assert_eq!(n.chars, n.text.chars().count());
    }
    assert!(reasons(b"{\\rtf1 a}bc").contains(&Plain::Structure));
    assert!(reasons(b"{\\rtf1 a}{x}").contains(&Plain::Structure));
    // A high surrogate pending at the root's close is U+FFFD there, in the text.
    assert_eq!(read(b"{\\rtf1 a\\u-10179 ?}b").text, "a\u{FFFD}");
}

#[test]
fn empty_and_tiny_inputs() {
    assert_eq!(
        read(b""),
        NoteText {
            text: String::new(),
            chars: 0,
            reasons: vec![Plain::Header, Plain::Font, Plain::Missing]
        }
    );
    for rtf in [
        &b"{"[..],
        b"}",
        b"\\",
        b"\\'",
        b"\\'4",
        b"{\\",
        b"\\*",
        b"{\\*",
    ] {
        let _ = read(rtf);
    }
}

#[test]
fn truncated_at_every_byte_of_a_sample_never_panics() {
    let mut sample =
        shaped("Hello\\par w\\'e4\\u-10179 ?\\u-8704 ?\\bin3 xyz{\\*\\q a}\\uc2\\u65 bc\\par");
    sample.extend_from_slice(b"\\\r\n\\~\\_\\-\\tab\\emdash");
    for n in 0..=sample.len() {
        let n = read(&sample[..n]);
        assert!(n.chars <= MAX_CHARS);
    }
    // And every byte of it changed.
    for i in 0..sample.len() {
        let mut s = sample.clone();
        s[i] = 0xFF;
        let _ = read(&s);
        s[i] = b'\\';
        let _ = read(&s);
        s[i] = b'{';
        let _ = read(&s);
    }
}

#[test]
fn random_bytes_never_panic_and_take_linear_time() {
    // Seeded; bytes drawn mostly from the RTF's own alphabet so the paths are met.
    const ALPHABET: &[u8] = b"{}\\\\'*-~_ 0123456789abcdefuncbinpar\r\n\t";
    let mut rng = Rng::new(0x5EED);
    let mut time = Vec::new();
    for size in [100_000usize, 400_000] {
        let mut rtf = Vec::with_capacity(size);
        for _ in 0..size {
            let r = rng.next_u64();
            if r.is_multiple_of(4) {
                rtf.push((r >> 8) as u8);
            } else {
                rtf.push(ALPHABET[((r >> 8) as usize) % ALPHABET.len()]);
            }
        }
        let t = std::time::Instant::now();
        let n = read(&rtf);
        time.push(t.elapsed());
        assert!(n.chars <= MAX_CHARS && n.text.chars().count() == n.chars);
        // Purely random bytes too.
        let raw: Vec<u8> = (0..size).map(|_| (rng.next_u64() >> 16) as u8).collect();
        let _ = read(&raw);
    }
    // Four times the input, not sixteen: a loose bound (a quadratic reader would be far past it).
    let (a, b) = (time[0].as_secs_f64().max(0.001), time[1].as_secs_f64());
    assert!(b < a * 40.0 + 0.5, "{time:?}");
}

#[test]
fn hostile_shapes_stay_linear() {
    // Many fallbacks, many bins, many unclosed groups, one long word, one long number.
    let mut rtf = b"{\\rtf1 ".to_vec();
    for _ in 0..100_000 {
        rtf.extend_from_slice(b"{\\u-10179 \\bin9 {\\uc10 }}");
    }
    let t = std::time::Instant::now();
    let _ = read(&rtf);
    let mut long = b"{\\rtf1 \\".to_vec();
    long.extend(std::iter::repeat_n(b'a', 5_000_000));
    let _ = read(&long);
    let mut num = b"{\\rtf1 \\u".to_vec();
    num.extend(std::iter::repeat_n(b'9', 5_000_000));
    let _ = read(&num);
    assert!(t.elapsed().as_secs() < 20);
}

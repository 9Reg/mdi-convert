//! What a font search asks of a face (spec 0001 §3a, "Named fonts"): whether its names equal the
//! LOGFONT name, its style, and the weight and width classes that rank equal candidates.

use std::collections::HashSet;

use super::name::{self, Record};
use super::sfnt::be16;

/// Name IDs compared, in this order: family (1), typographic family (16), full name (4).
const IDS: [u16; 3] = [1, 16, 4];

/// A name as it is compared: case-folded, spaces at both ends left off.
///
/// Claude's call: case folding is Unicode lowercase per character (std has no full folding).
pub(super) fn fold(name: &str) -> String {
    name.trim_matches(' ')
        .chars()
        .flat_map(char::to_lowercase)
        .collect()
}

/// The records a name is looked for in: those of platform 3 with encoding 1 or 10 if the table has
/// any, else those of platform 1 (read as Mac Roman).
///
/// Claude's call: the choice is made once for the whole table, not for each name ID.
fn comparable<'a>(records: &[Record<'a>]) -> Vec<Record<'a>> {
    let windows: Vec<Record<'a>> = records
        .iter()
        .copied()
        .filter(|r| r.platform == 3 && matches!(r.encoding, 1 | 10))
        .collect();
    if windows.is_empty() {
        records
            .iter()
            .copied()
            .filter(|r| r.platform == 1)
            .collect()
    } else {
        windows
    }
}

/// The name ID (1, 16 or 4) of the first record, in the order ID 1, 16, 4, whose folded text equals
/// `wanted` folded; `None` when no name does. An empty `wanted` matches nothing.
pub(super) fn matched_id(name_table: &[u8], wanted: &str) -> Option<u16> {
    let wanted = fold(wanted);
    if wanted.is_empty() {
        return None;
    }
    let records = comparable(&name::records(name_table));
    IDS.into_iter().find(|&id| {
        records
            .iter()
            .filter(|r| r.id == id)
            .filter_map(Record::text)
            .any(|t| fold(&t) == wanted)
    })
}

/// Every name a face can be found by (spec 0001 §8, "Font search": the index of the search): the
/// folded texts of IDs 1, 16 and 4 of the records [`matched_id`] reads, each text once with the
/// first ID it has in the order 1, 16, 4; an empty text left out. The texts seen are kept in a set,
/// so a table of 4096 records costs 4096 lookups, not 4096 × 4096 comparisons (spec 0001 §8: a
/// search over a list the input made is a map, not a scan).
pub(super) fn names(name_table: &[u8]) -> Vec<(u16, String)> {
    let records = comparable(&name::records(name_table));
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<(u16, String)> = Vec::new();
    for id in IDS {
        for text in records
            .iter()
            .filter(|r| r.id == id)
            .filter_map(Record::text)
        {
            let folded = fold(&text);
            if !folded.is_empty() && seen.insert(folded.clone()) {
                out.push((id, folded));
            }
        }
    }
    out
}

/// The face's full name, as the report names a font found (spec 0001 §5): the text of the first
/// name ID 4 record of those [`matched_id`] reads, not folded.
pub(super) fn full_name(name_table: &[u8]) -> Option<String> {
    comparable(&name::records(name_table))
        .iter()
        .filter(|r| r.id == 4)
        .find_map(Record::text)
}

/// Whether a name of the face equals `wanted` (see [`matched_id`]).
pub(super) fn matches(name_table: &[u8], wanted: &str) -> bool {
    matched_id(name_table, wanted).is_some()
}

/// A face's style and ranking classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Style {
    pub(super) bold: bool,
    pub(super) italic: bool,
    /// usWeightClass, `None` without a readable `OS/2`.
    pub(super) weight: Option<u16>,
    /// usWidthClass, `None` without a readable `OS/2`.
    pub(super) width: Option<u16>,
}

/// The style of a face: `OS/2` fsSelection (offset 62) bit 5 bold and bit 0 italic; without an
/// `OS/2` that holds it, `head` macStyle (offset 44) bit 0 bold and bit 1 italic; with neither, plain.
/// The classes are `OS/2` offsets 4 and 6.
pub(super) fn style(os2: Option<&[u8]>, head: Option<&[u8]>) -> Style {
    let weight = os2.and_then(|t| be16(t, 4));
    let width = os2.and_then(|t| be16(t, 6));
    let (bold, italic) = if let Some(sel) = os2.and_then(|t| be16(t, 62)) {
        (sel & 0x20 != 0, sel & 1 != 0)
    } else if let Some(mac) = head.and_then(|t| be16(t, 44)) {
        (mac & 1 != 0, mac & 2 != 0)
    } else {
        (false, false)
    };
    Style {
        bold,
        italic,
        weight,
        width,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
pub(super) mod tests {
    use super::*;

    /// A name table of (platform, encoding, id, string bytes).
    pub(in crate::font) fn table(rows: &[(u16, u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        let strings = 6 + 12 * rows.len();
        for v in [0u16, rows.len() as u16, strings as u16] {
            out.extend(v.to_be_bytes());
        }
        let mut at = 0u16;
        for (p, e, id, s) in rows {
            for v in [*p, *e, 0x409, *id, s.len() as u16, at] {
                out.extend(v.to_be_bytes());
            }
            at += s.len() as u16;
        }
        for (_, _, _, s) in rows {
            out.extend(s);
        }
        out
    }

    pub(in crate::font) fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    #[test]
    fn a_name_matches_folded_and_trimmed_on_id_1_16_or_4() {
        for id in [1, 16, 4] {
            let t = table(&[(3, 1, id, utf16("Made Face"))]);
            assert_eq!(matched_id(&t, "  MADE face "), Some(id));
            assert!(matches(&t, "made face"));
            assert!(!matches(&t, "made  face"));
            assert!(!matches(&t, "made fac"));
        }
        assert!(!matches(&table(&[(3, 1, 2, utf16("Made"))]), "made"));
        assert!(!matches(&table(&[(3, 1, 1, utf16("Made"))]), "   "));
    }

    #[test]
    fn id_1_is_tried_before_16_before_4() {
        let t = table(&[
            (3, 1, 4, utf16("same")),
            (3, 1, 16, utf16("same")),
            (3, 1, 1, utf16("same")),
        ]);
        assert_eq!(matched_id(&t, "same"), Some(1));
        let t = table(&[(3, 1, 4, utf16("same")), (3, 1, 16, utf16("same"))]);
        assert_eq!(matched_id(&t, "same"), Some(16));
    }

    #[test]
    fn encodings_1_and_10_of_platform_3_count_and_others_do_not() {
        assert!(matches(&table(&[(3, 10, 1, utf16("Made"))]), "made"));
        assert!(!matches(&table(&[(3, 0, 1, utf16("Made"))]), "made"));
        assert!(!matches(&table(&[(0, 3, 1, utf16("Made"))]), "made"));
    }

    #[test]
    fn without_a_windows_record_platform_1_is_read_as_mac_roman() {
        let t = table(&[(1, 0, 1, b"Made Face".to_vec())]);
        assert!(matches(&t, "MADE FACE"));
        // 0x8A is a with diaeresis in Mac Roman.
        let t = table(&[(1, 0, 4, vec![0x8A, b'x'])]);
        assert!(matches(&t, "\u{e4}X"));
        // A windows record, once there, is the only kind read.
        let t = table(&[(1, 0, 1, b"mac".to_vec()), (3, 1, 1, utf16("win"))]);
        assert!(matches(&t, "win"));
        assert!(!matches(&t, "mac"));
    }

    #[test]
    fn the_names_of_a_face_are_folded_once_each_with_their_first_id() {
        let t = table(&[
            (3, 1, 4, utf16("Made Face Bold")),
            (3, 1, 2, utf16("Bold")),
            (3, 1, 16, utf16("MADE face")),
            (3, 1, 1, utf16(" Made Face ")),
            (3, 1, 1, utf16("")),
            (1, 0, 1, b"Mac Only".to_vec()),
        ]);
        assert_eq!(
            names(&t),
            vec![
                (1, "made face".to_owned()),
                (4, "made face bold".to_owned())
            ]
        );
        assert_eq!(full_name(&t).as_deref(), Some("Made Face Bold"));
        let mac = table(&[(1, 0, 4, b"Mac Full".to_vec())]);
        assert_eq!(names(&mac), vec![(4, "mac full".to_owned())]);
        assert_eq!(full_name(&mac).as_deref(), Some("Mac Full"));
        assert!(names(&[]).is_empty());
        assert_eq!(full_name(&[]), None);
    }

    #[test]
    fn names_of_4096_records_are_each_kept_once() {
        let distinct: Vec<(u16, u16, u16, Vec<u8>)> = (0..4096u32)
            .map(|i| {
                (
                    3,
                    1,
                    1,
                    utf16(&char::from_u32(0x4E00 + i).unwrap().to_string()),
                )
            })
            .collect();
        assert_eq!(names(&table(&distinct)).len(), 4096);
        let same = vec![(3u16, 1u16, 1u16, utf16("Same")); 4096];
        assert_eq!(names(&table(&same)), vec![(1, "same".to_owned())]);
    }

    #[test]
    fn a_broken_name_table_matches_nothing() {
        assert!(!matches(&[], "a"));
        assert!(!matches(&[0, 0, 0, 5, 0, 6], "a"));
    }

    #[test]
    fn only_spaces_are_trimmed_from_the_ends() {
        let t = table(&[(3, 1, 1, utf16("Made"))]);
        assert!(matches(&t, " made  "));
        for other in ["\tmade", "made\n", "\u{A0}made", "made\u{3000}"] {
            assert!(!matches(&t, other), "{other:?}");
        }
        assert!(!matches(&table(&[(3, 1, 1, utf16("\tMade"))]), "made"));
    }

    #[test]
    fn a_name_table_over_1_mib_gives_no_names() {
        let mut t = table(&[(3, 1, 1, utf16("Made"))]);
        t.resize(1 << 20, 0);
        assert!(matches(&t, "made"));
        t.push(0);
        assert!(!matches(&t, "made"));
    }

    #[test]
    fn at_most_4096_records_are_read() {
        let with_match_at = |n: usize| {
            let mut rows = vec![(3u16, 1u16, 2u16, Vec::new()); n - 1];
            rows.push((3, 1, 1, utf16("Made")));
            table(&rows)
        };
        assert!(matches(&with_match_at(4096), "made"));
        assert!(!matches(&with_match_at(4097), "made"));
    }

    fn os2(weight: u16, width: u16, sel: u16, len: usize) -> Vec<u8> {
        let mut t = vec![0u8; len];
        t[4..6].copy_from_slice(&weight.to_be_bytes());
        t[6..8].copy_from_slice(&width.to_be_bytes());
        if len >= 64 {
            t[62..64].copy_from_slice(&sel.to_be_bytes());
        }
        t
    }

    fn head(mac: u16) -> Vec<u8> {
        let mut t = vec![0u8; 54];
        t[44..46].copy_from_slice(&mac.to_be_bytes());
        t
    }

    #[test]
    fn style_is_fsselection_bits_5_and_0() {
        let s = style(Some(&os2(700, 5, 0x21, 64)), Some(&head(0)));
        assert_eq!((s.bold, s.italic), (true, true));
        let s = style(Some(&os2(400, 5, 0x20, 64)), None);
        assert_eq!((s.bold, s.italic), (true, false));
        let s = style(Some(&os2(400, 5, 0x01, 64)), None);
        assert_eq!((s.bold, s.italic), (false, true));
        // OS/2 wins over head when it holds fsSelection.
        let s = style(Some(&os2(400, 5, 0, 64)), Some(&head(3)));
        assert_eq!((s.bold, s.italic), (false, false));
    }

    #[test]
    fn style_falls_back_to_head_macstyle_bits_0_and_1() {
        for (mac, want) in [
            (0, (false, false)),
            (1, (true, false)),
            (2, (false, true)),
            (3, (true, true)),
        ] {
            let s = style(None, Some(&head(mac)));
            assert_eq!((s.bold, s.italic), want);
            assert_eq!((s.weight, s.width), (None, None));
        }
        // An OS/2 too short for fsSelection is as none; so is none of both.
        let s = style(Some(&os2(700, 3, 0x21, 62)), Some(&head(2)));
        assert_eq!((s.bold, s.italic), (false, true));
        assert!(!style(None, None).bold);
        assert!(!style(None, Some(&[0; 10])).italic);
    }

    #[test]
    fn weight_and_width_classes_are_os2_offsets_4_and_6() {
        let s = style(Some(&os2(700, 3, 0, 64)), None);
        assert_eq!((s.weight, s.width), (Some(700), Some(3)));
        // Short of fsSelection, still readable classes.
        let s = style(Some(&os2(300, 7, 0, 8)), None);
        assert_eq!((s.weight, s.width), (Some(300), Some(7)));
        let s = style(Some(&[0; 5]), None);
        assert_eq!((s.weight, s.width), (None, None));
    }
}

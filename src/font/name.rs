//! The `name` table (S85 `name`): its records, read within caps, and the text of each.

use super::macroman;
use super::sfnt::{be16, bytes};

/// A `name` table over this is not read: the face has no names (spec 0001 §8, "Font search").
pub(super) const MAX_NAME_TABLE: usize = 1 << 20;
/// At most this many records of a `name` table are read (spec 0001 §8).
const MAX_RECORDS: usize = 4096;

/// One record whose string is inside the table.
#[derive(Clone, Copy, Debug)]
pub(super) struct Record<'a> {
    pub(super) platform: u16,
    pub(super) encoding: u16,
    pub(super) id: u16,
    pub(super) string: &'a [u8],
}

impl Record<'_> {
    /// The record's text: UTF-16BE for platforms 0 and 3 (a lone surrogate or an odd last byte is
    /// U+FFFD), Mac Roman for platform 1 (a byte it has no character for is U+FFFD), else `None`.
    pub(super) fn text(&self) -> Option<String> {
        match self.platform {
            0 | 3 => {
                let units = self.string.chunks(2).map(|c| match c {
                    [a, b] => u16::from_be_bytes([*a, *b]),
                    _ => 0xFFFD,
                });
                Some(
                    char::decode_utf16(units)
                        .map(|c| c.unwrap_or('\u{FFFD}'))
                        .collect(),
                )
            }
            1 => Some(
                self.string
                    .iter()
                    .map(|&b| macroman::to_char(b).unwrap_or('\u{FFFD}'))
                    .collect(),
            ),
            _ => None,
        }
    }
}

/// The records of a `name` table, in their order: at most 4096, those whose string is outside the
/// table left out. A table over 1 MiB, or whose header cannot be read, gives none.
pub(super) fn records(name: &[u8]) -> Vec<Record<'_>> {
    let mut out = Vec::new();
    if name.len() > MAX_NAME_TABLE {
        return out;
    }
    let (Some(count), Some(strings)) = (be16(name, 2), be16(name, 4)) else {
        return out;
    };
    for i in 0..usize::from(count).min(MAX_RECORDS) {
        let at = 6 + 12 * i;
        let field = |k: usize| be16(name, at + 2 * k);
        let (Some(platform), Some(encoding), Some(id), Some(len), Some(off)) =
            (field(0), field(1), field(3), field(4), field(5))
        else {
            break;
        };
        let start = usize::from(strings) + usize::from(off);
        if let Some(string) = bytes(name, start, usize::from(len)) {
            out.push(Record {
                platform,
                encoding,
                id,
                string,
            });
        }
    }
    out
}

/// The font's own PostScript name (spec 0001 §3d): the first name ID 6 record of platform 3, else of
/// platform 0, else of platform 1.
pub(super) fn postscript(records: &[Record<'_>]) -> Option<String> {
    [3, 0, 1].into_iter().find_map(|platform| {
        records
            .iter()
            .find(|r| r.id == 6 && r.platform == platform)
            .and_then(Record::text)
    })
}

/// Whether any name ID 6 record reads `LastResort`, which krilla refuses as it does glyph 0.
pub(super) fn is_last_resort(records: &[Record<'_>]) -> bool {
    records
        .iter()
        .filter(|r| r.id == 6)
        .any(|r| r.text().as_deref() == Some("LastResort"))
}

/// The one record of a rebuilt font's `name` (spec 0001 §3d): platform 3, encoding 1, language
/// 0x409, name ID 6, `text` in UTF-16BE.
pub(super) fn table(text: &str) -> Vec<u8> {
    let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let len = u16::try_from(units.len()).unwrap_or(0);
    let mut out = Vec::with_capacity(18 + units.len());
    for v in [0u16, 1, 18, 3, 1, 0x409, 6, len, 0] {
        out.extend(v.to_be_bytes());
    }
    out.extend(units);
    out
}

/// What of a name ID 6 is kept in a rebuilt font: its letters A-Z a-z, digits and `-`, at most 63,
/// `MdiFont` if none is left.
pub(super) fn kept(postscript: Option<&str>) -> String {
    let kept: String = postscript
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(63)
        .collect();
    if kept.is_empty() {
        "MdiFont".to_owned()
    } else {
        kept
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    #[test]
    fn the_kept_name_is_63_letters_digits_and_hyphens_or_mdifont() {
        assert_eq!(kept(Some(&"Ab-9 _.é".repeat(30))).len(), 63);
        assert_eq!(kept(Some("Ab-9 _.é")), "Ab-9");
        assert_eq!(kept(Some("中文字体")), "MdiFont");
        assert_eq!(kept(None), "MdiFont");
    }

    #[test]
    fn a_record_outside_the_table_is_left_out_and_the_others_read() {
        let mut t = table("Made");
        // A second record whose string runs past the end.
        t[3] = 2;
        t.splice(18..18, [0, 3, 0, 1, 4, 9, 0, 6, 0, 100, 0, 0]);
        t[4..6].copy_from_slice(&30u16.to_be_bytes());
        let r = records(&t);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].text().unwrap(), "Made");
        assert_eq!(postscript(&r).as_deref(), Some("Made"));
    }
}

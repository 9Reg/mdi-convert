//! A write-only JSON writer for the report (spec 0001 §5), and the count of what it writes.
//!
//! The report's size is charged by the escaped bytes of each entry before the entry is added
//! (spec 0001 §8), so [`escaped_len`] gives the length without writing, and it is the same table
//! [`write_str`] uses. The rules: `"` and `\` get a backslash; each U+0000 to U+001F is `\u00xx`
//! (lower-case hex, six bytes; no `\n` short forms); everything else is its UTF-8 bytes.

/// The bytes `c` takes inside a JSON string.
fn char_len(c: char) -> u64 {
    match c {
        '"' | '\\' => 2,
        '\u{0}'..='\u{1f}' => 6,
        _ => c.len_utf8() as u64,
    }
}

/// How many bytes [`write_str`] writes for `s`, the two quotes not counted.
#[must_use]
pub fn escaped_len(s: &str) -> u64 {
    s.chars().map(char_len).sum()
}

/// Appends `s` as a JSON string, quotes included.
pub fn write_str(out: &mut Vec<u8>, s: &str) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    out.push(b'"');
    let mut buf = [0u8; 4];
    for c in s.chars() {
        match c {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\u{0}'..='\u{1f}' => {
                let n = usize::try_from(u32::from(c)).unwrap_or(0);
                out.extend_from_slice(b"\\u00");
                for nibble in [n >> 4, n & 15] {
                    out.push(DIGITS.get(nibble).copied().unwrap_or(b'0'));
                }
            }
            _ => out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes()),
        }
    }
    out.push(b'"');
}

/// UTF-16 as a string, each lone surrogate becoming U+FFFD.
#[must_use]
pub fn utf16_lossy(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Appends `"key":`.
pub fn key(out: &mut Vec<u8>, name: &str) {
    write_str(out, name);
    out.push(b':');
}

/// Appends `null`.
pub fn null(out: &mut Vec<u8>) {
    out.extend_from_slice(b"null");
}

/// Appends `true` or `false`.
pub fn boolean(out: &mut Vec<u8>, v: bool) {
    out.extend_from_slice(if v { b"true" } else { b"false" });
}

/// Appends an unsigned integer.
pub fn u64_value(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(v.to_string().as_bytes());
}

/// Appends a signed integer.
pub fn i64_value(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(v.to_string().as_bytes());
}

/// Appends a number by `f64`'s `Display` (the shortest text that reads back as the same value);
/// JSON has no NaN or infinity, so those are `null`.
pub fn f64_value(out: &mut Vec<u8>, v: f64) {
    if v.is_finite() {
        out.extend_from_slice(v.to_string().as_bytes());
    } else {
        null(out);
    }
}

/// Appends an array of four integers, such as a rectangle: `[a,b,c,d]`.
pub fn array4_i64(out: &mut Vec<u8>, v: [i64; 4]) {
    out.push(b'[');
    for (i, n) in v.into_iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        i64_value(out, n);
    }
    out.push(b']');
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;

    fn written(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        write_str(&mut out, s);
        out
    }

    /// A test unescaper: the inverse of `write_str` for what it writes.
    fn unescape(bytes: &[u8]) -> String {
        let text = std::str::from_utf8(bytes).unwrap();
        let inner = text.strip_prefix('"').unwrap().strip_suffix('"').unwrap();
        let mut out = String::new();
        let mut it = inner.chars();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next().unwrap() {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'u' => {
                    let hex: String = it.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                }
                other => panic!("unexpected escape {other}"),
            }
        }
        out
    }

    #[test]
    fn controls_are_six_bytes_lower_case() {
        for n in 0u32..0x20 {
            let c = char::from_u32(n).unwrap();
            let s = c.to_string();
            assert_eq!(escaped_len(&s), 6);
            assert_eq!(written(&s), format!("\"\\u{n:04x}\"").into_bytes());
        }
        assert_eq!(written("\u{1f}"), b"\"\\u001f\"");
    }

    #[test]
    fn quote_and_backslash_are_two() {
        assert_eq!(escaped_len("\""), 2);
        assert_eq!(escaped_len("\\"), 2);
        assert_eq!(written("\"\\"), b"\"\\\"\\\\\"");
    }

    #[test]
    fn every_scalar_counts_what_it_writes_and_decodes_back() {
        for n in (0..=0x10FFFFu32).filter(|n| !(0xD800..=0xDFFF).contains(n)) {
            let s = char::from_u32(n).unwrap().to_string();
            let w = written(&s);
            assert_eq!(escaped_len(&s), (w.len() - 2) as u64, "U+{n:04X}");
            assert_eq!(unescape(&w), s, "U+{n:04X}");
        }
    }

    #[test]
    fn del_and_line_separators_stay_raw() {
        for c in ['\u{7f}', '\u{2028}', '\u{2029}'] {
            let s = c.to_string();
            assert_eq!(escaped_len(&s), c.len_utf8() as u64);
            assert_eq!(written(&s)[1..=c.len_utf8()], *s.as_bytes());
        }
    }

    #[test]
    fn lone_surrogates_become_replacement() {
        assert_eq!(utf16_lossy(&[0xD800]), "\u{FFFD}");
        assert_eq!(utf16_lossy(&[0xDC00]), "\u{FFFD}");
        assert_eq!(utf16_lossy(&[0xDC00, 0xD800]), "\u{FFFD}\u{FFFD}");
        assert_eq!(utf16_lossy(&[0xD83D, 0xDE00, 0x41]), "\u{1F600}A");
        assert_eq!(utf16_lossy(&[0xD800, 0x41]), "\u{FFFD}A");
    }

    #[test]
    fn value_helpers() {
        let mut out = Vec::new();
        key(&mut out, "k");
        null(&mut out);
        out.push(b' ');
        boolean(&mut out, true);
        boolean(&mut out, false);
        out.push(b' ');
        u64_value(&mut out, u64::MAX);
        out.push(b' ');
        i64_value(&mut out, i64::MIN);
        out.push(b' ');
        f64_value(&mut out, 300.0);
        out.push(b' ');
        f64_value(&mut out, 72.5);
        out.push(b' ');
        f64_value(&mut out, f64::NAN);
        out.push(b' ');
        array4_i64(&mut out, [0, -1, 20, 30]);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\"k\":null truefalse 18446744073709551615 -9223372036854775808 300 72.5 null [0,-1,20,30]"
        );
    }
}

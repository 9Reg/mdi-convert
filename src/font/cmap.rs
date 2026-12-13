//! The `cmap` of a face (spec 0001 §3a, "Which cmap is read"; S78): the subtables of the order, each
//! read once, their segments or groups ascending without overlap, and lookups by binary search.

use std::sync::OnceLock;

use super::NotFound;
use super::macroman;
use super::sfnt::{be16, be32, bytes};

/// A `cmap` over this makes the face not found (spec 0001 §8, check 1's row).
const MAX_CMAP: usize = 4 << 20;
/// A subtable of more segments or groups is not there.
const MAX_RANGES: usize = 65_536;
/// The end of the glyph ids.
const GLYPH_IDS: usize = 65_536;
/// Every code a glyph-to-code `skip` may pass over is below this: the controls end at U+009F.
const SKIP_END: u32 = 0xA0;

/// A control character, U+0000 to U+001F or U+007F to U+009F: never the code of a glyph for
/// Unicode text (spec 0001 §3a, "Which cmap is read", Claude's call).
fn is_control(c: u32) -> bool {
    c <= 0x1F || (0x7F..=0x9F).contains(&c)
}

/// How a code is looked up (spec 0001 §3a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// A code of an embedded font (MDI-FORMAT §4): (3,0) format 4 at the code as it is; without that
    /// subtable, [`Lookup::Symbol`].
    Embedded,
    /// Unicode text: the first there of (3,10) format 12; (0,4) or (0,6) format 12; (3,1) format 4;
    /// (0,3), (0,2), (0,1), (0,0) format 4; (1,0) format 0 or 6 through Mac Roman backwards.
    Unicode,
    /// A symbol code (charset 2, or a font whose only Windows subtable is (3,0)): (3,0) format 4 at
    /// F000 + the low byte, then at the low byte; else (1,0) at the low byte; else, of the Unicode
    /// subtables, F000 + the low byte. A unit outside 0 to FF and F000 to F0FF is missing.
    Symbol,
}

/// One range of codes: a format 4 segment, a format 12 group, or the codes of format 0 or 6.
#[derive(Clone, Copy, Debug)]
struct Range {
    start: u32,
    end: u32,
    /// Format 4: idDelta; format 12: the start glyph id.
    delta: u32,
    /// Format 4 with an idRangeOffset, format 0 and 6: where the glyph of `start` is in `data`.
    array: Option<usize>,
}

/// A subtable read: its ranges ascending, and its bytes where glyph ids are read from.
#[derive(Debug)]
struct Subtable {
    format: u16,
    ranges: Vec<Range>,
    data: Vec<u8>,
}

impl Subtable {
    /// The glyph of `code`, 0 when none.
    fn glyph(&self, code: u32) -> u32 {
        let i = self.ranges.partition_point(|r| r.end < code);
        let Some(r) = self.ranges.get(i).filter(|r| r.start <= code) else {
            return 0;
        };
        let k = code - r.start;
        match (self.format, r.array) {
            (12, _) => r.delta.checked_add(k).unwrap_or(0),
            (4, None) => (code.wrapping_add(r.delta)) & 0xFFFF,
            (4, Some(at)) => {
                let g = at
                    .checked_add(2 * k as usize)
                    .and_then(|a| be16(&self.data, a))
                    .map_or(0, u32::from);
                if g == 0 {
                    0
                } else {
                    g.wrapping_add(r.delta) & 0xFFFF
                }
            }
            (0, Some(at)) => self.data.get(at + k as usize).map_or(0, |&g| u32::from(g)),
            (_, Some(at)) => at
                .checked_add(2 * k as usize)
                .and_then(|a| be16(&self.data, a))
                .map_or(0, u32::from),
            _ => 0,
        }
    }

    /// The lowest code of each glyph from 1 to below `glyphs`, `u32::MAX` for none (glyph 0, the
    /// missing glyph, has none), a code that `skip` names passed over (in format 12 `skip` is put
    /// only to codes below [`SKIP_END`]). Each code is visited once,
    /// but those of a format 12 group: there each glyph is filled once, the lowest code first.
    fn backwards(&self, glyphs: usize, skip: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut out = vec![u32::MAX; glyphs];
        if self.format == 12 {
            // The next glyph not yet filled, from each: a path-halving union-find.
            let mut next: Vec<u32> = (0..=glyphs as u32).collect();
            let find = |next: &mut Vec<u32>, mut g: usize| -> usize {
                while let Some(&p) = next.get(g) {
                    if p as usize == g {
                        break;
                    }
                    let grand = next.get(p as usize).copied().unwrap_or(p);
                    if let Some(slot) = next.get_mut(g) {
                        *slot = grand;
                    }
                    g = p as usize;
                }
                g
            };
            let glyphs64 = glyphs as u64;
            for r in &self.ranges {
                // The codes below `SKIP_END` one by one (at most 160 over all the groups, which do
                // not overlap), so that `skip` is put to each; the rest of the group at once.
                let low_end = r.end.min(SKIP_END - 1);
                if r.start < SKIP_END {
                    for code in r.start..=low_end {
                        let g = u64::from(r.delta) + u64::from(code - r.start);
                        if g == 0 || g >= glyphs64 || skip(code) {
                            continue;
                        }
                        let g = g as usize;
                        if let Some(slot) = out.get_mut(g).filter(|s| **s == u32::MAX) {
                            *slot = code;
                            if let Some(n) = next.get_mut(g) {
                                *n = g as u32 + 1;
                            }
                        }
                    }
                    if r.end < SKIP_END {
                        continue;
                    }
                }
                let from = r.start.max(SKIP_END);
                // The glyphs of codes `from` to `end` are first to last − 1, both checked by u64.
                let first = u64::from(r.delta) + u64::from(from - r.start);
                let last = (u64::from(r.delta) + u64::from(r.end - r.start) + 1).min(glyphs64);
                if first >= last {
                    continue;
                }
                let first = first as usize;
                let mut g = find(&mut next, first.max(1));
                while (g as u64) < last {
                    if let Some(slot) = out.get_mut(g) {
                        *slot = from + (g - first) as u32;
                    }
                    if let Some(slot) = next.get_mut(g) {
                        *slot = g as u32 + 1;
                    }
                    g = find(&mut next, g + 1);
                }
            }
        } else {
            for r in &self.ranges {
                for code in r.start..=r.end {
                    let g = self.glyph(code) as usize;
                    if g == 0 || skip(code) {
                        continue;
                    }
                    if let Some(slot) = out.get_mut(g).filter(|s| **s == u32::MAX) {
                        *slot = code;
                    }
                }
            }
        }
        out
    }
}

/// The kinds of subtable of the order, each read once a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Symbol,
    Ucs4,
    Unicode32,
    Bmp,
    UnicodeBmp,
    Mac,
}

/// The subtables of the order that a face has, read; and its glyph-to-code maps, made at first use.
#[derive(Debug, Default)]
pub(super) struct Cmap {
    /// (3,0) format 4.
    symbol: Option<Subtable>,
    /// The first there of the Unicode order, and whether it is (1,0).
    unicode: Option<(Subtable, bool)>,
    /// (1,0) format 0 or 6.
    mac: Option<Subtable>,
    /// Whether the face's only Windows subtable is (3,0).
    windows_symbol_only: bool,
    glyphs: usize,
    back_symbol: OnceLock<Vec<u32>>,
    back_unicode: OnceLock<Vec<u32>>,
}

/// Which records serve each kind, in the order of the table: the first of a kind is read, and if it
/// is not well formed that kind is not there.
fn kind_of(platform: u16, encoding: u16, format: u16) -> Option<Kind> {
    match (platform, encoding, format) {
        (3, 0, 4) => Some(Kind::Symbol),
        (3, 10, 12) => Some(Kind::Ucs4),
        (0, 4 | 6, 12) => Some(Kind::Unicode32),
        (3, 1, 4) => Some(Kind::Bmp),
        (0, 0..=3, 4) => Some(Kind::UnicodeBmp),
        (1, 0, 0 | 6) => Some(Kind::Mac),
        _ => None,
    }
}

impl Cmap {
    /// Reads the subtables of the order from a face's `cmap` (none: a face without one).
    ///
    /// # Errors
    ///
    /// [`NotFound::TooLarge`] for a `cmap` over 4 MiB.
    pub(super) fn read(cmap: Option<&[u8]>, glyphs: u16) -> Result<Cmap, NotFound> {
        let mut out = Cmap {
            glyphs: usize::from(glyphs),
            ..Cmap::default()
        };
        let Some(cmap) = cmap else {
            return Ok(out);
        };
        if cmap.len() > MAX_CMAP {
            return Err(NotFound::TooLarge);
        }
        let count = be16(cmap, 2).unwrap_or(0);
        // (platform, encoding) of the (0,*) format 4 kind, which ranks its four by encoding.
        let mut seen: Vec<(Kind, u16)> = Vec::new();
        let mut bmp_old: Vec<(u16, Option<Subtable>)> = Vec::new();
        let mut ucs4: Option<Subtable> = None;
        let mut unicode32: Option<Subtable> = None;
        let mut bmp: Option<Subtable> = None;
        let mut windows = 0usize;
        for i in 0..usize::from(count) {
            let at = 4 + 8 * i;
            let (Some(platform), Some(encoding), Some(offset)) =
                (be16(cmap, at), be16(cmap, at + 2), be32(cmap, at + 4))
            else {
                break;
            };
            if platform == 3 && encoding != 0 {
                windows += 1;
            }
            let Ok(offset) = usize::try_from(offset) else {
                continue;
            };
            let Some(format) = be16(cmap, offset) else {
                continue;
            };
            let Some(kind) = kind_of(platform, encoding, format) else {
                continue;
            };
            let key = (
                kind,
                if kind == Kind::UnicodeBmp {
                    encoding
                } else {
                    0
                },
            );
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            let table = parse(cmap, offset, format);
            match kind {
                Kind::Symbol => out.symbol = table,
                Kind::Ucs4 => ucs4 = table,
                Kind::Unicode32 => unicode32 = table,
                Kind::Bmp => bmp = table,
                Kind::UnicodeBmp => bmp_old.push((encoding, table)),
                Kind::Mac => out.mac = table,
            }
        }
        out.windows_symbol_only = out.symbol.is_some() && windows == 0;
        bmp_old.sort_by_key(|(encoding, _)| std::cmp::Reverse(*encoding));
        let old = bmp_old.into_iter().find_map(|(_, t)| t);
        out.unicode = ucs4
            .or(unicode32)
            .or(bmp)
            .or(old)
            .map(|t| (t, false))
            .or_else(|| out.mac.take().map(|t| (t, true)));
        // The (1,0) subtable serves both orders; it was moved into the Unicode one only if it is the
        // last there, so give it back to the symbol order.
        if let (None, Some((t, true))) = (&out.mac, &out.unicode) {
            out.mac = Some(Subtable {
                format: t.format,
                ranges: t.ranges.clone(),
                data: t.data.clone(),
            });
        }
        Ok(out)
    }

    /// Whether the face's only Windows subtable is (3,0) (a symbol font, spec 0001 §3a).
    pub(super) fn is_symbol_font(&self) -> bool {
        self.windows_symbol_only
    }

    /// The glyph id of `code` by `lookup`, 0 when the cmap gives none. An id at or past the face's
    /// glyph count is none.
    pub(super) fn glyph(&self, code: u32, lookup: Lookup) -> u32 {
        let id = |t: &Subtable, code: u32| -> u32 {
            match t.glyph(code) {
                g if usize::try_from(g).is_ok_and(|g| g < self.glyphs) => g,
                _ => 0,
            }
        };
        match lookup {
            Lookup::Embedded => match &self.symbol {
                Some(t) => id(t, code),
                None => self.glyph(code, Lookup::Symbol),
            },
            Lookup::Unicode => match &self.unicode {
                Some((t, false)) => id(t, code),
                Some((t, true)) => char::from_u32(code)
                    .and_then(macroman::from_char)
                    .map_or(0, |b| id(t, u32::from(b))),
                None => 0,
            },
            Lookup::Symbol => {
                if !(code <= 0xFF || (0xF000..=0xF0FF).contains(&code)) {
                    return 0;
                }
                let low = code & 0xFF;
                if let Some(t) = &self.symbol {
                    match id(t, 0xF000 + low) {
                        0 => id(t, low),
                        g => g,
                    }
                } else if let Some(t) = &self.mac {
                    id(t, low)
                } else {
                    match &self.unicode {
                        Some((t, false)) => id(t, 0xF000 + low),
                        _ => 0,
                    }
                }
            }
        }
    }

    /// The lowest code of `glyph` in the subtable `lookup` reads first: for [`Lookup::Unicode`] a
    /// character (Mac Roman's for (1,0)) that is not a control, else the subtable's own code. Glyph
    /// 0, the missing glyph, and a glyph of controls alone have none.
    pub(super) fn code(&self, glyph: u16, lookup: Lookup) -> Option<u32> {
        if glyph == 0 {
            return None;
        }
        let (table, cell, mac) = match lookup {
            Lookup::Unicode => {
                let (t, mac) = self.unicode.as_ref()?;
                (t, &self.back_unicode, *mac)
            }
            Lookup::Embedded | Lookup::Symbol => match (&self.symbol, &self.mac, &self.unicode) {
                (Some(t), _, _) | (None, Some(t), _) => (t, &self.back_symbol, false),
                (None, None, Some((t, false))) => (t, &self.back_symbol, false),
                _ => return None,
            },
        };
        let glyphs = self.glyphs.min(GLYPH_IDS);
        // A Unicode subtable's controls are passed over; through (1,0), a byte without a
        // character too (format 0 or 6 only, so `skip` may name codes of any value).
        let code = *cell
            .get_or_init(|| match (lookup, mac) {
                (Lookup::Unicode, true) => table.backwards(glyphs, |c| {
                    u8::try_from(c).ok().and_then(macroman::to_char).is_none()
                }),
                (Lookup::Unicode, false) => table.backwards(glyphs, is_control),
                _ => table.backwards(glyphs, |_| false),
            })
            .get(usize::from(glyph))?;
        if code == u32::MAX {
            return None;
        }
        if mac {
            u8::try_from(code)
                .ok()
                .and_then(macroman::to_char)
                .map(u32::from)
        } else {
            Some(code)
        }
    }
}

/// The subtable at `offset` of format 0, 4, 6 or 12, if it is well formed: inside the table, its
/// ranges ascending without overlap, at most 65 536 of them.
fn parse(cmap: &[u8], offset: usize, format: u16) -> Option<Subtable> {
    let length = match format {
        12 => usize::try_from(be32(cmap, offset.checked_add(4)?)?).ok()?,
        _ => usize::from(be16(cmap, offset.checked_add(2)?)?),
    };
    let data = bytes(cmap, offset, length)?.to_vec();
    let ranges = match format {
        0 => {
            bytes(&data, 6, 256)?;
            vec![Range {
                start: 0,
                end: 255,
                delta: 0,
                array: Some(6),
            }]
        }
        6 => {
            let first = u32::from(be16(&data, 6)?);
            let count = u32::from(be16(&data, 8)?);
            bytes(&data, 10, 2 * count as usize)?;
            if count == 0 {
                Vec::new()
            } else {
                let end = first.checked_add(count - 1).filter(|&e| e <= 0xFFFF)?;
                vec![Range {
                    start: first,
                    end,
                    delta: 0,
                    array: Some(10),
                }]
            }
        }
        4 => format4(&data)?,
        12 => format12(&data)?,
        _ => return None,
    };
    if ranges.len() > MAX_RANGES
        || ranges.iter().any(|r| r.start > r.end)
        || ranges
            .windows(2)
            .any(|w| matches!(w, [a, b] if a.end >= b.start))
    {
        return None;
    }
    Some(Subtable {
        format,
        ranges,
        data,
    })
}

/// A format 4 subtable's segments (S78): endCode, a pad, startCode, idDelta, idRangeOffset, each of
/// segCountX2 / 2.
fn format4(data: &[u8]) -> Option<Vec<Range>> {
    let twice = usize::from(be16(data, 6)?);
    if twice % 2 != 0 {
        return None;
    }
    let ends = 14;
    let starts = ends + twice + 2;
    let deltas = starts + twice;
    let offsets = deltas + twice;
    bytes(data, offsets, twice)?;
    (0..twice / 2)
        .map(|i| {
            let range_offset = usize::from(be16(data, offsets + 2 * i)?);
            Some(Range {
                start: u32::from(be16(data, starts + 2 * i)?),
                end: u32::from(be16(data, ends + 2 * i)?),
                delta: u32::from(be16(data, deltas + 2 * i)?),
                array: (range_offset != 0).then(|| offsets + 2 * i + range_offset),
            })
        })
        .collect()
}

/// A format 12 subtable's groups (S78): numGroups at 12, then startCharCode, endCharCode and
/// startGlyphID of each.
fn format12(data: &[u8]) -> Option<Vec<Range>> {
    let count = usize::try_from(be32(data, 12)?).ok()?;
    if count > MAX_RANGES {
        return None;
    }
    bytes(data, 16, count.checked_mul(12)?)?;
    (0..count)
        .map(|i| {
            let at = 16 + 12 * i;
            Some(Range {
                start: be32(data, at)?,
                end: be32(data, at + 4)?,
                delta: be32(data, at + 8)?,
                array: None,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation
)] // a test
mod tests {
    use super::*;

    fn put16(out: &mut Vec<u8>, vs: &[u16]) {
        for v in vs {
            out.extend(v.to_be_bytes());
        }
    }

    /// A format 4 subtable of segments (start, end, idDelta); the last must be 0xFFFF's.
    fn f4(segments: &[(u16, u16, u16)]) -> Vec<u8> {
        let n = segments.len() as u16;
        let mut out = Vec::new();
        put16(&mut out, &[4, 0, 0, 2 * n, 0, 0, 0]);
        for s in segments {
            put16(&mut out, &[s.1]);
        }
        put16(&mut out, &[0]);
        for s in segments {
            put16(&mut out, &[s.0]);
        }
        for s in segments {
            put16(&mut out, &[s.2]);
        }
        for _ in segments {
            put16(&mut out, &[0]);
        }
        let len = out.len() as u16;
        out[2..4].copy_from_slice(&len.to_be_bytes());
        out
    }

    /// Segments that map `code` to `glyph` for each pair, one code a segment, then the end segment.
    fn f4_pairs(pairs: &[(u16, u16)]) -> Vec<u8> {
        let mut sorted = pairs.to_vec();
        sorted.sort_unstable();
        let mut segs: Vec<(u16, u16, u16)> = sorted
            .iter()
            .map(|&(code, glyph)| (code, code, glyph.wrapping_sub(code)))
            .collect();
        segs.push((0xFFFF, 0xFFFF, 1));
        f4(&segs)
    }

    fn f0(pairs: &[(u8, u8)]) -> Vec<u8> {
        let mut out = Vec::new();
        put16(&mut out, &[0, 262, 0]);
        let mut array = [0u8; 256];
        for &(code, glyph) in pairs {
            array[usize::from(code)] = glyph;
        }
        out.extend(array);
        out
    }

    fn f6(first: u16, glyphs: &[u16]) -> Vec<u8> {
        let mut out = Vec::new();
        put16(
            &mut out,
            &[
                6,
                10 + 2 * glyphs.len() as u16,
                0,
                first,
                glyphs.len() as u16,
            ],
        );
        put16(&mut out, glyphs);
        out
    }

    /// A format 12 subtable of groups (start, end, start glyph).
    fn f12(groups: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        put16(&mut out, &[12, 0]);
        out.extend((16 + 12 * groups.len() as u32).to_be_bytes());
        out.extend(0u32.to_be_bytes());
        out.extend((groups.len() as u32).to_be_bytes());
        for g in groups {
            for v in [g.0, g.1, g.2] {
                out.extend(v.to_be_bytes());
            }
        }
        out
    }

    /// A `cmap` of (platform, encoding, subtable) records.
    fn cmap(subtables: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        put16(&mut out, &[0, subtables.len() as u16]);
        let mut at = 4 + 8 * subtables.len() as u32;
        for (p, e, s) in subtables {
            put16(&mut out, &[*p, *e]);
            out.extend(at.to_be_bytes());
            at += s.len() as u32;
        }
        for (_, _, s) in subtables {
            out.extend(s);
        }
        out
    }

    fn read(subtables: &[(u16, u16, Vec<u8>)]) -> Cmap {
        Cmap::read(Some(&cmap(subtables)), 1000).unwrap()
    }

    #[test]
    fn a_30_only_font_gives_a_symbol_code_and_a_letter() {
        let c = read(&[(3, 0, f4_pairs(&[(0x61, 9), (0xF041, 3), (0xF042, 4)]))]);
        assert!(c.is_symbol_font());
        // A symbol code: F000 + the low byte first, then the byte as it is.
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 3);
        assert_eq!(c.glyph(0xF042, Lookup::Symbol), 4);
        assert_eq!(c.glyph(0x61, Lookup::Symbol), 9);
        assert_eq!(c.glyph(0x62, Lookup::Symbol), 0);
        // Not a symbol code: missing.
        assert_eq!(c.glyph(0x2022, Lookup::Symbol), 0);
        assert_eq!(c.glyph(0xF100, Lookup::Symbol), 0);
        // An embedded font's code as it is.
        assert_eq!(c.glyph(0xF041, Lookup::Embedded), 3);
        assert_eq!(c.glyph(0x61, Lookup::Embedded), 9);
        assert_eq!(c.glyph(0x41, Lookup::Embedded), 0);
        // (3,0) is not in the Unicode order.
        assert_eq!(c.glyph(0x61, Lookup::Unicode), 0);
    }

    #[test]
    fn a_10_only_font_gives_a_symbol_code_and_a_letter_through_mac_roman() {
        let c = read(&[(1, 0, f0(&[(0x41, 7), (0x8A, 6), (0xDB, 5)]))]);
        assert!(!c.is_symbol_font());
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 7);
        assert_eq!(c.glyph(0xF08A, Lookup::Symbol), 6);
        assert_eq!(c.glyph(0x2022, Lookup::Symbol), 0);
        // Embedded without (3,0) is the symbol code.
        assert_eq!(c.glyph(0x41, Lookup::Embedded), 7);
        // Unicode text: Mac Roman backwards. U+00E4 is 0x8A, U+20AC is 0xDB; U+008A has none.
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 7);
        assert_eq!(c.glyph(0xE4, Lookup::Unicode), 6);
        assert_eq!(c.glyph(0x20AC, Lookup::Unicode), 5);
        assert_eq!(c.glyph(0x8A, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x1F600, Lookup::Unicode), 0);
    }

    #[test]
    fn format_6_of_10_is_read_at_the_low_byte() {
        let c = read(&[(1, 0, f6(0x40, &[0, 11, 12]))]);
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 11);
        assert_eq!(c.glyph(0x42, Lookup::Unicode), 12);
        assert_eq!(c.glyph(0x43, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x3F, Lookup::Unicode), 0);
    }

    #[test]
    fn a_03_with_a_10_reads_unicode_from_03_and_a_symbol_code_from_10() {
        let c = read(&[
            (0, 3, f4_pairs(&[(0x41, 20), (0xF041, 21)])),
            (1, 0, f0(&[(0x41, 7)])),
        ]);
        assert!(!c.is_symbol_font());
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
        // (1,0) is before the Unicode subtables for a symbol code.
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 7);
        // Without (1,0), a symbol code is read from the Unicode subtable at F000 + the low byte.
        let c = read(&[(0, 3, f4_pairs(&[(0x41, 20), (0xF041, 21)]))]);
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 21);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
    }

    #[test]
    fn a_310_format_12_gives_a_letter_and_a_symbol_code_and_comes_first() {
        let c = read(&[
            (3, 1, f4_pairs(&[(0x41, 99)])),
            (0, 3, f4_pairs(&[(0x41, 98)])),
            (
                3,
                10,
                f12(&[
                    (0x41, 0x5A, 10),
                    (0xF041, 0xF042, 60),
                    (0x1F600, 0x1F600, 70),
                ]),
            ),
        ]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 10);
        assert_eq!(c.glyph(0x5A, Lookup::Unicode), 35);
        assert_eq!(c.glyph(0x5B, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x1F600, Lookup::Unicode), 70);
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 60);
        assert_eq!(c.glyph(0xF042, Lookup::Symbol), 61);
    }

    #[test]
    fn the_unicode_order_is_310_then_04_06_then_31_then_03_02_01_00() {
        let g = |p: u16, e: u16, glyph: u16| (p, e, f4_pairs(&[(0x41, glyph)]));
        let c = read(&[g(0, 0, 1), g(0, 1, 2), g(0, 2, 3), g(0, 3, 4)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 4);
        let c = read(&[g(0, 0, 1), g(0, 1, 2), g(0, 2, 3)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 3);
        let c = read(&[g(0, 0, 1), g(3, 1, 8), g(0, 3, 4)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 8);
        let c = read(&[g(0, 3, 4), (0, 4, f12(&[(0x41, 0x41, 30)])), g(3, 1, 8)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 30);
        let c = read(&[(0, 6, f12(&[(0x41, 0x41, 31)])), g(3, 1, 8)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 31);
        // A format other than the kind's names no subtable: (3,1) format 12 is not read.
        let c = read(&[(3, 1, f12(&[(0x41, 0x41, 31)])), g(0, 3, 4)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 4);
        // A kind is read once: the first (3,1) of two is the one.
        let c = read(&[g(3, 1, 8), g(3, 1, 9)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 8);
    }

    #[test]
    fn a_format_4_segment_with_a_glyph_array_is_read() {
        // One segment 0x41..0x43 with idRangeOffset, then the end segment.
        let mut out = Vec::new();
        put16(&mut out, &[4, 0, 0, 4, 0, 0, 0]);
        put16(&mut out, &[0x43, 0xFFFF, 0, 0x41, 0xFFFF, 0, 1]);
        // idRangeOffset[0]: from its own place to the array, past two offsets = 4 bytes.
        put16(&mut out, &[4, 0]);
        put16(&mut out, &[5, 0, 7]);
        let len = out.len() as u16;
        out[2..4].copy_from_slice(&len.to_be_bytes());
        let c = read(&[(3, 1, out)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 5);
        assert_eq!(c.glyph(0x42, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x43, Lookup::Unicode), 7);
    }

    #[test]
    fn overlapping_or_falling_segments_make_the_subtable_not_there() {
        let good = f4_pairs(&[(0x41, 20)]);
        // The next start is not past the last end.
        let overlap = f4(&[(0x40, 0x50, 0), (0x50, 0x60, 0), (0xFFFF, 0xFFFF, 1)]);
        // Segments out of order.
        let falling = f4(&[(0x60, 0x70, 0), (0x40, 0x50, 0), (0xFFFF, 0xFFFF, 1)]);
        // A segment that ends before it starts.
        let backwards = f4(&[(0x50, 0x40, 0), (0xFFFF, 0xFFFF, 1)]);
        for bad in [overlap, falling, backwards] {
            let c = read(&[(3, 1, bad.clone())]);
            assert_eq!(c.glyph(0x45, Lookup::Unicode), 0);
            assert_eq!(c.glyph(0x65, Lookup::Unicode), 0);
            // The kind is not there, so the next of the order is read.
            let c = read(&[(3, 1, bad), (0, 3, good.clone())]);
            assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
        }
        let falling12 = f12(&[(0x60, 0x70, 1), (0x40, 0x50, 1)]);
        let overlap12 = f12(&[(0x40, 0x50, 1), (0x50, 0x60, 1)]);
        let c = read(&[(3, 10, falling12), (3, 1, good.clone())]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
        let c = read(&[(3, 10, overlap12), (3, 1, good)]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
    }

    #[test]
    fn a_table_past_the_end_is_not_there() {
        let good = f4_pairs(&[(0x41, 20)]);
        // Its length runs past the cmap.
        let mut long = good.clone();
        long[2..4].copy_from_slice(&((good.len() + 2) as u16).to_be_bytes());
        let c = read(&[(3, 1, long), (0, 3, good.clone())]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
        // Its offset is past the cmap.
        let mut t = cmap(&[(3, 1, good.clone()), (0, 3, good.clone())]);
        t[4 + 4..4 + 8].copy_from_slice(&0x1000u32.to_be_bytes());
        let c = Cmap::read(Some(&t), 1000).unwrap();
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 20);
        // A record cut short, a segment count that runs past, a format 12 count past its table.
        let t = cmap(&[(3, 1, good.clone())]);
        let c = Cmap::read(Some(&t[..t.len() - 3]), 1000).unwrap();
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 0);
        let mut big = good;
        big[6..8].copy_from_slice(&0xFFFEu16.to_be_bytes());
        assert_eq!(read(&[(3, 1, big)]).glyph(0x41, Lookup::Unicode), 0);
        let mut g12 = f12(&[(0x41, 0x41, 1)]);
        g12[12..16].copy_from_slice(&2u32.to_be_bytes());
        assert_eq!(read(&[(3, 10, g12)]).glyph(0x41, Lookup::Unicode), 0);
        let mut t = cmap(&[]);
        t[2..4].copy_from_slice(&9u16.to_be_bytes());
        assert!(Cmap::read(Some(&t), 10).is_ok());
        assert!(Cmap::read(Some(&[]), 10).is_ok());
        assert!(Cmap::read(None, 10).is_ok());
    }

    #[test]
    fn a_cmap_over_4_mib_is_not_found() {
        let t = vec![0u8; (4 << 20) + 1];
        assert_eq!(Cmap::read(Some(&t), 10).unwrap_err(), NotFound::TooLarge);
        assert!(Cmap::read(Some(&t[..4 << 20]), 10).is_ok());
    }

    #[test]
    fn at_most_65536_groups_are_read() {
        let groups = |n: u32| -> Vec<(u32, u32, u32)> {
            (0..n).map(|i| (2 * i, 2 * i, i % 999 + 1)).collect()
        };
        let c = read(&[(3, 10, f12(&groups(65_536)))]);
        assert_eq!(c.glyph(0, Lookup::Unicode), 1);
        assert_eq!(c.glyph(2 * 65_535, Lookup::Unicode), 65_535 % 999 + 1);
        assert_eq!(c.glyph(1, Lookup::Unicode), 0);
        let c = read(&[(3, 10, f12(&groups(65_537)))]);
        assert_eq!(c.glyph(0, Lookup::Unicode), 0);
    }

    #[test]
    fn glyph_to_code_gives_the_lowest_code_in_format_4() {
        let c = read(&[(
            3,
            1,
            f4_pairs(&[(0x41, 4), (0x50, 4), (0x61, 5), (0x30, 6), (0x31, 6)]),
        )]);
        assert_eq!(c.code(4, Lookup::Unicode), Some(0x41));
        assert_eq!(c.code(5, Lookup::Unicode), Some(0x61));
        assert_eq!(c.code(6, Lookup::Unicode), Some(0x30));
        assert_eq!(c.code(7, Lookup::Unicode), None);
        assert_eq!(c.code(5000, Lookup::Unicode), None);
    }

    #[test]
    fn glyph_to_code_gives_the_lowest_code_in_format_12() {
        let c = read(&[(
            3,
            10,
            f12(&[
                (0x110, 0x112, 5),
                (0x120, 0x122, 4),
                (0x130, 0x130, 6),
                (0x1F600, 0x1F600, 5),
            ]),
        )]);
        assert_eq!(c.code(5, Lookup::Unicode), Some(0x110));
        assert_eq!(c.code(6, Lookup::Unicode), Some(0x111));
        // Glyph 6 is also 0x130's, but 0x111 is lower.
        assert_eq!(c.code(4, Lookup::Unicode), Some(0x120));
        assert_eq!(c.code(7, Lookup::Unicode), Some(0x112));
        assert_eq!(c.code(8, Lookup::Unicode), None);
    }

    #[test]
    fn glyph_to_code_reads_the_subtable_each_lookup_reads_first() {
        // Symbol and embedded: the (3,0) subtable's own code; Unicode: the Unicode subtable's.
        let c = read(&[
            (3, 0, f4_pairs(&[(0xF041, 3), (0xF030, 3)])),
            (3, 1, f4_pairs(&[(0x41, 3)])),
        ]);
        assert_eq!(c.code(3, Lookup::Embedded), Some(0xF030));
        assert_eq!(c.code(3, Lookup::Symbol), Some(0xF030));
        assert_eq!(c.code(3, Lookup::Unicode), Some(0x41));
        // (1,0): the Mac Roman character for Unicode text, the byte for a symbol code.
        let c = read(&[(1, 0, f0(&[(0x8A, 6), (0x41, 6)]))]);
        assert_eq!(c.code(6, Lookup::Unicode), Some(0x41));
        let c = read(&[(1, 0, f0(&[(0x8A, 6)]))]);
        assert_eq!(c.code(6, Lookup::Unicode), Some(0xE4));
        assert_eq!(c.code(6, Lookup::Symbol), Some(0x8A));
        // No subtable, no code.
        let c = read(&[]);
        assert_eq!(c.code(1, Lookup::Unicode), None);
        assert_eq!(c.code(1, Lookup::Symbol), None);
    }

    #[test]
    fn glyph_to_code_covers_up_to_65535_glyphs() {
        // Codes from U+00A0, past the controls: glyph g is U+00A0 + g.
        let t = cmap(&[(3, 10, f12(&[(0xA0, 0xA0 + 0xFFFF, 0)]))]);
        let c = Cmap::read(Some(&t), u16::MAX).unwrap();
        assert_eq!(c.code(1, Lookup::Unicode), Some(0xA1));
        assert_eq!(c.code(65_534, Lookup::Unicode), Some(0xA0 + 65_534));
        assert_eq!(c.code(65_535, Lookup::Unicode), None);
        // A group whose glyphs run far past the face's glyph count is cut at it.
        let t = cmap(&[(3, 10, f12(&[(0xA0, 0xFFFF_FFFE, 0)]))]);
        let c = Cmap::read(Some(&t), 100).unwrap();
        assert_eq!(c.code(99, Lookup::Unicode), Some(0xA0 + 99));
        assert_eq!(c.code(100, Lookup::Unicode), None);
    }

    #[test]
    fn the_missing_glyph_has_no_code() {
        // Format 4: the end segment 0xFFFF maps to glyph 0.
        let c = read(&[(3, 1, f4_pairs(&[(0x41, 4)]))]);
        assert_eq!(c.code(0, Lookup::Unicode), None);
        assert_eq!(c.code(4, Lookup::Unicode), Some(0x41));
        // Format 0: every unmapped byte is glyph 0.
        let c = read(&[(1, 0, f0(&[(0x41, 7)]))]);
        assert_eq!(c.code(0, Lookup::Symbol), None);
        assert_eq!(c.code(0, Lookup::Unicode), None);
        // Format 12: a group that starts at glyph 0.
        let c = read(&[(3, 10, f12(&[(0xA0, 0xA5, 0)]))]);
        assert_eq!(c.code(0, Lookup::Unicode), None);
        assert_eq!(c.code(1, Lookup::Unicode), Some(0xA1));
    }

    #[test]
    fn a_glyph_id_at_or_past_the_glyph_count_is_missing() {
        let c = read(&[(3, 1, f4_pairs(&[(0x41, 1500), (0x42, 999)]))]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x42, Lookup::Unicode), 999);
        let c = read(&[(3, 1, f4_pairs(&[(0x41, 1000)]))]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 0);
        let c = read(&[(3, 10, f12(&[(0x41, 0x41, 0xFFFF_FFF0)]))]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 0);
        let c = read(&[(1, 0, f6(0x41, &[1200]))]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 0);
        // A symbol code whose F000 + low byte is past the count is read at the low byte.
        let c = read(&[(3, 0, f4_pairs(&[(0x41, 7), (0xF041, 1500)]))]);
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 7);
        assert_eq!(c.glyph(0xF041, Lookup::Embedded), 0);
    }

    #[test]
    fn glyph_to_code_passes_over_controls_for_unicode_text() {
        // Tab on the space glyph: the space is its code; a glyph of a control alone has none.
        let c = read(&[(
            3,
            1,
            f4_pairs(&[(0x09, 3), (0x20, 3), (0x0D, 4), (0x85, 5)]),
        )]);
        assert_eq!(c.code(3, Lookup::Unicode), Some(0x20));
        assert_eq!(c.code(4, Lookup::Unicode), None);
        assert_eq!(c.code(5, Lookup::Unicode), None);
        // Format 12: a group that runs from the controls into U+00A0.
        let c = read(&[(
            3,
            10,
            f12(&[
                (0x00, 0x00, 9),
                (0x09, 0x09, 3),
                (0x20, 0x20, 3),
                (0x7F, 0xA1, 10),
            ]),
        )]);
        assert_eq!(c.code(3, Lookup::Unicode), Some(0x20));
        assert_eq!(c.code(9, Lookup::Unicode), None);
        assert_eq!(c.code(10, Lookup::Unicode), None);
        assert_eq!(c.code(10 + 0x20, Lookup::Unicode), None);
        assert_eq!(c.code(10 + 0x21, Lookup::Unicode), Some(0xA0));
        assert_eq!(c.code(10 + 0x22, Lookup::Unicode), Some(0xA1));
        // (1,0): a byte without a Mac Roman character is passed over for a higher one.
        let c = read(&[(1, 0, f0(&[(0x09, 6), (0x41, 6), (0x0D, 7)]))]);
        assert_eq!(c.code(6, Lookup::Unicode), Some(0x41));
        assert_eq!(c.code(7, Lookup::Unicode), None);
        // A symbol code is the subtable's own, controls or not.
        assert_eq!(c.code(6, Lookup::Symbol), Some(0x09));
    }

    #[test]
    fn a_glyph_array_adds_id_delta_modulo_65536_to_a_glyph_not_0() {
        // One segment 0x41..0x43 with idRangeOffset and idDelta `delta`, then the end segment.
        let segment = |delta: u16, glyphs: [u16; 3]| {
            let mut out = Vec::new();
            put16(&mut out, &[4, 0, 0, 4, 0, 0, 0]);
            put16(&mut out, &[0x43, 0xFFFF, 0, 0x41, 0xFFFF, delta, 1]);
            put16(&mut out, &[4, 0]);
            put16(&mut out, &glyphs);
            let len = out.len() as u16;
            out[2..4].copy_from_slice(&len.to_be_bytes());
            read(&[(3, 1, out)])
        };
        let c = segment(0xFFFE, [5, 0, 7]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 3);
        assert_eq!(c.glyph(0x42, Lookup::Unicode), 0);
        assert_eq!(c.glyph(0x43, Lookup::Unicode), 5);
        let c = segment(0xFFFB, [7, 0, 0]);
        assert_eq!(c.glyph(0x41, Lookup::Unicode), 2);
        assert_eq!(c.glyph(0x42, Lookup::Unicode), 0);
    }

    #[test]
    fn a_symbol_code_reads_f000_plus_the_low_byte_before_the_low_byte() {
        let c = read(&[(3, 0, f4_pairs(&[(0x41, 3), (0x43, 30), (0xF043, 31)]))]);
        assert_eq!(c.glyph(0x43, Lookup::Symbol), 31);
        assert_eq!(c.glyph(0xF043, Lookup::Symbol), 31);
        // A unit outside 0 to FF and F000 to F0FF is missing, though its low byte has a glyph.
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 3);
        assert_eq!(c.glyph(0x2041, Lookup::Symbol), 0);
        assert_eq!(c.glyph(0xF141, Lookup::Symbol), 0);
        let c = read(&[(1, 0, f0(&[(0x41, 7)]))]);
        assert_eq!(c.glyph(0x41, Lookup::Symbol), 7);
        assert_eq!(c.glyph(0x2041, Lookup::Symbol), 0);
    }
}

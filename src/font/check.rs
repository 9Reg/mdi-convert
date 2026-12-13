//! The rebuild and check 1 (spec 0001 §3d, "Fonts"): the font made new from the tables taken, then its
//! tables checked, and every glyph walked once, post-order, for what it unfolds to.

use super::NotFound;
use super::name;
use super::sfnt::{Directory, Origin, TAKEN, Tag, be16, be16i, be32, bytes, directory, layout};

/// A glyph unfolds to at most this many components, every repeat counted (spec 0001 §3d).
const MAX_COMPONENTS: u64 = 256;
/// A glyph unfolds to at most this many points.
const MAX_POINTS: u64 = 65_535;
/// A glyph is at most this deep (a simple glyph 0, a composite 1 + its deepest component).
const MAX_DEPTH: u8 = 8;
/// All glyphs of a font unfold to at most this many components and points.
const MAX_FONT_TOTAL: u64 = 20_000_000;

/// What check 1 knows of a rebuilt font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Metrics {
    /// numGlyphs n, at least 2.
    pub(super) glyphs: u16,
    /// unitsPerEm, 16 to 16384.
    pub(super) units_per_em: u16,
    /// Above the baseline, in font units: usWinAscent, else `hhea`'s ascender, else 0.8 em.
    pub(super) ascent: f32,
    /// Below the baseline, in font units: usWinDescent, else minus `hhea`'s descender, else 0.2 em.
    pub(super) descent: f32,
    /// Steps of the composite walk: a glyph visited, a component read. At most n + glyf / 6.
    pub(super) work: u64,
    /// The font's total: every glyph's components and points, composites unfolded, summed (held to
    /// 20 000 000).
    pub(super) total: u64,
}

/// The font rebuilt from the face's tables (spec 0001 §3d): those taken as they are, and a new `name`
/// of one record that holds the letters of the font's own name ID 6.
///
/// # Errors
///
/// [`NotFound::LastResort`] when a name ID 6 of the file reads `LastResort`; [`NotFound::TooLarge`]
/// when the tables do not fit one font.
pub(super) fn rebuild(dir: &Directory<'_>) -> Result<Vec<u8>, NotFound> {
    let records = dir.get(b"name").map(name::records).unwrap_or_default();
    if name::is_last_resort(&records) {
        return Err(NotFound::LastResort);
    }
    let new_name = name::table(&name::kept(name::postscript(&records).as_deref()));
    let mut tables: Vec<(Tag, &[u8])> = TAKEN
        .iter()
        .filter_map(|tag| dir.get(tag).map(|data| (*tag, data)))
        .collect();
    tables.push((*b"name", &new_name));
    tables.sort_by_key(|(tag, _)| *tag);
    layout(&tables).ok_or(NotFound::TooLarge)
}

/// Check 1's rows on a rebuilt font (spec 0001 §3d), the directory's having been checked on the file.
///
/// # Errors
///
/// The [`NotFound`] of the first row that fails.
pub(super) fn check(rebuilt: &[u8]) -> Result<Metrics, NotFound> {
    check_within(rebuilt, u64::MAX).0
}

/// [`check`] with at most `budget` steps of the composite walk (what is left of the file's sum,
/// spec 0001 §8): the step past it is refused [`NotFound::TooLarge`] before it is taken. With the
/// result, the steps spent, whether the font passes or not.
pub(super) fn check_within(rebuilt: &[u8], budget: u64) -> (Result<Metrics, NotFound>, u64) {
    let mut spent = 0;
    let result = rows(rebuilt, budget, &mut spent);
    (result, spent)
}

/// Check 1's rows, the walk's steps added to `spent` as they are taken.
fn rows(rebuilt: &[u8], budget: u64, spent: &mut u64) -> Result<Metrics, NotFound> {
    let dir = directory(rebuilt, 0, Origin::File)?;
    let (Some(head), Some(hhea), Some(maxp), Some(hmtx), Some(glyf), Some(loca)) = (
        dir.get(b"head"),
        dir.get(b"hhea"),
        dir.get(b"maxp"),
        dir.get(b"hmtx"),
        dir.get(b"glyf"),
        dir.get(b"loca"),
    ) else {
        return Err(NotFound::There);
    };
    if head.len() < 54 {
        return Err(NotFound::There);
    }
    let units_per_em = be16(head, 18)
        .filter(|u| (16..=16384).contains(u))
        .ok_or(NotFound::UnitsPerEm)?;
    let long = match be16(head, 50) {
        Some(0) => false,
        Some(1) => true,
        _ => return Err(NotFound::LocaFormat),
    };
    let glyphs = be16(maxp, 4)
        .filter(|&n| n >= 2)
        .ok_or(NotFound::NumGlyphs)?;
    let n = usize::from(glyphs);
    let h = be16(hhea, 34)
        .map(usize::from)
        .filter(|h| (1..=n).contains(h))
        .ok_or(NotFound::HorizontalMetrics)?;
    if hmtx.len() < 4 * h + 2 * (n - h) {
        return Err(NotFound::HorizontalMetrics);
    }
    let offsets = loca_offsets(loca, n, long, glyf.len()).ok_or(NotFound::Loca)?;
    let os2 = dir.get(b"OS/2");
    if let Some(os2) = os2 {
        be16(os2, 8)
            .filter(|t| t & 0xF != 2)
            .ok_or(NotFound::FsType)?;
    }
    let records = dir.get(b"name").map(name::records).unwrap_or_default();
    if name::is_last_resort(&records) {
        return Err(NotFound::LastResort);
    }
    let (ascent, descent) = extent(os2, hhea, units_per_em);
    let (work, total) = walk_totals(glyf, &offsets, budget, spent)?;
    Ok(Metrics {
        glyphs,
        units_per_em,
        ascent,
        descent,
        work,
        total,
    })
}

/// The ascent and descent of check 1's `OS/2` row: usWinAscent and usWinDescent of an `OS/2` of 78
/// bytes or more, else `hhea`'s ascender and minus its descender; both 0, 0.8 and 0.2 of the em.
fn extent(os2: Option<&[u8]>, hhea: &[u8], units_per_em: u16) -> (f32, f32) {
    let win = os2
        .filter(|t| t.len() >= 78)
        .and_then(|t| Some((f32::from(be16(t, 74)?), f32::from(be16(t, 76)?))));
    let (ascent, descent) = win.unwrap_or_else(|| {
        let ascender = be16i(hhea, 4).unwrap_or(0);
        let descender = be16i(hhea, 6).unwrap_or(0);
        (f32::from(ascender), -f32::from(descender))
    });
    if ascent == 0.0 && descent == 0.0 {
        let em = f32::from(units_per_em);
        (0.8 * em, 0.2 * em)
    } else {
        (ascent, descent)
    }
}

/// The n + 1 offsets of `loca` (format 0: u16 × 2; 1: u32), never falling, none past `glyf`.
fn loca_offsets(loca: &[u8], n: usize, long: bool, glyf: usize) -> Option<Vec<u32>> {
    let mut out = Vec::with_capacity(n.checked_add(1)?);
    let mut last = 0u32;
    for i in 0..=n {
        let v = if long {
            be32(loca, 4 * i)?
        } else {
            u32::from(be16(loca, 2 * i)?) * 2
        };
        if v < last || usize::try_from(v).ok()? > glyf {
            return None;
        }
        last = v;
        out.push(v);
    }
    Some(out)
}

/// What a glyph unfolds to, once summed: its components (itself not counted, every repeat counted),
/// the points they and it hold, its depth.
#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    components: u16,
    points: u16,
    depth: u8,
}

/// A glyph not yet met.
const NEW: u8 = 0;
/// A glyph whose list is being walked: met again, it is a loop.
const OPEN: u8 = 1;
/// A glyph summed.
const DONE: u8 = 2;

/// The walk over `glyf`: each glyph's list read once.
struct Walk<'a> {
    glyf: &'a [u8],
    offsets: &'a [u32],
    state: Vec<u8>,
    sums: Vec<Sum>,
    work: u64,
    /// Steps allowed; the one past it is not taken.
    budget: u64,
}

/// Check 1's composite walk over every glyph: the work done, or the rule that fails.
#[cfg(test)]
fn walk(glyf: &[u8], offsets: &[u32]) -> Result<u64, NotFound> {
    let mut spent = 0;
    walk_within(glyf, offsets, u64::MAX, &mut spent)
}

/// The walk of at most `budget` steps, each added to `spent`: the work done, or the rule that fails
/// ([`NotFound::TooLarge`] for the budget).
fn walk_within(
    glyf: &[u8],
    offsets: &[u32],
    budget: u64,
    spent: &mut u64,
) -> Result<u64, NotFound> {
    walk_totals(glyf, offsets, budget, spent).map(|(work, _)| work)
}

/// [`walk_within`], with the font's total of components and points beside the steps.
fn walk_totals(
    glyf: &[u8],
    offsets: &[u32],
    budget: u64,
    spent: &mut u64,
) -> Result<(u64, u64), NotFound> {
    let mut w = Walk::new(glyf, offsets, budget);
    let result = w.all();
    *spent = spent.saturating_add(w.work);
    result.map(|total| (w.work, total))
}

impl<'a> Walk<'a> {
    fn new(glyf: &'a [u8], offsets: &'a [u32], budget: u64) -> Walk<'a> {
        let n = offsets.len().saturating_sub(1);
        Walk {
            glyf,
            offsets,
            state: vec![NEW; n],
            sums: vec![Sum::default(); n],
            work: 0,
            budget,
        }
    }

    /// Every glyph, in order, held to the font's total; the total.
    fn all(&mut self) -> Result<u64, NotFound> {
        let mut total = 0u64;
        for g in 0..self.state.len() {
            let sum = self.visit(g, 0)?;
            total = total
                .saturating_add(u64::from(sum.components))
                .saturating_add(u64::from(sum.points));
            if total > MAX_FONT_TOTAL {
                return Err(NotFound::FontTotal);
            }
        }
        Ok(total)
    }

    /// One step of the walk, charged before it is taken: past the budget, none is.
    fn step(&mut self) -> Result<(), NotFound> {
        if self.work >= self.budget {
            return Err(NotFound::TooLarge);
        }
        self.work += 1;
        Ok(())
    }

    /// The sums of glyph `g`, met at `level` (0 at the top).
    fn visit(&mut self, g: usize, level: u8) -> Result<Sum, NotFound> {
        self.step()?;
        match self.state.get(g).copied() {
            Some(DONE) => return self.sums.get(g).copied().ok_or(NotFound::ComponentIndex),
            Some(OPEN) => return Err(NotFound::Loop),
            Some(_) => {}
            None => return Err(NotFound::ComponentIndex),
        }
        if level > MAX_DEPTH {
            return Err(NotFound::Depth);
        }
        let (Some(&from), Some(&to)) = (self.offsets.get(g), self.offsets.get(g + 1)) else {
            return Err(NotFound::ComponentIndex);
        };
        let glyph = usize::try_from(from)
            .ok()
            .zip(usize::try_from(to).ok())
            .and_then(|(a, b)| self.glyf.get(a..b))
            .ok_or(NotFound::Loca)?;
        if let Some(s) = self.state.get_mut(g) {
            *s = OPEN;
        }
        let sum = match be16i(glyph, 0) {
            Some(contours) if glyph.len() >= 10 && contours < 0 => self.composite(glyph, level)?,
            Some(contours) if glyph.len() >= 10 && contours > 0 => {
                // The last end point + 1; a glyph whose end points cannot be read has 0.
                let last = usize::try_from(contours - 1).ok().map(|c| 10 + 2 * c);
                let points = last
                    .and_then(|at| be16(glyph, at))
                    .map_or(0, |p| u64::from(p) + 1);
                Self::sum(0, points, 0)?
            }
            _ => Sum::default(),
        };
        if let (Some(s), Some(m)) = (self.state.get_mut(g), self.sums.get_mut(g)) {
            *s = DONE;
            *m = sum;
        }
        Ok(sum)
    }

    /// A composite's sums: its list read from byte 10 to the one without MORE_COMPONENTS, each
    /// component summed before it is added.
    fn composite(&mut self, glyph: &[u8], level: u8) -> Result<Sum, NotFound> {
        let n = self.state.len();
        let mut list: Vec<usize> = Vec::new();
        let mut at = 10usize;
        loop {
            self.step()?;
            let flags = be16(glyph, at).ok_or(NotFound::ComponentList)?;
            let index = usize::from(be16(glyph, at + 2).ok_or(NotFound::ComponentList)?);
            if index >= n {
                return Err(NotFound::ComponentIndex);
            }
            if list.len() as u64 >= MAX_COMPONENTS {
                return Err(NotFound::Components);
            }
            list.push(index);
            let arguments = if flags & 0x0001 != 0 { 4 } else { 2 };
            let scale = if flags & 0x0008 != 0 {
                2
            } else if flags & 0x0040 != 0 {
                4
            } else if flags & 0x0080 != 0 {
                8
            } else {
                0
            };
            at += 4 + arguments + scale;
            if bytes(glyph, 0, at).is_none() {
                return Err(NotFound::ComponentList);
            }
            if flags & 0x0020 == 0 {
                break;
            }
        }
        let (mut components, mut points, mut depth) = (0u64, 0u64, 0u8);
        for k in list {
            let s = self.visit(k, level + 1)?;
            components = components
                .saturating_add(1)
                .saturating_add(u64::from(s.components));
            points = points.saturating_add(u64::from(s.points));
            depth = depth.max(s.depth.saturating_add(1));
        }
        if depth > MAX_DEPTH {
            return Err(NotFound::Depth);
        }
        Self::sum(components, points, depth)
    }

    /// A glyph's sums, held to the caps.
    fn sum(components: u64, points: u64, depth: u8) -> Result<Sum, NotFound> {
        if components > MAX_COMPONENTS {
            return Err(NotFound::Components);
        }
        Ok(Sum {
            components: u16::try_from(components).map_err(|_| NotFound::Components)?,
            points: u16::try_from(points)
                .ok()
                .filter(|&p| u64::from(p) <= MAX_POINTS)
                .ok_or(NotFound::Points)?,
            depth,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;

    /// Glyph 0 empty; glyphs 1 to `levels` each `width` components of the next; the last a simple
    /// glyph of 4 points.
    fn tower(levels: u16, width: usize) -> (Vec<u8>, Vec<u32>) {
        let mut glyf = Vec::new();
        let mut offsets = vec![0, 0];
        for k in 1..=levels {
            glyf.extend([0xFF, 0xFF]);
            glyf.extend([0; 8]);
            for i in 0..width {
                let more: u16 = if i + 1 < width { 0x0020 } else { 0 };
                for v in [0x0002 | more, k + 1, 0] {
                    glyf.extend(v.to_be_bytes());
                }
            }
            offsets.push(glyf.len() as u32);
        }
        glyf.extend([0, 1, 0, 0, 0, 0, 1, 0xF4, 1, 0xF4, 0, 3]);
        offsets.push(glyf.len() as u32);
        (glyf, offsets)
    }

    /// The walk over every glyph to its first failure: the rule and the steps taken.
    fn steps(glyf: &[u8], offsets: &[u32]) -> (Result<(), NotFound>, u64) {
        let n = offsets.len() - 1;
        let mut w = Walk::new(glyf, offsets, u64::MAX);
        let result = (0..n).try_for_each(|g| w.visit(g, 0).map(drop));
        (result, w.work)
    }

    #[test]
    fn forty_components_a_level_over_nine_levels_stop_in_steps_of_its_bytes() {
        let (glyf, offsets) = tower(9, 40);
        let (result, work) = steps(&glyf, &offsets);
        assert!(matches!(
            result,
            Err(NotFound::Components | NotFound::Depth)
        ));
        // Each list is read once: at most a step a component and one a visit, whatever 40^9 is.
        let components = 9 * 40;
        assert!(work <= 2 * components + 11, "{work}");
    }

    #[test]
    fn a_passing_walk_costs_its_lists_not_what_they_unfold_to() {
        // 2 a level over 8 levels: 510 unfolded at the top, which the cap refuses; 6 levels pass.
        let (glyf, offsets) = tower(6, 2);
        let (result, work) = steps(&glyf, &offsets);
        assert_eq!(result, Ok(()));
        assert!(work <= 2 * 6 * 2 + 8 + 8, "{work}");
        assert_eq!(walk(&glyf, &offsets).unwrap(), work);
        assert_eq!(
            steps(&tower(8, 2).0, &tower(8, 2).1).0,
            Err(NotFound::Components)
        );
    }

    #[test]
    fn the_walk_takes_its_budget_and_not_one_step_more() {
        let (glyf, offsets) = tower(6, 2);
        let work = walk(&glyf, &offsets).unwrap();
        let mut spent = 0;
        assert_eq!(walk_within(&glyf, &offsets, work, &mut spent), Ok(work));
        assert_eq!(spent, work);
        let mut spent = 0;
        assert_eq!(
            walk_within(&glyf, &offsets, work - 1, &mut spent),
            Err(NotFound::TooLarge)
        );
        assert_eq!(spent, work - 1);
        // A walk that fails on a rule still reports the steps it took.
        let (glyf, offsets) = tower(9, 40);
        let (_, taken) = steps(&glyf, &offsets);
        let mut spent = 0;
        assert!(walk_within(&glyf, &offsets, u64::MAX, &mut spent).is_err());
        assert_eq!(spent, taken);
    }
}

//! The writer's fonts and their distinct glyphs, each charged once in the PDF (spec 0001 §8, "Cost
//! of an object"): a new font an object and its whole rebuilt file in the PDF's estimate (the
//! 1025th is refused, [`Cap::Fonts`]), each new distinct glyph of a font an object.
//!
//! A charge is a check and a commit, as the marks' are ([`Fonts::plan`] on a trial budget, then
//! [`Fonts::add`]): what a part of a page would add is planned against a clone of the budget, and
//! the table learns its fonts and glyphs only with the clone put back, so a part left out (a
//! note's text past a cap) costs nothing and a glyph it would have brought is charged when a later
//! part draws it.

use std::collections::{HashMap, HashSet};

use krilla::text::Font as KrillaFont;

use super::budget::{Budget, Cap, Object, OverCap};
use crate::font::Run;
use crate::limits;

/// The fonts given to krilla so far and their distinct glyph ids. A font is found by a map, not a
/// scan (spec 0001 §8, the charge rule): krilla's `Font` hashes cheaply (it is prehashed).
#[derive(Default)]
pub(super) struct Fonts {
    fonts: Vec<(KrillaFont, HashSet<u32>)>,
    /// Each font's index in `fonts`.
    at: HashMap<KrillaFont, usize>,
}

/// What runs add to [`Fonts`], charged to a trial budget by [`Fonts::plan`]; added by
/// [`Fonts::add`] with that budget, or dropped with it.
#[derive(Default)]
pub(super) struct FontPlan {
    /// Glyphs new to a font of the table, by its index.
    glyphs: HashMap<usize, HashSet<u32>>,
    /// Fonts new to the table, with their glyphs.
    fonts: Vec<(KrillaFont, HashSet<u32>)>,
    /// Each new font's index in `fonts`.
    at: HashMap<KrillaFont, usize>,
}

impl FontPlan {
    /// Whether the plan adds nothing.
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.fonts.is_empty() && self.glyphs.values().all(HashSet::is_empty)
    }
}

/// Where a run's font is: in the table, or new in the plan.
#[derive(Clone, Copy)]
enum At {
    Table(usize),
    Plan(usize),
}

impl Fonts {
    /// Plans the fonts and glyphs of `runs` on top of `plan`, charging `budget` (the caller's trial
    /// copy) for each font and distinct glyph neither the table nor the plan has. On `Err` the plan
    /// and the copy are to be dropped: nothing reached the table.
    pub(super) fn plan<'r>(
        &self,
        budget: &mut Budget,
        runs: impl IntoIterator<Item = &'r Run>,
        plan: &mut FontPlan,
    ) -> Result<(), OverCap> {
        for run in runs {
            self.plan_ids(
                budget,
                run.krilla_font(),
                run.font_file_bytes(),
                run.ids(),
                plan,
            )?;
        }
        Ok(())
    }

    /// As [`Fonts::plan`], for glyphs `ids` of one font, `font` whose rebuilt file is `file_bytes`
    /// long: for a part that charges its glyphs before any run of them is built (the text layer).
    pub(super) fn plan_ids(
        &self,
        budget: &mut Budget,
        font: &KrillaFont,
        file_bytes: u64,
        ids: impl IntoIterator<Item = u32>,
        plan: &mut FontPlan,
    ) -> Result<(), OverCap> {
        let at = if let Some(&i) = self.at.get(font) {
            At::Table(i)
        } else if let Some(&j) = plan.at.get(font) {
            At::Plan(j)
        } else {
            let held = self.fonts.len().saturating_add(plan.fonts.len());
            if held >= limits::MAX_FONTS {
                return Err(OverCap {
                    cap: Cap::Fonts,
                    sum: u64::try_from(held).map_or(u64::MAX, |n| n.saturating_add(1)),
                });
            }
            budget.charge_objects(Object::Font, 1)?;
            budget.charge_bytes(file_bytes)?;
            let j = plan.fonts.len();
            plan.fonts.push((font.clone(), HashSet::new()));
            plan.at.insert(font.clone(), j);
            At::Plan(j)
        };
        for id in ids {
            let new = match at {
                At::Table(i) => {
                    let seen = self.fonts.get(i).is_some_and(|(_, s)| s.contains(&id));
                    let planned = plan.glyphs.get(&i).is_some_and(|ids| ids.contains(&id));
                    !seen && !planned
                }
                At::Plan(j) => !plan.fonts.get(j).is_some_and(|(_, s)| s.contains(&id)),
            };
            if !new {
                continue;
            }
            budget.charge_objects(Object::Glyph, 1)?;
            match at {
                At::Table(i) => {
                    plan.glyphs.entry(i).or_default().insert(id);
                }
                At::Plan(j) => {
                    if let Some((_, ids)) = plan.fonts.get_mut(j) {
                        ids.insert(id);
                    }
                }
            }
        }
        Ok(())
    }

    /// Adds a plan whose trial budget the caller has put back.
    pub(super) fn add(&mut self, plan: FontPlan) {
        for (i, ids) in plan.glyphs {
            if let Some((_, seen)) = self.fonts.get_mut(i) {
                seen.extend(ids);
            }
        }
        for (font, ids) in plan.fonts {
            self.at.insert(font.clone(), self.fonts.len());
            self.fonts.push((font, ids));
        }
    }

    /// Charges `runs` whole: planned on a copy of `budget`, which is put back with the plan added,
    /// or, past a cap, neither (to all sums or none).
    pub(super) fn charge<'r>(
        &mut self,
        budget: &mut Budget,
        runs: impl IntoIterator<Item = &'r Run>,
    ) -> Result<(), OverCap> {
        let mut trial = budget.clone();
        let mut plan = FontPlan::default();
        self.plan(&mut trial, runs, &mut plan)?;
        *budget = trial;
        self.add(plan);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use crate::font::{Asked, Font, substitute_text};

    /// A bundled face: Liberation Sans (`serif` false) or Serif.
    fn face(serif: bool) -> &'static Font {
        let asked = Asked {
            name: if serif { "Times New Roman" } else { "Arial" },
            charset: 0,
            pitch_and_family: 0,
            bold: false,
            italic: false,
        };
        substitute_text(&asked).face().unwrap().font()
    }

    /// A run of `font`'s glyphs `ids`.
    fn run(font: &Font, ids: &[u16]) -> Run {
        let glyphs: Vec<(u16, char, f32)> = ids.iter().map(|&id| (id, 'a', 0.5)).collect();
        font.run((0.0, 0.0), 9.0, &glyphs).unwrap()
    }

    /// Memory a distinct glyph is charged (a glyph is no PDF object: its count adds 0).
    fn glyph() -> u64 {
        limits::GLYPH_COST[0]
    }

    #[test]
    fn a_plan_charges_only_the_trial_and_each_new_font_and_glyph_once() {
        let (sans, serif) = (face(false), face(true));
        let fonts = Fonts::default();
        let budget = Budget::new();
        let mut trial = budget.clone();
        let mut plan = FontPlan::default();
        let runs = [run(sans, &[3, 4, 3]), run(sans, &[4, 5]), run(serif, &[3])];
        fonts.plan(&mut trial, &runs, &mut plan).unwrap();
        assert_eq!(budget, Budget::new());
        // Two fonts, four distinct glyphs (sans 3, 4, 5; serif 3).
        let want = 2 * limits::FONT_COST[0] + 4 * glyph();
        assert_eq!(trial.object_bytes(), want);
        assert_eq!(trial.objects(), 2 * limits::FONT_COST[2]);
        assert_eq!(plan.fonts.len(), 2);
        // Planned again on the same plan: nothing new.
        let before = trial.clone();
        fonts.plan(&mut trial, &runs, &mut plan).unwrap();
        assert_eq!(trial, before);
    }

    #[test]
    fn once_added_a_font_and_its_glyphs_cost_nothing_and_a_new_glyph_its_own() {
        let sans = face(false);
        let mut fonts = Fonts::default();
        let mut budget = Budget::new();
        fonts.charge(&mut budget, &[run(sans, &[3, 4])]).unwrap();
        let after = budget.clone();
        let mut plan = FontPlan::default();
        let mut trial = budget.clone();
        fonts
            .plan(&mut trial, &[run(sans, &[4, 3])], &mut plan)
            .unwrap();
        assert_eq!(trial, after);
        assert!(plan.is_empty());
        fonts
            .plan(&mut trial, &[run(sans, &[5]), run(sans, &[5])], &mut plan)
            .unwrap();
        assert_eq!(trial.object_bytes(), after.object_bytes() + glyph());
        assert_eq!(trial.pdf_bytes(), after.pdf_bytes() + limits::GLYPH_COST[1]);
        fonts.add(plan);
        let mut again = trial.clone();
        fonts
            .plan(&mut again, &[run(sans, &[5])], &mut FontPlan::default())
            .unwrap();
        assert_eq!(again, trial);
    }

    #[test]
    fn a_plan_dropped_leaves_the_table_so_a_later_part_pays_for_its_glyphs() {
        let sans = face(false);
        let mut fonts = Fonts::default();
        let mut budget = Budget::new();
        // A note's text planned and then left out: its plan and trial go.
        let mut trial = budget.clone();
        let mut plan = FontPlan::default();
        fonts
            .plan(&mut trial, &[run(sans, &[7])], &mut plan)
            .unwrap();
        drop((trial, plan));
        // The later part's glyph and font are charged in full.
        fonts.charge(&mut budget, &[run(sans, &[7])]).unwrap();
        assert_eq!(budget.object_bytes(), limits::FONT_COST[0] + glyph());
    }

    #[test]
    fn past_a_cap_charge_changes_neither_the_budget_nor_the_table() {
        let sans = face(false);
        let mut fonts = Fonts::default();
        let mut budget = Budget::new();
        // The PDF's bytes are full but for less than the font's file: its object is charged on
        // the trial, its file is not, and the whole charge is undone.
        let room = sans.file_bytes() / 2;
        budget.charge_bytes(limits::MAX_PDF_BYTES - room).unwrap();
        let before = budget.clone();
        let over = fonts.charge(&mut budget, &[run(sans, &[3])]).unwrap_err();
        assert_eq!(over.cap, Cap::PdfBytes);
        assert_eq!(budget, before);
        assert!(fonts.fonts.is_empty());
        assert!(fonts.at.is_empty());
    }

    #[test]
    fn the_pdf_holds_1024_fonts_and_refuses_the_1025th() {
        // 1 025 distinct small fonts (each maps its own code): krilla tells fonts apart by a hash
        // of their whole data.
        let fonts_of: Vec<KrillaFont> = (0..=limits::MAX_FONTS)
            .map(|i| {
                let code = 0xF000 + u16::try_from(i).unwrap();
                let bytes = crate::font::face_font(&[(code, 1)]);
                KrillaFont::new(krilla::Data::from(bytes), 0).unwrap()
            })
            .collect();
        let (first, last) = fonts_of.split_at(limits::MAX_FONTS);
        let mut fonts = Fonts::default();
        let mut budget = Budget::new();
        // The first 1 023 in the table, the 1 024th planned on top: allowed.
        let mut plan = FontPlan::default();
        for font in &first[..limits::MAX_FONTS - 1] {
            fonts
                .plan_ids(&mut budget, font, 1, [1], &mut plan)
                .unwrap();
        }
        fonts.add(plan);
        assert_eq!(fonts.fonts.len(), limits::MAX_FONTS - 1);
        let mut plan = FontPlan::default();
        let font = &first[limits::MAX_FONTS - 1];
        fonts
            .plan_ids(&mut budget, font, 1, [1], &mut plan)
            .unwrap();
        // The 1 025th, with the 1 024th in the plan: refused, nothing charged for it.
        let before = budget.clone();
        let over = fonts
            .plan_ids(&mut budget, &last[0], 1, [1], &mut plan)
            .unwrap_err();
        assert_eq!(over.cap, Cap::Fonts);
        assert_eq!(over.sum, 1_025);
        assert_eq!(budget, before);
        // And with all 1 024 in the table.
        fonts.add(plan);
        assert_eq!(fonts.fonts.len(), limits::MAX_FONTS);
        let over = fonts
            .plan_ids(&mut budget, &last[0], 1, [1], &mut FontPlan::default())
            .unwrap_err();
        assert_eq!((over.cap, over.sum), (Cap::Fonts, 1_025));
        // A font already held is no new one: its glyphs are planned as ever.
        fonts
            .plan_ids(&mut budget, &first[0], 1, [2], &mut FontPlan::default())
            .unwrap();
    }

    #[test]
    fn the_maps_find_each_font_where_the_table_holds_it() {
        let (sans, serif) = (face(false), face(true));
        let mut fonts = Fonts::default();
        let mut budget = Budget::new();
        fonts.charge(&mut budget, &[run(sans, &[3])]).unwrap();
        // A plan with a glyph new to the table's font and a new font, added: both are found.
        fonts
            .charge(&mut budget, &[run(serif, &[4]), run(sans, &[5])])
            .unwrap();
        assert_eq!(fonts.fonts.len(), 2);
        for (i, (font, _)) in fonts.fonts.iter().enumerate() {
            assert_eq!(fonts.at.get(font), Some(&i));
        }
        assert!(fonts.fonts[0].1.contains(&5) && fonts.fonts[1].1.contains(&4));
        let mut again = budget.clone();
        fonts
            .plan(
                &mut again,
                &[run(sans, &[3, 5]), run(serif, &[4])],
                &mut FontPlan::default(),
            )
            .unwrap();
        assert_eq!(again, budget);
    }
}

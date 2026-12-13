//! A named font resolved (spec 0001 §3a, "Named fonts"; §3b; §3d): the document's embedded face of
//! the name, else the machine's font found by the search, else the bundled substitute of the
//! substitute table; the table's symbol line is no face, and the caller draws the symbol rows.

use super::{Faces, face_name};
use crate::font::face::fold;
use crate::font::search::{FoundIn, Query, Stats};
use crate::font::{Asked, Font, Substitute, substitute};
use crate::limits::{MAX_FACE_NAMES, MAX_FILE_FONT_WORK};

/// A font a text asks for, as its LOGFONT gives it (MDI-FORMAT §3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted<'a> {
    /// The LOGFONT face name as read (UTF-16): [`Faces`] cuts it at its first NUL and leaves one
    /// leading `@` off.
    pub name: &'a [u16],
    /// lfCharSet: 2 is a symbol font.
    pub charset: u8,
    /// lfPitchAndFamily.
    pub pitch_and_family: u8,
    /// Bold asked: weight ≥ 600.
    pub bold: bool,
    /// Italic asked: the italic byte is not 0.
    pub italic: bool,
}

/// The face a named font is drawn in: an id into one of [`Faces`]' tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawn {
    /// The document's embedded face ([`Faces::loaded`]).
    Embedded(usize),
    /// A machine's font or a bundled substitute ([`Faces::named_face`]).
    Named(usize),
}

/// Where a [`NamedFace`] comes from: the report's `fonts[].found`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedFrom {
    /// One of the system's font directories: `"system"`.
    System,
    /// A `--font-dir`: `"font-dir"`.
    FontDir,
    /// A bundled Liberation face: `"substitute"`.
    Substitute,
}

/// A font a named font is drawn in, other than the document's own.
#[derive(Clone, Debug)]
pub struct NamedFace {
    /// The face: proved (the search's), or rebuilt and through check 1 (a bundled one).
    pub font: Font,
    /// Where it comes from.
    pub from: NamedFrom,
    /// Its full name (name ID 4, at most 128 characters), the report's `fonts[].used`; `None` for
    /// a machine's font without one.
    pub used: Option<String>,
    /// Its style is not the one asked (a machine's font drawn as it is): `font-style`.
    pub style_differs: bool,
    /// A substitute of the face asked's widths (§3a): a text without Dx is exact.
    pub widths_equal: bool,
}

impl NamedFace {
    /// Whether this is the named font itself, from the system or a `--font-dir`: its advances are
    /// the font's, so a text without Dx is exact.
    #[must_use]
    pub fn installed(&self) -> bool {
        self.from != NamedFrom::Substitute
    }
}

/// A question to the search, as [`Faces::named`] keeps its answer and counts it against §8's 4096:
/// the name as the search folds it, bold, italic.
pub(super) type Question = (String, bool, bool);

/// A font asked for, as [`Faces::named`] keeps its line of the substitute table: the name (cut,
/// one `@` off), bold, italic, charset, pitch and family.
pub(super) type Key = (Vec<u16>, bool, bool, u8, u8);

impl Faces {
    /// The face `wanted` is drawn in, in §3a's order: the document's embedded face of the name
    /// ([`Faces::face`]); else the machine's font of the name and style ([`Faces::find`]); else
    /// the substitute table's line ([`substitute()`]) as a bundled face. `None` when that line is
    /// the symbol line: the caller draws the codes by the symbol rows, in
    /// [`Substitute::symbols`]. The name is cut at its first NUL and one leading `@` left off,
    /// once. Each question to the search (the name folded, bold, italic: charset, pitch and family
    /// are not read by it) is answered once a file and the answer kept; past [`MAX_FACE_NAMES`] of
    /// them a new one is not searched for: it is drawn in its substitute and the search is cut
    /// (§8, row "Font search (3b)"). The embedded face is taken past them too, as
    /// [`Faces::face`] looks up every name. A machine's face has one id, however it is asked
    /// *(Claude's call)*.
    pub fn named(&mut self, wanted: &Wanted<'_>) -> Option<Drawn> {
        let name = face_name(wanted.name);
        if let Ok(id) = self.face_cut(name) {
            return Some(Drawn::Embedded(id));
        }
        let text = String::from_utf16_lossy(name);
        if let Some(id) = self.machines(wanted, &text) {
            return Some(Drawn::Named(id));
        }
        self.substitute_of(wanted, name, &text)
    }

    /// The id of the machine's face of `wanted`, its question answered once and kept; past
    /// [`MAX_FACE_NAMES`] questions a new one is `None` and the search is cut.
    fn machines(&mut self, wanted: &Wanted<'_>, text: &str) -> Option<usize> {
        let question: Question = (fold(text), wanted.bold, wanted.italic);
        if let Some(&answer) = self.questions.get(&question) {
            return answer;
        }
        if self.questions.len() >= MAX_FACE_NAMES {
            self.cut = true;
            return None;
        }
        let answer = self.searched(wanted, text);
        self.questions.insert(question, answer);
        answer
    }

    /// The face [`Faces::named`] gave the id `id` of, as [`Drawn::Named`].
    #[must_use]
    pub fn named_face(&self, id: usize) -> Option<&NamedFace> {
        self.named.get(id)
    }

    /// The id of bundled face `substitute` ([`Faces::named_face`]), one a face and file: its
    /// check-1 work is charged to the file's at its first use, with saturation (a bundled face is
    /// the last resort and is drawn even when the sum is spent: spec 0001 §3d, §8). `None` only if
    /// the bundled face failed to load, which its tests rule out.
    pub fn substitute_face(&mut self, substitute: Substitute) -> Option<usize> {
        if let Some(&id) = self.bundled.get(&substitute) {
            return Some(id);
        }
        let bundled = substitute.face()?;
        if let Some(charged) = self.charged.get_mut(substitute.index())
            && !*charged
        {
            *charged = true;
            let work = self.budget.work;
            let sum = work.saturating_add(bundled.work());
            self.budget.work = if sum > MAX_FILE_FONT_WORK {
                work.max(MAX_FILE_FONT_WORK)
            } else {
                sum
            };
        }
        self.named.push(NamedFace {
            font: bundled.font().clone(),
            from: NamedFrom::Substitute,
            used: Some(substitute.full_name().to_owned()),
            style_differs: false,
            widths_equal: substitute.widths_equal(),
        });
        let id = self.named.len() - 1;
        self.bundled.insert(substitute, id);
        Some(id)
    }

    /// The report's `font_search` (spec 0001 §5): the search's files and whether it was cut, a
    /// name past the 4096 counting as cut. `None` when no font was looked for *(Claude's call:
    /// with no search given but names cut, the files are 0 and it is cut)*.
    #[must_use]
    pub fn font_search(&self) -> Option<Stats> {
        match self.search.as_ref().and_then(|s| s.stats()) {
            Some(stats) => Some(Stats {
                files: stats.files,
                cut: stats.cut || self.cut,
            }),
            None => self.cut.then_some(Stats {
                files: 0,
                cut: true,
            }),
        }
    }

    /// The machine's font of `wanted` searched for, its id in the named table: a face (the
    /// search's candidate, and whether its style differs from the one asked) is added once.
    fn searched(&mut self, wanted: &Wanted<'_>, text: &str) -> Option<usize> {
        let query = Query {
            name: text.to_owned(),
            bold: wanted.bold,
            italic: wanted.italic,
        };
        let found = self.find(&query)?;
        let face = (found.candidate, found.style_differs);
        if let Some(&id) = self.machine.get(&face) {
            return Some(id);
        }
        self.named.push(NamedFace {
            font: found.font,
            from: match found.found_in {
                FoundIn::System => NamedFrom::System,
                FoundIn::FontDir => NamedFrom::FontDir,
            },
            used: found.full_name,
            style_differs: found.style_differs,
            widths_equal: false,
        });
        let id = self.named.len() - 1;
        self.machine.insert(face, id);
        Some(id)
    }

    /// The substitute table's line for `wanted` (`name` cut, `text` its string) as a bundled face;
    /// `None` for the symbol line. The line of [`MAX_FACE_NAMES`] fonts asked is kept, the rest's
    /// chosen anew each time.
    fn substitute_of(&mut self, wanted: &Wanted<'_>, name: &[u16], text: &str) -> Option<Drawn> {
        let key: Key = (
            name.to_vec(),
            wanted.bold,
            wanted.italic,
            wanted.charset,
            wanted.pitch_and_family,
        );
        let line = if let Some(&line) = self.substitutes.get(&key) {
            line
        } else {
            let asked = Asked {
                name: text,
                charset: wanted.charset,
                pitch_and_family: wanted.pitch_and_family,
                bold: wanted.bold,
                italic: wanted.italic,
            };
            let line = substitute(&asked);
            if self.substitutes.len() < MAX_FACE_NAMES {
                self.substitutes.insert(key, line);
            }
            line
        };
        self.substitute_face(line?).map(Drawn::Named)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use crate::font::face_font;

    fn name(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn wanted(name: &[u16], charset: u8, bold: bool) -> Wanted<'_> {
        Wanted {
            name,
            charset,
            pitch_and_family: 0,
            bold,
            italic: false,
        }
    }

    #[test]
    fn the_embedded_face_comes_first() {
        let mut faces = Faces::of_fonts(vec![(name("Arial"), face_font(&[(0xF041, 1)]))]);
        let arial = name("@Arial\0x");
        assert_eq!(
            faces.named(&wanted(&arial, 0, false)),
            Some(Drawn::Embedded(0))
        );
        assert!(faces.named_face(0).is_none());
        assert_eq!(faces.font_search(), None);
    }

    #[test]
    fn without_a_search_a_text_font_is_drawn_in_its_substitute() {
        let mut faces = Faces::default();
        let arial = name("Arial");
        let id = match faces.named(&wanted(&arial, 0, true)) {
            Some(Drawn::Named(id)) => id,
            other => panic!("{other:?}"),
        };
        let face = faces.named_face(id).unwrap();
        assert_eq!(face.from, NamedFrom::Substitute);
        assert_eq!(face.used.as_deref(), Some("Liberation Sans Bold"));
        assert!(face.widths_equal && !face.installed() && !face.style_differs);
        // Asked again, the same id; another unlisted name in the same face shares it only when
        // its widths are as equal.
        assert_eq!(
            faces.named(&wanted(&arial, 0, true)),
            Some(Drawn::Named(id))
        );
        let helvetica = name("Helvetica");
        assert_eq!(
            faces.named(&wanted(&helvetica, 0, true)),
            Some(Drawn::Named(id))
        );
        let other = name("Made Up");
        let made = faces.named(&wanted(&other, 0, true));
        assert_eq!(made, Some(Drawn::Named(id + 1)));
        assert!(!faces.named_face(id + 1).unwrap().widths_equal);
        // Nothing was searched for.
        assert_eq!(faces.font_search(), None);
    }

    #[test]
    fn the_symbol_line_is_no_face() {
        let mut faces = Faces::default();
        let wingdings = name("Wingdings");
        assert_eq!(faces.named(&wanted(&wingdings, 2, false)), None);
        assert_eq!(faces.named(&wanted(&wingdings, 0, false)), None);
        let unlisted = name("Made Up");
        assert_eq!(faces.named(&wanted(&unlisted, 2, false)), None);
        // A listed text name keeps its line whatever its charset.
        let arial = name("Arial");
        assert!(matches!(
            faces.named(&wanted(&arial, 2, false)),
            Some(Drawn::Named(_))
        ));
    }

    #[test]
    fn a_bundled_face_charges_its_work_once_with_saturation() {
        let regular = Substitute::symbols(false, false);
        let w = regular.face().unwrap().work();
        let mut faces = Faces::default();
        let id = faces.substitute_face(regular).unwrap();
        assert_eq!(faces.budget().work(), w);
        assert_eq!(faces.substitute_face(regular), Some(id));
        assert_eq!(faces.budget().work(), w);
        // The same face of equal widths has its own id, and is not charged again.
        let arial = name("Arial");
        let Some(Drawn::Named(eq)) = faces.named(&wanted(&arial, 0, false)) else {
            panic!()
        };
        assert_ne!(eq, id);
        assert_eq!(faces.budget().work(), w);
        // Past the sum the face is still given, and the work stops at the sum.
        let bold = Substitute::symbols(true, false);
        faces.budget_mut().work = MAX_FILE_FONT_WORK - 1;
        assert!(faces.substitute_face(bold).is_some());
        assert_eq!(faces.budget().work(), MAX_FILE_FONT_WORK);
        // Already past it, the work is not lowered.
        let mut faces = Faces::default();
        faces.budget_mut().work = MAX_FILE_FONT_WORK + 5;
        assert!(faces.substitute_face(bold).is_some());
        assert_eq!(faces.budget().work(), MAX_FILE_FONT_WORK + 5);
    }

    #[test]
    fn past_4096_fonts_asked_a_new_one_is_its_substitute_and_cut() {
        let mut faces = Faces::default();
        // Spec 0001 §8, row "Font search (3b)": 4096 faces asked for (name, bold, italic).
        let names: Vec<Vec<u16>> = (0..MAX_FACE_NAMES / 2)
            .map(|i| name(&format!("F{i}")))
            .collect();
        for n in &names {
            for bold in [false, true] {
                assert!(faces.named(&wanted(n, 0, bold)).is_some());
            }
        }
        assert!(!faces.cut());
        assert_eq!(faces.font_search(), None);
        // Asked again in another spelling, charset, pitch and family: the same questions.
        let upper = name("f0");
        let again = Wanted {
            pitch_and_family: 0x12,
            ..wanted(&upper, 238, true)
        };
        assert!(faces.named(&again).is_some());
        assert!(!faces.cut());
        let one_more = name("one more");
        assert!(matches!(
            faces.named(&wanted(&one_more, 0, false)),
            Some(Drawn::Named(_))
        ));
        assert!(faces.cut());
        assert_eq!(
            faces.font_search(),
            Some(Stats {
                files: 0,
                cut: true
            })
        );
        // Sans and Sans Bold, each one bundled face; Serif by pitch and family.
        assert_eq!(faces.named.len(), 3);
    }

    #[test]
    fn past_4096_fonts_asked_an_embedded_face_is_still_taken() {
        // Review MAJOR 2.
        let mut faces = Faces::of_fonts(vec![(name("E"), face_font(&[(0xF041, 1)]))]);
        for i in 0..=MAX_FACE_NAMES {
            let n = name(&format!("F{i}"));
            assert!(matches!(
                faces.named(&wanted(&n, 0, false)),
                Some(Drawn::Named(_))
            ));
        }
        assert!(faces.cut());
        let e = name("E");
        assert_eq!(faces.named(&wanted(&e, 0, false)), Some(Drawn::Embedded(0)));
        assert_eq!(faces.face(&e), Ok(0));
    }

    #[test]
    fn one_leading_at_sign_is_left_off_once() {
        // Review MINOR 4: `face` and `named` give "@@Arial" one answer.
        let mut faces = Faces::of_fonts(vec![(name("Arial"), face_font(&[(0xF041, 1)]))]);
        let twice = name("@@Arial");
        assert_eq!(
            faces.face(&twice),
            Err(crate::font::Absent::Missing(crate::font::Missing::NotThere))
        );
        assert!(matches!(
            faces.named(&wanted(&twice, 0, false)),
            Some(Drawn::Named(_))
        ));
        let once = name("@Arial");
        assert_eq!(
            faces.named(&wanted(&once, 0, false)),
            Some(Drawn::Embedded(0))
        );
    }
}

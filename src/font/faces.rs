//! The document's fonts for drawing (spec 0001 §3a, §3d, §8): the embedded faces of tag 37680, each
//! loaded and proved once a face and file, the sums §8 caps over them, and the blank fonts of the
//! missing glyph. Kept for the whole file, so a face's id is the same on every page.

use std::collections::HashMap;

use super::Substitute;
use super::letter::Letters;
use super::search::{Found, Query, Search};
use super::{Blank, Embedded, Font, Missing, NotFound, Origin, Proofs, check_face_within};
use crate::limits::{
    FONT_HELD_GLYPH_BYTES, MAX_FACE_NAMES, MAX_FILE_FONT_WORK, MAX_FONTS_HELD_BYTES,
};
use crate::ole2::{Ole2, Ole2Error};

mod named;

pub use named::{Drawn, NamedFace, NamedFrom, Wanted};

/// A face loaded: its proved font and the table of its high letters.
#[derive(Debug)]
pub struct Loaded {
    /// The font, through both checks.
    pub font: Font,
    /// The table of its letters 0x80 to 0xFF (MDI-FORMAT §3.5).
    pub letters: Letters,
}

/// Why a face is not drawn in its embedded font: the font is missing from the document or broke a
/// check. The later branch draws its letters in a substitute (`embedded-font-missing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absent {
    /// The document has no such font, or its container or entry is damaged.
    Missing(Missing),
    /// The font broke a check of §3d, or a sum of §8 ([`NotFound::TooLarge`]).
    NotFound(NotFound),
}

/// Where the faces come from.
#[derive(Debug)]
enum Source {
    /// Tag 37680, read.
    Embedded(Embedded),
    /// No tag, or one that could not be read: every face is missing for this reason.
    None(Missing),
    /// The tests' fonts, by face name.
    #[cfg(test)]
    Fonts(Vec<(Vec<u16>, Vec<u8>)>),
}

/// One file's font budget (spec 0001 §8): its proofs (1024, row "Proof document of a font") and
/// check 1's steps (100 000 000). The embedded faces and the search of the machine's fonts charge
/// the same one: [`Faces`] owns it, and a [`Search`] given to [`Faces::searching`] charges it.
#[derive(Debug, Default)]
pub struct Budget {
    /// The proofs run.
    pub(crate) proofs: Proofs,
    /// Check 1's steps spent.
    pub(crate) work: u64,
}

impl Budget {
    /// Nothing spent.
    #[must_use]
    pub(crate) fn new() -> Budget {
        Budget::default()
    }

    /// The proofs run so far.
    #[must_use]
    pub fn proofs(&self) -> usize {
        self.proofs.run()
    }

    /// Check 1's steps spent so far.
    #[must_use]
    pub fn work(&self) -> u64 {
        self.work
    }

    /// Face 0 of `file` through 3d's checks within this budget (spec 0001 §3d, §8): check 1's walk
    /// is given what is left of the work and spends what it walked, passed or not; then `held`
    /// with the face rebuilt and [`FONT_HELD_GLYPH_BYTES`] a glyph must stay within `cap`; then
    /// the proof, which counts. `held` grows only by a face proved. The embedded faces and the
    /// search load through this, so their sums are the same file's.
    ///
    /// # Errors
    ///
    /// The [`NotFound`] of the first check broken; [`NotFound::TooLarge`] past `cap` or the work.
    pub(crate) fn prove_within(
        &mut self,
        file: Vec<u8>,
        origin: Origin,
        held: &mut u64,
        cap: u64,
    ) -> Result<Font, NotFound> {
        let left = MAX_FILE_FONT_WORK.saturating_sub(self.work);
        let (checked, work) = check_face_within(&file, 0, origin, left);
        drop(file);
        self.work = self.work.saturating_add(work);
        let checked = checked?;
        let bytes = u64::try_from(checked.bytes.len()).unwrap_or(u64::MAX);
        let sum = held
            .saturating_add(bytes)
            .saturating_add(FONT_HELD_GLYPH_BYTES * u64::from(checked.glyphs));
        if sum > cap {
            return Err(NotFound::TooLarge);
        }
        let font = Font::prove(checked, &mut self.proofs)?;
        *held = sum;
        Ok(font)
    }
}

/// Face names and the codes F000 to F0FF noted of each, a bit a low byte.
type Codes = HashMap<Vec<u16>, [u64; 4]>;

/// The document's fonts for drawing: one a conversion (a run converts one file).
#[derive(Debug)]
pub struct Faces {
    source: Source,
    /// The file's proofs and check 1's work, charged by both the embedded faces and the search.
    budget: Budget,
    /// The search of the machine's fonts, this file's alone (spec 0001 §3b).
    search: Option<Search>,
    /// The faces loaded, by id: the order they were first asked for.
    faces: Vec<Loaded>,
    /// Each face name asked for and the answer it gave, its id or why it is absent (spec 0001 §8: a
    /// search over a list the input made is a map, not a scan).
    ids: HashMap<Vec<u16>, Result<usize, Absent>>,
    blank: Blank,
    /// Bytes of the fonts loaded, as rebuilt, and 24 a glyph for check 1's and the maps' (spec 0001
    /// §8, line [fonts]: 256 MiB a file).
    held: u64,
    /// A question past the 4096 was not put to the search (§8, row "Font search (3b)":
    /// `font_search.cut`).
    cut: bool,
    /// The named fonts drawn from the search or a bundled substitute, by id
    /// ([`Faces::named_face`]).
    named: Vec<NamedFace>,
    /// Each question (name folded, bold, italic) [`Faces::named`] put to the search, and the id in
    /// `named` of the machine's face found; at most [`MAX_FACE_NAMES`] (§8, row "Font search (3b)").
    questions: HashMap<named::Question, Option<usize>>,
    /// The id in `named` of each machine's face found (the search's candidate, and whether its
    /// style differs from the one asked): one a face, however it was asked.
    machine: HashMap<(usize, bool), usize>,
    /// Each font asked for (name, bold, italic, charset, pitch and family) and its line of the
    /// substitute table; at most [`MAX_FACE_NAMES`], the rest chosen anew each time.
    substitutes: HashMap<named::Key, Option<Substitute>>,
    /// The id in `named` of each bundled substitute (a face and whether its widths are equal).
    bundled: HashMap<Substitute, usize>,
    /// Whether each of the 12 bundled faces has charged its check-1 work to the file.
    charged: [bool; 12],
    /// Each face of a missing or damaged embedded font and the codes F000 to F0FF its records
    /// were seen to use, a bit a low byte ([`Faces::note_codes`]); at most [`MAX_FACE_NAMES`].
    codes: Codes,
    /// Each face name and the codes F000 to F0FF the whole file's records use of it, noted by the
    /// pre-pass before the first page is drawn ([`Faces::note_file_codes`]); at most
    /// [`MAX_FACE_NAMES`]. Apart from `codes`, so the pre-pass cannot fill the draw's slots.
    file_codes: Codes,
}

impl Default for Faces {
    /// No embedded fonts: every face is missing.
    fn default() -> Faces {
        Faces::with(Source::None(Missing::NoStream))
    }
}

impl Faces {
    fn with(source: Source) -> Faces {
        Faces {
            source,
            budget: Budget::new(),
            search: None,
            faces: Vec::new(),
            ids: HashMap::new(),
            blank: Blank::new(),
            held: 0,
            cut: false,
            named: Vec::new(),
            questions: HashMap::new(),
            machine: HashMap::new(),
            substitutes: HashMap::new(),
            bundled: HashMap::new(),
            charged: [false; 12],
            codes: HashMap::new(),
            file_codes: HashMap::new(),
        }
    }

    /// Notes `codes`, a record's units of face `name` (the LOGFONT's as read: cut and `@` off here,
    /// as [`Faces::face`] does, so a caller passes the name uncut),
    /// whose embedded font is missing or damaged, and gives the face's table of letters: the mirror
    /// rule's "by font" test put to every code noted of it so far (spec 0001 §3a, "A missing or
    /// damaged embedded font") and to the codes the pre-pass noted of it in the whole file
    /// ([`Faces::note_file_codes`]), so a conversion's table is the same on every page. Past
    /// [`MAX_FACE_NAMES`] faces a new one is not kept: its table is the test over `codes` and the
    /// pre-pass's set alone.
    pub fn note_codes(&mut self, name: &[u16], codes: impl IntoIterator<Item = u32>) -> Letters {
        let mut seen = code_set(codes);
        let name = face_name(name);
        if let Some(kept) = self.codes.get_mut(name) {
            or_into(kept, seen);
            seen = *kept;
        } else if self.codes.len() < MAX_FACE_NAMES {
            self.codes.insert(name.to_vec(), seen);
        }
        // The pre-pass's codes of the whole file (spec 0001 §3a): with them the table is the same
        // on every page.
        if let Some(file) = self.file_codes.get(name) {
            or_into(&mut seen, *file);
        }
        Letters::of_codes((0..256u32).filter_map(|low| {
            let word = seen.get(usize::try_from(low / 64).ok()?)?;
            (word >> (low % 64) & 1 == 1).then_some(0xF000 + low)
        }))
    }

    /// Notes `codes`, units of face `name` in a record of the file (the LOGFONT's as read, cut at
    /// its first NUL and one `@` off here), for the whole-file pre-pass (spec 0001 §3a: the mirror
    /// rule's "by font" test is put to the codes the file's records use of the face). Only F000 to
    /// F0FF are kept, a bit a low byte; no table is computed, and whether the face is missing is
    /// not decided here ([`Faces::note_codes`] reads the set for a missing face only). A record of
    /// no such code takes no slot: ORing nothing adds nothing, so only a face with a code to note
    /// takes one of the [`MAX_FACE_NAMES`] *(Claude's call)*. Past them a new name is not kept:
    /// its table is the codes the draw notes.
    #[doc(hidden)]
    pub fn note_file_codes(&mut self, name: &[u16], codes: impl IntoIterator<Item = u32>) {
        let seen = code_set(codes);
        if seen == [0; 4] {
            return;
        }
        let name = face_name(name);
        if let Some(kept) = self.file_codes.get_mut(name) {
            or_into(kept, seen);
        } else if self.file_codes.len() < MAX_FACE_NAMES {
            self.file_codes.insert(name.to_vec(), seen);
        }
    }

    /// Whether tag 37680's directory has face `name` (the LOGFONT's as read, cut and `@` off
    /// here): a map lookup, no font read or proved, so the pre-pass can ask it without spending
    /// the file's §8 proofs.
    pub(crate) fn in_tag(&self, name: &[u16]) -> bool {
        self.has(face_name(name))
    }

    /// The draw's codes and the pre-pass's, by face name (tests comparing the two walks).
    #[cfg(test)]
    pub(crate) fn noted_codes(&self) -> (&Codes, &Codes) {
        (&self.codes, &self.file_codes)
    }

    /// These faces with `search`, the search of the machine's fonts for this file's named fonts
    /// (spec 0001 §3b). The search is moved in: it answers this file alone and charges this file's
    /// [`Budget`], so no other file's spending can shape what it finds.
    #[must_use]
    pub fn searching(mut self, search: Search) -> Faces {
        self.search = Some(search);
        self
    }

    /// The machine's font of `query` ([`Search`]), charged to this file's [`Budget`]; `None` when
    /// none is found or no search was given.
    pub fn find(&mut self, query: &Query) -> Option<Found> {
        self.search.as_mut()?.find(query, &mut self.budget)
    }

    /// The search given to [`Faces::searching`], for the report (`font_search`).
    #[must_use]
    pub fn search(&self) -> Option<&Search> {
        self.search.as_ref()
    }

    /// What the file's fonts have spent of its proofs and check 1's work.
    #[must_use]
    pub fn budget(&self) -> &Budget {
        &self.budget
    }

    /// The tests' way to spend the file's budget ahead.
    #[cfg(test)]
    pub(crate) fn budget_mut(&mut self) -> &mut Budget {
        &mut self.budget
    }

    /// The fonts of tag 37680's bytes `tag` (`None` when the file has no readable tag): read once
    /// here; a fault makes every face missing.
    #[must_use]
    pub fn open(tag: Option<&[u8]>) -> Faces {
        Faces::of_ole2(tag.map(Ole2::open).as_mut())
    }

    /// The fonts of tag 37680 already opened (`None` when the file has no readable tag), so that
    /// the file's `DICT` is read from the same open (spec 0001 §8). The streams are read as from a
    /// fresh open ([`Ole2::rewind`]); a fault of the open makes every face missing
    /// ([`Missing::Container`]).
    #[must_use]
    pub fn of_ole2(file: Option<&mut Result<Ole2<'_>, Ole2Error>>) -> Faces {
        let read = match file {
            None => Err(Missing::NoStream),
            Some(Err(e)) => Err(Missing::Container(e.kind)),
            Some(Ok(ole)) => {
                ole.rewind();
                Embedded::read(ole)
            }
        };
        Faces::with(match read {
            Ok(e) => Source::Embedded(e),
            Err(m) => Source::None(m),
        })
    }

    /// The tests' faces: each name and its font file.
    #[cfg(test)]
    pub(crate) fn of_fonts(fonts: Vec<(Vec<u16>, Vec<u8>)>) -> Faces {
        Faces::with(Source::Fonts(fonts))
    }

    /// The id of face `name` (UTF-16, up to its first NUL, a leading `@` left off: spec 0001 §3a,
    /// "Named fonts"), loaded and proved the first time it is asked for (§3d: once a face and file),
    /// or why it is not there. Asked again, the answer is the first one's. Every name is looked up
    /// in tag 37680's directory, past 4096 names too, so a face the document has is always taken
    /// *(Claude's call)*: the answers of [`MAX_FACE_NAMES`] names are kept, then only those of
    /// names the tag has (at most its entries); a later name the tag lacks is answered again each
    /// time, by a map lookup.
    ///
    /// # Errors
    ///
    /// [`Absent`]: the font is missing, broke a check, or would pass a sum of §8.
    pub fn face(&mut self, name: &[u16]) -> Result<usize, Absent> {
        self.face_cut(face_name(name))
    }

    /// [`Faces::face`] of a name already cut at its NUL and with its one `@` off.
    fn face_cut(&mut self, name: &[u16]) -> Result<usize, Absent> {
        if let Some(&answer) = self.ids.get(name) {
            return answer;
        }
        let kept = self.ids.len() < MAX_FACE_NAMES || self.has(name);
        let answer = self.load(name).map(|loaded| {
            self.faces.push(loaded);
            self.faces.len() - 1
        });
        if kept {
            self.ids.insert(name.to_vec(), answer);
        }
        answer
    }

    /// Whether the search was cut: a font past the 4096 asked of [`Faces::named`] was not searched
    /// for and drawn in its substitute (spec 0001 §8, row "Font search (3b)": the report's
    /// `font_search.cut`; what was found is used).
    #[must_use]
    pub fn cut(&self) -> bool {
        self.cut
    }

    /// Face `id` loaded, as [`Faces::face`] gave it.
    #[must_use]
    pub fn loaded(&self, id: usize) -> Option<&Loaded> {
        self.faces.get(id)
    }

    /// Why the document's fonts could not be read, when they could not: no tag
    /// ([`Missing::NoStream`]), or a fault of its container, stream or entries that makes every face
    /// missing. `None` when the tag's fonts were read.
    #[must_use]
    pub fn unread(&self) -> Option<Missing> {
        match &self.source {
            Source::None(m) => Some(*m),
            _ => None,
        }
    }

    /// Each face name asked for so far that gave no font, by why (in no set order), of the answers
    /// kept ([`Faces::face`]): names only the caller knows, so a count of reasons says nothing of
    /// the file's text.
    pub fn absent(&self) -> impl Iterator<Item = Absent> + '_ {
        self.ids.values().filter_map(|a| a.err())
    }

    /// Faces loaded so far.
    #[must_use]
    pub fn loaded_count(&self) -> usize {
        self.faces.len()
    }

    /// The blank font (0 first) and glyph of `c`, the filtered character of a missing glyph (spec
    /// 0001 §3d). `None` only past the 17th blank font.
    pub fn blank(&mut self, c: char) -> Option<(usize, u16)> {
        self.blank.place(c)
    }

    /// Blank font `n`, once a character made it.
    #[must_use]
    pub fn blank_font(&self, n: usize) -> Option<&Font> {
        self.blank.font(n)
    }

    /// Bytes of the embedded fonts loaded, as §8's [fonts] line counts them.
    #[must_use]
    pub fn held(&self) -> u64 {
        self.held
    }

    /// The font file of `name` from the source.
    fn file(&self, name: &[u16]) -> Result<Vec<u8>, Missing> {
        match &self.source {
            Source::Embedded(e) => e.find(name),
            Source::None(m) => Err(*m),
            #[cfg(test)]
            Source::Fonts(fonts) => fonts
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, f)| f.clone())
                .ok_or(Missing::NotThere),
        }
    }

    /// Whether the source has a font of face `name` (cut): a map lookup, no font read.
    fn has(&self, name: &[u16]) -> bool {
        match &self.source {
            Source::Embedded(e) => e.has(name),
            Source::None(_) => false,
            #[cfg(test)]
            Source::Fonts(fonts) => fonts.iter().any(|(n, _)| n == name),
        }
    }

    /// The sums of §8, check 1, then the proof. Once a sum is spent no new face is unwrapped,
    /// rebuilt or walked; check 1's walk is given what is left of the work, so the file's sum is
    /// never passed, and a font that fails check 1 still spends what it walked.
    fn load(&mut self, name: &[u16]) -> Result<Loaded, Absent> {
        let too_large = Absent::NotFound(NotFound::TooLarge);
        if self.budget.work >= MAX_FILE_FONT_WORK || self.held >= MAX_FONTS_HELD_BYTES {
            return Err(too_large);
        }
        let file = self.file(name).map_err(Absent::Missing)?;
        let font = self
            .budget
            .prove_within(file, Origin::Embedded, &mut self.held, MAX_FONTS_HELD_BYTES)
            .map_err(Absent::NotFound)?;
        let letters = Letters::of(&font);
        Ok(Loaded { font, letters })
    }
}

/// The codes F000 to F0FF of `codes`, a bit a low byte; any other code is passed over.
fn code_set(codes: impl IntoIterator<Item = u32>) -> [u64; 4] {
    let mut seen = [0u64; 4];
    for code in codes {
        if let Some(low) = code
            .checked_sub(0xF000)
            .filter(|&l| l <= 0xFF)
            .and_then(|l| usize::try_from(l).ok())
            && let Some(word) = seen.get_mut(low / 64)
        {
            *word |= 1 << (low % 64);
        }
    }
    seen
}

/// `set` joined into `into`.
fn or_into(into: &mut [u64; 4], set: [u64; 4]) {
    for (k, s) in into.iter_mut().zip(set) {
        *k |= s;
    }
}

/// A LOGFONT face name as §3a compares it: up to its first NUL, one leading `@` left off.
fn face_name(name: &[u16]) -> &[u16] {
    let name = name.split(|&u| u == 0).next().unwrap_or_default();
    name.strip_prefix(&[u16::from(b'@')]).unwrap_or(name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
pub(crate) mod tests {
    use super::super::blank::font_of;
    use super::super::check_face;
    use super::*;
    use crate::enc::font::{symbol_cmap, with_table};

    /// A face of 8 empty glyphs whose (3,0) cmap maps `map`.
    pub(crate) fn face_font(map: &[(u16, u16)]) -> Vec<u8> {
        font_of(1, 8, symbol_cmap(map)).unwrap()
    }

    fn name(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn a_face_is_loaded_once_and_keeps_its_id() {
        let mut faces = Faces::of_fonts(vec![
            (name("A"), face_font(&[(0xF0DF, 1)])),
            (name("B"), face_font(&[(0xF0DE, 2)])),
        ]);
        assert_eq!(faces.face(&name("B")), Ok(0));
        assert_eq!(faces.face(&name("A")), Ok(1));
        // A NUL ends the name.
        let mut b = name("B");
        b.extend([0, 0x41]);
        assert_eq!(faces.face(&b), Ok(0));
        assert_eq!(faces.budget.proofs(), 2);
        let font = &faces.loaded(1).unwrap().font;
        assert_eq!(font.glyph(0xF0DF, crate::font::Lookup::Embedded), 1);
        assert!(faces.held() > 0);
    }

    #[test]
    fn a_missing_or_broken_face_is_absent_and_tried_once() {
        let mut faces = Faces::of_fonts(vec![(name("Bad"), vec![0; 40])]);
        assert_eq!(
            faces.face(&name("None")),
            Err(Absent::Missing(Missing::NotThere))
        );
        let bad = faces.face(&name("Bad"));
        assert!(matches!(bad, Err(Absent::NotFound(_))), "{bad:?}");
        assert_eq!(faces.face(&name("Bad")), bad);
        assert_eq!(faces.ids.len(), 2);
        assert!(faces.loaded(0).is_none());
        assert_eq!(
            Faces::default().face(&name("A")),
            Err(Absent::Missing(Missing::NoStream))
        );
        assert!(matches!(
            Faces::open(Some(&[1, 2, 3])).face(&name("A")),
            Err(Absent::Missing(Missing::Container(_)))
        ));
        assert_eq!(Faces::default().unread(), Some(Missing::NoStream));
        assert!(matches!(
            Faces::open(Some(&[1, 2, 3])).unread(),
            Some(Missing::Container(_))
        ));
        assert_eq!(faces.unread(), None);
        assert_eq!(faces.loaded_count(), 0);
        let mut absent: Vec<Absent> = faces.absent().collect();
        absent.sort_by_key(|a| matches!(a, Absent::NotFound(_)));
        assert_eq!(absent.len(), 2);
        assert_eq!(absent[0], Absent::Missing(Missing::NotThere));
        assert!(matches!(absent[1], Absent::NotFound(_)));
    }

    #[test]
    fn past_the_fonts_held_the_face_is_too_large() {
        let mut faces = Faces::of_fonts(vec![(name("A"), face_font(&[(0xF0DF, 1)]))]);
        faces.held = MAX_FONTS_HELD_BYTES;
        assert_eq!(
            faces.face(&name("A")),
            Err(Absent::NotFound(NotFound::TooLarge))
        );
        let mut faces = Faces::of_fonts(vec![(name("A"), face_font(&[(0xF0DF, 1)]))]);
        faces.budget.work = MAX_FILE_FONT_WORK + 1;
        assert_eq!(
            faces.face(&name("A")),
            Err(Absent::NotFound(NotFound::TooLarge))
        );
        assert_eq!(faces.budget.proofs(), 0);
    }

    /// What check 1 spends on `font`, and whether it passes.
    fn work_of(font: &[u8]) -> (bool, u64) {
        let (checked, work) = check_face_within(font, 0, Origin::Embedded, u64::MAX);
        (checked.is_ok(), work)
    }

    #[test]
    fn a_face_failing_check_1_still_spends_the_files_work() {
        // Its last glyph has 65 536 points: refused at the walk's last step.
        let good = face_font(&[(0xF0DF, 1)]);
        let mut glyf = vec![0, 1];
        glyf.extend([0; 8]);
        glyf.extend([0xFF, 0xFF]);
        let loca: Vec<u8> = [0u16, 0, 0, 0, 0, 0, 0, 0, 6]
            .iter()
            .flat_map(|v| v.to_be_bytes())
            .collect();
        let bad = with_table(&with_table(&good, b"glyf", &glyf), b"loca", &loca);
        let (passes, w) = work_of(&bad);
        assert!(!passes && w > 0);
        assert_eq!(work_of(&good), (true, w));
        let mut faces = Faces::of_fonts(vec![
            (name("F1"), bad.clone()),
            (name("F2"), bad),
            (name("G"), good),
        ]);
        faces.budget.work = MAX_FILE_FONT_WORK - 2 * w;
        let too_large = Err(Absent::NotFound(NotFound::TooLarge));
        let points = Err(Absent::NotFound(NotFound::Points));
        assert_eq!(faces.face(&name("F1")), points);
        assert_eq!(faces.face(&name("F2")), points);
        assert_eq!(faces.budget.work, MAX_FILE_FONT_WORK);
        // The sum is spent: the good face is refused before it is rebuilt or walked.
        assert_eq!(faces.face(&name("G")), too_large);
        assert_eq!(faces.budget.work, MAX_FILE_FONT_WORK);
        assert_eq!(faces.budget.proofs(), 0);
    }

    #[test]
    fn the_work_sum_at_the_limit_loads_and_one_past_does_not() {
        let good = face_font(&[(0xF0DF, 1)]);
        let (_, w) = work_of(&good);
        let mut faces = Faces::of_fonts(vec![(name("A"), good.clone())]);
        faces.budget.work = MAX_FILE_FONT_WORK - w;
        assert_eq!(faces.face(&name("A")), Ok(0));
        assert_eq!(faces.budget.work, MAX_FILE_FONT_WORK);
        let mut faces = Faces::of_fonts(vec![(name("A"), good.clone()), (name("B"), good)]);
        faces.budget.work = MAX_FILE_FONT_WORK - w + 1;
        let too_large = Err(Absent::NotFound(NotFound::TooLarge));
        assert_eq!(faces.face(&name("A")), too_large);
        // The walk stopped at the sum, not one step past it.
        assert_eq!(faces.budget.work, MAX_FILE_FONT_WORK);
        assert_eq!(faces.face(&name("B")), too_large);
        assert_eq!(faces.budget.work, MAX_FILE_FONT_WORK);
        assert_eq!(faces.budget.proofs(), 0);
    }

    #[test]
    fn the_fonts_held_at_the_limit_load_and_one_past_do_not() {
        let good = face_font(&[(0xF0DF, 1)]);
        let checked = check_face(&good, 0, Origin::Embedded).unwrap();
        let held = checked.bytes.len() as u64 + 24 * u64::from(checked.glyphs);
        let mut faces = Faces::of_fonts(vec![(name("A"), good.clone())]);
        faces.held = MAX_FONTS_HELD_BYTES - held;
        assert_eq!(faces.face(&name("A")), Ok(0));
        assert_eq!(faces.held(), MAX_FONTS_HELD_BYTES);
        let mut faces = Faces::of_fonts(vec![(name("A"), good)]);
        faces.held = MAX_FONTS_HELD_BYTES - held + 1;
        assert_eq!(
            faces.face(&name("A")),
            Err(Absent::NotFound(NotFound::TooLarge))
        );
    }

    #[test]
    fn past_4096_names_a_face_is_still_looked_up_and_only_the_tags_are_kept() {
        // Review MAJOR 2: the cap bounds the answers kept, not the faces found.
        let mut faces = Faces::of_fonts(vec![
            (name("E"), face_font(&[(0xF0DF, 1)])),
            (name("Bad"), vec![0; 40]),
        ]);
        let missing = Err(Absent::Missing(Missing::NotThere));
        for i in 0..MAX_FACE_NAMES {
            assert_eq!(faces.face(&name(&format!("F{i}"))), missing);
        }
        assert_eq!(faces.ids.len(), MAX_FACE_NAMES);
        // A name the tag lacks has its own answer, not kept; one it has is loaded and kept.
        assert_eq!(faces.face(&name("one more")), missing);
        assert_eq!(faces.face(&name("@E")), Ok(0));
        assert!(matches!(faces.face(&name("Bad")), Err(Absent::NotFound(_))));
        assert_eq!(faces.ids.len(), MAX_FACE_NAMES + 2);
        assert_eq!(faces.face(&name("one more")), missing);
        assert_eq!(faces.ids.len(), MAX_FACE_NAMES + 2);
        // A name asked for before keeps its answer; nothing was searched, so nothing is cut.
        assert_eq!(faces.face(&name("F0")), missing);
        assert_eq!(faces.face(&name("E")), Ok(0));
        assert_eq!(faces.budget.proofs(), 1);
        assert!(!faces.cut());
        // With no tag, every name past the cap is its missing stream, as before it.
        let mut faces = Faces::default();
        for i in 0..=MAX_FACE_NAMES {
            assert_eq!(
                faces.face(&name(&format!("F{i}"))),
                Err(Absent::Missing(Missing::NoStream))
            );
        }
        assert_eq!(faces.ids.len(), MAX_FACE_NAMES);
    }

    #[test]
    fn a_leading_at_sign_is_left_off_the_face_name() {
        let mut faces = Faces::of_fonts(vec![(name("X"), face_font(&[(0xF0DF, 1)]))]);
        assert_eq!(faces.face(&name("@X")), Ok(0));
        assert_eq!(faces.face(&name("X")), Ok(0));
        assert_eq!(faces.budget.proofs(), 1);
        // One only.
        assert_eq!(
            faces.face(&name("@@X")),
            Err(Absent::Missing(Missing::NotThere))
        );
    }

    #[test]
    fn a_face_drawing_mac_marks_and_nothing_of_80_to_9f_reads_mac_roman() {
        // b 0xD0 is code F050; b 0x80 is F0A0.
        let mut faces = Faces::of_fonts(vec![
            (name("Mac"), face_font(&[(0xF050, 1), (0xF0DF, 2)])),
            (name("Win"), face_font(&[(0xF050, 1), (0xF0A0, 2)])),
        ]);
        let mac = faces.face(&name("Mac")).unwrap();
        let win = faces.face(&name("Win")).unwrap();
        assert_eq!(faces.loaded(mac).unwrap().letters, Letters::MacRoman);
        assert_eq!(faces.loaded(win).unwrap().letters, Letters::Windows1252);
    }

    #[test]
    fn blank_glyphs_are_counted_from_one_in_the_first_blank_font() {
        let mut faces = Faces::default();
        assert_eq!(faces.blank('x'), Some((0, 1)));
        assert_eq!(faces.blank('y'), Some((0, 2)));
        assert_eq!(faces.blank('x'), Some((0, 1)));
        assert!(faces.blank_font(0).is_some());
        assert!(faces.blank_font(1).is_none());
    }

    #[test]
    fn a_missing_faces_table_is_the_rule_over_the_codes_noted_of_it() {
        let mut faces = Faces::default();
        // F057 is byte 0xC9 (Mac Roman only); F0A0 is byte 0x80 (Windows-1252 only).
        assert_eq!(faces.note_codes(&name("M"), [0xF0DF]), Letters::Windows1252);
        assert_eq!(faces.note_codes(&name("M"), [0xF057]), Letters::MacRoman);
        // Kept for the face: a later record of other codes keeps Mac Roman, the `@` and NUL cut.
        let at: Vec<u16> = "@M\0x".encode_utf16().collect();
        assert_eq!(faces.note_codes(&at, [0x41, 0x10_F057]), Letters::MacRoman);
        assert_eq!(faces.note_codes(&name("M"), [0xF0A0]), Letters::Windows1252);
        // Another face is its own.
        assert_eq!(faces.note_codes(&name("N"), []), Letters::Windows1252);
        // Past the cap a new face is not kept, but its own record still counts.
        for i in 0..MAX_FACE_NAMES {
            faces.note_codes(&name(&format!("F{i}")), []);
        }
        assert_eq!(faces.note_codes(&name("late"), [0xF057]), Letters::MacRoman);
        assert_eq!(faces.note_codes(&name("late"), []), Letters::Windows1252);
    }

    #[test]
    fn the_pre_passs_codes_join_every_table_of_the_face() {
        let mut faces = Faces::default();
        // Noted of "@M\0x" as of "M": the name cut at its NUL and one `@` off; only F000 to F0FF.
        let at: Vec<u16> = "@M\0x".encode_utf16().collect();
        // A record of no F000 to F0FF code takes no slot.
        faces.note_file_codes(&at, [0x57, 0xEF57, 0xF100, 0x10_F057, u32::MAX]);
        assert!(faces.file_codes.is_empty());
        faces.note_file_codes(&at, [0xF057]);
        // The first record of the face, of codes alone Windows-1252, reads Mac Roman already.
        assert_eq!(faces.note_codes(&name("M"), [0xF0DF]), Letters::MacRoman);
        // The draw's own map holds only its codes; the file's set is read, not copied.
        assert_eq!(faces.codes[&name("M")], code_set([0xF0DF]));
        // Two `@` are another face, and another face is its own.
        let two: Vec<u16> = "@@M".encode_utf16().collect();
        assert_eq!(faces.note_codes(&two, [0xF0DF]), Letters::Windows1252);
        assert_eq!(faces.note_codes(&name("N"), []), Letters::Windows1252);
        // F0A0 noted later in the file makes it Windows-1252 everywhere.
        faces.note_file_codes(&name("M"), [0xF0A0]);
        assert_eq!(faces.note_codes(&name("M"), []), Letters::Windows1252);
    }

    #[test]
    fn the_pre_pass_keeps_at_most_the_cap_of_names_apart_from_the_draws() {
        let mut faces = Faces::default();
        // Names of no code take no slot.
        for i in 0..MAX_FACE_NAMES {
            faces.note_file_codes(&name(&format!("E{i}")), [0x41]);
        }
        assert!(faces.file_codes.is_empty());
        for i in 0..MAX_FACE_NAMES {
            faces.note_file_codes(&name(&format!("F{i}")), [0xF041]);
        }
        assert_eq!(faces.file_codes.len(), MAX_FACE_NAMES);
        // A name past the cap is not kept; a kept one still grows.
        faces.note_file_codes(&name("late"), [0xF057]);
        assert_eq!(faces.file_codes.len(), MAX_FACE_NAMES);
        assert_eq!(faces.note_codes(&name("late"), []), Letters::Windows1252);
        faces.note_file_codes(&name("F0"), [0xF057]);
        assert_eq!(faces.note_codes(&name("F0"), []), Letters::MacRoman);
        // The draw's slots are untouched by the pre-pass's names.
        assert_eq!(faces.codes.len(), 2);
    }
}

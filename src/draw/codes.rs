//! The whole-file pre-pass's walk of one vector page (spec 0001 §3a, "A missing or damaged embedded
//! font"): the codes F000 to F0FF each face's text records use, noted in [`Faces::note_file_codes`]
//! before the first page is drawn, so a missing face's letters are the mirror rule over the whole
//! file's codes on every page.
//!
//! It is the builder's font selection and nothing else: the object table bounded by the header's
//! handles, `SELECTOBJECT` of a stock or made object ([`state::stock`]), `DELETEOBJECT`'s font
//! rules, `SAVEDC` and `RESTOREDC` by the builder's own [`Saves`], the font a page starts with
//! (stock 13, drawn as Arial: [`FontSpec::stock`]). A text is noted after the same caps the
//! builder meets before it reads one (`Builder::text`): no unit passes, more than
//! [`MAX_RECORD_DX`] units, and for a record without Dx the page's [`MAX_PAGE_DX`]; glyph indices
//! are no codes. A text is noted only under a LOGFONT the draw could take as missing, as told
//! without a font ([`text::may_note_codes`]); whether it is missing is not decided here: that
//! loads fonts, which would spend the file's §8 proofs in another order. Nothing is drawn and no
//! font is loaded.

use std::collections::BTreeMap;

use super::state::{self, FontSpec, Object, Saves};
use super::text::{self, ETO_GLYPH_INDEX};
use crate::emf::{Handle, Record, Records, Why};
use crate::font::Faces;
use crate::limits::{MAX_PAGE_DX, MAX_RECORD_DX};
use crate::refusal::Refusal;

/// `SAVEDC`, as the reader gives one past the cap.
const SAVEDC: u32 = 33;

/// What the walk keeps of the device context: the selected font as the builder's [`State`]
/// holds it (`None`: a stock font) and the handle it was selected from.
///
/// [`State`]: super::state::State
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Selected {
    font: Option<FontSpec>,
    handle: Option<u32>,
}

impl Selected {
    /// Object `h` is deleted: a font selected from it gives way to the stock one, as
    /// `State::delete`.
    fn delete(&mut self, h: u32) {
        if self.handle == Some(h) {
            *self = Selected::default();
        }
    }

    /// Object `h` is deleted while this state is saved: it keeps its font but not the handle, as
    /// `State::forget`.
    fn forget(&mut self, h: u32) {
        if self.handle == Some(h) {
            self.handle = None;
        }
    }
}

/// An entry of the object table as the walk needs it: a font, or another object made at the
/// handle (which a later select of the handle does not take as a font).
#[derive(Debug, Clone, Copy)]
enum Entry {
    Font(Option<FontSpec>),
    Other,
}

/// One page's walk.
struct Walk {
    selected: Selected,
    saves: Saves<Selected>,
    objects: BTreeMap<u32, Entry>,
    handles: u32,
    /// Units of the page's text records without Dx, as the builder charges them.
    text_units: u64,
}

impl Walk {
    fn new(handles: u32) -> Walk {
        Walk {
            selected: Selected::default(),
            saves: Saves::new(),
            objects: BTreeMap::new(),
            handles,
            text_units: 0,
        }
    }

    /// An object made at `h`: 0 and handles past the header's table are passed over, as the
    /// builder's `create`.
    fn create(&mut self, h: u32, entry: Entry) {
        if h != 0 && h < self.handles {
            self.objects.insert(h, entry);
        }
    }

    /// `SELECTOBJECT`: a font is selected; a free handle and an unknown stock number are ignored.
    fn select(&mut self, h: Handle) {
        let (font, handle) = match h {
            Handle::Stock(n) => match state::stock(n) {
                Some(Object::Font(f)) => (f, None),
                _ => return,
            },
            Handle::Object(i) => match self.objects.get(&i) {
                Some(Entry::Font(f)) => (*f, Some(i)),
                _ => return,
            },
        };
        self.selected = Selected { font, handle };
    }

    /// `DELETEOBJECT`, as the builder's `delete`.
    fn delete(&mut self, h: u32) {
        self.objects.remove(&h);
        self.selected.delete(h);
        self.saves.each_mut(|s| s.forget(h));
    }

    /// A text record of `count` units, with Dx or not, its options: whether its units are noted,
    /// by the builder's caps before it reads a text; the page's units without Dx charged.
    fn text_read(&mut self, count: usize, has_dx: bool, options: u32) -> bool {
        if count == 0 {
            return false;
        }
        let count = count as u64;
        let room = count <= MAX_RECORD_DX
            && (has_dx || self.text_units.saturating_add(count) <= MAX_PAGE_DX);
        if !room {
            return false;
        }
        if !has_dx {
            self.text_units = self.text_units.saturating_add(count);
        }
        options & ETO_GLYPH_INDEX == 0
    }

    /// `units` (the record's first `count`) noted under the selected font's face, when the draw
    /// could note a text of that LOGFONT ([`text::may_note_codes`]): a symbol font, or one that
    /// neither asks for an embedded font nor is in tag 37680's directory, adds nothing.
    fn note(&self, units: impl Iterator<Item = u16>, count: usize, faces: &mut Faces) {
        let stock = FontSpec::stock();
        let spec = self.selected.font.as_ref().unwrap_or(&stock);
        if text::may_note_codes(spec, faces) {
            faces.note_file_codes(spec.face(), units.take(count).map(u32::from));
        }
    }

    fn push(&mut self, record: &Record<'_>, faces: &mut Faces) {
        match record {
            Record::SaveDc => {
                self.saves.save(&self.selected);
            }
            Record::RestoreDc(rel) => {
                self.saves.restore(*rel, &mut self.selected);
            }
            Record::Unsupported(u) if u.kind == SAVEDC && matches!(u.why, Why::Saves) => {
                self.saves.skip(&self.selected);
            }
            Record::CreatePen(h, _)
            | Record::ExtCreatePen(h, _)
            | Record::CreateBrushIndirect(h, _)
            | Record::CreateMonoBrush(h, ..) => self.create(*h, Entry::Other),
            Record::ExtCreateFontIndirectW(h, f) => {
                self.create(*h, Entry::Font(Some(FontSpec::of(f))));
            }
            Record::SelectObject(h) => self.select(*h),
            Record::DeleteObject(h) => self.delete(*h),
            Record::ExtTextOutW(t) => {
                let count = t.unit_count();
                if self.text_read(count, t.has_dx(), t.options) {
                    self.note(t.units(), count, faces);
                }
            }
            Record::SmallTextOut(t) => {
                let count = t.unit_count();
                if self.text_read(count, false, t.options) {
                    self.note(t.units(), count, faces);
                }
            }
            _ => {}
        }
    }
}

/// Walks `records`, one vector page, noting each face's codes F000 to F0FF in `faces`
/// ([`Faces::note_file_codes`]).
///
/// # Errors
///
/// What the walk refuses (`not-emf`, `too-large`): the draw meets the same refusal on the same
/// page, from the same bytes.
pub(crate) fn note_codes(records: &mut Records<'_, '_>, faces: &mut Faces) -> Result<(), Refusal> {
    let mut walk = Walk::new(u32::from(records.header().handles));
    while let Some(record) = records.next_record()? {
        walk.push(&record, faces);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::*;
    use crate::draw::{Sheet, draw_page_with};
    use crate::emf::{Reader, Turn};
    use crate::enc::Rng;
    use crate::enc::emf as enc;
    use crate::limits::MAX_SAVES;

    const STOCK_FONT: u32 = 0x8000_0000 + 13;
    const STOCK_PEN: u32 = 0x8000_0000 + 7;

    fn name(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// A LOGFONT of `face` asking for an embedded font (clip precision 128), so that with no tag
    /// 37680 the draw takes it as missing and notes its codes.
    fn font(h: u32, face: &str) -> Vec<u8> {
        let mut r = enc::font(h, face);
        r[37] = 0x80;
        r
    }

    fn select(h: u32) -> Vec<u8> {
        enc::word(37, h)
    }

    fn delete(h: u32) -> Vec<u8> {
        enc::word(40, h)
    }

    fn text(code: u16) -> Vec<u8> {
        enc::text_out(&[0x41, code], None, 0)
    }

    /// A LOGFONT of `face` that asks for no embedded font (clip precision 0): the draw takes it
    /// as missing only if tag 37680 has the face and refuses it.
    fn plain(h: u32, face: &str) -> Vec<u8> {
        enc::font(h, face)
    }

    /// A symbol LOGFONT (charset 2) of `face` asking for an embedded font: never missing by its
    /// LOGFONT.
    fn symbol(h: u32, face: &str) -> Vec<u8> {
        let mut r = font(h, face);
        r[35] = 2;
        r
    }

    /// Faces whose tag 37680 has `names`, each of bytes no proof passes: the draw takes each as
    /// missing for any LOGFONT, and the pre-pass notes a stock font's text (Arial) as its own.
    fn tag_of(names: &[&str]) -> Faces {
        Faces::of_fonts(names.iter().map(|n| (name(n), vec![0; 12])).collect())
    }

    /// What the pre-pass notes of `rs`, one page of `handles`, the tag holding a broken Arial.
    fn noted(rs: &[Vec<u8>], handles: u16) -> Faces {
        noted_with(rs, handles, tag_of(&["Arial"]))
    }

    fn noted_with(rs: &[Vec<u8>], handles: u16, mut faces: Faces) -> Faces {
        let emf = enc::Emf::of(rs).handles(handles).bytes();
        let mut reader = Reader::new();
        let mut records = reader.records(&emf).unwrap();
        note_codes(&mut records, &mut faces).unwrap();
        faces
    }

    /// The low bytes noted of `face`, in order.
    fn lows(faces: &Faces, face: &str) -> Vec<u32> {
        let Some(set) = faces.noted_codes().1.get(&name(face)) else {
            return vec![];
        };
        (0..256u32)
            .filter(|&l| set[(l / 64) as usize] >> (l % 64) & 1 == 1)
            .collect()
    }

    #[test]
    fn a_text_is_noted_under_the_selected_font_and_a_stock_one_as_arial() {
        let faces = noted(
            &[
                text(0xF001),
                font(1, "A"),
                select(1),
                text(0xF002),
                // A free handle, a handle past the table and an unknown stock number are ignored.
                select(5),
                select(40),
                select(0x8000_0000 + 9),
                text(0xF003),
                // A pen selected leaves the font.
                enc::create_pen(2, 0, 1, 0),
                select(2),
                text(0xF004),
                select(STOCK_FONT),
                text(0xF005),
            ],
            32,
        );
        assert_eq!(lows(&faces, "Arial"), [1, 5]);
        assert_eq!(lows(&faces, "A"), [2, 3, 4]);
    }

    #[test]
    fn objects_at_handle_0_or_past_the_table_are_not_made() {
        let faces = noted(
            &[
                font(0, "Zero"),
                font(8, "Past"),
                font(7, "Last"),
                select(0),
                select(8),
                text(0xF010),
                select(7),
                text(0xF011),
            ],
            8,
        );
        assert_eq!(lows(&faces, "Arial"), [0x10]);
        assert_eq!(lows(&faces, "Last"), [0x11]);
        assert!(lows(&faces, "Zero").is_empty() && lows(&faces, "Past").is_empty());
    }

    #[test]
    fn a_deleted_font_gives_way_to_the_stock_one_and_restoredc_brings_it_back() {
        let faces = noted(
            &[
                font(1, "A"),
                select(1),
                enc::bare(SAVEDC),
                delete(1),
                text(0xF020),
                enc::restore_dc(-1),
                text(0xF021),
                // The saved state forgot the handle: a new font made there and deleted leaves it.
                enc::bare(SAVEDC),
                font(1, "B"),
                select(1),
                text(0xF022),
                delete(1),
                text(0xF023),
                enc::restore_dc(-1),
                text(0xF024),
                // A pen made where a font was (the reader refuses a make over a live handle, so
                // after its delete) is no font.
                font(3, "C"),
                delete(3),
                enc::create_pen(3, 0, 1, 0),
                select(3),
                text(0xF025),
                // Restores that are not negative or reach past the saves change nothing.
                enc::restore_dc(1),
                enc::restore_dc(-1),
                text(0xF026),
            ],
            32,
        );
        assert_eq!(lows(&faces, "Arial"), [0x20, 0x23]);
        assert_eq!(lows(&faces, "A"), [0x21, 0x24, 0x25, 0x26]);
        assert_eq!(lows(&faces, "B"), [0x22]);
    }

    #[test]
    fn a_saved_font_whose_handle_is_deleted_is_not_left_by_a_later_delete_at_it() {
        let faces = noted(
            &[
                font(1, "A"),
                select(1),
                enc::bare(SAVEDC),
                delete(1),
                font(1, "B"),
                enc::restore_dc(-1),
                // A again, its handle forgotten: deleting B, now at handle 1, leaves it.
                delete(1),
                text(0xF027),
            ],
            32,
        );
        assert_eq!(lows(&faces, "A"), [0x27]);
        assert!(lows(&faces, "Arial").is_empty());
    }

    #[test]
    fn the_saves_past_the_cap_are_counted_and_the_first_skipped_state_kept() {
        let mut rs = vec![font(1, "A"), select(1)];
        rs.extend(vec![enc::bare(SAVEDC); MAX_SAVES as usize + 1]);
        rs.extend([font(2, "B"), select(2), enc::restore_dc(-1), text(0xF030)]);
        // The skipped one undone, then one of the 256: still A (selected before every save).
        rs.extend([select(STOCK_FONT), enc::restore_dc(-1), text(0xF031)]);
        let faces = noted(&rs, 32);
        assert_eq!(lows(&faces, "A"), [0x30, 0x31]);
        assert!(lows(&faces, "B").is_empty());
    }

    #[test]
    fn a_text_is_noted_within_the_builders_caps_and_not_as_glyph_indices() {
        let many = vec![0xF040u16; MAX_RECORD_DX as usize + 1];
        let dx = vec![10i32; many.len()];
        let faces = noted(
            &[
                font(1, "A"),
                select(1),
                enc::text_out(&[], None, 0),
                enc::text_out(&[0xF041], None, ETO_GLYPH_INDEX),
                enc::text_out(&many, None, 0),
                enc::text_out(&many, Some(&dx), 0),
                enc::small_text_wide(&[0xF042, 0x10F], true),
                // Only F000 to F0FF: EF57 and F100 are passed over.
                enc::text_out(&[0xEF57, 0xF100, 0xF0FF], Some(&[1, 1, 1]), 0),
            ],
            32,
        );
        assert_eq!(lows(&faces, "A"), [0x42, 0xFF]);
    }

    #[test]
    fn texts_without_dx_are_noted_up_to_the_pages_cap() {
        // 16 records of 65 536 units without Dx: 1 048 576, past the page's 1 000 000 at the 16th.
        let block = vec![0xF050u16; MAX_RECORD_DX as usize];
        let mut rs = vec![font(1, "A"), select(1)];
        rs.extend(vec![enc::text_out(&block, None, 0); 15]);
        let last = vec![0xF051u16; MAX_RECORD_DX as usize];
        rs.push(enc::text_out(&last, None, 0));
        // A record with Dx is not charged here.
        rs.push(enc::text_out(&[0xF052], Some(&[1]), 0));
        let faces = noted(&rs, 32);
        assert_eq!(lows(&faces, "A"), [0x50, 0x52]);
    }

    /// The faces both walks are given: tag 37680 holds a broken Arial (so a stock font's text is
    /// missing) and a broken "P" (so a plain LOGFONT of it is), and lacks every other name.
    fn agreed_tag() -> Faces {
        tag_of(&["Arial", "P"])
    }

    /// The draw's page, at 300 dpi on A4.
    fn sheet() -> Sheet {
        Sheet {
            pixels: [2480, 3508],
            width_pt: 2480.0 * 72.0 / 300.0,
            height_pt: 3508.0 * 72.0 / 300.0,
        }
    }

    /// The builder's codes (`Faces::note_codes`) and the pre-pass's of `emf`, each on fresh
    /// [`agreed_tag`] faces.
    fn both(emf: &[u8]) -> (Faces, Faces) {
        let mut drawn = agreed_tag();
        let mut reader = Reader::new();
        let mut records = reader.records(emf).unwrap();
        draw_page_with(&mut records, Turn::None, sheet(), &mut drawn).unwrap();
        let mut walked = agreed_tag();
        let mut reader = Reader::new();
        let mut records = reader.records(emf).unwrap();
        note_codes(&mut records, &mut walked).unwrap();
        (drawn, walked)
    }

    /// The two agree: the same faces with the same codes, but that the draw keeps a face it noted
    /// with no code in F000 to F0FF, where the pre-pass takes no slot.
    fn agree(emf: &[u8]) {
        let (drawn, walked) = both(emf);
        let (draw, _) = drawn.noted_codes();
        let (_, file) = walked.noted_codes();
        for (face, set) in draw.iter().filter(|(_, set)| **set != [0; 4]) {
            assert_eq!(file.get(face), Some(set), "a face's codes");
        }
        for (face, set) in file {
            assert_eq!(draw.get(face), Some(set), "a face the draw did not note");
        }
    }

    #[test]
    fn only_a_logfont_the_draw_could_take_as_missing_is_noted() {
        let rs = [
            font(1, "X"),
            select(1),
            text(0xF037),
            // A symbol LOGFONT of the same name: the draw does not take it as missing.
            symbol(2, "X"),
            select(2),
            text(0xF057),
            // A plain LOGFONT of a name the tag lacks: nor this.
            plain(3, "X"),
            select(3),
            text(0xF058),
            // A plain LOGFONT of a name the tag has: missing if its font is refused.
            plain(4, "P"),
            select(4),
            text(0xF059),
            // The stock font, Arial, which the tag lacks here.
            select(STOCK_FONT),
            text(0xF05A),
        ];
        let faces = noted_with(&rs, 8, tag_of(&["P"]));
        assert_eq!(lows(&faces, "X"), [0x37]);
        assert_eq!(lows(&faces, "P"), [0x59]);
        assert!(lows(&faces, "Arial").is_empty());
        assert_eq!(faces.noted_codes().1.len(), 2);
        agree(&enc::Emf::of(&rs).handles(8).bytes());
    }

    #[test]
    fn the_pre_pass_loads_no_font() {
        // Tag 37680 has a face "A" that loads: the draw proves it, the pre-pass does not.
        let tag = || Faces::of_fonts(vec![(name("A"), crate::font::face_font(&[(0xF0DF, 1)]))]);
        let rs = [font(1, "A"), select(1), text(0xF0DF), plain(2, "B")];
        let emf = enc::Emf::of(&rs).handles(4).bytes();
        let walked = noted_with(&rs, 4, tag());
        assert_eq!(walked.budget().proofs(), 0);
        assert_eq!(walked.loaded_count(), 0);
        assert_eq!(lows(&walked, "A"), [0xDF]);
        let mut drawn = tag();
        let mut reader = Reader::new();
        let mut records = reader.records(&emf).unwrap();
        draw_page_with(&mut records, Turn::None, sheet(), &mut drawn).unwrap();
        assert_eq!(drawn.loaded_count(), 1);
    }

    #[test]
    fn the_pre_pass_selects_as_the_builder_does_on_the_cases_above() {
        let mut rs = vec![font(1, "A"), select(1), enc::bare(SAVEDC), delete(1)];
        rs.extend([text(0xF060), enc::restore_dc(-1), text(0xF061)]);
        rs.extend([enc::bare(SAVEDC), font(1, "B"), select(1), text(0xF062)]);
        rs.extend([delete(1), enc::restore_dc(-1), text(0xF063)]);
        rs.extend(vec![enc::bare(SAVEDC); MAX_SAVES as usize + 2]);
        rs.extend([font(2, "C"), select(2), text(0xF064), enc::restore_dc(-2)]);
        rs.extend([text(0xF065), enc::restore_dc(-3), text(0xF066)]);
        rs.extend([enc::text_out(&[0xF067], None, ETO_GLYPH_INDEX)]);
        rs.extend([enc::small_text_wide(&[0xF068], false)]);
        rs.extend([
            font(1, "D"),
            select(1),
            enc::bare(SAVEDC),
            delete(1),
            font(1, "E"),
        ]);
        rs.extend([enc::restore_dc(-1), delete(1), text(0xF069)]);
        agree(&enc::Emf::of(&rs).handles(4).bytes());
    }

    #[test]
    fn the_pre_pass_meets_the_builders_text_caps_alike() {
        let many = vec![0xF040u16; MAX_RECORD_DX as usize + 1];
        let dx = vec![10i32; many.len()];
        let block = vec![0xF050u16; MAX_RECORD_DX as usize];
        let mut rs = vec![font(1, "A"), select(1)];
        rs.extend([
            enc::text_out(&[], None, 0),
            enc::text_out(&[0xF041], None, ETO_GLYPH_INDEX),
            enc::text_out(&[0xF043], Some(&[2]), ETO_GLYPH_INDEX),
            enc::text_out(&many, None, 0),
            enc::text_out(&many, Some(&dx), 0),
            enc::small_text_wide(&[0xF042, 0x10F], true),
        ]);
        rs.extend(vec![enc::text_out(&block, None, 0); 15]);
        rs.extend([
            enc::text_out(&[0xF051; MAX_RECORD_DX as usize], None, 0),
            enc::text_out(&[0xF052], Some(&[1]), 0),
            // The stock font after the page's cap: a record with Dx still counts.
            select(STOCK_FONT),
            enc::text_out(&[0xF053], None, 0),
            enc::text_out(&[0xF054], Some(&[1]), 0),
        ]);
        agree(&enc::Emf::of(&rs).handles(4).bytes());
    }

    #[test]
    fn the_pre_pass_selects_as_the_builder_does_on_wide_made_up_record_runs() {
        // Up to 8 handles and 400 records, bursts of 300 saves past `MAX_SAVES`, restores far
        // outside -3..0, glyph indices, Dx, empty texts, unknown stock objects, plain and symbol
        // LOGFONTs, and names the tag has (Arial: the stock font; P).
        let names = ["A", "B", "@A", "C\0x", "D", "@@A", "P", "Arial"];
        for seed in 0..1500u64 {
            let mut rng = Rng::new(seed + 99_000);
            let handles = 1 + rng.below(8) as u16;
            let mut rs = vec![];
            for _ in 0..rng.below(400) {
                let h = rng.below(9) as u32;
                let code = 0xF000 + rng.below(0x100) as u16;
                let face = names[rng.below(8) as usize];
                match rng.below(18) {
                    0 | 1 => rs.push(font(h, face)),
                    2 => rs.push(plain(h, face)),
                    3 => rs.push(symbol(h, face)),
                    4 => rs.push(enc::create_pen(h, 0, 1, 0)),
                    5 => rs.push(enc::create_brush(h, 0, 0, 0)),
                    6 | 7 => rs.push(select(if rng.below(4) == 0 { STOCK_FONT } else { h })),
                    8 => rs.push(select(0x8000_0000 + rng.below(20) as u32)),
                    9 => rs.push(delete(h)),
                    10 => {
                        let n = if rng.below(8) == 0 { 300 } else { 1 };
                        rs.extend(vec![enc::bare(SAVEDC); n]);
                    }
                    11 => rs.push(enc::restore_dc(match rng.below(5) {
                        0 => i32::MIN,
                        1 => -(rng.below(320) as i32),
                        2 => rng.below(3) as i32,
                        _ => -1,
                    })),
                    12 => rs.push(enc::small_text_wide(&[code, 0x41], rng.below(2) == 0)),
                    13 => {
                        let options = if rng.below(4) == 0 {
                            ETO_GLYPH_INDEX
                        } else {
                            0
                        };
                        rs.push(enc::text_out(&[code], Some(&[3]), options));
                    }
                    14 => rs.push(enc::text_out(&[], None, 0)),
                    _ => rs.push(enc::text_out(&[code, 0xF0FF], None, 0)),
                }
            }
            agree(&enc::Emf::of(&rs).handles(handles).bytes());
        }
    }

    #[test]
    fn the_pre_pass_selects_as_the_builder_does_on_made_up_record_runs() {
        let faces = ["A", "B", "@A", "C\0x", "D"];
        for seed in 0..2000 {
            let mut rng = Rng::new(seed);
            let handles = 1 + rng.below(4) as u16;
            let mut rs = vec![];
            for _ in 0..rng.below(120) {
                let h = rng.below(4) as u32;
                let code = 0xF000 + rng.below(0x100) as u16;
                rs.push(match rng.below(12) {
                    0 | 1 => font(h, faces[rng.below(5) as usize]),
                    2 => enc::create_pen(h, 0, 1, 0),
                    3 => enc::create_brush(h, 0, 0, 0),
                    4 | 5 => select(if rng.below(4) == 0 { STOCK_FONT } else { h }),
                    6 => select(STOCK_PEN),
                    7 => delete(h),
                    8 => enc::bare(SAVEDC),
                    9 => enc::restore_dc(rng.below(4) as i32 - 3),
                    10 => enc::small_text_wide(&[code, 0x41], rng.below(2) == 0),
                    _ => enc::text_out(&[code], None, 0),
                });
            }
            agree(&enc::Emf::of(&rs).handles(handles).bytes());
        }
    }
}

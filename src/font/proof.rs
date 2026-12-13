//! Check 2 of spec 0001 §3d, the proof, and the font that passed both checks: one [`Font`] a face and
//! file, which hands krilla only glyph ids 1 to n − 1.

use std::cell::Cell;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Once};
use std::time::SystemTime;

use krilla::Data;
use krilla::geom::{Point, Size};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::surface::Surface;
use krilla::text::{Font as KrillaFont, GlyphId, KrillaGlyph};

use super::cmap::{Cmap, Lookup};
use super::sfnt;
use super::{Checked, NotFound};
use crate::date::Moment;
use crate::limits::MAX_PROOFS;
use crate::pdf::{Info, filter, new_document};

/// Glyphs a run of the proof.
const PROOF_RUN: usize = 1000;
/// Glyph g of the proof is mapped to this + g mod [`PROOF_CHARS`].
const PROOF_FIRST_CHAR: u32 = 0x4E00;
/// See [`PROOF_FIRST_CHAR`].
const PROOF_CHARS: u32 = 20_000;
/// A run has at most this many glyphs: a string of 32 767 bytes (spec 0001 §3d, "A run").
pub const MAX_RUN_GLYPHS: usize = 16_383;
/// Every number krilla gets is finite and at most this, either way (spec 0001 §3d, "Numbers").
const MAX_NUMBER: f32 = 1_000_000.0;
/// A number krilla gets that is under this, either way, is written as 0 (spec 0001 §3d, "Numbers").
const MIN_NUMBER: f32 = 1e-6;

/// A face that passed check 1 and the proof: its rebuilt bytes as krilla's font, read once and shared
/// by the proof, the pages and the notes.
#[derive(Clone)]
pub struct Font {
    krilla: KrillaFont,
    /// The rebuilt file's length, charged once to the PDF's estimate (spec 0001 §8, "Font subset at
    /// `finish`").
    file_bytes: u64,
    glyphs: u16,
    units_per_em: u16,
    ascent: f32,
    descent: f32,
    /// The `cmap` check 1 read, shared, not read again.
    cmap: Arc<Cmap>,
    /// The rebuilt file, the same bytes krilla's font holds (one copy).
    bytes: Arc<Vec<u8>>,
    /// Where the advances are: `hmtx`'s offset in `bytes` and numberOfHMetrics (`hhea` 34), at
    /// least 1, the table long enough for them (check 1's row); `None` when the font has no such
    /// tables.
    hmtx: Option<(usize, u16)>,
}

/// The place of the advances in the rebuilt font `bytes` of `glyphs` glyphs: `hmtx`'s offset and
/// numberOfHMetrics, checked as check 1 checks them (1 to n, the table long enough).
fn advances_of(bytes: &[u8], glyphs: u16) -> Option<(usize, u16)> {
    let (hhea, hhea_len) = sfnt::table_place(bytes, b"hhea")?;
    let h = sfnt::be16(sfnt::bytes(bytes, hhea, hhea_len)?, 34)?;
    if h == 0 || h > glyphs {
        return None;
    }
    let (off, len) = sfnt::table_place(bytes, b"hmtx")?;
    let need = 4 * usize::from(h) + 2 * usize::from(glyphs - h);
    (len >= need).then_some((off, h))
}

/// The proofs run for one file: at most [`MAX_PROOFS`] (spec 0001 §8, row "Proof document of a
/// font"). Each proof tried counts, whether the face passes or not.
#[derive(Debug, Default)]
pub struct Proofs {
    run: usize,
}

impl Proofs {
    /// None run yet.
    #[must_use]
    pub fn new() -> Proofs {
        Proofs::default()
    }

    /// The proofs run so far.
    #[must_use]
    pub fn run(&self) -> usize {
        self.run
    }

    /// Counts one more proof, or [`NotFound::TooLarge`] when [`MAX_PROOFS`] have run.
    fn take(&mut self) -> Result<(), NotFound> {
        if self.run >= MAX_PROOFS {
            return Err(NotFound::TooLarge);
        }
        self.run = self.run.saturating_add(1);
        Ok(())
    }
}

impl Font {
    /// Check 2, the proof, on a face that passed check 1: a throw-away PDF of glyphs 1 to n − 1 with
    /// the real document's validator and settings, under `catch_unwind` and with the panic hook quiet.
    ///
    /// # Errors
    ///
    /// [`NotFound::Proof`] when krilla's `Font::new` gives `None`, when the PDF is an `Err`, or when
    /// krilla panics; [`NotFound::TooLarge`], with no proof run, when `proofs` already holds
    /// [`MAX_PROOFS`].
    pub fn prove(checked: Checked, proofs: &mut Proofs) -> Result<Font, NotFound> {
        proofs.take()?;
        quietly(move || {
            let font = Font::of_checked(checked)?;
            proof(&font)?;
            Some(font)
        })
        .ok()
        .flatten()
        .ok_or(NotFound::Proof)
    }

    /// A face that passed check 1, as krilla's font, before any proof. `None` when krilla's
    /// `Font::new` gives none. Also how a bundled face is made (spec 0001 §3a, "Named fonts"):
    /// the bundled fonts are proved by the tests, not in a conversion (§3d).
    pub(super) fn of_checked(checked: Checked) -> Option<Font> {
        let Checked {
            bytes,
            glyphs,
            units_per_em,
            ascent,
            descent,
            cmap,
            ..
        } = checked;
        Font::from_parts(bytes, glyphs, units_per_em, (ascent, descent), cmap)
    }

    /// One of our own fonts, which is not proved in a conversion: its checks and proof are tests (spec
    /// 0001 §3d). `None` when krilla does not read it, which no test lets through.
    pub(super) fn ours(
        bytes: Vec<u8>,
        glyphs: u16,
        units_per_em: u16,
        extent: (f32, f32),
    ) -> Option<Font> {
        Font::from_parts(bytes, glyphs, units_per_em, extent, Cmap::default())
    }

    /// The one constructor: krilla's font of `bytes`, with the metrics and `cmap` given.
    fn from_parts(
        bytes: Vec<u8>,
        glyphs: u16,
        units_per_em: u16,
        (ascent, descent): (f32, f32),
        cmap: Cmap,
    ) -> Option<Font> {
        let file_bytes = u64::try_from(bytes.len()).ok()?;
        let hmtx = advances_of(&bytes, glyphs);
        let bytes = Arc::new(bytes);
        Some(Font {
            krilla: KrillaFont::new(Data::from(Arc::clone(&bytes)), 0)?,
            file_bytes,
            glyphs,
            units_per_em,
            ascent,
            descent,
            cmap: Arc::new(cmap),
            bytes,
            hmtx,
        })
    }

    /// The advance width of `glyph` in font units, from `hmtx` (spec 0001 §3a, "Text without Dx":
    /// the drawn font's unrounded advance): a glyph past numberOfHMetrics takes the last one.
    /// `None` for an id of n and over, or a font without the tables.
    #[must_use]
    pub fn advance(&self, glyph: u16) -> Option<f32> {
        let (off, h) = self.hmtx?;
        if glyph >= self.glyphs {
            return None;
        }
        let i = usize::from(glyph.min(h - 1));
        sfnt::be16(&self.bytes, off.checked_add(4 * i)?).map(f32::from)
    }

    /// The glyph id of `code` by `lookup` in the face's `cmap` (spec 0001 §3a), 0 when it gives none
    /// or an id of n and over.
    #[must_use]
    pub fn glyph(&self, code: u32, lookup: Lookup) -> u16 {
        u16::try_from(self.cmap.glyph(code, lookup)).unwrap_or(0)
    }

    /// The lowest code of `glyph` by `lookup` (spec 0001 §3a, glyph to code): for
    /// [`Lookup::Unicode`] a character that is not a control. `None` for glyph 0 and for a glyph the
    /// `cmap` gives no such code.
    #[must_use]
    pub fn code(&self, glyph: u16, lookup: Lookup) -> Option<u32> {
        self.cmap.code(glyph, lookup)
    }

    /// Whether the face's only Windows subtable is (3,0): a symbol font (spec 0001 §3a).
    #[must_use]
    pub fn is_symbol_font(&self) -> bool {
        self.cmap.is_symbol_font()
    }

    /// The length of the rebuilt file krilla holds, in bytes.
    #[must_use]
    pub fn file_bytes(&self) -> u64 {
        self.file_bytes
    }

    /// The rebuilt file, the bytes krilla's font holds: `render` reads its outlines from them
    /// (mdi-65 D3).
    #[must_use]
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// numGlyphs n: a glyph id this font hands krilla is 1 to n − 1.
    #[must_use]
    pub fn glyphs(&self) -> u16 {
        self.glyphs
    }

    /// unitsPerEm.
    #[must_use]
    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    /// The ascent in font units, with check 1's fallbacks.
    #[must_use]
    pub fn ascent(&self) -> f32 {
        self.ascent
    }

    /// The descent in font units, below the baseline, positive down.
    #[must_use]
    pub fn descent(&self) -> f32 {
        self.descent
    }

    /// A run of this font's glyphs at `origin` (in points, y down as krilla takes it), `size` points an
    /// em: each glyph its id, its character and its advance in ems.
    ///
    /// `None`, so nothing reaches krilla, when a glyph id is 0 or n and over, when a character is one
    /// the filter of §3d changes (the caller filters first), when the run is empty or over
    /// [`MAX_RUN_GLYPHS`], or when a number or a pen position is not finite or over 1 000 000. A
    /// number or pen position under 1e-6 either way is 0 (§3d, "Numbers"); a run whose size is then 0
    /// is kept, with no fault, and draws nothing.
    #[must_use]
    pub fn run(&self, origin: (f32, f32), size: f32, glyphs: &[(u16, char, f32)]) -> Option<Run> {
        if glyphs.is_empty() || glyphs.len() > MAX_RUN_GLYPHS {
            return None;
        }
        let (x, y, size) = (number(origin.0)?, number(origin.1)?, number(size)?);
        let mut text = String::new();
        // Exact: a growing reserve gives a run of one glyph room for four (spec 0001 §8, marks' row).
        text.try_reserve_exact(glyphs.len().saturating_mul(4))
            .ok()?;
        let mut out = Vec::new();
        out.try_reserve_exact(glyphs.len()).ok()?;
        let mut pen = x;
        for &(id, c, advance) in glyphs {
            if !self.takes(id, c) {
                return None;
            }
            let advance = number(advance)?;
            pen = number(pen + advance * size)?;
            let start = text.len();
            text.push(c);
            out.push(KrillaGlyph::new(
                GlyphId::new(u32::from(id)),
                advance,
                0.0,
                0.0,
                0.0,
                start..text.len(),
                None,
            ));
        }
        Some(Run {
            font: self.krilla.clone(),
            file_bytes: self.file_bytes,
            origin: Point::from_xy(x, y),
            size,
            glyphs: out,
            text,
        })
    }

    /// Whether a run may hold glyph `id` for `c`: an id 1 to n − 1, a character the filter of §3d
    /// leaves as it is. What [`Font::run`] and [`RunRoom::push`] check of each glyph.
    #[must_use]
    pub(crate) fn takes(&self, id: u16, c: char) -> bool {
        id != 0 && id < self.glyphs && filter(c) == c
    }

    /// The font as krilla takes it, for the writer's charge of fonts.
    pub(crate) fn krilla_font(&self) -> &KrillaFont {
        &self.krilla
    }

    /// The length of its rebuilt file, for the writer's charge of a new font.
    pub(crate) fn font_file_bytes(&self) -> u64 {
        self.file_bytes
    }
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Font")
            .field("glyphs", &self.glyphs)
            .field("units_per_em", &self.units_per_em)
            .finish_non_exhaustive()
    }
}

/// A checked run of glyphs, as krilla draws it: every id 1 to n − 1, every number in range.
pub struct Run {
    font: KrillaFont,
    /// Its font's rebuilt file, in bytes.
    file_bytes: u64,
    origin: Point,
    size: f32,
    glyphs: Vec<KrillaGlyph>,
    text: String,
}

impl Run {
    /// Its glyphs.
    #[must_use]
    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    /// Never: a run has a glyph at least.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    /// Whether it is drawn: a size of 0 draws nothing, with no fault (spec 0001 §3d, "Numbers").
    fn drawn(&self) -> bool {
        self.size != 0.0
    }

    /// The font, for the writer's charge of fonts.
    pub(crate) fn krilla_font(&self) -> &KrillaFont {
        &self.font
    }

    /// The length of its font's rebuilt file, for the writer's charge of a new font.
    pub(crate) fn font_file_bytes(&self) -> u64 {
        self.file_bytes
    }

    /// The glyph ids, for the writer's charge of distinct glyphs.
    pub(crate) fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.glyphs.iter().map(|g| g.glyph_id.to_u32())
    }
}

impl fmt::Debug for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Run")
            .field("glyphs", &self.glyphs.len())
            .finish_non_exhaustive()
    }
}

/// Draws checked runs in black, with nothing pushed: no `?`, index or early return.
pub(crate) fn draw(surface: &mut Surface<'_>, runs: &[Run]) {
    surface.set_fill(Some(Fill::default()));
    for run in runs {
        run.draw(surface);
    }
}

impl Run {
    /// Draws the run in the fill and stroke the caller set (a size of 0: nothing), with nothing
    /// pushed: no `?`, index or early return.
    pub(crate) fn draw(&self, surface: &mut Surface<'_>) {
        if self.drawn() {
            surface.draw_glyphs(
                self.origin,
                &self.glyphs,
                self.font.clone(),
                &self.text,
                self.size,
                false,
            );
        }
    }
}

/// Room for one run, reserved once before a page opens and then filled and drawn again and again in
/// it without asking for memory: how the text layer draws its words inside the open page, where
/// nothing may fail (spec 0001 §3b, "The layer in the PDF"). Each glyph is checked as
/// [`Font::run`] checks it.
pub(crate) struct RunRoom {
    glyphs: Vec<KrillaGlyph>,
    text: String,
}

impl fmt::Debug for RunRoom {
    /// Its room, never its text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunRoom")
            .field("glyphs", &self.glyphs.capacity())
            .finish_non_exhaustive()
    }
}

impl RunRoom {
    /// Room for runs of up to `glyphs` glyphs (at most [`MAX_RUN_GLYPHS`]), reserved exact: 48 bytes
    /// a glyph and 4 for its character. `None` past [`MAX_RUN_GLYPHS`] or for no memory.
    pub(crate) fn new(glyphs: usize) -> Option<RunRoom> {
        if glyphs > MAX_RUN_GLYPHS {
            return None;
        }
        let mut room = RunRoom {
            glyphs: Vec::new(),
            text: String::new(),
        };
        room.glyphs.try_reserve_exact(glyphs).ok()?;
        room.text.try_reserve_exact(glyphs.saturating_mul(4)).ok()?;
        Some(room)
    }

    /// Empties it, keeping its room.
    pub(crate) fn clear(&mut self) {
        self.glyphs.clear();
        self.text.clear();
    }

    /// Adds glyph `id` of `font` for `c` at `advance` ems. `false`, and nothing added, when
    /// [`Font::takes`] refuses it, when the advance is not a number of §3d, or when there is no room
    /// left: it never asks for memory.
    pub(crate) fn push(&mut self, font: &Font, id: u16, c: char, advance: f32) -> bool {
        let Some(advance) = number(advance) else {
            return false;
        };
        let room = self.glyphs.len() < self.glyphs.capacity()
            && self.text.len().saturating_add(c.len_utf8()) <= self.text.capacity();
        if !room || !font.takes(id, c) {
            return false;
        }
        let start = self.text.len();
        self.text.push(c);
        self.glyphs.push(KrillaGlyph::new(
            GlyphId::new(u32::from(id)),
            advance,
            0.0,
            0.0,
            0.0,
            start..self.text.len(),
            None,
        ));
        true
    }

    /// Draws the glyphs it holds in `font` (krilla's) at `origin`, `size` points an em, in the fill
    /// and stroke the caller set; nothing when it is empty or the size is 0. The caller checked the
    /// numbers. No `?`, index or early return.
    pub(crate) fn draw(
        &self,
        surface: &mut Surface<'_>,
        font: &KrillaFont,
        origin: (f32, f32),
        size: f32,
    ) {
        if !self.glyphs.is_empty() && size != 0.0 {
            surface.draw_glyphs(
                Point::from_xy(origin.0, origin.1),
                &self.glyphs,
                font.clone(),
                &self.text,
                size,
                false,
            );
        }
    }
}

/// A number as krilla is given it (spec 0001 §3d, "Numbers"): `None` when it is not finite or over
/// 1 000 000 either way; 0 when it is under 1e-6 either way (so no number veraPDF reads as closer
/// to 0 than PDF/A allows reaches the file); else itself.
fn number(v: f32) -> Option<f32> {
    if !v.is_finite() || v.abs() > MAX_NUMBER {
        None
    } else if v.abs() < MIN_NUMBER {
        Some(0.0)
    } else {
        Some(v)
    }
}

/// The proof's PDF: glyphs 1 to n − 1 in runs of 1000 at size 1, glyph g mapped to U+4E00 + g mod
/// 20 000, then `finish`. Its bytes are thrown away.
fn proof(font: &Font) -> Option<()> {
    let ids: Vec<u16> = (1..font.glyphs).collect();
    let mut runs = Vec::new();
    for chunk in ids.chunks(PROOF_RUN) {
        let glyphs = chunk
            .iter()
            .map(|&g| {
                Some((
                    g,
                    char::from_u32(PROOF_FIRST_CHAR + u32::from(g) % PROOF_CHARS)?,
                    0.5,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        runs.push(font.run((1.0, 1.0), 1.0, &glyphs)?);
    }
    let info = Info {
        created: None,
        moment: Moment::from(SystemTime::UNIX_EPOCH),
        creator: None,
    };
    let mut document = new_document(&info).ok()?;
    let settings = PageSettings::new(Size::from_wh(595.0, 842.0)?);
    // From here to the page's `finish` nothing may return.
    let mut page = document.start_page_with(settings);
    let mut surface = page.surface();
    draw(&mut surface, &runs);
    surface.finish();
    page.finish();
    document.finish().ok().map(drop)
}

thread_local! {
    /// Set while a proof runs on this thread: the panic hook then prints nothing.
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// The wrapper hook is installed once, around the hook that was there.
static HOOK: Once = Once::new();

/// `f` under `catch_unwind`, with the panic hook quiet on this thread while it runs.
pub(crate) fn quietly<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !QUIET.try_with(Cell::get).unwrap_or(false) {
                previous(info);
            }
        }));
    });
    let was = QUIET.with(|quiet| quiet.replace(true));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    QUIET.with(|quiet| quiet.set(was));
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test
mod tests {
    use super::*;

    /// Spec 0001 §3b: the draw asks for no memory, so a room takes what it was reserved and refuses
    /// the rest (and glyph 0, and a room past the run limit).
    #[test]
    fn a_run_room_refuses_past_its_capacity_and_glyph_0_and_never_grows() {
        let mut blank = crate::font::Blank::new();
        let (font, glyph) = blank.glyph('a').unwrap();
        assert!(RunRoom::new(MAX_RUN_GLYPHS + 1).is_none());
        let mut room = RunRoom::new(2).unwrap();
        let (glyphs, text) = (room.glyphs.capacity(), room.text.capacity());
        assert!(!room.push(font, 0, 'a', 0.5));
        assert!(room.push(font, glyph, 'a', 0.5));
        assert!(room.push(font, glyph, 'a', 0.5));
        assert!(!room.push(font, glyph, 'a', 0.5));
        assert_eq!(room.glyphs.len(), 2);
        assert_eq!(
            (room.glyphs.capacity(), room.text.capacity()),
            (glyphs, text)
        );
        room.clear();
        assert!(room.push(font, glyph, 'a', 0.5));
    }

    #[test]
    #[allow(clippy::panic)]
    fn a_panic_under_quietly_is_caught_and_the_flag_is_reset() {
        assert!(quietly(|| panic!("inside a proof")).is_err());
        assert!(!QUIET.with(Cell::get));
        assert_eq!(quietly(|| 7).ok(), Some(7));
    }

    /// Spec 0001 §3d, "Numbers": a value under 1e-6 and not 0 is written as 0. veraPDF fails 6.1.13-5
    /// on a real number closer to 0 than 1.175e-38, which an f32 of 1e-40 is.
    #[test]
    fn a_run_writes_every_number_under_1e_6_as_0() {
        let mut blank = crate::font::Blank::new();
        let (font, glyph) = blank.glyph('a').unwrap();
        for tiny in [1e-40_f32, -1e-40, 9.9e-7, -9.9e-7, f32::MIN_POSITIVE] {
            let run = font
                .run((tiny, tiny), 12.0, &[(glyph, 'a', tiny), (glyph, 'a', 0.5)])
                .unwrap();
            assert_eq!((run.origin.x, run.origin.y), (0.0, 0.0), "{tiny}");
            let advances: Vec<f32> = run.glyphs.iter().map(|g| g.x_advance).collect();
            assert_eq!(advances, [0.0, 0.5], "{tiny}");
            let size = font.run((10.0, 20.0), tiny, &[(glyph, 'a', 0.5)]).unwrap();
            assert_eq!(size.size, 0.0, "{tiny}");
        }
        let kept = font
            .run((1e-6, -1e-6), 1e-6, &[(glyph, 'a', 1e-6)])
            .unwrap();
        assert_eq!(
            (kept.origin.x, kept.origin.y, kept.size),
            (1e-6, -1e-6, 1e-6)
        );
        assert_eq!(kept.glyphs.first().map(|g| g.x_advance), Some(1e-6));
    }

    /// A size that is 0 after that draws nothing, with no fault: the run is kept and not drawn.
    #[test]
    fn a_run_of_size_0_is_not_drawn() {
        let mut blank = crate::font::Blank::new();
        let (font, glyph) = blank.glyph('a').unwrap();
        let zero = font.run((10.0, 20.0), 1e-40, &[(glyph, 'a', 0.5)]).unwrap();
        let one = font.run((10.0, 20.0), 1.0, &[(glyph, 'a', 0.5)]).unwrap();
        assert!(!zero.drawn());
        assert!(one.drawn());
    }

    /// Spec 0001 §8, the marks' row: a built run of one glyph holds 144 bytes at the most, the run
    /// 80, its one glyph 48 and its text the allocator's smallest block, 16 (4 bytes asked for).
    #[test]
    fn a_run_holds_what_the_memory_row_counts_and_no_spare_room() {
        assert!(
            std::mem::size_of::<Run>() <= 80,
            "{}",
            std::mem::size_of::<Run>()
        );
        assert!(std::mem::size_of::<KrillaGlyph>() <= 48);
        let mut blank = crate::font::Blank::new();
        let (font, glyph) = blank.glyph('a').unwrap();
        for n in [1, 2, 3, 5] {
            let run = font
                .run((0.0, 0.0), 12.0, &vec![(glyph, 'a', 0.5); n])
                .unwrap();
            assert_eq!(run.glyphs.capacity(), n);
            assert_eq!(run.text.capacity(), 4 * n);
        }
    }
}

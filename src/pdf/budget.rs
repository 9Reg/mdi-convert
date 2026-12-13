//! The sums of one PDF (spec 0001 §8, "The PDF is held in memory, twice", "Cost of an object"): its
//! bytes, the memory and the number of krilla's objects. Each thing is charged before krilla gets it.

use std::fmt;

use crate::limits;
use crate::refusal::{Code, Refusal};

/// The sums of one PDF, held to §8's caps. All zero at the start.
///
/// A charge is made whole or not at all: one that would take a sum past its cap (or past `u64`) is an
/// [`OverCap`] and leaves every sum as it was. A caller that leaves out a part it has charged in pieces
/// (a page's marks, its text layer) puts back the clone it made before the part.
///
/// The clone may be put back only while nothing charged since has reached krilla: krilla cannot give
/// back a font, a glyph or a picture it was given, so the sums would then be below what it holds. What
/// the caller remembers as charged (the distinct glyphs, the states) goes back with the clone, else a
/// glyph is never charged again when a later page draws it. Better: charge the part whole, then hand it
/// over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Budget {
    pdf_bytes: u64,
    object_bytes: u64,
    objects: u64,
    /// The file's pixels (§8, "The whole file"): picture pages, `BLCT` atlases, a vector page's
    /// pictures, each charged before it is decoded.
    pixels: u64,
}

/// What krilla holds to the end, with its cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    /// A page.
    Page,
    /// A font given to krilla.
    Font,
    /// A distinct glyph of a font.
    Glyph,
    /// A picture or an image mask, with alpha or not.
    Picture,
    /// A tiling pattern.
    Pattern,
    /// A distinct opacity or blend state.
    State,
}

impl Object {
    /// Bytes krilla holds for it, bytes it adds to the PDF, PDF objects it makes: each from above.
    fn cost(self) -> [u64; 3] {
        match self {
            Object::Page => limits::PAGE_COST,
            Object::Font => limits::FONT_COST,
            Object::Glyph => limits::GLYPH_COST,
            Object::Picture => limits::PICTURE_COST,
            Object::Pattern => limits::PATTERN_COST,
            Object::State => limits::STATE_COST,
        }
    }
}

/// What a content stream that krilla writes and deflates itself is estimated by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Content {
    /// Numbers. Those of vector content are each rounded to 1/1000 before krilla gets them; a picture
    /// page's (its sides, spec 0001 §3b) are not, and 20 bytes is still above what a float in range takes.
    pub numbers: u64,
    /// Glyphs, each time one is drawn.
    pub glyphs: u64,
    /// Operator runs: a path, a text run, an image.
    pub runs: u64,
}

impl Content {
    /// Its bytes by the estimate (spec 0001 §8): 20 a number or glyph, 100 a run; saturated.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let words = self.numbers.saturating_add(self.glyphs);
        let runs = self.runs.saturating_mul(limits::CONTENT_RUN_BYTES);
        words
            .saturating_mul(limits::CONTENT_WORD_BYTES)
            .saturating_add(runs)
    }
}

/// The cap a charge would have passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cap {
    /// Bytes of the PDF: [`limits::MAX_PDF_BYTES`].
    PdfBytes,
    /// Memory of the objects krilla holds: [`limits::MAX_OBJECT_BYTES`].
    ObjectBytes,
    /// Objects of the PDF, by number: [`limits::MAX_OBJECTS`].
    Objects,
    /// Distinct fonts given to krilla: [`limits::MAX_FONTS`].
    Fonts,
    /// Pixels of the file's pictures: [`limits::MAX_FILE_PIXELS`].
    Pixels,
}

impl Cap {
    fn limit(self) -> u64 {
        match self {
            Cap::PdfBytes => limits::MAX_PDF_BYTES,
            Cap::ObjectBytes => limits::MAX_OBJECT_BYTES,
            Cap::Objects => limits::MAX_OBJECTS,
            Cap::Fonts => u64::try_from(limits::MAX_FONTS).unwrap_or(u64::MAX),
            Cap::Pixels => limits::MAX_FILE_PIXELS,
        }
    }
}

impl fmt::Display for Cap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Cap::PdfBytes => "pdf bytes",
            Cap::ObjectBytes => "pdf object bytes",
            Cap::Objects => "pdf objects",
            Cap::Pixels => "pixels of the file",
            Cap::Fonts => "pdf fonts",
        })
    }
}

/// A charge that was not made, because `sum` is past the cap. Of two caps passed at once, the first in
/// the order of [`Cap`].
///
/// It becomes a `too-large` [`Refusal`] where the thing charged is page content; a mark or a text layer
/// is left out instead (§8, row "PDF output").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverCap {
    /// The cap.
    pub cap: Cap,
    /// What the sum would have been; `u64::MAX` when it is more.
    pub sum: u64,
}

impl fmt::Display for OverCap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}, at most {}", self.cap, self.sum, self.cap.limit())
    }
}

impl std::error::Error for OverCap {}

impl From<OverCap> for Refusal {
    fn from(over: OverCap) -> Refusal {
        Refusal::new(Code::TooLarge, over.to_string())
    }
}

impl Budget {
    /// Nothing charged yet.
    #[must_use]
    pub fn new() -> Budget {
        Budget::default()
    }

    /// Bytes of the PDF so far, from above.
    #[must_use]
    pub fn pdf_bytes(&self) -> u64 {
        self.pdf_bytes
    }

    /// Memory of krilla's objects so far, from above.
    #[must_use]
    pub fn object_bytes(&self) -> u64 {
        self.object_bytes
    }

    /// Objects of the PDF so far, from above.
    #[must_use]
    pub fn objects(&self) -> u64 {
        self.objects
    }

    /// Charges bytes the PDF will hold as they are: a stream we deflated, a font's whole file (once).
    ///
    /// # Errors
    ///
    /// [`OverCap`]; nothing is charged.
    pub fn charge_bytes(&mut self, bytes: u64) -> Result<(), OverCap> {
        self.charge([0, bytes, 0], 1)
    }

    /// Charges `count` objects of a kind.
    ///
    /// # Errors
    ///
    /// [`OverCap`]; nothing is charged.
    pub fn charge_objects(&mut self, kind: Object, count: u64) -> Result<(), OverCap> {
        self.charge(kind.cost(), count)
    }

    /// Charges content that krilla deflates itself, by the estimate.
    ///
    /// # Errors
    ///
    /// [`OverCap`]; nothing is charged.
    pub fn charge_content(&mut self, content: Content) -> Result<(), OverCap> {
        self.charge_bytes(content.bytes())
    }

    /// Charges a picture with a soft mask, whose samples krilla deflates itself.
    ///
    /// # Errors
    ///
    /// [`OverCap`]; nothing is charged.
    pub fn charge_soft_masked(&mut self, pixels: u64) -> Result<(), OverCap> {
        // Never near a cap when the product saturates: u64::MAX / 100 is far past it.
        let bytes = pixels.saturating_mul(limits::SOFT_MASKED_BYTES_PER_100_PIXELS);
        self.charge_bytes(bytes.div_ceil(100))
    }

    /// Pixels of the file's pictures so far.
    #[must_use]
    pub fn pixels(&self) -> u64 {
        self.pixels
    }

    /// Charges the pixels of a picture before it is decoded (§8, "The whole file"): a picture page by
    /// its tags, a `BLCT` atlas by its header, a vector page's picture by its header (each time it is
    /// decoded). One sum over the file, held to [`limits::MAX_FILE_PIXELS`].
    ///
    /// # Errors
    ///
    /// [`OverCap`]; nothing is charged.
    pub fn charge_pixels(&mut self, pixels: u64) -> Result<(), OverCap> {
        let sum = self.pixels.saturating_add(pixels);
        if sum > Cap::Pixels.limit() {
            return Err(OverCap {
                cap: Cap::Pixels,
                sum,
            });
        }
        self.pixels = sum;
        Ok(())
    }

    /// Adds `count` times `[object bytes, pdf bytes, objects]`, all three or none.
    fn charge(&mut self, cost: [u64; 3], count: u64) -> Result<(), OverCap> {
        let [object_bytes, pdf_bytes, objects] = cost;
        let add = |sum: u64, each: u64, cap: Cap| {
            // Saturated is past every cap.
            let sum = sum.saturating_add(each.saturating_mul(count));
            if sum > cap.limit() {
                return Err(OverCap { cap, sum });
            }
            Ok(sum)
        };
        *self = Budget {
            pdf_bytes: add(self.pdf_bytes, pdf_bytes, Cap::PdfBytes)?,
            object_bytes: add(self.object_bytes, object_bytes, Cap::ObjectBytes)?,
            objects: add(self.objects, objects, Cap::Objects)?,
            pixels: self.pixels,
        };
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test
mod tests {
    use super::*;

    const KINDS: [Object; 6] = [
        Object::Page,
        Object::Font,
        Object::Glyph,
        Object::Picture,
        Object::Pattern,
        Object::State,
    ];

    /// The three sums: object bytes, PDF bytes, objects.
    fn sums(b: &Budget) -> [u64; 3] {
        [b.object_bytes(), b.pdf_bytes(), b.objects()]
    }

    /// The charge is refused with that cap and sum, and the budget is as it was.
    fn refused(
        b: &mut Budget,
        cap: Cap,
        sum: u64,
        charge: impl FnOnce(&mut Budget) -> Result<(), OverCap>,
    ) {
        let before = b.clone();
        assert_eq!(charge(b), Err(OverCap { cap, sum }));
        assert_eq!(*b, before);
    }

    #[test]
    fn each_object_costs_what_section_8_says() {
        // Numbers written out from spec 0001 §8, not taken from `limits`.
        let want = [
            [4096, 1000, 4],
            [8192, 2000, 10],
            [256, 64, 0],
            [3072, 600, 4],
            [3072, 600, 2],
            [3072, 200, 2],
        ];
        for (kind, want) in KINDS.into_iter().zip(want) {
            let mut b = Budget::new();
            b.charge_objects(kind, 1).unwrap();
            assert_eq!(sums(&b), want, "{kind:?}");
            b.charge_objects(kind, 6).unwrap();
            assert_eq!(sums(&b), want.map(|n| n * 7), "{kind:?}");
            b.charge_objects(kind, 0).unwrap();
            assert_eq!(sums(&b), want.map(|n| n * 7), "{kind:?}");
        }
    }

    #[test]
    fn content_is_20_bytes_a_number_and_a_glyph_and_100_a_run() {
        for (numbers, glyphs, runs, want) in
            [(1, 0, 0, 20), (0, 1, 0, 20), (0, 0, 1, 100), (3, 5, 7, 860)]
        {
            let mut b = Budget::new();
            b.charge_content(Content {
                numbers,
                glyphs,
                runs,
            })
            .unwrap();
            assert_eq!(sums(&b), [0, want, 0]);
        }
    }

    #[test]
    fn a_soft_masked_picture_is_4_01_bytes_a_pixel_rounded_up() {
        for (pixels, want) in [
            (0, 0),
            (1, 5),
            (99, 397),
            (100, 401),
            (101, 406),
            (200, 802),
        ] {
            let mut b = Budget::new();
            b.charge_soft_masked(pixels).unwrap();
            assert_eq!(sums(&b), [0, want, 0], "{pixels}");
        }
    }

    #[test]
    fn the_bytes_of_the_pdf_stop_at_2_684_354_560() {
        let mut b = Budget::new();
        b.charge_bytes(2_684_354_559).unwrap();
        refused(&mut b, Cap::PdfBytes, 2_684_354_561, |b| b.charge_bytes(2));
        b.charge_bytes(1).unwrap();
        assert_eq!(sums(&b), [0, 2_684_354_560, 0]);
        b.charge_bytes(0).unwrap();
        refused(&mut b, Cap::PdfBytes, 2_684_354_561, |b| b.charge_bytes(1));
        refused(&mut b, Cap::PdfBytes, 2_684_354_580, |b| {
            b.charge_content(Content {
                glyphs: 1,
                ..Content::default()
            })
        });
        refused(&mut b, Cap::PdfBytes, 2_684_354_565, |b| {
            b.charge_soft_masked(1)
        });
        // An object that fits the two other sums is refused whole.
        refused(&mut b, Cap::PdfBytes, 2_684_354_624, |b| {
            b.charge_objects(Object::Glyph, 1)
        });
    }

    #[test]
    fn the_objects_memory_stops_at_512_mib() {
        let mut b = Budget::new();
        b.charge_objects(Object::Glyph, 2_097_151).unwrap();
        refused(&mut b, Cap::ObjectBytes, 536_871_168, |b| {
            b.charge_objects(Object::Glyph, 2)
        });
        b.charge_objects(Object::Glyph, 1).unwrap();
        assert_eq!(sums(&b), [536_870_912, 134_217_728, 0]);
        refused(&mut b, Cap::ObjectBytes, 536_871_168, |b| {
            b.charge_objects(Object::Glyph, 1)
        });
        b.charge_bytes(1).unwrap();
        // The count spec 0001 §8 gives for pictures.
        let mut b = Budget::new();
        b.charge_objects(Object::Picture, 174_762).unwrap();
        refused(&mut b, Cap::ObjectBytes, 536_872_000 - 64, |b| {
            b.charge_objects(Object::Picture, 1)
        });
    }

    #[test]
    fn the_number_of_objects_stops_at_a_million() {
        // No mix of the kinds reaches the number before the memory: 4096 / 4, 8192 / 10, 3072 / 4 and
        // 3072 / 2 bytes an object are all over 512 MiB / 1 000 000. So the sum is set.
        let mut b = Budget {
            objects: 999_990,
            ..Budget::new()
        };
        refused(&mut b, Cap::Objects, 1_000_010, |b| {
            b.charge_objects(Object::Font, 2)
        });
        b.charge_objects(Object::Font, 1).unwrap();
        assert_eq!(b.objects(), 1_000_000);
        refused(&mut b, Cap::Objects, 1_000_002, |b| {
            b.charge_objects(Object::State, 1)
        });
        b.charge_objects(Object::Glyph, 1).unwrap();
    }

    #[test]
    fn a_charge_past_u64_is_past_the_cap_and_never_wraps() {
        let full = || {
            let mut b = Budget::new();
            b.charge_bytes(7).unwrap();
            b
        };
        refused(&mut full(), Cap::PdfBytes, u64::MAX, |b| {
            b.charge_bytes(u64::MAX)
        });
        for kind in KINDS {
            refused(&mut full(), Cap::PdfBytes, u64::MAX, |b| {
                b.charge_objects(kind, u64::MAX)
            });
        }
        for content in [
            (u64::MAX, 1, 0),
            (1, u64::MAX, 0),
            (0, 0, u64::MAX),
            (u64::MAX / 20, 0, u64::MAX / 100),
        ] {
            let (numbers, glyphs, runs) = content;
            refused(&mut full(), Cap::PdfBytes, u64::MAX, |b| {
                b.charge_content(Content {
                    numbers,
                    glyphs,
                    runs,
                })
            });
        }
        refused(
            &mut full(),
            Cap::PdfBytes,
            u64::MAX.div_ceil(100) + 7,
            |b| b.charge_soft_masked(u64::MAX),
        );
    }

    #[test]
    fn of_two_caps_passed_at_once_the_first_is_named() {
        let mut b = Budget::new();
        refused(&mut b, Cap::PdfBytes, 3_000_000_000, |b| {
            b.charge_objects(Object::Page, 3_000_000)
        });
        refused(&mut b, Cap::ObjectBytes, 4_096_000_000, |b| {
            b.charge_objects(Object::Page, 1_000_000)
        });
    }

    #[test]
    fn a_refused_charge_becomes_too_large_with_the_cap_s_name() {
        for (cap, want) in [
            (Cap::PdfBytes, "pdf bytes 2684354561, at most 2684354560"),
            (
                Cap::ObjectBytes,
                "pdf object bytes 2684354561, at most 536870912",
            ),
            (Cap::Objects, "pdf objects 2684354561, at most 1000000"),
        ] {
            let refusal = Refusal::from(OverCap {
                cap,
                sum: 2_684_354_561,
            });
            assert_eq!(refusal, Refusal::new(Code::TooLarge, want));
        }
    }

    #[test]
    fn the_file_s_pixels_stop_at_20_billion_apart_from_the_other_sums() {
        let mut b = Budget::new();
        b.charge_pixels(limits::MAX_FILE_PIXELS - 5).unwrap();
        b.charge_pixels(5).unwrap();
        assert_eq!(b.pixels(), limits::MAX_FILE_PIXELS, "at the cap");
        assert_eq!(sums(&b), [0, 0, 0], "no other sum");
        refused(&mut b, Cap::Pixels, 20_000_000_001, |b| b.charge_pixels(1));
        refused(&mut b, Cap::Pixels, u64::MAX, |b| b.charge_pixels(u64::MAX));
        b.charge_pixels(0).unwrap();
        assert_eq!(
            Refusal::from(OverCap {
                cap: Cap::Pixels,
                sum: 20_000_000_001
            })
            .detail,
            "pixels of the file 20000000001, at most 20000000000"
        );
    }
}

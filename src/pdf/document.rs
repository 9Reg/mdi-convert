//! The PDF/A-2u document (spec 0001 §3b, §6): its metadata, and its pages one after the other, each
//! with the picture that covers it. Everything is charged to the [`Budget`] before krilla gets it.

use std::fmt;

use krilla::configure::{Archival, ConfigurationBuilder, Validator};
use krilla::error::KrillaError;
use krilla::geom::Size;
use krilla::image::{EncodedFormat, EncodedImageError, Image, Stencil};
use krilla::metadata::{DateTime, Metadata};
use krilla::page::PageSettings;
use krilla::{Document, SerializeSettings};

use super::budget::{Budget, Content, Object, OverCap};
use super::fonts::Fonts;
use super::image::{EncodeError, ImageFormat, ImageStream, encode_bitmap, encode_ptc};
use super::layer::{self, LayerFact};
use super::marks::{self, Grid, MarkFact};
use super::unicode;
use crate::container::{Page, PageKind};
use crate::date::{Fields, LocalTime, Moment};
use crate::font::{Faces, Run, draw};
use crate::limits;
use crate::marks::Mark;
use crate::raster::{Decoder, decode_g4, decode_ptc};
use crate::refusal::{Code, Refusal};
use crate::textlayer::TextLayer;

/// What a page draws: the page's matrix and the picture's, and the picture.
const PICTURE_PAGE: Content = Content {
    numbers: 12,
    glyphs: 0,
    runs: 1,
};

/// What the PDF says of itself (spec 0001 §6.2 and §4.1). It has no title and no language.
#[derive(Clone, Copy, Debug)]
pub struct Info<'a> {
    /// The MDI's own date, tag 306 of the first page ([`LocalTime::from_tag`]): the PDF's Created,
    /// without zone. None: the moment stands for it.
    pub created: Option<LocalTime>,
    /// The moment of the conversion: the PDF's Modified, in UTC.
    pub moment: Moment,
    /// The PDF's Creator, through §3d's filter and cut at 1000 characters. None or empty: the PDF has
    /// none.
    pub creator: Option<&'a str>,
}

/// Why there is no PDF. Pages are counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WriteError {
    /// A page's picture is refused (spec 0001 §7); the refusal names the page.
    Refused(Refusal),
    /// The PDF would pass a cap of §8, which is a `too-large` refusal: at this page, or before the first.
    OverCap {
        /// The page.
        page: Option<usize>,
        /// The cap.
        over: OverCap,
    },
    /// The page given to [`Writer::add_page`] is a vector page (34719): its drawings go through
    /// [`draw_page`](crate::draw::draw_page) and [`Writer::add_vector_page`]. Not a refusal of §7.
    VectorPage(usize),
    /// A bug of this program or of its caller, which no input reaches (exit 1, spec 0001 §7): a PDF
    /// finished without a page, a page without a size. No text of the file is in the words.
    Bug(&'static str),
}

impl WriteError {
    /// The error of a picture, with its page.
    pub(super) fn of_picture(error: EncodeError, page: usize) -> WriteError {
        match error {
            EncodeError::Refused(refusal) => WriteError::Refused(refusal.with_page(page)),
            EncodeError::OverCap(over) => WriteError::OverCap {
                page: Some(page),
                over,
            },
            EncodeError::Bug(what) => WriteError::Bug(what),
        }
    }

    /// The refusal of spec 0001 §7 this is, for the report: its code, its detail and its page. `None`
    /// for what is not a refusal of the file: a vector page, a bug.
    #[must_use]
    pub fn refusal(&self) -> Option<Refusal> {
        match self {
            WriteError::Refused(refusal) => Some(refusal.clone()),
            WriteError::OverCap { page, over } => {
                let mut refusal = Refusal::from(*over);
                refusal.page = *page;
                Some(refusal)
            }
            WriteError::VectorPage(_) | WriteError::Bug(_) => None,
        }
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(refusal) = self.refusal() {
            return refusal.fmt(f);
        }
        match self {
            WriteError::VectorPage(page) => write!(f, "page {page} is a vector page"),
            WriteError::Bug(what) => write!(f, "bug: {what}"),
            WriteError::Refused(_) | WriteError::OverCap { .. } => Ok(()),
        }
    }
}

impl std::error::Error for WriteError {}

/// What a picture page's report needs of its PDF page ([`Writer::add_picture_page`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PageFacts {
    /// One a mark, in order.
    pub marks: Vec<MarkFact>,
    /// The text layer: `text_layer`, `words_moved`, `words_skipped`.
    pub text_layer: LayerFact,
    /// The picture as stored in the PDF: the report's `image` (spec 0001 §5).
    pub image: ImageFact,
}

/// A picture page's image as the PDF stores it (spec 0001 §5, `image`): read from its stream
/// before the stream is handed to krilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFact {
    /// Samples a pixel: 3 (red, green, blue) or 1.
    pub components: u8,
    /// Bits a sample: 8, or 1 for a bilevel picture.
    pub bits: u8,
    /// The image stream's bytes (`/FlateDecode`, as written).
    pub stored_bytes: u64,
}

impl ImageFact {
    /// The fact of a stream.
    #[must_use]
    pub fn of(stream: &ImageStream) -> ImageFact {
        let (components, bits) = match stream.format() {
            ImageFormat::Rgb8 => (3, 8),
            ImageFormat::Grey8 => (1, 8),
            ImageFormat::Bilevel => (1, 1),
        };
        ImageFact {
            components,
            bits,
            stored_bytes: stream.bytes().len() as u64,
        }
    }
}

/// A PDF being written. A page that fails takes the writer with it, so no PDF of the pages before it
/// can be made.
///
/// A writer is not `Send` (krilla's document holds an `Rc`): a caller that converts on a worker thread
/// makes the writer on that thread.
///
/// ```no_run
/// # fn f(bytes: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
/// use mdi_convert::container::Document;
/// use mdi_convert::date::{LocalTime, Moment};
/// use mdi_convert::pdf::{Budget, Info, Writer};
/// use mdi_convert::raster::Decoder;
///
/// let doc = Document::parse(bytes)?;
/// let info = Info {
///     created: doc.pages.first().and_then(|p| LocalTime::from_tag(&p.date)),
///     moment: Moment::now(),
///     creator: Some("an archive"),
/// };
/// let mut decoder = Decoder::new(&doc);
/// let mut writer = Writer::new(&info, Budget::new())?;
/// for page in &doc.pages {
///     writer = writer.add_page(page, &mut decoder, |_samples| ())?;
/// }
/// # Ok(
/// writer.finish()?
/// # )
/// # }
/// ```
#[must_use = "a writer makes its PDF in `finish`"]
pub struct Writer {
    pub(super) document: Document,
    pub(super) budget: Budget,
    pub(super) pages: usize,
    /// The fonts drawn so far and their distinct glyph ids, each charged once.
    pub(super) fonts: Fonts,
    /// Whether blend mode Multiply's state is charged: krilla writes one for the whole PDF, so it
    /// is charged once (spec 0001 §8, "distinct opacities, blend and other states").
    pub(super) multiply: bool,
    /// The marks' totals across the file's pages (spec 0001 §8).
    pub(super) marks: marks::Totals,
}

impl Writer {
    /// A PDF without pages. `budget` holds what is already charged to the PDF: nothing, but in a test.
    ///
    /// # Errors
    ///
    /// [`WriteError::OverCap`] when the metadata does not fit `budget`.
    pub fn new(info: &Info<'_>, mut budget: Budget) -> Result<Writer, WriteError> {
        budget
            .charge_bytes(limits::PDF_FRAME_BYTES)
            .map_err(|over| WriteError::OverCap { page: None, over })?;
        Ok(Writer {
            document: new_document(info)?,
            budget,
            pages: 0,
            fonts: Fonts::default(),
            multiply: false,
            marks: marks::Totals::default(),
        })
    }

    /// Adds the next page, of text only: `runs`, each of a font that passed both checks of spec 0001
    /// §3d (or one of our own), so every glyph id is 1 to n − 1 and every number in range. The page,
    /// its content, each font and each distinct glyph are charged first.
    ///
    /// # Errors
    ///
    /// [`WriteError::OverCap`] at a cap of §8; [`WriteError::Bug`] for a page without a size. The writer
    /// is gone.
    pub fn add_text_page(
        mut self,
        width_pt: f64,
        height_pt: f64,
        runs: &[Run],
    ) -> Result<Writer, WriteError> {
        let number = self.pages + 1;
        let size = page_size(width_pt, height_pt)?;
        self.charge_text(runs).map_err(|over| WriteError::OverCap {
            page: Some(number),
            over,
        })?;

        // From here to the page's `finish` nothing may return.
        let mut page = self.document.start_page_with(PageSettings::new(size));
        let mut surface = page.surface();
        draw(&mut surface, runs);
        surface.finish();
        page.finish();

        self.pages = number;
        Ok(self)
    }

    /// Charges a text page: the page, its runs (origin, size and an advance a glyph), and their fonts
    /// and glyphs ([`Writer::charge_runs`]).
    fn charge_text(&mut self, runs: &[Run]) -> Result<(), OverCap> {
        let glyphs: u64 = runs.iter().map(|run| run.len() as u64).sum();
        self.budget.charge_objects(Object::Page, 1)?;
        self.budget.charge_content(Content {
            numbers: (runs.len() as u64).saturating_mul(3).saturating_add(glyphs),
            glyphs,
            runs: runs.len() as u64,
        })?;
        self.charge_runs(runs)
    }

    /// Charges the fonts and glyphs of `runs`, of a text page or a vector page: each new font an
    /// object and its whole rebuilt file in the PDF's estimate, once (the 1025th is refused,
    /// [`Cap::Fonts`](super::Cap::Fonts)), and each new distinct glyph of a font an object; to all sums or none
    /// ([`Fonts::charge`]: a plan on a trial budget, then added).
    pub(super) fn charge_runs<'r>(
        &mut self,
        runs: impl IntoIterator<Item = &'r Run>,
    ) -> Result<(), OverCap> {
        self.fonts.charge(&mut self.budget, runs)
    }

    /// Adds the next page: its picture, decoded and encoded, over the whole of it; no text layer and
    /// no marks. Kept for the tests of the picture; a converter calls [`Writer::add_picture_page`].
    ///
    /// The page is of the document `decoder` is for, and each is added once, in the file's order.
    /// `on_row` is given each row of samples as the PDF has them (see
    /// [`encode_bitmap`](super::encode_bitmap)).
    ///
    /// # Errors
    ///
    /// [`WriteError`]; the rows given to `on_row` are then the caller's to discard. The writer is gone:
    ///
    /// ```compile_fail,E0382
    /// # use mdi_convert::{container::Page, pdf::Writer, raster::Decoder};
    /// # fn f(writer: Writer, page: &Page<'_>, decoder: &mut Decoder<'_>) {
    /// if writer.add_page(page, decoder, |_samples| ()).is_err() {
    ///     let half = writer.finish();
    /// }
    /// # }
    /// ```
    ///
    /// The same lines compile without that second use of `writer`, so it is the only thing the
    /// example above can fail on:
    ///
    /// ```no_run
    /// # use mdi_convert::{container::Page, pdf::Writer, raster::Decoder};
    /// # fn f(writer: Writer, page: &Page<'_>, decoder: &mut Decoder<'_>) {
    /// if writer.add_page(page, decoder, |_samples| ()).is_err() {
    ///     return;
    /// }
    /// # }
    /// ```
    pub fn add_page(
        self,
        page: &Page<'_>,
        decoder: &mut Decoder<'_>,
        on_row: impl FnMut(&[u8]),
    ) -> Result<Writer, WriteError> {
        // No marks, so no note's face is asked for: an empty set of faces does.
        let mut faces = Faces::default();
        self.add_marked_page(page, decoder, &mut faces, on_row, Vec::<Mark>::new)
            .map(|(writer, _, _)| writer)
    }

    /// As [`Writer::add_picture_page`] with no text layer, and the marks' facts alone: kept for the
    /// tests of the marks, which have no layer. A converter calls [`Writer::add_picture_page`].
    ///
    /// # Errors
    ///
    /// As [`Writer::add_picture_page`].
    pub fn add_marked_page<M: AsRef<[Mark]>>(
        self,
        page: &Page<'_>,
        decoder: &mut Decoder<'_>,
        faces: &mut Faces,
        on_row: impl FnMut(&[u8]),
        read: impl FnOnce() -> M,
    ) -> Result<(Writer, Vec<MarkFact>, M), WriteError> {
        self.add_picture_page(page, decoder, faces, on_row, || TextLayer::None, read)
            .map(|(writer, facts, marks)| (writer, facts.marks, marks))
    }

    /// Adds the next picture page, whole: the one call for every page of kind 34720, 34718 or 4
    /// (spec 0001 §3b). Its picture, decoded and encoded, over the whole of it (as
    /// [`Writer::add_page`]); then its invisible text layer (§3b); then its marks, in order (§3b
    /// "Marks").
    ///
    /// `layer` is called once the picture is decoded and encoded (so the layer is not held through
    /// the decode, §8 "never two cases at once"), its words are checked and charged, and the layer
    /// is dropped before `read` is called. Past the page's 64 MiB of content or a cap of the PDF the
    /// layer is dropped (`dropped: work`), never the page; the marks go on from the picture's and
    /// the layer's content. A page whose layer draws no word comes out as one without a layer
    /// (`none`). The layer's words are drawn in `faces`' blank fonts (§3d), the file's.
    ///
    /// `read` gives the marks: one [`MarkFact`] a mark, for the report, and the marks handed back
    /// after them. They are charged and built after the layer and before the page starts, where
    /// `read` is not called inside the page. A mark past a cap of §8 is left out (`work`), never a
    /// refusal. `faces` is the file's, as [`crate::draw::draw_page_with`] takes it: a text note's
    /// Tahoma is looked for there, the embedded one first (spec 0001 §3c).
    ///
    /// ```no_run
    /// # fn f(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    /// use mdi_convert::container::Document;
    /// use mdi_convert::date::Moment;
    /// use mdi_convert::font::Faces;
    /// use mdi_convert::marks::Mark;
    /// use mdi_convert::pdf::{Budget, Info, Writer};
    /// use mdi_convert::raster::Decoder;
    /// use mdi_convert::textlayer::{ModiText, Reader};
    ///
    /// let doc = Document::parse(bytes)?;
    /// let info = Info { created: None, moment: Moment::now(), creator: None };
    /// let (mut decoder, mut faces, mut reader) = (Decoder::new(&doc), Faces::default(), Reader::new());
    /// let mut writer = Writer::new(&info, Budget::new())?;
    /// for page in &doc.pages {
    ///     let mut modi_text = ModiText::Absent;
    ///     let layer = || {
    ///         let text = reader.read_page(page);
    ///         modi_text = text.modi_text;
    ///         text.layer
    ///     };
    ///     let (next, facts, _) =
    ///         writer.add_picture_page(page, &mut decoder, &mut faces, |_| (), layer, Vec::<Mark>::new)?;
    ///     println!("{}", facts.text_layer.state);
    ///     writer = next;
    /// }
    /// # Ok(()) }
    /// ```
    ///
    /// # Errors
    ///
    /// As [`Writer::add_page`]; [`WriteError::Bug`] for a page whose sides or dpi the container
    /// does not make.
    pub fn add_picture_page<M: AsRef<[Mark]>>(
        mut self,
        page: &Page<'_>,
        decoder: &mut Decoder<'_>,
        faces: &mut Faces,
        on_row: impl FnMut(&[u8]),
        layer: impl FnOnce() -> TextLayer,
        read: impl FnOnce() -> M,
    ) -> Result<(Writer, PageFacts, M), WriteError> {
        let number = self.pages + 1;
        if page.kind == PageKind::Vector {
            return Err(WriteError::VectorPage(number));
        }
        let size = page_size(page.width_pt, page.height_pt)?;
        let grid = Grid::of(page);
        if !grid.ok() {
            return Err(WriteError::Bug("a page's pixels or dpi out of range"));
        }
        let (image, image_fact) = self
            .picture(page, decoder, on_row)
            .map_err(|error| WriteError::of_picture(error, number))?;
        let text = layer();
        let (mut words, text_layer, content) = layer::prepare(
            &text,
            grid,
            PICTURE_PAGE.bytes(),
            layer::Writing {
                budget: &mut self.budget,
                fonts: &mut self.fonts,
                faces,
            },
        );
        drop(text);
        let marks = read();
        let (ready, facts) = marks::prepare(
            marks.as_ref(),
            grid,
            content,
            marks::Writing {
                budget: &mut self.budget,
                totals: &mut self.marks,
                multiply: &mut self.multiply,
                fonts: &mut self.fonts,
                faces,
            },
        )
        .map_err(WriteError::Bug)?;

        // From here to the last `finish` nothing may return: krilla panics at a page left half done.
        let mut page = self.document.start_page_with(PageSettings::new(size));
        let mut surface = page.surface();
        surface.draw_image(image, size);
        layer::draw(&mut surface, &mut words, faces);
        marks::draw(&mut surface, &ready);
        surface.finish();
        page.finish();

        self.pages = number;
        let facts = PageFacts {
            marks: facts,
            text_layer,
            image: image_fact,
        };
        Ok((self, facts, marks))
    }

    /// The finished PDF.
    ///
    /// # Errors
    ///
    /// [`WriteError::Bug`] when no page was added (the caller's bug), or when krilla does not make the
    /// PDF.
    pub fn finish(self) -> Result<Vec<u8>, WriteError> {
        if self.pages == 0 {
            // krilla would make a page of its own.
            return Err(WriteError::Bug("a PDF without pages"));
        }
        self.document
            .finish()
            .map_err(|error| WriteError::Bug(kind(&error)))
    }

    /// Charges a page and its picture, then makes the picture; with it, its fact for the report.
    fn picture(
        &mut self,
        page: &Page<'_>,
        decoder: &mut Decoder<'_>,
        on_row: impl FnMut(&[u8]),
    ) -> Result<(Image, ImageFact), EncodeError> {
        // The page's drawn pixels start at 0: a `BLCT` page's shapes, then its marks (§8, "Work").
        self.marks.start_page();
        let drawn = &mut self.marks.drawn;
        let budget = &mut self.budget;
        budget.charge_objects(Object::Page, 1)?;
        budget.charge_objects(Object::Picture, 1)?;
        budget.charge_content(PICTURE_PAGE)?;
        if page.kind != PageKind::Vector {
            // The file's one total of pixels (§8): the page by its tags, before it is decoded.
            budget.charge_pixels(u64::from(page.width) * u64::from(page.height))?;
        }
        let stream = match page.kind {
            PageKind::G4 => encode_bitmap(&decode_g4(page)?, budget, on_row),
            PageKind::Blc => {
                let mut charge = |width: u32, height: u32| {
                    budget
                        .charge_pixels(u64::from(width) * u64::from(height))
                        .map_err(Refusal::from)
                };
                let bitmap = decoder.decode_blc_charging(page, &mut charge, drawn)?;
                encode_bitmap(&bitmap, budget, on_row)
            }
            PageKind::Ptc => encode_ptc(decode_ptc(page)?, budget, on_row),
            PageKind::Vector => Err(EncodeError::Bug("a vector page has no picture")),
        }?;
        let fact = ImageFact::of(&stream);
        Ok((image(stream)?, fact))
    }
}

impl fmt::Debug for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Writer")
            .field("budget", &self.budget)
            .field("pages", &self.pages)
            .finish_non_exhaustive()
    }
}

/// The page's size. The container holds both sides to §8, but a page's fields are public: a caller that
/// changed them is a bug here, and krilla would not look at the sides.
pub(super) fn page_size(width_pt: f64, height_pt: f64) -> Result<Size, WriteError> {
    let sides = limits::MIN_SIDE_POINTS as f64..=limits::MAX_SIDE_POINTS as f64;
    if !sides.contains(&width_pt) || !sides.contains(&height_pt) {
        return Err(WriteError::Bug("a page without a size"));
    }
    Size::from_wh(width_pt as f32, height_pt as f32).ok_or(WriteError::Bug("a page without a size"))
}

/// krilla's picture of a stream, which is moved and never copied.
pub(super) fn image(stream: ImageStream) -> Result<Image, EncodeError> {
    let (width, height) = (stream.width(), stream.height());
    let row = stream.format().row_bytes(width) as u64;
    let (format, row) = match stream.format() {
        // The filter's number stands before each row.
        ImageFormat::Rgb8 => (EncodedFormat::Rgb8, row.saturating_add(1)),
        ImageFormat::Grey8 => (EncodedFormat::Luma8, row.saturating_add(1)),
        ImageFormat::Bilevel => (EncodedFormat::Luma1, row),
    };
    let inflated = row.saturating_mul(u64::from(height));
    Image::from_encoded(stream.into_bytes().into(), width, height, format, inflated)
        .map_err(krilla_refused)
}

/// krilla's image mask of a [`ImageFormat::Bilevel`] stream whose bit 1 paints, moved and never
/// copied.
///
/// # Errors
///
/// As [`image`]; [`EncodeError::Bug`] for a stream of another format.
pub(super) fn stencil(stream: ImageStream) -> Result<Stencil, EncodeError> {
    if stream.format() != ImageFormat::Bilevel {
        return Err(EncodeError::Bug("an image mask of more than one bit"));
    }
    let (width, height) = (stream.width(), stream.height());
    let inflated = (ImageFormat::Bilevel.row_bytes(width) as u64).saturating_mul(u64::from(height));
    Stencil::from_encoded(stream.into_bytes().into(), width, height, inflated)
        .map_err(krilla_refused)
}

/// What krilla's refusal of a picture's stream is here.
fn krilla_refused(error: EncodedImageError) -> EncodeError {
    match error {
        // §8's largest picture is under it (spec 0001 §9).
        EncodedImageError::TooLong => EncodeError::Refused(Refusal::new(
            Code::TooLarge,
            "a picture's stream, at most 2147483647 bytes",
        )),
        _ => EncodeError::Bug("a picture that krilla does not take"),
    }
}

/// krilla's document with the validator, settings and metadata of every PDF this program writes: the
/// real one and the throw-away of a font's proof (spec 0001 §3d) alike.
///
/// # Errors
///
/// [`WriteError::Bug`] when krilla does not take the configuration.
pub(crate) fn new_document(info: &Info<'_>) -> Result<Document, WriteError> {
    let configuration = ConfigurationBuilder::new()
        .set_validator(Validator::A(Archival::A2_U))
        .finish()
        .map_err(|_| WriteError::Bug("krilla's configuration"))?;
    let mut document = Document::new_with(SerializeSettings {
        configuration,
        compress_content_streams: true,
        ascii_compatible: false,
        enable_tagging: false,
        ..SerializeSettings::default()
    });
    document.set_metadata(metadata(info));
    Ok(document)
}

fn metadata(info: &Info<'_>) -> Metadata {
    let moment = date(info.moment.fields()).utc_offset_hour(0);
    let created = info
        .created
        .map_or(moment, |local| date(local.fields()).without_utc_offset());
    let creator = info.creator.unwrap_or_default();
    Metadata::new()
        .creation_date(created)
        .modification_date(moment)
        .creator(
            creator
                .chars()
                .take(limits::MAX_INFO_CHARS)
                .map(unicode::filter)
                .collect(),
        )
        .producer(concat!("mdi-convert ", env!("CARGO_PKG_VERSION")).to_owned())
}

fn date(fields: Fields) -> DateTime {
    DateTime::new(fields.year)
        .month(fields.month)
        .day(fields.day)
        .hour(fields.hour)
        .minute(fields.minute)
        .second(fields.second)
}

/// The kind of krilla's error: its own words can hold a text of the file.
fn kind(error: &KrillaError) -> &'static str {
    match error {
        KrillaError::Font(..) => "krilla: font",
        KrillaError::Validation(_) => "krilla: validation",
        KrillaError::Limit(_) => "krilla: limit",
        KrillaError::Image(..) => "krilla: image",
        _ => "krilla: another error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_krilla_error_is_named_by_its_kind() {
        assert_eq!(kind(&KrillaError::Validation(vec![])), "krilla: validation");
    }
}

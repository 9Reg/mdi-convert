//! The caps of spec 0001 §8 that the readers written so far use. Each is checked before anything
//! is allocated by it.

const KIB: u64 = 1 << 10;
const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Row "Input file": 2 GiB.
pub const MAX_INPUT_BYTES: u64 = 2 * GIB;
/// Row "Pages": 10 000.
pub const MAX_PAGES: usize = 10_000;
/// Row "IFD entries, per page": 1 000.
pub const MAX_IFD_ENTRIES: u16 = 1_000;
/// Row "Resolution (tags 282, 283)": at least 50 dpi.
pub const MIN_DPI: u64 = 50;
/// Row "Resolution (tags 282, 283)": at most 2400 dpi.
pub const MAX_DPI: u64 = 2_400;
/// Row "Page side in the PDF": at least 3 points.
pub const MIN_SIDE_POINTS: u64 = 3;
/// Row "Page side in the PDF": at most 14 400 points.
pub const MAX_SIDE_POINTS: u64 = 14_400;
/// Row "Picture page": 20 000 pixels a side.
pub const MAX_PICTURE_SIDE: u32 = 20_000;
/// Row "Picture page": 120 000 000 pixels.
pub const MAX_PICTURE_PIXELS: u64 = 120_000_000;

/// The cap a picture page of `width` x `height` pixels is past, in words ("side 20001",
/// "pixels 120010000"), or `None`. The one check of both rows, for the container and the decoders.
#[must_use]
pub fn picture_size_error(width: u32, height: u32) -> Option<String> {
    if width > MAX_PICTURE_SIDE || height > MAX_PICTURE_SIDE {
        return Some(format!("side {}", width.max(height)));
    }
    let pixels = u64::from(width) * u64::from(height);
    (pixels > MAX_PICTURE_PIXELS).then(|| format!("pixels {pixels}"))
}
/// Row "`BLCT` atlas image": 4 194 304 columns.
pub const MAX_ATLAS_COLUMNS: u32 = 4_194_304;
/// Row "`BLCT` atlas image": 20 000 rows.
pub const MAX_ATLAS_ROWS: u32 = 20_000;
/// Row "`BLCT` atlas image": 120 000 000 pixels.
pub const MAX_ATLAS_PIXELS: u64 = 120_000_000;
/// Row "`BLCT` marks ...; shapes in an atlas": 65 791, what an index can name.
pub const MAX_ATLAS_SHAPES: usize = 65_791;
/// Row "`BLCT` marks on a page, in a file": 1 000 000 on a page.
pub const MAX_BLCT_PAGE_MARKS: u32 = 1_000_000;
/// Row "`BLCT` marks on a page, in a file": 10 000 000 in a file.
pub const MAX_BLCT_FILE_MARKS: u64 = 10_000_000;
/// Row "`BLCT` one zlib block inflated": 3 bytes for each mark it indexes.
pub const MAX_BLCT_BLOCK_BYTES_PER_MARK: u64 = 3;
/// Row "`BLCT` shape pixels drawn, per page": 16 times the page's pixels.
pub const MAX_DRAWN_PER_PAGE_PIXEL: u64 = 16;
/// Row "`BLCT` shape pixels drawn": a row of a mark costs at least 64, a word of the page (a page narrower than that: its own width).
pub const MIN_DRAWN_ROW_PIXELS: u64 = 64;
/// Row "`BLCT` shape pixels drawn, per file": 20 000 000 000.
pub const MAX_FILE_DRAWN_PIXELS: u64 = 20_000_000_000;
/// Row "34720 component value (1/256 pixel)": saturated to +- 2^28 before it is used.
pub(crate) const PTC_COMPONENT_LIMIT: i32 = 1 << 28;
/// Row "Strip of a picture page": 256 MiB.
pub const MAX_PICTURE_STRIP_BYTES: u64 = 256 * MIB;
/// Row "The whole file": 20 000 000 000 pixels of picture pages, summed over the IFD chain.
pub const MAX_FILE_PIXELS: u64 = 20_000_000_000;
/// Row "Tags 37679, 37681": 16 MiB each.
pub const MAX_TEXT_TAG_BYTES: u64 = 16 * MIB;
/// Row "Tags 37679, 37681, text layer": 16 MiB of 37681 inflated (its head's length, held to it
/// before inflating); past it the layer is dropped (`work`).
pub const MAX_TEXT_INFLATED_BYTES: u64 = 16 * MIB;
/// Row "Tags 37679, 37681, text layer", file: 1 GiB of 37681 inflated, charged by what each stream
/// gave; past it this page's layer and every later one are dropped (`work`).
pub const MAX_FILE_TEXT_INFLATED_BYTES: u64 = GIB;
/// The peak-memory rule, line "the text layer": 8 388 608 words at 32 bytes a word.
pub const TEXT_LAYER_WORD_BYTES: usize = 32;
/// Row "Tag 37686, packed": 7 MiB.
pub const MAX_MARKS_TAG_BYTES: u64 = 7 * MIB;
/// Row "Text of notes drawn, per page": 50 000 characters (each paragraph end one); past it a
/// note's text is not drawn (`drawn` false), nor any later note's of the page. Its built runs, at
/// most 144 bytes a character, hold 7 MiB at the most (the marks' memory row) *(Claude's call)*.
pub const MAX_PAGE_NOTE_CHARS: u64 = 50_000;
/// Row "Over the file: ... note text": 10 000 000 characters; past it a note's text is not drawn,
/// nor any later note's of the file. Only the text: the notes' fills are drawn.
pub const MAX_FILE_NOTE_CHARS: u64 = 10_000_000;
/// Row "Every decode", a mark's picture (JPEG): its decoded bytes, 2 GiB a file, added once all
/// its checks pass, decoded or not (0001 §3c, *Claude's call, mdi-59*); past it only that picture
/// is left out (`work`): the page's other marks, and a later picture that fits, are drawn.
pub const MAX_FILE_MARK_PICTURE_BYTES: u64 = 2 * GIB;
/// Row "Tag 37680 (OLE2)": 7 MiB.
pub const MAX_OLE2_BYTES: u64 = 7 * MIB;
/// Row "Tag 37680 (OLE2)": at most 1024 directory entries.
pub const MAX_OLE2_ENTRIES: u64 = 1_024;
/// Row "Tag 37680 (OLE2)": 109 FAT sectors (the header's list; DIFAT sectors are not read).
pub const MAX_OLE2_FAT_SECTORS: u32 = 109;

/// Row "Inflated EMF, per page": 256 MiB.
pub const MAX_EMF_BYTES: u64 = 256 * MIB;
/// Row "Inflated EMF of all pages": 4 GiB.
pub const MAX_FILE_EMF_BYTES: u64 = 4 * GIB;
/// Row "EMF records, per page": 2 000 000.
pub const MAX_EMF_RECORDS: u64 = 2_000_000;
/// Row "Vector records", total over the file: 20 000 000 records.
pub const MAX_FILE_EMF_RECORDS: u64 = 20_000_000;
/// Row "Vector records": 65 536 points of one record or path (past it the record is unsupported).
pub const MAX_RECORD_POINTS: u64 = 65_536;
/// Row "Vector records": 1 000 000 points a page.
pub const MAX_PAGE_POINTS: u64 = 1_000_000;
/// Row "Vector records", total over the file: 100 000 000 points.
pub const MAX_FILE_POINTS: u64 = 100_000_000;
/// Row "Vector records": 65 536 Dx units of a text record (past it the record is unsupported).
pub const MAX_RECORD_DX: u64 = 65_536;
/// Row "Vector records": 1 000 000 Dx units a page.
pub const MAX_PAGE_DX: u64 = 1_000_000;
/// Row "Saves and objects of a page": 256 saves (past it the record is unsupported).
pub const MAX_SAVES: u32 = 256;
/// Row "Saves and objects of a page": 65 536 objects (past it the record is unsupported).
pub const MAX_LIVE_OBJECTS: u32 = 65_536;
/// Row "Vector records": 1024 rects of a region (past it the record is unsupported).
pub const MAX_REGION_RECTS: u64 = 1_024;
/// Row "Vector records": 100 000 rects of regions a page.
pub const MAX_PAGE_REGION_RECTS: u64 = 100_000;
/// Row "One embedded image of an EMF": 20 000 pixels a side (past it the picture is unsupported).
pub const MAX_EMF_PICTURE_SIDE: u32 = 20_000;
/// Row "One embedded image of an EMF": 256 MiB decoded, channels x 8 bit, 1 bpp as 1 bit.
pub const MAX_EMF_PICTURE_BYTES: u64 = 256 * MIB;
/// Row "Pattern brush (CREATEMONOBRUSH)": a cell of 1024 x 1024 pixels, 1 bpp.
pub const MAX_PATTERN_CELL_SIDE: u32 = 1_024;
// A pattern cell is written in colour, 3 bytes a pixel: always within a picture's bytes as written
// (row "One embedded image of an EMF"), so no cell needs the check.
const _: () = assert!(
    MAX_PATTERN_CELL_SIDE as u64 * MAX_PATTERN_CELL_SIDE as u64 * 3 <= MAX_EMF_PICTURE_BYTES
);
/// Row "Vector records": 128 MiB of drawing list a page, each element counted before it is added
/// (past it the record is unsupported).
pub const MAX_DRAWING_LIST_BYTES: u64 = 128 * MIB;
/// Row "Vector records": 64 MiB of page content by the estimate (past it the record is unsupported).
pub const MAX_PAGE_CONTENT_BYTES: u64 = 64 * MIB;
/// Spec 0001 §3d "Clips": at most 25 clip pieces in force; a 26th marks the clip state over.
pub const MAX_CLIP_PIECES: usize = 25;

/// Row "Bytes of the PDF": 2.5 GiB.
pub const MAX_PDF_BYTES: u64 = 2 * GIB + 512 * MIB;
/// "The peak-memory rule", line \[objects\]: 512 MiB for the objects krilla holds.
pub const MAX_OBJECT_BYTES: u64 = 512 * MIB;
/// Row "Objects of the PDF, by number": 1 000 000. A net: the memory line (512 MiB of objects) refuses
/// first, at 699 048 objects, so no PDF reaches it.
pub const MAX_OBJECTS: u64 = 1_000_000;
/// Row "Fonts given to krilla": 1024 distinct fonts in one PDF.
pub const MAX_FONTS: usize = 1_024;
/// Row "Proof document of a font": 1024 proofs a file.
pub const MAX_PROOFS: usize = 1_024;
/// Row "Document's fonts (tag 37680)", file: 256 MiB of fonts held, a face once.
pub const MAX_FONTS_HELD_BYTES: u64 = 256 * MIB;
/// Row "Check 1 of a font drawn with", file: 100 000 000 points and components, unfolded, over the
/// file's fonts.
pub const MAX_FILE_FONT_WORK: u64 = 100_000_000;
/// Row "Document's fonts", line [fonts] of "The peak-memory rule": a font held counts, beside its
/// rebuilt bytes, check 1's 16 bytes a glyph and the maps' 8.
pub(crate) const FONT_HELD_GLYPH_BYTES: u64 = 16 + 8;
/// Row "Font search (3b)": 4096 faces asked for (name, bold, italic), each once; past it a new one
/// is not searched for. The maps of embedded face names and of substitute lines keep as many
/// answers; a name tag 37680 has is still looked up and kept past it.
pub const MAX_FACE_NAMES: usize = 4_096;

/// "Cost of an object", a page: bytes held, bytes in the PDF, PDF objects (as the next five).
pub(crate) const PAGE_COST: [u64; 3] = [4_096, 1_000, 4];
/// A font.
pub(crate) const FONT_COST: [u64; 3] = [8_192, 2_000, 10];
/// A distinct glyph.
pub(crate) const GLYPH_COST: [u64; 3] = [256, 64, 0];
/// A picture or an image mask.
pub(crate) const PICTURE_COST: [u64; 3] = [3_072, 600, 4];
/// A pattern.
pub(crate) const PATTERN_COST: [u64; 3] = [3_072, 600, 2];
/// A distinct opacity or blend state.
pub(crate) const STATE_COST: [u64; 3] = [3_072, 200, 2];
/// The estimate for what krilla deflates itself: 20 bytes a number and a glyph.
pub(crate) const CONTENT_WORD_BYTES: u64 = 20;
/// The same: 100 bytes an operator run.
pub(crate) const CONTENT_RUN_BYTES: u64 = 100;
/// The same, a soft-masked picture: 4.01 bytes a pixel.
pub(crate) const SOFT_MASKED_BYTES_PER_100_PIXELS: u64 = 401;
/// What every PDF holds whatever its pages (catalogue, Info, XMP, colour profiles): 64 KiB.
pub(crate) const PDF_FRAME_BYTES: u64 = 64 << 10;
/// Row "Info and XMP strings": 1000 characters.
pub(crate) const MAX_INFO_CHARS: usize = 1_000;

/// Bytes of one OLE2 sector (MDI-FORMAT §15: version 3 only).
pub(crate) const SECTOR: u64 = 512;
/// Bytes of one OLE2 mini sector.
pub(crate) const MINI_SECTOR: u64 = 64;
/// Streams of this size and over are in the FAT, below it in the mini stream.
pub(crate) const MINI_CUTOFF: u64 = 4 * KIB;

/// Row "Report JSON": 256 MiB, what the report holds (spec 0001 §8).
pub const MAX_REPORT_BYTES: u64 = 256 * MIB;
/// Row "Report JSON": the room kept for the report's frame, charged when the report is begun: the
/// top-level keys and values outside `pages` and `modi_text_cut`'s numbers (the input's and the
/// PDF's sizes and hashes, `font_search`, `dates`, a refusal's detail). With every number at its
/// largest it is under 600 bytes (a unit test of `report` holds it).
pub const REPORT_FRAME_BYTES: u64 = 1024;
/// Row "Report JSON": 32 bytes more an entry (the `String`, the list's slot).
pub const REPORT_ENTRY_BYTES: u64 = 32;
/// Row "Report JSON": the room kept free for every page's number in `modi_text_cut`, so cutting a
/// `modi_text` never refuses: [`MAX_PAGES`] pages at 32 bytes an entry and 6 for the number and
/// its comma.
pub const MODI_CUT_ROOM: u64 = MAX_PAGES as u64 * (REPORT_ENTRY_BYTES + 6);

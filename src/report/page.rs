//! One page of the report as plain data, and its JSON (spec 0001 §5).
//!
//! No library type is used here: the driver turns its facts into these values, so the report is
//! testable alone. The keys are written in §5's order, every key on every page; a key that does
//! not apply to the page's kind is `null` (lists: empty). A change of key, value set or meaning
//! after the first release bumps `report_version` (plan D10); the tests pin the key lists.

use super::json;

/// The most `fonts` a page lists; the rest are one entry with `emf_name` null (§5).
pub const MAX_FONTS: usize = 256;
/// The most characters of `fonts[].used` (§5).
pub const MAX_USED_CHARS: usize = 128;

/// A rectangle `[left, top, right, bottom]`, right and bottom out.
pub type Area = [i64; 4];

/// An `unsupported` entry of a vector page: one a record type.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeEntry {
    /// The EMF record type; `None` for the types over 128, which share one entry.
    pub record_type: Option<u32>,
    /// Records of the type.
    pub count: u64,
    /// The box of all of them, `None` when it cannot be known.
    pub area: Option<Area>,
}

/// An entry of `unkeyed` or of `marks.unsupported` and `marks.unkeyed`: one a kind or fault name.
///
/// The text note's `embedded-font-missing` is a kind of `marks.unkeyed` (awaiting 9Reg, plan Q2);
/// the driver's grouping puts it there, so this type is the same either way.
#[derive(Debug, Clone, PartialEq)]
pub struct KindEntry {
    /// The kind (§3a's table, §3b's) or the fault name.
    pub kind: String,
    /// How many; `None` for a fault of the whole tag.
    pub count: Option<u64>,
    /// The box of all of them, `None` when it cannot be known.
    pub area: Option<Area>,
}

/// One text note of `marks.notes`.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteReport {
    /// Page pixels, `None` when it cannot be known.
    pub area: Option<Area>,
    /// The text as drawn; `None` when it is not drawn.
    pub text: Option<String>,
    /// The text is in the PDF.
    pub drawn: bool,
    /// `"none"`, `"box"` or `"page"`.
    pub overflow: String,
    /// Only the plain text of the RTF is drawn.
    pub plain: bool,
}

/// The page's `marks` (a page with tag 37686).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarksReport {
    /// Marks in the tag; `None` when the tag could not be read.
    pub count: Option<u64>,
    /// Marks in the PDF.
    pub drawn: u64,
    /// Drawn by a rule no key has checked.
    pub unkeyed: Vec<KindEntry>,
    /// Not drawn, by kind or fault.
    pub unsupported: Vec<KindEntry>,
    /// One a text note, in document order.
    pub notes: Vec<NoteReport>,
}

/// The page's `image` (picture pages).
#[derive(Debug, Clone, PartialEq)]
pub struct ImageReport {
    /// The MDI's strip.
    pub strip_bytes: u64,
    /// As stored in the PDF: 3, or 1.
    pub components: u64,
    /// As stored in the PDF: 8, or 1.
    pub bits: u64,
    /// The PDF's image stream.
    pub stored_bytes: u64,
    /// Lower-case hex SHA-256 of the samples (§5).
    pub pixels_sha256: String,
}

/// The page's `emf` (vector pages).
#[derive(Debug, Clone, PartialEq)]
pub struct EmfReport {
    /// The inflated EMF.
    pub bytes: u64,
    /// Records walked.
    pub records: u64,
    /// Records the header claims.
    pub records_claimed: u64,
    /// The header's device size when it differs from tags 256 and 257, as the header has it
    /// (signed: a hostile header's side may be negative).
    pub device_mismatch: Option<[i64; 2]>,
}

/// One of the page's `fonts`.
#[derive(Debug, Clone, PartialEq)]
pub struct FontReport {
    /// The name the EMF or the note asks for; `None` only in the entry that stands for the cut.
    pub emf_name: Option<String>,
    /// Bold, as asked.
    pub bold: bool,
    /// Italic, as asked.
    pub italic: bool,
    /// `embedded`, `system`, `font-dir`, `substitute` or `none`; `None` in the cut entry.
    pub found: Option<String>,
    /// The full name of the font drawn; `None` for an embedded face, for `none`, and in the cut
    /// entry. Cut at [`MAX_USED_CHARS`] characters.
    pub used: Option<String>,
}

/// Everything the report says of one page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageReport<'a> {
    /// Counted from 1.
    pub page: u64,
    /// `vector`, `ptc`, `ptc-grey`, `blcr`, `blct` or `g4`.
    pub kind: String,
    /// The TIFF compression code.
    pub compression: u64,
    /// Width and height.
    pub pixels: [u64; 2],
    /// Horizontal and vertical.
    pub dpi: [f64; 2],
    /// Degrees.
    pub turn: u64,
    /// `emf`, `none`, `drawn` or `dropped: <reason>`.
    pub text_layer: String,
    /// Words of the layer moved to their line's box.
    pub words_moved: u64,
    /// Words with nothing to draw.
    pub words_skipped: u64,
    /// Picture pages.
    pub image: Option<ImageReport>,
    /// Pages with tag 37686.
    pub marks: Option<MarksReport>,
    /// Vector pages.
    pub emf: Option<EmfReport>,
    /// Vector pages: records skipped as unsupported.
    pub unsupported: Vec<TypeEntry>,
    /// Vector pages: drawn by a rule no key has checked.
    pub unkeyed: Vec<KindEntry>,
    /// Codes without a Unicode letter (the EMF's and the notes' together).
    pub no_unicode: u64,
    /// Glyphs a font lacks (the EMF's and the notes' together).
    pub missing_glyphs: u64,
    /// Drawing records none of whose ink reaches the page.
    pub outside_page: u64,
    /// Vector pages: one entry a text record, `None` for glyph indices without an embedded face.
    pub emf_text: Option<Vec<Option<String>>>,
    /// Tag 37679's text; `None` when absent or unreadable. The report may cut it (§8).
    pub modi_text: Option<&'a str>,
    /// The page's fonts. More than [`MAX_FONTS`] are cut by the report.
    pub fonts: Vec<FontReport>,
    /// The driver already cut the list: the report writes the cut entry.
    pub fonts_cut: bool,
}

/// What [`write`] says of where `emf_text` and `modi_text` go and what the page is charged.
pub(crate) struct Written {
    /// Offset of the four bytes `null` that stand for `emf_text` (written in their place by
    /// [`emf_text`] when the page has it).
    pub emf_at: usize,
    /// Offset of the four bytes `null` that stand for `modi_text`.
    pub modi_at: usize,
    /// Entries charged (§8: each element of the lists, and `modi_text` itself is not in this).
    pub entries: u64,
}

fn opt_str(out: &mut Vec<u8>, s: Option<&str>) {
    match s {
        Some(s) => json::write_str(out, s),
        None => json::null(out),
    }
}

fn opt_u64(out: &mut Vec<u8>, v: Option<u64>) {
    match v {
        Some(v) => json::u64_value(out, v),
        None => json::null(out),
    }
}

fn opt_area(out: &mut Vec<u8>, a: Option<Area>) {
    match a {
        Some(a) => json::array4_i64(out, a),
        None => json::null(out),
    }
}

fn list<T>(out: &mut Vec<u8>, items: &[T], mut each: impl FnMut(&mut Vec<u8>, &T)) {
    out.push(b'[');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        each(out, item);
    }
    out.push(b']');
}

fn kind_entries(out: &mut Vec<u8>, items: &[KindEntry]) {
    list(out, items, |out, e| {
        out.push(b'{');
        json::key(out, "kind");
        json::write_str(out, &e.kind);
        out.push(b',');
        json::key(out, "count");
        opt_u64(out, e.count);
        out.push(b',');
        json::key(out, "area");
        opt_area(out, e.area);
        out.push(b'}');
    });
}

fn font(out: &mut Vec<u8>, f: &FontReport) {
    out.push(b'{');
    json::key(out, "emf_name");
    opt_str(out, f.emf_name.as_deref());
    out.push(b',');
    json::key(out, "bold");
    json::boolean(out, f.bold);
    out.push(b',');
    json::key(out, "italic");
    json::boolean(out, f.italic);
    out.push(b',');
    json::key(out, "found");
    opt_str(out, f.found.as_deref());
    out.push(b',');
    json::key(out, "used");
    match f.used.as_deref() {
        Some(u) => match u.char_indices().nth(MAX_USED_CHARS) {
            Some((end, _)) => json::write_str(out, u.get(..end).unwrap_or(u)),
            None => json::write_str(out, u),
        },
        None => json::null(out),
    }
    out.push(b'}');
}

/// The fonts as written: at most [`MAX_FONTS`], then the cut entry when there are more.
fn fonts_written(p: &PageReport<'_>) -> (Vec<FontReport>, u64) {
    let mut v: Vec<FontReport> = p.fonts.iter().take(MAX_FONTS).cloned().collect();
    if p.fonts.len() > MAX_FONTS || p.fonts_cut {
        v.push(FontReport {
            emf_name: None,
            bold: false,
            italic: false,
            found: None,
            used: None,
        });
    }
    let n = v.len() as u64;
    (v, n)
}

/// Writes the page as a JSON object, `emf_text` and `modi_text` as `null`; says where those `null`s
/// are and how many entries (spec 0001 §8) the page holds besides `modi_text`, the page itself
/// included (each of `emf_text`'s too). The two texts, the page's large parts, are written straight
/// into the report's buffer by its caller (§8, [report]).
pub(crate) fn write(out: &mut Vec<u8>, p: &PageReport<'_>) -> Written {
    let mut entries: u64 = 1;
    out.push(b'{');
    json::key(out, "page");
    json::u64_value(out, p.page);
    out.push(b',');
    json::key(out, "kind");
    json::write_str(out, &p.kind);
    out.push(b',');
    json::key(out, "compression");
    json::u64_value(out, p.compression);
    out.push(b',');
    json::key(out, "pixels");
    out.push(b'[');
    json::u64_value(out, p.pixels[0]);
    out.push(b',');
    json::u64_value(out, p.pixels[1]);
    out.push(b']');
    out.push(b',');
    json::key(out, "dpi");
    out.push(b'[');
    json::f64_value(out, p.dpi[0]);
    out.push(b',');
    json::f64_value(out, p.dpi[1]);
    out.push(b']');
    out.push(b',');
    json::key(out, "turn");
    json::u64_value(out, p.turn);
    out.push(b',');
    json::key(out, "text_layer");
    json::write_str(out, &p.text_layer);
    out.push(b',');
    json::key(out, "words_moved");
    json::u64_value(out, p.words_moved);
    out.push(b',');
    json::key(out, "words_skipped");
    json::u64_value(out, p.words_skipped);
    out.push(b',');
    json::key(out, "image");
    match &p.image {
        Some(i) => {
            out.push(b'{');
            json::key(out, "strip_bytes");
            json::u64_value(out, i.strip_bytes);
            out.push(b',');
            json::key(out, "components");
            json::u64_value(out, i.components);
            out.push(b',');
            json::key(out, "bits");
            json::u64_value(out, i.bits);
            out.push(b',');
            json::key(out, "stored_bytes");
            json::u64_value(out, i.stored_bytes);
            out.push(b',');
            json::key(out, "pixels_sha256");
            json::write_str(out, &i.pixels_sha256);
            out.push(b'}');
        }
        None => json::null(out),
    }
    out.push(b',');
    json::key(out, "marks");
    match &p.marks {
        Some(m) => {
            entries += (m.unkeyed.len() + m.unsupported.len() + m.notes.len()) as u64;
            out.push(b'{');
            json::key(out, "count");
            opt_u64(out, m.count);
            out.push(b',');
            json::key(out, "drawn");
            json::u64_value(out, m.drawn);
            out.push(b',');
            json::key(out, "unkeyed");
            kind_entries(out, &m.unkeyed);
            out.push(b',');
            json::key(out, "unsupported");
            kind_entries(out, &m.unsupported);
            out.push(b',');
            json::key(out, "notes");
            list(out, &m.notes, |out, n| {
                out.push(b'{');
                json::key(out, "area");
                opt_area(out, n.area);
                out.push(b',');
                json::key(out, "text");
                opt_str(out, n.text.as_deref());
                out.push(b',');
                json::key(out, "drawn");
                json::boolean(out, n.drawn);
                out.push(b',');
                json::key(out, "overflow");
                json::write_str(out, &n.overflow);
                out.push(b',');
                json::key(out, "plain");
                json::boolean(out, n.plain);
                out.push(b'}');
            });
            out.push(b'}');
        }
        None => json::null(out),
    }
    out.push(b',');
    json::key(out, "emf");
    match &p.emf {
        Some(e) => {
            out.push(b'{');
            json::key(out, "bytes");
            json::u64_value(out, e.bytes);
            out.push(b',');
            json::key(out, "records");
            json::u64_value(out, e.records);
            out.push(b',');
            json::key(out, "records_claimed");
            json::u64_value(out, e.records_claimed);
            out.push(b',');
            json::key(out, "device_mismatch");
            match e.device_mismatch {
                Some([w, h]) => {
                    out.push(b'[');
                    json::i64_value(out, w);
                    out.push(b',');
                    json::i64_value(out, h);
                    out.push(b']');
                }
                None => json::null(out),
            }
            out.push(b'}');
        }
        None => json::null(out),
    }
    out.push(b',');
    entries += (p.unsupported.len() + p.unkeyed.len()) as u64;
    json::key(out, "unsupported");
    list(out, &p.unsupported, |out, e| {
        out.push(b'{');
        json::key(out, "type");
        opt_u64(out, e.record_type.map(u64::from));
        out.push(b',');
        json::key(out, "count");
        json::u64_value(out, e.count);
        out.push(b',');
        json::key(out, "area");
        opt_area(out, e.area);
        out.push(b'}');
    });
    out.push(b',');
    json::key(out, "unkeyed");
    kind_entries(out, &p.unkeyed);
    out.push(b',');
    json::key(out, "no_unicode");
    json::u64_value(out, p.no_unicode);
    out.push(b',');
    json::key(out, "missing_glyphs");
    json::u64_value(out, p.missing_glyphs);
    out.push(b',');
    json::key(out, "outside_page");
    json::u64_value(out, p.outside_page);
    out.push(b',');
    json::key(out, "emf_text");
    let emf_at = out.len();
    if let Some(t) = &p.emf_text {
        entries += t.len() as u64;
    }
    json::null(out);
    out.push(b',');
    json::key(out, "modi_text");
    let modi_at = out.len();
    json::null(out);
    out.push(b',');
    json::key(out, "fonts");
    let (fonts, n) = fonts_written(p);
    entries += n;
    list(out, &fonts, font);
    out.push(b'}');
    Written {
        emf_at,
        modi_at,
        entries,
    }
}

/// How many bytes [`emf_text`] writes for `t`.
pub(crate) fn emf_text_len(t: &[Option<String>]) -> u64 {
    let items: u64 = t
        .iter()
        .map(|s| s.as_deref().map_or(4, |s| 2 + json::escaped_len(s)))
        .sum();
    // The brackets and a comma between each two.
    items + 2 + (t.len() as u64).saturating_sub(1)
}

/// Writes a page's `emf_text` list, in the place [`write`] left for it.
pub(crate) fn emf_text(out: &mut Vec<u8>, t: &[Option<String>]) {
    list(out, t, |out, s| opt_str(out, s.as_deref()));
}

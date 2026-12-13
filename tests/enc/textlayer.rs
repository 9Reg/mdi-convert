//! Encoders for made-up text tags (MDI-FORMAT §4), written from the spec, not from the reader:
//! tag 37679's value, and tag 37681's inflated body and its 20-byte head around zlib. No real data:
//! every text and box here is invented.

use std::ops::Range;

/// §4: the OCR version, with the tail.
pub const VERSION_OCR: u32 = 0x0101_0003;
/// §4: the printer driver's version.
pub const VERSION_PRINTER: u32 = 0x0100_0002;

/// A box of §4: inclusive pixels x0, y0, x1, y1 (x1 = x0 + the width field).
pub type Box4 = [i64; 4];

/// Tag 37679's value: u16 1, u32 length (the text and its NUL), the text, the NUL.
pub fn text_value(text: &str) -> Vec<u8> {
    let mut v = 1u16.to_le_bytes().to_vec();
    v.extend((text.len() as u32 + 1).to_le_bytes());
    v.extend(text.as_bytes());
    v.push(0);
    v
}

/// The words of a text (§4: runs of space, LF, CR separate them), with the line of each.
pub fn words_of(text: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    let mut line = 0;
    let mut cur = String::new();
    for c in text.chars() {
        if c == ' ' || c == '\n' || c == '\r' {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), line));
            }
            if c == '\n' {
                line += 1;
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push((cur, line));
    }
    out
}

/// The zone of each line of a text: the CR before the LF that ends it.
pub fn line_zones(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut cr = 0;
    for c in text.chars() {
        match c {
            '\r' => cr += 1,
            '\n' => out.push(cr),
            _ => {}
        }
    }
    out
}

/// A box column of §4: n × (i16 gap, u16 width), then n × (i16 gap, u16 height); each gap from the
/// previous box's far edge (the first from 0).
pub fn column(boxes: &[Box4]) -> Vec<u8> {
    let mut v = Vec::new();
    for axis in [0, 1] {
        let mut pos = 0i64;
        for b in boxes {
            let (a, z) = (b[axis], b[axis + 2]);
            v.extend(i16::try_from(a - pos).expect("gap fits i16").to_le_bytes());
            v.extend(u16::try_from(z - a).expect("size fits u16").to_le_bytes());
            pos = z;
        }
    }
    v
}

/// The union of boxes (none: `None`).
pub fn union(bs: &[Box4]) -> Option<Box4> {
    let mut it = bs.iter();
    let mut u = *it.next()?;
    for b in it {
        u = [
            u[0].min(b[0]),
            u[1].min(b[1]),
            u[2].max(b[2]),
            u[3].max(b[3]),
        ];
    }
    Some(u)
}

/// Every field of an inflated 37681, to be changed by a test before [`Body::bytes`]. The fields
/// the reader does not judge (§4: language, bounds, rotation, dpi, paragraphs, confidences, the
/// zones' and lines' dwords, font sizes and indices, hyphen, font-measure, object and word records)
/// are fields too, so a test can vary them.
#[derive(Debug, Clone)]
pub struct Body {
    pub version: u32,
    /// Dwords 1, 3 and 17: 64, 63, 40.
    pub constants: [u32; 3],
    /// Dword 2 (§4: 1033, 1031 measured).
    pub language: u32,
    /// Dwords 4 to 7.
    pub bounds: [u32; 4],
    /// Dword 8 (§4: 0, 90, 180, 270; not applied).
    pub rotation: u32,
    /// Dwords 9 and 10.
    pub dpi: [u32; 2],
    pub matrix: [f32; 6],
    pub chars: u32,
    pub words: u32,
    pub lines: u32,
    /// The four zero dwords after C and W.
    pub zeros: [u32; 4],
    /// Paragraphs and the mean confidence (dwords 25, 26).
    pub paragraphs: u32,
    pub confidence: u32,
    /// Font sizes; each with its u32 0 (`font_zero`).
    pub fonts: Vec<u16>,
    pub font_zero: u32,
    pub zone_boxes: Vec<Box4>,
    /// Each zone's u8 and two u32 (§4: 0, and 1 and 1 measured).
    pub zone_rotation: u8,
    pub zone_dwords: [u32; 2],
    pub line_boxes: Vec<Box4>,
    /// Each line's u32 (0 measured).
    pub line_dword: u32,
    pub word_boxes: Vec<Box4>,
    /// Each word's confidence, each character's confidence and font index.
    pub word_confidence: u8,
    pub char_confidence: u8,
    pub char_font: u8,
    /// Hyphenation records of the tail: 8 u32 each.
    pub hyphens: Vec<[u32; 8]>,
    /// The tail's repeated n (`None`: the fonts' count).
    pub fonts_again: Option<u32>,
    /// The tail's index of font i (`None`: i).
    pub font_index: Option<u16>,
    /// Each font measure's 28 bytes.
    pub font_measure: [u8; 28],
    /// Pictures, tables, cells of the tail, and the byte their records are filled with.
    pub objects: [u16; 3],
    pub object_fill: u8,
    /// The tail's repeated W (`None`: W).
    pub words_again: Option<u16>,
    /// Each word's 16-byte record of the tail.
    pub word_record: [u8; 16],
    /// The tail's last bytes.
    pub end: Vec<u8>,
}

impl Body {
    /// A body for `text` of version OCR: words 40 × 20 pixels (fields; 41 × 21 pixels), 50 apart,
    /// lines 30 apart from (10, 10), each line box the union of its words, one zone box a CR, each
    /// the union of all the lines (or, with no line, a box at (10, 10)), one font.
    pub fn new(text: &str) -> Body {
        let words = words_of(text);
        let lines = text.matches('\n').count();
        let zones = text.matches('\r').count();
        let mut word_boxes = Vec::new();
        let mut k = 0;
        let mut last = u32::MAX;
        for (_, line) in &words {
            if *line != last {
                k = 0;
                last = *line;
            }
            let (x, y) = (10 + 50 * k, 10 + 30 * i64::from(*line));
            word_boxes.push([x, y, x + 40, y + 20]);
            k += 1;
        }
        let line_boxes: Vec<Box4> = (0..lines as u32)
            .map(|l| {
                let of: Vec<Box4> = words
                    .iter()
                    .zip(&word_boxes)
                    .filter(|((_, wl), _)| *wl == l)
                    .map(|(_, b)| *b)
                    .collect();
                union(&of).unwrap_or_else(|| {
                    let y = 10 + 30 * i64::from(l);
                    [10, y, 50, y + 20]
                })
            })
            .collect();
        let zone_boxes = vec![union(&line_boxes).unwrap_or([10, 10, 50, 30]); zones];
        Body {
            version: VERSION_OCR,
            constants: [64, 63, 40],
            language: 1033,
            bounds: [10, 10, 500, 500],
            rotation: 0,
            dpi: [300, 300],
            matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            chars: words.iter().map(|(w, _)| w.chars().count() as u32).sum(),
            words: words.len() as u32,
            lines: lines as u32,
            zeros: [0; 4],
            paragraphs: 1,
            confidence: 900,
            fonts: vec![10],
            font_zero: 0,
            zone_boxes,
            zone_rotation: 0,
            zone_dwords: [1, 1],
            line_boxes,
            line_dword: 0,
            word_boxes,
            word_confidence: 90,
            char_confidence: 80,
            char_font: 0,
            hyphens: Vec::new(),
            fonts_again: None,
            font_index: None,
            font_measure: [0; 28],
            objects: [0; 3],
            object_fill: 0,
            words_again: None,
            word_record: [0; 16],
            end: vec![0; 4],
        }
    }

    /// Each zone box the union of its own lines (a zone of no line keeps its box): boxes that
    /// differ but share the lines' union, as on a real page of 2 zones or more.
    pub fn distinct_zones(&mut self, text: &str) {
        let zones = line_zones(text);
        for (z, b) in self.zone_boxes.iter_mut().enumerate() {
            let of: Vec<Box4> = zones
                .iter()
                .zip(&self.line_boxes)
                .filter(|(lz, _)| **lz == z)
                .map(|(_, b)| *b)
                .collect();
            if let Some(u) = union(&of) {
                *b = u;
            }
        }
    }

    /// The inflated bytes.
    pub fn bytes(&self) -> Vec<u8> {
        self.encode().0
    }

    /// The inflated bytes, and the ranges of the fields the reader does not judge (a change there
    /// must give the same layer).
    pub fn encode(&self) -> (Vec<u8>, Vec<Range<usize>>) {
        let mut v = Vec::new();
        let mut free = Vec::new();
        let u = |v: &mut Vec<u8>, x: u32| v.extend(x.to_le_bytes());
        // `f` writes a field the reader does not judge, and marks it.
        let mut f = |v: &mut Vec<u8>, bytes: &[u8]| {
            let at = v.len();
            v.extend(bytes);
            free.push(at..v.len());
        };
        u(&mut v, self.version);
        u(&mut v, self.constants[0]);
        f(&mut v, &self.language.to_le_bytes());
        u(&mut v, self.constants[1]);
        let mut head = Vec::new();
        for b in self.bounds.iter().chain([&self.rotation]).chain(&self.dpi) {
            head.extend(b.to_le_bytes());
        }
        f(&mut v, &head);
        for m in self.matrix {
            v.extend(m.to_le_bytes());
        }
        u(&mut v, self.constants[2]);
        u(&mut v, self.chars);
        u(&mut v, self.zeros[0]);
        u(&mut v, self.zeros[1]);
        u(&mut v, self.words);
        u(&mut v, self.zeros[2]);
        u(&mut v, self.zeros[3]);
        u(&mut v, self.lines);
        let mut pc = self.paragraphs.to_le_bytes().to_vec();
        pc.extend(self.confidence.to_le_bytes());
        f(&mut v, &pc);
        assert_eq!(v.len(), 108);
        v.extend((self.fonts.len() as u16).to_le_bytes());
        for &size in &self.fonts {
            f(&mut v, &size.to_le_bytes());
            u(&mut v, self.font_zero);
        }
        let k = self.zone_boxes.len();
        v.extend(column(&self.zone_boxes));
        let mut z = vec![self.zone_rotation; k];
        for _ in 0..k {
            z.extend(self.zone_dwords[0].to_le_bytes());
        }
        for _ in 0..k {
            z.extend(self.zone_dwords[1].to_le_bytes());
        }
        f(&mut v, &z);
        v.extend(column(&self.line_boxes));
        let l: Vec<u8> = self
            .line_boxes
            .iter()
            .flat_map(|_| self.line_dword.to_le_bytes())
            .collect();
        f(&mut v, &l);
        v.extend(column(&self.word_boxes));
        let c = self.chars as usize;
        let mut conf = vec![self.word_confidence; self.word_boxes.len()];
        conf.extend(std::iter::repeat_n(self.char_confidence, c));
        conf.extend(std::iter::repeat_n(self.char_font, c));
        f(&mut v, &conf);
        if self.version == VERSION_PRINTER {
            return (v, free);
        }
        v.extend((self.hyphens.len() as u16).to_le_bytes());
        let h: Vec<u8> = self
            .hyphens
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        f(&mut v, &h);
        u(&mut v, self.fonts_again.unwrap_or(self.fonts.len() as u32));
        for i in 0..self.fonts.len() as u16 {
            if i > 0 {
                v.extend(self.font_index.unwrap_or(i).to_le_bytes());
            }
            f(&mut v, &self.font_measure);
        }
        for (n, each) in self.objects.iter().zip([16, 32, 16]) {
            v.extend(n.to_le_bytes());
            f(&mut v, &vec![self.object_fill; usize::from(*n) * each]);
        }
        let w = self.words_again.unwrap_or(self.words as u16);
        v.extend(w.to_le_bytes());
        for _ in &self.word_boxes {
            f(&mut v, &self.word_record);
        }
        f(&mut v, &self.end);
        (v, free)
    }

    /// The tag's value: head `2, length, 1, ffffffff, 0` and the zlib stream.
    pub fn tag(&self) -> Vec<u8> {
        crate::enc::marks::tag(&self.bytes())
    }
}

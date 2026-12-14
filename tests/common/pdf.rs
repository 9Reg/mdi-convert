//! Just enough of a PDF reader to look at what krilla wrote (found through its cross-reference table),
//! and a made-up TrueType font. Each test binary takes what it needs.
#![allow(dead_code)]

use std::io::Read;
use std::str::FromStr;

use flate2::read::ZlibDecoder;

/// One indirect object: its text with white space taken out where it means nothing, and its stream.
pub struct Object {
    pub dict: String,
    pub stream: Vec<u8>,
}

impl Object {
    /// The value of the first `key` (with its slash), or nothing.
    pub fn get(&self, key: &str) -> &str {
        let Some(at) = self.dict.find(key) else {
            return "";
        };
        let v = self.dict[at + key.len()..].trim_start();
        let close = |open: char, end: char| {
            let mut depth = 0i32;
            let i = v.find(|c| {
                depth += (c == open) as i32 - (c == end) as i32;
                depth == 0
            });
            let i = i.unwrap();
            // ">>" is two characters.
            &v[..(i + 1)]
        };
        match v.as_bytes()[0] {
            b'[' => close('[', ']'),
            b'(' => close('(', ')'),
            b'<' => close('<', '>'),
            b'/' => &v[..1 + v[1..].find(['/', '>']).unwrap()],
            _ => &v[..v.find(['/', '>']).unwrap()],
        }
    }
}

pub struct Pdf(pub Vec<Object>);

impl Pdf {
    pub fn parse(bytes: Vec<u8>) -> Pdf {
        let find = |from: usize, what: &[u8]| {
            let i = bytes[from..].windows(what.len()).position(|w| w == what);
            from + i.unwrap()
        };
        let line = |at: usize| std::str::from_utf8(&bytes[at..at + 20]).unwrap();
        let tail = bytes.len() - 40;
        let at = find(tail, b"startxref\n") + 10;
        let end = find(at, b"\n");
        let mut at: usize = std::str::from_utf8(&bytes[at..end])
            .unwrap()
            .parse()
            .unwrap();
        assert!(bytes[at..].starts_with(b"xref\n0 "));
        at = find(at + 5, b"\n") + 1;
        let mut objects = vec![];
        while !bytes[at..].starts_with(b"trailer") {
            let entry = line(at);
            at += 20;
            if entry.as_bytes()[17] != b'n' {
                continue;
            }
            let start = find(entry[..10].parse().unwrap(), b" obj\n") + 5;
            let end = find(start, b"endobj");
            // Any "endobj" inside a stream comes after the word "stream".
            let body = (start..end).find(|&i| bytes[i..].starts_with(b"\nstream\n"));
            let text = String::from_utf8_lossy(&bytes[start..body.unwrap_or(end)]);
            let mut dict = text.split_whitespace().collect::<Vec<_>>().join(" ");
            for c in ["/", "<<", ">>", "[", "]", "(", ")"] {
                dict = dict.replace(&format!(" {c}"), c);
                if c != "/" {
                    dict = dict.replace(&format!("{c} "), c);
                }
            }
            let mut o = Object {
                dict,
                stream: vec![],
            };
            if let Some(b) = body {
                let len: usize = o.get("/Length").parse().unwrap();
                o.stream = bytes[b + 8..b + 8 + len].to_vec();
            }
            objects.push(o);
        }
        Pdf(objects)
    }

    /// The objects whose dictionary has this text.
    pub fn having(&self, text: &str) -> Vec<&Object> {
        self.0.iter().filter(|o| o.dict.contains(text)).collect()
    }

    pub fn only(&self, text: &str) -> &Object {
        let all = self.having(text);
        assert_eq!(all.len(), 1, "objects with {text}");
        all[0]
    }

    /// The object of a reference ("12 0 R").
    pub fn at(&self, reference: &str) -> &Object {
        let n: usize = reference.split(' ').next().unwrap().parse().unwrap();
        // krilla numbers its objects from 1 without a gap.
        &self.0[n - 1]
    }

    /// The pages, in the order of the page tree.
    pub fn pages(&self) -> Vec<&Object> {
        let tree = self.only("/Type/Pages");
        let kids: Vec<&Object> = tree.get("/Kids")[1..]
            .split_inclusive(" 0 R")
            .filter(|kid| kid.ends_with(" 0 R"))
            .map(|kid| self.at(kid.trim()))
            .collect();
        assert_eq!(kids.len(), self.having("/Type/Page/").len(), "pages");
        kids
    }

    /// The content of a page, as it is in the file (deflated, or not).
    pub fn content_of(&self, page: &Object) -> &Object {
        self.at(page.get("/Contents"))
    }

    /// The content of the only page (written uncompressed, so it has a length and no more).
    pub fn content(&self) -> String {
        let page = self.only("/Type/Page/");
        String::from_utf8(self.content_of(page).stream.clone()).unwrap()
    }
}

// ---- the pictures of a PDF of picture pages ----

pub fn inflate(stream: &[u8]) -> Vec<u8> {
    let (mut out, mut reader) = (vec![], ZlibDecoder::new(stream));
    reader.read_to_end(&mut out).unwrap();
    assert_eq!(reader.total_in(), stream.len() as u64, "bytes after it");
    out
}

/// The entry's numbers: `[0 0 9.6 7.2]`.
fn numbers<N: FromStr>(list: &str) -> Vec<N> {
    list.trim_matches(['[', ']'])
        .split_whitespace()
        .map(|n| n.parse().ok().expect("a number"))
        .collect()
}

/// The sides of a page.
pub fn sides(page: &Object) -> (f32, f32) {
    let media: Vec<f32> = numbers(page.get("/MediaBox"));
    assert_eq!((media.len(), media[0], media[1]), (4, 0.0, 0.0));
    (media[2], media[3])
}

/// The image of a page, which draws it and nothing else, over exactly the whole of it.
pub fn image_of<'a>(pdf: &'a Pdf, page: &Object) -> &'a Object {
    let content = String::from_utf8(inflate(&pdf.content_of(page).stream)).unwrap();
    let content = content.replace('/', " /");
    let (mut stack, mut ctm) = (vec![], [1.0f64, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let (mut operands, mut drawn) = (vec![], vec![]);
    for word in content.split_whitespace() {
        match word {
            "q" => stack.push(ctm),
            "Q" => ctm = stack.pop().expect("a q for the Q"),
            "cm" => {
                let m: Vec<f64> = operands
                    .drain(..)
                    .map(|n: &str| n.parse().unwrap())
                    .collect();
                assert_eq!(m.len(), 6);
                let c = ctm;
                ctm = [
                    m[0] * c[0] + m[1] * c[2],
                    m[0] * c[1] + m[1] * c[3],
                    m[2] * c[0] + m[3] * c[2],
                    m[2] * c[1] + m[3] * c[3],
                    m[4] * c[0] + m[5] * c[2] + c[4],
                    m[4] * c[1] + m[5] * c[3] + c[5],
                ];
            }
            "Do" => drawn.push((operands.pop().unwrap(), ctm)),
            operand => {
                // No other operator: no clip, no colour, no path.
                assert!(
                    operand.starts_with('/') || operand.parse::<f64>().is_ok(),
                    "{operand}"
                );
                operands.push(operand);
            }
        }
    }
    assert!(stack.is_empty() && operands.is_empty(), "{content}");
    let [(name, ctm)] = drawn[..] else {
        panic!("images drawn: {}", drawn.len())
    };
    let media: Vec<f64> = numbers(page.get("/MediaBox"));
    assert_eq!(ctm, [media[2], 0.0, 0.0, media[3], 0.0, 0.0], "{content}");
    let names = pdf.at(page.get("/Resources")).get("/XObject");
    assert_eq!(names.matches(" 0 R").count(), 1, "{names}");
    pdf.at(names[2..].strip_prefix(name).unwrap().trim())
}

/// The picture of a picture page, among what else the page draws (a text layer, marks and their
/// pictures): the first image drawn over exactly the whole page (spec 0001 §3b: the image, then
/// the layer, then the marks). Operators other than `q`, `Q`, `cm` and `Do` are passed over.
pub fn page_image_of<'a>(pdf: &'a Pdf, page: &Object) -> &'a Object {
    let content = String::from_utf8_lossy(&inflate(&pdf.content_of(page).stream)).into_owned();
    let content = content.replace('/', " /");
    let media: Vec<f64> = numbers(page.get("/MediaBox"));
    let whole = [media[2], 0.0, 0.0, media[3], 0.0, 0.0];
    let (mut stack, mut ctm) = (vec![], [1.0f64, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let mut operands: Vec<&str> = vec![];
    let mut name = None;
    for word in content.split_whitespace() {
        match word {
            "q" => stack.push(ctm),
            "Q" => ctm = stack.pop().expect("a q for the Q"),
            "cm" => {
                let m: Vec<f64> = operands[operands.len() - 6..]
                    .iter()
                    .map(|n| n.parse().unwrap())
                    .collect();
                let c = ctm;
                ctm = [
                    m[0] * c[0] + m[1] * c[2],
                    m[0] * c[1] + m[1] * c[3],
                    m[2] * c[0] + m[3] * c[2],
                    m[2] * c[1] + m[3] * c[3],
                    m[4] * c[0] + m[5] * c[2] + c[4],
                    m[4] * c[1] + m[5] * c[3] + c[5],
                ];
            }
            "Do" if ctm == whole => {
                name = operands.last().copied();
                break;
            }
            _ if word.starts_with('/') || word.parse::<f64>().is_ok() => {
                operands.push(word);
                continue;
            }
            _ => {}
        }
        operands.clear();
    }
    let name = name.unwrap_or_else(|| panic!("no image over the whole page: {content}"));
    let names = pdf.at(page.get("/Resources")).get("/XObject");
    let reference = names
        .trim_start_matches("<<")
        .trim_end_matches(">>")
        .split('/')
        .find_map(|entry| {
            let (key, rest) = entry.split_once(' ')?;
            (key == &name[1..]).then_some(rest.trim())
        })
        .unwrap_or_else(|| panic!("{name} not in {names}"));
    pdf.at(reference)
}

/// What an image's dictionary says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub colours: u32,
    pub bits: u32,
}

/// Reads an image by what its dictionary says, its samples a row at a time; the stream ends with them.
pub fn read_image(pdf: &Pdf, image: &Object, mut on_row: impl FnMut(&[u8])) -> Shape {
    let number = |key: &str| -> u32 { image.get(key).parse().unwrap() };
    assert!(!image.dict.contains("/Interpolate"), "{}", image.dict);
    assert!(!image.dict.contains("Mask"), "{}", image.dict);
    assert!(!image.dict.contains("/Decode["), "{}", image.dict);
    assert_eq!(image.get("/Filter"), "/FlateDecode");
    let space = &pdf.at(image.get("/ColorSpace")).dict;
    let profile = pdf.at(space.strip_prefix("[/ICCBased ").expect("ICCBased"));
    let shape = Shape {
        width: number("/Width"),
        height: number("/Height"),
        colours: profile.get("/N").parse().unwrap(),
        bits: number("/BitsPerComponent"),
    };
    let (width, colours) = (shape.width, shape.colours);
    let mut reader = ZlibDecoder::new(&image.stream[..]);
    match (shape.bits, colours) {
        (1, 1) => {
            assert!(!image.dict.contains("/DecodeParms"), "{}", image.dict);
            let mut row = vec![0; width.div_ceil(8) as usize];
            for _ in 0..shape.height {
                reader.read_exact(&mut row).unwrap();
                on_row(&row);
            }
        }
        (8, _) => {
            let parms = image.get("/DecodeParms");
            for part in [
                "/Predictor 15".to_owned(),
                format!("/Colors {colours}"),
                format!("/Columns {width}"),
            ] {
                assert!(parms.contains(&part), "{parms}");
            }
            let (row, pixel) = ((width * colours) as usize, colours as usize);
            let (mut line, mut above, mut now) = (vec![0; 1 + row], vec![0; row], vec![0; row]);
            for _ in 0..shape.height {
                reader.read_exact(&mut line).unwrap();
                unfilter(line[0], &line[1..], &above, &mut now, pixel);
                on_row(&now);
                std::mem::swap(&mut above, &mut now);
            }
        }
        (bits, _) => panic!("{bits} bits, {colours} colours"),
    }
    assert_eq!(reader.read(&mut [0]).unwrap(), 0, "more rows");
    let held = image.stream.len() as u64;
    assert_eq!(reader.total_in(), held, "bytes after it");
    shape
}

/// A PNG row filter undone (PNG §9.2).
pub fn unfilter(filter: u8, line: &[u8], above: &[u8], now: &mut [u8], pixel: usize) {
    for x in 0..line.len() {
        let (a, c) = match x.checked_sub(pixel) {
            Some(left) => (now[left], above[left]),
            None => (0, 0),
        };
        let (a, b, c) = (i32::from(a), i32::from(above[x]), i32::from(c));
        let p = a + b - c;
        let guess = match filter {
            0 => 0,
            1 => a,
            2 => b,
            3 => (a + b) / 2,
            4 => [a, b, c].into_iter().min_by_key(|v| (p - v).abs()).unwrap(),
            n => panic!("filter {n}"),
        };
        now[x] = line[x].wrapping_add(guess as u8);
    }
}

/// A TrueType font of `glyphs` glyphs, each a square with `noise` bytes of instructions.
pub fn ttf(glyphs: u16, noise: u16, units_per_em: u16, name: &str) -> Vec<u8> {
    let be = |v: &[u16]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let mut state = 1u32;
    let (mut glyf, mut loca) = (vec![], vec![0, 0, 0, 0]);
    for _ in 0..glyphs {
        // One contour of four points, 0 to 500 both ways.
        glyf.extend(be(&[1, 0, 0, 500, 500, 3, noise]));
        for _ in 0..noise {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            glyf.push(state as u8);
        }
        glyf.extend([1; 4]); // on the curve, two bytes a coordinate
        glyf.extend(be(&[0, 500, 0, 65036, 0, 0, 500, 0]));
        glyf.resize(glyf.len().next_multiple_of(4), 0);
        loca.extend((glyf.len() as u32).to_be_bytes());
    }
    let head = be(&[
        1,
        0,
        1,
        0,
        0,
        0,
        0x5f0f,
        0x3cf5,
        0,
        units_per_em,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        500,
        500,
        0,
        8,
        2,
        1,
        0,
    ]);
    let mut maxp = be(&[1, 0, glyphs, 4, 1]);
    maxp.resize(32, 0);
    let mut hhea = be(&[1, 0, 800, 65336, 0, 500]);
    hhea.resize(34, 0);
    hhea.extend(be(&[glyphs]));
    let hmtx = be(&[500, 0]).repeat(glyphs as usize);
    let text: Vec<u16> = name.encode_utf16().collect();
    let mut names = be(&[0, 1, 18, 3, 1, 0x409, 6, 2 * text.len() as u16, 0]);
    names.extend(be(&text));
    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
        (b"name", names),
    ];
    let mut out = be(&[1, 0, 7, 64, 2, 48]);
    let mut at = 12 + 16 * tables.len();
    for (tag, t) in &tables {
        out.extend(*tag);
        for v in [0, at as u32, t.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        at += t.len().next_multiple_of(4);
    }
    for (_, t) in tables {
        out.extend(t);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

/// A PDF of this program with what depends on the program's version taken out, so a test can pin
/// the bytes of the writer without moving at every release. Four things carry the version, and
/// only these are changed: the Producer (in the Info and in the XMP, `mdi-convert <version>`), the
/// document's id (a hash of the bytes, so it moves with the Producer; the same 24 characters in the
/// trailer and twice in the XMP), and the numbers that count the bytes after the Producer (the
/// xref offsets, `startxref` and the XMP's `/Length`). Each is replaced by a fixed text; every other
/// byte stays, so a change of the writer still changes the result.
pub fn versionless(bytes: &[u8]) -> Vec<u8> {
    fn replace(b: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i..].starts_with(from) {
                out.extend_from_slice(to);
                i += from.len();
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        out
    }
    let find = |b: &[u8], what: &[u8]| b.windows(what.len()).position(|w| w == what);
    let mut b = bytes.to_vec();
    // The id: 24 characters of base64 in the trailer's `/ID[(...)(...)]`.
    let at = find(&b, b"/ID[(").expect("an /ID") + 5;
    let id = b[at..at + 24].to_vec();
    b = replace(&b, &id, &[b'I'; 24]);
    // The Producer's version, up to the `)` or `<` that ends it.
    b = replace_producer(&b, b"mdi-convert ");
    // The xref lines `oooooooooo ggggg n`, `startxref`, and the XMP's `/Length`.
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let line_end = b[i..]
            .iter()
            .position(|c| *c == b'\n')
            .map_or(b.len(), |p| i + p + 1);
        let line = &b[i..line_end];
        let is_xref = line.len() == 20
            && line[..10].iter().all(u8::is_ascii_digit)
            && line[10] == b' '
            && line[17] == b'n';
        if is_xref {
            out.extend_from_slice(b"0000000000");
            out.extend_from_slice(&line[10..]);
        } else if out.ends_with(b"startxref\n") {
            out.extend_from_slice(b"0\n");
        } else {
            out.extend_from_slice(line);
        }
        i = line_end;
    }
    // `/Length` of the stream that opens with the XMP packet.
    if let Some(x) = find(&out, b"<?xpacket")
        && let Some(l) = out[..x].windows(8).rposition(|w| w == b"/Length ")
    {
        let from = l + 8;
        let digits = out[from..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        out.splice(from..from + digits, *b"0");
    }
    out
}

/// Every `name` followed by a version of `b`, with the version (any bytes up to the `)` or `<`
/// that ends it: `0.1.1`, `0.1.10`, `0.2.0-rc.1`) replaced by `V`.
fn replace_producer(b: &[u8], name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(name) {
            out.extend_from_slice(name);
            out.push(b'V');
            i += name.len();
            while i < b.len() && !matches!(b[i], b')' | b'<' | b'\n') {
                i += 1;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

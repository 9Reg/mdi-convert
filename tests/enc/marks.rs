//! Encoders for made-up marks (tag 37686, MDI-FORMAT §13), written from the spec, not from the
//! reader: the 20-byte header and zlib of §13.1 around a compound file (§15) whose one stream is
//! the `InkStream`, the XML of §13.2, and ISF streams of §13.3. No real data: every stroke, box and
//! byte here is invented.

/// §13.1: the `InkStream`'s bytes 0-7.
pub const PREFIX: [u8; 8] = [0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x50];
/// §13.1: bytes 16-23.
pub const MARKER: [u8; 8] = [0x01, 0x20, 0x01, 0x00, 0x78, 0x56, 0x34, 0x12];
/// §13.1: what follows the XML.
pub const TAIL: [u8; 5] = [0x00, 0x00, 0x00, 0xff, 0xff];
/// §13.2: the root's namespace.
pub const NAMESPACE: &str = "urn:schemas-microsoft-com:modi:richink";
/// §13.2: the kinds' GUIDs.
pub const GUID_INK: &str = "{ABD96A7B-942D-41F2-9402-8B6728324524}";
pub const GUID_TEXT: &str = "{29C4CC4F-5A37-4D53-9FE4-F74731B2D444}";
pub const GUID_PICTURE: &str = "{A201ECB0-0C0A-4C81-84E4-D82614E2ACBA}";

// ---------------------------------------------------------------- 13.1 container

/// The `InkStream` around `xml`: prefix, a made-up FILETIME, marker, length, XML, tail.
pub fn ink_stream(xml: &[u8]) -> Vec<u8> {
    let mut s = PREFIX.to_vec();
    s.extend([0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    s.extend(MARKER);
    s.extend((xml.len() as u32).to_le_bytes());
    s.extend(xml);
    s.extend(TAIL);
    s
}

/// A compound file whose one stream is `InkStream` = `stream`.
pub fn ole2(stream: &[u8]) -> Vec<u8> {
    crate::common::build_cfb(&[("InkStream", stream.to_vec())]).bytes
}

/// The tag's value: header `2, size, 1, ffffffff, 0` (size = `raw`'s length), then zlib of `raw`.
pub fn tag(raw: &[u8]) -> Vec<u8> {
    tag_with(
        [2, raw.len() as u32, 1, 0xffff_ffff, 0],
        &crate::enc::blct::zlib(raw),
    )
}

/// A tag of any header and any packed bytes.
pub fn tag_with(header: [u32; 5], packed: &[u8]) -> Vec<u8> {
    let mut t: Vec<u8> = header.iter().flat_map(|v| v.to_le_bytes()).collect();
    t.extend(packed);
    t
}

/// The whole tag of an XML text.
pub fn tag_of_xml(xml: &str) -> Vec<u8> {
    tag(&ole2(&ink_stream(xml.as_bytes())))
}

// ---------------------------------------------------------------- 13.2 XML

/// Standard base64 (RFC 4648 §4), with padding.
pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// A box's attributes, in §13.2's order.
pub fn rect(x: i64, y: i64, w: i64, h: i64) -> String {
    format!("X=\"{x}\" Y=\"{y}\" Width=\"{w}\" Height=\"{h}\"")
}

/// A `ScalarTransform`'s attributes of x' = sx x + dx, y' = sy y + dy.
pub fn scale(sx: &str, dx: &str, sy: &str, dy: &str) -> String {
    format!(
        "Mat1=\"{sx}\" Mat2=\"0\" Mat3=\"{dx}\" Mat4=\"0\" Mat5=\"{sy}\" Mat6=\"{dy}\" \
         Mat7=\"0\" Mat8=\"0\" Mat9=\"1\""
    )
}

/// One `HostedNode`, its parts as given.
#[derive(Clone, Debug)]
pub struct NodeXml {
    /// `BoundingRect`'s attributes.
    pub bounds: String,
    /// `ScalarTransform`'s attributes, if it has one.
    pub transform: Option<String>,
    pub guid: String,
    /// `HostedBoundingRect`'s attributes.
    pub hosted: String,
    /// The content element: `InkStroke`, `Text` or `Image`.
    pub element: String,
    /// The content's text (`base64:` and the base64).
    pub text: String,
}

impl NodeXml {
    pub fn new(element: &str, guid: &str, payload: &[u8]) -> NodeXml {
        NodeXml {
            bounds: rect(100, 200, 300, 400),
            transform: None,
            guid: guid.to_string(),
            hosted: rect(100, 200, 300, 400),
            element: element.to_string(),
            text: format!("base64:{}", base64(payload)),
        }
    }

    pub fn ink(isf: &[u8]) -> NodeXml {
        NodeXml::new("InkStroke", GUID_INK, isf)
    }

    pub fn note(bytes: &[u8]) -> NodeXml {
        NodeXml::new("Text", GUID_TEXT, bytes)
    }

    pub fn picture(bytes: &[u8]) -> NodeXml {
        NodeXml::new("Image", GUID_PICTURE, bytes)
    }

    pub fn xml(&self) -> String {
        let mut s = format!("<HostedNode><BoundingRect {}/>", self.bounds);
        if let Some(t) = &self.transform {
            s += &format!("<ScalarTransform {t}/>");
        }
        s += &format!(
            "<Guid>{}</Guid><HostedBoundingRect {}/><HostedContent><{e}>{}</{e}></HostedContent>\
             </HostedNode>",
            self.guid,
            self.hosted,
            self.text,
            e = self.element
        );
        s
    }
}

/// The root's leaves before `Content`, as §13.2 lists them.
pub const LEAVES: &str = "<Version>1</Version><LanguageID>1033</LanguageID>\
<EmusPerHostUnit>914.4</EmusPerHostUnit><SegmentWidth>8500</SegmentWidth>\
<SegmentHeight>11000</SegmentHeight><SegmentLineHeight>330</SegmentLineHeight>";

/// The XML of a segment: the root, `leaves`, then `Content` holding `content`.
pub fn segment_with(leaves: &str, content: &str) -> String {
    format!(
        "<InkSegment xmlns=\"{NAMESPACE}\">\r\n  {leaves}\r\n  <Content>{content}</Content>\r\n\
         </InkSegment>"
    )
}

/// The XML of a segment of these nodes.
pub fn segment(nodes: &[NodeXml]) -> String {
    let content: String = nodes.iter().map(NodeXml::xml).collect();
    segment_with(LEAVES, &content)
}

// ---------------------------------------------------------------- 13.6, 13.7 payloads

/// A text note's bytes: u32 12, fill, opacity, the RTF, a zero byte.
pub fn note_bytes(fill: u32, opacity: u32, rtf: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(12u32.to_le_bytes());
    b.extend(fill.to_le_bytes());
    b.extend(opacity.to_le_bytes());
    b.extend(rtf);
    b.push(0);
    b
}

/// A made-up "JPEG": its markers only; nothing reads more.
pub fn jpeg_bytes() -> Vec<u8> {
    let mut b = vec![0xff, 0xd8, 0xff, 0xe0];
    b.extend((0u8..=250).map(|i| i.wrapping_mul(7)));
    b.extend([0xff, 0xd9]);
    b
}

// ---------------------------------------------------------------- 13.3 ISF

/// A varint: 7 bits a byte, low bits first, the high bit on all but the last.
pub fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

pub fn varint_bytes(v: u64) -> Vec<u8> {
    let mut o = Vec::new();
    varint(&mut o, v);
    o
}

/// §13.3's tables, bits[q] by table i.
pub const TABLES: [&[u32]; 8] = [
    &[0, 1, 2, 4, 6, 8, 12, 16, 24, 32],
    &[0, 1, 1, 2, 4, 8, 12, 16, 24, 32],
    &[0, 1, 1, 1, 2, 4, 8, 14, 22, 32],
    &[0, 2, 2, 3, 5, 8, 12, 16, 24, 32],
    &[0, 3, 4, 5, 8, 12, 16, 24, 32],
    &[0, 4, 6, 8, 12, 16, 24, 32],
    &[0, 6, 8, 12, 16, 24, 32],
    &[0, 7, 8, 12, 16, 24, 32],
];

/// base[q] of a table: base[1] = 1, base[q + 1] = base[q] + 2^(bits[q] - 1); base[0] = 0.
pub fn bases(table: usize) -> Vec<u64> {
    let bits = TABLES[table];
    let mut b = vec![0u64; bits.len()];
    if bits.len() > 1 {
        b[1] = 1;
    }
    for q in 1..bits.len() - 1 {
        b[q + 1] = b[q] + (1u64 << (bits[q] - 1));
    }
    b
}

/// Writes one code: q ones, a zero, then bits[q] bits of v (MSB first). `q` and `v` as given, so a
/// test can write any code, a bad one too.
pub fn put_code(w: &mut crate::enc::BitWriter, table: usize, q: usize, v: u64) {
    for _ in 0..q {
        w.put(1, 1);
    }
    w.put(0, 1);
    let k = TABLES[table].get(q).copied().unwrap_or(0);
    if k > 0 {
        w.put(v, k);
    }
}

/// The code of one second difference `c` in a table: q = 0 for 0; else the q whose range holds |c|,
/// v = ((|c| - base[q]) << 1) | sign.
pub fn code_of(table: usize, c: i64) -> (usize, u64) {
    if c == 0 {
        return (0, 0);
    }
    let bits = TABLES[table];
    let base = bases(table);
    let m = c.unsigned_abs();
    for q in 1..bits.len() {
        let span = 1u64 << (bits[q] - 1);
        if m >= base[q] && m < base[q] + span {
            return (q, ((m - base[q]) << 1) | u64::from(c < 0));
        }
    }
    panic!("{c} has no code in table {table}");
}

/// One array: the algorithm byte `80 + table`, the values as second differences coded, zero bits
/// to the byte.
pub fn array(table: usize, values: &[i64]) -> Vec<u8> {
    let mut w = crate::enc::BitWriter::default();
    let (mut prev, mut d) = (0i64, 0i64);
    for &v in values {
        let nd = v - prev;
        let (q, bits) = code_of(table, nd - d);
        put_code(&mut w, table, q, bits);
        d = nd;
        prev = v;
    }
    let mut out = vec![0x80 | table as u8];
    out.extend(w.out);
    out
}

/// A stroke's bytes (the content of tag 10): varint n, then the arrays as given.
pub fn stroke_bytes(n: u64, arrays: &[Vec<u8>]) -> Vec<u8> {
    let mut s = varint_bytes(n);
    for a in arrays {
        s.extend(a);
    }
    s
}

/// A tag with a varint length and its bytes (29, 3, 5, 25, 30, 10, 2, 0).
pub fn sized_tag(tag: u64, bytes: &[u8]) -> Vec<u8> {
    let mut t = varint_bytes(tag);
    varint(&mut t, bytes.len() as u64);
    t.extend(bytes);
    t
}

/// A tag with one varint after it (9, 23).
pub fn value_tag(tag: u64, v: u64) -> Vec<u8> {
    let mut t = varint_bytes(tag);
    varint(&mut t, v);
    t
}

/// A transform tag (16, 17, 18, 20, 21) and its LE f32s.
pub fn transform_tag(tag: u64, values: &[f32]) -> Vec<u8> {
    let mut t = varint_bytes(tag);
    for v in values {
        t.extend(v.to_le_bytes());
    }
    t
}

/// An attribute block: varint tag, varint value, with 87 (ROP) a LE u32.
pub fn attr_block(attrs: &[(u64, u64)]) -> Vec<u8> {
    let mut b = Vec::new();
    for &(tag, v) in attrs {
        varint(&mut b, tag);
        if tag == 87 {
            b.extend((v as u32).to_le_bytes());
        } else {
            varint(&mut b, v);
        }
    }
    b
}

/// §13.3's highlighter: yellow, 3 x 175, tip 1, flags 20, ROP 9.
pub const HIGHLIGHTER: [(u64, u64); 6] =
    [(68, 65535), (69, 3), (70, 175), (71, 1), (72, 20), (87, 9)];
/// §13.3's pen: red, 15 x 15, no tip, flags 20, ROP 13.
pub const PEN: [(u64, u64); 5] = [(68, 255), (69, 15), (70, 15), (72, 20), (87, 13)];

/// The stream: varint 0, varint length of the rest, the tags.
pub fn isf(tags: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = tags.concat();
    let mut s = varint_bytes(0);
    varint(&mut s, body.len() as u64);
    s.extend(body);
    s
}

/// The tags of a stroke as seen (29 3 5 25 16 30 10): `attrs`, transform 16 of scale `a`, `d` and
/// shift `e`, `f`, pressure, the points `xs`, `ys` in table `table`.
pub fn stroke_tags(
    attrs: &[(u64, u64)],
    transform: [f32; 4],
    xs: &[i64],
    ys: &[i64],
    table: usize,
) -> Vec<Vec<u8>> {
    let pressure: Vec<i64> = (0..xs.len() as i64).map(|i| 100 + i).collect();
    let [a, d, e, f] = transform;
    vec![
        sized_tag(29, &[0x10, 0x20]),
        sized_tag(3, &attr_block(attrs)),
        sized_tag(5, &[56]),
        sized_tag(25, &[0u8; 31]),
        transform_tag(16, &[a, 0.0, 0.0, d, e, f]),
        sized_tag(30, &[1, 2, 3]),
        sized_tag(
            10,
            &stroke_bytes(
                xs.len() as u64,
                &[array(table, xs), array(table, ys), array(table, &pressure)],
            ),
        ),
    ]
}

/// A pen stroke of three points, transform 1:1 (as `stroke_tags`).
pub fn pen_tags() -> Vec<Vec<u8>> {
    stroke_tags(&PEN, [1.0, 1.0, 0.0, 0.0], &[10, 20, 35], &[5, 5, -7], 2)
}

/// Its stream.
pub fn pen_isf() -> Vec<u8> {
    isf(&pen_tags())
}

/// A highlighter of two points, transform 2 x, 3 y, shift 4, 5.
pub fn highlighter_isf() -> Vec<u8> {
    isf(&stroke_tags(
        &HIGHLIGHTER,
        [2.0, 3.0, 4.0, 5.0],
        &[1000, 2000],
        &[-300, 400],
        5,
    ))
}

/// A tag of three nodes: a pen stroke, a note and a picture.
pub fn three_nodes() -> Vec<NodeXml> {
    vec![
        NodeXml::ink(&pen_isf()),
        NodeXml::note(&note_bytes(65535, 128, b"{\\rtf1 made up}")),
        NodeXml::picture(&jpeg_bytes()),
    ]
}

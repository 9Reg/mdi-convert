//! MDI-FORMAT §13.2: the `InkStream`'s XML, read by a strict reader of exactly the shape seen on
//! all 72 pages, which refuses anything else (§13.8): ASCII; no declaration, processing instruction,
//! comment, CDATA, doctype or entity (`<?`, `<!`, `&` are faults); attributes in double quotes.
//!
//! A fault of the markup anywhere (tag syntax, attribute quoting, names, end tags that do not
//! match at any depth, text after the root), or of the root or of `Content`, is the whole tag's
//! (`Err`: the count of marks cannot be known); so is nesting past [`MAX_XML_DEPTH`] outside a
//! node or past [`MAX_XML_NAMES`] anywhere (`work`). A fault inside one node of `Content` makes
//! that node unsupported and the reader goes on after its end tag: its shape, a fault of its
//! character data or of an attribute value in it (a byte not printable ASCII, `&`, `>`), and
//! elements nested past [`MAX_XML_DEPTH`] in it (`work`; their end tags still matched to the
//! node's end) *(Claude's call: markup faults are the tag's, text faults the node's)*. Nodes are
//! handed out one at a time as they are read, so nothing is held for a node but its slices.
//!
//! The shape *(Claude's calls where §13.2 lists names without saying more)*:
//!
//! - Root `InkSegment`, its one attribute `xmlns` = `urn:schemas-microsoft-com:modi:richink`.
//!   Its children: `Version`, `LanguageID`, `EmusPerHostUnit`, `SegmentWidth`, `SegmentHeight`,
//!   `SegmentLineHeight`, each at most once, text only, in any order, then `Content`, last and
//!   once. Only `EmusPerHostUnit` is judged (§13.8: 914.4, else every node is `units`); the others'
//!   values are not used. Blank text (space, tab, CR, LF) between elements is allowed everywhere.
//! - `Content`: `HostedNode` elements; another element there is a node of the fault `xml`.
//! - `HostedNode`: `BoundingRect`, optional `ScalarTransform`, `Guid`, `HostedBoundingRect`,
//!   `HostedContent`, in this order, nothing else, no attributes.
//! - `BoundingRect`, `HostedBoundingRect`: attributes `X`, `Y`, `Width`, `Height`, each once, any
//!   order, no others, no content. `ScalarTransform`: `Mat1`..`Mat9` the same way.
//! - `Guid`: the kind's GUID as text. `HostedContent`: one element `InkStroke`, `Text` or `Image`,
//!   whose text is `base64:` and the base64 (judged in `payload`).

use super::{Fault, Kind, MAX_XML_DEPTH, MAX_XML_NAMES, Rect, Scale, Unsupported};

const NAMESPACE: &[u8] = b"urn:schemas-microsoft-com:modi:richink";
const GUID_INK: &[u8] = b"{ABD96A7B-942D-41F2-9402-8B6728324524}";
const GUID_TEXT: &[u8] = b"{29C4CC4F-5A37-4D53-9FE4-F74731B2D444}";
const GUID_PICTURE: &[u8] = b"{A201ECB0-0C0A-4C81-84E4-D82614E2ACBA}";
/// The root's leaf children, in the order of §13.2.
const ROOT_LEAVES: [&[u8]; 6] = [
    b"Version",
    b"LanguageID",
    b"EmusPerHostUnit",
    b"SegmentWidth",
    b"SegmentHeight",
    b"SegmentLineHeight",
];
/// MDI-FORMAT §13.8: a matrix value over 10^6 in size is a fault.
const MAX_MATRIX: f64 = 1_000_000.0;
/// A whole number of a box is below 2^31 in size.
const BOX_LIMIT: i64 = 1 << 31;

/// A node of `Content`, its shape and numbers checked; the content's text not yet decoded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Node<'a> {
    pub(super) kind: Kind,
    pub(super) bounds: Rect,
    pub(super) hosted: Rect,
    pub(super) transform: Option<Scale>,
    /// The content's text after `base64:`.
    pub(super) base64: &'a [u8],
}

/// One token of the XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    /// `<name attrs>` or `<name attrs/>` (`empty`); `attrs` is the checked text between.
    Open {
        name: &'a [u8],
        attrs: &'a [u8],
        empty: bool,
    },
    /// `</name>`, matched to its open tag by the lexer.
    Close,
    /// Text between tags (no `&`).
    Text(&'a [u8]),
}

/// The lexer's words when the data ends before the root's end tag: the one end-of-data fault.
const ENDS: &str = "the XML ends before the root's end tag";

/// The tokens of a byte slice, well-formedness checked: open and close tags matched on a stack of
/// names, at most [`MAX_XML_DEPTH`] outside a node and [`MAX_XML_NAMES`] inside one.
///
/// While a node of `Content` is open ([`Lexer::enter_node`]), a fault of its character data or
/// attribute values and nesting past [`MAX_XML_DEPTH`] are the node's: kept in `node_fault` and
/// the tokens go on. Outside a node they are `Err`, as every markup fault is everywhere.
struct Lexer<'a> {
    data: &'a [u8],
    pos: usize,
    /// The names of the open elements (slices of the data): at most [`MAX_XML_NAMES`], 64 KiB.
    open: Vec<&'a [u8]>,
    /// The length of `open` with the node's element on it, while a node is open.
    node: Option<usize>,
    /// The node's first fault met by the lexer.
    node_fault: Option<(Fault, &'static str)>,
    /// The length of `open` while the children of `Content` are read: a tag opened at that depth
    /// outside a node is a node's own tag, and its value faults are the node's.
    content: Option<usize>,
    /// The fault of the whole tag when the lexer returns `Err`: `xml`, or `work` past a depth cap.
    broken: Fault,
}

/// The fault of a piece of character data, if any: a byte that is not printable ASCII (blanks
/// allowed) *(Claude's call: §13.2 sees ASCII only)*, an entity or character reference, a `>`.
fn text_fault(text: &[u8]) -> Option<&'static str> {
    if text
        .iter()
        .any(|&b| b >= 0x7f || (b < 0x20 && !is_blank(b)))
    {
        Some("a byte that is not printable ASCII")
    } else if text.contains(&b'&') {
        Some("an entity or character reference")
    } else if text.contains(&b'>') {
        Some("a '>' in text or an attribute value")
    } else {
        None
    }
}

fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':')
}

fn blank(t: &[u8]) -> bool {
    t.iter().all(|&b| is_blank(b))
}

impl<'a> Lexer<'a> {
    fn new(data: &'a [u8]) -> Lexer<'a> {
        Lexer {
            data,
            pos: 0,
            open: Vec::new(),
            node: None,
            node_fault: None,
            content: None,
            broken: Fault::Xml,
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    /// A node's element was just opened (not empty): faults of its text and depth are its own
    /// until its end tag.
    fn enter_node(&mut self) {
        // `node_fault` stays: a bad value in the node's own open tag was judged before this.
        self.node = Some(self.open.len());
    }

    /// The fault the lexer met in the last node, taken.
    fn take_node_fault(&mut self) -> Option<(Fault, &'static str)> {
        self.node_fault.take()
    }

    /// A fault the node keeps when one is open; else the whole tag's.
    fn in_node(&mut self, fault: Fault, rule: &'static str) -> Result<(), &'static str> {
        if self.node.is_none() {
            return Err(rule);
        }
        self.node_fault.get_or_insert((fault, rule));
        Ok(())
    }

    fn at(&self, i: usize) -> Option<u8> {
        self.data.get(i).copied()
    }

    /// A name at `self.pos`, moving past it.
    fn name(&mut self) -> Result<&'a [u8], &'static str> {
        let start = self.pos;
        if !self.at(start).is_some_and(is_name_start) {
            return Err("a tag without a name");
        }
        let mut end = start + 1;
        while self.at(end).is_some_and(is_name) {
            end += 1;
        }
        self.pos = end;
        self.data.get(start..end).ok_or("a name past the end")
    }

    fn skip_blank(&mut self) {
        while self.at(self.pos).is_some_and(is_blank) {
            self.pos += 1;
        }
    }

    /// The next token. The end of the data is a fault here: the one caller that may meet it after
    /// the root's end tag asks [`Lexer::at_end`] first.
    fn next(&mut self) -> Result<Token<'a>, &'static str> {
        let Some(first) = self.at(self.pos) else {
            return Err(ENDS);
        };
        if first != b'<' {
            let rest = self.data.get(self.pos..).unwrap_or_default();
            let n = rest.iter().position(|&b| b == b'<').unwrap_or(rest.len());
            let text = rest.get(..n).unwrap_or_default();
            self.pos += n;
            // Character data: inside a node its fault is the node's.
            if let Some(rule) = text_fault(text) {
                self.in_node(Fault::Xml, rule)?;
            }
            return Ok(Token::Text(text));
        }
        self.pos += 1;
        match self.at(self.pos) {
            Some(b'?') => return Err("a declaration or processing instruction"),
            Some(b'!') => return Err("a comment, CDATA or doctype"),
            Some(b'/') => {
                self.pos += 1;
                let name = self.name()?;
                self.skip_blank();
                if self.at(self.pos) != Some(b'>') {
                    return Err("an end tag not closed by '>'");
                }
                self.pos += 1;
                // Matched at every depth, past the cap in a node too: no node is guessed past an
                // end tag that closes nothing open (§13.8).
                if self.open.pop() != Some(name) {
                    return Err("an end tag that does not match its element");
                }
                if self.node == Some(self.open.len() + 1) {
                    self.node = None;
                }
                return Ok(Token::Close);
            }
            _ => {}
        }
        let name = self.name()?;
        let attrs_start = self.pos;
        // Attributes: blank, name, '=', '"', value without '<' or '"', '"'; repeated.
        loop {
            let had_blank = self.at(self.pos).is_some_and(is_blank);
            self.skip_blank();
            match self.at(self.pos) {
                Some(b'>') | Some(b'/') => break,
                Some(_) if had_blank => {
                    self.name()?;
                    if self.at(self.pos) != Some(b'=') || self.at(self.pos + 1) != Some(b'"') {
                        return Err("an attribute not of the form name=\"value\"");
                    }
                    self.pos += 2;
                    // The value runs to the next '"'; a '<' or the data's end first is markup, the
                    // whole tag's.
                    let rest = self.data.get(self.pos..).unwrap_or_default();
                    let n = rest
                        .iter()
                        .position(|&b| b == b'"' || b == b'<')
                        .unwrap_or(rest.len());
                    if rest.get(n) != Some(&b'"') {
                        return Err("an attribute value with '<', or unclosed");
                    }
                    // A bad byte of the value is judged as text: inside a node the node's (the
                    // quote still ends the value), outside any node the whole tag's (§13.8).
                    if let Some(rule) = text_fault(rest.get(..n).unwrap_or_default()) {
                        if self.node.is_none() && Some(self.open.len()) == self.content {
                            // The node's own open tag, empty or not (`enter_node` comes after).
                            self.node_fault.get_or_insert((Fault::Xml, rule));
                        } else {
                            self.in_node(Fault::Xml, rule)?;
                        }
                    }
                    self.pos += n + 1;
                }
                _ => return Err("a tag not of the form <name attr=\"value\">"),
            }
        }
        let attrs = self.data.get(attrs_start..self.pos).unwrap_or_default();
        let empty = self.at(self.pos) == Some(b'/');
        if empty {
            self.pos += 1;
        }
        if self.at(self.pos) != Some(b'>') {
            return Err("a tag not closed by '>'");
        }
        self.pos += 1;
        if !empty {
            if self.open.len() >= MAX_XML_DEPTH {
                // Spec 0001 §8 "Nodes' XML depth": past it, inside a node, that mark is left out
                // (`work`) and the node read to its end, its end tags still matched; past the
                // names' cap, or outside a node, the whole tag is `work`.
                if self.node.is_none() {
                    self.broken = Fault::Work;
                    return Err("elements nested over 64 deep");
                }
                if self.open.len() >= MAX_XML_NAMES {
                    self.broken = Fault::Work;
                    return Err("elements nested over 4096 deep");
                }
                self.in_node(Fault::Work, "elements nested over 64 deep")?;
            }
            self.open.push(name);
        }
        Ok(Token::Open { name, attrs, empty })
    }
}

/// The attributes of a checked tag's text, `(name, value)`.
fn attributes(attrs: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut rest = attrs;
    std::iter::from_fn(move || {
        let start = rest.iter().position(|&b| !is_blank(b))?;
        let r = rest.get(start..)?;
        let eq = r.iter().position(|&b| b == b'=')?;
        let name = r.get(..eq)?;
        // After `="`: the value to the next '"' (the lexer checked the form).
        let v = r.get(eq + 2..)?;
        let close = v.iter().position(|&b| b == b'"')?;
        let value = v.get(..close)?;
        rest = v.get(close + 1..)?;
        Some((name, value))
    })
}

/// An element read whole: name, attributes, its text, and its first child element (read as a leaf).
#[derive(Debug, Clone, Copy, Default)]
struct Element<'a> {
    name: &'a [u8],
    attrs: &'a [u8],
    /// The one piece of text that is not blank.
    text: Option<&'a [u8]>,
    /// The first child, without its own children.
    child: Option<Leaf<'a>>,
    /// Child elements.
    children: u32,
    /// Something out of the simple shape: two pieces of text, or a grandchild of a leaf.
    odd: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct Leaf<'a> {
    name: &'a [u8],
    attrs: &'a [u8],
    text: Option<&'a [u8]>,
    odd: bool,
}

/// Reads the rest of an element whose open tag was just met, to its end tag; anything deeper than a
/// child is skipped (the lexer still checks it).
fn element<'a>(
    lex: &mut Lexer<'a>,
    name: &'a [u8],
    attrs: &'a [u8],
    empty: bool,
) -> Result<Element<'a>, &'static str> {
    let mut e = Element {
        name,
        attrs,
        ..Element::default()
    };
    if empty {
        return Ok(e);
    }
    let mut leaf: Option<Leaf<'a>> = None;
    // 0: in the element; 1: in a child; 2 and more: deeper.
    let mut depth = 0usize;
    loop {
        match lex.next()? {
            Token::Text(t) if blank(t) => {}
            Token::Text(t) => match (depth, leaf.as_mut()) {
                (0, _) => {
                    e.odd |= e.text.is_some();
                    e.text = Some(t);
                }
                (1, Some(l)) => {
                    l.odd |= l.text.is_some();
                    l.text = Some(t);
                }
                _ => {}
            },
            Token::Open { name, attrs, empty } => {
                if depth == 0 {
                    e.children = e.children.saturating_add(1);
                    let l = Leaf {
                        name,
                        attrs,
                        text: None,
                        odd: false,
                    };
                    if empty {
                        e.child = e.child.or(Some(l));
                    } else {
                        leaf = Some(l);
                        depth = 1;
                    }
                } else {
                    if let Some(l) = leaf.as_mut() {
                        l.odd = true;
                    }
                    if !empty {
                        depth += 1;
                    }
                }
            }
            Token::Close => {
                if depth == 0 {
                    return Ok(e);
                }
                depth -= 1;
                if depth == 0 {
                    e.child = e.child.or(leaf.take());
                    leaf = None;
                }
            }
        }
    }
}

/// Reads the XML, handing each node of `Content` to `each` in document order: a [`Node`], or the
/// [`Unsupported`] of its fault.
///
/// # Errors
///
/// The fault and the rule met, when the XML or its root or `Content` is not of the shape: the whole
/// tag is unread. The fault is `xml`, or `work` when elements nest past a cap (spec 0001 §8
/// "Nodes' XML depth").
pub(super) fn read<'a>(
    xml: &'a [u8],
    each: impl FnMut(Result<Node<'a>, Unsupported>),
) -> Result<(), (Fault, &'static str)> {
    let mut lex = Lexer::new(xml);
    read_root(&mut lex, each).map_err(|rule| (lex.broken, rule))
}

/// [`read`] with its lexer.
fn read_root<'a>(
    lex: &mut Lexer<'a>,
    mut each: impl FnMut(Result<Node<'a>, Unsupported>),
) -> Result<(), &'static str> {
    // The root, after blank text only.
    let root_attrs = loop {
        match lex.next()? {
            Token::Text(t) if blank(t) => {}
            Token::Open {
                name: b"InkSegment",
                attrs,
                empty,
            } => {
                if empty {
                    return Err("an empty InkSegment root, without Content");
                }
                break attrs;
            }
            _ => return Err("the root is not an InkSegment element"),
        }
    };
    let mut n = 0;
    for (name, value) in attributes(root_attrs) {
        n += 1;
        if name != b"xmlns" || value != NAMESPACE {
            return Err("a root attribute other than its namespace");
        }
    }
    if n != 1 {
        return Err("the root has not its one namespace");
    }
    let mut seen = [false; ROOT_LEAVES.len()];
    let mut units_ok = false;
    let mut content = false;
    loop {
        match lex.next()? {
            Token::Text(t) if blank(t) => {}
            Token::Text(_) => return Err("text in the root"),
            Token::Close => break,
            Token::Open { name, attrs, empty } => {
                if content {
                    return Err("an element after Content");
                }
                if name == b"Content" {
                    content = true;
                    if !attrs.is_empty() && !blank(attrs) {
                        return Err("attributes on Content");
                    }
                    if !empty {
                        read_content(lex, units_ok, &mut each)?;
                    }
                    continue;
                }
                let i = ROOT_LEAVES
                    .iter()
                    .position(|&l| l == name)
                    .ok_or("an unknown element in the root")?;
                let e = element(lex, name, attrs, empty)?;
                let slot = seen.get_mut(i).ok_or("root slot")?;
                if std::mem::replace(slot, true) {
                    return Err("a root element twice");
                }
                if e.children > 0 || e.odd || !blank(e.attrs) {
                    return Err("a root element not of text alone");
                }
                if e.name == b"EmusPerHostUnit" {
                    units_ok = e
                        .text
                        .map(trim)
                        .and_then(decimal)
                        .is_some_and(|v| v == 914.4);
                }
            }
        }
    }
    if !content {
        return Err("no Content element");
    }
    // After the root: blank text and the end.
    while !lex.at_end() {
        match lex.next()? {
            Token::Text(t) if blank(t) => {}
            _ => return Err("something after the root"),
        }
    }
    Ok(())
}

fn trim(t: &[u8]) -> &[u8] {
    let start = t.iter().position(|&b| !is_blank(b)).unwrap_or(t.len());
    let end = t
        .iter()
        .rposition(|&b| !is_blank(b))
        .map_or(start, |e| e + 1);
    t.get(start..end).unwrap_or_default()
}

/// The nodes of `Content`, to its end tag.
fn read_content<'a>(
    lex: &mut Lexer<'a>,
    units_ok: bool,
    each: &mut impl FnMut(Result<Node<'a>, Unsupported>),
) -> Result<(), &'static str> {
    lex.content = Some(lex.open.len());
    loop {
        match lex.next()? {
            Token::Text(t) if blank(t) => {}
            Token::Text(_) => return Err("text in Content"),
            Token::Close => return Ok(()),
            Token::Open { name, attrs, empty } => {
                // Every element of `Content` is a node: its text and depth faults are its own.
                if !empty {
                    lex.enter_node();
                }
                if name == b"HostedNode" {
                    each(read_node(lex, empty, blank(attrs), units_ok)?);
                } else {
                    element(lex, name, attrs, empty)?;
                    let (f, detail) = lex
                        .take_node_fault()
                        .unwrap_or((Fault::Xml, "an element in Content other than HostedNode"));
                    each(Err(fault(None, f, detail, None)));
                }
            }
        }
    }
}

fn fault(
    kind: Option<Kind>,
    fault: Fault,
    detail: &'static str,
    bounds: Option<Rect>,
) -> Unsupported {
    Unsupported {
        kind,
        fault,
        detail,
        bounds,
    }
}

/// One `HostedNode`, its open tag just read: every child read to the node's end tag, then judged.
fn read_node<'a>(
    lex: &mut Lexer<'a>,
    empty: bool,
    no_attributes: bool,
    units_ok: bool,
) -> Result<Result<Node<'a>, Unsupported>, &'static str> {
    // The children in order; `step` is how far the order of §13.2 has come.
    let mut slots: [Option<Element<'a>>; 5] = [None; 5];
    let mut shape: Option<&'static str> = (!no_attributes).then_some("HostedNode with attributes");
    let mut step = 0usize;
    if !empty {
        loop {
            match lex.next()? {
                Token::Text(t) if blank(t) => {}
                Token::Text(_) => {
                    shape = shape.or(Some("text in a node"));
                }
                Token::Close => break,
                Token::Open { name, attrs, empty } => {
                    let e = element(lex, name, attrs, empty)?;
                    let at = match (step, name) {
                        (0, b"BoundingRect") => Some(0),
                        (1, b"ScalarTransform") => Some(1),
                        (1 | 2, b"Guid") => Some(2),
                        (3, b"HostedBoundingRect") => Some(3),
                        (4, b"HostedContent") => Some(4),
                        _ => None,
                    };
                    match at {
                        Some(i) => {
                            if let Some(s) = slots.get_mut(i) {
                                *s = Some(e);
                            }
                            step = i + 1;
                        }
                        None => {
                            shape = shape.or(Some("a node's elements not as 13.2 orders them"));
                            step = 5;
                        }
                    }
                }
            }
        }
    }
    let [bounding, transform, guid, hosted, content] = slots;
    // The kind first, so that each later fault carries it.
    let kind = content
        .and_then(|c| c.child)
        .and_then(|leaf| match leaf.name {
            b"InkStroke" => Some(Kind::Ink),
            b"Text" => Some(Kind::Text),
            b"Image" => Some(Kind::Picture),
            _ => None,
        });
    let bounds = bounding.and_then(|e| rect(&e).ok());
    let bad = |f, detail| Ok(Err(fault(kind, f, detail, bounds)));
    // What the lexer met in the node (its text, its depth) comes first.
    if let Some((f, detail)) = lex.take_node_fault() {
        return bad(f, detail);
    }
    if let Some(detail) = shape {
        return bad(Fault::Xml, detail);
    }
    let (Some(bounding), Some(guid), Some(hosted), Some(content)) =
        (bounding, guid, hosted, content)
    else {
        return bad(Fault::Xml, "a node without one of its elements");
    };
    let Some(leaf) = content.child else {
        return bad(Fault::Kind, "a node without content");
    };
    if content.children != 1 || content.odd || content.text.is_some() || !blank(content.attrs) {
        return bad(Fault::Xml, "HostedContent not one element alone");
    }
    let Some(kind) = kind else {
        return bad(Fault::Kind, "content other than InkStroke, Text or Image");
    };
    let want = match kind {
        Kind::Ink => GUID_INK,
        Kind::Text => GUID_TEXT,
        Kind::Picture => GUID_PICTURE,
    };
    if guid.children != 0 || guid.odd || !blank(guid.attrs) {
        return bad(Fault::Xml, "Guid not of text alone");
    }
    if guid.text.map(trim) != Some(want) {
        return bad(Fault::Kind, "a Guid that is not its kind's");
    }
    let bounds = match rect(&bounding) {
        Ok(r) => r,
        Err((f, d)) => return bad(f, d),
    };
    let hosted = match rect(&hosted) {
        Ok(r) => r,
        Err((f, d)) => return bad(f, d),
    };
    let transform = match transform.map(|t| scale(&t)).transpose() {
        Ok(t) => t,
        Err((f, d)) => return bad(f, d),
    };
    // MDI-FORMAT §13.2: no ink node has a transform (0 of 1519), and §13.3 draws ink without one.
    // *(Claude's call: a form not seen; the spec does not say what it would do.)*
    if kind == Kind::Ink && transform.is_some() {
        return bad(Fault::Transform, "an ink node with a transform");
    }
    if !units_ok {
        return bad(Fault::Units, "EmusPerHostUnit is not 914.4");
    }
    if leaf.odd || !blank(leaf.attrs) {
        return bad(Fault::Xml, "content not of text alone");
    }
    let Some(base64) = leaf.text.and_then(|t| t.strip_prefix(b"base64:")) else {
        return bad(Fault::Base64, "content that is not base64:");
    };
    Ok(Ok(Node {
        kind,
        bounds,
        hosted,
        transform,
        base64,
    }))
}

/// The four attributes of a box, each once and no others, nothing inside.
fn rect(e: &Element<'_>) -> Result<Rect, (Fault, &'static str)> {
    if e.children != 0 || e.text.is_some() || e.odd {
        return Err((Fault::Xml, "a box with content"));
    }
    let mut v: [Option<i64>; 4] = [None; 4];
    for (name, value) in attributes(e.attrs) {
        let i = match name {
            b"X" => 0,
            b"Y" => 1,
            b"Width" => 2,
            b"Height" => 3,
            _ => return Err((Fault::Xml, "a box attribute other than X, Y, Width, Height")),
        };
        let n = whole(value).ok_or((Fault::Box, "a box number not a whole number below 2^31"))?;
        let slot = v.get_mut(i).ok_or((Fault::Xml, "box slot"))?;
        if slot.replace(n).is_some() {
            return Err((Fault::Xml, "a box attribute twice"));
        }
    }
    let [Some(x), Some(y), Some(w), Some(h)] = v else {
        return Err((Fault::Xml, "a box without one of X, Y, Width, Height"));
    };
    if w < 0 || h < 0 {
        return Err((Fault::Box, "a box of negative width or height"));
    }
    let i = |n: i64| i32::try_from(n).map_err(|_| (Fault::Box, "a box number"));
    Ok(Rect {
        x: i(x)?,
        y: i(y)?,
        width: i(w)?,
        height: i(h)?,
    })
}

/// A whole number below 2^31 in size: an optional `-`, then digits *(Claude's call: no `+`, no
/// blanks)*. -2^31 itself is out ("below 2^31 in size").
fn whole(t: &[u8]) -> Option<i64> {
    let (neg, digits) = match t.strip_prefix(b"-") {
        Some(d) => (true, d),
        None => (false, t),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add(i64::from(d - b'0'))?;
        if v >= BOX_LIMIT {
            return None;
        }
    }
    Some(if neg { -v } else { v })
}

/// A plain decimal number: an optional sign, digits, at most one point, at least one digit
/// (MDI-FORMAT §13.8), as an `f64`; `None` otherwise or when it is not finite.
fn decimal(t: &[u8]) -> Option<f64> {
    let digits = t.strip_prefix(b"-").or(t.strip_prefix(b"+")).unwrap_or(t);
    let mut points = 0;
    let mut any = false;
    for &d in digits {
        match d {
            b'.' => points += 1,
            b'0'..=b'9' => any = true,
            _ => return None,
        }
    }
    if points > 1 || !any {
        return None;
    }
    // The text is ASCII digits, a sign and a point: Rust's parser reads exactly that.
    let v: f64 = std::str::from_utf8(t).ok()?.parse().ok()?;
    v.is_finite().then_some(v)
}

/// A `ScalarTransform`: `Mat1`..`Mat9`, each once, plain decimals at most 10^6 in size; Mat2, Mat4,
/// Mat7, Mat8 = 0, Mat9 = 1, Mat1 and Mat5 above 0 (MDI-FORMAT §13.8).
fn scale(e: &Element<'_>) -> Result<Scale, (Fault, &'static str)> {
    if e.children != 0 || e.text.is_some() || e.odd {
        return Err((Fault::Xml, "a transform with content"));
    }
    let mut m: [Option<f64>; 9] = [None; 9];
    for (name, value) in attributes(e.attrs) {
        let i = match name {
            b"Mat1" => 0,
            b"Mat2" => 1,
            b"Mat3" => 2,
            b"Mat4" => 3,
            b"Mat5" => 4,
            b"Mat6" => 5,
            b"Mat7" => 6,
            b"Mat8" => 7,
            b"Mat9" => 8,
            _ => return Err((Fault::Xml, "a transform attribute other than Mat1..Mat9")),
        };
        let v = decimal(value).filter(|v| v.abs() <= MAX_MATRIX).ok_or((
            Fault::Transform,
            "a matrix value not a plain decimal to 10^6",
        ))?;
        let slot = m.get_mut(i).ok_or((Fault::Xml, "matrix slot"))?;
        if slot.replace(v).is_some() {
            return Err((Fault::Xml, "a matrix value twice"));
        }
    }
    let [
        Some(m1),
        Some(m2),
        Some(m3),
        Some(m4),
        Some(m5),
        Some(m6),
        Some(m7),
        Some(m8),
        Some(m9),
    ] = m
    else {
        return Err((Fault::Xml, "a transform without one of Mat1..Mat9"));
    };
    // -0 equals 0.
    if m2 != 0.0 || m4 != 0.0 || m7 != 0.0 || m8 != 0.0 || m9 != 1.0 {
        return Err((Fault::Transform, "Mat2, 4, 7, 8 not 0 or Mat9 not 1"));
    }
    if m1 <= 0.0 || m5 <= 0.0 {
        return Err((Fault::Transform, "Mat1 or Mat5 not above 0"));
    }
    Ok(Scale {
        sx: m1,
        dx: m3,
        sy: m5,
        dy: m6,
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

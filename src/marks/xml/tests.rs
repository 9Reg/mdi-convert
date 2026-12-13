//! The XML of MDI-FORMAT §13.2, made up by `tests/enc/marks.rs`: the shape seen read, every fault
//! of the whole tag (`Err`) and of one node (an [`Unsupported`] with its kind and box) by its
//! detail, the caps, and hostile bytes. No real text: every box and payload is invented.

use super::{Node, read};
use crate::enc::Rng;
use crate::enc::marks::{
    GUID_INK, GUID_PICTURE, GUID_TEXT, LEAVES, NAMESPACE, NodeXml, rect, scale, segment,
    segment_with, three_nodes,
};
use crate::marks::{Fault, Kind, MAX_XML_DEPTH, MAX_XML_NAMES, Rect, Scale, Unsupported};

type Read<'a> = Result<Vec<Result<Node<'a>, Unsupported>>, &'static str>;

fn nodes(xml: &str) -> Read<'_> {
    let mut v = Vec::new();
    read(xml.as_bytes(), |n| v.push(n)).map_err(|(_, rule)| rule)?;
    Ok(v)
}

/// The whole tag's fault and rule, of XML that must not be read.
fn whole_fault(xml: &str) -> (Fault, &'static str) {
    match read(xml.as_bytes(), |_| {}) {
        Ok(()) => panic!("read, wanted the whole tag's fault"),
        Err(e) => e,
    }
}

/// A test's XML kept for the test's run, so its nodes may borrow it.
fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn whole(xml: &str, detail: &str) {
    match nodes(xml) {
        Ok(v) => panic!(
            "read {} nodes, wanted the whole tag's fault ({detail})",
            v.len()
        ),
        Err(d) => assert_eq!(d, detail),
    }
}

const BOUNDS: Rect = Rect {
    x: 100,
    y: 200,
    width: 300,
    height: 400,
};

/// `n` then a good note: the first is unsupported with this fault and detail (its kind and box as
/// given), the second is still read.
fn node_fault(n: &NodeXml, kind: Option<Kind>, fault: Fault, detail: &str, bounds: Option<Rect>) {
    let good = NodeXml::note(&[0; 12]);
    let xml = segment(&[n.clone(), good]);
    let v = nodes(&xml).unwrap_or_else(|d| panic!("whole tag: {d}, wanted {fault} ({detail})"));
    assert_eq!(v.len(), 2);
    match &v[0] {
        Ok(_) => panic!("read, wanted {fault} ({detail})"),
        Err(u) => {
            assert_eq!((u.fault, u.detail), (fault, detail));
            assert_eq!((u.kind, u.bounds), (kind, bounds), "{detail}");
        }
    }
    assert!(v[1].is_ok(), "the next node, after {detail}");
}

fn pen() -> NodeXml {
    NodeXml::ink(b"isf")
}

// ---------------------------------------------------------------- the shape read

#[test]
fn three_kinds_read_in_order() {
    let ns = three_nodes();
    let xml = segment(&ns);
    let v = nodes(&xml).unwrap();
    let kinds: Vec<Kind> = v.iter().map(|n| n.as_ref().unwrap().kind).collect();
    assert_eq!(kinds, [Kind::Ink, Kind::Text, Kind::Picture]);
    for (n, x) in v.iter().zip(&ns) {
        let n = n.as_ref().unwrap();
        assert_eq!((n.bounds, n.hosted, n.transform), (BOUNDS, BOUNDS, None));
        assert_eq!(n.base64, x.text.strip_prefix("base64:").unwrap().as_bytes());
    }
}

#[test]
fn note_and_picture_with_a_transform() {
    for mut n in [NodeXml::note(&[0; 12]), NodeXml::picture(&[1, 2, 3])] {
        n.transform = Some(scale("0.581", "-12.5", "+1.104", "9681"));
        n.hosted = rect(-5, 0, 1417, 250);
        let xml = segment(&[n]);
        let v = nodes(&xml).unwrap();
        let got = v[0].as_ref().unwrap();
        assert_eq!(
            got.transform,
            Some(Scale {
                sx: 0.581,
                dx: -12.5,
                sy: 1.104,
                dy: 9681.0
            })
        );
        assert_eq!(
            got.hosted,
            Rect {
                x: -5,
                y: 0,
                width: 1417,
                height: 250
            }
        );
    }
}

#[test]
fn decimals_of_a_matrix() {
    // Claude's call 6: a sign, digits, one point; at most 10^6 in size.
    for (t, v) in [
        ("5.", 5.0),
        (".5", 0.5),
        ("+.5", 0.5),
        ("1000000", 1e6),
        ("1000000.0", 1e6),
        ("0001.250", 1.25),
    ] {
        let mut n = NodeXml::note(&[0; 12]);
        n.transform = Some(scale(t, "0", "1", "0"));
        let xml = segment(&[n]);
        assert_eq!(
            nodes(&xml).unwrap()[0].unwrap().transform.unwrap().sx,
            v,
            "{t}"
        );
    }
    for d in ["-1000000", "1000000", "-0.5", "0"] {
        let mut n = NodeXml::note(&[0; 12]);
        n.transform = Some(scale("1", d, "1", d));
        let xml = segment(&[n]);
        assert!(nodes(&xml).unwrap()[0].is_ok(), "{d}");
    }
}

#[test]
fn blanks_between_elements_and_attributes() {
    let n = NodeXml::ink(b"");
    let spaced = n
        .xml()
        .replace("><", ">\r\n\t <")
        .replace("<BoundingRect ", "<BoundingRect \t ")
        .replace("/>", " />");
    let xml = format!("\n  {}\n\n", segment_with(LEAVES, &spaced));
    let v = nodes(&xml).unwrap();
    assert_eq!(v.len(), 1);
    assert!(v[0].is_ok(), "{:?}", v[0]);
    // Attributes in any order.
    let mut n = NodeXml::note(&[0; 12]);
    n.bounds = "Height=\"400\" Width=\"300\" X=\"100\" Y=\"200\"".into();
    n.transform = Some(
        "Mat9=\"1\" Mat8=\"0\" Mat7=\"0\" Mat6=\"0\" Mat5=\"2\" Mat4=\"0\" Mat3=\"0\" Mat2=\"0\" \
         Mat1=\"3\""
            .into(),
    );
    let xml = segment(&[n]);
    let got = nodes(&xml).unwrap()[0].unwrap();
    assert_eq!(got.bounds, BOUNDS);
    assert_eq!(got.transform.map(|t| (t.sx, t.sy)), Some((3.0, 2.0)));
}

#[test]
fn empty_content_and_empty_content_element() {
    assert_eq!(nodes(&segment(&[])).unwrap().len(), 0);
    let xml = segment_with(LEAVES, "").replace("<Content></Content>", "<Content/>");
    assert_eq!(nodes(&xml).unwrap().len(), 0);
}

#[test]
fn root_leaves_any_order_each_once_none_needed() {
    // Reversed order.
    let rev = "<SegmentLineHeight>330</SegmentLineHeight><SegmentHeight>11000</SegmentHeight>\
<SegmentWidth>8500</SegmentWidth><EmusPerHostUnit>914.4</EmusPerHostUnit>\
<LanguageID>1033</LanguageID><Version>1</Version>";
    let v = nodes(&segment_with(rev, &pen().xml())).map(|v| v.len());
    assert_eq!(v, Ok(1));
    // Only the units.
    let only = "<EmusPerHostUnit>914.4</EmusPerHostUnit>";
    assert!(nodes(&segment_with(only, &pen().xml())).unwrap()[0].is_ok());
    // An empty leaf.
    let empty = LEAVES.replace("<Version>1</Version>", "<Version/>");
    assert!(nodes(&segment_with(&empty, &pen().xml())).unwrap()[0].is_ok());
}

#[test]
fn gap_root_values_not_judged() {
    // Spec gap: Version, LanguageID, SegmentLineHeight, SegmentWidth/Height values have no fault
    // listed; they are not judged.
    let odd = "<Version>99</Version><LanguageID>x</LanguageID><EmusPerHostUnit>914.4</EmusPerHostUnit>\
<SegmentWidth>-1</SegmentWidth><SegmentHeight></SegmentHeight><SegmentLineHeight>1.5</SegmentLineHeight>";
    let v = nodes(leak(segment_with(odd, &pen().xml()))).unwrap();
    assert!(v[0].is_ok());
}

#[test]
fn units_other_than_914_4_fault_every_node() {
    for (units, good) in [
        ("914.4", true),
        (" 914.40 ", true),
        ("+914.4", true),
        ("914.5", false),
        ("914", false),
        ("", false),
        ("x", false),
        ("9.144e2", false),
    ] {
        let leaves = LEAVES.replace("914.4", units);
        let xml = segment_with(&leaves, &(pen().xml() + &NodeXml::note(&[0; 12]).xml()));
        for n in nodes(&xml).unwrap() {
            match n {
                Ok(_) => assert!(good, "{units:?}"),
                Err(u) => {
                    assert!(!good, "{units:?}");
                    assert_eq!(
                        (u.fault, u.detail),
                        (Fault::Units, "EmusPerHostUnit is not 914.4")
                    );
                    assert_eq!(u.bounds, Some(BOUNDS));
                }
            }
        }
    }
    // No units element at all.
    let leaves = LEAVES.replace("<EmusPerHostUnit>914.4</EmusPerHostUnit>", "");
    let v = nodes(leak(segment_with(&leaves, &pen().xml()))).unwrap();
    assert_eq!(v[0].unwrap_err().fault, Fault::Units);
}

// ---------------------------------------------------------------- whole-tag faults

#[test]
fn markup_and_faults_outside_a_node_are_the_whole_tags() {
    // Claude's call: markup faults are the tag's, text faults the node's. Here: every markup
    // fault, and text faults outside any node (root, its leaves, before and after it), are the
    // whole tag's (`xml`, count null), each with its rule.
    let good = segment(&[pen()]);
    let with = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        good.replacen(from, to, 1)
    };
    let cases: Vec<(String, &str)> = vec![
        (
            with("<Version>1", "<Version>1\u{e9}"),
            "a byte that is not printable ASCII",
        ),
        (
            with("<Version>1", "<Version>1\x01"),
            "a byte that is not printable ASCII",
        ),
        (
            with("<Version>1", "<Version>1\x7f"),
            "a byte that is not printable ASCII",
        ),
        (
            format!("\u{e9}{good}"),
            "a byte that is not printable ASCII",
        ),
        (
            with("<Content>", "<Content>\u{e9}"),
            "a byte that is not printable ASCII",
        ),
        (format!("{good}\x01"), "a byte that is not printable ASCII"),
        // (A bad byte in an attribute value inside a node is the node's: its own test.)
        (
            with("<Version>1", "<Version>&amp;1"),
            "an entity or character reference",
        ),
        (
            with("<Version>1", "<Version>&#65;"),
            "an entity or character reference",
        ),
        (
            with("<Version>1", "<Version>>1"),
            "a '>' in text or an attribute value",
        ),
        (
            with("<Guid>", "<Guid a='1'>"),
            "an attribute not of the form name=\"value\"",
        ),
        (
            with("<HostedNode>", "<HostedNode \u{e9}>"),
            "a tag without a name",
        ),
        (
            with("</Guid>", "</Gu\u{e9}d>"),
            "an end tag not closed by '>'",
        ),
        (
            format!("<?xml version=\"1.0\"?>{good}"),
            "a declaration or processing instruction",
        ),
        (
            with("<Content>", "<Content><?pi x?>"),
            "a declaration or processing instruction",
        ),
        (
            with("<Content>", "<Content><!-- c -->"),
            "a comment, CDATA or doctype",
        ),
        (
            with("<Guid>", "<Guid><![CDATA[x]]>"),
            "a comment, CDATA or doctype",
        ),
        (format!("<!DOCTYPE x>{good}"), "a comment, CDATA or doctype"),
        (
            with("<Content>", "<Content>< HostedNode/>"),
            "a tag without a name",
        ),
        (with("<Content>", "<Content><1/>"), "a tag without a name"),
        (with("</Content>", "</>"), "a tag without a name"),
        (
            with("</Content>", "</Content x>"),
            "an end tag not closed by '>'",
        ),
        (
            with("</Content>", "</Contents>"),
            "an end tag that does not match its element",
        ),
        (
            with("</Guid>", "</GUID>"),
            "an end tag that does not match its element",
        ),
        (
            format!("{good}</InkSegment>"),
            "an end tag that does not match its element",
        ),
        (
            with("X=\"100\"", "X='100'"),
            "an attribute not of the form name=\"value\"",
        ),
        (
            with("X=\"100\"", "X = \"100\""),
            "an attribute not of the form name=\"value\"",
        ),
        (
            with("X=\"100\"", "X=100"),
            "an attribute not of the form name=\"value\"",
        ),
        (
            with("X=\"100\"", "X"),
            "an attribute not of the form name=\"value\"",
        ),
        (
            with("X=\"100\"", "X=\"1<0\""),
            "an attribute value with '<', or unclosed",
        ),
        (
            good[..good.find("X=\"100").unwrap() + 4].to_string(),
            "an attribute value with '<', or unclosed",
        ),
        // Re-check N1: a bad byte in an attribute value outside any node (here the root's).
        (
            with("modi:richink\"", "modi:rich&ink\""),
            "an entity or character reference",
        ),
        (
            with("modi:richink\"", "modi:rich>ink\""),
            "a '>' in text or an attribute value",
        ),
        (
            with("modi:richink\"", "modi:rich\x01ink\""),
            "a byte that is not printable ASCII",
        ),
        (
            with("modi:richink\"", "modi:rich\u{e9}ink\""),
            "a byte that is not printable ASCII",
        ),
        (
            with("X=\"100\" Y", "X=\"100\"Y"),
            "a tag not of the form <name attr=\"value\">",
        ),
        (
            with("<Content>", "<Content\"x\">"),
            "a tag not of the form <name attr=\"value\">",
        ),
        (with("<Content>", "<Content/ >"), "a tag not closed by '>'"),
        (with("<Content>", "<Content/x>"), "a tag not closed by '>'"),
        (
            good[..good.len() - 1].to_string(),
            "an end tag not closed by '>'",
        ),
        (
            good[..good.len() - "</InkSegment>".len()].to_string(),
            "the XML ends before the root's end tag",
        ),
        (
            good[..good.find("</Guid>").unwrap()].to_string(),
            "the XML ends before the root's end tag",
        ),
        (String::new(), "the XML ends before the root's end tag"),
        (
            " \r\n\t ".to_string(),
            "the XML ends before the root's end tag",
        ),
        (
            good.replace("InkSegment", "InkSegments"),
            "the root is not an InkSegment element",
        ),
        (format!("x{good}"), "the root is not an InkSegment element"),
        (
            format!("<InkSegment xmlns=\"{NAMESPACE}\"/>"),
            "an empty InkSegment root, without Content",
        ),
        (
            good.replacen(NAMESPACE, "urn:other", 1),
            "a root attribute other than its namespace",
        ),
        (
            good.replacen("xmlns=", "xmlns:x=", 1),
            "a root attribute other than its namespace",
        ),
        (
            good.replacen("<InkSegment ", "<InkSegment a=\"b\" ", 1),
            "a root attribute other than its namespace",
        ),
        (
            good.replacen(&format!(" xmlns=\"{NAMESPACE}\""), "", 1),
            "the root has not its one namespace",
        ),
        (
            good.replacen(
                &format!("xmlns=\"{NAMESPACE}\""),
                &format!("xmlns=\"{NAMESPACE}\" xmlns=\"{NAMESPACE}\""),
                1,
            ),
            "the root has not its one namespace",
        ),
        (with("<Version>", "x<Version>"), "text in the root"),
        (
            with("</Content>", "</Content><Version>1</Version>"),
            "an element after Content",
        ),
        (
            with("</Content>", "</Content><Content/>"),
            "an element after Content",
        ),
        (
            with("<Content>", "<Content a=\"b\">"),
            "attributes on Content",
        ),
        (
            with("<Version>", "<Author>x</Author><Version>"),
            "an unknown element in the root",
        ),
        (
            with("<Version>", "<HostedNode/><Version>"),
            "an unknown element in the root",
        ),
        (
            with(
                "<Version>1</Version>",
                "<Version>1</Version><Version>1</Version>",
            ),
            "a root element twice",
        ),
        (
            with("<Version>1</Version>", "<Version a=\"b\">1</Version>"),
            "a root element not of text alone",
        ),
        (
            with("<Version>1</Version>", "<Version><a/></Version>"),
            "a root element not of text alone",
        ),
        (
            with("<Version>1</Version>", "<Version>1<a/>2</Version>"),
            "a root element not of text alone",
        ),
        (
            segment_with(LEAVES, "").replace("<Content></Content>", ""),
            "no Content element",
        ),
        (format!("{good}<InkSegment/>"), "something after the root"),
        (format!("{good} x"), "something after the root"),
        (with("<HostedNode>", "x<HostedNode>"), "text in Content"),
    ];
    for (xml, detail) in &cases {
        whole(xml, detail);
    }
}

#[test]
fn depth_64_and_65() {
    // The lexer's stack of open elements: 64 read; 65 in a node is that node's `work` (spec 0001
    // §8 "Nodes' XML depth": mark left out) and the next node is read. Root and Content are two;
    // the rest an element Content does not know (a node of fault `xml`).
    let deep = |d: usize| {
        let inner = d - 2;
        let open: String = (0..inner).map(|_| "<a>").collect();
        let close: String = (0..inner).map(|_| "</a>").collect();
        segment_with(LEAVES, &format!("{open}{close}{}", pen().xml()))
    };
    let v = nodes(leak(deep(MAX_XML_DEPTH))).unwrap();
    assert_eq!(v.len(), 2);
    let u = v[0].unwrap_err();
    assert_eq!(
        (u.kind, u.fault, u.detail, u.bounds),
        (
            None,
            Fault::Xml,
            "an element in Content other than HostedNode",
            None
        )
    );
    assert!(v[1].is_ok());
    let v = nodes(leak(deep(MAX_XML_DEPTH + 1))).unwrap();
    assert_eq!(v.len(), 2);
    let u = v[0].unwrap_err();
    assert_eq!(
        (u.kind, u.fault, u.detail, u.bounds),
        (None, Fault::Work, "elements nested over 64 deep", None)
    );
    assert!(v[1].is_ok());
    // Past the cap in a node the end tags are still matched (re-check N2): one that closes
    // nothing open is broken markup, the whole tag's.
    let unnamed = deep(MAX_XML_DEPTH + 3).replacen("</a></a></a>", "</x></y></z>", 1);
    assert_eq!(
        whole_fault(&unnamed),
        (Fault::Xml, "an end tag that does not match its element")
    );
    // Outside a node (in a root leaf) past the cap is still the whole tag's, `work`.
    let open: String = (0..MAX_XML_DEPTH - 1).map(|_| "<a>").collect();
    let close: String = (0..MAX_XML_DEPTH - 1).map(|_| "</a>").collect();
    let leaf = |o: &str, c: &str| {
        segment(&[pen()]).replacen(
            "<Version>1</Version>",
            &format!("<Version>{o}{c}</Version>"),
            1,
        )
    };
    // 64 deep in a leaf: read to the leaf's rule.
    whole(
        &leaf(&open[3..], &close[4..]),
        "a root element not of text alone",
    );
    assert_eq!(
        whole_fault(&leaf(&open, &close)),
        (Fault::Work, "elements nested over 64 deep")
    );
    // Empty elements do not nest.
    let flat: String = (0..1000).map(|_| "<a/>").collect();
    let xml = segment_with(LEAVES, &format!("<b>{flat}</b>"));
    assert_eq!(nodes(&xml).unwrap().len(), 1);
}

// ---------------------------------------------------------------- one node's faults

#[test]
fn elements_in_content_other_than_hosted_node() {
    for other in ["<Other/>", "<Other>x</Other>"] {
        let xml = segment_with(LEAVES, &format!("{other}{}", pen().xml()));
        let v = nodes(&xml).unwrap();
        assert_eq!(v.len(), 2, "{other}");
        let u = v[0].unwrap_err();
        assert_eq!(
            (u.kind, u.fault, u.detail, u.bounds),
            (
                None,
                Fault::Xml,
                "an element in Content other than HostedNode",
                None
            )
        );
        assert!(v[1].is_ok());
    }
}

#[test]
fn a_hosted_node_with_attributes_says_so_with_its_kind_and_box() {
    // Review F11: the detail named another element, and the kind and box were lost.
    let empty = segment_with(LEAVES, &format!("<HostedNode a=\"b\"/>{}", pen().xml()));
    let v = nodes(&empty).unwrap();
    assert_eq!(v.len(), 2);
    let u = v[0].unwrap_err();
    assert_eq!(
        (u.kind, u.fault, u.detail, u.bounds),
        (None, Fault::Xml, "HostedNode with attributes", None)
    );
    assert!(v[1].is_ok());
    middle_node(
        "<HostedNode>",
        "<HostedNode a=\"1\">",
        Fault::Xml,
        "HostedNode with attributes",
    );
}

/// Three ink nodes, the middle one changed by `from` -> `to`: the first and last are read, the
/// middle one has this fault and detail, its kind and box kept.
fn middle_node(from: &str, to: &str, fault: Fault, detail: &str) {
    middle_node_box(from, to, fault, detail, Some(BOUNDS));
}

/// [`middle_node`] with the box the fault carries (`None` when the change is in the box).
fn middle_node_box(from: &str, to: &str, fault: Fault, detail: &str, bounds: Option<Rect>) {
    let node = pen().xml();
    assert!(node.contains(from), "{from}");
    let bad = node.replacen(from, to, 1);
    let xml = segment_with(LEAVES, &format!("{node}{bad}{node}"));
    let v = nodes(leak(xml)).unwrap_or_else(|d| panic!("whole tag: {d}, wanted {detail}"));
    assert_eq!(v.len(), 3, "{detail}");
    assert!(v[0].is_ok() && v[2].is_ok(), "{detail}");
    let u = v[1].unwrap_err();
    assert_eq!(
        (u.kind, u.fault, u.detail, u.bounds),
        (Some(Kind::Ink), fault, detail, bounds),
    );
}

#[test]
fn a_text_fault_in_a_node_is_that_nodes() {
    // Review F2: one byte in one node's character data lost every mark of the page. Claude's call:
    // markup faults are the tag's, text faults the node's.
    let x = Fault::Xml;
    let ascii = "a byte that is not printable ASCII";
    middle_node("base64:", "base64:\u{e9}", x, ascii);
    middle_node("base64:", "base64:\x01", x, ascii);
    middle_node("base64:", "base64:\x7f", x, ascii);
    middle_node("<Guid>", "<Guid>\u{e9}", x, ascii);
    middle_node(
        "<Guid>",
        "<Guid>&amp;",
        x,
        "an entity or character reference",
    );
    middle_node(
        "<Guid>",
        "<Guid>&#65;",
        x,
        "an entity or character reference",
    );
    middle_node(
        "base64:",
        "base64:&amp;",
        x,
        "an entity or character reference",
    );
    middle_node(
        "base64:",
        "base64:>",
        x,
        "a '>' in text or an attribute value",
    );
    // Between the node's elements too.
    middle_node("<Guid>", "\u{e9}<Guid>", x, ascii);
    // The first of two is named.
    middle_node("base64:", "base64:>&\u{e9}", x, ascii);
}

#[test]
fn an_attribute_value_fault_in_a_node_is_that_nodes() {
    // Re-check N1: one flipped bit in a box digit lost the page (0x31 -> 0xb1, a control byte, `&`)
    // or one node (`>`, read as a box number). MDI-FORMAT §13.8: a bad byte in an attribute value
    // inside a node is that node's `xml`; the quotes still end the value, so the next node is read.
    // The box is the one changed, so the fault carries none.
    let x = Fault::Xml;
    let ascii = "a byte that is not printable ASCII";
    let in_box = |to: &str, detail: &str| middle_node_box("X=\"100\"", to, x, detail, None);
    in_box("X=\"1\u{b1}0\"", ascii);
    in_box("X=\"1\x010\"", ascii);
    in_box("X=\"1\x7f0\"", ascii);
    in_box("X=\"1&0\"", "an entity or character reference");
    in_box("X=\"1>0\"", "a '>' in text or an attribute value");
    // In a value that is not a box's too, and the node's first fault named.
    middle_node(
        "<Guid>",
        "<Guid a=\"&\">",
        x,
        "an entity or character reference",
    );
    // A '<' or a value with no closing quote is still the whole tag's: the node's end is lost.
    let node = pen().xml();
    for to in ["X=\"1<0\"", "X=\"100"] {
        let bad = node.replacen("X=\"100\"", to, 1);
        let xml = segment_with(LEAVES, &format!("{node}{bad}{node}"));
        assert!(nodes(&xml).is_err(), "{to}");
    }
}

#[test]
fn too_deep_in_a_hosted_node_is_that_nodes_work() {
    // Review F1: 70 deep in one node lost the whole tag (`xml`); spec 0001 §8 says that mark is
    // left out (`work`). The HostedNode is at depth 3: 61 more are 64, 62 are 65.
    let nest = |n: usize| -> String {
        let open: String = (0..n).map(|_| "<a>").collect();
        let close: String = (0..n).map(|_| "</a>").collect();
        format!("{open}{close}</HostedNode>")
    };
    middle_node(
        "</HostedNode>",
        &nest(70),
        Fault::Work,
        "elements nested over 64 deep",
    );
    middle_node(
        "</HostedNode>",
        &nest(MAX_XML_DEPTH - 2),
        Fault::Work,
        "elements nested over 64 deep",
    );
    // 64 deep: read, and the extra element is the node's shape fault.
    middle_node(
        "</HostedNode>",
        &nest(MAX_XML_DEPTH - 3),
        Fault::Xml,
        "a node's elements not as 13.2 orders them",
    );
}

#[test]
fn deep_end_tags_in_a_node_are_still_matched_to_4096() {
    // Re-check N2: past 64 in a node the end tags were counted, not matched, so a `</HostedNode>`
    // there closed a deep element and the next whole node was swallowed into the deep one: 4 nodes
    // in the XML, 3 handed out. Spec 0001 §8 "Nodes' XML depth": names matched to 4096.
    let node = pen().xml();
    let deep_a = |n: usize| -> (String, String) {
        (
            (0..n).map(|_| "<a>").collect(),
            (0..n).map(|_| "</a>").collect(),
        )
    };
    // The HostedNode is at depth 3: 61 `<a>` then `<b>` are 65 deep.
    let (open, close) = deep_a(61);
    let swallowing = node.replacen(
        "<Guid>",
        &format!("{open}<b></HostedNode>{node}{close}<Guid>"),
        1,
    );
    let xml = segment_with(LEAVES, &format!("{node}{swallowing}{node}"));
    assert_eq!(xml.matches("<HostedNode>").count(), 4);
    assert_eq!(
        whole_fault(&xml),
        (Fault::Xml, "an end tag that does not match its element")
    );
    // Depth 4096 in a node: that node is `work`, its end found by matched names, the next read.
    let at = |depth: usize| {
        let (open, close) = deep_a(depth - 3);
        let bad = node.replacen("</HostedNode>", &format!("{open}{close}</HostedNode>"), 1);
        segment_with(LEAVES, &format!("{node}{bad}{node}"))
    };
    let v = nodes(leak(at(MAX_XML_NAMES))).unwrap();
    assert_eq!(v.len(), 3);
    assert!(v[0].is_ok() && v[2].is_ok());
    let u = v[1].unwrap_err();
    assert_eq!(
        (u.kind, u.fault, u.detail, u.bounds),
        (
            Some(Kind::Ink),
            Fault::Work,
            "elements nested over 64 deep",
            Some(BOUNDS)
        )
    );
    // 4097: the whole tag is `work`.
    assert_eq!(
        whole_fault(&at(MAX_XML_NAMES + 1)),
        (Fault::Work, "elements nested over 4096 deep")
    );
    // A mismatched end tag at 4096 is still found.
    let (open, close) = deep_a(MAX_XML_NAMES - 3);
    let wrong = node.replacen(
        "</HostedNode>",
        &format!("{open}</x>{}</HostedNode>", &close[4..]),
        1,
    );
    let xml = segment_with(LEAVES, &format!("{node}{wrong}{node}"));
    assert_eq!(
        whole_fault(&xml),
        (Fault::Xml, "an end tag that does not match its element")
    );
}

#[test]
fn the_lexers_end_fault_is_what_every_level_returns() {
    // Review F10: the readers' own "ends inside" words were dead; the lexer's one fault is
    // returned at every level where the data can end.
    let good = segment(&[pen()]);
    // Just after the root's open tag, in a root leaf, in Content, in a node, in a node's element,
    // in its content's element, after the node, after Content.
    let mut ends = vec![good.find("<Version>").unwrap()];
    for cut in [
        "<Version>",
        "<Content>",
        "<HostedNode>",
        "<Guid>",
        "<HostedContent>",
        "<InkStroke>",
        "</HostedNode>",
        "</Content>",
    ] {
        ends.push(good.find(cut).unwrap() + cut.len());
    }
    for end in ends {
        whole(&good[..end], "the XML ends before the root's end tag");
    }
    whole("", "the XML ends before the root's end tag");
    whole(" \n", "the XML ends before the root's end tag");
}

#[test]
fn node_shape_faults() {
    let ink = Some(Kind::Ink);
    let b = Some(BOUNDS);
    let node = pen().xml();
    let edit = |from: &str, to: &str| {
        assert!(node.contains(from), "{from}");
        let xml = node.replacen(from, to, 1);
        let v = nodes(leak(segment_with(LEAVES, &xml))).unwrap();
        assert_eq!(v.len(), 1);
        v[0].unwrap_err()
    };
    let edit_all = |from: &str, to: &str| {
        let v = nodes(leak(segment_with(LEAVES, &node.replace(from, to)))).unwrap();
        v[0].unwrap_err()
    };
    let check = |u: Unsupported, kind, fault, detail: &str, bounds| {
        assert_eq!((u.fault, u.detail), (fault, detail));
        assert_eq!((u.kind, u.bounds), (kind, bounds), "{detail}");
    };
    check(
        edit("<Guid>", "x<Guid>"),
        ink,
        Fault::Xml,
        "text in a node",
        b,
    );
    check(
        edit("<BoundingRect ", "<Guid>x</Guid><BoundingRect "),
        None,
        Fault::Xml,
        "a node's elements not as 13.2 orders them",
        None,
    );
    check(
        edit("<Guid>", "<Extra/><Guid>"),
        None,
        Fault::Xml,
        "a node's elements not as 13.2 orders them",
        b,
    );
    check(
        edit(
            "<Guid>",
            &format!("<BoundingRect {}/><Guid>", rect(1, 1, 1, 1)),
        ),
        None,
        Fault::Xml,
        "a node's elements not as 13.2 orders them",
        b,
    );
    check(
        edit("</HostedNode>", "<Guid/></HostedNode>"),
        ink,
        Fault::Xml,
        "a node's elements not as 13.2 orders them",
        b,
    );
    check(
        edit(&format!("<Guid>{GUID_INK}</Guid>"), ""),
        None,
        Fault::Xml,
        "a node's elements not as 13.2 orders them",
        b,
    );
    for missing in ["<HostedContent>", "<HostedBoundingRect "] {
        let start = node.find(missing).unwrap();
        let end = node.find("</HostedNode>").unwrap();
        let cut = format!("{}{}", &node[..start], &node[end..]);
        let v = nodes(leak(segment_with(LEAVES, &cut))).unwrap();
        check(
            v[0].unwrap_err(),
            None,
            Fault::Xml,
            "a node without one of its elements",
            b,
        );
    }
    let v = nodes(leak(segment_with(
        LEAVES,
        "<HostedNode/><HostedNode></HostedNode>",
    )))
    .unwrap();
    for u in v {
        check(
            u.unwrap_err(),
            None,
            Fault::Xml,
            "a node without one of its elements",
            None,
        );
    }
    check(
        edit("<InkStroke>base64:aXNm</InkStroke>", ""),
        None,
        Fault::Kind,
        "a node without content",
        b,
    );
    check(
        edit("</InkStroke>", "</InkStroke><Text>x</Text>"),
        ink,
        Fault::Xml,
        "HostedContent not one element alone",
        b,
    );
    check(
        edit("</InkStroke>", "</InkStroke>x"),
        ink,
        Fault::Xml,
        "HostedContent not one element alone",
        b,
    );
    check(
        edit("<HostedContent>", "<HostedContent a=\"b\">"),
        ink,
        Fault::Xml,
        "HostedContent not one element alone",
        b,
    );
    for other in ["Ink", "Picture", "inkstroke"] {
        check(
            edit_all("InkStroke>", &format!("{other}>")),
            None,
            Fault::Kind,
            "content other than InkStroke, Text or Image",
            b,
        );
    }
    check(
        edit(
            &format!("<Guid>{GUID_INK}</Guid>"),
            &format!("<Guid a=\"b\">{GUID_INK}</Guid>"),
        ),
        ink,
        Fault::Xml,
        "Guid not of text alone",
        b,
    );
    check(
        edit(&format!("<Guid>{GUID_INK}</Guid>"), "<Guid><a/></Guid>"),
        ink,
        Fault::Xml,
        "Guid not of text alone",
        b,
    );
    for g in [
        GUID_TEXT,
        GUID_PICTURE,
        "",
        "{abd96a7b-942d-41f2-9402-8b6728324524}",
    ] {
        check(
            edit(GUID_INK, g),
            ink,
            Fault::Kind,
            "a Guid that is not its kind's",
            b,
        );
    }
    // A Guid with blanks round it is its kind's.
    let v = nodes(leak(segment_with(
        LEAVES,
        &node.replacen(GUID_INK, &format!("\r\n {GUID_INK} \t"), 1),
    )))
    .unwrap();
    assert!(v[0].is_ok());
    check(
        edit("<InkStroke>", "<InkStroke a=\"b\">"),
        ink,
        Fault::Xml,
        "content not of text alone",
        b,
    );
    check(
        edit("<InkStroke>", "<InkStroke><a/>"),
        ink,
        Fault::Xml,
        "content not of text alone",
        b,
    );
    for t in ["aXNm", "Base64:aXNm", " base64:aXNm", "base64 :aXNm"] {
        check(
            edit("base64:aXNm", t),
            ink,
            Fault::Base64,
            "content that is not base64:",
            b,
        );
    }
    check(
        edit("base64:aXNm", ""),
        ink,
        Fault::Base64,
        "content that is not base64:",
        b,
    );
    // The base64 itself is the payload's: here it is any text after the prefix.
    let v = nodes(leak(segment_with(
        LEAVES,
        &node.replacen("base64:aXNm", "base64:!!", 1),
    )))
    .unwrap();
    assert_eq!(v[0].unwrap().base64, b"!!");
}

#[test]
fn box_numbers() {
    // Whole numbers below 2^31 in size; width and height not negative (§13.8). Claude's call 6:
    // no `+`, no blanks; -2^31 refused.
    let read_box = |attrs: String| {
        let mut n = pen();
        n.hosted = attrs;
        let xml = segment(&[n]);
        let v = nodes(&xml).unwrap();
        v[0].map(|n| n.hosted).map_err(|u| (u.fault, u.detail))
    };
    let num = "a box number not a whole number below 2^31";
    for (x, want) in [
        ("2147483647", Ok(i32::MAX)),
        ("-2147483647", Ok(-i32::MAX)),
        ("0", Ok(0)),
        ("-0", Ok(0)),
        ("007", Ok(7)),
        ("2147483648", Err((Fault::Box, num))),
        ("-2147483648", Err((Fault::Box, num))),
        ("99999999999999999999999", Err((Fault::Box, num))),
        ("+1", Err((Fault::Box, num))),
        ("1.0", Err((Fault::Box, num))),
        ("", Err((Fault::Box, num))),
        ("-", Err((Fault::Box, num))),
        (" 1", Err((Fault::Box, num))),
        ("1e3", Err((Fault::Box, num))),
        ("0x10", Err((Fault::Box, num))),
    ] {
        let attrs = format!("X=\"{x}\" Y=\"0\" Width=\"1\" Height=\"1\"");
        assert_eq!(read_box(attrs).map(|r| r.x), want, "{x:?}");
    }
    for (w, h) in [(-1, 0), (0, -1)] {
        assert_eq!(
            read_box(rect(0, 0, w, h)),
            Err((Fault::Box, "a box of negative width or height"))
        );
    }
    assert_eq!(
        read_box(rect(0, 0, i64::from(i32::MAX), 0)).map(|r| r.width),
        Ok(i32::MAX)
    );
    let shape = [
        (
            format!("{} Z=\"1\"", rect(0, 0, 1, 1)),
            "a box attribute other than X, Y, Width, Height",
        ),
        (
            format!("{} x=\"1\"", rect(0, 0, 1, 1)),
            "a box attribute other than X, Y, Width, Height",
        ),
        (
            format!("{} X=\"1\"", rect(0, 0, 1, 1)),
            "a box attribute twice",
        ),
        (
            "X=\"0\" Y=\"0\" Width=\"1\"".to_string(),
            "a box without one of X, Y, Width, Height",
        ),
        (String::new(), "a box without one of X, Y, Width, Height"),
    ];
    for (attrs, detail) in shape {
        assert_eq!(read_box(attrs), Err((Fault::Xml, detail)));
    }
    // A box with content.
    let n = pen();
    let xml = segment(std::slice::from_ref(&n)).replacen(
        &format!("<HostedBoundingRect {}/>", n.hosted),
        &format!("<HostedBoundingRect {}>1</HostedBoundingRect>", n.hosted),
        1,
    );
    let u = nodes(&xml).unwrap()[0].unwrap_err();
    assert_eq!((u.fault, u.detail), (Fault::Xml, "a box with content"));
    // A bad BoundingRect: the node carries no box.
    let mut n = NodeXml::note(&[0; 12]);
    n.bounds = rect(0, 0, -1, 1);
    node_fault(
        &n,
        Some(Kind::Text),
        Fault::Box,
        "a box of negative width or height",
        None,
    );
}

#[test]
fn transform_values() {
    let read_tr = |attrs: String| {
        let mut n = NodeXml::picture(&[1]);
        n.transform = Some(attrs);
        let xml = segment(&[n]);
        let v = nodes(&xml).unwrap();
        v[0].map(|n| n.transform).map_err(|u| (u.fault, u.detail))
    };
    let plain = "a matrix value not a plain decimal to 10^6";
    for bad in [
        "1e3",
        "1,5",
        "",
        "inf",
        "NaN",
        "-",
        ".",
        "1.2.3",
        "--1",
        "+-1",
        " 1",
        "1000000.1",
        "-1000000.5",
        "0x1",
    ] {
        assert_eq!(
            read_tr(scale("1", bad, "1", "0")),
            Err((Fault::Transform, plain)),
            "{bad:?}"
        );
    }
    let fixed = "Mat2, 4, 7, 8 not 0 or Mat9 not 1";
    for (i, v) in [
        (2, "1"),
        (4, "0.001"),
        (7, "-1"),
        (8, "2"),
        (9, "0"),
        (9, "1.5"),
    ] {
        let attrs = scale("1", "0", "1", "0").replace(
            &format!("Mat{i}=\"{}\"", if i == 9 { "1" } else { "0" }),
            &format!("Mat{i}=\"{v}\""),
        );
        assert_eq!(read_tr(attrs), Err((Fault::Transform, fixed)), "Mat{i} {v}");
    }
    // -0 equals 0.
    let neg_zero = scale("1", "0", "1", "0").replace("Mat2=\"0\"", "Mat2=\"-0\"");
    assert!(read_tr(neg_zero).is_ok());
    for (sx, sy) in [("0", "1"), ("1", "0"), ("-1", "1"), ("1", "-0.5")] {
        assert_eq!(
            read_tr(scale(sx, "0", sy, "0")),
            Err((Fault::Transform, "Mat1 or Mat5 not above 0"))
        );
    }
    let s = scale("1", "0", "1", "0");
    for (attrs, detail) in [
        (
            format!("{s} Mat10=\"0\""),
            "a transform attribute other than Mat1..Mat9",
        ),
        (format!("{s} Mat1=\"1\""), "a matrix value twice"),
        (
            s.replace(" Mat9=\"1\"", ""),
            "a transform without one of Mat1..Mat9",
        ),
    ] {
        assert_eq!(read_tr(attrs), Err((Fault::Xml, detail)));
    }
    let n = NodeXml::picture(&[1]);
    let mut t = n.clone();
    t.transform = Some(s.clone());
    let xml = segment(&[t]).replacen(
        &format!("<ScalarTransform {s}/>"),
        &format!("<ScalarTransform {s}>x</ScalarTransform>"),
        1,
    );
    let u = nodes(&xml).unwrap()[0].unwrap_err();
    assert_eq!(
        (u.fault, u.detail, u.kind),
        (Fault::Xml, "a transform with content", Some(Kind::Picture))
    );
}

#[test]
fn gap_ink_node_with_a_transform() {
    // Spec gap (call 7): no ink node has a transform; one that has is `transform`.
    let mut n = pen();
    n.transform = Some(scale("1", "0", "1", "0"));
    node_fault(
        &n,
        Some(Kind::Ink),
        Fault::Transform,
        "an ink node with a transform",
        Some(BOUNDS),
    );
}

#[test]
fn a_transform_after_the_guid_is_out_of_order() {
    let n = NodeXml::note(&[0; 12]);
    let s = scale("1", "0", "1", "0");
    let xml = segment(std::slice::from_ref(&n)).replacen(
        "</Guid>",
        &format!("</Guid><ScalarTransform {s}/>"),
        1,
    );
    let u = nodes(&xml).unwrap()[0].unwrap_err();
    assert_eq!(
        (u.fault, u.detail),
        (Fault::Xml, "a node's elements not as 13.2 orders them")
    );
}

#[test]
fn many_nodes_each_handed_out() {
    let ns: Vec<NodeXml> = (0..500).map(|i| NodeXml::ink(&[i as u8; 7])).collect();
    let xml = segment(&ns);
    let v = nodes(&xml).unwrap();
    assert_eq!(v.len(), 500);
    assert!(v.iter().all(Result::is_ok));
}

#[test]
fn cut_and_changed_at_every_byte_never_panics() {
    let xml = segment(&three_nodes());
    let b = xml.as_bytes();
    let read_bytes = |d: &[u8]| {
        let mut n = 0usize;
        let r = read(d, |_| n += 1);
        (r, n)
    };
    for cut in 0..b.len() {
        // A cut XML is never whole.
        assert!(read_bytes(&b[..cut]).0.is_err(), "cut {cut}");
    }
    let mut rng = Rng::new(132);
    for at in 0..b.len() {
        for v in [
            b'<',
            b'>',
            b'/',
            b'"',
            b'=',
            b' ',
            b'&',
            0,
            0x80,
            b'A',
            rng.byte(),
        ] {
            let mut c = b.to_vec();
            c[at] = v;
            let (r, n) = read_bytes(&c);
            // A change inside one node leaves the count of nodes alone, or the tag is unread.
            if r.is_ok() {
                assert!(n <= 4, "at {at}: {n} nodes");
            }
        }
    }
}

#[test]
fn a_bad_value_in_a_content_childs_own_tag_is_that_nodes_open_or_empty() {
    // Re-check R1: a bad byte in an attribute value of the node's own open tag lost the whole tag
    // when the element was empty (`enter_node` never ran). MDI-FORMAT §13.8: it is the node's
    // `xml`, and the next node is read, for a HostedNode and any other element of Content.
    let ascii = "a byte that is not printable ASCII";
    let values = [
        ("\x01", ascii),
        ("\u{e9}", ascii),
        ("&amp;", "an entity or character reference"),
        (">", "a '>' in text or an attribute value"),
    ];
    for (value, detail) in values {
        for name in ["HostedNode", "Foo"] {
            for empty in [false, true] {
                let tag = if empty {
                    format!("<{name} a=\"{value}\"/>")
                } else {
                    format!("<{name} a=\"{value}\"></{name}>")
                };
                let xml =
                    segment_with(LEAVES, &format!("{tag}{}{tag}{}", pen().xml(), pen().xml()));
                let v = nodes(&xml).unwrap_or_else(|d| panic!("{tag}: whole tag: {d}"));
                assert_eq!(v.len(), 4, "{tag}");
                for i in [0, 2] {
                    let u = v[i].unwrap_err();
                    assert_eq!((u.fault, u.detail), (Fault::Xml, detail), "{tag}");
                }
                assert!(v[1].is_ok() && v[3].is_ok(), "{tag}");
            }
        }
    }
}

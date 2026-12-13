//! The text runs of a content stream as krilla writes them (`q … cm`, then `BT … Tf … Tm (…) TJ
//! ET`, `Q`), read back token by token, and grouped into the words of a text layer: one word is its
//! runs one after the other under one `cm`, each run starting where the last ended. Each binary
//! takes what it needs.
#![allow(dead_code)]

/// One run of glyphs: the `cm` it is drawn under, its font's name and size, its text matrix and its
/// glyphs (two bytes each).
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub ctm: [f64; 6],
    pub font: String,
    pub size: f64,
    pub tm: [f64; 6],
    pub glyphs: Vec<u16>,
}

/// What a content stream draws, in order: a picture (`Do`), a run of text, or a path painted.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Image,
    Text(Run),
    Paint(String),
}

/// A word of the layer read back: its box in points, y down on the page, and its runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub bbox: [f64; 4],
    pub runs: Vec<Run>,
    /// Whether each run starts where the one before it ended (0.5 em a glyph).
    pub joined: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Str(Vec<u8>),
    Open,
    Close,
    Op(String),
}

fn delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn white(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' | b'\0')
}

/// A literal string from just after its `(`: its bytes and where it ends.
fn literal(s: &[u8], mut at: usize) -> (Vec<u8>, usize) {
    let (mut out, mut depth) = (vec![], 1);
    while at < s.len() {
        let b = s[at];
        at += 1;
        match b {
            b'\\' => {
                let Some(&e) = s.get(at) else { break };
                at += 1;
                match e {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'0'..=b'7' => {
                        let mut v = u32::from(e - b'0');
                        for _ in 0..2 {
                            match s.get(at) {
                                Some(&d @ b'0'..=b'7') => {
                                    v = v * 8 + u32::from(d - b'0');
                                    at += 1;
                                }
                                _ => break,
                            }
                        }
                        out.push(v as u8);
                    }
                    b'\r' => {
                        if s.get(at) == Some(&b'\n') {
                            at += 1;
                        }
                    }
                    b'\n' => {}
                    other => out.push(other),
                }
            }
            b'(' => {
                depth += 1;
                out.push(b);
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                out.push(b);
            }
            _ => out.push(b),
        }
    }
    (out, at)
}

fn tokens(s: &[u8]) -> Vec<Token> {
    let mut out = vec![];
    let mut at = 0;
    while at < s.len() {
        let b = s[at];
        if white(b) {
            at += 1;
        } else if b == b'%' {
            while at < s.len() && s[at] != b'\n' && s[at] != b'\r' {
                at += 1;
            }
        } else if b == b'(' {
            let (bytes, next) = literal(s, at + 1);
            out.push(Token::Str(bytes));
            at = next;
        } else if b == b'<' {
            let end = s[at..]
                .iter()
                .position(|&c| c == b'>')
                .map_or(s.len(), |e| at + e);
            let hex: Vec<u8> = s[at + 1..end]
                .iter()
                .copied()
                .filter(|c| c.is_ascii_hexdigit())
                .collect();
            let bytes = hex
                .chunks(2)
                .map(|p| {
                    let d = |c: u8| (c as char).to_digit(16).unwrap() as u8;
                    d(p[0]) * 16 + p.get(1).map_or(0, |&c| d(c))
                })
                .collect();
            out.push(Token::Str(bytes));
            at = end + 1;
        } else if b == b'[' {
            out.push(Token::Open);
            at += 1;
        } else if b == b']' {
            out.push(Token::Close);
            at += 1;
        } else {
            let start = if b == b'/' { at + 1 } else { at };
            let mut end = start;
            while end < s.len() && !white(s[end]) && !delimiter(s[end]) {
                end += 1;
            }
            let word = String::from_utf8_lossy(&s[start..end]).into_owned();
            out.push(if b == b'/' {
                Token::Name(word)
            } else if let Ok(n) = word.parse() {
                Token::Number(n)
            } else {
                Token::Op(word)
            });
            at = end.max(at + 1);
        }
    }
    out
}

/// `m` then `ctm`: the matrix of a `cm` under the current one.
fn times(m: [f64; 6], ctm: [f64; 6]) -> [f64; 6] {
    [
        m[0] * ctm[0] + m[1] * ctm[2],
        m[0] * ctm[1] + m[1] * ctm[3],
        m[2] * ctm[0] + m[3] * ctm[2],
        m[2] * ctm[1] + m[3] * ctm[3],
        m[4] * ctm[0] + m[5] * ctm[2] + ctm[4],
        m[4] * ctm[1] + m[5] * ctm[3] + ctm[5],
    ]
}

fn six(operands: &[Token]) -> [f64; 6] {
    let n: Vec<f64> = operands
        .iter()
        .filter_map(|t| match t {
            Token::Number(n) => Some(*n),
            _ => None,
        })
        .collect();
    assert!(n.len() >= 6, "six numbers: {operands:?}");
    let n = &n[n.len() - 6..];
    [n[0], n[1], n[2], n[3], n[4], n[5]]
}

/// What a content stream draws, in order.
pub fn events(content: &[u8]) -> Vec<Event> {
    const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut out = vec![];
    let (mut ctm, mut saved) = (IDENTITY, vec![]);
    let (mut font, mut size, mut tm) = (String::new(), 0.0, IDENTITY);
    let mut operands: Vec<Token> = vec![];
    for token in tokens(content) {
        let Token::Op(op) = token else {
            operands.push(token);
            continue;
        };
        match op.as_str() {
            "q" => saved.push(ctm),
            "Q" => ctm = saved.pop().expect("a q for each Q"),
            "cm" => ctm = times(six(&operands), ctm),
            "BT" => tm = IDENTITY,
            "Tf" => {
                if let [.., Token::Name(name), Token::Number(n)] = operands.as_slice() {
                    font = name.clone();
                    size = *n;
                }
            }
            "Tm" => tm = six(&operands),
            "TJ" | "Tj" => {
                let mut glyphs = vec![];
                for t in &operands {
                    match t {
                        Token::Str(bytes) => {
                            assert_eq!(bytes.len() % 2, 0, "two bytes a glyph");
                            glyphs
                                .extend(bytes.chunks(2).map(|p| u16::from_be_bytes([p[0], p[1]])));
                        }
                        // krilla moves no glyph off its advance.
                        Token::Number(n) => assert_eq!(*n, 0.0, "an adjustment in a TJ"),
                        _ => {}
                    }
                }
                out.push(Event::Text(Run {
                    ctm,
                    font: font.clone(),
                    size,
                    tm,
                    glyphs,
                }));
            }
            "Do" => out.push(Event::Image),
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "sh" => {
                out.push(Event::Paint(op.clone()));
            }
            _ => {}
        }
        operands.clear();
    }
    out
}

/// The runs of text of a content stream, in order.
pub fn runs(content: &[u8]) -> Vec<Run> {
    events(content)
        .into_iter()
        .filter_map(|e| match e {
            Event::Text(run) => Some(run),
            _ => None,
        })
        .collect()
}

/// The words of a text layer on a page `height` points tall: a word starts at a run whose origin
/// is 0 along its text, or whose `cm` is not the run before's; it goes on through each run after it
/// under the same `cm`. Its box is its glyphs' advances (0.5 em each) but the last (the space), by
/// the blank font's ascent (0.8 em) and descent (0.2 em), through the first run's `Tm` and the
/// `cm`, y turned down.
pub fn words(runs: &[Run], height: f64) -> Vec<Word> {
    let mut groups: Vec<Vec<Run>> = vec![];
    for run in runs {
        match groups.last_mut() {
            Some(g) if run.tm[4] != 0.0 && g[0].ctm == run.ctm => g.push(run.clone()),
            _ => groups.push(vec![run.clone()]),
        }
    }
    groups
        .into_iter()
        .map(|runs| {
            let first = &runs[0];
            let (size, tm, cm) = (first.size, first.tm, first.ctm);
            let mut pen = tm[4];
            let mut joined = true;
            for run in &runs {
                let tolerance = 1e-6 * pen.abs().max(1.0);
                joined &= (run.tm[4] - pen).abs() <= tolerance && run.size == size;
                pen = run.tm[4] + 0.5 * size * run.glyphs.len() as f64;
            }
            let glyphs: usize = runs.iter().map(|r| r.glyphs.len()).sum();
            let wide = 0.5 * size * glyphs.saturating_sub(1) as f64;
            let mut bbox = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for x in [0.0, wide] {
                for up in [-0.2 * size, 0.8 * size] {
                    let (tx, ty) = (
                        tm[0] * x + tm[2] * up + tm[4],
                        tm[1] * x + tm[3] * up + tm[5],
                    );
                    let px = cm[0] * tx + cm[2] * ty + cm[4];
                    let py = height - (cm[1] * tx + cm[3] * ty + cm[5]);
                    bbox = [
                        bbox[0].min(px),
                        bbox[1].min(py),
                        bbox[2].max(px),
                        bbox[3].max(py),
                    ];
                }
            }
            Word { bbox, runs, joined }
        })
        .collect()
}

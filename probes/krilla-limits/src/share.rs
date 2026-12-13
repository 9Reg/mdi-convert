// `share-fonts`: 3d's rebuild, check 1 (tables, composite walk) and check 2 (proof) over a set of font files.
// The parent runs one child a font (`share-font`), kills it after 30 s, and prints counts only.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};

fn be16(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o.checked_add(2)?).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize)
}
fn be32(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o.checked_add(4)?).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]) as usize)
}

type Tables<'a> = BTreeMap<[u8; 4], &'a [u8]>;

/// The directory. With `only`, just those tags are looked at (3d: a table that is not taken is not looked at).
fn directory<'a>(b: &'a [u8], only: Option<&[&[u8; 4]]>) -> Result<Tables<'a>, &'static str> {
    let n = be16(b, 4).ok_or("directory")?;
    let mut t = Tables::new();
    for i in 0..n {
        let e = 12 + 16 * i;
        let tag: [u8; 4] = b.get(e..e + 4).ok_or("directory")?.try_into().unwrap();
        if let Some(o) = only { if !o.iter().any(|x| **x == tag) { continue } }
        let (o, l) = (be32(b, e + 8).ok_or("directory")?, be32(b, e + 12).ok_or("directory")?);
        let d = b.get(o..o.checked_add(l).ok_or("directory")?).ok_or("directory")?;
        if t.insert(tag, d).is_some() { return Err("directory") }
    }
    Ok(t)
}

const TAKEN: [&[u8; 4]; 11] = [b"OS/2", b"cvt ", b"fpgm", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp", b"post", b"prep"];

fn name_records(name: &[u8]) -> Vec<(usize, Vec<u8>)> {
    let mut v = vec![];
    let (Some(c), Some(so)) = (be16(name, 2), be16(name, 4)) else { return v };
    for i in 0..c {
        let r = 6 + 12 * i;
        let (Some(p), Some(id), Some(l), Some(o)) = (be16(name, r), be16(name, r + 6), be16(name, r + 8), be16(name, r + 10)) else { break };
        if id != 6 { continue }
        if let Some(s) = name.get(so + o..so + o + l) { v.push((p, s.to_vec())) }
    }
    v
}
fn decode(p: usize, s: &[u8]) -> String {
    if p == 3 || p == 0 {
        let u: Vec<u16> = s.chunks_exact(2).map(|x| u16::from_be_bytes([x[0], x[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        s.iter().map(|&c| c as char).collect()
    }
}

struct Rebuilt {
    bytes: Vec<u8>,
    odd: BTreeSet<&'static str>,
    lastresort_file: bool,
}

fn checksum(d: &[u8]) -> u32 {
    d.chunks(4).fold(0u32, |a, c| { let mut w = [0u8; 4]; w[..c.len()].copy_from_slice(c); a.wrapping_add(u32::from_be_bytes(w)) })
}

fn rebuild(b: &[u8]) -> Result<Rebuilt, &'static str> {
    let mut want: Vec<&[u8; 4]> = TAKEN.to_vec();
    want.push(b"name");
    want.push(b"cmap");
    want.push(b"fvar");
    want.push(b"gvar");
    want.push(b"CFF ");
    want.push(b"CFF2");
    let t = directory(b, Some(&want))?; // the file as it came
    let ver = be32(b, 0).ok_or("directory")?;
    let mut odd = BTreeSet::new();
    if ver == 0x74727565 { odd.insert("sfnt-true"); }
    else if ver != 0x00010000 { return Err("not-truetype") }
    if t.contains_key(b"CFF ") || t.contains_key(b"CFF2") { return Err("cff") }
    if !t.contains_key(b"glyf") || !t.contains_key(b"loca") { return Err("no-glyf-loca") }
    if t.contains_key(b"fvar") || t.contains_key(b"gvar") { odd.insert("variable"); }
    if !t.contains_key(b"OS/2") { odd.insert("no-os2"); }
    // the name
    let recs = t.get(b"name").map(|n| name_records(n)).unwrap_or_default();
    let mut lastresort_file = false;
    let mut chosen: Option<String> = None;
    for pref in [3usize, 0, 1] { // 3d does not say which record: first of platform 3, else 0, else 1
        if let Some((p, s)) = recs.iter().find(|r| r.0 == pref) { chosen = Some(decode(*p, s)); break }
    }
    for (p, s) in &recs { if decode(*p, s) == "LastResort" { lastresort_file = true } }
    let full = chosen.unwrap_or_default();
    let mut kept: String = full.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(63).collect();
    if recs.is_empty() { odd.insert("name-none"); }
    if kept.is_empty() { kept = "MdiFont".into(); odd.insert("name-fallback"); }
    else if kept != full { odd.insert("name-changed"); }
    let u: Vec<u8> = kept.encode_utf16().flat_map(|c| c.to_be_bytes()).collect();
    let mut nm = vec![0, 0, 0, 1, 0, 18, 0, 3, 0, 1, 0x04, 0x09, 0, 6];
    nm.extend((u.len() as u16).to_be_bytes());
    nm.extend([0, 0]);
    nm.extend(u);
    let mut tabs: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    for tag in TAKEN { if let Some(d) = t.get(tag) { tabs.insert(*tag, d.to_vec()); } }
    tabs.insert(*b"name", nm);
    let n = tabs.len();
    let mut e = 0usize;
    while (2usize << e) <= n { e += 1 }
    let sr = 16 * (1usize << e);
    let mut out = vec![0, 1, 0, 0];
    out.extend((n as u16).to_be_bytes());
    out.extend((sr as u16).to_be_bytes());
    out.extend((e as u16).to_be_bytes());
    out.extend(((16 * n - sr) as u16).to_be_bytes());
    let mut off = 12 + 16 * n;
    for (tag, d) in &tabs {
        out.extend(tag);
        out.extend(checksum(d).to_be_bytes());
        out.extend((off as u32).to_be_bytes());
        out.extend((d.len() as u32).to_be_bytes());
        off += d.len().div_ceil(4) * 4;
    }
    for d in tabs.values() { out.extend(d); out.resize(out.len().div_ceil(4) * 4, 0); }
    Ok(Rebuilt { bytes: out, odd, lastresort_file })
}

#[derive(Default)]
struct Walk { depth: u64, total: u64 }

struct W<'a> { loca: Vec<usize>, glyf: &'a [u8], n: usize, st: Vec<u8>, v: Vec<(u64, u64, u64)>, md: u64, mc: u64, mp: u64 }
impl W<'_> {
    fn go(&mut self, g: usize, level: u32) -> Result<(), &'static str> {
        if level > 8 { return Err("walk-depth") }
        match self.st[g] { 1 => return Err("walk-loop"), 2 => return Ok(()), _ => {} }
        self.st[g] = 1;
        let (a, b) = (self.loca[g], self.loca[g + 1]);
        let r = &self.glyf[a..b];
        let (mut depth, mut comps, mut pts) = (0u64, 0u64, 0u64);
        if r.len() >= 10 {
            let nc = i16::from_be_bytes([r[0], r[1]]);
            if nc >= 0 {
                let last = be16(r, 10 + 2 * (nc as usize).saturating_sub(1)).filter(|_| nc > 0);
                pts = last.map(|l| l as u64 + 1).unwrap_or(0);
            } else {
                let mut p = 10;
                let mut kids = vec![];
                loop {
                    let (Some(fl), Some(cg)) = (be16(r, p), be16(r, p + 2)) else { return Err("walk-list-overrun") };
                    if cg >= self.n { return Err("walk-component-id") }
                    kids.push(cg);
                    p += 4 + if fl & 1 != 0 { 4 } else { 2 } + if fl & 8 != 0 { 2 } else if fl & 0x40 != 0 { 4 } else if fl & 0x80 != 0 { 8 } else { 0 };
                    if p > r.len() { return Err("walk-list-overrun") }
                    if fl & 0x20 == 0 { break }
                    if kids.len() > 256 { return Err("walk-components-glyph") }
                }
                for k in kids {
                    self.go(k, level + 1)?;
                    let c = self.v[k];
                    depth = depth.max(c.2 + 1);
                    comps = comps.saturating_add(1).saturating_add(c.0);
                    pts = pts.saturating_add(c.1);
                }
                if depth > 8 { return Err("walk-depth") }
                if comps > 256 { return Err("walk-components-glyph") }
                if pts > 65535 { return Err("walk-points-glyph") }
            }
        }
        self.v[g] = (comps, pts, depth);
        self.md = self.md.max(depth); self.mc = self.mc.max(comps); self.mp = self.mp.max(pts);
        self.st[g] = 2;
        Ok(())
    }
}

/// Check 1 on the rebuilt font. Every rule that fails is named.
fn check1(r: &Rebuilt, stats: &mut Walk, maxes: &mut (u64, u64, u64, usize, usize)) -> (BTreeSet<&'static str>, usize) {
    let mut f = BTreeSet::new();
    if r.lastresort_file { f.insert("name-lastresort"); }
    let b = &r.bytes;
    let Ok(t) = directory(b, None) else { f.insert("directory"); return (f, 0) };
    maxes.3 = t.values().map(|x| x.len()).max().unwrap_or(0);
    maxes.4 = t.len();
    let (Some(head), Some(hhea), Some(maxp), Some(hmtx), Some(glyf), Some(loca)) =
        (t.get(b"head"), t.get(b"hhea"), t.get(b"maxp"), t.get(b"hmtx"), t.get(b"glyf"), t.get(b"loca")) else { f.insert("there"); return (f, 0) };
    if head.len() < 54 { f.insert("there"); }
    if let Some(nm) = t.get(b"name") { if name_records(nm).iter().any(|(p, s)| decode(*p, s) == "LastResort") { f.insert("name-lastresort"); } }
    match be16(head, 18) { Some(u) if (16..=16384).contains(&u) => {} _ => { f.insert("head-upem"); } }
    let long = match be16(head, 50) { Some(l @ 0..=1) => Some(l), _ => { f.insert("head-locformat"); None } };
    let n = match be16(maxp, 4) { Some(n) if n >= 2 => n, _ => { f.insert("maxp-numglyphs"); return (f, 0) } };
    match (be16(hhea, 34), n) {
        (Some(h), n) if (1..=n).contains(&h) => { if hmtx.len() < 4 * h + 2 * (n - h) { f.insert("hhea-hmtx"); } }
        _ => { f.insert("hhea-hmtx"); }
    }
    if let Some(os2) = t.get(b"OS/2") { match be16(os2, 8) { Some(v) if v & 0xf != 2 => {} _ => { f.insert("os2-fstype"); } } }
    let Some(long) = long else { return (f, n) };
    let mut lc = vec![];
    let mut p = 0;
    for i in 0..=n {
        let v = if long == 1 { be16(loca, 4 * i).zip(be16(loca, 4 * i + 2)).map(|(a, b)| a << 16 | b) } else { be16(loca, 2 * i).map(|x| 2 * x) };
        match v { Some(v) if v >= p && v <= glyf.len() => { p = v; lc.push(v) } _ => { f.insert("loca"); return (f, n) } }
    }
    let mut w = W { loca: lc, glyf, n, st: vec![0; n], v: vec![(0, 0, 0); n], md: 0, mc: 0, mp: 0 };
    let mut bad = None;
    for g in 0..n { if let Err(e) = w.go(g, 0) { bad = Some(e); break } }
    maxes.0 = w.md; maxes.1 = w.mc; maxes.2 = w.mp;
    stats.total = w.v.iter().fold(0u64, |a, c| a.saturating_add(c.0).saturating_add(c.1));
    if let Some(e) = bad { f.insert(e); }
    else if stats.total > 20_000_000 { f.insert("walk-total"); }
    stats.depth = w.md;
    if w.v.iter().any(|c| c.2 > 0) { f.insert("~composite"); } // marker, removed by the caller
    (f, n)
}

fn proof_pdf(b: &[u8], n: usize) -> Result<Vec<u8>, String> {
    let r = catch_unwind(AssertUnwindSafe(|| {
        stage("Font::new");
        let f = Font::new(b.to_vec().into(), 0).ok_or("Font::new None")?;
        let t: Vec<(u32, String)> = (1..n.min(65535) as u32).map(|g| (g, char::from_u32(0x4e00 + g % 20000).unwrap().to_string())).collect();
        let gs: Vec<(u32, &str)> = t.iter().map(|x| (x.0, x.1.as_str())).collect();
        page(|s| { s.set_fill(Some(black())); for c in gs.chunks(1000) { run(s, &f, 1.0, 1.0, 1.0, 0.5, c) } })
    }));
    match r {
        Ok(v) => v.map_err(|e| format!("err-{}", e.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("")).replace(' ', "")),
        Err(_) => Err(format!("panic-{}", PANIC.lock().unwrap().split(' ').next().unwrap_or(""))),
    }
}

/// Child: one font. Prints one line of key=value.
pub fn child(id: &str, fd: &str, pdfd: &str) {
    let t0 = Instant::now();
    let b = load(&format!("{fd}/{id}.ttf"));
    let mut line = format!("size={}", b.len());
    let mut pdf = None;
    match rebuild(&b) {
        Err(e) => line += &format!(" rebuild={e}"),
        Ok(r) => {
            line += &format!(" rebuild=ok odd={}", r.odd.iter().cloned().collect::<Vec<_>>().join(","));
            let (mut st, mut mx) = (Walk::default(), (0, 0, 0, 0, 0));
            let (mut f, n) = check1(&r, &mut st, &mut mx);
            let comp = f.remove("~composite");
            line += &format!(" depth={} comps={} pts={} maxtab={} ntab={} total={} composite={}", mx.0, mx.1, mx.2, mx.3, mx.4, st.total, comp);
            line += &format!(" c1={}", if f.is_empty() { "ok".to_string() } else { f.iter().cloned().collect::<Vec<_>>().join(",") });
            if n >= 2 {
                match proof_pdf(&r.bytes, n) {
                    Ok(p) => { line += " proof=pass"; if f.is_empty() { pdf = Some(p) } }
                    Err(e) => line += &format!(" proof={e}"),
                }
            }
        }
    }
    if let Some(p) = pdf { std::fs::write(format!("{pdfd}/{id}.pdf"), &p).unwrap(); line += " pdf=1" }
    let kb: u64 = rss().split_whitespace().filter_map(|x| x.parse().ok()).next().unwrap_or(0);
    println!("{line} ms={} hwm_kb={kb}", t0.elapsed().as_millis());
}

/// Parent: `share-fonts FONTDIR COUNT PAGESFILE PDFDIR`.
pub fn parent(fd: &str, count: usize, pages: &str, pdfd: &str) {
    let exe = std::env::current_exe().unwrap();
    std::fs::create_dir_all(format!("{pdfd}/vera-sample")).unwrap();
    std::fs::create_dir_all(format!("{pdfd}/vera-odd")).unwrap();
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut bump = |k: String| *tally.entry(k).or_default() += 1;
    let (mut failing, mut passing, mut odd): (BTreeSet<usize>, Vec<usize>, Vec<usize>) = Default::default();
    let mx = |m: &mut BTreeMap<&'static str, u64>, k: &'static str, v: u64| { let e = m.entry(k).or_default(); *e = (*e).max(v) };
    let mut maxes: BTreeMap<&'static str, u64> = BTreeMap::new();
    for i in 0..count {
        let id = format!("{i:04}");
        let mut c = Command::new(&exe).args(["share-font", &id, fd, pdfd]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let t0 = Instant::now();
        let status = loop {
            if let Some(s) = c.try_wait().unwrap() { break Some(s) }
            if t0.elapsed().as_secs() >= 30 { c.kill().ok(); c.wait().ok(); break None }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        bump("fonts in".into());
        let mut out = String::new();
        if let Some(o) = c.stdout.take() { std::io::Read::read_to_string(&mut { o }, &mut out).ok(); }
        let kv: BTreeMap<&str, &str> = out.split_whitespace().filter_map(|x| x.split_once('=')).collect();
        let Some(s) = status else { bump("FAIL timeout 30 s".into()); failing.insert(i); continue };
        if !s.success() || kv.is_empty() { bump(format!("FAIL process died ({})", s.code().map(|c| c.to_string()).unwrap_or("signal".into()))); failing.insert(i); continue }
        let num = |k: &str| kv.get(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        mx(&mut maxes, "file size", num("size")); mx(&mut maxes, "composite depth", num("depth")); mx(&mut maxes, "components a glyph", num("comps"));
        mx(&mut maxes, "points a glyph", num("pts")); mx(&mut maxes, "largest table", num("maxtab")); mx(&mut maxes, "tables", num("ntab"));
        mx(&mut maxes, "components+points over a font", num("total")); mx(&mut maxes, "ms", num("ms")); mx(&mut maxes, "peak memory kB", num("hwm_kb"));
        let rb = kv.get("rebuild").copied().unwrap_or("?");
        if rb != "ok" { bump(format!("FAIL rebuild: {rb}")); failing.insert(i); continue }
        bump("rebuilt".into());
        if kv.get("composite") == Some(&"true") { bump("fonts with a composite glyph".into()) }
        let o = kv.get("odd").copied().unwrap_or("");
        for k in o.split(',').filter(|x| !x.is_empty()) { bump(format!("odd: {k}")) }
        let c1 = kv.get("c1").copied().unwrap_or("?");
        if c1 != "ok" { failing.insert(i); bump("FAIL check 1 (any rule)".into()); for k in c1.split(',') { bump(format!("FAIL check 1: {k}")) } }
        match kv.get("proof").copied() {
            Some("pass") => if c1 != "ok" { bump("check 1 failed, proof passes (info)".into()) },
            Some(e) => { if c1 == "ok" { failing.insert(i); bump(format!("FAIL check 2 proof: {e}")) } else { bump(format!("check 1 failed, proof fails too (info): {e}")) } }
            None => if c1 == "ok" { failing.insert(i); bump("FAIL check 2 proof: not run".into()) },
        }
        if kv.get("pdf").is_some() { passing.push(i); if !o.is_empty() || kv.get("composite") == Some(&"true") { odd.push(i) } }
    }
    bump("pass everything (PDF made)".into()); *tally.get_mut("pass everything (PDF made)").unwrap() = passing.len();
    for k in 0..100usize.min(passing.len()) { let i = passing[k * passing.len() / 100.min(passing.len())]; std::fs::copy(format!("{pdfd}/{i:04}.pdf"), format!("{pdfd}/vera-sample/{i:04}.pdf")).unwrap(); }
    for &i in &odd { std::fs::copy(format!("{pdfd}/{i:04}.pdf"), format!("{pdfd}/vera-odd/{i:04}.pdf")).unwrap(); }
    // pages
    let mut pg: BTreeSet<usize> = BTreeSet::new();
    let mut all: BTreeSet<usize> = BTreeSet::new();
    for l in std::fs::read_to_string(pages).unwrap_or_default().lines() {
        let mut w = l.split_whitespace();
        let Some(f) = w.next().and_then(|x| x.parse::<usize>().ok()) else { continue };
        for p in w.filter_map(|x| x.parse::<usize>().ok()) { all.insert(p); if failing.contains(&f) { pg.insert(p); } }
    }
    for (k, v) in &tally { println!("{v:5}  {k}") }
    println!("{:5}  fonts failing something", failing.len());
    println!("{:5}  odd-path PDFs (veraPDF on all)", odd.len());
    println!("{:5}  pages using an embedded font", all.len());
    println!("{:5}  pages using a failing font", pg.len());
    for (k, v) in &maxes { println!("max {k}: {v}") }
}

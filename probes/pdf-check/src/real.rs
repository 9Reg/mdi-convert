//! A sample of real files: of every set of kinds that a file has, of both date cases, in turns. Counts,
//! sizes and passes only are printed; the PDFs stay in this container's memory.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mdi_convert::container::{Document, PageKind};
use mdi_convert::date::LocalTime;

use crate::outside::{judge, kind, make};

/// Larger files are left to `tests/media_pdf.rs`.
const MOST_PIXELS: u64 = 250_000_000;

pub fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            walk(&e.path(), out);
        } else if t.is_file() {
            out.push(e.path());
        }
    }
}

pub fn is_mdi(p: &Path) -> bool {
    let mut four = [0u8; 4];
    let read = fs::File::open(p).and_then(|mut f| f.read_exact(&mut four));
    read.is_ok() && four == *b"EP*\0"
}

/// The file's kinds and whether it has a date; nothing when it is not of picture pages or is too large.
fn group(bytes: &[u8]) -> Option<(String, bool)> {
    let doc = Document::parse(bytes).ok()?;
    let pixels: u64 = doc
        .pages
        .iter()
        .map(|p| u64::from(p.width) * u64::from(p.height))
        .sum();
    if pixels > MOST_PIXELS || doc.pages.iter().any(|p| p.kind == PageKind::Vector) {
        return None;
    }
    let mut kinds: Vec<&str> = doc.pages.iter().map(kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let dated = LocalTime::from_tag(&doc.pages[0].date).is_some();
    Some((kinds.join(" + "), dated))
}

/// Of a sample of `wanted` files, those whose index is `part` modulo `parts`.
pub fn run(wanted: usize, part: usize, parts: usize) {
    let mut paths = vec![];
    walk(Path::new("/media"), &mut paths);
    paths.retain(|p| is_mdi(p));
    // In an order that is always the same and not the directories'.
    paths.sort();
    let mut order: Vec<(u64, PathBuf)> = (0u64..)
        .zip(paths)
        .map(|(i, p)| ((i + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15), p))
        .collect();
    order.sort();
    let mut groups: BTreeMap<(String, bool), VecDeque<PathBuf>> = BTreeMap::new();
    for (_, path) in order {
        let Ok(bytes) = fs::read(&path) else { continue };
        if let Some(group) = group(&bytes) {
            groups.entry(group).or_default().push_back(path);
        }
    }
    let mut sample = vec![];
    while sample.len() < wanted && groups.values().any(|g| !g.is_empty()) {
        for (group, paths) in &mut groups {
            if sample.len() < wanted {
                sample.extend(paths.pop_front().map(|p| (group.clone(), p)));
            }
        }
    }
    println!("real: {} files, {} groups", sample.len(), groups.len());
    let sample = sample.into_iter().skip(part).step_by(parts);

    // Files and those good in all, by group; images equal and images, by kind.
    let mut files: BTreeMap<(String, bool), [u32; 4]> = BTreeMap::new();
    let mut images: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    let (mut input, mut output, mut largest) = (0, 0, 0);
    for (group, path) in sample {
        let bytes = fs::read(&path).expect("readable");
        let of = files.entry(group).or_default();
        of[0] += 1;
        let Some(made) = make(&bytes, Some(("a check", "a check"))) else {
            println!("FAULT: no PDF of a file");
            continue;
        };
        let verdict = judge(&made);
        for (kind, equal) in &verdict.equal {
            let of = images.entry(kind).or_default();
            of[0] += u32::from(*equal);
            of[1] += 1;
        }
        of[1] += u32::from(verdict.vera);
        of[2] += u32::from(verdict.info);
        of[3] += u32::from(verdict.good());
        input += bytes.len();
        output += made.pdf.len();
        largest = largest.max(made.pdf.len());
    }
    for ((kinds, dated), [of, vera, info, good]) in files {
        println!(
            "real: {kinds}, {}: files {of}, veraPDF passes {vera}, pdfinfo agrees {info}, all good {good}",
            if dated { "dated" } else { "not dated" }
        );
    }
    for (kind, [equal, of]) in images {
        println!("real: {kind}: {equal} of {of} images are the decoder's");
    }
    println!("real: input {input} bytes, PDFs {output}, the largest {largest}");
}

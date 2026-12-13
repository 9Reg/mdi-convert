//! A PDF judged by programs that are not ours. Their output is read here and never printed: of a real
//! file it could hold text of the file.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::ZlibDecoder;
use mdi_convert::container::{Document, Page, PageKind};
use mdi_convert::date::LocalTime;
use mdi_convert::pdf::{Budget, Info, Writer};
use mdi_convert::raster::{Bitmap, Decoder, decode_g4, decode_ptc};

use crate::reader::unfilter;

pub const OUT: &str = "/out";
const VERA: &str = "/opt/verapdf/verapdf";

/// A hash of rows: FNV-1a's step over 8 bytes at a time (a shorter last piece with zeros).
pub fn hash(mut h: u64, row: &[u8]) -> u64 {
    for eight in row.chunks(8) {
        let mut word = [0; 8];
        word[..eight.len()].copy_from_slice(eight);
        h = (h ^ u64::from_le_bytes(word)).wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 29;
    }
    h
}

/// What a page's image must be: its kind, its sides, components and bits, and the hash of its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub kind: &'static str,
    pub shape: [u32; 4],
    pub hash: u64,
}

pub fn kind(page: &Page<'_>) -> &'static str {
    match page.kind {
        PageKind::Vector => "vector",
        PageKind::Ptc if page.samples_per_pixel == 3 => "ptc",
        PageKind::Ptc => "ptc-grey",
        PageKind::Blc if page.strip.get(26..30) == Some(b"BLCT") => "blct",
        PageKind::Blc => "blcr",
        PageKind::G4 => "g4",
    }
}

/// A page's image by its decoder alone. Of one bit, 1 is white and nothing is after the last pixel.
fn decoded(page: &Page<'_>, decoder: &mut Decoder<'_>) -> Image {
    let bilevel = |ink: &Bitmap| {
        let stride = ink.stride();
        let pad = stride as u32 * 8 - ink.width();
        let rows = ink.data().chunks_exact(stride).fold(0, |h, row| {
            let mut row: Vec<u8> = row.iter().map(|b| 255 - b).collect();
            row[stride - 1] = row[stride - 1] >> pad << pad;
            hash(h, &row)
        });
        (1, 1, rows)
    };
    let (colours, bits, hash) = match page.kind {
        PageKind::G4 => bilevel(&decode_g4(page).expect("decodes")),
        PageKind::Blc => bilevel(&decoder.decode_blc(page).expect("decodes")),
        _ => {
            let mut picture = decode_ptc(page).expect("decodes");
            let (stride, mut h) = (picture.stride(), 0);
            while let Some(rows) = picture.next_rows().expect("decodes") {
                h = rows.chunks_exact(stride).fold(h, hash);
            }
            (u32::from(page.samples_per_pixel), 8, h)
        }
    };
    Image {
        kind: kind(page),
        shape: [page.width, page.height, colours, bits],
        hash,
    }
}

/// A file's PDF, written as a caller would, and what it must hold.
pub struct Made {
    pub pdf: Vec<u8>,
    pub images: Vec<Image>,
    /// Info's dates, as they are in the PDF, and Creator.
    pub created: String,
    pub modified: String,
    pub creator: Option<String>,
}

/// 2026-11-25 09:08:07 UTC.
const MODIFIED: &str = "D:20261125090807Z";

/// The file's PDF; nothing when it is not of picture pages or is refused.
pub fn make(file: &[u8], creator: Option<(&str, &str)>) -> Option<Made> {
    let doc = Document::parse(file).ok()?;
    if doc.pages.iter().any(|p| p.kind == PageKind::Vector) {
        return None;
    }
    let local = LocalTime::from_tag(&doc.pages[0].date);
    let moment = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_795_597_687);
    let info = Info {
        created: local,
        moment: moment.into(),
        creator: creator.map(|(given, _)| given),
    };
    let mut decoder = Decoder::new(&doc);
    let mut writer = Writer::new(&info, Budget::new()).ok()?;
    for page in &doc.pages {
        writer = writer.add_page(page, &mut decoder, |_| ()).ok()?;
    }
    let pdf = writer.finish().ok()?;
    let mut decoder = Decoder::new(&doc);
    let images = doc.pages.iter().map(|p| decoded(p, &mut decoder)).collect();
    let digits = |date: LocalTime| {
        let digits = date.to_string();
        let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
        format!("D:{digits}")
    };
    Some(Made {
        pdf,
        images,
        created: local.map_or_else(|| MODIFIED.to_owned(), digits),
        modified: MODIFIED.to_owned(),
        creator: creator.map(|(_, want)| want.to_owned()),
    })
}

/// What the programs say of one PDF.
#[derive(Debug)]
pub struct Verdict {
    pub vera: bool,
    pub info: bool,
    /// The pages whose image is the decoder's, of the pages.
    pub equal: Vec<(&'static str, bool)>,
}

impl Verdict {
    pub fn good(&self) -> bool {
        self.vera && self.info && self.equal.iter().all(|(_, e)| *e)
    }
}

fn run(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output().expect("runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Does veraPDF pass the PDF as PDF/A-2u?
pub fn vera(pdf: &[u8]) -> bool {
    let path = format!("{OUT}/x.pdf");
    fs::write(&path, pdf).expect("room");
    let said = run(VERA, &["--format", "text", "--flavour", "2u", &path]);
    let pass = said.starts_with("PASS ");
    // Anything else than a verdict is a fault of the check.
    assert!(pass || said.starts_with("FAIL "), "veraPDF says nothing");
    pass
}

/// What `pdfinfo` says: the dates, the creator, the number of pages, no title.
fn info(made: &Made, path: &str) -> bool {
    let said = run("pdfinfo", &["-enc", "UTF-8", "-rawdates", path]);
    let value = |key: &str| {
        let line = said.lines().find_map(|l| l.strip_prefix(key));
        line.map(|v| v.trim_start().to_owned())
    };
    value("CreationDate:").as_ref() == Some(&made.created)
        && value("ModDate:").as_ref() == Some(&made.modified)
        && value("Creator:") == made.creator
        && value("Title:").is_none()
        && value("Pages:") == Some(made.images.len().to_string())
}

pub fn judge(made: &Made) -> Verdict {
    let vera = vera(&made.pdf);
    let path = format!("{OUT}/x.pdf");
    let info = info(made, &path);
    run("pdfimages", &["-png", "-p", &path, &format!("{OUT}/i")]);
    let mut pngs: Vec<PathBuf> = fs::read_dir(OUT)
        .expect("the directory")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    // i-PPP-NNN.png: the page, then the image's number.
    pngs.sort_by_key(|p| numbers(p));
    let pages: Vec<usize> = pngs.iter().map(|p| numbers(p)[0]).collect();
    let one_each = pages.iter().copied().eq(1..=made.images.len());
    let equal = made.images.iter().enumerate().map(|(i, want)| {
        let same = one_each && fs::read(&pngs[i]).is_ok_and(|b| png(&b, want));
        (want.kind, same)
    });
    let equal = equal.collect();
    for path in pngs {
        fs::remove_file(path).expect("removed");
    }
    fs::remove_file(path).expect("removed");
    Verdict { vera, info, equal }
}

fn numbers(path: &Path) -> Vec<usize> {
    let name = path
        .file_stem()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    let of = name.split('-').skip(1);
    of.map(|n| n.parse().expect("a number")).collect()
}

/// Is the PNG the image? Of one bit, what is after the last pixel of a row is not looked at.
pub fn png(bytes: &[u8], want: &Image) -> bool {
    let mut at = 8;
    let (mut head, mut data) = (None, vec![]);
    while at + 12 <= bytes.len() {
        let long = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four")) as usize;
        let body = &bytes[at + 8..at + 8 + long];
        match &bytes[at + 4..at + 8] {
            b"IHDR" => {
                let side = |i: usize| u32::from_be_bytes(body[i..i + 4].try_into().expect("four"));
                head = Some((side(0), side(4), body[8], body[9], body[12]));
            }
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += 12 + long;
    }
    let [width, height, colours, bits] = want.shape;
    // Colour type 0 is grey, 2 RGB; not interlaced. Poppler 25.12 gives grey of 8 bits as RGB.
    let (colour, channels) = if bits == 8 { (2, 3) } else { (0, 1) };
    if head != Some((width, height, bits as u8, colour, 0)) {
        return false;
    }
    let row = (width as usize * (channels * bits) as usize).div_ceil(8);
    let pad = if bits == 1 { row as u32 * 8 - width } else { 0 };
    let mut reader = ZlibDecoder::new(&data[..]);
    let (mut line, mut above, mut now) = (vec![0; 1 + row], vec![0; row], vec![0; row]);
    let mut got = 0;
    for _ in 0..height {
        if std::io::Read::read_exact(&mut reader, &mut line).is_err() {
            return false;
        }
        unfilter(
            line[0],
            &line[1..],
            &above,
            &mut now,
            (channels * bits).div_ceil(8) as usize,
        );
        std::mem::swap(&mut above, &mut now);
        // `above` is this row; what is hashed has nothing after the last pixel, and one grey for three.
        let mut samples = above.clone();
        samples[row - 1] = samples[row - 1] >> pad << pad;
        if bits == 8 && colours == 1 {
            if above.chunks_exact(3).any(|p| p[0] != p[1] || p[1] != p[2]) {
                return false;
            }
            samples = above.iter().copied().step_by(3).collect();
        }
        got = hash(got, &samples);
    }
    got == want.hash
}

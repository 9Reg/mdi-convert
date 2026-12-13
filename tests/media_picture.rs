//! A picture mark's JPEG and its decoded RGB, taken out for the §13.7 measurement (not run by
//! default; spec 0001 §9, "the picture's decoder").
//!
//! `MDI_TEST_MEDIA=<dir> [MDI_PICTURE_OUT=picture-out MDI_COPY_BACK=picture-out] \
//!   scripts/cargo.sh test --release --test media_picture -- --ignored --nocapture`
//!
//! `<dir>` holds the one file to read (copied there).
//!
//! Prints the header's facts, the box and the page's size and resolution for every picture of the
//! file: never a name, a text or a pixel. **Writes nothing** unless `MDI_PICTURE_OUT` names a
//! directory (none by default; `cargo.sh` passes it into its container, and `MDI_COPY_BACK` of the
//! same directory brings it back): then `<page>-<n>.jpg` (the node's JPEG) and `.rgb`
//! (`marks::jpeg::decode`'s output) go there. `/picture-out/` is gitignored; it holds a user's
//! pictures and is moved out of the repo at once.
//!
//! [`the_key_picture_decodes_as_measured`] holds the bar of spec 0001 §9 (9Reg, 2026-12-05): the
//! key's picture (`sample-marks-6.mdi` page 0, in `MDI_TEST_MEDIA`) decodes to the RGB that was
//! measured against the key, by its hash; a change of the crate that moves a sample fails it, and
//! the bar is measured again (`probes/marks/picture.py --rgb`).

use std::fs;
use std::path::Path;

use std::time::{Duration, UNIX_EPOCH};

use mdi_convert::container::{Document, PageKind};
use mdi_convert::date::Moment;
use mdi_convert::font::Faces;
use mdi_convert::marks::{Mark, PageMarks, Reader, jpeg};
use mdi_convert::pdf::{Budget, Info, Outcome, Writer};
use mdi_convert::raster::Decoder;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn take_out_every_picture() {
    let root = std::env::var_os("MDI_TEST_MEDIA").expect("MDI_TEST_MEDIA is not set");
    let mut files: Vec<_> = fs::read_dir(&root)
        .expect("MDI_TEST_MEDIA reads")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    assert_eq!(files.len(), 1, "MDI_TEST_MEDIA holds one file");
    let data = fs::read(files.remove(0)).expect("the file reads");
    let doc = Document::parse(&data).expect("the file parses");
    let out = std::env::var_os("MDI_PICTURE_OUT").map(std::path::PathBuf::from);
    if let Some(out) = &out {
        fs::create_dir_all(out).expect("MDI_PICTURE_OUT is made");
    }
    let mut reader = Reader::new();
    let mut found = 0;
    for (i, page) in doc.pages.iter().enumerate() {
        let PageMarks::Read(m) = reader.read_page(page) else {
            continue;
        };
        for (n, mark) in m.list.iter().enumerate() {
            let Mark::Picture(p) = mark else { continue };
            found += 1;
            let h = jpeg::read_header(&p.jpeg).expect("the header reads");
            let mut d = JpegDecoder::new(ZCursor::new(&p.jpeg[..]));
            d.decode_headers().expect("zune reads the headers");
            println!(
                "page {i} node {n}: jpeg {} bytes, {}x{} components {} progressive {} scans {} \
                 subsampled {} orientation {:?} unkeyed {:?}; zune input {:?}",
                p.jpeg.len(),
                h.width,
                h.height,
                h.components,
                h.progressive,
                h.scans,
                h.subsampled,
                h.orientation,
                h.unkeyed(),
                d.input_colorspace(),
            );
            println!(
                "  bounds {:?} hosted {:?} transform {}; page {}x{} dpi {} {}",
                p.bounds,
                p.hosted,
                p.transform.is_some(),
                page.width,
                page.height,
                page.dpi_x,
                page.dpi_y,
            );
            let rgb = jpeg::decode(&p.jpeg, &h).expect("the picture decodes");
            if let Some(out) = &out {
                fs::write(out.join(format!("{i}-{n}.jpg")), &p.jpeg).expect("jpg written");
                fs::write(out.join(format!("{i}-{n}.rgb")), &rgb).expect("rgb written");
            }
        }
    }
    assert!(found > 0, "no picture in the file");
}

/// FNV-1a, 64 bits, of the decoded RGB measured against the key (2026-12-04, `zune-jpeg` 0.5.15):
/// 7,991 of the box's 733,212 samples off after MDI-FORMAT §13.7's scaling, all by 1 but one by 2.
const KEY_RGB_FNV: u64 = 0xa3fd_3b4c_8b75_6a3b;
/// The key's picture: 912 × 1216, 3 bytes a pixel.
const KEY_RGB_BYTES: usize = 912 * 1216 * 3;

#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn the_key_picture_decodes_as_measured() {
    let root = std::env::var_os("MDI_TEST_MEDIA").expect("MDI_TEST_MEDIA is not set");
    let data = fs::read(Path::new(&root).join("sample-marks-6.mdi")).expect("the key's file reads");
    let doc = Document::parse(&data).expect("the file parses");
    let page = doc.pages.first().expect("a page");
    let PageMarks::Read(m) = Reader::new().read_page(page) else {
        panic!("page 0's marks do not read");
    };
    let mut pictures = m.list.iter().filter_map(|mark| match mark {
        Mark::Picture(p) => Some(p),
        _ => None,
    });
    let p = pictures.next().expect("a picture on page 0");
    assert!(pictures.next().is_none(), "one picture on page 0");
    let h = jpeg::read_header(&p.jpeg).expect("the header reads");
    assert_eq!((h.width, h.height, h.components), (912, 1216, 3));
    assert_eq!(h.unkeyed(), None);
    let rgb = jpeg::decode(&p.jpeg, &h).expect("the picture decodes");
    let fnv = rgb.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    println!("key picture: {} bytes, fnv {fnv:#018x}", rgb.len());
    assert_eq!(rgb.len(), KEY_RGB_BYTES);
    assert_eq!(
        fnv, KEY_RGB_FNV,
        "the decoder's RGB moved: measure the bar again"
    );
}

/// Every picture mark of the `.mdi` files under `MDI_TEST_MEDIA`, drawn: each picture
/// page holding one is written with its marks (`Writer::add_marked_page`); prints counts only.
/// Vector pages holding one are counted, not drawn here.
#[test]
#[ignore = "needs MDI_TEST_MEDIA"]
fn every_picture_mark_of_the_media_is_drawn() {
    let root = std::env::var_os("MDI_TEST_MEDIA").expect("MDI_TEST_MEDIA is not set");
    let info = Info {
        created: None,
        moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
        creator: None,
    };
    let (mut pictures, mut drawn, mut on_vector, mut other) = (0, 0, 0, 0);
    let mut files = vec![];
    walk(Path::new(&root), &mut files);
    files.sort();
    for path in files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mdi"))
    {
        let Ok(data) = fs::read(path) else { continue };
        let Ok(doc) = Document::parse(&data) else {
            continue;
        };
        let mut reader = Reader::new();
        for page in &doc.pages {
            let PageMarks::Read(m) = reader.read_page(page) else {
                continue;
            };
            let n = m
                .list
                .iter()
                .filter(|k| matches!(k, Mark::Picture(_)))
                .count();
            if n == 0 {
                continue;
            }
            pictures += n;
            if page.kind == PageKind::Vector {
                on_vector += n;
                continue;
            }
            let mut decoder = Decoder::new(&doc);
            let writer = Writer::new(&info, Budget::new()).expect("a writer");
            let (writer, facts, _) = writer
                .add_marked_page(
                    page,
                    &mut decoder,
                    &mut Faces::default(),
                    |_| (),
                    || &m.list[..],
                )
                .expect("the page is written");
            writer.finish().expect("the PDF ends");
            for (mark, fact) in m.list.iter().zip(&facts) {
                if let Mark::Picture(_) = mark {
                    if fact.outcome == Outcome::Drawn {
                        drawn += 1
                    } else {
                        other += 1
                    }
                }
            }
        }
    }
    println!(
        "picture marks {pictures}: drawn {drawn}, not drawn {other}, on vector pages {on_vector}"
    );
    assert_eq!(other, 0);
}

/// The files under `dir`, every depth.
fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let path = e.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

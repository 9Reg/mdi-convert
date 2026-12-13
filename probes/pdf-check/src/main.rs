//! The PDFs of picture pages, judged by veraPDF and poppler (README.md). Runs in the image of `Dockerfile`.

#[path = "../../../tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
#[path = "../../../tests/enc/mod.rs"]
mod enc;
mod made;
mod marks;
mod outside;
#[path = "../../../tests/common/png_read.rs"]
#[allow(dead_code)]
mod png_read;
#[path = "../../../src/raster/ptc/tests/enc.rs"]
#[allow(dead_code)]
mod ptc_enc;
#[path = "../../../tests/common/ptc_page.rs"]
mod ptc_page;
#[path = "../../../tests/common/pdf.rs"]
mod reader;
mod real;
mod render;
mod textlayer;
mod vector;

use std::process::Command;

fn main() {
    let mut args = std::env::args().skip(1);
    let command = args.next();
    let mut number = || args.next().and_then(|n| n.parse().ok()).expect("a number");
    match command.as_deref() {
        Some("made") => made::run(number(), number()),
        Some("broken") => made::broken_ones(),
        Some("show") => made::show(),
        Some("real") => real::run(number(), number(), number()),
        Some("vector") => {
            vector::made();
            let wanted = number();
            if wanted > 0 {
                vector::real(wanted);
            }
        }
        Some("pairs") => vector::pairs(),
        Some("digest") => vector::digest(),
        Some("marks") => marks::run(),
        Some("render-shape") => render::shapes(number()),
        Some("render-crop") => {
            let (dpi, case, page) = (number(), number(), number());
            render::crop(dpi, case, page, [number(), number(), number(), number()]);
        }
        Some("render") => {
            let mut good = render::made();
            let wanted = number();
            if wanted > 0 {
                good &= render::real(wanted);
            }
            if !good {
                std::process::exit(1);
            }
        }
        Some("textlayer") => {
            if !textlayer::run() {
                std::process::exit(1);
            }
        }
        Some("versions") => {
            for (program, option) in [("/opt/verapdf/verapdf", "--version"), ("pdfimages", "-v")] {
                let out = Command::new(program).arg(option).output().expect("runs");
                let both = [out.stdout, out.stderr].concat();
                let text = String::from_utf8_lossy(&both);
                println!("{}", text.lines().next().unwrap_or_default());
            }
        }
        _ => panic!("see run.sh"),
    }
}

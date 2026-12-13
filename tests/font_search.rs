//! The font search on this machine's real font directories (spec 0001 §3b, "The search"; §8, row
//! "Font search (3b)"). Ignored: run by hand. Prints counts only, never a font's name or path.
//!
//! On the machine: `cargo test --test font_search -- --ignored --nocapture` searches the platform's
//! directories. Through `scripts/cargo.sh` (Docker), `MDI_TEST_MEDIA=<a font directory>` mounts one
//! directory, which is then searched alone.

use std::path::PathBuf;
use std::time::Instant;

use mdi_convert::font::Faces;
use mdi_convert::font::search::{Dirs, Limits, Query, Search};

#[test]
#[ignore = "reads this machine's font directories"]
fn the_real_font_directories_are_searched_within_the_limits() {
    let dirs = match std::env::var_os("MDI_TEST_MEDIA") {
        Some(dir) => Dirs {
            system: vec![PathBuf::from(dir)],
            font_dirs: Vec::new(),
        },
        None => Dirs::platform(Vec::new()),
    };
    let roots = dirs.system.len() + dirs.font_dirs.len();
    // One file's faces with its search, as a conversion has them.
    let mut faces = Faces::default().searching(Search::new(dirs, Limits::default()));
    let start = Instant::now();
    // A name no font has: the whole index is built, no face is loaded.
    let query = Query {
        name: "mdi-convert no such face".to_owned(),
        bold: false,
        italic: false,
    };
    assert!(faces.find(&query).is_none());
    let elapsed = start.elapsed();
    let search = faces
        .search()
        .unwrap_or_else(|| panic!("a search was given"));
    let stats = search.stats().unwrap_or_else(|| panic!("the search ran"));
    println!(
        "font search: {roots} directories, {} files, {} faces, cut {}, {} ms",
        stats.files,
        search.faces(),
        stats.cut,
        elapsed.as_millis()
    );
    assert!(!stats.cut);
}

//! tiny-skia's anti-aliasing on outputs past 8,191 px a side (spec 0001 §4.2; mdi-65 S7; not run by
//! default). Its scan converter draws a path whose bounds, met with the clip, pass 8,191 px without
//! anti-aliasing (`scan/path_aa.rs`); its `Pixmap::fill_path` and `Mask::fill_path` cut a pixmap past
//! 8,191 a side into tiles of at most 8,191 (`DrawTiler`, `painter.rs`), which should keep every
//! edge smoothed. Measured here: a triangle whose long edge crosses the tiles' seams, each edge
//! pixel's coverage against the exact area, tile by tile, and the seams inside the figure.
//! Made-up shapes only.
//!
//! `scripts/cargo.sh test --release --test render_aa -- --ignored --nocapture`

use mdi_convert::draw::{self, Clip, Drawing, Paint, Path, Pt, Rgb, Rule, Segment, Shape};
use mdi_convert::render::vector;

/// The tiles' side in tiny-skia 0.12.0 (`DrawTiler::MAX_DIMENSIONS`).
const TILE: u32 = 8191;

/// A page of `w` x `h` points at 72 dpi (1 output px a point) with a black figure (0, h - 200.3),
/// (w, 200.1), (w, h), (0, h): all below its long edge.
fn page(w: u32, h: u32) -> draw::Page {
    let (wf, hf) = (w as f32, h as f32);
    let path = Path(vec![
        Segment::MoveTo(Pt {
            x: 0.0,
            y: hf - 200.3,
        }),
        Segment::LineTo(Pt { x: wf, y: 200.1 }),
        Segment::LineTo(Pt { x: wf, y: hf }),
        Segment::LineTo(Pt { x: 0.0, y: hf }),
        Segment::Close,
    ]);
    draw::Page {
        width_pt: f64::from(w),
        height_pt: f64::from(h),
        device: [w as i32, h as i32],
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        clips: vec![Clip::default()],
        drawings: vec![Drawing {
            record: 86,
            clip: 0,
            shapes: vec![Shape {
                path,
                paint: Paint::Fill(Rgb { r: 0, g: 0, b: 0 }, Rule::NonZero),
            }],
            picture: None,
            texts: vec![],
        }],
        ..draw::Page::default()
    }
}

/// The exact share of pixel (x, y) below the line from (0, y0) to (w, y1) (y down), by 256 columns.
fn exact(x: u32, y: u32, w: f64, y0: f64, y1: f64) -> f64 {
    let mut sum = 0.0;
    for i in 0..256 {
        let fx = f64::from(x) + (f64::from(i) + 0.5) / 256.0;
        let line = y0 + (y1 - y0) * fx / w;
        let top = f64::from(y);
        sum += (top + 1.0 - line.max(top)).clamp(0.0, 1.0);
    }
    sum / 256.0
}

/// Per tile (column, row of tiles): the edge pixels, the most a pixel's coverage is off the exact
/// one, and the pixels drawn all or nothing where the exact share is between 0.1 and 0.9.
#[derive(Default, Clone, Copy, Debug)]
struct Tile {
    edge: usize,
    most_off: f64,
    hard: usize,
}

#[test]
#[ignore = "draws pages of 81 and 120 Mpx"]
fn an_edge_past_8191_px_is_smoothed_as_one_inside_the_first_tile() {
    for (w, h) in [(9000u32, 9000u32), (20_000, 6000)] {
        let drawn = vector::draw(&page(w, h), &[], w, h, 72).unwrap();
        let (y0, y1) = (f64::from(h) - 200.3, 200.1);
        let tiles_x = w.div_ceil(TILE) as usize;
        let mut tiles = vec![Tile::default(); tiles_x * h.div_ceil(TILE) as usize];
        let mut seam_off = 0usize;
        let mut off_tiles = vec![(0usize, [255u8; 3], u32::MAX, 0u32, u32::MAX, 0u32); tiles.len()];
        let mut row = Vec::new();
        for y in 0..h {
            drawn.rgb_row(y, &mut row);
            // The edge crosses row y between these columns.
            let fy = f64::from(y);
            let at = |line: f64| f64::from(w) * (line - y0) / (y1 - y0);
            let (a, b) = (at(fy + 1.0).floor() - 1.0, at(fy).ceil() + 1.0);
            let (a, b) = (a.max(0.0) as u32, (b.max(0.0) as u32).min(w - 1));
            for x in a..=b {
                let want = exact(x, y, f64::from(w), y0, y1);
                if !(0.02..=0.98).contains(&want) {
                    continue;
                }
                let got = f64::from(255 - row[3 * x as usize]) / 255.0;
                let t = &mut tiles[(y / TILE) as usize * tiles_x + (x / TILE) as usize];
                t.edge += 1;
                t.most_off = t.most_off.max((got - want).abs());
                if (0.1..=0.9).contains(&want) && (got == 0.0 || got == 1.0) {
                    t.hard += 1;
                }
            }
            // Inside the figure, well away from its edges, every pixel is black, at the seams too.
            for x in (b + 4)..w.saturating_sub(2) {
                let px = &row[3 * x as usize..3 * x as usize + 3];
                if fy < f64::from(h) - 3.0 && px != [0, 0, 0] {
                    seam_off += 1;
                    let o = &mut off_tiles[(y / TILE) as usize * tiles_x + (x / TILE) as usize];
                    o.0 += 1;
                    o.1 = [px[0], px[1], px[2]];
                    o.2 = o.2.min(x);
                    o.3 = o.3.max(x);
                    o.4 = o.4.min(y);
                    o.5 = o.5.max(y);
                }
            }
        }
        println!("{w} x {h}: inside pixels not black {seam_off}");
        for (i, o) in off_tiles.iter().enumerate().filter(|(_, o)| o.0 > 0) {
            println!(
                "  not black in tile {i}: {} (last {:?}), x {}..{}, y {}..{}",
                o.0, o.1, o.2, o.3, o.4, o.5
            );
        }
        for (i, t) in tiles.iter().enumerate() {
            println!(
                "  tile ({}, {}): edge pixels {}, most off the exact coverage {:.3}, drawn all or nothing {}",
                i % tiles_x,
                i / tiles_x,
                t.edge,
                t.most_off,
                t.hard
            );
        }
        assert_eq!(seam_off, 0);
        for t in tiles.iter().filter(|t| t.edge > 0) {
            assert_eq!(t.hard, 0, "{t:?}");
            assert!(t.most_off < 0.2, "{t:?}");
        }
    }
}

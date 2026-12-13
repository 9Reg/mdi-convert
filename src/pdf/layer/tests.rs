//! The layer's geometry, its skipped words and its charges (spec 0001 §3b, §3d, §8), on made-up
//! layers read by the real reader from `tests/enc/textlayer.rs`'s tags. No real data.

use super::*;
use crate::container::{PageKind, Tag};
use crate::enc::textlayer::{Body, Box4, text_value, union};
use crate::pdf::budget::Object;
use crate::textlayer::Reader;

/// Points a pixel at 300 dpi.
const K: f64 = 72.0 / 300.0;

fn read(text: &str, body: &Body, width: u32, height: u32) -> TextLayer {
    let tv = text_value(text);
    let tag = body.tag();
    Reader::new()
        .read(
            PageKind::Ptc,
            width,
            height,
            Tag::Present(&tv),
            Tag::Present(&tag),
        )
        .layer
}

fn grid(width: u32, height: u32) -> Grid {
    grid_at(width, height, 300.0, 300.0)
}

/// A page of `width` x `height` pixels at `dpi_x` across and `dpi_y` down.
fn grid_at(width: u32, height: u32, dpi_x: f64, dpi_y: f64) -> Grid {
    Grid {
        width,
        height,
        dpi_x,
        dpi_y,
    }
}

/// What [`prepare`] gives, and the budget, fonts and faces after it.
struct Out {
    prepared: Prepared,
    fact: LayerFact,
    content: u64,
    budget: Budget,
    faces: Faces,
}

fn prepare_on(layer: &TextLayer, grid: Grid, content: u64, mut budget: Budget) -> Out {
    let mut fonts = Fonts::default();
    let mut faces = Faces::default();
    let (prepared, fact, content) =
        prepare_in(layer, grid, content, &mut budget, &mut fonts, &mut faces);
    Out {
        prepared,
        fact,
        content,
        budget,
        faces,
    }
}

/// [`prepare`] on a budget, fonts and faces the caller keeps, as a document's pages share them.
fn prepare_in(
    layer: &TextLayer,
    grid: Grid,
    content: u64,
    budget: &mut Budget,
    fonts: &mut Fonts,
    faces: &mut Faces,
) -> (Prepared, LayerFact, u64) {
    prepare(
        layer,
        grid,
        content,
        Writing {
            budget,
            fonts,
            faces,
        },
    )
}

fn near(got: f32, want: f64, what: &str) {
    assert!(
        (f64::from(got) - want).abs() < 1e-4,
        "{what}: {got} against {want}"
    );
}

/// The four corners a word's `cm` maps its run's box to: (0, 0) to (0.5 h n, h) before the scale.
fn corners(p: &Placed, n: usize) -> Vec<(i64, i64)> {
    let t = p.at;
    let len = f64::from(ADVANCE) * f64::from(p.size) * n as f64;
    let h = f64::from(p.size);
    let mut out: Vec<(i64, i64)> = [(0.0, 0.0), (len, 0.0), (0.0, h), (len, h)]
        .iter()
        .map(|&(x, y)| {
            let px = f64::from(t.sx()) * x + f64::from(t.kx()) * y + f64::from(t.tx());
            let py = f64::from(t.ky()) * x + f64::from(t.sy()) * y + f64::from(t.ty());
            // In hundredths of a point.
            ((px * 100.0).round() as i64, (py * 100.0).round() as i64)
        })
        .collect();
    out.sort_unstable();
    out
}

/// The corners of a box of pixels [x0, x1) x [y0, y1), in hundredths of a point, at 300 dpi.
fn box_corners(x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<(i64, i64)> {
    box_corners_at([K, K], x0, y0, x1, y1)
}

/// [`box_corners`] at `kx` points a pixel across and `ky` down.
fn box_corners_at([kx, ky]: [f64; 2], x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<(i64, i64)> {
    let p = |v: u32, k: f64| (f64::from(v) * k * 100.0).round() as i64;
    let mut out = vec![
        (p(x0, kx), p(y0, ky)),
        (p(x1, kx), p(y0, ky)),
        (p(x0, kx), p(y1, ky)),
        (p(x1, kx), p(y1, ky)),
    ];
    out.sort_unstable();
    out
}

#[test]
fn a_word_is_scaled_to_its_box_with_its_baseline_a_fifth_above_the_bottom() {
    let text = "abcd";
    let layer = read(text, &Body::new(text), 1000, 1000);
    let out = prepare_on(&layer, grid(1000, 1000), 240, Budget::new());
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!((out.fact.words_drawn, out.fact.words_skipped), (1, 0));
    let p = out.prepared.words[0];
    // Box fields (10, 10) 40 x 20: pixels [10, 51) x [10, 31), A = 41, h = 21, n = 4.
    let s = 41.0 / (0.5 * 21.0 * 4.0);
    near(p.at.sx(), K * s, "a");
    near(p.at.ky(), 0.0, "b");
    near(p.at.kx(), 0.0, "c");
    near(p.at.sy(), K, "d");
    near(p.at.tx(), K * 10.0, "e");
    near(p.at.ty(), K * 10.0, "f");
    assert_eq!(p.size, 21.0);
    near(p.baseline, 21.0 - 21.0 / 5.0, "baseline");
    assert_eq!(corners(&p, 4), box_corners(10, 10, 51, 31));
    // The word: its cm, one run of 4 + 1 glyphs; then the fill once.
    let word = (6 + 3 + 5 + 5) * 20 + 2 * 100;
    assert_eq!(out.content, 240 + word + 3 * 20 + 100);
}

#[test]
fn a_turned_page_turns_the_text_and_keeps_every_word_on_its_box() {
    // A square page at 300 dpi, and one wider than high at 200 dpi across and 400 down, where a
    // quarter turn's shift is the page's other side and each axis has its own points a pixel.
    for (w, h, dpi_x, dpi_y) in [(1000, 1000, 300.0, 300.0), (600, 400, 200.0, 400.0)] {
        let k = [72.0 / dpi_x, 72.0 / dpi_y];
        let (fw, fh) = (w as f32, h as f32);
        // m11 m12 m21 m22 dx dy: none, a quarter turn each way, a half turn; the words near the
        // far edges, so a page clipped to its wrong side would cut them.
        let turns: [[f32; 6]; 4] = [
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [0.0, 1.0, -1.0, 0.0, fw, 0.0],
            [-1.0, 0.0, 0.0, -1.0, fw, fh],
            [0.0, -1.0, 1.0, 0.0, 0.0, fh],
        ];
        let text = "\rab cde\nf";
        for m in turns {
            let mut body = Body::new(text);
            body.matrix = m;
            let TextLayer::Read(read_layer) = read(text, &body, w, h) else {
                panic!("the layer of {m:?} on {w} x {h} is read");
            };
            let rects: Vec<(usize, Rect)> = read_layer
                .words()
                .map(|(s, w)| (s.chars().count(), w.rect))
                .collect();
            let layer = TextLayer::Read(read_layer);
            let out = prepare_on(&layer, grid_at(w, h, dpi_x, dpi_y), 0, Budget::new());
            assert_eq!(out.fact.words_drawn, 3, "{m:?} on {w} x {h}");
            for (p, (n, r)) in out.prepared.words.iter().zip(rects) {
                // Each word whole: none cut by the page's edge.
                assert_eq!(
                    (r.width().max(r.height()), r.width().min(r.height())),
                    (41, 21),
                    "{m:?} on {w} x {h}"
                );
                assert_eq!(
                    corners(p, n),
                    box_corners_at(k, r.x0, r.y0, r.x1, r.y1),
                    "{m:?} on {w} x {h}"
                );
                // No mirror: the turn keeps the glyphs upright in the text's own direction.
                let det = p.at.sx() * p.at.sy() - p.at.kx() * p.at.ky();
                assert!(det > 0.0, "{m:?}");
                // The size is the box's side across the text.
                let across = if m[0] != 0.0 {
                    r.y1 - r.y0
                } else {
                    r.x1 - r.x0
                };
                assert_eq!(p.size, across as f32, "{m:?}");
            }
            // Along the text: (m11, m12) scaled.
            let p = out.prepared.words[0];
            assert_eq!(
                (
                    p.at.sx().signum() * m[0].abs(),
                    p.at.ky().signum() * m[1].abs()
                ),
                (m[0], m[1]),
                "{m:?}"
            );
        }
    }
}

#[test]
fn a_word_of_control_characters_only_is_skipped_and_its_neighbours_drawn() {
    let text = "ab \u{11}\u{1} cd";
    let out = prepare_on(
        &read(text, &Body::new(text), 1000, 1000),
        grid(1000, 1000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!(
        (
            out.fact.words_drawn,
            out.fact.words_moved,
            out.fact.words_skipped
        ),
        (2, 0, 1)
    );
    // The room the draw takes its glyphs from was reserved with the charge, before the page.
    assert!(out.prepared.room.is_some());
    // The kept words' room is theirs alone: two words of two bytes, not the skipped one.
    room_is_the_kept_words(&out.prepared, 2, 4);
}

/// The words' and text's rooms of `prepared` are exactly its `words` kept words and their `text`
/// bytes: reserved from what is kept, nothing of a skipped word.
fn room_is_the_kept_words(prepared: &Prepared, words: usize, text: usize) {
    assert_eq!(
        (prepared.words.len(), prepared.text.len()),
        (words, text),
        "kept"
    );
    assert_eq!(
        (prepared.words.capacity(), prepared.text.capacity()),
        (words, text),
        "the rooms"
    );
}

/// The layer of the re-check's probe of mdi-61: one word kept ("ab"), 65 000 words of a control
/// character (the reader's skipped), one of 6 000 000 characters (skipped by the pen's rule), every
/// box the same 41 x 21 pixels.
fn kept_one_of_many() -> TextLayer {
    let mut text = String::from("\rab ");
    for _ in 0..65_000 {
        text.push_str("\u{1} ");
    }
    text.push_str(&"a".repeat(6_000_000));
    text.push('\n');
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 50, 30]; 65_002];
    body.line_boxes = vec![[10, 10, 50, 30]];
    body.zone_boxes = vec![[10, 10, 50, 30]];
    read(&text, &body, 1000, 1000)
}

#[test]
fn kept_text_of_three_byte_characters_past_a_fortieth_of_the_page_content_is_drawn() {
    // 1 500 words of 1 000 CJK characters: 60 630 000 bytes of content, under 64 MiB, and
    // 4 500 000 bytes of text, past 64 MiB / 40 (1.6 MiB) but under its tenth (6.4 MiB), the room
    // of 4 bytes a character the kept text may take.
    let c = distinct(1).next().unwrap();
    assert_eq!(c.len_utf8(), 3);
    let word: String = std::iter::repeat_n(c, 1000).collect();
    let mut text = String::from("\r");
    for _ in 0..1500 {
        text.push_str(&word);
        text.push(' ');
    }
    text.push('\n');
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 50, 30]; 1500];
    body.line_boxes = vec![[10, 10, 50, 30]];
    body.zone_boxes = vec![[10, 10, 50, 30]];
    let out = prepare_on(
        &read(&text, &body, 1000, 1000),
        grid(1000, 1000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!(out.fact.words_drawn, 1500);
    let content = 1500 * word_cost(1001, 1).bytes() + FILL.bytes();
    assert_eq!(out.content, content);
    assert!(content < limits::MAX_PAGE_CONTENT_BYTES);
    let text_bytes = 1500 * 3000;
    assert!(text_bytes as u64 > limits::MAX_PAGE_CONTENT_BYTES / word_glyph().bytes());
    room_is_the_kept_words(&out.prepared, 1500, text_bytes);
}

#[test]
fn the_kept_words_room_is_sized_by_the_words_kept_not_those_read() {
    // Before, the rooms were sized by every word read: 65 002 words (2 340 072 bytes) and 6 000 002
    // bytes of text held through the marks for one word of 2 characters.
    let out = prepare_on(&kept_one_of_many(), grid(1000, 1000), 0, Budget::new());
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!((out.fact.words_drawn, out.fact.words_skipped), (1, 65_001));
    room_is_the_kept_words(&out.prepared, 1, 2);
    assert_eq!(out.content, word_cost(3, 1).bytes() + FILL.bytes());
    // The draw's room is the kept word's glyphs ("ab" and the space), not the most a run holds.
    assert_eq!(
        format!("{:?}", out.prepared.room),
        "Some(RunRoom { glyphs: 3, .. })"
    );
}

#[test]
fn a_word_whose_scale_draws_nothing_is_skipped() {
    // 1000 characters in a box 2 pixels along and 1000 high: s = 2 / 500 000, under 1e-6 in points.
    let long = "x".repeat(1000);
    let text = format!("{long} ab");
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 11, 1009], [100, 10, 140, 30]];
    let out = prepare_on(
        &read(&text, &body, 2000, 2000),
        grid(2000, 2000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!((out.fact.words_drawn, out.fact.words_skipped), (1, 1));
}

#[test]
fn geometry_refuses_a_box_with_no_side_and_a_flat_scale() {
    let m = Matrix::IDENTITY;
    let r = |x0, y0, x1, y1| Rect { x0, y0, x1, y1 };
    assert!(geometry(r(10, 10, 10, 20), m, [K, K], 3).is_none());
    assert!(geometry(r(10, 10, 20, 10), m, [K, K], 3).is_none());
    assert!(geometry(r(10, 10, 20, 20), m, [K, K], 0).is_none());
    assert!(geometry(r(10, 10, 12, 1010), m, [K, K], 1000).is_none());
    assert!(geometry(r(10, 10, 12, 1010), m, [K, K], 900).is_some());
}

#[test]
fn geometry_refuses_a_pen_past_a_million_points() {
    // A box 2 high, as long as it has characters (scale 1): the pen 0.5 x 2 x (n + 1).
    let m = Matrix::IDENTITY;
    let r = |n: u32| Rect {
        x0: 10,
        y0: 10,
        x1: 10 + n,
        y1: 12,
    };
    assert!(geometry(r(999_999), m, [K, K], 999_999).is_some());
    assert!(geometry(r(1_000_000), m, [K, K], 1_000_000).is_none());
}

#[test]
fn a_word_cut_by_the_page_edge_fills_what_is_left_of_its_box() {
    let text = "abcd";
    // Box fields x 10 to 50; the page is 40 wide: [10, 40).
    let out = prepare_on(
        &read(text, &Body::new(text), 40, 1000),
        grid(40, 1000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.words_drawn, 1);
    let p = out.prepared.words[0];
    near(p.at.sx(), K * 30.0 / (0.5 * 21.0 * 4.0), "a");
    assert_eq!(corners(&p, 4), box_corners(10, 10, 40, 31));
}

#[test]
fn the_space_is_the_last_glyph_of_a_word_and_not_in_its_scale() {
    let mut faces = Faces::default();
    let steps = steps_of("ab\u{fffe}", &mut faces).unwrap();
    assert_eq!(steps.iter().filter(|s| s.starts).count(), 1);
    let ids: Vec<u32> = steps.iter().map(|s| u32::from(s.id)).collect();
    // a, b, U+FFFE through the filter (U+FFFD), the space: four distinct characters.
    let want: Vec<u32> = ['a', 'b', '\u{fffd}', ' ']
        .iter()
        .map(|&c| u32::from(faces.blank(c).unwrap().1))
        .collect();
    assert_eq!(ids, want);
    assert_eq!(ids, [1, 2, 3, 4]);
    // The scale counts the 3 characters, not the space: a box 15 along at h 10 is s = 1.
    let (at, _, _) = geometry(
        Rect {
            x0: 0,
            y0: 0,
            x1: 15,
            y1: 10,
        },
        Matrix::IDENTITY,
        [1.0, 1.0],
        3,
    )
    .unwrap();
    near(at.sx(), 1.0, "s");
}

#[test]
fn a_long_word_is_cut_into_runs_each_at_its_first_glyph() {
    let mut faces = Faces::default();
    let word = "y".repeat(MAX_RUN_GLYPHS);
    let steps = steps_of(&word, &mut faces).unwrap();
    // 16 383 y and the space: two runs, the second at the space.
    let starts: Vec<usize> = steps.iter().filter(|s| s.starts).map(|s| s.at).collect();
    assert_eq!(starts, [0, MAX_RUN_GLYPHS]);
    assert_eq!(count_runs(&word, &mut faces), Some(2));
}

/// The glyphs [`walk`] gives for `chars`.
fn steps_of(chars: &str, faces: &mut Faces) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    walk(chars, faces, |_, step| {
        steps.push(step);
        true
    })
    .then_some(steps)
}

#[test]
fn past_the_page_content_the_layer_is_dropped_and_charges_nothing() {
    let text = "ab cd";
    let layer = read(text, &Body::new(text), 1000, 1000);
    let content = limits::MAX_PAGE_CONTENT_BYTES - 500;
    let mut budget = Budget::new();
    budget.charge_bytes(content).unwrap();
    let out = prepare_on(&layer, grid(1000, 1000), content, budget.clone());
    assert_eq!(out.fact, LayerFact::of(LayerState::Dropped(CONTENT)));
    assert_eq!(out.fact.state.to_string(), "dropped: work");
    assert_eq!(out.content, content);
    assert_eq!(out.budget, budget);
    assert_eq!(out.prepared.len(), 0);
    // Both words fit and the fill does not: dropped; with room for all three: drawn.
    let out = prepare_on(&layer, grid(1000, 1000), content - 500, budget.clone());
    assert_eq!(out.fact.state, LayerState::Dropped(CONTENT));
    let out = prepare_on(&layer, grid(1000, 1000), content - 2000, budget);
    assert_eq!(out.fact.state, LayerState::Drawn);
}

#[test]
fn past_a_cap_of_the_pdf_the_layer_is_dropped_and_charges_nothing() {
    let text = "ab cd";
    let layer = read(text, &Body::new(text), 1000, 1000);
    let mut budget = Budget::new();
    budget.charge_bytes(limits::MAX_PDF_BYTES - 1000).unwrap();
    let out = prepare_on(&layer, grid(1000, 1000), 0, budget.clone());
    let pdf_bytes = over(OverCap {
        cap: Cap::PdfBytes,
        sum: 0,
    });
    assert_eq!(out.fact.state, LayerState::Dropped(pdf_bytes));
    assert_eq!(out.content, 0);
    assert_eq!(out.budget, budget);
    // The blank font's file is what does not fit: with room for it, drawn.
    let mut budget = Budget::new();
    budget
        .charge_bytes(limits::MAX_PDF_BYTES - 400_000)
        .unwrap();
    let out = prepare_on(&layer, grid(1000, 1000), 0, budget);
    assert_eq!(out.fact.state, LayerState::Drawn);
}

#[test]
fn the_readers_fault_and_an_empty_layer_pass_through_uncharged() {
    let fault = Dropped {
        fault: Fault::Zlib,
        detail: "test",
    };
    let out = prepare_on(&TextLayer::Dropped(fault), grid(10, 10), 7, Budget::new());
    assert_eq!(out.fact, LayerFact::of(LayerState::Dropped(fault)));
    assert_eq!(out.fact.state.to_string(), "dropped: zlib");
    assert_eq!((out.content, out.budget), (7, Budget::new()));
    let out = prepare_on(&TextLayer::None, grid(10, 10), 7, Budget::new());
    assert_eq!(out.fact, LayerFact::of(LayerState::NoText));
    assert_eq!(out.fact.state.to_string(), "none");
    // A layer of no word: none.
    let out = prepare_on(
        &read("", &Body::new(""), 100, 100),
        grid(100, 100),
        7,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::NoText);
    assert_eq!((out.content, out.budget), (7, Budget::new()));
    assert_eq!(out.faces.blank_font(0).map(|_| ()), None);
}

#[test]
fn a_word_wholly_outside_is_moved_to_its_line_and_counted() {
    // Ten words on one line, the last wholly outside the page (1 in 10 is not over the rule).
    let text = "\ra b c d e f g h i j\n";
    let mut body = Body::new(text);
    let last: &mut Box4 = body.word_boxes.last_mut().unwrap();
    *last = [3000, 10, 3040, 30];
    let out = prepare_on(
        &read(text, &body, 1000, 1000),
        grid(1000, 1000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!(
        (
            out.fact.words_drawn,
            out.fact.words_moved,
            out.fact.words_skipped
        ),
        (10, 1, 0)
    );
}

#[test]
fn a_moved_word_that_is_skipped_is_not_counted_as_moved() {
    // The same line, the moved word 100 000 characters long: its pen is past 1e6, so it is
    // skipped, and `words_moved` counts only the moved words that are kept.
    let long = "a".repeat(100_000);
    let text = format!("\ra b c d e f g h i {long}\n");
    let mut body = Body::new(&text);
    let last: &mut Box4 = body.word_boxes.last_mut().unwrap();
    *last = [3000, 10, 3040, 30];
    let out = prepare_on(
        &read(&text, &body, 1000, 1000),
        grid(1000, 1000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!(
        (
            out.fact.words_drawn,
            out.fact.words_moved,
            out.fact.words_skipped
        ),
        (9, 0, 1)
    );
}

#[test]
fn a_layer_with_no_kept_word_is_none_keeps_its_skipped_and_charges_nothing() {
    let text = "\u{11}\u{1}";
    let out = prepare_on(
        &read(text, &Body::new(text), 1000, 1000),
        grid(1000, 1000),
        7,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::NoText);
    assert_eq!(out.fact.state.to_string(), "none");
    assert_eq!(out.fact.words_skipped, 1);
    assert_eq!((out.fact.words_drawn, out.fact.words_moved), (0, 0));
    assert_eq!((out.content, out.budget), (7, Budget::new()));
    assert_eq!(out.prepared.len(), 0);
    assert!(out.prepared.room.is_none());
    // No fill, so no font: the blank font is never asked for.
    assert_eq!(out.faces.blank_font(0).map(|_| ()), None);
}

#[test]
fn a_word_too_long_for_the_page_content_is_dropped_before_it_is_walked() {
    // 1.8 M characters cost over 64 MiB of content from their count alone: dropped with no glyph
    // looked up (no face is made).
    let text = "a".repeat(1_800_000);
    let mut body = Body::new(&text);
    body.word_boxes = vec![[10, 10, 2990, 10]];
    let out = prepare_on(
        &read(&text, &body, 3000, 100),
        grid(3000, 100),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Dropped(CONTENT));
    assert_eq!(out.content, 0);
    assert_eq!(out.faces.blank_font(0).map(|_| ()), None);
}

#[test]
fn a_kept_word_is_36_bytes() {
    // spec 0001 §8: a word kept from charging to drawing, under a tenth of its content's estimate.
    assert_eq!(std::mem::size_of::<Placed>(), 36);
}

/// `n` distinct characters from U+4E00 up, each one the filter keeps as it is.
fn distinct(n: usize) -> impl Iterator<Item = char> {
    (0x4E00u32..)
        .filter_map(char::from_u32)
        .filter(|c| unicode::filter(*c) == *c)
        .take(n)
}

/// Faces whose first blank font is full: the space and 65 533 other characters, so the next new
/// character opens the second.
fn faces_with_a_full_blank_font() -> Faces {
    let mut faces = Faces::default();
    assert_eq!(faces.blank(' '), Some((0, 1)));
    for c in distinct(65_533) {
        assert_eq!(faces.blank(c).map(|(font, _)| font), Some(0));
    }
    faces
}

#[test]
fn a_word_over_two_blank_fonts_is_a_run_at_each_change_and_charged_as_its_runs() {
    let mut faces = faces_with_a_full_blank_font();
    let old = distinct(1).next().unwrap();
    // An old character (font 0), a new one (font 1), the space (font 0): three runs, at 0, 1, 2.
    let word = format!("{old}a");
    let steps = steps_of(&word, &mut faces).unwrap();
    let fonts: Vec<usize> = steps.iter().map(|s| s.font).collect();
    assert_eq!(fonts, [0, 1, 0]);
    let starts: Vec<usize> = steps.iter().filter(|s| s.starts).map(|s| s.at).collect();
    assert_eq!(starts, [0, 1, 2]);
    assert_eq!(count_runs(&word, &mut faces), Some(3));
    // Its least, from its 3 glyphs, is one run; it is three. With the content at 64 MiB less its
    // least, the least fits and the three runs do not: past the page content, before the PDF
    // (whose bytes here have room for less than the word).
    let least = word_cost(3, 1).bytes();
    let three = word_cost(3, 3).bytes();
    assert_eq!(three - least, 2 * (3 * 20 + 100));
    let layer = read(&word, &Body::new(&word), 1000, 1000);
    let mut budget = Budget::new();
    budget
        .charge_bytes(limits::MAX_PDF_BYTES - (three - 1))
        .unwrap();
    let before = budget.clone();
    let mut fonts = Fonts::default();
    let (_, fact, content) = prepare_in(
        &layer,
        grid(1000, 1000),
        limits::MAX_PAGE_CONTENT_BYTES - least,
        &mut budget,
        &mut fonts,
        &mut faces,
    );
    assert_eq!(fact.state, LayerState::Dropped(CONTENT));
    assert_eq!(content, limits::MAX_PAGE_CONTENT_BYTES - least);
    assert_eq!(budget, before);
    // With room for its three runs and the fill: drawn, the content exactly 64 MiB.
    let mut budget = Budget::new();
    let (_, fact, content) = prepare_in(
        &layer,
        grid(1000, 1000),
        limits::MAX_PAGE_CONTENT_BYTES - three - FILL.bytes(),
        &mut budget,
        &mut fonts,
        &mut faces,
    );
    assert_eq!(fact.state, LayerState::Drawn);
    assert_eq!(content, limits::MAX_PAGE_CONTENT_BYTES);
    // On a next page, its fonts and glyphs the PDF's already: the PDF's bytes are charged its three
    // runs and the fill, not its least.
    let before = budget.pdf_bytes();
    let (_, fact, _) = prepare_in(
        &layer,
        grid(1000, 1000),
        0,
        &mut budget,
        &mut fonts,
        &mut faces,
    );
    assert_eq!(fact.state, LayerState::Drawn);
    assert_eq!(budget.pdf_bytes() - before, three + FILL.bytes());
}

#[test]
fn a_drawn_layer_charges_each_word_the_fill_and_its_font_once() {
    let text = "abcd";
    let layer = read(text, &Body::new(text), 1000, 1000);
    let (mut budget, mut fonts, mut faces) = (Budget::new(), Fonts::default(), Faces::default());
    let (_, fact, _) = prepare_in(
        &layer,
        grid(1000, 1000),
        0,
        &mut budget,
        &mut fonts,
        &mut faces,
    );
    assert_eq!(fact.state, LayerState::Drawn);
    // The word: its cm, one run of 4 + 1 glyphs, q and Q; the fill once.
    let word = word_cost(5, 1).bytes();
    assert_eq!(word, (6 + 3 + 5) * 20 + 5 * 20 + 2 * 100);
    let blank = faces.blank_font(0).unwrap().font_file_bytes();
    assert!(blank > 0);
    let mut want = Budget::new();
    want.charge_bytes(word + FILL.bytes()).unwrap();
    want.charge_objects(Object::Font, 1).unwrap();
    want.charge_bytes(blank).unwrap();
    want.charge_objects(Object::Glyph, 5).unwrap();
    assert_eq!(budget, want);
    // The same word on a next page: its font and glyphs are the PDF's already, so only its content.
    let (_, fact, _) = prepare_in(
        &layer,
        grid(1000, 1000),
        0,
        &mut budget,
        &mut fonts,
        &mut faces,
    );
    assert_eq!(fact.state, LayerState::Drawn);
    want.charge_bytes(word + FILL.bytes()).unwrap();
    assert_eq!(budget, want);
}

#[test]
fn past_the_pdfs_bytes_by_one_the_layer_is_dropped_whichever_charge_tips_it() {
    // Two words of 2 characters, their font charged on a first page: the PDF's room for the second
    // page's layer is its two words and the fill, then one byte less (the fill tips it), then one
    // byte less than the first word (the word tips it).
    let text = "ab cd";
    let layer = read(text, &Body::new(text), 1000, 1000);
    let word = word_cost(3, 1).bytes();
    let all = 2 * word + FILL.bytes();
    let pdf_bytes = LayerState::Dropped(over(OverCap {
        cap: Cap::PdfBytes,
        sum: 0,
    }));
    for (room, want) in [
        (all, LayerState::Drawn),
        (all - 1, pdf_bytes),
        (2 * word - 1, pdf_bytes),
        (word - 1, pdf_bytes),
    ] {
        let (mut budget, mut fonts, mut faces) =
            (Budget::new(), Fonts::default(), Faces::default());
        let first = prepare_in(
            &layer,
            grid(1000, 1000),
            0,
            &mut budget,
            &mut fonts,
            &mut faces,
        );
        assert_eq!(first.1.state, LayerState::Drawn);
        let left = limits::MAX_PDF_BYTES - budget.pdf_bytes();
        budget.charge_bytes(left - room).unwrap();
        let before = budget.clone();
        let (_, fact, content) = prepare_in(
            &layer,
            grid(1000, 1000),
            0,
            &mut budget,
            &mut fonts,
            &mut faces,
        );
        assert_eq!(fact.state, want, "room {room}");
        if want == LayerState::Drawn {
            assert_eq!(budget.pdf_bytes(), limits::MAX_PDF_BYTES);
            assert_eq!(content, all);
        } else {
            assert_eq!((budget, content), (before, 0), "room {room}");
        }
    }
}

#[test]
fn the_page_content_holds_the_layer_up_to_64_mib_exactly() {
    let text = "ab";
    let layer = read(text, &Body::new(text), 1000, 1000);
    let max = limits::MAX_PAGE_CONTENT_BYTES;
    let word = word_cost(3, 1).bytes();
    assert_eq!(word, 500);
    let layered = word + FILL.bytes();
    // The fill's check: the layer ends the content at 64 MiB exactly, then one past it.
    let out = prepare_on(&layer, grid(1000, 1000), max - layered, Budget::new());
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!(out.content, max);
    let out = prepare_on(&layer, grid(1000, 1000), max - layered + 1, Budget::new());
    assert_eq!(out.fact.state, LayerState::Dropped(CONTENT));
    assert_eq!(out.content, max - layered + 1);
    // The word's checks: a word that ends the content at 64 MiB exactly passes both (its least and
    // its runs) and goes on to the PDF's bytes, which have no room for it here; one byte more of
    // content and the page content drops it first.
    let mut tight = Budget::new();
    tight
        .charge_bytes(limits::MAX_PDF_BYTES - (word - 1))
        .unwrap();
    let pdf_bytes = LayerState::Dropped(over(OverCap {
        cap: Cap::PdfBytes,
        sum: 0,
    }));
    let out = prepare_on(&layer, grid(1000, 1000), max - word, tight.clone());
    assert_eq!(out.fact.state, pdf_bytes);
    let out = prepare_on(&layer, grid(1000, 1000), max - word + 1, tight);
    assert_eq!(out.fact.state, LayerState::Dropped(CONTENT));
}

#[test]
fn a_word_the_reader_put_off_the_page_is_skipped_once() {
    // Nine words on the first line; the tenth alone on the second, it and its line wholly outside
    // the page: the reader skips it (1 in 10 is not over the rule), and the drawing does not count
    // it again.
    let text = "\ra b c d e f g h i\nj\n";
    let mut body = Body::new(text);
    *body.word_boxes.last_mut().unwrap() = [3000, 40, 3040, 60];
    body.line_boxes[1] = [3000, 40, 3040, 60];
    body.zone_boxes = vec![union(&body.line_boxes).unwrap()];
    let TextLayer::Read(read_layer) = read(text, &body, 1000, 1000) else {
        panic!("the layer is read");
    };
    assert_eq!(read_layer.counts().skipped, 1);
    assert_eq!(
        read_layer
            .words()
            .filter(|(_, w)| w.place == Place::Off)
            .count(),
        1
    );
    let out = prepare_on(
        &TextLayer::Read(read_layer),
        grid(1000, 1000),
        0,
        Budget::new(),
    );
    assert_eq!(out.fact.state, LayerState::Drawn);
    assert_eq!(
        (
            out.fact.words_drawn,
            out.fact.words_moved,
            out.fact.words_skipped
        ),
        (9, 0, 1)
    );
}

#[test]
fn geometry_refuses_a_cm_entry_times_the_size_past_a_million() {
    // A box 100 along and 20 000 across, one character: at 72 points a pixel the cm's d is 72 and
    // the size 20 000, each under 1e6, their product 1.44e6 over it; at 0.24 points a pixel, 4 800.
    let m = Matrix::IDENTITY;
    let r = Rect {
        x0: 0,
        y0: 0,
        x1: 100,
        y1: 20_000,
    };
    assert!(geometry(r, m, [72.0, 72.0], 1).is_none());
    assert!(geometry(r, m, [K, K], 1).is_some());
}

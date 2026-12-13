//! A vector page's texts as krilla draws them (spec 0001 §3d): each [`draw::Text`] of the list
//! becomes a checked [`Run`] of its page font, filled in the text's colour, at its origin, or, for a
//! turned or stretched text, at (0, 0) under its axes about the origin.
//!
//! Everything is built and checked before the page starts; [`Placed::draw`] holds no `?`, `unwrap`,
//! index or early return, and pops the one transform it pushes.

use krilla::geom::Transform;
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, FillRule};
use krilla::surface::Surface;

use super::document::WriteError;
use super::vector::{BROKEN_LIST, checked, rgb_of};
use crate::draw::{self, PageFont};
use crate::font::{MAX_RUN_GLYPHS, Run};

/// A value under this either way, and not 0, is written as 0 (spec 0001 §3d, "Numbers").
const MIN_NUMBER: f32 = 1e-6;

/// A text of the list, checked, as krilla draws it.
pub(super) struct Placed {
    run: Run,
    fill: Fill,
    /// The text's axes about its origin, the run then at (0, 0); `None`: the run at its origin.
    axes: Option<Transform>,
}

impl Placed {
    /// The run, for the writer's charge of fonts and glyphs.
    pub(super) fn run(&self) -> &Run {
        &self.run
    }

    /// Draws the text: its fill, no stroke (krilla would stroke the glyphs too), and its axes pushed
    /// and popped around the run. No `?`, index or early return.
    pub(super) fn draw(&self, surface: &mut Surface<'_>) {
        surface.set_fill(Some(self.fill.clone()));
        surface.set_stroke(None);
        match &self.axes {
            Some(axes) => {
                surface.push_transform(axes);
                self.run.draw(surface);
                surface.pop();
            }
            None => self.run.draw(surface),
        }
    }
}

/// Text `text` of a page whose fonts are `fonts` and whose `cm` is `cm`, checked as spec 0001 §3d
/// asks: its font is one of the page's, every glyph id 1 to n − 1 and its character one the filter
/// keeps, every number and pen position, the size and each advance in ems finite and at most
/// 1 000 000, and every entry of the product of `cm` and the text's axes too.
///
/// # Errors
///
/// [`BROKEN_LIST`] when one fails: [`draw_page`](crate::draw::draw_page) checked the same, so the
/// list is not one it makes.
pub(super) fn place(
    text: &draw::Text,
    fonts: &[PageFont],
    cm: &[f32; 6],
) -> Result<Placed, WriteError> {
    let font = &fonts.get(text.font).ok_or(BROKEN_LIST)?.font;
    if text.glyphs.is_empty()
        || text.glyphs.len() > MAX_RUN_GLYPHS
        || !checked(text.size)
        || draws_nothing(text.size, text.axes)
    {
        return Err(BROKEN_LIST);
    }
    let size = text.size;
    let glyphs: Vec<(u16, char, f32)> = text
        .glyphs
        .iter()
        .map(|g| (g.id, g.text, g.advance / size))
        .collect();
    let (origin, axes) = match text.axes {
        None => ((text.origin.x, text.origin.y), None),
        Some(axes) => (
            (0.0, 0.0),
            Some(axes_of(axes, text.origin, cm).ok_or(BROKEN_LIST)?),
        ),
    };
    let run = font.run(origin, size, &glyphs).ok_or(BROKEN_LIST)?;
    Ok(Placed {
        run,
        fill: Fill {
            paint: rgb_of(text.color).into(),
            opacity: NormalizedF32::ONE,
            rule: FillRule::NonZero,
        },
        axes,
    })
}

/// Whether the writer takes `text` as listed: [`place`] on it. The builder runs it on every text it
/// lists, so the two sides run one check and cannot drift (spec 0001 §3d: a failing number is met
/// while the list is built, never in the writer).
pub(crate) fn takes(text: &draw::Text, fonts: &[PageFont], cm: &[f32; 6]) -> bool {
    place(text, fonts, cm).is_ok()
}

/// Whether a text of `size` and `axes`, as the writer gets them, draws nothing (spec 0001 §3d): the
/// size is 0 once a value under 1e-6 is 0, or the axes' determinant is, once their entries under
/// 1e-6 are. The builder lists no such text: it is `empty`.
pub(crate) fn draws_nothing(size: f32, axes: Option<[f32; 4]>) -> bool {
    let zeroed = |v: f32| {
        if v.abs() < MIN_NUMBER {
            0.0
        } else {
            f64::from(v)
        }
    };
    zeroed(size) == 0.0
        || axes.is_some_and(|[a, b, c, d]| zeroed(a) * zeroed(d) - zeroed(b) * zeroed(c) == 0.0)
}

/// krilla's transform of `axes` about `origin`: `None` when an entry is not finite or over
/// 1 000 000, when an entry of its product with `cm` is (spec 0001 §3d: the product of all matrices
/// in force, not each alone), or when its determinant is 0 once entries under 1e-6 are 0.
fn axes_of(axes: [f32; 4], origin: draw::Pt, cm: &[f32; 6]) -> Option<Transform> {
    let entry = |v: f32| -> Option<f32> {
        if !checked(v) {
            None
        } else if v.abs() < MIN_NUMBER {
            Some(0.0)
        } else {
            Some(v)
        }
    };
    let [a, b, c, d] = axes;
    let t = [
        entry(a)?,
        entry(b)?,
        entry(c)?,
        entry(d)?,
        entry(origin.x)?,
        entry(origin.y)?,
    ];
    let [a, b, c, d, e, f] = t.map(f64::from);
    if a * d - b * c == 0.0 {
        return None;
    }
    // cm after t: x' = cm(t(x)), in f64, each entry held to the bound as krilla gets it.
    let [ca, cb, cc, cd, ce, cf] = cm.map(f64::from);
    let product = [
        ca * a + cc * b,
        cb * a + cd * b,
        ca * c + cc * d,
        cb * c + cd * d,
        ca * e + cc * f + ce,
        cb * e + cd * f + cf,
    ];
    if !product.iter().all(|&v| checked(v as f32)) {
        return None;
    }
    let [a, b, c, d, e, f] = t;
    Some(Transform::from_row(a, b, c, d, e, f))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::date::Moment;
    use crate::draw::{FontKey, Glyph, Pt, Rgb, Sheet, Text, draw_page_with};
    use crate::emf::{Reader, Turn};
    use crate::enc::emf as enc;
    use crate::font::{Faces, face_font};
    use crate::pdf::{Budget, Info, Writer};

    const SELECTOBJECT: u32 = 37;
    const SETTEXTCOLOR: u32 = 24;
    /// LOGFONT's escapement in EMR_EXTCREATEFONTINDIRECTW: record offset 8 (handle) + 4 + 8.
    const ESCAPEMENT_AT: usize = 20;

    fn info() -> Info<'static> {
        Info {
            created: None,
            moment: Moment::from(UNIX_EPOCH + Duration::from_secs(1_795_597_687)),
            creator: None,
        }
    }

    fn name(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// Face "A": code F0DF is glyph 1, F0DE glyph 2; F0DD has none (the missing glyph).
    fn faces() -> Faces {
        Faces::of_fonts(vec![(name("A"), face_font(&[(0xF0DF, 1), (0xF0DE, 2)]))])
    }

    /// The A4 sheet at 300 dpi of the encoder's device, as turned.
    fn sheet(turn: Turn) -> Sheet {
        let [w, h] = match turn {
            Turn::Quarter | Turn::ThreeQuarters => [3508, 2480],
            Turn::None | Turn::Half => [2480, 3508],
        };
        Sheet {
            pixels: [w, h],
            width_pt: f64::from(w) * 72.0 / 300.0,
            height_pt: f64::from(h) * 72.0 / 300.0,
        }
    }

    /// A page of three texts in face "A": level, turned 90° by the escapement, and one with a
    /// missing glyph; in blue.
    fn text_records(escapement: u32) -> Vec<Vec<u8>> {
        let mut font = enc::font(1, "A");
        enc::put32(&mut font, ESCAPEMENT_AT, escapement);
        vec![
            font,
            enc::word(SELECTOBJECT, 1),
            enc::word(SETTEXTCOLOR, 0x00FF_0000),
            enc::text_out(&[0xF0DF, 0xF0DE, 0xF0DF], Some(&[30, 30, 30]), 0),
            enc::text_out(&[0xF0DE, 0xF0DD, 0xF0DF], Some(&[30, 30, 30]), 0),
        ]
    }

    fn page_of(records: &[Vec<u8>], turn: Turn) -> draw::Page {
        let emf = enc::emf_of(records);
        let mut reader = Reader::new();
        let mut walk = reader.records(&emf).unwrap();
        draw_page_with(&mut walk, turn, sheet(turn), &mut faces()).unwrap()
    }

    fn texts(page: &draw::Page) -> Vec<&Text> {
        page.drawings.iter().flat_map(|d| &d.texts).collect()
    }

    const SETMAPMODE: u32 = 17;
    const SETWINDOWEXTEX: u32 = 9;
    const SETVIEWPORTEXTEX: u32 = 11;
    const HEIGHT_AT: usize = 12;

    /// Face "A" at height `height` under map mode 8 of window `w` and viewport `v`, then `text`.
    fn scaled(height: i32, w: (i32, i32), v: (i32, i32), text: Vec<u8>) -> draw::Page {
        let mut font = enc::font(1, "A");
        enc::put32(&mut font, HEIGHT_AT, height as u32);
        let rs = [
            enc::word(SETMAPMODE, 8),
            enc::pair(SETWINDOWEXTEX, w.0, w.1),
            enc::pair(SETVIEWPORTEXTEX, v.0, v.1),
            font,
            enc::word(SELECTOBJECT, 1),
            text,
        ];
        page_of(&rs, Turn::None)
    }

    /// The page goes through the writer: never a bug (review-text-writer F1).
    fn written(page: draw::Page) {
        Writer::new(&info(), Budget::new())
            .unwrap()
            .add_vector_page(page, &[])
            .unwrap()
            .0
            .finish()
            .unwrap();
    }

    #[test]
    fn what_the_builder_lists_the_writer_takes_on_every_path() {
        // A size of 1e-4 px is not 0 (spec 0001 §3d: only under 1e-6 is): drawn (re-check NEW-2).
        let mut text = enc::text_out(&[0xF0DF], Some(&[10]), 0);
        enc::put32(&mut text, 36, 10_000_000);
        enc::put32(&mut text, 40, 10_000_000);
        let page = scaled(-10, (100_000, 100_000), (1, 1), text);
        assert_eq!(texts(&page).len(), 1, "{:?}", page.facts);
        assert_eq!(texts(&page)[0].size, 1e-4);
        written(page);
        // An x stretch of 1e-5 and of 4e-4 (map mode 8) keeps its value: drawn.
        for w in [100_000, 2500] {
            // The reference at device x 100, so the thin cell is on the page.
            let mut text = enc::text_out(&[0xF0DF], Some(&[10]), 0);
            enc::put32(&mut text, 36, (100 * w) as u32);
            let page = scaled(-10, (w, 1), (1, 1), text);
            assert_eq!(texts(&page).len(), 1, "{w}");
            written(page);
        }
        // A pen past 1e6 in the run's own space (stretch 0.001, 20 advances of 1e5): unsupported.
        let page = scaled(
            -10,
            (1000, 1),
            (1, 1),
            enc::text_out(&[0xF0DF; 20], Some(&[100_000; 20]), 0),
        );
        assert!(texts(&page).is_empty());
        assert_eq!(page.facts.unsupported.len(), 1);
        // A number failing: `area` null (spec 0001 §3d).
        assert_eq!(page.facts.unsupported[0].area, None);
        written(page);
        // The opaque cell of a huge height past the bound, its origin within: unsupported.
        let mut text = enc::text_out(&[0xF0DF], Some(&[10]), 0);
        enc::put32(&mut text, 40, 190_000);
        let page = scaled(-980_000, (1, 1), (1, 1), text);
        assert!(texts(&page).is_empty());
        assert_eq!(page.facts.unsupported.len(), 1);
        // A number failing: `area` null (spec 0001 §3d).
        assert_eq!(page.facts.unsupported[0].area, None);
        written(page);
        // A missing glyph's frame past the bound (stretch 10 000, size 1000): unsupported.
        let page = scaled(
            -1000,
            (1, 1),
            (10_000, 1),
            enc::text_out(&[0xF0DD], Some(&[1]), 0),
        );
        assert!(texts(&page).is_empty());
        assert_eq!(page.facts.unsupported.len(), 1);
        // A number failing: `area` null (spec 0001 §3d).
        assert_eq!(page.facts.unsupported[0].area, None);
        written(page);
    }

    /// `text` with ETO_OPAQUE and the logical box `rect`.
    fn opaque(mut text: Vec<u8>, rect: [i32; 4]) -> Vec<u8> {
        enc::put32(&mut text, 52, 0x2);
        for (i, v) in rect.into_iter().enumerate() {
            enc::put32(&mut text, 56 + 4 * i, v as u32);
        }
        text
    }

    #[test]
    fn a_text_whose_glyphs_draw_nothing_still_draws_its_opaque_box() {
        // re-check NEW-1: GDI fills the box whatever the glyphs. Size 1e-4 px (window 1e5 to 1),
        // and axes of determinant 0 (x scale 1e-3, y scale 2000: a stretch of 5e-7).
        let cases = [
            (-10, (100_000, 100_000), (1, 1), 100_000_000, 100_000_000),
            (-1, (1000, 1), (1, 2000), 100_000, 1),
        ];
        for (height, w, v, right, bottom) in cases {
            let mut text = opaque(
                enc::text_out(&[0xF0DF], Some(&[10]), 0),
                [0, 0, right, bottom],
            );
            // The reference at the box's corner.
            enc::put32(&mut text, 36, 0);
            enc::put32(&mut text, 40, 0);
            let page = scaled(height, w, v, text);
            assert_eq!(page.facts.empty, 0, "{height}");
            assert!(page.facts.unsupported.is_empty(), "{height}");
            let shapes: Vec<_> = page.drawings.iter().flat_map(|d| &d.shapes).collect();
            let [r, b] = [right / w.0 * v.0, bottom / w.1 * v.1].map(i64::from);
            assert_eq!(shapes.first().unwrap().path.bounds(), Some([0, 0, r, b]));
            written(page);
        }
    }

    /// Each glyph's device x as the writer places it (its run's origin, plus the pen in the run's
    /// own x under the axes), and each run's start and end.
    fn placed(page: &draw::Page) -> (Vec<f64>, Vec<(f64, f64)>) {
        let (mut glyphs, mut runs) = (Vec::new(), Vec::new());
        for t in texts(page) {
            let a = f64::from(t.axes.map_or(1.0, |a| a[0]));
            let x0 = f64::from(t.origin.x);
            let mut pen = 0.0;
            for g in &t.glyphs {
                glyphs.push(x0 + a * pen);
                pen += f64::from(g.advance);
            }
            runs.push((x0, x0 + a * pen));
        }
        (glyphs, runs)
    }

    /// GDI's places: the reference, then the sum of the Dx before each glyph times the x scale.
    fn gdi(x0: f64, dx: &[i32], x_scale: f64) -> Vec<f64> {
        let mut pen = 0.0;
        dx.iter()
            .map(|&d| {
                let at = x0 + pen;
                pen += f64::from(d) * x_scale;
                at
            })
            .collect()
    }

    fn near(got: &[f64], want: &[f64], what: &str) {
        assert_eq!(got.len(), want.len(), "{what}");
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-3, "{what}: {got:?} against {want:?}");
        }
    }

    /// Face "A" under map mode 8 at x scale `x` (1 or 1e-4, the other 1e-4 or 1: a stretch of 1e4
    /// or 1e-4), height `height`, `units` at the logical reference whose device point is
    /// (100, 100).
    fn stretched(x_scale_small: bool, height: i32, units: &[u16], dx: &[i32]) -> draw::Page {
        let (w, k) = if x_scale_small {
            ((10_000, 1), (1_000_000, 100))
        } else {
            ((1, 10_000), (100, 1_000_000))
        };
        let mut text = enc::text_out(units, Some(dx), 0);
        enc::put32(&mut text, 36, k.0);
        enc::put32(&mut text, 40, k.1);
        scaled(height, w, (1, 1), text)
    }

    // re-check NEW-2: no quantity of a run's own space is rounded to an absolute 1/1000, which its
    // stretch would magnify (spec 0001 §3d: only a value under 1e-6 is 0).

    #[test]
    fn glyph_advances_keep_their_place_under_any_stretch() {
        // Stretch 1e4: Dx 3 at x scale 1 is 3 px, 3e-4 in the run's own x.
        let page = stretched(false, -10_000, &[0xF0DF; 3], &[3, 3, 3]);
        let (glyphs, runs) = placed(&page);
        near(&glyphs, &gdi(100.0, &[3, 3, 3], 1.0), "stretch 1e4");
        near(&[runs[0].1], &[109.0], "stretch 1e4, end");
        written(page);
        // Stretch 1e-4: Dx 30 000 at x scale 1e-4 is 3 px, 30 000 in the run's own x.
        let dx = [30_000; 3];
        let page = stretched(true, -10, &[0xF0DF; 3], &dx);
        let (glyphs, runs) = placed(&page);
        near(&glyphs, &gdi(100.0, &dx, 1e-4), "stretch 1e-4");
        near(&[runs[0].1], &[109.0], "stretch 1e-4, end");
        written(page);
    }

    #[test]
    fn the_pen_keeps_its_place_along_a_run_and_from_run_to_run_under_any_stretch() {
        // 50 glyphs of Dx 7 at stretch 1e4: 7e-4 each in the run's own x, summed by the pen.
        let dx = [7; 50];
        let page = stretched(false, -10_000, &[0xF0DF; 50], &dx);
        near(&placed(&page).0, &gdi(100.0, &dx, 1.0), "stretch 1e4");
        written(page);
        // 50 glyphs of Dx 7 001 at stretch 1e-4: 0.7001 px each, 7 001 in the run's own x.
        let dx = [7_001; 50];
        let page = stretched(true, -10, &[0xF0DF; 50], &dx);
        near(&placed(&page).0, &gdi(100.0, &dx, 1e-4), "stretch 1e-4");
        written(page);
        // A missing glyph splits the text in three runs: each run ends where the next starts.
        for small in [false, true] {
            let (dx, h) = if small {
                ([30_000; 3], -10)
            } else {
                ([3; 3], -10_000)
            };
            let page = stretched(small, h, &[0xF0DF, 0xF0DD, 0xF0DF], &dx);
            let (glyphs, runs) = placed(&page);
            assert_eq!(runs.len(), 3, "{small}");
            near(&glyphs, &[100.0, 103.0, 106.0], "split");
            let ends: Vec<f64> = runs.iter().map(|r| r.1).collect();
            near(&ends, &[103.0, 106.0, 109.0], "split ends");
            written(page);
        }
    }

    #[test]
    fn the_size_keeps_its_value_under_any_stretch() {
        // Height 10 001 at y scale 1e-4, stretch 1e4: an em 1.0001 px tall, 10 001 px wide.
        // Height 3: 3e-4 px tall, 3 px wide (it was rounded to 0 and drew nothing).
        for (height, em) in [(-10_001, 1.0001), (-3, 3e-4)] {
            let page = stretched(false, height, &[0xF0DF], &[3]);
            let t = texts(&page);
            assert_eq!(t.len(), 1, "{height}");
            let size = f64::from(t[0].size);
            let wide = size * f64::from(t[0].axes.unwrap()[0]);
            assert!((size - em).abs() < em * 1e-6, "{height}: {size}");
            assert!((wide - em * 1e4).abs() < 1e-3, "{height}: {wide}");
            written(page);
        }
        // Stretch 1e-4: height 10 001 at y scale 1 is 10 001 px tall, 1.0001 px wide.
        let page = stretched(true, -10_001, &[0xF0DF], &[10]);
        let t = texts(&page);
        let size = f64::from(t[0].size);
        assert!((size - 10_001.0).abs() < 1e-3, "{size}");
        assert!((size * f64::from(t[0].axes.unwrap()[0]) - 1.0001).abs() < 1e-6);
        written(page);
    }

    #[test]
    fn a_glyph_index_text_clipped_to_its_box_is_written() {
        let mut rs = text_records(0);
        rs.truncate(3);
        // EMRTEXT's rectangle (56..72), which ETO_CLIPPED clips to: the encoder leaves it 0.
        let mut clipped = enc::text_out(&[2, 1], Some(&[40, 40]), 0x10 | 0x4);
        for (i, v) in enc::BOX.into_iter().enumerate() {
            enc::put32(&mut clipped, 56 + 4 * i, v as u32);
        }
        rs.push(clipped);
        let page = page_of(&rs, Turn::None);
        assert_eq!(texts(&page).len(), 1, "{:?}", page.facts);
        Writer::new(&info(), Budget::new())
            .unwrap()
            .add_vector_page(page, &[])
            .unwrap()
            .0
            .finish()
            .unwrap();
    }

    #[test]
    fn texts_in_an_embedded_face_pass_the_writer_and_the_a2u_validator_under_every_turn() {
        let turns = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];
        let mut writer = Writer::new(&info(), Budget::new()).unwrap();
        for turn in turns {
            for escapement in [0, 900, 450] {
                let page = page_of(&text_records(escapement), turn);
                let t = texts(&page);
                // Two records: the first one run, the second three (found, blank, found).
                assert_eq!(t.len(), 4, "{turn:?} {escapement}");
                assert_eq!(page.facts.text.missing_glyphs, 1);
                assert_eq!(t[0].color, Rgb { r: 0, g: 0, b: 255 });
                assert_eq!(t[0].axes.is_some(), escapement != 0);
                let keys: Vec<FontKey> = page.fonts.iter().map(|f| f.key).collect();
                assert_eq!(keys, [FontKey::Embedded(0), FontKey::Blank(0)]);
                writer = writer.add_vector_page(page, &[]).unwrap().0;
            }
        }
        // The two fonts, each one font file over the twelve pages.
        let pdf = writer.finish().unwrap();
        assert_eq!(pdf.windows(10).filter(|w| *w == b"/FontFile2").count(), 2);
    }

    #[test]
    fn a_font_and_its_glyphs_are_charged_once_a_document() {
        let mut writer = Writer::new(&info(), Budget::new()).unwrap();
        let mut grown = Vec::new();
        for _ in 0..2 {
            let before = writer.budget.objects();
            writer = writer
                .add_vector_page(page_of(&text_records(0), Turn::None), &[])
                .unwrap()
                .0;
            grown.push(writer.budget.objects() - before);
        }
        // The second page charges no font and no glyph again.
        assert!(grown[1] < grown[0], "{grown:?}");
        let mut writer = Writer::new(&info(), Budget::new()).unwrap();
        let before = writer.budget.objects();
        writer = writer
            .add_vector_page(page_of(&[], Turn::None), &[])
            .unwrap()
            .0;
        assert_eq!(writer.budget.objects() - before, grown[1]);
    }

    /// A level text of face "A" (glyphs 1 and 2) at (100, 200), 40 px an em.
    fn hand_text() -> (Text, Vec<PageFont>) {
        let page = page_of(&text_records(0), Turn::None);
        let font = page.fonts.into_iter().next().unwrap();
        let text = Text {
            font: 0,
            color: Rgb { r: 1, g: 2, b: 3 },
            size: 40.0,
            origin: Pt { x: 100.0, y: 200.0 },
            axes: None,
            glyphs: vec![
                Glyph {
                    id: 1,
                    text: 'A',
                    advance: 30.0,
                },
                Glyph {
                    id: 2,
                    text: 'B',
                    advance: 30.0,
                },
            ],
        };
        (text, vec![font])
    }

    const CM: [f32; 6] = [0.24, 0.0, 0.0, 0.24, 0.0, 0.0];

    #[test]
    fn a_text_draw_page_never_makes_is_a_bug() {
        let (good, fonts) = hand_text();
        assert!(place(&good, &fonts, &CM).is_ok());
        let broken: [fn(&mut Text); 9] = [
            |t| t.font = 1,
            |t| t.glyphs[0].id = 0,
            |t| t.glyphs[1].id = 8, // n is 8: ids 1 to 7
            |t| t.glyphs[0].text = '\u{FEFF}',
            |t| t.glyphs.clear(),
            |t| t.size = f32::NAN,
            |t| t.size = 0.0, // every advance in ems infinite
            |t| t.origin.x = 2e6,
            |t| t.glyphs[0].advance = 1e9,
        ];
        for (i, f) in broken.iter().enumerate() {
            let mut t = good.clone();
            f(&mut t);
            assert!(
                matches!(place(&t, &fonts, &CM), Err(WriteError::Bug(_))),
                "case {i}"
            );
        }
        let mut long = good.clone();
        long.glyphs = vec![good.glyphs[0]; MAX_RUN_GLYPHS + 1];
        assert!(place(&long, &fonts, &CM).is_err());
    }

    #[test]
    fn the_axes_are_checked_with_the_cm_and_a_flat_one_is_a_bug() {
        let (mut t, fonts) = hand_text();
        t.axes = Some([0.0, -1.0, 1.0, 0.0]);
        assert!(place(&t, &fonts, &CM).is_ok());
        // Each alone in range, their product not (spec 0001 §3d).
        t.axes = Some([1e6, 0.0, 0.0, 1.0]);
        let big = [10.0, 0.0, 0.0, 10.0, 0.0, 0.0];
        assert!(matches!(place(&t, &fonts, &big), Err(WriteError::Bug(_))));
        assert!(place(&t, &fonts, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).is_ok());
        // A determinant of 0, also once an entry under 1e-6 is 0.
        for axes in [
            [1.0, 1.0, 1.0, 1.0],
            [1e-7, 0.0, 0.0, 1.0],
            [1.0, f32::NAN, 0.0, 1.0],
        ] {
            t.axes = Some(axes);
            assert!(place(&t, &fonts, &CM).is_err(), "{axes:?}");
        }
    }
}

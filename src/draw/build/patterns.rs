//! Fills with a pattern brush into the list (spec 0001 §3a, CREATEMONOBRUSH; MDI-FORMAT §3.3): the
//! cell the brush holds, in the colours in force when it is used, from the brush origin.

use super::{Builder, Notes};
use crate::draw::list::Pt;
use crate::draw::picture::{Cell, Tile};

impl Builder {
    /// A pattern brush's fill as drawn now: the cell in the text colour (bit 0) and the background
    /// colour (bit 1) in force *(Claude's call: at use, as GDI's monochrome brush; MDI-FORMAT §3.3
    /// keys the two colours, not when they are taken)*, its corner at the brush origin taken modulo
    /// the cell, which tiles the same and keeps the number small. An origin other than 0, 0 is
    /// `pattern` (spec 0001 §3a, unkeyed).
    pub(super) fn tile(&self, cell: Cell, notes: &mut Notes) -> Tile {
        let (text, back) = (self.state.text_color, self.state.bk_color);
        notes.color |= text.unkeyed | back.unkeyed;
        let (x, y) = self.state.brush_origin;
        let cell = cell.source(text.rgb, back.rgb);
        let along = |v: i32, side: u32| i64::from(v).rem_euclid(i64::from(side));
        let (x, y) = (along(x, cell.width), along(y, cell.height));
        // An origin that tiles as 0, 0 is the keyed case.
        notes.pattern |= (x, y) != (0, 0);
        // A side is 1 ..= 1024 (`read_cell`), so the remainder is exact in f32.
        Tile {
            origin: Pt {
                x: x as f32,
                y: y as f32,
            },
            cell,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // a test
mod tests {
    use super::super::tests::check_counts;
    use super::super::{Sheet, draw_page};
    use crate::draw::list::{Later, Page, Paint, Rgb, Rule, Unkeyed};
    use crate::draw::picture::Tile;
    use crate::emf::{Reader, Turn};
    use crate::enc::emf as enc;

    const RECTANGLE: u32 = 43;
    const POLYGON16: u32 = 86;
    const BITBLT: u32 = 76;
    const STRETCHDIBITS: u32 = 81;
    const SETBRUSHORGEX: u32 = 13;
    const SETTEXTCOLOR: u32 = 24;
    const SETBKCOLOR: u32 = 25;
    const SELECTOBJECT: u32 = 37;
    const STOCK: u32 = 0x8000_0000;
    const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
    const WHITE: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
    const BLUE: Rgb = Rgb { r: 0, g: 0, b: 255 };
    const TRIANGLE: &[(i16, i16)] = &[(0, 0), (10, 0), (10, 10)];

    /// The page of `rs`, every record in one count, and the EMF its cells' spans are in.
    fn page_and_emf(rs: &[Vec<u8>]) -> (Page, Vec<u8>) {
        let e = enc::emf_of(rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let sheet = Sheet {
            pixels: [2480, 3508],
            width_pt: 595.2,
            height_pt: 841.92,
        };
        let page = draw_page(&mut records, Turn::None, sheet).unwrap();
        check_counts(&page);
        (page, e)
    }

    /// A 1 bpp cell of `w` x `h` (`h` under 0: top-down), all 0 but the first pixel of the first
    /// stored row, which is 1 (when there is one).
    fn cell(w: i32, h: i32) -> enc::Bmp {
        let mut b = enc::bmp(w, h, 1);
        b.bits.fill(0);
        if let Some(first) = b.bits.first_mut() {
            *first = 0x80;
        }
        b
    }

    /// Brush 1 made of `b` and selected.
    fn brush(b: &enc::Bmp) -> [Vec<u8>; 2] {
        [enc::mono_brush(1, b), enc::word(SELECTOBJECT, 1)]
    }

    /// The tile of the first shape of drawing `i`, and its rule.
    fn tile(page: &Page, i: usize) -> (&Tile, Rule) {
        match &page.drawings[i].shapes[0].paint {
            Paint::Pattern(t, rule) => (t, *rule),
            other => panic!("a pattern: {other:?}"),
        }
    }

    /// The cell's output rows, RGB.
    fn rows(t: &Tile, emf: &[u8]) -> Vec<Vec<u8>> {
        (0..t.cell.crop.h)
            .map(|i| {
                let mut out = Vec::new();
                t.cell.rgb_row(emf, i, &mut out).unwrap();
                out
            })
            .collect()
    }

    fn rgb(c: Rgb) -> [u8; 3] {
        [c.r, c.g, c.b]
    }

    #[test]
    fn a_cell_bottom_up_or_top_down_at_widths_1_7_8_9_and_odd_sizes() {
        for w in [1, 7, 8, 9, 3, 1024] {
            for h in [8, -8, 5, -5, 1] {
                let mut rs = brush(&cell(w, h)).to_vec();
                rs.push(enc::poly16(POLYGON16, TRIANGLE));
                let (page, emf) = page_and_emf(&rs);
                let (t, _) = tile(&page, 0);
                assert_eq!((t.cell.width, t.cell.height), (w as u32, h.unsigned_abs()));
                let rows = rows(t, &emf);
                // The first stored row is the top one when top-down, else the bottom one.
                let marked = if h < 0 { 0 } else { rows.len() - 1 };
                for (i, row) in rows.iter().enumerate() {
                    assert_eq!(row.len(), 3 * w as usize);
                    for (j, px) in row.chunks(3).enumerate() {
                        // Bit 1 the background (white), 0 the text colour (black).
                        let want = if (i, j) == (marked, 0) { WHITE } else { BLACK };
                        assert_eq!(px, rgb(want), "{w} x {h}: ({i}, {j})");
                    }
                }
            }
        }
    }

    #[test]
    fn bit_0_is_the_text_colour_and_1_the_background_at_use() {
        let mut rs = vec![
            enc::word(SETTEXTCOLOR, 0x0000_00FF),
            enc::word(SETBKCOLOR, 0x00FF_0000),
        ];
        rs.extend(brush(&cell(8, 8)));
        // The colours are read when the brush is used, not when it was made.
        rs.push(enc::word(SETTEXTCOLOR, 0x00FF_0000));
        rs.push(enc::word(SETBKCOLOR, 0x0000_00FF));
        rs.push(enc::poly16(POLYGON16, TRIANGLE));
        let (page, emf) = page_and_emf(&rs);
        let rows = rows(tile(&page, 0).0, &emf);
        assert_eq!(rows[7][..6], [rgb(RED), rgb(BLUE)].concat());
        assert_eq!(rows[0][..3], rgb(BLUE));
    }

    #[test]
    fn the_cell_starts_at_the_top_left_corner_or_the_brush_origin_reported_pattern() {
        let mut rs = brush(&cell(8, 8)).to_vec();
        rs.push(enc::boxed(RECTANGLE, [0, 0, 20, 20]));
        rs.push(enc::pair(SETBRUSHORGEX, 3, -2));
        rs.push(enc::boxed(RECTANGLE, [0, 0, 20, 20]));
        rs.push(enc::pair(SETBRUSHORGEX, i32::MIN, i32::MAX));
        rs.push(enc::boxed(RECTANGLE, [0, 0, 20, 20]));
        let (page, _) = page_and_emf(&rs);
        assert_eq!(page.facts.drawn, 3);
        let at = |i| {
            let o = tile(&page, i).0.origin;
            (o.x, o.y)
        };
        assert_eq!(at(0), (0.0, 0.0));
        // Modulo the cell: the same tiling.
        assert_eq!(at(1), (3.0, 6.0));
        assert_eq!(at(2), (0.0, 7.0));
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Pattern), 2);
    }

    #[test]
    fn the_fill_is_the_pattern_the_pen_strokes_and_no_outline_is_added() {
        let mut rs = brush(&cell(8, 8)).to_vec();
        rs.push(enc::word(19, 2));
        rs.push(enc::boxed(RECTANGLE, [0, 0, 20, 20]));
        rs.push(enc::word(SELECTOBJECT, STOCK | 8));
        rs.push(enc::poly16(POLYGON16, TRIANGLE));
        rs.push(enc::blt_fixed(BITBLT, enc::PAT));
        let (page, _) = page_and_emf(&rs);
        assert!(page.facts.not_drawn_yet.is_empty(), "{:?}", page.facts);
        assert_eq!(page.drawings.len(), 3);
        // RECTANGLE: the pattern under the fill mode in force, then the stock pen's line.
        assert_eq!(tile(&page, 0).1, Rule::NonZero);
        assert!(matches!(page.drawings[0].shapes[1].paint, Paint::Stroke(_)));
        // POLYGON16 with the null pen: the pattern alone (spec 0001 §3a); PATCOPY its box.
        for i in [1, 2] {
            assert_eq!(page.drawings[i].shapes.len(), 1);
            tile(&page, i);
        }
    }

    #[test]
    fn psdpxax_a_pattern_pen_and_an_inside_frame_pen_stay_later() {
        const PSDPXAX: u32 = 0x00B8_074A;
        let mut rs = brush(&cell(8, 8)).to_vec();
        rs.push(enc::with32(
            enc::stretch_dibits(PSDPXAX, Some(&enc::bmp(4, 4, 1))),
            68,
            PSDPXAX,
        ));
        rs.push(enc::create_pen(2, 6, 3, 0));
        rs.push(enc::word(SELECTOBJECT, 2));
        rs.push(enc::boxed(RECTANGLE, [0, 0, 20, 20]));
        let (page, _) = page_and_emf(&rs);
        assert_eq!(
            page.facts.not_drawn_yet,
            vec![
                (STRETCHDIBITS, Later::Pattern, 1),
                (RECTANGLE, Later::Pattern, 1)
            ]
        );
    }

    #[test]
    fn a_hostile_cell_never_panics_and_its_fills_are_unsupported_or_the_old_brush() {
        let short = {
            let mut b = cell(8, 8);
            b.bits.truncate(8);
            b
        };
        let packed = {
            // Compression 3 on a 1 bpp cell.
            let mut b = cell(8, 8);
            b.info[16] = 3;
            b
        };
        for b in [
            cell(0, 8),
            cell(8, 0),
            cell(1025, 1),
            cell(1, -1025),
            short,
            packed,
            enc::bmp(8, 8, 4),
        ] {
            let mut rs = brush(&b).to_vec();
            rs.push(enc::poly16(POLYGON16, TRIANGLE));
            let (page, _) = page_and_emf(&rs);
            // The walk refuses the record (the stock brush stays), or the brush is unsupported
            // and so is the fill, with its box.
            let refused = page.facts.unsupported_count(93) == 1 && page.facts.drawn == 1;
            let unsupported = page.facts.unsupported_count(POLYGON16) == 1
                && page.facts.unsupported[0].area.is_some();
            assert!(refused || unsupported, "{:?}", page.facts);
            assert!(page.facts.not_drawn_yet.is_empty());
        }
    }

    #[test]
    fn a_saved_brush_origin_comes_back_with_restoredc() {
        let mut rs = brush(&cell(8, 8)).to_vec();
        rs.push(enc::bare(33));
        rs.push(enc::pair(SETBRUSHORGEX, 1, 1));
        rs.push(enc::word(34, (-1i32) as u32));
        rs.push(enc::poly16(POLYGON16, TRIANGLE));
        let (page, _) = page_and_emf(&rs);
        let o = tile(&page, 0).0.origin;
        assert_eq!((o.x, o.y), (0.0, 0.0));
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Pattern), 0);
    }

    #[test]
    fn an_origin_that_tiles_as_0_0_is_not_reported() {
        let rs = [
            enc::mono_brush(1, &enc::bmp(8, 8, 1)),
            enc::word(SELECTOBJECT, 1),
            enc::pair(SETBRUSHORGEX, 8, -16),
            enc::boxed(RECTANGLE, [0, 0, 20, 20]),
        ];
        let e = enc::emf_of(&rs);
        let mut reader = Reader::new();
        let mut records = reader.records(&e).unwrap();
        let sheet = Sheet {
            pixels: [2480, 3508],
            width_pt: 595.2,
            height_pt: 841.92,
        };
        let page = draw_page(&mut records, Turn::None, sheet).unwrap();
        assert_eq!(page.facts.drawn, 1, "{:?}", page.facts);
        assert_eq!(page.facts.unkeyed_count(Unkeyed::Pattern), 0);
    }
}

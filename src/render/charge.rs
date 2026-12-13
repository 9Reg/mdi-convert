//! The work of one vector page's render, in units (spec 0001 §8, the `render` of a vector page row):
//! 1 a pixel of each box cut to the page, [`SLOW_PIXEL_WEIGHT`] a pixel of a box drawn through a mask,
//! as a pattern brush or as a picture, 16 a point walked, and the rest by the rule. Every unit is
//! charged before its work; past 512 × the output's pixels (at least the same page's at
//! [`FLOOR_DPI`]) or 20 Gpx the page is `too-large`, and no PNG is written (mdi-65 D2).

/// Units a point walked costs.
pub const POINT: u64 = 16;
/// Units a pixel of a box costs when it is drawn through a clip mask, as a pattern brush or as a
/// picture (spec 0001 §8; 9Reg's ruling of 2026-12-11), against 1 for an opaque fill's: so that the
/// charge bounds the time. Measured in mdi-65 S7 (release, a 6-CPU container, `tests/render_memory.rs`):
/// tiny-skia without its `simd` feature fills an opaque box at about 0.2 ns a pixel, but takes its
/// float pipeline for a mask or a pattern shader, 19 to 30 ns a pixel; at weight 1 a page at the
/// 20 Gpx cap took 381.8 s.
pub const SLOW_PIXEL_WEIGHT: u64 = 64;
/// Units a pixel of a box costs when it is drawn as a pattern brush or as a picture, masked or not
/// (spec 0001 §8, mdi-68 re-check B N4, F4), in place of [`SLOW_PIXEL_WEIGHT`]: tiny-skia's pattern
/// pipeline under a mask, on slivers whose every pixel is partly covered, and a large picture
/// turned a quarter ran 0.55 to 0.61 ns a unit at 64 (release, F4,
/// `probes/render-recheck/probe_sources.rs`: half-pixel slivers of a 3 x 2 cell through a mask on
/// 9214 x 13018 0.612, a 4096 x 4096 picture turned a quarter through a mask 0.594, Multiply 0.605).
/// 80 is 64 × 1.25.
pub const SHADED_PIXEL_WEIGHT: u64 = 80;

/// Units each pattern brush's fill and each picture drawn costs for each of tiny-skia's tiles, on
/// top of [`FILL`] (spec 0001 §8, F4): its shader made and its pipeline's further stages compiled
/// at each tile. Measured (F4): a 3 x 2 cell's diamond through a mask on a 9 x 11 output (1 dpi of
/// a letter page) 14.7 us a fill against 10 us for a whole-output square, 0.597 ns a unit before
/// it, 0.521 with 4,096. 6,000 is 3 us.
pub const SHADER: u64 = 6_000;

/// Units the page may spend for each of its output pixels.
pub const PER_PIXEL: u64 = 512;
/// The most units of one page, whatever its size: 20 Gpx.
pub const MOST: u64 = 20_000_000_000;
/// The dpi whose total is the least a page's total is (spec 0001 §8; 9Reg's ruling of 2026-12-11):
/// a page drawn below it keeps the work it has at 300 dpi. The total shrinks with dpi², the units
/// of an edge-row ([`EDGE_ROW`]) and of a point ([`POINT`]) do not, so below 150 dpi real vector
/// pages were refused (mdi-68 F2: 2 of 1,353 at 72 dpi, 614 at 36, all at 1). The time this allows
/// is what the same page may take at 300 dpi; the memory caps do not move.
pub const FLOOR_DPI: u32 = 300;

/// Units an edge of a filled path costs for each output row it spans, at the least (spec 0001 §8,
/// mdi-65 review B1). tiny-skia's anti-aliased scan converter (`scan/path_aa.rs`, `scan/path.rs`)
/// steps every live edge on each of a row's 4 sub-scanlines and adds each span to the row's
/// coverage runs (`alpha_runs.rs`, `AlphaRuns::add`), walking the runs from the last span's end,
/// or from the row's start when the spans before it each lay within one pixel. Measured (release,
/// a zig-zag of N edges over 9214 x 13018): 172 ns an edge-row at N = 256, 197 at 1,024, 453 at
/// 4,096, 2,023 at 16,384, 4,214 at 65,536: a fixed part, then the runs walked, which grow with
/// the spans before (at most about N / 2) and never pass the row's pixels.
pub const EDGE_ROW: u64 = 400;

/// tiny-skia's tile side past which a path is filled tile by tile (`painter.rs`, `DrawTiler`),
/// each tile walking all of the path's edges that reach its rows.
pub const TILE: u64 = 8191;

/// Units each fill drawn costs for each of tiny-skia's tiles, before its scan (spec 0001 §8, mdi-68
/// re-check B N1, F3). `Pixmap::fill_path` and `Mask::fill_path` (`painter.rs:242-284`, `mask.rs:283`)
/// build a `RasterPipelineBlitter` (its pipelines compiled) and the path's edges once for each tile of
/// the output ([`tiles`]), whether the path reaches the tile or not: measured (release, F3,
/// `probes/render-recheck/probe_fixed.rs`) 2.3 to 2.8 us a tile for a triangle under one pixel,
/// in or out of the output, masked or not, a mask's fill 2.6 us. 6,000 is 3 us at 0.5 ns a unit.
pub const FILL: u64 = 6_000;

/// Units each path made or read costs, apart from its points (spec 0001 §8, F3): a shape's path
/// from the list, a clip piece's, a cut's result, a stroke's outline, a dashed stroke's lot. Each is a
/// `tiny_skia::Path` built (two vectors allocated) and its box mapped: measured (release, F3,
/// `probes/render-recheck/probe_items.rs`) 180 to 200 ns for a triangle off the output, never
/// filled, against its 48 units of points; a 2-point stroke's outline 123 ns more. 512 is 256 ns.
pub const PATH: u64 = 512;

/// Units each point a cut walks costs (spec 0001 §8, F3): the path walked again for the count, then
/// cut against the box's four sides (`cut::cut`), a curve as its lines: measured 11.2 and 22.6 ns a
/// point (release, F3, `probes/render-recheck/probe_fixed.rs`), past [`POINT`]'s 8 ns. A cut's points
/// are not under the list's point cap (a curve is up to 1,024 lines), so its weight must hold the
/// time, with the shape's own read and walk (5.2 and 11.2 ns, charged [`POINT`]): 50 ns a point
/// against 16 + 96 units, 56 ns.
pub const CUT_POINT: u64 = 96;

/// Units each point of a clip piece costs at each build of the mask (spec 0001 §8, F3): the piece
/// is read again into a tiny-skia path and walked, measured 5.2 and 11.2 ns a point, at every build,
/// and builds repeat (a drawing under each of two sets in turn), so the list's point cap does not
/// bound them. 48 is 24 ns.
pub const PIECE_POINT: u64 = 48;

/// Units each build of a clip mask costs, apart from its pieces (spec 0001 §8, F3): its list of
/// pieces and the held set allocated, the last live box cleared: measured 230 to 270 ns a build of
/// one piece off the output, with the piece's 560 units. 512 is 256 ns.
pub const BUILD: u64 = 512;

/// Units each glyph drawn costs, apart from its points (spec 0001 §8, F3): skrifa finds and reads its
/// outline again, through a pen into a new path: measured 570 ns for a '.' off the output, never
/// filled. 1,536 is 768 ns.
pub const GLYPH: u64 = 1_536;

/// Units each point of a glyph's outline costs when the glyph is drawn: its walk through skrifa and
/// the pen measured 10 to 11 ns a point (a 'g' and an '@' at 12 px off the output, F3), past the 8 ns
/// of [`POINT`]'s 16. 32 is 16 ns.
pub const GLYPH_POINT: u64 = 32;

/// Units each pixel of a DIB's crop costs each time it is decoded into a pixmap, a pattern brush's
/// cell at each fill or a picture's source at each draw (spec 0001 §8, mdi-68 re-check B N3, F4):
/// `dib_pixmap` reserves and clears the pixmap, reads each row out of its stored depth and puts it
/// premultiplied, measured (release, F4, `probes/render-recheck/probe_sources.rs`) 2.3 to 8.8 ns a
/// pixel (32 bpp alpha the least, a 1 bpp stencil the most; 24 bpp 4.5, 8 bpp 7.2, 4 bpp 8.4). Each
/// use decodes again, not held (one picture's pixmap at a time, §8's memory), so each is charged
/// (the charge rule: a cache may save time, never a charge). 20 is 10 ns.
pub const SOURCE_PIXEL: u64 = 20;

/// Units each pixel of record 123's strip costs each time it is decoded (spec 0001 §8, F4): the
/// whole width of every row down to the crop's last, through the 34720 decoder, measured (release,
/// F4, `probes/render-recheck/probe_sources.rs`, 2048 x 2048 of noise) 18.0 ns a pixel at a quarter
/// of the coefficients set up to 40, 20.0 at all of them, 22.6 at all of them up to 4,000. 48 is
/// 24 ns.
pub const STRIP_PIXEL: u64 = 48;

/// tiny-skia's tiles of a `width` x `height` output: `DrawTiler` (`painter.rs:612-678`) cuts an
/// output past [`TILE`] on a side into tiles of at most [`TILE`] x [`TILE`], columns x rows; 1 otherwise.
#[must_use]
pub fn tiles(width: u32, height: u32) -> u64 {
    u64::from(width)
        .div_ceil(TILE)
        .max(1)
        .saturating_mul(u64::from(height).div_ceil(TILE).max(1))
}

/// Units each pair of line pieces that may cross costs (spec 0001 §8, mdi-68 re-check B, N2).
/// tiny-skia keeps its live edges in a list sorted by x and, after stepping an edge left of the one
/// before it, walks it back one edge for each edge it passed (`scan/path.rs`,
/// `backward_insert_edge_based_on_x`): one step a crossing, which no box width bounds. Two lines
/// change order at most once (each is linear in 16.16 fixed point, and a tie does not swap).
/// Measured 10 to 13 ns a step (review B, 4,096 to 65,536 crossing edges); 32 is 16 ns at the
/// 0.5 ns a unit the total rests on.
pub const CROSS: u64 = 32;

/// Units each sub-scanline of a path's box costs for the count of its live legs (a difference
/// array, cleared and summed once a fill, not a tile), charged before the array is made.
pub const STEP: u64 = 2;

/// tiny-skia's sub-scanlines a pixel row (`scan/path_aa.rs`, `SUPERSAMPLE_SHIFT` 2).
pub const STEPS_A_ROW: usize = 4;

/// Sub-scanlines a line's end may move from its place here in tiny-skia's 26.6 fixed point
/// (1/64 truncated, and an `f32` ulp), with room.
pub const STEP_SLACK: f64 = 1.0 / 16.0;

/// Units each line or curve costs when the pairs whose boxes overlap are counted (a sweep over the
/// rows with two Fenwick trees over the columns), charged before the count.
pub const REFINE: u64 = 256;

/// The most line pieces tiny-skia cuts one curve into: 3 y-monotone edges of at most 2^6 lines
/// (`edge.rs`, `MAX_COEFF_SHIFT`).
pub const CURVE_PIECES: u64 = 192;

/// The most lines and curves of one path whose overlapping boxes are counted *(Claude's call)*:
/// 10 bytes each and 4 more for their order, 56 MiB, under tiny-skia's own edges for so many
/// (about 80 bytes each). A path of more is charged its pairs that share rows.
pub const MOST_COUNTED: usize = 1 << 22;

/// A filled path's edges as the scan converter meets them, in output pixels (see
/// [`crate::render::cut::edges`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Edges {
    /// Lines, a curve's as cut, a figure's closing line counted.
    pub lines: u64,
    /// The rows each line spans within the output, plus one a line.
    pub rows: u64,
    /// The columns each line spans within the output.
    pub across: u64,
}

/// One path's scan, by part (spec 0001 §8, the scan of a fill), each in units for one tile column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scan {
    /// The edge-rows: each row's live legs and the lines that begin in it, at
    /// `max(EDGE_ROW, min(live legs / 2, 2 × box width))` each.
    pub rows: u64,
    /// The lines and curves, and the sum of their weights (the line pieces they can be).
    pub items: u64,
    /// The weight of the pairs of them that share a row (a pair's weight, the product of its two).
    pub pairs_rows: u64,
    /// The weight of the pairs whose boxes overlap, when counted.
    pub pairs_box: Option<u64>,
    /// The swaps tiny-skia can make: each sub-scanline's live legs `L`, `L (L - 1) / 2`, summed.
    pub pairs_steps: u64,
    /// The sub-scanlines counted (the box's rows × 4), charged [`STEP`] each, once.
    pub steps: u64,
    /// The output's tile columns.
    pub tiles: u64,
}

impl Scan {
    /// The pairs charged: the swaps the sub-scanlines bound, or the pairs whose boxes overlap when
    /// counted, else those that share a row, whichever is fewer.
    #[must_use]
    pub fn pairs(&self) -> u64 {
        self.pairs_box
            .unwrap_or(self.pairs_rows)
            .min(self.pairs_steps)
    }

    /// The whole scan's units: the sub-scanlines counted, once; rows, counting and crossings,
    /// times the tile columns.
    #[must_use]
    pub fn units(&self) -> u64 {
        let refine = if self.pairs_box.is_some() {
            self.items.saturating_mul(REFINE)
        } else {
            0
        };
        self.rows
            .saturating_add(refine)
            .saturating_add(self.pairs().saturating_mul(CROSS))
            .saturating_mul(self.tiles)
            .saturating_add(self.steps.saturating_mul(STEP))
    }
}

/// One line or curve: its rows (from the box's top), its columns padded by one (from one left of
/// the box's), its weight.
#[derive(Debug, Clone, Copy)]
struct Item {
    top: u16,
    bottom: u16,
    left: u16,
    right: u16,
    weight: u16,
}

/// Scratch for [`charge_scan`], kept across a page's fills.
#[derive(Debug, Default)]
pub struct ScanBuf {
    live: Vec<i64>,
    step_live: Vec<i64>,
    starts: Vec<u64>,
    began: Vec<u64>,
    weight: Vec<i64>,
    items: Vec<Item>,
    ends: Vec<u32>,
    heads: Vec<u32>,
    lefts: Vec<u64>,
    rights: Vec<u64>,
}

/// The rows and columns of a path's box cut to the output, and the output's size.
#[derive(Debug, Clone, Copy)]
struct Frame {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
    width: f64,
}

impl Frame {
    /// The row of `y`, from the box's top, within it.
    fn row(&self, y: f64) -> usize {
        // Within 0 ..= 20,000 after the clamp: exact.
        (y.floor().clamp(self.top, self.bottom) - self.top) as usize
    }

    /// The column of `x` moved by `pad`, from one left of the box's, within one past its sides.
    fn col(&self, x: f64, pad: f64) -> usize {
        ((x.floor() + pad).clamp(self.left - 1.0, self.right + 1.0) - (self.left - 1.0)) as usize
    }

    /// The sub-scanlines a line or curve `pts` can be live on, from the box's first (4 a row), or
    /// none. tiny-skia's line is live on sub-scanline `s` when `Y0 < s + 1/2 <= Y1`, its ends'
    /// y in sub-scanlines (`edge.rs`, `LineEdge::new`: `round(Y0) ..= round(Y1) - 1`), each
    /// truncated to 26.6 fixed point from an `f32` it transformed itself: within [`STEP_SLACK`]
    /// and 2^-18 of the largest coordinate of the ones here, which are taken on both sides. A
    /// curve's y-monotone parts all lie in its control points' y-range, so it is taken over the
    /// whole of it. Every sub-scanline when a coordinate is not a number.
    fn steps(&self, pts: &[[f64; 2]]) -> Option<(usize, usize)> {
        let n = (self.bottom - self.top + 1.0) * STEPS_A_ROW as f64;
        if !pts.iter().flatten().all(|v| v.is_finite()) {
            return Some((0, n as usize - 1));
        }
        let (mut y0, mut y1, mut most) = (f64::MAX, f64::MIN, 0f64);
        for p in pts {
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
            most = most.max(p[0].abs()).max(p[1].abs());
        }
        let scale = STEPS_A_ROW as f64;
        let slack = STEP_SLACK + most * scale / f64::from(1u32 << 18);
        let (a, b) = (
            (y0 - self.top) * scale - slack,
            (y1 - self.top) * scale + slack,
        );
        // The first `s` with `a < s + 1/2`, the last with `s + 1/2 <= b`.
        let (s0, s1) = ((a - 0.5).floor() + 1.0, (b - 0.5).floor());
        let (s0, s1) = (s0.max(0.0), s1.min(n - 1.0));
        if s1 < s0 {
            return None;
        }
        // Within 0 ..= 80,008 after the clamp: exact.
        Some((s0 as usize, s1 as usize))
    }

    /// `pts`' rows (top, bottom), columns padded (left, right), and whether they leave the output
    /// or a tile in x (tiny-skia then cuts the line into up to 3); the whole box when one is not a
    /// number.
    fn span(&self, pts: &[[f64; 2]]) -> (usize, usize, usize, usize, bool) {
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in pts {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
        if !pts.iter().flatten().all(|v| v.is_finite()) {
            let (b, r) = (self.row(self.bottom), self.col(self.right, 1.0));
            return (0, b, 0, r, true);
        }
        let tile = TILE as f64;
        let cut = x0 < 0.0 || x1 > self.width || (x0 / tile).floor() != (x1 / tile).floor();
        // The last row a piece reaches: one ending on a row's top edge does not reach that row.
        let last = if y1 > y0 { y1.ceil() - 1.0 } else { y1 };
        (
            self.row(y0),
            self.row(last.max(y0)),
            self.col(x0, -1.0),
            self.col(x1, 1.0),
            cut,
        )
    }
}

/// The weight of a piece of `lines` lines, a curve when `curve`, cut in x when `cut`: the line
/// pieces tiny-skia can make of it.
fn weight(lines: u64, curve: bool, cut: bool) -> u64 {
    let w = if curve {
        lines.saturating_mul(4).clamp(1, CURVE_PIECES)
    } else {
        1
    };
    if cut { w * 3 } else { w }
}

/// Fenwick tree: adds `v` at `i`.
fn tree_add(t: &mut [u64], i: usize, v: u64, sub: bool) {
    let mut i = i + 1;
    while let Some(slot) = t.get_mut(i - 1) {
        *slot = if sub {
            slot.wrapping_sub(v)
        } else {
            slot.wrapping_add(v)
        };
        i += i.isolate_lowest_one();
    }
}

/// Fenwick tree: the sum at `0 ..= i`.
fn tree_sum(t: &[u64], i: usize) -> u64 {
    let (mut i, mut s) = (i + 1, 0u64);
    while i > 0 {
        s = s.wrapping_add(t.get(i - 1).copied().unwrap_or(0));
        i -= i.isolate_lowest_one();
    }
    s
}

/// The scan of a path filled, charged to `meter` before it is drawn (spec 0001 §8, mdi-65 review
/// B1, mdi-68 re-check B N2 and N5). `pieces` hands each of its lines and curves to the function it
/// is given (as [`crate::render::cut::pieces`], output pixels); `area` is its box in output pixels;
/// the output is `width` × `height`.
///
/// Charged in turn: [`STEP`] a sub-scanline of the box's rows, once; then, each times the output's
/// tile columns, the edge-rows (each row's live legs and the lines beginning in it, at
/// `max(EDGE_ROW, min(live / 2, 2 × box width))`); then, when the fewer of the pairs that share a
/// row and the sub-scanlines' swaps would cost more than twice the count, [`REFINE`] a line or curve
/// and the count of the pairs whose boxes overlap; then [`CROSS`] for each pair charged: the fewest
/// of those counts and the swaps tiny-skia can make on its sub-scanlines. On one sub-scanline its
/// insertion sort walks an edge back once for each edge it passed, at most the inversions among
/// the `L` edges live there, `L (L - 1) / 2`; a curve is one live edge for each of its y-monotone
/// parts that reach that y, no more than its control polygon's legs there (variation diminishing),
/// and a line cut in x is one live piece at any y. Small text at a low dpi has few legs live on
/// each of few sub-scanlines; the crossing paths of re-check B N2 have thousands. A glyph's
/// outline pays them too: an embedded face (tag 37680) is the file's, and §3d proves its tables,
/// not its outlines' geometry.
///
/// # Errors
///
/// [`Over`] when a part passes the meter's total; nothing after it is counted.
pub fn charge_scan(
    meter: &mut Meter,
    buf: &mut ScanBuf,
    pieces: impl Fn(&mut dyn FnMut(&[[f64; 2]], u64)),
    area: [f64; 4],
    width: u32,
    height: u32,
) -> Result<Scan, Over> {
    let (w, h) = (f64::from(width), f64::from(height));
    let bound = |v: f64, lo: f64, hi: f64| if v.is_nan() { lo } else { v.clamp(lo, hi) };
    let frame = Frame {
        top: bound(area[1].floor(), 0.0, h - 1.0),
        bottom: bound(area[3].floor(), 0.0, h - 1.0),
        left: bound(area[0].floor(), 0.0, w - 1.0),
        right: bound(area[2].floor(), 0.0, w - 1.0),
        width: w,
    };
    let frame = Frame {
        bottom: frame.bottom.max(frame.top),
        right: frame.right.max(frame.left),
        ..frame
    };
    let n_rows = frame.row(frame.bottom) + 1;
    let box_width = (frame.right - frame.left + 1.0) as u64;
    let tiles = u64::from(width).div_ceil(TILE).max(1);
    let n_steps = n_rows * STEPS_A_ROW;
    let mut scan = Scan {
        tiles,
        steps: n_steps as u64,
        ..Scan::default()
    };
    // The sub-scanlines' array: at most 4 × 20,000 entries, charged before it is made.
    meter.charge(scan.steps.saturating_mul(STEP))?;
    buf.step_live.clear();
    buf.step_live.resize(n_steps + 1, 0);

    // Rows: legs live, lines beginning, weights beginning and live, a row past the bottom for
    // each diff's end and one more for a pair's pad.
    for v in [&mut buf.live, &mut buf.weight] {
        v.clear();
        v.resize(n_rows + 2, 0);
    }
    for v in [&mut buf.starts, &mut buf.began] {
        v.clear();
        v.resize(n_rows + 2, 0);
    }
    pieces(&mut |pts, lines| {
        for leg in pts.windows(2) {
            let (top, bottom, ..) = frame.span(leg);
            if let Some(v) = buf.live.get_mut(top) {
                *v += 1;
            }
            if let Some(v) = buf.live.get_mut(bottom + 1) {
                *v -= 1;
            }
        }
        // A line is one live edge; a curve at most one a y-monotone part, no more than its legs.
        if let Some((s0, s1)) = frame.steps(pts) {
            let legs = pts.len().saturating_sub(1) as i64;
            if let Some(v) = buf.step_live.get_mut(s0) {
                *v += legs;
            }
            if let Some(v) = buf.step_live.get_mut(s1 + 1) {
                *v -= legs;
            }
        }
        let (top, bottom, _, _, cut) = frame.span(pts);
        let wt = weight(lines, pts.len() > 2, cut);
        scan.items = scan.items.saturating_add(1);
        if let Some(v) = buf.starts.get_mut(top) {
            *v = v.saturating_add(lines);
        }
        if let Some(v) = buf.began.get_mut(top) {
            *v += wt;
        }
        // Weights are at most 576, items at most 2^24 a path: far inside i64.
        if let Some(v) = buf.weight.get_mut(top) {
            *v += wt as i64;
        }
        if let Some(v) = buf.weight.get_mut(bottom + 2) {
            *v -= wt as i64;
        }
    });
    let wide = box_width.min(TILE).saturating_mul(2);
    let (mut live, mut weight_live) = (0i64, 0i64);
    for r in 0..=n_rows {
        live += buf.live.get(r).copied().unwrap_or(0);
        weight_live += buf.weight.get(r).copied().unwrap_or(0);
        let starts = buf.starts.get(r).copied().unwrap_or(0);
        let began = buf.began.get(r).copied().unwrap_or(0);
        let live_u = u64::try_from(live).unwrap_or(0);
        let per = (live_u / 2).min(wide).max(EDGE_ROW);
        scan.rows = scan
            .rows
            .saturating_add(live_u.saturating_add(starts).saturating_mul(per));
        let before = u64::try_from(weight_live)
            .unwrap_or(0)
            .saturating_sub(began);
        scan.pairs_rows = scan.pairs_rows.saturating_add(
            began
                .saturating_mul(before)
                .saturating_add(began.saturating_mul(began.saturating_add(1)) / 2),
        );
    }
    let mut step_live = 0i64;
    for d in buf.step_live.iter().take(n_steps) {
        step_live += d;
        let l = u64::try_from(step_live).unwrap_or(0);
        scan.pairs_steps = scan
            .pairs_steps
            .saturating_add(l.saturating_mul(l.saturating_sub(1)) / 2);
    }
    meter.charge(scan.rows.saturating_mul(tiles))?;

    let count = scan.pairs_rows.min(scan.pairs_steps).saturating_mul(CROSS)
        > scan.items.saturating_mul(REFINE * 2)
        && usize::try_from(scan.items).is_ok_and(|n| n <= MOST_COUNTED);
    if count {
        meter.charge(scan.items.saturating_mul(REFINE).saturating_mul(tiles))?;
        scan.pairs_box = Some(scan.pairs_rows.min(box_pairs(buf, &pieces, frame, n_rows)));
    }
    meter.charge(scan.pairs().saturating_mul(CROSS).saturating_mul(tiles))?;
    Ok(scan)
}

/// The weight of the pairs of `pieces`' lines and curves whose boxes (padded one column and one row)
/// overlap, each with itself as `w (w + 1) / 2`: a sweep down the box's `n_rows` rows, the live
/// ones' left and right columns in two Fenwick trees.
fn box_pairs(
    buf: &mut ScanBuf,
    pieces: &impl Fn(&mut dyn FnMut(&[[f64; 2]], u64)),
    frame: Frame,
    n_rows: usize,
) -> u64 {
    // Rows, columns and weights are each at most 20,002 and 576 here: they fit a u16.
    let small = |v: usize| u16::try_from(v).unwrap_or(u16::MAX);
    buf.items.clear();
    pieces(&mut |pts, lines| {
        let (top, bottom, left, right, cut) = frame.span(pts);
        buf.items.push(Item {
            top: small(top),
            bottom: small(bottom + 1),
            left: small(left),
            right: small(right),
            weight: small(weight(lines, pts.len() > 2, cut) as usize),
        });
    });
    buf.items.sort_unstable_by_key(|i| i.top);
    // The items' order by bottom: a counting sort.
    let rows = n_rows + 2;
    buf.heads.clear();
    buf.heads.resize(rows + 1, 0);
    for i in &buf.items {
        if let Some(h) = buf.heads.get_mut(usize::from(i.bottom) + 1) {
            *h += 1;
        }
    }
    for r in 1..buf.heads.len() {
        let before = buf.heads.get(r - 1).copied().unwrap_or(0);
        if let Some(h) = buf.heads.get_mut(r) {
            *h += before;
        }
    }
    buf.ends.clear();
    buf.ends.resize(buf.items.len(), 0);
    {
        let mut next = buf.heads.clone();
        for (k, i) in buf.items.iter().enumerate() {
            if let Some(at) = next.get_mut(usize::from(i.bottom)) {
                if let Some(e) = buf.ends.get_mut(*at as usize) {
                    *e = k as u32;
                }
                *at += 1;
            }
        }
    }
    let cols = frame.col(frame.right, 1.0) + 1;
    for t in [&mut buf.lefts, &mut buf.rights] {
        t.clear();
        t.resize(cols, 0);
    }
    let (mut pairs, mut total, mut next) = (0u64, 0u64, 0usize);
    for r in 0..rows {
        while let Some(i) = buf.items.get(next).copied() {
            if usize::from(i.top) != r {
                break;
            }
            next += 1;
            let w = u64::from(i.weight);
            let (l, rt) = (usize::from(i.left), usize::from(i.right));
            // Live ones ending left of this one, and beginning right of it, do not overlap it.
            let left_of = if l == 0 {
                0
            } else {
                tree_sum(&buf.rights, l - 1)
            };
            let right_of = total.wrapping_sub(tree_sum(&buf.lefts, rt));
            let meet = total.wrapping_sub(left_of).wrapping_sub(right_of);
            pairs = pairs
                .saturating_add(w.saturating_mul(meet))
                .saturating_add(w * (w + 1) / 2);
            tree_add(&mut buf.rights, rt, w, false);
            tree_add(&mut buf.lefts, l, w, false);
            total += w;
        }
        let (from, to) = (
            buf.heads.get(r).copied().unwrap_or(0) as usize,
            buf.heads.get(r + 1).copied().unwrap_or(0) as usize,
        );
        for k in from..to {
            let Some(i) = buf
                .ends
                .get(k)
                .and_then(|&k| buf.items.get(k as usize))
                .copied()
            else {
                continue;
            };
            let w = u64::from(i.weight);
            tree_add(&mut buf.rights, usize::from(i.right), w, true);
            tree_add(&mut buf.lefts, usize::from(i.left), w, true);
            total -= w;
        }
    }
    pairs
}

/// The most pixels of a fill of edges `e` (box `box_pixels`, `box_width` wide) that can get a
/// coverage between 0 and 1: those each line passes through, and the whole box's width in the
/// row of each line's end (its sub-scanlines are partly covered); never more than the box.
/// tiny-skia blits them through its pipeline, about 10.5 ns a pixel (mdi-65 review B1, measured),
/// so they are charged at [`SLOW_PIXEL_WEIGHT`].
#[must_use]
pub fn partial_pixels(e: &Edges, box_width: u64, box_pixels: u64) -> u64 {
    e.across
        .saturating_add(e.rows)
        .saturating_add(e.lines.saturating_mul(box_width.saturating_add(1)))
        .min(box_pixels)
}

/// The page's work is past its total: `too-large`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over;

/// One page's meter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meter {
    used: u64,
    slow: u64,
    total: u64,
}

impl Meter {
    /// A meter for an output of `pixels` pixels: `min(512 × pixels, 20 Gpx)`.
    #[must_use]
    pub fn new(pixels: u64) -> Meter {
        Meter {
            used: 0,
            slow: 0,
            total: pixels.saturating_mul(PER_PIXEL).min(MOST),
        }
    }

    /// A meter for an output of `pixels` pixels whose page has `floor` pixels at [`FLOOR_DPI`]: the
    /// total of the larger, `min(512 × max(pixels, floor), 20 Gpx)`.
    #[must_use]
    pub fn floored(pixels: u64, floor: u64) -> Meter {
        Meter::new(pixels.max(floor))
    }

    /// Adds `units`; the page is over when the sum passes the total. A sum that would wrap is over.
    ///
    /// # Errors
    ///
    /// [`Over`] past the total; the meter then stays over.
    pub fn charge(&mut self, units: u64) -> Result<(), Over> {
        self.used = self.used.saturating_add(units);
        if self.used > self.total {
            Err(Over)
        } else {
            Ok(())
        }
    }

    /// `n` points walked.
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn points(&mut self, n: u64) -> Result<(), Over> {
        self.charge(n.saturating_mul(POINT))
    }

    /// A path of `n` points made or read: [`PATH`] and [`POINT`] a point.
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn path(&mut self, n: u64) -> Result<(), Over> {
        self.charge(n.saturating_mul(POINT).saturating_add(PATH))
    }

    /// A path of `n` points walked again and cut: [`PATH`] (the cut made) and [`CUT_POINT`] a point.
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn cut(&mut self, n: u64) -> Result<(), Over> {
        self.charge(n.saturating_mul(CUT_POINT).saturating_add(PATH))
    }

    /// A glyph of `n` outline points drawn: [`GLYPH`] and [`GLYPH_POINT`] a point.
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn glyph(&mut self, n: u64) -> Result<(), Over> {
        self.charge(n.saturating_mul(GLYPH_POINT).saturating_add(GLYPH))
    }

    /// `n` pixels of a box: [`SLOW_PIXEL_WEIGHT`] units each when `slow` (drawn through a mask, as a
    /// pattern brush or as a picture), else 1.
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn pixels(&mut self, n: u64, slow: bool) -> Result<(), Over> {
        if slow {
            self.slow = self.slow.saturating_add(n);
            self.charge(n.saturating_mul(SLOW_PIXEL_WEIGHT))
        } else {
            self.charge(n)
        }
    }

    /// `n` pixels of a box drawn as a pattern brush or as a picture: [`SHADED_PIXEL_WEIGHT`] units
    /// each, counted in [`Meter::slow`].
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn shaded(&mut self, n: u64) -> Result<(), Over> {
        self.slow = self.slow.saturating_add(n);
        self.charge(n.saturating_mul(SHADED_PIXEL_WEIGHT))
    }

    /// `n` pixels of a box charged at 1 already that may get a partial coverage: the rest of
    /// [`SLOW_PIXEL_WEIGHT`] each. Not counted in [`Meter::slow`] (that counts the boxes drawn
    /// through a mask, as a pattern brush or as a picture).
    ///
    /// # Errors
    ///
    /// As [`Meter::charge`].
    pub fn partial(&mut self, n: u64) -> Result<(), Over> {
        self.charge(n.saturating_mul(SLOW_PIXEL_WEIGHT - 1))
    }

    /// The pixels charged at [`SLOW_PIXEL_WEIGHT`] or [`SHADED_PIXEL_WEIGHT`] so far (each one, not
    /// its units).
    #[must_use]
    pub fn slow(&self) -> u64 {
        self.slow
    }

    /// The units used so far.
    #[must_use]
    pub fn used(&self) -> u64 {
        self.used
    }

    /// The page's total.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }
}

/// The whole pixels of `area` (`[left, top, right, bottom]`, output pixels) cut to a page of
/// `width` × `height`, rounded outward; 0 for a box that misses the page. A side that is not a
/// number is taken as the page's edge (more, never less).
#[must_use]
pub fn box_pixels(area: [f64; 4], width: u32, height: u32) -> u64 {
    let [l, t, r, b] = area;
    let cut = |lo: f64, hi: f64, side: u32| -> u64 {
        let side = f64::from(side);
        let (lo, hi) = (lo.floor().max(0.0), hi.ceil().min(side));
        if hi > lo {
            // Both within 0 ..= 20,000 here: exact.
            (hi - lo) as u64
        } else {
            0
        }
    };
    cut(l, r, width).saturating_mul(cut(t, b, height))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn the_total_is_512_a_pixel_up_to_20_gpx() {
        assert_eq!(Meter::new(1000).total(), 512_000);
        assert_eq!(Meter::new(120_000_000).total(), MOST);
        assert_eq!(Meter::new(u64::MAX).total(), MOST);
    }

    #[test]
    fn a_floored_total_is_the_larger_of_the_two() {
        assert_eq!(Meter::floored(1000, 4000).total(), 4000 * PER_PIXEL);
        assert_eq!(Meter::floored(4000, 1000).total(), 4000 * PER_PIXEL);
        assert_eq!(Meter::floored(1, u64::MAX).total(), MOST);
    }

    #[test]
    fn the_total_itself_passes_and_one_more_unit_is_over() {
        let mut m = Meter::new(10);
        assert_eq!(m.charge(5119), Ok(()));
        assert_eq!(m.charge(1), Ok(()));
        assert_eq!(m.used(), 5120);
        assert_eq!(m.charge(1), Err(Over));
        // Stays over.
        assert_eq!(m.charge(0), Err(Over));
    }

    #[test]
    fn points_cost_16_each_and_saturate() {
        let mut m = Meter::new(1);
        assert_eq!(m.points(32), Ok(()));
        assert_eq!(m.points(1), Err(Over));
        let mut m = Meter::new(1);
        assert_eq!(m.points(u64::MAX), Err(Over));
        assert_eq!(m.used(), u64::MAX);
    }

    #[test]
    fn a_slow_pixel_costs_64_units_and_a_plain_one_1() {
        let mut m = Meter::new(1000);
        assert_eq!(m.pixels(10, false), Ok(()));
        assert_eq!(m.used(), 10);
        assert_eq!(m.pixels(10, true), Ok(()));
        assert_eq!(m.used(), 10 + 640);
        assert_eq!(m.slow(), 10);
        let mut m = Meter::new(1);
        assert_eq!(m.pixels(8, true), Ok(()));
        assert_eq!(m.pixels(1, false), Err(Over));
        let mut m = Meter::new(1);
        assert_eq!(m.pixels(u64::MAX, true), Err(Over));
        assert_eq!(m.used(), u64::MAX);
    }

    #[test]
    fn the_count_of_overlapping_boxes_is_the_pairs_counted_one_by_one() {
        // Lines and curves at random over 300 x 200 (some off it), against every pair compared.
        let mut seed = 7u64;
        let mut next = |m: f64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 * m
        };
        let mut pts: Vec<(Vec<[f64; 2]>, u64)> = Vec::new();
        for k in 0..600 {
            let n = if k % 7 == 0 { 3 } else { 2 };
            let (x, y) = (next(340.0) - 20.0, next(230.0) - 15.0);
            let piece: Vec<[f64; 2]> = (0..n)
                .map(|_| [x + next(40.0) - 20.0, y + next(12.0) - 6.0])
                .collect();
            pts.push((piece, if n == 3 { 5 } else { 1 }));
        }
        let pieces = |f: &mut dyn FnMut(&[[f64; 2]], u64)| {
            for (p, n) in &pts {
                f(p, *n);
            }
        };
        let frame = Frame {
            top: 0.0,
            bottom: 199.0,
            left: 0.0,
            right: 299.0,
            width: 300.0,
        };
        let mut buf = ScanBuf::default();
        let got = box_pairs(&mut buf, &pieces, frame, 200);
        let boxes: Vec<_> = pts
            .iter()
            .map(|(p, n)| {
                let (t, b, l, r, cut) = frame.span(p);
                (t, b + 1, l, r, weight(*n, p.len() > 2, cut))
            })
            .collect();
        let mut want = 0u64;
        for (i, a) in boxes.iter().enumerate() {
            want += a.4 * (a.4 + 1) / 2;
            for b in &boxes[i + 1..] {
                if a.0 <= b.1 && b.0 <= a.1 && a.2 <= b.3 && b.2 <= a.3 {
                    want += a.4 * b.4;
                }
            }
        }
        assert_eq!(got, want);
        // Through the charge, with rows to share: the count is the smaller.
        let mut m = Meter::new(u64::MAX);
        let scan = charge_scan(
            &mut m,
            &mut buf,
            pieces,
            [-20.0, -15.0, 340.0, 230.0],
            300,
            200,
        )
        .unwrap();
        assert_eq!(scan.pairs_box, Some(want.min(scan.pairs_rows)));
        assert_eq!(scan.items, 600);
        assert_eq!(m.used(), scan.units());
    }

    /// `pieces` charged on a 300 x 200 output with no total.
    fn scan_of(pts: &[(Vec<[f64; 2]>, u64)], area: [f64; 4]) -> (Scan, u64) {
        let pieces = |f: &mut dyn FnMut(&[[f64; 2]], u64)| {
            for (p, n) in pts {
                f(p, *n);
            }
        };
        let mut m = Meter::new(u64::MAX);
        let scan = charge_scan(&mut m, &mut ScanBuf::default(), pieces, area, 300, 200).unwrap();
        (scan, m.used())
    }

    #[test]
    fn small_curves_on_one_sub_scanline_are_charged_their_swaps_not_their_pairs() {
        // 20 quadratic curves (2 lines as cut: weight 8) crossing one another inside 3 x 0.2 px,
        // as a glyph at a low dpi: one row, one sub-scanline (y 10.05 to 10.2: 40.2 to 40.8).
        let pts: Vec<(Vec<[f64; 2]>, u64)> = (0..20)
            .map(|k| {
                let x = f64::from(k % 2) * 3.0;
                (vec![[x, 10.05], [1.5, 10.2], [3.0 - x, 10.1]], 2)
            })
            .collect();
        let (scan, used) = scan_of(&pts, [0.0, 10.05, 3.0, 10.2]);
        // Each pair of the 20 weighs 8 x 8, each with itself 8 x 9 / 2.
        assert_eq!(scan.pairs_rows, 190 * 64 + 20 * 36);
        // 40 legs live on the one sub-scanline: 40 x 39 / 2 swaps at most.
        assert_eq!(scan.pairs_steps, 780);
        assert_eq!(scan.pairs(), 780);
        assert_eq!(scan.steps, 4);
        assert_eq!(used, scan.units());
        // The same curves 40 times taller (a 40 x higher dpi) span 25 sub-scanlines: the pairs.
        let tall: Vec<(Vec<[f64; 2]>, u64)> = (0..20)
            .map(|k| {
                let x = f64::from(k % 2) * 3.0;
                (vec![[x, 2.0], [1.5, 8.0], [3.0 - x, 4.0]], 2)
            })
            .collect();
        // Each curve's two legs over its range, 2 to 8: the centres of sub-scanlines 0 ..= 23.
        let (scan, _) = scan_of(&tall, [0.0, 2.0, 3.0, 8.0]);
        assert_eq!(scan.pairs_steps, 24 * 780);
        assert_eq!(scan.pairs(), scan.pairs_box.unwrap_or(scan.pairs_rows));
    }

    #[test]
    fn dense_crossing_lines_are_charged_their_pairs_not_their_sub_scanlines() {
        // 2,000 lines over 100 x 4, every one crossing every other (re-check B N2's shape).
        let pts: Vec<(Vec<[f64; 2]>, u64)> = (0..2000)
            .map(|k| {
                let a = f64::from(k) / 2000.0 * 100.0;
                (vec![[a, 50.0], [100.0 - a, 54.0]], 1)
            })
            .collect();
        let (scan, used) = scan_of(&pts, [0.0, 50.0, 100.0, 54.0]);
        // 2,000 legs live on each of 16 sub-scanlines (and one more, where they end).
        assert!(scan.pairs_steps >= 16 * 2000 * 1999 / 2);
        let box_pairs = scan.pairs_box.unwrap();
        assert_eq!(box_pairs, 2000 * 2001 / 2);
        assert_eq!(scan.pairs(), box_pairs);
        assert_eq!(used, scan.units());
        assert!(used >= CROSS * 2000 * 2001 / 2);
    }

    #[test]
    fn a_line_is_on_the_sub_scanlines_whose_centres_it_holds() {
        let frame = Frame {
            top: 10.0,
            bottom: 11.0,
            left: 0.0,
            right: 9.0,
            width: 10.0,
        };
        assert_eq!(frame.steps(&[[0.0, 2.0], [1.0, 9.9]]), None);
        assert_eq!(frame.steps(&[[0.0, 12.0], [1.0, 30.0]]), None);
        // Sub-scanline centres at 10.125, 10.375, 10.625, ...: this line holds one.
        assert_eq!(frame.steps(&[[0.0, 10.3], [1.0, 10.6]]), Some((1, 1)));
        // Between two centres (tiny-skia drops it): none.
        assert_eq!(frame.steps(&[[0.0, 10.3], [1.0, 10.32]]), None);
        // A curve over its control points' range.
        assert_eq!(
            frame.steps(&[[0.0, 10.2], [1.0, 11.9], [2.0, 10.6]]),
            Some((1, 7))
        );
        assert_eq!(frame.steps(&[[0.0, -5.0], [1.0, 50.0]]), Some((0, 7)));
        assert_eq!(frame.steps(&[[0.0, f64::NAN], [1.0, 10.0]]), Some((0, 7)));
    }

    #[test]
    fn a_box_is_cut_to_the_page_and_rounded_outward() {
        assert_eq!(box_pixels([0.0, 0.0, 10.0, 10.0], 100, 100), 100);
        assert_eq!(box_pixels([0.5, 0.5, 1.5, 1.5], 100, 100), 4);
        assert_eq!(box_pixels([-1e12, -5.0, 1e12, 2.0], 100, 100), 200);
        assert_eq!(box_pixels([200.0, 0.0, 300.0, 10.0], 100, 100), 0);
        assert_eq!(box_pixels([f64::NAN, 0.0, 10.0, 10.0], 100, 100), 100);
        assert_eq!(
            box_pixels([f64::NEG_INFINITY, 0.0, f64::INFINITY, 1.0], 7, 7),
            7
        );
    }
}

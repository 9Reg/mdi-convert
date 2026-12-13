//! The atlas of a `BLCT` page's `PAGE` section and of `DICT` (MDI-FORMAT §12, "Atlases"): a BLC
//! image of shapes side by side from its top row. Its last row holds one black pixel at the last
//! column of each shape (a column that is otherwise blank); a shape is the columns between markers
//! and its height runs up to its last black row, the marker row not counted.
//!
//! Reading is two calls so that the caller can charge `height x width` before the bands are
//! decoded (spec 0001 §8, "Every decode"): [`read_header`], then [`decode`]. The image is held at
//! 1 bit a pixel; a shape is a column range and a height into it, never a copy.

use super::Bitmap;
use super::blc;
use crate::limits;
use crate::refusal::{Code, Refusal};

fn sections(detail: String) -> Refusal {
    Refusal::new(Code::BlctSections, detail)
}

fn too_large(detail: String) -> Refusal {
    Refusal::new(Code::TooLarge, detail)
}

/// The size an atlas image's header gives, held to the atlas caps and rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    inner: blc::Header,
}

impl Header {
    /// Columns, 1 to 4,194,304.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    /// Rows, 2 to 20,000.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.inner.height
    }
}

/// Reads the header of an atlas image that starts at `data[0]` (`96 00 BLCR`, 2 bytes, height,
/// width) and holds it to the caps of spec 0001 §8: 4,194,304 columns, 20,000 rows, 120 Mpx.
///
/// # Errors
///
/// `blct-sections` for a token or a header that is not `96 00 BLCR` and the size, or a height
/// under 2; `blc-coder` for a side of 0; `too-large` past a cap.
pub fn read_header(data: &[u8]) -> Result<Header, Refusal> {
    let inner = blc::read_inner_header(data)?;
    let (w, h) = (inner.width, inner.height);
    if w > limits::MAX_ATLAS_COLUMNS || h > limits::MAX_ATLAS_ROWS {
        return Err(too_large(format!("atlas {w} x {h}")));
    }
    let pixels = u64::from(w) * u64::from(h);
    if pixels > limits::MAX_ATLAS_PIXELS {
        return Err(too_large(format!("atlas pixels {pixels}")));
    }
    if h < 2 {
        return Err(sections(format!("atlas {w} x {h}, the height is under 2")));
    }
    Ok(Header { inner })
}

/// One shape: columns `column` to `column + width - 1` of the atlas, rows 0 to `height - 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// The first column.
    pub column: u32,
    /// Columns, at least 1.
    pub width: u32,
    /// Rows, from the top to the last row that has a black pixel: at least 1, at most the
    /// atlas's height less 1.
    pub height: u32,
}

/// A decoded atlas: the image and its shapes, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atlas {
    bitmap: Bitmap,
    shapes: Vec<Shape>,
}

impl Atlas {
    /// The shapes, left to right.
    #[must_use]
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    /// The shape `i`, or `None` past the last.
    #[must_use]
    pub fn shape(&self, i: usize) -> Option<Shape> {
        self.shapes.get(i).copied()
    }

    /// Row `y` of the image, all shapes side by side: 1 bit a pixel, 1 = black. `None` past the
    /// last.
    #[must_use]
    pub fn row(&self, y: u32) -> Option<&[u8]> {
        self.bitmap.row(y)
    }
}

/// The first column in `from..to` whose pixel is black (`black`) or white (`!black`), else `to`.
/// A byte at a time; `row` is padded with 0 bits, which the caller keeps below `to` or ignores.
fn find(row: &[u8], from: u32, to: u32, black: bool) -> u32 {
    let mut x = from;
    while x < to {
        let byte = row.get((x >> 3) as usize).copied().unwrap_or(0);
        let want = if black { byte } else { !byte };
        // The wanted pixels from x on, at the top of the byte; the shifted-in bits are 0.
        let lead = (want << (x & 7)).leading_zeros();
        let left = 8 - (x & 7);
        if lead < left {
            return (x + lead).min(to);
        }
        x += left;
    }
    to
}

/// Decodes the bands of the atlas whose header [`read_header`] gave, which must end on the last byte
/// of `data`, then finds the shapes.
///
/// # Errors
///
/// `blc-coder` when the bands do not decode (spec 0001 §7); `too-large` for more than 65,791
/// shapes; `blct-sections` when the image breaks the atlas rules: no marker in the last row, a
/// column after the last marker, a shape of no columns, a marker column that is black above the last
/// row, or a shape with no black pixel above it.
pub fn decode(data: &[u8], hdr: &Header) -> Result<Atlas, Refusal> {
    let bitmap = blc::decode_image(data, &hdr.inner)?;
    let shapes = find_shapes(&bitmap)?;
    Ok(Atlas { bitmap, shapes })
}

fn find_shapes(bm: &Bitmap) -> Result<Vec<Shape>, Refusal> {
    let (w, h) = (bm.width(), bm.height());
    let last_row = h.saturating_sub(1);
    let markers = markers(bm, last_row)?;
    // Each shape's columns are the ones after the marker before it, up to its own marker.
    let mut heights = vec![0u32; markers.len()];
    for y in 0..last_row {
        let row = bm.row(y).unwrap_or_default();
        let mut x = 0;
        loop {
            let start = find(row, x, w, true);
            if start >= w {
                break;
            }
            let stop = find(row, start, w, false);
            // The first marker at or after the run's first column: the run's shape, unless that
            // marker is inside the run.
            let j = markers.partition_point(|&m| m < start);
            let Some(&m) = markers.get(j) else { break };
            if m < stop {
                return Err(sections(format!(
                    "the marker column {m} is black at row {y}, above the last row"
                )));
            }
            if let Some(hh) = heights.get_mut(j) {
                *hh = y + 1;
            }
            x = stop;
        }
    }
    let mut shapes = Vec::with_capacity(markers.len());
    let mut first = 0;
    for (j, (&m, &height)) in markers.iter().zip(&heights).enumerate() {
        if height == 0 {
            return Err(sections(format!(
                "shape {j}, columns {first} to {}, has no black pixel above the marker row",
                m - 1
            )));
        }
        shapes.push(Shape {
            column: first,
            width: m - first,
            height,
        });
        first = m + 1;
    }
    Ok(shapes)
}

/// The columns of the black pixels of the last row, which must be one at the last column of each
/// shape: at least one, none next to another (or at column 0), the last at the image's last column.
fn markers(bm: &Bitmap, last_row: u32) -> Result<Vec<u32>, Refusal> {
    let w = bm.width();
    let row = bm.row(last_row).unwrap_or_default();
    let mut markers: Vec<u32> = Vec::new();
    let mut x = 0;
    loop {
        let m = find(row, x, w, true);
        if m >= w {
            break;
        }
        if markers.len() == limits::MAX_ATLAS_SHAPES {
            return Err(too_large(format!(
                "atlas shapes over {}",
                limits::MAX_ATLAS_SHAPES
            )));
        }
        // The shape before this marker: from the column after the last marker (or 0) to m - 1.
        let first = markers.last().map_or(0, |&p| p + 1);
        if m == first {
            return Err(sections(if m == 0 {
                "a shape of no columns: a marker at column 0".to_string()
            } else {
                format!(
                    "a shape of no columns: markers at columns {} and {m}",
                    m - 1
                )
            }));
        }
        markers.push(m);
        x = m + 1;
    }
    match markers.last() {
        None => Err(sections(format!(
            "no marker in the last row of an atlas of {w} columns"
        ))),
        Some(&l) if l != w - 1 => Err(sections(format!(
            "{} columns after the last marker (column {l}), an atlas of {w}",
            w - 1 - l
        ))),
        Some(_) => Ok(markers),
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests;

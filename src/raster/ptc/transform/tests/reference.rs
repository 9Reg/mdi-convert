//! The whole plane at once, written from MDI-FORMAT §10's words and sharing nothing with the window:
//! 128-bit integers, whole arrays, pixels looked up one by one.

use super::Page;

type Int = i128;
type Array = Vec<Vec<Int>>;

/// Floor division by a power of two.
fn floor(x: Int, by: Int) -> Int {
    x.div_euclid(by)
}

/// h(x) = (x + 1) >> 1.
fn h(x: Int) -> Int {
    floor(x + 1, 2)
}

/// One pass along one line.
fn pass(line: &[Int]) -> Vec<Int> {
    let n = line.len() / 4;
    let c = |block: usize, i: usize| line[4 * block + i];
    let mut out = vec![0; line.len()];
    for k in 0..n {
        if k == 0 {
            let u = c(0, 0) + c(0, 1) + h(c(0, 3));
            let t = c(0, 2) + c(0, 3) - h(c(0, 1));
            out[0] = 5 * u + 4 * t;
            out[1] = 5 * u - 4 * t;
        }
        if k + 1 == n {
            let u = c(k, 0) - c(k, 1) - h(c(k, 3));
            let t = c(k, 2) - c(k, 3) + h(c(k, 1));
            out[4 * k + 2] = 5 * u + 4 * t;
            out[4 * k + 3] = 5 * u - 4 * t;
        } else {
            let (l, r) = (k, k + 1);
            let u = c(r, 0) + c(r, 1) + h(c(r, 3));
            let v = c(l, 0) - c(l, 1) - h(c(l, 3));
            let t = c(r, 2) + c(r, 3) - h(c(r, 1));
            let s = c(l, 2) - c(l, 3) + h(c(l, 1));
            let sum = u + v;
            let x0 = 2 * sum + h(sum);
            let (x1, x2, x3) = (u - v, t + s, t - s);
            let (a, b) = (x0 + 2 * x2, x0 - 2 * x2);
            let (cc, d) = (2 * x1 + x3, x1 - 2 * x3);
            out[4 * l + 2] = a - cc;
            out[4 * l + 3] = b - d;
            out[4 * r] = b + d;
            out[4 * r + 1] = a + cc;
        }
    }
    out
}

fn along_rows(array: &Array) -> Array {
    array.iter().map(|row| pass(row)).collect()
}

fn transposed(array: &Array) -> Array {
    (0..array[0].len())
        .map(|x| array.iter().map(|row| row[x]).collect())
        .collect()
}

fn along_columns(array: &Array) -> Array {
    transposed(&along_rows(&transposed(array)))
}

/// What a plane comes to.
pub(super) struct Planes {
    /// Component by component, rows from plane row 0: the values in 1/256 pixel, saturated.
    pub(super) values: Vec<Array>,
    /// The largest magnitude a pass gave.
    pub(super) largest: Int,
}

/// Steps 1 to 4.
pub(super) fn planes(page: &Page) -> Planes {
    let mut largest = 0;
    let mut note = |array: &Array| {
        let most = array.iter().flatten().map(|v| v.abs()).max();
        largest = largest.max(most.unwrap_or(0));
    };
    let header = Int::from(page.shape.step);
    let q = (16 * header + 50) / 100;
    let mut values = Vec::new();
    for component in &page.bands {
        // All bands under one another, plane row 0 first.
        let width = component[0].len() / 16;
        let coded: Array = component
            .iter()
            .flat_map(|band| band.chunks(width))
            .map(|row| row.iter().map(|v| Int::from(*v)).collect())
            .collect();

        let low: Array = coded
            .iter()
            .step_by(4)
            .map(|row| row.iter().step_by(4).map(|v| v * q).collect())
            .collect();
        let across = along_rows(&low);
        note(&across);
        let low = along_columns(&across);
        note(&low);

        let mut high: Array = coded
            .iter()
            .map(|row| row.iter().map(|v| v * header).collect())
            .collect();
        for (y, row) in low.iter().enumerate() {
            for (x, v) in row.iter().enumerate() {
                high[4 * y][4 * x] = floor(v + 8, 16);
            }
        }
        let down = along_columns(&high);
        note(&down);
        let samples = along_rows(&down);
        note(&samples);
        values.push(
            samples
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|v| floor(v + 1024, 2048).clamp(-(1 << 28), 1 << 28))
                        .collect()
                })
                .collect(),
        );
    }
    Planes { values, largest }
}

/// Steps 1 to 6: the image, its top row first.
pub(in crate::raster::ptc) fn pixels(page: &Page) -> Vec<u8> {
    let (width, height) = (page.shape.width, page.shape.height);
    let planes = planes(page).values;
    let level = |x: Int| u8::try_from((floor(x, 256) + 128).clamp(0, 255)).unwrap();
    // Chroma c at pixel x of plane row r.
    let chroma = |c: usize, r: usize, x: usize| {
        let n = width / 2;
        let s = |k: isize| planes[c][r][k.clamp(0, n as isize - 1) as usize];
        let k = (x / 2) as isize;
        let beside = if x.is_multiple_of(2) { k - 1 } else { k + 1 };
        floor(3 * s(k) + s(beside) + 2, 4)
    };
    let mut out = Vec::new();
    for image_row in 0..height {
        let r = height - 1 - image_row;
        for (x, y) in planes[0][r].iter().take(width).enumerate() {
            if page.shape.colour {
                let (co, cg) = (chroma(1, r, x), chroma(2, r, x));
                out.extend([level(y + co - cg), level(y + cg), level(y - co - cg)]);
            } else {
                out.push(level(*y));
            }
        }
    }
    out
}

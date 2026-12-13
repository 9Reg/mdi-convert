//! An atlas builder (MDI-FORMAT §12, "Atlases"): shapes to an image, and the image to the BLC
//! image form through `enc::blc`.

use super::Img;
use super::blc::{image, natural};

/// The atlas image of `shapes` side by side from the top row: each shape's columns, then its
/// marker column (blank but for the black pixel in the last row). The height is the tallest
/// shape's plus the marker row plus `extra` blank rows.
pub fn build(shapes: &[Img], extra: usize) -> Img {
    let h = shapes.iter().map(|s| s.h).max().unwrap_or(0) + 1 + extra;
    let w: usize = shapes.iter().map(|s| s.w + 1).sum();
    let mut a = Img::new(w, h);
    let mut x0 = 0;
    for s in shapes {
        for y in 0..s.h {
            for x in 0..s.w {
                a.px[y * w + x0 + x] = s.get(x, y);
            }
        }
        a.px[(h - 1) * w + x0 + s.w] = 1;
        x0 += s.w + 1;
    }
    a
}

/// Rows of text ('#' black) as an image.
pub fn art(rows: &[&str]) -> Img {
    let w = rows.first().map_or(0, |r| r.len());
    Img::from_fn(w, rows.len(), |x, y| rows[y].as_bytes()[x] == b'#')
}

/// The image form (`96 00 BLCR` ...) of any image.
pub fn bytes(img: &Img) -> Vec<u8> {
    image(img, &natural(img)).0
}

//! The PDF writer (spec 0001 §3b, §6, §8): the document and its pages ([`Writer`]), what it may hand to
//! krilla ([`Budget`]), and pictures as the streams it hands over ([`encode_bitmap`], [`encode_ptc`]).

mod budget;
mod document;
mod fonts;
mod image;
mod layer;
mod marks;
mod picture;
mod text;
mod unicode;
mod vector;

pub use budget::{Budget, Cap, Content, Object, OverCap};
pub(crate) use document::new_document;
pub use document::{ImageFact, Info, PageFacts, WriteError, Writer};
pub use image::{EncodeError, ImageFormat, ImageStream, encode_bitmap, encode_ptc};
pub use layer::{LayerFact, LayerState};
pub use marks::{Grid, MarkFact, MarkUnkeyed, NoteFact, Outcome};
pub use picture::LeftOut;
pub(crate) use text::{draws_nothing, takes};

/// The one filter of spec 0001 §3d, for the font layer's glyph runs.
pub(crate) fn filter(c: char) -> char {
    unicode::filter(c)
}

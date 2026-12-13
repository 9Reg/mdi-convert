//! Drawing a vector page (spec 0001 §3a, §3d; MDI-FORMAT §3 to §3.2): the EMF's records become a
//! list of drawings in device pixels, each under its clip, and the page's facts for the report.
//!
//! In progress (first third, geometry): [`geom`] (transforms, numbers, device rounding), [`list`]
//! (what a page becomes), [`state`] (the device context, objects, pens, brushes), [`clip`] (the
//! clip state) and [`build`] (the record walk: shapes, paths, pens, the charges) are built and
//! tested; [`Writer::add_vector_page`](crate::pdf::Writer::add_vector_page) writes the list.
//! Pictures, pattern brushes and text are the next thirds ([`Later`]).

mod build;
mod clip;
pub(crate) mod codes;
mod geom;
mod list;
mod picture;
mod state;
mod text;

pub use build::{Builder, Sheet, draw_page, draw_page_with};
pub(crate) use list::type_key;
pub use list::{
    Cap, Clip, Drawing, Entry, Facts, FontKey, FontUse, Found, Glyph, Join, Later, Page, PageFont,
    Paint, Path, Piece, Pt, Rgb, Rule, Segment, Shape, Stroke, Text, TextFacts, Unkeyed,
};
pub(crate) use picture::strip_page;
pub use picture::{Bits, Crop, Cut, How, Picture, Pixels, Source, Span, Tile, Unreadable, cut};
pub use text::{NoteFace, note_face};

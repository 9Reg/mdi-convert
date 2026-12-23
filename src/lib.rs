//! mdi-convert: MDI to searchable PDF/A (spec 0001).
//!
//! The library holds the readers; `main.rs` is the command line. So far: the container
//! ([`container`], MDI-FORMAT §1), the compound-file reader ([`ole2`], §15), the decoders of the
//! pictures ([`raster`]: code 4, 34718 and 34720, §14, §12 and §10), the vector pages' strip and
//! EMF records ([`emf`], §2 and §3; not drawn yet), the PDF writer for picture
//! pages ([`pdf`], spec 0001 §3b, §6 and §8), its dates ([`date`], §6.2), the refusal type
//! ([`refusal`], §7), the report's writers ([`report`], §5), the caps ([`limits`], §8), and the whole-file driver
//! ([`convert`]) that runs a file through them all, the input read whole ([`input`]) and the outputs written
//! without overwriting ([`output`], §4.1).
//!
//! Every byte of an MDI is hostile. The crate forbids `unsafe`, and denies indexing, `unwrap` and
//! `expect` so that no read of the input can panic: a read that fails is a `None` or an error.

#![forbid(unsafe_code)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

mod bytes;
pub mod container;
pub mod convert;
pub mod date;
pub mod draw;
pub mod earlier;
pub mod emf;
pub mod font;
pub mod input;
pub mod limits;
pub mod marks;
pub mod ole2;
mod open;
pub mod output;
pub mod pdf;
mod png_filter;
pub mod raster;
pub mod refusal;
pub mod render;
pub mod report;
pub mod textlayer;
mod zlib;

// The made-up file builders and encoders of `tests/`, for the unit tests of private modules.
#[cfg(test)]
extern crate self as mdi_convert;
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "../tests/common/mod.rs"]
mod common;
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "../tests/enc/mod.rs"]
mod enc;

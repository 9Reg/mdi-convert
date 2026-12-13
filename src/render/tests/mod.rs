//! S1's tests: the PNG writer read back by a decoder of the tests' own, and the area average against
//! numbers worked by hand and a naive version of §13.7's words.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::chunks_exact_to_as_chunks
)]

pub(crate) mod decode;
mod marks;
mod outcomes;
mod picture;
mod png;
mod scale;

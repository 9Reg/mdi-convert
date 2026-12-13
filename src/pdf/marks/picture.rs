//! A picture mark into the PDF (spec 0001 §3c table row "picture", §8; MDI-FORMAT §13.7): the
//! decoded JPEG's own pixels, lossless, as an image over its box, opaque, in document order.
//!
//! The box is `BoundingRect` × dpi / 1000, each edge ⌊v + 0.5⌋ ([`Sheet::xml_box`]); the image is
//! the picture's whole RGB stretched over it by the viewer (no scaling of ours, so nothing is lost).
//! Its JPEG's colour profile is not applied (as decoded, §13.7): the image is DeviceRGB under the
//! output intent, as a picture page's.
//!
//! In order, each before the work it spares: the box (n ≤ 0 either way, or no pixel on the page:
//! nothing drawn, no fault); a cap passed by an earlier mark; the box in points (`coordinates`);
//! [`jpeg::read_header`] (`jpeg`, or `work` past a cap of one picture); the rules no key has
//! checked ([`MarkUnkeyed`]); then the charges, all checked before any is added: the file's decoded
//! picture bytes (2 GiB), the page's JPEG room (768 MiB, never beside a note's layout), the drawn
//! pixels (its box cut to the page and its source pixels), its content by the estimate and the
//! PDF's bytes, and one picture object. Then [`jpeg::decode`]; then its RGB is deflated into the
//! image's stream on the same trial budget (the stream's bytes charged as they come out, as every
//! picture's), freed, and given to krilla. Only a picture built is charged, but its decoded bytes:
//! they are added to the file's total once all checks pass, decoded or not (0001 §3c, "added once
//! all checks pass, decoded or not" *(Claude's call, mdi-59)*). Past the file's 2 GiB only that
//! picture is left out: the page's other marks, and a later picture that fits, are drawn (§8).
//!
//! A bug of the encoder or of krilla's image ends the run as a `Bug` (§7, exit 1), as a picture
//! page's does; only the PDF's cap leaves the page's rest out.

use krilla::geom::{Size, Transform};
use krilla::image::Image;

use super::super::document::image;
use super::super::image::{EncodeError, ImageFormat, encode_rows};
use super::geom::{PxBox, cut, pixels};
use super::{Fact, MARK_NUMBERS, MarkUnkeyed, Miss, Outcome, PDF, Ready, Sheet, State};
use crate::limits;
use crate::marks::jpeg::{self, Header, Unkeyed};
use crate::marks::{Fault, Picture};

/// Numbers of a picture's placement in the content: its `cm` (6) and the image's own (6).
const PICTURE_NUMBERS: u64 = 12;

const FILE_PICTURES: Miss = (Fault::Work, "the file's decoded pictures (2 GiB)");
const ROOM: Miss = (Fault::Work, "the page's JPEG room (768 MiB)");
const STREAM: Miss = (Fault::Work, "the picture's image stream");

/// Why a picture is not built.
#[derive(Debug, PartialEq)]
enum Unbuilt {
    /// It is left out with this (and, past a cap of the page or the PDF, so is the page's rest).
    Miss(Miss),
    /// A bug of this program, which no input reaches: the run ends (exit 1, spec 0001 §7).
    Bug(&'static str),
}

impl From<Miss> for Unbuilt {
    fn from(miss: Miss) -> Unbuilt {
        Unbuilt::Miss(miss)
    }
}

/// What an error of the picture's stream or image is: past the PDF's bytes a cap that stops the
/// page (`true`); a stream krilla refuses (too long) that picture only; a bug the run's end.
fn of_encode(error: EncodeError) -> Result<(Miss, bool), &'static str> {
    match error {
        EncodeError::OverCap(_) => Ok((PDF, true)),
        EncodeError::Refused(_) => Ok((STREAM, false)),
        EncodeError::Bug(what) => Err(what),
    }
}

/// What a picture mark needs from the page's room while it is decoded and encoded: its decode
/// (2 × padded samples + the decoder's buffers + output, [`Header::working_bytes`]), or its RGB beside its deflated stream
/// (the stream's buffer at most the RGB's rows with their filter byte, and 1/512 and 1 KiB more),
/// whichever is more.
pub(super) fn room_bytes(header: &Header) -> u64 {
    let rows = header
        .output_bytes()
        .saturating_add(u64::from(header.height));
    let stream = rows.saturating_add(rows / 512).saturating_add(1024);
    header
        .working_bytes()
        .max(header.output_bytes().saturating_add(stream))
}

impl Sheet<'_> {
    /// A picture mark (§13.7): its fact, the image built, and the rule no key has checked it is
    /// drawn by, if any.
    pub(super) fn picture(&mut self, p: &Picture) -> (Fact, Option<Ready>, Option<MarkUnkeyed>) {
        let Some(whole) = self.xml_box(p.bounds) else {
            let (fact, made) = Fact::left_out(super::COORDINATES, None);
            return (fact, made, None);
        };
        let area = Some(whole);
        let [l, t, r, b] = whole;
        // A box of no pixel either way draws nothing (checked before any division), as one off
        // the page does: no fault, nothing decoded.
        let on = cut(whole, self.width, self.height);
        let (Some(on), true) = (on, r > l && b > t) else {
            let (fact, made) = Fact::nothing(area);
            return (fact, made, None);
        };
        if let Some(miss) = self.stop {
            let (fact, made) = Fact::left_out(miss, area);
            return (fact, made, None);
        }
        let (Some(at), Some(size)) = (self.place(whole), self.size(whole)) else {
            let (fact, made) = Fact::left_out(super::COORDINATES, area);
            return (fact, made, None);
        };
        let header = match jpeg::read_header(&p.jpeg) {
            Ok(header) => header,
            Err(miss) => {
                let (fact, made) = Fact::left_out(miss, area);
                return (fact, made, None);
            }
        };
        let unkeyed = rule(&header, whole);
        match self.build(p, &header, on, at, size) {
            Ok(ready) => (
                Fact {
                    outcome: Outcome::Drawn,
                    area,
                },
                Some(ready),
                unkeyed,
            ),
            Err(Unbuilt::Miss(miss)) => {
                let (fact, made) = Fact::left_out(miss, area);
                (fact, made, None)
            }
            Err(Unbuilt::Bug(what)) => {
                // `prepare` ends the run with it; the fact is never reported.
                self.bug = Some(what);
                let (fact, made) = Fact::left_out(STREAM, area);
                (fact, made, None)
            }
        }
    }

    /// The box's top left in points: where the image's `cm` moves it.
    fn place(&self, [l, t, ..]: PxBox) -> Option<Transform> {
        let (x, y) = self.point([l as f64, t as f64])?;
        Some(Transform::from_translate(x, y))
    }

    /// The box's size in points.
    fn size(&self, [l, t, r, b]: PxBox) -> Option<Size> {
        let w = self.number((r - l) as f64, 0)?;
        let h = self.number((b - t) as f64, 1)?;
        Size::from_wh(w, h)
    }

    /// Charges, decodes, encodes and hands krilla the picture whose header is read; `on` is its box
    /// cut to the page. `Err` with why it is left out (a cap of the page or the PDF leaves the
    /// page's rest out too), or a bug.
    fn build(
        &mut self,
        p: &Picture,
        header: &Header,
        on: PxBox,
        at: Transform,
        size: Size,
    ) -> Result<Ready, Unbuilt> {
        let decoded = self.totals.pictures.saturating_add(header.output_bytes());
        if decoded > limits::MAX_FILE_MARK_PICTURE_BYTES {
            // That picture only: the page's other marks, and a later picture that fits, are drawn.
            return Err(FILE_PICTURES.into());
        }
        // One picture decoded at a time, never beside a note's layout: each has the whole room.
        // Never true after `read_header` (output ≤ 256 MiB and its decode ≤ 768 MiB bound it, held
        // by `the_room_never_refuses_what_the_pre_scan_passes`); kept against a change of its caps.
        if room_bytes(header) > jpeg::MAX_WORKING_BYTES {
            return Err(ROOM.into());
        }
        let source = u64::from(header.width).saturating_mul(u64::from(header.height));
        let drawn = pixels(Some(on)).saturating_add(source);
        // `check` adds a mark's 4 (a colour and a width), which a picture has not: 12 in all.
        let mut charge = self.check(drawn, PICTURE_NUMBERS - MARK_NUMBERS, State::None)?;
        if charge
            .budget
            .charge_objects(super::Object::Picture, 1)
            .is_err()
        {
            return Err(self.stopped(PDF).into());
        }
        // Decoded or not, its bytes count from here (0001 §3c, Claude's call).
        self.totals.pictures = decoded;
        let rgb = jpeg::decode(&p.jpeg, header)?;
        let row = header.width as usize * 3;
        let stream = encode_rows(
            ImageFormat::Rgb8,
            header.width,
            header.height,
            &mut charge.budget,
            |i, out| {
                let start = i as usize * row;
                let samples = rgb.get(start..start + row).ok_or(STREAM_BUG)?;
                out.clear();
                out.extend_from_slice(samples);
                Ok(())
            },
        );
        drop(rgb);
        // Test seam: the encoder's own bug, to reach `of_encode`'s mapping and what follows it.
        #[cfg(test)]
        let stream = if super::FORCED_PICTURE_BUG.get() {
            Err(STREAM_BUG)
        } else {
            stream
        };
        let image: Image = match stream.and_then(image) {
            Ok(image) => image,
            Err(error) => {
                return Err(match of_encode(error) {
                    Ok((miss, true)) => self.stopped(miss).into(),
                    Ok((miss, false)) => miss.into(),
                    Err(what) => Unbuilt::Bug(what),
                });
            }
        };
        self.commit(charge);
        Ok(Ready::Picture { image, at, size })
    }
}

/// A row of the RGB past its end: the decoder gave the header's size, so never.
const STREAM_BUG: super::super::image::EncodeError =
    super::super::image::EncodeError::Bug("a picture's row past its pixels");

/// The first rule no key has checked that `header` in `whole` is drawn by: the JPEG's (orientation,
/// components, RGB coding, subsampling), then fewer source pixels than its box either way.
fn rule(header: &Header, [l, t, r, b]: PxBox) -> Option<MarkUnkeyed> {
    match header.unkeyed() {
        Some(Unkeyed::Orientation) => Some(MarkUnkeyed::PictureOrientation),
        Some(Unkeyed::Components) => Some(MarkUnkeyed::PictureComponents),
        Some(Unkeyed::Colour) => Some(MarkUnkeyed::PictureColour),
        Some(Unkeyed::Subsampled) => Some(MarkUnkeyed::PictureSubsampled),
        None => (i64::from(header.width) < r - l || i64::from(header.height) < b - t)
            .then_some(MarkUnkeyed::PictureEnlarged),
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

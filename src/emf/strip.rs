//! The strip of a 34719 page (MDI-FORMAT §2): seven `u32` and one zlib stream. Spec 0001 §7 rows
//! `strip-header` and `zlib`; §8 rows "Inflated EMF, per page" and "of all pages".

use crate::bytes;
use crate::limits;
use crate::refusal::{Code, Refusal};
use crate::zlib;

/// Bytes of the strip header.
pub(crate) const HEADER_BYTES: usize = 28;
/// The zlib header of every page seen (MDI-FORMAT §2): deflate with the fastest-level flag.
const ZLIB_HEADER: [u8; 2] = [0x78, 0x01];

/// The page's turn, clockwise (field 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Turn {
    /// 0 degrees.
    None,
    /// 90 degrees clockwise.
    Quarter,
    /// 180 degrees.
    Half,
    /// 270 degrees clockwise.
    ThreeQuarters,
}

impl Turn {
    /// The turn in degrees, clockwise.
    #[must_use]
    pub fn degrees(self) -> u16 {
        match self {
            Turn::None => 0,
            Turn::Quarter => 90,
            Turn::Half => 180,
            Turn::ThreeQuarters => 270,
        }
    }
}

/// The checked strip header: the fields that are not constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripHeader {
    /// Field 3: the inflated length.
    pub length: u32,
    /// Field 4: 3 or 1 (a reader does not branch on it, MDI-FORMAT §2).
    pub flags: u32,
    /// Field 5: the turn.
    pub turn: Turn,
}

/// A vector page's strip, checked and inflated.
#[derive(Clone, PartialEq, Eq)]
pub struct Strip {
    header: StripHeader,
    emf: Vec<u8>,
}

impl Strip {
    /// The strip header.
    #[must_use]
    pub fn header(&self) -> StripHeader {
        self.header
    }

    /// The inflated EMF, exactly field 3's length.
    #[must_use]
    pub fn emf(&self) -> &[u8] {
        &self.emf
    }

    /// The inflated EMF, taken: so a caller hands it on (to the writer, which frees it once the
    /// page is walked, spec 0001 §8) without a copy.
    #[must_use]
    pub fn into_emf(self) -> Vec<u8> {
        self.emf
    }
}

impl std::fmt::Debug for Strip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Strip")
            .field("header", &self.header)
            .field("emf_bytes", &self.emf.len())
            .finish()
    }
}

/// Reads the seven fields: 1, 2, 6, 7 must be 2, 123, 0xFFFFFFFF, 0; 4 is 1 or 3; 5 is 0, 90, 180 or
/// 270; 3 is held to the page cap.
pub(crate) fn read_header(strip: &[u8]) -> Result<StripHeader, Refusal> {
    if strip.len() < HEADER_BYTES {
        return Err(Refusal::new(
            Code::StripHeader,
            format!("strip of {} bytes, under {HEADER_BYTES}", strip.len()),
        ));
    }
    let get = |i: u64| bytes::u32_at(strip, 4 * i).unwrap_or_default();
    for (i, want) in [(0, 2), (1, 123), (5, u32::MAX), (6, 0)] {
        if get(i) != want {
            return Err(Refusal::new(
                Code::StripHeader,
                format!("field {} = {:#x}, not {want:#x}", i + 1, get(i)),
            ));
        }
    }
    let flags = get(3);
    if flags != 1 && flags != 3 {
        return Err(Refusal::new(
            Code::StripHeader,
            format!("field 4 = {flags}, not 1 or 3"),
        ));
    }
    let turn = match get(4) {
        0 => Turn::None,
        90 => Turn::Quarter,
        180 => Turn::Half,
        270 => Turn::ThreeQuarters,
        t => {
            return Err(Refusal::new(
                Code::StripHeader,
                format!("field 5 = {t}, not 0, 90, 180 or 270"),
            ));
        }
    };
    let length = get(2);
    if u64::from(length) > limits::MAX_EMF_BYTES {
        return Err(Refusal::new(
            Code::TooLarge,
            format!(
                "inflated EMF of {length} bytes, at most {}",
                limits::MAX_EMF_BYTES
            ),
        ));
    }
    Ok(StripHeader {
        length,
        flags,
        turn,
    })
}

/// Checks the header and inflates the stream after it: one zlib stream that ends on the strip's
/// last byte and gives exactly field 3's bytes.
pub(crate) fn read(strip: &[u8]) -> Result<Strip, Refusal> {
    let header = read_header(strip)?;
    let packed = strip.get(HEADER_BYTES..).unwrap_or_default();
    let emf = inflate(packed, header.length as usize)?;
    Ok(Strip { header, emf })
}

/// `packed` as one zlib stream of exactly `length` bytes inflated and nothing after it. The output
/// never holds more than `length + 1` bytes (the one more shows a stream that is too long).
fn inflate(packed: &[u8], length: usize) -> Result<Vec<u8>, Refusal> {
    // The header form seen on every page (MDI-FORMAT §2, §5); another is refused with its value.
    if let Some(&[cmf, flg]) = packed.first_chunk::<2>()
        && [cmf, flg] != ZLIB_HEADER
    {
        return Err(Refusal::new(
            Code::Zlib,
            format!("zlib header {cmf:02x} {flg:02x}, not 78 01"),
        ));
    }
    zlib::inflate_exact(packed, length).map_err(|f| {
        Refusal::new(
            match f {
                zlib::Fault::Memory => Code::TooLarge,
                _ => Code::Zlib,
            },
            match f {
                zlib::Fault::Memory => format!("inflated EMF of {length} bytes"),
                zlib::Fault::Fails { made } => format!("stream fails after {made} bytes"),
                zlib::Fault::TooLong => format!("stream gives over {length} bytes, field 3"),
                zlib::Fault::Short { made } => {
                    format!("stream cut short after {made} bytes of {length}")
                }
                zlib::Fault::Length { made } => {
                    format!("stream gives {made} bytes, field 3 is {length}")
                }
                zlib::Fault::Trailing { extra } => format!("{extra} bytes after the stream's end"),
            },
        )
    })
}

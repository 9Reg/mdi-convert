//! A refused file (spec 0001 §7): a [`Code`] from the table, the page it was found on (when one is
//! known) and a `detail` naming the field and the value met. The detail never holds text out of the
//! file.

use std::fmt;

/// The `code` column of spec 0001 §7, one variant a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Code {
    /// First four bytes are not `EP*\0`.
    NotMdi,
    /// An IFD, a tag value, the chain, the strips or the tags a page needs are wrong.
    BadContainer,
    /// Tag 259 is not 34719, 34720, 34718 or 4.
    Compression,
    /// Tags 282, 283, 296 do not give a page size.
    PageSize,
    /// 34719: a field of the strip header.
    StripHeader,
    /// 34719: the zlib stream.
    Zlib,
    /// 34719: the inflated stream is not one EMF.
    NotEmf,
    /// 34720: the header.
    PtcHeader,
    /// 34720: bands, tiles, substreams.
    PtcLayout,
    /// 34720: the entropy coder.
    PtcCoder,
    /// 34718: token or header.
    BlcHeader,
    /// 34718: the coder.
    BlcCoder,
    /// `BLCT`: sections, ids, pointers, shapes.
    BlctSections,
    /// `BLCT`: tag 37680 missing, not OLE2, or without `DICT`.
    BlctDict,
    /// `BLCT`: a `BPGR` stream or a mark's box.
    BlctPositions,
    /// Code 4: tags 266 and 293.
    G4Tags,
    /// Code 4: the coder.
    G4Coder,
    /// A limit of spec 0001 §8 is exceeded.
    TooLarge,
}

impl Code {
    /// Every code, in the order of the table.
    pub const ALL: [Code; 18] = [
        Code::NotMdi,
        Code::BadContainer,
        Code::Compression,
        Code::PageSize,
        Code::StripHeader,
        Code::Zlib,
        Code::NotEmf,
        Code::PtcHeader,
        Code::PtcLayout,
        Code::PtcCoder,
        Code::BlcHeader,
        Code::BlcCoder,
        Code::BlctSections,
        Code::BlctDict,
        Code::BlctPositions,
        Code::G4Tags,
        Code::G4Coder,
        Code::TooLarge,
    ];

    /// The string of the table, as it is written in the report.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Code::NotMdi => "not-mdi",
            Code::BadContainer => "bad-container",
            Code::Compression => "compression",
            Code::PageSize => "page-size",
            Code::StripHeader => "strip-header",
            Code::Zlib => "zlib",
            Code::NotEmf => "not-emf",
            Code::PtcHeader => "ptc-header",
            Code::PtcLayout => "ptc-layout",
            Code::PtcCoder => "ptc-coder",
            Code::BlcHeader => "blc-header",
            Code::BlcCoder => "blc-coder",
            Code::BlctSections => "blct-sections",
            Code::BlctDict => "blct-dict",
            Code::BlctPositions => "blct-positions",
            Code::G4Tags => "g4-tags",
            Code::G4Coder => "g4-coder",
            Code::TooLarge => "too-large",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a file is refused: the code, the page and the field and value met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The row of the table.
    pub code: Code,
    /// The page the fault was found on, counted from 1 as in the report (spec 0001 §5);
    /// `None` for a fault of the file as a whole.
    pub page: Option<usize>,
    /// The field and the value met; for `compression` the number alone (spec 0001 §7).
    pub detail: String,
}

impl Refusal {
    /// A refusal of `code` with `detail`.
    #[must_use]
    pub fn new(code: Code, detail: impl Into<String>) -> Self {
        Refusal {
            code,
            page: None,
            detail: detail.into(),
        }
    }

    /// The same refusal, found on page `n` (counted from 1).
    #[must_use]
    pub fn with_page(mut self, n: usize) -> Self {
        self.page = Some(n);
        self
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.page {
            Some(n) => write!(f, "{} (page {n}): {}", self.code, self.detail),
            None => write!(f, "{}: {}", self.code, self.detail),
        }
    }
}

impl std::error::Error for Refusal {}

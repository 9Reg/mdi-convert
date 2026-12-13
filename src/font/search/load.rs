//! Loading the face the search chose (spec 0001 §3b, "A collection"; §8, "System and `--font-dir`
//! fonts"): only that face's tables are read, those 3d looks at, at most 64 MiB of them, and set in
//! a font of their own, which 3d's directory check, rebuild, check 1 and proof then take as any
//! other.

use std::path::Path;

use super::super::NotFound;
use super::super::face;
use super::super::sfnt::{LOOKED_AT, Origin, be16, be32};
use super::index::{Fault, Reader, face_offsets};

/// Why a face was not loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    /// 3d refuses it: the next candidate is tried.
    Refused(NotFound),
    /// The candidates' 4 GiB of §8 would be passed: the search stops.
    Budget,
}

impl From<Fault> for Load {
    fn from(fault: Fault) -> Load {
        match fault {
            Fault::Bad => Load::Refused(NotFound::Directory),
            Fault::Budget => Load::Budget,
        }
    }
}

/// A face's own font and its full name (name ID 4).
pub(super) struct Image {
    /// The face's directory as it came (version, table count and entries), each looked-at table's
    /// entry pointing at its bytes, laid after the directory; every other entry's offset and length
    /// 0, its tag kept. 3d's directory check reads it as it reads any font.
    pub(super) bytes: Vec<u8>,
    /// Name ID 4 of its `name` table, as [`face::full_name`] reads it.
    pub(super) full_name: Option<String>,
}

/// The font of face `index` of the file at `path`, every read charged to `spent` and held under
/// `cap` (§8: 4 GiB of candidates read).
pub(super) fn face(path: &Path, index: u32, spent: &mut u64, cap: u64) -> Result<Image, Load> {
    let mut reader = Reader::open(path).ok_or(Load::Refused(NotFound::Directory))?;
    let header = reader.read(0, 12, spent, cap)?;
    let offsets = face_offsets(&mut reader, &header, spent, cap).map_err(|fault| match fault {
        Fault::Bad => Load::Refused(NotFound::Collection),
        Fault::Budget => Load::Budget,
    })?;
    let off = *offsets
        .get(usize::try_from(index).map_err(|_| Load::Refused(NotFound::Collection))?)
        .ok_or(Load::Refused(NotFound::Collection))?;
    let top = reader.read(off, 12, spent, cap)?;
    let count = be16(&top, 4).ok_or(Load::Refused(NotFound::Directory))?;
    let dir_at = off
        .checked_add(12)
        .ok_or(Load::Refused(NotFound::Directory))?;
    let dir = reader.read(dir_at, 16 * u64::from(count), spent, cap)?;
    let places: Vec<Option<(u64, u64)>> = dir
        .as_chunks::<16>()
        .0
        .iter()
        .map(|entry| {
            let looked_at = entry
                .get(..4)
                .is_some_and(|t| LOOKED_AT.iter().any(|l| l == t));
            looked_at
                .then(|| be32(entry, 8).zip(be32(entry, 12)))
                .flatten()
                .map(|(o, l)| (u64::from(o), u64::from(l)))
        })
        .collect();
    // §8: 64 MiB a face's tables, counted before one is read.
    let total = places
        .iter()
        .flatten()
        .try_fold(0u64, |sum, (_, len)| sum.checked_add(*len))
        .filter(|&sum| sum <= Origin::File.max_table_bytes())
        .ok_or(Load::Refused(NotFound::TooLarge))?;
    let head_len = 12 + dir.len();
    let room = usize::try_from(total)
        .ok()
        .and_then(|t| t.checked_add(head_len)?.checked_add(4 * places.len()))
        .ok_or(Load::Refused(NotFound::TooLarge))?;
    let mut bytes = Vec::with_capacity(room);
    bytes.extend_from_slice(&top);
    bytes.extend_from_slice(&dir);
    let mut full_name = None;
    for (i, place) in places.into_iter().enumerate() {
        let (at, len) = match place {
            Some((table_at, len)) => {
                let table = reader.read(table_at, len, spent, cap)?;
                if full_name.is_none() && dir.get(16 * i..16 * i + 4) == Some(b"name") {
                    full_name = face::full_name(&table);
                }
                let at = bytes.len();
                bytes.extend_from_slice(&table);
                bytes.resize(bytes.len().next_multiple_of(4), 0);
                (at, table.len())
            }
            None => (0, 0),
        };
        let (at, len) = u32::try_from(at)
            .ok()
            .zip(u32::try_from(len).ok())
            .ok_or(Load::Refused(NotFound::TooLarge))?;
        let entry = 12 + 16 * i;
        bytes
            .get_mut(entry + 8..entry + 16)
            .ok_or(Load::Refused(NotFound::Directory))?
            .copy_from_slice(&[at.to_be_bytes(), len.to_be_bytes()].concat());
    }
    Ok(Image { bytes, full_name })
}

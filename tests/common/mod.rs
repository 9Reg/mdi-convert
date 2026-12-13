//! Builders for made-up files: a TIFF-like MDI with N pages and editable tags, and an OLE2 file.
//! No real bytes, no names: every number here is invented for the test.
#![allow(dead_code)]

/// One IFD entry: tag, type, count and the value's bytes.
#[derive(Clone)]
pub struct Entry {
    pub tag: u16,
    pub ty: u16,
    pub count: u32,
    pub data: Vec<u8>,
    /// The four bytes go into the entry as they are, whatever the type and count say.
    pub raw: bool,
}

impl Entry {
    pub fn short(tag: u16, v: u16) -> Entry {
        Entry {
            tag,
            ty: 3,
            count: 1,
            data: v.to_le_bytes().to_vec(),
            raw: false,
        }
    }
    pub fn shorts(tag: u16, v: &[u16]) -> Entry {
        let data = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        Entry {
            tag,
            ty: 3,
            count: v.len() as u32,
            data,
            raw: false,
        }
    }
    pub fn long(tag: u16, v: u32) -> Entry {
        Entry {
            tag,
            ty: 4,
            count: 1,
            data: v.to_le_bytes().to_vec(),
            raw: false,
        }
    }
    pub fn rational(tag: u16, n: u32, d: u32) -> Entry {
        let mut data = n.to_le_bytes().to_vec();
        data.extend(d.to_le_bytes());
        Entry {
            tag,
            ty: 5,
            count: 1,
            data,
            raw: false,
        }
    }
    pub fn bytes(tag: u16, ty: u16, data: &[u8]) -> Entry {
        Entry {
            tag,
            ty,
            count: data.len() as u32,
            data: data.to_vec(),
            raw: false,
        }
    }
    /// Marks the tag as one the builder must leave out (it adds 273 and 279 itself otherwise).
    pub fn omit(tag: u16) -> Entry {
        Entry {
            tag,
            ty: 0xFFFF,
            count: 0,
            data: Vec::new(),
            raw: true,
        }
    }
    pub fn raw(tag: u16, ty: u16, count: u32, four: [u8; 4]) -> Entry {
        Entry {
            tag,
            ty,
            count,
            data: four.to_vec(),
            raw: true,
        }
    }
}

/// A page: its tags (in the order given; a tag may be there twice) and its strip.
#[derive(Clone)]
pub struct PageSpec {
    pub entries: Vec<Entry>,
    pub strip: Vec<u8>,
}

impl PageSpec {
    /// A valid page of tag 259 = `code`, `w` x `h` pixels, 300 dpi, a strip of `strip_len` bytes.
    pub fn new(code: u32, w: u32, h: u32, strip_len: usize) -> PageSpec {
        let (bits, samples, photo): (&[u16], u16, u16) = match code {
            34719 | 34720 => (&[8, 8, 8], 3, 2),
            34718 => (&[1], 1, 1),
            _ => (&[1], 1, 0),
        };
        PageSpec {
            entries: vec![
                Entry::long(254, 0),
                Entry::long(256, w),
                Entry::long(257, h),
                Entry::shorts(258, bits),
                Entry::short(259, code as u16),
                Entry::short(262, photo),
                Entry::short(277, samples),
                Entry::long(278, h),
                Entry::rational(282, 300, 1),
                Entry::rational(283, 300, 1),
                Entry::short(296, 2),
            ],
            strip: (0..strip_len).map(|i| (i % 251) as u8).collect(),
        }
    }
    /// 259 given as a short (for 34718 and up the value does not fit; `code` is a long then).
    pub fn code(code: u32) -> Entry {
        if code > 0xFFFF {
            Entry::long(259, code)
        } else {
            Entry::short(259, code as u16)
        }
    }
    /// The page at `x` dpi across and `y` down (tags 282 and 283), in place of [`PageSpec::new`]'s
    /// 300 x 300.
    pub fn dpi(self, x: u32, y: u32) -> PageSpec {
        self.set(Entry::rational(282, x, 1))
            .set(Entry::rational(283, y, 1))
    }
    /// Replaces the first entry of the tag, or adds it.
    pub fn set(mut self, e: Entry) -> PageSpec {
        match self.entries.iter_mut().find(|x| x.tag == e.tag) {
            Some(x) => *x = e,
            None => self.entries.push(e),
        }
        self
    }
    pub fn add(mut self, e: Entry) -> PageSpec {
        self.entries.push(e);
        self
    }
    pub fn remove(mut self, tag: u16) -> PageSpec {
        self.entries.retain(|x| x.tag != tag);
        self
    }
}

/// Where the builder put things, for tests that patch bytes.
pub struct Built {
    pub bytes: Vec<u8>,
    pub ifd_offsets: Vec<usize>,
    pub strip_offsets: Vec<usize>,
}

/// Lays out `EP*\0`, then for each page its strip, its out-of-line values and its IFD, the IFDs
/// chained forward. Tags 273 and 279 are added from the strip unless the page sets them.
pub fn build_tiff(pages: &[PageSpec]) -> Built {
    let mut out = vec![b'E', b'P', b'*', 0, 0, 0, 0, 0];
    let mut ifds = Vec::new();
    let mut strips = Vec::new();
    let mut next_at = Vec::new();
    for p in pages {
        let strip_off = out.len();
        strips.push(strip_off);
        out.extend(&p.strip);
        if out.len() % 2 == 1 {
            out.push(0);
        }
        let mut entries = p.entries.clone();
        if !entries.iter().any(|e| e.tag == 273) {
            entries.push(Entry::long(273, strip_off as u32));
        }
        if !entries.iter().any(|e| e.tag == 279) {
            entries.push(Entry::long(279, p.strip.len() as u32));
        }
        entries.retain(|e| e.ty != 0xFFFF);
        entries.sort_by_key(|e| e.tag);
        let mut fields = Vec::new();
        for e in &entries {
            let mut four = [0u8; 4];
            if e.raw || e.data.len() <= 4 {
                for (d, s) in four.iter_mut().zip(&e.data) {
                    *d = *s;
                }
            } else {
                four = (out.len() as u32).to_le_bytes();
                out.extend(&e.data);
                if out.len() % 2 == 1 {
                    out.push(0);
                }
            }
            fields.push((e, four));
        }
        let ifd = out.len();
        ifds.push(ifd);
        out.extend((entries.len() as u16).to_le_bytes());
        for (e, four) in fields {
            out.extend(e.tag.to_le_bytes());
            out.extend(e.ty.to_le_bytes());
            out.extend(e.count.to_le_bytes());
            out.extend(four);
        }
        next_at.push(out.len());
        out.extend([0u8; 4]);
    }
    if let Some(&first) = ifds.first() {
        out[4..8].copy_from_slice(&(first as u32).to_le_bytes());
    }
    for (i, &at) in next_at.iter().enumerate() {
        if let Some(&n) = ifds.get(i + 1) {
            out[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
        }
    }
    Built {
        bytes: out,
        ifd_offsets: ifds,
        strip_offsets: strips,
    }
}

/// Offset of the entry of `tag` in the IFD at `ifd`, for patching.
pub fn entry_at(bytes: &[u8], ifd: usize, tag: u16) -> usize {
    let n = u16::from_le_bytes([bytes[ifd], bytes[ifd + 1]]) as usize;
    (0..n)
        .map(|i| ifd + 2 + 12 * i)
        .find(|&o| u16::from_le_bytes([bytes[o], bytes[o + 1]]) == tag)
        .expect("tag in the made-up IFD")
}

pub fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

// ---------------------------------------------------------------- OLE2

/// A made-up compound file (version 3): FAT sectors, directory, mini FAT, mini stream, big streams.
pub struct Cfb {
    pub bytes: Vec<u8>,
    pub fat_sectors: u32,
    pub dir_sector: u32,
    pub minifat_sector: u32,
    pub ministream_sector: u32,
    /// Per stream given: its start (a sector, or a mini sector when the stream is under 4096).
    pub starts: Vec<u32>,
}

pub const END: u32 = 0xFFFF_FFFE;
pub const FREE: u32 = 0xFFFF_FFFF;

pub fn sector_off(i: u32) -> usize {
    (i as usize + 1) * 512
}

fn utf16(name: &str) -> Vec<u8> {
    name.encode_utf16()
        .flat_map(|c| c.to_le_bytes())
        .chain([0, 0])
        .collect()
}

/// Builds a file holding `streams` (name, bytes), each a type 2 entry; those under 4096 bytes in
/// the mini stream.
pub fn build_cfb(streams: &[(&str, Vec<u8>)]) -> Cfb {
    let small: Vec<usize> = (0..streams.len())
        .filter(|&i| !streams[i].1.is_empty() && streams[i].1.len() < 4096)
        .collect();
    let big: Vec<usize> = (0..streams.len())
        .filter(|&i| streams[i].1.len() >= 4096)
        .collect();
    let dir_entries = streams.len() + 1;
    let dir_sectors = dir_entries.div_ceil(4);
    let mini_total: usize = small.iter().map(|&i| streams[i].1.len().div_ceil(64)).sum();
    let minifat_sectors = mini_total.div_ceil(128);
    let ministream_sectors = (mini_total * 64).div_ceil(512);
    let big_sectors: usize = big.iter().map(|&i| streams[i].1.len().div_ceil(512)).sum();
    let rest = dir_sectors + minifat_sectors + ministream_sectors + big_sectors;
    let mut f = 1usize;
    while f * 128 < f + rest {
        f += 1;
    }
    let total = f + rest;
    let dir_s = f;
    let minifat_s = dir_s + dir_sectors;
    let ministream_s = minifat_s + minifat_sectors;
    let big_s = ministream_s + ministream_sectors;

    let mut fat = vec![FREE; f * 128];
    for s in fat.iter_mut().take(f) {
        *s = 0xFFFF_FFFD;
    }
    let chain = |fat: &mut Vec<u32>, start: usize, n: usize| {
        for k in 0..n {
            fat[start + k] = if k + 1 == n {
                END
            } else {
                (start + k + 1) as u32
            };
        }
    };
    chain(&mut fat, dir_s, dir_sectors);
    chain(&mut fat, minifat_s, minifat_sectors);
    chain(&mut fat, ministream_s, ministream_sectors);
    let mut starts = vec![0u32; streams.len()];
    let mut next_big = big_s;
    let mut big_bytes = Vec::new();
    for &i in &big {
        let n = streams[i].1.len().div_ceil(512);
        starts[i] = next_big as u32;
        chain(&mut fat, next_big, n);
        next_big += n;
        big_bytes.extend(&streams[i].1);
        big_bytes.resize(big_bytes.len().div_ceil(512) * 512, 0);
    }
    let mut minifat = vec![FREE; minifat_sectors * 128];
    let mut mini_bytes = Vec::new();
    let mut next_mini = 0usize;
    for &i in &small {
        let n = streams[i].1.len().div_ceil(64);
        starts[i] = next_mini as u32;
        for k in 0..n {
            minifat[next_mini + k] = if k + 1 == n {
                END
            } else {
                (next_mini + k + 1) as u32
            };
        }
        next_mini += n;
        mini_bytes.extend(&streams[i].1);
        mini_bytes.resize(mini_bytes.len().div_ceil(64) * 64, 0);
    }
    for (i, (_, d)) in streams.iter().enumerate() {
        if d.is_empty() {
            starts[i] = END;
        }
    }

    let mut dir = Vec::new();
    let mut entry = |name: &str, ty: u8, start: u32, size: u32| {
        let mut e = vec![0u8; 128];
        let n = utf16(name);
        e[..n.len()].copy_from_slice(&n);
        e[64..66].copy_from_slice(&(n.len() as u16).to_le_bytes());
        e[66] = ty;
        e[68..80].copy_from_slice(&[0xFF; 12]);
        e[116..120].copy_from_slice(&start.to_le_bytes());
        e[120..124].copy_from_slice(&size.to_le_bytes());
        dir.extend(e);
    };
    let root_start = if mini_total == 0 {
        END
    } else {
        ministream_s as u32
    };
    entry("Root Entry", 5, root_start, (mini_total * 64) as u32);
    for (i, (name, d)) in streams.iter().enumerate() {
        entry(name, 2, starts[i], d.len() as u32);
    }
    while dir.len() < dir_sectors * 512 {
        let mut e = vec![0u8; 128];
        e[68..80].copy_from_slice(&[0xFF; 12]);
        dir.extend(e);
    }

    let mut out = vec![0u8; 512];
    out[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    put_u16(&mut out, 24, 0x3e);
    put_u16(&mut out, 26, 3);
    put_u16(&mut out, 28, 0xFFFE);
    put_u16(&mut out, 30, 9);
    put_u16(&mut out, 32, 6);
    put_u32(&mut out, 44, f as u32);
    put_u32(&mut out, 48, dir_s as u32);
    put_u32(&mut out, 56, 4096);
    put_u32(
        &mut out,
        60,
        if minifat_sectors == 0 {
            END
        } else {
            minifat_s as u32
        },
    );
    put_u32(&mut out, 64, minifat_sectors as u32);
    put_u32(&mut out, 68, END);
    for k in 0..109 {
        put_u32(&mut out, 76 + 4 * k, if k < f { k as u32 } else { FREE });
    }
    out.extend(fat.iter().flat_map(|x| x.to_le_bytes()));
    out.extend(dir);
    out.extend(minifat.iter().flat_map(|x| x.to_le_bytes()));
    mini_bytes.resize(ministream_sectors * 512, 0);
    out.extend(mini_bytes);
    out.extend(big_bytes);
    assert_eq!(out.len(), (total + 1) * 512);
    Cfb {
        bytes: out,
        fat_sectors: f as u32,
        dir_sector: dir_s as u32,
        minifat_sector: minifat_s as u32,
        ministream_sector: ministream_s as u32,
        starts,
    }
}

/// The first six bytes of the `DICT` stream.
pub const DICT_HEAD: [u8; 6] = [0x96, 0x00, b'D', b'I', b'C', b'T'];

/// A stream starting with `DICT` and `n` bytes in all.
pub fn dict_stream(n: usize) -> Vec<u8> {
    let mut v = DICT_HEAD.to_vec();
    v.extend((6..n).map(|i| (i % 200) as u8));
    v
}

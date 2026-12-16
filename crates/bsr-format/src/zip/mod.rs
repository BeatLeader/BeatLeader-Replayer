//! [`ZipStream`] walks the local headers as the bytes arrive: an entry is ready the moment its last byte is in. What
//! cannot stream (a stored entry with a descriptor, a bad local header, data before the first header) switches to
//! buffering, and [`ZipStream::finish`] reads the rest through the central directory.

mod stream;
#[cfg(test)]
mod tests;
mod write;

use std::fmt;

use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

pub use stream::ZipStream;
pub use write::stored_zip;

const LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIG: u32 = 0x0201_4b50;
const END_OF_CENTRAL_SIG: u32 = 0x0605_4b50;
const ZIP64_END_OF_CENTRAL_SIG: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
const DATA_DESCRIPTOR_SIG: u32 = 0x0807_4b50;

const METHOD_STORED: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

const FLAG_ENCRYPTED: u16 = 1 << 0;
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;

const INFLATE_WINDOW: usize = 64 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct ZipEntry {
    /// As stored ('/' separators).
    pub name: String,
    pub data: Vec<u8>,
    /// A mismatch is reported, not an error (JSZip does not check by default).
    pub crc_ok: bool,
}

impl fmt::Debug for ZipEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZipEntry")
            .field("name", &self.name)
            .field("len", &self.data.len())
            .field("crc_ok", &self.crc_ok)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZipError {
    NotAZip,
    Truncated(String),
    Inflate(String),
    UnexpectedEnd,
    TooLarge(String),
}

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZipError::NotAZip => write!(f, "not a zip archive (no end of central directory)"),
            ZipError::Truncated(what) => write!(f, "zip truncated: {what}"),
            ZipError::Inflate(name) => write!(f, "corrupt deflate data in {name}"),
            ZipError::TooLarge(name) => write!(f, "{name} is too large"),
            ZipError::UnexpectedEnd => write!(f, "zip ended inside an entry"),
        }
    }
}

impl std::error::Error for ZipError {}

// wasm keeps the 1 KB table: slice-by-16's 16 KB would ship in every module
#[cfg(target_arch = "wasm32")]
type CrcTable = crc::Table<1>;
#[cfg(not(target_arch = "wasm32"))]
type CrcTable = crc::Table<16>;

static CRC32: crc::Crc<u32, CrcTable> = crc::Crc::<u32, CrcTable>::new(&crc::CRC_32_ISO_HDLC);

/// The CRC-32 of `data` continuing `crc` (0 to start).
pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut digest = CRC32.digest_with_initial((!crc).reverse_bits());
    digest.update(data);
    digest.finalize()
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// UTF-8 (what every map tool writes); other bytes decoded lossily.
fn entry_name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn is_directory(name: &str) -> bool {
    name.ends_with('/')
}

/// ZIP64 extra field: the 64-bit values of the 32-bit fields that are 0xFFFFFFFF (uncompressed size, compressed size,
/// local header offset).
fn zip64_extra(
    extra: &[u8],
    usize32: u32,
    csize32: u32,
    offset32: Option<u32>,
) -> (Option<u64>, Option<u64>, Option<u64>) {
    let mut i = 0;
    while i + 4 <= extra.len() {
        let id = u16_at(extra, i);
        let len = u16_at(extra, i + 2) as usize;
        let body = &extra[i + 4..(i + 4 + len).min(extra.len())];
        if id == 0x0001 {
            let mut at = 0;
            let mut next = |wanted: bool| -> Option<u64> {
                if wanted && at + 8 <= body.len() {
                    let v = u64_at(body, at);
                    at += 8;
                    Some(v)
                } else {
                    None
                }
            };
            let u = next(usize32 == u32::MAX);
            let c = next(csize32 == u32::MAX);
            let o = next(offset32 == Some(u32::MAX));
            return (u, c, o);
        }
        i += 4 + len;
    }
    (None, None, None)
}

struct CentralEntry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
}

struct CentralDirectory {
    entries: Vec<CentralEntry>,
    /// Bytes in front of the archive proper (self-extracting stubs): maps directory offsets into the buffer.
    prefix: i64,
}

fn find_end_of_central(buf: &[u8]) -> Option<usize> {
    if buf.len() < 22 {
        return None;
    }
    // 22 bytes plus a comment of at most 65535 bytes
    let lowest = buf.len().saturating_sub(22 + 0xFFFF);
    let mut at = buf.len() - 22;
    loop {
        if u32_at(buf, at) == END_OF_CENTRAL_SIG {
            return Some(at);
        }
        if at == lowest {
            return None;
        }
        at -= 1;
    }
}

fn read_central_directory(buf: &[u8]) -> Result<CentralDirectory, ZipError> {
    let eocd = find_end_of_central(buf).ok_or(ZipError::NotAZip)?;
    let mut count = u16_at(buf, eocd + 10) as u64;
    let mut cd_size = u32_at(buf, eocd + 12) as u64;
    let mut cd_offset = u32_at(buf, eocd + 16) as u64;
    let mut record_at = eocd as u64;
    // the ZIP64 locator sits right before the classic record
    if eocd >= 20 && u32_at(buf, eocd - 20) == ZIP64_LOCATOR_SIG {
        let zip64_at = u64_at(buf, eocd - 20 + 8) as usize;
        if zip64_at + 56 <= buf.len() && u32_at(buf, zip64_at) == ZIP64_END_OF_CENTRAL_SIG {
            count = u64_at(buf, zip64_at + 32);
            cd_size = u64_at(buf, zip64_at + 40);
            cd_offset = u64_at(buf, zip64_at + 48);
            record_at = zip64_at as u64;
        }
    }
    let prefix = record_at as i64 - (cd_offset + cd_size) as i64;
    let start = cd_offset as i64 + prefix;
    if start < 0 || (start as u64 + cd_size) as usize > buf.len() {
        return Err(ZipError::Truncated(
            "central directory outside the data".into(),
        ));
    }
    let mut at = start as usize;
    let mut entries = Vec::with_capacity(count.min(65536) as usize);
    for _ in 0..count {
        if at + 46 > buf.len() || u32_at(buf, at) != CENTRAL_HEADER_SIG {
            return Err(ZipError::Truncated("central directory entry".into()));
        }
        let flags = u16_at(buf, at + 8);
        let method = u16_at(buf, at + 10);
        let crc = u32_at(buf, at + 16);
        let csize32 = u32_at(buf, at + 20);
        let usize32 = u32_at(buf, at + 24);
        let name_len = u16_at(buf, at + 28) as usize;
        let extra_len = u16_at(buf, at + 30) as usize;
        let comment_len = u16_at(buf, at + 32) as usize;
        let offset32 = u32_at(buf, at + 42);
        let end = at + 46 + name_len + extra_len + comment_len;
        if end > buf.len() {
            return Err(ZipError::Truncated("central directory entry".into()));
        }
        let name = entry_name(&buf[at + 46..at + 46 + name_len]);
        let extra = &buf[at + 46 + name_len..at + 46 + name_len + extra_len];
        let (u64s, c64, o64) = zip64_extra(extra, usize32, csize32, Some(offset32));
        entries.push(CentralEntry {
            name,
            flags,
            method,
            crc,
            compressed_size: c64.unwrap_or(csize32 as u64),
            uncompressed_size: u64s.unwrap_or(usize32 as u64),
            local_offset: o64.unwrap_or(offset32 as u64),
        });
        at = end;
    }
    Ok(CentralDirectory { entries, prefix })
}

fn extract_central(
    buf: &[u8],
    base: u64,
    prefix: i64,
    e: &CentralEntry,
) -> Result<Option<ZipEntry>, ZipError> {
    extract_limited(buf, base, prefix, e, usize::MAX)
}

pub fn read_zip_entry(buf: &[u8], name: &str, limit: usize) -> Result<Option<ZipEntry>, ZipError> {
    let cd = read_central_directory(buf)?;
    let Some(e) = cd
        .entries
        .iter()
        .find(|e| e.name == name && e.flags & FLAG_ENCRYPTED == 0)
    else {
        return Ok(None);
    };
    if e.uncompressed_size > limit as u64 {
        return Err(ZipError::TooLarge(e.name.clone()));
    }
    extract_limited(buf, 0, cd.prefix, e, limit)
}

fn extract_limited(
    buf: &[u8],
    base: u64,
    prefix: i64,
    e: &CentralEntry,
    limit: usize,
) -> Result<Option<ZipEntry>, ZipError> {
    let local = e.local_offset as i64 + prefix - base as i64;
    if local < 0
        || local as usize + 30 > buf.len()
        || u32_at(buf, local as usize) != LOCAL_HEADER_SIG
    {
        return Err(ZipError::Truncated(format!("local header of {}", e.name)));
    }
    let local = local as usize;
    let data_at = local + 30 + u16_at(buf, local + 26) as usize + u16_at(buf, local + 28) as usize;
    let data_end = data_at as u64 + e.compressed_size;
    if data_end > buf.len() as u64 {
        return Err(ZipError::Truncated(format!("data of {}", e.name)));
    }
    let compressed = &buf[data_at..data_end as usize];
    let data = match e.method {
        METHOD_STORED => compressed.to_vec(),
        METHOD_DEFLATE => inflate_whole(compressed, e.uncompressed_size as usize, limit)
            .ok_or_else(|| ZipError::Inflate(e.name.clone()))?,
        _ => return Ok(None),
    };
    if data.len() > limit {
        return Err(ZipError::TooLarge(e.name.clone()));
    }
    let crc_ok = crc32_update(0, &data) == e.crc;
    Ok(Some(ZipEntry {
        name: e.name.clone(),
        data,
        crc_ok,
    }))
}

fn inflate_whole(compressed: &[u8], size: usize, limit: usize) -> Option<Vec<u8>> {
    // one call when the directory's size is right
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut out = vec![0u8; size];
    let r = inflate(&mut state, compressed, &mut out, MZFlush::Finish);
    if r.status == Ok(MZStatus::StreamEnd) && r.bytes_written == size {
        return Some(out);
    }
    miniz_oxide::inflate::decompress_to_vec_with_limit(compressed, limit).ok()
}

pub fn read_zip(buf: &[u8]) -> Result<Vec<ZipEntry>, ZipError> {
    let cd = read_central_directory(buf)?;
    let mut entries = Vec::with_capacity(cd.entries.len());
    for e in &cd.entries {
        if is_directory(&e.name) || e.flags & FLAG_ENCRYPTED != 0 {
            continue;
        }
        if let Some(entry) = extract_central(buf, 0, cd.prefix, e)? {
            entries.push(entry);
        }
    }
    Ok(entries)
}

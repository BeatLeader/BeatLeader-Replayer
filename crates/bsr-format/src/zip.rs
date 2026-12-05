//! Zip archives, whole ([`read_zip`], through the central directory) or streamed.
//!
//! [`ZipStream`] walks the local headers as the bytes arrive, so an entry is ready the moment its last byte is in
//! (Info.dat and the difficulties usually sit before the song). Deflate ends by itself, so entries with a trailing
//! data descriptor stream too. What cannot stream (a stored entry with a descriptor, a bad local header, data before
//! the first header) switches to buffering, and [`ZipStream::finish`] reads the rest through the central directory.
//! Directory entries are not listed.

use std::fmt;

use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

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

/// Inflate output window per call of the streaming path.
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
        f.debug_struct("ZipEntry").field("name", &self.name).field("len", &self.data.len()).field("crc_ok", &self.crc_ok).finish()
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
fn zip64_extra(extra: &[u8], usize32: u32, csize32: u32, offset32: Option<u32>) -> (Option<u64>, Option<u64>, Option<u64>) {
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

/// CRC-32 (IEEE) slice-by-8 tables.
const fn crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut s = 1;
        while s < 8 {
            let prev = t[s - 1][i];
            t[s][i] = (prev >> 8) ^ t[0][(prev & 0xFF) as usize];
            s += 1;
        }
        i += 1;
    }
    t
}

static CRC_TABLES: [[u32; 256]; 8] = crc_tables();

/// Running CRC-32 (start with 0).
pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let t = &CRC_TABLES;
    let mut c = !crc;
    let mut chunks = data.chunks_exact(8);
    for ch in &mut chunks {
        let lo = u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]) ^ c;
        let hi = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
        c = t[7][(lo & 0xFF) as usize]
            ^ t[6][((lo >> 8) & 0xFF) as usize]
            ^ t[5][((lo >> 16) & 0xFF) as usize]
            ^ t[4][(lo >> 24) as usize]
            ^ t[3][(hi & 0xFF) as usize]
            ^ t[2][((hi >> 8) & 0xFF) as usize]
            ^ t[1][((hi >> 16) & 0xFF) as usize]
            ^ t[0][(hi >> 24) as usize];
    }
    for &b in chunks.remainder() {
        c = t[0][((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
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
        return Err(ZipError::Truncated("central directory outside the data".into()));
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

/// `buf` starts at archive offset `base`. None for an unsupported method.
fn extract_central(buf: &[u8], base: u64, prefix: i64, e: &CentralEntry) -> Result<Option<ZipEntry>, ZipError> {
    extract_limited(buf, base, prefix, e, usize::MAX)
}

/// The entry named exactly `name`, inflated to at most `limit` bytes. None when it is absent, encrypted or uses an
/// unsupported method.
pub fn read_zip_entry(buf: &[u8], name: &str, limit: usize) -> Result<Option<ZipEntry>, ZipError> {
    let cd = read_central_directory(buf)?;
    let Some(e) = cd.entries.iter().find(|e| e.name == name && e.flags & FLAG_ENCRYPTED == 0) else { return Ok(None) };
    if e.uncompressed_size > limit as u64 {
        return Err(ZipError::TooLarge(e.name.clone()));
    }
    extract_limited(buf, 0, cd.prefix, e, limit)
}

fn extract_limited(buf: &[u8], base: u64, prefix: i64, e: &CentralEntry, limit: usize) -> Result<Option<ZipEntry>, ZipError> {
    let local = e.local_offset as i64 + prefix - base as i64;
    if local < 0 || local as usize + 30 > buf.len() || u32_at(buf, local as usize) != LOCAL_HEADER_SIG {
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
        METHOD_DEFLATE => inflate_whole(compressed, e.uncompressed_size as usize, limit).ok_or_else(|| ZipError::Inflate(e.name.clone()))?,
        _ => return Ok(None),
    };
    if data.len() > limit {
        return Err(ZipError::TooLarge(e.name.clone()));
    }
    let crc_ok = crc32_update(0, &data) == e.crc;
    Ok(Some(ZipEntry { name: e.name.clone(), data, crc_ok }))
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

/// Skips encrypted entries and unsupported methods.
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

enum Body {
    Stored { remaining: u64 },
    Deflate { state: Box<InflateState>, consumed: u64 },
    Skip { remaining: u64 },
}

struct Current {
    name: String,
    flags: u16,
    crc: u32,
    compressed_size: u64,
    zip64: bool,
    data: Vec<u8>,
    crc_running: u32,
    body: Body,
    /// Encrypted or an unknown method: skipped, nothing emitted.
    unsupported: bool,
}

enum State {
    /// Expecting a local file header (or the central directory, which ends the entries).
    Header,
    Body(Box<Current>),
    /// After a deflate entry with a data descriptor (optional signature, CRC, sizes).
    Descriptor(Box<Current>),
    /// In the central directory: nothing more to stream.
    Done,
    /// Streaming gave up: everything from here is kept for `finish`.
    Buffering,
}

/// Push the archive's bytes in order; completed entries queue up for [`take_entries`](ZipStream::take_entries).
pub struct ZipStream {
    pending: Vec<u8>,
    /// Consumed prefix of `pending`.
    pos: usize,
    /// Archive offset of `pending[0]`.
    offset: u64,
    state: State,
    ready: std::collections::VecDeque<ZipEntry>,
    /// Archive offsets of the local headers already handled, which `finish`'s directory pass leaves out.
    handled: Vec<u64>,
    entry_count: usize,
    scratch: Vec<u8>,
}

impl Default for ZipStream {
    fn default() -> Self {
        Self::new()
    }
}

impl ZipStream {
    pub fn new() -> ZipStream {
        ZipStream {
            pending: Vec::new(),
            pos: 0,
            offset: 0,
            state: State::Header,
            ready: Default::default(),
            handled: Vec::new(),
            entry_count: 0,
            scratch: Vec::new(),
        }
    }

    /// Returns how many entries are ready to be taken.
    pub fn push(&mut self, bytes: &[u8]) -> Result<usize, ZipError> {
        self.pending.extend_from_slice(bytes);
        self.process()?;
        self.compact();
        Ok(self.ready.len())
    }

    pub fn take_entries(&mut self) -> Vec<ZipEntry> {
        self.ready.drain(..).collect()
    }

    /// The entry being inflated and its data so far (a song can start decoding from that prefix). None between
    /// entries, for skipped entries and once streaming gave up.
    pub fn current_entry(&self) -> Option<(&str, &[u8])> {
        match &self.state {
            State::Body(c) | State::Descriptor(c) if !c.unsupported => Some((&c.name, &c.data)),
            _ => None,
        }
    }

    pub fn is_buffering(&self) -> bool {
        matches!(self.state, State::Buffering)
    }

    /// The entries not taken yet plus, when streaming gave up, the rest read through the central directory.
    pub fn finish(mut self) -> Result<Vec<ZipEntry>, ZipError> {
        match std::mem::replace(&mut self.state, State::Done) {
            State::Done => {}
            // the local headers ended without a central directory: a truncated download
            State::Header if self.entry_count > 0 => return Err(ZipError::UnexpectedEnd),
            // streaming gave up or never started
            State::Buffering | State::Header => {
                let buf = std::mem::take(&mut self.pending);
                let base = self.offset;
                self.finish_from_central(&buf, base)?;
            }
            State::Body(_) | State::Descriptor(_) => return Err(ZipError::UnexpectedEnd),
        }
        Ok(self.ready.drain(..).collect())
    }

    fn finish_from_central(&mut self, buf: &[u8], base: u64) -> Result<(), ZipError> {
        // the prefix is in `buf` coordinates, + base = stream
        let cd = read_central_directory(buf)?;
        let prefix = cd.prefix + base as i64;
        for e in &cd.entries {
            let local = (e.local_offset as i64 + prefix) as u64;
            if self.handled.contains(&local) || is_directory(&e.name) || e.flags & FLAG_ENCRYPTED != 0 {
                continue;
            }
            if local < base {
                return Err(ZipError::Truncated(format!("{} starts before the buffered data", e.name)));
            }
            if let Some(entry) = extract_central(buf, base, prefix, e)? {
                self.entry_count += 1;
                self.ready.push_back(entry);
            }
        }
        Ok(())
    }

    fn compact(&mut self) {
        if matches!(self.state, State::Buffering) {
            return;
        }
        if self.pos > 0 && (self.pos == self.pending.len() || self.pos >= 64 * 1024) {
            self.pending.drain(..self.pos);
            self.offset += self.pos as u64;
            self.pos = 0;
        }
    }

    fn available(&self) -> &[u8] {
        &self.pending[self.pos..]
    }

    fn start_buffering(&mut self) {
        self.pending.drain(..self.pos);
        self.offset += self.pos as u64;
        self.pos = 0;
        self.state = State::Buffering;
    }

    fn process(&mut self) -> Result<(), ZipError> {
        loop {
            match std::mem::replace(&mut self.state, State::Done) {
                State::Header => {
                    let avail = self.available();
                    if avail.len() < 4 {
                        self.state = State::Header;
                        return Ok(());
                    }
                    match u32_at(avail, 0) {
                        LOCAL_HEADER_SIG => {
                            if avail.len() < 30 {
                                self.state = State::Header;
                                return Ok(());
                            }
                            let header_len = 30 + u16_at(avail, 26) as usize + u16_at(avail, 28) as usize;
                            if avail.len() < header_len {
                                self.state = State::Header;
                                return Ok(());
                            }
                            match self.begin_entry(header_len) {
                                Some(current) => {
                                    self.pos += header_len;
                                    self.state = State::Body(current);
                                }
                                None => {
                                    self.start_buffering();
                                    return Ok(());
                                }
                            }
                        }
                        CENTRAL_HEADER_SIG | END_OF_CENTRAL_SIG | ZIP64_END_OF_CENTRAL_SIG => {
                            self.state = State::Done;
                        }
                        _ => {
                            self.start_buffering();
                            return Ok(());
                        }
                    }
                }
                State::Body(mut current) => {
                    let done = self.feed_body(&mut current)?;
                    if !done {
                        self.state = State::Body(current);
                        return Ok(());
                    }
                    if current.flags & FLAG_DATA_DESCRIPTOR != 0 {
                        self.state = State::Descriptor(current);
                    } else {
                        self.complete(*current, None);
                        self.state = State::Header;
                    }
                }
                State::Descriptor(current) => {
                    let avail = self.available();
                    let signed = avail.len() >= 4 && u32_at(avail, 0) == DATA_DESCRIPTOR_SIG;
                    let at = if signed { 4 } else { 0 };
                    // an unsigned descriptor's CRC can look like the signature: the sizes decide
                    let wide = current.zip64;
                    let need = at + 4 + if wide { 16 } else { 8 };
                    if avail.len() < need {
                        self.state = State::Descriptor(current);
                        return Ok(());
                    }
                    let crc = u32_at(avail, at);
                    let consumed = match &current.body {
                        Body::Deflate { consumed, .. } => *consumed,
                        _ => current.compressed_size,
                    };
                    let csize = if wide { u64_at(avail, at + 4) } else { u32_at(avail, at + 4) as u64 };
                    let usize_ = if wide { u64_at(avail, at + 12) } else { u32_at(avail, at + 8) as u64 };
                    let matches = csize == consumed && usize_ == current.data.len() as u64;
                    if !matches && signed {
                        let need0 = 4 + if wide { 16 } else { 8 };
                        let crc0 = u32_at(avail, 0);
                        let c0 = if wide { u64_at(avail, 4) } else { u32_at(avail, 4) as u64 };
                        let u0 = if wide { u64_at(avail, 12) } else { u32_at(avail, 8) as u64 };
                        if c0 == consumed && u0 == current.data.len() as u64 {
                            self.pos += need0;
                            self.complete(*current, Some(crc0));
                            self.state = State::Header;
                            continue;
                        }
                    }
                    self.pos += need;
                    self.complete(*current, Some(crc));
                    self.state = State::Header;
                }
                State::Done => {
                    // directory and trailer: dropped as they come
                    self.pos = self.pending.len();
                    self.state = State::Done;
                    return Ok(());
                }
                State::Buffering => {
                    self.pos = 0;
                    self.state = State::Buffering;
                    return Ok(());
                }
            }
        }
    }

    /// The local header at `pos`; None: the entry cannot stream.
    fn begin_entry(&mut self, header_len: usize) -> Option<Box<Current>> {
        let h = &self.pending[self.pos..self.pos + header_len];
        let flags = u16_at(h, 6);
        let method = u16_at(h, 8);
        let crc = u32_at(h, 14);
        let csize32 = u32_at(h, 18);
        let usize32 = u32_at(h, 22);
        let name_len = u16_at(h, 26) as usize;
        let name = entry_name(&h[30..30 + name_len]);
        let extra = &h[30 + name_len..];
        let (u64s, c64, _) = zip64_extra(extra, usize32, csize32, None);
        let zip64 = u64s.is_some() || c64.is_some();
        let compressed_size = c64.unwrap_or(csize32 as u64);
        let uncompressed_size = u64s.unwrap_or(usize32 as u64);
        let descriptor = flags & FLAG_DATA_DESCRIPTOR != 0;
        let header_offset = self.offset + self.pos as u64;
        let unsupported = flags & FLAG_ENCRYPTED != 0 || (method != METHOD_STORED && method != METHOD_DEFLATE);
        // a descriptor after unreadable or stored data: the length is unknown
        if unsupported {
            if descriptor {
                return None;
            }
            self.handled.push(header_offset);
            return Some(Box::new(Current {
                name,
                flags,
                crc,
                compressed_size,
                zip64,
                data: Vec::new(),
                crc_running: 0,
                body: Body::Skip { remaining: compressed_size },
                unsupported: true,
            }));
        }
        let body = if method == METHOD_STORED {
            if descriptor {
                return None;
            }
            Body::Stored { remaining: compressed_size }
        } else {
            Body::Deflate { state: InflateState::new_boxed(DataFormat::Raw), consumed: 0 }
        };
        self.handled.push(header_offset);
        let capacity = if descriptor { 0 } else { uncompressed_size.min(1 << 30) as usize };

        Some(Box::new(Current {
            name,
            flags,
            crc,
            compressed_size,
            zip64,
            data: Vec::with_capacity(capacity),
            crc_running: 0,
            body,
            unsupported: false,
        }))
    }

    /// Consumes body bytes; true when the entry's data is complete.
    fn feed_body(&mut self, current: &mut Current) -> Result<bool, ZipError> {
        match &mut current.body {
            Body::Stored { remaining } => {
                let avail = &self.pending[self.pos..];
                let n = (*remaining).min(avail.len() as u64) as usize;
                current.crc_running = crc32_update(current.crc_running, &avail[..n]);
                current.data.extend_from_slice(&avail[..n]);
                self.pos += n;
                *remaining -= n as u64;
                Ok(*remaining == 0)
            }
            Body::Skip { remaining } => {
                let avail = self.pending.len() - self.pos;
                let n = (*remaining).min(avail as u64) as usize;
                self.pos += n;
                *remaining -= n as u64;
                Ok(*remaining == 0)
            }
            Body::Deflate { state, consumed } => {
                // with a descriptor, deflate's own end-of-stream marker ends the entry
                let limit = if current.flags & FLAG_DATA_DESCRIPTOR == 0 {
                    current.compressed_size.saturating_sub(*consumed).min((self.pending.len() - self.pos) as u64) as usize
                } else {
                    self.pending.len() - self.pos
                };
                let mut input = &self.pending[self.pos..self.pos + limit];
                // a fixed output window keeps tiny pushes O(pushed bytes)
                if self.scratch.is_empty() {
                    self.scratch = vec![0u8; INFLATE_WINDOW];
                }
                loop {
                    let r = inflate(state, input, &mut self.scratch, MZFlush::None);
                    let out = &self.scratch[..r.bytes_written];
                    current.crc_running = crc32_update(current.crc_running, out);
                    current.data.extend_from_slice(out);
                    input = &input[r.bytes_consumed..];
                    *consumed += r.bytes_consumed as u64;
                    self.pos += r.bytes_consumed;
                    let window_full = r.bytes_written == self.scratch.len();
                    match r.status {
                        Ok(MZStatus::StreamEnd) => {
                            if current.flags & FLAG_DATA_DESCRIPTOR == 0 && *consumed != current.compressed_size {
                                // deflate ended before the declared size: skip the slack
                                let slack = current.compressed_size - *consumed;
                                current.body = Body::Skip { remaining: slack };
                                return self.feed_body(current);
                            }
                            return Ok(true);
                        }
                        Ok(_) => {
                            if !window_full && (input.is_empty() || (r.bytes_consumed == 0 && r.bytes_written == 0)) {
                                return Ok(false);
                            }
                        }
                        // needs more input
                        Err(MZError::Buf) if input.is_empty() => {
                            if current.flags & FLAG_DATA_DESCRIPTOR == 0 && *consumed >= current.compressed_size {
                                return Err(ZipError::Inflate(current.name.clone()));
                            }
                            return Ok(false);
                        }
                        Err(_) => return Err(ZipError::Inflate(current.name.clone())),
                    }
                }
            }
        }
    }

    fn complete(&mut self, current: Current, descriptor_crc: Option<u32>) {
        if current.unsupported || is_directory(&current.name) {
            return;
        }
        let crc = descriptor_crc.unwrap_or(current.crc);
        let crc_ok = current.crc_running == crc;
        let mut data = current.data;
        data.shrink_to_fit();
        self.entry_count += 1;
        self.ready.push_back(ZipEntry { name: current.name, data, crc_ok });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_known_value() {
        assert_eq!(crc32_update(0, b"123456789"), 0xCBF4_3926);
        let a = crc32_update(0, b"12345");
        assert_eq!(crc32_update(a, b"6789"), 0xCBF4_3926);
    }

    /// One stored entry, one deflate entry with a signed data descriptor (with `slack`: no descriptor, junk after the
    /// deflate stream inside the declared size).
    fn sample_zip_with(slack: usize) -> Vec<u8> {
        let stored = b"hello stored".to_vec();
        let text = b"deflated text deflated text deflated text".repeat(20);
        let mut deflated = miniz_oxide::deflate::compress_to_vec(&text, 6);
        deflated.extend(std::iter::repeat_n(0xAAu8, slack));
        let deflate_flags = if slack > 0 { 0 } else { FLAG_DATA_DESCRIPTOR };
        let mut out = Vec::new();
        let mut central = Vec::new();
        let mut put = |name: &str, method: u16, flags: u16, data: &[u8], crc: u32, size: usize, out: &mut Vec<u8>| {
            let offset = out.len() as u32;
            let descriptor = flags & FLAG_DATA_DESCRIPTOR != 0;
            out.extend_from_slice(&LOCAL_HEADER_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            for v in if descriptor { [0, 0, 0] } else { [crc, data.len() as u32, size as u32] } {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            if descriptor {
                out.extend_from_slice(&DATA_DESCRIPTOR_SIG.to_le_bytes());
                for v in [crc, data.len() as u32, size as u32] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            central.extend_from_slice(&CENTRAL_HEADER_SIG.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0]);
            central.extend_from_slice(&flags.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            for v in [crc, data.len() as u32, size as u32] {
                central.extend_from_slice(&v.to_le_bytes());
            }
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        };
        put("a.txt", METHOD_STORED, 0, &stored, crc32_update(0, &stored), stored.len(), &mut out);
        put("dir/b.txt", METHOD_DEFLATE, deflate_flags, &deflated, crc32_update(0, &text), text.len(), &mut out);
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&END_OF_CENTRAL_SIG.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn sample_zip() -> Vec<u8> {
        sample_zip_with(0)
    }

    #[test]
    fn deflate_shorter_than_declared() {
        let zip = sample_zip_with(5);
        let whole = read_zip(&zip).unwrap();
        assert_eq!(whole.len(), 2);
        for chunk in [1, 3, zip.len()] {
            let mut s = ZipStream::new();
            for c in zip.chunks(chunk) {
                s.push(c).unwrap();
            }
            assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
        }
    }

    #[test]
    fn entry_by_name_with_limit() {
        let zip = sample_zip();
        let text = b"deflated text deflated text deflated text".repeat(20);
        let b = read_zip_entry(&zip, "dir/b.txt", text.len()).unwrap().unwrap();
        assert_eq!(b.data, text);
        assert!(b.crc_ok);
        assert_eq!(read_zip_entry(&zip, "a.txt", 64).unwrap().unwrap().data, b"hello stored");
        assert!(read_zip_entry(&zip, "b.txt", 1 << 20).unwrap().is_none());
        assert!(matches!(read_zip_entry(&zip, "dir/b.txt", text.len() - 1), Err(ZipError::TooLarge(_))));
        assert!(matches!(read_zip_entry(&zip, "a.txt", 4), Err(ZipError::TooLarge(_))));
    }

    #[test]
    fn truncated_stream_is_an_error() {
        let zip = sample_zip();
        let mut s = ZipStream::new();
        s.push(&zip[..zip.len() / 2]).unwrap();
        assert!(s.finish().is_err());
    }

    #[test]
    fn stream_matches_whole() {
        let zip = sample_zip();
        let whole = read_zip(&zip).unwrap();
        assert_eq!(whole.len(), 2);
        assert!(whole.iter().all(|e| e.crc_ok));
        for chunk in [1, 2, 3, 7, 64, zip.len()] {
            let mut s = ZipStream::new();
            for c in zip.chunks(chunk) {
                s.push(c).unwrap();
            }
            assert!(!s.is_buffering());
            assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
        }
    }

    #[test]
    fn current_entry_is_a_prefix() {
        let zip = sample_zip();
        let whole = read_zip(&zip).unwrap();
        let mut s = ZipStream::new();
        let mut seen = 0;
        for c in zip.chunks(3) {
            s.push(c).unwrap();
            if let Some((name, data)) = s.current_entry() {
                let entry = whole.iter().find(|e| e.name == name).unwrap();
                assert!(entry.data.starts_with(data), "{name}");
                seen += 1;
            }
        }
        assert!(seen > 10);
        assert!(s.current_entry().is_none());
    }

    #[test]
    fn prefixed_archive_falls_back_to_directory() {
        let mut zip = b"MZ junk before the archive".to_vec();
        zip.extend_from_slice(&sample_zip());
        let whole = read_zip(&zip).unwrap();
        let mut s = ZipStream::new();
        for c in zip.chunks(5) {
            s.push(c).unwrap();
        }
        assert!(s.is_buffering());
        assert_eq!(s.finish().unwrap(), whole);
    }
}

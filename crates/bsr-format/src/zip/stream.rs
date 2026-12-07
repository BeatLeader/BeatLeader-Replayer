use super::*;

enum Body {
    Stored {
        remaining: u64,
    },
    Deflate {
        state: Box<InflateState>,
        consumed: u64,
    },
    Skip {
        remaining: u64,
    },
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
    unsupported: bool,
}

enum State {
    Header,
    Body(Box<Current>),
    Descriptor(Box<Current>),
    Done,
    Buffering,
}

pub struct ZipStream {
    pending: Vec<u8>,
    pos: usize,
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
            if self.handled.contains(&local)
                || is_directory(&e.name)
                || e.flags & FLAG_ENCRYPTED != 0
            {
                continue;
            }
            if local < base {
                return Err(ZipError::Truncated(format!(
                    "{} starts before the buffered data",
                    e.name
                )));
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
                            let header_len =
                                30 + u16_at(avail, 26) as usize + u16_at(avail, 28) as usize;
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
                    let csize = if wide {
                        u64_at(avail, at + 4)
                    } else {
                        u32_at(avail, at + 4) as u64
                    };
                    let usize_ = if wide {
                        u64_at(avail, at + 12)
                    } else {
                        u32_at(avail, at + 8) as u64
                    };
                    let matches = csize == consumed && usize_ == current.data.len() as u64;
                    if !matches && signed {
                        let need0 = 4 + if wide { 16 } else { 8 };
                        let crc0 = u32_at(avail, 0);
                        let c0 = if wide {
                            u64_at(avail, 4)
                        } else {
                            u32_at(avail, 4) as u64
                        };
                        let u0 = if wide {
                            u64_at(avail, 12)
                        } else {
                            u32_at(avail, 8) as u64
                        };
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
        let unsupported =
            flags & FLAG_ENCRYPTED != 0 || (method != METHOD_STORED && method != METHOD_DEFLATE);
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
                body: Body::Skip {
                    remaining: compressed_size,
                },
                unsupported: true,
            }));
        }
        let body = if method == METHOD_STORED {
            if descriptor {
                return None;
            }
            Body::Stored {
                remaining: compressed_size,
            }
        } else {
            Body::Deflate {
                state: InflateState::new_boxed(DataFormat::Raw),
                consumed: 0,
            }
        };
        self.handled.push(header_offset);
        let capacity = if descriptor {
            0
        } else {
            uncompressed_size.min(1 << 30) as usize
        };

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
                    current
                        .compressed_size
                        .saturating_sub(*consumed)
                        .min((self.pending.len() - self.pos) as u64) as usize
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
                            if current.flags & FLAG_DATA_DESCRIPTOR == 0
                                && *consumed != current.compressed_size
                            {
                                // deflate ended before the declared size: skip the slack
                                let slack = current.compressed_size - *consumed;
                                current.body = Body::Skip { remaining: slack };
                                return self.feed_body(current);
                            }
                            return Ok(true);
                        }
                        Ok(_) => {
                            if !window_full
                                && (input.is_empty()
                                    || (r.bytes_consumed == 0 && r.bytes_written == 0))
                            {
                                return Ok(false);
                            }
                        }
                        Err(MZError::Buf) if input.is_empty() => {
                            if current.flags & FLAG_DATA_DESCRIPTOR == 0
                                && *consumed >= current.compressed_size
                            {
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
        self.ready.push_back(ZipEntry {
            name: current.name,
            data,
            crc_ok,
        });
    }
}

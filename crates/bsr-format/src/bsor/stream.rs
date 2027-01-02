use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListKind {
    Notes,
    Walls,
    Heights,
    Pauses,
    CustomData,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamState {
    Header,
    SectionType,
    Info,
    FrameCount,
    Frames { remaining: usize },
    ListCount(ListKind),
    List { kind: ListKind, remaining: usize },
    Offsets,
    Done,
}

/// Sequential streaming decoder: push the file's bytes in order, any chunking. Decodes per record, so a push costs
/// O(pushed bytes).
pub struct BsorStream {
    pending: Vec<u8>,
    pos: usize,
    offset: usize,
    state: StreamState,
    sections_read: usize,
    info: Option<ReplayInfo>,
    frames: Vec<Frame>,
    dropped_frames: usize,
    repeated_frames: Vec<Frame>,
    sections: ReplaySections,
    error: Option<BsorError>,
}

impl Default for BsorStream {
    fn default() -> Self {
        Self::new()
    }
}

impl BsorStream {
    pub fn new() -> BsorStream {
        BsorStream {
            pending: Vec::new(),
            pos: 0,
            offset: 0,
            state: StreamState::Header,
            sections_read: 0,
            info: None,
            frames: Vec::new(),
            dropped_frames: 0,
            repeated_frames: Vec::new(),
            sections: ReplaySections::default(),
            error: None,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), BsorError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if self.state == StreamState::Done {
            return Ok(());
        }
        self.pending.extend_from_slice(bytes);
        let result = self.process();
        if self.pos > 0 && (self.pos == self.pending.len() || self.pos >= 64 * 1024) {
            self.pending.drain(..self.pos);
            self.offset += self.pos;
            self.pos = 0;
        }
        if let Err(e) = &result {
            self.error = Some(e.clone());
        }
        result
    }

    pub fn info(&self) -> Option<&ReplayInfo> {
        self.info.as_ref()
    }

    pub fn bytes_received(&self) -> usize {
        self.offset + self.pending.len()
    }

    pub fn finish(self) -> Result<Replay, BsorError> {
        if let Some(e) = self.error {
            return Err(e);
        }
        match self.state {
            StreamState::Done | StreamState::SectionType if self.pos == self.pending.len() => {}
            StreamState::Header => return Err(BsorError::NotBsor),
            _ => return Err(BsorError::Truncated),
        }
        let info = self.info.ok_or(BsorError::Truncated)?;
        let mut replay = Replay {
            info,
            frames: self.frames,
            dropped_frames: self.dropped_frames,
            repeated_frames: self.repeated_frames,
            ..Default::default()
        };
        replay.apply_sections(self.sections);
        Ok(replay)
    }

    fn step<T>(&mut self, decode_record: impl FnOnce(&mut Reader) -> Result<T, Eof>) -> Option<T> {
        let mut reader = Reader::new(&self.pending[self.pos..]);
        match decode_record(&mut reader) {
            Ok(v) => {
                self.pos += reader.pos;
                Some(v)
            }
            Err(Eof) => None,
        }
    }

    fn process(&mut self) -> Result<(), BsorError> {
        loop {
            match self.state {
                StreamState::Header => {
                    let Some((magic, version)) = self.step(|r| Ok((r.i32()?, r.u8()?))) else {
                        return Ok(());
                    };
                    if magic != MAGIC || version != 1 {
                        return Err(BsorError::NotBsor);
                    }
                    self.state = StreamState::SectionType;
                }
                StreamState::SectionType => {
                    if self.sections_read > SECTION_CUSTOM_DATA as usize {
                        self.state = StreamState::Done;
                        continue;
                    }
                    let Some(kind) = self.step(|r| r.u8()) else {
                        return Ok(());
                    };
                    self.sections_read += 1;
                    self.state = match kind {
                        SECTION_INFO => StreamState::Info,
                        SECTION_FRAMES => StreamState::FrameCount,
                        SECTION_NOTES => StreamState::ListCount(ListKind::Notes),
                        SECTION_WALLS => StreamState::ListCount(ListKind::Walls),
                        SECTION_HEIGHTS => StreamState::ListCount(ListKind::Heights),
                        SECTION_PAUSES => StreamState::ListCount(ListKind::Pauses),
                        SECTION_OFFSETS => StreamState::Offsets,
                        SECTION_CUSTOM_DATA => StreamState::ListCount(ListKind::CustomData),
                        _ => StreamState::Done,
                    };
                }
                StreamState::Info => {
                    let Some(info) = self.step(read_info) else {
                        return Ok(());
                    };
                    self.info = Some(info);
                    self.state = StreamState::SectionType;
                }
                StreamState::FrameCount => {
                    let Some(count) = self.step(|r| r.i32()) else {
                        return Ok(());
                    };
                    let count = count.max(0) as usize;
                    self.frames.clear();
                    self.dropped_frames = 0;
                    self.repeated_frames.clear();
                    self.frames.reserve(count.min(1 << 20));
                    self.state = StreamState::Frames { remaining: count };
                }
                StreamState::Frames { remaining } => {
                    let avail = (self.pending.len() - self.pos) / FRAME_SIZE;
                    let n = avail.min(remaining);
                    let mut r = Reader::new(&self.pending[self.pos..self.pos + n * FRAME_SIZE]);
                    for _ in 0..n {
                        let frame = read_frame(&mut r).unwrap();
                        if !push_frame(&mut self.frames, &mut self.repeated_frames, frame) {
                            self.dropped_frames += 1;
                        }
                    }
                    self.pos += n * FRAME_SIZE;
                    if n == remaining {
                        self.state = StreamState::SectionType;
                    } else {
                        self.state = StreamState::Frames {
                            remaining: remaining - n,
                        };
                        return Ok(());
                    }
                }
                StreamState::ListCount(kind) => {
                    let Some(count) = self.step(|r| r.i32()) else {
                        return Ok(());
                    };
                    let count = count.max(0) as usize;
                    let s = &mut self.sections;
                    match kind {
                        ListKind::Notes => s.notes.clear(),
                        ListKind::Walls => s.walls.clear(),
                        ListKind::Heights => s.heights.clear(),
                        ListKind::Pauses => s.pauses.clear(),
                        ListKind::CustomData => s.custom_data.clear(),
                    }
                    self.state = if count == 0 {
                        StreamState::SectionType
                    } else {
                        StreamState::List {
                            kind,
                            remaining: count,
                        }
                    };
                }
                StreamState::List { kind, remaining } => {
                    let got = match kind {
                        ListKind::Notes => {
                            self.step(read_note).map(|v| self.sections.notes.push(v))
                        }
                        ListKind::Walls => {
                            self.step(read_wall).map(|v| self.sections.walls.push(v))
                        }
                        ListKind::Heights => self
                            .step(read_height)
                            .map(|v| self.sections.heights.push(v)),
                        ListKind::Pauses => {
                            self.step(read_pause).map(|v| self.sections.pauses.push(v))
                        }
                        ListKind::CustomData => self
                            .step(read_custom_entry)
                            .map(|v| self.sections.custom_data.push(v)),
                    };
                    if got.is_none() {
                        return Ok(());
                    }
                    self.state = if remaining == 1 {
                        StreamState::SectionType
                    } else {
                        StreamState::List {
                            kind,
                            remaining: remaining - 1,
                        }
                    };
                }
                StreamState::Offsets => {
                    let Some(o) = self.step(read_offsets) else {
                        return Ok(());
                    };
                    self.sections.controller_offsets = Some(o);
                    self.state = StreamState::SectionType;
                }
                StreamState::Done => {
                    self.pos = self.pending.len();
                    return Ok(());
                }
            }
        }
    }
}

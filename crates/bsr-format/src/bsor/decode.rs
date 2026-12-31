use super::*;

fn read_list<T>(
    reader: &mut Reader,
    item: fn(&mut Reader) -> Result<T, Eof>,
) -> Result<Vec<T>, Eof> {
    let count = reader.i32()?.max(0) as usize;
    let mut out = Vec::with_capacity(count.min(reader.remaining() / 4 + 1));
    for _ in 0..count {
        out.push(item(reader)?);
    }
    Ok(out)
}

fn read_tail_section(
    reader: &mut Reader,
    kind: u8,
    sections: &mut ReplaySections,
) -> Option<Result<(), Eof>> {
    Some(match kind {
        SECTION_NOTES => read_list(reader, read_note).map(|v| sections.notes = v),
        SECTION_WALLS => read_list(reader, read_wall).map(|v| sections.walls = v),
        SECTION_HEIGHTS => read_list(reader, read_height).map(|v| sections.heights = v),
        SECTION_PAUSES => read_list(reader, read_pause).map(|v| sections.pauses = v),
        SECTION_OFFSETS => read_offsets(reader).map(|o| sections.controller_offsets = Some(o)),
        SECTION_CUSTOM_DATA => {
            read_list(reader, read_custom_entry).map(|v| sections.custom_data = v)
        }
        _ => return None,
    })
}

pub fn decode(bytes: &[u8]) -> Result<Replay, BsorError> {
    let mut reader = Reader::new(bytes);
    let magic = reader.i32().map_err(|_| BsorError::NotBsor)?;
    let version = reader.u8().map_err(|_| BsorError::NotBsor)?;
    if magic != MAGIC || version != 1 {
        return Err(BsorError::NotBsor);
    }
    let mut info = None;
    let mut replay = Replay::default();
    let mut sections = ReplaySections::default();
    for _ in 0..=SECTION_CUSTOM_DATA {
        if reader.remaining() == 0 {
            break;
        }
        let kind = reader.u8().map_err(|_| BsorError::Truncated)?;
        let ok = match kind {
            SECTION_INFO => read_info(&mut reader).map(|i| info = Some(i)),
            // a section replaces earlier frames
            SECTION_FRAMES => reader.i32().and_then(|count| {
                replay.frames = Vec::with_capacity(
                    (count.max(0) as usize).min(reader.remaining() / FRAME_SIZE + 1),
                );
                replay.dropped_frames = 0;
                replay.repeated_frames.clear();
                for _ in 0..count.max(0) {
                    let frame = read_frame(&mut reader)?;
                    if !push_frame(&mut replay.frames, &mut replay.repeated_frames, frame) {
                        replay.dropped_frames += 1;
                    }
                }
                Ok(())
            }),
            // an unknown section cannot be skipped (no length)
            _ => match read_tail_section(&mut reader, kind, &mut sections) {
                Some(ok) => ok,
                None => break,
            },
        };
        ok.map_err(|_| BsorError::Truncated)?;
    }
    replay.info = info.ok_or(BsorError::Truncated)?;
    replay.apply_sections(sections);
    Ok(replay)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramesLayout {
    pub frames_at: usize,
    pub frame_count: usize,
    pub frames_end: usize,
}

impl FramesLayout {
    pub fn frames_start(&self) -> usize {
        self.frames_at + 4
    }
}

pub fn decode_head(bytes: &[u8]) -> Result<Option<(ReplayInfo, FramesLayout)>, BsorError> {
    let mut reader = Reader::new(bytes);
    let head = (|| -> Result<Result<(ReplayInfo, FramesLayout), BsorError>, Eof> {
        if reader.i32()? != MAGIC || reader.u8()? != 1 || reader.u8()? != SECTION_INFO {
            return Ok(Err(BsorError::NotBsor));
        }
        let info = read_info(&mut reader)?;
        if reader.u8()? != SECTION_FRAMES {
            return Ok(Err(BsorError::FramesNotAfterInfo));
        }
        let frames_at = reader.pos;
        let frame_count = reader.i32()?.max(0) as usize;
        Ok(Ok((
            info,
            FramesLayout {
                frames_at,
                frame_count,
                frames_end: frames_at + 4 + frame_count * FRAME_SIZE,
            },
        )))
    })();
    match head {
        Ok(Ok(v)) => Ok(Some(v)),
        Ok(Err(e)) => Err(e),
        Err(Eof) => {
            if bytes.len() >= 5
                && (i32::from_le_bytes(bytes[0..4].try_into().unwrap()) != MAGIC || bytes[4] != 1)
            {
                Err(BsorError::NotBsor)
            } else {
                Ok(None)
            }
        }
    }
}

#[derive(Default)]
pub struct FrameReader {
    pending: Vec<u8>,
    pub dropped: usize,
    pub repeated: Vec<Frame>,
}

impl FrameReader {
    pub fn new() -> FrameReader {
        FrameReader::default()
    }

    pub fn push(&mut self, bytes: &[u8], frames: &mut Vec<Frame>) -> usize {
        let before = frames.len();
        let (dropped, repeated) = (&mut self.dropped, &mut self.repeated);
        let mut feed = |chunk: &[u8], frames: &mut Vec<Frame>| {
            for record in chunk.as_chunks::<FRAME_SIZE>().0 {
                let frame = read_frame(&mut Reader::new(record)).unwrap();
                if !push_frame(frames, repeated, frame) {
                    *dropped += 1;
                }
            }
        };
        let mut bytes = bytes;
        if !self.pending.is_empty() {
            let need = FRAME_SIZE - self.pending.len();
            let n = need.min(bytes.len());
            self.pending.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.pending.len() < FRAME_SIZE {
                return 0;
            }
            let rec = std::mem::take(&mut self.pending);
            feed(&rec, frames);
        }
        let whole = bytes.len() - bytes.len() % FRAME_SIZE;
        feed(&bytes[..whole], frames);
        self.pending.extend_from_slice(&bytes[whole..]);
        frames.len() - before
    }
}

pub fn decode_tail(bytes: &[u8]) -> Result<ReplaySections, BsorError> {
    let mut reader = Reader::new(bytes);
    let mut sections = ReplaySections::default();
    for _ in 0..=SECTION_CUSTOM_DATA {
        if reader.remaining() == 0 {
            break;
        }
        let kind = reader.u8().map_err(|_| BsorError::Truncated)?;
        let Some(ok) = read_tail_section(&mut reader, kind, &mut sections) else {
            break;
        };
        ok.map_err(|_| BsorError::Truncated)?;
    }
    Ok(sections)
}

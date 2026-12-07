//! The client's copy of the channel's recording and how far the live load took it. PROTOCOL 1.3's merge rule: after
//! a `replay` header the copy is ours up to `offset`, then the header's dump; later recording messages append; live
//! bytes from before the header are in the dump already.

use bsr_shell_core::json::Json;

#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub id: Json,
    pub summary: Option<Json>,
    pub bytes: Vec<u8>,
    pub finished: bool,
    pub taken: usize,
}

impl Recording {
    fn of(summary: Option<&Json>) -> Recording {
        Recording {
            id: summary
                .and_then(|s| s.get("id"))
                .cloned()
                .unwrap_or(Json::Null),
            summary: summary.cloned(),
            bytes: Vec::new(),
            finished: summary
                .and_then(|s| s.get("finished"))
                .is_some_and(Json::truthy),
            taken: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryUse {
    /// The dump that follows a header.
    Dump,
    /// No recording to add it to.
    Dropped,
    /// A getReplay unanswered: these bytes are in its dump too.
    Pending,
    Live,
}

impl BinaryUse {
    pub fn as_str(self) -> &'static str {
        match self {
            BinaryUse::Dump => "dump",
            BinaryUse::Dropped => "dropped",
            BinaryUse::Pending => "pending",
            BinaryUse::Live => "live",
        }
    }
}

/// The getReplay to send.
#[derive(Clone, Debug, PartialEq)]
pub enum ResumeRequest {
    Whole,
    From {
        recording_id: Json,
        from_offset: usize,
    },
}

/// Bytes not taken before.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub generation: u32,
    pub id: Json,
    pub from: usize,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct RecordingMirror {
    pub recording: Option<Recording>,
    /// getReplays sent whose header is not in yet: live recording bytes meanwhile are in the dump.
    pub awaiting: u32,
    /// The header came with a length: the next recording message is the dump.
    pub dump_next: bool,
    /// Bumped when the consumer must restart (another recording, or the copy rebuilt from 0).
    pub generation: u32,
}

impl RecordingMirror {
    /// recording.started: its info binary follows. (A getReplay still unanswered answers for whatever the server
    /// holds then: the header's own id decides.)
    pub fn started(&mut self, summary: Option<&Json>) {
        self.recording = Some(Recording::of(summary));
        self.generation += 1;
    }

    /// recording.ended (with or without a 99 section).
    pub fn ended(&mut self, summary: Option<&Json>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        if summary.is_none_or(|summary| summary.get("id").unwrap_or(&Json::Null) == &recording.id) {
            recording.finished = true;
            if let Some(summary) = summary {
                recording.summary = Some(summary.clone());
            }
        }
    }

    /// The state on (re)join. A recording other than ours (another id, or a server restart: `fresh`) starts over.
    pub fn joined(&mut self, summary: Option<&Json>, fresh: bool) {
        let Some(summary) = summary else {
            if fresh {
                self.reset();
            }
            return;
        };
        let id = summary.get("id").unwrap_or(&Json::Null);
        match &mut self.recording {
            Some(recording) if !fresh && &recording.id == id => {
                recording.summary = Some(summary.clone())
            }
            _ => self.started(Some(summary)),
        }
    }

    pub fn reset(&mut self) {
        self.recording = None;
        self.awaiting = 0;
        self.dump_next = false;
        self.generation += 1;
    }

    pub fn resume_request(&mut self) -> ResumeRequest {
        self.awaiting += 1;
        match &self.recording {
            Some(recording) if recording.id != Json::Null && !recording.bytes.is_empty() => {
                ResumeRequest::From {
                    recording_id: recording.id.clone(),
                    from_offset: recording.bytes.len(),
                }
            }
            _ => ResumeRequest::Whole,
        }
    }

    /// The `replay` header. `available` false: the channel has no recording (none since the game connected).
    pub fn header(&mut self, msg: &Json) {
        self.awaiting = self.awaiting.saturating_sub(1);
        let available = msg.get("available").is_some_and(Json::truthy);
        let recording = msg.get("recording").filter(|summary| summary.truthy());
        let Some(recording) = recording.filter(|_| available) else {
            if self.awaiting == 0 {
                self.dump_next = false;
            }
            return;
        };
        let offset = msg
            .get("offset")
            .and_then(Json::as_f64)
            .filter(|offset| *offset > 0.0)
            .map_or(0, |offset| offset as usize);
        let id = recording.get("id").unwrap_or(&Json::Null);
        if self.recording.as_ref().is_none_or(|held| &held.id != id) {
            self.started(Some(recording));
        }
        let held = self.recording.as_mut().unwrap();
        held.summary = Some(recording.clone());
        if recording.get("finished").is_some_and(Json::truthy) {
            held.finished = true;
        }
        held.bytes.truncate(offset);
        // bytes the consumer took past the offset come again in the dump (the same bytes: a recording only grows)
        self.dump_next = msg
            .get("length")
            .and_then(Json::as_f64)
            .is_some_and(|length| length > 0.0);
    }

    /// A recording binary message (not menu movement).
    pub fn binary(&mut self, bytes: &[u8]) -> BinaryUse {
        if self.dump_next {
            self.dump_next = false;
            if let Some(recording) = &mut self.recording {
                recording.bytes.extend_from_slice(bytes);
            }
            return BinaryUse::Dump;
        }
        let Some(recording) = &mut self.recording else {
            return BinaryUse::Dropped;
        };
        recording.bytes.extend_from_slice(bytes);
        if self.awaiting > 0 {
            BinaryUse::Pending
        } else {
            BinaryUse::Live
        }
    }

    /// The bytes not taken yet; None with nothing new, or a getReplay unanswered (the copy may still be cut back).
    pub fn take(&mut self) -> Option<Taken> {
        let recording = self.recording.as_mut()?;
        if self.awaiting > 0 || self.dump_next || recording.taken >= recording.bytes.len() {
            return None;
        }
        let from = recording.taken;
        recording.taken = recording.bytes.len();
        Some(Taken {
            generation: self.generation,
            id: recording.id.clone(),
            from,
            bytes: recording.bytes[from..].to_vec(),
        })
    }

    pub fn all(&self) -> &[u8] {
        self.recording
            .as_ref()
            .map_or(&[], |recording| &recording.bytes)
    }

    /// A new load of the same recording.
    pub fn rewind(&mut self) {
        if let Some(recording) = &mut self.recording {
            recording.taken = 0;
        }
    }
}

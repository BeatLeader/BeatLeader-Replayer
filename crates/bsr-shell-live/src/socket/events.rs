//! What the socket client reports and asks of its driver.

use bsr_shell_core::json::Json;

use crate::mirror::BinaryUse;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Open {
        reconnect: bool,
    },
    Close {
        code: Option<f64>,
        reason: String,
        was_open: bool,
        retry: bool,
        in_ms: Option<f64>,
    },
    /// The join's state; `fresh`: another server epoch.
    State {
        msg: Json,
        reconnect: bool,
        fresh: bool,
    },
    /// The join named an alias or a linked id: the server's main id from now on.
    Resolved {
        player_id: String,
        requested: String,
    },
    /// A refused join (forbidden, bad_request): no reconnect.
    Refused(Json),
    Error(Json),
    /// Every server message with a `type` but `state`.
    Message {
        kind: String,
        msg: Json,
    },
    /// The recording copy grew: "header", "dump", "pending" or "live".
    RecordingBytes(RecordingBytes),
    Menu(Vec<u8>),
    Reply {
        request_id: String,
        result: Result<Json, Json>,
    },
}

/// What grew the recording copy: a `replay` header without a dump, or a binary message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingBytes {
    Header,
    Binary(BinaryUse),
}

impl RecordingBytes {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordingBytes::Header => "header",
            RecordingBytes::Binary(how) => how.as_str(),
        }
    }
}

/// What the driver does, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Connect {
        socket: u32,
        url: String,
    },
    Send {
        socket: u32,
        text: String,
    },
    Close {
        socket: u32,
        code: u16,
        reason: String,
    },
    Event(Event),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SocketStats {
    pub binary: u64,
    pub recording_bytes: u64,
    pub menu_messages: u64,
    pub dumps: u64,
    pub resumes: u64,
    pub reconnects: u64,
    pub dropped_before_header: u64,
}

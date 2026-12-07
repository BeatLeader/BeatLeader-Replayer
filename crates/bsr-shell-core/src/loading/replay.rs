use crate::json::Json;
use crate::number::{js_max, js_min};
use crate::sources::{self, ReplayLayout, FRAME_SIZE, READY_AHEAD};

/// The frames a replay's prefetch asks for (a playlist's next entry).
pub const PREFETCH_FRAMES: u64 = 1500;
/// A map view leaderboard row's prefetch asks for this many bytes of frames at most.
const MAX_HOVER_FRAME_BYTES: u64 = 512 * 1024;
/// Frames a second when the difficulty's length is unknown.
const FRAMES_PER_SECOND: f64 = 120.0;

impl ReplayLayout {
    /// A score's `offsets` (frames, notes, customData: numbers past 0).
    pub fn from_offsets(offsets: &Json) -> Option<ReplayLayout> {
        if !offsets.truthy() {
            return None;
        }
        let at = |key| {
            offsets
                .get(key)
                .and_then(Json::as_f64)
                .filter(|v| *v > 0.0)
                .map(|v| v as u64)
        };
        sources::layout_from_offsets(
            at("frames").unwrap_or(0),
            at("notes").unwrap_or(0),
            at("customData"),
        )
    }

    /// The first frame's byte: the head request ends with the frame count.
    pub fn frames_from(&self) -> u64 {
        self.frames_at + 4
    }

    pub fn has_frames(&self) -> bool {
        self.frames_from() < self.frames_end
    }

    /// The tail request starts with the last frame when there is one: its time is the replay's end.
    pub fn tail_lead(&self) -> u64 {
        if self.frames_end >= self.frames_from() + FRAME_SIZE {
            FRAME_SIZE
        } else {
            0
        }
    }

    pub fn tail_from(&self) -> u64 {
        self.frames_end - self.tail_lead()
    }

    /// The end of a prefetch's first `frame_bytes` of frames: whole frames, one at least.
    pub fn prefetch_frames_end(&self, frame_bytes: u64) -> u64 {
        let bytes = FRAME_SIZE.max(frame_bytes - frame_bytes % FRAME_SIZE);
        (self.frames_from() + bytes).min(self.frames_end)
    }
}

/// The bytes of a replay's frames up to song time `until` (+1 s), estimated from the frame count over the
/// difficulty's `duration` (120 frames a second without it).
pub fn frames_until(layout: Option<&ReplayLayout>, duration: f64, until: f64) -> u64 {
    let Some(layout) = layout else {
        return PREFETCH_FRAMES * FRAME_SIZE;
    };
    let span = layout.frames_end as f64 - layout.frames_at as f64 - 4.0;
    let count = js_max(0.0, (span / FRAME_SIZE as f64).floor());
    let per_second = if duration > 0.0 && count > 0.0 {
        count / duration
    } else {
        FRAMES_PER_SECOND
    };
    let frames = (js_max(0.0, until + 1.0) * per_second).ceil();
    let cap = (MAX_HOVER_FRAME_BYTES - MAX_HOVER_FRAME_BYTES % FRAME_SIZE) as f64;
    js_min(cap, js_max(1.0, frames) * FRAME_SIZE as f64) as u64
}

/// The song time the received frames must reach for the replay to be ready: past the start time, or past the song's
/// time `now` for a switch staged while the song plays on.
pub fn ready_at(start: f64, now: Option<f64>) -> f64 {
    now.map_or(start, |now| js_max(start, now)) + READY_AHEAD
}

/// BeatLeader's other replays of a player download whole with the login, never by ranges.
pub fn is_other_replay(url: &str) -> bool {
    url.contains("/otherreplays/")
}

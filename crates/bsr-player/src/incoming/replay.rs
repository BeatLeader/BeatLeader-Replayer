use crate::incoming::Incoming;
use crate::session::view_data;
use crate::to_err;
use crate::{Error, Player};
use bsr_format::bsor;
use bsr_format::bsor::{FrameReader, FramesLayout, ReplayInfo, ReplaySections};
use serde_json::json;

pub(crate) fn info_json(info: &ReplayInfo, layout: Option<&FramesLayout>) -> serde_json::Value {
    json!({
        "playerName": info.player_name, "playerId": info.player_id, "songName": info.song_name, "mapper": info.mapper,
        "hash": info.hash, "difficulty": info.difficulty, "mode": info.mode, "modifiers": info.modifiers,
        "environment": info.environment, "gameVersion": info.game_version, "platform": info.platform, "hmd": info.hmd,
        "jumpDistance": info.jump_distance, "leftHanded": info.left_handed, "height": info.height,
        "startTime": info.start_time, "failTime": info.fail_time, "speed": info.speed, "score": info.score,
        "framesAt": layout.map(|l| l.frames_at), "frameCount": layout.map(|l| l.frame_count),
        "framesEnd": layout.map(|l| l.frames_end),
    })
}

impl Player {
    pub fn reset(&mut self, mode: &str, difficulty: &str) {
        self.drop_staged();
        self.session = None;
        self.setup = None;
        self.light_setup = None;
        self.vivify = None;
        self.vivify_load = None;
        self.renderer.set_vivify(None);
        self.load_steps.clear();
        self.kept_map = None;
        self.keep_vivify = false;
        self.incoming = Incoming {
            mode: mode.to_owned(),
            difficulty: difficulty.to_owned(),
            ..Incoming::default()
        };
        self.preview_zen = None;
        if self.preview.take().is_some() {
            self.apply_hidden();
        }
    }

    pub fn replay_head(&mut self, bytes: &[u8]) -> Result<Option<String>, Error> {
        let Some((info, layout)) = bsor::decode_head(bytes).map_err(to_err)? else {
            return Ok(None);
        };
        let out = info_json(&info, Some(&layout)).to_string();
        let incoming = &mut self.incoming;
        if incoming.mode.is_empty() {
            incoming.mode = info.mode.clone();
            incoming.difficulty = info.difficulty.clone();
        }
        incoming.info = Some(info);
        incoming.layout = Some(layout);
        if layout.frame_count == 0 {
            incoming.frames_complete = true;
        }
        Ok(Some(out))
    }

    pub fn replay_tail(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let mut tail = bsor::decode_tail(bytes).map_err(to_err)?;
        let custom = std::mem::take(&mut tail.custom_data);
        self.incoming.custom_data.extend(custom);
        self.incoming.sections = Some(tail);
        Ok(())
    }

    pub fn replay_custom_data(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let tail = bsor::decode_tail(bytes).map_err(to_err)?;
        self.incoming.custom_data.extend(tail.custom_data);
        if let Some(session) = &mut self.session {
            session
                .replay
                .custom_data
                .clone_from(&self.incoming.custom_data);
            session.eye_tracking = None;
            view_data(session, &self.view, true);
        }
        Ok(())
    }

    pub fn replay_last_frame(&mut self, bytes: &[u8]) {
        let mut frames = Vec::new();
        FrameReader::new().push(bytes, &mut frames);
        self.incoming.replay_end = frames.last().map(|f| f.time);
    }

    pub fn replay_frames(&mut self, bytes: &[u8]) -> f64 {
        let incoming = &mut self.incoming;
        let kept = incoming.reader.push(bytes, &mut incoming.frames);
        incoming.frames_received += kept;
        if let Some(f) = incoming.frames.last() {
            incoming.last_frame_time = Some(f.time);
        }
        if incoming
            .layout
            .is_some_and(|l| incoming.frames_received + incoming.reader.dropped >= l.frame_count)
        {
            incoming.frames_complete = true;
        }
        incoming.last_frame_time.map_or(-1.0, |t| t as f64)
    }

    pub fn replay_frames_done(&mut self) {
        self.incoming.frames_complete = true;
    }

    pub fn replay_whole(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let replay = bsor::decode(bytes).map_err(to_err)?;
        let incoming = &mut self.incoming;
        if incoming.mode.is_empty() {
            incoming.mode = replay.info.mode.clone();
            incoming.difficulty = replay.info.difficulty.clone();
        }
        let out = info_json(&replay.info, None).to_string();
        incoming.replay_end = replay.frames.last().map(|f| f.time);
        incoming.last_frame_time = incoming.replay_end;
        incoming.frames_received = replay.frames.len();
        incoming.frames = replay.frames;
        incoming.reader.repeated = replay.repeated_frames;
        incoming.frames_complete = true;
        incoming.info = Some(replay.info);
        incoming.custom_data = replay.custom_data;
        incoming.sections = Some(ReplaySections {
            notes: replay.notes,
            walls: replay.walls,
            heights: replay.heights,
            pauses: replay.pauses,
            controller_offsets: replay.controller_offsets,
            custom_data: Vec::new(),
        });
        Ok(out)
    }

    pub fn replay_status(&self) -> String {
        let incoming = &self.incoming;
        let mut out = json!({
            "info": incoming.info.is_some(), "tail": incoming.sections.is_some(), "framesReceived": incoming.frames_received,
            "frameCount": incoming.layout.map(|l| l.frame_count), "lastFrameTime": incoming.last_frame_time,
            "framesComplete": incoming.frames_complete, "replayEnd": incoming.replay_end,
        });
        if incoming.live {
            out["live"] = json!({
                "pending": incoming.live_rev != incoming.live_applied, "applies": incoming.live_applies, "lastApplyMs": incoming.live_last_ms,
                "maxApplyMs": incoming.live_max_ms, "endType": incoming.live_end_type,
                "lastSplit": {"level": incoming.live_last_split[0], "scoring": incoming.live_last_split[1], "game": incoming.live_last_split[2],
                    "objects": incoming.live_last_split[3], "lights": incoming.live_last_split[4]},
            });
        }
        out.to_string()
    }
}

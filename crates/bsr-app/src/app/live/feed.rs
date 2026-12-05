//! The recording's sections into a map load's player, in order (`carry`: a section cut at a message's end); the menu
//! movement into a menu load's player, its times on the menu's own clock.

use bsr_player::Player;
use bsr_shell_live::sections::{
    end_type_name, player_calls, rebase_frames, walk_sections, PlayerCall, SectionData, SectionType,
};
use serde_json::Value;

use crate::load::Loader;

/// s of frames a menu needs before it can be set up.
const MENU_READY: f64 = 0.35;
/// s: the streamer's clock went back this far (the game restarted): a new menu load.
const MENU_CLOCK_BACK: f64 = 5.0;

pub(super) struct FeedEnd {
    pub(super) end_type: &'static str,
}

pub(in crate::app) struct LiveFeed {
    /// s of frames the load needs to start.
    ready: f64,
    received: usize,
    carry: Vec<u8>,
    pub(super) first_time: Option<f64>,
    pub(super) last_time: Option<f64>,
    info: bool,
    pub(super) end: Option<FeedEnd>,
    pub(super) ended: bool,
    pub(super) frames: u64,
    pub(super) events: u64,
}

impl LiveFeed {
    pub(super) fn new(ready: f64) -> LiveFeed {
        LiveFeed {
            ready,
            received: 0,
            carry: Vec::new(),
            first_time: None,
            last_time: None,
            info: false,
            end: None,
            ended: false,
            frames: 0,
            events: 0,
        }
    }

    /// `from`: the bytes' offset in the recording.
    pub(super) fn push(
        &mut self,
        bytes: &[u8],
        from: usize,
        player: &mut Player,
        loader: &mut Loader,
    ) -> Result<(), String> {
        if from + bytes.len() <= self.received {
            return Ok(());
        }
        let bytes = &bytes[self.received.saturating_sub(from)..];
        self.received += bytes.len();
        let mut all = std::mem::take(&mut self.carry);
        all.extend_from_slice(bytes);
        let walk = walk_sections(&all, 0).map_err(|e| e.to_string())?;
        if walk.used < all.len() {
            self.carry = all[walk.used..].to_vec();
        }
        for call in player_calls(&all, &walk.sections) {
            match call {
                PlayerCall::Info { bytes, .. } => {
                    self.info = true;
                    let info = player.live_info(&bytes).map_err(|e| e.0)?;
                    loader.live_info(serde_json::from_str::<Value>(&info).ok());
                }
                PlayerCall::Frames { bytes, count, .. } => {
                    let last = player.replay_frames(&bytes);
                    self.frames += u64::from(count);
                    if self.first_time.is_none() {
                        self.first_time = Some(if bytes.len() >= 4 {
                            f64::from(f32::from_le_bytes(bytes[..4].try_into().unwrap()))
                        } else {
                            last
                        });
                    }
                    if last >= 0.0 {
                        self.last_time = Some(last);
                    }
                }
                PlayerCall::Events { bytes, .. } => {
                    self.events += u64::from(player.live_events(&bytes).map_err(|e| e.0)?);
                }
                PlayerCall::End {
                    bytes,
                    end_type,
                    fail_time,
                    ..
                } => {
                    self.end = Some(FeedEnd {
                        end_type: end_type_name(end_type),
                    });
                    player
                        .live_end_info(&bytes, end_type, fail_time)
                        .map_err(|e| e.0)?;
                    if fail_time > 0.0 {
                        if let Some(info) = &mut loader.replay_info {
                            info["failTime"] = serde_json::json!(fail_time);
                        }
                    }
                }
            }
        }
        self.check_ready(player, loader);
        Ok(())
    }

    fn check_ready(&self, player: &mut Player, loader: &mut Loader) {
        if let (true, Some(first), Some(last)) = (self.info, self.first_time, self.last_time) {
            if last - first >= self.ready || self.ended {
                loader.live_ready(player);
            }
        }
    }

    pub(super) fn finish(&mut self, player: &mut Player, loader: &mut Loader) {
        if self.ended {
            return;
        }
        self.ended = true;
        loader.live_end(player);
    }
}

#[derive(Default)]
pub(in crate::app) struct MenuFeed {
    t0: Option<f64>,
    last_raw: Option<f64>,
    pub(super) first_time: Option<f64>,
    pub(super) last_time: Option<f64>,
    pub(super) messages: u64,
}

impl MenuFeed {
    /// False: the streamer's clock went back (the game restarted): a new menu load.
    pub(super) fn push(&mut self, bytes: &[u8], player: &mut Player, loader: &mut Loader) -> bool {
        let sections = walk_sections(bytes, 0).map_or_else(|_| Vec::new(), |w| w.sections);
        for s in sections {
            let SectionData::Frames {
                count,
                records,
                times: Some((first, last)),
            } = s.data
            else {
                continue;
            };
            if s.kind != SectionType::Menu || count == 0 {
                continue;
            }
            let (first, last) = (f64::from(first), f64::from(last));
            if self
                .last_raw
                .is_some_and(|raw| first < raw - MENU_CLOCK_BACK)
            {
                return false;
            }
            let t0 = *self.t0.get_or_insert(first);
            self.last_raw = Some(last);
            let at = player.replay_frames(&rebase_frames(&bytes[records..s.end], t0));
            self.messages += 1;
            if self.first_time.is_none() {
                self.first_time = Some(first - t0 + 1.0);
            }
            if at >= 0.0 {
                self.last_time = Some(at);
            }
        }
        if let (Some(first), Some(last)) = (self.first_time, self.last_time) {
            if last - first >= MENU_READY {
                loader.live_ready(player);
            }
        }
        true
    }
}

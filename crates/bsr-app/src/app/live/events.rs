//! The socket's events into the live view: the join's state, the channel's events, the recording's bytes and the menu
//! movement.

use bsr_shell_core::json::{self, Json};
use bsr_shell_live::socket::Event;
use serde_json::json;

use super::{CardKind, ConnectionState, LiveKind};
use crate::app::App;

impl App {
    pub(super) fn live_event(&mut self, event: Event) {
        match event {
            Event::Open { .. } => self.live_set_connection(ConnectionState::Open),
            Event::Close { retry, .. } => self.live_set_connection(if retry {
                ConnectionState::Reconnecting
            } else {
                ConnectionState::Closed
            }),
            Event::State { msg, fresh, .. } => {
                self.live_on_state(&msg, fresh);
                self.live_chat_state(&msg, fresh);
            }
            Event::Resolved {
                player_id,
                requested,
            } => self.live_on_resolved(&player_id, &requested),
            Event::Refused(e) => self.live_on_refused(&e),
            Event::Error(_) => {}
            Event::Message { kind, msg } => self.live_on_message(&kind, &msg),
            Event::RecordingBytes(_) => self.live_pull(),
            Event::Menu(bytes) => self.live_on_menu(bytes),
            Event::Reply { request_id, result } => self.live_chat_reply(&request_id, result),
        }
    }

    fn live_set_connection(&mut self, state: ConnectionState) {
        if let Some(live) = &mut self.live {
            live.connection_state = state;
        }
    }

    fn live_channel_set(&mut self, key: &str, value: Json) {
        if let Some(Json::Obj(channel)) = self.live.as_mut().and_then(|l| l.channel.as_mut()) {
            json::obj_set(channel, key, value);
        }
    }

    fn live_on_message(&mut self, kind: &str, msg: &Json) {
        let field = |key: &str| msg.get(key).cloned().unwrap_or(Json::Null);
        match kind {
            "status" => self.live_on_status(msg),
            "recording" => self.live_on_recording(msg),
            "map" => self.live_channel_set("map", field("map")),
            "viewers" => self.live_channel_set("viewers", field("count")),
            "upNext" => {
                self.live_channel_set("upNext", field("upNext"));
                self.live_set_up_next(msg.get("upNext"));
            }
            _ => {}
        }
        self.live_chat_message(kind, msg);
    }

    fn live_on_state(&mut self, msg: &Json, fresh: bool) {
        let channel = msg.get("channel").filter(|c| c.truthy()).cloned();
        let menu = channel
            .as_ref()
            .and_then(|c| c.get("activity"))
            .and_then(Json::as_str)
            == Some("menu");
        let recording_id = channel
            .as_ref()
            .and_then(|c| c.get("recording"))
            .filter(|r| r.truthy())
            .and_then(|r| r.get("id"))
            .cloned()
            .unwrap_or(Json::Null);
        let Some(live) = self.live.as_mut() else {
            return;
        };
        live.channel = channel;
        live.connection_state = ConnectionState::Joined;
        // the server restarted: the recording that plays is gone from it (ids start over): it plays to its end
        if fresh {
            self.live_finish_feed(false);
        }
        let up_next = self
            .live
            .as_ref()
            .and_then(|l| l.channel.as_ref())
            .and_then(|c| c.get("upNext"))
            .cloned();
        self.live_set_up_next(up_next.as_ref());
        // joined between maps: the intermission starts now
        if let Some(live) = self.live.as_mut().filter(|l| menu && l.inter.is_none()) {
            live.inter = Some(live.new_inter(recording_id, Vec::new()));
        }
        self.live_show_activity(true);
    }

    fn live_on_status(&mut self, m: &Json) {
        let activity = m.get("activity").cloned().unwrap_or(Json::Null);
        let was = self.live.as_ref().and_then(|l| l.activity());
        if self.live.as_ref().is_none_or(|l| l.channel.is_none()) {
            return;
        }
        self.live_channel_set("status", m.get("status").cloned().unwrap_or(Json::Null));
        let online = activity.as_str() != Some("offline");
        self.live_channel_set("activity", activity.clone());
        self.live_channel_set("online", Json::Bool(online));
        if was.as_deref() != activity.as_str() {
            self.live_show_activity(false);
        }
    }

    fn live_on_recording(&mut self, m: &Json) {
        if self.live.as_ref().is_none_or(|l| l.channel.is_none()) {
            return;
        }
        let recording = m.get("recording").cloned().unwrap_or(Json::Null);
        self.live_channel_set("recording", recording.clone());
        match m.get("event").and_then(Json::as_str) {
            Some("started") => {
                self.live_channel_set("activity", Json::str("map"));
                self.live_channel_set("map", Json::Null);
                if let Some(inter) = self.live.as_mut().and_then(|l| l.inter.as_mut()) {
                    inter.over = true;
                }
                self.event(
                    "liveSwitch",
                    json!({"event": "started", "rec": recording.get("id").map(Json::stringify)}),
                );
                self.live_show_activity(false);
            }
            Some("ended") => {
                // the bytes before `ended` first (the 99 section came right before it)
                self.live_pull();
                let end_type = recording
                    .get("endType")
                    .and_then(Json::as_str)
                    .unwrap_or("Unknown")
                    .to_owned();
                self.live_end_recording(&recording, &end_type);
                let id = recording.get("id").cloned().unwrap_or(Json::Null);
                if let Some(live) = self.live.as_mut() {
                    live.inter = Some(live.new_inter(id.clone(), Vec::new()));
                }
                self.event(
                    "liveSwitch",
                    json!({"event": "ended", "rec": id.stringify()}),
                );
                self.live_plan();
            }
            _ => {}
        }
    }

    /// The loads of `recording` reach their end; one without the end section takes the event's end type.
    fn live_end_recording(&mut self, recording: &Json, end_type: &str) {
        let generation = self.live.as_ref().map_or(0, |l| l.generation());
        let id = recording.get("id").cloned().unwrap_or(Json::Null);
        for staged in [false, true] {
            let current = self.live_load(staged).is_some_and(|l| {
                l.kind == LiveKind::Map && l.recording_id == id && l.generation == generation
            });
            if !current {
                continue;
            }
            self.live_with_load(staged, |load, player| {
                if let (Some(live), loader) = (load.live.as_mut(), &mut load.loader) {
                    if let Some(feed) = live.feed.as_mut() {
                        feed.finish(player, loader);
                        if feed.end.is_none() {
                            live.end_type = Some(end_type.to_owned());
                        }
                    }
                }
            });
        }
    }

    /// The loads' feeds of a recording the server no longer has (another epoch): they play to their end.
    fn live_finish_feed(&mut self, staged: bool) {
        self.live_with_load(staged, |load, player| {
            if let (Some(feed), loader) = (
                load.live.as_mut().and_then(|l| l.feed.as_mut()),
                &mut load.loader,
            ) {
                feed.finish(player, loader);
            }
        });
    }

    /// PROTOCOL 1.1: ?live= named an alias or a linked account id; the view follows the main id.
    fn live_on_resolved(&mut self, player_id: &str, requested: &str) {
        if let Some(live) = &mut self.live {
            live.player_id = player_id.to_owned();
            live.profile = Default::default();
        }
        self.event("liveResolved", json!({"from": requested, "to": player_id}));
        self.live_fetch_profile();
    }

    fn live_on_refused(&mut self, e: &Json) {
        let text = e
            .get("error")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned();
        let kind = CardKind::of_refusal(&text);
        let code = e.get("code").and_then(Json::as_str).unwrap_or("");
        self.event("liveRefused", json!({"code": code, "error": text}));
        if let Some(live) = &mut self.live {
            live.card = Some((kind, text));
        }
    }

    /// Kept for the intermission (a later menu load plays it from its first frame) and fed to the menu load that plays
    /// or is staged.
    fn live_on_menu(&mut self, bytes: Vec<u8>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        // menu movement only comes between maps: after a recording started, more of it is a new intermission
        if live.inter.as_ref().is_none_or(|i| i.over) {
            live.inter = Some(live.new_inter(Json::Null, Vec::new()));
        }
        let inter = live.inter.as_mut().unwrap();
        inter.messages.push(bytes.clone());
        let serial = inter.serial;
        for staged in [false, true] {
            let fed = self
                .live_load(staged)
                .is_some_and(|l| l.kind == LiveKind::Menu && l.menu.is_some() && l.inter == serial);
            if !fed {
                continue;
            }
            let mut went_on = true;
            self.live_with_load(staged, |load, player| {
                if let (Some(menu), loader) = (
                    load.live.as_mut().and_then(|l| l.menu.as_mut()),
                    &mut load.loader,
                ) {
                    went_on = menu.push(&bytes, player, loader);
                }
            });
            if !went_on && !staged {
                if let Some(live) = self.live.as_mut() {
                    live.inter = Some(live.new_inter(Json::Null, vec![bytes]));
                }
                self.live_menu_load(false, super::From::Live);
                return;
            }
        }
        self.live_plan();
    }

    /// The recording's new bytes into the load of that recording (the one that plays or the staged one).
    pub(super) fn live_pull(&mut self) {
        let Some(taken) = self.live.as_mut().and_then(|l| l.socket.mirror.take()) else {
            return;
        };
        for staged in [false, true] {
            let fits = self.live_load(staged).is_some_and(|l| {
                l.feed.is_some() && l.recording_id == taken.id && l.generation == taken.generation
            });
            if !fits {
                continue;
            }
            let mut failed = None;
            self.live_with_load(staged, |load, player| {
                if let (Some(feed), loader) = (
                    load.live.as_mut().and_then(|l| l.feed.as_mut()),
                    &mut load.loader,
                ) {
                    failed = feed.push(&taken.bytes, taken.from, player, loader).err();
                }
            });
            if let Some(e) = failed {
                eprintln!("live: the recording does not read ({e})");
            }
            return;
        }
    }
}

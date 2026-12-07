//! The server's text messages: the join's state, a refused join, replies and events by `type`.

use bsr_shell_core::json::{self, Json};

use super::requests::Settled;
use super::{code_of, is_player_id, Event, LiveSocket, Output, CLOSE_NORMAL};
use crate::js::present;

impl LiveSocket {
    /// PROTOCOL 1.1: a join's playerId may be an alias or a linked account id; the server answers with the main id
    /// (state.playerId, a refused join's error too), which later joins name.
    fn resolve(&mut self, id: Option<&Json>) {
        let resolved = match id {
            None | Some(Json::Null) => String::new(),
            Some(id) => id.to_js_string(),
        };
        if !is_player_id(&resolved) || resolved == self.player_id {
            return;
        }
        let requested = std::mem::replace(&mut self.player_id, resolved.clone());
        self.emit(Event::Resolved {
            player_id: resolved,
            requested,
        });
    }

    fn joined_state(&mut self, msg: Json) {
        self.resolve(msg.get("playerId"));
        let epoch = msg.get("epoch");
        let fresh = matches!((&self.epoch, epoch), (Some(held), Some(epoch)) if held != epoch);
        let reconnect = self.connects > 1;
        if let Some(epoch) = epoch {
            self.epoch = (*epoch != Json::Null).then(|| epoch.clone());
        }
        if fresh {
            self.last_seq = 0.0;
            self.last_chat_seq = 0.0;
        }
        self.attempt = 0;
        self.joined = true;
        self.state = Some(msg.clone());
        if let Some(seq) = msg.get("seq").and_then(Json::as_f64) {
            self.last_seq = self.last_seq.max(seq);
        }
        let channel = present(Some(&msg), "channel");
        let recording = present(channel, "recording");
        self.mirror.joined(recording, fresh);
        let in_map = channel
            .and_then(|channel| channel.get("activity"))
            .and_then(Json::as_str)
            == Some("map");
        let fetch = recording.is_some()
            && (in_map
                || self
                    .mirror
                    .recording
                    .as_ref()
                    .is_some_and(|recording| !recording.bytes.is_empty()));
        self.emit(Event::State {
            msg,
            reconnect,
            fresh,
        });
        // while a map plays, or resuming what we hold
        if fetch && self.defer_state_fetch {
            self.state_fetch = true;
        } else if fetch {
            self.fetch_recording();
        }
    }

    pub(super) fn join_failed(&mut self, error: Json) {
        if matches!(code_of(&error), Some("forbidden" | "bad_request")) {
            self.resolve(error.get("playerId"));
            self.refusal = Some(error.clone());
            self.emit(Event::Refused(error));
            if let Some(socket) = self.socket {
                self.outputs.push(Output::Close {
                    socket,
                    code: CLOSE_NORMAL,
                    reason: "refused".into(),
                });
            }
            return;
        }
        if code_of(&error) == Some("closed") {
            return;
        }
        self.emit(Event::Error(error));
    }

    pub(super) fn message(&mut self, text: &str) {
        let Ok(msg) = json::parse(text) else { return };
        if !matches!(msg, Json::Obj(_)) {
            return;
        }
        let kind = msg.get("type").and_then(Json::as_str).map(str::to_owned);
        let kind = kind.as_deref();
        if let Some(seq) = msg.get("seq").and_then(Json::as_f64) {
            if kind != Some("state") {
                self.last_seq = self.last_seq.max(seq);
            }
        }
        if kind == Some("chat") {
            let seq = present(Some(&msg), "message")
                .and_then(|message| message.get("seq"))
                .and_then(Json::as_f64);
            if let Some(seq) = seq {
                self.last_chat_seq = self.last_chat_seq.max(seq);
            }
        }
        if kind == Some("recording") {
            let recording = present(Some(&msg), "recording");
            match msg.get("event").and_then(Json::as_str) {
                Some("started") => self.mirror.started(recording),
                Some("ended") => self.mirror.ended(recording),
                _ => {}
            }
        }
        if kind == Some("replay") {
            self.mirror.header(&msg);
        }
        let request_id = msg.get("requestId").and_then(Json::as_str);
        let waiting = request_id
            .and_then(|id| self.pending.iter().position(|pending| pending.0 == id))
            .map(|k| self.pending.remove(k));
        let waited = waiting.is_some();
        if let Some((request_id, waiter, timer)) = waiting {
            self.clear_timer(Some(timer));
            let result = if kind == Some("error") {
                Err(msg.clone())
            } else {
                Ok(msg.clone())
            };
            self.settled.push_back(Settled {
                request_id,
                waiter,
                result,
            });
        }
        if kind == Some("state") {
            self.joined_state(msg);
            return;
        }
        if kind == Some("error") && !waited {
            self.emit(Event::Error(msg.clone()));
        }
        if let Some(kind) = kind.filter(|kind| !kind.is_empty()) {
            self.emit(Event::Message {
                kind: kind.to_owned(),
                msg,
            });
        }
    }
}

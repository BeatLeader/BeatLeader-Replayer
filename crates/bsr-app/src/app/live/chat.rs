//! The live chat: history on join and catch-up after a reconnect, the channel's events into the model, the panel's own
//! state (the tab, the drawer, the composer's error line, the notes); whether the panel is open, kept.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::texts::ChatError;
use bsr_shell_live::chat::ChatModel;
use serde_json::json;

use super::actions::ChatTab;
use super::commands::Pending;
use crate::app::App;
use crate::net::{Cache, Reply};

/// state.json: "1" hidden, "0" shown.
const HIDDEN_KEY: &str = "liveChatHidden";
const MOD_LOG_KEPT: usize = 50;
const OUTCOMES_KEPT: usize = 32;
/// ms a refusal without a wait stays under the composer.
const ERROR_MS: f64 = 6000.0;
/// ms the tools' and the queue's notes show.
pub(super) const NOTE_MS: f64 = 8000.0;

/// A refusal under the composer; `until`: the wait it names is over then.
pub(super) struct ShownError {
    pub(super) error: ChatError,
    pub(super) at: f64,
    pub(super) until: Option<f64>,
}

/// The `@` dropdown's people: the server's chatters for its query, the last answer kept while the next is asked for.
#[derive(Default)]
pub(super) struct Mentions {
    pub(super) open: bool,
    pub(super) query: String,
    /// ms (wall) the next ask goes out.
    pub(super) due: Option<f64>,
    pub(super) token: u64,
    pub(super) items: Vec<Json>,
}

pub(crate) struct LiveChat {
    pub(super) model: ChatModel,
    pub(super) hidden: bool,
    pub(super) unread: usize,
    pub(super) at_bottom: bool,
    pub(super) tab: ChatTab,
    pub(super) mod_open: bool,
    pub(super) show_board: bool,
    pub(super) board_refused: bool,
    pub(super) queue_refused: bool,
    pub(super) pending: HashMap<String, Pending>,
    pub(super) error: Option<ShownError>,
    pub(super) sending: bool,
    /// The panel's asked-for commands, answered: their tickets.
    pub(super) outcomes: VecDeque<(u64, Result<(), ChatError>)>,
    pub(super) mentions: Mentions,
    pub(super) mod_list: Option<Json>,
    pub(super) mod_log: Vec<Json>,
    pub(super) tools_note: Option<(String, f64)>,
    pub(super) queue_note: Option<(String, bool, f64)>,
    pub(super) emote_file: Option<PathBuf>,
    /// The emote upload on its way: its request and code.
    pub(super) emote_upload: Option<u64>,
    pub(super) upload_code: String,
}

impl LiveChat {
    pub(super) fn new(hidden: bool) -> LiveChat {
        LiveChat {
            model: ChatModel::default(),
            hidden,
            unread: 0,
            at_bottom: true,
            tab: ChatTab::Chat,
            mod_open: false,
            show_board: false,
            board_refused: false,
            queue_refused: false,
            pending: HashMap::new(),
            error: None,
            sending: false,
            outcomes: VecDeque::new(),
            mentions: Mentions::default(),
            mod_list: None,
            mod_log: Vec::new(),
            tools_note: None,
            queue_note: None,
            emote_file: None,
            emote_upload: None,
            upload_code: String::new(),
        }
    }

    pub(super) fn set_error(&mut self, error: Option<ChatError>, now: f64) {
        self.error = error.map(|e| ShownError {
            until: e.retry_after.map(|s| now + s * 1000.0),
            error: e,
            at: now,
        });
    }

    /// The error line's refusal while it shows.
    pub(super) fn live_error(&self, now: f64) -> Option<&ShownError> {
        self.error.as_ref().filter(|e| match e.until {
            Some(until) => now <= until,
            None => now - e.at <= ERROR_MS,
        })
    }

    pub(super) fn outcome(&mut self, ticket: Option<u64>, result: Result<(), ChatError>) {
        let Some(ticket) = ticket else { return };
        self.outcomes.push_back((ticket, result));
        while self.outcomes.len() > OUTCOMES_KEPT {
            self.outcomes.pop_front();
        }
    }

    pub(super) fn tools_say(&mut self, text: String, now: f64) {
        self.tools_note = Some((text, now));
    }

    pub(super) fn queue_say(&mut self, text: String, bad: bool, now: f64) {
        self.queue_note = Some((text, bad, now));
    }
}

impl App {
    /// The viewer's own choice once made, else open on a wide window, closed on a narrow one.
    pub(super) fn live_chat_hidden_saved(&self) -> bool {
        match self.store.text(HIDDEN_KEY).as_deref() {
            Some(saved) => saved == "1",
            None => !self.opts.wide,
        }
    }

    pub(crate) fn live_chat_toggle(&mut self) {
        let Some(live) = self.live.as_mut().filter(|_| !self.opts.view.stream) else {
            return;
        };
        let chat = &mut live.chat;
        chat.hidden = !chat.hidden;
        if !chat.hidden {
            chat.unread = 0;
            chat.at_bottom = true;
        }
        let hidden = chat.hidden;
        self.store
            .set(HIDDEN_KEY, Json::str(if hidden { "1" } else { "0" }));
        self.event("liveChat", json!({"hidden": hidden}));
    }

    pub(super) fn live_chat_state(&mut self, msg: &Json, fresh: bool) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let fetch_info = live.chat.model.state(msg, fresh);
        let history = live.chat.model.history_request().fields();
        let requests = live.chat.model.has("requests");
        let moderator = live
            .chat
            .model
            .you
            .as_ref()
            .is_some_and(|y| y.can_moderate());
        self.live_ask("chatHistory", history, Pending::History);
        if fetch_info {
            self.live_load_info();
        }
        if requests {
            self.live_load_queue();
        }
        if moderator {
            self.live_load_mod_list();
        }
    }

    pub(super) fn live_chat_message(&mut self, kind: &str, msg: &Json) {
        let Some(chat) = self.live.as_mut().map(|l| &mut l.chat) else {
            return;
        };
        let field = |key: &str| msg.get(key).filter(|v| v.truthy());
        let model = &mut chat.model;
        match kind {
            "chat" => {
                if let Some(message) = field("message") {
                    let away = chat.hidden || !chat.at_bottom || chat.tab != ChatTab::Chat;
                    if model.add(message) && away {
                        chat.unread += 1;
                    }
                }
            }
            "messageDeleted" => {
                model.deleted(msg.get("messageId").unwrap_or(&Json::Null));
            }
            "userCleared" => {
                model.user_cleared(msg.get("userId").unwrap_or(&Json::Null));
            }
            "chatCleared" => {
                model.cleared();
            }
            "pinned" => model.set_pinned(field("message")),
            "poll" => model.set_poll(field("poll")),
            "pollVote" => model.voted(
                msg.get("pollId").unwrap_or(&Json::Null),
                msg.get("option").unwrap_or(&Json::Null),
            ),
            "settings" => model.set_settings(field("settings")),
            "you" => model.set_you(field("you")),
            // a reply comes through its command
            "channelInfo" if msg.get("requestId").is_none() => model.set_info(msg),
            "queue" if msg.get("requestId").is_none() => model.set_queue(Some(msg)),
            "quizResult" => model.quiz_result(msg),
            "modLog" => {
                if let Some(entry) = msg.get("entry") {
                    chat.mod_log.insert(0, entry.clone());
                    chat.mod_log.truncate(MOD_LOG_KEPT);
                }
            }
            _ => {}
        }
    }

    /// A picture the live view draws (the channel's avatar, emotes, covers), fetched once.
    pub(super) fn live_want_image(&mut self, url: &str) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let dev = live
            .dev_origin
            .as_ref()
            .is_some_and(|origin| url.starts_with(&format!("{origin}/")));
        if url.is_empty()
            || live.images.contains_key(url)
            || !(dev || super::super::image_host_allowed(url))
        {
            return;
        }
        live.images.insert(url.to_owned(), None);
        let request = self.net.get(url, Cache::Immutable, false);
        if let Some(live) = self.live.as_mut() {
            live.image_requests.push((request, url.to_owned()));
        }
    }

    /// The channel's profile (its name and avatar for a refused join); a 404: no such player.
    pub(super) fn live_fetch_profile(&mut self) {
        let Some(id) = self.live.as_ref().map(|l| l.player_id.clone()) else {
            return;
        };
        let url = format!(
            "{}/player/{}?stats=false",
            bsr_shell_core::sources::api_url("replayer.beatleader.com"),
            bsr_shell_core::sources::encode_component(&id)
        );
        let request = self.net.get(&url, Cache::Mutable, false);
        if let Some(live) = self.live.as_mut() {
            live.profile.request = Some(request);
        }
    }

    /// The live view's requests answered.
    pub(in crate::app) fn live_reply(&mut self, reply: &Reply) -> bool {
        if self.live_upload_reply(reply) || self.live_up_next_reply(reply) {
            return true;
        }
        let Some(live) = self.live.as_mut() else {
            return false;
        };
        if live.profile.request == Some(reply.id) {
            live.profile.request = None;
            if reply.status == Some(404) {
                live.profile.missing = true;
            } else if let Ok(bytes) = &reply.result {
                let profile: serde_json::Value = serde_json::from_slice(bytes).unwrap_or_default();
                let text = |k: &str| {
                    profile[k]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                };
                live.profile.name = text("name");
                live.profile.avatar = text("avatar");
            }
            let offline = matches!(live.card, Some((super::CardKind::Offline, _)));
            if offline && live.profile.missing && live.name() == live.player_id {
                live.card = Some((super::CardKind::Missing, String::new()));
            }
            return true;
        }
        let Some(k) = live
            .image_requests
            .iter()
            .position(|(id, _)| *id == reply.id)
        else {
            return false;
        };
        let (_, url) = live.image_requests.remove(k);
        if let Ok(bytes) = &reply.result {
            live.images
                .insert(url, Some(std::sync::Arc::new(bytes.clone())));
        }
        true
    }
}

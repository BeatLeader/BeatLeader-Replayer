//! The chat's commands: what the panel asks (posting, votes, moderation, the queue, the tools), what the view loads on
//! its own (history, the channel's info, the queue, the moderation list, the quiz leaderboard, the `@` dropdown's
//! people), and their replies.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::texts::ChatError;
use serde_json::json;

use super::actions::{ChannelAction, ChatTab, CommandRequest, LiveAction, Route};
use super::wall_ms;
use crate::app::App;

const CHATTERS_LIMIT: f64 = 8.0;
/// ms a typed `@` query waits before it is asked for.
const CHATTERS_DELAY_MS: f64 = 120.0;
const LEADERBOARD_LIMIT: f64 = 10.0;

pub(super) enum Pending {
    History,
    Info,
    Queue,
    ModList,
    Leaderboard,
    Chatters(u64),
    Auth,
    Send(u64),
    Vote,
    Panel(CommandRequest),
}

fn code(e: &Json) -> Option<&str> {
    e.get("code").and_then(Json::as_str)
}

impl App {
    /// A command once joined; its reply comes back to `pending`.
    pub(super) fn live_ask(&mut self, action: &str, fields: Vec<(String, Json)>, pending: Pending) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        match live.socket.command(action, fields) {
            Ok(id) => {
                live.chat.pending.insert(id, pending);
            }
            Err(e) => self.live_refused_at_once(pending, &e),
        }
    }

    /// A command the socket could not send (not joined): answered as the server's refusal.
    fn live_refused_at_once(&mut self, pending: Pending, e: &Json) {
        match pending {
            Pending::Send(_) | Pending::Vote | Pending::Panel(_) => {
                self.live_answered(pending, Err(e.clone()));
            }
            _ => {}
        }
    }

    pub(super) fn live_load_info(&mut self) {
        self.live_ask("channelInfo", Vec::new(), Pending::Info);
    }

    /// A server that refuses it (e.g. to a guest): no Queue tab, no error.
    pub(super) fn live_load_queue(&mut self) {
        self.live_ask("getQueue", Vec::new(), Pending::Queue);
    }

    pub(super) fn live_load_mod_list(&mut self) {
        self.live_ask("modList", Vec::new(), Pending::ModList);
    }

    fn live_load_leaderboard(&mut self) {
        let fields = vec![("limit".to_owned(), Json::Num(LEADERBOARD_LIMIT))];
        self.live_ask("quizLeaderboard", fields, Pending::Leaderboard);
    }

    pub(super) fn live_chat_reply(&mut self, request_id: &str, result: Result<Json, Json>) {
        let Some(pending) = self
            .live
            .as_mut()
            .and_then(|l| l.chat.pending.remove(request_id))
        else {
            return;
        };
        self.live_answered(pending, result);
    }

    fn live_answered(&mut self, pending: Pending, result: Result<Json, Json>) {
        let now = wall_ms();
        let name = self.live.as_ref().map(|l| l.name()).unwrap_or_default();
        let Some(chat) = self.live.as_mut().map(|l| &mut l.chat) else {
            return;
        };
        match (pending, result) {
            (Pending::History, Ok(msg)) => chat.model.history(&msg),
            (Pending::Info, Ok(msg)) => chat.model.set_info(&msg),
            (Pending::Queue, Ok(msg)) => {
                chat.queue_refused = false;
                chat.model.set_queue(Some(&msg));
            }
            (Pending::Queue, Err(e)) => chat.queue_refused |= code(&e) != Some("closed"),
            (Pending::ModList, Ok(msg)) => chat.mod_list = Some(msg),
            (Pending::Leaderboard, Ok(msg)) => chat.model.set_leaderboard(Some(&msg)),
            (Pending::Leaderboard, Err(e)) => {
                if code(&e) != Some("closed") {
                    chat.board_refused = true;
                    chat.show_board = false;
                }
            }
            (Pending::Chatters(token), Ok(msg)) => {
                let you = chat.model.you.as_ref().and_then(|y| y.id.clone());
                let m = &mut chat.mentions;
                if token == m.token && m.open {
                    m.items = msg
                        .get("chatters")
                        .and_then(Json::as_array)
                        .unwrap_or(&[])
                        .iter()
                        .filter(|u| {
                            you.is_none() || u.get("id").and_then(Json::as_str) != you.as_deref()
                        })
                        .cloned()
                        .collect();
                }
            }
            (Pending::Auth, Ok(msg)) => {
                if let Some(you) = msg.get("you").filter(|y| y.truthy()) {
                    chat.model.set_you(Some(you));
                }
                self.event("liveAuth", json!({"ok": true}));
                self.live_after_auth();
            }
            (Pending::Auth, Err(e)) => {
                let code = code(&e).unwrap_or("").to_owned();
                self.event("liveAuth", json!({"ok": false, "code": code}));
            }
            (Pending::Send(ticket), result) => {
                chat.sending = false;
                match result {
                    Ok(_) => {
                        chat.set_error(None, now);
                        chat.outcome(Some(ticket), Ok(()));
                    }
                    Err(e) => {
                        let e = ChatError::of(&e);
                        chat.set_error(Some(e.clone()), now);
                        chat.outcome(Some(ticket), Err(e));
                    }
                }
            }
            (Pending::Vote, Err(e)) => chat.set_error(Some(ChatError::of(&e)), now),
            (Pending::Panel(request), result) => {
                let reload_mods = result.is_ok()
                    && request.action.changes_mod_list()
                    && matches!(request.route, Route::Composer | Route::Tools);
                let reload_board =
                    result.is_ok() && request.action == ChannelAction::ResetQuizLeaderboard;
                self.live_panel_answered(request, result, &name, now);
                if reload_mods {
                    self.live_load_mod_list();
                }
                if reload_board {
                    self.live_load_leaderboard();
                }
            }
            _ => {}
        }
    }

    fn live_panel_answered(
        &mut self,
        request: CommandRequest,
        result: Result<Json, Json>,
        name: &str,
        now: f64,
    ) {
        let Some(chat) = self.live.as_mut().map(|l| &mut l.chat) else {
            return;
        };
        let composer = matches!(request.route, Route::Composer | Route::Tools);
        match result {
            Ok(_) => {
                if composer && chat.error.is_some() {
                    chat.set_error(None, now);
                }
                if let Some(text) = request.done {
                    match request.route {
                        Route::Queue => chat.queue_say(text, false, now),
                        _ => chat.tools_say(text, now),
                    }
                }
                chat.outcome(request.ticket, Ok(()));
            }
            Err(e) => {
                let e = ChatError::of(&e);
                if composer {
                    chat.set_error(Some(e.clone()), now);
                }
                if request.route == Route::Queue {
                    let text = bsr_shell_live::chat::texts::error_text(&e, name);
                    chat.queue_say(text, true, now);
                }
                chat.outcome(request.ticket, Err(e));
            }
        }
    }

    pub(crate) fn live_action(&mut self, action: LiveAction) {
        let now = wall_ms();
        let Some(chat) = self.live.as_mut().map(|l| &mut l.chat) else {
            return;
        };
        match action {
            LiveAction::Tab(tab) => {
                chat.tab = tab;
                let load_queue = tab == ChatTab::Queue
                    && chat.model.queue.is_none()
                    && chat.model.has("requests");
                if tab == ChatTab::Chat {
                    chat.unread = 0;
                    chat.at_bottom = true;
                }
                if load_queue {
                    self.live_load_queue();
                }
            }
            LiveAction::ModDrawer => {
                chat.mod_open = !chat.mod_open;
                if chat.mod_open {
                    self.live_load_mod_list();
                }
            }
            LiveAction::Board => {
                chat.show_board = !chat.show_board;
                if chat.show_board {
                    self.live_load_leaderboard();
                }
            }
            LiveAction::AtBottom(at) => {
                chat.at_bottom = at;
                if at {
                    chat.unread = 0;
                }
            }
            LiveAction::Send { ticket, fields } => {
                chat.sending = true;
                self.live_ask("chat", fields, Pending::Send(ticket));
            }
            LiveAction::Vote(option) => {
                let poll = chat.model.poll.as_ref().filter(|p| {
                    p.get("status").and_then(Json::as_str) == Some("active")
                        && p.get("myVote") == Some(&Json::Null)
                });
                let Some(id) = poll.and_then(|p| p.get("id")).cloned() else {
                    return;
                };
                let fields = vec![("pollId".to_owned(), id), ("option".to_owned(), option)];
                self.live_ask("vote", fields, Pending::Vote);
            }
            LiveAction::Command(request) => {
                let fields = request.fields.clone();
                self.live_ask(request.action.as_str(), fields, Pending::Panel(request));
            }
            LiveAction::Chatters(query) => {
                let m = &mut chat.mentions;
                m.token += 1;
                match query {
                    None => {
                        m.open = false;
                        m.items.clear();
                        m.due = None;
                    }
                    Some(query) => {
                        m.open = true;
                        let delay = if query.is_empty() {
                            0.0
                        } else {
                            CHATTERS_DELAY_MS
                        };
                        m.query = query;
                        m.due = Some(now + delay);
                    }
                }
                self.live_tick_chatters();
            }
            LiveAction::PickEmoteFile => {
                self.apply(crate::ui::Action::FileDialog(
                    crate::platform::FileDialog::EmoteImage,
                ));
            }
            LiveAction::UploadEmote { code, global } => self.live_upload_emote(&code, global),
            LiveAction::ToolsNote(text) => chat.tools_say(text, now),
            LiveAction::QueueNote(text) => chat.queue_say(text, true, now),
        }
    }

    /// The `@` dropdown's ask, once its query rested.
    pub(super) fn live_tick_chatters(&mut self) {
        let now = wall_ms();
        let Some(m) = self.live.as_mut().map(|l| &mut l.chat.mentions) else {
            return;
        };
        if !m.due.is_some_and(|due| now >= due) {
            return;
        }
        m.due = None;
        let token = m.token;
        let query = bsr_shell_core::number::js_trim(&m.query).to_owned();
        let mut fields = Vec::new();
        if !m.query.is_empty() {
            fields.push(("query".to_owned(), Json::Str(query)));
        }
        fields.push(("limit".to_owned(), Json::Num(CHATTERS_LIMIT)));
        self.live_ask("chatters", fields, Pending::Chatters(token));
    }

    pub(super) fn live_send_auth(&mut self, token: String) {
        let fields = vec![("token".to_owned(), Json::Str(token))];
        self.live_ask("auth", fields, Pending::Auth);
    }

    /// Logged in on a joined connection: what a moderator or a member loads.
    fn live_after_auth(&mut self) {
        let Some(chat) = self.live.as_ref().map(|l| &l.chat) else {
            return;
        };
        let moderator = chat.model.you.as_ref().is_some_and(|y| y.can_moderate());
        let requests = chat.model.has("requests") && chat.model.queue.is_none();
        if moderator {
            self.live_load_mod_list();
        }
        if requests {
            self.live_load_queue();
        }
    }
}

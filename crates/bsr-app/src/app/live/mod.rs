//! Watching a player live (?live=<channel>): BeatLeader's live streaming shown with the replay player.
//!   - map: the channel's recording plays as a growing replay `delay` behind its newest frame, the song in sync: held at
//!     the edge (no frames: a pause, a slow link), caught up when far behind, seekable back; Go live returns to the edge.
//!   - menu: the streamer's head and hands as an open-ended replay of a stand-in empty map.
//!   - offline / private / friends-only / no such player: a card.
//!
//! One timeline at one delay: every phase (a recording, the menu movement between two) plays from its own first frame
//! once the phase before it reached its last one. The next phase is staged beside the one that plays and swapped in on
//! one frame when it plays in the environment loaded; else it loads unstaged at its turn with the canvas kept.

mod actions;
mod chat;
mod clock;
mod commands;
mod emotes;
mod events;
mod feed;
mod loads;
mod panel;
mod panel_drawer;
mod panel_poll;
mod panel_tabs;
mod phases;
mod upnext;
mod view;

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_live::socket::LiveSocket;
use serde_json::json;

use super::App;
use crate::live::transport::Connection;

pub(crate) use actions::{ChannelAction, ChatTab, CommandRequest, LiveAction, Route};
pub(crate) use bsr_shell_live::view::{CardKind, PillState};
pub(crate) use chat::LiveChat;
use feed::{LiveFeed, MenuFeed};
pub(crate) use panel::{ChatPanel, EmotePicker, MessageLine, NameColor, Piece, Pinned};
pub(crate) use panel_drawer::{ModDrawer, Person};
pub(crate) use panel_poll::{Board, PollCard};
pub(crate) use panel_tabs::{AboutTab, QueueBox, QueueItem, QueueMenu, QueueTab};
pub(crate) use upnext::UpNextCard;
pub(crate) use view::LiveUi;

/// s behind the newest frame (?liveDelay=), the menu's too.
const DEFAULT_DELAY: f64 = 2.0;
const MIN_DELAY: f64 = 0.5;
const MAX_DELAY: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConnectionState {
    Connecting,
    Open,
    Joined,
    Reconnecting,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LiveKind {
    Map,
    Menu,
}

/// Where a phase starts: after another phase its first frame, a join or Go live `delay` behind its newest one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum From {
    First,
    Live,
}

/// The live view's side of a load.
pub(super) struct LiveLoad {
    pub(super) kind: LiveKind,
    /// The recording's id (Null for a menu) and the mirror's generation it belongs to.
    pub(super) recording_id: Json,
    pub(super) generation: u32,
    pub(super) summary: Option<Json>,
    pub(super) feed: Option<LiveFeed>,
    pub(super) menu: Option<MenuFeed>,
    /// A menu's intermission.
    pub(super) inter: u64,
    pub(super) scene: Option<String>,
    pub(super) from: From,
    /// A recording ended without its end section.
    pub(super) end_type: Option<String>,
    /// ms (the app's clock) since a staged switch's turn came.
    pub(super) due_since: Option<f64>,
}

/// The menu movement since the last recording ended.
pub(super) struct Intermission {
    pub(super) serial: u64,
    /// That recording's id.
    pub(super) rec: Json,
    pub(super) messages: Vec<Vec<u8>>,
    /// A recording started since.
    pub(super) over: bool,
}

#[derive(Default)]
pub(super) struct Profile {
    pub(super) request: Option<u64>,
    pub(super) name: Option<String>,
    pub(super) avatar: Option<String>,
    pub(super) missing: bool,
}

pub(crate) struct LiveView {
    socket: LiveSocket,
    connection: Option<(u32, Connection)>,
    pub(super) delay: f64,
    /// The channel shown: the id opened, or the main id an alias resolved to.
    pub(super) player_id: String,
    opened: String,
    pub(super) channel: Option<Json>,
    pub(super) following: bool,
    pub(super) holding: bool,
    pub(super) user_paused: bool,
    /// ms on the app's clock.
    pub(super) ended_at: Option<f64>,
    pub(super) end_type: Option<String>,
    pub(super) last_scene: Option<String>,
    pub(super) connection_state: ConnectionState,
    pub(super) profile: Profile,
    pub(super) card: Option<(CardKind, String)>,
    pub(super) inter: Option<Intermission>,
    inter_serial: u64,
    /// A recording whose map's environment is another one: loaded unstaged at its turn.
    pub(super) unstaged: Option<Json>,
    pub(super) chat: LiveChat,
    pub(super) up_next: upnext::UpNext,
    pub(super) socket_url: String,
    /// The dev socket's http origin: its own pictures load too.
    pub(super) dev_origin: Option<String>,
    /// The login the socket last presented (account::generation), and a token on its way for `auth`.
    login_seen: u64,
    auth_token: Option<std::sync::mpsc::Receiver<Option<String>>>,
    /// Pictures by URL: the channel's avatar, emotes, covers.
    pub(super) images: HashMap<String, Option<Arc<Vec<u8>>>>,
    image_requests: Vec<(u64, String)>,
    pub(super) applies: u64,
    pub(super) holds: u64,
    pub(super) catch_ups: u64,
}

/// The server's clock is unix ms.
pub(super) fn wall_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

impl LiveView {
    fn new(player_id: &str, url: &str, delay: f64, chat_hidden: bool) -> LiveView {
        let dev_origin = url::Url::parse(url)
            .ok()
            .filter(|u| u.scheme() == "ws")
            .map(|u| {
                let mut origin = u.origin().ascii_serialization();
                origin.replace_range(..2, "http");
                origin
            });
        LiveView {
            socket: LiveSocket::new(url, player_id, true, wall_ms(), Box::new(fastrand::f64)),
            connection: None,
            delay,
            player_id: player_id.to_owned(),
            opened: player_id.to_owned(),
            channel: None,
            following: true,
            holding: false,
            user_paused: false,
            ended_at: None,
            end_type: None,
            last_scene: None,
            connection_state: ConnectionState::Connecting,
            profile: Profile::default(),
            card: Some((CardKind::Connecting, String::new())),
            inter: None,
            inter_serial: 0,
            unstaged: None,
            chat: LiveChat::new(chat_hidden),
            up_next: upnext::UpNext::default(),
            socket_url: url.to_owned(),
            dev_origin,
            login_seen: crate::account::generation(),
            auth_token: None,
            images: HashMap::new(),
            image_requests: Vec::new(),
            applies: 0,
            holds: 0,
            catch_ups: 0,
        }
    }

    /// The channel this view shows: the id it was opened with or the main id that alias resolved to (any case).
    pub(super) fn shows(&self, id: &str) -> bool {
        id.eq_ignore_ascii_case(&self.player_id) || id.eq_ignore_ascii_case(&self.opened)
    }

    pub(super) fn name(&self) -> String {
        self.channel_text("name")
            .or_else(|| self.profile.name.clone())
            .unwrap_or_else(|| self.player_id.clone())
    }

    pub(super) fn channel_text(&self, key: &str) -> Option<String> {
        self.channel
            .as_ref()?
            .get(key)
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    pub(super) fn channel_recording(&self) -> Option<&Json> {
        self.channel
            .as_ref()?
            .get("recording")
            .filter(|r| r.truthy())
    }

    pub(super) fn activity(&self) -> Option<String> {
        self.channel_text("activity")
    }

    fn new_inter(&mut self, rec: Json, messages: Vec<Vec<u8>>) -> Intermission {
        self.inter_serial += 1;
        Intermission {
            serial: self.inter_serial,
            rec,
            messages,
            over: false,
        }
    }

    pub(super) fn generation(&self) -> u32 {
        self.socket.mirror.generation
    }

    pub(super) fn server_now(&self) -> f64 {
        self.socket.server_now()
    }
}

impl App {
    /// The app's clock in ms.
    pub(super) fn live_now(&self) -> f64 {
        self.audio.now() * 1000.0
    }

    /// Opens the live view of `channel`; the view already showing it goes live.
    pub(super) fn open_live(&mut self, channel: &str) {
        if self.live.as_ref().is_some_and(|l| l.shows(channel)) {
            self.go_live();
            return;
        }
        self.leave_live();
        self.drop_pending();
        if self.load.is_some() {
            self.clear_load();
        }
        let url = bsr_shell_live::channel::live_socket_url(
            self.opts.live_socket.as_deref(),
            self.opts.live_as.as_deref(),
        );
        if url.ignored {
            eprintln!("live: ?liveSocket= names a host other than localhost / 127.0.0.1 / [::1]: the BeatLeader server is used");
        }
        let delay = self
            .opts
            .live_delay
            .filter(|d| *d != 0.0 && !d.is_nan())
            .unwrap_or(DEFAULT_DELAY)
            .clamp(MIN_DELAY, MAX_DELAY);
        let chat_hidden = self.opts.view.stream || self.live_chat_hidden_saved();
        let mut live = LiveView::new(channel, &url.url, delay, chat_hidden);
        live.socket.start();
        self.live = Some(live);
        self.live_fetch_profile();
        self.event(
            "live",
            json!({"channel": channel, "socket": url.url, "dev": url.dev, "delay": delay}),
        );
        self.live_pump();
    }

    /// For good (another load, Home): the socket closed, no more loads.
    pub(super) fn leave_live(&mut self) {
        let Some(mut live) = self.live.take() else {
            return;
        };
        live.socket.stop();
        let _ = live.socket.take_outputs();
        if let Some((_, connection)) = live.connection.take() {
            connection.close(1000, "leave");
        }
        self.event("liveLeft", json!({"channel": live.player_id}));
    }

    /// The socket's news and what it sends, once per frame (and after a command).
    pub(in crate::app) fn live_pump(&mut self) {
        loop {
            let Some(live) = self.live.as_mut() else {
                return;
            };
            live.socket.advance(wall_ms());
            if let Some((id, connection)) = &live.connection {
                let id = *id;
                for message in connection.poll() {
                    use crate::live::transport::Inbound;
                    match message {
                        Inbound::Opened => live.socket.opened(id),
                        Inbound::Text(text) => live.socket.text(id, &text),
                        Inbound::Binary(bytes) => live.socket.binary(id, &bytes),
                        Inbound::Closed { code, reason } => {
                            live.socket.closed(id, code.map(f64::from), &reason)
                        }
                    }
                }
            }
            let events = live.drive_outputs();
            if events.is_empty() {
                self.live_tick_chatters();
                self.live_tick_join_wait();
                self.live_tick_login();
                return;
            }
            for event in events {
                self.live_event(event);
            }
        }
    }
}

impl App {
    /// A login made while watching: the joined connection presents its token (PROTOCOL 1: the `auth` command).
    fn live_tick_login(&mut self) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let generation = crate::account::generation();
        if generation != live.login_seen {
            live.login_seen = generation;
            live.auth_token = crate::account::signed_in().then(|| {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::account::access_token());
                });
                rx
            });
        }
        let Some(token) = live.auth_token.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        live.auth_token = None;
        if let Some(token) = token {
            self.live_send_auth(token);
        }
    }
}

impl LiveView {
    /// The socket's outputs carried out; its events back.
    fn drive_outputs(&mut self) -> Vec<bsr_shell_live::socket::Event> {
        use bsr_shell_live::socket::Output;
        let mut events = Vec::new();
        for output in self.socket.take_outputs() {
            match output {
                Output::Connect { socket, url } => {
                    let connection = Connection::open(&url, crate::account::access_token);
                    self.connection = Some((socket, connection));
                }
                Output::Send { socket, text } => {
                    if let Some((id, connection)) = &self.connection {
                        if *id == socket {
                            connection.send(text);
                        }
                    }
                }
                Output::Close {
                    socket,
                    code,
                    reason,
                } => {
                    if self
                        .connection
                        .as_ref()
                        .is_some_and(|(id, _)| *id == socket)
                    {
                        if let Some((_, connection)) = self.connection.take() {
                            connection.close(code, &reason);
                        }
                    }
                }
                Output::Event(e) => events.push(e),
            }
        }
        events
    }
}

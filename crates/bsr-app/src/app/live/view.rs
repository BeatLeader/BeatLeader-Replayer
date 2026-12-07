//! The live view as the UI draws it: the LIVE pill after the song's time, the channel's card, the chat panel, the Up
//! next card, and the pictures they show.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::Role;
use bsr_shell_live::view::{card_buttons, card_lines, pill, CardKind, Pill, PillInput, PillLoad};

use super::panel::{ChatPanel, Piece};
use super::panel_tabs::QueueItem;
use super::upnext::{CardMoment, UpNextCard};
use super::{ConnectionState, LiveKind};
use crate::app::App;

const SIGN_IN: &str = "https://beatleader.com/signin";

#[derive(Clone, Debug)]
pub(crate) struct Card {
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) avatar: Option<String>,
    pub(crate) login: Option<&'static str>,
    pub(crate) profile: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct LiveUi {
    pub(crate) pill: Pill,
    pub(crate) card: Option<Card>,
    /// The menu has no song: no timeline, time, speed or chips.
    pub(crate) menu: bool,
    /// None: ?stream=1 (no chat drawn).
    pub(crate) chat: Option<Arc<ChatPanel>>,
    pub(crate) chat_hidden: bool,
    pub(crate) unread: usize,
    /// The chat's messages along the recording that plays (0..1 of its length).
    pub(crate) marks: Vec<f32>,
    pub(crate) up_next: Option<UpNextCard>,
    /// The pictures fetched so far, by URL.
    pub(crate) images: Arc<HashMap<String, Arc<Vec<u8>>>>,
}

fn queue_urls(item: &QueueItem, urls: &mut Vec<String>) {
    urls.push(item.cover.clone());
    if let Some((_, avatar)) = &item.requester {
        urls.push(avatar.clone());
    }
}

/// Every picture the panel draws.
fn panel_urls(panel: &ChatPanel, urls: &mut Vec<String>) {
    urls.push(panel.avatar.clone());
    let pieces = panel
        .messages
        .iter()
        .flat_map(|m| m.pieces.iter())
        .chain(panel.pinned.iter().flat_map(|p| p.pieces.iter()));
    for p in pieces {
        if let Piece::Emote { url, .. } = p {
            urls.push(url.clone());
        }
    }
    if let Some(picker) = &panel.emotes {
        urls.extend(
            picker
                .channel
                .iter()
                .chain(&picker.global)
                .map(|e| e.url.clone()),
        );
    }
    urls.extend(panel.chatters.iter().map(|c| c.avatar.clone()));
    if let Some(q) = &panel.queue {
        for item in q.playing.iter().flatten().chain(&q.items).chain(&q.history) {
            queue_urls(item, urls);
        }
    }
    if let Some(tools) = panel.drawer.as_ref().and_then(|d| d.emotes.as_ref()) {
        urls.extend(tools.list.iter().map(|(e, _)| e.url.clone()));
    }
}

impl App {
    fn live_pill(&mut self) -> Option<Pill> {
        let t = self.current_time();
        let now = self.live_now();
        let live = self.live.as_ref()?;
        let load = self.load.as_ref().filter(|l| l.live.is_some()).map(|l| {
            let live_load = l.live.as_ref().unwrap();
            PillLoad {
                menu: live_load.kind == LiveKind::Menu,
                started: l.started,
                keep_canvas: l.keep_canvas,
                finished: l.finished,
                edge: live_load.edge(),
            }
        });
        let newer = live.channel_recording().is_some_and(|r| {
            !self.live_is_current(false, r) && !r.get("finished").is_some_and(Json::truthy)
        });
        Some(pill(&PillInput {
            reconnecting: live.connection_state == ConnectionState::Reconnecting,
            load,
            since_end: live.ended_at.map(|at| now - at),
            end_type: live.end_type.clone(),
            following: live.following,
            delay: live.delay,
            song_time: t,
            newer,
            channel_in_menu: live.activity().as_deref() == Some("menu"),
            status: live.channel_text("status"),
            viewers: live
                .channel
                .as_ref()
                .and_then(|c| c.get("viewers"))
                .and_then(Json::as_f64),
        }))
    }

    fn live_card_view(&self) -> Option<Card> {
        let live = self.live.as_ref()?;
        let (kind, detail) = live.card.as_ref()?;
        let name = live.name();
        let logged_in = live
            .chat
            .model
            .you
            .as_ref()
            .is_some_and(|y| y.role != Some(Role::Anonymous));
        let (title, text) = card_lines(*kind, &name, &live.player_id, detail, logged_in);
        let (login, profile) = card_buttons(*kind);
        let avatar_url = live
            .channel_text("avatar")
            .or_else(|| live.profile.avatar.clone())
            .filter(|_| *kind != CardKind::Missing);
        Some(Card {
            title,
            text,
            avatar: avatar_url,
            login: login.then_some(SIGN_IN),
            profile: profile.then(|| {
                format!(
                    "https://beatleader.com/u/{}",
                    bsr_shell_core::sources::encode_component(&live.player_id)
                )
            }),
        })
    }

    /// When the Up next card shows: the menu, a switch that has to load, the next map starting.
    fn live_up_next_moment(&self) -> Option<CardMoment> {
        let live = self.live.as_ref()?;
        if live.card.is_some() {
            return None;
        }
        let load = self.load.as_ref()?;
        let l = load.live.as_ref()?;
        let starting = l.kind == LiveKind::Menu && live.inter.as_ref().is_some_and(|i| i.over);
        if load.keep_canvas && load.loader.session.is_none() {
            Some(CardMoment::Loading)
        } else if starting {
            Some(CardMoment::Starting)
        } else if l.kind == LiveKind::Menu || load.finished {
            Some(CardMoment::Menu)
        } else {
            None
        }
    }

    /// None without a live view.
    pub(crate) fn live_ui(&mut self) -> Option<LiveUi> {
        let pill = self.live_pill()?;
        // a tick per chat message of the recording that plays
        let duration = self.duration();
        let marks = match (self.live_load(false), &self.live) {
            (Some(l), Some(live)) if l.kind == LiveKind::Map && duration > 0.0 => live
                .chat
                .model
                .marks(&l.recording_id)
                .into_iter()
                .map(|t| (t / duration).clamp(0.0, 1.0) as f32)
                .collect(),
            _ => Vec::new(),
        };
        // ?stream=1 draws no card, no chat and no Up next
        let stream = self.opts.view.stream;
        let card = self.live_card_view().filter(|_| !stream);
        let t = self.current_time();
        let panel = self.live_chat_panel(t).filter(|_| !stream);
        let up_next = self
            .live_up_next_card(self.live_up_next_moment())
            .filter(|_| !stream);
        let mut urls = Vec::new();
        urls.extend(card.as_ref().and_then(|c| c.avatar.clone()));
        if let Some(panel) = &panel {
            panel_urls(panel, &mut urls);
        }
        if let Some(u) = &up_next {
            urls.push(u.cover.clone());
            urls.extend(u.requested_by.as_ref().map(|(_, a)| a.clone()));
        }
        for url in &urls {
            self.live_want_image(url);
        }
        let live = self.live.as_ref()?;
        let images = urls
            .into_iter()
            .filter_map(|u| {
                let bytes = live.images.get(&u)?.clone()?;
                Some((u, bytes))
            })
            .collect();
        Some(LiveUi {
            pill,
            card,
            menu: self
                .live_load(false)
                .is_some_and(|l| l.kind == LiveKind::Menu),
            chat: panel.map(Arc::new),
            chat_hidden: live.chat.hidden,
            unread: live.chat.unread,
            marks,
            up_next,
            images: Arc::new(images),
        })
    }
}

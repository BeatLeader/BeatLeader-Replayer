//! The chat panel's Queue tab (PROTOCOL 2.6: what plays, the requests waiting, the last ones played or skipped, the
//! request box, the moderators' actions) and its About tab (PROTOCOL 2.9).

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::texts::{difficulty_label, length_text, queue_rules};
use bsr_shell_live::chat::You;

use super::actions::{ChannelAction, CommandRequest, Route};
use super::chat::NOTE_MS;
use super::panel::{linked, Piece};
use super::wall_ms;
use crate::app::App;

#[derive(Clone, Debug)]
pub(crate) enum QueueMenu {
    Command {
        label: String,
        warn: bool,
        request: CommandRequest,
    },
    /// The request's note, typed in.
    Note,
}

#[derive(Clone, Debug)]
pub(crate) struct QueueItem {
    pub(crate) id: Json,
    pub(crate) position: Option<usize>,
    pub(crate) song: String,
    pub(crate) sub: Option<String>,
    pub(crate) link: String,
    pub(crate) cover: String,
    pub(crate) chips: Vec<(String, bool)>,
    pub(crate) by: String,
    /// The requester's name and avatar; None: a moderator added it.
    pub(crate) requester: Option<(String, String)>,
    pub(crate) note: Option<String>,
    pub(crate) playing: bool,
    pub(crate) next: bool,
    pub(crate) past: bool,
    /// A moderator's actions.
    pub(crate) menu: Vec<QueueMenu>,
    /// The viewer's latest request: it can go (!oops).
    pub(crate) oops: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum QueueBox {
    Login,
    Closed(String),
    Request,
}

#[derive(Clone, Debug)]
pub(crate) struct QueueTab {
    pub(crate) open: bool,
    pub(crate) summary: Option<String>,
    pub(crate) moderator: bool,
    pub(crate) can_clear: bool,
    pub(crate) rules: String,
    /// None: still loading.
    pub(crate) playing: Option<Option<QueueItem>>,
    pub(crate) items: Vec<QueueItem>,
    pub(crate) empty: Option<&'static str>,
    pub(crate) history: Vec<QueueItem>,
    pub(crate) note: Option<(String, bool)>,
    pub(crate) request_box: QueueBox,
}

#[derive(Clone, Debug)]
pub(crate) struct AboutTab {
    pub(crate) description: Vec<Piece>,
    pub(crate) text: String,
    pub(crate) links: Vec<(String, String)>,
    pub(crate) can_edit: bool,
}

fn text(v: &Json, k: &str) -> Option<String> {
    v.get(k).filter(|x| x.truthy()).map(Json::to_js_string)
}

fn item_menu(it: &Json, you: Option<&You>, first: Option<&Json>, playing: bool) -> Vec<QueueMenu> {
    let id = it.get("id").cloned().unwrap_or(Json::Null);
    let key = text(it, "key").unwrap_or_default();
    let song = it
        .get("songName")
        .map_or("undefined".into(), Json::to_js_string);
    let next = it.get("status").and_then(Json::as_str) == Some("next");
    let streamer = you.is_some_and(You::can_edit_about);
    let mut menu = Vec::new();
    let mut add = |label: &str, warn: bool, request: CommandRequest| {
        menu.push(QueueMenu::Command {
            label: label.to_owned(),
            warn,
            request,
        });
    };
    let with_id = |more: Vec<(&str, Json)>| {
        let mut fields = vec![("id".to_owned(), id.clone())];
        fields.extend(more.into_iter().map(|(k, v)| (k.to_owned(), v)));
        fields
    };
    let first_id = first.and_then(|f| f.get("id"));
    if streamer && first_id == it.get("id") && !next {
        add(
            "Set as Up next",
            false,
            CommandRequest::new(ChannelAction::QueueNext, Vec::new(), Route::Queue),
        );
    }
    if streamer && (playing || next) {
        add(
            "Mark as played",
            false,
            CommandRequest::new(ChannelAction::QueueDone, with_id(vec![]), Route::Queue),
        );
        add(
            "Skip it",
            true,
            CommandRequest::new(
                ChannelAction::QueueDone,
                with_id(vec![("skipped", Json::Bool(true))]),
                Route::Queue,
            ),
        );
    }
    if !playing && !next {
        add(
            "Move to the top",
            false,
            CommandRequest::new(
                ChannelAction::QueueMove,
                with_id(vec![("position", Json::Num(0.0))]),
                Route::Queue,
            ),
        );
    }
    menu.push(QueueMenu::Note);
    let mut add = |label: &str, warn: bool, request: CommandRequest| {
        menu.push(QueueMenu::Command {
            label: label.to_owned(),
            warn,
            request,
        });
    };
    if !playing {
        add(
            "Remove",
            true,
            CommandRequest::new(ChannelAction::QueueRemove, with_id(vec![]), Route::Queue),
        );
    }
    add(
        "Block this map",
        true,
        CommandRequest::new(
            ChannelAction::QueueBlock,
            vec![("key".to_owned(), Json::Str(key))],
            Route::Queue,
        )
        .done(format!("{song} can't be requested any more.")),
    );
    if let Some(mapper) = text(it, "mapper") {
        add(
            &format!("Block maps by {mapper}"),
            true,
            CommandRequest::new(
                ChannelAction::QueueBlock,
                vec![("mapper".to_owned(), Json::str(&mapper))],
                Route::Queue,
            )
            .done(format!("Maps by {mapper} can't be requested any more.")),
        );
    }
    let requester = it.get("requestedBy").filter(|r| r.truthy());
    if let Some(r) = requester.filter(|_| you.is_some_and(|y| y.rank() > 2)) {
        let name = r.get("name").map_or("undefined".into(), Json::to_js_string);
        add(
            &format!("Ban {name} from requesting"),
            true,
            CommandRequest::new(
                ChannelAction::RequestBan,
                vec![(
                    "userId".to_owned(),
                    r.get("id").cloned().unwrap_or(Json::Null),
                )],
                Route::Queue,
            )
            .done(format!("{name} can't request any more.")),
        );
    }
    menu
}

struct ItemKind {
    moderator: bool,
    position: Option<usize>,
    playing: bool,
    past: bool,
    oops: bool,
}

fn queue_item(it: &Json, kind: ItemKind, you: Option<&You>, first: Option<&Json>) -> QueueItem {
    let key = text(it, "key").unwrap_or_else(|| "undefined".into());
    let status = it.get("status").and_then(Json::as_str);
    let next = status == Some("next");
    let mut chips = vec![
        (
            difficulty_label(it.get("difficulty").and_then(Json::as_str)),
            true,
        ),
        (
            length_text(it.get("duration").unwrap_or(&Json::Null)),
            false,
        ),
    ];
    if let Some(mode) = text(it, "mode").filter(|m| m != "Standard") {
        chips.push((mode, false));
    }
    if next {
        chips.push(("Up next".into(), false));
    }
    if kind.past {
        chips.push((
            if status == Some("skipped") {
                "Skipped"
            } else {
                "Played"
            }
            .into(),
            false,
        ));
    }
    QueueItem {
        id: it.get("id").cloned().unwrap_or(Json::Null),
        position: kind.position,
        song: text(it, "songName").unwrap_or_else(|| key.clone()),
        sub: text(it, "songSubName"),
        link: format!(
            "https://beatsaver.com/maps/{}",
            bsr_shell_core::sources::encode_component(&key)
        ),
        cover: text(it, "coverUrl").unwrap_or_default(),
        chips,
        by: format!(
            "{}{}",
            text(it, "songAuthor").map_or(String::new(), |a| format!("{a} · ")),
            text(it, "mapper").unwrap_or_default()
        ),
        requester: it.get("requestedBy").filter(|r| r.truthy()).map(|r| {
            (
                r.get("name").map_or("undefined".into(), Json::to_js_string),
                text(r, "avatar").unwrap_or_default(),
            )
        }),
        note: text(it, "message"),
        playing: kind.playing,
        next,
        past: kind.past,
        menu: if kind.moderator && !kind.past {
            item_menu(it, you, first, kind.playing)
        } else {
            Vec::new()
        },
        oops: !(kind.moderator && !kind.past) && kind.oops,
    }
}

impl App {
    pub(super) fn live_queue_tab(&self) -> QueueTab {
        let chat = &self.live.as_ref().unwrap().chat;
        let model = &chat.model;
        let you = model.you.as_ref();
        let moderator = you.is_some_and(You::can_moderate);
        let q = model.queue.as_ref();
        let settings = model
            .info
            .as_ref()
            .and_then(|i| i.get("requests"))
            .filter(|r| r.truthy())
            .cloned()
            .unwrap_or(Json::Obj(Vec::new()));
        let flag = |v: Option<&Json>, k: &str| v.and_then(|v| v.get(k)).is_some_and(Json::truthy);
        let open = match q {
            Some(q) => flag(Some(q), "open"),
            None => flag(Some(&settings), "open"),
        };
        let list = |k: &str| -> &[Json] {
            q.and_then(|q| q.get(k))
                .and_then(Json::as_array)
                .unwrap_or(&[])
        };
        let items = list("items");
        let first = items.first();
        let mine = model.my_requests();
        let last_mine = mine.last().and_then(|m| m.get("id"));
        let summary = q.map(|q| {
            let total = q.get("totalDuration").filter(|d| d.truthy());
            format!(
                "{} waiting{}",
                items.len(),
                total.map_or(String::new(), |d| format!(" · {}", length_text(d)))
            )
        });
        let item = |it: &Json, kind: ItemKind| queue_item(it, kind, you, first);
        let min_rank = match settings.get("minRole").and_then(Json::as_str) {
            Some("vip") => 2,
            Some("moderator") => 3,
            _ => 1,
        };
        let request_box = if you.and_then(|y| y.id.as_ref()).is_none() {
            QueueBox::Login
        } else if you.map_or(0, You::rank) < min_rank {
            QueueBox::Closed(format!(
                "Requests are for {} here.",
                if min_rank == 2 { "VIPs" } else { "moderators" }
            ))
        } else if !open && !moderator {
            QueueBox::Closed(
                "The queue is closed: requests open again when the streamer opens it.".into(),
            )
        } else {
            QueueBox::Request
        };
        let now = wall_ms();
        QueueTab {
            open,
            summary,
            moderator,
            can_clear: items
                .iter()
                .any(|i| i.get("status").and_then(Json::as_str) != Some("next")),
            rules: queue_rules(&settings),
            playing: q.map(|q| {
                q.get("current").filter(|c| c.truthy()).map(|c| {
                    item(
                        c,
                        ItemKind {
                            moderator,
                            position: None,
                            playing: true,
                            past: false,
                            oops: false,
                        },
                    )
                })
            }),
            items: items
                .iter()
                .enumerate()
                .map(|(k, it)| {
                    item(
                        it,
                        ItemKind {
                            moderator,
                            position: Some(k + 1),
                            playing: false,
                            past: false,
                            oops: last_mine.is_some() && it.get("id") == last_mine,
                        },
                    )
                })
                .collect(),
            empty: (q.is_some() && items.is_empty()).then_some(if open {
                "Nothing waiting. Request a map below."
            } else {
                "Nothing waiting."
            }),
            history: list("history")
                .iter()
                .map(|it| {
                    item(
                        it,
                        ItemKind {
                            moderator: false,
                            position: None,
                            playing: false,
                            past: true,
                            oops: false,
                        },
                    )
                })
                .collect(),
            note: chat
                .queue_note
                .as_ref()
                .filter(|(_, _, at)| now - at < NOTE_MS)
                .map(|(t, bad, _)| (t.clone(), *bad)),
            request_box,
        }
    }

    pub(super) fn live_about_tab(&self) -> AboutTab {
        let model = &self.live.as_ref().unwrap().chat.model;
        let about = model.info.as_ref().and_then(|i| i.get("about"));
        let description = about
            .and_then(|a| text(a, "description"))
            .unwrap_or_default();
        let mut pieces = Vec::new();
        linked(&description, &mut pieces);
        AboutTab {
            description: pieces,
            text: description,
            links: about
                .and_then(|a| a.get("links"))
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(|l| {
                    (
                        l.get("title")
                            .map_or("undefined".into(), Json::to_js_string),
                        l.get("url").map_or(String::new(), Json::to_js_string),
                    )
                })
                .collect(),
            can_edit: model.you.as_ref().is_some_and(You::can_edit_about),
        }
    }
}

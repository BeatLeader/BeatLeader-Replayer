//! The chat panel's views (web/live-chat-ui.js) on the model, and its helpers.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::panel::{
    self as p, Badge, ChatterItem, CommandItem, DropAsk, MessageRow, PanelState, Piece, PollForm,
    PollView, ShownError, Tab, UserAction, UserMenu,
};
use bsr_shell_live::chat::texts::ChatError;
use bsr_shell_live::chat::ChatMessage;
use wasm_bindgen::prelude::*;

use crate::chat::{context_json, emote_json, link_part_json, LiveChat};
use crate::protocol::number_or;
use crate::{
    command, fields, flag, menu_item, number_of, object, optional_text, parse, present, text,
};

fn piece_json(p: &Piece) -> Json {
    match p {
        Piece::Text(t) => object([("text", Json::str(t))]),
        Piece::Link(l) => object([("link", Json::str(l))]),
        Piece::Mention { name, me } => {
            object([("mention", Json::str(name)), ("me", Json::Bool(*me))])
        }
        Piece::Emote(e) => object([("emote", emote_json(e))]),
        Piece::Command(c) => object([("command", Json::str(c))]),
    }
}

fn pieces_json(pieces: &[Piece]) -> Json {
    Json::Arr(pieces.iter().map(piece_json).collect())
}

fn badge_json(b: Option<Badge>) -> Json {
    b.map_or(Json::Null, |b| {
        object([("class", text(b.class())), ("label", text(b.label()))])
    })
}

fn row_json(r: &MessageRow) -> Json {
    let a = r.actions;
    object([
        ("id", r.id.clone()),
        ("mine", Json::Bool(r.mine)),
        ("replyToYou", Json::Bool(r.reply_to_you)),
        ("mention", Json::Bool(r.mention)),
        ("bot", Json::Bool(r.bot)),
        (
            "reply",
            r.reply.as_ref().map_or(Json::Null, |(to_you, line)| {
                object([("toYou", Json::Bool(*to_you)), ("text", Json::str(line))])
            }),
        ),
        ("mentionTag", Json::Bool(r.mention_tag)),
        ("time", optional_text(r.time.as_deref())),
        ("badge", badge_json(r.badge)),
        ("supporter", Json::Bool(r.supporter)),
        ("name", Json::str(&r.name)),
        ("nameClass", text(r.name_class)),
        ("pieces", pieces_json(&r.pieces)),
        (
            "actions",
            object([
                ("reply", Json::Bool(a.reply)),
                ("pin", Json::Bool(a.pin)),
                ("delete", Json::Bool(a.delete)),
                ("punish", Json::Bool(a.punish)),
            ]),
        ),
        ("user", r.user.clone()),
    ])
}

fn poll_json(v: &PollView) -> Json {
    let options = v.options.iter().map(|o| {
        object([
            ("id", o.id.clone()),
            ("text", Json::str(&o.text)),
            ("count", Json::str(&o.count)),
            ("fill", Json::Num(o.fill)),
            ("mine", Json::Bool(o.mine)),
            ("win", Json::Bool(o.win)),
            ("right", Json::Bool(o.right)),
            ("wrong", Json::Bool(o.wrong)),
            ("enabled", Json::Bool(o.enabled)),
        ])
    });
    let board = v.board.as_ref().map_or(Json::Null, |b| {
        let rows = b.rows.as_ref().map_or(Json::Null, |rows| {
            Json::Arr(
                rows.iter()
                    .map(|r| {
                        object([
                            ("rank", Json::str(&r.rank)),
                            ("name", Json::str(&r.name)),
                            ("what", Json::str(&r.what)),
                            ("me", Json::Bool(r.me)),
                        ])
                    })
                    .collect(),
            )
        });
        object([
            ("rows", rows),
            ("you", optional_text(b.you.as_deref())),
            ("reset", Json::Bool(b.reset)),
        ])
    });
    object([
        ("id", v.id.clone()),
        ("quiz", Json::Bool(v.quiz)),
        ("question", Json::str(&v.question)),
        ("sub", Json::str(&v.sub)),
        ("collapsed", Json::Bool(v.collapsed)),
        ("line", optional_text(v.line.as_deref())),
        ("options", Json::Arr(options.collect())),
        ("foot", Json::str(&v.foot)),
        ("winners", optional_text(v.winners.as_deref())),
        (
            "result",
            v.result.as_ref().map_or(Json::Null, |(t, right)| {
                object([("text", Json::str(t)), ("right", Json::Bool(*right))])
            }),
        ),
        ("endNow", Json::Bool(v.end_now)),
        ("closeVoting", Json::Bool(v.close_voting)),
        ("reveal", Json::Bool(v.reveal)),
        ("cancel", Json::Bool(v.cancel)),
        ("boardLink", optional_text(v.board_link)),
        ("board", board),
    ])
}

fn user_menu_json(m: &UserMenu) -> Json {
    let items = m.items.iter().map(|i| {
        let rest = match &i.action {
            UserAction::Mention => vec![("action", text("mention"))],
            UserAction::Reply => vec![("action", text("reply"))],
            UserAction::Profile(url) => vec![("action", text("profile")), ("url", Json::str(url))],
            UserAction::Command(c) => vec![("action", text("command")), ("command", command(c))],
        };
        menu_item(&i.label, i.warn, rest)
    });
    object([
        ("head", Json::str(&m.head)),
        ("items", Json::Arr(items.collect())),
    ])
}

fn command_item_json(c: &CommandItem) -> Json {
    object([
        ("label", Json::str(&c.label)),
        ("usage", Json::str(&c.usage)),
        ("description", Json::str(&c.description)),
        ("kind", optional_text(c.kind)),
    ])
}

fn chatter_item_json(c: &ChatterItem) -> Json {
    object([
        ("avatar", Json::str(&c.avatar)),
        ("badge", badge_json(c.badge)),
        ("name", Json::str(&c.name)),
        ("online", Json::Bool(c.online)),
    ])
}

fn shown_error_json(e: &ShownError, raw: &Json) -> Json {
    object([
        ("text", Json::str(&e.text)),
        ("at", Json::Num(e.at)),
        ("until", crate::optional_number(e.until)),
        ("e", raw.clone()),
    ])
}

fn shown_error_of(v: &Json) -> ShownError {
    let raw = v.get("e").cloned().unwrap_or(Json::Null);
    ShownError {
        error: ChatError::of(&raw),
        text: v.get("text").map_or_else(String::new, Json::to_js_string),
        at: number_of(v, "at").unwrap_or(0.0),
        until: present(v.get("until").cloned().unwrap_or(Json::Null)).and_then(|u| u.as_f64()),
    }
}

#[wasm_bindgen]
pub fn panel_tables() -> String {
    let pairs = |list: &[(f64, &str)]| {
        Json::Arr(
            list.iter()
                .map(|(v, l)| Json::Arr(vec![Json::Num(*v), text(l)]))
                .collect(),
        )
    };
    object([
        ("BOT_AVATAR", text(p::BOT_AVATAR)),
        ("TIMEOUTS", pairs(&p::TIMEOUTS)),
        ("ERROR_MS", Json::Num(p::ERROR_MS)),
        ("NOTE_MS", Json::Num(p::NOTE_MS)),
        (
            "MAX_DRAWN_MESSAGES",
            Json::Num(p::MAX_DRAWN_MESSAGES as f64),
        ),
        ("MAX_DROP_COMMANDS", Json::Num(p::MAX_DROP_COMMANDS as f64)),
        ("CHATTERS_DELAY_MS", Json::Num(p::CHATTERS_DELAY_MS)),
        ("POLL_DURATIONS", pairs(&p::POLL_DURATIONS)),
        ("POLL_REVEALS", pairs(&p::POLL_REVEALS)),
        (
            "DIFFICULTIES",
            crate::texts(&bsr_shell_live::chat::queue::DIFFICULTIES),
        ),
        ("REQUESTED", text(bsr_shell_live::chat::queue::REQUESTED)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn panel_hidden(stream: bool, saved: Option<String>, phone: bool) -> bool {
    p::panel_hidden(stream, saved.as_deref(), phone)
}

#[wasm_bindgen]
pub fn counts_unread(hidden: bool, at_bottom: bool, tab: &str) -> bool {
    p::counts_unread(hidden, at_bottom, Tab::of(tab))
}

#[wasm_bindgen]
pub fn unread_badge(hidden: bool, unread: u32) -> Option<String> {
    p::unread_badge(hidden, unread as usize)
}

#[wasm_bindgen]
pub fn mark_lefts(marks: &[f64], duration: f64) -> Vec<f64> {
    p::mark_lefts(marks, duration)
}

#[wasm_bindgen]
pub fn refreshes_mod_list(action: &str) -> bool {
    p::refreshes_mod_list(action)
}

/// The refusal under the composer: `{text, at, until, e}`.
#[wasm_bindgen]
pub fn shown_error(error: &str, name: &str, now: f64) -> String {
    let raw = parse(error);
    shown_error_json(&p::shown_error(&raw, name, now), &raw).stringify()
}

/// Its line now, undefined once over.
#[wasm_bindgen]
pub fn error_line(shown: &str, name: &str, now: f64) -> Option<String> {
    p::error_line(&shown_error_of(&parse(shown)), name, now)
}

/// The name's menu "Mention": `user`'s name added to what is typed.
#[wasm_bindgen]
pub fn mention_insert(value: &str, user: &str) -> String {
    p::mention_insert(value, parse(user).get("name"))
}

#[wasm_bindgen]
pub fn timeout_menu(user: &str) -> String {
    user_menu_json(&p::timeout_menu(&parse(user))).stringify()
}

#[wasm_bindgen]
pub fn command_item(c: &str, alias: Option<String>) -> String {
    command_item_json(&p::command_item(&parse(c), alias.as_deref())).stringify()
}

#[wasm_bindgen]
pub fn chatter_item(u: &str) -> String {
    chatter_item_json(&p::chatter_item(&parse(u))).stringify()
}

#[wasm_bindgen]
pub fn drop_insert(item: &str, command: bool) -> String {
    p::drop_insert(&parse(item), command)
}

#[wasm_bindgen]
pub fn drop_at(at: u32, count: u32) -> u32 {
    p::drop_at(at as usize, count as usize) as u32
}

/// `{text, caret}`.
#[wasm_bindgen]
pub fn emote_insert(value: &str, caret: u32, code: &str) -> String {
    let (out, caret) = p::emote_insert(value, caret as usize, code);
    object([("text", Json::Str(out)), ("caret", Json::Num(caret as f64))]).stringify()
}

#[wasm_bindgen]
pub fn slow_label(value: &str) -> String {
    p::slow_label(value)
}

/// `form`: {quiz, question, options: [[text, right]], duration, hideVotes, reveal}.
#[wasm_bindgen]
pub fn poll_fields(form: &str, server_now: f64) -> String {
    let f = parse(form);
    let s = |k: &str| f.get(k).map_or_else(String::new, Json::to_js_string);
    let form = PollForm {
        quiz: flag(&f, "quiz"),
        question: s("question"),
        options: f
            .get("options")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|o| {
                let o = o.as_array().unwrap_or(&[]);
                (
                    o.first().map_or_else(String::new, Json::to_js_string),
                    o.get(1).is_some_and(Json::truthy),
                )
            })
            .collect(),
        duration: s("duration"),
        hide_votes: flag(&f, "hideVotes"),
        reveal: s("reveal"),
    };
    fields(p::poll_fields(&form, server_now)).stringify()
}

#[wasm_bindgen]
impl LiveChat {
    /// `back`: the song time watching back, undefined live.
    pub fn panel_head(
        &self,
        name: &str,
        channel: &str,
        profile: &str,
        back: Option<f64>,
    ) -> String {
        let (channel, profile) = (parse(channel), parse(profile));
        let h = p::panel_head(name, Some(&channel), Some(&profile), back, &self.m);
        object([
            ("name", Json::Str(h.name)),
            ("avatar", Json::Str(h.avatar)),
            ("sub", Json::Str(h.sub)),
            ("moderator", Json::Bool(h.moderator)),
        ])
        .stringify()
    }

    /// `{tab, queue (its label, null off), about, shown}`.
    pub fn panel_tabs(&self, queue_refused: bool, tab: &str) -> String {
        let t = p::panel_tabs(&self.m, queue_refused, Tab::of(tab));
        object([
            ("tab", text(t.tab.as_str())),
            ("queue", optional_text(t.queue.as_deref())),
            ("about", Json::Bool(t.about)),
            ("shown", Json::Bool(t.shown())),
        ])
        .stringify()
    }

    pub fn chat_modes(&self) -> String {
        crate::texts(&p::chat_modes(&self.m)).stringify()
    }

    /// `{user, pieces, unpin}` or null.
    pub fn pinned_view(&self) -> String {
        p::pinned_view(&self.m)
            .map_or(Json::Null, |v| {
                object([
                    ("user", Json::Str(v.user)),
                    ("pieces", pieces_json(&v.pieces)),
                    ("unpin", Json::Bool(v.unpin)),
                ])
            })
            .stringify()
    }

    /// A message's text in pieces.
    pub fn pieces(&self, message: &str) -> String {
        pieces_json(&p::pieces(&ChatMessage::of(&parse(message)), &self.m)).stringify()
    }

    /// `{rows, empty, newBar}`; `back`: {recordingId, t} watching back, else null.
    pub fn message_list(&self, back: &str, unread: u32) -> String {
        let back = parse(back);
        let at = back.truthy().then(|| {
            (
                back.get("recordingId").cloned().unwrap_or(Json::Null),
                number_or(&back, "t", 0.0),
            )
        });
        let list = p::message_list(
            &self.m,
            at.as_ref().map(|(id, t)| (id, *t)),
            unread as usize,
        );
        object([
            ("rows", Json::Arr(list.rows.iter().map(row_json).collect())),
            ("empty", text(list.empty)),
            ("newBar", optional_text(list.new_bar.as_deref())),
        ])
        .stringify()
    }

    /// `state`: {pollCollapsed, showBoard, boardRefused}.
    pub fn poll_view(&self, state: &str, server_now: f64) -> String {
        let s = parse(state);
        let state = PanelState {
            queue_refused: false,
            board_refused: flag(&s, "boardRefused"),
            show_board: flag(&s, "showBoard"),
            poll_collapsed: flag(&s, "pollCollapsed"),
        };
        p::poll_view(&self.m, &state, server_now)
            .map_or(Json::Null, |v| poll_json(&v))
            .stringify()
    }

    /// The quiz's reveal menu: [[option id, text]].
    pub fn reveal_options(&self) -> String {
        Json::Arr(
            p::reveal_options(&self.m)
                .into_iter()
                .map(|(id, t)| Json::Arr(vec![id, Json::Str(t)]))
                .collect(),
        )
        .stringify()
    }

    /// `{guest, disabled, placeholder, reply}`; `reply_to`: the message replied to or null.
    pub fn composer(&self, name: &str, sending: bool, reply_to: &str, now: f64) -> String {
        let reply_to = parse(reply_to);
        let c = p::composer(&self.m, name, sending, Some(&reply_to), now);
        object([
            ("guest", Json::Bool(c.guest)),
            ("disabled", Json::Bool(c.disabled)),
            ("placeholder", Json::Str(c.placeholder)),
            ("reply", optional_text(c.reply.as_deref())),
        ])
        .stringify()
    }

    pub fn user_menu(&self, user: &str) -> String {
        user_menu_json(&p::user_menu(&parse(user), &self.m)).stringify()
    }

    /// `{context, ask}`: ask {kind: "close"} | {kind: "commands", matches: [[index, alias]]} | {kind: "chatters",
    /// fields, delayMs}.
    pub fn drop_ask(&self, value: &str, caret: u32) -> String {
        let (ctx, ask) = p::drop_ask(&self.m, value, caret as usize);
        let ask = match ask {
            DropAsk::Close => object([("kind", text("close"))]),
            DropAsk::Commands(found) => object([
                ("kind", text("commands")),
                (
                    "matches",
                    Json::Arr(
                        found
                            .into_iter()
                            .map(|(k, a)| {
                                Json::Arr(vec![Json::Num(k as f64), optional_text(a.as_deref())])
                            })
                            .collect(),
                    ),
                ),
            ]),
            DropAsk::Chatters {
                fields: f,
                delay_ms,
            } => object([
                ("kind", text("chatters")),
                ("fields", fields(f)),
                ("delayMs", Json::Num(delay_ms)),
            ]),
        };
        object([("context", context_json(ctx)), ("ask", ask)]).stringify()
    }

    /// The chatters answer's people but the viewer.
    pub fn chatters(&self, reply: &str) -> String {
        Json::Arr(p::chatters(&parse(reply), &self.m)).stringify()
    }

    /// `{channelTitle, channel, global}` or null (no emotes).
    pub fn emote_picker(&self, name: &str) -> String {
        p::emote_picker(&self.m, name)
            .map_or(Json::Null, |e| {
                object([
                    ("channelTitle", Json::Str(e.channel_title)),
                    (
                        "channel",
                        Json::Arr(e.channel.iter().map(emote_json).collect()),
                    ),
                    (
                        "global",
                        Json::Arr(e.global.iter().map(emote_json).collect()),
                    ),
                ])
            })
            .stringify()
    }

    /// `{description, empty, links: [[title, url]], canEdit}`.
    pub fn about_view(&self) -> String {
        let a = p::about_view(&self.m);
        object([
            (
                "description",
                Json::Arr(a.description.iter().map(link_part_json).collect()),
            ),
            ("empty", Json::Bool(a.empty)),
            (
                "links",
                Json::Arr(
                    a.links
                        .into_iter()
                        .map(|(t, u)| Json::Arr(vec![Json::Str(t), Json::Str(u)]))
                        .collect(),
                ),
            ),
            ("canEdit", Json::Bool(a.can_edit)),
        ])
        .stringify()
    }

    /// The moderation drawer; `mod_list`: modList's answer or null, `mod_log`: the entries, newest first.
    pub fn mod_drawer(&self, mod_list: &str, mod_log: &str, server_now: f64) -> String {
        let (mod_list, mod_log) = (parse(mod_list), parse(mod_log));
        let d = p::mod_drawer(
            &self.m,
            Some(&mod_list),
            mod_log.as_array().unwrap_or(&[]),
            server_now,
        );
        let person = |p: &p::Person| {
            object([
                ("name", Json::str(&p.name)),
                ("what", Json::str(&p.what)),
                (
                    "action",
                    p.action.as_ref().map_or(Json::Null, |(label, c)| {
                        object([("label", text(label)), ("command", command(c))])
                    }),
                ),
            ])
        };
        object([
            (
                "toggles",
                Json::Arr(
                    d.toggles
                        .iter()
                        .map(|(label, key, on)| {
                            object([
                                ("label", text(label)),
                                ("key", text(key)),
                                ("on", Json::Bool(*on)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "slow",
                object([
                    ("value", Json::str(&d.slow.0)),
                    ("label", Json::str(&d.slow.1)),
                ]),
            ),
            ("pollLabel", text(d.poll_label)),
            ("pollEnabled", Json::Bool(d.poll_enabled)),
            (
                "people",
                d.people.as_ref().map_or(Json::Null, |people| {
                    object([
                        ("team", Json::Arr(people.team.iter().map(person).collect())),
                        (
                            "punished",
                            Json::Arr(people.punished.iter().map(person).collect()),
                        ),
                    ])
                }),
            ),
            ("log", crate::texts(&d.log)),
        ])
        .stringify()
    }

    /// The panel redraws every second for a countdown.
    pub fn ticks(&self, error_shown: bool) -> bool {
        p::ticks(&self.m, error_shown)
    }

    /// `{action, fields}` voting `option`, or null when the viewer can't.
    pub fn vote_command(&self, option: &str) -> String {
        p::vote_command(&self.m, &parse(option))
            .map_or(Json::Null, |c| command(&c))
            .stringify()
    }
}

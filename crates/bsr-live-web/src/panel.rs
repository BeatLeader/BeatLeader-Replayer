use bsr_shell_core::json::Json;
use bsr_shell_live::chat::panel::{
    self as panel, Badge, ChatterItem, CommandItem, DropAsk, MessageRow, PanelState, Piece,
    PollForm, PollView, ShownError, Tab, UserAction, UserMenu,
};
use bsr_shell_live::chat::texts::ChatError;
use bsr_shell_live::chat::ChatMessage;
use wasm_bindgen::prelude::*;

use crate::chat::{context_json, emote_json, link_part_json, LiveChat};
use crate::protocol::number_or;
use crate::{
    command, fields, flag, menu_item, number_of, object, optional_text, parse, present, text,
};

fn piece_json(piece: &Piece) -> Json {
    match piece {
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

fn badge_json(badge: Option<Badge>) -> Json {
    badge.map_or(Json::Null, |badge| {
        object([
            ("class", text(badge.class())),
            ("label", text(badge.label())),
        ])
    })
}

fn row_json(row: &MessageRow) -> Json {
    let actions = row.actions;
    object([
        ("id", row.id.clone()),
        ("mine", Json::Bool(row.mine)),
        ("replyToYou", Json::Bool(row.reply_to_you)),
        ("mention", Json::Bool(row.mention)),
        ("bot", Json::Bool(row.bot)),
        (
            "reply",
            row.reply.as_ref().map_or(Json::Null, |(to_you, line)| {
                object([("toYou", Json::Bool(*to_you)), ("text", Json::str(line))])
            }),
        ),
        ("mentionTag", Json::Bool(row.mention_tag)),
        ("time", optional_text(row.time.as_deref())),
        ("badge", badge_json(row.badge)),
        ("supporter", Json::Bool(row.supporter)),
        ("name", Json::str(&row.name)),
        ("nameClass", text(row.name_class)),
        ("pieces", pieces_json(&row.pieces)),
        (
            "actions",
            object([
                ("reply", Json::Bool(actions.reply)),
                ("pin", Json::Bool(actions.pin)),
                ("delete", Json::Bool(actions.delete)),
                ("punish", Json::Bool(actions.punish)),
            ]),
        ),
        ("user", row.user.clone()),
    ])
}

fn poll_json(poll: &PollView) -> Json {
    let options = poll.options.iter().map(|o| {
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
    let board = poll.board.as_ref().map_or(Json::Null, |b| {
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
        ("id", poll.id.clone()),
        ("quiz", Json::Bool(poll.quiz)),
        ("question", Json::str(&poll.question)),
        ("sub", Json::str(&poll.sub)),
        ("collapsed", Json::Bool(poll.collapsed)),
        ("line", optional_text(poll.line.as_deref())),
        ("options", Json::Arr(options.collect())),
        ("foot", Json::str(&poll.foot)),
        ("winners", optional_text(poll.winners.as_deref())),
        (
            "result",
            poll.result.as_ref().map_or(Json::Null, |(t, right)| {
                object([("text", Json::str(t)), ("right", Json::Bool(*right))])
            }),
        ),
        ("endNow", Json::Bool(poll.end_now)),
        ("closeVoting", Json::Bool(poll.close_voting)),
        ("reveal", Json::Bool(poll.reveal)),
        ("cancel", Json::Bool(poll.cancel)),
        ("boardLink", optional_text(poll.board_link)),
        ("board", board),
    ])
}

fn user_menu_json(menu: &UserMenu) -> Json {
    let items = menu.items.iter().map(|i| {
        let rest = match &i.action {
            UserAction::Mention => vec![("action", text("mention"))],
            UserAction::Reply => vec![("action", text("reply"))],
            UserAction::Profile(url) => vec![("action", text("profile")), ("url", Json::str(url))],
            UserAction::Command(c) => vec![("action", text("command")), ("command", command(c))],
        };
        menu_item(&i.label, i.warn, rest)
    });
    object([
        ("head", Json::str(&menu.head)),
        ("items", Json::Arr(items.collect())),
    ])
}

fn command_item_json(item: &CommandItem) -> Json {
    object([
        ("label", Json::str(&item.label)),
        ("usage", Json::str(&item.usage)),
        ("description", Json::str(&item.description)),
        ("kind", optional_text(item.kind)),
    ])
}

fn chatter_item_json(item: &ChatterItem) -> Json {
    object([
        ("avatar", Json::str(&item.avatar)),
        ("badge", badge_json(item.badge)),
        ("name", Json::str(&item.name)),
        ("online", Json::Bool(item.online)),
    ])
}

fn shown_error_json(error: &ShownError, raw: &Json) -> Json {
    object([
        ("text", Json::str(&error.text)),
        ("at", Json::Num(error.at)),
        ("until", crate::optional_number(error.until)),
        ("e", raw.clone()),
    ])
}

fn shown_error_of(value: &Json) -> ShownError {
    let raw = value.get("e").cloned().unwrap_or(Json::Null);
    ShownError {
        error: ChatError::of(&raw),
        text: value
            .get("text")
            .map_or_else(String::new, Json::to_js_string),
        at: number_of(value, "at").unwrap_or(0.0),
        until: present(value.get("until").cloned().unwrap_or(Json::Null)).and_then(|u| u.as_f64()),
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
        ("BOT_AVATAR", text(panel::BOT_AVATAR)),
        ("TIMEOUTS", pairs(&panel::TIMEOUTS)),
        ("ERROR_MS", Json::Num(panel::ERROR_MS)),
        ("NOTE_MS", Json::Num(panel::NOTE_MS)),
        (
            "MAX_DRAWN_MESSAGES",
            Json::Num(panel::MAX_DRAWN_MESSAGES as f64),
        ),
        (
            "MAX_DROP_COMMANDS",
            Json::Num(panel::MAX_DROP_COMMANDS as f64),
        ),
        ("CHATTERS_DELAY_MS", Json::Num(panel::CHATTERS_DELAY_MS)),
        ("POLL_DURATIONS", pairs(&panel::POLL_DURATIONS)),
        ("POLL_REVEALS", pairs(&panel::POLL_REVEALS)),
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
    panel::panel_hidden(stream, saved.as_deref(), phone)
}

#[wasm_bindgen]
pub fn counts_unread(hidden: bool, at_bottom: bool, tab: &str) -> bool {
    panel::counts_unread(hidden, at_bottom, Tab::of(tab))
}

#[wasm_bindgen]
pub fn unread_badge(hidden: bool, unread: u32) -> Option<String> {
    panel::unread_badge(hidden, unread as usize)
}

#[wasm_bindgen]
pub fn mark_lefts(marks: &[f64], duration: f64) -> Vec<f64> {
    panel::mark_lefts(marks, duration)
}

#[wasm_bindgen]
pub fn refreshes_mod_list(action: &str) -> bool {
    panel::refreshes_mod_list(action)
}

#[wasm_bindgen]
pub fn shown_error(error: &str, name: &str, now: f64) -> String {
    let raw = parse(error);
    shown_error_json(&panel::shown_error(&raw, name, now), &raw).stringify()
}

#[wasm_bindgen]
pub fn error_line(shown: &str, name: &str, now: f64) -> Option<String> {
    panel::error_line(&shown_error_of(&parse(shown)), name, now)
}

#[wasm_bindgen]
pub fn mention_insert(value: &str, user: &str) -> String {
    panel::mention_insert(value, parse(user).get("name"))
}

#[wasm_bindgen]
pub fn timeout_menu(user: &str) -> String {
    user_menu_json(&panel::timeout_menu(&parse(user))).stringify()
}

#[wasm_bindgen]
pub fn command_item(command: &str, alias: Option<String>) -> String {
    command_item_json(&panel::command_item(&parse(command), alias.as_deref())).stringify()
}

#[wasm_bindgen]
pub fn chatter_item(user: &str) -> String {
    chatter_item_json(&panel::chatter_item(&parse(user))).stringify()
}

#[wasm_bindgen]
pub fn drop_insert(item: &str, command: bool) -> String {
    panel::drop_insert(&parse(item), command)
}

#[wasm_bindgen]
pub fn drop_at(at: u32, count: u32) -> u32 {
    panel::drop_at(at as usize, count as usize) as u32
}

#[wasm_bindgen]
pub fn emote_insert(value: &str, caret: u32, code: &str) -> String {
    let (out, caret) = panel::emote_insert(value, caret as usize, code);
    object([("text", Json::Str(out)), ("caret", Json::Num(caret as f64))]).stringify()
}

#[wasm_bindgen]
pub fn slow_label(value: &str) -> String {
    panel::slow_label(value)
}

#[wasm_bindgen]
pub fn poll_fields(form: &str, server_now: f64) -> String {
    let form_json = parse(form);
    let text_of = |k: &str| {
        form_json
            .get(k)
            .map_or_else(String::new, Json::to_js_string)
    };
    let form = PollForm {
        quiz: flag(&form_json, "quiz"),
        question: text_of("question"),
        options: form_json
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
        duration: text_of("duration"),
        hide_votes: flag(&form_json, "hideVotes"),
        reveal: text_of("reveal"),
    };
    fields(panel::poll_fields(&form, server_now)).stringify()
}

#[wasm_bindgen]
impl LiveChat {
    pub fn panel_head(
        &self,
        name: &str,
        channel: &str,
        profile: &str,
        back: Option<f64>,
    ) -> String {
        let (channel, profile) = (parse(channel), parse(profile));
        let head = panel::panel_head(name, Some(&channel), Some(&profile), back, &self.model);
        object([
            ("name", Json::Str(head.name)),
            ("avatar", Json::Str(head.avatar)),
            ("sub", Json::Str(head.sub)),
            ("moderator", Json::Bool(head.moderator)),
        ])
        .stringify()
    }

    pub fn panel_tabs(&self, queue_refused: bool, tab: &str) -> String {
        let tabs = panel::panel_tabs(&self.model, queue_refused, Tab::of(tab));
        object([
            ("tab", text(tabs.tab.as_str())),
            ("queue", optional_text(tabs.queue.as_deref())),
            ("about", Json::Bool(tabs.about)),
            ("shown", Json::Bool(tabs.shown())),
        ])
        .stringify()
    }

    pub fn chat_modes(&self) -> String {
        crate::texts(&panel::chat_modes(&self.model)).stringify()
    }

    pub fn pinned_view(&self) -> String {
        panel::pinned_view(&self.model)
            .map_or(Json::Null, |v| {
                object([
                    ("user", Json::Str(v.user)),
                    ("pieces", pieces_json(&v.pieces)),
                    ("unpin", Json::Bool(v.unpin)),
                ])
            })
            .stringify()
    }

    pub fn pieces(&self, message: &str) -> String {
        pieces_json(&panel::pieces(
            &ChatMessage::of(&parse(message)),
            &self.model,
        ))
        .stringify()
    }

    pub fn message_list(&self, back: &str, unread: u32) -> String {
        let back = parse(back);
        let at = back.truthy().then(|| {
            (
                back.get("recordingId").cloned().unwrap_or(Json::Null),
                number_or(&back, "t", 0.0),
            )
        });
        let list = panel::message_list(
            &self.model,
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

    pub fn poll_view(&self, state: &str, server_now: f64) -> String {
        let poll_state = parse(state);
        let state = PanelState {
            queue_refused: false,
            board_refused: flag(&poll_state, "boardRefused"),
            show_board: flag(&poll_state, "showBoard"),
            poll_collapsed: flag(&poll_state, "pollCollapsed"),
        };
        panel::poll_view(&self.model, &state, server_now)
            .map_or(Json::Null, |v| poll_json(&v))
            .stringify()
    }

    pub fn reveal_options(&self) -> String {
        Json::Arr(
            panel::reveal_options(&self.model)
                .into_iter()
                .map(|(id, t)| Json::Arr(vec![id, Json::Str(t)]))
                .collect(),
        )
        .stringify()
    }

    pub fn composer(&self, name: &str, sending: bool, reply_to: &str, now: f64) -> String {
        let reply_to = parse(reply_to);
        let composer_view = panel::composer(&self.model, name, sending, Some(&reply_to), now);
        object([
            ("guest", Json::Bool(composer_view.guest)),
            ("disabled", Json::Bool(composer_view.disabled)),
            ("placeholder", Json::Str(composer_view.placeholder)),
            ("reply", optional_text(composer_view.reply.as_deref())),
        ])
        .stringify()
    }

    pub fn user_menu(&self, user: &str) -> String {
        user_menu_json(&panel::user_menu(&parse(user), &self.model)).stringify()
    }

    pub fn drop_ask(&self, value: &str, caret: u32) -> String {
        let (ctx, ask) = panel::drop_ask(&self.model, value, caret as usize);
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

    pub fn chatters(&self, reply: &str) -> String {
        Json::Arr(panel::chatters(&parse(reply), &self.model)).stringify()
    }

    pub fn emote_picker(&self, name: &str) -> String {
        panel::emote_picker(&self.model, name)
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

    pub fn about_view(&self) -> String {
        let about = panel::about_view(&self.model);
        object([
            (
                "description",
                Json::Arr(about.description.iter().map(link_part_json).collect()),
            ),
            ("empty", Json::Bool(about.empty)),
            (
                "links",
                Json::Arr(
                    about
                        .links
                        .into_iter()
                        .map(|(t, u)| Json::Arr(vec![Json::Str(t), Json::Str(u)]))
                        .collect(),
                ),
            ),
            ("canEdit", Json::Bool(about.can_edit)),
        ])
        .stringify()
    }

    pub fn mod_drawer(&self, mod_list: &str, mod_log: &str, server_now: f64) -> String {
        let (mod_list, mod_log) = (parse(mod_list), parse(mod_log));
        let drawer = panel::mod_drawer(
            &self.model,
            Some(&mod_list),
            mod_log.as_array().unwrap_or(&[]),
            server_now,
        );
        let person = |p: &panel::Person| {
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
                    drawer
                        .toggles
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
                    ("value", Json::str(&drawer.slow.0)),
                    ("label", Json::str(&drawer.slow.1)),
                ]),
            ),
            ("pollLabel", text(drawer.poll_label)),
            ("pollEnabled", Json::Bool(drawer.poll_enabled)),
            (
                "people",
                drawer.people.as_ref().map_or(Json::Null, |people| {
                    object([
                        ("team", Json::Arr(people.team.iter().map(person).collect())),
                        (
                            "punished",
                            Json::Arr(people.punished.iter().map(person).collect()),
                        ),
                    ])
                }),
            ),
            ("log", crate::texts(&drawer.log)),
        ])
        .stringify()
    }

    pub fn ticks(&self, error_shown: bool) -> bool {
        panel::ticks(&self.model, error_shown)
    }

    pub fn vote_command(&self, option: &str) -> String {
        panel::vote_command(&self.model, &parse(option))
            .map_or(Json::Null, |c| command(&c))
            .stringify()
    }
}

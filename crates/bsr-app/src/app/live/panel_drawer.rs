//! The moderation drawer: the chat's settings, the poll button, the tools (request settings, the channel's commands,
//! its emotes), the moderators and VIPs, the timeouts and bans, the moderation log.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::compose::{Command, CommandKind};
use bsr_shell_live::chat::texts::log_text;
use bsr_shell_live::chat::{Emote, You};
use bsr_shell_live::view::clock_text;

use super::actions::{ChannelAction, CommandRequest, Route};
use super::chat::NOTE_MS;
use super::wall_ms;
use crate::app::App;

const LOG_SHOWN: usize = 20;

#[derive(Clone, Debug)]
pub(crate) struct Person {
    pub(crate) name: String,
    pub(crate) what: String,
    pub(crate) action: Option<(&'static str, CommandRequest)>,
}

#[derive(Clone, Debug)]
pub(crate) struct EmoteTools {
    /// The channel's emotes, then (for admins) the global ones: each with whether global.
    pub(crate) list: Vec<(Emote, bool)>,
    pub(crate) admin: bool,
    pub(crate) busy: bool,
    pub(crate) file: Option<String>,
    pub(crate) channel_label: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ModDrawer {
    pub(crate) settings: Json,
    pub(crate) emote_only: bool,
    pub(crate) poll_label: &'static str,
    pub(crate) poll_enabled: bool,
    pub(crate) quiz: bool,
    pub(crate) note: Option<String>,
    pub(crate) requests: Option<Json>,
    pub(crate) commands: Option<Vec<Command>>,
    pub(crate) emotes: Option<EmoteTools>,
    /// The moderators and VIPs, then the timeouts and bans (None: the list not loaded).
    pub(crate) people: Option<(Vec<Person>, Vec<Person>)>,
    pub(crate) log: Vec<String>,
}

fn name_of(user: Option<&Json>) -> String {
    user.filter(|u| u.truthy()).map_or("?".into(), |u| {
        u.get("name").map_or("undefined".into(), Json::to_js_string)
    })
}

fn user_id(user: Option<&Json>) -> Json {
    user.and_then(|u| u.get("id"))
        .cloned()
        .unwrap_or(Json::Null)
}

impl App {
    pub(super) fn live_mod_drawer(&self) -> ModDrawer {
        let live = self.live.as_ref().unwrap();
        let chat = &live.chat;
        let model = &chat.model;
        let you = model.you.as_ref();
        let now = live.server_now();
        let info = model.info.as_ref();
        let quiz = model.has("quiz");
        let people = chat.mod_list.as_ref().map(|ml| {
            let list = |k: &str| ml.get(k).and_then(Json::as_array).unwrap_or(&[]);
            let roles = you.is_some_and(You::can_set_roles);
            let mods = list("moderators")
                .iter()
                .chain(list("vips"))
                .map(|u| Person {
                    name: name_of(Some(u)),
                    what: if u.get("role").and_then(Json::as_str) == Some("vip") {
                        "VIP"
                    } else {
                        "Moderator"
                    }
                    .into(),
                    action: roles.then(|| {
                        (
                            "Remove",
                            CommandRequest::new(
                                ChannelAction::SetRole,
                                vec![
                                    ("userId".to_owned(), user_id(Some(u))),
                                    ("role".to_owned(), Json::str("viewer")),
                                ],
                                Route::Composer,
                            ),
                        )
                    }),
                })
                .collect();
            let reason = |e: &Json| {
                e.get("reason")
                    .filter(|r| r.truthy())
                    .map_or(String::new(), |r| format!(" · {}", r.to_js_string()))
            };
            let lift = |action: ChannelAction, e: &Json| {
                CommandRequest::new(
                    action,
                    vec![("userId".to_owned(), user_id(e.get("user")))],
                    Route::Composer,
                )
            };
            let punished = list("timeouts")
                .iter()
                .map(|t| Person {
                    name: name_of(t.get("user")),
                    what: format!(
                        "Timed out {}{}",
                        clock_text(t.get("until").and_then(Json::as_f64).unwrap_or(f64::NAN) - now),
                        reason(t)
                    ),
                    action: Some(("Lift", lift(ChannelAction::Untimeout, t))),
                })
                .chain(list("bans").iter().map(|b| Person {
                    name: name_of(b.get("user")),
                    what: format!("Banned{}", reason(b)),
                    action: Some(("Unban", lift(ChannelAction::Unban, b))),
                }))
                .collect();
            (mods, punished)
        });
        let tools_now = wall_ms();
        let admin = you.is_some_and(|y| y.admin);
        let emote_list = |k: &str| -> Vec<Emote> {
            info.and_then(|i| i.get(k))
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(Emote::of)
                .collect()
        };
        ModDrawer {
            settings: model.settings.clone(),
            emote_only: model.has("emotes"),
            poll_label: if quiz { "New poll / quiz" } else { "New poll" },
            poll_enabled: model
                .poll
                .as_ref()
                .and_then(|p| p.get("status"))
                .and_then(Json::as_str)
                != Some("active"),
            quiz,
            note: chat
                .tools_note
                .as_ref()
                .filter(|(_, at)| tools_now - at < NOTE_MS)
                .map(|(t, _)| t.clone()),
            requests: info
                .filter(|_| model.has("requests"))
                .map(|i| match i.get("requests") {
                    Some(r) if r.truthy() => r.clone(),
                    _ => Json::Obj(Vec::new()),
                }),
            commands: info.filter(|_| model.has("commands")).map(|i| {
                i.get("commands")
                    .and_then(Json::as_array)
                    .unwrap_or(&[])
                    .iter()
                    .filter(|c| c.truthy())
                    .map(Command::of)
                    .filter(|c| c.kind != Some(CommandKind::Builtin))
                    .collect()
            }),
            emotes: info.filter(|_| model.has("emotes")).map(|_| EmoteTools {
                list: emote_list("emotes")
                    .into_iter()
                    .map(|e| (e, false))
                    .chain(
                        (if admin {
                            emote_list("globalEmotes")
                        } else {
                            Vec::new()
                        })
                        .into_iter()
                        .map(|e| (e, true)),
                    )
                    .collect(),
                admin,
                busy: chat.emote_upload.is_some(),
                file: chat.emote_file.as_ref().map(|p| {
                    p.file_name().map_or_else(
                        || p.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    )
                }),
                channel_label: format!("{}'s emotes", live.name()),
            }),
            people,
            log: chat
                .mod_log
                .iter()
                .take(LOG_SHOWN)
                .map(|e| log_text(e, now))
                .collect(),
        }
    }
}

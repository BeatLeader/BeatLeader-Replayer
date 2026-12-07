//! The moderation drawer: the chat settings' switches, the slow mode, the team and the punished, the log.

use bsr_shell_core::json::Json;

use super::{user_id_field, ChannelCommand};
use crate::chat::message::list;
use crate::chat::texts::log_text;
use crate::chat::{ChatModel, You};
use crate::js::{dom_text, present, to_number, truthy};
use crate::view::clock_text;

const MOD_LOG_SHOWN: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub what: String,
    pub action: Option<(&'static str, ChannelCommand)>,
}

/// The moderators and VIPs, then the timeouts and bans (`modList`'s answer).
#[derive(Clone, Debug, PartialEq)]
pub struct People {
    pub team: Vec<Person>,
    pub punished: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModDrawer {
    /// The chat settings' switches: label, key, on.
    pub toggles: Vec<(&'static str, &'static str, bool)>,
    /// The slow mode's slider value and label.
    pub slow: (String, String),
    pub poll_label: &'static str,
    pub poll_enabled: bool,
    pub people: Option<People>,
    pub log: Vec<String>,
}

/// The slow mode slider's label for its value.
pub fn slow_label(value: &str) -> String {
    if value == "0" {
        "off".into()
    } else {
        format!("{value} s")
    }
}

fn person_name(user: Option<&Json>) -> String {
    match user.filter(|user| user.truthy()) {
        Some(user) => dom_text(user.get("name")),
        None => "?".into(),
    }
}

fn people(mod_list: &Json, can_set_roles: bool, server_now: f64) -> People {
    let team = list(mod_list, "moderators")
        .iter()
        .chain(list(mod_list, "vips"))
        .map(|user| Person {
            name: person_name(Some(user)),
            what: if user.get("role").and_then(Json::as_str) == Some("vip") {
                "VIP"
            } else {
                "Moderator"
            }
            .into(),
            action: can_set_roles.then(|| {
                (
                    "Remove",
                    ChannelCommand::new(
                        "setRole",
                        vec![user_id_field(user), ("role", Some(Json::str("viewer")))],
                    ),
                )
            }),
        })
        .collect();
    let reason = |entry: &Json| {
        present(Some(entry), "reason").map_or_else(String::new, |reason| {
            format!(" · {}", reason.to_js_string())
        })
    };
    let lift = |action: &'static str, entry: &Json| {
        ChannelCommand::new(
            action,
            vec![(
                "userId",
                entry.get("user").and_then(|user| user.get("id")).cloned(),
            )],
        )
    };
    let punished = list(mod_list, "timeouts")
        .iter()
        .map(|timeout| Person {
            name: person_name(timeout.get("user")),
            what: format!(
                "Timed out {}{}",
                clock_text(to_number(timeout.get("until")) - server_now),
                reason(timeout)
            ),
            action: Some(("Lift", lift("untimeout", timeout))),
        })
        .chain(list(mod_list, "bans").iter().map(|ban| Person {
            name: person_name(ban.get("user")),
            what: format!("Banned{}", reason(ban)),
            action: Some(("Unban", lift("unban", ban))),
        }))
        .collect();
    People { team, punished }
}

/// `server_now` for the timeouts left and the log's ages.
pub fn mod_drawer(
    model: &ChatModel,
    mod_list: Option<&Json>,
    mod_log: &[Json],
    server_now: f64,
) -> ModDrawer {
    let settings = &model.settings;
    let on = |key: &str| truthy(settings.get(key));
    let mut toggles = vec![
        ("Chat on", "enabled", on("enabled")),
        ("Friends only", "friendsOnly", on("friendsOnly")),
        ("Supporters only", "supportersOnly", on("supportersOnly")),
        ("Links allowed", "linksAllowed", on("linksAllowed")),
    ];
    if model.has("emotes") {
        toggles.push(("Emotes only", "emoteOnly", on("emoteOnly")));
    }
    let slow = present(Some(settings), "slowMode");
    let can_set_roles = model.you.as_ref().is_some_and(You::can_set_roles);
    let poll_active = model
        .poll
        .as_ref()
        .and_then(|poll| poll.get("status"))
        .and_then(Json::as_str)
        == Some("active");
    ModDrawer {
        toggles,
        slow: (
            slow.map_or_else(|| "0".into(), Json::to_js_string),
            slow.map_or_else(
                || "off".into(),
                |value| format!("{} s", value.to_js_string()),
            ),
        ),
        poll_label: if model.has("quiz") {
            "New poll / quiz"
        } else {
            "New poll"
        },
        poll_enabled: !poll_active,
        people: mod_list
            .filter(|mod_list| mod_list.truthy())
            .map(|mod_list| people(mod_list, can_set_roles, server_now)),
        log: mod_log
            .iter()
            .take(MOD_LOG_SHOWN)
            .map(|entry| log_text(entry, server_now))
            .collect(),
    }
}

/// The moderators' and VIPs' list changes after these.
pub fn refreshes_mod_list(action: &str) -> bool {
    matches!(
        action,
        "ban" | "unban" | "timeout" | "untimeout" | "setRole"
    )
}

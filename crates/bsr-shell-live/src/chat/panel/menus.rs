//! A name's menu in the chat and a message's timeout menu.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::sources::encode_component;

use super::{user_id_field, ChannelCommand, MenuItem, TIMEOUTS};
use crate::chat::{ChatModel, ChatUser, You};
use crate::js::{present, truthy};

#[derive(Clone, Debug, PartialEq)]
pub enum UserAction {
    Mention,
    Reply,
    Profile(String),
    Command(ChannelCommand),
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserMenu {
    pub head: String,
    pub items: Vec<MenuItem<UserAction>>,
}

/// The timeouts a name's menu offers.
const USER_MENU_TIMEOUTS: usize = 3;

pub fn user_menu(user: &Json, model: &ChatModel) -> UserMenu {
    let me = model.you_raw.as_ref();
    let you = model.you.as_ref();
    let role = user.get("role");
    let role_text = role
        .filter(|role| role.truthy() && role.as_str() != Some("viewer"))
        .map_or_else(String::new, |role| format!(" · {}", role.to_js_string()));
    let mut items = Vec::new();
    let mut item = |label: String, warn: bool, action: UserAction| {
        items.push(MenuItem {
            label,
            warn,
            action,
        })
    };
    item("Mention".into(), false, UserAction::Mention);
    if truthy(present(me, "canChat")) {
        item("Reply".into(), false, UserAction::Reply);
    }
    item(
        "Profile".into(),
        false,
        UserAction::Profile(format!(
            "https://beatleader.com/u/{}",
            encode_component(&js_text(user.get("id")))
        )),
    );
    let target = ChatUser::of(user);
    if you.is_some_and(|you| you.can_moderate() && you.outranks(&target)) {
        for (seconds, label) in &TIMEOUTS[..USER_MENU_TIMEOUTS] {
            item(
                format!("Time out {label}"),
                true,
                UserAction::Command(ChannelCommand::new(
                    "timeout",
                    vec![user_id_field(user), ("duration", Some(Json::Num(*seconds)))],
                )),
            );
        }
        item(
            "Ban from this chat".into(),
            true,
            UserAction::Command(ChannelCommand::new("ban", vec![user_id_field(user)])),
        );
    }
    let broadcaster = role.and_then(Json::as_str) == Some("broadcaster");
    if you.is_some_and(You::can_set_roles) && !broadcaster {
        for (new_role, label) in [
            ("moderator", "Make a moderator"),
            ("vip", "Make a VIP"),
            ("viewer", "Make a viewer"),
        ] {
            if role.and_then(Json::as_str) != Some(new_role) {
                item(
                    label.into(),
                    false,
                    UserAction::Command(ChannelCommand::new(
                        "setRole",
                        vec![user_id_field(user), ("role", Some(Json::str(new_role)))],
                    )),
                );
            }
        }
    }
    UserMenu {
        head: format!("{}{role_text}", js_text(user.get("name"))),
        items,
    }
}

/// A message's "Timeout ▾" menu.
pub fn timeout_menu(user: &Json) -> UserMenu {
    UserMenu {
        head: format!("Time out {}", js_text(user.get("name"))),
        items: TIMEOUTS
            .iter()
            .map(|(seconds, label)| MenuItem {
                label: (*label).into(),
                warn: false,
                action: UserAction::Command(ChannelCommand::new(
                    "timeout",
                    vec![user_id_field(user), ("duration", Some(Json::Num(*seconds)))],
                )),
            })
            .collect(),
    }
}

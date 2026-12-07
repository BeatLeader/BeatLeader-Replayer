//! The panel's head, its tabs and the chat's modes.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::number::js_number;

use super::info_field;
use crate::chat::{ChatModel, You};
use crate::js::{greater, present, truthy};
use crate::view::clock_text;

/// Opened by the viewer's own choice once made (`saved`: "1" hidden), else open on desktop, closed on phones;
/// ?stream=1 draws none.
pub fn panel_hidden(stream: bool, saved: Option<&str>, phone: bool) -> bool {
    stream || saved.map_or(phone, |saved| saved == "1")
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelHead {
    pub name: String,
    pub avatar: String,
    pub sub: String,
    /// The moderation drawer's gear.
    pub moderator: bool,
}

/// `back`: watching back a recording at this song time.
pub fn panel_head(
    name: &str,
    channel: Option<&Json>,
    profile: Option<&Json>,
    back: Option<f64>,
    model: &ChatModel,
) -> PanelHead {
    let moderator = model.you.as_ref().is_some_and(You::can_moderate);
    let viewers = match channel.and_then(|channel| channel.get("viewers")) {
        Some(Json::Num(count)) => format!(" · {} watching", js_number(*count)),
        _ => String::new(),
    };
    let sub = match back {
        Some(song_time) => format!("Chat at {} of this map", clock_text(song_time * 1000.0)),
        None if moderator => format!("You moderate this chat{viewers}"),
        None => {
            let doing = match channel
                .and_then(|channel| channel.get("activity"))
                .and_then(Json::as_str)
            {
                Some("map") => "Playing",
                Some("menu") => "In the menu",
                _ => "Offline",
            };
            format!("{doing}{viewers}")
        }
    };
    let avatar = present(channel, "avatar").or_else(|| present(profile, "avatar"));
    PanelHead {
        name: name.to_owned(),
        avatar: avatar.map_or_else(String::new, Json::to_js_string),
        sub,
        moderator,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Chat,
    Queue,
    About,
}

impl Tab {
    pub fn of(name: &str) -> Tab {
        match name {
            "queue" => Tab::Queue,
            "about" => Tab::About,
            _ => Tab::Chat,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Tab::Chat => "chat",
            Tab::Queue => "queue",
            Tab::About => "about",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelTabs {
    /// The tab shown (one turned off falls back to the chat).
    pub tab: Tab,
    /// The Queue tab's label while requests are on.
    pub queue: Option<String>,
    pub about: bool,
}

impl PanelTabs {
    /// The tab row shows with a tab besides the chat.
    pub fn shown(&self) -> bool {
        self.queue.is_some() || self.about
    }
}

fn array_len(value: Option<&Json>) -> usize {
    value.and_then(Json::as_array).map_or(0, <[Json]>::len)
}

pub fn panel_tabs(model: &ChatModel, queue_refused: bool, tab: Tab) -> PanelTabs {
    let queue = model.queue.as_ref();
    let requests_on = present(info_field(model, "requests"), "enabled").is_some()
        || truthy(queue.and_then(|queue| queue.get("enabled")));
    let queue_on = model.has("requests") && !queue_refused && requests_on;
    let about = info_field(model, "about").filter(|about| about.truthy());
    let described = about.is_some_and(|about| {
        truthy(about.get("description")) || array_len(present(Some(about), "links")) > 0
    });
    let can_edit = model.you.as_ref().is_some_and(You::can_edit_about);
    let about_on = model.has("about") && (described || can_edit);
    let waiting = array_len(queue.and_then(|queue| queue.get("items")));
    PanelTabs {
        tab: match tab {
            Tab::Queue if !queue_on => Tab::Chat,
            Tab::About if !about_on => Tab::Chat,
            tab => tab,
        },
        queue: queue_on.then(|| {
            if waiting > 0 {
                format!("Queue · {waiting}")
            } else {
                "Queue".into()
            }
        }),
        about: about_on,
    }
}

/// The chat's settings as chips above the messages.
pub fn chat_modes(model: &ChatModel) -> Vec<String> {
    let setting = |key: &str| model.settings.get(key);
    let mut modes = Vec::new();
    if !truthy(setting("enabled")) {
        modes.push("Chat off".to_owned());
    }
    if greater(setting("slowMode"), Some(&Json::Num(0.0))) {
        modes.push(format!("Slow mode {} s", js_text(setting("slowMode"))));
    }
    for (key, label) in [
        ("friendsOnly", "Friends only"),
        ("supportersOnly", "Supporters only"),
        ("emoteOnly", "Emotes only"),
    ] {
        if truthy(setting(key)) {
            modes.push(label.to_owned());
        }
    }
    if !truthy(setting("linksAllowed")) {
        modes.push("No links".to_owned());
    }
    modes
}

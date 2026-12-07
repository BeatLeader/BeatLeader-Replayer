//! The live view's texts: the LIVE pill, the channel's card, the HUD's line while the live clock holds.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round};

/// ms the pill says a map ended.
pub const END_LINGER_MS: f64 = 3000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillState {
    On,
    Wait,
    Behind,
}

impl PillState {
    pub fn as_str(self) -> &'static str {
        match self {
            PillState::On => "on",
            PillState::Wait => "wait",
            PillState::Behind => "behind",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Connecting,
    Offline,
    Private,
    Friends,
    Login,
    Missing,
    Refused,
}

impl CardKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CardKind::Connecting => "connecting",
            CardKind::Offline => "offline",
            CardKind::Private => "private",
            CardKind::Friends => "friends",
            CardKind::Login => "login",
            CardKind::Missing => "missing",
            CardKind::Refused => "refused",
        }
    }

    /// A refused join's card, by the server's words.
    pub fn of_refusal(text: &str) -> CardKind {
        let lower = text.to_lowercase();
        let login =
            lower.contains("authenticat") || lower.contains("log in") || lower.contains("login");
        if lower.contains("private") {
            CardKind::Private
        } else if lower.contains("friend") {
            CardKind::Friends
        } else if login {
            CardKind::Login
        } else {
            CardKind::Refused
        }
    }
}

/// The channel's coarse status as the menu's pill reads it.
pub fn status_text(status: Option<&str>) -> Option<&'static str> {
    Some(match status? {
        "MainMenu" => "In the main menu",
        "SoloSongSelection" => "Picking a song",
        "MultiplayerLobby" => "In a multiplayer lobby",
        "Campaign" => "In the campaign",
        "online" => "In the menu",
        "startedMap" => "Starting a map",
        "paused" => "Paused",
        "resumed" | "playing" => "Playing",
        "offline" => "Offline",
        _ => return None,
    })
}

/// The load that plays, as the pill reads it.
#[derive(Clone, Copy, Debug, Default)]
pub struct PillLoad {
    pub menu: bool,
    pub started: bool,
    pub keep_canvas: bool,
    pub finished: bool,
    /// The newest frame's time.
    pub edge: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct PillInput {
    pub reconnecting: bool,
    pub load: Option<PillLoad>,
    /// ms on the view's clock since the map ended (None: not ended).
    pub since_end: Option<f64>,
    pub end_type: Option<String>,
    pub following: bool,
    pub delay: f64,
    /// The song time the pill is for.
    pub song_time: f64,
    /// The channel's recording is a newer one, not finished.
    pub newer: bool,
    pub channel_in_menu: bool,
    pub status: Option<String>,
    pub viewers: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    pub text: String,
    pub title: String,
    pub state: PillState,
    /// The menu's status line.
    pub status: Option<String>,
    pub viewers: Option<String>,
}

pub fn pill(input: &PillInput) -> Pill {
    let mut text = "LIVE".to_owned();
    let mut title = "Watching live".to_owned();
    let mut state = PillState::On;
    let just_ended = input.since_end.is_some_and(|since| since < END_LINGER_MS) && input.following;
    let menu = input.load.is_some_and(|load| load.menu);
    let status = status_text(input.status.as_deref());
    match input.load {
        _ if input.reconnecting => {
            text = "Reconnecting".into();
            title = "The connection to the stream dropped: reconnecting".into();
            state = PillState::Wait;
        }
        Some(load) if !load.started => {
            state = if load.keep_canvas {
                PillState::On
            } else {
                PillState::Wait
            };
        }
        None => state = PillState::Wait,
        Some(load) if just_ended && (load.menu || load.finished) => {
            text = if input.end_type.as_deref() == Some("Fail") {
                "Failed"
            } else {
                "Ended"
            }
            .into();
            title = "The map ended: the stream goes on".into();
            state = PillState::Wait;
        }
        Some(load) if !load.menu && (!input.following || load.finished) => {
            let behind = load
                .edge
                .map_or(0.0, |edge| (edge - input.delay - input.song_time).max(0.0));
            text = if input.newer {
                "New map · Go live".into()
            } else if load.finished {
                if input.channel_in_menu {
                    "Go live".into()
                } else {
                    "Ended".into()
                }
            } else {
                format!("-{} s · Go live", js_number(js_round(behind)))
            };
            title = "Back to the live stream".into();
            state = if load.finished && !input.newer {
                PillState::Wait
            } else {
                PillState::Behind
            };
        }
        Some(_) => {}
    }
    if menu && state == PillState::On {
        text = "LIVE".into();
        title = status.unwrap_or("In the menu").into();
    }
    Pill {
        text,
        title,
        state,
        status: menu.then(|| status.unwrap_or("In the menu").to_owned()),
        viewers: input.viewers.map(js_number),
    }
}

/// The card's title and text. `logged_in`: the viewer has a role (not anonymous).
pub fn card_lines(
    kind: CardKind,
    name: &str,
    player_id: &str,
    detail: &str,
    logged_in: bool,
) -> (String, String) {
    match kind {
        CardKind::Connecting => (format!("Joining {name}'s stream..."), String::new()),
        CardKind::Offline => (
            format!("{name} is offline"),
            "The stream shows here as soon as they play.".into(),
        ),
        CardKind::Private => (format!("{name}'s stream is private"), String::new()),
        CardKind::Friends => (
            format!("Only {name}'s friends can watch"),
            if logged_in {
                String::new()
            } else {
                "Log in on BeatLeader if you are one of them.".into()
            },
        ),
        CardKind::Login => (
            format!("Log in to watch {name}'s stream"),
            "Only their friends can watch it.".into(),
        ),
        CardKind::Missing => (format!("No BeatLeader player {player_id}"), String::new()),
        CardKind::Refused => ("This stream cannot be watched".into(), detail.to_owned()),
    }
}

/// The card's buttons: Log in (BeatLeader's sign-in), the channel's Profile.
pub fn card_buttons(kind: CardKind) -> (bool, bool) {
    (
        matches!(kind, CardKind::Friends | CardKind::Login),
        !matches!(kind, CardKind::Missing | CardKind::Connecting),
    )
}

/// What holds the live clock, as the HUD says it (instead of PAUSED).
#[derive(Clone, Debug, Default)]
pub struct HoldInput {
    pub holding: bool,
    pub user_paused: bool,
    pub reconnecting: bool,
    pub paused_by_streamer: bool,
    /// The menu plays and the next map started.
    pub next_map_coming: bool,
    pub name: String,
}

pub fn hold_text(input: &HoldInput) -> Option<String> {
    if !input.holding || input.user_paused {
        return None;
    }
    if input.reconnecting {
        return Some("Reconnecting to the stream...".into());
    }
    if input.paused_by_streamer {
        return Some(format!("{} paused", input.name));
    }
    if input.next_map_coming {
        return None;
    }
    Some("Waiting for the stream...".into())
}

/// A live load's line before its session.
pub fn loading_text(
    menu: bool,
    replay_ready: bool,
    map_ready: bool,
    reconnecting: bool,
) -> &'static str {
    if menu {
        "Joining the menu..."
    } else if !replay_ready {
        if reconnecting {
            "Reconnecting to the stream..."
        } else {
            "Joining the stream..."
        }
    } else if map_ready {
        "Downloading song..."
    } else {
        "Downloading map..."
    }
}

/// The channel's name: the channel's, the profile's, else the id.
pub fn channel_name(channel: Option<&Json>, profile: Option<&Json>, player_id: &str) -> String {
    crate::js::present(channel, "name")
        .or_else(|| crate::js::present(profile, "name"))
        .map_or_else(|| player_id.to_owned(), Json::to_js_string)
}

/// The view shows channel `id`: the one it was opened with or the main id that alias resolved to (any case).
pub fn shows_channel(id: &str, player_id: &str, opened: &str) -> bool {
    let lower = id.to_lowercase();
    lower == player_id.to_lowercase() || lower == opened.to_lowercase()
}

/// The page's query after ?live= resolved to the main id (PROTOCOL 1.1).
pub fn resolved_search(search: &str, player_id: &str) -> String {
    let bytes = search.as_bytes();
    let found = (0..bytes.len().saturating_sub(5))
        .find(|&k| matches!(bytes[k], b'?' | b'&') && search[k + 1..].starts_with("live="));
    let Some(at) = found else {
        return search.to_owned();
    };
    let value = at + 6;
    let end = search[value..]
        .find(['&', '#'])
        .map_or(search.len(), |k| value + k);
    format!(
        "{}live={}{}",
        &search[..at + 1],
        bsr_shell_core::sources::encode_component(player_id),
        &search[end..]
    )
}

/// The channel's BeatLeader profile.
pub fn profile_url(player_id: &str) -> String {
    format!(
        "https://beatleader.com/u/{}",
        bsr_shell_core::sources::encode_component(player_id)
    )
}

/// The card's picture: the channel's or the profile's avatar (none for a missing player).
pub fn card_avatar(
    channel: Option<&Json>,
    profile: Option<&Json>,
    kind: CardKind,
) -> Option<String> {
    let avatar =
        crate::js::present(channel, "avatar").or_else(|| crate::js::present(profile, "avatar"));
    avatar
        .filter(|_| kind != CardKind::Missing)
        .map(Json::to_js_string)
}

/// The card's "Log in" line reads whether the viewer has a role (not anonymous).
pub fn logged_in(you: Option<&Json>) -> bool {
    you.is_some_and(|you| {
        you.truthy() && you.get("role").and_then(Json::as_str) != Some("anonymous")
    })
}

/// When the Up next card shows: a switch that has to load (the canvas kept, no session yet), the next map starting
/// (the menu plays, a recording started since: `over`), the menu or a finished map; never over the channel's card.
pub fn up_next_moment(
    card: bool,
    load: Option<PillLoad>,
    session: bool,
    over: bool,
) -> Option<crate::upnext::CardMoment> {
    use crate::upnext::CardMoment;
    let load = load.filter(|_| !card)?;
    if load.keep_canvas && !session {
        Some(CardMoment::Loading)
    } else if load.menu && over {
        Some(CardMoment::Starting)
    } else if load.menu || load.finished {
        Some(CardMoment::Menu)
    } else {
        None
    }
}

/// m:ss, h:mm:ss from an hour.
pub fn clock_text(ms: f64) -> String {
    let seconds = js_round(ms / 1000.0).max(0.0) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

//! The chat's texts: the server's refusals as the viewer reads them, why one can't chat, request keys and the queue's
//! rules, a quiz's phase, the moderation log.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round, js_string_to_number, js_trim};

use super::message::{CantChat, You};
use super::MAX_TEXT;
use crate::view::clock_text;

const KEY_PREFIXES: [&str; 4] = [
    "beatsaver.com/maps/",
    "beatsaver.com/beatmap/",
    "bsaber.com/songs/",
    "beatsaver://",
];
const MAX_KEY: usize = 6;

/// A refusal's code (PROTOCOL 2.2-2.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    LoginRequired,
    RateLimited,
    SlowMode,
    Duplicate,
    Banned,
    Timeout,
    ChatDisabled,
    FriendsOnly,
    SupportersOnly,
    LinksNotAllowed,
    TooLong,
    NotFound,
    NotAllowed,
    PollActive,
    AlreadyVoted,
    EmoteOnly,
    LimitReached,
    RequestsDisabled,
    QueueClosed,
    /// queue_full, request_limit, cooldown, already_queued, recently_played, blocked, map_rejected: the server says why.
    MapRefused,
    RequestBanned,
    MapNotFound,
    NotJoined,
    Closed,
    TimeoutRequest,
    BadRequest,
    Other,
}

impl ErrorCode {
    pub fn of(code: &str) -> ErrorCode {
        use ErrorCode as E;
        match code {
            "login_required" => E::LoginRequired,
            "rate_limited" => E::RateLimited,
            "slow_mode" => E::SlowMode,
            "duplicate" => E::Duplicate,
            "banned" => E::Banned,
            "timeout" => E::Timeout,
            "chat_disabled" => E::ChatDisabled,
            "friends_only" => E::FriendsOnly,
            "supporters_only" => E::SupportersOnly,
            "links_not_allowed" => E::LinksNotAllowed,
            "too_long" => E::TooLong,
            "not_found" => E::NotFound,
            "not_allowed" => E::NotAllowed,
            "poll_active" => E::PollActive,
            "already_voted" => E::AlreadyVoted,
            "emote_only" => E::EmoteOnly,
            "limit_reached" => E::LimitReached,
            "requests_disabled" => E::RequestsDisabled,
            "queue_closed" => E::QueueClosed,
            "queue_full" | "request_limit" | "cooldown" | "already_queued" | "recently_played"
            | "blocked" | "map_rejected" => E::MapRefused,
            "request_banned" => E::RequestBanned,
            "map_not_found" => E::MapNotFound,
            "not_joined" => E::NotJoined,
            "closed" => E::Closed,
            "timeout_request" => E::TimeoutRequest,
            "bad_request" => E::BadRequest,
            _ => E::Other,
        }
    }
}

/// An `error` reply as the texts read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatError {
    pub code: Option<String>,
    /// The server's words ("" without).
    pub error: String,
    /// s, when the server said.
    pub retry_after: Option<f64>,
    pub action: Option<String>,
}

impl ChatError {
    pub fn of(e: &Json) -> ChatError {
        let field = |k: &str| e.get(k).filter(|v| v.truthy()).map(Json::to_js_string);
        ChatError {
            code: field("code"),
            error: field("error").unwrap_or_default(),
            retry_after: e
                .get("retryAfter")
                .filter(|v| v.truthy())
                .and_then(Json::as_f64),
            action: field("action"),
        }
    }

    pub fn code(&self) -> ErrorCode {
        self.code.as_deref().map_or(ErrorCode::Other, ErrorCode::of)
    }
}

/// s as the texts say a wait: "45 s", "1:15".
fn wait_text(s: f64) -> String {
    if s >= 60.0 {
        format!(
            "{}:{:0>2}",
            js_number((s / 60.0).floor()),
            js_number(s % 60.0)
        )
    } else {
        format!("{} s", js_number(s))
    }
}

/// `name`: the streamer's ("the streamer" when not known).
pub fn error_text(e: &ChatError, name: &str) -> String {
    use ErrorCode as E;
    let after = e.retry_after.map(|s| wait_text(s.ceil()));
    let said = (!e.error.is_empty()).then_some(e.error.as_str());
    match e.code() {
        E::LoginRequired => "Log in on BeatLeader to chat.".into(),
        E::RateLimited => match after {
            Some(a) => format!("You're sending too fast: wait {a}."),
            None => "You're sending too fast.".into(),
        },
        E::SlowMode => match after {
            Some(a) => format!("Slow mode: you can send again in {a}."),
            None => "Slow mode is on.".into(),
        },
        E::Duplicate => "You just sent that.".into(),
        E::Banned if e.error.to_lowercase().contains("beatleader") => {
            "You're banned on BeatLeader: you can watch, not chat.".into()
        }
        E::Banned => "You're banned from this chat: you can still watch.".into(),
        E::Timeout => match after {
            Some(a) => format!("You're timed out for {a}."),
            None => "You're timed out.".into(),
        },
        E::ChatDisabled => "The chat is off.".into(),
        E::FriendsOnly => format!("Only {name}'s friends can chat right now."),
        E::SupportersOnly => "Only supporters can chat right now.".into(),
        E::LinksNotAllowed => "Links aren't allowed in this chat.".into(),
        E::TooLong => format!("Messages can be up to {MAX_TEXT} characters."),
        E::NotFound => match e.action.as_deref() {
            Some("chat") => "The message you replied to is gone.".into(),
            Some("vote") => "That poll has ended.".into(),
            _ => "That isn't there any more.".into(),
        },
        E::NotAllowed => "You can't do that here.".into(),
        E::PollActive => "A poll is already running.".into(),
        E::AlreadyVoted => "You voted already.".into(),
        E::EmoteOnly => "Emote-only mode: send emotes only.".into(),
        E::LimitReached => said.unwrap_or("The limit is reached.").into(),
        E::RequestsDisabled => "Requests are off in this channel.".into(),
        E::QueueClosed => "The request queue is closed.".into(),
        E::MapRefused => match said {
            Some(s) if s.ends_with(['.', '!', '?']) => s.into(),
            Some(s) => format!("{s}."),
            None => "That map can't be requested.".into(),
        },
        E::RequestBanned => "You can't request maps in this channel.".into(),
        E::MapNotFound => match said {
            Some(s) => format!("No such map: {s}."),
            None => "No such map on BeatSaver.".into(),
        },
        E::NotJoined | E::Closed => "Not connected: reconnecting...".into(),
        E::TimeoutRequest | E::BadRequest | E::Other => said.unwrap_or("That didn't work.").into(),
    }
}

/// Why the viewer can't chat; None when they can. `now`: server ms.
pub fn cant_chat_text(you: Option<&You>, name: &str, now: f64) -> Option<String> {
    let you = you.filter(|y| !y.can_chat)?;
    Some(match you.cant_chat.unwrap_or(CantChat::Other) {
        CantChat::Login => "Log in on BeatLeader to chat and vote.".into(),
        CantChat::Banned => "You're banned from this chat: you can still watch.".into(),
        CantChat::GlobalBan => "You're banned on BeatLeader: you can watch, not chat.".into(),
        CantChat::Timeout => {
            let s = you
                .timeout_until
                .map_or(0.0, |until| ((until - now) / 1000.0).ceil().max(0.0));
            if s > 0.0 {
                format!("You're timed out for {}.", wait_text(s))
            } else {
                "You're timed out.".into()
            }
        }
        CantChat::Disabled => "The chat is off.".into(),
        CantChat::FriendsOnly => format!("Only {name}'s friends can chat right now."),
        CantChat::SupportersOnly => "Only supporters can chat right now.".into(),
        CantChat::Other => "You can't chat right now.".into(),
    })
}

/// None: the streamer's pick.
pub fn difficulty_label(difficulty: Option<&str>) -> String {
    match difficulty.filter(|d| !d.is_empty()) {
        None => "Any".into(),
        Some("ExpertPlus") => "Expert+".into(),
        Some(d) => d.into(),
    }
}

/// s as m:ss (h:mm:ss from an hour); JavaScript's `+s` of the value.
pub fn length_text(s: &Json) -> String {
    let n = match s {
        Json::Num(n) => *n,
        Json::Str(t) => js_string_to_number(t),
        Json::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    };
    let n = if n.is_nan() { 0.0 } else { n };
    clock_text(js_round(n).max(0.0) * 1000.0)
}

fn hex_run(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_hexdigit).count()
}

fn word_byte(b: Option<u8>) -> bool {
    b.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// PROTOCOL 2.6: a BeatSaver key or link.
pub fn request_key(input: &str) -> Option<String> {
    let t = js_trim(input);
    let run = hex_run(t);
    if run == t.len() && (1..=MAX_KEY).contains(&run) {
        return Some(t.to_ascii_lowercase());
    }
    let lower = t.to_ascii_lowercase();
    for at in 0..lower.len() {
        for prefix in KEY_PREFIXES {
            let Some(rest) = lower.get(at..).and_then(|r| r.strip_prefix(prefix)) else {
                continue;
            };
            let run = hex_run(rest);
            if (1..=MAX_KEY).contains(&run) && !word_byte(rest.as_bytes().get(run).copied()) {
                return Some(rest[..run].to_owned());
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuizPhase {
    /// A plain poll.
    Poll,
    Voting,
    /// Voting is over, the answer waits.
    Closed,
    Revealed,
    Cancelled,
}

impl QuizPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            QuizPhase::Poll => "poll",
            QuizPhase::Voting => "voting",
            QuizPhase::Closed => "closed",
            QuizPhase::Revealed => "revealed",
            QuizPhase::Cancelled => "cancelled",
        }
    }
}

pub fn quiz_phase(poll: Option<&Json>) -> QuizPhase {
    let Some(p) = poll.filter(|p| p.get("kind").and_then(Json::as_str) == Some("quiz")) else {
        return QuizPhase::Poll;
    };
    match p.get("status").and_then(Json::as_str) {
        Some("active") => QuizPhase::Voting,
        Some("revealed") => QuizPhase::Revealed,
        Some("cancelled") => QuizPhase::Cancelled,
        _ => QuizPhase::Closed,
    }
}

fn name_of(user: Option<&Json>) -> Option<String> {
    user.filter(|u| u.truthy())
        .map(|u| u.get("name").map_or("undefined".into(), Json::to_js_string))
}

/// A moderation log entry (PROTOCOL 2.2 modLog); `now`: server ms.
pub fn log_text(e: &Json, now: f64) -> String {
    let field = |k: &str| e.get(k).filter(|v| v.truthy()).map(Json::to_js_string);
    let by = name_of(e.get("by")).unwrap_or_else(|| "Someone".into());
    let target = name_of(e.get("target")).unwrap_or_default();
    let at = e.get("at").and_then(Json::as_f64).unwrap_or(0.0);
    let s = js_round((now - at) / 1000.0).max(0.0);
    let ago = if s < 60.0 {
        format!("{} s", js_number(s))
    } else if s < 3600.0 {
        format!("{} min", js_number((s / 60.0).floor()))
    } else {
        format!("{} h", js_number((s / 3600.0).floor()))
    };
    let action = e
        .get("action")
        .map_or("undefined".into(), Json::to_js_string);
    let reason = field("reason");
    let quoted = reason
        .as_ref()
        .map_or(String::new(), |r| format!(" \"{r}\""));
    let what = match action.as_str() {
        "deleteMessage" => format!("deleted a message by {target}"),
        "timeout" => {
            let duration = e
                .get("duration")
                .filter(|d| d.truthy())
                .and_then(Json::as_f64)
                .map_or(String::new(), |d| {
                    format!(" for {}", clock_text(d * 1000.0))
                });
            format!("timed out {target}{duration}")
        }
        "untimeout" => format!("lifted {target}'s timeout"),
        "ban" => format!("banned {target}"),
        "unban" => format!("unbanned {target}"),
        "clearChat" => "cleared the chat".into(),
        "pin" => "pinned a message".into(),
        "unpin" => "unpinned the message".into(),
        "chatSettings" => "changed the chat settings".into(),
        "setRole" => format!(
            "made {target} {}",
            match reason.as_deref() {
                Some("vip") => "a VIP",
                Some("moderator") => "a moderator",
                _ => "a viewer",
            }
        ),
        "createPoll" => format!("started a poll{quoted}"),
        "endPoll" => "ended the poll".into(),
        "cancelPoll" => "cancelled the poll".into(),
        "revealQuiz" => format!("revealed the quiz{quoted}"),
        "resetQuizLeaderboard" => "reset the quiz leaderboard".into(),
        "setCommand" => format!("saved the command {}", reason.clone().unwrap_or_default()),
        "deleteCommand" => format!("deleted the command {}", reason.clone().unwrap_or_default()),
        "queueRemove" => "removed a request".into(),
        "queueMove" => "moved a request".into(),
        "queueClear" => "cleared the queue".into(),
        "queueBlock" => "blocked a map or mapper".into(),
        "requestBan" => "changed a request ban".into(),
        "songMessage" => "added a note to a request".into(),
        "requestSettings" => "changed the request settings".into(),
        other => other.into(),
    };
    let why = match &reason {
        Some(r) if action.contains("timeout") || action.contains("ban") => format!(": {r}"),
        _ => String::new(),
    };
    format!("{by} {what}{why} · {ago} ago")
}

/// The request settings as the Queue tab says them.
pub fn queue_rules(s: &Json) -> String {
    let number = |k: &str| s.get(k).filter(|v| v.truthy()).and_then(Json::as_f64);
    let mut rules = Vec::new();
    let modes: Vec<String> = s
        .get("modes")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .map(Json::to_js_string)
        .collect();
    if !modes.is_empty() {
        rules.push(format!("{} maps", modes.join(" / ")));
    }
    if let Some(d) = number("maxDuration") {
        rules.push(format!("up to {}", length_text(&Json::Num(d))));
    }
    if let Some(d) = number("minDuration") {
        rules.push(format!("at least {}", length_text(&Json::Num(d))));
    }
    if let Some(n) = number("maxPerUser") {
        rules.push(format!("{} per person", js_number(n)));
    }
    if let Some(n) = number("cooldown") {
        rules.push(format!("{} s between requests", js_number(n)));
    }
    match s.get("minRole").and_then(Json::as_str) {
        Some("vip") => rules.push("VIPs and up".into()),
        Some(role) if !role.is_empty() && role != "viewer" => rules.push(format!("{role}s and up")),
        _ => {}
    }
    rules.join(" · ")
}

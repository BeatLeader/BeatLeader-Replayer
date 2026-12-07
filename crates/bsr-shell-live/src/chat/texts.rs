//! The chat's texts: refusals, why one can't chat, request keys and rules, a quiz's phase, the moderation log.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::number::{js_number, js_round, js_string_to_number, js_trim};

use super::message::{CantChat, You};
use super::MAX_TEXT;
use crate::js::to_number;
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
    pub fn of(reply: &Json) -> ChatError {
        let field = |key: &str| {
            reply
                .get(key)
                .filter(|value| value.truthy())
                .map(Json::to_js_string)
        };
        ChatError {
            code: field("code"),
            error: field("error").unwrap_or_default(),
            retry_after: reply
                .get("retryAfter")
                .filter(|value| value.truthy())
                .and_then(Json::as_f64),
            action: field("action"),
        }
    }

    pub fn code(&self) -> ErrorCode {
        self.code.as_deref().map_or(ErrorCode::Other, ErrorCode::of)
    }
}

/// s as the texts say a wait: "45 s", "1:15".
fn wait_text(seconds: f64) -> String {
    if seconds >= 60.0 {
        format!(
            "{}:{:0>2}",
            js_number((seconds / 60.0).floor()),
            js_number(seconds % 60.0)
        )
    } else {
        format!("{} s", js_number(seconds))
    }
}

/// `name`: the streamer's ("the streamer" when not known).
pub fn error_text(error: &ChatError, name: &str) -> String {
    use ErrorCode as E;
    let after = error.retry_after.map(|seconds| wait_text(seconds.ceil()));
    let said = (!error.error.is_empty()).then_some(error.error.as_str());
    match error.code() {
        E::LoginRequired => "Log in on BeatLeader to chat.".into(),
        E::RateLimited => match after {
            Some(wait) => format!("You're sending too fast: wait {wait}."),
            None => "You're sending too fast.".into(),
        },
        E::SlowMode => match after {
            Some(wait) => format!("Slow mode: you can send again in {wait}."),
            None => "Slow mode is on.".into(),
        },
        E::Duplicate => "You just sent that.".into(),
        E::Banned if error.error.to_lowercase().contains("beatleader") => {
            "You're banned on BeatLeader: you can watch, not chat.".into()
        }
        E::Banned => "You're banned from this chat: you can still watch.".into(),
        E::Timeout => match after {
            Some(wait) => format!("You're timed out for {wait}."),
            None => "You're timed out.".into(),
        },
        E::ChatDisabled => "The chat is off.".into(),
        E::FriendsOnly => format!("Only {name}'s friends can chat right now."),
        E::SupportersOnly => "Only supporters can chat right now.".into(),
        E::LinksNotAllowed => "Links aren't allowed in this chat.".into(),
        E::TooLong => format!("Messages can be up to {MAX_TEXT} characters."),
        E::NotFound => match error.action.as_deref() {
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
            Some(said) if said.ends_with(['.', '!', '?']) => said.into(),
            Some(said) => format!("{said}."),
            None => "That map can't be requested.".into(),
        },
        E::RequestBanned => "You can't request maps in this channel.".into(),
        E::MapNotFound => match said {
            Some(said) => format!("No such map: {said}."),
            None => "No such map on BeatSaver.".into(),
        },
        E::NotJoined | E::Closed => "Not connected: reconnecting...".into(),
        E::TimeoutRequest | E::BadRequest | E::Other => said.unwrap_or("That didn't work.").into(),
    }
}

/// Why the viewer can't chat; None when they can. `now`: server ms.
pub fn cant_chat_text(you: Option<&You>, name: &str, now: f64) -> Option<String> {
    let you = you.filter(|you| !you.can_chat)?;
    Some(match you.cant_chat.unwrap_or(CantChat::Other) {
        CantChat::Login => "Log in on BeatLeader to chat and vote.".into(),
        CantChat::Banned => "You're banned from this chat: you can still watch.".into(),
        CantChat::GlobalBan => "You're banned on BeatLeader: you can watch, not chat.".into(),
        CantChat::Timeout => {
            let seconds = you
                .timeout_until
                .map_or(0.0, |until| ((until - now) / 1000.0).ceil().max(0.0));
            if seconds > 0.0 {
                format!("You're timed out for {}.", wait_text(seconds))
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
    match difficulty.filter(|difficulty| !difficulty.is_empty()) {
        None => "Any".into(),
        Some("ExpertPlus") => "Expert+".into(),
        Some(difficulty) => difficulty.into(),
    }
}

/// s as m:ss (h:mm:ss from an hour); JavaScript's `+s` of the value.
pub fn length_text(seconds: &Json) -> String {
    let n = match seconds {
        Json::Num(n) => *n,
        Json::Str(text) => js_string_to_number(text),
        Json::Bool(value) => f64::from(u8::from(*value)),
        _ => 0.0,
    };
    let n = if n.is_nan() { 0.0 } else { n };
    clock_text(js_round(n).max(0.0) * 1000.0)
}

fn hex_run(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_hexdigit).count()
}

fn word_byte(byte: Option<u8>) -> bool {
    byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// PROTOCOL 2.6: a BeatSaver key or link.
pub fn request_key(input: &str) -> Option<String> {
    let trimmed = js_trim(input);
    let run = hex_run(trimmed);
    if run == trimmed.len() && (1..=MAX_KEY).contains(&run) {
        return Some(trimmed.to_ascii_lowercase());
    }
    let lower = trimmed.to_ascii_lowercase();
    for at in 0..lower.len() {
        for prefix in KEY_PREFIXES {
            let Some(rest) = lower.get(at..).and_then(|rest| rest.strip_prefix(prefix)) else {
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
    let Some(poll) = poll.filter(|poll| poll.get("kind").and_then(Json::as_str) == Some("quiz"))
    else {
        return QuizPhase::Poll;
    };
    match poll.get("status").and_then(Json::as_str) {
        Some("active") => QuizPhase::Voting,
        Some("revealed") => QuizPhase::Revealed,
        Some("cancelled") => QuizPhase::Cancelled,
        _ => QuizPhase::Closed,
    }
}

fn name_of(user: Option<&Json>) -> Option<String> {
    user.filter(|user| user.truthy())
        .map(|user| js_text(user.get("name")))
}

/// A moderation log entry (PROTOCOL 2.2 modLog); `now`: server ms.
pub fn log_text(entry: &Json, now: f64) -> String {
    let field = |key: &str| {
        entry
            .get(key)
            .filter(|value| value.truthy())
            .map(Json::to_js_string)
    };
    let by = name_of(entry.get("by")).unwrap_or_else(|| "Someone".into());
    let target = name_of(entry.get("target")).unwrap_or_default();
    let at = entry.get("at").and_then(Json::as_f64).unwrap_or(0.0);
    let seconds = js_round((now - at) / 1000.0).max(0.0);
    let ago = if seconds < 60.0 {
        format!("{} s", js_number(seconds))
    } else if seconds < 3600.0 {
        format!("{} min", js_number((seconds / 60.0).floor()))
    } else {
        format!("{} h", js_number((seconds / 3600.0).floor()))
    };
    let action = js_text(entry.get("action"));
    let reason = field("reason");
    let quoted = reason
        .as_ref()
        .map_or(String::new(), |reason| format!(" \"{reason}\""));
    let what = match action.as_str() {
        "deleteMessage" => format!("deleted a message by {target}"),
        "timeout" => {
            let duration = entry
                .get("duration")
                .filter(|duration| duration.truthy())
                .map_or(String::new(), |duration| {
                    format!(" for {}", clock_text(to_number(Some(duration)) * 1000.0))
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
        Some(reason) if action.contains("timeout") || action.contains("ban") => {
            format!(": {reason}")
        }
        _ => String::new(),
    };
    format!("{by} {what}{why} · {ago} ago")
}

/// The request settings as the Queue tab says them.
pub fn queue_rules(settings: &Json) -> String {
    let set = |key: &str| settings.get(key).filter(|value| value.truthy());
    let mut rules = Vec::new();
    let modes: Vec<String> = settings
        .get("modes")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .map(Json::to_js_string)
        .collect();
    if !modes.is_empty() {
        rules.push(format!("{} maps", modes.join(" / ")));
    }
    if let Some(duration) = set("maxDuration") {
        rules.push(format!("up to {}", length_text(duration)));
    }
    if let Some(duration) = set("minDuration") {
        rules.push(format!("at least {}", length_text(duration)));
    }
    if let Some(count) = set("maxPerUser") {
        rules.push(format!("{} per person", count.to_js_string()));
    }
    if let Some(seconds) = set("cooldown") {
        rules.push(format!("{} s between requests", seconds.to_js_string()));
    }
    match settings.get("minRole").and_then(Json::as_str) {
        Some("vip") => rules.push("VIPs and up".into()),
        Some(role) if !role.is_empty() && role != "viewer" => rules.push(format!("{role}s and up")),
        _ => {}
    }
    rules.join(" · ")
}

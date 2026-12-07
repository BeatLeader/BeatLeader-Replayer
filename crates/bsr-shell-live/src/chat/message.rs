//! A chat message and the people in it, read from the server's JSON (PROTOCOL 2.1, 2.2).

use bsr_shell_core::json::Json;

use super::parts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Anonymous,
    Viewer,
    Vip,
    Moderator,
    Broadcaster,
    /// The server's own replies (PROTOCOL 2.5).
    Bot,
}

impl std::str::FromStr for Role {
    type Err = ();

    fn from_str(s: &str) -> Result<Role, ()> {
        Ok(match s {
            "anonymous" => Role::Anonymous,
            "viewer" => Role::Viewer,
            "vip" => Role::Vip,
            "moderator" => Role::Moderator,
            "broadcaster" => Role::Broadcaster,
            "bot" => Role::Bot,
            _ => return Err(()),
        })
    }
}

impl Role {
    /// PROTOCOL 2.2: broadcaster > moderator > vip > viewer > anonymous.
    pub fn rank(self) -> u8 {
        match self {
            Role::Anonymous | Role::Bot => 0,
            Role::Viewer => 1,
            Role::Vip => 2,
            Role::Moderator => 3,
            Role::Broadcaster => 4,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Anonymous => "anonymous",
            Role::Viewer => "viewer",
            Role::Vip => "vip",
            Role::Moderator => "moderator",
            Role::Broadcaster => "broadcaster",
            Role::Bot => "bot",
        }
    }
}

pub(super) fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .filter(|v| v.truthy())
        .map_or_else(String::new, Json::to_js_string)
}

pub(super) fn number(value: &Json, key: &str) -> Option<f64> {
    value.get(key).and_then(Json::as_f64)
}

pub(super) fn list<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    value.get(key).and_then(Json::as_array).unwrap_or(&[])
}

fn role_of(value: &Json) -> Option<Role> {
    value
        .get("role")
        .and_then(Json::as_str)
        .and_then(|r| r.parse().ok())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatUser {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub role: Option<Role>,
    pub admin: bool,
    pub badges: Vec<String>,
}

impl ChatUser {
    pub fn of(value: &Json) -> ChatUser {
        ChatUser {
            id: text(value, "id"),
            name: text(value, "name"),
            avatar: text(value, "avatar"),
            role: role_of(value),
            admin: value.get("admin").is_some_and(Json::truthy),
            badges: list(value, "badges")
                .iter()
                .filter_map(|b| b.as_str().map(str::to_owned))
                .collect(),
        }
    }

    /// The name as the chat shows it: the id without one.
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }

    /// PROTOCOL 2.2's rank of its role (0 without one).
    pub fn rank(&self) -> u8 {
        self.role.map_or(0, Role::rank)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyTo {
    pub user_id: String,
    pub user_name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MentionRange {
    pub user_id: Option<String>,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmoteRange {
    pub id: Json,
    pub code: Option<String>,
    pub start: f64,
    pub end: f64,
}

fn range_ends(value: &Json) -> (f64, f64) {
    (
        number(value, "start").unwrap_or(f64::NAN),
        number(value, "end").unwrap_or(f64::NAN),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Emote {
    pub id: Json,
    pub code: String,
    pub url: String,
    pub animated: bool,
    /// As the server sent it.
    pub raw: Json,
}

impl Emote {
    pub fn of(value: &Json) -> Emote {
        Emote {
            id: value.get("id").cloned().unwrap_or(Json::Null),
            code: text(value, "code"),
            url: text(value, "url"),
            animated: value.get("animated").is_some_and(Json::truthy),
            raw: value.clone(),
        }
    }
}

/// JavaScript's ToNumber of a field (None: undefined), as `>` reads it.
fn to_number(value: Option<&Json>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(b)) => f64::from(u8::from(*b)),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(s)) => bsr_shell_core::number::js_string_to_number(s),
        Some(_) => f64::NAN,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub id: Json,
    /// As compared: a null seq reads as 0, none as NaN.
    pub order: f64,
    /// A number seq.
    pub seq: Option<f64>,
    pub song_time: Option<f64>,
    pub recording_id: Json,
    pub bot: bool,
    pub user: Option<ChatUser>,
    pub text: String,
    pub reply_to: Option<ReplyTo>,
    /// None: a v2 server (names read from the text).
    pub mentions: Option<Vec<MentionRange>>,
    pub emotes: Vec<EmoteRange>,
    /// The text invokes a command (PROTOCOL 2.5).
    pub command: bool,
    /// As the server sent it.
    pub raw: Json,
}

impl ChatMessage {
    pub fn of(message: &Json) -> ChatMessage {
        let present = |key: &str| message.get(key).filter(|v| v.truthy());
        ChatMessage {
            id: message.get("id").cloned().unwrap_or(Json::Null),
            order: to_number(message.get("seq")),
            seq: number(message, "seq"),
            song_time: number(message, "songTime"),
            recording_id: message.get("recordingId").cloned().unwrap_or(Json::Null),
            bot: message.get("kind").and_then(Json::as_str) == Some("bot"),
            user: present("user").map(ChatUser::of),
            text: text(message, "text"),
            reply_to: present("replyTo").map(|r| ReplyTo {
                user_id: text(r, "userId"),
                user_name: text(r, "userName"),
                text: text(r, "text"),
            }),
            mentions: message
                .get("mentions")
                .and_then(Json::as_array)
                .map(|ranges| {
                    ranges
                        .iter()
                        .map(|r| {
                            let (start, end) = range_ends(r);
                            MentionRange {
                                user_id: r.get("userId").and_then(Json::as_str).map(str::to_owned),
                                start,
                                end,
                            }
                        })
                        .collect()
                }),
            emotes: list(message, "emotes")
                .iter()
                .map(|r| {
                    let (start, end) = range_ends(r);
                    EmoteRange {
                        id: r.get("id").cloned().unwrap_or(Json::Null),
                        code: r.get("code").and_then(Json::as_str).map(str::to_owned),
                        start,
                        end,
                    }
                })
                .collect(),
            command: present("command").is_some(),
            raw: message.clone(),
        }
    }
}

/// state.you.cantChatReason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CantChat {
    Login,
    Banned,
    GlobalBan,
    Timeout,
    Disabled,
    FriendsOnly,
    SupportersOnly,
    Other,
}

impl CantChat {
    fn of(reason: &str) -> CantChat {
        match reason {
            "login" => CantChat::Login,
            "banned" => CantChat::Banned,
            "globalBan" => CantChat::GlobalBan,
            "timeout" => CantChat::Timeout,
            "disabled" => CantChat::Disabled,
            "friendsOnly" => CantChat::FriendsOnly,
            "supportersOnly" => CantChat::SupportersOnly,
            _ => CantChat::Other,
        }
    }
}

/// The viewer as the chat reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct You {
    pub id: Option<String>,
    pub name: Option<String>,
    pub role: Option<Role>,
    pub admin: bool,
    pub can_chat: bool,
    pub cant_chat: Option<CantChat>,
    /// Server ms.
    pub timeout_until: Option<f64>,
    pub banned: bool,
}

impl You {
    pub fn of(value: &Json) -> You {
        let field = |k: &str| value.get(k).filter(|v| v.truthy()).map(Json::to_js_string);
        let flag = |k: &str| value.get(k).is_some_and(Json::truthy);
        You {
            id: field("id"),
            name: field("name"),
            role: role_of(value),
            admin: flag("admin"),
            can_chat: flag("canChat"),
            cant_chat: value
                .get("cantChatReason")
                .filter(|v| **v != Json::Null)
                .map(|r| CantChat::of(&r.to_js_string())),
            timeout_until: value
                .get("timeoutUntil")
                .filter(|v| v.truthy())
                .and_then(Json::as_f64),
            banned: flag("banned"),
        }
    }

    fn role_rank(&self) -> u8 {
        self.role.map_or(0, Role::rank)
    }

    /// 0 for a guest; an admin outranks the streamer.
    pub fn rank(&self) -> u8 {
        if self.id.is_none() {
            0
        } else if self.admin {
            5
        } else {
            self.role_rank()
        }
    }

    /// A command's or a request's minimum role (an unknown one: viewers).
    pub fn may_use(&self, min_role: Option<&str>) -> bool {
        let min = min_role
            .filter(|r| !r.is_empty())
            .and_then(|r| r.parse::<Role>().ok())
            .map(Role::rank)
            .filter(|r| *r > 0)
            .unwrap_or(1);
        self.rank() >= min
    }

    pub fn can_moderate(&self) -> bool {
        self.admin || self.role_rank() >= Role::Moderator.rank()
    }

    pub fn can_set_roles(&self) -> bool {
        self.admin || self.role == Some(Role::Broadcaster)
    }

    /// A lower rank; an admin over anyone but an admin.
    pub fn outranks(&self, target: &ChatUser) -> bool {
        !target.admin && (if self.admin { 5 } else { self.role_rank() }) > target.rank()
    }

    /// The streamer and admins write the about box and reset the quiz leaderboard (PROTOCOL 2.4, 2.9).
    pub fn can_edit_about(&self) -> bool {
        self.id.is_some() && (self.role == Some(Role::Broadcaster) || self.admin)
    }
}

pub fn mentions_you(message: &ChatMessage, you: Option<&You>) -> bool {
    let Some(id) = you.and_then(|y| y.id.as_deref()) else {
        return false;
    };
    match &message.mentions {
        Some(ranges) => ranges.iter().any(|r| r.user_id.as_deref() == Some(id)),
        None => parts::mentions_name(&message.text, you.and_then(|y| y.name.as_deref())),
    }
}

/// The bot's answers to the viewer's commands count too (PROTOCOL 2.1).
pub fn replies_to_you(message: &ChatMessage, you: Option<&You>) -> bool {
    let id = you.and_then(|y| y.id.as_deref());
    id.is_some() && message.reply_to.as_ref().map(|r| r.user_id.as_str()) == id
}

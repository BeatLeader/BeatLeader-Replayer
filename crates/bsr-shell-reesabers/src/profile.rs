use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::js_trim;

use crate::setup::{save_hint, Setup};

pub const SAVING: &str = "Saving...";
pub const KEPT: &str = "Kept as your setup.";
pub const LINK_COPIED: &str = "Link copied: it shows your setup to anyone opening it.";
pub const PICK_CHECKING: &str = "Checking your login...";
pub const PICK_LOG_IN: &str =
    "Log in on BeatLeader with a Patreon role (Tipper or higher) to pick presets.";
pub const PICK_SUPPORTERS: &str =
    "Picking presets requires a BeatLeader Patreon role (Tipper or higher).";

/// A PUT /user/reesabers's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAnswer<'a> {
    /// 200 with the setup the server keeps; `shown`: the answer's `shown` is not false.
    Saved { shown: bool },
    /// Any other answer: its status and its text.
    Status(u16, &'a str),
    /// No answer: the request's error.
    Failed(&'a str),
}

/// A DELETE /user/reesabers's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveAnswer<'a> {
    Status(u16),
    Failed(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileChange {
    /// The answer's setup is the profile's, and the viewer's own.
    Saved,
    /// The profile has no setup any more.
    Cleared,
    /// BeatLeader answered 401 to a save.
    LoggedOut,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileReply {
    pub change: ProfileChange,
    pub text: String,
    pub error: bool,
}

fn reply(change: ProfileChange, text: impl Into<String>, error: bool) -> ProfileReply {
    ProfileReply {
        change,
        text: text.into(),
        error,
    }
}

/// The 400's text without its quotes, and the hint for what the server said.
fn refused(body: &str) -> String {
    let body = body.strip_prefix('"').unwrap_or(body);
    let text = js_trim(body.strip_suffix('"').unwrap_or(body));
    let text = if text.is_empty() {
        "the server refused the setup"
    } else {
        text
    };
    let stop = if text.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    let hint = save_hint(text);
    let hint = if hint.is_empty() {
        String::new()
    } else {
        format!(" {hint}")
    };
    format!("Not saved: {text}{stop}{hint}")
}

pub fn save_reply(answer: SaveAnswer) -> ProfileReply {
    match answer {
        SaveAnswer::Saved { shown: true } => reply(
            ProfileChange::Saved,
            "Saved to your profile: your replays show it.",
            false,
        ),
        SaveAnswer::Saved { shown: false } => reply(
            ProfileChange::Saved,
            "Saved to your profile. Your role hides it from others for now.",
            false,
        ),
        SaveAnswer::Status(204, _) => reply(
            ProfileChange::Cleared,
            "Every list is empty, so your profile's setup is cleared.",
            false,
        ),
        SaveAnswer::Status(401, _) => reply(
            ProfileChange::LoggedOut,
            "Log in on BeatLeader to save your setup.",
            true,
        ),
        SaveAnswer::Status(400, body) => reply(ProfileChange::Unchanged, refused(body), true),
        SaveAnswer::Status(status, _) => reply(
            ProfileChange::Unchanged,
            format!("Saving failed ({status})."),
            true,
        ),
        SaveAnswer::Failed(why) => reply(
            ProfileChange::Unchanged,
            format!("Saving failed: {why}"),
            true,
        ),
    }
}

/// A 200 of GET / PUT /user/reesabers: the profile's setup, whether others see it, its presets' records as sent, when
/// it changed.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileBody {
    pub setup: Setup,
    pub shown: bool,
    pub presets: Vec<Json>,
    pub updated: Option<Json>,
}

impl ProfileBody {
    /// An answer's text, when it reads as JSON.
    pub fn read(text: &str) -> Option<ProfileBody> {
        let body = json::parse(text).ok()?;
        let presets = body.get("presets").and_then(Json::as_array).unwrap_or(&[]);
        Some(ProfileBody {
            setup: Setup::normalize(body.get("setup")),
            shown: body.get("shown") != Some(&Json::Bool(false)),
            presets: presets.to_vec(),
            updated: body.get("timeupdated").cloned(),
        })
    }
}

/// A PUT /user/reesabers's answer: `status` none when the request failed (`text`: its error), else the answer's text.
/// A 200 that does not read is a failure of its own.
pub fn save_answer(status: Option<u16>, text: &str) -> (SaveAnswer<'_>, Option<ProfileBody>) {
    match status {
        None => (SaveAnswer::Failed(text), None),
        Some(200) => match ProfileBody::read(text) {
            Some(body) => (SaveAnswer::Saved { shown: body.shown }, Some(body)),
            None => (SaveAnswer::Status(200, text), None),
        },
        Some(status) => (SaveAnswer::Status(status, text), None),
    }
}

/// What a GET of a saved setup answered, before its body is read: GET /user/reesabers (the viewer's profile) and
/// GET /player/{id}/reesabers (the replay player's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerStatus {
    /// 200: the body has it.
    Body,
    /// 401.
    LoggedOut,
    /// Any other status: none saved.
    Empty,
    /// No answer.
    Unread,
}

/// `status` none when the request failed.
pub fn answer_status(status: Option<u16>) -> AnswerStatus {
    match status {
        Some(200) => AnswerStatus::Body,
        Some(401) => AnswerStatus::LoggedOut,
        Some(_) => AnswerStatus::Empty,
        None => AnswerStatus::Unread,
    }
}

/// What a GET /user/reesabers says of the profile.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfileLoad {
    Setup(Box<ProfileBody>),
    /// BeatLeader answered 401: logged out.
    LoggedOut,
    /// No setup saved.
    Empty,
    /// No answer, or a 200 that does not read.
    Unread,
}

/// `status` none when the request failed; `text`: the answer's.
pub fn load_answer(status: Option<u16>, text: &str) -> ProfileLoad {
    match answer_status(status) {
        AnswerStatus::Body => ProfileBody::read(text).map_or(ProfileLoad::Unread, |body| {
            ProfileLoad::Setup(Box::new(body))
        }),
        AnswerStatus::LoggedOut => ProfileLoad::LoggedOut,
        AnswerStatus::Empty => ProfileLoad::Empty,
        AnswerStatus::Unread => ProfileLoad::Unread,
    }
}

/// A GET /player/{id}/reesabers's answer (`status` none when the request failed): the replay player's setup, whether
/// others see it and its presets' records as sent; None for no setup (any answer but a 200 the page reads: one that
/// is no JSON, null, or whose presets are neither a list nor empty).
pub fn player_answer(status: Option<u16>, text: &str) -> Option<ProfileBody> {
    if answer_status(status) != AnswerStatus::Body {
        return None;
    }
    let body = json::parse(text).ok().filter(|body| *body != Json::Null)?;
    let presets = match body.get("presets") {
        Some(Json::Arr(presets)) => presets.clone(),
        // a string's characters are no records
        Some(Json::Str(_)) | None => Vec::new(),
        Some(presets) if !presets.truthy() => Vec::new(),
        Some(_) => return None,
    };
    Some(ProfileBody {
        setup: Setup::normalize(body.get("setup")),
        shown: body.get("shown") != Some(&Json::Bool(false)),
        presets,
        updated: None,
    })
}

/// The profile box's line about the profile's setup (`profile` none: not read) for a viewer who is a supporter or not.
pub fn profile_line(profile: Option<&ProfileLoad>, supporter: bool) -> String {
    let state = match profile {
        Some(ProfileLoad::Setup(body)) => format!(
            "Your profile has a setup ({} groups){}.",
            body.setup.shown_group_count(),
            if body.shown {
                ""
            } else {
                ", hidden from others by your role"
            }
        ),
        Some(ProfileLoad::Empty) => "Your profile has no setup yet.".to_owned(),
        _ => "Your profile could not be read.".to_owned(),
    };
    if supporter {
        format!("{state} It shows on your replays for everyone who watches with \"Player's\".")
    } else {
        format!("{state} Saving one requires a BeatLeader Patreon role (Tipper or higher).")
    }
}

pub fn remove_reply(answer: RemoveAnswer) -> ProfileReply {
    match answer {
        RemoveAnswer::Status(200..=299) => reply(
            ProfileChange::Cleared,
            "Your profile's setup is removed.",
            false,
        ),
        RemoveAnswer::Status(401) => reply(
            ProfileChange::Unchanged,
            "Log in on BeatLeader first.",
            true,
        ),
        RemoveAnswer::Status(status) => reply(
            ProfileChange::Unchanged,
            format!("Removing failed ({status})."),
            true,
        ),
        RemoveAnswer::Failed(why) => reply(
            ProfileChange::Unchanged,
            format!("Removing failed: {why}"),
            true,
        ),
    }
}

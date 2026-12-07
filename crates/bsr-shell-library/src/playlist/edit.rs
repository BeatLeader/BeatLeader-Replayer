//! The viewer's edits of a playlist they own or edit: its badges, the info form, the edits sent and their answers.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_trim};

pub const ROLE_BADGE: &str = "You can edit";
pub const EDIT_INFO: &str = "Edit title and description";
pub const RELOAD_FAILED: &str = "Couldn't reload the playlist.";
pub const TITLE_MAX_LENGTH: usize = 200;
pub const DESCRIPTION_MAX_LENGTH: usize = 2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    Owner,
    Editor,
    #[default]
    Viewer,
}

impl Role {
    pub fn from_name(name: &str) -> Role {
        match name {
            "owner" => Role::Owner,
            "editor" => Role::Editor,
            _ => Role::Viewer,
        }
    }

    pub fn can_edit(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibilityIcon {
    FolderOpen,
    Globe,
    Lock,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisibilityBadge {
    pub icon: VisibilityIcon,
    pub label: &'static str,
    pub public: bool,
    /// The owner toggles it.
    pub enabled: bool,
    pub title: &'static str,
}

pub fn visibility_badge(local: bool, is_public: bool, role: Role) -> VisibilityBadge {
    let owner = role == Role::Owner;
    let (icon, label) = if local {
        (VisibilityIcon::FolderOpen, "Local file")
    } else if is_public {
        (VisibilityIcon::Globe, "Public")
    } else {
        (VisibilityIcon::Lock, "Private")
    };
    VisibilityBadge {
        icon,
        label,
        public: is_public,
        enabled: owner,
        title: match (owner, is_public) {
            (false, _) => "",
            (true, true) => "Make private",
            (true, false) => "Make public",
        },
    }
}

/// The info form's submit: the trimmed title and description, None when the title is empty or nothing changed.
pub fn info_change(
    title_input: &str,
    description_input: &str,
    title: &str,
    description: &str,
) -> Option<(String, String)> {
    let new_title = js_trim(title_input);
    let new_description = js_trim(description_input);
    if new_title.is_empty() || (new_title == title && new_description == description) {
        return None;
    }
    Some((new_title.to_owned(), new_description.to_owned()))
}

pub(crate) fn plural(count: u64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// A 400 / 409 answer's own text (not JSON) names the reason; else the fallback.
pub fn error_text(status: Option<u16>, body: &str, fallback: &str) -> String {
    match status {
        Some(400 | 409) if !body.is_empty() && !body.starts_with('{') => body.to_owned(),
        _ => fallback.to_owned(),
    }
}

pub fn save_error(status: Option<u16>, body: &str) -> String {
    if status == Some(401) {
        return "You can't edit this playlist anymore.".into();
    }
    error_text(
        status,
        body,
        "Couldn't save the change, the playlist was reloaded.",
    )
}

/// An edit's answer is the next revision: nobody else changed the playlist meanwhile.
pub fn is_next_revision(sent: Option<f64>, answer: &Json) -> bool {
    let answered = answer.get("revision").and_then(Json::as_f64);
    sent.is_some_and(|revision| answered == Some(revision + 1.0))
}

pub fn is_guid(id: &str) -> bool {
    let hex32 = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let digits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    hex32 || !digits
}

pub const MAX_COVER_BYTES: f64 = 5.0 * 1024.0 * 1024.0;

/// An edit of a playlist the viewer owns or edits, sent to `/v2/playlist/<id>` + its path.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Info {
        title: String,
        description: String,
    },
    Visibility {
        public: bool,
    },
    /// The image file is the body.
    Cover,
    /// `after`: the item it follows, None for the first place.
    MoveItem {
        item: f64,
        after: Option<f64>,
    },
    RemoveItem {
        item: f64,
    },
    ItemNote {
        item: f64,
        description: String,
    },
}

impl Edit {
    pub fn method(&self) -> &'static str {
        match self {
            Edit::Info { .. } | Edit::Visibility { .. } | Edit::ItemNote { .. } => "PATCH",
            Edit::Cover => "PUT",
            Edit::MoveItem { .. } => "POST",
            Edit::RemoveItem { .. } => "DELETE",
        }
    }

    pub fn path(&self) -> String {
        match self {
            Edit::Info { .. } | Edit::Visibility { .. } => String::new(),
            Edit::Cover => "/cover".into(),
            Edit::MoveItem { item, after } => format!(
                "/items/{}/move?afterItemId={}",
                js_number(*item),
                js_number(after.unwrap_or(0.0))
            ),
            Edit::RemoveItem { item } | Edit::ItemNote { item, .. } => {
                format!("/items/{}", js_number(*item))
            }
        }
    }

    /// The JSON body, None for none (or the cover's file).
    pub fn body(&self) -> Option<Json> {
        let object = |entries: Vec<(&str, Json)>| {
            Json::Obj(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect(),
            )
        };
        match self {
            Edit::Info { title, description } => Some(object(vec![
                ("title", Json::str(title)),
                ("description", Json::str(description)),
            ])),
            Edit::Visibility { public } => Some(object(vec![("isPublic", Json::Bool(*public))])),
            Edit::ItemNote { description, .. } => {
                Some(object(vec![("description", Json::str(description))]))
            }
            Edit::Cover | Edit::MoveItem { .. } | Edit::RemoveItem { .. } => None,
        }
    }
}

/// A row dragged from `from` to before (or `after`) the row at `target`: the new order of the positions and the
/// position the moved row follows; None when the order stays.
pub fn moved(
    count: usize,
    from: usize,
    target: usize,
    after: bool,
) -> Option<(Vec<usize>, Option<usize>)> {
    if from == target || from >= count || target >= count {
        return None;
    }
    let mut order: Vec<usize> = (0..count).filter(|&i| i != from).collect();
    let at = order.iter().position(|&i| i == target)? + usize::from(after);
    order.insert(at, from);
    if order.iter().enumerate().all(|(i, &position)| i == position) {
        return None;
    }
    let follows = at.checked_sub(1).map(|i| order[i]);
    Some((order, follows))
}

/// An item's note saved: None when it stays as it is.
pub fn note_change(note: &str, description: &str) -> Option<String> {
    let note = js_trim(note);
    (note != description).then(|| note.to_owned())
}

pub fn copy_message(skipped: u64) -> String {
    let left_out = if skipped > 0 {
        format!(
            " {} you can't watch were left out.",
            plural(skipped, "replay")
        )
    } else {
        String::new()
    };
    format!("Copied to your playlists.{left_out}")
}

pub fn copy_error(status: Option<u16>, body: &str) -> String {
    if status == Some(401) {
        return "Log in on BeatLeader to copy playlists.".into();
    }
    error_text(status, body, "Couldn't copy the playlist.")
}

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_trim;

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

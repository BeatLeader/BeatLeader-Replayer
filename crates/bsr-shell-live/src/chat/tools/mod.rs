//! The moderators' and the streamer's tools (PROTOCOL 2.5, 2.6, 2.7, 2.9).

mod about;
mod commands;
mod emotes;
mod requests;

use bsr_shell_core::json::Json;

pub use about::{about_fields, about_form, about_links, MAX_ABOUT_LINKS};
pub use commands::{
    command_fields, command_form_of, command_rows, new_command, CommandForm, CommandRow,
};
pub use emotes::{
    delete_emote_fields, emote_code_ok, emote_upload_url, rename_fields, rename_prompt,
    upload_error_text, upload_problem, uploaded_text, EmoteAdmin, EmoteCell, CODE_RULE,
    EMOTE_TYPES, MAX_EMOTE_BYTES,
};
pub use requests::{request_number, request_rows, RequestRow, MAX_DURATIONS};

use super::panel::NOTE_MS;
use super::ChatModel;
use crate::js::present;

/// The roles a command or a request may need: value and label.
pub const ROLES: [(&str, &str); 4] = [
    ("viewer", "Everyone"),
    ("vip", "VIPs and up"),
    ("moderator", "Moderators and up"),
    ("broadcaster", "The streamer"),
];

/// The drawer's tools for a moderator: the note they said last, the request settings, the commands, the emotes.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolsView {
    pub note: Option<String>,
    pub requests: Option<Vec<RequestRow>>,
    pub commands: Option<Vec<CommandRow>>,
    pub emotes: Option<EmoteAdmin>,
}

/// None for a viewer who does not moderate; `note`: the last one (text, ms when said); `busy`: an emote uploading.
pub fn tools_view(
    model: &ChatModel,
    note: Option<(&str, f64)>,
    now: f64,
    name: &str,
    busy: bool,
) -> Option<ToolsView> {
    let you = model.you.as_ref().filter(|you| you.can_moderate())?;
    let info = model.info.as_ref();
    let empty = Json::Obj(Vec::new());
    Some(ToolsView {
        note: note
            .filter(|(_, at)| now - at < NOTE_MS)
            .map(|(text, _)| text.to_owned()),
        requests: info
            .filter(|_| model.has("requests"))
            .map(|info| request_rows(present(Some(info), "requests").unwrap_or(&empty))),
        commands: info
            .filter(|_| model.has("commands"))
            .map(|info| command_rows(info.get("commands").and_then(Json::as_array).unwrap_or(&[]))),
        emotes: info
            .filter(|_| model.has("emotes"))
            .map(|info| emotes::emote_admin(info, you.admin, name, busy)),
    })
}

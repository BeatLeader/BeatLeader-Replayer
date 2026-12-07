//! The emotes' tools (PROTOCOL 2.7): the upload's address, checks and answers, renames and deletes.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::sources::encode_component;
use bsr_shell_core::web_url::WebUrl;

use crate::chat::Emote;
use crate::js::{dom_text, present};

const MAX_EMOTE_CODE: usize = 25;
pub const MAX_EMOTE_BYTES: usize = 256 * 1024;
pub const EMOTE_TYPES: [&str; 3] = ["image/png", "image/gif", "image/webp"];
pub const CODE_RULE: &str = "Codes are 2 to 25 of A-Z, a-z, 0-9 and _.";

/// POST /stream/emotes/{playerId | "global"}?code= on the socket's host; the mock's ?as= login carried over. None: not
/// a URL.
pub fn emote_upload_url(socket_url: &str, owner: &str, code: &str) -> Option<String> {
    let socket = WebUrl::parse(socket_url)?;
    let login_as = form_urlencoded::parse(socket.query().as_bytes())
        .find(|(key, _)| key == "as")
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty());
    let href = socket.href();
    let http = href
        .strip_prefix("ws")
        .map_or_else(|| href.clone(), |rest| format!("http{rest}"));
    let mut out =
        WebUrl::parse(&http)?.join(&format!("/stream/emotes/{}", encode_component(owner)))?;
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("code", code);
    if let Some(id) = login_as {
        query.append_pair("as", &id);
    }
    out.set_query(&query.finish());
    Some(out.href())
}

/// 4xx {code, error}; 503 {code: "unavailable"} when the image store is unreachable. `status` 0: the request failed.
pub fn upload_error_text(status: u16, body: &Json) -> String {
    let code = body.get("code").and_then(Json::as_str);
    let error = body
        .get("error")
        .filter(|error| error.truthy())
        .map(Json::to_js_string);
    if code == Some("unavailable") || status == 503 {
        return "The emote store can't be reached: try again in a minute.".into();
    }
    if code == Some("login_required") || status == 401 {
        return "Log in on BeatLeader to upload.".into();
    }
    if code == Some("not_allowed") || status == 403 {
        return "You can't upload emotes here.".into();
    }
    if code == Some("too_large") || status == 413 {
        return "Emotes are up to 256 KB.".into();
    }
    if code == Some("limit_reached") {
        return "This channel has 100 emotes: delete one first.".into();
    }
    if let Some(error) = error {
        return if error.ends_with(['.', '!', '?']) {
            error
        } else {
            format!("{error}.")
        };
    }
    if status != 0 {
        format!("The upload failed ({status}).")
    } else {
        "The upload failed: no answer.".into()
    }
}

/// 2 to 25 of A-Z, a-z, 0-9 and _.
pub fn emote_code_ok(code: &str) -> bool {
    (2..=MAX_EMOTE_CODE).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmoteCell {
    pub emote: Emote,
    pub global: bool,
    /// Its code, " · global" for BeatLeader's.
    pub label: String,
}

/// The emotes' tools: the channel's emotes, and BeatLeader's global ones for an admin.
#[derive(Clone, Debug, PartialEq)]
pub struct EmoteAdmin {
    pub cells: Vec<EmoteCell>,
    pub admin: bool,
    /// The upload's target choice for an admin: the channel's label.
    pub channel_label: String,
    pub upload_label: &'static str,
    pub busy: bool,
}

/// `info`: the channel's (normalized); `busy`: an upload on its way.
pub(super) fn emote_admin(info: &Json, admin: bool, name: &str, busy: bool) -> EmoteAdmin {
    let cell = |emote: &Json, global: bool| EmoteCell {
        emote: Emote::of(emote),
        global,
        label: format!(
            "{}{}",
            js_text(emote.get("code")),
            if global { " · global" } else { "" }
        ),
    };
    let list = |key: &str| info.get(key).and_then(Json::as_array).unwrap_or(&[]);
    let mut cells: Vec<EmoteCell> = list("emotes")
        .iter()
        .map(|emote| cell(emote, false))
        .collect();
    if admin {
        cells.extend(list("globalEmotes").iter().map(|emote| cell(emote, true)));
    }
    EmoteAdmin {
        cells,
        admin,
        channel_label: format!("{name}'s emotes"),
        upload_label: if busy { "Uploading…" } else { "Upload" },
        busy,
    }
}

fn emote_fields(
    emote: &Json,
    global: bool,
    more: Vec<(&str, Option<Json>)>,
) -> Vec<(String, Json)> {
    let mut fields = vec![("code".to_owned(), emote.get("code").cloned())];
    fields.extend(more.into_iter().map(|(key, value)| (key.to_owned(), value)));
    if global {
        fields.push(("global".into(), Some(Json::Bool(true))));
    }
    fields
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect()
}

pub fn delete_emote_fields(emote: &Json, global: bool) -> Vec<(String, Json)> {
    emote_fields(emote, global, Vec::new())
}

/// The rename prompt's question and the code it starts with.
pub fn rename_prompt(emote: &Json) -> (String, String) {
    (
        format!(
            "A new code for {} (2 to 25 of A-Z, a-z, 0-9, _)",
            js_text(emote.get("code"))
        ),
        dom_text(emote.get("code")),
    )
}

/// What a rename typed in does: nothing (none, the same code), say the rule, or renameEmote's fields.
pub fn rename_fields(
    emote: &Json,
    global: bool,
    code: Option<&str>,
) -> Option<Result<Vec<(String, Json)>, &'static str>> {
    let code = code.filter(|code| !code.is_empty())?;
    if emote.get("code").and_then(Json::as_str) == Some(code) {
        return None;
    }
    if !emote_code_ok(code) {
        return Some(Err(CODE_RULE));
    }
    Some(Ok(emote_fields(
        emote,
        global,
        vec![("newCode", Some(Json::str(code)))],
    )))
}

/// Why an upload can't go (`file`: its type and bytes); None: it can.
pub fn upload_problem(code: &str, file: Option<(&str, f64)>) -> Option<&'static str> {
    if !emote_code_ok(code) {
        return Some(CODE_RULE);
    }
    let Some((kind, size)) = file else {
        return Some("Pick an image first.");
    };
    if !EMOTE_TYPES.contains(&kind) {
        return Some("Use a PNG, GIF or WebP image.");
    }
    if size > MAX_EMOTE_BYTES as f64 {
        return Some("Emotes are up to 256 KB.");
    }
    None
}

/// The upload's answer said.
pub fn uploaded_text(body: &Json, code: &str) -> String {
    let named = present(Some(body), "emote")
        .and_then(|emote| present(Some(emote), "code"))
        .map_or_else(|| code.to_owned(), Json::to_js_string);
    format!("{named} uploaded.")
}

//! The moderators' and the streamer's tools (PROTOCOL 2.5, 2.7, 2.9): the emote upload's address and its refusals, a
//! command's fields from its editor, the about box's links.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_string_to_number, js_trim};
use bsr_shell_core::sources::encode_component;
use bsr_shell_core::web_url::WebUrl;

use super::message::Role;
use super::{ChatModel, Emote};

const MAX_EMOTE_CODE: usize = 25;
const MAX_COMMAND_NAME: usize = 24;
const MAX_ALIASES: usize = 5;
const MAX_RESPONSE: usize = 400;
const MAX_COOLDOWN: f64 = 3600.0;
pub const MAX_EMOTE_BYTES: usize = 256 * 1024;
pub const EMOTE_TYPES: [&str; 3] = ["image/png", "image/gif", "image/webp"];

/// PROTOCOL 2.7: POST /stream/emotes/{playerId | "global"}?code= on the socket's host; the mock's ?as= login carried
/// over. None: not a URL.
pub fn emote_upload_url(socket_url: &str, owner: &str, code: &str) -> Option<String> {
    let socket = WebUrl::parse(socket_url)?;
    let login_as = form_urlencoded::parse(socket.query().as_bytes())
        .find(|(k, _)| k == "as")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty());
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

/// PROTOCOL 2.7: 4xx {code, error}; 503 {code: "unavailable"} when the image store is unreachable. `status` 0: the
/// request failed.
pub fn upload_error_text(status: u16, body: &Json) -> String {
    let code = body.get("code").and_then(Json::as_str);
    let error = body
        .get("error")
        .filter(|e| e.truthy())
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
    if let Some(e) = error {
        return if e.ends_with(['.', '!', '?']) {
            e
        } else {
            format!("{e}.")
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
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn command_name_ok(name: &str) -> bool {
    name.strip_prefix('!').is_some_and(|word| {
        (1..=MAX_COMMAND_NAME).contains(&word.len())
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    })
}

/// The command editor's fields as typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandForm {
    pub name: String,
    pub kind: String,
    pub response: String,
    pub description: String,
    pub usage: String,
    pub min_role: String,
    pub cooldown: String,
    pub aliases: String,
}

fn with_bang(word: &str) -> String {
    if word.starts_with('!') {
        word.to_owned()
    } else {
        format!("!{word}")
    }
}

fn or_null(text: &str) -> Json {
    let t = js_trim(text);
    if t.is_empty() {
        Json::Null
    } else {
        Json::str(t)
    }
}

/// A setCommand's fields (PROTOCOL 2.5), or what is wrong.
pub fn command_fields(form: &CommandForm) -> Result<Vec<(String, Json)>, &'static str> {
    let name = with_bang(&js_trim(&form.name).to_lowercase());
    if !command_name_ok(&name) {
        return Err("A name is ! and 1 to 24 of a-z, 0-9 and _.");
    }
    let aliases: Vec<String> = form
        .aliases
        .split(|c: char| c == ',' || bsr_shell_core::number::is_js_whitespace(c))
        .filter(|a| !a.is_empty())
        .map(|a| with_bang(a).to_lowercase())
        .collect();
    if !aliases.iter().all(|a| command_name_ok(a)) {
        return Err("Aliases are like names: !dc, !disc.");
    }
    if aliases.len() > MAX_ALIASES {
        return Err("Up to 5 aliases.");
    }
    let text = form.kind != "streamer";
    let response = js_trim(&form.response);
    if text && (response.is_empty() || response.chars().count() > MAX_RESPONSE) {
        return Err("A text command needs a reply of up to 400 characters.");
    }
    let cooldown = bsr_shell_core::number::js_string_to_number(&form.cooldown);
    let cooldown = if cooldown.is_nan() {
        0.0
    } else {
        cooldown.floor()
    };
    if !(0.0..=MAX_COOLDOWN).contains(&cooldown) {
        return Err("The cooldown is 0 to 3600 s.");
    }
    let min_role = if form.min_role.is_empty() {
        Role::Viewer.as_str()
    } else {
        form.min_role.as_str()
    };
    let mut fields = vec![
        ("name".to_owned(), Json::Str(name)),
        (
            "kind".into(),
            Json::str(if text { "text" } else { "streamer" }),
        ),
        ("description".into(), or_null(&form.description)),
        ("usage".into(), or_null(&form.usage)),
        ("minRole".into(), Json::str(min_role)),
        ("cooldown".into(), Json::Num(cooldown)),
        (
            "aliases".into(),
            Json::Arr(aliases.into_iter().map(Json::Str).collect()),
        ),
    ];
    if text {
        fields.push(("response".into(), Json::str(response)));
    }
    Ok(fields)
}

/// The about box's links as saved: blank rows dropped, the rest trimmed; None when one lacks a title or an http(s)
/// address.
pub fn about_links(rows: &[(String, String)]) -> Option<Vec<(String, String)>> {
    let links: Vec<(String, String)> = rows
        .iter()
        .filter(|(t, u)| !js_trim(t).is_empty() || !js_trim(u).is_empty())
        .map(|(t, u)| (js_trim(t).to_owned(), js_trim(u).to_owned()))
        .collect();
    let address_ok = |u: &str| {
        let lower = u.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("https://")
            .or_else(|| lower.strip_prefix("http://"));
        rest.is_some_and(|r| {
            !r.is_empty() && !r.chars().any(bsr_shell_core::number::is_js_whitespace)
        })
    };
    links
        .iter()
        .all(|(t, u)| !t.is_empty() && address_ok(u))
        .then_some(links)
}

/// The roles a command or a request may need: value and label.
pub const ROLES: [(&str, &str); 4] = [
    ("viewer", "Everyone"),
    ("vip", "VIPs and up"),
    ("moderator", "Moderators and up"),
    ("broadcaster", "The streamer"),
];
/// The request settings' longest song: s (0 any) and label.
pub const MAX_DURATIONS: [(f64, &str); 6] = [
    (0.0, "Any"),
    (180.0, "3:00"),
    (240.0, "4:00"),
    (300.0, "5:00"),
    (420.0, "7:00"),
    (600.0, "10:00"),
];
pub const MAX_ABOUT_LINKS: usize = 10;
pub const CODE_RULE: &str = "Codes are 2 to 25 of A-Z, a-z, 0-9 and _.";

/// A row of the request queue's settings (PROTOCOL 2.6), in the drawer's order.
#[derive(Clone, Debug, PartialEq)]
pub enum RequestRow {
    Toggle {
        label: &'static str,
        key: &'static str,
        on: bool,
    },
    Number {
        label: &'static str,
        key: &'static str,
        min: f64,
        max: f64,
        unit: &'static str,
        value: String,
    },
    /// The longest song: its options (value, label), one more for a length set elsewhere, and the one set.
    Length {
        options: Vec<(String, String)>,
        value: String,
    },
    StandardOnly {
        on: bool,
    },
    /// Who may request: one of the first three roles.
    MinRole {
        value: String,
    },
}

/// The settings `s` (info.requests) as rows: only the switch while requests are off.
pub fn request_rows(s: &Json) -> Vec<RequestRow> {
    let on = |k: &str| crate::js::truthy(s.get(k));
    let mut rows = vec![RequestRow::Toggle {
        label: "Requests on (!bsr)",
        key: "enabled",
        on: on("enabled"),
    }];
    if !on("enabled") {
        return rows;
    }
    let number = |label, key: &'static str, min, max, unit| RequestRow::Number {
        label,
        key,
        min,
        max,
        unit,
        value: crate::js::present(Some(s), key).map_or_else(|| "0".into(), Json::to_js_string),
    };
    rows.extend([
        RequestRow::Toggle {
            label: "Queue open",
            key: "open",
            on: on("open"),
        },
        RequestRow::Toggle {
            label: "The bot answers in chat",
            key: "announce",
            on: on("announce"),
        },
        number("Queue size", "maxQueue", 1.0, 100.0, ""),
        number("Per viewer", "maxPerUser", 1.0, 20.0, ""),
        number("Per VIP", "maxPerVip", 1.0, 20.0, ""),
        number("Cooldown", "cooldown", 0.0, 3600.0, "s"),
    ]);
    let mut options: Vec<(String, String)> = MAX_DURATIONS
        .iter()
        .map(|(v, label)| (js_number(*v), (*label).to_owned()))
        .collect();
    let longest = s.get("maxDuration");
    let listed = longest
        .and_then(Json::as_f64)
        .filter(|d| MAX_DURATIONS.iter().any(|(v, _)| v == d));
    let mut value = listed.map_or_else(|| "0".into(), js_number);
    if let Some(d) = longest.filter(|d| d.truthy() && listed.is_none()) {
        value = d.to_js_string();
        options.push((value.clone(), super::texts::length_text(d)));
    }
    rows.push(RequestRow::Length { options, value });
    rows.push(number(
        "No repeats for",
        "noRepeatMinutes",
        0.0,
        1440.0,
        "min",
    ));
    let modes = s.get("modes").and_then(Json::as_array).unwrap_or(&[]);
    rows.push(RequestRow::StandardOnly {
        on: matches!(modes, [Json::Str(m)] if m == "Standard"),
    });
    rows.push(RequestRow::MinRole {
        value: crate::js::present(Some(s), "minRole")
            .map_or_else(|| "viewer".into(), Json::to_js_string),
    });
    rows
}

/// A number typed into a setting: the value to set, None when outside its range (the input shows the setting again).
pub fn request_number(input: &str, min: f64, max: f64) -> Option<f64> {
    let v = js_string_to_number(input).floor();
    (v >= min && v <= max).then_some(v)
}

/// A channel command the drawer lists (the built-in ones are not).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandRow {
    pub name: String,
    /// "text" or "streamer", and the aliases.
    pub what: String,
    pub command: Json,
}

pub fn command_rows(commands: &[Json]) -> Vec<CommandRow> {
    commands
        .iter()
        .filter(|c| c.get("kind").and_then(Json::as_str) != Some("builtin"))
        .map(|c| {
            let kind = if c.get("kind").and_then(Json::as_str) == Some("streamer") {
                "streamer"
            } else {
                "text"
            };
            let aliases = crate::js::present(Some(c), "aliases")
                .and_then(Json::as_array)
                .filter(|a| !a.is_empty())
                .map_or_else(String::new, |a| {
                    let words: Vec<String> = a
                        .iter()
                        .map(|w| match w {
                            Json::Null => String::new(),
                            w => w.to_js_string(),
                        })
                        .collect();
                    format!(" · {}", words.join(" "))
                });
            CommandRow {
                name: crate::js::dom_text(c.get("name")),
                what: format!("{kind}{aliases}"),
                command: c.clone(),
            }
        })
        .collect()
}

/// A new command's editor starts as a text command for everyone with a 10 s cooldown.
pub fn new_command() -> Json {
    Json::Obj(vec![
        ("kind".into(), Json::str("text")),
        ("minRole".into(), Json::str("viewer")),
        ("cooldown".into(), Json::Num(10.0)),
    ])
}

/// The editor's fields for command `c`, and whether its name is fixed (an existing command).
pub fn command_form_of(c: &Json) -> (CommandForm, bool) {
    let text =
        |k: &str| crate::js::present(Some(c), k).map_or_else(String::new, Json::to_js_string);
    let aliases = crate::js::present(Some(c), "aliases")
        .and_then(Json::as_array)
        .map_or_else(String::new, |a| {
            a.iter()
                .map(|w| match w {
                    Json::Null => String::new(),
                    w => w.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        });
    let form = CommandForm {
        name: text("name"),
        kind: if c.get("kind").and_then(Json::as_str) == Some("streamer") {
            "streamer".into()
        } else {
            "text".into()
        },
        response: text("response"),
        description: text("description"),
        usage: text("usage"),
        min_role: crate::js::present(Some(c), "minRole")
            .map_or_else(|| "viewer".into(), Json::to_js_string),
        cooldown: crate::js::present(Some(c), "cooldown")
            .map_or_else(|| "0".into(), Json::to_js_string),
        aliases,
    };
    (form, crate::js::truthy(c.get("name")))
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
pub fn emote_admin(info: &Json, admin: bool, name: &str, busy: bool) -> EmoteAdmin {
    let cell = |e: &Json, global: bool| EmoteCell {
        emote: Emote::of(e),
        global,
        label: format!(
            "{}{}",
            crate::js::tpl(e.get("code")),
            if global { " · global" } else { "" }
        ),
    };
    let list = |k: &str| info.get(k).and_then(Json::as_array).unwrap_or(&[]);
    let mut cells: Vec<EmoteCell> = list("emotes").iter().map(|e| cell(e, false)).collect();
    if admin {
        cells.extend(list("globalEmotes").iter().map(|e| cell(e, true)));
    }
    EmoteAdmin {
        cells,
        admin,
        channel_label: format!("{name}'s emotes"),
        upload_label: if busy { "Uploading…" } else { "Upload" },
        busy,
    }
}

fn emote_fields(e: &Json, global: bool, more: Vec<(&str, Option<Json>)>) -> Vec<(String, Json)> {
    let mut fields = vec![("code".to_owned(), e.get("code").cloned())];
    fields.extend(more.into_iter().map(|(k, v)| (k.to_owned(), v)));
    if global {
        fields.push(("global".into(), Some(Json::Bool(true))));
    }
    fields
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect()
}

pub fn delete_emote_fields(e: &Json, global: bool) -> Vec<(String, Json)> {
    emote_fields(e, global, Vec::new())
}

/// The rename prompt's question and the code it starts with.
pub fn rename_prompt(e: &Json) -> (String, String) {
    (
        format!(
            "A new code for {} (2 to 25 of A-Z, a-z, 0-9, _)",
            crate::js::tpl(e.get("code"))
        ),
        crate::js::dom_text(e.get("code")),
    )
}

/// What a rename typed in does: nothing (none, the same code), say the rule, or renameEmote's fields.
pub fn rename_fields(
    e: &Json,
    global: bool,
    code: Option<&str>,
) -> Option<Result<Vec<(String, Json)>, &'static str>> {
    let code = code.filter(|c| !c.is_empty())?;
    if e.get("code").and_then(Json::as_str) == Some(code) {
        return None;
    }
    if !emote_code_ok(code) {
        return Some(Err(CODE_RULE));
    }
    Some(Ok(emote_fields(
        e,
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
    let named = crate::js::present(Some(body), "emote")
        .and_then(|e| crate::js::present(Some(e), "code"))
        .map_or_else(|| code.to_owned(), Json::to_js_string);
    format!("{named} uploaded.")
}

/// The about box's editor as it opens: the text and the links' (title, address).
pub fn about_form(about: Option<&Json>) -> (String, Vec<(String, String)>) {
    let text = |v: &Json, k: &str| {
        crate::js::present(Some(v), k).map_or_else(String::new, Json::to_js_string)
    };
    let about = about.filter(|a| a.truthy());
    (
        about.map_or_else(String::new, |a| text(a, "description")),
        crate::js::present(about, "links")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|l| (text(l, "title"), text(l, "url")))
            .collect(),
    )
}

/// setAbout's fields, or what is wrong with the links.
pub fn about_fields(
    description: &str,
    rows: &[(String, String)],
) -> Result<Vec<(String, Json)>, &'static str> {
    let links = about_links(rows).ok_or("Each link needs a title and an http(s) address.")?;
    let links = links.into_iter().map(|(title, url)| {
        Json::Obj(vec![
            ("title".into(), Json::Str(title)),
            ("url".into(), Json::Str(url)),
        ])
    });
    Ok(vec![
        ("description".into(), Json::str(description)),
        ("links".into(), Json::Arr(links.collect())),
    ])
}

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
    let you = model.you.as_ref().filter(|y| y.can_moderate())?;
    let info = model.info.as_ref();
    let empty = Json::Obj(Vec::new());
    Some(ToolsView {
        note: note
            .filter(|(_, at)| now - at < super::panel::NOTE_MS)
            .map(|(t, _)| t.to_owned()),
        requests: info
            .filter(|_| model.has("requests"))
            .map(|i| request_rows(crate::js::present(Some(i), "requests").unwrap_or(&empty))),
        commands: info
            .filter(|_| model.has("commands"))
            .map(|i| command_rows(i.get("commands").and_then(Json::as_array).unwrap_or(&[]))),
        emotes: info
            .filter(|_| model.has("emotes"))
            .map(|i| emote_admin(i, you.admin, name, busy)),
    })
}

#[cfg(test)]
mod tests {
    use super::about_links;

    fn rows(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(t, u)| ((*t).to_owned(), (*u).to_owned()))
            .collect()
    }

    #[test]
    fn about_links_as_saved() {
        assert_eq!(
            about_links(&rows(&[
                (" Discord ", " https://discord.gg/x "),
                ("", " "),
                ("Site", "HTTP://a.b")
            ])),
            Some(rows(&[
                ("Discord", "https://discord.gg/x"),
                ("Site", "HTTP://a.b")
            ]))
        );
        assert_eq!(about_links(&rows(&[("", "https://a.b")])), None);
        assert_eq!(about_links(&rows(&[("A", "ftp://a.b")])), None);
        assert_eq!(about_links(&rows(&[("A", "https://")])), None);
        assert_eq!(about_links(&rows(&[("A", "https://a b")])), None);
        assert_eq!(about_links(&[]), Some(Vec::new()));
    }
}

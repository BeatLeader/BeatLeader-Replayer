//! The moderators' and the streamer's tools (PROTOCOL 2.5, 2.7, 2.9): the emote upload's address and its refusals, a
//! command's fields from its editor, the about box's links.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_trim;
use bsr_shell_core::sources::encode_component;

use super::message::Role;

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
    let socket = url::Url::parse(socket_url).ok()?;
    let login_as = socket
        .query_pairs()
        .find(|(k, _)| k == "as")
        .map(|(_, v)| v.into_owned());
    let http = socket
        .as_str()
        .strip_prefix("ws")
        .map_or_else(|| socket.to_string(), |rest| format!("http{rest}"));
    let mut out = url::Url::parse(&http)
        .ok()?
        .join(&format!("/stream/emotes/{}", encode_component(owner)))
        .ok()?;
    out.query_pairs_mut().append_pair("code", code);
    if let Some(id) = login_as {
        out.query_pairs_mut().append_pair("as", &id);
    }
    Some(out.to_string())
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

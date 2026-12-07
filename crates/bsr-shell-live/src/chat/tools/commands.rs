//! The channel's commands (PROTOCOL 2.5): the drawer's list and the editor's fields.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_string_to_number, js_trim};

use crate::chat::message::Role;
use crate::js::{dom_text, present, truthy};

const MAX_COMMAND_NAME: usize = 24;
const MAX_ALIASES: usize = 5;
const MAX_RESPONSE: usize = 400;
const MAX_COOLDOWN: f64 = 3600.0;

fn command_name_ok(name: &str) -> bool {
    name.strip_prefix('!').is_some_and(|word| {
        (1..=MAX_COMMAND_NAME).contains(&word.len())
            && word
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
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

fn text_or_null(text: &str) -> Json {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        Json::Null
    } else {
        Json::str(trimmed)
    }
}

/// A setCommand's fields, or what is wrong.
pub fn command_fields(form: &CommandForm) -> Result<Vec<(String, Json)>, &'static str> {
    let name = with_bang(&js_trim(&form.name).to_lowercase());
    if !command_name_ok(&name) {
        return Err("A name is ! and 1 to 24 of a-z, 0-9 and _.");
    }
    let aliases: Vec<String> = form
        .aliases
        .split(|c: char| c == ',' || is_js_whitespace(c))
        .filter(|alias| !alias.is_empty())
        .map(|alias| with_bang(alias).to_lowercase())
        .collect();
    if !aliases.iter().all(|alias| command_name_ok(alias)) {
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
    let cooldown = js_string_to_number(&form.cooldown);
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
        ("description".into(), text_or_null(&form.description)),
        ("usage".into(), text_or_null(&form.usage)),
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

/// A channel command the drawer lists (the built-in ones are not).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandRow {
    pub name: String,
    /// "text" or "streamer", and the aliases.
    pub what: String,
    pub command: Json,
}

/// The aliases as Array.prototype.join writes them (a null one empty).
fn joined_aliases(aliases: &[Json], separator: &str) -> String {
    aliases
        .iter()
        .map(|alias| match alias {
            Json::Null => String::new(),
            alias => alias.to_js_string(),
        })
        .collect::<Vec<_>>()
        .join(separator)
}

pub fn command_rows(commands: &[Json]) -> Vec<CommandRow> {
    commands
        .iter()
        .filter(|command| command.get("kind").and_then(Json::as_str) != Some("builtin"))
        .map(|command| {
            let kind = if command.get("kind").and_then(Json::as_str) == Some("streamer") {
                "streamer"
            } else {
                "text"
            };
            let aliases = present(Some(command), "aliases")
                .and_then(Json::as_array)
                .filter(|aliases| !aliases.is_empty())
                .map_or_else(String::new, |aliases| {
                    format!(" · {}", joined_aliases(aliases, " "))
                });
            CommandRow {
                name: dom_text(command.get("name")),
                what: format!("{kind}{aliases}"),
                command: command.clone(),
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

/// The editor's fields for `command`, and whether its name is fixed (an existing command).
pub fn command_form_of(command: &Json) -> (CommandForm, bool) {
    let text = |key: &str| present(Some(command), key).map_or_else(String::new, Json::to_js_string);
    let aliases = present(Some(command), "aliases")
        .and_then(Json::as_array)
        .map_or_else(String::new, |aliases| joined_aliases(aliases, " "));
    let form = CommandForm {
        name: text("name"),
        kind: if command.get("kind").and_then(Json::as_str) == Some("streamer") {
            "streamer".into()
        } else {
            "text".into()
        },
        response: text("response"),
        description: text("description"),
        usage: text("usage"),
        min_role: present(Some(command), "minRole")
            .map_or_else(|| "viewer".into(), Json::to_js_string),
        cooldown: present(Some(command), "cooldown").map_or_else(|| "0".into(), Json::to_js_string),
        aliases,
    };
    (form, truthy(command.get("name")))
}

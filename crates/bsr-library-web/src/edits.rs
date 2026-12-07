use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::edit::{self, Edit, Role, VisibilityIcon};
use bsr_shell_library::playlist::picker;
use bsr_shell_library::playlist::vote::Vote;
use wasm_bindgen::prelude::*;

use crate::{dom_text, js_text, object, optional_text, parse, status};

#[wasm_bindgen]
pub fn header(playlist: &str, opened: &str, logged_in: bool, website: &str, now_ms: f64) -> String {
    let playlist = parse(playlist);
    let truthy = |key: &str| playlist.get(key).is_some_and(Json::truthy);
    let text = |key: &str| {
        playlist
            .get(key)
            .filter(|v| v.truthy())
            .map(Json::to_js_string)
            .unwrap_or_default()
    };
    let local = truthy("local");
    let role = Role::from_name(playlist.get("role").and_then(Json::as_str).unwrap_or(""));
    let badge = edit::visibility_badge(local, truthy("isPublic"), role);
    let href = (!local).then(|| {
        let id = if edit::is_guid(opened) {
            opened.to_owned()
        } else {
            playlist
                .get("id")
                .map(Json::to_js_string)
                .unwrap_or_default()
        };
        format!("{website}/playlist/{id}")
    });
    let owner = playlist.get("owner").filter(|owner| owner.truthy());
    let owner_field = |key: &str| owner.and_then(|owner| owner.get(key));
    let owner_href = owner.map(|_| {
        let who = owner_field("alias")
            .filter(|alias| alias.truthy())
            .or_else(|| owner_field("id"));
        format!("{website}/u/{}", js_text(who))
    });
    let icon = match badge.icon {
        VisibilityIcon::FolderOpen => "folder-open",
        VisibilityIcon::Globe => "globe",
        VisibilityIcon::Lock => "lock",
    };
    let voting = playlist
        .get("vote")
        .filter(|vote| vote.truthy())
        .is_some_and(|summary| Vote::from_json(summary).is_running(now_ms));
    let answer = object([
        (
            "cover",
            Json::Str(picker::playlist_cover_on(&playlist, website)),
        ),
        ("title", Json::Str(dom_text(playlist.get("title")))),
        ("href", optional_text(href.as_deref())),
        (
            "ownerShown",
            Json::Bool(owner.is_some() || truthy("author")),
        ),
        ("ownerHref", optional_text(owner_href.as_deref())),
        (
            "ownerAvatar",
            owner.map_or(Json::Null, |_| Json::Str(js_text(owner_field("avatar")))),
        ),
        (
            "ownerName",
            Json::Str(match owner {
                Some(_) => dom_text(owner_field("name")),
                None => text("author"),
            }),
        ),
        (
            "visibility",
            Json::Obj(object([
                ("icon", Json::str(icon)),
                ("label", Json::str(badge.label)),
                ("public", Json::Bool(badge.public)),
                ("enabled", Json::Bool(badge.enabled)),
                ("title", Json::str(badge.title)),
            ])),
        ),
        ("editor", Json::Bool(role == Role::Editor)),
        ("copy", Json::Bool(logged_in && !local)),
        ("description", Json::Str(text("description"))),
        ("owner", Json::Bool(role == Role::Owner)),
        ("canEdit", Json::Bool(role.can_edit())),
        (
            "canEditItems",
            Json::Bool(role.can_edit() && !truthy("source") && !voting),
        ),
    ]);
    Json::Obj(answer).stringify()
}

#[wasm_bindgen]
pub fn info_change(
    title_input: &str,
    description_input: &str,
    title: &str,
    description: &str,
) -> String {
    match edit::info_change(title_input, description_input, title, description) {
        Some((title, description)) => Json::Arr(vec![Json::Str(title), Json::Str(description)]),
        None => Json::Null,
    }
    .stringify()
}

#[wasm_bindgen]
pub fn note_change(note: &str, description: &str) -> Option<String> {
    edit::note_change(note, description)
}

fn number_of(edit: &Json, key: &str) -> f64 {
    edit.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN)
}

#[wasm_bindgen]
pub fn edit_request(edit: &str) -> String {
    let edit = parse(edit);
    let text = |key: &str| edit.get(key).map(Json::to_js_string).unwrap_or_default();
    let request = match edit.get("kind").and_then(Json::as_str).unwrap_or("") {
        "info" => Edit::Info {
            title: text("title"),
            description: text("description"),
        },
        "visibility" => Edit::Visibility {
            public: edit.get("public").is_some_and(Json::truthy),
        },
        "move" => Edit::MoveItem {
            item: number_of(&edit, "item"),
            after: edit.get("after").and_then(Json::as_f64),
        },
        "remove" => Edit::RemoveItem {
            item: number_of(&edit, "item"),
        },
        "note" => Edit::ItemNote {
            item: number_of(&edit, "item"),
            description: text("description"),
        },
        _ => Edit::Cover,
    };
    let mut out = object([
        ("method", Json::str(request.method())),
        ("path", Json::Str(request.path())),
    ]);
    if let Some(body) = request.body() {
        out.push(("body".into(), body));
    }
    Json::Obj(out).stringify()
}

#[wasm_bindgen]
pub fn moved(count: u32, from: u32, target: u32, after: bool) -> String {
    match edit::moved(count as usize, from as usize, target as usize, after) {
        Some((order, follows)) => Json::Obj(object([
            (
                "order",
                Json::Arr(order.into_iter().map(|i| Json::Num(i as f64)).collect()),
            ),
            ("after", follows.map_or(Json::Null, |i| Json::Num(i as f64))),
        ])),
        None => Json::Null,
    }
    .stringify()
}

#[wasm_bindgen]
pub fn is_next_revision(sent: Option<f64>, answer: &str) -> bool {
    edit::is_next_revision(sent, &parse(answer))
}

#[wasm_bindgen]
pub fn cover_too_big(bytes: f64) -> bool {
    bytes > edit::MAX_COVER_BYTES
}

#[wasm_bindgen]
pub fn error_text(status_code: Option<f64>, body: &str, fallback: &str) -> String {
    edit::error_text(status(status_code), body, fallback)
}

#[wasm_bindgen]
pub fn save_error(status_code: Option<f64>, body: &str) -> String {
    edit::save_error(status(status_code), body)
}

#[wasm_bindgen]
pub fn copy_message(skipped: f64) -> String {
    edit::copy_message(if skipped > 0.0 { skipped as u64 } else { 0 })
}

#[wasm_bindgen]
pub fn copy_error(status_code: Option<f64>, body: &str) -> String {
    edit::copy_error(status(status_code), body)
}

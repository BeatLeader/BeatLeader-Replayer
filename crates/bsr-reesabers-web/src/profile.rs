use bsr_shell_core::json::{Json, Object};
use bsr_shell_reesabers::{
    self as reesabers, ProfileBody, ProfileChange, ProfileLoad, ProfileReply, RemoveAnswer, Setup,
};
use wasm_bindgen::prelude::*;

use crate::{object, parse};

fn reply_object(reply: ProfileReply) -> Object {
    let change = match reply.change {
        ProfileChange::Saved => "saved",
        ProfileChange::Cleared => "cleared",
        ProfileChange::LoggedOut => "loggedOut",
        ProfileChange::Unchanged => "unchanged",
    };
    object([
        ("change", Json::str(change)),
        ("text", Json::str(&reply.text)),
        ("error", Json::Bool(reply.error)),
    ])
}

fn reply_json(reply: ProfileReply) -> String {
    Json::Obj(reply_object(reply)).stringify()
}

pub(crate) fn body_json(body: &ProfileBody) -> Json {
    Json::Obj(object([
        ("setup", body.setup.to_json()),
        ("shown", Json::Bool(body.shown)),
        ("updated", body.updated.clone().unwrap_or(Json::Null)),
        ("presets", Json::Arr(body.presets.clone())),
    ]))
}

#[wasm_bindgen]
pub fn save_reply(status: Option<u16>, text: &str) -> String {
    let (answer, body) = reesabers::save_answer(status, text);
    let mut out = reply_object(reesabers::save_reply(answer));
    if let Some(body) = body {
        out.push(("profile".to_owned(), body_json(&body)));
    }
    Json::Obj(out).stringify()
}

#[wasm_bindgen]
pub fn load_profile(status: Option<u16>, text: &str) -> String {
    let profile = match reesabers::load_answer(status, text) {
        ProfileLoad::LoggedOut => {
            return Json::Obj(object([("loggedOut", Json::Bool(true))])).stringify()
        }
        ProfileLoad::Setup(body) => body_json(&body),
        ProfileLoad::Empty => Json::Obj(object([("none", Json::Bool(true))])),
        ProfileLoad::Unread => Json::Null,
    };
    Json::Obj(object([("profile", profile)])).stringify()
}

fn profile_of(text: &str) -> Option<ProfileLoad> {
    let profile = parse(text);
    if !profile.truthy() {
        return None;
    }
    let none = profile.get("none").is_some_and(Json::truthy);
    let setup = profile.get("setup").filter(|setup| setup.truthy());
    Some(match setup {
        Some(setup) if !none => ProfileLoad::Setup(Box::new(ProfileBody {
            setup: Setup::normalize(Some(setup)),
            shown: profile.get("shown").is_some_and(Json::truthy),
            presets: Vec::new(),
            updated: None,
        })),
        _ => ProfileLoad::Empty,
    })
}

#[wasm_bindgen]
pub fn profile_line(profile: &str, supporter: bool) -> String {
    reesabers::profile_line(profile_of(profile).as_ref(), supporter)
}

#[wasm_bindgen]
pub fn remove_reply(status: Option<u16>, text: &str) -> String {
    reply_json(reesabers::remove_reply(match status {
        None => RemoveAnswer::Failed(text),
        Some(status) => RemoveAnswer::Status(status),
    }))
}

#[wasm_bindgen]
pub fn files_for(preset: &str, list_key: &JsValue) -> String {
    let preset = parse(preset);
    let list_key = list_key.as_string().unwrap_or_default();
    let files = reesabers::files_for(&preset, &list_key);
    Json::Arr(files.into_iter().cloned().collect()).stringify()
}

#[wasm_bindgen]
pub fn save_hint(message: Option<String>) -> String {
    reesabers::save_hint(message.as_deref().unwrap_or("")).to_owned()
}

//! The logged-in viewer's BeatLeader configs: listed, played as "server:<id>", edited (saved after a pause), saved
//! from a local one, renamed, made public, picked for their replays, deleted.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bsr_shell_core::json::Json;
use serde::Deserialize;
use serde_json::json;

use super::{text_of, CLASSIC};
use crate::account::{Body, HttpRequest, Method};
use crate::app::setting_keys as keys;
use crate::app::App;
use crate::net::{json, Reply};

pub(crate) const SERVER_PREFIX: &str = "server:";
const MAX_BYTES: usize = 64 * 1024;
const SAVE_DELAY: Duration = Duration::from_millis(1000);
const TOO_LARGE: &str = "Too large for BeatLeader: a config may take 64 KB.";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerConfig {
    #[serde(deserialize_with = "json::text")]
    pub id: String,
    #[serde(deserialize_with = "json::string")]
    pub name: String,
    #[serde(deserialize_with = "json::flag")]
    pub is_public: bool,
    #[serde(deserialize_with = "json::flag")]
    pub selected: bool,
    #[serde(deserialize_with = "json::number")]
    pub size: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ServerView {
    /// BeatLeader said who is logged in.
    pub user: bool,
    pub supporter: bool,
    /// None: not loaded; `error` says why when BeatLeader said.
    pub list: Option<Vec<ServerConfig>>,
    pub error: Option<String>,
    pub configs: HashMap<String, Json>,
}

impl ServerView {
    pub fn info(&self, id: &str) -> Option<&ServerConfig> {
        self.list.as_ref()?.iter().find(|c| c.id == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerAction {
    /// A local config ("local:<id>") as a new BeatLeader one.
    Save(String),
    /// Shown on the viewer's replays, or no longer.
    Pick(String),
    TogglePublic(String),
    CopyLink(String),
    Rename(String, String),
    Delete(String),
}

enum Call {
    List,
    Config(String),
    Save(Json),
    Update {
        id: String,
        patch: Json,
        quiet: bool,
    },
    Delete(ServerConfig),
    Pick(String, String),
}

#[derive(Default)]
pub(super) struct ServerState {
    list: Option<Vec<ServerConfig>>,
    error: Option<String>,
    configs: HashMap<String, Json>,
    calls: Vec<(u64, Call)>,
    /// Configs whose JSON was asked for once this login.
    asked: HashSet<String>,
    due: Vec<(String, Json, Instant)>,
    view: Option<Arc<ServerView>>,
}

fn compact_size(config: &Json) -> usize {
    config.stringify().len()
}

/// The page's `send` error: the answer's text, else its status.
fn refusal(reply: &Reply) -> String {
    match &reply.result {
        Ok(_) => String::new(),
        Err(failure) => {
            let text = String::from_utf8_lossy(&failure.body).trim().to_owned();
            match failure.status {
                _ if !text.is_empty() => text,
                Some(status) => status.to_string(),
                None => failure.message.clone(),
            }
        }
    }
}

fn shell_json(value: &serde_json::Value) -> Json {
    bsr_shell_core::json::parse(&value.to_string()).unwrap_or(Json::Null)
}

impl App {
    fn hsv_server_call(&mut self, method: Method, path: &str, body: Option<Json>, call: Call) {
        let url = format!(
            "{}{path}",
            bsr_shell_core::sources::api_url("replayx.beatleader.com")
        );
        let body = body.map(|b| Body::json(b.stringify()));
        let id = self.net.call(HttpRequest::new(method, url, body));
        self.hsv.server.calls.push((id, call));
    }

    fn hsv_server_changed(&mut self) {
        self.hsv.server.view = None;
        if let Some(overlay) = &mut self.overlay {
            overlay.server_configs = self.hsv.server.configs.clone();
            overlay.resolve(&self.settings, self.applier.game_view);
        }
    }

    /// A login, a logout: the list again, or nothing.
    pub(in crate::app) fn hsv_server_login(&mut self) {
        self.hsv.server = ServerState::default();
        if self.account_player().is_some() {
            self.hsv_server_call(Method::Get, "/user/hsvconfigs", None, Call::List);
        }
        self.hsv_server_changed();
    }

    pub(in crate::app) fn hsv_server_view(&mut self) -> Arc<ServerView> {
        if let Some(view) = &self.hsv.server.view {
            return view.clone();
        }
        let player = self.account_player();
        let view = Arc::new(ServerView {
            user: player.is_some(),
            supporter: player
                .is_some_and(|p| bsr_shell_play::settings_apply::has_profile_role(&p.role)),
            list: self.hsv.server.list.clone(),
            error: self.hsv.server.error.clone(),
            configs: self.hsv.server.configs.clone(),
        });
        self.hsv.server.view = Some(view.clone());
        view
    }

    /// "server:<id>": its name and its JSON when it came.
    pub(super) fn hsv_server_entry(&self, selected: &str) -> Option<(String, Option<Json>)> {
        let id = selected.strip_prefix(SERVER_PREFIX)?;
        let info = self.hsv.server.list.as_ref()?.iter().find(|c| c.id == id)?;
        Some((info.name.clone(), self.hsv.server.configs.get(id).cloned()))
    }

    /// Each frame: the selected BeatLeader config's JSON is asked for; the editor's changes go out after a pause.
    pub(in crate::app) fn hsv_server_tick(&mut self) {
        let selected = self.hsv_selected();
        if let Some(id) = selected.strip_prefix(SERVER_PREFIX) {
            let known = self.hsv.server.list.iter().flatten().any(|c| c.id == id);
            let loaded = self.hsv.server.configs.contains_key(id);
            if known && !loaded && self.hsv.server.asked.insert(id.to_owned()) {
                let id = id.to_owned();
                self.hsv_server_call(
                    Method::Get,
                    &format!("/hsvconfig/{id}"),
                    None,
                    Call::Config(id),
                );
            }
        }
        if self.hsv.server.due.is_empty() {
            return;
        }
        let now = Instant::now();
        let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.hsv.server.due)
            .into_iter()
            .partition(|(_, _, at)| *at <= now);
        self.hsv.server.due = waiting;
        for (id, config, _) in ready {
            if compact_size(&config) > MAX_BYTES {
                self.hsv_message(TOO_LARGE, true);
                continue;
            }
            let patch = Json::Obj(vec![("config".into(), config)]);
            let call = Call::Update {
                id: id.clone(),
                patch: patch.clone(),
                quiet: true,
            };
            self.hsv_server_call(Method::Put, &format!("/hsvconfig/{id}"), Some(patch), call);
        }
    }

    /// The editor's change of a BeatLeader config.
    pub(super) fn hsv_server_edit(&mut self, selected: &str, config: Json) {
        let Some(id) = selected.strip_prefix(SERVER_PREFIX).map(str::to_owned) else {
            return;
        };
        self.hsv.server.configs.insert(id.clone(), config.clone());
        self.hsv.server.due.retain(|(i, _, _)| *i != id);
        self.hsv
            .server
            .due
            .push((id, config, Instant::now() + SAVE_DELAY));
        self.hsv_server_changed();
    }

    pub(in crate::app) fn hsv_server_action(&mut self, action: ServerAction) {
        let info = |id: &str| {
            self.hsv
                .server
                .list
                .iter()
                .flatten()
                .find(|c| c.id == id)
                .cloned()
        };
        match action {
            ServerAction::Save(local) => {
                let Some(entry) = self.hsv_local_entry(&local) else {
                    return;
                };
                let config = entry.get("config").cloned().unwrap_or(Json::Null);
                if compact_size(&config) > MAX_BYTES {
                    return self.hsv_message(TOO_LARGE, true);
                }
                let name: String = text_of(&entry, "name").trim().chars().take(64).collect();
                let body = Json::Obj(vec![
                    (
                        "name".into(),
                        Json::Str(if name.is_empty() {
                            "Config".into()
                        } else {
                            name
                        }),
                    ),
                    ("config".into(), config.clone()),
                    ("isPublic".into(), Json::Bool(false)),
                ]);
                self.hsv_server_call(Method::Post, "/hsvconfig", Some(body), Call::Save(config));
            }
            ServerAction::Pick(id) => {
                let Some(config) = info(&id) else { return };
                let pick = if config.selected { String::new() } else { id };
                let path = format!("/user?hsvConfigId={pick}");
                self.hsv_server_call(Method::Patch, &path, None, Call::Pick(pick, config.name));
            }
            ServerAction::TogglePublic(id) => {
                let Some(config) = info(&id) else { return };
                let patch = Json::Obj(vec![("isPublic".into(), Json::Bool(!config.is_public))]);
                self.hsv_server_update(&id, patch);
            }
            ServerAction::CopyLink(id) => {
                let Some(config) = info(&id) else { return };
                crate::platform::set_clipboard_text(&format!(
                    "https://replayx.beatleader.com/?hsvConfig={id}"
                ));
                self.hsv_message(
                    if config.is_public {
                        "Link copied."
                    } else {
                        "Link copied (make the config public so others can open it)."
                    },
                    false,
                );
            }
            ServerAction::Rename(id, name) => {
                let name = name.trim();
                if !(1..=64).contains(&name.chars().count()) {
                    return self.hsv_message("A name takes 1 to 64 characters.", true);
                }
                self.hsv_server_update(&id, Json::Obj(vec![("name".into(), Json::str(name))]));
            }
            ServerAction::Delete(id) => {
                let Some(config) = info(&id) else { return };
                self.hsv_server_call(
                    Method::Delete,
                    &format!("/hsvconfig/{id}"),
                    None,
                    Call::Delete(config),
                );
            }
        }
    }

    fn hsv_server_update(&mut self, id: &str, patch: Json) {
        let call = Call::Update {
            id: id.to_owned(),
            patch: patch.clone(),
            quiet: false,
        };
        self.hsv_server_call(Method::Put, &format!("/hsvconfig/{id}"), Some(patch), call);
    }

    pub(in crate::app) fn hsv_server_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self
            .hsv
            .server
            .calls
            .iter()
            .position(|(r, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, call) = self.hsv.server.calls.remove(k);
        let ok = reply.result.as_ref().ok();
        match call {
            Call::List => {
                let list = ok.and_then(|b| json::parse_list::<ServerConfig>(b));
                self.hsv.server.error = match (&list, reply.status) {
                    (Some(_), _) | (None, Some(401) | None) => None,
                    (None, Some(404)) => {
                        Some("BeatLeader doesn't keep hit score configs yet.".into())
                    }
                    (None, Some(status)) => Some(status.to_string()),
                };
                self.hsv.server.list = list;
            }
            Call::Config(id) => {
                match ok.and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok()) {
                    Some(data) => {
                        self.hsv
                            .server
                            .configs
                            .insert(id, shell_json(&data["config"]));
                    }
                    None => {
                        let why = match reply.status {
                            Some(404) => "no such config, or it is private".to_owned(),
                            Some(status) => {
                                let text = reply
                                    .result
                                    .as_ref()
                                    .err()
                                    .map(|f| {
                                        String::from_utf8_lossy(&f.body)
                                            .chars()
                                            .take(200)
                                            .collect::<String>()
                                    })
                                    .unwrap_or_default();
                                format!("{status} {text}")
                            }
                            None => refusal(reply),
                        };
                        self.hsv_message(&format!("BeatLeader config {id}: {why}"), true);
                    }
                }
            }
            Call::Save(config) => match ok.and_then(|b| json::parse::<ServerConfig>(b)) {
                Some(info) => {
                    self.hsv.server.configs.insert(info.id.clone(), config);
                    self.hsv_message(
                        &format!("Saved \"{}\" to your BeatLeader configs.", info.name),
                        false,
                    );
                    self.hsv_server_call(Method::Get, "/user/hsvconfigs", None, Call::List);
                }
                None => self.hsv_message(&format!("Not saved: {}", refusal(reply)), true),
            },
            Call::Update { id, patch, quiet } => {
                if ok.is_none() {
                    self.hsv_message(&format!("Not saved: {}", refusal(reply)), true);
                } else {
                    let updated = ok
                        .and_then(|b| json::parse::<ServerConfig>(b))
                        .filter(|u| !u.id.is_empty());
                    if let Some(config) = self
                        .hsv
                        .server
                        .list
                        .iter_mut()
                        .flatten()
                        .find(|c| c.id == id)
                    {
                        if let Some(updated) = updated {
                            *config = updated;
                        }
                        if let Some(name) = patch.get("name") {
                            config.name = name.to_js_string();
                        }
                        if let Some(public) = patch.get("isPublic") {
                            config.is_public = public.truthy();
                        }
                    }
                    if !quiet {
                        self.hsv_message("Saved to BeatLeader.", false);
                    }
                }
            }
            Call::Delete(config) => {
                if ok.is_none() {
                    self.hsv_message(&format!("Not deleted: {}", refusal(reply)), true);
                } else {
                    self.hsv.server.configs.remove(&config.id);
                    if self.hsv_selected() == format!("{SERVER_PREFIX}{}", config.id) {
                        self.set(keys::HIT_SCORE_CONFIG, Json::str(CLASSIC));
                    }
                    self.hsv_message(&format!("Deleted \"{}\".", config.name), false);
                    self.hsv_server_call(Method::Get, "/user/hsvconfigs", None, Call::List);
                }
            }
            Call::Pick(id, name) => {
                if ok.is_none() {
                    self.hsv_message(&format!("Not changed: {}", refusal(reply)), true);
                } else {
                    for config in self.hsv.server.list.iter_mut().flatten() {
                        config.selected = config.id == id;
                    }
                    self.hsv_message(
                        &if id.is_empty() {
                            "No config shows on your replays now.".to_owned()
                        } else {
                            format!("\"{name}\" shows on your replays.")
                        },
                        false,
                    );
                }
            }
        }
        self.event("hsvServer", json!({"status": reply.status}));
        self.hsv_server_changed();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_config_list() {
        let list: Vec<ServerConfig> = json::parse_list(
            br#"[{"id":12,"name":"Mine","isPublic":true,"selected":false,"size":2048},{"id":"13"}]"#,
        )
        .unwrap();
        assert_eq!(
            list[0],
            ServerConfig {
                id: "12".into(),
                name: "Mine".into(),
                is_public: true,
                selected: false,
                size: 2048.0,
            }
        );
        assert_eq!(list[1].id, "13");
    }
}

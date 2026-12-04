//! Imports from files, links and BeatLeader, exports through the save dialog, and the BeatLeader configs that play
//! (the shared ?hsvConfig= and the replay player's).

use bsr_shell_core::json::Json;
use bsr_shell_hud::hsvedit;
use serde::Deserialize;
use serde_json::Value;

use super::{text_of, SharedConfig, LOCAL_PREFIX};
use crate::app::App;
use crate::net::uri::decode_component;
use crate::net::{json, Cache, Reply};
use crate::platform::FileDialog;

const IMPORTED_NAME: &str = "Imported config";

pub(super) struct ImportRequest {
    request: u64,
    /// None: a plain URL.
    beatleader_id: Option<String>,
    /// The name from the URL.
    name: String,
}

pub(super) struct ConfigRequest {
    request: u64,
    id: String,
    /// The shared ?hsvConfig= rather than the replay player's.
    shared: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ConfigReply {
    #[serde(deserialize_with = "json::string")]
    name: String,
    #[serde(deserialize_with = "json::present")]
    config: Option<Value>,
}

fn to_shell_json(value: &Value) -> Json {
    bsr_shell_core::json::parse(&value.to_string()).unwrap_or(Json::Null)
}

fn beatleader_config_url(id: &str) -> String {
    format!(
        "{}/hsvconfig/{id}",
        bsr_shell_core::sources::api_url("replayx.beatleader.com")
    )
}

/// The URL's last path segment, decoded, its extension off; None for no http(s) URL.
fn name_from_url(link: &str) -> Option<String> {
    let lower = link.to_ascii_lowercase();
    let skip = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return None;
    };
    let path = link[skip..].split(['?', '#']).next().unwrap_or("");
    let file = path
        .split_once('/')
        .map_or("", |(_, p)| p.rsplit('/').next().unwrap_or(""));
    let name = hsvedit::import_name(&decode_component(file));
    Some(if name.is_empty() {
        IMPORTED_NAME.into()
    } else {
        name
    })
}

impl App {
    /// Broken / Incompatible / NewerVersion refused, an old one migrated, one failing validation kept to fix in the
    /// editor.
    pub(in crate::app) fn hsv_import_text(&mut self, text: &str, name: &str) -> bool {
        match hsvedit::import_text(text, name) {
            Ok(imported) => {
                self.hsv_add(
                    if name.is_empty() { IMPORTED_NAME } else { name },
                    imported.config,
                    None,
                );
                self.hsv_message(&imported.message, imported.warns);
                self.hsv.imported = true;
                true
            }
            Err(message) => self.hsv_import_failed(&message),
        }
    }

    fn hsv_import_failed(&mut self, message: &str) -> bool {
        self.hsv_message(message, true);
        self.hsv.imported = false;
        false
    }

    /// A BeatLeader config id / link, else the URL's text.
    pub(in crate::app) fn hsv_import_url(&mut self, link: &str) {
        let link = link.trim();
        if link.is_empty() {
            return;
        }
        let (url, beatleader_id, name) = match hsvedit::config_id_of(link) {
            Some(id) => (beatleader_config_url(&id), Some(id), String::new()),
            None => {
                let Some(name) = name_from_url(link) else {
                    self.hsv_message(&format!("Not imported: {link} is not an http(s) URL"), true);
                    return;
                };
                (link.to_owned(), None, name)
            }
        };
        let request = self.net.get(&url, Cache::None, false);
        self.hsv.imports.push(ImportRequest {
            request,
            beatleader_id,
            name,
        });
    }

    pub(in crate::app) fn hsv_import_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.hsv.imports.iter().position(|i| i.request == reply.id) else {
            return false;
        };
        let ImportRequest {
            beatleader_id,
            name,
            ..
        } = self.hsv.imports.remove(k);
        let body = match &reply.result {
            Ok(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Err(e) => {
                let why = if beatleader_id.is_some() && reply.status == Some(404) {
                    "no such config, or it is private".to_owned()
                } else {
                    e.to_string()
                };
                self.hsv_import_failed(&format!("Not imported: {why}"));
                return true;
            }
        };
        match beatleader_id {
            Some(id) => self.hsv_import_beatleader(&id, &body),
            None => {
                self.hsv_import_text(&body, &name);
            }
        }
        true
    }

    fn hsv_import_beatleader(&mut self, id: &str, body: &str) {
        let data = bsr_shell_core::json::parse(body).unwrap_or(Json::Null);
        let config = data.get("config").cloned().unwrap_or(Json::Null);
        let loaded = bsr_shell_hud::hsv::load_config(&config);
        if loaded.config.is_none() {
            let why = loaded
                .error
                .clone()
                .unwrap_or_else(|| bsr_shell_hud::hsv::state_description(loaded.state, None));
            self.hsv_import_failed(&format!("Not imported: {why}"));
            return;
        }
        let name = data
            .get("name")
            .map(Json::to_js_string)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("BeatLeader config {id}"));
        let config = if config.truthy() {
            config
        } else {
            loaded
                .config
                .as_ref()
                .map(bsr_shell_hud::hsv::write_config)
                .unwrap_or(Json::Null)
        };
        self.hsv_add(&name, config, Some(id.to_owned()));
        self.hsv_message(
            &format!("Imported BeatLeader config \"{}\".", text_of(&data, "name")),
            false,
        );
        self.hsv.imported = true;
    }

    /// With the shared config's id as `from`.
    pub(in crate::app) fn hsv_import_shared(&mut self) {
        if let Some(shared) = self.hsv.shared.clone() {
            self.hsv_add(&shared.name, shared.config, Some(shared.id));
        }
    }

    /// The selected config through the save dialog.
    pub(in crate::app) fn hsv_export(&mut self) {
        let selected = self.hsv_selected();
        let entry = if selected.starts_with(LOCAL_PREFIX) {
            self.hsv_local_entry(&selected).map(|entry| {
                (
                    text_of(&entry, "name"),
                    entry.get("config").cloned().unwrap_or(Json::Null),
                )
            })
        } else {
            hsvedit::BUILTINS
                .iter()
                .find(|b| b.id() == selected)
                .and_then(|b| hsvedit::builtin_json(b.id()).map(|j| (b.name.to_owned(), j)))
        };
        let Some((name, config)) = entry.filter(|e| e.1.truthy()) else {
            self.hsv_message(
                "The game's look is not a HitScoreVisualizer config: nothing to export.",
                true,
            );
            return;
        };
        if self.pending_file.is_none() {
            let kind = FileDialog::ExportHsv;
            self.pending_file = Some((
                kind,
                crate::platform::file_dialog(kind, hsvedit::export_name(&name)),
            ));
            self.hsv.export = Some((name, config));
        }
    }

    pub(in crate::app) fn hsv_files(&mut self, kind: FileDialog, paths: &[std::path::PathBuf]) {
        match kind {
            FileDialog::ImportHsv => {
                let Some(path) = paths.first() else { return };
                match std::fs::read_to_string(path) {
                    Ok(text) => {
                        let name = hsvedit::import_name(
                            &path
                                .file_name()
                                .map(|f| f.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        );
                        self.hsv_import_text(&text, &name);
                    }
                    Err(e) => self.hsv_message(&format!("Not imported: {e}"), true),
                }
            }
            FileDialog::ExportHsv => {
                let Some((name, config)) = self.hsv.export.take() else {
                    return;
                };
                let Some(path) = paths.first() else { return };
                match std::fs::write(path, config.stringify_pretty()) {
                    Ok(()) => self.hsv_message(&format!("Exported \"{name}\"."), false),
                    Err(e) => self.hsv_message(&format!("Not exported: {e}"), true),
                }
            }
            _ => {}
        }
    }

    /// Public configs only (no login cookie).
    pub(in crate::app) fn hsv_request(&mut self, id: &str, shared: bool) {
        let request = self
            .net
            .get(&beatleader_config_url(id), Cache::Mutable, false);
        self.hsv.config_requests.push(ConfigRequest {
            request,
            id: id.to_owned(),
            shared,
        });
    }

    pub(in crate::app) fn hsv_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self
            .hsv
            .config_requests
            .iter()
            .position(|r| r.request == reply.id)
        else {
            return false;
        };
        let ConfigRequest { id, shared, .. } = self.hsv.config_requests.remove(k);
        let data = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| json::parse::<ConfigReply>(b))
            .unwrap_or_default();
        let config = data
            .config
            .as_ref()
            .map(|c| bsr_shell_hud::hsv::load_config(&to_shell_json(c)))
            .filter(|r| r.usable)
            .and_then(|r| r.config);
        if config.is_none() {
            eprintln!(
                "hit score config {id}: not usable ({})",
                reply
                    .result
                    .as_ref()
                    .map_or_else(|e| e.to_string(), |b| format!("{} bytes", b.len()))
            );
        }
        let name = data.name;
        if config.is_some() {
            if shared {
                self.hsv.shared = Some(SharedConfig {
                    id: id.clone(),
                    name: name.clone(),
                    config: data.config.as_ref().map_or(Json::Null, to_shell_json),
                });
                self.hsv_message(
                    &format!("Shared config \"{name}\" plays on this page (import it to keep it)."),
                    false,
                );
            } else {
                self.hsv.player_name = Some(name);
            }
        } else if shared {
            self.hsv_message(&format!("The shared config {id} could not be loaded"), true);
        }
        if let Some(overlay) = &mut self.overlay {
            let slot = if shared {
                &mut overlay.url_config
            } else {
                &mut overlay.player_config
            };
            if slot.as_ref().is_some_and(|(i, _)| *i == id) {
                *slot = Some((id, config));
                overlay.resolve(&self.settings, self.applier.game_view);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::name_from_url;

    #[test]
    fn only_http_links_name_a_config() {
        assert_eq!(name_from_url("ftp://x/y.json"), None);
        assert!(name_from_url("HTTPS://x/y.json").is_some());
    }
}

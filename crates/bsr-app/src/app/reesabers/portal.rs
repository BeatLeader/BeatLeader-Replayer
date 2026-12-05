//! The presets portal: preset records, preset files, covers, the replay player's saved setup, the browser's pages.

use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_core::query::Params;
use bsr_shell_reesabers::{self as rs, PlayerSetup, Setup};
use serde::Deserialize;
use serde_json::{json, Value};

use super::view::{files_of, text_of, CardView, PAGE_SIZE};
use super::{PlayerState, Scope};
use crate::app::{image_host_allowed, App};
use crate::net::uri::encode_component;
use crate::net::{json, Cache, Reply, Target};

#[derive(Default, Deserialize)]
#[serde(default)]
struct PlayerReply {
    #[serde(deserialize_with = "json::values")]
    presets: Vec<Value>,
    setup: Value,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BrowseReply {
    #[serde(deserialize_with = "json::list")]
    data: Vec<PortalCard>,
    #[serde(deserialize_with = "json::object")]
    metadata: BrowseMetadata,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BrowseMetadata {
    #[serde(deserialize_with = "json::opt_u64")]
    total: Option<u64>,
}

/// The id, name and files go to normalize_record as they are.
#[derive(Default, Deserialize)]
#[serde(default)]
struct PortalCard {
    id: Value,
    name: Value,
    files: Value,
    #[serde(deserialize_with = "json::object")]
    owner: Owner,
    #[serde(rename = "coverLink", deserialize_with = "json::string")]
    cover_link: String,
    #[serde(deserialize_with = "json::opt_u64")]
    parts: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Owner {
    #[serde(deserialize_with = "json::string")]
    name: String,
}

fn to_json(v: &Value) -> Json {
    bsr_shell_core::json::parse(&v.to_string()).unwrap_or(Json::Null)
}

/// A failure's HTTP status, else its message.
fn failure_text(reply: &Reply) -> String {
    match &reply.result {
        Err(f) => f
            .status
            .map_or_else(|| f.message.clone(), |s| s.to_string()),
        Ok(_) => String::new(),
    }
}

impl App {
    pub(super) fn reesabers_want_record(&mut self, id: f64) {
        let r = &mut self.reesabers;
        if r.module.is_none()
            || r.records.iter().any(|(k, _)| *k == id)
            || r.missing.iter().any(|(k, _)| *k == id)
            || r.record_requests.iter().any(|(_, k)| *k == id)
        {
            return;
        }
        r.failed.retain(|(k, _)| *k != id);
        let url = format!("{}/reepreset/{}/viewer", r.api, js_number(id));
        let request = self.net.get(&url, Cache::Mutable, false);
        self.reesabers.record_requests.push((request, id));
    }

    /// A record as it comes in, with its card's cover.
    pub(super) fn reesabers_remember(&mut self, raw: &Json, cover: Option<String>) {
        let Some(record) = rs::normalize_record(raw) else {
            return;
        };
        let id = record.get("id").and_then(Json::as_f64).unwrap_or(0.0);
        match self.reesabers.records.iter_mut().find(|(k, _)| *k == id) {
            Some(entry) => entry.1 = record,
            None => self.reesabers.records.push((id, record)),
        }
        if let Some(cover) = cover.filter(|c| image_host_allowed(c)) {
            self.reesabers.covers.retain(|(k, _)| *k != id);
            self.reesabers.covers.push((id, cover.clone()));
            self.reesabers_want_image(&cover);
        }
        self.reesabers.serial += 1;
    }

    fn reesabers_want_image(&mut self, url: &str) {
        if self.reesabers.images.iter().any(|(u, _)| u == url) || !image_host_allowed(url) {
            return;
        }
        self.reesabers.images.push((url.to_owned(), None));
        let request = self.net.get(url, Cache::Immutable, false);
        self.reesabers
            .image_requests
            .push((request, url.to_owned()));
    }

    /// The replay's BeatLeader player (None between replays): its saved setup, unless the game's view.
    pub(in crate::app) fn reesabers_player(&mut self, player: Option<&Value>) {
        let id = player.and_then(|p| match &p["id"] {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
        let Some(id) = id else {
            if self.reesabers.player.take().is_some() {
                self.reesabers.serial += 1;
            }
            return;
        };
        if self.reesabers.module.is_none()
            || self.applier.game_view
            || self.reesabers.player.as_ref().is_some_and(|x| x.id == id)
        {
            return;
        }
        let name = player
            .and_then(|p| p["name"].as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(&id)
            .to_owned();
        let request = self.net.get(
            &format!(
                "{}/player/{}/reesabers",
                self.reesabers.api,
                encode_component(&id)
            ),
            Cache::Mutable,
            false,
        );
        self.reesabers.player = Some(PlayerState {
            id,
            name,
            setup: PlayerSetup::Loading,
            request: Some(request),
        });
        self.reesabers.serial += 1;
    }

    pub(super) fn reesabers_want_file(&mut self, id: f64, file: &Json) {
        let r = &mut self.reesabers;
        if r.files.iter().any(|(k, _)| *k == id) || r.file_requests.iter().any(|(_, k)| *k == id) {
            return;
        }
        r.file_failed.retain(|(k, _)| *k != id);
        let link = text_of(file.get("link"));
        let test = r
            .test_host
            .as_ref()
            .is_some_and(|h| link.starts_with(&format!("http://{h}/")));
        if !(link.starts_with("https://") || test) {
            r.file_failed
                .push((id, format!("{link}: not an https link")));
            return;
        }
        let request = self.net.get(&link, Cache::None, false);
        self.reesabers.file_requests.push((request, id));
    }

    pub(in crate::app) fn reesabers_reply(&mut self, reply: &Reply) -> bool {
        if let Some(k) = self
            .reesabers
            .record_requests
            .iter()
            .position(|(q, _)| *q == reply.id)
        {
            let (_, id) = self.reesabers.record_requests.remove(k);
            self.reesabers_record_reply(id, reply);
            return true;
        }
        if let Some(k) = self
            .reesabers
            .file_requests
            .iter()
            .position(|(q, _)| *q == reply.id)
        {
            let (_, id) = self.reesabers.file_requests.remove(k);
            self.reesabers_file_reply(id, reply);
            return true;
        }
        if let Some(k) = self
            .reesabers
            .image_requests
            .iter()
            .position(|(q, _)| *q == reply.id)
        {
            let (_, url) = self.reesabers.image_requests.remove(k);
            if let (Ok(bytes), Some(entry)) = (
                &reply.result,
                self.reesabers.images.iter_mut().find(|(u, _)| *u == url),
            ) {
                entry.1 = Some(Arc::new(bytes.clone()));
            }
            self.reesabers.serial += 1;
            return true;
        }
        if self
            .reesabers
            .player
            .as_ref()
            .is_some_and(|p| p.request == Some(reply.id))
        {
            self.reesabers_player_reply(reply);
            return true;
        }
        if let Some(scope) = Scope::ALL
            .into_iter()
            .find(|s| self.reesabers.browsers[s.index()].request == Some(reply.id))
        {
            self.reesabers.browsers[scope.index()].request = None;
            self.reesabers_browse_reply(scope, reply);
            return true;
        }
        false
    }

    fn reesabers_record_reply(&mut self, id: f64, reply: &Reply) {
        let what = format!("preset {}", js_number(id));
        match &reply.result {
            Ok(bytes) => match serde_json::from_slice::<Value>(bytes)
                .ok()
                .map(|v| to_json(&v))
                .filter(|j| rs::normalize_record(j).is_some())
            {
                Some(record) => self.reesabers_remember(&record, None),
                None => self
                    .reesabers
                    .failed
                    .push((id, format!("{what}: not a preset record"))),
            },
            Err(f) if f.status == Some(404) => {
                self.reesabers.missing.push((id, format!("{what}: 404")))
            }
            Err(_) => self
                .reesabers
                .failed
                .push((id, format!("{what}: {}", failure_text(reply)))),
        }
        self.reesabers.serial += 1;
    }

    fn reesabers_file_reply(&mut self, id: f64, reply: &Reply) {
        match &reply.result {
            Ok(bytes) => self.reesabers.files.push((id, Arc::new(bytes.clone()))),
            Err(_) => {
                let link = match &reply.target {
                    Target::Url(u) => u.clone(),
                    Target::File(p) => p.display().to_string(),
                };
                self.reesabers
                    .file_failed
                    .push((id, format!("{link}: {}", failure_text(reply))));
            }
        }
    }

    /// A 404 (none saved) or any failure: no setup.
    fn reesabers_player_reply(&mut self, reply: &Reply) {
        let body = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok())
            .filter(Value::is_object)
            .map(json::from_value::<PlayerReply>);
        let setup = match body {
            Some(body) => {
                for preset in &body.presets {
                    self.reesabers_remember(&to_json(preset), None);
                }
                PlayerSetup::Setup(Setup::normalize(Some(&to_json(&body.setup))))
            }
            None => PlayerSetup::Missing,
        };
        if let Some(player) = &mut self.reesabers.player {
            player.setup = setup;
            player.request = None;
        }
        self.reesabers.serial += 1;
    }

    fn reesabers_browse_reply(&mut self, scope: Scope, reply: &Reply) {
        let Ok(bytes) = &reply.result else {
            let browser = &mut self.reesabers.browsers[scope.index()];
            browser.cards = Some(Vec::new());
            browser.error = format!(
                "Presets could not load: the portal answered {}",
                failure_text(reply)
            );
            self.reesabers.serial += 1;
            return;
        };
        let body = json::parse::<BrowseReply>(bytes).unwrap_or_default();
        let mut cards = Vec::new();
        for card in body.data {
            let record = rs::normalize_record(&to_json(
                &json!({"id": card.id, "name": card.name, "author": card.owner.name, "files": card.files}),
            ));
            let cover = Some(card.cover_link).filter(|u| !u.is_empty());
            if let Some(url) = &cover {
                self.reesabers_want_image(url);
            }
            cards.push(CardView {
                id: rs::id_of(Some(&to_json(&card.id))).unwrap_or(0.0),
                name: card.name.as_str().unwrap_or("").to_owned(),
                owner: card.owner.name,
                parts: card.parts.unwrap_or(0) as u32,
                cover: cover.map(|u| (u, None)),
                files: record.as_ref().map(files_of).unwrap_or_default(),
                record,
            });
        }
        let browser = &mut self.reesabers.browsers[scope.index()];
        browser.total = body.metadata.total.map_or(cards.len() as u32, |t| t as u32);
        browser.cards = Some(cards);
        browser.error.clear();
        self.reesabers.serial += 1;
    }

    /// The portal's presets page for a tab's browser query (no parts chosen: the tab's).
    pub(super) fn reesabers_search(&mut self, scope: Scope) {
        let browse = self.reesabers.browsers[scope.index()].browse.clone();
        let mut params = Params::default();
        params.set("page", &browse.page.to_string());
        params.set("count", &PAGE_SIZE.to_string());
        params.set("sort", browse.sort.id());
        params.set("order", if browse.desc { "desc" } else { "asc" });
        if !browse.search.trim().is_empty() {
            params.set("search", browse.search.trim());
        }
        let parts = if browse.parts == 0 {
            scope.parts()
        } else {
            browse.parts
        };
        params.set("parts", &parts.to_string());
        if browse.tags != 0 {
            params.set("tags", &browse.tags.to_string());
        }
        let request = self.net.get(
            &format!("{}/reepresets?{}", self.reesabers.api, params.to_query()),
            Cache::Mutable,
            false,
        );
        self.reesabers.browsers[scope.index()].request = Some(request);
        self.reesabers.serial += 1;
    }
}

//! The presets portal: preset records, preset files, covers, the replay player's saved setup, the browser's pages.

use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, BrowsePage, Failure, PlayerSetup, RecordFailure};
use serde_json::Value;

use super::view::{files_of, text_of, CardView};
use super::{PlayerState, Scope};
use crate::app::{image_host_allowed, App};
use crate::net::uri::encode_component;
use crate::net::{Cache, Reply, Target};

fn to_json(v: &Value) -> Json {
    bsr_shell_core::json::parse(&v.to_string()).unwrap_or(Json::Null)
}

/// The answer's HTTP status (a reply from the memory cache: an earlier 200's) and its text.
fn answer_of(reply: &Reply) -> (Option<u16>, String) {
    match &reply.result {
        Ok(bytes) => (
            reply.status.or(Some(200)),
            String::from_utf8_lossy(bytes).into_owned(),
        ),
        Err(failure) => (failure.status, failure.message.clone()),
    }
}

/// A failed request's HTTP status, else its message.
fn failure_of(failure: &crate::net::Failure) -> Failure<'_> {
    failure
        .status
        .map_or(Failure::Failed(&failure.message), Failure::Status)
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
        if rs::is_local(id) {
            if !r.failed.iter().any(|(k, _)| *k == id) {
                r.failed.push((id, rs::local_missing(None)));
            }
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
        if self.reesabers_want_local_file(id, &link) {
            return;
        }
        let r = &mut self.reesabers;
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
        if self.reesabers_local_reply(reply) {
            return true;
        }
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
        let error = |failure| rs::record_error(id, failure);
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
                    .push((id, error(RecordFailure::NotRecord))),
            },
            Err(f) => {
                let failure = error(RecordFailure::Request(failure_of(f)));
                if f.status == Some(404) {
                    self.reesabers.missing.push((id, failure));
                } else {
                    self.reesabers.failed.push((id, failure));
                }
            }
        }
        self.reesabers.serial += 1;
    }

    fn reesabers_file_reply(&mut self, id: f64, reply: &Reply) {
        if rs::is_local(id) {
            return self.reesabers_local_file_reply(id, reply);
        }
        match &reply.result {
            Ok(bytes) => self.reesabers.files.push((id, Arc::new(bytes.clone()))),
            Err(f) => {
                let link = match &reply.target {
                    Target::Url(u) => u.clone(),
                    Target::File(p) => p.display().to_string(),
                };
                let error = rs::file_error(&link, failure_of(f));
                self.reesabers.file_failed.push((id, error));
            }
        }
    }

    /// A 404 (none saved) or any failure: no setup.
    fn reesabers_player_reply(&mut self, reply: &Reply) {
        let (status, text) = answer_of(reply);
        let setup = match rs::player_answer(status, &text) {
            Some(body) => {
                for preset in &body.presets {
                    self.reesabers_remember(preset, None);
                }
                PlayerSetup::Setup(body.setup)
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
        let page = match &reply.result {
            Ok(bytes) => BrowsePage::read(&String::from_utf8_lossy(bytes)),
            Err(f) => Err(rs::browse_error(failure_of(f))),
        };
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                let browser = &mut self.reesabers.browsers[scope.index()];
                browser.cards = Some(Vec::new());
                browser.error = error;
                self.reesabers.serial += 1;
                return;
            }
        };
        let mut cards = Vec::new();
        for card in page.cards {
            if let Some(url) = &card.cover {
                self.reesabers_want_image(url);
            }
            cards.push(CardView {
                id: card.id.unwrap_or(0.0),
                name: card.name,
                owner: card.owner,
                parts: card.parts,
                cover: card.cover.map(|u| (u, None)),
                files: card.record.as_ref().map(files_of).unwrap_or_default(),
                record: card.record,
            });
        }
        let browser = &mut self.reesabers.browsers[scope.index()];
        browser.total = page.total;
        browser.cards = Some(cards);
        browser.error.clear();
        self.reesabers.serial += 1;
    }

    /// The portal's presets page for a tab's browser query.
    pub(super) fn reesabers_search(&mut self, scope: Scope) {
        let browse = &self.reesabers.browsers[scope.index()].browse;
        let request = self.net.get(
            &browse.url(&self.reesabers.api, scope),
            Cache::Mutable,
            false,
        );
        self.reesabers.browsers[scope.index()].request = Some(request);
        self.reesabers.serial += 1;
    }
}

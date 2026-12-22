//! "Add to playlist"'s BeatLeader part, for a logged-in viewer and a BeatLeader replay: the replay into or out of the
//! replay playlists the viewer owns or edits (none with a running vote), with a note, or into a new replay playlist.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{js_number, js_trim};
use bsr_shell_library::playlist::edit::error_text;
use bsr_shell_library::playlist::picker::{
    containing_count, create_body, editable_replay_playlists, note_hint, note_targets, picker_note,
    row_title, PickerItem, ReplayRef, UserPlaylist, LOADING, LOAD_FAILED, NOTE_PLACEHOLDER,
};
use bsr_shell_library::playlist::ReplayType;
use serde_json::json;

use super::playlist::LOCAL_ID;
use super::playlist_vote::now_ms;
use super::{image_host_allowed, App};
use crate::account::{Body, HttpRequest, Method};
use crate::net::{Cache, Reply};

const NOTE_SAVE_DELAY: Duration = Duration::from_millis(700);

/// Which replay the dialog adds.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerReplay {
    Score(String),
    /// The playlist's playing entry (an attempt has no score).
    Playing,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickerAction {
    Open(PickerReplay),
    Close,
    Note(String),
    /// The note's field lost the focus: a pending save goes now.
    FlushNote,
    Toggle(f64),
    New,
    Create(String),
}

enum PickerCall {
    List(u64),
    Toggle {
        opening: u64,
        playlist: f64,
        removed: Option<f64>,
    },
    Create(u64),
    Note {
        save: u64,
    },
    Cover(String),
}

struct NoteSave {
    serial: u64,
    left: usize,
    failed: bool,
    playlists: Vec<f64>,
}

#[derive(Default)]
pub(super) struct PickerState {
    replay: Option<ReplayRef>,
    playlists: Option<Vec<UserPlaylist>>,
    status: String,
    hint: String,
    note: String,
    placeholder: String,
    note_serial: u64,
    note_due: Option<Instant>,
    busy: Option<f64>,
    create_open: bool,
    calls: Vec<(u64, PickerCall)>,
    note_save: Option<NoteSave>,
    covers: HashMap<String, Option<Arc<Vec<u8>>>>,
    opening: u64,
    saves: u64,
}

#[derive(Clone, Debug)]
pub struct PickerRow {
    pub id: f64,
    pub title: String,
    pub details: String,
    pub is_in: bool,
    pub busy: bool,
    pub row_title: &'static str,
    pub cover_url: String,
    pub cover: Option<Arc<Vec<u8>>>,
}

#[derive(Clone, Debug)]
pub struct PickerView {
    pub status: String,
    pub hint: String,
    pub placeholder: String,
    /// The note the app set last, with its serial: the field takes it when the serial changes.
    pub note: (u64, String),
    pub rows: Option<Vec<PickerRow>>,
    pub create_open: bool,
}

fn api_url(path: &str) -> String {
    format!(
        "{}{path}",
        bsr_shell_core::sources::api_url("replayer.beatleader.com")
    )
}

fn answer_of(reply: &Reply) -> Option<Json> {
    let bytes = reply.result.as_ref().ok()?;
    json::parse(&String::from_utf8_lossy(bytes)).ok()
}

fn refusal_of(reply: &Reply, fallback: &str) -> Option<String> {
    let failure = reply.result.as_ref().err()?;
    Some(error_text(
        failure.status,
        &String::from_utf8_lossy(&failure.body),
        fallback,
    ))
}

impl App {
    fn picker_call(&mut self, method: Method, path: &str, body: Option<Json>, call: PickerCall) {
        let body = body.map(|b| Body::json(b.stringify()));
        let request = self.net.call(HttpRequest::new(method, api_url(path), body));
        self.picker.calls.push((request, call));
    }

    pub(super) fn playlist_picker_action(&mut self, action: PickerAction) {
        match action {
            PickerAction::Open(replay) => self.picker_open(replay),
            PickerAction::Close | PickerAction::FlushNote => self.picker_flush_note(),
            PickerAction::Note(note) => {
                self.picker.note = note;
                self.picker_hint(false);
                self.picker.note_due = Some(Instant::now() + NOTE_SAVE_DELAY);
            }
            PickerAction::Toggle(playlist) => self.picker_toggle(playlist),
            PickerAction::New => self.picker.create_open = true,
            PickerAction::Create(title) => self.picker_create(&title),
        }
    }

    fn picker_open(&mut self, replay: PickerReplay) {
        self.picker_flush_note();
        let replay = match replay {
            PickerReplay::Score(id) => id.parse::<f64>().ok().map(|id| ReplayRef {
                replay_type: ReplayType::Score,
                id,
            }),
            PickerReplay::Playing => self.playlist_current_replay(),
            PickerReplay::None => None,
        };
        let opening = self.picker.opening + 1;
        let covers = std::mem::take(&mut self.picker.covers);
        self.picker = PickerState {
            opening,
            covers,
            note_serial: self.picker.note_serial + 1,
            saves: self.picker.saves,
            ..Default::default()
        };
        let Some(replay) = replay.filter(|_| self.account_player().is_some()) else {
            return;
        };
        self.picker.replay = Some(replay);
        self.picker.status = LOADING.into();
        self.picker.placeholder = NOTE_PLACEHOLDER.into();
        self.event(
            "playlistPicker",
            json!({"replayType": replay.replay_type.as_str(), "id": replay.id}),
        );
        self.picker_call(
            Method::Get,
            "/v2/user/playlists",
            None,
            PickerCall::List(opening),
        );
    }

    fn picker_hint(&mut self, saved: bool) {
        let (Some(replay), Some(playlists)) = (self.picker.replay, &self.picker.playlists) else {
            return;
        };
        self.picker.hint = note_hint(containing_count(playlists, replay), saved);
    }

    pub(super) fn playlist_picker_tick(&mut self) {
        if self
            .picker
            .note_due
            .is_some_and(|due| Instant::now() >= due)
        {
            self.picker_save_note();
        }
    }

    fn picker_flush_note(&mut self) {
        if self.picker.note_due.is_some() {
            self.picker_save_note();
        }
    }

    /// The note to every playlist that has the replay with another note.
    fn picker_save_note(&mut self) {
        self.picker.note_due = None;
        let Some(replay) = self.picker.replay else {
            return;
        };
        let Some(playlists) = &mut self.picker.playlists else {
            return;
        };
        let targets = note_targets(playlists, replay, &self.picker.note);
        if targets.is_empty() {
            return;
        }
        let description = js_trim(&self.picker.note).to_owned();
        for playlist in playlists.iter_mut() {
            if let Some(entry) = playlist.entry_mut(replay) {
                entry.description = description.clone();
            }
        }
        self.picker.saves += 1;
        let save = self.picker.saves;
        self.picker.note_save = Some(NoteSave {
            serial: save,
            left: targets.len(),
            failed: false,
            playlists: targets.iter().map(|t| t.0).collect(),
        });
        for (playlist, entry) in targets {
            let body = Json::Obj(vec![("description".into(), Json::str(&description))]);
            let path = format!(
                "/v2/playlist/{}/items/{}",
                js_number(playlist),
                js_number(entry)
            );
            self.picker_call(Method::Patch, &path, Some(body), PickerCall::Note { save });
        }
    }

    fn picker_toggle(&mut self, playlist_id: f64) {
        let Some(replay) = self.picker.replay else {
            return;
        };
        let Some(playlist) = self
            .picker
            .playlists
            .iter()
            .flatten()
            .find(|p| p.id == playlist_id)
        else {
            return;
        };
        if self.picker.busy == Some(playlist_id) {
            return;
        }
        let entry = playlist.entry(replay).map(|e| e.id);
        let path = playlist.path();
        self.picker.busy = Some(playlist_id);
        self.picker.status.clear();
        let call = PickerCall::Toggle {
            opening: self.picker.opening,
            playlist: playlist_id,
            removed: entry,
        };
        match entry {
            Some(entry) => {
                let path = format!("{path}/items/{}", js_number(entry));
                self.picker_call(Method::Delete, &path, None, call);
            }
            None => {
                let body = Json::Arr(vec![replay.item(&self.picker.note)]);
                self.picker_call(Method::Post, &format!("{path}/items"), Some(body), call);
            }
        }
    }

    fn picker_create(&mut self, title: &str) {
        let title = js_trim(title);
        let Some(replay) = self.picker.replay.filter(|_| !title.is_empty()) else {
            return;
        };
        self.picker.status.clear();
        let body = create_body(title, replay, &self.picker.note);
        let call = PickerCall::Create(self.picker.opening);
        self.picker_call(Method::Post, "/v2/playlist?type=replays", Some(body), call);
    }

    /// The panel shows that playlist: it reloads with the change.
    fn picker_refresh_panel(&mut self, playlist: f64) {
        if self.playlist.id != LOCAL_ID && self.playlist.remote.server_id == Some(playlist) {
            self.playlist_reload();
        }
    }

    fn picker_covers(&mut self) {
        let urls: Vec<String> = self
            .picker
            .playlists
            .iter()
            .flatten()
            .map(|p| p.cover.clone())
            .filter(|url| image_host_allowed(url) && !self.picker.covers.contains_key(url))
            .collect();
        for url in urls {
            self.picker.covers.insert(url.clone(), None);
            let request = self.net.get(&url, Cache::Immutable, false);
            self.picker.calls.push((request, PickerCall::Cover(url)));
        }
    }

    pub(super) fn playlist_picker_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.picker.calls.iter().position(|(r, _)| *r == reply.id) else {
            return false;
        };
        let (_, call) = self.picker.calls.remove(k);
        match call {
            PickerCall::Cover(url) => {
                let bytes = reply.result.as_ref().ok().map(|b| Arc::new(b.clone()));
                self.picker.covers.insert(url, bytes);
            }
            PickerCall::List(opening) if opening == self.picker.opening => {
                match (answer_of(reply), self.picker.replay) {
                    (Some(list), Some(replay)) => {
                        let playlists = editable_replay_playlists(&list, now_ms());
                        let note = picker_note(&playlists, replay);
                        self.picker.status.clear();
                        self.picker.note = note.value.clone();
                        self.picker.placeholder = note.placeholder;
                        self.picker.note_serial += 1;
                        self.event("playlistPicker", json!({"playlists": playlists.len()}));
                        self.picker.playlists = Some(playlists);
                        self.picker_hint(false);
                        self.picker_covers();
                    }
                    _ => self.picker.status = LOAD_FAILED.into(),
                }
            }
            PickerCall::Toggle {
                opening,
                playlist,
                removed,
            } if opening == self.picker.opening => self.picker_toggle_in(reply, playlist, removed),
            PickerCall::Create(opening) if opening == self.picker.opening => {
                let created = answer_of(reply).filter(|_| reply.result.is_ok());
                match (refusal_of(reply, "Couldn't create the playlist."), created) {
                    (Some(refusal), _) => self.picker.status = refusal,
                    (None, Some(playlist)) => {
                        self.picker
                            .playlists
                            .get_or_insert_with(Vec::new)
                            .insert(0, UserPlaylist::from_json(&playlist));
                        self.picker.create_open = false;
                        self.picker_covers();
                    }
                    (None, None) => self.picker.status = "Couldn't create the playlist.".into(),
                }
                self.picker_hint(false);
            }
            PickerCall::Note { save } => self.picker_note_in(reply, save),
            PickerCall::List(_) | PickerCall::Toggle { .. } | PickerCall::Create(_) => {}
        }
        true
    }

    fn picker_toggle_in(&mut self, reply: &Reply, playlist_id: f64, removed: Option<f64>) {
        self.picker.busy = None;
        let added = answer_of(reply)
            .and_then(|answer| answer.get("items")?.as_array()?.first().cloned())
            .map(|item| PickerItem::from_json(&item));
        let refusal = refusal_of(reply, "Couldn't change the playlist.");
        let playlist = self
            .picker
            .playlists
            .iter_mut()
            .flatten()
            .find(|p| p.id == playlist_id);
        match (refusal, playlist) {
            (Some(refusal), _) => self.picker.status = refusal,
            (None, Some(playlist)) => {
                match (removed, added) {
                    (Some(entry), _) => playlist.items.retain(|item| item.id != entry),
                    (None, Some(item)) => playlist.items.push(item),
                    (None, None) => self.picker.status = "Couldn't change the playlist.".into(),
                }
                self.picker_refresh_panel(playlist_id);
            }
            (None, None) => {}
        }
        self.picker_hint(false);
    }

    fn picker_note_in(&mut self, reply: &Reply, save: u64) {
        let refusal = refusal_of(reply, "Couldn't save the note.");
        let Some(state) = self
            .picker
            .note_save
            .as_mut()
            .filter(|s| s.serial == save && !s.failed)
        else {
            return;
        };
        state.left -= 1;
        let finished = match refusal {
            Some(refusal) => {
                state.failed = true;
                self.picker.status = refusal;
                true
            }
            None => state.left == 0,
        };
        if !finished {
            return;
        }
        let failed = state.failed;
        let playlists = state.playlists.clone();
        if !failed {
            self.picker_hint(true);
        }
        for playlist in playlists {
            self.picker_refresh_panel(playlist);
        }
    }

    pub(super) fn playlist_picker_view(&self) -> Option<Arc<PickerView>> {
        let state = &self.picker;
        let replay = state.replay?;
        let rows = state.playlists.as_ref().map(|playlists| {
            playlists
                .iter()
                .map(|p| {
                    let is_in = p.entry(replay).is_some();
                    PickerRow {
                        id: p.id,
                        title: p.title.clone(),
                        details: p.details(),
                        is_in,
                        busy: state.busy == Some(p.id),
                        row_title: row_title(is_in),
                        cover_url: p.cover.clone(),
                        cover: state.covers.get(&p.cover).cloned().flatten(),
                    }
                })
                .collect()
        });
        Some(Arc::new(PickerView {
            status: state.status.clone(),
            hint: state.hint.clone(),
            placeholder: state.placeholder.clone(),
            note: (state.note_serial, state.note.clone()),
            rows,
            create_open: state.create_open,
        }))
    }
}

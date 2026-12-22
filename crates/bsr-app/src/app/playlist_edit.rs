//! A BeatLeader playlist's own fields for the logged-in viewer: its role, visibility and revision; edits sent in order
//! (a reload when someone else changed it meanwhile or the edit failed); the panel's flashes.

use std::time::{Duration, Instant};

use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::edit::{
    info_change, is_next_revision, save_error, visibility_badge, Role, VisibilityBadge,
    RELOAD_FAILED,
};
use bsr_shell_library::playlist::vote::Vote;
use serde_json::json;

use super::playlist::{playlist_url, LOCAL_ID};
use super::playlist_entries::{Fetch, PlaylistRequest};
use super::playlist_replies::PlaylistInfo;
use super::shell_json::shell_json;
use super::App;
use crate::account::{Body, HttpRequest, Method};
use crate::net::{Cache, Reply};

const FLASH: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, Default)]
pub(super) struct RemoteInfo {
    pub(super) server_id: Option<f64>,
    pub(super) revision: Option<f64>,
    pub(super) role: Role,
    pub(super) is_public: bool,
    /// The running vote's summary (id, active, endsAt, endedAt).
    pub(super) vote: Option<Vote>,
}

impl RemoteInfo {
    pub(super) fn of(info: &PlaylistInfo) -> RemoteInfo {
        RemoteInfo {
            server_id: info.id,
            revision: info.revision,
            role: Role::from_name(&info.role),
            is_public: info
                .is_public
                .as_ref()
                .is_some_and(|v| shell_json(v).truthy()),
            vote: info
                .vote
                .as_ref()
                .map(shell_json)
                .filter(Json::truthy)
                .map(|v| Vote::from_json(&v)),
        }
    }
}

pub(super) struct Mutation {
    method: Method,
    path: String,
    body: Option<Json>,
}

pub(super) enum EditCall {
    Mutation {
        revision: Option<f64>,
    },
    Vote {
        id: i64,
        poll: bool,
    },
    Ballot {
        vote: i64,
        voted: bool,
        count: usize,
    },
    EndVote,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaylistEdit {
    Info { title: String, description: String },
    Visibility,
    VotePick(i64),
    VoteSubmit,
    VoteTakeBack,
    VoteEnd,
}

/// What the panel's header shows of the login parts.
#[derive(Clone, Debug)]
pub struct HeaderView {
    /// None until BeatLeader's playlist is in.
    pub badge: Option<VisibilityBadge>,
    pub role_badge: bool,
    pub can_edit: bool,
}

impl App {
    pub(super) fn playlist_flash(&mut self, text: &str, error: bool) {
        self.set_playlist_status(text, error);
        self.playlist.status_until = Some(Instant::now() + FLASH);
    }

    pub(super) fn playlist_flash_tick(&mut self) {
        if self
            .playlist
            .status_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.set_playlist_status("", false);
        }
    }

    fn playlist_can_edit(&self) -> bool {
        self.playlist.id != LOCAL_ID && self.playlist.remote.role.can_edit()
    }

    pub(super) fn playlist_header_view(&self) -> HeaderView {
        let local = self.playlist.id == LOCAL_ID;
        let role = if local {
            Role::Viewer
        } else {
            self.playlist.remote.role
        };
        let loaded = local || self.playlist.remote.server_id.is_some();
        HeaderView {
            badge: loaded.then(|| visibility_badge(local, self.playlist.remote.is_public, role)),
            role_badge: role == Role::Editor,
            can_edit: self.playlist_can_edit(),
        }
    }

    pub(super) fn playlist_edit(&mut self, edit: PlaylistEdit) {
        match edit {
            PlaylistEdit::Info { title, description } => {
                if !self.playlist_can_edit() {
                    return;
                }
                let Some((title, description)) = info_change(
                    &title,
                    &description,
                    &self.playlist.title,
                    &self.playlist.description,
                ) else {
                    return;
                };
                self.playlist.title = title.clone();
                self.playlist.description = description.clone();
                let body = Json::Obj(vec![
                    ("title".into(), Json::Str(title)),
                    ("description".into(), Json::Str(description)),
                ]);
                self.playlist_mutate(Method::Patch, "", Some(body));
            }
            PlaylistEdit::Visibility => {
                if self.playlist.id == LOCAL_ID || self.playlist.remote.role != Role::Owner {
                    return;
                }
                let is_public = !self.playlist.remote.is_public;
                self.playlist.remote.is_public = is_public;
                let body = Json::Obj(vec![("isPublic".into(), Json::Bool(is_public))]);
                self.playlist_mutate(Method::Patch, "", Some(body));
            }
            PlaylistEdit::VotePick(option) => self.playlist_vote_pick(option),
            PlaylistEdit::VoteSubmit => {
                let picks = self.playlist.vote.picks.clone();
                self.playlist_ballot(picks);
            }
            PlaylistEdit::VoteTakeBack => self.playlist_ballot(Vec::new()),
            PlaylistEdit::VoteEnd => self.playlist_end_vote(),
        }
    }

    /// An edit shown at once and sent after the ones before it.
    fn playlist_mutate(&mut self, method: Method, path: &str, body: Option<Json>) {
        self.playlist.mutations.push_back(Mutation {
            method,
            path: path.to_owned(),
            body,
        });
        self.playlist_next_mutation();
    }

    fn playlist_next_mutation(&mut self) {
        if self.playlist.mutating {
            return;
        }
        let Some(server_id) = self.playlist.remote.server_id else {
            return;
        };
        let Some(mutation) = self.playlist.mutations.pop_front() else {
            return;
        };
        let url = format!(
            "{}/v2/playlist/{}{}",
            bsr_shell_core::sources::api_url("replayer.beatleader.com"),
            bsr_shell_core::number::js_number(server_id),
            mutation.path
        );
        let body = mutation.body.map(|b| Body::json(b.stringify()));
        let request = self.net.call(HttpRequest::new(mutation.method, url, body));
        let revision = self.playlist.remote.revision;
        self.playlist.mutating = true;
        self.playlist.requests.push((
            request,
            PlaylistRequest::Edit(EditCall::Mutation { revision }),
        ));
    }

    pub(super) fn playlist_call(
        &mut self,
        method: Method,
        path: &str,
        body: Option<Json>,
        call: EditCall,
    ) {
        let url = format!(
            "{}{path}",
            bsr_shell_core::sources::api_url("replayer.beatleader.com")
        );
        let body = body.map(|b| Body::json(b.stringify()));
        let request = self.net.call(HttpRequest::new(method, url, body));
        self.playlist
            .requests
            .push((request, PlaylistRequest::Edit(call)));
    }

    /// The playlist and its replays again; the open entry stays.
    pub(super) fn playlist_reload(&mut self) {
        if self.playlist.id.is_empty() || self.playlist.id == LOCAL_ID {
            return;
        }
        let url = playlist_url(&self.playlist.id);
        let request = self.net.get(&url, Cache::None, false);
        self.playlist
            .requests
            .push((request, PlaylistRequest::Info(Fetch::Reload)));
        let request = self.net.get(&format!("{url}/replays"), Cache::None, false);
        self.playlist
            .requests
            .push((request, PlaylistRequest::Replays(Fetch::Reload)));
    }

    /// A reload's answer (None: it failed): the edits waiting on it go on.
    pub(super) fn playlist_reloaded(&mut self, failed: bool) {
        if failed {
            self.playlist_flash(RELOAD_FAILED, true);
        }
        self.playlist.vote.polled_at = None;
        if self.playlist.mutating && self.playlist.reload_ends_mutation {
            self.playlist.reload_ends_mutation = false;
            self.playlist.mutating = false;
            self.playlist_next_mutation();
        }
    }

    pub(super) fn playlist_edit_reply(&mut self, call: EditCall, reply: &Reply) {
        let answer =
            reply.result.as_ref().ok().and_then(|bytes| {
                bsr_shell_core::json::parse(&String::from_utf8_lossy(bytes)).ok()
            });
        let refusal = reply.result.as_ref().err().map(|failure| {
            (
                failure.status,
                String::from_utf8_lossy(&failure.body).into_owned(),
            )
        });
        match call {
            EditCall::Mutation { revision } => {
                let next = answer
                    .as_ref()
                    .is_some_and(|answer| is_next_revision(revision, answer));
                self.event(
                    "playlistEdit",
                    json!({"status": reply.status, "kept": next}),
                );
                if next {
                    self.playlist.remote.revision = revision.map(|r| r + 1.0);
                    self.playlist.mutating = false;
                    self.playlist_next_mutation();
                    return;
                }
                if let Some((status, body)) = &refusal {
                    self.playlist_flash(&save_error(*status, body), true);
                }
                self.playlist.reload_ends_mutation = true;
                self.playlist_reload();
            }
            EditCall::Vote { id, poll } => self.playlist_vote_in(id, poll, answer),
            EditCall::Ballot { vote, voted, count } => {
                self.playlist_ballot_in(vote, voted, count, answer, refusal)
            }
            EditCall::EndVote => self.playlist_end_in(refusal),
        }
    }

    /// A login or a logout: the open BeatLeader playlist's role is someone else's now.
    pub(super) fn playlist_login_changed(&mut self) {
        if self.playlist.active && self.playlist.remote.server_id.is_some() {
            self.playlist_reload();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::json;

    #[test]
    fn reads_the_playlists_own_fields() {
        let public: PlaylistInfo = json::parse(
            br#"{"id":5,"type":"maps","title":"Test sharing","isPublic":true,"revision":1,"role":"viewer","vote":null}"#,
        )
        .unwrap();
        let remote = RemoteInfo::of(&public);
        assert_eq!(remote.server_id, Some(5.0));
        assert_eq!(remote.revision, Some(1.0));
        assert_eq!(remote.role, Role::Viewer);
        assert!(remote.is_public && remote.vote.is_none());
        let voting: PlaylistInfo = json::parse(
            br#"{"id":777,"role":"owner","isPublic":false,"vote":{"id":3,"active":true,"endsAt":null,"endedAt":null}}"#,
        )
        .unwrap();
        let remote = RemoteInfo::of(&voting);
        assert_eq!(remote.role, Role::Owner);
        assert!(!remote.is_public);
        let vote = remote.vote.unwrap();
        assert_eq!(vote.id, 3);
        assert!(vote.is_running(0.0));
    }
}

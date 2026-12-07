//! A BeatLeader playlist's running vote: loaded when the playlist names one, polled while it runs, the viewer's picks,
//! the ballot, the owner's end.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::edit::Role;
use bsr_shell_library::playlist::vote::{
    ballot_error, ballot_message, end_error, pick_box, tally, time_text, toggle_pick, vote_box,
    vote_path, PickBox, Tally, Vote, VoteBox, VoteViewer, LOAD_FAILED, VOTE_ENDED,
};
use serde_json::json;

use super::playlist_edit::EditCall;
use super::App;
use crate::account::Method;

const POLL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct VoteState {
    vote: Option<Vote>,
    pub(super) picks: Vec<i64>,
    busy: bool,
    loading: Option<i64>,
    pub(super) polled_at: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct RowVote {
    pub option: i64,
    pub pick: Option<PickBox>,
    pub tally: Option<Tally>,
}

#[derive(Clone, Debug)]
pub struct VoteUi {
    pub vote_box: VoteBox,
    pub time: String,
    /// Per item.
    pub rows: Vec<Option<RowVote>>,
}

pub(super) fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

impl App {
    fn playlist_vote_path(&self, vote: i64, action: &str) -> Option<String> {
        let server = self.playlist.remote.server_id?;
        Some(vote_path(&self.playlist.id, server as i64, vote, action))
    }

    /// The playlist's vote loaded when it runs, closed when it doesn't.
    pub(super) fn playlist_sync_vote(&mut self) {
        let summary = self
            .playlist
            .remote
            .vote
            .clone()
            .filter(|vote| vote.is_running(now_ms()));
        let Some(summary) = summary else {
            self.playlist.vote = VoteState::default();
            return;
        };
        let shown = self.playlist.vote.vote.as_ref().map(|v| v.id);
        if shown != Some(summary.id) && self.playlist.vote.loading != Some(summary.id) {
            self.playlist.vote = VoteState {
                loading: Some(summary.id),
                ..Default::default()
            };
            if let Some(path) = self.playlist_vote_path(summary.id, "") {
                let call = EditCall::Vote {
                    id: summary.id,
                    poll: false,
                };
                self.playlist_call(Method::Get, &path, None, call);
            }
        }
    }

    pub(super) fn playlist_vote_in(&mut self, id: i64, poll: bool, answer: Option<Json>) {
        let state = &mut self.playlist.vote;
        if poll {
            if let (Some(answer), true) = (answer, state.vote.as_ref().is_some_and(|v| v.id == id))
            {
                state.vote = Some(Vote::from_json(&answer));
            }
            return;
        }
        if state.loading != Some(id) {
            return;
        }
        state.loading = None;
        let Some(answer) = answer else {
            return self.playlist_flash(LOAD_FAILED, true);
        };
        let vote = Vote::from_json(&answer);
        self.event(
            "playlistVote",
            json!({"id": vote.id, "running": vote.is_running(now_ms()), "options": vote.options.len()}),
        );
        let state = &mut self.playlist.vote;
        state.picks = vote.my_choices.clone();
        state.vote = Some(vote);
        state.polled_at = Some(Instant::now());
    }

    /// Each frame: a vote that stopped running closes (the playlist again); the tally every POLL.
    pub(super) fn playlist_vote_tick(&mut self) {
        let Some(vote) = &self.playlist.vote.vote else {
            return;
        };
        if !vote.is_running(now_ms()) {
            self.playlist.vote = VoteState::default();
            return self.playlist_reload();
        }
        let id = vote.id;
        let due = self
            .playlist
            .vote
            .polled_at
            .is_none_or(|at| at.elapsed() > POLL);
        if !(self.playlist.active && due) {
            return;
        }
        self.playlist.vote.polled_at = Some(Instant::now());
        if let Some(path) = self.playlist_vote_path(id, "") {
            self.playlist_call(Method::Get, &path, None, EditCall::Vote { id, poll: true });
        }
    }

    pub(super) fn playlist_vote_pick(&mut self, option: i64) {
        let logged_in = self.account_player().is_some();
        let state = &mut self.playlist.vote;
        let Some(vote) = &state.vote else { return };
        if state.busy || !vote.can_pick(logged_in, now_ms()) {
            return;
        }
        toggle_pick(&mut state.picks, option, vote.max_choices);
    }

    /// The picks as the viewer's ballot; none takes the vote back.
    pub(super) fn playlist_ballot(&mut self, picks: Vec<i64>) {
        let Some(vote) = &self.playlist.vote.vote else {
            return;
        };
        let (id, voted) = (vote.id, vote.has_voted());
        let Some(path) = self.playlist_vote_path(id, "/ballot") else {
            return;
        };
        self.playlist.vote.busy = true;
        let ids = picks.iter().map(|id| Json::Num(*id as f64)).collect();
        let body = Json::Obj(vec![("optionIds".into(), Json::Arr(ids))]);
        let call = EditCall::Ballot {
            vote: id,
            voted,
            count: picks.len(),
        };
        self.playlist_call(Method::Put, &path, Some(body), call);
    }

    pub(super) fn playlist_ballot_in(
        &mut self,
        vote: i64,
        voted: bool,
        count: usize,
        answer: Option<Json>,
        refusal: Option<(Option<u16>, String)>,
    ) {
        self.playlist.vote.busy = false;
        if let Some((status, body)) = refusal {
            return self.playlist_flash(&ballot_error(status, &body), true);
        }
        let state = &mut self.playlist.vote;
        if !state.vote.as_ref().is_some_and(|v| v.id == vote) {
            return;
        }
        if let Some(answer) = answer {
            let vote = Vote::from_json(&answer);
            state.picks = vote.my_choices.clone();
            state.vote = Some(vote);
        }
        self.playlist_flash(ballot_message(count, voted), false);
    }

    pub(super) fn playlist_end_vote(&mut self) {
        if self.playlist.remote.role != Role::Owner {
            return;
        }
        let Some(id) = self.playlist.vote.vote.as_ref().map(|v| v.id) else {
            return;
        };
        if let Some(path) = self.playlist_vote_path(id, "/end") {
            self.playlist_call(Method::Post, &path, None, EditCall::EndVote);
        }
    }

    pub(super) fn playlist_end_in(&mut self, refusal: Option<(Option<u16>, String)>) {
        if let Some((status, body)) = refusal {
            return self.playlist_flash(&end_error(status, &body), true);
        }
        self.playlist_flash(VOTE_ENDED, false);
        self.playlist.vote = VoteState::default();
        self.playlist_reload();
    }

    pub(super) fn playlist_vote_view(&self) -> Option<VoteUi> {
        let state = &self.playlist.vote;
        let vote = state.vote.as_ref()?;
        let now = now_ms();
        let role = self.playlist.remote.role;
        let viewer = VoteViewer {
            logged_in: self.account_player().is_some(),
            owner: role == Role::Owner,
            can_edit: role.can_edit(),
            maps: self.playlist.maps,
            busy: state.busy,
        };
        let rows = self
            .playlist
            .items
            .iter()
            .map(|item| {
                let option = vote.option_for(&item.id)?;
                Some(RowVote {
                    option: option.id,
                    pick: pick_box(vote, &state.picks, option, viewer.logged_in, now),
                    tally: tally(vote, option),
                })
            })
            .collect();
        Some(VoteUi {
            vote_box: vote_box(vote, &state.picks, viewer, now),
            time: time_text(vote, now),
            rows,
        })
    }
}

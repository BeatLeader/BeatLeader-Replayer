use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round};
use bsr_shell_core::sources::encode_component;

use crate::playlist_edit::{error_text, is_guid, plural};

pub const VOTES_FINAL: &str = "Votes are final";
pub const TAKE_BACK: &str = "Take back my vote";
pub const END_VOTE: &str = "End vote";
pub const END_VOTE_TITLE: &str = "End the vote now, its results stay";
pub const END_CONFIRM: &str = "End it now?";
pub const KEEP_IT: &str = "Keep it";
pub const LOAD_FAILED: &str = "Couldn't load the vote.";
pub const VOTE_ENDED: &str = "Vote ended. Its results are on the playlist page.";
const LOG_IN_TO_VOTE: &str = "Log in on BeatLeader to vote.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultsNote {
    Voted,
    Ended,
}

impl ResultsNote {
    fn from_name(name: &str) -> Option<ResultsNote> {
        match name {
            "voted" => Some(ResultsNote::Voted),
            "ended" => Some(ResultsNote::Ended),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            ResultsNote::Voted => "Results show once you vote.",
            ResultsNote::Ended => "Results show when the vote ends.",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoteOption {
    pub id: i64,
    pub item_id: i64,
    pub votes: Option<u64>,
}

/// A playlist's vote, or its summary in the playlist (id, active, endedAt, endsAt only).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vote {
    pub id: i64,
    pub question: String,
    pub active: bool,
    pub ended: bool,
    /// Unix seconds.
    pub ends_at: Option<f64>,
    pub max_choices: u32,
    pub allow_change: bool,
    pub voter_count: u64,
    pub results_visible: bool,
    pub results_note: Option<ResultsNote>,
    pub my_choices: Vec<i64>,
    pub options: Vec<VoteOption>,
}

fn number(value: Option<&Json>) -> Option<f64> {
    value.and_then(Json::as_f64)
}

fn whole(value: Option<&Json>) -> i64 {
    number(value).map_or(0, |n| n as i64)
}

fn truthy(value: Option<&Json>) -> bool {
    value.is_some_and(Json::truthy)
}

impl Vote {
    pub fn from_json(vote: &Json) -> Vote {
        let options = vote
            .get("options")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|option| VoteOption {
                id: whole(option.get("id")),
                item_id: whole(option.get("itemId")),
                votes: number(option.get("votes")).map(|n| n.max(0.0) as u64),
            })
            .collect();
        Vote {
            id: whole(vote.get("id")),
            question: vote
                .get("question")
                .filter(|q| q.truthy())
                .map(Json::to_js_string)
                .unwrap_or_default(),
            active: truthy(vote.get("active")),
            ended: truthy(vote.get("endedAt")),
            ends_at: number(vote.get("endsAt")).filter(|n| *n != 0.0 && !n.is_nan()),
            max_choices: number(vote.get("maxChoices")).map_or(0, |n| n.max(0.0) as u32),
            allow_change: truthy(vote.get("allowChange")),
            voter_count: number(vote.get("voterCount")).map_or(0, |n| n.max(0.0) as u64),
            results_visible: truthy(vote.get("resultsVisible")),
            results_note: vote
                .get("results")
                .and_then(Json::as_str)
                .and_then(ResultsNote::from_name),
            my_choices: vote
                .get("myChoices")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(|id| whole(Some(id)))
                .collect(),
            options,
        }
    }

    pub fn is_running(&self, now_ms: f64) -> bool {
        self.active && !self.ended && self.ends_at.is_none_or(|ends| ends * 1000.0 > now_ms)
    }

    pub fn has_voted(&self) -> bool {
        !self.my_choices.is_empty()
    }

    pub fn can_pick(&self, logged_in: bool, now_ms: f64) -> bool {
        logged_in && self.is_running(now_ms) && (!self.has_voted() || self.allow_change)
    }

    fn single(&self) -> bool {
        self.max_choices == 1
    }

    pub fn option_for(&self, item_id: &str) -> Option<&VoteOption> {
        self.options
            .iter()
            .find(|option| js_number(option.item_id as f64) == item_id)
    }
}

/// `playlist`: the id or guid it was opened by; `server_id`: its numeric id.
pub fn vote_path(playlist: &str, server_id: i64, vote_id: i64, action: &str) -> String {
    let guid = if is_guid(playlist) {
        format!("?guid={}", encode_component(&playlist.to_lowercase()))
    } else {
        String::new()
    };
    format!("/v2/playlist/{server_id}/votes/{vote_id}{action}{guid}")
}

pub fn time_left(ends_at: f64, now_ms: f64) -> String {
    let secs = js_round(ends_at - now_ms / 1000.0).max(0.0) + 0.0;
    let days = (secs / 86400.0).floor();
    let hours = ((secs % 86400.0) / 3600.0).floor();
    let minutes = ((secs % 3600.0) / 60.0).floor();
    if days > 0.0 {
        return if hours > 0.0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        };
    }
    if hours > 0.0 {
        return if minutes > 0.0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{hours}h")
        };
    }
    if minutes > 0.0 {
        return format!("{minutes}m");
    }
    format!("{secs}s")
}

/// The vote box's line as the page shows it at `now_ms`.
pub fn time_text(vote: &Vote, now_ms: f64) -> String {
    match vote.ends_at {
        Some(ends) => format!("Ends in {}", time_left(ends, now_ms)),
        None => "No time limit".into(),
    }
}

/// Picks in the order they were made; a single-choice vote swaps its pick.
pub fn toggle_pick(picks: &mut Vec<i64>, option: i64, max_choices: u32) {
    if let Some(at) = picks.iter().position(|id| *id == option) {
        picks.remove(at);
    } else if max_choices == 1 {
        picks.clear();
        picks.push(option);
    } else if (picks.len() as u64) < u64::from(max_choices) {
        picks.push(option);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VoteControl {
    Text(String),
    Submit { label: String, enabled: bool },
    TakeBack { enabled: bool },
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoteBox {
    pub question: String,
    pub picks: String,
    pub voters: String,
    pub votes_final: bool,
    pub controls: Vec<VoteControl>,
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VoteViewer {
    pub logged_in: bool,
    pub owner: bool,
    pub can_edit: bool,
    pub maps: bool,
    pub busy: bool,
}

pub fn vote_box(vote: &Vote, picks: &[i64], viewer: VoteViewer, now_ms: f64) -> VoteBox {
    let noun = if viewer.maps { "maps" } else { "replays" };
    let question = if vote.question.is_empty() {
        format!("Vote for your favorite {noun}")
    } else {
        vote.question.clone()
    };
    let picks_text = if vote.single() {
        "One pick".to_owned()
    } else {
        format!("Up to {} picks", vote.max_choices)
    };
    let mut controls = Vec::new();
    let voted = vote.has_voted();
    if !viewer.logged_in {
        controls.push(VoteControl::Text(LOG_IN_TO_VOTE.into()));
    } else if vote.can_pick(viewer.logged_in, now_ms) {
        let changed = picks.len() != vote.my_choices.len()
            || picks.iter().any(|id| !vote.my_choices.contains(id));
        let count = if vote.max_choices > 1 {
            format!(" ({}/{})", picks.len(), vote.max_choices)
        } else {
            String::new()
        };
        let label = if voted {
            "Change vote".to_owned()
        } else {
            format!("Submit vote{count}")
        };
        controls.push(VoteControl::Submit {
            label,
            enabled: !viewer.busy && changed && !picks.is_empty(),
        });
        if voted {
            controls.push(VoteControl::TakeBack {
                enabled: !viewer.busy,
            });
        } else {
            let how_many = if vote.single() {
                "one".to_owned()
            } else {
                format!("up to {}", vote.max_choices)
            };
            controls.push(VoteControl::Text(format!("Pick {how_many} below.")));
        }
    } else if voted {
        controls.push(VoteControl::Text("Your vote is in.".into()));
    }
    if viewer.owner {
        controls.push(VoteControl::End);
    }
    let mut notes = Vec::new();
    if let (false, Some(note)) = (vote.results_visible, vote.results_note) {
        notes.push(note.text().to_owned());
    }
    if viewer.can_edit {
        notes.push(format!("The {noun} can't change while the vote runs."));
    }
    VoteBox {
        question,
        picks: picks_text,
        voters: plural(vote.voter_count, "voter"),
        votes_final: !vote.allow_change,
        controls,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickBox {
    pub on: bool,
    pub single: bool,
    pub ghost: bool,
    pub enabled: bool,
    pub title: String,
}

/// A row's pick box: only while the vote runs, for a logged-in viewer.
pub fn pick_box(
    vote: &Vote,
    picks: &[i64],
    option: &VoteOption,
    logged_in: bool,
    now_ms: f64,
) -> Option<PickBox> {
    if !(logged_in && vote.is_running(now_ms)) {
        return None;
    }
    let on = picks.contains(&option.id);
    let single = vote.single();
    let full = !single && picks.len() as u64 >= u64::from(vote.max_choices);
    let can_pick = vote.can_pick(logged_in, now_ms);
    let title = if !can_pick {
        if on { "Your pick" } else { "" }.to_owned()
    } else if on {
        "Unpick".to_owned()
    } else if full {
        format!("You picked {} already", vote.max_choices)
    } else {
        "Pick".to_owned()
    };
    Some(PickBox {
        on,
        single,
        ghost: !can_pick && !on,
        enabled: can_pick && !(full && !on),
        title,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tally {
    pub votes: u64,
    pub percent: f64,
    pub title: String,
}

pub fn tally(vote: &Vote, option: &VoteOption) -> Option<Tally> {
    let votes = option.votes.filter(|_| vote.results_visible)?;
    let percent = if vote.voter_count > 0 {
        js_round(votes as f64 / vote.voter_count as f64 * 100.0)
    } else {
        0.0
    };
    Some(Tally {
        votes,
        percent,
        title: format!("{}, {percent}% of voters", plural(votes, "vote")),
    })
}

pub fn ballot_message(option_count: usize, voted_before: bool) -> &'static str {
    match (option_count, voted_before) {
        (0, _) => "Vote taken back.",
        (_, true) => "Vote changed.",
        (_, false) => "Vote counted.",
    }
}

pub fn ballot_error(status: Option<u16>, body: &str) -> String {
    if status == Some(401) {
        return LOG_IN_TO_VOTE.into();
    }
    error_text(status, body, "Couldn't send the vote.")
}

pub fn end_error(status: Option<u16>, body: &str) -> String {
    error_text(status, body, "Couldn't end the vote.")
}

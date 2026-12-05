//! The poll / quiz card (PROTOCOL 2.3, 2.4): its options with their counts, the viewer's vote, the moderators' actions;
//! for a quiz the answer once revealed, the first right guessers, the viewer's result and the leaderboard.

use std::cmp::Ordering;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round};
use bsr_shell_live::chat::texts::{quiz_phase, QuizPhase};
use bsr_shell_live::chat::You;
use bsr_shell_live::view::clock_text;

use crate::app::App;

const WINNERS_SHOWN: usize = 5;

#[derive(Clone, Debug)]
pub(crate) struct PollOption {
    pub(crate) id: Json,
    /// The option's own words.
    pub(crate) label: String,
    pub(crate) text: String,
    pub(crate) count: String,
    pub(crate) fill: f32,
    pub(crate) mine: bool,
    pub(crate) win: bool,
    pub(crate) right: bool,
    pub(crate) wrong: bool,
    pub(crate) enabled: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct BoardRow {
    pub(crate) rank: String,
    pub(crate) name: String,
    pub(crate) what: String,
    pub(crate) me: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Board {
    /// None: loading.
    pub(crate) rows: Option<Vec<BoardRow>>,
    pub(crate) you: Option<String>,
    pub(crate) reset: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct PollCard {
    pub(crate) id: Json,
    pub(crate) quiz: bool,
    pub(crate) question: String,
    pub(crate) sub: String,
    pub(crate) options: Vec<PollOption>,
    pub(crate) foot: String,
    /// The collapsed card's one line.
    pub(crate) line: String,
    pub(crate) winners: Option<String>,
    /// The viewer's result once revealed, and whether right.
    pub(crate) result: Option<(String, bool)>,
    pub(crate) end_now: bool,
    pub(crate) close_voting: bool,
    pub(crate) reveal: bool,
    pub(crate) cancel: bool,
    /// The leaderboard's link ("Leaderboard" / "Hide the leaderboard").
    pub(crate) board_link: Option<&'static str>,
    pub(crate) board: Option<Board>,
}

fn text(v: &Json, k: &str) -> String {
    v.get(k).map_or("undefined".into(), Json::to_js_string)
}

fn plural(n: f64, one: &str, many: &str) -> String {
    format!("{} {}", js_number(n), if n == 1.0 { one } else { many })
}

/// `n point(s)`.
fn points(n: &Json) -> String {
    let n = n.as_f64().unwrap_or(f64::NAN);
    format!("{} point{}", js_number(n), if n == 1.0 { "" } else { "s" })
}

impl App {
    pub(super) fn live_poll_card(&self) -> Option<PollCard> {
        let live = self.live.as_ref()?;
        let chat = &live.chat;
        let model = &chat.model;
        let p = model.poll.as_ref()?;
        let you = model.you.as_ref();
        let moderator = you.is_some_and(You::can_moderate);
        let quiz = p.get("kind").and_then(Json::as_str) == Some("quiz");
        let phase = quiz_phase(Some(p));
        let status = p.get("status").and_then(Json::as_str).unwrap_or("");
        let active = status == "active";
        let voting = phase == QuizPhase::Voting;
        let total = p.get("totalVotes").and_then(Json::as_f64).unwrap_or(0.0);
        let my_vote = p.get("myVote").filter(|v| **v != Json::Null);
        let voted = p.get("myVote") != Some(&Json::Null);
        let can_vote = you.is_some_and(|y| y.id.is_some() && !y.banned) && !voted;
        let empty = Vec::new();
        let opts = p.get("options").and_then(Json::as_array).unwrap_or(&empty);
        let left =
            clock_text(p.get("endsAt").and_then(Json::as_f64).unwrap_or(0.0) - live.server_now());
        let id = p.get("id").cloned().unwrap_or(Json::Null);
        let find =
            |want: Option<&Json>| opts.iter().find(|o| want.is_some() && o.get("id") == want);
        let mine_option = find(my_vote);
        if !quiz {
            let options = opts
                .iter()
                .map(|o| {
                    let votes = o.get("votes").and_then(Json::as_f64).unwrap_or(f64::NAN);
                    let pct = if total != 0.0 {
                        js_round(100.0 * votes / total)
                    } else {
                        0.0
                    };
                    let mine = my_vote.is_some() && o.get("id") == my_vote;
                    let win = !active && o.get("id").is_some() && o.get("id") == p.get("winner");
                    PollOption {
                        id: o.get("id").cloned().unwrap_or(Json::Null),
                        label: text(o, "text"),
                        text: format!(
                            "{}{}{}",
                            text(o, "text"),
                            if mine { " ✓" } else { "" },
                            if win { " \u{1F3C6}" } else { "" }
                        ),
                        count: format!("{} · {}%", text(o, "votes"), js_number(pct)),
                        fill: (pct / 100.0) as f32,
                        mine,
                        win,
                        right: false,
                        wrong: false,
                        enabled: active && can_vote,
                    }
                })
                .collect();
            let votes = |o: &Json| o.get("votes").and_then(Json::as_f64).unwrap_or(f64::NAN);
            let lead = opts.iter().fold(None::<&Json>, |a, o| match a {
                Some(a) if votes(o).partial_cmp(&votes(a)) != Some(Ordering::Greater) => Some(a),
                _ => Some(o),
            });
            let winner = p.get("winner").filter(|w| **w != Json::Null);
            let line = if let Some(mine) = mine_option {
                format!("You voted {}", text(mine, "text"))
            } else if !active && winner.is_some() {
                format!(
                    "Winner: {}",
                    find(winner).map_or("undefined".into(), |o| text(o, "text"))
                )
            } else if let (Some(lead), true) = (lead, total != 0.0) {
                format!(
                    "Leading: {} · {} votes",
                    text(lead, "text"),
                    js_number(total)
                )
            } else if active {
                "Tap to vote".into()
            } else {
                format!("{} votes", js_number(total))
            };
            let foot = format!(
                "{}{}",
                plural(total, "vote", "votes"),
                if !active {
                    ""
                } else if voted {
                    " · your vote is final"
                } else if you.and_then(|y| y.id.as_ref()).is_some() {
                    ""
                } else {
                    " · log in to vote"
                }
            );
            return Some(PollCard {
                id,
                quiz,
                question: text(p, "question"),
                sub: if active {
                    format!("{left} left")
                } else if status == "cancelled" {
                    "Cancelled".into()
                } else {
                    "Ended".into()
                },
                options,
                foot,
                line,
                winners: None,
                result: None,
                end_now: active && moderator,
                close_voting: false,
                reveal: false,
                cancel: active && moderator,
                board_link: None,
                board: None,
            });
        }
        let result = model.quiz_result_of(&id);
        let correct = p.get("correct");
        let right_option = (phase == QuizPhase::Revealed)
            .then(|| find(correct))
            .flatten();
        let result_line = (phase == QuizPhase::Revealed)
            .then(|| match result {
                Some(r) => {
                    let got = r.get("correct").is_some_and(Json::truthy);
                    let rank = text(r, "rank");
                    let pts = points(r.get("points").unwrap_or(&Json::Null));
                    Some(if got {
                        (format!("You got it! {pts} · #{rank}"), true)
                    } else {
                        (format!("Not this time · {pts} · #{rank}"), false)
                    })
                }
                None => my_vote.map(|v| {
                    let got = Some(v) == correct;
                    (
                        if got { "You got it!" } else { "Not this time." }.to_owned(),
                        got,
                    )
                }),
            })
            .flatten();
        let counts = !(voting && p.get("hideVotes").is_some_and(Json::truthy))
            && phase != QuizPhase::Cancelled;
        let options = opts
            .iter()
            .map(|o| {
                let votes = o.get("votes").and_then(Json::as_f64);
                let pct = match votes {
                    Some(v) if counts && total != 0.0 => js_round(100.0 * v / total),
                    _ => 0.0,
                };
                let mine = my_vote.is_some() && o.get("id") == my_vote;
                let right = phase == QuizPhase::Revealed && o.get("id") == correct;
                PollOption {
                    id: o.get("id").cloned().unwrap_or(Json::Null),
                    label: text(o, "text"),
                    text: format!(
                        "{}{}{}",
                        if right { "✓ " } else { "" },
                        text(o, "text"),
                        if mine { " · your guess" } else { "" }
                    ),
                    count: match votes.filter(|_| counts) {
                        Some(v) => format!("{} · {}%", js_number(v), js_number(pct)),
                        None => String::new(),
                    },
                    fill: if counts { (pct / 100.0) as f32 } else { 0.0 },
                    mine,
                    win: false,
                    right,
                    wrong: phase == QuizPhase::Revealed && mine && !right,
                    enabled: voting && can_vote,
                }
            })
            .collect();
        let line = match phase {
            QuizPhase::Revealed => format!(
                "Answer: {}{}",
                right_option.map_or("?".into(), |o| text(o, "text")),
                result_line
                    .as_ref()
                    .map_or(String::new(), |(r, _)| format!(" · {r}"))
            ),
            _ => match mine_option {
                Some(mine) => format!("Your guess: {}", text(mine, "text")),
                None if voting => "Tap to guess".into(),
                None => format!("{} guesses", js_number(total)),
            },
        };
        let guesses = plural(total, "guess", "guesses");
        let foot = match phase {
            QuizPhase::Voting => format!(
                "{guesses}{}{}",
                if p.get("hideVotes").is_some_and(Json::truthy) {
                    " · the votes show when voting closes"
                } else {
                    ""
                },
                if my_vote.is_some() {
                    " · your guess is final"
                } else if you.and_then(|y| y.id.as_ref()).is_some() {
                    ""
                } else {
                    " · log in to guess"
                }
            ),
            QuizPhase::Closed => format!("{guesses} · waiting for the answer"),
            QuizPhase::Revealed => format!(
                "{} of {} got it",
                js_number(p.get("correctVotes").and_then(Json::as_f64).unwrap_or(0.0)),
                js_number(total)
            ),
            _ => "This quiz was cancelled.".into(),
        };
        let winners = (phase == QuizPhase::Revealed)
            .then(|| p.get("winners").and_then(Json::as_array))
            .flatten()
            .filter(|w| !w.is_empty())
            .map(|w| {
                let names: Vec<String> = w
                    .iter()
                    .take(WINNERS_SHOWN)
                    .map(|u| text(u, "name"))
                    .collect();
                let more = if w.len() > WINNERS_SHOWN {
                    format!(" +{}", w.len() - WINNERS_SHOWN)
                } else {
                    String::new()
                };
                format!("{}{more}", names.join(", "))
            });
        let open = moderator && matches!(phase, QuizPhase::Voting | QuizPhase::Closed);
        Some(PollCard {
            id,
            quiz,
            question: text(p, "question"),
            sub: match phase {
                QuizPhase::Voting => format!("{left} left"),
                QuizPhase::Closed => "Voting closed".into(),
                QuizPhase::Revealed => "Answer".into(),
                _ => "Cancelled".into(),
            },
            options,
            foot,
            line,
            winners,
            result: result_line,
            end_now: false,
            close_voting: open && voting,
            reveal: open,
            cancel: open,
            board_link: (!chat.board_refused).then_some(if chat.show_board {
                "Hide the leaderboard"
            } else {
                "Leaderboard"
            }),
            board: chat.show_board.then(|| self.live_board(you)),
        })
    }

    fn live_board(&self, you: Option<&You>) -> Board {
        let model = &self.live.as_ref().unwrap().chat.model;
        let you_id = you.and_then(|y| y.id.as_deref());
        let is_me = |e: &Json| {
            you.is_some()
                && e.get("user")
                    .filter(|u| u.truthy())
                    .and_then(|u| u.get("id"))
                    .and_then(Json::as_str)
                    .is_some_and(|id| Some(id) == you_id)
        };
        let reset = you.is_some_and(You::can_edit_about);
        let Some(lb) = model.leaderboard.as_ref() else {
            return Board {
                rows: None,
                you: None,
                reset,
            };
        };
        let entries = lb.get("entries").and_then(Json::as_array).unwrap_or(&[]);
        let rows = entries
            .iter()
            .enumerate()
            .map(|(k, e)| BoardRow {
                rank: (k + 1).to_string(),
                name: e
                    .get("user")
                    .filter(|u| u.truthy())
                    .map_or("?".into(), |u| text(u, "name")),
                what: format!(
                    "{} pt · {}/{}",
                    text(e, "points"),
                    text(e, "correct"),
                    text(e, "answered")
                ),
                me: is_me(e),
            })
            .collect();
        let mine = lb.get("you").filter(|y| y.truthy());
        Board {
            rows: Some(rows),
            you: mine
                .filter(|_| !entries.iter().any(is_me))
                .map(|y| format!("You: #{} · {} pt", text(y, "rank"), text(y, "points"))),
            reset,
        }
    }
}

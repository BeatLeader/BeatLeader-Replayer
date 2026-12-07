//! The poll / quiz card (PROTOCOL 2.3, 2.4), the quiz leaderboard, a vote, the poll form's fields.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::number::{js_number, js_round, js_string_to_number, js_trim};

use super::{ChannelCommand, PanelState};
use crate::chat::message::list;
use crate::chat::texts::{quiz_phase, QuizPhase};
use crate::chat::{ChatModel, You};
use crate::js::{dom_text, greater, present, strict_eq, to_number, truthy};
use crate::view::clock_text;

const WINNERS_SHOWN: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct PollOption {
    pub id: Json,
    pub text: String,
    /// "votes · pct%" ("" while a quiz hides them).
    pub count: String,
    /// The bar's width in %.
    pub fill: f64,
    pub mine: bool,
    pub win: bool,
    pub right: bool,
    pub wrong: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoardRow {
    pub rank: String,
    pub name: String,
    pub what: String,
    pub me: bool,
}

/// The quiz leaderboard.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardView {
    /// None: loading.
    pub rows: Option<Vec<BoardRow>>,
    /// The viewer's place when not among the rows.
    pub you: Option<String>,
    pub reset: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PollView {
    pub id: Json,
    pub quiz: bool,
    pub question: String,
    /// The head's time left or state, with the collapse arrow.
    pub sub: String,
    pub collapsed: bool,
    /// The collapsed card's one line.
    pub line: Option<String>,
    pub options: Vec<PollOption>,
    pub foot: String,
    /// A revealed quiz's first right guessers.
    pub winners: Option<String>,
    /// The viewer's result once revealed, and whether right.
    pub result: Option<(String, bool)>,
    pub end_now: bool,
    pub close_voting: bool,
    pub reveal: bool,
    pub cancel: bool,
    /// The leaderboard's link (a quiz).
    pub board_link: Option<&'static str>,
    pub board: Option<BoardView>,
}

impl PollView {
    /// The card's head, nothing else yet.
    fn head(card: &Card, question: String, sub: &str) -> PollView {
        PollView {
            id: card.poll.get("id").cloned().unwrap_or(Json::Null),
            quiz: card.quiz,
            question,
            sub: format!("{sub}{}", card.arrow),
            collapsed: card.state.poll_collapsed,
            line: None,
            options: Vec::new(),
            foot: String::new(),
            winners: None,
            result: None,
            end_now: false,
            close_voting: false,
            reveal: false,
            cancel: false,
            board_link: None,
            board: None,
        }
    }
}

/// "1 vote", "2 votes".
fn count_text(total: &Json, one: &str, many: &str) -> String {
    let noun = if *total == Json::Num(1.0) { one } else { many };
    format!("{}{noun}", total.to_js_string())
}

fn find_option<'a>(options: &'a [Json], id: Option<&Json>) -> Option<&'a Json> {
    options
        .iter()
        .find(|option| strict_eq(option.get("id"), id))
}

fn percent(votes: f64, total: &Json) -> f64 {
    if total.truthy() {
        js_round(100.0 * votes / to_number(Some(total)))
    } else {
        0.0
    }
}

/// What a poll's and a quiz's card read.
struct Card<'a> {
    model: &'a ChatModel,
    state: &'a PanelState,
    poll: &'a Json,
    quiz: bool,
    status: Option<&'a str>,
    options: &'a [Json],
    total: Json,
    my_vote: Option<&'a Json>,
    /// The option the viewer voted for.
    mine: Option<&'a Json>,
    voted: bool,
    logged_in: bool,
    can_vote: bool,
    moderator: bool,
    time_left: String,
    /// The collapse arrow.
    arrow: &'static str,
}

/// `server_now` for the time left.
pub fn poll_view(model: &ChatModel, state: &PanelState, server_now: f64) -> Option<PollView> {
    let poll = model.poll.as_ref().filter(|poll| poll.truthy())?;
    let me = model.you_raw.as_ref();
    let options = list(poll, "options");
    let my_vote = poll.get("myVote");
    let logged_in = truthy(present(me, "id"));
    let ends = present(Some(poll), "endsAt").map_or(0.0, |ends| to_number(Some(ends)));
    let card = Card {
        model,
        state,
        poll,
        quiz: poll.get("kind").and_then(Json::as_str) == Some("quiz"),
        status: poll.get("status").and_then(Json::as_str),
        options,
        total: present(Some(poll), "totalVotes")
            .cloned()
            .unwrap_or(Json::Num(0.0)),
        my_vote,
        mine: find_option(options, my_vote),
        voted: my_vote != Some(&Json::Null),
        logged_in,
        can_vote: logged_in && !truthy(me.and_then(|me| me.get("banned"))),
        moderator: model.you.as_ref().is_some_and(You::can_moderate),
        time_left: format!("{} left", clock_text(ends - server_now)),
        arrow: if state.poll_collapsed { " ▾" } else { " ▴" },
    };
    Some(if card.quiz {
        quiz_view(&card)
    } else {
        plain_poll_view(&card)
    })
}

fn plain_poll_view(card: &Card) -> PollView {
    let (poll, options, total, my_vote) = (card.poll, card.options, &card.total, card.my_vote);
    let active = card.status == Some("active");
    let sub = if active {
        card.time_left.clone()
    } else if card.status == Some("cancelled") {
        "Cancelled".into()
    } else {
        "Ended".into()
    };
    let mut view = PollView::head(card, dom_text(poll.get("question")), &sub);
    if card.state.poll_collapsed {
        let lead = options
            .iter()
            .fold(None::<&Json>, |lead, option| match lead {
                Some(lead) if !greater(option.get("votes"), lead.get("votes")) => Some(lead),
                _ => Some(option),
            });
        let winner = poll.get("winner").filter(|winner| **winner != Json::Null);
        view.line = Some(if let Some(mine) = card.mine {
            format!("You voted {}", js_text(mine.get("text")))
        } else if let (false, Some(winner)) = (active, winner) {
            format!(
                "Winner: {}",
                js_text(find_option(options, Some(winner)).and_then(|option| option.get("text")))
            )
        } else if let (Some(lead), true) = (lead, total.truthy()) {
            format!(
                "Leading: {} · {} votes",
                js_text(lead.get("text")),
                total.to_js_string()
            )
        } else if active {
            "Tap to vote".into()
        } else {
            format!("{} votes", total.to_js_string())
        });
        return view;
    }
    view.options = options
        .iter()
        .map(|option| {
            let share = percent(to_number(option.get("votes")), total);
            let mine = strict_eq(my_vote, option.get("id"));
            let win = !active && strict_eq(poll.get("winner"), option.get("id"));
            PollOption {
                id: option.get("id").cloned().unwrap_or(Json::Null),
                text: format!(
                    "{}{}{}",
                    js_text(option.get("text")),
                    if mine { " ✓" } else { "" },
                    if win { " \u{1F3C6}" } else { "" }
                ),
                count: format!("{} · {}%", js_text(option.get("votes")), js_number(share)),
                fill: share,
                mine,
                win,
                right: false,
                wrong: false,
                enabled: active && !card.voted && card.can_vote,
            }
        })
        .collect();
    let state_text = if !active {
        ""
    } else if card.voted {
        " · your vote is final"
    } else if card.logged_in {
        ""
    } else {
        " · log in to vote"
    };
    view.foot = format!("{}{state_text}", count_text(total, " vote", " votes"));
    view.end_now = active && card.moderator;
    view.cancel = active && card.moderator;
    view
}

fn quiz_view(card: &Card) -> PollView {
    let (model, state, poll, options) = (card.model, card.state, card.poll, card.options);
    let (total, my_vote) = (&card.total, card.my_vote);
    let phase = quiz_phase(Some(poll));
    let voting = phase == QuizPhase::Voting;
    let revealed = phase == QuizPhase::Revealed;
    let correct = poll.get("correct");
    let result = model.quiz_result_of(poll.get("id").unwrap_or(&Json::Null));
    let guessed = my_vote.is_some_and(|vote| *vote != Json::Null);
    let result_line = revealed
        .then(|| match result {
            Some(result) => {
                let points = result.get("points");
                let points_text = format!(
                    "{} point{}",
                    js_text(points),
                    if points == Some(&Json::Num(1.0)) {
                        ""
                    } else {
                        "s"
                    }
                );
                let rank = js_text(result.get("rank"));
                Some(if truthy(result.get("correct")) {
                    format!("You got it! {points_text} · #{rank}")
                } else {
                    format!("Not this time · {points_text} · #{rank}")
                })
            }
            None if guessed => Some(
                if strict_eq(my_vote, correct) {
                    "You got it!"
                } else {
                    "Not this time."
                }
                .into(),
            ),
            None => None,
        })
        .flatten();
    let sub = match phase {
        QuizPhase::Voting => card.time_left.clone(),
        QuizPhase::Closed => "Voting closed".into(),
        QuizPhase::Revealed => "Answer".into(),
        _ => "Cancelled".into(),
    };
    let mut view = PollView::head(card, js_text(poll.get("question")), &sub);
    if state.poll_collapsed {
        let right = revealed.then(|| find_option(options, correct)).flatten();
        view.line = Some(if revealed {
            format!(
                "Answer: {}{}",
                right.map_or_else(|| "?".into(), |option| js_text(option.get("text"))),
                result_line
                    .as_ref()
                    .map_or_else(String::new, |line| format!(" · {line}"))
            )
        } else if let Some(mine) = card.mine {
            format!("Your guess: {}", js_text(mine.get("text")))
        } else if voting {
            "Tap to guess".into()
        } else {
            format!("{} guesses", total.to_js_string())
        });
        return view;
    }
    let counts = !(voting && truthy(poll.get("hideVotes"))) && phase != QuizPhase::Cancelled;
    view.options = options
        .iter()
        .map(|option| {
            let votes = option.get("votes").and_then(Json::as_f64);
            let share = match votes {
                Some(votes) if counts => percent(votes, total),
                _ => 0.0,
            };
            let mine = strict_eq(my_vote, option.get("id"));
            let right = revealed && strict_eq(correct, option.get("id"));
            PollOption {
                id: option.get("id").cloned().unwrap_or(Json::Null),
                text: format!(
                    "{}{}{}",
                    if right { "✓ " } else { "" },
                    js_text(option.get("text")),
                    if mine { " · your guess" } else { "" }
                ),
                count: match votes {
                    Some(votes) if counts => {
                        format!("{} · {}%", js_number(votes), js_number(share))
                    }
                    _ => String::new(),
                },
                fill: if counts { share } else { 0.0 },
                mine,
                win: false,
                right,
                wrong: revealed && mine && !right,
                enabled: voting && !card.voted && card.can_vote,
            }
        })
        .collect();
    let guesses = count_text(total, " guess", " guesses");
    view.foot = match phase {
        QuizPhase::Voting => format!(
            "{guesses}{}{}",
            if truthy(poll.get("hideVotes")) {
                " · the votes show when voting closes"
            } else {
                ""
            },
            if guessed {
                " · your guess is final"
            } else if card.logged_in {
                ""
            } else {
                " · log in to guess"
            }
        ),
        QuizPhase::Closed => format!("{guesses} · waiting for the answer"),
        QuizPhase::Revealed => format!(
            "{} of {} got it",
            present(Some(poll), "correctVotes").map_or_else(|| "0".into(), Json::to_js_string),
            total.to_js_string()
        ),
        _ => "This quiz was cancelled.".into(),
    };
    if revealed {
        let winners = present(Some(poll), "winners")
            .and_then(Json::as_array)
            .unwrap_or(&[]);
        if !winners.is_empty() {
            let names: Vec<String> = winners
                .iter()
                .take(WINNERS_SHOWN)
                .map(|winner| match winner.get("name") {
                    None | Some(Json::Null) => String::new(),
                    Some(name) => name.to_js_string(),
                })
                .collect();
            let more = winners
                .len()
                .checked_sub(WINNERS_SHOWN)
                .filter(|more| *more > 0)
                .map_or_else(String::new, |more| format!(" +{more}"));
            view.winners = Some(format!("{}{more}", names.join(", ")));
        }
        view.result = result_line.map(|line| {
            let right = match result {
                Some(result) => truthy(result.get("correct")),
                None => strict_eq(my_vote, correct),
            };
            (line, right)
        });
    }
    let open = card.moderator && matches!(phase, QuizPhase::Voting | QuizPhase::Closed);
    view.close_voting = open && voting;
    view.reveal = open;
    view.cancel = open;
    view.board_link = (!state.board_refused).then_some(if state.show_board {
        "Hide the leaderboard"
    } else {
        "Leaderboard"
    });
    view.board = state.show_board.then(|| board_view(model));
    view
}

/// The quiz's reveal menu: each option's id and text.
pub fn reveal_options(model: &ChatModel) -> Vec<(Json, String)> {
    let Some(poll) = model.poll.as_ref() else {
        return Vec::new();
    };
    list(poll, "options")
        .iter()
        .map(|option| {
            (
                option.get("id").cloned().unwrap_or(Json::Null),
                dom_text(option.get("text")),
            )
        })
        .collect()
}

fn board_view(model: &ChatModel) -> BoardView {
    let me = model.you_raw.as_ref();
    let is_me = |entry: &Json| {
        me.is_some()
            && present(Some(entry), "user")
                .is_some_and(|user| strict_eq(user.get("id"), me.and_then(|me| me.get("id"))))
    };
    let reset = model.you.as_ref().is_some_and(You::can_edit_about);
    let Some(leaderboard) = model.leaderboard.as_ref() else {
        return BoardView {
            rows: None,
            you: None,
            reset,
        };
    };
    let entries = list(leaderboard, "entries");
    let rows = entries
        .iter()
        .enumerate()
        .map(|(k, entry)| BoardRow {
            rank: (k + 1).to_string(),
            name: present(Some(entry), "user")
                .map_or_else(|| "?".into(), |user| dom_text(user.get("name"))),
            what: format!(
                "{} pt · {}/{}",
                js_text(entry.get("points")),
                js_text(entry.get("correct")),
                js_text(entry.get("answered"))
            ),
            me: is_me(entry),
        })
        .collect();
    let you = present(Some(leaderboard), "you")
        .filter(|_| !entries.iter().any(is_me))
        .map(|you| {
            format!(
                "You: #{} · {} pt",
                js_text(you.get("rank")),
                js_text(you.get("points"))
            )
        });
    BoardView {
        rows: Some(rows),
        you,
        reset,
    }
}

/// A vote for `option` of the poll that runs; None: the viewer can't (no poll, it ended, voted already).
pub fn vote_command(model: &ChatModel, option: &Json) -> Option<ChannelCommand> {
    let poll = model.poll.as_ref().filter(|poll| poll.truthy())?;
    let active = poll.get("status").and_then(Json::as_str) == Some("active");
    if !active || poll.get("myVote") != Some(&Json::Null) {
        return None;
    }
    Some(ChannelCommand::new(
        "vote",
        vec![
            ("pollId", poll.get("id").cloned()),
            ("option", Some(option.clone())),
        ],
    ))
}

/// The poll form as filled in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PollForm {
    pub quiz: bool,
    pub question: String,
    /// Each option's text and whether it is the right answer.
    pub options: Vec<(String, bool)>,
    pub duration: String,
    pub hide_votes: bool,
    /// s after voting closes, -1 by hand.
    pub reveal: String,
}

/// createPoll's fields: PROTOCOL 2.4's automatic reveal (revealAt, server ms) needs the answer.
pub fn poll_fields(form: &PollForm, server_now: f64) -> Vec<(String, Json)> {
    let filled: Vec<&(String, bool)> = form
        .options
        .iter()
        .filter(|(text, _)| !js_trim(text).is_empty())
        .collect();
    let duration = js_string_to_number(&form.duration);
    let mut fields = vec![
        ("question".to_owned(), Json::str(js_trim(&form.question))),
        (
            "options".to_owned(),
            Json::Arr(
                filled
                    .iter()
                    .map(|(text, _)| Json::str(js_trim(text)))
                    .collect(),
            ),
        ),
        ("duration".to_owned(), Json::Num(duration)),
    ];
    if form.quiz {
        let pick = filled.iter().position(|(_, right)| *right);
        fields.push(("kind".into(), Json::str("quiz")));
        fields.push(("hideVotes".into(), Json::Bool(form.hide_votes)));
        if let Some(pick) = pick {
            fields.push(("correct".into(), Json::Num(pick as f64)));
            let after = js_string_to_number(&form.reveal);
            if after >= 0.0 {
                fields.push((
                    "revealAt".into(),
                    Json::Num(js_round(server_now + (duration + after) * 1000.0)),
                ));
            }
        }
    }
    fields
}

//! The playlist's vote (its box, the rows' pick boxes and tallies, the picks, its requests and their answers): every
//! expectation from node running web/playlist.js's own code (its render functions on a minimal DOM, its requests
//! answered by a stub) with Date.now() at NOW.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::playlist::vote::{
    ballot_error, ballot_message, end_error, pick_box, tally, time_left, time_text, toggle_pick,
    vote_box, vote_path, Vote, VoteControl, VoteViewer, END_CONFIRM, END_VOTE, KEEP_IT,
    LOAD_FAILED, VOTE_ENDED,
};

const NOW: f64 = 1765000000000.0;

enum Control {
    Text(&'static str),
    Submit(&'static str, bool),
    TakeBack(bool),
    End,
}
use Control::{End, Submit, TakeBack, Text};

type PickWant = Option<(bool, bool, bool, bool, &'static str)>;
type TallyWant = Option<(u64, f64, &'static str)>;
type Picks = &'static [i64];
type Toggle = (&'static str, Picks, Picks, &'static [Picks]);

struct Case {
    vote: &'static str,
    picks: &'static [i64],
    viewer: &'static str,
    question: &'static str,
    meta: &'static [&'static str],
    controls: &'static [Control],
    note: Option<&'static str>,
    rows: &'static [(PickWant, TallyWant)],
}

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

fn vote(name: &str) -> Vote {
    let text = VOTES.iter().find(|v| v.0 == name).unwrap().1;
    Vote::from_json(&parse(text))
}

fn viewer(name: &str) -> VoteViewer {
    let (owner, can_edit, maps) = match name {
        "owner" => (true, true, false),
        "editorMaps" => (false, true, true),
        _ => (false, false, false),
    };
    VoteViewer {
        logged_in: name != "out",
        owner,
        can_edit,
        maps,
        busy: name == "busy",
    }
}

fn same_control(got: &VoteControl, want: &Control) -> bool {
    match (got, want) {
        (VoteControl::Text(a), Text(b)) => a == b,
        (VoteControl::Submit { label, enabled }, Submit(l, e)) => label == l && enabled == e,
        (VoteControl::TakeBack { enabled }, TakeBack(e)) => enabled == e,
        (VoteControl::End, End) => true,
        _ => false,
    }
}

#[test]
fn time_left_as_the_page() {
    for (delta, want) in TIME_LEFT {
        assert_eq!(time_left(NOW / 1000.0 + delta, NOW), *want, "{delta}");
    }
}

#[test]
fn running_as_the_page() {
    for (name, want) in RUNNING {
        assert_eq!(vote(name).is_running(NOW), *want, "{name}");
    }
    for (text, want) in RUNNING_SUMMARIES {
        assert_eq!(
            Vote::from_json(&parse(text)).is_running(NOW),
            *want,
            "{text}"
        );
    }
}

#[test]
fn vote_boxes_as_the_page() {
    for case in BOXES {
        let label = format!("{} {:?} {}", case.vote, case.picks, case.viewer);
        let vote = vote(case.vote);
        let who = viewer(case.viewer);
        let got = vote_box(&vote, case.picks, who, NOW);
        assert_eq!(got.question, case.question, "{label}");
        let mut meta = vec![time_text(&vote, NOW), got.picks.clone(), got.voters.clone()];
        if got.votes_final {
            meta.push("Votes are final".into());
        }
        assert_eq!(meta, case.meta, "{label}");
        assert_eq!(
            got.controls.len(),
            case.controls.len(),
            "{label}: {:?}",
            got.controls
        );
        for (g, w) in got.controls.iter().zip(case.controls) {
            assert!(same_control(g, w), "{label}: {g:?}");
        }
        assert_eq!(got.note.as_deref(), case.note, "{label}");
        assert_eq!(vote.options.len(), case.rows.len(), "{label}");
        for (option, (pick, count)) in vote.options.iter().zip(case.rows) {
            let got_pick = pick_box(&vote, case.picks, option, who.logged_in, NOW)
                .map(|p| (p.on, p.single, p.ghost, p.enabled, p.title));
            assert_eq!(
                got_pick,
                pick.map(|(on, single, ghost, enabled, title)| (
                    on,
                    single,
                    ghost,
                    enabled,
                    title.to_owned()
                )),
                "{label} option {}",
                option.id
            );
            let got_tally = tally(&vote, option).map(|t| (t.votes, t.percent, t.title));
            assert_eq!(
                got_tally,
                count.map(|(votes, percent, title)| (votes, percent, title.to_owned())),
                "{label} option {}",
                option.id
            );
        }
    }
    assert_eq!(END_CONFIRM_ROW[2..], [END_CONFIRM, END_VOTE, KEEP_IT]);
}

#[test]
fn picks_toggle_as_the_page() {
    for (name, start, clicks, seen) in TOGGLES {
        let vote = vote(name);
        let mut picks = start.to_vec();
        for (click, want) in clicks.iter().zip(*seen) {
            if vote.can_pick(true, NOW) {
                toggle_pick(&mut picks, *click, vote.max_choices);
            }
            assert_eq!(picks, *want, "{name} {click}");
        }
    }
}

#[test]
fn vote_paths_as_the_page() {
    for (id, server, vote, action, want) in VOTE_PATHS {
        assert_eq!(vote_path(id, *server, *vote, action), *want);
    }
}

#[test]
fn ballots_and_ends_as_the_page() {
    for (voted, count, status, body, flash, error) in BALLOTS {
        let got = if *status == 200 {
            ballot_message(*count, *voted).to_owned()
        } else {
            ballot_error(Some(*status), body)
        };
        assert_eq!(got, *flash);
        assert_eq!(*status != 200, *error);
    }
    for (status, body, flash, error) in ENDS {
        let got = if *status == 200 {
            VOTE_ENDED.to_owned()
        } else {
            end_error(Some(*status), body)
        };
        assert_eq!(got, *flash);
        assert_eq!(*status != 200, *error);
    }
    assert_eq!(LOAD_FAILED, LOAD_VOTE_FAILED);
}

// What web/playlist.js computed in node.
const TIME_LEFT: &[(f64, &str)] = &[
    (-5.0, "0s"),
    (0.0, "0s"),
    (0.4, "0s"),
    (0.5, "1s"),
    (1.49, "1s"),
    (59.0, "59s"),
    (59.5, "1m"),
    (60.0, "1m"),
    (61.0, "1m"),
    (3599.0, "59m"),
    (3600.0, "1h"),
    (3660.0, "1h 1m"),
    (3661.0, "1h 1m"),
    (86399.0, "23h 59m"),
    (86400.0, "1d"),
    (86460.0, "1d"),
    (90000.0, "1d 1h"),
    (93660.0, "1d 2h"),
    (1000000.0, "11d 13h"),
];

const VOTES: &[(&str, &str)] = &[
    (
        "multi",
        r#"{"id":7,"question":"Best replay?","active":true,"endedAt":null,"endsAt":1765273650,"maxChoices":3,"allowChange":true,"voterCount":5,"resultsVisible":true,"results":"live","myChoices":[],"options":[{"id":90,"itemId":1,"votes":3},{"id":91,"itemId":2,"votes":0},{"id":92,"itemId":3,"votes":2}]}"#,
    ),
    (
        "single",
        r#"{"id":8,"question":"","active":true,"endsAt":null,"maxChoices":1,"allowChange":false,"voterCount":1,"resultsVisible":false,"results":"voted","myChoices":[92],"options":[{"id":90,"itemId":1,"votes":null},{"id":91,"itemId":2,"votes":null},{"id":92,"itemId":3,"votes":null}]}"#,
    ),
    (
        "singleOpen",
        r#"{"id":9,"question":"Pick one","active":true,"endsAt":1765000090,"maxChoices":1,"allowChange":true,"voterCount":0,"resultsVisible":true,"results":"ended","myChoices":null,"options":[{"id":90,"itemId":1,"votes":3},{"id":91,"itemId":2,"votes":0},{"id":92,"itemId":3,"votes":2}]}"#,
    ),
    (
        "twoVoted",
        r#"{"id":10,"question":"Two","active":true,"endsAt":1765007200,"maxChoices":2,"allowChange":true,"voterCount":3,"resultsVisible":false,"results":"ended","myChoices":[90,91],"options":[{"id":90,"itemId":1,"votes":3},{"id":91,"itemId":2,"votes":0},{"id":92,"itemId":3,"votes":2}]}"#,
    ),
    (
        "ended",
        r#"{"id":11,"question":"Done","active":true,"endedAt":1764999990,"endsAt":1765003600,"maxChoices":2,"allowChange":true,"voterCount":4,"resultsVisible":true,"results":"live","myChoices":[91],"options":[{"id":90,"itemId":1,"votes":3},{"id":91,"itemId":2,"votes":0},{"id":92,"itemId":3,"votes":2}]}"#,
    ),
    (
        "expired",
        r#"{"id":12,"question":"Late","active":true,"endsAt":1764999999,"maxChoices":1,"allowChange":true,"voterCount":2,"resultsVisible":true,"results":"live","myChoices":[],"options":[{"id":90,"itemId":1,"votes":3},{"id":91,"itemId":2,"votes":0},{"id":92,"itemId":3,"votes":2}]}"#,
    ),
    (
        "inactive",
        r#"{"id":13,"question":"Off","active":false,"endsAt":null,"maxChoices":2,"allowChange":false,"voterCount":0,"resultsVisible":false,"results":"voted","myChoices":[],"options":[{"id":90,"itemId":1,"votes":3},{"id":91,"itemId":2,"votes":0},{"id":92,"itemId":3,"votes":2}]}"#,
    ),
];

const RUNNING: &[(&str, bool)] = &[
    ("multi", true),
    ("single", true),
    ("singleOpen", true),
    ("twoVoted", true),
    ("ended", false),
    ("expired", false),
    ("inactive", false),
];

const RUNNING_SUMMARIES: &[(&str, bool)] = &[
    (r#"null"#, false),
    (r#"{"active":true}"#, true),
    (r#"{"active":true,"endedAt":5}"#, false),
    (r#"{"active":true,"endsAt":1765000001}"#, true),
    (r#"{"active":true,"endsAt":1765000000}"#, false),
    (r#"{"active":false}"#, false),
    (r#"{"active":1,"endsAt":0}"#, true),
];

// rows: per option, (pick box: on, single, ghost, enabled, title) and (tally: votes, percent, title)
const BOXES: &[Case] = &[
    Case {
        vote: "multi",
        picks: &[],
        viewer: "out",
        question: "Best replay?",
        meta: &["Ends in 3d 4h", "Up to 3 picks", "5 voters"],
        controls: &[Text("Log in on BeatLeader to vote.")],
        note: None,
        rows: &[
            (None, Some((3, 60.0, "3 votes, 60% of voters"))),
            (None, Some((0, 0.0, "0 votes, 0% of voters"))),
            (None, Some((2, 40.0, "2 votes, 40% of voters"))),
        ],
    },
    Case {
        vote: "multi",
        picks: &[],
        viewer: "in",
        question: "Best replay?",
        meta: &["Ends in 3d 4h", "Up to 3 picks", "5 voters"],
        controls: &[
            Submit("Submit vote (0/3)", false),
            Text("Pick up to 3 below."),
        ],
        note: None,
        rows: &[
            (
                Some((false, false, false, true, "Pick")),
                Some((3, 60.0, "3 votes, 60% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((2, 40.0, "2 votes, 40% of voters")),
            ),
        ],
    },
    Case {
        vote: "multi",
        picks: &[90],
        viewer: "in",
        question: "Best replay?",
        meta: &["Ends in 3d 4h", "Up to 3 picks", "5 voters"],
        controls: &[
            Submit("Submit vote (1/3)", true),
            Text("Pick up to 3 below."),
        ],
        note: None,
        rows: &[
            (
                Some((true, false, false, true, "Unpick")),
                Some((3, 60.0, "3 votes, 60% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((2, 40.0, "2 votes, 40% of voters")),
            ),
        ],
    },
    Case {
        vote: "multi",
        picks: &[90, 92],
        viewer: "owner",
        question: "Best replay?",
        meta: &["Ends in 3d 4h", "Up to 3 picks", "5 voters"],
        controls: &[
            Submit("Submit vote (2/3)", true),
            Text("Pick up to 3 below."),
            End,
        ],
        note: Some("The replays can't change while the vote runs."),
        rows: &[
            (
                Some((true, false, false, true, "Unpick")),
                Some((3, 60.0, "3 votes, 60% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((true, false, false, true, "Unpick")),
                Some((2, 40.0, "2 votes, 40% of voters")),
            ),
        ],
    },
    Case {
        vote: "multi",
        picks: &[90, 91, 92],
        viewer: "editorMaps",
        question: "Best replay?",
        meta: &["Ends in 3d 4h", "Up to 3 picks", "5 voters"],
        controls: &[
            Submit("Submit vote (3/3)", true),
            Text("Pick up to 3 below."),
        ],
        note: Some("The maps can't change while the vote runs."),
        rows: &[
            (
                Some((true, false, false, true, "Unpick")),
                Some((3, 60.0, "3 votes, 60% of voters")),
            ),
            (
                Some((true, false, false, true, "Unpick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((true, false, false, true, "Unpick")),
                Some((2, 40.0, "2 votes, 40% of voters")),
            ),
        ],
    },
    Case {
        vote: "multi",
        picks: &[90],
        viewer: "busy",
        question: "Best replay?",
        meta: &["Ends in 3d 4h", "Up to 3 picks", "5 voters"],
        controls: &[
            Submit("Submit vote (1/3)", false),
            Text("Pick up to 3 below."),
        ],
        note: None,
        rows: &[
            (
                Some((true, false, false, true, "Unpick")),
                Some((3, 60.0, "3 votes, 60% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((false, false, false, true, "Pick")),
                Some((2, 40.0, "2 votes, 40% of voters")),
            ),
        ],
    },
    Case {
        vote: "single",
        picks: &[92],
        viewer: "in",
        question: "Vote for your favorite replays",
        meta: &["No time limit", "One pick", "1 voter", "Votes are final"],
        controls: &[Text("Your vote is in.")],
        note: Some("Results show once you vote."),
        rows: &[
            (Some((false, true, true, false, "")), None),
            (Some((false, true, true, false, "")), None),
            (Some((true, true, false, false, "Your pick")), None),
        ],
    },
    Case {
        vote: "single",
        picks: &[92],
        viewer: "owner",
        question: "Vote for your favorite replays",
        meta: &["No time limit", "One pick", "1 voter", "Votes are final"],
        controls: &[Text("Your vote is in."), End],
        note: Some("Results show once you vote. The replays can't change while the vote runs."),
        rows: &[
            (Some((false, true, true, false, "")), None),
            (Some((false, true, true, false, "")), None),
            (Some((true, true, false, false, "Your pick")), None),
        ],
    },
    Case {
        vote: "single",
        picks: &[92],
        viewer: "out",
        question: "Vote for your favorite replays",
        meta: &["No time limit", "One pick", "1 voter", "Votes are final"],
        controls: &[Text("Log in on BeatLeader to vote.")],
        note: Some("Results show once you vote."),
        rows: &[(None, None), (None, None), (None, None)],
    },
    Case {
        vote: "singleOpen",
        picks: &[],
        viewer: "in",
        question: "Pick one",
        meta: &["Ends in 1m", "One pick", "0 voters"],
        controls: &[Submit("Submit vote", false), Text("Pick one below.")],
        note: None,
        rows: &[
            (
                Some((false, true, false, true, "Pick")),
                Some((3, 0.0, "3 votes, 0% of voters")),
            ),
            (
                Some((false, true, false, true, "Pick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((false, true, false, true, "Pick")),
                Some((2, 0.0, "2 votes, 0% of voters")),
            ),
        ],
    },
    Case {
        vote: "singleOpen",
        picks: &[91],
        viewer: "editorMaps",
        question: "Pick one",
        meta: &["Ends in 1m", "One pick", "0 voters"],
        controls: &[Submit("Submit vote", true), Text("Pick one below.")],
        note: Some("The maps can't change while the vote runs."),
        rows: &[
            (
                Some((false, true, false, true, "Pick")),
                Some((3, 0.0, "3 votes, 0% of voters")),
            ),
            (
                Some((true, true, false, true, "Unpick")),
                Some((0, 0.0, "0 votes, 0% of voters")),
            ),
            (
                Some((false, true, false, true, "Pick")),
                Some((2, 0.0, "2 votes, 0% of voters")),
            ),
        ],
    },
    Case {
        vote: "twoVoted",
        picks: &[90, 91],
        viewer: "in",
        question: "Two",
        meta: &["Ends in 2h", "Up to 2 picks", "3 voters"],
        controls: &[Submit("Change vote", false), TakeBack(true)],
        note: Some("Results show when the vote ends."),
        rows: &[
            (Some((true, false, false, true, "Unpick")), None),
            (Some((true, false, false, true, "Unpick")), None),
            (
                Some((false, false, false, false, "You picked 2 already")),
                None,
            ),
        ],
    },
    Case {
        vote: "twoVoted",
        picks: &[91, 90],
        viewer: "in",
        question: "Two",
        meta: &["Ends in 2h", "Up to 2 picks", "3 voters"],
        controls: &[Submit("Change vote", false), TakeBack(true)],
        note: Some("Results show when the vote ends."),
        rows: &[
            (Some((true, false, false, true, "Unpick")), None),
            (Some((true, false, false, true, "Unpick")), None),
            (
                Some((false, false, false, false, "You picked 2 already")),
                None,
            ),
        ],
    },
    Case {
        vote: "twoVoted",
        picks: &[90],
        viewer: "in",
        question: "Two",
        meta: &["Ends in 2h", "Up to 2 picks", "3 voters"],
        controls: &[Submit("Change vote", true), TakeBack(true)],
        note: Some("Results show when the vote ends."),
        rows: &[
            (Some((true, false, false, true, "Unpick")), None),
            (Some((false, false, false, true, "Pick")), None),
            (Some((false, false, false, true, "Pick")), None),
        ],
    },
    Case {
        vote: "twoVoted",
        picks: &[],
        viewer: "busy",
        question: "Two",
        meta: &["Ends in 2h", "Up to 2 picks", "3 voters"],
        controls: &[Submit("Change vote", false), TakeBack(false)],
        note: Some("Results show when the vote ends."),
        rows: &[
            (Some((false, false, false, true, "Pick")), None),
            (Some((false, false, false, true, "Pick")), None),
            (Some((false, false, false, true, "Pick")), None),
        ],
    },
    Case {
        vote: "ended",
        picks: &[91],
        viewer: "in",
        question: "Done",
        meta: &["Ends in 1h", "Up to 2 picks", "4 voters"],
        controls: &[Text("Your vote is in.")],
        note: None,
        rows: &[
            (None, Some((3, 75.0, "3 votes, 75% of voters"))),
            (None, Some((0, 0.0, "0 votes, 0% of voters"))),
            (None, Some((2, 50.0, "2 votes, 50% of voters"))),
        ],
    },
    Case {
        vote: "ended",
        picks: &[91],
        viewer: "owner",
        question: "Done",
        meta: &["Ends in 1h", "Up to 2 picks", "4 voters"],
        controls: &[Text("Your vote is in."), End],
        note: Some("The replays can't change while the vote runs."),
        rows: &[
            (None, Some((3, 75.0, "3 votes, 75% of voters"))),
            (None, Some((0, 0.0, "0 votes, 0% of voters"))),
            (None, Some((2, 50.0, "2 votes, 50% of voters"))),
        ],
    },
    Case {
        vote: "expired",
        picks: &[],
        viewer: "in",
        question: "Late",
        meta: &["Ends in 0s", "One pick", "2 voters"],
        controls: &[],
        note: None,
        rows: &[
            (None, Some((3, 150.0, "3 votes, 150% of voters"))),
            (None, Some((0, 0.0, "0 votes, 0% of voters"))),
            (None, Some((2, 100.0, "2 votes, 100% of voters"))),
        ],
    },
    Case {
        vote: "inactive",
        picks: &[],
        viewer: "editorMaps",
        question: "Off",
        meta: &[
            "No time limit",
            "Up to 2 picks",
            "0 voters",
            "Votes are final",
        ],
        controls: &[],
        note: Some("Results show once you vote. The maps can't change while the vote runs."),
        rows: &[(None, None), (None, None), (None, None)],
    },
];

const END_CONFIRM_ROW: &[&str] = &[
    "Submit vote (0/3)",
    "Pick up to 3 below.",
    "End it now?",
    "End vote",
    "Keep it",
];

// (vote, picks before, clicks, picks after each click)
const TOGGLES: &[Toggle] = &[
    (
        "multi",
        &[],
        &[90, 91, 92, 90, 91],
        &[&[90], &[90, 91], &[90, 91, 92], &[91, 92], &[92]],
    ),
    (
        "multi",
        &[90, 91, 92],
        &[93, 90, 93],
        &[&[90, 91, 92], &[91, 92], &[91, 92, 93]],
    ),
    (
        "singleOpen",
        &[],
        &[90, 91, 91, 92],
        &[&[90], &[91], &[], &[92]],
    ),
    (
        "twoVoted",
        &[90, 91],
        &[92, 90, 92, 91],
        &[&[90, 91], &[91], &[91, 92], &[92]],
    ),
];

const VOTE_PATHS: &[(&str, i64, i64, &str, &str)] = &[
    ("42", 42, 7, "", "/v2/playlist/42/votes/7"),
    (
        "0123456789ABCDEF0123456789abcdef",
        42,
        7,
        "/ballot",
        "/v2/playlist/42/votes/7/ballot?guid=0123456789abcdef0123456789abcdef",
    ),
    (
        "abc def",
        5,
        1,
        "/end",
        "/v2/playlist/5/votes/1/end?guid=abc%20def",
    ),
    ("77", 77, 3, "/end", "/v2/playlist/77/votes/3/end"),
];

// (voted before, option count, status, body, flash, error)
const BALLOTS: &[(bool, usize, u16, &str, &str, bool)] = &[
    (false, 1, 200, r#""#, "Vote counted.", false),
    (true, 1, 200, r#""#, "Vote changed.", false),
    (true, 0, 200, r#""#, "Vote taken back.", false),
    (false, 0, 200, r#""#, "Vote taken back.", false),
    (false, 1, 401, r#""#, "Log in on BeatLeader to vote.", true),
    (false, 1, 409, r#"The vote ended"#, "The vote ended", true),
    (false, 1, 400, r#"{"a":1}"#, "Couldn't send the vote.", true),
    (false, 1, 500, r#"x"#, "Couldn't send the vote.", true),
];

const ENDS: &[(u16, &str, &str, bool)] = &[
    (
        200,
        "",
        "Vote ended. Its results are on the playlist page.",
        false,
    ),
    (400, "Not running", "Not running", true),
    (401, "no", "Couldn't end the vote.", true),
    (500, "", "Couldn't end the vote.", true),
];

const LOAD_VOTE_FAILED: &str = "Couldn't load the vote.";

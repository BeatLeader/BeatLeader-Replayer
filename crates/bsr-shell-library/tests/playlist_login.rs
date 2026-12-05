//! The playlist's login parts (the vote, the header's badges and info form, edits' answers, "Add to playlist"): every
//! expectation from node running web/playlist.js's own code (its render functions on a minimal DOM, its requests
//! answered by a stub) with Date.now() at NOW.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::playlist::{scores_failed_message, ReplayType};
use bsr_shell_library::playlist_edit::{
    error_text, info_change, is_next_revision, save_error, visibility_badge, Role, VisibilityIcon,
};
use bsr_shell_library::playlist_picker::{
    create_body, editable_replay_playlists, note_hint, note_targets, picker_note, playlist_cover,
    row_title, PickerItem, ReplayRef, UserPlaylist, EMPTY, LOAD_FAILED as PICKER_FAILED,
};
use bsr_shell_library::playlist_vote::{
    ballot_error, ballot_message, end_error, pick_box, tally, time_left, time_text, toggle_pick,
    vote_box, vote_path, Vote, VoteControl, VoteViewer, END_CONFIRM, END_VOTE, KEEP_IT,
    LOAD_FAILED, VOTE_ENDED,
};

const NOW: f64 = 1765000000000.0;
const API: &str = "https://api.beatleader.com";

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
type Pair = (&'static str, &'static str);
type Toggle = (&'static str, Picks, Picks, &'static [Picks]);
type Header = (
    bool,
    bool,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
    &'static str,
    bool,
    bool,
);
type InfoSubmit = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<Pair>,
);
type Mutate = (Option<f64>, u16, &'static str, bool, Option<&'static str>);
type NoteSave = (&'static str, u16, &'static [Pair], &'static str);
type Request = (&'static str, &'static str, Option<&'static str>);
type PickerToggle = (
    f64,
    &'static str,
    u16,
    Request,
    &'static [f64],
    &'static str,
    &'static str,
);
type PickerCreate = (
    &'static str,
    &'static str,
    u16,
    Option<Pair>,
    &'static [f64],
    &'static str,
);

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

struct Picker {
    replay: (&'static str, f64),
    given: usize,
    ids: &'static [f64],
    note: &'static str,
    placeholder: &'static str,
    hint: &'static str,
    saved_hint: &'static str,
    rows: &'static [(&'static str, &'static str, bool, &'static str)],
    empty: Option<&'static str>,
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

fn replay(kind: &str, id: f64) -> ReplayRef {
    ReplayRef {
        replay_type: kind.parse::<ReplayType>().unwrap(),
        id,
    }
}

fn editable() -> Vec<UserPlaylist> {
    editable_replay_playlists(&parse(USER_PLAYLISTS), NOW)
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
fn header_badges_as_the_page() {
    for (local, public, role, icon, label, public_class, enabled, title, role_badge, can_edit) in
        HEADERS
    {
        let role = Role::from_name(role);
        let badge = visibility_badge(*local, *public, role);
        let icon_name = match badge.icon {
            VisibilityIcon::FolderOpen => "folder-open",
            VisibilityIcon::Globe => "globe",
            VisibilityIcon::Lock => "lock",
        };
        let case = format!("{local} {public} {role:?}");
        assert_eq!(icon_name, *icon, "{case}");
        assert_eq!(badge.label, *label, "{case}");
        assert_eq!(badge.public, *public_class, "{case}");
        assert_eq!(badge.enabled, *enabled, "{case}");
        assert_eq!(badge.title, *title, "{case}");
        assert_eq!(role == Role::Editor, *role_badge, "{case}");
        assert_eq!(role.can_edit(), *can_edit, "{case}");
    }
}

#[test]
fn info_form_as_the_page() {
    for (title_input, description_input, title, description, want) in INFO_SUBMITS {
        let got = info_change(title_input, description_input, title, description);
        assert_eq!(
            got,
            want.map(|(t, d)| (t.to_owned(), d.to_owned())),
            "{title_input:?} {description_input:?}"
        );
    }
}

#[test]
fn errors_as_the_page() {
    for (status, body, want) in ERROR_TEXTS {
        assert_eq!(error_text(*status, body, "F"), *want, "{status:?} {body}");
    }
    for (revision, status, body, kept, flash) in MUTATES {
        let answer = json::parse(body).unwrap_or(Json::Null);
        let ok = (200..300).contains(status);
        assert_eq!(
            ok && is_next_revision(*revision, &answer),
            *kept,
            "{revision:?} {body}"
        );
        let got = (!ok).then(|| save_error(Some(*status), body));
        assert_eq!(got.as_deref(), *flash, "{status} {body}");
    }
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
    for (pick, status, want) in GO_FAILURES {
        assert_eq!(
            scores_failed_message(*status, pick),
            *want,
            "{pick} {status:?}"
        );
    }
}

#[test]
fn picker_as_the_page() {
    let all = editable();
    for case in PICKERS {
        let replay = replay(case.replay.0, case.replay.1);
        let playlists: Vec<UserPlaylist> = if case.given == 0 {
            Vec::new()
        } else {
            all.iter()
                .filter(|p| case.given > 1 || p.id == 800.0)
                .cloned()
                .collect()
        };
        let label = format!("{:?} {}", case.replay, case.given);
        let ids: Vec<f64> = playlists.iter().map(|p| p.id).collect();
        assert_eq!(ids, case.ids, "{label}");
        let note = picker_note(&playlists, replay);
        assert_eq!(note.value, case.note, "{label}");
        assert_eq!(note.placeholder, case.placeholder, "{label}");
        let containing = playlists
            .iter()
            .filter(|p| p.entry(replay).is_some())
            .count();
        assert_eq!(note_hint(containing, false), case.hint, "{label}");
        assert_eq!(note_hint(containing, true), case.saved_hint, "{label}");
        let rows: Vec<(String, String, bool, &str)> = playlists
            .iter()
            .map(|p| {
                let is_in = p.entry(replay).is_some();
                (p.title.clone(), p.details(), is_in, row_title(is_in))
            })
            .collect();
        let want: Vec<(String, String, bool, &str)> = case
            .rows
            .iter()
            .map(|r| (r.0.to_owned(), r.1.to_owned(), r.2, r.3))
            .collect();
        assert_eq!(rows, want, "{label}");
        assert_eq!(playlists.is_empty().then_some(EMPTY), case.empty, "{label}");
    }
    assert_eq!(PICKER_FAILED, PICKER_LOAD_FAILED);
}

#[test]
fn picker_requests_as_the_page() {
    let replay = replay("score", 555.0);
    for (note, status, patches, error) in NOTE_SAVES {
        let got: Vec<(String, String)> = note_targets(&editable(), replay, note)
            .into_iter()
            .map(|(playlist, entry)| {
                let body = Json::Obj(vec![("description".into(), Json::str(note.trim()))]);
                (
                    format!("{API}/v2/playlist/{playlist}/items/{entry}"),
                    body.stringify(),
                )
            })
            .collect();
        let want: Vec<(String, String)> = patches
            .iter()
            .map(|(u, b)| ((*u).to_owned(), (*b).to_owned()))
            .collect();
        assert_eq!(got, want, "{note:?}");
        if *status != 200 {
            assert_eq!(
                error_text(Some(*status), "Too long", "Couldn't save the note."),
                *error
            );
        }
    }
    for (playlist, note, status, (method, url, body), items, error, hint) in PICKER_TOGGLES {
        let mut playlists = editable();
        let target = playlists.iter().position(|p| p.id == *playlist).unwrap();
        let entry = playlists[target].entry(replay).map(|e| e.id);
        let path = format!("{API}{}", playlists[target].path());
        let want_kind = if entry.is_some() { "DELETE" } else { "POST" };
        assert_eq!(want_kind, *method);
        match entry {
            Some(id) => assert_eq!(format!("{path}/items/{id}"), *url),
            None => {
                assert_eq!(format!("{path}/items"), *url);
                assert_eq!(
                    Some(Json::Arr(vec![replay.item(note)]).stringify()).as_deref(),
                    *body
                );
            }
        }
        if *status == 200 {
            match entry {
                Some(id) => playlists[target].items.retain(|item| item.id != id),
                None => playlists[target].items.push(PickerItem::from_json(&parse(
                    r#"{"id":77,"replayType":"score","replayId":555}"#,
                ))),
            }
            assert!(error.is_empty());
        } else {
            assert_eq!(
                error_text(
                    Some(*status),
                    "The vote runs",
                    "Couldn't change the playlist."
                ),
                *error
            );
        }
        let ids: Vec<f64> = playlists[target].items.iter().map(|i| i.id).collect();
        assert_eq!(ids, *items);
        let containing = playlists
            .iter()
            .filter(|p| p.entry(replay).is_some())
            .count();
        assert_eq!(note_hint(containing, false), *hint);
    }
    for (title, note, status, post, after, error) in PICKER_CREATES {
        if title.is_empty() {
            assert!(post.is_none());
            continue;
        }
        let (url, body) = post.unwrap();
        assert_eq!(format!("{API}/v2/playlist?type=replays"), url);
        assert_eq!(create_body(title, replay, note).stringify(), body);
        if *status == 200 {
            assert_eq!(after.len(), 1);
        } else {
            let answer = if *status == 400 {
                "Too many playlists"
            } else {
                ""
            };
            assert_eq!(
                error_text(Some(*status), answer, "Couldn't create the playlist."),
                *error
            );
        }
    }
    for (playlist, want) in COVERS {
        assert_eq!(playlist_cover(&parse(playlist)), *want);
    }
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

// (local, public, role, icon, label, public class, enabled, title, role badge, can edit)
const HEADERS: &[Header] = &[
    (
        false,
        false,
        "owner",
        "lock",
        "Private",
        false,
        true,
        "Make public",
        false,
        true,
    ),
    (
        false, false, "editor", "lock", "Private", false, false, "", true, true,
    ),
    (
        false, false, "viewer", "lock", "Private", false, false, "", false, false,
    ),
    (
        false,
        true,
        "owner",
        "globe",
        "Public",
        true,
        true,
        "Make private",
        false,
        true,
    ),
    (
        false, true, "editor", "globe", "Public", true, false, "", true, true,
    ),
    (
        false, true, "viewer", "globe", "Public", true, false, "", false, false,
    ),
    (
        true,
        false,
        "owner",
        "folder-open",
        "Local file",
        false,
        true,
        "Make public",
        false,
        true,
    ),
    (
        true,
        false,
        "editor",
        "folder-open",
        "Local file",
        false,
        false,
        "",
        true,
        true,
    ),
    (
        true,
        false,
        "viewer",
        "folder-open",
        "Local file",
        false,
        false,
        "",
        false,
        false,
    ),
    (
        true,
        true,
        "owner",
        "folder-open",
        "Local file",
        true,
        true,
        "Make private",
        false,
        true,
    ),
    (
        true,
        true,
        "editor",
        "folder-open",
        "Local file",
        true,
        false,
        "",
        true,
        true,
    ),
    (
        true,
        true,
        "viewer",
        "folder-open",
        "Local file",
        true,
        false,
        "",
        false,
        false,
    ),
];

// (title input, description input, title, description, the PATCH body's (title, description))
const INFO_SUBMITS: &[InfoSubmit] = &[
    ("T", "D", "T", "D", None),
    ("  New  ", " d ", "T", "D", Some(("New", "d"))),
    ("   ", "D2", "T", "D", None),
    ("T", "", "T", "", None),
    ("T", " ", "T", "", None),
    ("T ", "D\n", "T", "D", None),
    ("\u{feff}X\u{3000}", "", "T", "", Some(("X", ""))),
    ("T", "Other", "T", "D", Some(("T", "Other"))),
];

const ERROR_TEXTS: &[(Option<u16>, &str, &str)] = &[
    (Some(400), "Title is too long", "Title is too long"),
    (Some(409), "Playlist changed", "Playlist changed"),
    (Some(400), "{\"error\":\"x\"}", "F"),
    (Some(400), "", "F"),
    (Some(401), "no", "F"),
    (Some(404), "Not found", "F"),
    (Some(500), "boom", "F"),
    (None, "x", "F"),
];

// (revision sent, answer status, answer body, kept, the error flashed)
const MUTATES: &[Mutate] = &[
    (Some(3.0), 200, r#"{"revision":4}"#, true, None),
    (Some(3.0), 200, r#"{"revision":5}"#, false, None),
    (Some(3.0), 200, r#"{"revision":"4"}"#, false, None),
    (Some(3.0), 200, r#""#, false, None),
    (None, 200, r#"{"revision":1}"#, false, None),
    (
        Some(3.0),
        401,
        r#"Not yours"#,
        false,
        Some("You can't edit this playlist anymore."),
    ),
    (
        Some(3.0),
        400,
        r#"Title is too long"#,
        false,
        Some("Title is too long"),
    ),
    (
        Some(3.0),
        409,
        r#"{"x":1}"#,
        false,
        Some("Couldn't save the change, the playlist was reloaded."),
    ),
    (
        Some(3.0),
        500,
        r#"boom"#,
        false,
        Some("Couldn't save the change, the playlist was reloaded."),
    ),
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

const GO_FAILURES: &[(&str, Option<u16>, &str)] = &[
    (
        "player",
        Some(400),
        "Log in on BeatLeader to watch your own scores.",
    ),
    (
        "player",
        Some(500),
        "Couldn't load the scores for this map.",
    ),
    (
        "nomods",
        Some(400),
        "Couldn't load the scores for this map.",
    ),
    ("top", None, "Couldn't load the scores for this map."),
    ("player", None, "Couldn't load the scores for this map."),
];

const USER_PLAYLISTS: &str = r#"[{"id":800,"type":"replays","role":"owner","title":"Mine","cover":"https://cdn/c.png","items":[{"id":1,"replayType":"score","replayId":555,"description":"Watch the walls"},{"id":2,"replayType":"attempt","replayId":555}]},{"id":801,"type":"replays","role":"editor","title":"Shared","cover":null,"items":[{"id":5,"replayType":"score","replayId":555,"description":null}]},{"id":802,"type":"maps","role":"owner","title":"Maps","items":[]},{"id":803,"type":"replays","role":"viewer","title":"Not mine","items":[]},{"id":804,"type":"replays","role":"owner","title":"Voting","vote":{"active":true,"endsAt":1765000100},"items":[]},{"id":805,"type":"replays","role":"owner","title":"Vote over","vote":{"active":true,"endedAt":1},"items":[{"id":9,"replayType":"score","replayId":556,"description":"x"}]},{"id":806,"type":"replays","role":"editor","title":"One","cover":"","items":[{"id":3,"replayType":"score","replayId":555,"description":"Watch the walls"},{"id":4,"replayType":"score","replayId":"557"}]}]"#;

// (replay type, id, user playlists given, ids kept, note, placeholder, hint, saved hint, rows: (title, details, in, row title))
const PICKERS: &[Picker] = &[
    Picker {
        replay: ("score", 555.0),
        given: 7,
        ids: &[800.0, 801.0, 805.0, 806.0],
        note: "",
        placeholder:
            "Its notes differ between the 2 playlists that have it, type one to use everywhere",
        hint: "Note changes save to the 3 playlists that have it, and go with new adds.",
        saved_hint: "Saved to the 3 playlists that have it.",
        rows: &[
            (
                "Mine",
                "2 replays",
                true,
                "Remove the replay from this playlist",
            ),
            (
                "Shared",
                "1 replay · shared with you",
                true,
                "Remove the replay from this playlist",
            ),
            (
                "Vote over",
                "1 replay",
                false,
                "Add the replay to this playlist",
            ),
            (
                "One",
                "2 replays · shared with you",
                true,
                "Remove the replay from this playlist",
            ),
        ],
        empty: None,
    },
    Picker {
        replay: ("attempt", 555.0),
        given: 7,
        ids: &[800.0, 801.0, 805.0, 806.0],
        note: "",
        placeholder: "Note for this replay, e.g. what to watch for (optional)",
        hint: "Note changes save to the playlist that have it, and go with new adds.",
        saved_hint: "Saved to the playlist that have it.",
        rows: &[
            (
                "Mine",
                "2 replays",
                true,
                "Remove the replay from this playlist",
            ),
            (
                "Shared",
                "1 replay · shared with you",
                false,
                "Add the replay to this playlist",
            ),
            (
                "Vote over",
                "1 replay",
                false,
                "Add the replay to this playlist",
            ),
            (
                "One",
                "2 replays · shared with you",
                false,
                "Add the replay to this playlist",
            ),
        ],
        empty: None,
    },
    Picker {
        replay: ("score", 556.0),
        given: 7,
        ids: &[800.0, 801.0, 805.0, 806.0],
        note: "x",
        placeholder: "Note for this replay, e.g. what to watch for (optional)",
        hint: "Note changes save to the playlist that have it, and go with new adds.",
        saved_hint: "Saved to the playlist that have it.",
        rows: &[
            (
                "Mine",
                "2 replays",
                false,
                "Add the replay to this playlist",
            ),
            (
                "Shared",
                "1 replay · shared with you",
                false,
                "Add the replay to this playlist",
            ),
            (
                "Vote over",
                "1 replay",
                true,
                "Remove the replay from this playlist",
            ),
            (
                "One",
                "2 replays · shared with you",
                false,
                "Add the replay to this playlist",
            ),
        ],
        empty: None,
    },
    Picker {
        replay: ("score", 557.0),
        given: 7,
        ids: &[800.0, 801.0, 805.0, 806.0],
        note: "",
        placeholder: "Note for this replay, e.g. what to watch for (optional)",
        hint: "",
        saved_hint: "",
        rows: &[
            (
                "Mine",
                "2 replays",
                false,
                "Add the replay to this playlist",
            ),
            (
                "Shared",
                "1 replay · shared with you",
                false,
                "Add the replay to this playlist",
            ),
            (
                "Vote over",
                "1 replay",
                false,
                "Add the replay to this playlist",
            ),
            (
                "One",
                "2 replays · shared with you",
                false,
                "Add the replay to this playlist",
            ),
        ],
        empty: None,
    },
    Picker {
        replay: ("score", 555.0),
        given: 0,
        ids: &[],
        note: "",
        placeholder: "Note for this replay, e.g. what to watch for (optional)",
        hint: "",
        saved_hint: "",
        rows: &[],
        empty: Some("No replay playlists you can edit yet."),
    },
    Picker {
        replay: ("score", 555.0),
        given: 1,
        ids: &[800.0],
        note: "Watch the walls",
        placeholder: "Note for this replay, e.g. what to watch for (optional)",
        hint: "Note changes save to the playlist that have it, and go with new adds.",
        saved_hint: "Saved to the playlist that have it.",
        rows: &[(
            "Mine",
            "2 replays",
            true,
            "Remove the replay from this playlist",
        )],
        empty: None,
    },
];

const PICKER_LOAD_FAILED: &str = "Couldn't load your playlists.";

// (note, status, PATCHes: (url, body), the error shown)
const NOTE_SAVES: &[NoteSave] = &[
    (
        "Watch the walls",
        200,
        &[(
            "https://api.beatleader.com/v2/playlist/801/items/5",
            r#"{"description":"Watch the walls"}"#,
        )],
        "",
    ),
    (
        "  New note ",
        200,
        &[
            (
                "https://api.beatleader.com/v2/playlist/800/items/1",
                r#"{"description":"New note"}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/801/items/5",
                r#"{"description":"New note"}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/806/items/3",
                r#"{"description":"New note"}"#,
            ),
        ],
        "",
    ),
    (
        "",
        200,
        &[
            (
                "https://api.beatleader.com/v2/playlist/800/items/1",
                r#"{"description":""}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/806/items/3",
                r#"{"description":""}"#,
            ),
        ],
        "",
    ),
    (
        "New",
        400,
        &[
            (
                "https://api.beatleader.com/v2/playlist/800/items/1",
                r#"{"description":"New"}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/801/items/5",
                r#"{"description":"New"}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/806/items/3",
                r#"{"description":"New"}"#,
            ),
        ],
        "Too long",
    ),
    (
        "New",
        500,
        &[
            (
                "https://api.beatleader.com/v2/playlist/800/items/1",
                r#"{"description":"New"}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/801/items/5",
                r#"{"description":"New"}"#,
            ),
            (
                "https://api.beatleader.com/v2/playlist/806/items/3",
                r#"{"description":"New"}"#,
            ),
        ],
        "Couldn't save the note.",
    ),
];

// (playlist, note, status, (method, url, body), items after, error, hint after)
const PICKER_TOGGLES: &[PickerToggle] = &[
    (
        800.0,
        "",
        200,
        (
            "DELETE",
            "https://api.beatleader.com/v2/playlist/800/items/1",
            None,
        ),
        &[2.0],
        "",
        "Note changes save to the 2 playlists that have it, and go with new adds.",
    ),
    (
        805.0,
        "",
        200,
        (
            "POST",
            "https://api.beatleader.com/v2/playlist/805/items",
            Some(r#"[{"replayType":"score","id":555}]"#),
        ),
        &[9.0, 77.0],
        "",
        "Note changes save to the 4 playlists that have it, and go with new adds.",
    ),
    (
        805.0,
        " Look ",
        200,
        (
            "POST",
            "https://api.beatleader.com/v2/playlist/805/items",
            Some(r#"[{"replayType":"score","id":555,"description":"Look"}]"#),
        ),
        &[9.0, 77.0],
        "",
        "Note changes save to the 4 playlists that have it, and go with new adds.",
    ),
    (
        800.0,
        "",
        409,
        (
            "DELETE",
            "https://api.beatleader.com/v2/playlist/800/items/1",
            None,
        ),
        &[1.0, 2.0],
        "The vote runs",
        "Note changes save to the 3 playlists that have it, and go with new adds.",
    ),
    (
        805.0,
        "",
        500,
        (
            "POST",
            "https://api.beatleader.com/v2/playlist/805/items",
            Some(r#"[{"replayType":"score","id":555}]"#),
        ),
        &[9.0],
        "Couldn't change the playlist.",
        "Note changes save to the 3 playlists that have it, and go with new adds.",
    ),
];

// (title, note, status, the POST (url, body), playlists after, error)
const PICKER_CREATES: &[PickerCreate] = &[
    (
        "Favorite replays",
        "",
        200,
        Some((
            "https://api.beatleader.com/v2/playlist?type=replays",
            r#"{"playlistTitle":"Favorite replays","replays":[{"replayType":"score","id":555}]}"#,
        )),
        &[900.0],
        "",
    ),
    (
        "Mine",
        " a note ",
        200,
        Some((
            "https://api.beatleader.com/v2/playlist?type=replays",
            r#"{"playlistTitle":"Mine","replays":[{"replayType":"score","id":555,"description":"a note"}]}"#,
        )),
        &[901.0],
        "",
    ),
    (
        "X",
        "",
        400,
        Some((
            "https://api.beatleader.com/v2/playlist?type=replays",
            r#"{"playlistTitle":"X","replays":[{"replayType":"score","id":555}]}"#,
        )),
        &[],
        "Too many playlists",
    ),
    (
        "X",
        "",
        500,
        Some((
            "https://api.beatleader.com/v2/playlist?type=replays",
            r#"{"playlistTitle":"X","replays":[{"replayType":"score","id":555}]}"#,
        )),
        &[],
        "Couldn't create the playlist.",
    ),
    ("", "", 200, None, &[], ""),
];

const COVERS: &[(&str, &str)] = &[
    (r#"{"cover":"https://x/y.png"}"#, "https://x/y.png"),
    (
        r#"{"cover":""}"#,
        "https://beatleader.com/assets/defaultplaylisticon.png",
    ),
    (
        r#"{"cover":null}"#,
        "https://beatleader.com/assets/defaultplaylisticon.png",
    ),
    (
        r#"{}"#,
        "https://beatleader.com/assets/defaultplaylisticon.png",
    ),
];

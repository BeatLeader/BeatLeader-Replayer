//! "Add to playlist": the viewer's replay playlists, the replay's note in them, the requests that add and remove it;
//! every expectation from node running web/playlist.js's own code (its render functions on a minimal DOM, its
//! requests answered by a stub) with Date.now() at NOW.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::playlist::edit::error_text;
use bsr_shell_library::playlist::picker::{
    create_body, editable_replay_playlists, note_hint, note_targets, picker_note, playlist_cover,
    row_title, PickerItem, ReplayRef, UserPlaylist, EMPTY, LOAD_FAILED as PICKER_FAILED,
};
use bsr_shell_library::playlist::ReplayType;

const NOW: f64 = 1765000000000.0;
const API: &str = "https://api.beatleader.com";

type Pair = (&'static str, &'static str);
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

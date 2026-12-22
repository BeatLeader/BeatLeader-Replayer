//! What the page's playlists take from the crate (web/pkg-library): every expectation from node running the page's
//! former web/playlist.js (tools/playlist-tests.mjs's boards, its request paths and texts).

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::playlist::edit::{
    copy_error, copy_message, moved, note_change, Edit, MAX_COVER_BYTES,
};
use bsr_shell_library::playlist::picker::{
    is_editable_replay_playlist, playlist_cover_on, ReplayRef, UserPlaylist,
};
use bsr_shell_library::playlist::{
    difficulty_badge, hardest_board, mode_boards, open_error, play_order, read_bplist_with,
    read_path, scores_path, website_url, Board, Bplist, DifficultyMode,
};

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

fn board(difficulty: &str, mode_name: &str, value: f64, mode: f64) -> Board {
    Board {
        difficulty_name: difficulty.into(),
        mode_name: mode_name.into(),
        value,
        mode,
    }
}

/// tools/playlist-tests.mjs's maps: [difficultyName, modeName, value, mode].
fn boards(name: &str) -> Vec<Board> {
    let rows: &[(&str, &str, f64, f64)] = match name {
        "holdmyhand" => &[
            ("Easy", "Standard", 1.0, 1.0),
            ("Easy", "NoArrows", 1.0, 3.0),
            ("Normal", "Standard", 3.0, 1.0),
            ("Normal", "NoArrows", 3.0, 3.0),
            ("Hard", "Standard", 5.0, 1.0),
            ("Hard", "NoArrows", 5.0, 3.0),
            ("Expert", "Standard", 7.0, 1.0),
            ("Expert", "ReBeat_Standard", 7.0, 1076.0),
            ("Expert", "NoArrows", 7.0, 3.0),
            ("ExpertPlus", "Standard", 9.0, 1.0),
            ("ExpertPlus", "NoArrows", 9.0, 3.0),
            ("ExpertPlus", "Lawless", 9.0, 7.0),
        ],
        "onlylawless" => &[
            ("Hard", "Lawless", 5.0, 7.0),
            ("Expert", "Lawless", 7.0, 7.0),
            ("Easy", "OneSaber", 1.0, 2.0),
        ],
        _ => &[
            ("Easy", "Standard", 1.0, 1.0),
            ("Hard", "Standard", 5.0, 1.0),
            ("ExpertPlus", "Standard", 9.0, 1.0),
        ],
    };
    rows.iter()
        .map(|&(d, m, v, mo)| board(d, m, v, mo))
        .collect()
}

fn names(boards: &[Board], order: &[usize]) -> Vec<String> {
    order
        .iter()
        .map(|&i| format!("{}/{}", boards[i].difficulty_name, boards[i].mode_name))
        .collect()
}

#[test]
fn difficulty_modes_as_the_page() {
    let modes: Vec<&str> = DifficultyMode::ALL.iter().map(|m| m.as_str()).collect();
    assert_eq!(modes, ["top", "playlist", "all"]);
    for (setting, want) in [
        ("playlist", DifficultyMode::Playlist),
        ("all", DifficultyMode::All),
        ("top", DifficultyMode::Top),
        ("All", DifficultyMode::Top),
        ("", DifficultyMode::Top),
    ] {
        assert_eq!(DifficultyMode::from_setting(setting), want, "{setting}");
    }
}

#[test]
fn boards_as_the_page() {
    let hold = boards("holdmyhand");
    assert_eq!(
        names(&hold, &[hardest_board(&hold).unwrap()]),
        ["ExpertPlus/Standard"]
    );
    let lawless = boards("onlylawless");
    assert_eq!(
        names(&lawless, &[hardest_board(&lawless).unwrap()]),
        ["Expert/Lawless"]
    );
    assert_eq!(
        names(&hold, &play_order(&hold, 0..hold.len())),
        [
            "Easy/Standard",
            "Normal/Standard",
            "Hard/Standard",
            "Expert/Standard",
            "ExpertPlus/Standard",
            "Easy/NoArrows",
            "Normal/NoArrows",
            "Hard/NoArrows",
            "Expert/NoArrows",
            "ExpertPlus/NoArrows",
            "ExpertPlus/Lawless",
            "Expert/ReBeat_Standard"
        ]
    );
    let pool = boards("pool");
    let picks = [
        ("hard".to_owned(), "Standard".to_owned()),
        ("easy".to_owned(), "Standard".to_owned()),
    ];
    let mode = |picks: &[(String, String)], mode| names(&pool, &mode_boards(&pool, picks, mode));
    assert_eq!(mode(&picks, DifficultyMode::Top), ["ExpertPlus/Standard"]);
    assert_eq!(
        mode(&picks, DifficultyMode::Playlist),
        ["Easy/Standard", "Hard/Standard"]
    );
    assert_eq!(mode(&[], DifficultyMode::Playlist), ["ExpertPlus/Standard"]);
    assert_eq!(
        mode(&picks, DifficultyMode::All),
        ["Easy/Standard", "Hard/Standard", "ExpertPlus/Standard"]
    );
    assert!(mode_boards(&[], &picks, DifficultyMode::Top).is_empty());
    assert_eq!(hardest_board(&[]), None);
}

#[test]
fn boards_from_the_api() {
    let read = Board::from_json(&parse(
        r#"{"id":"x","difficulty":{"difficultyName":"ExpertPlus","modeName":"Lawless","value":9,"mode":7,"stars":6.5}}"#,
    ));
    assert_eq!(read, board("ExpertPlus", "Lawless", 9.0, 7.0));
    let bare = Board::from_json(&parse(r#"{"difficulty":{"difficultyName":"Hard"}}"#));
    assert_eq!(
        (
            bare.mode_name.as_str(),
            bare.value.is_nan(),
            bare.mode.is_nan()
        ),
        ("", true, true)
    );
    // an entry names its board case aside; an entry without a difficulty or mode names none
    assert!(read.is("expertplus", "LAWLESS"));
    assert!(!read.is("ExpertPlus", ""));
    assert!(!read.is("", "Lawless"));
    assert!(!read.is("Expert", "Lawless"));
}

#[test]
fn paths_as_the_page() {
    assert_eq!(read_path("106443"), "/v2/playlist/106443");
    assert_eq!(
        read_path("0F7F4C1E2C8D4B4A9B1E3F1D2C3B4A5E"),
        "/v2/playlist/guid/0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e"
    );
    assert_eq!(read_path("a b"), "/v2/playlist/guid/a%20b");
    assert_eq!(
        scores_path(
            "106443",
            &[100.0, 101.0, 102.0],
            "nomods",
            DifficultyMode::Top
        ),
        "/v2/playlist/106443/scores?itemIds=100%2C101%2C102&pick=nomods&allDifficulties=false"
    );
    assert_eq!(
        scores_path("106443", &[7.0], "a b&c", DifficultyMode::All),
        "/v2/playlist/106443/scores?itemIds=7&pick=a+b%26c&allDifficulties=true"
    );
    for (host, want) in [
        ("replayer.beatleader.com", "https://beatleader.com"),
        ("replay.beatleader.net", "https://beatleader.net"),
        ("replay.beatleader.xyz", "https://beatleader.xyz"),
        ("localhost:3020", "https://beatleader.xyz"),
    ] {
        assert_eq!(website_url(host), want, "{host}");
    }
    assert_eq!(
        open_error(Some(401), false),
        "This playlist is private. If it was shared with you, log in on BeatLeader."
    );
    assert_eq!(
        open_error(Some(404), true),
        "This link was turned off or replaced."
    );
    assert_eq!(open_error(Some(404), false), "Playlist not found.");
    assert_eq!(open_error(None, false), "Couldn't load the playlist.");
}

#[test]
fn edits_as_the_page() {
    let request = |edit: Edit| {
        (
            edit.method(),
            edit.path(),
            edit.body().map(|body| body.stringify()),
        )
    };
    assert_eq!(
        request(Edit::Info {
            title: "T".into(),
            description: "D".into()
        }),
        (
            "PATCH",
            String::new(),
            Some(r#"{"title":"T","description":"D"}"#.into())
        )
    );
    assert_eq!(
        request(Edit::Visibility { public: false }),
        ("PATCH", String::new(), Some(r#"{"isPublic":false}"#.into()))
    );
    assert_eq!(request(Edit::Cover), ("PUT", "/cover".into(), None));
    assert_eq!(
        request(Edit::MoveItem {
            item: 4.0,
            after: None
        }),
        ("POST", "/items/4/move?afterItemId=0".into(), None)
    );
    assert_eq!(
        request(Edit::MoveItem {
            item: 4.0,
            after: Some(12.0)
        }),
        ("POST", "/items/4/move?afterItemId=12".into(), None)
    );
    assert_eq!(
        request(Edit::RemoveItem { item: 2.0 }),
        ("DELETE", "/items/2".into(), None)
    );
    assert_eq!(
        request(Edit::ItemNote {
            item: 1.0,
            description: "n".into()
        }),
        (
            "PATCH",
            "/items/1".into(),
            Some(r#"{"description":"n"}"#.into())
        )
    );
    assert_eq!(MAX_COVER_BYTES, 5242880.0);
}

/// [count, from, target, after] -> the new order and the row the moved one follows
type MoveCase = (usize, usize, usize, bool);
type Moved = (&'static [usize], Option<usize>);

#[test]
fn moves_as_the_page() {
    let cases: &[(MoveCase, Option<Moved>)] = &[
        ((3, 0, 0, true), None),
        ((3, 0, 1, false), None),
        ((3, 0, 1, true), Some((&[1, 0, 2], Some(1)))),
        ((3, 2, 0, false), Some((&[2, 0, 1], None))),
        ((3, 2, 0, true), Some((&[0, 2, 1], Some(0)))),
        ((4, 1, 3, true), Some((&[0, 2, 3, 1], Some(3)))),
        ((4, 3, 2, true), None),
        ((2, 1, 5, true), None),
    ];
    for &((count, from, target, after), want) in cases {
        let got = moved(count, from, target, after);
        assert_eq!(
            got.as_ref()
                .map(|(order, follows)| (order.as_slice(), *follows)),
            want,
            "{count} {from} {target} {after}"
        );
    }
}

#[test]
fn badges_as_the_page() {
    for ((difficulty, mode), (text, color)) in [
        (("ExpertPlus", "Standard"), ("Expert+", Some("#8f48db"))),
        (
            ("expertplus", "Lawless"),
            ("Lawless Expert+", Some("#8f48db")),
        ),
        (("Hard", ""), ("Hard", Some("tomato"))),
        (
            ("EASY", "NoArrows"),
            ("NoArrows Easy", Some("MediumSeaGreen")),
        ),
        (("Expert+", "Standard"), ("Expert+", None)),
        (("?", "NoArrows"), ("NoArrows ?", None)),
        (("undefined", ""), ("undefined", None)),
    ] {
        assert_eq!(
            difficulty_badge(difficulty, mode),
            (text.to_owned(), color),
            "{difficulty} {mode}"
        );
    }
}

#[test]
fn texts_as_the_page() {
    assert_eq!(note_change("  same ", "same"), None);
    assert_eq!(note_change(" new\n", "old"), Some("new".into()));
    assert_eq!(note_change("", ""), None);
    assert_eq!(copy_message(0), "Copied to your playlists.");
    assert_eq!(
        copy_message(1),
        "Copied to your playlists. 1 replay you can't watch were left out."
    );
    assert_eq!(
        copy_message(3),
        "Copied to your playlists. 3 replays you can't watch were left out."
    );
    assert_eq!(
        copy_error(Some(401), ""),
        "Log in on BeatLeader to copy playlists."
    );
    assert_eq!(copy_error(Some(409), "Too many"), "Too many");
    assert_eq!(copy_error(Some(500), "x"), "Couldn't copy the playlist.");
}

#[test]
fn the_picker_as_the_page() {
    let now = 1765000000000.0;
    let playlist = |text: &str| is_editable_replay_playlist(&parse(text), now);
    assert!(playlist(r#"{"type":"replays","role":"owner"}"#));
    assert!(playlist(
        r#"{"type":"replays","role":"editor","vote":null}"#
    ));
    assert!(!playlist(r#"{"type":"maps","role":"owner"}"#));
    assert!(!playlist(r#"{"type":"replays","role":"viewer"}"#));
    assert!(!playlist(
        r#"{"type":"replays","role":"owner","vote":{"active":true}}"#
    ));
    assert!(playlist(
        r#"{"type":"replays","role":"owner","vote":{"active":true,"endsAt":1764999999}}"#
    ));
    let cover = |text: &str| playlist_cover_on(&parse(text), "https://beatleader.net");
    assert_eq!(cover(r#"{"cover":"c.png"}"#), "c.png");
    assert_eq!(
        cover(r#"{"cover":""}"#),
        "https://beatleader.net/assets/defaultplaylisticon.png"
    );
    let mine = UserPlaylist::from_json(&parse(
        r#"{"id":5,"items":[{"id":1,"replayType":"attempt","replayId":42},{"id":2,"replayType":"score","replayId":42}]}"#,
    ));
    let score = |id| ReplayRef {
        replay_type: "score".parse().unwrap(),
        id,
    };
    assert_eq!(mine.entry_index(score(42.0)), Some(1));
    assert_eq!(mine.entry_index(score(43.0)), None);
}

#[test]
fn the_page_parses_the_sync_url() {
    let text = r#"{"customData":{"syncURL":"https://BeatLeader.com/x/7"},"songs":[]}"#;
    let mut seen = Vec::new();
    let read = read_bplist_with(text, "a.bplist", |url| {
        seen.push(url.to_owned());
        Some("7".into())
    });
    assert_eq!(read, Ok(Bplist::Remote("7".into())));
    assert_eq!(seen, ["https://BeatLeader.com/x/7"]);
    let none = read_bplist_with(text, "a.bplist", |_| None).unwrap();
    assert!(matches!(none, Bplist::Local { ref title, .. } if title == "a"));
}

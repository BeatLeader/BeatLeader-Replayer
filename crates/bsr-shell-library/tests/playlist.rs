//! playlist against the page's JS (tests/fixtures/js-playlist.json); the app's .bplist writer read back.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::playlist::{pick_score, read_bplist, write_bplist, Bplist, MapItem};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-playlist.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-playlist.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

#[test]
fn bplists_as_the_page() {
    let fx = fixture();
    let cases = fx.get("texts").and_then(Json::as_array).unwrap();
    assert!(cases.len() >= 7);
    for c in cases {
        let c = c.as_array().unwrap();
        let (text, name, want) = (c[0].as_str().unwrap(), c[1].as_str().unwrap(), &c[2]);
        match read_bplist(text, name).unwrap() {
            Bplist::Remote(id) => assert_eq!(
                Some(id.as_str()),
                want.get("id").and_then(Json::as_str),
                "{text}"
            ),
            Bplist::Local {
                title,
                author,
                description,
                cover,
                items,
            } => {
                assert!(
                    want.get("id").is_some_and(|v| matches!(v, Json::Null)),
                    "{text}: the page read a BeatLeader id"
                );
                assert_eq!(
                    Some(title.as_str()),
                    want.get("title").and_then(Json::as_str),
                    "title {text}"
                );
                assert_eq!(
                    Some(author.as_str()),
                    want.get("author").and_then(Json::as_str),
                    "author {text}"
                );
                assert_eq!(
                    Some(description.as_str()),
                    want.get("description").and_then(Json::as_str),
                    "description {text}"
                );
                assert_eq!(
                    Some(cover.as_str()),
                    want.get("cover").and_then(Json::as_str),
                    "cover {text}"
                );
                let wi = want.get("items").and_then(Json::as_array).unwrap();
                assert_eq!(items.len(), wi.len(), "items {text}");
                for (it, w) in items.iter().zip(wi) {
                    assert_eq!(it.id as f64, w.get("id").and_then(Json::as_f64).unwrap());
                    assert_eq!(Some(it.hash.as_str()), w.get("hash").and_then(Json::as_str));
                    assert_eq!(it.key.as_deref(), w.get("key").and_then(Json::as_str));
                    assert_eq!(
                        Some(it.song_name.as_str()),
                        w.get("songName").and_then(Json::as_str)
                    );
                    assert_eq!(
                        Some(it.level_author_name.as_str()),
                        w.get("levelAuthorName").and_then(Json::as_str)
                    );
                    let wd: Vec<(String, String)> = w
                        .get("difficulties")
                        .and_then(Json::as_array)
                        .unwrap()
                        .iter()
                        .map(|d| {
                            (
                                d.get("name")
                                    .and_then(Json::as_str)
                                    .unwrap_or("undefined")
                                    .to_owned(),
                                d.get("characteristic")
                                    .and_then(Json::as_str)
                                    .unwrap()
                                    .to_owned(),
                            )
                        })
                        .collect();
                    assert_eq!(it.difficulties, wd, "difficulties {text}");
                }
            }
            Bplist::Replays { .. } => panic!("{text}: a .bplist read as a replay playlist"),
        }
    }
}

#[test]
fn bsorlists_as_the_page() {
    let fx = fixture();
    let cases = fx.get("bsorlists").and_then(Json::as_array).unwrap();
    assert!(cases.len() >= 5);
    let text_of = |v: Option<&Json>| {
        v.filter(|x| !matches!(x, Json::Null))
            .map(Json::to_js_string)
    };
    let mut seen = 0;
    for c in cases {
        let c = c.as_array().unwrap();
        let (text, name, want) = (c[0].as_str().unwrap(), c[1].as_str().unwrap(), &c[2]);
        match read_bplist(text, name).unwrap() {
            Bplist::Remote(id) => assert_eq!(
                Some(id.as_str()),
                want.get("id").and_then(Json::as_str),
                "{name}"
            ),
            Bplist::Replays {
                title,
                author,
                description,
                cover,
                items,
            } => {
                assert_eq!(
                    want.get("type").and_then(Json::as_str),
                    Some("replays"),
                    "{name}"
                );
                assert_eq!(
                    Some(title.as_str()),
                    want.get("title").and_then(Json::as_str),
                    "title {name}"
                );
                assert_eq!(
                    Some(author.as_str()),
                    want.get("author").and_then(Json::as_str),
                    "author {name}"
                );
                assert_eq!(
                    Some(description.as_str()),
                    want.get("description").and_then(Json::as_str),
                    "description {name}"
                );
                assert_eq!(
                    Some(cover.as_str()),
                    want.get("cover").and_then(Json::as_str),
                    "cover {name}"
                );
                let wi = want.get("items").and_then(Json::as_array).unwrap();
                assert_eq!(items.len(), wi.len(), "items {name}");
                for (it, w) in items.iter().zip(wi) {
                    let lb = w.get("leaderboard").unwrap();
                    let at = format!("{name} item {}", it.id);
                    assert_eq!(
                        it.id as f64,
                        w.get("id").and_then(Json::as_f64).unwrap(),
                        "{at}"
                    );
                    assert_eq!(
                        Some(it.replay_type.as_str()),
                        w.get("replayType").and_then(Json::as_str),
                        "{at}"
                    );
                    assert_eq!(
                        Some(it.replay_id),
                        w.get("replayId").and_then(Json::as_f64),
                        "{at}"
                    );
                    assert_eq!(it.score_id, text_of(w.get("scoreId")), "scoreId {at}");
                    assert_eq!(it.replay, text_of(w.get("replay")), "replay {at}");
                    assert_eq!(Some(&Json::Bool(it.hidden)), w.get("hidden"), "hidden {at}");
                    assert_eq!(
                        it.description,
                        text_of(w.get("description")),
                        "description {at}"
                    );
                    let wp = w
                        .get("player")
                        .filter(|p| !matches!(p, Json::Null))
                        .map(|p| {
                            (
                                text_of(p.get("id")),
                                text_of(p.get("name")).unwrap_or_default(),
                            )
                        });
                    assert_eq!(it.player, wp, "player {at}");
                    assert_eq!(it.leaderboard_id, text_of(lb.get("id")), "leaderboard {at}");
                    assert_eq!(
                        Some(it.song_name.clone()),
                        text_of(lb.get("songName")),
                        "songName {at}"
                    );
                    assert_eq!(
                        Some(it.mapper.clone()),
                        text_of(lb.get("mapper")),
                        "mapper {at}"
                    );
                    assert_eq!(
                        it.cover_image,
                        text_of(lb.get("coverImage")),
                        "coverImage {at}"
                    );
                    assert_eq!(
                        Some(it.difficulty.clone()),
                        text_of(lb.get("difficultyName")),
                        "difficultyName {at}"
                    );
                    assert_eq!(
                        Some(it.mode.clone()),
                        text_of(lb.get("modeName")),
                        "modeName {at}"
                    );
                    seen += 1;
                }
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    assert!(seen >= 7, "{seen} items compared");
}

#[test]
fn picks_as_the_page() {
    let fx = fixture();
    for c in fx.get("picks").and_then(Json::as_array).unwrap() {
        let c = c.as_array().unwrap();
        let list = c[0].as_array().unwrap();
        let got = pick_score(list, c[1].as_str().unwrap())
            .cloned()
            .unwrap_or(Json::Null);
        assert_eq!(got, c[2], "{}", Json::Arr(c.to_vec()).stringify());
    }
}

#[test]
fn own_playlists_read_back() {
    let items = vec![
        MapItem {
            id: 1,
            hash: "abcdef0123456789abcdef0123456789abcdef01".into(),
            key: Some("1a2b".into()),
            song_name: "Song".into(),
            level_author_name: "Mapper".into(),
            difficulties: vec![("ExpertPlus".into(), "Standard".into())],
            score_id: Some("4863480".into()),
        },
        MapItem {
            id: 2,
            hash: "ffffffffffffffffffffffffffffffffffffffff".into(),
            key: None,
            song_name: String::new(),
            level_author_name: String::new(),
            difficulties: Vec::new(),
            score_id: None,
        },
    ];
    let text = write_bplist("Mine", "me", "", &items);
    assert_eq!(
        read_bplist(&text, "x.bplist").unwrap(),
        Bplist::Local {
            title: "Mine".into(),
            author: "me".into(),
            description: String::new(),
            cover: String::new(),
            items
        }
    );
}

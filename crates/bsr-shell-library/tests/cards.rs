//! cards against tests/fixtures/js-cards.json (what info.ts and info.svelte.ts computed).

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::cards::{self, Facts, PlayerLine, StatIcon};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-cards.json");
    json::parse(&std::fs::read_to_string(path).expect("tests/fixtures/js-cards.json")).unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

fn get<'a>(v: &'a Json, key: &str) -> &'a Json {
    v.get(key).unwrap_or(&Json::Null)
}

fn s(v: &Json) -> &str {
    v.as_str().unwrap_or("")
}

/// The fixture's numbers; non-finite ones and -0 are {num: "..."}, anything else as given.
fn value(v: &Json) -> Option<f64> {
    match v {
        Json::Num(n) => Some(*n),
        Json::Obj(_) => match v.get("num").and_then(Json::as_str) {
            Some("Infinity") => Some(f64::INFINITY),
            Some("-Infinity") => Some(f64::NEG_INFINITY),
            Some("-0") => Some(-0.0),
            _ => Some(f64::NAN),
        },
        _ => None,
    }
}

#[test]
fn numbers_as_info_ts() {
    let fx = fixture();
    for c in arr(get(&fx, "grouped")) {
        let c = arr(c);
        let v = value(&c[0]);
        assert_eq!(cards::grouped_value(v, 0), s(&c[1]), "{}", c[0].stringify());
        assert_eq!(
            cards::grouped_value(v, 2),
            s(&c[2]),
            "{} (2)",
            c[0].stringify()
        );
    }
    for c in arr(get(&fx, "fixed")) {
        let c = arr(c);
        let v = value(&c[0]);
        assert_eq!(cards::fixed(v, 2), s(&c[1]), "{}", c[0].stringify());
        assert_eq!(cards::fixed(v, 0), s(&c[2]), "{} (0)", c[0].stringify());
    }
    for c in arr(get(&fx, "thousands")) {
        let c = arr(c);
        assert_eq!(
            cards::thousands(value(&c[0]).unwrap()),
            s(&c[1]),
            "{}",
            c[0].stringify()
        );
    }
    for c in arr(get(&fx, "jd")) {
        let c = arr(c);
        let n = |v: &Json| value(v).unwrap_or(0.0);
        let got = cards::default_jump_distance(n(&c[0]), n(&c[1]), n(&c[2]));
        assert_eq!(got, value(&c[3]), "{}", Json::Arr(c.to_vec()).stringify());
    }
    for c in arr(get(&fx, "diffTexts")) {
        let c = arr(c);
        assert_eq!(
            cards::difficulty_text(c[0].as_str(), c[1].as_str()),
            s(&c[2])
        );
    }
    for c in arr(get(&fx, "titles")) {
        let c = arr(c);
        let song = cards::Song {
            name: s(get(&c[0], "name")).into(),
            sub_name: s(get(&c[0], "subName")).into(),
            author: s(get(&c[0], "author")).into(),
            mapper: s(get(&c[0], "mapper")).into(),
        };
        let t = cards::page_title(
            &song,
            s(&c[1]),
            c[2].as_str(),
            c[3].as_str(),
            c[4] == Json::Bool(true),
        );
        assert_eq!(t.title, s(get(&c[5], "title")));
        assert_eq!(t.description, s(get(&c[5], "description")));
        assert_eq!(t.album, s(get(&c[5], "album")));
    }
}

#[test]
fn cards_as_info_svelte_ts() {
    let fx = fixture();
    for run in arr(get(&fx, "runs")) {
        let name = s(get(run, "name"));
        let state = get(run, "state");
        let (mut score, mut replay, mut session, mut board, mut player) =
            (None, None, None, None, None);
        let mut hash = String::new();
        let mut outdated = false;
        for step in arr(get(run, "steps")) {
            let step = arr(step);
            match s(&step[0]) {
                "score" => {
                    score = Some(&step[1]);
                    player = step[1].get("player");
                }
                "replayInfo" => {
                    replay = Some(&step[1]);
                    hash = cards::replay_hash(
                        &step[1]
                            .get("hash")
                            .map_or_else(String::new, Json::to_js_string),
                    );
                }
                "preview" => hash = cards::replay_hash(s(get(&step[1], "hash"))),
                "session" => session = Some(&step[1]),
                "lb" => board = Some(&step[1]),
                "setPlayer" => player = Some(&step[1]),
                "mapSource" => outdated = cards::outdated(step[1].as_str(), &hash),
                other => panic!("{other}"),
            }
        }
        assert_eq!(hash, s(get(state, "hash")), "{name}");
        assert_eq!(Json::Bool(outdated), *get(state, "outdated"), "{name}");
        let facts = Facts {
            score,
            player,
            replay,
            session,
            board,
            difficulty: get(state, "difficulty").as_str(),
            mode: get(state, "mode").as_str(),
            label: get(state, "label").as_str(),
            modifiers: s(get(state, "modifierText")),
            outdated,
        };
        let shown = get(run, "shownPlayer");
        assert_eq!(
            facts.shown_player().map(|(n, _)| n),
            shown.get("name").map(|n| n.to_js_string()),
            "{name}"
        );
        assert_eq!(
            facts.difficulty_badge(),
            s(get(run, "difficultyBadge")),
            "{name}"
        );
        assert_eq!(facts.player_sub(), s(get(run, "playerSub")), "{name}");
        let badges: Vec<String> = facts
            .song_badges()
            .iter()
            .map(|b| {
                format!(
                    "{}|{}|{}|{:?}|{}",
                    b.text,
                    b.title,
                    b.class.css(),
                    b.background,
                    b.star
                )
            })
            .collect();
        let want: Vec<String> = arr(get(run, "songBadges"))
            .iter()
            .map(|b| {
                format!(
                    "{}|{}|{}|{:?}|{}",
                    s(get(b, "text")),
                    s(get(b, "title")),
                    s(get(b, "class")),
                    b.get("background").map(s),
                    get(b, "star") == &Json::Bool(true)
                )
            })
            .collect();
        assert_eq!(badges, want, "{name}");
        let types: Vec<f64> = facts.map_types().iter().map(|t| f64::from(t.bit)).collect();
        let want: Vec<f64> = arr(get(run, "mapTypes"))
            .iter()
            .filter_map(Json::as_f64)
            .collect();
        assert_eq!(types, want, "{name}");
        let stats: Vec<String> = facts
            .map_stats()
            .iter()
            .map(|l| {
                let icon = match l.icon {
                    StatIcon::Fa(n) => format!("fa:{n}"),
                    StatIcon::File(n) => format!("file:{n}"),
                };
                let parts: Vec<String> = l
                    .parts
                    .iter()
                    .map(|p| format!("{}={}|{}|{}", p.label, p.value, p.title, p.after))
                    .collect();
                format!("{icon} {}", parts.join(" "))
            })
            .collect();
        let want: Vec<String> = arr(get(run, "mapStats"))
            .iter()
            .map(|l| {
                let icon = get(l, "icon");
                let icon = match icon.get("fa") {
                    Some(n) => format!("fa:{}", s(n)),
                    None => format!("file:{}", s(get(icon, "file"))),
                };
                let parts: Vec<String> = arr(get(l, "parts"))
                    .iter()
                    .map(|p| {
                        format!(
                            "{}={}|{}|{}",
                            s(get(p, "label")),
                            s(get(p, "value")),
                            s(get(p, "title")),
                            get(p, "after") == &Json::Bool(true)
                        )
                    })
                    .collect();
                format!("{icon} {}", parts.join(" "))
            })
            .collect();
        assert_eq!(stats, want, "{name}");
        let badges: Vec<String> = facts
            .player_badges()
            .iter()
            .map(|b| format!("{}|{}|{}", b.text, b.title, b.class.css()))
            .collect();
        let want: Vec<String> = arr(get(run, "playerBadges"))
            .iter()
            .map(|b| {
                format!(
                    "{}|{}|{}",
                    s(get(b, "text")),
                    s(get(b, "title")),
                    s(get(b, "class"))
                )
            })
            .collect();
        assert_eq!(badges, want, "{name}");
        if let Some(ranks) = get(run, "playerRanks").as_array() {
            let want: Vec<&str> = ranks.iter().map(s).collect();
            // the profile, else the replay's name only
            let shown_profile = player.or(None);
            assert_eq!(Facts::player_ranks(shown_profile), want, "{name}");
        }
        let stats: Vec<String> = facts
            .player_stats()
            .iter()
            .map(|p| format!("{}={}|{}", p.label, p.value, p.class.css()))
            .collect();
        let want: Vec<String> = arr(get(run, "playerStats"))
            .iter()
            .map(|p| {
                format!(
                    "{}={}|{}",
                    s(get(p, "label")),
                    s(get(p, "value")),
                    s(get(p, "class"))
                )
            })
            .collect();
        assert_eq!(stats, want, "{name}");
        let lines: Vec<String> = facts
            .player_lines()
            .iter()
            .map(|l| match l {
                PlayerLine::Played { .. } => "Played ".to_owned(),
                PlayerLine::On { headset } => format!("On |{headset}"),
                PlayerLine::Game { text } => text.clone(),
            })
            .collect();
        let want: Vec<String> = arr(get(run, "playerLines"))
            .iter()
            .map(|l| match l.get("bold") {
                Some(b) => format!("{}|{}", s(get(l, "text")), s(b)),
                None => s(get(l, "text")).to_owned(),
            })
            .collect();
        assert_eq!(lines, want, "{name}");
        let host = "replayer.beatleader.com";
        let leaderboard = get(state, "leaderboardId").as_str();
        let key = get(state, "key").as_str();
        let link = leaderboard
            .map(|id| cards::leaderboard_url(host, id))
            .or_else(|| key.map(cards::beatsaver_url));
        assert_eq!(
            link.as_deref(),
            get(run, "songLink").get("href").and_then(Json::as_str),
            "{name}"
        );
        let player_link = player.map(|p| cards::player_url(host, p));
        assert_eq!(
            player_link.as_deref(),
            get(run, "playerLink").as_str(),
            "{name}"
        );
        let song = get(state, "song");
        let title = s(get(run, "title"));
        if !s(get(song, "name")).is_empty() {
            let t = cards::page_title(
                &cards::Song {
                    name: s(get(song, "name")).into(),
                    sub_name: s(get(song, "subName")).into(),
                    author: s(get(song, "author")).into(),
                    mapper: s(get(song, "mapper")).into(),
                },
                &player.map_or_else(String::new, |p| {
                    p.get("name").map_or_else(String::new, Json::to_js_string)
                }),
                facts.difficulty,
                facts.mode,
                get(state, "isPreview") == &Json::Bool(true),
            );
            assert_eq!(t.title, title, "{name}");
        } else {
            assert_eq!(title, "", "{name}");
        }
    }
}

//! tools/query-tests.mjs's cases for the page's own query: the same inputs, the same results.

use bsr_shell_core::query::*;

#[test]
fn page_url() {
    let l = |s: &str| load_of(&Params::parse(s));
    assert_eq!(l(""), None, "empty URL");
    assert_eq!(l("?scoreId=&id="), None, "empty values");
    assert_eq!(
        l("?scoreId=12"),
        Some(Load::Score {
            score_id: "12".into(),
            playlist: None
        })
    );
    assert_eq!(
        l("?id=3F2A1&difficulty=expert%2B&mode=Standard"),
        Some(Load::Preview {
            source: MapSource::Key("3f2a1".into()),
            difficulty: Some("expert+".into()),
            mode: Some("Standard".into())
        })
    );
    assert_eq!(
        l("?hash=0123456789ABCDEF0123456789ABCDEF01234567"),
        Some(Load::Preview {
            source: MapSource::Hash("0123456789abcdef0123456789abcdef01234567".into()),
            difficulty: None,
            mode: None
        })
    );
    assert_eq!(
        l("?hash=KILLSHOT"),
        Some(Load::Preview {
            source: MapSource::Hash("KILLSHOT".into()),
            difficulty: None,
            mode: None
        }),
        "an official level's id keeps its case"
    );
    assert_eq!(
        l("?id=KILLSHOT&difficulty=ExpertPlus&mode=Standard"),
        Some(Load::Preview {
            source: MapSource::Hash("KILLSHOT".into()),
            difficulty: Some("ExpertPlus".into()),
            mode: Some("Standard".into())
        }),
        "an id that is no BeatSaver key is an official level's id"
    );
    assert_eq!(
        l("?mapLink=https%3A%2F%2Fr2cdn.beatsaver.com%2Fx.zip"),
        Some(Load::Preview {
            source: MapSource::Zip("https://r2cdn.beatsaver.com/x.zip".into()),
            difficulty: None,
            mode: None
        })
    );
    assert_eq!(
        l("?id=3f2a1&playerID=7"),
        Some(Load::PlayerScore {
            id: Some("3f2a1".into()),
            hash: None,
            player_id: "7".into(),
            difficulty: "ExpertPlus".into(),
            mode: "Standard".into(),
            context: "general".into()
        })
    );
    assert_eq!(
        l("?playlist=5"),
        Some(Load::Playlist {
            playlist: "5".into()
        })
    );
    assert_eq!(
        preview_query(
            &MapSource::Key("3f2a1".into()),
            Some("Expert"),
            Some("Standard")
        ),
        "id=3f2a1&difficulty=Expert&mode=Standard"
    );
    assert_eq!(
        preview_query(&MapSource::Zip("https://a.b/c d.zip".into()), None, None),
        "mapLink=https%3A%2F%2Fa.b%2Fc+d.zip"
    );
    assert_eq!(
        l(&format!(
            "?{}",
            preview_query(
                &MapSource::Hash("abc".into()),
                Some("Hard"),
                Some("OneSaber")
            )
        )),
        Some(Load::Preview {
            source: MapSource::Hash("abc".into()),
            difficulty: Some("Hard".into()),
            mode: Some("OneSaber".into())
        })
    );
}

#[test]
fn map_view_replay() {
    let l = |s: &str| load_of(&Params::parse(s));
    let ms = |id: &str, source: MapSource, d: Option<&str>, m: Option<&str>| {
        Some(Load::MapScore {
            score_id: id.into(),
            source,
            difficulty: d.map(Into::into),
            mode: m.map(Into::into),
        })
    };
    assert_eq!(
        l("?hash=KILLSHOT&difficulty=ExpertPlus&mode=Standard&scoreId=42"),
        ms(
            "42",
            MapSource::Hash("KILLSHOT".into()),
            Some("ExpertPlus"),
            Some("Standard")
        ),
        "map view replay by hash"
    );
    assert_eq!(
        l("?id=F91E&scoreId=7"),
        ms("7", MapSource::Key("f91e".into()), None, None),
        "map view replay by key"
    );
    assert_eq!(
        l("?id=f91e&playerID=7&scoreId=9"),
        Some(Load::Score {
            score_id: "9".into(),
            playlist: None
        }),
        "scoreId + playerID stays the old player"
    );
    assert_eq!(
        l("?hash=abc&scoreId=9&playlist=5"),
        Some(Load::Score {
            score_id: "9".into(),
            playlist: Some("5".into())
        }),
        "scoreId + playlist stays a playlist replay"
    );
    assert_eq!(
        map_score_query(
            &MapSource::Hash("abc".into()),
            Some("Expert"),
            Some("Standard"),
            "42"
        ),
        "hash=abc&difficulty=Expert&mode=Standard&scoreId=42",
        "map score query (hash)"
    );
    assert_eq!(
        map_score_query(
            &MapSource::Key("f91e".into()),
            Some("Hard"),
            Some("OneSaber"),
            "9"
        ),
        "id=f91e&difficulty=Hard&mode=OneSaber&scoreId=9",
        "map score query keeps the key"
    );
    assert_eq!(
        l(&format!(
            "?{}",
            map_score_query(
                &MapSource::Hash("abc".into()),
                Some("Hard"),
                Some("Lawless"),
                "5"
            )
        )),
        ms(
            "5",
            MapSource::Hash("abc".into()),
            Some("Hard"),
            Some("Lawless")
        ),
        "map score round trip"
    );
    assert!(matches!(
        parse_replay_query("https://replayer.beatleader.com/?hash=abc&scoreId=42"),
        Ok(ReplayQuery::Page {
            load: Load::MapScore { .. },
            ..
        })
    ));
    assert_eq!(
        parse_map_query("https://replayer.beatleader.com/?id=f91e&scoreId=42"),
        Err("That is a replay link: open it in the Replays tab.")
    );
}

#[test]
fn difficulty_pick() {
    let d = |name: &str, rank: i32| Difficulty {
        difficulty: name.into(),
        rank,
        label: None,
    };
    let sets = vec![
        DifficultySet {
            characteristic: "OneSaber".into(),
            difficulties: vec![d("Expert", 7)],
        },
        DifficultySet {
            characteristic: "Standard".into(),
            difficulties: vec![d("Normal", 3), d("ExpertPlus", 9), d("Hard", 5)],
        },
    ];
    let pick = |c: &str, d: &str, r: bool| {
        Some(Pick {
            characteristic: c.into(),
            difficulty: d.into(),
            requested: r,
        })
    };
    assert_eq!(
        pick_difficulty(&sets, None, None),
        pick("Standard", "ExpertPlus", false)
    );
    assert_eq!(
        pick_difficulty(&sets, Some("standard"), Some("hard")),
        pick("Standard", "Hard", true)
    );
    assert_eq!(
        pick_difficulty(&sets, Some("Standard"), Some("Expert+")),
        pick("Standard", "ExpertPlus", true)
    );
    assert_eq!(
        pick_difficulty(&sets, Some("Standard"), Some("Easy")),
        pick("Standard", "ExpertPlus", false)
    );
    assert_eq!(
        pick_difficulty(&sets, Some("OneSaber"), Some("Expert")),
        pick("OneSaber", "Expert", true)
    );
    let other = vec![
        DifficultySet {
            characteristic: "360Degree".into(),
            difficulties: vec![d("Hard", 5), d("Expert", 7)],
        },
        DifficultySet {
            characteristic: "Lawless".into(),
            difficulties: vec![d("ExpertPlus", 9)],
        },
    ];
    assert_eq!(
        pick_difficulty(&other, None, None),
        pick("360Degree", "Expert", false),
        "no Standard: first set"
    );
    assert_eq!(
        pick_difficulty(
            &[DifficultySet {
                characteristic: "Standard".into(),
                difficulties: vec![]
            }],
            None,
            None
        ),
        None
    );
    let bs = sets_from_beatsaver(&[
        ("Standard".into(), "Expert".into(), None),
        (
            "Standard".into(),
            "ExpertPlus".into(),
            Some("Hard core".into()),
        ),
        ("Lawless".into(), "Easy".into(), None),
    ]);
    assert_eq!(
        bs,
        vec![
            DifficultySet {
                characteristic: "Standard".into(),
                difficulties: vec![
                    d("Expert", 7),
                    Difficulty {
                        difficulty: "ExpertPlus".into(),
                        rank: 9,
                        label: Some("Hard core".into())
                    }
                ]
            },
            DifficultySet {
                characteristic: "Lawless".into(),
                difficulties: vec![d("Easy", 1)]
            },
        ]
    );
    let norm: Vec<Option<&str>> = ["expertplus", "Expert+", "E+", "HARD", "x"]
        .iter()
        .map(|n| normalize_difficulty(n))
        .collect();
    assert_eq!(
        norm,
        [
            Some("ExpertPlus"),
            Some("ExpertPlus"),
            Some("ExpertPlus"),
            Some("Hard"),
            None
        ]
    );
}

#[test]
fn view_switches() {
    let kinds: Vec<(&str, &str, u32)> = ObjectKind::ALL
        .iter()
        .map(|kind| (kind.name(), kind.setting_key(), kind.hidden_bit()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("notes", "showNotes", 1),
            ("bombs", "showBombs", 2),
            ("chains", "showChains", 4),
            ("arcs", "showArcs", 8),
            ("walls", "showWalls", 16),
            ("decor", "showDecorWalls", 128),
            ("sabers", "showSabers", 32),
            ("headset", "showHeadset", 64),
        ]
    );
    let codes = [
        None,
        Some("none"),
        Some("decor"),
        Some("all"),
        Some("Decor"),
        Some("x"),
        Some("nonInteractable"),
        Some("noninteractable"),
    ]
    .map(|value| ZenWalls::of_setting(value).code());
    assert_eq!(codes, [0, 0, 1, 2, 0, 0, 3, 0]);
    let zen_walls = |query: &str| view_of(&Params::parse(query)).zen_walls;
    for name in ["nonInteractable", "noninteractable", "%20NONINTERACTABLE"] {
        assert_eq!(
            zen_walls(&format!("zenWalls={name}")),
            Some(ZenWalls::NonInteractable),
            "{name}"
        );
    }
    let mask = |mode: &str| {
        hidden_mask(&|key: &str| match key {
            "lightshowMode" => Some(bsr_shell_core::json::Json::str(mode)),
            _ => Some(bsr_shell_core::json::Json::Bool(true)),
        })
    };
    assert_eq!(mask("full-lightshow"), 367);
    assert_eq!(mask("full"), 0);
    assert_eq!(mask("Full-Lightshow"), 0);
    assert_eq!(INTERACTABLE_WALLS, 256);
    let view = view_of(&Params::parse(
        "?zen=Yes&zenWalls=%20DECOR&hide=walls,%20Notes&hud=0",
    ));
    assert_eq!(
        view,
        View {
            zen: true,
            zen_walls: Some(ZenWalls::Decor),
            hide: vec![ObjectKind::Notes, ObjectKind::Walls],
            hud: Some(false),
            stream: false
        }
    );
    assert_eq!(view_of(&Params::parse("?hide=all")).hide, ObjectKind::ALL);
}

#[test]
fn live_loads() {
    let load = |query: &str| load_of(&Params::parse(query));
    let live = |id: &str| {
        Some(Load::Live {
            player_id: id.into(),
        })
    };
    let channel = "a".repeat(32);
    assert_eq!(load("live=abc_D-9&scoreId=5"), live("abc_D-9"));
    assert_eq!(load("live=%20abc%20"), live("abc"));
    assert_eq!(load(&format!("live={channel}")), live(&channel));
    assert_eq!(
        load(&format!("live={channel}a&scoreId=5")),
        Some(Load::Score {
            score_id: "5".into(),
            playlist: None
        })
    );
    assert_eq!(
        load("live=a.b&id=3f2a1"),
        Some(Load::Preview {
            source: MapSource::Key("3f2a1".into()),
            difficulty: None,
            mode: None
        })
    );
    assert_eq!(load("live=%C3%A9"), None);
    assert_eq!(load("live="), None);
    match parse_replay_query("https://replayer.beatleader.com/?live=abc&stream=1&overlayMode=x") {
        Ok(ReplayQuery::Page { query, load }) => {
            assert_eq!(query, "live=abc");
            assert_eq!(
                load,
                Load::Live {
                    player_id: "abc".into()
                }
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        parse_map_query("https://replayer.beatleader.com/?live=abc"),
        Err("That is a replay link: open it in the Replays tab.")
    );
}

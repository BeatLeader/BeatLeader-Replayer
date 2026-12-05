//! tools/query-tests.mjs's cases: the same inputs, the same results and messages.

use bsr_shell_core::query::*;

fn score(id: &str) -> Result<ReplayQuery, &'static str> {
    Ok(ReplayQuery::Score {
        score_id: id.into(),
    })
}

fn page_query(r: Result<ReplayQuery, &'static str>) -> String {
    match r {
        Ok(ReplayQuery::Page { query, .. }) => query,
        other => panic!("not a page: {other:?}"),
    }
}

#[test]
fn replays() {
    let r = parse_replay_query;
    assert_eq!(r(" 7794006 "), score("7794006"), "score id");
    assert_eq!(
        r("https://beatleader.com/score/35645648"),
        score("35645648"),
        "score page com"
    );
    assert_eq!(
        r("https://www.beatleader.xyz/score/123"),
        score("123"),
        "score page xyz"
    );
    assert_eq!(
        r("beatleader.com/score/42"),
        score("42"),
        "score page no scheme"
    );
    assert_eq!(
        page_query(r(
            "https://replay.beatleader.xyz/?scoreId=7794006&time=12345&speed=150"
        )),
        "scoreId=7794006&time=12345&speed=150"
    );
    assert_eq!(
        page_query(r(
            "https://replay.beatleader.com/?scoreId=5&jd=18.5&mode=Standard"
        )),
        "scoreId=5&jd=18.5&mode=Standard"
    );
    assert_eq!(
        page_query(r("https://replayx.beatleader.com/?scoreId=7794006&cpx=0.000&cpy=1.750&cpz=2.000&crx=0.000&cry=0.000&time=1000")),
        "scoreId=7794006&cpx=0.000&cpy=1.750&cpz=2.000&crx=0.000&cry=0.000&time=1000"
    );
    assert_eq!(
        page_query(r(
            "http://localhost:3020/?scoreId=1&t=50&bench=60&overlay=1&diag=1&time=5"
        )),
        "scoreId=1&time=5",
        "test switches dropped"
    );
    assert_eq!(
        page_query(r(
            "https://replayx.beatleader.com/?playlist=96124&scoreId=9"
        )),
        "playlist=96124&scoreId=9"
    );
    assert!(
        matches!(
            r("https://replay.beatleader.xyz/?link=https://cdn.replays.beatleader.xyz/a.bsor"),
            Ok(ReplayQuery::Page { .. })
        ),
        "link param"
    );
    assert_eq!(page_query(r("https://replay.beatleader.xyz/?id=3f2a1&playerID=76561198&difficulty=Expert&mode=Standard")), "id=3f2a1&playerID=76561198&difficulty=Expert&mode=Standard");
    match r("https://replay.beatleader.xyz/?hash=ABCDEF&playerID=7&difficulty=ExpertPlus&mode=Standard&context=nomods") {
        Ok(ReplayQuery::Page { load, .. }) => assert_eq!(load, Load::PlayerScore { id: None, hash: Some("ABCDEF".into()), player_id: "7".into(), difficulty: "ExpertPlus".into(), mode: "Standard".into(), context: "nomods".into() }),
        other => panic!("{other:?}"),
    }
    assert!(matches!(r("https://cdn.replays.beatleader.xyz/35645648-76561199108348236-ExpertPlus-Standard-631DEBC3.bsor"), Ok(ReplayQuery::Link { .. })), "bsor link");
    assert_eq!(
        r("https://example.com/files/my%20replay.bsor"),
        Ok(ReplayQuery::Link {
            link: "https://example.com/files/my%20replay.bsor".into()
        }),
        "bsor link anywhere"
    );
    assert!(
        matches!(
            r("https://example.com/a.bsortemp"),
            Ok(ReplayQuery::Link { .. })
        ),
        "bsortemp"
    );
    assert!(
        matches!(
            r("https://cdn.discordapp.com/attachments/1/2/replay.bsor?ex=1"),
            Ok(ReplayQuery::Link { .. })
        ),
        "discord bsor"
    );
    assert_eq!(
        r("0f7f4c1e-2c8d-4b4a-9b1e-3f1d2c3b4a5e"),
        Ok(ReplayQuery::Playlist {
            id: "0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e".into()
        }),
        "playlist guid"
    );
    assert_eq!(
        r("https://beatleader.com/playlist/96124"),
        Ok(ReplayQuery::Playlist { id: "96124".into() }),
        "playlist page"
    );
    assert_eq!(
        r("https://api.beatleader.com/playlist/guid/0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e"),
        Ok(ReplayQuery::Playlist {
            id: "0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e".into()
        }),
        "playlist api guid"
    );
    assert_eq!(
        r("https://api.beatleader.com/v2/playlist/123"),
        Ok(ReplayQuery::Playlist { id: "123".into() }),
        "playlist v2"
    );
    assert_eq!(
        r("https://replayx.beatleader.com/?id=3f2a1"),
        Err("That is a map link: open it in the Maps tab.")
    );
    assert_eq!(r("hello world"), Err("Not a score id or a link."));
    assert_eq!(r("  "), Err("Paste a score id or a link."));
    assert_eq!(
        r("https://example.com/page"),
        Err("This link names no replay.")
    );
}

#[test]
fn maps() {
    let m = parse_map_query;
    let key = |k: &str| Ok(MapQuery::Key { key: k.into() });
    let hash = "6f3e5a591648dbb927199c6deba7647ac85b341a";
    assert_eq!(m("3f2a1"), key("3f2a1"), "bsr key");
    assert_eq!(m("!bsr 3F2A1"), key("3f2a1"), "!bsr");
    assert_eq!(m("bsr 43a5d"), key("43a5d"), "bsr without !");
    assert_eq!(m("25f"), key("25f"), "digit key");
    assert_eq!(
        m("6F3E5A591648DBB927199C6DEBA7647AC85B341A"),
        Ok(MapQuery::Hash { hash: hash.into() }),
        "hash"
    );
    assert_eq!(
        m("custom_level_6f3e5a591648dbb927199c6deba7647ac85b341a"),
        Ok(MapQuery::Hash { hash: hash.into() }),
        "custom_level hash"
    );
    assert_eq!(
        m("https://beatsaver.com/maps/43a5d"),
        key("43a5d"),
        "beatsaver page"
    );
    assert_eq!(
        m("beatsaver.com/maps/43a5d/leaderboard"),
        key("43a5d"),
        "beatsaver page no scheme"
    );
    assert_eq!(
        m("https://beatsaver.com/beatmap/3f2a1"),
        key("3f2a1"),
        "beatsaver old page"
    );
    assert_eq!(
        m(&format!("https://r2cdn.beatsaver.com/{hash}.zip")),
        Ok(MapQuery::Zip {
            url: format!("https://r2cdn.beatsaver.com/{hash}.zip")
        }),
        "beatsaver cdn zip"
    );
    assert!(
        matches!(
            m(&format!("https://eu.cdn.beatsaver.com/{hash}.zip")),
            Ok(MapQuery::Zip { .. })
        ),
        "eu cdn zip"
    );
    assert!(
        matches!(
            m("https://example.com/maps/my map.zip"),
            Ok(MapQuery::Zip { .. })
        ),
        "zip anywhere"
    );
    assert!(
        matches!(
            m("https://cdn.discordapp.com/attachments/1/2/map.zip?ex=abc"),
            Ok(MapQuery::Zip { .. })
        ),
        "discord zip"
    );
    assert_eq!(
        m("https://beatleader.com/leaderboard/global/4d77bxx71/1"),
        Ok(MapQuery::Leaderboard {
            id: "4d77bxx71".into()
        })
    );
    assert_eq!(
        m("https://beatleader.xyz/leaderboard/clanranking/43a5dx91"),
        Ok(MapQuery::Leaderboard {
            id: "43a5dx91".into()
        })
    );
    assert_eq!(
        m("https://beatleader.com/leaderboard/approval/global/abc71"),
        Ok(MapQuery::Leaderboard { id: "abc71".into() })
    );
    match m("https://replayx.beatleader.com/?id=43a5d&difficulty=Expert&mode=Standard") {
        Ok(MapQuery::Page { query, .. }) => {
            assert_eq!(query, "id=43a5d&difficulty=Expert&mode=Standard")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        m("https://replayx.beatleader.com/?scoreId=5"),
        Err("That is a replay link: open it in the Replays tab.")
    );
    assert_eq!(
        m("https://beatsaver.com/profile/1"),
        Err("A BeatSaver link to a map page (beatsaver.com/maps/<key>) is needed.")
    );
    assert_eq!(m("not a map"), Err("Not a bsr code, a map hash or a link."));
}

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
        l("?hash=ABC"),
        Some(Load::Preview {
            source: MapSource::Hash("abc".into()),
            difficulty: None,
            mode: None
        })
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
        l("?hash=ABC&difficulty=ExpertPlus&mode=Standard&scoreId=42"),
        ms(
            "42",
            MapSource::Hash("abc".into()),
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
        parse_replay_query("https://replayx.beatleader.com/?hash=abc&scoreId=42"),
        Ok(ReplayQuery::Page {
            load: Load::MapScore { .. },
            ..
        })
    ));
    assert_eq!(
        parse_map_query("https://replayx.beatleader.com/?id=f91e&scoreId=42"),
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
fn overlay_switches_dropped() {
    assert_eq!(
        page_query(parse_replay_query(
            "https://replayx.beatleader.com/?scoreId=1&overlayMode=a&overlay=1&overlayHost=b&time=5"
        )),
        "scoreId=1&time=5"
    );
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
    match parse_replay_query("https://replayx.beatleader.com/?live=abc&stream=1&overlayMode=x") {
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
        parse_map_query("https://replayx.beatleader.com/?live=abc"),
        Err("That is a replay link: open it in the Replays tab.")
    );
}

#[test]
fn other_players_names() {
    let load = |query: &str| load_of(&Params::parse(query));
    let preview = |source: MapSource, mode: Option<&str>| {
        Some(Load::Preview {
            source,
            difficulty: None,
            mode: mode.map(Into::into),
        })
    };
    assert_eq!(
        load(&format!("map={}", "A".repeat(40))),
        preview(MapSource::Hash("a".repeat(40)), None)
    );
    assert_eq!(
        load("map=3F2A1&characteristic=OneSaber"),
        preview(MapSource::Key("3f2a1".into()), Some("OneSaber"))
    );
    assert_eq!(
        load("map=%20123456789"),
        preview(MapSource::Zip("123456789".into()), None)
    );
    assert_eq!(
        load("map=https://x.test/a.zip&bsor=https://x.test/b.bsor"),
        Some(Load::Files {
            map: "https://x.test/a.zip".into(),
            bsor: "https://x.test/b.bsor".into()
        })
    );
    let score = |id: &str| {
        Some(Load::Score {
            score_id: id.into(),
            playlist: None,
        })
    };
    assert_eq!(load("scoreIdBL=42"), score("42"));
    assert_eq!(load("scoreId=&scoreIdBL=42"), score("42"));
    assert_eq!(load("scoreId=5&scoreIdBL=42"), score("5"));
    assert_eq!(load("scoreId=%20&scoreIdBL=42"), None);
    assert_eq!(
        load("replayUrl=https://x.test/r.bsor"),
        Some(Load::Link {
            link: "https://x.test/r.bsor".into(),
            playlist: None
        })
    );
    assert_eq!(
        load("id=3f2a1&mode=Standard&characteristic=Lawless"),
        preview(MapSource::Key("3f2a1".into()), Some("Standard"))
    );
}

#[test]
fn javascript_whitespace() {
    assert_eq!(
        parse_replay_query("\u{feff}7794006\u{feff}"),
        score("7794006")
    );
    assert_eq!(
        parse_replay_query("\u{85}7794006"),
        Err("Not a score id or a link.")
    );
    let score_load = |id: &str| {
        Some(Load::Score {
            score_id: id.into(),
            playlist: None,
        })
    };
    assert_eq!(
        load_of(&Params::parse("scoreId=%C2%85")),
        score_load("\u{85}")
    );
    assert_eq!(
        load_of(&Params::parse("scoreId=%E3%80%805")),
        score_load("5")
    );
    assert_eq!(
        view_of(&Params::parse("hide=%C2%85notes,%E2%80%A8walls")).hide,
        vec![ObjectKind::Walls]
    );
    let zen_walls = |query: &str| view_of(&Params::parse(query)).zen_walls;
    assert_eq!(zen_walls("zenWalls=%EF%BB%BFall"), Some(ZenWalls::All));
    assert_eq!(zen_walls("zenWalls=%C2%85all"), None);
    for name in ["constructor", "toString", "__proto__"] {
        assert_eq!(zen_walls(&format!("zenWalls={name}")), None, "{name}");
    }
    assert_eq!(normalize_difficulty("\u{feff}hard"), Some("Hard"));
    assert_eq!(normalize_difficulty("\u{85}hard"), None);
    assert_eq!(
        parse_map_query("!bsr\u{3000}3f2a1"),
        Ok(MapQuery::Key {
            key: "3f2a1".into()
        })
    );
    assert_eq!(
        parse_map_query("!bsr\u{85}3f2a1"),
        Err("Not a bsr code, a map hash or a link.")
    );
}

#[test]
fn playlists() {
    assert_eq!(parse_playlist_id("96124"), Some("96124".into()));
    assert_eq!(
        parse_playlist_id(
            "https://replayx.beatleader.com/?playlist=0F7F4C1E-2C8D-4B4A-9B1E-3F1D2C3B4A5E"
        ),
        Some("0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e".into())
    );
}

#[test]
fn reads_the_panel_panes() {
    let panes = super::panes();
    let ids: Vec<&str> = panes.iter().map(|p| p.tab.id()).collect();
    for t in [
        "player",
        "notes",
        "sabers",
        "graphics",
        "environment",
        "colors",
        "hitscores",
        "camera",
        "audio",
        "playback",
        "timeline",
    ] {
        assert!(ids.contains(&t), "{t}: {ids:?}");
    }
    let rows = |id: &str| {
        panes
            .iter()
            .find(|p| p.tab.id() == id)
            .unwrap()
            .items
            .iter()
            .filter(|i| matches!(i, super::Item::Row { .. }))
            .count()
    };
    assert!(
        rows("player") >= 4 && rows("notes") >= 8 && rows("timeline") >= 7 && rows("colors") >= 5,
        "player {} notes {} timeline {} colors {}",
        rows("player"),
        rows("notes"),
        rows("timeline"),
        rows("colors")
    );
    let player = panes.iter().find(|p| p.tab == super::Tab::Player).unwrap();
    assert!(player.items.iter().any(|i| matches!(i, super::Item::Row { controls, .. } if matches!(controls[0], super::Control::Select { key: "noteJumpType", .. }))));
    assert_eq!(player.label, "Player");
    assert_eq!(player.icon, Some(crate::ui::icons::Icon::Gamepad));
    let colors = &panes
        .iter()
        .find(|p| p.tab == super::Tab::Colors)
        .unwrap()
        .items;
    let at = colors
        .iter()
        .position(|i| matches!(i, super::Item::Special(super::Special::ColorsProfile)))
        .unwrap();
    assert!(
        matches!(colors[at - 1], super::Item::Hint { .. })
            && matches!(colors[at - 2], super::Item::Header("Player's colors"))
    );
    assert!(matches!(
        colors.last(),
        Some(super::Item::Special(super::Special::ColorsReset))
    ));
    assert!(colors
        .iter()
        .any(|i| matches!(i, super::Item::Special(super::Special::ColorsScheme))));
    let scheme = super::scheme_cells();
    assert_eq!(
        scheme.iter().map(|c| (c.key, c.lights)).collect::<Vec<_>>(),
        [
            ("saberAColor", false),
            ("saberBColor", false),
            ("wallColor", false),
            ("redEventColor", true),
            ("blueEventColor", true),
            ("environment0BoostColor", true),
            ("environment1BoostColor", true)
        ]
    );
    assert!(!colors.iter().any(|i| matches!(i, super::Item::Row { controls, .. } if matches!(controls.as_slice(), [super::Control::Color("saberAColor")]))));
    let cells = super::profile_cells();
    assert_eq!(
        cells.iter().map(|c| c.key).collect::<Vec<_>>(),
        [
            "leftSaberColor",
            "rightSaberColor",
            "obstaclesColor",
            "environmentColor0",
            "environmentColor1",
            "environmentColorW",
            "environmentColor0Boost",
            "environmentColor1Boost",
            "environmentColorWBoost"
        ]
    );
    assert_eq!(
        (cells[0].label, cells[0].title),
        ("Left saber", "Left saber (saber A)")
    );
    for c in cells {
        assert!(
            bsr_shell_play::settings_apply::PROFILE_KEYS.contains(&c.key),
            "{}",
            c.key
        );
    }
}

#[test]
fn hint_parts_keep_their_marks() {
    let text: super::TextDef = serde_json::from_str(
        r#"["Scroll; \"Mouse wheel seeks\" in ", {"goto": "playback", "text": "Playback"}, " turns it ", {"b": "off"}, "."]"#,
    )
    .unwrap();
    let segs = super::hint_segs(Box::leak(Box::new(text)));
    let parts: Vec<(&str, bool, Option<super::Tab>)> =
        segs.iter().map(|s| (s.text, s.bold, s.goto)).collect();
    assert_eq!(
        parts,
        [
            ("Scroll; \"Mouse wheel seeks\" in ", false, None),
            ("Playback", false, Some(super::Tab::Playback)),
            (" turns it ", false, None),
            ("off", true, None),
            (".", false, None)
        ]
    );
}

#[test]
fn shows_the_trail_rows_by_type() {
    use super::{Control, Item};
    let sabers = &super::panes()
        .iter()
        .find(|p| p.tab == super::Tab::Sabers)
        .unwrap()
        .items;
    let key = |c: &Control| match c {
        Control::Check(k)
        | Control::Color(k)
        | Control::Range { key: k, .. }
        | Control::Select { key: k, .. }
        | Control::HighlightPaint { key: k, .. } => *k,
        Control::JumpDistance => "jd",
    };
    let shown = |trail: &str| -> Vec<(&'static str, &'static str)> {
        sabers
            .iter()
            .filter_map(|i| match i {
                Item::Row {
                    label,
                    when,
                    controls,
                    ..
                } if when.is_none_or(|w| {
                    w.shows(&|_| false, &|k, v| k == "trailType" && v == trail)
                }) =>
                {
                    Some((*label, key(&controls[0])))
                }
                _ => None,
            })
            .collect()
    };
    for (trail, length, intensity, width, td) in [
        ("bright", Some("gameTrailLength"), true, true, false),
        ("dim", Some("trailLength"), false, true, false),
        ("timeDependence", Some("trailLength"), false, true, true),
        ("slim", Some("trailLength"), false, true, false),
        ("none", None, false, false, false),
    ] {
        let rows = shown(trail);
        let lengths: Vec<&str> = rows
            .iter()
            .filter(|r| r.0 == "Trail length")
            .map(|r| r.1)
            .collect();
        assert_eq!(
            lengths,
            length.into_iter().collect::<Vec<_>>(),
            "{trail}: {rows:?}"
        );
        assert_eq!(
            rows.iter().any(|r| r.1 == "saberTrailIntensity"),
            intensity,
            "{trail}: {rows:?}"
        );
        assert_eq!(
            rows.iter().any(|r| r.1 == "trailWidth"),
            width,
            "{trail}: {rows:?}"
        );
        assert_eq!(
            rows.iter()
                .filter(|r| r.1 == "goodTdColor" || r.1 == "badTdColor")
                .count(),
            if td { 2 } else { 0 },
            "{trail}: {rows:?}"
        );
        for k in ["trailType", "tipTrail", "saberWidth"] {
            assert!(rows.iter().any(|r| r.1 == k), "{trail} {k}: {rows:?}");
        }
    }
}

#[test]
fn zen_rows_and_objects() {
    use super::{Control, Item, Only};
    let map = super::hand_built(super::Tab::MapView);
    let notes: Vec<&Item> = map
        .iter()
        .skip(1)
        .take_while(|i| !matches!(i, Item::Header(_)))
        .collect();
    let kinds: Vec<String> = notes
        .iter()
        .map(|i| match i {
            Item::Special(n) => format!("special {n:?}"),
            Item::Hint { only, .. } => format!("hint {only:?}"),
            Item::Row { only, controls, .. } => format!(
                "row {only:?} {:?}",
                controls.first().map(|c| matches!(
                    c,
                    Control::Select {
                        key: "zenWalls",
                        ..
                    }
                ))
            ),
            Item::Header(h) => format!("header {h}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "special MapViewNotes",
            "hint Some(Preview)",
            "row Some(Zen) Some(true)",
            "hint Some(Replay)"
        ]
    );
    assert!(
        Only::Zen.shows(true, true)
            && !Only::Zen.shows(true, false)
            && !Only::Zen.shows(false, true)
    );
    assert!(
        Only::Preview.shows(true, false)
            && !Only::Preview.shows(false, false)
            && Only::Replay.shows(false, false)
    );
    let player = &super::panes()
        .iter()
        .find(|p| p.tab == super::Tab::Player)
        .unwrap()
        .items;
    let at = player
        .iter()
        .position(|i| matches!(i, Item::Header("Objects")))
        .expect("the Objects section");
    let keys: Vec<&str> = player[at + 1..]
        .iter()
        .take_while(|i| !matches!(i, Item::Header(_)))
        .filter_map(|i| match i {
            Item::Row { controls, .. } => match controls.as_slice() {
                [Control::Check(k)] => Some(*k),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(
        keys,
        bsr_shell_core::query::ObjectKind::ALL.map(|kind| kind.setting_key())
    );
}

#[test]
fn composes_the_hand_built_tabs() {
    use super::{Control, Item};
    let heads = |items: &[Item]| {
        items
            .iter()
            .filter_map(|i| {
                if let Item::Header(t) = i {
                    Some(*t)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    let keys = |items: &[Item]| {
        items
            .iter()
            .flat_map(|i| {
                if let Item::Row { controls, .. } = i {
                    controls.iter().map(|c| format!("{c:?}")).collect()
                } else {
                    Vec::new()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let camera = super::hand_built(super::Tab::Camera);
    assert_eq!(
        heads(camera),
        [
            "Camera",
            "First person",
            "Top camera",
            "Right camera",
            "Back camera"
        ]
    );
    assert!(matches!(
        camera[1],
        Item::Special(super::Special::CameraModes)
    ));
    let k = keys(camera);
    for key in [
        "savedCameraDefault",
        "fov",
        "cameraZPosition",
        "cameraXRotation",
        "cameraUprightTilt",
        "cameraYRotation",
        "cameraZRotation",
        "forceForwardLookDirection",
        "saveFpvToggle",
        "orthographicBackPanY",
    ] {
        assert!(k.contains(&format!("\"{key}\"")), "{key}: {k}");
    }
    assert!(camera.iter().any(|i| matches!(
        i,
        Item::Row {
            when: Some(super::When::Switch("forceForwardLookDirection", true)),
            ..
        }
    )));
    let audio = super::hand_built(super::Tab::Audio);
    assert_eq!(
        heads(audio),
        ["Volume", "Hit sounds", "Speed", "Song in 3D"]
    );
    assert!(matches!(
        audio[1],
        Item::Special(super::Special::AudioVolume)
    ));
    let choice = audio
        .iter()
        .find_map(|i| {
            if let Item::Row { controls, .. } = i {
                controls.iter().find_map(|c| {
                    if let Control::Select {
                        key: "hitSoundChoice",
                        options,
                    } = c
                    {
                        Some(options.clone())
                    } else {
                        None
                    }
                })
            } else {
                None
            }
        })
        .unwrap();
    assert!(
        choice.len() == 9 && choice.last() == Some(&("custom", "Custom")),
        "{choice:?}"
    );
    let at = audio.iter().position(|i| matches!(i, Item::Row { controls, .. } if controls.iter().any(|c| matches!(c, Control::Select { key: "hitSoundChoice", .. })))).unwrap();
    assert!(matches!(
        audio[at + 1],
        Item::Special(super::Special::AudioCustomSound)
    ));
    assert!(keys(audio).contains("\"realHitsounds\""));
    let map = super::hand_built(super::Tab::MapView);
    assert_eq!(heads(map), ["Notes", "Seeking", "Bookmarks", "Your maps"]);
    assert!(
        matches!(map[1], Item::Special(super::Special::MapViewNotes))
            && matches!(
                map.last(),
                Some(Item::Special(super::Special::MapViewFolder))
            )
    );
    assert!(
        map.iter().any(|i| matches!(i, Item::Hint { .. }))
            && keys(map).contains("\"mapBookmarks\"")
    );
}

#[test]
fn timeline_offers_the_centred_time() {
    let timeline = super::panes()
        .iter()
        .find(|p| p.tab == super::Tab::Timeline)
        .unwrap();
    assert!(timeline.items.iter().any(|i| matches!(
        i,
        super::Item::Row { label: "Time in the middle", controls, .. }
            if matches!(controls.as_slice(), [super::Control::Check("barCenterTime")])
    )));
}

#[test]
fn preview_lane_rows_follow_the_lane() {
    let timeline = super::panes()
        .iter()
        .find(|p| p.tab == super::Tab::Timeline)
        .unwrap();
    let shown = |lane: &str, accurate: bool| -> Vec<&str> {
        timeline
            .items
            .iter()
            .filter_map(|i| match i {
                super::Item::Row {
                    label,
                    when: Some(when),
                    ..
                } => when
                    .shows(&|k| k == "timelinePreviewAccurate" && accurate, &|k, v| {
                        k == "timelinePreviewLane" && v == lane
                    })
                    .then_some(*label),
                _ => None,
            })
            .collect()
    };
    let all = ["Accurate", "Lane speed", "Lane speed unit"];
    assert_eq!(shown("static", true), ["Accurate"]);
    assert_eq!(shown("static", false), all);
    assert!(shown("animated", false).is_empty());
}

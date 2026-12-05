//! The page's trims and `\s` on JS's whitespace (U+FEFF is one, U+0085 is not), where the fixtures have no case: every
//! expectation from node running the page's JS.

use bsr_shell_library::mapsfolder::{matches_filter, parse_info, MapInfo};
use bsr_shell_library::playlist::{read_bplist, Bplist};

#[test]
fn bsorlist_items_trim_as_the_page() {
    let text = r#"{"replays":[
        {"id":"﻿7﻿","replayType":"score","replayUrl":"﻿https://cdn.replays.beatleader.com/a.bsor﻿","description":"﻿"},
        {"id":"\u00858","replayType":"score"},
        {"id":"9","replayType":"score","replayUrl":"\u0085https://cdn.replays.beatleader.com/b.bsor","description":"\u0085"},
        {"id":10,"replayType":"attempt","replayUrl":" https://x/c.bsor　","description":"　"}
    ]}"#;
    let Ok(Bplist::Replays { items, .. }) = read_bplist(text, "x.bsorlist") else {
        panic!("not a replay playlist");
    };
    let got: Vec<(f64, Option<&str>, Option<&str>)> = items
        .iter()
        .map(|i| (i.replay_id, i.replay.as_deref(), i.description.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            (7.0, Some("https://cdn.replays.beatleader.com/a.bsor"), None),
            (9.0, None, Some("\u{85}")),
            (10.0, Some("https://x/c.bsor"), None),
        ]
    );
}

#[test]
fn infos_and_filters_as_maps_folder_js() {
    let info = r#"{"_songName":"Song","_difficultyBeatmapSets":[]}"#;
    for (text, song) in [
        (format!("{info}\u{85}"), None),
        (format!("{info}\u{feff}"), Some("Song")),
        (format!("\u{85}{info}"), Some("Song")),
        (format!("\u{3000}{info}\u{2028}"), Some("Song")),
    ] {
        let got = parse_info(&text);
        assert_eq!(got.as_ref().map(|i| i.song.as_str()), song, "{text:?}");
    }
    let map = MapInfo {
        song: "x\u{feff}y".into(),
        ..parse_info(info).unwrap()
    };
    for (query, want) in [
        ("a\u{85}b", true),
        ("a b", true),
        ("x\u{feff}y", true),
        ("x y", true),
        ("a\u{85}b x", true),
        ("\u{180e}", false),
        ("\u{feff}", true),
        ("\u{85}", true),
        ("b\u{85}x", false),
        ("y\u{feff}a", true),
        ("B\u{85}", false),
        ("\u{2028}a\u{3000}", true),
    ] {
        assert_eq!(
            matches_filter("a\u{85}b", Some(&map), query),
            want,
            "{query:?}"
        );
    }
}

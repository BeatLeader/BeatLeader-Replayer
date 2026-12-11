//! Setups, their links and the tables against the page's JS (tests/fixtures/js-reesabers.json).

mod common;

use bsr_shell_core::json::Json;
use bsr_shell_reesabers::*;
use common::{case, fixture, num, records_of, section, setup_of};

fn text(s: Option<String>) -> Json {
    s.map_or(Json::Null, Json::Str)
}

fn setup_text(s: &Setup) -> String {
    s.to_json().stringify()
}

fn strs(v: &[&str]) -> Json {
    Json::Arr(v.iter().map(|s| Json::str(s)).collect())
}

fn pair(v: [f64; 2]) -> Json {
    Json::Arr(vec![num(v[0]), num(v[1])])
}

fn check_input(got: &Input, want: &Json, what: &str) {
    assert_eq!(want.get("key"), Some(&Json::str(got.key)), "{what}");
    assert_eq!(
        want.get("label"),
        Some(&Json::str(got.label)),
        "{what} {}",
        got.key
    );
    assert_eq!(
        want.get("slider"),
        Some(&pair(got.slider)),
        "{what} {}",
        got.key
    );
    assert_eq!(
        want.get("field"),
        Some(&pair(got.field)),
        "{what} {}",
        got.key
    );
    assert_eq!(
        want.get("percent") == Some(&Json::Bool(true)),
        got.percent,
        "{what} {}",
        got.key
    );
    let types = got
        .types
        .map(|t| Json::Arr(t.iter().map(|&x| num(f64::from(x))).collect()));
    assert_eq!(want.get("types"), types.as_ref(), "{what} {}", got.key);
}

#[test]
fn tables_as_the_page() {
    let fx = fixture();
    let t = fx.get("tables").unwrap();
    assert_eq!(t.get("VERSION"), Some(&num(VERSION)));
    assert_eq!(t.get("MAX_GROUPS"), Some(&num(MAX_GROUPS as f64)));
    assert_eq!(t.get("UNREADABLE_LINK"), Some(&Json::str(UNREADABLE_LINK)));
    let cats = section(t, &["CATEGORIES"]);
    assert_eq!(cats.len(), CATEGORIES.len());
    for (c, want) in CATEGORIES.iter().zip(cats) {
        assert_eq!(want.get("id"), Some(&Json::str(c.id)));
        assert_eq!(want.get("name"), Some(&Json::str(c.name)), "{}", c.id);
        assert_eq!(
            want.get("roots"),
            Some(&Json::Arr(
                c.roots.iter().map(|&r| num(f64::from(r))).collect()
            )),
            "{}",
            c.id
        );
        assert_eq!(want.get("part"), Some(&num(f64::from(c.part))), "{}", c.id);
        assert_eq!(want.get("lists"), Some(&strs(c.lists)), "{}", c.id);
        assert_eq!(
            want.get("drawn") == Some(&Json::Bool(true)),
            c.drawn,
            "{}: drawn",
            c.id
        );
        assert_eq!(
            want.get("shown") != Some(&Json::Bool(false)),
            c.shown,
            "{}: shown",
            c.id
        );
        assert_eq!(
            want.get("note").and_then(Json::as_str),
            c.note,
            "{}: note",
            c.id
        );
        let keys: Vec<&str> = want
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert!(
            keys.iter().all(
                |k| ["id", "name", "roots", "part", "lists", "drawn", "shown", "note"].contains(k)
            ),
            "{}: a new field {keys:?}",
            c.id
        );
    }
    let lists = section(t, &["LISTS"]);
    assert_eq!(lists.len(), LISTS.len());
    for (l, want) in LISTS.iter().zip(lists) {
        assert_eq!(
            want,
            &Json::Obj(vec![
                ("key".into(), Json::str(l.key)),
                ("category".into(), Json::str(l.category)),
                ("name".into(), Json::str(l.name))
            ])
        );
    }
    let parts: Vec<Json> = parts()
        .map(|(bit, name)| {
            Json::Obj(vec![
                ("bit".into(), num(f64::from(bit))),
                ("name".into(), Json::str(name)),
            ])
        })
        .collect();
    assert_eq!(section(t, &["PARTS"]), parts.as_slice());
    let tags: Vec<Json> = TAGS
        .iter()
        .map(|(bit, name)| {
            Json::Obj(vec![
                ("bit".into(), num(f64::from(*bit))),
                ("name".into(), Json::str(name)),
            ])
        })
        .collect();
    assert_eq!(section(t, &["TAGS"]), tags.as_slice());
    assert_eq!(t.get("ROOT_NAMES"), Some(&strs(&ROOT_NAMES)));
    assert_eq!(t.get("COLOR_TYPES"), Some(&strs(&COLOR_TYPES)));
    assert_eq!(t.get("COLOR_SOURCES"), Some(&strs(&COLOR_SOURCES)));
    assert_eq!(t.get("NOTES_COLOR"), Some(&num(f64::from(NOTES_COLOR))));
    assert_eq!(t.get("TWEAK_MAX"), Some(&num(TWEAK_MAX)));
    let pairs = |v: &[(&str, &str)]| Json::Arr(v.iter().map(|(a, b)| strs(&[*a, *b])).collect());
    assert_eq!(t.get("TWEAKS"), Some(&pairs(&TWEAKS)));
    assert_eq!(t.get("VISIBILITY_FLAGS"), Some(&pairs(&VISIBILITY_FLAGS)));
    let inputs = section(t, &["COLOR_INPUTS"]);
    assert_eq!(inputs.len(), COLOR_INPUTS.len());
    for (i, want) in COLOR_INPUTS.iter().zip(inputs) {
        check_input(i, want, "COLOR_INPUTS");
    }
    let inputs = section(t, &["TWEAK_INPUTS"]);
    assert_eq!(inputs.len(), TWEAK_INPUTS.len());
    for (i, want) in TWEAK_INPUTS.iter().zip(inputs) {
        check_input(i, want, "TWEAK_INPUTS");
    }
    let ext = t.get("ext").unwrap();
    let setup_lists: Vec<Json> = LISTS
        .iter()
        .map(|l| {
            Json::Arr(vec![
                Json::str(l.key),
                num(f64::from(l.category().ext)),
                num(f64::from(l.hand)),
            ])
        })
        .collect();
    assert_eq!(section(ext, &["SETUP_LISTS"]), setup_lists.as_slice());
    assert_eq!(ext.get("MAX_GROUPS"), Some(&num(MAX_GROUPS as f64)));
    let mut drawn: Vec<f64> = section(ext, &["DRAWN_CATEGORIES"])
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    drawn.sort_by(f64::total_cmp);
    let mut ours: Vec<f64> = CATEGORIES
        .iter()
        .filter(|c| c.drawn)
        .map(|c| f64::from(c.ext))
        .collect();
    ours.sort_by(f64::total_cmp);
    assert_eq!(
        drawn, ours,
        "ext.js DRAWN_CATEGORIES against reesabers-setup.js's drawn flags"
    );
}

#[test]
fn groups_normalized_as_the_page() {
    let fx = fixture();
    let groups = section(&fx, &["groups"]);
    assert!(groups.len() > 300);
    for c in groups {
        let c = case(c);
        let got = text(Group::normalize(&c[0]).map(|g| g.to_json().stringify()));
        assert_eq!(got, c[1], "normalizeGroup({})", c[0].stringify());
    }
    for c in section(&fx, &["newGroups"]) {
        let c = case(c);
        let got = text(Group::new(&c[0], &c[1]).map(|g| g.to_json().stringify()));
        assert_eq!(
            got,
            c[2],
            "newGroup({}, {})",
            c[0].stringify(),
            c[1].stringify()
        );
    }
}

#[test]
fn setups_normalized_encoded_and_decoded_as_the_page() {
    let fx = fixture();
    for c in section(&fx, &["normalized"]) {
        let c = case(c);
        assert_eq!(
            Json::str(&setup_text(&setup_of(&c[0]))),
            c[1],
            "normalizeSetup({})",
            c[0].stringify()
        );
    }
    for c in section(&fx, &["encodings"]) {
        let c = case(c);
        let setup = setup_of(&c[0]);
        let encoded = encode_setup(&setup);
        assert_eq!(
            Json::str(&encoded),
            c[1],
            "encodeSetup({})",
            c[0].stringify()
        );
        assert_eq!(decode_setup(&encoded), Some(setup), "{encoded}: round trip");
    }
    let decodes = section(&fx, &["decodes"]);
    assert!(decodes.len() > 40);
    for c in decodes {
        let c = case(c);
        let t = c[0].as_str().unwrap();
        assert_eq!(
            text(decode_setup(t).map(|s| setup_text(&s))),
            c[1],
            "decodeSetup({t:?})"
        );
    }
}

#[test]
fn link_params_as_the_page() {
    let fx = fixture();
    for c in section(&fx, &["reesaber"]) {
        let c = case(c);
        let got: Vec<Json> = parse_reesaber_param(c[0].as_str())
            .iter()
            .map(|e| {
                Json::Obj(vec![
                    ("presetId".into(), num(e.preset_id)),
                    ("fileId".into(), e.file_id.map_or(Json::Null, num)),
                ])
            })
            .collect();
        assert_eq!(
            Json::Arr(got),
            c[1],
            "parseReesaberParam({})",
            c[0].stringify()
        );
    }
    for c in section(&fx, &["reesetup"]) {
        let c = case(c);
        let got = match parse_reesetup_param(c[0].as_str()) {
            None => Json::Null,
            Some(Reesetup::Source(s)) => Json::Obj(vec![("source".into(), Json::str(s.as_str()))]),
            Some(Reesetup::Setup(s)) => {
                Json::Obj(vec![("setup".into(), Json::str(&setup_text(&s)))])
            }
            Some(Reesetup::Unreadable) => Json::Obj(vec![("unreadable".into(), Json::Bool(true))]),
        };
        assert_eq!(got, c[1], "parseReesetupParam({})", c[0].stringify());
    }
}

#[test]
fn preset_files_as_the_page() {
    let fx = fixture();
    for c in section(&fx, &["filesFor"]) {
        let c = case(c);
        let key = c[1].as_str().unwrap();
        let got = Json::Arr(files_for(&c[0], key).into_iter().cloned().collect()).stringify();
        assert_eq!(
            Json::str(&got),
            c[2],
            "filesFor({}, {key})",
            c[0].stringify()
        );
    }
    for c in section(&fx, &["roots"]) {
        let c = case(c);
        assert_eq!(
            category_of_root(Some(&c[0])).map_or(Json::Null, |k| Json::str(k.id)),
            c[1],
            "categoryOfRoot({})",
            c[0].stringify()
        );
    }
    for c in section(&fx, &["records"]) {
        let c = case(c);
        assert_eq!(
            text(normalize_record(&c[0]).map(|r| r.stringify())),
            c[1],
            "normalizeRecord({})",
            c[0].stringify()
        );
    }
    for c in section(&fx, &["ids"]) {
        let c = case(c);
        assert_eq!(
            id_of(Some(&c[0])).map_or(Json::Null, num),
            c[1],
            "idOf({})",
            c[0].stringify()
        );
    }
    let records = records_of(fx.get("fromPresets").unwrap().get("records").unwrap());
    let normalized: Vec<(f64, Json)> = records
        .iter()
        .map(|(id, r)| (*id, normalize_record(r).unwrap_or(Json::Null)))
        .collect();
    for c in section(&fx, &["fromPresets", "cases"]) {
        let c = case(c);
        let entries: Vec<PresetEntry> = c[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| PresetEntry {
                preset_id: e.get("presetId").unwrap().as_f64().unwrap(),
                file_id: e.get("fileId").and_then(Json::as_f64),
            })
            .collect();
        assert_eq!(
            Json::str(&setup_text(&setup_from_presets(&entries, &records))),
            c[1],
            "setupFromPresets({}) on the records as given",
            c[0].stringify()
        );
        assert_eq!(
            Json::str(&setup_text(&setup_from_presets(&entries, &normalized))),
            c[2],
            "setupFromPresets({}) on normalized records",
            c[0].stringify()
        );
    }
}

#[test]
fn setup_queries_as_the_page() {
    let fx = fixture();
    for c in section(&fx, &["misc"]) {
        let c = case(c);
        let s = setup_of(&c[0]);
        let what = c[0].stringify();
        assert_eq!(Json::Bool(s.is_empty()), c[1], "isEmpty({what})");
        assert_eq!(num(s.group_count() as f64), c[2], "groupCount({what})");
        assert_eq!(Json::Bool(s.has_sabers()), c[3], "hasSabers({what})");
        assert_eq!(
            Json::Arr(s.not_drawn().into_iter().map(Json::Str).collect()),
            c[4],
            "notDrawn({what})"
        );
        assert_eq!(
            Json::Arr(s.preset_ids().into_iter().map(num).collect()),
            c[5],
            "presetIds({what})"
        );
    }
    for c in section(&fx, &["hints"]) {
        let c = case(c);
        assert_eq!(
            Json::str(save_hint(c[0].as_str().unwrap_or(""))),
            c[1],
            "saveHint({})",
            c[0].stringify()
        );
    }
}

#[test]
fn the_setup_that_shows_as_the_page() {
    let fx = fixture();
    let e = fx.get("effective").unwrap();
    let links: Vec<Option<Link>> = section(e, &["urls"])
        .iter()
        .map(|u| {
            let t = || u.get("text").and_then(Json::as_str).unwrap().to_owned();
            if let Some(s) = u.get("setup") {
                Some(Link::Setup {
                    setup: setup_of(s),
                    text: t(),
                })
            } else if u.get("pending").is_some() {
                Some(Link::Pending {
                    entries: Vec::new(),
                    text: t(),
                })
            } else {
                u.get("source").map(|s| Link::Source {
                    source: s.as_str().unwrap().parse().unwrap(),
                    text: t(),
                })
            }
        })
        .collect();
    let players: Vec<Option<PlayerSetup>> = section(e, &["players"])
        .iter()
        .map(|p| {
            if matches!(p, Json::Null) {
                None
            } else if p.get("loading").is_some() {
                Some(PlayerSetup::Loading)
            } else if let Some(s) = p.get("setup") {
                Some(PlayerSetup::Setup(setup_of(s)))
            } else {
                Some(PlayerSetup::Missing)
            }
        })
        .collect();
    let mines: Vec<&Json> = section(e, &["mines"]).iter().collect();
    let cases = section(e, &["cases"]);
    assert!(cases.len() > 1000);
    for c in cases {
        let c = case(c);
        let at = |k: usize| c[k].as_f64().unwrap() as usize;
        let (link, player) = (links[at(0)].as_ref(), players[at(1)].as_ref());
        let mine = Setup::normalize(Some(mines[at(2)]));
        let source = source_of(link, Some(&c[3]));
        assert_eq!(
            Json::str(source.as_str()),
            c[5],
            "source() in {}",
            Json::Arr(c.to_vec()).stringify()
        );
        let game_view = c[4].as_bool().unwrap();
        let got = match effective(link, game_view, source, player, &mine) {
            Shown::Wait => Json::str("wait"),
            Shown::Nothing => Json::Null,
            Shown::Setup(s, origin) => {
                let want = match origin {
                    Origin::Link => match link {
                        Some(Link::Setup { setup, .. }) => setup,
                        _ => unreachable!(),
                    },
                    Origin::Player => match player {
                        Some(PlayerSetup::Setup(setup)) => setup,
                        _ => unreachable!(),
                    },
                    Origin::Mine => &mine,
                };
                assert_eq!(s, want);
                Json::str(match origin {
                    Origin::Link => "link",
                    Origin::Player => "player",
                    Origin::Mine => "mine",
                })
            }
        };
        assert_eq!(
            got,
            c[6],
            "effective() in {}",
            Json::Arr(c.to_vec()).stringify()
        );
        let show = show_control(source, game_view, player.map(|p| ("P", p)));
        assert_eq!(
            effective(link, game_view, show.source, player, &mine),
            effective(link, game_view, source, player, &mine),
            "Show's choice draws what the setting draws in {}",
            Json::Arr(c.to_vec()).stringify()
        );
    }
}

#[test]
fn show_picks_mine_when_the_player_has_no_setup() {
    let setup = Setup::normalize(None);
    let (loading, missing, saved) = (
        PlayerSetup::Loading,
        PlayerSetup::Missing,
        PlayerSetup::Setup(setup),
    );
    let no_bl = "Player's setups show on BeatLeader replays of supporters who saved one.";
    let none_saved = "Pl has no saved setup.";
    let cases = [
        (Source::Player, false, None, Source::Mine, Some(no_bl)),
        (
            Source::Player,
            false,
            Some(&missing),
            Source::Mine,
            Some(none_saved),
        ),
        (
            Source::None,
            false,
            Some(&missing),
            Source::None,
            Some(none_saved),
        ),
        (Source::Mine, false, None, Source::Mine, Some(no_bl)),
        (Source::Player, false, Some(&loading), Source::Player, None),
        (Source::Player, false, Some(&saved), Source::Player, None),
        (Source::None, false, Some(&saved), Source::None, None),
        (Source::Player, true, None, Source::Player, None),
        (Source::Player, true, Some(&missing), Source::Player, None),
    ];
    for (source, game_view, player, shows, off) in cases {
        let what = format!("{source:?} game view {game_view} {player:?}");
        let control = show_control(source, game_view, player.map(|p| ("Pl", p)));
        assert_eq!(control.source, shows, "{what}");
        assert_eq!(control.player_off.as_deref(), off, "{what}");
    }
    let player_link = Link::Source {
        source: Source::Player,
        text: "?reesetup=player".into(),
    };
    let source = source_of(Some(&player_link), Some(&Json::str("none")));
    let control = show_control(source, false, Some(("Pl", &missing)));
    assert_eq!(control.source, Source::Mine);
}

#[test]
fn page_links_read_as_the_page() {
    let fx = fixture();
    let r = fx.get("readUrls").unwrap();
    let records = records_of(r.get("records").unwrap());
    for c in section(r, &["cases"]) {
        let c = case(c);
        let what = Json::Arr(c[..2].to_vec()).stringify();
        let (mut link, link_error) = Link::read(c[0].as_str(), c[1].as_str());
        assert_eq!(
            Json::str(link_error.unwrap_or("")),
            c[5],
            "{what}: the link's error"
        );
        assert_eq!(
            Json::Bool(matches!(link, Some(Link::Pending { .. }))),
            c[2],
            "{what}: pending"
        );
        let error = link.as_mut().and_then(|l| l.resolve(&records));
        let got = link.map_or(Json::Null, |l| {
            let (setup, source) = match &l {
                Link::Setup { setup, .. } => (Json::str(&setup_text(setup)), Json::Null),
                Link::Source { source, .. } => (Json::Null, Json::str(source.as_str())),
                Link::Pending { .. } => unreachable!(),
            };
            Json::Obj(vec![
                ("setup".into(), setup),
                ("source".into(), source),
                ("text".into(), Json::str(l.text())),
                ("pending".into(), Json::Bool(false)),
            ])
        });
        assert_eq!(got, c[3], "readUrl({what})");
        assert_eq!(
            Json::str(&error.unwrap_or_default()),
            c[4],
            "{what}: the error"
        );
    }
}

#[test]
fn ids_from_text_as_javascript_number() {
    for (text, expected) in [
        ("0o17", Some(15.0)),
        ("0b101", Some(5.0)),
        ("\u{feff}12\u{3000}", Some(12.0)),
        ("\u{85}7", None),
        ("0x1F", Some(31.0)),
        ("9007199254740993", None),
    ] {
        assert_eq!(id_of(Some(&Json::str(text))), expected, "{text:?}");
    }
}

//! The Hit scores tab's configs against the page's JS (tests/fixtures/js-hsv.json `configs`): which config plays and its
//! line, the list's rows and entries, the name rules.

use bsr_shell_core::json::{self, Json};
use bsr_shell_hud::hsv::{self, Config};
use bsr_shell_hud::hsvedit::builtin_json;
use bsr_shell_hud::hsvedit::choice::*;

fn configs() -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-hsv.json");
    let text = std::fs::read_to_string(&path)
        .expect("tests/fixtures/js-hsv.json: run node tools/shell-fixtures.mjs");
    json::parse(&text).unwrap().get("configs").unwrap().clone()
}

fn list<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v.get(key)
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("fixture: no {key}"))
}

fn truthy(v: &Json, key: &str) -> bool {
    v.get(key).is_some_and(Json::truthy)
}

/// The fixture's fingerprint of a config: its display mode and its first judgment's text.
fn fingerprint(config: &Config) -> Json {
    let written = hsv::write_config(config);
    let first = written
        .get("judgments")
        .and_then(Json::as_array)
        .and_then(<[Json]>::first)
        .and_then(|judgment| judgment.get("text"))
        .map_or_else(|| "-".to_owned(), Json::to_js_string);
    let mode = written
        .get("displayMode")
        .map(Json::to_js_string)
        .unwrap_or_default();
    Json::Str(format!("{mode}|{first}"))
}

fn usable(json: &Json) -> Option<Config> {
    let loaded = hsv::load_config(json);
    loaded.config.filter(|_| loaded.usable)
}

/// The page's Classic look: its built-in JSON loaded. The app plays hsv::master_config(): the JSON leaves out its
/// randomize flags (read back true), which pick nothing without miss or bad-cut displays.
fn classic() -> Config {
    let master = usable(&builtin_json(CLASSIC).unwrap()).unwrap();
    let mut app = hsv::master_config();
    assert!(app.bad_cut_displays.is_none() && app.miss_displays.is_none());
    app.randomize_bad_cut_displays = true;
    app.randomize_miss_displays = true;
    assert_eq!(master, app);
    master
}

#[test]
fn the_config_that_plays_as_the_page() {
    let fx = configs();
    let local = list(&fx, "local");
    let server_list: Vec<ServerConfig> = list(&fx, "server")
        .iter()
        .map(ServerConfig::from_json)
        .collect();
    let served = fx.get("served").unwrap();
    let served_json = |id: &str| served.get(id).and_then(|data| data.get("config"));
    let named = |name: &str, text: &str| {
        let config = usable(&json::parse(&format!(r#"{{"majorVersion":3,"minorVersion":7,"patchVersion":4,"displayMode":"format","judgments":[{{"threshold":0,"text":"{text}","color":[1,1,1,1]}}],"chainHeadJudgments":[{{"threshold":0,"text":"{text}","color":[1,1,1,1]}}]}}"#)).unwrap()).unwrap();
        (name.to_owned(), fingerprint(&config))
    };
    let (shared_name, shared_print) = named("Shared S", "SHARED");
    let (player_name, player_print) = named("Player cfg", "PLAYER");
    let plays = list(&fx, "plays");
    assert!(plays.len() > 100);
    for c in plays {
        let what = c.stringify();
        let values = c.get("values").unwrap();
        let over = c.get("over").unwrap();
        let game_view = truthy(c, "gameView");
        let server = if truthy(c, "servers") {
            &server_list[..]
        } else {
            &[]
        };
        let mut loaded: Vec<String> = list(c, "loaded").iter().map(Json::to_js_string).collect();
        // the fixture's first load played again and asked for a selected BeatLeader config too
        let selected_server = values
            .get("hitScoreConfig")
            .and_then(Json::as_str)
            .and_then(|id| id.strip_prefix(SERVER_PREFIX))
            .filter(|id| server.iter().any(|info| info.id == *id));
        if let Some(id) = selected_server.filter(|_| !loaded.is_empty()) {
            if !loaded.iter().any(|l| l == id) {
                loaded.push(id.to_owned());
            }
        }
        let recorded = over.get("recorded").and_then(usable);
        let selected = selected_id(values.get("hitScoreConfig"));
        let choose = |loaded: &[String]| {
            let server_json = |id: &str| {
                loaded
                    .iter()
                    .any(|l| l == id)
                    .then(|| served_json(id))
                    .flatten()
            };
            playing(&Choice {
                hit_scores: truthy(values, "hitScores"),
                apply_player_settings: truthy(values, "applyPlayerSettings"),
                game_view,
                shared: truthy(over, "shared").then_some(shared_name.as_str()),
                player: (truthy(over, "player") && !game_view).then_some(player_name.as_str()),
                recorded: recorded.is_some(),
                selected: &selected,
                local,
                server,
                server_json: &server_json,
            })
        };
        let look = |plays: &Plays| match plays {
            Plays::Shared => ("hsv", shared_print.clone()),
            Plays::Player => ("hsv", player_print.clone()),
            Plays::Recorded => ("hsv", fingerprint(recorded.as_ref().unwrap())),
            Plays::Game => ("game", Json::Null),
            Plays::Classic => ("master", fingerprint(&classic())),
            Plays::Hsv(config) => ("hsv", fingerprint(config)),
        };
        let now = choose(&loaded);
        assert_eq!(Some(&Json::str(&now.label)), c.get("active"), "{what}");
        let (kind, print) = look(&now.plays);
        assert_eq!(Some(&Json::str(kind)), c.get("kind"), "{what}");
        assert_eq!(Some(&print), c.get("config"), "{what}");
        let asked: Vec<Json> = now
            .load
            .iter()
            .map(|id| Json::Str(format!("GET /hsvconfig/{id}")))
            .collect();
        assert_eq!(Some(&Json::Arr(asked)), c.get("asked"), "{what}");
        let after = now.load.map_or(Json::Null, |id| {
            let later = choose(&[loaded.clone(), vec![id]].concat());
            let (kind, print) = look(&later.plays);
            Json::Arr(vec![Json::Str(later.label), Json::str(kind), print])
        });
        assert_eq!(Some(&after), c.get("after"), "{what}");
    }
}

fn place_json(place: Place) -> Vec<(String, Json)> {
    match place {
        Place::Builtin(_) => Vec::new(),
        Place::Local(i) => vec![("local".into(), Json::Num(i as f64))],
        Place::Server(i) => vec![("server".into(), Json::Num(i as f64))],
    }
}

#[test]
fn rows_and_entries_as_the_page() {
    let fx = configs();
    let local = list(&fx, "local");
    let server: Vec<ServerConfig> = list(&fx, "server")
        .iter()
        .map(ServerConfig::from_json)
        .collect();
    let got: Vec<Json> = rows(local, &server)
        .into_iter()
        .map(|row| {
            let mut out = vec![
                ("id".into(), Json::Str(row.id)),
                ("name".into(), Json::Str(row.name)),
                ("note".into(), Json::Str(row.note)),
                ("tag".into(), Json::Str(row.tag)),
            ];
            out.extend(place_json(row.place));
            Json::Obj(out)
        })
        .collect();
    assert_eq!(Json::Arr(got), Json::Arr(list(&fx, "rows").to_vec()));
    let served = fx.get("served").unwrap();
    for c in list(&fx, "entries") {
        let c = c.as_array().unwrap();
        let id = c[0].as_str().unwrap();
        let got = entry_of(id, local, &server).map_or(Json::Null, |entry| {
            let json = match entry.place {
                Place::Builtin(builtin) => builtin_json(builtin.id()),
                Place::Local(i) => local[i].get("config").cloned(),
                Place::Server(i) => (server[i].id == "6")
                    .then(|| served.get("6").unwrap().get("config").cloned())
                    .flatten(),
            }
            .filter(Json::truthy);
            let print = json.map_or(Json::Null, |json| {
                hsv::load_config(&json)
                    .config
                    .map_or_else(|| Json::str("unusable"), |config| fingerprint(&config))
            });
            let mut out = vec![
                ("id".into(), Json::Str(entry.id)),
                ("name".into(), Json::Str(entry.name)),
                ("kind".into(), Json::str(entry.kind.as_str())),
            ];
            if let Some(note) = entry.note {
                out.push(("note".into(), Json::str(note)));
            }
            out.push(("json".into(), print));
            out.push(("editable".into(), Json::Bool(entry.editable)));
            out.extend(place_json(entry.place));
            Json::Obj(out)
        });
        assert_eq!(got, c[1], "entryOf({id})");
    }
}

/// The page's slice(0, 64) can keep half a surrogate pair (the fixture reads it as U+FFFD); the shared rule leaves the
/// pair out whole.
fn as_shared(page: &Json) -> String {
    page.as_str()
        .unwrap()
        .trim_end_matches('\u{fffd}')
        .to_owned()
}

#[test]
fn names_as_the_page() {
    let fx = configs();
    let names = list(&fx, "names");
    assert!(names.len() > 5);
    for c in names {
        let Some(text) = c.get("text").and_then(Json::as_str) else {
            continue;
        };
        let what = c.stringify();
        let added = list(c, "added");
        assert_eq!(local_name(text), as_shared(&added[0]), "{what}");
        // the created config renamed: its message names it
        let created = list(c, "created");
        let message = created_message(&new_name(text), "Classic");
        assert_eq!(
            message,
            created[1].as_str().unwrap().replace('\u{fffd}', ""),
            "{what}"
        );
        assert_eq!(
            clip_name(text),
            as_shared(c.get("renamed").unwrap()),
            "{what}"
        );
        let server = list(c, "server");
        let (message, error, sent) = match server_name(text) {
            Ok(name) => {
                let body = Json::Obj(vec![("name".into(), Json::Str(name))]).stringify();
                (
                    "Saved to BeatLeader.",
                    false,
                    vec![Json::Str(format!("PUT /hsvconfig/5 {body}"))],
                )
            }
            Err(refused) => (refused, true, Vec::new()),
        };
        assert_eq!(server[0], Json::str(message), "{what}");
        assert_eq!(server[1], Json::Bool(error), "{what}");
        assert_eq!(server[2], Json::Arr(sent), "{what}");
    }
    for c in list(&fx, "removes") {
        let removed = list(c, "removed");
        let Some(name) = removed[0].as_str().filter(|text| !text.is_empty()) else {
            continue;
        };
        let local = list(&fx, "local");
        let id = c.get("id").unwrap().to_js_string();
        let entry = local
            .iter()
            .find(|l| local_id(l) == local_config_id(&id))
            .unwrap();
        let entry_name = entry.get("name").unwrap().to_js_string();
        assert_eq!(name, deleted_message(&entry_name));
        assert_eq!(
            list(c, "restored")[0].as_str(),
            Some(restored_message(&entry_name).as_str())
        );
    }
}

#[test]
fn the_selected_id() {
    assert_eq!(selected_id(None), CLASSIC);
    assert_eq!(selected_id(Some(&Json::str(""))), CLASSIC);
    assert_eq!(selected_id(Some(&Json::Num(0.0))), CLASSIC);
    assert_eq!(selected_id(Some(&Json::str("local:a"))), "local:a");
    assert_eq!(local_config_id("mf3k2a1b"), "local:mf3k2a1b");
    assert_eq!(server_config_id("15"), "server:15");
    assert_eq!(
        local_id(&Json::Obj(vec![("id".into(), Json::Num(7.0))])),
        "local:7"
    );
    assert_eq!(
        clip_name(&"\u{1F600}".repeat(40)).encode_utf16().count(),
        64
    );
    assert_eq!(server_name(&"\u{1F600}".repeat(33)), Err(NAME_REFUSED));
}

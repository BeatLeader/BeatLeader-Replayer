//! What the ReeSabers sub-tabs say against the page's TypeScript (tests/fixtures/js-texts.json, frozen: the former
//! site/src/islands/reesabers/texts.ts, the panes' template lines and reesabers-adapter.ts's portal errors).

use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-texts.json");
    json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn list<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v.get(key)
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("fixture: no {key}"))
}

fn text<'a>(v: &'a Json, key: &str) -> &'a str {
    v.get(key)
        .and_then(Json::as_str)
        .unwrap_or_else(|| panic!("fixture: no text {key}"))
}

fn slots_of(slots: &Json) -> Vec<SlotInfo> {
    let number = |slot: &Json, key: &str| slot.get(key).and_then(Json::as_f64).unwrap();
    slots
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| SlotInfo {
            list: list_of(text(slot, "list")).unwrap().key,
            index: number(slot, "index") as u8,
            preset_id: number(slot, "presetId"),
            file_id: number(slot, "fileId"),
            file: slot.get("file").cloned(),
            preset: slot.get("preset").cloned(),
            author: slot.get("author").cloned(),
            drawn: slot.get("drawn") == Some(&Json::Bool(true)),
        })
        .collect()
}

/// The fixture's tables: the setups, links, players and slot sets the cases name by index.
struct Tables {
    setups: Vec<Setup>,
    links: Vec<Json>,
    players: Vec<Json>,
    slot_sets: Vec<Json>,
}

impl Tables {
    fn of(fx: &Json) -> Tables {
        Tables {
            setups: list(fx, "setups")
                .iter()
                .map(|setup| Setup::normalize(Some(setup)))
                .collect(),
            links: list(fx, "links").to_vec(),
            players: list(fx, "players").to_vec(),
            slot_sets: list(fx, "slotSets").to_vec(),
        }
    }

    fn at<'a, T>(&self, table: &'a [T], c: &Json, key: &str) -> Option<&'a T> {
        c.get(key)
            .and_then(Json::as_f64)
            .map(|index| &table[index as usize])
    }

    fn setup(&self, c: &Json, key: &str) -> Setup {
        self.at(&self.setups, c, key).unwrap().clone()
    }

    fn link(&self, c: &Json) -> Option<Link> {
        link_of(self, self.at(&self.links, c, "link")?)
    }

    fn player(&self, c: &Json) -> Option<(String, PlayerSetup)> {
        player_of(self, self.at(&self.players, c, "player")?)
    }

    fn slots(&self, c: &Json, key: &str) -> Option<Vec<SlotInfo>> {
        self.at(&self.slot_sets, c, key).map(slots_of)
    }
}

fn link_of(tables: &Tables, link: &Json) -> Option<Link> {
    if matches!(link, Json::Null) {
        return None;
    }
    let text = text(link, "text").to_owned();
    if link.get("setup").is_some() {
        let setup = tables.setup(link, "setup");
        return Some(Link::Setup { setup, text });
    }
    if link.get("pending").is_some() {
        let entries = Vec::new();
        return Some(Link::Pending { entries, text });
    }
    let source = link.get("source").and_then(Json::as_str)?.parse().ok()?;
    Some(Link::Source { source, text })
}

fn player_of(tables: &Tables, player: &Json) -> Option<(String, PlayerSetup)> {
    if matches!(player, Json::Null) {
        return None;
    }
    let setup = if player.get("loading").is_some() {
        PlayerSetup::Loading
    } else if player.get("setup").is_some() {
        PlayerSetup::Setup(tables.setup(player, "setup"))
    } else {
        PlayerSetup::Missing
    };
    Some((text(player, "name").to_owned(), setup))
}

fn source_of(c: &Json) -> Source {
    text(c, "source").parse().unwrap()
}

fn records(fx: &Json) -> Vec<(f64, Json)> {
    list(fx, "records")
        .iter()
        .map(|pair| {
            let pair = pair.as_array().unwrap();
            (pair[0].as_f64().unwrap(), pair[1].clone())
        })
        .collect()
}

#[test]
fn drawn_texts_as_the_page() {
    let fx = fixture();
    let tables = Tables::of(&fx);
    for c in list(&fx, "hands") {
        let slots = tables.slots(c, "slots").unwrap();
        assert_eq!(hands_text(&slots), text(c, "text"), "{}", c.stringify());
    }
    for c in list(&fx, "drawn") {
        let slots = tables.slots(c, "slots").unwrap();
        assert_eq!(drawn_text(&slots), text(c, "text"), "{}", c.stringify());
    }
    let records = records(&fx);
    for c in list(&fx, "summaries") {
        let setup = tables.setup(c, "setup");
        assert_eq!(summary(&setup, &records), text(c, "text"));
        assert_eq!(
            Some(&Json::Num(setup.shown_group_count() as f64)),
            c.get("groups")
        );
    }
}

#[test]
fn status_lines_as_the_page() {
    let fx = fixture();
    let tables = Tables::of(&fx);
    let cases = list(&fx, "lines");
    assert!(cases.len() > 500);
    for c in cases {
        let scope = Scope::ALL
            .into_iter()
            .find(|scope| scope.tab() == text(c, "tab"))
            .unwrap();
        let link = tables.link(c);
        let player = tables.player(c);
        let mine = tables.setup(c, "mine");
        let game_view = c.get("gameView") == Some(&Json::Bool(true));
        let shown = effective(
            link.as_ref(),
            game_view,
            source_of(c),
            player.as_ref().map(|(_, setup)| setup),
            &mine,
        );
        let uploads: Vec<&str> = list(c, "uploads").iter().filter_map(Json::as_str).collect();
        let slots = tables.slots(c, "slots");
        let situation = Situation {
            shown,
            link: link.as_ref(),
            uploads: &uploads,
            drawn: slots.as_deref(),
            failure: text(c, "failure"),
            apply_error: text(c, "applyError"),
            vivify_map: false,
        };
        let what = c.stringify();
        assert_eq!(scope.status(&situation), text(c, "status"), "{what}");
        let vivify = Situation {
            vivify_map: true,
            ..situation
        };
        assert_eq!(scope.status(&vivify), VIVIFY_OFF, "{what}");
        assert_eq!(
            errors_line(
                text(c, "linkError"),
                text(c, "applyError"),
                text(c, "failure")
            ),
            text(c, "errors"),
            "{what}"
        );
        assert_eq!(scope.not_drawn_note(&shown), text(c, "note"), "{what}");
    }
}

#[test]
fn player_lines_and_notes_as_the_page() {
    let fx = fixture();
    let tables = Tables::of(&fx);
    let records = records(&fx);
    for c in list(&fx, "playerLines") {
        let player = tables.player(c);
        let game_view = c.get("gameView") == Some(&Json::Bool(true));
        let line = player_line(
            player.as_ref().map(|(name, setup)| (name.as_str(), setup)),
            game_view,
            &records,
        );
        let copy = c.get("copy") == Some(&Json::Bool(true));
        // the pane writes a space before its Copy button
        let shown = if line.copy {
            format!("{} ", line.text)
        } else {
            line.text.clone()
        };
        assert_eq!(
            (shown.as_str(), line.copy),
            (text(c, "text"), copy),
            "{}",
            c.stringify()
        );
    }
    for c in list(&fx, "mineNotes") {
        let link = tables.link(c);
        let player = tables.player(c);
        let mine = tables.setup(c, "mine");
        let shown = effective(
            link.as_ref(),
            false,
            source_of(c),
            player.as_ref().map(|(_, setup)| setup),
            &mine,
        );
        let note = mine_note(&shown, &mine, link.as_ref()).map(|note| {
            Json::Obj(vec![
                ("text".into(), Json::str(&note.text)),
                ("showMine".into(), Json::Bool(note.show_mine)),
            ])
        });
        assert_eq!(
            note.as_ref().unwrap_or(&Json::Null),
            c.get("note").unwrap(),
            "{}",
            c.stringify()
        );
    }
    for c in list(&fx, "profileLines") {
        let profile = c.get("profile").unwrap();
        let profile = match profile {
            Json::Null => None,
            _ if profile.get("none").is_some() => Some(ProfileLoad::Empty),
            _ => Some(ProfileLoad::Setup(Box::new(ProfileBody {
                setup: tables.setup(profile, "setup"),
                shown: profile.get("shown") == Some(&Json::Bool(true)),
                presets: Vec::new(),
                updated: None,
            }))),
        };
        let supporter = c.get("supporter") == Some(&Json::Bool(true));
        assert_eq!(profile_line(profile.as_ref(), supporter), text(c, "line"));
    }
}

#[test]
fn portal_errors_as_the_page() {
    let fx = fixture();
    let portal = fx.get("portal").unwrap();
    for c in list(portal, "records") {
        let id = c.get("presetId").and_then(Json::as_f64).unwrap();
        let failure = match id as u32 {
            404 => RecordFailure::Request(Failure::Status(404)),
            500 => RecordFailure::Request(Failure::Status(500)),
            77 => RecordFailure::NotRecord,
            _ => RecordFailure::Request(Failure::Failed("Failed to fetch")),
        };
        assert_eq!(record_error(id, failure), text(c, "error"));
        if id == 404.0 {
            assert_eq!(record_error(id, failure), text(c, "missing"));
        }
    }
    for c in list(portal, "files") {
        let link = text(c, "link");
        let failure = if link.contains("f403") {
            Failure::Status(403)
        } else {
            Failure::Failed("Failed to fetch")
        };
        assert_eq!(file_error(link, failure), text(c, "error"));
    }
    assert_eq!(
        browse_error(Failure::Status(503)),
        "Presets could not load: the portal answered 503"
    );
    assert_eq!(
        browse_error(Failure::Failed("Failed to fetch")),
        "Presets could not load: Failed to fetch"
    );
}

#[test]
fn profile_answers() {
    let (answer, body) = save_answer(
        Some(200),
        r#"{"setup":{"version":1,"equipped":{}},"shown":false,"presets":[{"id":1}],"timeupdated":5}"#,
    );
    assert_eq!(answer, SaveAnswer::Saved { shown: false });
    let body = body.unwrap();
    assert_eq!(
        (body.presets.len(), body.updated),
        (1, Some(Json::Num(5.0)))
    );
    // a 200 that does not read (the page's unhandled rejection before)
    let (answer, body) = save_answer(Some(200), "<html>");
    assert_eq!(save_reply(answer).text, "Saving failed (200).");
    assert!(body.is_none());
    assert_eq!(
        save_answer(None, "offline").0,
        SaveAnswer::Failed("offline")
    );
    assert_eq!(
        save_answer(Some(400), "\"Nope\"").0,
        SaveAnswer::Status(400, "\"Nope\"")
    );
    assert_eq!(load_answer(Some(200), "<html>"), ProfileLoad::Unread);
    assert_eq!(load_answer(Some(401), ""), ProfileLoad::LoggedOut);
    assert_eq!(load_answer(Some(404), ""), ProfileLoad::Empty);
    assert_eq!(load_answer(None, "offline"), ProfileLoad::Unread);
    assert!(matches!(
        load_answer(Some(200), "null"),
        ProfileLoad::Setup(_)
    ));
}

#[test]
fn module_inputs() {
    let file = json::parse(r#"{"id":5,"link":"https://x/f.reesaber"}"#).unwrap();
    assert_eq!(asset_name(&file), "");
    let file = json::parse(r#"{"id":5,"name":7}"#).unwrap();
    assert_eq!(asset_name(&file), "7");
    let setup = Setup::normalize(Some(
        &json::parse(r#"{"equipped":{"leftSabers":[{"presetId":1,"fileId":10},{"presetId":2,"fileId":20}],"bombs":[{"presetId":3,"fileId":30}]}}"#)
            .unwrap(),
    ));
    let missing = vec![
        (3.0, "preset 3: 404".to_owned()),
        (2.0, "preset 2: 404".to_owned()),
        (9.0, "preset 9: 404".to_owned()),
    ];
    let (kept, errors) = leave_out(&setup, &missing, |id| id == 2.0);
    assert_eq!(errors, ["preset 3: 404"]);
    assert_eq!(
        (kept.list("leftSabers").len(), kept.list("bombs").len()),
        (2, 0)
    );
    assert_eq!((PAGE_SIZE, FILE_CACHE), (24, 4));
}

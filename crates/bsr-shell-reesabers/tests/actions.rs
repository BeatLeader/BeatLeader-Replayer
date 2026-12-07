//! The viewer's asks against the page's JS (tests/fixtures/js-reesabers.json `actions`): the profile's replies, the
//! sub-tabs a link or the player's setup opens, a group on the other hand, a portal file added.

use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;

fn actions() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-reesabers.json");
    let text = std::fs::read_to_string(&path)
        .expect("tests/fixtures/js-reesabers.json: run node tools/shell-fixtures.mjs");
    json::parse(&text).unwrap().get("actions").unwrap().clone()
}

fn list<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v.get(key)
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("fixture: no {key}"))
}

fn str_of<'a>(v: &'a Json, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Json::as_str)
}

fn said(reply: &ProfileReply) -> Json {
    Json::Obj(vec![
        ("text".into(), Json::str(&reply.text)),
        ("error".into(), Json::Bool(reply.error)),
    ])
}

/// How the page's state changed: logged out, no profile setup any more (it had one, or none was known), the saved one.
fn change_of(c: &Json) -> ProfileChange {
    let profile = c.get("profile").filter(|p| !matches!(p, Json::Null));
    if c.get("loggedOut") == Some(&Json::Bool(true)) {
        ProfileChange::LoggedOut
    } else if profile.is_some_and(|p| p.get("none") == Some(&Json::Bool(true))) {
        ProfileChange::Cleared
    } else if profile.is_some() && c.get("status") == Some(&Json::Num(200.0)) {
        ProfileChange::Saved
    } else {
        ProfileChange::Unchanged
    }
}

#[test]
fn profile_replies_as_the_page() {
    let fx = actions();
    let saves = list(&fx, "saves");
    assert!(saves.len() > 20);
    for c in saves {
        let status = c.get("status").and_then(Json::as_f64).map(|s| s as u16);
        let text = str_of(c, "text").unwrap_or("");
        let answer = match (str_of(c, "throws"), status) {
            (Some(why), _) => SaveAnswer::Failed(why),
            (None, Some(200)) => SaveAnswer::Saved {
                shown: c.get("body").unwrap().get("shown") != Some(&Json::Bool(false)),
            },
            (None, Some(status)) => SaveAnswer::Status(status, text),
            (None, None) => unreachable!(),
        };
        let reply = save_reply(answer);
        assert_eq!(
            said(&reply),
            *c.get("message").unwrap(),
            "{}",
            c.stringify()
        );
        assert_eq!(reply.change, change_of(c), "{}", c.stringify());
        if reply.change == ProfileChange::Saved {
            let body = c.get("body").unwrap();
            let saved = Setup::normalize(body.get("setup")).to_json().stringify();
            assert_eq!(c.get("mine"), Some(&Json::Str(saved)));
        }
    }
    for c in list(&fx, "removes") {
        let answer = match (str_of(c, "throws"), c.get("status").and_then(Json::as_f64)) {
            (Some(why), _) => RemoveAnswer::Failed(why),
            (None, Some(status)) => RemoveAnswer::Status(status as u16),
            (None, None) => unreachable!(),
        };
        let reply = remove_reply(answer);
        assert_eq!(
            said(&reply),
            *c.get("message").unwrap(),
            "{}",
            c.stringify()
        );
        assert_eq!(reply.change, change_of(c), "{}", c.stringify());
    }
}

fn link_of(v: &Json) -> Option<Link> {
    let text = str_of(v, "text").unwrap_or("").to_owned();
    if let Some(setup) = str_of(v, "setup") {
        let setup = Setup::normalize(Some(&json::parse(setup).unwrap()));
        return Some(Link::Setup { setup, text });
    }
    if v.get("pending").is_some() {
        let entries = Vec::new();
        return Some(Link::Pending { entries, text });
    }
    let source = str_of(v, "source")?.parse().unwrap();
    Some(Link::Source { source, text })
}

fn player_of(v: &Json) -> Option<PlayerSetup> {
    if matches!(v, Json::Null) {
        return None;
    }
    Some(if v.get("loading").is_some() {
        PlayerSetup::Loading
    } else if let Some(setup) = str_of(v, "setup") {
        PlayerSetup::Setup(Setup::normalize(Some(&json::parse(setup).unwrap())))
    } else {
        PlayerSetup::Missing
    })
}

#[test]
fn sub_tabs_open_as_the_page() {
    let fx = actions();
    let auto = fx.get("autoSub").unwrap();
    let links: Vec<Option<Link>> = list(auto, "urls").iter().map(link_of).collect();
    let players: Vec<Option<PlayerSetup>> = list(auto, "players").iter().map(player_of).collect();
    let drawn = list(auto, "drawn");
    let mine = Setup::default();
    let cases = list(auto, "cases");
    assert!(cases.len() > 500);
    let mut opened = 0;
    for c in cases {
        let c = c.as_array().unwrap();
        let at = |k: usize| c[k].as_f64().unwrap() as usize;
        let (link, player) = (links[at(0)].as_ref(), players[at(1)].as_ref());
        let source = source_of(link, Some(&c[3]));
        let from_player = matches!(
            effective(link, false, source, player, &mine),
            Shown::Setup(_, Origin::Player)
        );
        let slots = drawn[at(2)]
            .get("slots")
            .and_then(Json::as_array)
            .unwrap_or(&[]);
        let lists: Vec<&str> = slots
            .iter()
            .filter(|_| from_player)
            .filter(|slot| slot.get("drawn") == Some(&Json::Bool(true)))
            .filter_map(|slot| str_of(slot, "list"))
            .collect();
        let tabs: Vec<Json> = Scope::ALL
            .into_iter()
            .filter(|scope| scope.auto_open(link, &lists))
            .map(|scope| Json::str(scope.tab()))
            .collect();
        opened += tabs.len();
        assert_eq!(
            Json::Arr(tabs),
            c[4],
            "{}",
            Json::Arr(c.to_vec()).stringify()
        );
    }
    assert!(opened > 100);
}

#[test]
fn groups_mirror_as_the_page() {
    for c in list(&actions(), "mirrors") {
        let stored = Json::Obj(vec![
            ("version".into(), Json::Num(1.0)),
            ("equipped".into(), c.get("equipped").unwrap().clone()),
        ]);
        let index = c.get("index").and_then(Json::as_f64).unwrap() as usize;
        let message = c.get("message").unwrap();
        let mine = str_of(c, "mine").unwrap();
        match mirror_group(
            &Setup::normalize(Some(&stored)),
            str_of(c, "key").unwrap(),
            index,
        ) {
            Ok(Some(next)) => {
                assert_eq!(message.get("text"), Some(&Json::str("")));
                assert_eq!(next.to_json().stringify(), mine);
            }
            Ok(None) => assert_eq!(stored.stringify(), mine),
            Err(full) => {
                assert_eq!(message.get("text"), Some(&Json::Str(full)));
                assert_eq!(message.get("error"), Some(&Json::Bool(true)));
                assert_eq!(stored.stringify(), mine);
            }
        }
    }
}

#[test]
fn files_add_as_the_page() {
    let fx = actions();
    let record = fx.get("record").unwrap();
    let adds = list(&fx, "adds");
    assert!(adds.len() > 100);
    for c in adds {
        let what = c.stringify();
        let query = str_of(c, "query").unwrap();
        let param = |name: &str| {
            query
                .split_once('=')
                .filter(|(key, _)| *key == name)
                .map(|(_, value)| value)
        };
        let (link, _) = Link::read(param("reesetup"), param("reesaber"));
        let setting = c.get("source").unwrap();
        let source = source_of(link.as_ref(), Some(setting));
        let stored = c.get("stored").filter(|s| !matches!(s, Json::Null));
        let lists: Vec<&str> = list(c, "lists").iter().filter_map(Json::as_str).collect();
        let file_id = c.get("fileId").and_then(Json::as_f64).unwrap();
        let added = add_file(
            &Setup::normalize(stored),
            record,
            file_id,
            &lists,
            source,
            link.as_ref(),
        );
        let message = c.get("message").unwrap();
        assert_eq!(
            message.get("text"),
            Some(&Json::Str(added.message)),
            "{what}"
        );
        assert_eq!(
            str_of(c, "mine"),
            Some(added.setup.to_json().stringify().as_str()),
            "{what}"
        );
        let shows = if added.show_mine {
            Json::str("mine")
        } else {
            setting.clone()
        };
        assert_eq!(c.get("shows"), Some(&shows), "{what}");
    }
}

#[test]
fn module_status() {
    assert!(
        module_failed("null") && module_failed("not json") && module_failed(r#"{"failed":"trap"}"#)
    );
    assert!(!module_failed(
        r#"{"name":"ReeSabers","failed":null,"errors":[]}"#
    ));
}

#[test]
fn scopes_split_the_shown_categories() {
    let ids = |s: Scope| s.categories().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(ids(Scope::Sabers), ["sabers", "platform", "headset"]);
    assert_eq!(ids(Scope::Notes), ["notes", "bombs"]);
    let shown = CATEGORIES.iter().filter(|c| c.shown).count();
    assert_eq!(ids(Scope::Sabers).len() + ids(Scope::Notes).len(), shown);
    assert_eq!(Scope::Notes.parts(), 2 | 4);
    assert!(Scope::Sabers.has_list("platform") && !Scope::Sabers.has_list("bombs"));
    assert_eq!(Scope::ALL.map(Scope::tab), ["sabers", "notes"]);
}

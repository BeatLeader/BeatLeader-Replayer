//! environment against tests/fixtures/js-environment.json (frozen in tools/shell-fixtures.mjs): what
//! site/src/app/early.ts's envOverride / packOf and main.ts's scene of the loaded pack computed over shared/data.json's
//! scenes before the page ran them through the boot package.

use bsr_shell_core::environment::Scenes;
use bsr_shell_core::json::{self, Json};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-environment.json");
    json::parse(&std::fs::read_to_string(path).expect("tests/fixtures/js-environment.json"))
        .unwrap()
}

fn cases<'a>(fx: &'a Json, key: &str) -> &'a [Json] {
    fx.get(key).and_then(Json::as_array).unwrap()
}

fn pair(case: &Json) -> (&Json, &Json) {
    let [a, b] = case.as_array().unwrap() else {
        panic!("{case:?}")
    };
    (a, b)
}

fn scenes(fx: &Json) -> Scenes {
    Scenes::from_json(fx.get("scenes").unwrap())
}

#[test]
fn the_page_shares_the_apps_scene_index() {
    let data = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/data.json"),
    )
    .unwrap();
    let data = json::parse(&data).unwrap();
    assert_eq!(
        Scenes::from_json(data.get("scenes").unwrap()),
        scenes(&fixture())
    );
}

#[test]
fn overrides() {
    let fx = fixture();
    let scenes = scenes(&fx);
    let overrides = cases(&fx, "overrides");
    assert!(overrides.len() >= 100);
    for case in overrides {
        let got = scenes.env_override(
            case.get("setting"),
            case.get("configured").unwrap().truthy(),
            case.get("env").and_then(Json::as_str),
        );
        let want = case.get("pack").and_then(Json::as_str);
        assert_eq!(got.as_deref(), want, "{case:?}");
    }
}

#[test]
fn packs_and_scenes() {
    let fx = fixture();
    let scenes = scenes(&fx);
    for case in cases(&fx, "packs") {
        let (scene, want) = pair(case);
        assert_eq!(scenes.pack_of(scene.as_str()), want.as_str().unwrap());
    }
    for case in cases(&fx, "scenesOf") {
        let (pack, want) = pair(case);
        assert_eq!(
            pack.as_str().and_then(|pack| scenes.scene_of(pack)),
            want.as_str(),
            "{case:?}"
        );
    }
    assert_eq!(Scenes::default().pack_of(Some("BTSEnvironment")), "weave");
}

#[test]
fn the_players_environment_is_no_pack_override() {
    let scenes = scenes(&fixture());
    let player = Json::str("player");
    assert_eq!(scenes.env_override(Some(&player), false, None), None);
    assert_eq!(
        scenes.env_override(Some(&player), true, Some("billie")),
        None
    );
    assert_eq!(
        scenes
            .env_override(Some(&player), false, Some("billie"))
            .as_deref(),
        Some("billie")
    );
}

#[test]
fn recorded_environments() {
    let scenes = scenes(&fixture());
    // as BeatLeader's and TA's recordings hold them: the scene, or the game's name for it
    for (recorded, scene) in [
        ("DefaultEnvironment", Some("DefaultEnvironment")),
        ("PanicEnvironment", Some("PanicEnvironment")),
        ("Big Mirror", Some("BigMirrorEnvironment")),
        ("The First", Some("DefaultEnvironment")),
        ("Fall Out Boy", Some("PyroEnvironment")),
        ("Dragons 2.0", Some("Dragons2Environment")),
        (" Linkin Park ", Some("LinkinParkEnvironment")),
        ("BigMirror", Some("BigMirrorEnvironment")),
        ("", None),
        ("Somewhere Else", None),
    ] {
        assert_eq!(
            scenes.recorded_scene(recorded).as_deref(),
            scene,
            "{recorded:?}"
        );
    }
}

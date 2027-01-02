//! environment against the page's former site/src/app/viewer.js: its ENV_NAMES table (frozen here: the page runs this
//! crate's names now); the labels as node gave them.

use bsr_shell_play::environment::{environment_label, environment_name};

/// viewer.js's ENV_NAMES.
const VIEWER_JS_NAMES: [(&str, &str); 51] = [
    ("BTSEnvironment", "BTS"),
    ("BigMirrorEnvironment", "Big Mirror"),
    ("BillieEnvironment", "Billie"),
    ("BritneyEnvironment", "Britney Spears"),
    ("ColdplayEnvironment", "Coldplay"),
    ("ColliderEnvironment", "Collider"),
    ("CrabRaveEnvironment", "Crab Rave"),
    ("DaftPunkEnvironment", "Daft Punk"),
    ("DefaultEnvironment", "The First"),
    ("Dragons2Environment", "Dragons 2.0"),
    ("DragonsEnvironment", "Dragons"),
    ("EDMEnvironment", "EDM"),
    ("FitBeatEnvironment", "Fit Beat"),
    ("GagaEnvironment", "Gaga"),
    ("GlassDesertEnvironment", "Glass Desert"),
    ("GreenDayEnvironment", "Green Day"),
    ("GreenDayGrenadeEnvironment", "Green Day Grenade"),
    ("GridEnvironment", "Cube"),
    ("Halloween2026Environment", "Ghastly"),
    ("Halloween2Environment", "Spoooky"),
    ("HalloweenEnvironment", "Spooky"),
    ("HipHopEnvironment", "Hip Hop Mixtape"),
    ("HipHopMixtape2Environment", "Hip Hop Mixtape 2"),
    ("InterscopeEnvironment", "Interscope"),
    ("KDAEnvironment", "KDA"),
    ("KaleidoscopeEnvironment", "Kaleidoscope"),
    ("LatticeEnvironment", "Lattice"),
    ("LinkinPark2Environment", "Linkin Park 2.0"),
    ("LinkinParkEnvironment", "Linkin Park"),
    ("LizzoEnvironment", "Lizzo"),
    ("MetallicaEnvironment", "Metallica"),
    ("Monstercat2Environment", "Monstercat 2.0"),
    ("MonstercatEnvironment", "Monstercat"),
    ("MultiplayerEnvironment", "Multiplayer"),
    ("NiceEnvironment", "Nice"),
    ("OriginsEnvironment", "Origins"),
    ("Panic2Environment", "Panic 2.0"),
    ("PanicEnvironment", "Panic"),
    ("ProdigyEnvironment", "Prodigy"),
    ("PyroEnvironment", "Fall Out Boy"),
    ("QueenEnvironment", "Queen"),
    ("RockMixtapeEnvironment", "Rock Mixtape"),
    ("RocketEnvironment", "Rocket"),
    ("SkrillexEnvironment", "Skrillex"),
    ("TheRollingStonesEnvironment", "The Rolling Stones"),
    ("TheSecondEnvironment", "The Second"),
    ("TheWeekndEnvironment", "The Weeknd"),
    ("TimbalandEnvironment", "Timbaland"),
    ("TriangleEnvironment", "Triangle"),
    ("TutorialEnvironment", "Tutorial"),
    ("WeaveEnvironment", "Weave"),
];

#[test]
fn names_as_viewer_js_table() {
    for (scene, name) in VIEWER_JS_NAMES {
        assert_eq!(environment_name(scene).as_deref(), Some(name), "{scene}");
    }
}

#[test]
fn labels_as_viewer_js() {
    // (scene, environmentName, the option's text after environmentLabel), from node.
    let cases: [(Option<&str>, Option<&str>, &str); 25] = [
        (None, None, "Map\u{2019}s environment"),
        (Some(""), None, "Map\u{2019}s environment"),
        (Some("DefaultEnvironment"), Some("The First"), "The First"),
        (Some("PrismEnvironment"), Some("Prism"), "Prism"),
        (
            Some("HipHopMixtape3Environment"),
            Some("Hip Hop Mixtape 3"),
            "Hip Hop Mixtape 3",
        ),
        (Some("Environment"), None, "Map\u{2019}s environment"),
        (Some("environment"), Some("environment"), "environment"),
        (Some("ABCDefEnvironment"), Some("ABC Def"), "ABC Def"),
        (
            Some("XMLHttpRequest"),
            Some("XML Http Request"),
            "XML Http Request",
        ),
        (Some("aB1cD"), Some("a B1c D"), "a B1c D"),
        (
            Some("EnvironmentEnvironment"),
            Some("Environment"),
            "Environment",
        ),
        (Some("  Foo  Environment"), Some("Foo"), "Foo"),
        (Some("Foo\u{85}"), Some("Foo\u{85}"), "Foo\u{85}"),
        (Some("\u{feff}Bar\u{feff}"), Some("Bar"), "Bar"),
        (Some("\u{3000}Baz\u{a0}Environment"), Some("Baz"), "Baz"),
        (Some("a2B"), Some("a 2B"), "a 2B"),
        (Some("ABc"), Some("A Bc"), "A Bc"),
        (Some("AB"), Some("AB"), "AB"),
        (Some("aBC"), Some("a BC"), "a BC"),
        (
            Some("\u{c9}coleEnvironment"),
            Some("\u{c9}cole"),
            "\u{c9}cole",
        ),
        (
            Some("na\u{ef}veTest"),
            Some("na\u{ef}ve Test"),
            "na\u{ef}ve Test",
        ),
        (Some("Weave Environment"), Some("Weave"), "Weave"),
        (
            Some("MyEnvironment\n"),
            Some("My Environment"),
            "My Environment",
        ),
        (Some("GridEnvironment"), Some("Cube"), "Cube"),
        (Some("x\u{1f600}Y"), Some("x\u{1f600}Y"), "x\u{1f600}Y"),
    ];
    for (scene, name, option) in cases {
        assert_eq!(
            scene.and_then(environment_name).as_deref(),
            name,
            "{scene:?}"
        );
        let label = environment_label(scene);
        let expected_option = if name.is_some() {
            format!("Map: {option}")
        } else {
            option.to_owned()
        };
        assert_eq!(label.option, expected_option, "{scene:?}");
        let title = match name {
            Some(name) => format!(
                "The map\u{2019}s environment ({name}), the player\u{2019}s own, or Classic: a light stage that loads fast."
            ),
            None => "The map\u{2019}s environment, the player\u{2019}s own, or Classic: a light stage that loads fast."
                .to_owned(),
        };
        assert_eq!(label.title, title, "{scene:?}");
    }
}

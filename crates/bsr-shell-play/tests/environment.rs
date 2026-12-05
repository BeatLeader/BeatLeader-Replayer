//! environment against web/viewer.js: ENV_NAMES read as source text; the labels as node gives them.

use bsr_shell_play::environment::{environment_label, environment_name};

#[test]
fn names_as_viewer_js_table() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/viewer.js");
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text
        .find("const ENV_NAMES = {")
        .expect("ENV_NAMES in viewer.js");
    let body = &text[start..start + text[start..].find("};").unwrap()];
    let mut count = 0;
    for line in body.lines().skip(1) {
        let (scene, rest) = line.trim().split_once(": '").unwrap();
        let name = rest.strip_suffix("',").unwrap();
        assert_eq!(environment_name(scene).as_deref(), Some(name), "{scene}");
        count += 1;
    }
    assert_eq!(count, 51);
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
        assert_eq!(label.option, option, "{scene:?}");
        let title = match name {
            Some(name) => format!(
                "The map\u{2019}s environment ({name}), or Classic: a light stage that loads fast."
            ),
            None => "The map\u{2019}s environment, or Classic: a light stage that loads fast."
                .to_owned(),
        };
        assert_eq!(label.title, title, "{scene:?}");
    }
}

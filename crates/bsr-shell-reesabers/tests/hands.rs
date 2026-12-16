use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

fn name(key: &str) -> &'static str {
    list_of(key).unwrap().name
}

#[test]
fn copy_from_the_other_hand() {
    let setup = Setup::normalize(Some(&parse(
        r#"{"equipped":{"leftSabers":[{"presetId":1,"fileId":2,"colorSettings":{"type":3,"colorSource":0}},{"presetId":3,"fileId":4}],"rightSabers":[{"presetId":5,"fileId":6}]}}"#,
    )));
    let copied = copy_other_hand(&setup, "rightSabers").unwrap();
    assert_eq!(copied.list("rightSabers"), setup.list("leftSabers"));
    assert_eq!(copied.list("leftSabers"), setup.list("leftSabers"));
    // the settings as they are: Same hand stays Same hand
    assert_eq!(copied.list("rightSabers")[0].color.color_source, 0);
    assert_eq!(copy_other_hand(&setup, "bombs"), None);
    assert_eq!(copy_other_hand(&Setup::default(), "leftSabers"), None);

    assert_eq!(
        copy_hand(&setup, "rightSabers"),
        Some(CopyHand {
            label: "Copy from left".into(),
            title: "Replace the Right saber groups with copies of the Left saber ones, settings included."
                .into(),
            question: Some(
                "Replace the Right saber presets with copies of the Left saber ones?".into()
            ),
            enabled: true,
        })
    );
    let empty = copy_hand(&Setup::default(), "leftSabers").unwrap();
    assert_eq!(
        (
            empty.label.as_str(),
            empty.title.as_str(),
            empty.question,
            empty.enabled
        ),
        ("Copy from right", "Right saber is empty.", None, false)
    );
    assert_eq!(copy_hand(&setup, "platform"), None);
}

#[test]
fn copy_works_on_every_two_hand_list() {
    let two_hands: Vec<&Category> = CATEGORIES
        .iter()
        .filter(|category| category.lists.len() == 2)
        .collect();
    assert_eq!(
        two_hands
            .iter()
            .map(|category| category.id)
            .collect::<Vec<_>>(),
        ["sabers", "notes", "controllers", "menu"]
    );
    for category in two_hands {
        let &[left, right] = category.lists else {
            unreachable!()
        };
        let document = format!(
            r#"{{"equipped":{{"{left}":[{{"presetId":1,"fileId":2,"colorSettings":{{"type":3,"colorSource":1}},"tweaks":{{"scaleMultiplier":2}}}},{{"presetId":3,"fileId":4}}],"{right}":[{{"presetId":5,"fileId":6,"ignoreSmoothing":true}}],"platform":[{{"presetId":7,"fileId":8}}]}}}}"#
        );
        let setup = Setup::normalize(Some(&parse(&document)));
        for (to, from, side) in [(right, left, "left"), (left, right, "right")] {
            let copied = copy_other_hand(&setup, to).unwrap();
            assert_eq!(copied.list(to), setup.list(from), "{to}");
            for list in LISTS.iter().filter(|list| list.key != to) {
                assert_eq!(copied.list(list.key), setup.list(list.key), "{to}");
            }
            assert_eq!(
                copy_hand(&setup, to),
                Some(CopyHand {
                    label: format!("Copy from {side}"),
                    title: format!(
                        "Replace the {} groups with copies of the {} ones, settings included.",
                        name(to),
                        name(from)
                    ),
                    question: Some(format!(
                        "Replace the {} presets with copies of the {} ones?",
                        name(to),
                        name(from)
                    )),
                    enabled: true,
                }),
                "{to}"
            );
        }
        let mut one_hand = setup.clone();
        one_hand.lists[list_index(right).unwrap()].clear();
        assert_eq!(copy_other_hand(&one_hand, left), None, "{left}");
        let copy = copy_hand(&one_hand, left).unwrap();
        assert_eq!(
            (copy.title, copy.enabled),
            (format!("{} is empty.", name(right)), false)
        );
        let copied = copy_other_hand(&one_hand, right).unwrap();
        assert_eq!(copied.list(right), setup.list(left));
        assert_eq!(copy_hand(&one_hand, right).unwrap().question, None);
    }
    for key in CATEGORIES
        .iter()
        .filter(|category| category.lists.len() == 1)
        .flat_map(|category| category.lists)
    {
        assert_eq!(copy_hand(&Setup::default(), key), None, "{key}");
    }
}

/// tools/reesabers-tests.mjs checks the page's copy stores this same JSON.
#[test]
fn copied_notes_as_stored() {
    let setup = Setup::normalize(Some(&parse(
        r#"{"equipped":{"leftNotes":[{"presetId":7,"fileId":8,"colorSettings":{"type":1,"hue":0.25},"visibility":{"mode":1,"layerOverride":8,"inMenu":false}}],"rightNotes":[{"presetId":9,"fileId":10}]}}"#,
    )));
    let copied = copy_other_hand(&setup, "rightNotes").unwrap();
    assert_eq!(Setup::normalize(Some(&copied.to_json())), copied);
    assert_eq!(copied.to_json().stringify(), COPIED_NOTES);
}

const COPIED_NOTES: &str = r#"{"version":1,"equipped":{"leftSabers":[],"rightSabers":[],"leftNotes":[{"presetId":7,"fileId":8,"colorSettings":{"type":1,"hue":0.25,"saturation":1,"value":1,"hueShiftPerSecond":0,"fakeGlowMultiplier":1,"colorSource":0},"tweaks":{"scaleMultiplier":1,"thicknessMultiplier":1,"blurMultiplier":1,"trailLengthMultiplier":1,"trailWidthMultiplier":1,"particlesCountMultiplier":1,"distortionMultiplier":1},"ignoreSmoothing":false,"visibility":{"mode":1,"hmd":true,"desktop":true,"reflections":true,"layerOverride":8,"inGame":true,"inMenu":false,"inVR":true,"inFPFC":true}}],"rightNotes":[{"presetId":7,"fileId":8,"colorSettings":{"type":1,"hue":0.25,"saturation":1,"value":1,"hueShiftPerSecond":0,"fakeGlowMultiplier":1,"colorSource":0},"tweaks":{"scaleMultiplier":1,"thicknessMultiplier":1,"blurMultiplier":1,"trailLengthMultiplier":1,"trailWidthMultiplier":1,"particlesCountMultiplier":1,"distortionMultiplier":1},"ignoreSmoothing":false,"visibility":{"mode":1,"hmd":true,"desktop":true,"reflections":true,"layerOverride":8,"inGame":true,"inMenu":false,"inVR":true,"inFPFC":true}}],"bombs":[],"leftControllers":[],"rightControllers":[],"leftMenu":[],"rightMenu":[],"platform":[],"headset":[]}}"#;

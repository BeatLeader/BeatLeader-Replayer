use bsr_shell_play::custom_models::{
    choice_options, choice_settings, entry_uses, use_buttons, Library, ModelKind, Models, Part,
};

use super::{entry, lib, on, s, settings, A, B, C};

#[test]
fn choices_and_use_buttons() {
    let mut library = Library::default();
    let mut e = entry(A, ModelKind::Saber, 1.0);
    e.name = "Neon".into();
    library.add(e);
    library.add(entry(C, ModelKind::Note, 2.0));
    let sel = settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customTrailRight", s("https://x/t.saber")),
    ]);
    let mut models = Models::new();
    models.select(sel.clone());
    let options = |part| -> Vec<(String, String)> {
        choice_options(part, &library, &models.part(part))
            .into_iter()
            .map(|o| (o.value, o.label))
            .collect()
    };
    assert_eq!(
        options(Part::SaberLeft),
        vec![("".into(), "Game saber".into()), (A.into(), "Neon".into())]
    );
    assert_eq!(
        options(Part::TrailRight),
        vec![
            ("".into(), "Saber's own".into()),
            ("bright".into(), "Bright".into()),
            ("dim".into(), "Dim".into()),
            ("timeDependence".into(), "Time dependence".into()),
            ("slim".into(), "Slim".into()),
            ("none".into(), "None".into()),
            (A.into(), "Neon".into()),
            ("https://x/t.saber".into(), "t.saber".into()),
        ]
    );
    let both = use_buttons(ModelKind::Saber)[2];
    let set: Vec<String> = both
        .settings(&lib(B))
        .iter()
        .map(|(k, v)| format!("{k}={}", v.stringify()))
        .collect();
    assert_eq!(
        set,
        vec![
            format!("customSaberLeft=\"{B}\""),
            format!("customSaberRight=\"{B}\""),
            "customSaberEnabled=true".into()
        ]
    );
    assert!(use_buttons(ModelKind::Saber)[0].active(&sel, &lib(A)) && !both.active(&sel, &lib(A)));
    assert_eq!(
        entry_uses(&sel, ModelKind::Saber, &lib(A)),
        vec![Part::SaberLeft, Part::TrailLeft]
    );
    assert_eq!(use_buttons(ModelKind::Wall)[0].parts, &[Part::Wall]);
    let chosen = |part, value| -> Vec<String> {
        choice_settings(part, value)
            .iter()
            .map(|(k, v)| format!("{k}={}", v.stringify()))
            .collect()
    };
    assert_eq!(chosen(Part::Bombs, "game"), vec!["customBomb=\"game\""]);
    assert_eq!(
        chosen(Part::TrailLeft, "none"),
        vec!["customTrailLeft=\"none\""]
    );
    assert_eq!(
        chosen(Part::TrailRight, "timeDependence"),
        vec!["customTrailRight=\"timeDependence\""]
    );
    assert_eq!(
        chosen(Part::Wall, B),
        vec![
            format!("customWall=\"{B}\""),
            "customWallEnabled=true".into()
        ]
    );
}

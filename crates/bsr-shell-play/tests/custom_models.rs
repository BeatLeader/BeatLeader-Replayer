//! A Custom model block's states and texts against the page's TypeScript (tests/fixtures/js-custommodels.json, frozen:
//! site/src/app/custom-models/custom-models.svelte.ts's own states and texts with a stand-in player, worker, network and storage):
//! each case's transitions as the page made them.

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::custom_models::{uploads, Host, ModelError, ModelKind, ModelStatus};

fn cases() -> Vec<Json> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/js-custommodels.json");
    let text = std::fs::read_to_string(path).unwrap();
    json::parse(&text)
        .unwrap()
        .get("cases")
        .and_then(Json::as_array)
        .unwrap()
        .to_vec()
}

fn steps(cases: &[Json], name: &str) -> Vec<Json> {
    let case = cases
        .iter()
        .find(|c| c.get("name").and_then(Json::as_str) == Some(name))
        .unwrap_or_else(|| panic!("no case {name}"));
    case.get("steps").and_then(Json::as_array).unwrap().to_vec()
}

fn check(status: &ModelStatus, step: &Json) {
    let what = step.stringify();
    let text = |key: &str| step.get(key).and_then(Json::as_str).unwrap();
    assert_eq!(status.state().as_str(), text("state"), "{what}");
    assert_eq!(status.text(), text("status"), "{what}");
    assert_eq!(status.error(), text("error"), "{what}");
    assert_eq!(
        Some(&Json::Bool(status.failed())),
        step.get("failed"),
        "{what}"
    );
    let url = step.get("url").and_then(Json::as_str);
    assert_eq!(
        Some(&status.snapshot(url).to_json()),
        step.get("snapshot"),
        "{what}"
    );
}

fn report(text: &str) -> Json {
    json::parse(text).unwrap()
}

/// A case's transitions after the first step.
type Then = Box<dyn Fn(&mut ModelStatus)>;

const NEON: &str =
    r#"{"model":{"name":"Neon","author":"A","bomb":null},"stats":{"programs_failed":0}}"#;

#[test]
fn off_and_nothing_kept_as_the_page() {
    let cases = cases();
    let off = steps(&cases, "off");
    for (kind, step) in ModelKind::ALL.into_iter().zip(&off) {
        check(&ModelStatus::new(kind, Host::Browser), step);
    }
    for kind in ModelKind::ALL {
        let steps = steps(&cases, &format!("noUpload {}", kind.id()));
        let mut status = ModelStatus::new(kind, Host::Browser);
        status.loading();
        check(&status, &steps[0]);
        status.fail(&ModelError::NoUpload.text(kind, Host::Browser));
        check(&status, &steps[1]);
    }
}

#[test]
fn urls_as_the_page() {
    let cases = cases();
    let kind = ModelKind::Saber;
    let failed = |error: String| {
        move |status: &mut ModelStatus| {
            status.fail(&error);
        }
    };
    let drawn = |file: String| {
        move |status: &mut ModelStatus| {
            status.preparing(&file);
            status.ready(&file, report(NEON));
        }
    };
    let error = |error: ModelError| error.text(kind, Host::Browser);
    let urls: Vec<(&str, Then)> = vec![
        (
            "ftp://example.com/a.saber",
            Box::new(failed(error(ModelError::Scheme))),
        ),
        (
            "https://example.com/missing.saber",
            Box::new(failed(error(ModelError::Download(404)))),
        ),
        (
            "https://example.com/huge.saber",
            Box::new(failed(error(ModelError::TooBig))),
        ),
        (
            "https://example.com/offline.saber",
            Box::new(failed("Failed to fetch".into())),
        ),
        (
            "https://example.com/models/My%20Saber.saber",
            Box::new(drawn("My Saber.saber".into())),
        ),
        ("https://example.com/", Box::new(drawn(kind.unnamed()))),
    ];
    for (url, then) in urls {
        let steps = steps(&cases, &format!("url {url}"));
        let mut status = ModelStatus::new(kind, Host::Browser);
        status.loading();
        check(&status, &steps[0]);
        then(&mut status);
        check(&status, &steps[1]);
    }
    assert!(Host::Browser.fetches("blob") && !Host::Native.fetches("blob"));
    assert!(!Host::Native.fetches("ftp") && Host::Native.fetches("https"));
}

#[test]
fn uploads_as_the_page() {
    let cases = cases();
    let steps = steps(&cases, "uploads");
    let kind = ModelKind::Saber;
    let error = |error: ModelError| error.text(kind, Host::Browser);
    let mut status = ModelStatus::new(kind, Host::Browser);
    let mut at = steps.iter();
    let mut check_next = |status: &ModelStatus| check(status, at.next().unwrap());
    // the size check fails before the first await: the converting step already shows it
    status.converting("big.saber");
    status.fail(&error(ModelError::TooBig));
    for _ in 0..3 {
        check_next(&status);
    }
    for (file, failure) in [
        ("empty.saber", error(ModelError::Unconvertible)),
        ("bad.saber", "not a SaberFactory bundle".to_owned()),
        ("crash.saber", "out of memory".to_owned()),
        ("crash2.saber", error(ModelError::ConverterFailed)),
    ] {
        status.converting(file);
        check_next(&status);
        status.fail(&failure);
        check_next(&status);
        check_next(&status);
    }
    status.converting("a.saber");
    check_next(&status);
    status.preparing("a.saber");
    check_next(&status);
    let failing = r#"{"model":{"name":"Neon","author":"A"},"stats":{"programs_failed":2}}"#;
    status.ready("a.saber", report(failing));
    check_next(&status);
    status.converting("b.saber");
    check_next(&status);
    status.preparing("b.saber");
    check_next(&status);
    let unnamed = r#"{"model":{"name":"","author":""},"stats":{"programs_failed":0}}"#;
    status.ready("b.saber", report(unnamed));
    status.not_kept("b.saber");
    check_next(&status);
    status.converting("c.saber");
    check_next(&status);
    status.fail("Corrupted zip archive");
    check_next(&status);
    check_next(&status);
    status.converting("d.saber");
    check_next(&status);
    status.preparing("d.saber");
    check_next(&status);
    status.ready("d.saber", report(r#"{"model":null,"stats":{}}"#));
    check_next(&status);
    status.clear();
    check_next(&status);
    assert!(at.next().is_none());
}

#[test]
fn uploaded_categories_as_the_page() {
    let cases = cases();
    let steps = steps(&cases, "uploads list");
    let list = |step: &Json| -> Vec<String> {
        let values = step.get("uploads").and_then(Json::as_array).unwrap();
        values.iter().map(Json::to_js_string).collect()
    };
    let mut saber = ModelStatus::new(ModelKind::Saber, Host::Browser);
    let mut note = ModelStatus::new(ModelKind::Note, Host::Browser);
    assert_eq!(uploads(&saber, &note), list(&steps[0]));
    note.ready(
        "n.cyoob",
        report(r#"{"model":{"name":"N","bomb":{"mesh":1}},"stats":{}}"#),
    );
    assert_eq!(uploads(&saber, &note), list(&steps[1]));
    saber.ready("s.saber", report(r#"{"model":{"name":"S"},"stats":{}}"#));
    assert_eq!(uploads(&saber, &note), list(&steps[2]));
    note.ready(
        "n2.cyoob",
        report(r#"{"model":{"name":"N2","bomb":false},"stats":{}}"#),
    );
    assert_eq!(uploads(&saber, &note), list(&steps[3]));
}

#[test]
fn the_apps_own_texts() {
    let kind = ModelKind::Wall;
    assert_eq!(
        ModelError::Scheme.text(kind, Host::Native),
        "Wall URL must use HTTP or HTTPS."
    );
    let mut status = ModelStatus::new(kind, Host::Native);
    status.ready("x.box", Json::Null);
    status.not_kept("x.box");
    assert_eq!(
        status.text(),
        "Using x.box. The file couldn't be kept; upload it again after restarting."
    );
    assert_eq!(
        ModelError::ConversionTimeout.text(kind, Host::Native),
        "Wall conversion took too long. The previous selection is still available."
    );
    assert_eq!(
        ModelError::GpuTimeout.text(kind, Host::Native),
        "Wall GPU setup took too long."
    );
    assert_eq!(
        ModelError::Cancelled.text(kind, Host::Browser),
        "Wall conversion cancelled."
    );
    status.drawn();
    assert_eq!(status.state().as_str(), "active");
    assert_eq!("note".parse(), Ok(ModelKind::Note));
}

use bsr_shell_core::json;
use bsr_shell_play::custom_models::{
    library_line, size_text, BeatModsInfo, Library, ModelKind, ModelRef,
};

use super::{entry, lib, A, B, C};

#[test]
fn the_library() {
    let mut library = Library::default();
    library.add(entry(A, ModelKind::Saber, 1.0));
    let mut b = entry(B, ModelKind::Saber, 2.0);
    b.beatmods = Some(BeatModsInfo {
        id: 8155,
        name: "RSIH".into(),
        icon: "https://beatmods.com/files/8155/1.gif".into(),
        uploader: "OozVR".into(),
    });
    library.add(b);
    library.add(entry(C, ModelKind::Note, 3.0));
    let order: Vec<&str> = library.entries().iter().map(|e| e.md5.as_str()).collect();
    assert_eq!(order, vec![C, B, A]);
    assert_eq!(library.of_kind(ModelKind::Saber).count(), 2);
    let found = library
        .find(ModelKind::Saber, &ModelRef::BeatMods(8155))
        .unwrap();
    assert_eq!(
        (
            found.md5.as_str(),
            found.display_name(),
            found.display_author()
        ),
        (B, "RSIH".to_owned(), "OozVR".to_owned())
    );
    assert_eq!(found.source(), ModelRef::BeatMods(8155));
    assert_eq!(library.get(A).unwrap().source(), lib(A));
    assert!(library.named(B, "RSIH Sabers", "Synapse"));
    assert!(!library.named(B, "RSIH Sabers", "Synapse"));
    library.add(entry(B, ModelKind::Saber, 4.0));
    let again = library.get(B).unwrap();
    assert_eq!(
        (again.name.as_str(), again.beatmods.as_ref().map(|b| b.id)),
        ("RSIH Sabers", Some(8155))
    );
    assert_eq!(library.entries()[0].md5, B);
    let json = library.to_json();
    assert_eq!(Library::from_json(&json), library);
    assert_eq!(Library::from_json(&json::parse(r#"[{"md5":"x","kind":"saber"},{"md5":"0123456789ABCDEF0123456789ABCDEF","kind":"rock"}]"#).unwrap()).entries().len(), 0);
    assert_eq!(library.bytes(), 3 * 1536);
    assert_eq!(
        library_line(&library, ModelKind::Wall),
        "No walls kept yet; all kept models use 5 KB."
    );
    assert_eq!(
        library_line(&Library::default(), ModelKind::Note),
        "No notes kept yet."
    );
    assert_eq!(library.remove(A).map(|e| e.md5), Some(A.to_owned()));
    assert_eq!(
        library_line(&library, ModelKind::Saber),
        "1 saber kept; all kept models use 3 KB."
    );
    assert_eq!(size_text(1536), "2 KB");
    assert_eq!(size_text(5_358_084), "5.1 MB");
}

#[test]
fn entries_without_a_file_are_dropped() {
    let mut library = Library::default();
    library.add(entry(A, ModelKind::Saber, 1.0));
    library.add(entry(B, ModelKind::Note, 2.0));
    library.add(entry(C, ModelKind::Saber, 3.0));
    library.retain_files(|md5| md5 != B);
    let order: Vec<&str> = library.entries().iter().map(|e| e.md5.as_str()).collect();
    assert_eq!(order, vec![C, A]);
    library.retain_files(|_| false);
    assert!(library.entries().is_empty());
}

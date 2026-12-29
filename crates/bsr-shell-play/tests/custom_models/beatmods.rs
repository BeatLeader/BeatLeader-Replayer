use bsr_shell_core::json;
use bsr_shell_play::custom_models::beatmods::{self, Asset, BrowseQuery, Failure, Sort};
use bsr_shell_play::custom_models::{
    entry_views, part_rows, BeatModsInfo, Library, ModelKind, Models,
};

use super::{entry, on, s, settings, A, B};

const LIST: &str = r#"{"result":{"data":{"json":{"assets":[
 {"id":8241,"type":"saber_saber","name":"T7-Fracture Point","uploader":{"displayName":"Terra-7","username":"terra7_"},"iconUrls":["https://beatmods.com/files/8241/1.gif"],"fileHash":"10067DCFB24A84DC890E30360E61E037","fileSize":5358084,"downloadUrl":"https://beatmods.com/files/8241/T7-Fracture Point.saber","status":"queue","tags":["CustomTrails"],"linkedIds":[],"createdAt":"2026-12-24T21:11:40.494Z","updatedAt":"2026-12-24T21:12:36.665Z","license":"cc0-1.0"},
 {"id":8169,"type":"saber_saber","name":"DOF Slim","uploader":{"displayName":"","username":"dof"},"iconUrls":["https://beatmods.com/files/8169/1.mp4"],"fileHash":"aa","fileSize":100,"downloadUrl":"https://beatmods.com/files/8169/DOF%20Slim.saber","status":"verified","tags":["CustomTrails","Thin"],"linkedIds":[{"id":8168,"linkType":"alternate"},{"id":9,"linkType":"altFormat"}],"createdAt":"2026-11-01T00:00:00.000Z","updatedAt":"2026-12-01T00:00:00.000Z","license":"custom","description":"Slim"},
 {"id":8168,"type":"saber_saber","name":"DOF Dim","uploader":{"displayName":"DOF"},"iconUrls":[],"fileHash":"bb","fileSize":99999999,"downloadUrl":"https://beatmods.com/files/8168/DOF Dim.saber","status":"verified","tags":["CustomTrails","CustomColors"],"linkedIds":[],"createdAt":"2026-11-02T00:00:00.000Z","updatedAt":"2026-11-02T00:00:00.000Z"},
 {"id":7000,"type":"saber_saber","name":"Alpha","uploader":{"displayName":"Zed"},"iconUrls":["https://beatmods.com/files/7000/1.png"],"fileHash":"cc","fileSize":10,"downloadUrl":"https://beatmods.com/files/7000/Alpha.saber","status":"verified","tags":["Thin"],"linkedIds":[],"createdAt":"2025-01-01T00:00:00.000Z","updatedAt":"2026-12-20T00:00:00.000Z"},
 {"id":"bad"}
]}}}}"#;

#[test]
fn beatmods_lists_and_browse() {
    assert_eq!(
        beatmods::list_url("saber_saber"),
        "https://beatmods.com/api/trpc/v3.assets.getAssets?input=%7B%22json%22%3A%7B%22type%22%3A%22saber_saber%22%7D%7D"
    );
    assert_eq!(
        beatmods::asset_url(8155),
        "https://beatmods.com/api/trpc/v3.assets.getAssetById?input=%7B%22json%22%3A%7B%22id%22%3A8155%7D%7D"
    );
    assert_eq!(
        beatmods::platforms(ModelKind::Saber)[1],
        ("saber_whacker", "Quest")
    );
    assert_eq!(beatmods::kind_of_type("note_cyoob"), Some(ModelKind::Note));
    let assets = beatmods::read_list(LIST).unwrap();
    assert_eq!(assets.len(), 4);
    let slim = &assets[1];
    assert_eq!(
        (
            slim.uploader.as_str(),
            slim.file_name(),
            slim.alternates.clone()
        ),
        ("dof", "DOF Slim.saber".to_owned(), vec![8168])
    );
    assert!(slim.icon_is_video() && !assets[3].icon_is_video());
    assert_eq!(assets[0].md5, "10067dcfb24a84dc890e30360e61e037");
    assert_eq!(assets[0].file_name(), "T7-Fracture Point.saber");
    assert_eq!(
        assets[0].download,
        "https://beatmods.com/files/8241/T7-Fracture%20Point.saber"
    );
    assert_eq!(
        slim.download,
        "https://beatmods.com/files/8169/DOF%20Slim.saber"
    );
    assert_eq!(
        assets[2].refusal().as_deref(),
        Some("DOF Dim exceeds 64 MiB.")
    );
    assert_eq!(slim.refusal(), None);
    assert_eq!(
        beatmods::card_title(slim, &assets),
        "Slim\nAlso as: DOF Dim\nLicense: custom"
    );
    assert_eq!(beatmods::card_sub(slim), "by dof · CustomTrails, Thin");
    let page = |query: BrowseQuery| -> Vec<u64> {
        beatmods::browse(&assets, &query)
            .shown
            .into_iter()
            .map(|k| assets[k].id)
            .collect()
    };
    assert_eq!(page(BrowseQuery::default()), vec![8168, 8169, 7000]);
    assert_eq!(
        page(BrowseQuery {
            sort: Sort::Name,
            ..Default::default()
        }),
        vec![7000, 8168, 8169]
    );
    assert_eq!(
        page(BrowseQuery {
            sort: Sort::Updated,
            ..Default::default()
        }),
        vec![7000, 8169, 8168]
    );
    assert_eq!(
        page(BrowseQuery {
            sort: Sort::Author,
            ..Default::default()
        }),
        vec![8168, 8169, 7000]
    );
    assert_eq!(
        page(BrowseQuery {
            search: "dof".into(),
            ..Default::default()
        }),
        vec![8168, 8169]
    );
    assert_eq!(
        page(BrowseQuery {
            search: "thin zed".into(),
            ..Default::default()
        }),
        vec![7000]
    );
    assert_eq!(
        page(BrowseQuery {
            tags: vec!["CustomTrails".into(), "Thin".into()],
            ..Default::default()
        }),
        vec![8169]
    );
    let p = beatmods::browse(
        &assets,
        &BrowseQuery {
            page: 9,
            ..Default::default()
        },
    );
    assert_eq!((p.page, p.pages, p.total), (1, 1, 3));
    assert_eq!(beatmods::browse_line(&p), "3 models");
    assert_eq!(
        beatmods::tag_chips(&assets, &["Pride".into()]),
        vec!["CustomTrails", "Thin", "CustomColors", "Pride"]
    );
    let query = BrowseQuery {
        search: "a".into(),
        platform: 1,
        tags: vec!["Thin".into()],
        sort: Sort::Name,
        page: 2,
    };
    assert_eq!(BrowseQuery::from_json(&query.to_json()), query);
    assert_eq!(query.asset_type(ModelKind::Saber), "saber_whacker");
    assert_eq!(query.asset_type(ModelKind::Wall), "wall_box");
    let one = beatmods::read_asset(r#"{"result":{"data":{"json":{"id":8155,"type":"saber_whacker","name":"RSIH","status":"verified"}}}}"#).unwrap();
    assert_eq!(one.kind(), Some(ModelKind::Saber));
    assert_eq!(
        beatmods::read_asset("<html>"),
        Err("BeatMods could not load: the answer does not read".into())
    );
    assert_eq!(
        beatmods::list_error(Failure::Status(503)),
        "BeatMods answered HTTP 503."
    );
    assert_eq!(
        beatmods::list_error(Failure::Blocked),
        "The BeatMods list can't load on this site yet. Add files instead."
    );
    assert_eq!(
        beatmods::download_error("Alpha", Failure::Status(404)),
        "Alpha download: HTTP 404"
    );
    assert_eq!(
        beatmods::mismatch_error("Alpha"),
        "Alpha: the download doesn't match BeatMods' file."
    );
    let a = Asset::read(&json::parse(r#"{"id":5,"type":"note_bloq","name":"N","downloadUrl":"https://beatmods.com/files/5/"}"#).unwrap()).unwrap();
    assert_eq!(a.file_name(), "N.bloq");
}

#[test]
fn beatmods_pages_on_rows_entries_and_cards() {
    assert_eq!(beatmods::page_url(8155), "https://beatmods.com/assets/8155");
    let mut library = Library::default();
    let mut kept = entry(A, ModelKind::Saber, 1.0);
    kept.beatmods = Some(BeatModsInfo {
        id: 8155,
        name: "RSIH".into(),
        icon: String::new(),
        uploader: "U".into(),
    });
    library.add(kept);
    library.add(entry(B, ModelKind::Saber, 2.0));
    let mut models = Models::new();
    models.select(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s(B)),
        ("customTrailLeft", s("dim")),
        ("customTrailRight", s("beatmods:7976")),
    ]));
    let pages: Vec<(&str, Option<String>)> = part_rows(&models, &library, ModelKind::Saber)
        .into_iter()
        .map(|row| (row.view.part.id(), row.page))
        .collect();
    assert_eq!(
        pages,
        vec![
            ("saberLeft", Some("https://beatmods.com/assets/8155".into())),
            ("saberRight", None),
            ("trailLeft", None),
            (
                "trailRight",
                Some("https://beatmods.com/assets/7976".into())
            ),
        ]
    );
    let entries: Vec<(String, Option<String>)> = entry_views(&models, &library, ModelKind::Saber)
        .into_iter()
        .map(|e| (e.md5, e.page))
        .collect();
    assert_eq!(
        entries,
        vec![
            (B.to_owned(), None),
            (
                A.to_owned(),
                Some("https://beatmods.com/assets/8155".into())
            )
        ]
    );
    let mut off = Models::new();
    off.select(settings(&[("customSaberLeft", s(A))]));
    assert!(part_rows(&off, &library, ModelKind::Saber)
        .iter()
        .all(|row| row.page.is_none()));
}

#[test]
fn beatmods_assets_of_another_kind_are_refused() {
    let note = Asset::read(&json::parse(r#"{"id":5001,"type":"note_bloq","name":"Stray Note","fileSize":10,"downloadUrl":"https://beatmods.com/files/5001/Stray Note.bloq"}"#).unwrap()).unwrap();
    assert_eq!(
        note.refusal_for(ModelKind::Saber).as_deref(),
        Some("Stray Note is not a saber.")
    );
    assert_eq!(note.refusal_for(ModelKind::Note), None);
    let big = Asset::read(&json::parse(r#"{"id":9,"type":"wall_box","name":"Big","fileSize":99999999,"downloadUrl":"https://beatmods.com/files/9/Big.box"}"#).unwrap()).unwrap();
    assert_eq!(
        big.refusal_for(ModelKind::Wall).as_deref(),
        Some("Big exceeds 64 MiB.")
    );
    assert_eq!(
        big.refusal_for(ModelKind::Note).as_deref(),
        Some("Big is not a note.")
    );
    assert_eq!(
        beatmods::kind_error(ModelKind::Saber, "saber_whacker", "Q"),
        None
    );
    assert_eq!(
        beatmods::kind_error(ModelKind::Wall, "platform", "P").as_deref(),
        Some("P is not a wall.")
    );
}

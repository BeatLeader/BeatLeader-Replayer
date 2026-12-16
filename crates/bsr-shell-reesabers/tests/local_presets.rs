use bsr_format::zip::stored_zip;
use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

/// An archive of stored entries, as PresetArchive writes its assets.
fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    stored_zip(entries.iter().copied())
}

#[test]
fn root_types_as_the_mods_peek() {
    let cases: [(&str, i32); 12] = [
        (
            r#"{"ModVersion":"0.4.0","Version":2,"RootSettings":{"Type":12},"Roots":[]}"#,
            12,
        ),
        // legacy presets: no RootSettings (a saber)
        (
            r#"{"ModVersion":"0.3.14","Version":1,"LocalTransform":{},"RootSettings":{"Type":7}}"#,
            0,
        ),
        (r#"{"Version":1,"Modules":[{"Type":3}]}"#, 0),
        // a float Type isn't RootType's integer; nested objects are skipped
        (r#"{"RootSettings":{"Type":7.0}}"#, 0),
        (
            r#"{"RootSettings":{"A":{"Type":3},"B":[1,{"Type":4}],"Type":9}}"#,
            9,
        ),
        (r#"{"RootSettings":{"Type":"7","Type":8}}"#, 8),
        // ReadAsString takes no object: an exception, the default
        (r#"{"ModVersion":{},"RootSettings":{"Type":7}}"#, 0),
        (
            r#"{"ModVersion":null,"Name":"x","RootSettings":{"Type":7}}"#,
            7,
        ),
        (
            "\u{feff}// comment\n{ /* a */ \"RootSettings\" : { \"Type\" : 13 } }",
            13,
        ),
        (r#"{"RootSettings":{"Type":99999999999}}"#, 0),
        (r#"{"RootSettings":{"Type":-1}}"#, -1),
        ("[1, 2]", 0),
    ];
    for (text, root) in cases {
        assert_eq!(peek_root_type(text.as_bytes()), root, "{text}");
    }
    let archive = zip(&[
        ("textures/a.png", b"png"),
        (
            "preset.json",
            br#"{"ModVersion":"0.4.0","RootSettings":{"Type":7}}"#,
        ),
    ]);
    assert_eq!(peek_root_type(&archive), 7);
    assert_eq!(peek_root_type(&zip(&[("other.json", b"{}")])), 0);
}

#[test]
fn local_files_and_urls() {
    let note = zip(&[("preset.json", br#"{"RootSettings":{"Type":8}}"#)]);
    let record = read_local(&note, "My Note.reesaber", None).unwrap();
    let id = record.get("id").and_then(Json::as_f64).unwrap();
    assert!(is_local(id), "{id}");
    assert_eq!(
        record,
        parse(&format!(
            r#"{{"id":{id},"name":"My Note","files":[{{"id":{id},"name":"My Note.reesaber","rootType":8}}]}}"#
        ))
    );
    // the same bytes, the same id, whatever the name
    assert_eq!(
        read_local(&note, "copy.reesaber", None).unwrap().get("id"),
        record.get("id")
    );
    assert_eq!(local_record_of(&record), Some(record.clone()));
    assert_eq!(local_origin(&record).as_deref(), Some("on this device"));

    let url = "https://example.com/presets/My%20Saber.json";
    let legacy = br#"{"ModVersion":"0.3.14","Version":1,"Modules":[]}"#;
    let from_url = read_local(legacy, &url_file_name(url), Some(url)).unwrap();
    let url_id = from_url.get("id").and_then(Json::as_f64).unwrap();
    assert!(is_local(url_id) && url_id != id);
    assert_eq!(
        from_url,
        parse(&format!(
            r#"{{"id":{url_id},"name":"My Saber","files":[{{"id":{url_id},"name":"My Saber.json","rootType":0,"link":"{url}"}}]}}"#
        ))
    );
    assert_eq!(
        read_local(b"{\"Version\":2}", "other.json", Some(url))
            .unwrap()
            .get("id"),
        from_url.get("id"),
        "a URL's id is its URL's"
    );
    assert_eq!(local_origin(&from_url).as_deref(), Some("from example.com"));
    assert_eq!(local_origin(&parse(r#"{"id":5,"files":[]}"#)), None);

    assert_eq!(
        read_local(b"\x89PNG", "a.png", None).unwrap_err(),
        "a.png isn't a ReeSabers preset (a .reesaber or .json file)."
    );
    assert_eq!(
        read_local(&zip(&[("x.json", b"{}")]), "a.reesaber", None).unwrap_err(),
        "a.reesaber isn't a ReeSabers preset (a .reesaber or .json file)."
    );
    assert_eq!(
        read_local(br#"{"RootSettings":{"Type":4}}"#, "Pointer.json", None).unwrap_err(),
        "Pointer is a menu pointer preset: the viewer's setup has no menu lists."
    );
    assert_eq!(
        read_local(br#"{"RootSettings":{"Type":99}}"#, "x.json", None).unwrap_err(),
        "x is a preset of a kind the viewer doesn't know (99)."
    );
    assert_eq!(
        read_local(&vec![b' '; MAX_LOCAL_BYTES + 1], "big.json", None).unwrap_err(),
        "big.json is larger than 64 MiB."
    );
    assert_eq!(
        local_record_of(&parse(
            r#"{"id":5,"files":[{"id":5,"name":"a","rootType":0}]}"#
        )),
        None,
        "a portal id"
    );
}

#[test]
fn urls_of_local_presets() {
    assert_eq!(
        local_url("  https://example.com/a b.json ").as_deref(),
        Ok("https://example.com/a%20b.json")
    );
    assert_eq!(local_url("http://x.org/p").as_deref(), Ok("http://x.org/p"));
    for bad in [
        "",
        "example.com/a.json",
        "ftp://x.org/a",
        "file:///C:/a.json",
        "https://",
    ] {
        assert_eq!(local_url(bad), Err(LOCAL_URL_INVALID), "{bad}");
    }
    assert_eq!(url_file_name("https://x.org/dir/"), "x.org");
    assert_eq!(
        url_file_name("https://x.org/a/R%C3%A9e.reesaber?v=1"),
        "Rée.reesaber"
    );
    assert_eq!(
        local_url_error("https://x.org/a", UrlFailure::Blocked),
        "https://x.org/a didn't load: the site can't be reached, or it doesn't let other sites read its files (CORS)."
    );
    assert_eq!(
        local_url_error("https://x.org/a", UrlFailure::Status(404)),
        "https://x.org/a didn't load: the site answered 404."
    );
}

#[test]
fn local_presets_in_the_setup() {
    let saber = read_local(br#"{"Version":1}"#, "Mine.json", None).unwrap();
    let id = saber.get("id").and_then(Json::as_f64).unwrap();
    let added = add_local(&Setup::default(), &saber, Source::None, None).unwrap();
    assert_eq!(
        added.message,
        "Mine (Mine.json) added to Left saber and Right saber."
    );
    assert!(added.show_mine);
    let setup = added.setup;
    assert_eq!(setup.local_ids(), [id]);
    // stored and read back, a local group stays; a mixed one doesn't
    let stored = setup.to_json();
    assert_eq!(Setup::normalize(Some(&stored)), setup);
    let mixed = parse(&format!(
        r#"{{"equipped":{{"leftSabers":[{{"presetId":{id},"fileId":3}},{{"presetId":3,"fileId":4}}]}}}}"#
    ));
    assert_eq!(Setup::normalize(Some(&mixed)).list("leftSabers").len(), 1);
    // a link never carries them
    let decoded = decode_setup(&encode_setup(&setup)).unwrap();
    assert!(decoded.is_empty());

    let records = vec![(id, saber.clone())];
    assert_eq!(local_names(&setup, &records), ["Mine"]);
    assert_eq!(local_names(&setup, &[]), ["a missing local preset"]);
    assert_eq!(
        local_notice(&local_names(&setup, &records)).as_deref(),
        Some("Mine is a local preset: remove it to save your setup to your profile or copy a link to it.")
    );
    assert_eq!(
        local_notice(&["A".into(), "B".into(), "C".into()]).as_deref(),
        Some("A, B and C are local presets: remove them to save your setup to your profile or copy a link to it.")
    );
    assert_eq!(local_notice(&[]), None);
    assert_eq!(
        local_missing(Some(&saber)),
        "Mine isn't on this device any more: load its file again."
    );

    let mut full = setup.clone();
    for i in [0, 1] {
        full.lists[i] = vec![full.lists[i][0].clone(); MAX_GROUPS];
    }
    assert_eq!(
        add_local(&full, &saber, Source::Mine, None).unwrap_err(),
        "Left saber and Right saber already have 4 groups."
    );
    full.lists[1].pop();
    let added = add_local(&full, &saber, Source::Mine, None).unwrap();
    assert_eq!(added.message, "Mine (Mine.json) added to Right saber.");
    assert!(!added.show_mine);
}

/// BSR_REESABERS_PRESETS: a JSON file of {preset file's path: its RootSettings.Type}.
#[test]
#[ignore]
fn real_presets_peek_as_the_mod() {
    let list = std::env::var("BSR_REESABERS_PRESETS").unwrap();
    let expected = parse(&std::fs::read_to_string(list).unwrap());
    let mut n = 0;
    for (path, root) in expected.as_object().unwrap() {
        let bytes = std::fs::read(path).unwrap();
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy();
        let record = read_local(&bytes, &name, None);
        assert_eq!(
            f64::from(peek_root_type(&bytes)),
            root.as_f64().unwrap(),
            "{path}"
        );
        println!("{name}: {:?}", record.map(|r| r.get("files").cloned()));
        n += 1;
    }
    assert!(n > 0);
}

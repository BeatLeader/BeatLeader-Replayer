//! sources against tests/fixtures/js-net.json, bit for bit.

use bsr_shell_core::sources;
use serde_json::Value;

fn fixture() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-net.json");
    serde_json::from_slice(
        &std::fs::read(&path)
            .expect("tests/fixtures/js-net.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

#[test]
fn net_urls() {
    let f = fixture();
    let urls = [
        "https://cdn.replays.beatleader.xyz/1-2-ExpertPlus-Standard-ABC.bsor",
        "https://cdn.assets.beatleader.xyz/a.png",
        "https://beatsaver.com/x",
    ];
    let links = [
        "https://cdn.discordapp.com/attachments/1/2/replay.bsor?ex=1",
        "https://api.beatleader.com/replay/1",
        "https://api.beatleader.xyz/replay/2",
        "https://api.beatleader.net/replay/3",
        "https://example.com/a.bsor",
    ];
    for case in f["net"].as_array().unwrap() {
        let host = case["host"].as_str().unwrap();
        let api = sources::api_url(host);
        assert_eq!(api, case["api"], "{host}");
        for (k, u) in urls.iter().enumerate() {
            assert_eq!(
                sources::replace_cdn_url(u, host),
                case["cdn"][k],
                "{host} {u}"
            );
        }
        for (k, l) in links.iter().enumerate() {
            assert_eq!(
                sources::normalize_link(l, api),
                case["links"][k],
                "{host} {l}"
            );
        }
    }
}

#[test]
fn source_forms() {
    assert_eq!(
        sources::score_url("https://api.beatleader.com", "123"),
        "https://api.beatleader.com/score/123?fallbackToRedirect=true"
    );
    assert_eq!(
        sources::player_score_url(
            "https://api.beatleader.com",
            "general",
            "7",
            "ABC",
            "ExpertPlus",
            "Standard"
        ),
        "https://api.beatleader.com/score/general/7/ABC/ExpertPlus/Standard"
    );
    assert_eq!(
        sources::map_folder_difficulty_path("verticalstandard", "expertplus"),
        "verticalstandard/ExpertPlus.dat"
    );
    assert_eq!(
        sources::map_folder_difficulty_path("VerticalStandard", "expertplus"),
        "Standard/ExpertPlus.dat"
    );
    assert_eq!(
        sources::map_folder_difficulty_path("360degree", "Hard"),
        "360Degree/Hard.dat"
    );
    let h = "6f3e5a591648dbb927199c6deba7647ac85b341a";
    assert_eq!(
        sources::zip_fallbacks(h, None),
        vec![
            format!("https://r2cdn.beatsaver.com/{h}.zip"),
            format!("https://cdn.beatsaver.com/{h}.zip")
        ]
    );
    assert_eq!(
        sources::zip_fallbacks(h, Some((&h.to_uppercase(), "https://x/y.zip")))[0],
        "https://x/y.zip"
    );
    assert_eq!(
        sources::zip_fallbacks(h, Some(("other", "https://x/y.zip")))[2],
        "https://x/y.zip"
    );
    assert_eq!(
        sources::layout_from_offsets(100, 900, Some(1000)),
        Some(sources::ReplayLayout {
            frames_at: 100,
            frames_end: 899,
            custom_data_at: Some(999)
        })
    );
    assert_eq!(
        sources::layout_from_offsets(100, 900, Some(800))
            .unwrap()
            .custom_data_at,
        None
    );
    assert_eq!(sources::layout_from_offsets(0, 900, None), None);
    assert_eq!(sources::normalize_hash("custom_level_ABC"), "abc");
    assert_eq!(sources::encode_component("a b/c+d"), "a%20b%2Fc%2Bd");
    assert_eq!(
        sources::encode_component("AZaz09-_.!~*'()"),
        "AZaz09-_.!~*'()"
    );
    assert_eq!(sources::encode_component("\u{0}\u{7f}#$&+,/:;=?@[]^`{|}\"<>%é😀"), "%00%7F%23%24%26%2B%2C%2F%3A%3B%3D%3F%40%5B%5D%5E%60%7B%7C%7D%22%3C%3E%25%C3%A9%F0%9F%98%80");
    assert_eq!(
        sources::vivify_mirror_bundle(439194816),
        "https://cdn.maps.beatleader.com/vivify/439194816.vivify"
    );
}

//! sources.rs and hitplan.rs against web/net.js and hitsounds.js (tests/fixtures/js.json, from
//! tools/shell-fixtures.mjs), bit for bit.

use bsr_shell::{hitplan, sources};
use serde_json::Value;

fn fixture() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js.json");
    serde_json::from_slice(&std::fs::read(&path).expect("tests/fixtures/js.json: run node tools/shell-fixtures.mjs")).unwrap()
}

#[test]
fn net_urls() {
    let f = fixture();
    let urls = ["https://cdn.replays.beatleader.xyz/1-2-ExpertPlus-Standard-ABC.bsor", "https://cdn.assets.beatleader.xyz/a.png", "https://beatsaver.com/x"];
    let links = ["https://cdn.discordapp.com/attachments/1/2/replay.bsor?ex=1", "https://api.beatleader.com/replay/1", "https://api.beatleader.xyz/replay/2", "https://api.beatleader.net/replay/3", "https://example.com/a.bsor"];
    for case in f["net"].as_array().unwrap() {
        let host = case["host"].as_str().unwrap();
        let api = sources::api_url(host);
        assert_eq!(api, case["api"], "{host}");
        for (k, u) in urls.iter().enumerate() {
            assert_eq!(sources::replace_cdn_url(u, host), case["cdn"][k], "{host} {u}");
        }
        for (k, l) in links.iter().enumerate() {
            assert_eq!(sources::normalize_link(l, api), case["links"][k], "{host} {l}");
        }
    }
}

#[test]
fn draws() {
    let f = fixture();
    let draws = f["draws"].as_array().unwrap();
    assert!(draws.len() >= 27);
    for d in draws {
        let time = d["time"].as_f64().unwrap() as f32;
        let (i, salt) = (d["i"].as_u64().unwrap() as usize, d["salt"].as_u64().unwrap() as u32);
        // A draw is an integer / 2^32: compared as that integer, exact in JSON.
        assert_eq!((hitplan::draw(time, i, salt) * 4_294_967_296.0) as u64, d["bits"].as_u64().unwrap(), "draw({time}, {i}, {salt})");
    }
}

#[test]
fn pickers() {
    let f = fixture();
    for p in f["picks"].as_array().unwrap() {
        let n = p["n"].as_u64().unwrap() as usize;
        let mut picker = hitplan::Picker::new(n);
        // Math.fround(k * 0.37): the product in double, then f32.
        let got: Vec<u64> = (0..40).map(|k| picker.pick(hitplan::draw((k as f64 * 0.37) as f32, k, 1)) as u64).collect();
        let want: Vec<u64> = p["sequence"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!(got, want, "picker of {n}");
    }
}

#[test]
fn miss_curves() {
    let f = fixture();
    for c in f["curves"].as_array().unwrap() {
        let duration = c["duration"].as_f64().unwrap();
        let got = hitplan::miss_curve(duration);
        let want: Vec<f32> = c["values"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        assert_eq!(got.len(), want.len(), "curve {duration}");
        // V8's Math.exp and the platform's may differ in a double's last bit: at most one f32 step apart.
        for (k, (a, b)) in got.iter().zip(&want).enumerate() {
            assert!(a == b || (a - b).abs() <= f32::EPSILON * b.abs().max(1e-30), "curve {duration} [{k}]: {a} vs {b}");
        }
    }
}

#[test]
fn plan_static_picks() {
    // Two long, one short, a bad cut delivered twice within 10 ms (the second gets no BadCut clip).
    let cut = [1.0f32, 0.0, 0.0, 1.0, 1.0, 1.05, 1.5, 1.0, 0.0, 0.9, 2.0, 1.55, 1.6, 0.0, 1.0, 0.9, 2.0, 1.555, 2.0, 1.0, 0.0, 1.0, 3.0, f32::INFINITY];
    let plan = hitplan::plan_static(&cut, true, true);
    assert_eq!(plan.len(), 4);
    assert_eq!(plan[2].set, hitplan::ClipSet::Short);
    assert!(plan.iter().all(|s| (hitplan::PITCH_MIN..hitplan::PITCH_MAX).contains(&s.pitch)));
    assert!(plan[1].bad.is_some() && plan[2].bad.is_none(), "{plan:?}");
    assert!(plan[3].bad.is_none() && plan[3].result == hitplan::RESULT_MISS);
    assert_eq!(plan[0].pitch, hitplan::PITCH_MIN + (hitplan::PITCH_MAX - hitplan::PITCH_MIN) * hitplan::draw(1.0, 0, 0));
    let click = hitplan::Choice::from_setting("click");
    assert_eq!(click.hit_point(), 0.17993);
    assert_eq!(hitplan::Choice::from_setting("nonsense"), click);
    assert_eq!(hitplan::Choice::from_setting("game").hit_point(), hitplan::HIT);
    assert!((hitplan::Choice::from_setting("tick").level() - 10f64.powf(34.84 / 20.0)).abs() < 1e-12);
    assert_eq!(hitplan::real_offset(0.17993), (0.0, 0.15));
    let (delay, offset) = hitplan::real_offset(0.00009);
    assert!(offset == 0.0 && (delay - (0.17993 - 0.15 - 0.00009)).abs() < 1e-12);
}

#[test]
fn source_forms() {
    assert_eq!(sources::score_url("https://api.beatleader.com", "123"), "https://api.beatleader.com/score/123?fallbackToRedirect=true");
    assert_eq!(sources::player_score_url("https://api.beatleader.com", "general", "7", "ABC", "ExpertPlus", "Standard"), "https://api.beatleader.com/score/general/7/ABC/ExpertPlus/Standard");
    assert_eq!(sources::map_folder_difficulty_path("verticalstandard", "expertplus"), "verticalstandard/ExpertPlus.dat");
    assert_eq!(sources::map_folder_difficulty_path("VerticalStandard", "expertplus"), "Standard/ExpertPlus.dat");
    assert_eq!(sources::map_folder_difficulty_path("360degree", "Hard"), "360Degree/Hard.dat");
    let h = "6f3e5a591648dbb927199c6deba7647ac85b341a";
    assert_eq!(sources::zip_fallbacks(h, None), vec![format!("https://r2cdn.beatsaver.com/{h}.zip"), format!("https://cdn.beatsaver.com/{h}.zip")]);
    assert_eq!(sources::zip_fallbacks(h, Some((&h.to_uppercase(), "https://x/y.zip")))[0], "https://x/y.zip");
    assert_eq!(sources::zip_fallbacks(h, Some(("other", "https://x/y.zip")))[2], "https://x/y.zip");
    assert_eq!(sources::layout_from_offsets(100, 900, Some(1000)), Some(sources::ReplayLayout { frames_at: 100, frames_end: 899, custom_data_at: Some(999) }));
    assert_eq!(sources::layout_from_offsets(100, 900, Some(800)).unwrap().custom_data_at, None);
    assert_eq!(sources::layout_from_offsets(0, 900, None), None);
    assert_eq!(sources::normalize_hash("custom_level_ABC"), "abc");
    assert_eq!(sources::encode_component("a b/c+d"), "a%20b%2Fc%2Bd");
    assert_eq!(sources::vivify_mirror_bundle(439194816), "https://cdn.maps.beatleader.com/vivify/439194816.vivify");
}

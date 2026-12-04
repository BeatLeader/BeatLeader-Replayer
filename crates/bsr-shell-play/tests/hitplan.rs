//! hitplan against tests/fixtures/js-hitsounds.json, bit for bit.

use bsr_shell_play::hitplan;
use serde_json::Value;

fn fixture() -> Value {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-hitsounds.json");
    serde_json::from_slice(
        &std::fs::read(&path)
            .expect("tests/fixtures/js-hitsounds.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

#[test]
fn draws() {
    let f = fixture();
    let draws = f["draws"].as_array().unwrap();
    assert!(draws.len() >= 27);
    for d in draws {
        let time = d["time"].as_f64().unwrap() as f32;
        let (i, salt) = (
            d["i"].as_u64().unwrap() as usize,
            d["salt"].as_u64().unwrap() as u32,
        );
        assert_eq!(
            (hitplan::draw(time, i, salt) * 4_294_967_296.0) as u64,
            d["bits"].as_u64().unwrap(),
            "draw({time}, {i}, {salt})"
        );
    }
}

#[test]
fn pickers() {
    let f = fixture();
    for p in f["picks"].as_array().unwrap() {
        let n = p["n"].as_u64().unwrap() as usize;
        let mut picker = hitplan::Picker::new(n);
        // Math.fround(k * 0.37): the product in double, then f32.
        let got: Vec<u64> = (0..40)
            .map(|k| picker.pick(hitplan::draw((k as f64 * 0.37) as f32, k, 1)) as u64)
            .collect();
        let want: Vec<u64> = p["sequence"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert_eq!(got, want, "picker of {n}");
    }
}

#[test]
fn miss_curves() {
    let f = fixture();
    for c in f["curves"].as_array().unwrap() {
        let duration = c["duration"].as_f64().unwrap();
        let got = hitplan::miss_curve(duration);
        let want: Vec<f32> = c["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        assert_eq!(got.len(), want.len(), "curve {duration}");
        // V8's Math.exp and the platform's may differ in the last bit.
        for (k, (a, b)) in got.iter().zip(&want).enumerate() {
            assert!(
                a == b || (a - b).abs() <= f32::EPSILON * b.abs().max(1e-30),
                "curve {duration} [{k}]: {a} vs {b}"
            );
        }
    }
}

#[test]
fn plan_static_picks() {
    // Two long, one short, a bad cut delivered twice within 10 ms (the second gets no BadCut clip).
    let cut = [
        1.0f32,
        0.0,
        0.0,
        1.0,
        1.0,
        1.05,
        1.5,
        1.0,
        0.0,
        0.9,
        2.0,
        1.55,
        1.6,
        0.0,
        1.0,
        0.9,
        2.0,
        1.555,
        2.0,
        1.0,
        0.0,
        1.0,
        3.0,
        f32::INFINITY,
    ];
    let plan = hitplan::plan_static(&cut, true, true);
    assert_eq!(plan.len(), 4);
    assert_eq!(plan[2].set, hitplan::ClipSet::Short);
    assert!(plan
        .iter()
        .all(|s| (hitplan::PITCH_MIN..hitplan::PITCH_MAX).contains(&s.pitch)));
    assert!(
        plan[1].bad_clip.is_some() && plan[2].bad_clip.is_none(),
        "{plan:?}"
    );
    assert!(plan[3].bad_clip.is_none() && plan[3].result == hitplan::CutResult::Miss);
    assert_eq!(
        plan[0].pitch,
        hitplan::PITCH_MIN + (hitplan::PITCH_MAX - hitplan::PITCH_MIN) * hitplan::draw(1.0, 0, 0)
    );
    let click = hitplan::Choice::from_setting("click");
    assert_eq!(click.hit_point(), 0.17993);
    assert_eq!(hitplan::Choice::from_setting("nonsense"), click);
    assert_eq!(
        hitplan::Choice::from_setting("game").hit_point(),
        hitplan::GAME_HIT_POINT
    );
    assert!(
        (hitplan::Choice::from_setting("tick").level() - 10f64.powf(34.84 / 20.0)).abs() < 1e-12
    );
    assert_eq!(hitplan::real_offset(0.17993), (0.0, 0.15));
    let (delay, offset) = hitplan::real_offset(0.00009);
    assert!(offset == 0.0 && (delay - (0.17993 - 0.15 - 0.00009)).abs() < 1e-12);
}

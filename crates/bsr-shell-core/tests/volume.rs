//! volume against tests/fixtures/js-volume.json (frozen in tools/shell-fixtures.mjs): what site/src/app/audio/volume.ts and
//! the chrome's volume state computed before the page ran it through the boot package.

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::js_string_to_number;
use bsr_shell_core::settings::{Device, Settings};
use bsr_shell_core::volume::{
    clamp01, step_volume, stored_volume, volume_icon, volume_label, volume_levels, Mute,
    VolumeIcon, VolumeKey, VolumeLevels,
};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-volume.json");
    json::parse(&std::fs::read_to_string(path).expect("tests/fixtures/js-volume.json")).unwrap()
}

fn cases<'a>(fx: &'a Json, key: &str) -> &'a [Json] {
    fx.get(key).and_then(Json::as_array).unwrap()
}

fn num(v: &Json) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// A number the fixture wrote as its text (-0, NaN and Infinity kept).
fn written(v: &Json) -> f64 {
    js_string_to_number(v.as_str().unwrap())
}

fn pair(case: &Json) -> (&Json, &Json) {
    let [a, b] = case.as_array().unwrap() else {
        panic!("{case:?}")
    };
    (a, b)
}

#[test]
fn levels_over_the_settings() {
    let fx = fixture();
    for case in cases(&fx, "levels") {
        let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
        for (k, v) in case.get("values").unwrap().as_object().unwrap() {
            s.write(k, v.clone());
        }
        let l = volume_levels(&s);
        let want = case.get("levels").unwrap();
        for (name, v) in [
            ("master", l.master),
            ("music", l.music),
            ("hits", l.hits),
            ("song", l.song),
            ("hit", l.hit),
        ] {
            assert_eq!(v, num(want.get(name).unwrap()), "{name} of {case:?}");
        }
        let levels = [
            (VolumeKey::Master, l.master),
            (VolumeKey::Music, l.music),
            (VolumeKey::HitSounds, l.hits),
        ];
        for (key, level) in levels {
            assert_eq!(level, clamp01(s.num(key.setting())));
        }
    }
}

#[test]
fn steps() {
    let fx = fixture();
    let steps = cases(&fx, "steps");
    assert!(steps.len() >= 32);
    for case in steps {
        // JSON.stringify wrote NaN as null.
        let v = num(case.get("value").unwrap());
        let (up, fine) = (
            case.get("up").unwrap().truthy(),
            case.get("fine").unwrap().truthy(),
        );
        assert_eq!(
            step_volume(v, up, fine),
            num(case.get("step").unwrap()),
            "{case:?}"
        );
    }
}

#[test]
fn mute_and_unmute() {
    let fx = fixture();
    for case in cases(&fx, "mutes") {
        let mut mute = Mute::default();
        if let Some(saved) = case.get("saved").and_then(Json::as_f64) {
            mute.toggle(saved);
        }
        let next = mute.toggle(num(case.get("master").unwrap()));
        assert_eq!(next, num(case.get("next").unwrap()), "{case:?}");
        assert_eq!(
            mute.muted(),
            case.get("muted").unwrap().truthy(),
            "{case:?}"
        );
        if let Some(kept) = case.get("kept").and_then(Json::as_f64) {
            assert_eq!(mute.toggle(0.9), kept, "{case:?}");
        }
    }
}

#[test]
fn icons_labels_and_stored_texts() {
    let fx = fixture();
    for case in cases(&fx, "icons") {
        let (master, want) = pair(case);
        assert_eq!(
            volume_icon(written(master)).name(),
            want.as_str().unwrap(),
            "{case:?}"
        );
    }
    for case in cases(&fx, "labels") {
        let (level, want) = pair(case);
        assert_eq!(
            volume_label(clamp01(written(level))),
            want.as_str().unwrap()
        );
    }
    for case in cases(&fx, "stored") {
        let (level, want) = pair(case);
        assert_eq!(stored_volume(written(level)), want.as_str().unwrap());
    }
    assert_eq!(volume_label(-0.0), "0%");
    assert_eq!(volume_icon(f64::NAN), VolumeIcon::Up);
}

#[test]
fn levels_of_values() {
    let l = VolumeLevels::of(|key| match key {
        VolumeKey::Master => 0.5,
        VolumeKey::Music => 2.0,
        VolumeKey::HitSounds => f64::NAN,
    });
    assert_eq!(
        (l.master, l.music, l.hits, l.song, l.hit),
        (0.5, 1.0, 0.0, 0.5, 0.0)
    );
    assert!(clamp01(-0.0).is_sign_positive());
}

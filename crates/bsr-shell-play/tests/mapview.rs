//! mapview against tests/fixtures/js-mapview.json: every number as the same double.

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::mapview::{self, Wheel, WheelSteps};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-mapview.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-mapview.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

fn f(v: &Json) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn opt_u32(v: &Json) -> Option<u32> {
    v.as_f64().map(|x| x as u32)
}

#[test]
fn precision_values_as_map_view_js() {
    let fx = fixture();
    for c in arr(fx.get("clamp").unwrap()) {
        let c = arr(c);
        let got = match &c[0] {
            Json::Str(s) => mapview::clamp_text(s),
            v => mapview::clamp_value(f(v)),
        };
        assert_eq!(got, opt_u32(&c[1]), "clampValue({})", c[0].stringify());
    }
    for c in arr(fx.get("scale").unwrap()) {
        let v: Vec<u32> = arr(c).iter().map(|x| f(x) as u32).collect();
        assert_eq!(
            [
                mapview::scale_value(v[0], true),
                mapview::scale_value(v[0], false),
                mapview::nudge_value(v[0], true),
                mapview::nudge_value(v[0], false)
            ],
            [v[1], v[2], v[3], v[4]],
            "value {}",
            v[0]
        );
    }
    for c in arr(fx.get("stored").unwrap()) {
        let c = arr(c);
        let text = c[0].as_str();
        let want: Vec<Vec<u32>> = arr(&c[1])
            .iter()
            .map(|b| arr(b).iter().map(|x| f(x) as u32).collect())
            .collect();
        let got = mapview::parse_precision(text);
        assert_eq!(
            got.iter().map(|b| b.to_vec()).collect::<Vec<_>>(),
            want,
            "parsePrecision({:?})",
            text
        );
    }
}

#[test]
fn beat_steps_as_map_view_js() {
    let fx = fixture();
    let steps = arr(fx.get("steps").unwrap());
    assert!(steps.len() > 1000);
    for c in steps {
        let c = arr(c);
        let origins: Vec<f64> = arr(&c[0]).iter().map(f).collect();
        let got = mapview::step_beat(f(&c[1]), f(&c[2]), f(&c[3]) as i32, &origins);
        assert_eq!(
            got.to_bits(),
            f(&c[4]).to_bits(),
            "stepBeat({}, {}, {}, {:?}) = {} not {}",
            f(&c[1]),
            f(&c[2]),
            f(&c[3]),
            origins,
            got,
            f(&c[4])
        );
    }
}

#[test]
fn wheel_steps_as_map_view_js() {
    let fx = fixture();
    for run in arr(fx.get("wheel").unwrap()) {
        let mut w = WheelSteps::default();
        for e in arr(run) {
            let e = arr(e);
            let ev = Wheel {
                delta_y: f(&e[0]),
                delta_x: f(&e[1]),
                shift: e[2] == Json::Bool(true),
                mode: f(&e[3]) as u32,
            };
            assert_eq!(
                w.take(ev, f(&e[4])),
                f(&e[5]) as i32,
                "event {}",
                Json::Arr(e.to_vec()).stringify()
            );
        }
    }
}

#[test]
fn bookmarks_as_map_view_js() {
    let fx = fixture();
    let times = [1.0, 5.0, 5.005, 20.2857, 60.0];
    let idx = |v: Option<usize>| v.map_or(-1.0, |i| i as f64);
    for c in arr(fx.get("lookups").unwrap()) {
        let c = arr(c);
        let (t, tol) = (f(&c[0]), f(&c[1]));
        assert_eq!(
            idx(mapview::bookmark_after(&times, t)),
            f(&c[2]),
            "after {t}"
        );
        assert_eq!(
            idx(mapview::bookmark_before(&times, t, tol)),
            f(&c[3]),
            "before {t} {tol}"
        );
    }
    let labels = arr(fx.get("labels").unwrap());
    let mut rows = [0usize; 3];
    for c in labels {
        let track = f(c.get("track").unwrap());
        let min_width = c
            .get("minWidth")
            .and_then(Json::as_f64)
            .unwrap_or(f64::INFINITY);
        let items: Vec<(f64, f64)> = arr(c.get("items").unwrap())
            .iter()
            .map(|i| (f(&arr(i)[0]), f(&arr(i)[1])))
            .collect();
        let got = mapview::place_labels(&items, track, 4.0, min_width);
        let want = arr(c.get("placed").unwrap());
        assert_eq!(got.len(), want.len());
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            let w = arr(w);
            assert_eq!(
                (g.row as f64, g.left.to_bits(), g.width.to_bits()),
                (f(&w[0]), f(&w[1]).to_bits(), f(&w[2]).to_bits()),
                "track {track} min {min_width} label {k}: {g:?} vs {}",
                Json::Arr(w.to_vec()).stringify()
            );
            rows[(g.row + 1) as usize] += 1;
        }
    }
    assert!(rows.iter().all(|&n| n > 0), "{rows:?}");
    for c in arr(fx.get("colors").unwrap()) {
        let c = arr(c);
        let color = c[0].as_array().map(|v| {
            let mut out = [0.0, 0.0, 0.0, 1.0];
            for (o, x) in out.iter_mut().zip(v) {
                *o = f(x);
            }
            out
        });
        let (rgb, dark) = mapview::bookmark_color(color);
        let css = c[1].get("background").and_then(Json::as_str).unwrap();
        assert_eq!(format!("rgb({}, {}, {})", rgb[0], rgb[1], rgb[2]), css);
        assert_eq!(Json::Bool(dark), *c[1].get("dark").unwrap());
    }
}

//! mapsettings::banner against tests/fixtures/js-banner.json (what map-settings.ts's render and setting-text.ts made).

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::mapsettings::banner::{self, BannerFacts, MapLayer, SettingRows};
use bsr_shell_play::mapsettings::{map_request, skipped_lines, vivify_marks};

fn read(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array().unwrap_or_default()
}

fn get<'a>(v: &'a Json, key: &str) -> &'a Json {
    v.get(key).unwrap_or(&Json::Null)
}

fn s(v: &Json) -> &str {
    v.as_str().unwrap_or("")
}

fn option_text(key: &str, value: &str, text: &str) -> String {
    if key == "environment" && value == "map" {
        " Big Mirror (the map’s) ".into()
    } else {
        text.into()
    }
}

#[test]
fn banner_as_map_settings_ts() {
    let fx = json::parse(&read("tests/fixtures/js-banner.json")).unwrap();
    let rows = SettingRows::parse(&read("../../shared/settings-panel.json"));
    for c in arr(get(&fx, "texts")) {
        let c = arr(c);
        if c.len() == 2 {
            assert_eq!(rows.label(s(&c[0])), s(&c[1]));
            continue;
        }
        let value = match &c[1] {
            Json::Str(t) if t == "undefined" => None,
            v => Some(v),
        };
        assert_eq!(
            rows.text(s(&c[0]), value, &option_text),
            s(&c[2]),
            "{} {}",
            s(&c[0]),
            c[1].stringify()
        );
    }
    for run in arr(get(&fx, "runs")) {
        let request = map_request(get(run, "settings"), s(get(run, "difficulty")));
        let lines: Vec<(String, String, String)> = skipped_lines(&request.skipped)
            .into_iter()
            .map(|(l, v, r)| (l, v, r.to_owned()))
            .collect();
        let vivify = vivify_marks(get(run, "vivify"));
        let user = get(run, "user").clone();
        let user_value = |k: &str| user.get(k).cloned();
        let game_view = get(run, "gameView") == &Json::Bool(true);
        let mut applied = !game_view;
        for state in arr(get(run, "states")) {
            // every request here has settings: a map layer
            let map = Some(MapLayer {
                values: &request.values,
                sources: &request.sources,
                applied,
            });
            let facts = BannerFacts {
                map,
                user: &user_value,
                skipped: &lines,
                vivify_marks: vivify.len(),
                game_view,
            };
            let b = banner::banner(&rows, &facts, &option_text);
            let want = get(state, "banner");
            let ctx = format!("{} {}", get(run, "settings").stringify(), game_view);
            assert_eq!(Json::Bool(b.shown), *get(want, "shown"), "{ctx}");
            assert_eq!(Json::Bool(b.applied), *get(want, "applied"), "{ctx}");
            assert_eq!(
                Json::Bool(b.toggle_shown),
                *get(want, "toggleShown"),
                "{ctx}"
            );
            assert_eq!(b.title, s(get(want, "title")), "{ctx}");
            assert_eq!(b.detail, s(get(want, "detail")), "{ctx}");
            let got: Vec<String> = b
                .lines
                .iter()
                .map(|l| format!("{}|{}|{}|{}", l.label, l.value, l.title, l.kind.name()))
                .collect();
            let want_lines: Vec<String> = arr(get(want, "lines"))
                .iter()
                .map(|l| {
                    format!(
                        "{}|{}|{}|{}",
                        s(get(l, "label")),
                        s(get(l, "value")),
                        s(get(l, "title")),
                        s(get(l, "kind"))
                    )
                })
                .collect();
            assert_eq!(got, want_lines, "{ctx}");
            let mut marks = Vec::new();
            let mut volume = Vec::new();
            if let Some(m) = map.filter(|m| m.applied) {
                for (k, _) in m.values {
                    let yours = rows.text(k, user_value(k).as_ref(), &option_text);
                    let title = banner::map_mark_title(&m, k, &yours);
                    marks.push(format!("{k}|map|{title}|true"));
                    if banner::VOLUME_LABELS.iter().any(|v| v.0 == k) {
                        volume.push(format!("{k}|map|{title}"));
                    }
                }
            }
            for (k, text, lock) in &vivify {
                marks.push(if k == "notes" {
                    format!("notes/settings|Vivify|{text}|true")
                } else {
                    format!("{k}|Vivify|{text}|{lock}")
                });
            }
            let want_marks: Vec<String> = arr(get(state, "marks"))
                .iter()
                .map(|m| {
                    let key = m
                        .get("key")
                        .or(m.get("id"))
                        .map(|k| s(k).to_owned())
                        .unwrap_or_else(|| format!("{}/{}", s(get(m, "tab")), s(get(m, "sub"))));
                    format!(
                        "{key}|{}|{}|{}",
                        s(get(m, "tag")),
                        s(get(m, "title")),
                        get(m, "lock").stringify()
                    )
                })
                .collect();
            assert_eq!(marks, want_marks, "{ctx}");
            let want_volume: Vec<String> = get(state, "volume")
                .as_object()
                .unwrap_or_default()
                .iter()
                .map(|(k, v)| format!("{k}|{}|{}", s(get(v, "tag")), s(get(v, "title"))))
                .collect();
            assert_eq!(volume, want_volume, "{ctx}");
            applied = !applied;
        }
    }
}

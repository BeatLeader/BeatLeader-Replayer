use super::CMP;
use bsr_format::package::LoadedMap;
use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors, Color};
use bsr_game::LightShow;
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

pub(super) fn c4(v: &Value) -> Option<[f32; 4]> {
    let a = v.as_array()?;
    let f = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    (a.len() >= 3).then(|| [f(0), f(1), f(2), if a.len() > 3 { f(3) } else { 1.0 }])
}

pub(super) fn v3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    Some(Vec3::new(
        a.first()?.as_f64()? as f32,
        a.get(1)?.as_f64()? as f32,
        a.get(2)?.as_f64()? as f32,
    ))
}

pub(super) fn cdiff(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    if a[3].abs() < 1e-4 && b[3].abs() < 1e-4 {
        return 0.0;
    }
    (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

pub(super) fn qdeg(a: Quat, b: Quat) -> f32 {
    (2.0 * a.normalize().dot(b.normalize()).abs().min(1.0).acos()).to_degrees()
}

/// BeatmapLevel.GetEnvironmentName, as bsr-shot resolves it.
pub(super) fn environment_scene(map: &LoadedMap) -> String {
    let info = &map.info;
    if let Some(idx) = map.difficulty.environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    if map.characteristic == "360Degree" || map.characteristic == "90Degree" {
        return if info.all_directions_environment_name.is_empty() {
            "GlassDesertEnvironment".into()
        } else {
            info.all_directions_environment_name.clone()
        };
    }
    info.environment_name.clone()
}

pub(super) fn probe_freezes(run_dir: &Path) -> Vec<(f64, Value)> {
    let name = run_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut parts = name.splitn(4, '-');
    let (Some(date), Some(time), Some(_), Some(label)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Vec::new();
    };
    let secs = |hms: &str| -> Option<i64> {
        let v: i64 = hms.parse().ok()?;
        Some(v / 10000 * 3600 + v / 100 % 100 * 60 + v % 100)
    };
    let Some(t0) = secs(time) else {
        return Vec::new();
    };
    let Ok(dir) = std::fs::read_dir(CMP) else {
        return Vec::new();
    };
    for e in dir.filter_map(|e| e.ok()) {
        let d = e.file_name().to_string_lossy().to_string();
        let Some(rest) = d.strip_prefix(&format!("{label}-{date}-")) else {
            continue;
        };
        if !secs(rest).is_some_and(|t| (t - t0).abs() <= 5) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(e.path().join("probe")) else {
            continue;
        };
        let mut out = Vec::new();
        for f in files.filter_map(|f| f.ok()).map(|f| f.path()) {
            if !f
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("freeze-"))
            {
                continue;
            }
            let Some(j) = read_json(&f) else { continue };
            let Some(song) = j["songTime"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or(j["songTime"].as_f64())
            else {
                continue;
            };
            out.push((song, j));
        }
        if !out.is_empty() {
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            return out;
        }
    }
    Vec::new()
}

/// Heck's ColorBaseProvider values as bsr-shot sets them
pub(super) fn provider_colors(
    map: &LoadedMap,
    lighting: &Value,
    show: &LightShow,
    left_handed: bool,
) -> [[f32; 4]; 11] {
    let cs = &lighting["colorScheme"];
    let d = |v: &Value, def: Color| bsr_game::lights::scheme::color_of(v).unwrap_or(def);
    let (mut a, mut b, mut o) = (
        d(
            &cs["saberA"],
            [0.784_313_7, 0.078_431_38, 0.078_431_38, 1.0],
        ),
        d(&cs["saberB"], [0.156_862_7, 0.556_862_7, 0.823_529_4, 1.0]),
        d(&cs["obstacle"], [1.0, 0.188_235_3, 0.188_235_3, 1.0]),
    );
    let gc = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    if let Some(s) = beatmap_scheme(&map.info, &map.difficulty).filter(|s| s.override_notes) {
        a = gc(&s.saber_a);
        b = gc(&s.saber_b);
        o = gc(&s.obstacles);
    }
    let sc = songcore_colors(&map.info, &map.difficulty);
    a = sc.color_left.unwrap_or(a);
    b = sc.color_right.unwrap_or(b);
    o = sc.obstacle.unwrap_or(o);
    let s = show.scheme();
    let boost = |x: Color, n: Color| if s.supports_boost { x } else { n };
    let (n0, n1) = if left_handed { (b, a) } else { (a, b) };
    [
        n0,
        n1,
        o,
        a,
        b,
        s.color0,
        s.color1,
        s.color_w,
        boost(s.color0_boost, s.color0),
        boost(s.color1_boost, s.color1),
        boost(s.color_w_boost, s.color_w),
    ]
}

#[derive(Default, Clone, Copy)]
pub(super) struct Count {
    pub(super) n: usize,
    pub(super) off: usize,
}

impl Count {
    pub(super) fn add(&mut self, off: bool) {
        self.n += 1;
        self.off += off as usize;
    }
}

pub(super) const KINDS: [&str; 11] = [
    "ids", "lights", "tubes", "tube-mul", "active", "poses", "rings", "rot", "dir", "js-ids",
    "sum-ids",
];

pub(super) struct PairOut {
    pub(super) counts: BTreeMap<&'static str, Count>,
    pub(super) detail: Vec<String>,
}

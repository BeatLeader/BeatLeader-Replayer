use super::*;

/// The global MAIN_EFFECT_ENABLED keyword off (the Bloom off): the MainEffect white boost types
/// boost like their always-on siblings, SimpleLit reads _EmissionFogSuppression for
/// _MainEffectFogSuppression, CustomParticles drops _BloomMultiplier, the neon shaders compile a
/// white boost of their own.
pub fn main_effect_off(entry: &Value) -> Value {
    let mut e = entry.clone();
    let mut swapped = false;
    if let Some(list) = e["keywords"].as_array_mut() {
        for k in list.iter_mut() {
            let to = match k.as_str() {
                Some("_WHITEBOOSTTYPE_MAINEFFECT") => "_WHITEBOOSTTYPE_ALWAYS",
                Some("_VERTEX_WHITEBOOSTTYPE_MAINEFFECT") => "_VERTEX_WHITEBOOSTTYPE_ALWAYS",
                Some("_RIM_WHITEBOOSTTYPE_MAINEFFECT") => "_RIM_WHITEBOOSTTYPE_ALWAYS",
                Some("_EMISSIONCOLORTYPE_MAINEFFECT") => "_EMISSIONCOLORTYPE_WHITEBOOST",
                _ => continue,
            };
            *k = Value::String(to.to_string());
            swapped = true;
        }
    }
    match e["shader"].as_str().unwrap_or("") {
        "Custom/SimpleLit" => {
            let v = e["params"]["_EmissionFogSuppression"]
                .as_f64()
                .unwrap_or(0.0);
            e["params"]["_MainEffectFogSuppression"] = Value::from(v);
        }
        "Custom/CustomParticles" if swapped => e["params"]["_BloomMultiplier"] = Value::from(1.0),
        _ => {}
    }
    e["mainEffectOff"] = Value::Bool(true);
    e
}

pub fn keywords(entry: &Value) -> BTreeSet<String> {
    entry["keywords"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|k| k.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub fn param(entry: &Value, name: &str, default: f32) -> f32 {
    let v = &entry["params"][name];
    v.as_f64()
        .or_else(|| v.get(0).and_then(Value::as_f64))
        .map_or(default, |v| v as f32)
}

/// The entry's linearParams come out linear.
pub fn param4(entry: &Value, name: &str, default: [f32; 4]) -> [f32; 4] {
    let Some(a) = entry["params"][name].as_array() else {
        return default;
    };
    let mut v = default;
    for (i, x) in a.iter().take(4).enumerate() {
        v[i] = x.as_f64().unwrap_or(default[i] as f64) as f32;
    }
    let linear = entry["linearParams"]
        .as_array()
        .is_some_and(|l| l.iter().any(|p| p.as_str() == Some(name)));
    if linear {
        for c in &mut v[..3] {
            *c = srgb_to_linear(*c);
        }
    }
    v
}

/// (scale.xy, offset.xy)
pub fn texture_st(entry: &Value, slot: &str) -> [f32; 4] {
    let t = &entry["params"][format!("tex:{slot}")];
    let f = |v: &Value, i: usize, d: f64| v.get(i).and_then(|x| x.as_f64()).unwrap_or(d) as f32;
    [
        f(&t["scale"], 0, 1.0),
        f(&t["scale"], 1, 1.0),
        f(&t["offset"], 0, 0.0),
        f(&t["offset"], 1, 0.0),
    ]
}

pub(super) fn flag(entry: &Value, name: &str) -> f32 {
    b(param(entry, name, 0.0) != 0.0)
}

pub(super) fn b(v: bool) -> f32 {
    if v {
        1.0
    } else {
        0.0
    }
}

/// 0 object / 1 world / 2 world centered
pub(super) fn dissolve_space(on: impl Fn(&str) -> bool) -> f32 {
    if on("_DISSOLVE_SPACE_WORLD_CENTERED") {
        2.0
    } else if on("_DISSOLVE_SPACE_WORLD") {
        1.0
    } else {
        0.0
    }
}

/// The exporter's 2D atlas of a Texture3D (z slices in tiles of (width + 2) x (height + 2), a
/// one-texel repeat border each): ((width, height, depth, tilesX), (atlas w, atlas h)).
pub(super) fn atlas3d(entry: &Value, slot: &str) -> ([f32; 4], [f32; 4]) {
    let t = &entry["params"][format!("tex:{slot}")]["tex3d"];
    let f = |k: &str| t[k].as_f64().unwrap_or(1.0) as f32;
    (
        [f("width"), f("height"), f("depth"), f("tilesX")],
        [
            f("tilesX") * (f("width") + 2.0),
            f("tilesY") * (f("height") + 2.0),
            0.0,
            0.0,
        ],
    )
}

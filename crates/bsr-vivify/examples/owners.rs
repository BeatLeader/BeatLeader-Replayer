//! What animates what: `--example owners -- <bundle>`: every Animator, PlayableDirector, Light and
//! MonoBehaviour with its GameObject path, and every AnimationClip's bindings (class, path,
//! attribute names resolved by CRC32 where the bundle's paths and a few known names match).
use bsr_vivify::{class, AssetBundle, ObjRef, Value};
use std::collections::HashMap;

const ATTRIBUTES: &[&str] = &[
    "m_Intensity",
    "m_Color.r",
    "m_Color.g",
    "m_Color.b",
    "m_Color.a",
    "m_Range",
    "m_SpotAngle",
    "m_Enabled",
    "m_IsActive",
    "m_ShadowStrength",
    "m_BounceIntensity",
];

fn summary(ab: &AssetBundle, file: usize, v: &Value, depth: usize) -> String {
    match v {
        Value::Obj(f) if f.len() == 2 && f[0].0 == "m_FileID" && f[1].0 == "m_PathID" => {
            match ab.resolve(file, v) {
                Some(r) => {
                    let name = ab
                        .read(r)
                        .ok()
                        .map(|x| x.string("m_Name").to_string())
                        .unwrap_or_default();
                    format!("<{} {name}>", class::name(ab.class_of(r)))
                }
                None => "null".into(),
            }
        }
        Value::Obj(f) if depth > 0 => {
            let inner: Vec<String> = f
                .iter()
                .map(|(k, x)| format!("{k}: {}", summary(ab, file, x, depth - 1)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
        Value::Array(a) if depth > 0 => {
            let inner: Vec<String> = a
                .iter()
                .take(12)
                .map(|x| summary(ab, file, x, depth - 1))
                .collect();
            let more = if a.len() > 12 {
                format!(", ... {} items", a.len())
            } else {
                String::new()
            };
            format!("[{}{more}]", inner.join(", "))
        }
        _ => v.summary(0, 4),
    }
}

/// Streamed, dense and constant curves in binding order: (time, a, b, c, value) per key.
fn curves_of(c: &Value) -> Vec<Vec<f32>> {
    let mut curves: Vec<Vec<f32>> = Vec::new();
    let Some(parts) = c.path("m_MuscleClip.m_Clip.data") else {
        return curves;
    };
    if let Some(s) = parts.get("m_StreamedClip") {
        let words = s.words("data");
        curves.resize(s.int("curveCount").max(0) as usize, Vec::new());
        let mut at = 0usize;
        while at + 2 <= words.len() {
            let time = f32::from_bits(words[at]);
            let n = words[at + 1] as usize;
            at += 2;
            for _ in 0..n {
                if at + 5 > words.len() {
                    return curves;
                }
                let index = words[at] as usize;
                let k = [
                    time,
                    f32::from_bits(words[at + 1]),
                    f32::from_bits(words[at + 2]),
                    f32::from_bits(words[at + 3]),
                    f32::from_bits(words[at + 4]),
                ];
                at += 5;
                if let Some(list) = curves.get_mut(index) {
                    list.extend_from_slice(&k);
                }
            }
        }
    }
    if let Some(d) = parts.get("m_DenseClip") {
        let n = d.int("m_CurveCount").max(0) as usize;
        let frames = d.int("m_FrameCount").max(0) as usize;
        let rate = d.float("m_SampleRate").max(1e-3);
        let begin = d.float("m_BeginTime");
        let samples: Vec<f32> = match d.get("m_SampleArray") {
            Some(Value::Floats(f)) => f.clone(),
            Some(Value::Array(a)) => a.iter().map(|x| x.as_f64() as f32).collect(),
            _ => Vec::new(),
        };
        for j in 0..n {
            let mut keys = Vec::new();
            for i in 0..frames {
                let v = samples.get(i * n + j).copied().unwrap_or(0.0);
                keys.extend_from_slice(&[begin + i as f32 / rate, 0.0, 0.0, 0.0, v]);
            }
            curves.push(keys);
        }
    }
    if let Some(k) = parts.get("m_ConstantClip") {
        let vals: Vec<f32> = match k.get("data") {
            Some(Value::Floats(f)) => f.clone(),
            Some(Value::Array(a)) => a.iter().map(|x| x.as_f64() as f32).collect(),
            _ => Vec::new(),
        };
        for v in vals {
            curves.push(vec![f32::NEG_INFINITY, 0.0, 0.0, 0.0, v]);
        }
    }
    curves
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    // GameObject paths through the transforms
    let mut parent: HashMap<ObjRef, ObjRef> = HashMap::new();
    let mut go_of_transform: HashMap<ObjRef, ObjRef> = HashMap::new();
    let mut transform_of_go: HashMap<ObjRef, ObjRef> = HashMap::new();
    for (fi, o) in ab.objects() {
        if o.class_id != 4 {
            continue;
        }
        let r = (fi, o.path_id);
        let t = ab.read(r).unwrap();
        if let Some(go) = t.get("m_GameObject").and_then(|g| ab.resolve(fi, g)) {
            go_of_transform.insert(r, go);
            transform_of_go.insert(go, r);
        }
        if let Some(p) = t.get("m_Father").and_then(|p| ab.resolve(fi, p)) {
            parent.insert(r, p);
        }
    }
    let name_of = |r: ObjRef| {
        ab.read(r)
            .map(|v| v.string("m_Name").to_string())
            .unwrap_or_default()
    };
    let path_of_go = |go: ObjRef| -> String {
        let mut parts = vec![name_of(go)];
        let mut t = transform_of_go.get(&go).copied();
        while let Some(p) = t.and_then(|t| parent.get(&t).copied()) {
            if let Some(g) = go_of_transform.get(&p) {
                parts.push(name_of(*g));
            }
            t = Some(p);
        }
        parts.reverse();
        parts.join("/")
    };
    // path hashes: every relative path below every GameObject
    let mut paths: HashMap<u32, String> = HashMap::new();
    for (&go, _) in &transform_of_go {
        let full = path_of_go(go);
        let parts: Vec<&str> = full.split('/').collect();
        for start in 0..parts.len() {
            let rel = parts[start..].join("/");
            paths.insert(bsr_vivify::crc32(rel.as_bytes()), rel);
        }
    }
    paths.insert(0, String::new());
    let attrs: HashMap<u32, &str> = ATTRIBUTES
        .iter()
        .map(|a| (bsr_vivify::crc32(a.as_bytes()), *a))
        .collect();
    for (fi, o) in ab.objects() {
        let r = (fi, o.path_id);
        let v = ab.read(r).unwrap();
        let owner = v
            .get("m_GameObject")
            .and_then(|g| ab.resolve(fi, g))
            .map(&path_of_go)
            .unwrap_or_default();
        match o.class_id {
            198 if std::env::var("OWNERS_PS").is_ok_and(|p| owner.contains(&p)) => {
                println!("ParticleSystem on {owner:?}");
                if let Value::Obj(f) = &v {
                    for (k, x) in f {
                        let depth = if k.ends_with("Module") { 3 } else { 2 };
                        let s = summary(&ab, fi, x, depth);
                        let s: String = s.chars().take(1500).collect();
                        println!("    {k}: {s}");
                    }
                }
            }
            95 | 320 | 108 | 114 if std::env::var("OWNERS_ALL").is_ok() => {
                println!("{} {} on {owner:?}", class::name(o.class_id), o.path_id);
                println!("    {}", summary(&ab, fi, &v, 5));
            }
            74 | 91 if std::env::var("OWNERS_PS").is_ok() => {}
            91 => {
                let clips: Vec<String> = v
                    .get("m_AnimationClips")
                    .map(|a| {
                        a.as_array()
                            .iter()
                            .map(|c| summary(&ab, fi, c, 1))
                            .collect()
                    })
                    .unwrap_or_default();
                println!(
                    "AnimatorController {:?}: {}",
                    v.string("m_Name"),
                    clips.join(", ")
                );
            }
            74 => {
                println!("AnimationClip {:?} {}", v.string("m_Name"), o.path_id);
                let muscle = v.get("m_MuscleClip").and_then(|m| m.get("m_StopTime"));
                println!(
                    "    stop {:?} sample rate {} wrap {} legacy {}",
                    muscle.map(|m| m.as_f64()),
                    v.float("m_SampleRate"),
                    v.int("m_WrapMode"),
                    v.int("m_Legacy")
                );
                let curves = curves_of(&v);
                let mut ci = 0usize;
                if let Some(b) = v.path("m_ClipBindingConstant.genericBindings") {
                    for g in b.as_array() {
                        let path = g.int("path") as u32;
                        let attr = g.int("attribute") as u32;
                        let dim = match (g.int("typeID"), g.int("attribute")) {
                            (4, 1 | 3 | 4) => 3,
                            (4, 2) => 4,
                            _ => 1,
                        };
                        println!(
                            "    binding class {} path {:?} attribute {} custom {}",
                            g.int("typeID"),
                            paths.get(&path).cloned().unwrap_or(format!("#{path:08x}")),
                            attrs
                                .get(&attr)
                                .map(|a| a.to_string())
                                .unwrap_or(format!("{attr}")),
                            g.int("customType")
                        );
                        for _ in 0..dim {
                            if let Some(k) = curves.get(ci) {
                                let precise = std::env::var("OWNERS_KEYS").is_ok();
                                let keys: Vec<String> = k
                                    .chunks(5)
                                    .take(if precise { usize::MAX } else { 40 })
                                    .map(|k| match precise {
                                        true => format!(
                                            "\n          {:.6} a {:e} b {:e} c {:e} v {}",
                                            k[0], k[1], k[2], k[3], k[4]
                                        ),
                                        false => format!("{:.2}:{:.3}", k[0], k[4]),
                                    })
                                    .collect();
                                println!("        [{}] {}", k.len() / 5, keys.join(" "));
                            }
                            ci += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

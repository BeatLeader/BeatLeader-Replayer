use serde_json::{json, Map, Value as J};

use crate::unity::value::Value;

const MAIN_FIELDS: &[&str] = &[
    "lengthInSec",
    "simulationSpeed",
    "stopAction",
    "cullingMode",
    "ringBufferMode",
    "ringBufferLoopRange",
    "emitterVelocityMode",
    "looping",
    "prewarm",
    "playOnAwake",
    "useUnscaledTime",
    "autoRandomSeed",
    "startDelay",
    "moveWithTransform",
    "scalingMode",
    "randomSeed",
];

const RENDERER_FIELDS: &[&str] = &[
    "m_Enabled",
    "m_RenderMode",
    "m_MeshDistribution",
    "m_SortMode",
    "m_MinParticleSize",
    "m_MaxParticleSize",
    "m_CameraVelocityScale",
    "m_VelocityScale",
    "m_LengthScale",
    "m_SortingFudge",
    "m_NormalDirection",
    "m_ShadowBias",
    "m_RenderAlignment",
    "m_Pivot",
    "m_Flip",
    "m_AllowRoll",
    "m_FreeformStretching",
    "m_RotateWithStretchDirection",
    "m_ApplyActiveColorSpace",
    "m_UseCustomVertexStreams",
    "m_VertexStreams",
    "m_MaskInteraction",
    "m_SortingLayerID",
    "m_SortingOrder",
];

fn num(d: f64) -> J {
    if d.is_finite() {
        json!((d * 1e6).round() / 1e6)
    } else {
        J::Null
    }
}

fn number(v: Option<&Value>) -> J {
    match v {
        Some(Value::Float(f)) => num(*f),
        Some(Value::Int(i)) => json!(*i),
        Some(Value::UInt(u)) => json!(*u),
        Some(Value::Bool(b)) => json!(*b as i32),
        _ => J::Null,
    }
}

fn int(v: Option<&Value>, d: i64) -> i64 {
    v.map_or(d, |x| x.as_i64())
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(x) => x.as_i64() != 0,
        None => false,
    }
}

pub fn psys_value(v: &Value) -> J {
    match v {
        Value::Obj(fields) => {
            let has = |k: &str| v.get(k).is_some();
            if has("minMaxState") && has("scalar") {
                let m = int(v.get("minMaxState"), 0);
                let mut d = Map::new();
                d.insert("m".into(), json!(m));
                d.insert("s".into(), number(v.get("scalar")));
                if m == 2 || m == 3 {
                    d.insert("n".into(), number(v.get("minScalar")));
                }
                if m == 1 || m == 2 {
                    d.insert("c".into(), v.get("maxCurve").map_or(J::Null, psys_value));
                }
                if m == 2 {
                    d.insert("d".into(), v.get("minCurve").map_or(J::Null, psys_value));
                }
                return J::Object(d);
            }
            if has("minMaxState") && has("maxGradient") {
                let m = int(v.get("minMaxState"), 0);
                let mut d = Map::new();
                d.insert("m".into(), json!(m));
                if m == 0 || m == 2 {
                    d.insert("a".into(), v.get("maxColor").map_or(J::Null, psys_value));
                }
                if m == 2 {
                    d.insert("b".into(), v.get("minColor").map_or(J::Null, psys_value));
                }
                if m == 1 || m == 3 || m == 4 {
                    d.insert("g".into(), v.get("maxGradient").map_or(J::Null, psys_value));
                }
                if m == 3 {
                    d.insert("h".into(), v.get("minGradient").map_or(J::Null, psys_value));
                }
                return J::Object(d);
            }
            if has("key0") && has("ctime0") {
                let nc = int(v.get("m_NumColorKeys"), 2).clamp(0, 8);
                let na = int(v.get("m_NumAlphaKeys"), 2).clamp(0, 8);
                let t = |k: String| num((int(v.get(&k), 0) as f64 / 65535.0 * 1e6).round() / 1e6);
                let key =
                    |i: i64, c: &str| number(v.get(&format!("key{i}")).and_then(|k| k.get(c)));
                let ck: Vec<J> = (0..nc)
                    .map(|i| {
                        json!([
                            t(format!("ctime{i}")),
                            key(i, "r"),
                            key(i, "g"),
                            key(i, "b")
                        ])
                    })
                    .collect();
                let ak: Vec<J> = (0..na)
                    .map(|i| json!([t(format!("atime{i}")), key(i, "a")]))
                    .collect();
                return json!({"c": ck, "a": ak, "mode": int(v.get("m_Mode"), 0)});
            }
            if let Some(Value::Array(keys)) = v.get("m_Curve") {
                let kl: Vec<J> = keys
                    .iter()
                    .map(|k| {
                        json!([
                            number(k.get("time")),
                            number(k.get("value")),
                            number(k.get("inSlope")),
                            number(k.get("outSlope")),
                            int(k.get("weightedMode"), 0),
                            number(k.get("inWeight")),
                            number(k.get("outWeight"))
                        ])
                    })
                    .collect();
                return json!({"k": kl, "pre": int(v.get("m_PreInfinity"), 0), "post": int(v.get("m_PostInfinity"), 0)});
            }
            if has("m_PathID") {
                return J::Null;
            }
            let names: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
            if (2..=4).contains(&names.len())
                && names.iter().zip(["x", "y", "z", "w"]).all(|(a, b)| *a == b)
            {
                return J::Array(fields.iter().map(|(_, x)| number(Some(x))).collect());
            }
            if names == ["r", "g", "b", "a"] {
                return J::Array(fields.iter().map(|(_, x)| number(Some(x))).collect());
            }
            let mut d = Map::new();
            for (n, x) in fields {
                let pv = psys_value(x);
                if !pv.is_null() {
                    d.insert(n.clone(), pv);
                }
            }
            J::Object(d)
        }
        Value::Array(a) => J::Array(a.iter().map(psys_value).collect()),
        Value::Floats(f) => J::Array(f.iter().map(|x| num(*x as f64)).collect()),
        Value::Words(w) => J::Array(w.iter().map(|x| json!(*x)).collect()),
        Value::Bytes(b) => J::Array(b.iter().map(|x| json!(*x)).collect()),
        Value::Float(f) => num(*f),
        Value::Int(i) => json!(*i),
        Value::UInt(u) => json!(*u),
        Value::Bool(b) => json!(*b),
        Value::Str(s) => json!(s),
        Value::Map(_) => J::Null,
    }
}

pub fn shape_mesh(m: &crate::assets::MeshData) -> J {
    let flat = |v: &[[f32; 3]]| {
        J::Array(
            v.iter()
                .flat_map(|p| p.iter().map(|&x| json!(((x as f64) * 1e5).round() / 1e5)))
                .collect(),
        )
    };
    let mut t: Vec<u32> = Vec::new();
    for s in m.submeshes.iter().filter(|s| s.topology == 0) {
        let (a, n) = (s.first_index as usize, s.index_count as usize);
        t.extend(
            m.indices
                .get(a..a + n)
                .unwrap_or(&[])
                .iter()
                .map(|&i| (i as i64 + s.base_vertex as i64).max(0) as u32),
        );
    }
    json!({"v": flat(&m.positions), "n": flat(&m.normals), "t": t})
}

pub fn particle_tag(
    ps: &Value,
    renderer: Option<&Value>,
    link: i64,
    emitter_link: &dyn Fn(&Value) -> i64,
) -> J {
    let mut tag = Map::new();
    for name in MAIN_FIELDS {
        if let Some(v) = ps.get(name) {
            tag.insert(name.to_string(), psys_value(v));
        }
    }
    let mut modules = Map::new();
    for (name, m) in ps.fields() {
        if !name.ends_with("Module") || !matches!(m, Value::Obj(_)) {
            continue;
        }
        if name != "InitialModule" && !truthy(m.get("enabled")) {
            continue;
        }
        let mut v = psys_value(m);
        if name == "SubModule" {
            let subs: Vec<J> = m
                .array("subEmitters")
                .iter()
                .map(|s| {
                    json!({
                        "link": s.get("emitter").map_or(-1, emitter_link),
                        "type": int(s.get("type"), 0),
                        "properties": int(s.get("properties"), 0),
                        "emitProbability": s.get("emitProbability").map_or(json!(1.0), |x| number(Some(x))),
                    })
                })
                .collect();
            v["subEmitters"] = J::Array(subs);
        }
        modules.insert(name.clone(), v);
    }
    tag.insert("modules".into(), J::Object(modules));
    if let Some(r) = renderer {
        let mut rd = Map::new();
        for name in RENDERER_FIELDS {
            if let Some(v) = r.get(name) {
                rd.insert(name.to_string(), psys_value(v));
            }
        }
        tag.insert(
            "applyActiveColorSpace".into(),
            json!(truthy(r.get("m_ApplyActiveColorSpace"))),
        );
        tag.insert("renderer".into(), J::Object(rd));
    }
    tag.insert("link".into(), json!(link));
    J::Object(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(f: &[(&str, Value)]) -> Value {
        Value::Obj(f.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
    }

    #[test]
    fn compact_forms() {
        let curve = obj(&[
            (
                "m_Curve",
                Value::Array(vec![obj(&[
                    ("time", Value::Float(0.0)),
                    ("value", Value::Float(1.0)),
                    ("inSlope", Value::Float(f64::INFINITY)),
                    ("outSlope", Value::Float(0.5)),
                    ("weightedMode", Value::Int(0)),
                    ("inWeight", Value::Float(0.333_333_33)),
                    ("outWeight", Value::Float(0.333_333_33)),
                ])]),
            ),
            ("m_PreInfinity", Value::Int(2)),
            ("m_PostInfinity", Value::Int(2)),
        ]);
        let mmc = obj(&[
            ("minMaxState", Value::Int(2)),
            ("scalar", Value::Float(3.0)),
            ("minScalar", Value::Float(1.0)),
            ("maxCurve", curve.clone()),
            ("minCurve", curve),
        ]);
        let j = psys_value(&mmc);
        assert_eq!(j["m"], json!(2));
        assert_eq!(j["n"], json!(1.0));
        assert_eq!(
            j["c"]["k"][0],
            json!([0.0, 1.0, null, 0.5, 0, 0.333333, 0.333333])
        );
        let v = obj(&[
            ("x", Value::Float(1.0)),
            ("y", Value::Float(2.0)),
            ("z", Value::Float(3.0)),
        ]);
        assert_eq!(psys_value(&v), json!([1.0, 2.0, 3.0]));
        let grad = obj(&[
            (
                "key0",
                obj(&[
                    ("r", Value::Float(1.0)),
                    ("g", Value::Float(0.0)),
                    ("b", Value::Float(0.0)),
                    ("a", Value::Float(1.0)),
                ]),
            ),
            (
                "key1",
                obj(&[
                    ("r", Value::Float(0.0)),
                    ("g", Value::Float(0.0)),
                    ("b", Value::Float(1.0)),
                    ("a", Value::Float(0.0)),
                ]),
            ),
            ("ctime0", Value::Int(0)),
            ("ctime1", Value::Int(65535)),
            ("atime0", Value::Int(0)),
            ("atime1", Value::Int(65535)),
            ("m_Mode", Value::Int(0)),
            ("m_NumColorKeys", Value::Int(2)),
            ("m_NumAlphaKeys", Value::Int(2)),
        ]);
        let g = psys_value(&grad);
        assert_eq!(g["c"][1], json!([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(g["a"][1], json!([1.0, 0.0]));
        let ps = obj(&[
            ("looping", Value::Bool(true)),
            ("InitialModule", obj(&[("enabled", Value::Bool(false))])),
            ("NoiseModule", obj(&[("enabled", Value::Bool(false))])),
            (
                "ShapeModule",
                obj(&[("enabled", Value::Bool(true)), ("type", Value::Int(4))]),
            ),
        ]);
        let t = particle_tag(&ps, None, 3, &|_| -1);
        assert_eq!(t["looping"], json!(true));
        assert!(t["modules"]["InitialModule"].is_object() && t["modules"]["NoiseModule"].is_null());
        assert_eq!(t["modules"]["ShapeModule"]["type"], json!(4));
        assert_eq!(t["link"], json!(3));
    }
}

//! `--example survey -- <job.json> <out.json>`; job: `{"zip": <map zip>, "bundles": {<name>:
//! <file>}, "characteristic": "Standard", "difficulty": "ExpertPlus", "duration": <song seconds>}`.

use std::collections::{BTreeMap, HashMap, HashSet};

use bsr_format::package::MapFiles;
use bsr_format::zip::{read_zip, ZipEntry};
use bsr_game::vivify::{requires_vivify, PrefabSlot, Target, VivifyShow};
use bsr_vivify::assets::{texture_format_name, MaterialData, Prefab};
use bsr_vivify::pack::{Pack, Request};
use bsr_vivify::shader::ShaderDesc;
use bsr_vivify::{class, AssetBundle, ObjRef, Value};
use serde_json::{json, Map, Value as J};

fn inc(m: &mut BTreeMap<String, usize>, k: impl Into<String>) {
    *m.entry(k.into()).or_default() += 1;
}

fn jv(ab: &AssetBundle, file: usize, v: &Value, depth: usize) -> J {
    match v {
        Value::Obj(f) => {
            if f.len() == 2 && f[0].0 == "m_FileID" && f[1].0 == "m_PathID" {
                let Some(r) = ab.resolve(file, v) else {
                    return J::Null;
                };
                let name = ab
                    .read(r)
                    .ok()
                    .map(|x| x.string("m_Name").to_string())
                    .unwrap_or_default();
                return json!(format!("{} {name}", class::name(ab.class_of(r))));
            }
            if depth == 0 {
                return json!("{..}");
            }
            let mut m = Map::new();
            for (k, x) in f {
                m.insert(k.clone(), jv(ab, file, x, depth - 1));
            }
            J::Object(m)
        }
        Value::Array(a) => {
            if depth == 0 {
                return json!(format!("[{}]", a.len()));
            }
            let mut out: Vec<J> = a
                .iter()
                .take(8)
                .map(|x| jv(ab, file, x, depth - 1))
                .collect();
            if a.len() > 8 {
                out.push(json!(format!("... {} items", a.len())));
            }
            J::Array(out)
        }
        Value::Bytes(b) if b.len() <= 16 => json!(b),
        Value::Bytes(b) => json!(format!("<{} bytes>", b.len())),
        Value::Floats(f) => json!(format!("<{} floats>", f.len())),
        Value::Words(w) => json!(format!("<{} words>", w.len())),
        Value::Map(m) => json!(format!("<map {}>", m.len())),
        Value::Str(s) => json!(s.chars().take(200).collect::<String>()),
        Value::Float(x) => json!(x),
        Value::Int(x) => json!(x),
        Value::UInt(x) => json!(x),
        Value::Bool(x) => json!(x),
    }
}

fn pick(ab: &AssetBundle, file: usize, v: &Value, fields: &[&str]) -> J {
    let mut m = Map::new();
    for f in fields {
        if let Some(x) = v.get(f) {
            m.insert(f.to_string(), jv(ab, file, x, 3));
        }
    }
    J::Object(m)
}

fn data(v: &Value) -> &Value {
    v.get("data").unwrap_or(v)
}

fn event_census(
    map: &bsr_format::package::LoadedMap,
) -> (BTreeMap<String, usize>, BTreeMap<String, usize>) {
    let mut types = BTreeMap::new();
    let mut props = BTreeMap::new();
    let prop_list = |t: &str, list: Option<&J>, props: &mut BTreeMap<String, usize>| {
        for p in list.and_then(|l| l.as_array()).into_iter().flatten() {
            let kind = p.get("type").and_then(|x| x.as_str()).unwrap_or("?");
            let animated = p.get("value").is_some_and(|v| {
                v.is_string()
                    || v.as_array()
                        .is_some_and(|a| a.first().is_some_and(|x| x.is_array()))
            });
            inc(
                props,
                format!(
                    "{t}.properties.{kind}{}",
                    if animated { " (animated)" } else { "" }
                ),
            );
        }
    };
    for ev in &map.beatmap.custom_events {
        inc(&mut types, ev.kind.clone());
        let Some(raw) = ev.data.as_deref() else {
            continue;
        };
        let Ok(d) = serde_json::from_str::<J>(raw.get()) else {
            continue;
        };
        let t = ev.kind.as_str();
        match t {
            "InstantiatePrefab" => {
                if d.get("track").is_some() {
                    inc(&mut props, "InstantiatePrefab.track");
                }
                for k in [
                    "position",
                    "localPosition",
                    "rotation",
                    "localRotation",
                    "scale",
                    "id",
                ] {
                    if d.get(k).is_some() {
                        inc(&mut props, format!("InstantiatePrefab.{k}"));
                    }
                }
            }
            "SetMaterialProperty" | "SetGlobalProperty" => {
                prop_list(t, d.get("properties"), &mut props);
                if d.get("duration")
                    .and_then(|x| x.as_f64())
                    .is_some_and(|x| x > 0.0)
                {
                    inc(&mut props, format!("{t}.duration>0"));
                }
            }
            "Blit" => {
                inc(
                    &mut props,
                    format!(
                        "Blit.order {}",
                        d.get("order")
                            .and_then(|x| x.as_str())
                            .unwrap_or("AfterMainEffect")
                    ),
                );
                inc(
                    &mut props,
                    format!(
                        "Blit.source {}",
                        d.get("source").and_then(|x| x.as_str()).unwrap_or("_Main")
                    ),
                );
                let dest = match d.get("destination") {
                    None => "_Main".to_string(),
                    Some(J::String(s)) => s.clone(),
                    Some(x) => x.to_string(),
                };
                inc(&mut props, format!("Blit.destination {dest}"));
                if d.get("pass").is_some() {
                    inc(&mut props, "Blit.pass");
                }
                if d.get("asset").is_none() {
                    inc(&mut props, "Blit.no asset (copy)");
                }
                prop_list(t, d.get("properties"), &mut props);
            }
            "SetAnimatorProperty" => prop_list(t, d.get("properties"), &mut props),
            "SetCameraProperty" | "CreateCamera" => {
                for k in d.as_object().into_iter().flat_map(|o| o.keys()) {
                    if k != "properties" {
                        inc(&mut props, format!("{t}.{k}"));
                    }
                }
                for (k, v) in d
                    .get("properties")
                    .and_then(|p| p.as_object())
                    .into_iter()
                    .flatten()
                {
                    inc(&mut props, format!("{t}.properties.{k}"));
                    if k == "culling" {
                        inc(
                            &mut props,
                            format!(
                                "{t}.properties.culling.whitelist={}",
                                v.get("whitelist")
                                    .map(|x| x.to_string())
                                    .unwrap_or_default()
                            ),
                        );
                    }
                    if k == "depthTextureMode" || k == "clearFlags" {
                        inc(&mut props, format!("{t}.properties.{k}={v}"));
                    }
                }
            }
            "CreateScreenTexture" => {
                for k in d.as_object().into_iter().flat_map(|o| o.keys()) {
                    inc(&mut props, format!("CreateScreenTexture.{k}"));
                }
            }
            "DestroyObject" => {}
            "AssignObjectPrefab" => {
                for (k, v) in d.as_object().into_iter().flatten() {
                    if k == "loadMode" {
                        inc(
                            &mut props,
                            format!("AssignObjectPrefab.loadMode {}", v.as_str().unwrap_or("?")),
                        );
                        continue;
                    }
                    for f in v.as_object().into_iter().flat_map(|o| o.keys()) {
                        inc(&mut props, format!("AssignObjectPrefab.{k}.{f}"));
                    }
                }
            }
            "SetRenderingSettings" => {
                for (cat, v) in d.as_object().into_iter().flatten() {
                    for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
                        inc(&mut props, format!("SetRenderingSettings.{cat}.{k}"));
                    }
                }
            }
            _ => {}
        }
    }
    (types, props)
}

struct Census<'a> {
    ab: &'a AssetBundle,
    scripts: HashMap<ObjRef, String>,
    features: BTreeMap<String, (usize, HashSet<String>, f64, bool)>,
    details: BTreeMap<String, Vec<J>>,
    materials: HashSet<ObjRef>,
    controllers: HashSet<ObjRef>,
}

impl Census<'_> {
    fn script(&mut self, mb: &Value, file: usize) -> String {
        let Some(r) = mb.get("m_Script").and_then(|p| self.ab.resolve(file, p)) else {
            return "?".into();
        };
        if let Some(s) = self.scripts.get(&r) {
            return s.clone();
        }
        let s = self
            .ab
            .read(r)
            .map(|v| v.string("m_ClassName").to_string())
            .unwrap_or_else(|_| "?".into());
        self.scripts.insert(r, s.clone());
        s
    }

    fn feature(&mut self, name: String, prefab: &str, seconds: f64, assigned: bool) {
        let e = self
            .features
            .entry(name)
            .or_insert((0, HashSet::new(), 0.0, false));
        e.0 += 1;
        if e.1.insert(prefab.to_string()) {
            e.2 += seconds;
        }
        e.3 |= assigned;
    }

    fn detail(&mut self, kind: &str, v: J) {
        let list = self.details.entry(kind.to_string()).or_default();
        if list.len() < 40 {
            list.push(v);
        }
    }

    fn prefab(&mut self, name: &str, root: ObjRef, seconds: f64, assigned: bool) {
        let ab = self.ab;
        let Ok(pf) = Prefab::load(ab, root) else {
            self.feature("prefab load failed".into(), name, seconds, assigned);
            return;
        };
        let mut shown = vec![true; pf.nodes.len()];
        for (i, n) in pf.nodes.iter().enumerate() {
            shown[i] = n.active && n.parent.is_none_or(|p| shown[p]);
        }
        for (ni, n) in pf.nodes.iter().enumerate() {
            for r in &n.renderers {
                for m in r.materials.iter().flatten() {
                    self.materials.insert(*m);
                }
            }
            for &(cid, cref) in &n.components {
                let Ok(v) = ab.read(cref) else { continue };
                let f = cref.0;
                let mut fname = class::name(cid).to_string();
                if fname == "?" {
                    fname = format!("class {cid}");
                }
                match cid {
                    class::MONO_BEHAVIOUR => {
                        let s = self.script(&v, f);
                        fname = format!("MonoBehaviour {s}");
                        if s.starts_with("TextMeshPro") || s == "TMP_Text" {
                            let font = v.get("m_fontAsset").and_then(|p| ab.resolve(f, p));
                            let mut fd = json!(null);
                            if let Some(fr) = font {
                                if let Ok(fv) = ab.read(fr) {
                                    let atlas = fv
                                        .array("m_AtlasTextures")
                                        .first()
                                        .or(fv.get("atlas"))
                                        .and_then(|p| ab.resolve(fr.0, p))
                                        .and_then(|t| ab.read(t).ok());
                                    let mat = fv
                                        .get("material")
                                        .and_then(|p| ab.resolve(fr.0, p))
                                        .and_then(|m| MaterialData::load(ab, m).ok());
                                    let shader = mat
                                        .as_ref()
                                        .and_then(|m| m.shader)
                                        .and_then(|s| ab.read(s).ok())
                                        .map(|s| ShaderDesc::from_value(&s).name);
                                    fd = json!({
                                        "name": fv.string("m_Name"),
                                        "version": fv.string("m_Version"),
                                        "glyphs": fv.array("m_GlyphTable").len(),
                                        "characters": fv.array("m_CharacterTable").len(),
                                        "legacy_glyphs": fv.array("m_glyphInfoList").len(),
                                        "atlas": atlas.map(|t| json!([t.int("m_Width"), t.int("m_Height"), texture_format_name(t.int("m_TextureFormat"))])),
                                        "shader": shader,
                                        "fallbacks": fv.array("m_FallbackFontAssetTable").len() + fv.array("fallbackFontAssets").len(),
                                    });
                                }
                            }
                            let text = v.string("m_text").to_string();
                            if text.contains('<') {
                                self.feature("TMP rich-text tags".into(), name, seconds, assigned);
                            }
                            self.detail(
                                "text",
                                json!({"prefab": name, "node": n.name, "shown": shown[ni], "script": s, "text": text.chars().take(120).collect::<String>(), "font": fd,
                                    "fields": pick(ab, f, &v, &["m_fontSize", "m_enableAutoSizing", "m_fontColor", "m_fontStyle", "m_textAlignment", "m_HorizontalAlignment", "m_VerticalAlignment", "m_enableWordWrapping", "m_wordWrappingRatios", "m_overflowMode", "m_characterSpacing", "m_lineSpacing", "m_wordSpacing", "m_margin", "m_isRichText", "m_isOrthographic", "m_sharedMaterial", "m_enableVertexGradient", "m_fontColorGradient", "m_outlineWidth"])}),
                            );
                        }
                    }
                    class::TEXT_MESH => {
                        self.detail("text", json!({"prefab": name, "node": n.name, "shown": shown[ni], "script": "TextMesh", "text": v.string("m_Text").chars().take(120).collect::<String>(),
                            "fields": pick(ab, f, &v, &["m_Font", "m_FontSize", "m_CharacterSize", "m_Anchor", "m_Alignment", "m_LineSpacing", "m_OffsetZ", "m_TabSize", "m_FontStyle", "m_RichText", "m_Color"])}));
                    }
                    class::VIDEO_PLAYER => {
                        let clip = v
                            .get("m_VideoClip")
                            .and_then(|p| ab.resolve(f, p))
                            .and_then(|c| ab.read(c).ok().map(|x| (c, x)));
                        self.detail(
                            "video",
                            json!({"prefab": name, "node": n.name, "shown": shown[ni],
                                "fields": pick(ab, f, &v, &["m_Enabled", "m_DataSource", "m_Url", "m_VideoClip", "m_RenderMode", "m_TargetTexture", "m_TargetMaterialRenderer", "m_TargetMaterialProperty", "m_TargetCamera", "m_TargetCameraAlpha", "m_AspectRatio", "m_PlaybackSpeed", "m_Looping", "m_PlayOnAwake", "m_SkipOnDrop", "m_WaitForFirstFrame", "m_AudioOutputMode", "m_TimeReference"]),
                                "clip": clip.map(|(c, x)| pick(ab, c.0, &x, &["m_Name", "m_OriginalPath", "m_ProxyWidth", "m_ProxyHeight", "Width", "Height", "m_FrameRate", "m_FrameCount", "m_Format", "m_HasSplitAlpha", "m_sRGB", "m_ExternalResources"]))}),
                        );
                    }
                    class::SKINNED_MESH_RENDERER => {
                        let mesh = v
                            .get("m_Mesh")
                            .and_then(|p| ab.resolve(f, p))
                            .and_then(|m| ab.read(m).ok());
                        let shapes = mesh
                            .as_ref()
                            .and_then(|m| m.get("m_Shapes"))
                            .map_or(0, |s| s.array("channels").len());
                        if shapes > 0 {
                            self.feature(
                                "SkinnedMeshRenderer blend shapes".into(),
                                name,
                                seconds,
                                assigned,
                            );
                        }
                        self.detail("skinned", json!({"prefab": name, "node": n.name, "bones": v.array("m_Bones").len(), "blend_shapes": shapes, "mesh": mesh.map(|m| m.string("m_Name").to_string()), "root_bone": v.get("m_RootBone").map(|p| jv(ab, f, p, 1))}));
                    }
                    class::ANIMATOR => {
                        if let Some(c) = v.get("m_Controller").and_then(|p| ab.resolve(f, p)) {
                            if self.controllers.insert(c) {
                                self.controller(c, name, seconds, assigned);
                            }
                        }
                    }
                    class::LIGHT => {
                        let kind = ["Spot", "Directional", "Point", "Area"]
                            .get(v.int("m_Type") as usize)
                            .copied()
                            .unwrap_or("?");
                        let shadows = v.get("m_Shadows").map_or(0, |s| s.int("m_Type"));
                        fname = format!(
                            "Light {kind}{}",
                            if shadows > 0 { " + shadows" } else { "" }
                        );
                        self.detail("lights", json!({"prefab": name, "node": n.name, "shown": shown[ni], "fields": pick(ab, f, &v, &["m_Enabled", "m_Type", "m_Color", "m_Intensity", "m_Range", "m_SpotAngle", "m_RenderMode", "m_Lightmapping", "m_Cookie", "m_CullingMask"]), "shadows": shadows}));
                    }
                    class::CAMERA => {
                        self.detail("cameras", json!({"prefab": name, "node": n.name, "shown": shown[ni], "fields": pick(ab, f, &v, &["m_Enabled", "m_ClearFlags", "m_BackGroundColor", "m_TargetTexture", "m_Depth", "m_CullingMask", "field of view", "orthographic", "near clip plane", "far clip plane", "m_RenderingPath", "m_TargetDisplay"])}));
                    }
                    class::REFLECTION_PROBE => {
                        let mode = ["Baked", "Realtime", "Custom"]
                            .get(v.int("m_Mode") as usize)
                            .copied()
                            .unwrap_or("?");
                        fname = format!("ReflectionProbe {mode}");
                        self.detail("probes", json!({"prefab": name, "node": n.name, "fields": pick(ab, f, &v, &["m_Enabled", "m_Type", "m_Mode", "m_RefreshMode", "m_TimeSlicingMode", "m_Resolution", "m_BoxProjection", "m_BoxSize", "m_Importance", "m_CustomBakedTexture", "m_BakedTexture", "m_IntensityMultiplier"])}));
                    }
                    class::TRAIL_RENDERER | class::LINE_RENDERER => {
                        self.detail("trails_lines", json!({"prefab": name, "node": n.name, "class": class::name(cid), "fields": pick(ab, f, &v, &["m_Enabled", "m_Time", "m_MinVertexDistance", "m_Autodestruct", "m_Emitting", "m_UseWorldSpace", "m_Loop", "m_Materials"]), "points": v.get("m_Positions").map_or(0, |p| p.as_array().len())}));
                    }
                    223 => {
                        let mode = ["ScreenSpaceOverlay", "ScreenSpaceCamera", "WorldSpace"]
                            .get(v.int("m_RenderMode") as usize)
                            .copied()
                            .unwrap_or("?");
                        fname = format!("Canvas {mode}");
                    }
                    class::PARTICLE_SYSTEM => self.particles(&v, f, n, name, seconds, assigned),
                    _ => {}
                }
                self.feature(fname, name, seconds, assigned);
            }
        }
    }

    fn controller(&mut self, c: ObjRef, prefab: &str, seconds: f64, assigned: bool) {
        let ab = self.ab;
        let Ok(v) = ab.read(c) else { return };
        if ab.class_of(c) != class::ANIMATOR_CONTROLLER {
            self.feature(
                format!("Animator controller {}", class::name(ab.class_of(c))),
                prefab,
                seconds,
                assigned,
            );
            return;
        }
        let k = v.get("m_Controller").cloned().unwrap_or(Value::Obj(vec![]));
        let params = k
            .get("m_Values")
            .map(data)
            .map_or(0, |x| x.array("m_ValueArray").len());
        let (mut states, mut transitions, mut any, mut trees, mut exit_time_only) =
            (0, 0, 0, 0, true);
        for sm in k.array("m_StateMachineArray") {
            let sm = data(sm);
            any += sm.array("m_AnyStateTransitionConstantArray").len();
            for st in sm.array("m_StateConstantArray") {
                let st = data(st);
                states += 1;
                for bt in st.array("m_BlendTreeConstantArray") {
                    if data(bt).array("m_NodeArray").len() > 1 {
                        trees += 1;
                    }
                }
                for tr in st.array("m_TransitionConstantArray") {
                    transitions += 1;
                    if !data(tr).array("m_ConditionConstantArray").is_empty() {
                        exit_time_only = false;
                    }
                }
            }
        }
        let layers = k.array("m_LayerArray").len();
        if params > 0 {
            self.feature("Animator parameters".into(), prefab, seconds, assigned);
        }
        if transitions + any > 0 {
            self.feature(
                if exit_time_only && any == 0 {
                    "Animator transitions (exit time only)".into()
                } else {
                    "Animator transitions (conditions)".into()
                },
                prefab,
                seconds,
                assigned,
            );
        }
        if trees > 0 {
            self.feature("Animator blend trees".into(), prefab, seconds, assigned);
        }
        if layers > 1 {
            self.feature("Animator layers > 1".into(), prefab, seconds, assigned);
        }
        self.detail("animators", json!({"prefab": prefab, "controller": v.string("m_Name"), "layers": layers, "states": states, "transitions": transitions, "any_state": any, "params": params, "blend_trees": trees, "clips": v.array("m_AnimationClips").len()}));
    }

    fn particles(
        &mut self,
        ps: &Value,
        f: usize,
        n: &bsr_vivify::assets::PrefabNode,
        prefab: &str,
        seconds: f64,
        assigned: bool,
    ) {
        let ab = self.ab;
        let mut modules = Vec::new();
        for (name, m) in ps.fields() {
            if name.ends_with("Module")
                && name != "InitialModule"
                && m.get("enabled").is_some_and(|e| e.as_i64() != 0)
            {
                modules.push(name.clone());
                self.feature(format!("ParticleSystem {name}"), prefab, seconds, assigned);
            }
        }
        let shape = ps.get("ShapeModule");
        let shape_type = shape
            .filter(|s| s.int("enabled") != 0)
            .map(|s| s.int("type"));
        if let Some(t) = shape_type {
            if [6, 13, 14].contains(&t) {
                self.feature(
                    format!("ParticleSystem shape mesh ({t})"),
                    prefab,
                    seconds,
                    assigned,
                );
            }
        }
        let space = ps.int("moveWithTransform");
        if space == 1 {
            self.feature(
                "ParticleSystem world simulation space".into(),
                prefab,
                seconds,
                assigned,
            );
        }
        let rend = n
            .components
            .iter()
            .find(|(c, _)| *c == class::PARTICLE_SYSTEM_RENDERER)
            .and_then(|(_, r)| ab.read(*r).ok());
        let mut rmode = -1;
        if let Some(r) = &rend {
            rmode = r.int("m_RenderMode");
            let names = [
                "Billboard",
                "Stretch",
                "HorizontalBillboard",
                "VerticalBillboard",
                "Mesh",
                "None",
            ];
            self.feature(
                format!(
                    "ParticleSystemRenderer {}",
                    names.get(rmode as usize).copied().unwrap_or("?")
                ),
                prefab,
                seconds,
                assigned,
            );
            if r.int("m_UseCustomVertexStreams") != 0 {
                self.feature(
                    "ParticleSystemRenderer custom vertex streams".into(),
                    prefab,
                    seconds,
                    assigned,
                );
            }
            if rmode == 4
                && ["m_Mesh1", "m_Mesh2", "m_Mesh3"]
                    .iter()
                    .any(|k| r.get(k).is_some_and(|p| ab.resolve(f, p).is_some()))
            {
                self.feature(
                    "ParticleSystemRenderer several meshes".into(),
                    prefab,
                    seconds,
                    assigned,
                );
            }
            if r.array("m_Materials").len() > 1
                && r.array("m_Materials")
                    .get(1)
                    .is_some_and(|p| ab.resolve(f, p).is_some())
            {
                self.feature(
                    "ParticleSystemRenderer trail material".into(),
                    prefab,
                    seconds,
                    assigned,
                );
            }
            for m in r
                .array("m_Materials")
                .iter()
                .filter_map(|p| ab.resolve(f, p))
            {
                self.materials.insert(m);
            }
        }
        let init = ps.get("InitialModule");
        let emission = ps.get("EmissionModule");
        self.detail(
            "particles",
            json!({"prefab": prefab, "node": n.name, "modules": modules, "max": init.map(|i| i.int("maxNumParticles")), "duration": ps.float("lengthInSec"), "looping": ps.int("looping"),
                "prewarm": ps.int("prewarm"), "playOnAwake": ps.int("playOnAwake"), "space": space, "shape": shape_type, "render_mode": rmode,
                "rate": emission.and_then(|e| e.get("rateOverTime")).map(|r| r.float("scalar")), "bursts": emission.map_or(0, |e| e.array("m_Bursts").len()),
                "lifetime": init.and_then(|i| i.get("startLifetime")).map(|r| r.float("scalar")),
                "streams": rend.as_ref().filter(|r| r.int("m_UseCustomVertexStreams") != 0).map(|r| jv(ab, f, r.get("m_VertexStreams").unwrap_or(&Value::Int(0)), 1)),
                "trail_mode": ps.get("TrailModule").filter(|t| t.int("enabled") != 0).map(|t| t.int("mode")),
                "sub_emitters": ps.get("SubModule").filter(|t| t.int("enabled") != 0).map_or(0, |s| s.array("subEmitters").len())}),
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let job: J = serde_json::from_slice(&std::fs::read(&args[1]).expect("job")).expect("job json");
    let mut files = MapFiles::from_entries(
        read_zip(&std::fs::read(job["zip"].as_str().unwrap()).expect("zip")).expect("zip read"),
    );
    let mut bundle_bytes: HashMap<String, Vec<u8>> = HashMap::new();
    for (name, path) in job["bundles"].as_object().into_iter().flatten() {
        let data = std::fs::read(path.as_str().unwrap()).expect("bundle");
        bundle_bytes.insert(name.clone(), data.clone());
        if files.resolve(name).is_none() {
            files.insert(ZipEntry {
                name: name.clone(),
                data,
                crc_ok: true,
            });
        }
    }
    let ch = job["characteristic"].as_str().unwrap_or("Standard");
    let df = job["difficulty"].as_str().unwrap_or("ExpertPlus");
    let duration = job["duration"].as_f64().unwrap_or(0.0);
    let mut out = Map::new();
    let map = match files.load(ch, df) {
        Ok(Some(m)) => m,
        Ok(None) => {
            std::fs::write(
                &args[2],
                serde_json::to_vec_pretty(&json!({"error": "map not ready"})).unwrap(),
            )
            .unwrap();
            return;
        }
        Err(e) => {
            std::fs::write(
                &args[2],
                serde_json::to_vec_pretty(&json!({"error": e.to_string()})).unwrap(),
            )
            .unwrap();
            return;
        }
    };
    let req_vivify = requires_vivify(map.difficulty.custom_data.as_deref().map(|r| r.get()));
    out.insert("requires_vivify".into(), json!(req_vivify));
    out.insert(
        "map_version".into(),
        json!(format!("{:?}", map.beatmap.version)),
    );
    let (types, props) = event_census(&map);
    out.insert("events".into(), json!(types));
    out.insert("event_props".into(), json!(props));
    let timeline = bsr_format::timing::BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let show = VivifyShow::new(&map.beatmap, &timeline);
    out.insert("unsupported".into(), json!(show.unsupported));
    out.insert("dropped".into(), json!(show.dropped));
    let mut seconds: BTreeMap<String, f64> = BTreeMap::new();
    let mut instances: BTreeMap<String, usize> = BTreeMap::new();
    for p in &show.prefabs {
        let end = p
            .destroyed
            .map_or(duration.max(p.time as f64), |d| d as f64);
        *seconds.entry(p.asset.clone()).or_default() += (end - p.time as f64).max(0.0);
        *instances.entry(p.asset.clone()).or_default() += 1;
    }
    out.insert("prefab_seconds".into(), json!(seconds));
    out.insert("prefab_instances".into(), json!(instances));
    let is_trail = |s: PrefabSlot| matches!(s, PrefabSlot::TrailA | PrefabSlot::TrailB);
    let mut assigned: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for a in &show.assigns {
        if let Some(asset) = &a.asset {
            let slots = assigned.entry(asset.clone()).or_default();
            let s = format!("{:?}", a.slot);
            if !slots.contains(&s) {
                slots.push(s);
            }
        }
    }
    out.insert("assigned".into(), json!(assigned));
    let mut prefabs: Vec<String> = show
        .prefabs
        .iter()
        .map(|p| p.asset.clone())
        .chain(
            show.assigns
                .iter()
                .filter(|a| !is_trail(a.slot))
                .filter_map(|a| a.asset.clone()),
        )
        .collect();
    prefabs.sort();
    prefabs.dedup();
    let mut materials: Vec<String> = show
        .blits
        .iter()
        .filter_map(|b| b.asset.clone())
        .chain(show.props.iter().filter_map(|e| match &e.target {
            Target::Material(m) => Some(m.clone()),
            _ => None,
        }))
        .chain(
            show.assigns
                .iter()
                .filter(|a| is_trail(a.slot))
                .filter_map(|a| a.asset.clone()),
        )
        .collect();
    materials.sort();
    materials.dedup();
    let ab_json = map
        .info
        .custom_data
        .as_deref()
        .and_then(|r| serde_json::from_str::<J>(r.get()).ok())
        .map(|v| v["_assetBundle"].clone())
        .unwrap_or_default();
    let req = Request {
        prefabs: prefabs.clone(),
        materials: materials.clone(),
        windows_crc: ab_json["_windows2021"].as_u64(),
        android_crc: ab_json["_android2021"].as_u64(),
        ..Default::default()
    };
    out.insert(
        "request".into(),
        json!({"prefabs": prefabs.len(), "materials": materials.len()}),
    );
    let win = files
        .resolve("bundleWindows2021.vivify")
        .map(|e| e.data.clone());
    let Some(win) = win else {
        out.insert("error".into(), json!("no Windows 2021 bundle"));
        std::fs::write(
            &args[2],
            serde_json::to_vec_pretty(&J::Object(out)).unwrap(),
        )
        .unwrap();
        return;
    };
    out.insert("windows_bytes".into(), json!(win.len()));
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let t0 = std::time::Instant::now();
    let conv = bsr_vivify::convert::convert(&win, None, &req, &now).and_then(Pack::from_vec);
    let conv_ms = t0.elapsed().as_secs_f64() * 1000.0;
    match conv {
        Ok(p) => {
            out.insert("convert".into(), json!({"ms": conv_ms, "stats": serde_json::to_value(&p.tables.stats).unwrap(), "log": p.tables.log, "pack_bytes": p.len()}));
        }
        Err(e) => {
            out.insert("convert".into(), json!({"error": e}));
        }
    }
    let ab = match AssetBundle::parse_nodes(&win, &bsr_vivify::keep_drawable) {
        Ok(a) => a,
        Err(e) => {
            out.insert("error".into(), json!(format!("bundle: {e}")));
            std::fs::write(
                &args[2],
                serde_json::to_vec_pretty(&J::Object(out)).unwrap(),
            )
            .unwrap();
            return;
        }
    };
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut all_tex: BTreeMap<String, usize> = BTreeMap::new();
    let mut census = Census {
        ab: &ab,
        scripts: HashMap::new(),
        features: BTreeMap::new(),
        details: BTreeMap::new(),
        materials: HashSet::new(),
        controllers: HashSet::new(),
    };
    let objs: Vec<(usize, i64, i32)> = ab
        .objects()
        .map(|(fi, o)| (fi, o.path_id, o.class_id))
        .collect();
    for &(fi, pid, cid) in &objs {
        let mut name = class::name(cid).to_string();
        if name == "?" {
            name = format!("class {cid}");
        }
        if cid == class::MONO_BEHAVIOUR {
            if let Ok(v) = ab.read((fi, pid)) {
                name = format!("MonoBehaviour {}", census.script(&v, fi));
            }
        }
        if cid == class::TEXTURE_2D || cid == class::CUBEMAP {
            if let Ok(v) = ab.read((fi, pid)) {
                inc(&mut all_tex, texture_format_name(v.int("m_TextureFormat")));
            }
        }
        inc(&mut classes, name);
    }
    out.insert("bundle_classes".into(), json!(classes));
    out.insert("bundle_textures".into(), json!(all_tex));
    let mut missing = Vec::new();
    for name in &prefabs {
        let secs = seconds.get(name).copied().unwrap_or(0.0);
        let is_assigned = assigned.contains_key(name);
        match ab.find(name) {
            Some(r) if ab.class_of(r) == class::GAME_OBJECT => {
                census.prefab(name, r, secs, is_assigned)
            }
            _ => missing.push(name.clone()),
        }
    }
    for name in &materials {
        match ab.find(name) {
            Some(r) if ab.class_of(r) == class::MATERIAL => {
                census.materials.insert(r);
            }
            _ => missing.push(name.clone()),
        }
    }
    out.insert("missing_assets".into(), json!(missing));
    let mut tex: BTreeMap<String, usize> = BTreeMap::new();
    let mut tex_seen = HashSet::new();
    let mut shaders: BTreeMap<String, J> = BTreeMap::new();
    let mats: Vec<ObjRef> = census.materials.iter().copied().collect();
    for m in mats {
        let Ok(md) = MaterialData::load(&ab, m) else {
            continue;
        };
        for (_, env) in &md.textures {
            let Some(t) = env.texture else { continue };
            if !tex_seen.insert(t) {
                continue;
            }
            let c = ab.class_of(t);
            let k = match c {
                class::TEXTURE_2D | class::CUBEMAP => {
                    let v = ab.read(t).ok();
                    format!(
                        "{} {}",
                        class::name(c),
                        v.map_or("?", |v| texture_format_name(v.int("m_TextureFormat")))
                    )
                }
                _ => class::name(c).to_string(),
            };
            inc(&mut tex, k);
        }
        if let Some(s) = md.shader {
            let Ok(sv) = ab.read(s) else { continue };
            let d = ShaderDesc::from_value(&sv);
            if shaders.contains_key(&d.name) {
                continue;
            }
            let mut modes: Vec<String> = Vec::new();
            let mut stages: BTreeMap<&str, usize> = BTreeMap::new();
            if let Some((_, passes)) = d.subshaders.first() {
                for p in passes {
                    let lm = p
                        .tags
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("LightMode"))
                        .map(|(_, v)| v.clone())
                        .unwrap_or_else(|| {
                            if p.kind == 2 {
                                "GrabPass".into()
                            } else {
                                "-".into()
                            }
                        });
                    modes.push(lm);
                    for v in &p.variants {
                        *stages.entry(v.stage).or_default() += 1;
                    }
                }
            }
            shaders.insert(d.name.clone(), json!({"passes": modes, "stages": stages}));
        }
    }
    out.insert("used_textures".into(), json!(tex));
    out.insert("used_shaders".into(), json!(shaders));
    let features: BTreeMap<String, J> = census.features.iter().map(|(k, (n, p, s, a))| (k.clone(), json!({"count": n, "prefabs": p.len(), "seconds": (s * 10.0).round() / 10.0, "assigned": a}))).collect();
    out.insert("used_features".into(), json!(features));
    out.insert("details".into(), json!(census.details));
    std::fs::write(
        &args[2],
        serde_json::to_vec_pretty(&J::Object(out)).unwrap(),
    )
    .unwrap();
}

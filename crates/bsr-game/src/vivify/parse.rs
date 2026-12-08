use super::events::{
    AnimatorEvent, AnimatorKind, AnimatorProp, AssignEvent, BlitEvent, BlitOrder, CameraEvent,
    CameraPropEvent, CameraProps, CullingT, PrefabEvent, PrefabSlot, PropEvent, PropKind, PropSet,
    PropSource, ScreenTextureEvent, Target, TrailProps, TransformData, QUALITY_MODELLED,
};
use super::VivifyShow;
use crate::heck::easing::Easing;
use crate::heck::points::PointType;
use crate::heck::{bpm_at, Heck};
use bsr_format::beatmap::Beatmap;
use bsr_format::timing::BpmTimeline;
use serde_json::Value;

pub(super) fn vec3(v: Option<&Value>) -> Option<[f32; 3]> {
    let a = v?.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([
        a[0].as_f64()? as f32,
        a[1].as_f64()? as f32,
        a[2].as_f64()? as f32,
    ])
}

pub(super) fn kind_of(s: &str) -> Option<PropKind> {
    Some(match s {
        "Texture" => PropKind::Texture,
        "Color" => PropKind::Color,
        "Float" => PropKind::Float,
        "Vector" => PropKind::Vector,
        "Keyword" => PropKind::Keyword,
        _ => return None,
    })
}

/// CameraProperty.CreateCameraProperty: each present key sets its field (null resets)
pub(super) fn camera_props(v: &Value) -> Option<CameraProps> {
    let o = v.as_object()?;
    let mut p = CameraProps::default();
    if let Some(x) = o.get("depthTextureMode") {
        p.depth_texture_mode = Some(match x {
            Value::Null => None,
            Value::Array(a) => {
                let mut m = 0u32;
                for s in a {
                    m |= match s.as_str()? {
                        "None" => 0,
                        "Depth" => 1,
                        "DepthNormals" => 2,
                        "MotionVectors" => 4,
                        _ => return None,
                    };
                }
                Some(m)
            }
            _ => return None,
        });
    }
    if let Some(x) = o.get("clearFlags") {
        p.clear_flags = Some(match x {
            Value::Null => None,
            Value::String(s) => Some(match s.as_str() {
                "Skybox" => 1,
                "SolidColor" | "Color" => 2,
                "Depth" => 3,
                "Nothing" => 4,
                _ => return None,
            }),
            _ => return None,
        });
    }
    if let Some(x) = o.get("backgroundColor") {
        p.background_color = Some(match x {
            Value::Null => None,
            Value::Array(a) => {
                let f: Vec<f32> = a
                    .iter()
                    .map(|v| v.as_f64().map(|f| f as f32))
                    .collect::<Option<Vec<f32>>>()?;
                if f.len() < 3 {
                    return None;
                }
                Some([f[0], f[1], f[2], f.get(3).copied().unwrap_or(1.0)])
            }
            _ => return None,
        });
    }
    if let Some(x) = o.get("culling") {
        p.culling = Some(match x {
            Value::Null => None,
            Value::Object(c) => Some(CullingT {
                tracks: c
                    .get("track")
                    .map(crate::heck::track_names)
                    .unwrap_or_default(),
                whitelist: c
                    .get("whitelist")
                    .and_then(|w| w.as_bool())
                    .unwrap_or(false),
            }),
            _ => return None,
        });
    }
    for (key, field) in [
        ("bloomPrePass", &mut p.bloom_pre_pass),
        ("mainEffect", &mut p.main_effect),
    ] {
        if let Some(x) = o.get(key) {
            *field = Some(match x {
                Value::Null => None,
                Value::Bool(b) => Some(*b),
                _ => return None,
            });
        }
    }
    Some(p)
}

pub(super) fn order_of(s: &str) -> Option<BlitOrder> {
    use BlitOrder::*;
    Some(match s {
        "BeforeSkybox" => BeforeSkybox,
        "AfterSkybox" => AfterSkybox,
        "BeforeOpaque" => BeforeOpaque,
        "AfterOpaque" => AfterOpaque,
        "BeforeAlpha" => BeforeAlpha,
        "AfterAlpha" => AfterAlpha,
        "BeforeMainEffect" => BeforeMainEffect,
        "AfterMainEffect" => AfterMainEffect,
        _ => return None,
    })
}

/// The assignments of one AssignObjectPrefab event; None where the deserialization throws
pub(super) fn parse_assign(d: &Value, time: f32, ord: u32) -> Option<Vec<AssignEvent>> {
    let obj = d.as_object()?;
    let single = match obj.get("loadMode") {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => match s.as_str() {
            "Single" => true,
            "Additive" => false,
            _ => return None,
        },
        _ => return None,
    };
    let asset_of = |o: &serde_json::Map<String, Value>, key: &str| -> Option<Option<String>> {
        match o.get(key) {
            None => None,
            Some(Value::String(s)) if s.is_empty() => None,
            Some(Value::String(s)) => Some(Some(s.to_ascii_lowercase())),
            Some(_) => Some(None),
        }
    };
    let mut out = Vec::new();
    for (key, value) in obj.iter().filter(|(k, _)| *k != "loadMode") {
        let o = value.as_object()?;
        if key == "saber" {
            let kind = match o.get("type").and_then(|x| x.as_str())? {
                "Left" => 1,
                "Right" => 2,
                "Both" => 3,
                _ => return None,
            };
            let v3 = |k: &str, def: [f32; 3]| vec3(o.get(k)).unwrap_or(def);
            let trail = TrailProps {
                top: v3("trailTopPos", [0.0, 0.0, 1.0]),
                bottom: v3("trailBottomPos", [0.0, 0.0, 0.0]),
                duration: o
                    .get("trailDuration")
                    .and_then(|x| x.as_f64())
                    .map_or(0.4, |x| x as f32),
                sampling_frequency: o
                    .get("trailSamplingFrequency")
                    .and_then(|x| x.as_i64())
                    .map_or(50, |x| x as i32),
                granularity: o
                    .get("trailGranularity")
                    .and_then(|x| x.as_i64())
                    .map_or(60, |x| x as i32),
            };
            for (bit, prefab, trail_slot) in [
                (1, PrefabSlot::SaberA, PrefabSlot::TrailA),
                (2, PrefabSlot::SaberB, PrefabSlot::TrailB),
            ] {
                if kind & bit == 0 {
                    continue;
                }
                if let Some(asset) = asset_of(o, "asset") {
                    out.push(AssignEvent {
                        time,
                        ord,
                        slot: prefab,
                        tracks: Vec::new(),
                        asset,
                        single,
                        trail: None,
                    });
                }
                if let Some(asset) = asset_of(o, "trailAsset") {
                    out.push(AssignEvent {
                        time,
                        ord,
                        slot: trail_slot,
                        tracks: Vec::new(),
                        asset,
                        single,
                        trail: Some(trail.clone()),
                    });
                }
            }
            continue;
        }
        let (main, debris) = match key.as_str() {
            "colorNotes" => (PrefabSlot::ColorNote, Some(PrefabSlot::ColorNoteDebris)),
            "bombNotes" => (PrefabSlot::BombNote, None),
            "burstSliders" => (PrefabSlot::BurstSlider, Some(PrefabSlot::BurstSliderDebris)),
            "burstSliderElements" => (
                PrefabSlot::BurstSliderElement,
                Some(PrefabSlot::BurstSliderElementDebris),
            ),
            _ => continue,
        };
        let tracks = o
            .get("track")
            .map(crate::heck::track_names)
            .unwrap_or_default();
        if let Some(asset) = asset_of(o, "asset") {
            out.push(AssignEvent {
                time,
                ord,
                slot: main,
                tracks: tracks.clone(),
                asset,
                single,
                trail: None,
            });
        }
        if let Some(asset) = asset_of(o, "debrisAsset") {
            let Some(slot) = debris else { continue };
            out.push(AssignEvent {
                time,
                ord,
                slot,
                tracks: tracks.clone(),
                asset,
                single,
                trail: None,
            });
        }
        if key == "colorNotes" {
            if let Some(asset) = asset_of(o, "anyDirectionAsset") {
                out.push(AssignEvent {
                    time,
                    ord,
                    slot: PrefabSlot::AnyDirectionNote,
                    tracks,
                    asset,
                    single,
                    trail: None,
                });
            }
        }
    }
    Some(out)
}

impl VivifyShow {
    /// The difficulty's Vivify events (the caller checks [`requires_vivify`]).
    pub fn new(beatmap: &Beatmap, timeline: &BpmTimeline) -> VivifyShow {
        let mut show = VivifyShow {
            heck: Heck::begin(beatmap),
            ..Default::default()
        };
        let mut live_ids: Vec<String> = Vec::new();
        for (ord, ev) in beatmap.custom_events.iter().enumerate() {
            let Some(raw) = ev.data.as_deref() else {
                continue;
            };
            let Ok(d) = serde_json::from_str::<Value>(raw.get()) else {
                continue;
            };
            let time = timeline.beat_to_time(ev.beat);
            let bpm = bpm_at(timeline, ev.beat);
            let duration = |d: &Value| {
                60.0 * d.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32 / bpm
            };
            let easing = |d: &Value| {
                d.get("easing")
                    .and_then(|x| x.as_str())
                    .and_then(Easing::parse)
                    .unwrap_or(Easing::Linear)
            };
            match ev.kind.as_str() {
                "InstantiatePrefab" => {
                    let Some(asset) = d.get("asset").and_then(|x| x.as_str()) else {
                        show.dropped += 1;
                        continue;
                    };
                    let id = d.get("id").and_then(|x| x.as_str()).map(str::to_string);
                    if let Some(id) = &id {
                        if live_ids.contains(id) {
                            show.dropped += 1;
                            continue;
                        }
                        live_ids.push(id.clone());
                    }
                    let tracks = d
                        .get("track")
                        .map(crate::heck::track_names)
                        .unwrap_or_default();
                    show.prefabs.push(PrefabEvent {
                        time,
                        asset: asset.to_ascii_lowercase(),
                        id,
                        tracks,
                        transform: TransformData {
                            position: vec3(d.get("position")),
                            local_position: vec3(d.get("localPosition")),
                            rotation: vec3(d.get("rotation")),
                            local_rotation: vec3(d.get("localRotation")),
                            scale: vec3(d.get("scale")),
                        },
                        destroyed: None,
                    });
                }
                "DestroyObject" => {
                    let ids: Vec<String> = match d.get("id") {
                        Some(Value::String(s)) => vec![s.clone()],
                        Some(Value::Array(a)) => a
                            .iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect(),
                        _ => {
                            show.dropped += 1;
                            continue;
                        }
                    };
                    for id in ids {
                        live_ids.retain(|x| *x != id);
                        if let Some(p) =
                            show.prefabs.iter_mut().rev().find(|p| {
                                p.id.as_deref() == Some(id.as_str()) && p.destroyed.is_none()
                            })
                        {
                            p.destroyed = Some(time);
                        }
                        if let Some(c) = show
                            .cameras
                            .iter_mut()
                            .rev()
                            .find(|c| c.id == id && c.destroyed.is_none())
                        {
                            c.destroyed = Some(time);
                        }
                        if let Some(s) = show
                            .screen_textures
                            .iter_mut()
                            .rev()
                            .find(|s| s.id == id && s.destroyed.is_none())
                        {
                            s.destroyed = Some(time);
                        }
                    }
                }
                "SetMaterialProperty" | "SetGlobalProperty" => {
                    let target = if ev.kind == "SetGlobalProperty" {
                        Target::Global
                    } else {
                        match d.get("asset").and_then(|x| x.as_str()) {
                            Some(a) => Target::Material(a.to_ascii_lowercase()),
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        }
                    };
                    match show.parse_props(d.get("properties")) {
                        Some(props) => show.props.push(PropEvent {
                            time,
                            duration: duration(&d),
                            easing: easing(&d),
                            target,
                            props,
                            ord: ord as u32,
                        }),
                        None => show.dropped += 1,
                    }
                }
                "Blit" => {
                    let asset = d
                        .get("asset")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_ascii_lowercase());
                    let order = match d.get("order").and_then(|x| x.as_str()) {
                        None => BlitOrder::AfterMainEffect,
                        Some(s) => match order_of(s) {
                            Some(o) => o,
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        },
                    };
                    let destinations = match d.get("destination") {
                        None => vec!["_Main".to_string()],
                        Some(Value::String(s)) => vec![s.clone()],
                        Some(Value::Array(a)) => a
                            .iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect(),
                        _ => {
                            show.dropped += 1;
                            continue;
                        }
                    };
                    let dur = duration(&d);
                    if let (Some(a), Some(p)) = (&asset, d.get("properties")) {
                        match show.parse_props(Some(p)) {
                            Some(props) => show.props.push(PropEvent {
                                time,
                                duration: dur,
                                easing: easing(&d),
                                target: Target::Material(a.clone()),
                                props,
                                ord: ord as u32,
                            }),
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        }
                    }
                    let source = d
                        .get("source")
                        .and_then(|x| x.as_str())
                        .unwrap_or("_Main")
                        .to_string();
                    if source != "_Main"
                        || destinations.iter().any(|x| x != "_Main")
                        || order != BlitOrder::AfterMainEffect
                    {
                        *show
                            .unsupported
                            .entry("Blit.source/destination/order".into())
                            .or_default() += 1;
                    }
                    show.blits.push(BlitEvent {
                        time,
                        duration: dur,
                        asset,
                        priority: d.get("priority").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                        pass: d.get("pass").and_then(|x| x.as_i64()).map(|p| p as i32),
                        order,
                        source,
                        destinations,
                        ord: ord as u32,
                    });
                }
                "AssignObjectPrefab" => match parse_assign(&d, time, ord as u32) {
                    Some(list) => show.assigns.extend(list),
                    None => show.dropped += 1,
                },
                "SetRenderingSettings" => {
                    let Some(obj) = d.as_object() else {
                        show.dropped += 1;
                        continue;
                    };
                    let (mut list, mut quality) = (Vec::new(), Vec::new());
                    let mut ok = true;
                    for (category, props) in obj
                        .iter()
                        .filter(|(k, _)| *k != "duration" && *k != "easing")
                    {
                        let Some(props) = props.as_object() else {
                            ok = false;
                            break;
                        };
                        for (key, value) in props.iter().filter(|(_, v)| !v.is_null()) {
                            // a bool setting (`fog`) goes through the float handler
                            let value = match value {
                                Value::Bool(b) => serde_json::json!(*b as i32),
                                v => v.clone(),
                            };
                            if category == "qualitySettings" {
                                if !QUALITY_MODELLED.contains(&key.as_str()) {
                                    *show
                                        .unsupported
                                        .entry(format!("SetRenderingSettings.{category}.{key}"))
                                        .or_default() += 1;
                                }
                                quality.push(
                                    serde_json::json!({"id": key, "type": "Float", "value": value}),
                                );
                                continue;
                            }
                            if category != "renderSettings" {
                                *show
                                    .unsupported
                                    .entry(format!("SetRenderingSettings.{category}.{key}"))
                                    .or_default() += 1;
                                continue;
                            }
                            let kind = match key.as_str() {
                                "ambientEquatorColor"
                                | "ambientGroundColor"
                                | "ambientLight"
                                | "ambientSkyColor"
                                | "fogColor"
                                | "subtractiveShadowColor" => "Vector",
                                // the sun (a prefab instance's Light by id) and the skybox
                                "sun" | "skybox" => "Texture",
                                _ => "Float",
                            };
                            list.push(serde_json::json!({"id": key, "type": kind, "value": value}));
                        }
                    }
                    if !ok {
                        show.dropped += 1;
                        continue;
                    }
                    for (target, list) in [
                        (Target::RenderSettings, list),
                        (Target::QualitySettings, quality),
                    ] {
                        if list.is_empty() {
                            continue;
                        }
                        match show.parse_props(Some(&Value::Array(list))) {
                            Some(props) => show.props.push(PropEvent {
                                time,
                                duration: duration(&d),
                                easing: easing(&d),
                                target,
                                props,
                                ord: ord as u32,
                            }),
                            None => show.dropped += 1,
                        }
                    }
                }
                "SetAnimatorProperty" => match show.parse_animator(&d) {
                    Some((id, props)) => show.animator_events.push(AnimatorEvent {
                        time,
                        duration: duration(&d),
                        easing: easing(&d),
                        id,
                        props,
                    }),
                    None => show.dropped += 1,
                },
                "CreateScreenTexture" => {
                    let Some(id) = d.get("id").and_then(|x| x.as_str()) else {
                        show.dropped += 1;
                        continue;
                    };
                    if show
                        .screen_textures
                        .iter()
                        .any(|s| s.id == id && s.destroyed.is_none())
                    {
                        show.dropped += 1;
                        continue;
                    }
                    let f = |k: &str| d.get(k).and_then(|x| x.as_f64());
                    show.screen_textures.push(ScreenTextureEvent {
                        time,
                        id: id.to_string(),
                        x_ratio: f("xRatio").unwrap_or(1.0) as f32,
                        y_ratio: f("yRatio").unwrap_or(1.0) as f32,
                        width: f("width").map(|w| w as u32),
                        height: f("height").map(|h| h as u32),
                        format: d
                            .get("colorFormat")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        filter: d
                            .get("filterMode")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        destroyed: None,
                    });
                }
                "CreateCamera" => {
                    let Some(id) = d.get("id").and_then(|x| x.as_str()) else {
                        show.dropped += 1;
                        continue;
                    };
                    let props = match d.get("properties") {
                        Some(p) => match camera_props(p) {
                            Some(p) => p,
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        },
                        None => CameraProps::default(),
                    };
                    show.cameras.push(CameraEvent {
                        time,
                        id: id.to_string(),
                        texture: d
                            .get("texture")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        depth_texture: d
                            .get("depthTexture")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        props,
                        destroyed: None,
                    });
                }
                "SetCameraProperty" => {
                    let Some(props) = d.get("properties").and_then(camera_props) else {
                        show.dropped += 1;
                        continue;
                    };
                    let id = d
                        .get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("_Main")
                        .to_string();
                    show.camera_props.push(CameraPropEvent { time, id, props });
                }
                _ => {}
            }
        }
        let heck = &show.heck;
        show.providers.events = (0..show.props.len())
            .filter(|&i| {
                show.props[i].props.iter().any(
                    |p| matches!(p.source, PropSource::Def(d) if heck.defs[d as usize].dynamic),
                )
            })
            .collect();
        show
    }

    pub(super) fn parse_props(&mut self, v: Option<&Value>) -> Option<Vec<PropSet>> {
        let list = v?.as_array()?;
        let mut out = Vec::new();
        for p in list {
            let id = p.get("id")?.as_str()?.to_string();
            let kind = kind_of(p.get("type")?.as_str()?)?;
            let value = p.get("value")?;
            let source = match (kind, value) {
                (PropKind::Texture, v) => {
                    PropSource::Texture(v.as_str().unwrap_or("").to_ascii_lowercase())
                }
                (PropKind::Keyword, Value::Bool(b)) => {
                    PropSource::Const([*b as i32 as f32, 0.0, 0.0, 0.0])
                }
                (PropKind::Float, Value::Number(n)) => {
                    PropSource::Const([n.as_f64()? as f32, 0.0, 0.0, 0.0])
                }
                (_, Value::Array(a))
                    if !a.iter().any(|x| x.is_array() || x.is_string())
                        && kind != PropKind::Float
                        && kind != PropKind::Keyword =>
                {
                    let f: Vec<f32> = a
                        .iter()
                        .filter_map(|x| x.as_f64())
                        .map(|x| x as f32)
                        .collect();
                    PropSource::Const([
                        f.first().copied().unwrap_or(0.0),
                        f.get(1).copied().unwrap_or(0.0),
                        f.get(2).copied().unwrap_or(0.0),
                        f.get(3).copied().unwrap_or(if kind == PropKind::Color {
                            1.0
                        } else {
                            0.0
                        }),
                    ])
                }
                (_, v) => {
                    let ty = match kind {
                        PropKind::Color | PropKind::Vector => PointType::Vec4,
                        _ => PointType::Float,
                    };
                    let raw = serde_json::value::to_raw_value(v).ok()?;
                    match self.heck.def(&raw, ty) {
                        Ok(Some(i)) => PropSource::Def(i),
                        _ => return None,
                    }
                }
            };
            out.push(PropSet { id, kind, source });
        }
        Some(out)
    }

    /// SetAnimatorPropertyData: a Trigger's `value` defaults to true
    pub(super) fn parse_animator(&mut self, d: &Value) -> Option<(String, Vec<AnimatorProp>)> {
        let id = d.get("id")?.as_str()?.to_string();
        let mut props = Vec::new();
        for p in d.get("properties")?.as_array()? {
            let name = p.get("id")?.as_str()?.to_string();
            let kind = match p.get("type")?.as_str()? {
                "Bool" => AnimatorKind::Bool,
                "Float" => AnimatorKind::Float,
                "Integer" => AnimatorKind::Integer,
                "Trigger" => AnimatorKind::Trigger,
                _ => return None,
            };
            let value = match (kind, p.get("value")) {
                (AnimatorKind::Trigger, None) => &Value::Bool(true),
                (_, v) => v?,
            };
            let source = match value {
                Value::Array(_) => {
                    let raw = serde_json::value::to_raw_value(value).ok()?;
                    match self.heck.def(&raw, PointType::Float) {
                        Ok(Some(i)) => PropSource::Def(i),
                        _ => return None,
                    }
                }
                Value::Bool(b) => PropSource::Const([*b as i32 as f32, 0.0, 0.0, 0.0]),
                v => PropSource::Const([
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))?
                        as f32,
                    0.0,
                    0.0,
                    0.0,
                ]),
            };
            props.push(AnimatorProp { name, kind, source });
        }
        Some((id, props))
    }
}

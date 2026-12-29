use std::collections::HashMap;

use crate::convert::builder::Builder;
use crate::pack::{AnimTarget, Clip, Curve};
use crate::{class, AssetBundle, ObjRef, Value};

/// A ParticleSystem binding's attribute is the CRC-32 of the property name.
fn particle_property(attr: u32) -> Option<&'static str> {
    use std::sync::OnceLock;
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        const MODULES: &[&str] = &[
            "InitialModule",
            "EmissionModule",
            "ShapeModule",
            "VelocityModule",
            "ClampVelocityModule",
            "ForceModule",
            "ColorModule",
            "SizeModule",
            "RotationModule",
            "NoiseModule",
            "UVModule",
            "LightsModule",
            "TrailModule",
            "ColorBySpeedModule",
            "SizeBySpeedModule",
            "RotationBySpeedModule",
            "ExternalForcesModule",
            "InheritVelocityModule",
        ];
        const PROPS: &[&str] = &[
            "enabled",
            "rateOverTime",
            "rateOverDistance",
            "startLifetime",
            "startSpeed",
            "startSize",
            "startSizeY",
            "startSizeZ",
            "startRotation",
            "startRotationX",
            "startRotationY",
            "gravityModifier",
            "radius",
            "angle",
            "length",
            "arc",
            "x",
            "y",
            "z",
            "strength",
            "frequency",
            "speed",
            "scrollSpeed",
            "damping",
            "magnitude",
            "lifetime",
            "ratio",
            "multiplier",
            "sizeAmount",
            "simulationSpeed",
            "orbitalX",
            "orbitalY",
            "orbitalZ",
            "orbitalOffsetX",
            "orbitalOffsetY",
            "orbitalOffsetZ",
            "radial",
            "speedModifier",
            "startColor",
            "colorOverLifetime",
            "curve",
        ];
        const SUFFIXES: &[&str] = &[
            "",
            ".scalar",
            ".minScalar",
            ".value",
            ".maxColor.r",
            ".maxColor.g",
            ".maxColor.b",
            ".maxColor.a",
            ".minColor.r",
            ".minColor.g",
            ".minColor.b",
            ".minColor.a",
        ];
        let mut t = HashMap::new();
        for top in ["simulationSpeed", "looping"] {
            t.insert(crate::crc32(top.as_bytes()), top);
        }
        for m in MODULES {
            for p in PROPS {
                for s in SUFFIXES {
                    let name: &'static str = Box::leak(format!("{m}.{p}{s}").into_boxed_str());
                    t.insert(crate::crc32(name.as_bytes()), name);
                }
            }
        }
        t
    });
    table.get(&attr).copied()
}

fn camera_property(attr: u32) -> Option<&'static str> {
    crate::pack::CAMERA_PROPERTIES
        .iter()
        .copied()
        .find(|n| crate::crc32(n.as_bytes()) == attr)
}

fn light_property(attr: u32) -> Option<&'static str> {
    crate::pack::LIGHT_PROPERTIES
        .iter()
        .copied()
        .find(|n| crate::crc32(n.as_bytes()) == attr)
}

/// CRC-32 of "m_IsActive"
const IS_ACTIVE: u32 = 2_086_281_974;

/// CRC-32 of "m_Enabled"
const M_ENABLED: u32 = 3_305_885_265;

/// CRC-32 of "m_MaxParticleSize"
const MAX_PARTICLE_SIZE: u32 = 4_138_547_212;

const SPRITE_RENDERER_SPRITE: i64 = 23;

/// A RectTransform binding's attribute: the CRC-32 of the property name.
fn rect_transform_target(attr: u32) -> Option<(AnimTarget, u8)> {
    Some(match attr {
        2_537_237_887 => (AnimTarget::Position, 0),
        3_762_036_201 => (AnimTarget::Position, 1),
        2_033_536_083 => (AnimTarget::Position, 2),
        1_460_864_421 => (AnimTarget::AnchoredPosition, 0),
        538_195_251 => (AnimTarget::AnchoredPosition, 1),
        _ => return None,
    })
}

/// A MonoBehaviour binding's attribute: the CRC-32 of the field path; Image m_Color, TextMeshPro
/// m_fontColor, Image m_Sprite (a PPtr curve).
fn graphic_target(script: &str, attr: u32, pptr: bool) -> Option<(AnimTarget, u8)> {
    let color = match script {
        "Image" => "m_Color",
        "TextMeshPro" | "TextMeshProUGUI" => "m_fontColor",
        _ => return None,
    };
    if pptr {
        return (script == "Image" && attr == crate::crc32(b"m_Sprite"))
            .then_some((AnimTarget::GraphicSprite, 0));
    }
    ["r", "g", "b", "a"]
        .iter()
        .position(|c| crate::crc32(format!("{color}.{c}").as_bytes()) == attr)
        .map(|k| (AnimTarget::GraphicColor, k as u8))
}

const RENDERER_CLASSES: [i64; 4] = [
    class::MESH_RENDERER as i64,
    class::SKINNED_MESH_RENDERER as i64,
    class::PARTICLE_SYSTEM_RENDERER as i64,
    class::SPRITE_RENDERER as i64,
];

fn dims(b: &Value) -> usize {
    if b.int("typeID") == class::TRANSFORM as i64 {
        match b.int("attribute") {
            1 | 3 | 4 => 3,
            2 => 4,
            _ => 1,
        }
    } else {
        1
    }
}

pub(super) fn floats_of(v: Option<&Value>) -> Vec<f32> {
    match v {
        Some(Value::Floats(f)) => f.clone(),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_f64() as f32).collect(),
        _ => Vec::new(),
    }
}

/// Unity's runtime arrays wrap some elements in `data`.
pub(super) fn data(v: &Value) -> &Value {
    v.get("data").unwrap_or(v)
}

fn property_names(win: &AssetBundle) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    for (fi, o) in win.objects().filter(|(_, o)| o.class_id == class::MATERIAL) {
        if let Ok(m) = crate::assets::MaterialData::load(win, (fi, o.path_id)) {
            for n in m
                .floats
                .iter()
                .map(|(n, _)| n)
                .chain(m.colors.iter().map(|(n, _)| n))
                .chain(m.textures.iter().map(|(n, _)| n))
            {
                map.insert(crate::crc32(n.as_bytes()) & 0x0fff_ffff, n.clone());
            }
        }
    }
    map
}

impl Builder<'_> {
    pub fn clip(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.clip_index.get(&r) {
            return *i;
        }
        let (t0, c0) = ((self.now)(), self.convert_ms);
        let result = self.read_clip(r);
        self.anim_ms += (self.now)() - t0 - (self.convert_ms - c0);
        let idx = match result {
            Ok((c, sprites)) => {
                self.out.clips.push(c);
                let i = self.out.clips.len() - 1;
                if !sprites.is_empty() {
                    self.clip_sprites.insert(i, sprites);
                }
                Some(i)
            }
            Err(e) => {
                self.out.log.push(format!("animation clip {r:?}: {e}"));
                None
            }
        };
        self.clip_index.insert(r, idx);
        idx
    }

    fn read_clip(&mut self, r: ObjRef) -> Result<(Clip, Vec<Option<ObjRef>>), String> {
        let c = self.win.read(r).map_err(|e| e.to_string())?;
        let name = c.string("m_Name").to_string();
        if c.int("m_Legacy") != 0 {
            return Err(format!(
                "{name}: a legacy clip (Animation component) is not played"
            ));
        }
        let mc = c.get("m_MuscleClip").ok_or("no m_MuscleClip")?;
        let parts = mc.path("m_Clip.data").ok_or("no m_Clip")?;
        let mut curves: Vec<Vec<f32>> = Vec::new();
        if let Some(s) = parts.get("m_StreamedClip") {
            let words = s.words("data");
            let count = s.int("curveCount").max(0) as usize;
            curves.resize(count, Vec::new());
            let mut at = 0usize;
            while at + 2 <= words.len() {
                let time = f32::from_bits(words[at]);
                let n = words[at + 1] as usize;
                at += 2;
                for _ in 0..n {
                    if at + 5 > words.len() {
                        return Err(format!("{name}: streamed clip truncated"));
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
            let n_curves = d.int("m_CurveCount").max(0) as usize;
            let frames = d.int("m_FrameCount").max(0) as usize;
            let rate = d.float("m_SampleRate").max(1e-3);
            let begin = d.float("m_BeginTime");
            let samples = floats_of(d.get("m_SampleArray"));
            for j in 0..n_curves {
                let mut keys = Vec::with_capacity(frames * 5);
                for i in 0..frames {
                    let v = samples.get(i * n_curves + j).copied().unwrap_or(0.0);
                    let next = if i + 1 < frames {
                        samples.get((i + 1) * n_curves + j).copied().unwrap_or(v)
                    } else {
                        v
                    };
                    keys.extend_from_slice(&[
                        begin + i as f32 / rate,
                        0.0,
                        0.0,
                        (next - v) * rate,
                        v,
                    ]);
                }
                curves.push(keys);
            }
        }
        if let Some(k) = parts.get("m_ConstantClip") {
            for v in floats_of(k.get("data")) {
                curves.push(vec![f32::NEG_INFINITY, 0.0, 0.0, 0.0, v]);
            }
        }
        let bindings = c
            .path("m_ClipBindingConstant.genericBindings")
            .map_or(&[][..], |b| b.as_array());
        let mut out = Vec::new();
        let mut ci = 0usize;
        for b in bindings {
            let dim = dims(b);
            let (ty, attr, custom) = (
                b.int("typeID"),
                b.int("attribute") as u32,
                b.int("customType"),
            );
            let pptr = b.int("isPPtrCurve") != 0;
            for comp in 0..dim {
                let (target, comp) = match ty {
                    4 => (
                        match attr {
                            1 => AnimTarget::Position,
                            2 => AnimTarget::Rotation,
                            3 => AnimTarget::Scale,
                            4 => AnimTarget::Euler,
                            a => AnimTarget::Other(format!("Transform attribute {a}")),
                        },
                        comp as u8,
                    ),
                    1 if attr == IS_ACTIVE => (AnimTarget::Active, 0),
                    t if attr == M_ENABLED && !pptr && RENDERER_CLASSES.contains(&t) => {
                        (AnimTarget::RendererEnabled, 0)
                    }
                    t if t == class::PARTICLE_SYSTEM_RENDERER as i64
                        && attr == MAX_PARTICLE_SIZE
                        && !pptr =>
                    {
                        (AnimTarget::ParticleMaxSize, 0)
                    }
                    t if t == class::SPRITE_RENDERER as i64
                        && custom == SPRITE_RENDERER_SPRITE
                        && pptr =>
                    {
                        (AnimTarget::RendererSprite, 0)
                    }
                    224 if !pptr => rect_transform_target(attr).unwrap_or_else(|| {
                        (
                            AnimTarget::Other(format!("RectTransform property {attr}")),
                            0,
                        )
                    }),
                    95 if custom == 8 => (AnimTarget::Human(attr as u16), 0),
                    198 => match particle_property(attr) {
                        Some(n) => (AnimTarget::Particle(n.to_string()), 0),
                        None => (
                            AnimTarget::Other(format!("ParticleSystem property {attr}")),
                            0,
                        ),
                    },
                    20 => match camera_property(attr) {
                        Some(n) => (AnimTarget::Camera(n.to_string()), 0),
                        None => (AnimTarget::Other(format!("Camera property {attr}")), 0),
                    },
                    108 if !pptr => match light_property(attr) {
                        Some(n) => (AnimTarget::Light(n.to_string()), 0),
                        None => (AnimTarget::Other(format!("Light property {attr}")), 0),
                    },
                    114 => {
                        let script = b.get("script").and_then(|p| self.win.resolve(r.0, p));
                        let script = self.script_name(script);
                        graphic_target(&script, attr, pptr).unwrap_or_else(|| {
                            (AnimTarget::Other(format!("{script} property {attr}")), 0)
                        })
                    }
                    _ if custom == 21 && pptr => (AnimTarget::MaterialSlot, attr as u8),
                    _ if custom == 22 => {
                        let win = self.win;
                        match self
                            .property_names
                            .get_or_insert_with(|| property_names(win))
                            .get(&(attr & 0x0fff_ffff))
                        {
                            Some(n) => match attr >> 28 {
                                k @ 0..=3 => (AnimTarget::Material(n.clone()), k as u8),
                                k @ 4..=7 => (AnimTarget::MaterialColor(n.clone()), (k - 4) as u8),
                                _ => (AnimTarget::Material(n.clone()), 0),
                            },
                            None => (
                                AnimTarget::Other(format!("class {ty} material property {attr}")),
                                0,
                            ),
                        }
                    }
                    _ => (
                        AnimTarget::Other(format!(
                            "class {ty} customType {custom} attribute {attr}"
                        )),
                        0,
                    ),
                };
                let keys = curves.get(ci).map_or(&[][..], Vec::as_slice);
                ci += 1;
                if matches!(target, AnimTarget::Other(_)) || keys.is_empty() {
                    continue;
                }
                out.push(Curve {
                    path: b.int("path") as u32,
                    target,
                    comp,
                    keys: self.writer.floats(keys),
                });
            }
        }
        if ci != curves.len() {
            self.out.log.push(format!(
                "clip {name}: {} curves, bindings name {ci}",
                curves.len()
            ));
        }
        let mapping: Vec<Option<ObjRef>> = c
            .path("m_ClipBindingConstant.pptrCurveMapping")
            .map_or(&[][..], |m| m.as_array())
            .iter()
            .map(|p| self.win.resolve(r.0, p))
            .collect();
        let pptr: Vec<Option<usize>> = mapping
            .iter()
            .map(|o| {
                o.filter(|o| self.win.class_of(*o) == class::MATERIAL)
                    .and_then(|o| self.material(o))
            })
            .collect();
        let sprites: Vec<Option<ObjRef>> = if out.iter().any(|c| {
            matches!(
                c.target,
                AnimTarget::GraphicSprite | AnimTarget::RendererSprite
            )
        }) {
            mapping
                .iter()
                .map(|o| o.filter(|o| self.win.class_of(*o) == class::SPRITE))
                .collect()
        } else {
            Vec::new()
        };
        let curves_swap_renderer_sprites =
            out.iter().any(|c| c.target == AnimTarget::RendererSprite);
        let clip = Clip {
            name,
            start: mc.float("m_StartTime"),
            stop: mc.float("m_StopTime"),
            looped: mc.int("m_LoopTime") != 0,
            curves: out,
            sprites: vec![None; pptr.len()],
            frames: if curves_swap_renderer_sprites {
                vec![None; pptr.len()]
            } else {
                Vec::new()
            },
            pptr,
        };
        Ok((clip, sprites))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn camera_bindings_are_named() {
        assert_eq!(
            super::camera_property(2_389_637_943),
            Some("orthographic size")
        );
        assert_eq!(
            super::camera_property(crate::crc32(b"field of view")),
            Some("field of view")
        );
        assert_eq!(super::camera_property(1), None);
    }

    #[test]
    fn light_bindings_are_named() {
        assert_eq!(
            super::light_property(crate::crc32(b"m_Intensity")),
            Some("m_Intensity")
        );
        assert_eq!(super::light_property(super::M_ENABLED), Some("m_Enabled"));
        assert_eq!(super::light_property(1), None);
        assert_eq!(crate::crc32(b"m_MaxParticleSize"), super::MAX_PARTICLE_SIZE);
    }

    #[test]
    fn rect_transform_bindings_are_named() {
        use crate::pack::AnimTarget::{AnchoredPosition, Position};
        let target = |name: &str| super::rect_transform_target(crate::crc32(name.as_bytes()));
        assert_eq!(target("m_LocalPosition.x"), Some((Position, 0)));
        assert_eq!(target("m_LocalPosition.y"), Some((Position, 1)));
        assert_eq!(target("m_LocalPosition.z"), Some((Position, 2)));
        assert_eq!(target("m_AnchoredPosition.x"), Some((AnchoredPosition, 0)));
        assert_eq!(target("m_AnchoredPosition.y"), Some((AnchoredPosition, 1)));
        assert_eq!(target("m_SizeDelta.x"), None);
    }

    #[test]
    fn graphic_bindings_are_named() {
        use crate::pack::AnimTarget::{GraphicColor, GraphicSprite};
        assert_eq!(
            super::graphic_target("Image", 304_273_561, false),
            Some((GraphicColor, 3))
        );
        assert_eq!(
            super::graphic_target("TextMeshProUGUI", 4_185_109_675, false),
            Some((GraphicColor, 3))
        );
        assert_eq!(
            super::graphic_target("TextMeshPro", 4_185_109_675, false),
            Some((GraphicColor, 3))
        );
        assert_eq!(
            super::graphic_target("Image", 2_015_549_526, true),
            Some((GraphicSprite, 0))
        );
        assert_eq!(super::graphic_target("Image", 4_185_109_675, false), None);
        assert_eq!(super::graphic_target("Mask", 304_273_561, false), None);
    }
}

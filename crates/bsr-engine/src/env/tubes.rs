//! TubeBloomPrePassLight(WithId)'s three renderers: the ParametricBox body, the BloomPrePassLine
//! (pre-pass only) and the baked 3-slice sprite. [`TubeStatic`] is written per light-show bind,
//! [`TubeDyn`] per frame.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat};
use serde_json::Value;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TubeStatic {
    pub box_local: [[f32; 4]; 4],
    pub sprite_local: [[f32; 4]; 4],
    pub geom: [f32; 4],
    pub line_a: [f32; 4],
    pub line_b: [f32; 4],
    pub box_a: [f32; 4],
    pub box_b: [f32; 4],
    pub spr_a: [f32; 4],
    pub spr_b: [f32; 4],
    pub spr_c: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TubeDyn {
    pub world: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub dyn_: [f32; 4],
    /// Chroma's runtime multipliers: the box's alphaMultiplier (_colorAlphaMultiplier), the baked
    /// sprite's (x _fakeBloomIntensityMultiplier), the line's _bloomFogIntensityMultiplier.
    pub ovr: [f32; 4],
    /// TubeBloomPrePassLightCollisionEffect / ReflectionEffect: x the current _length (a bounce's
    /// remaining budget), y collisionLength, z the COLL_* flags, w the current _startAlpha.
    pub coll: [f32; 4],
}

// `TubeDyn::coll.z` bits
pub const COLL_USE: u32 = 1;
pub const COLL_LENGTH: u32 = 2;
pub const COLL_START_ALPHA: u32 = 4;
// `TubeStatic::box_b.z` bits: _overrideChildrenLength / _overrideChildrenAlpha (Refresh hands the
// tube's current _length / _startAlpha to the box and the sprite).
pub const TUBE_OVERRIDE_LENGTH: u32 = 1;
pub const TUBE_OVERRIDE_ALPHA: u32 = 2;

impl TubeStatic {
    /// w: no FloatFx widthEnd, -1.
    pub fn default_ovr(&self) -> [f32; 4] {
        [self.box_b[0], self.spr_b[0], self.line_b[0], -1.0]
    }

    /// NaN: keep. The sprite's alphaMultiplier is _colorAlphaMultiplier x
    /// _fakeBloomIntensityMultiplier.
    pub fn ovr_with(&self, fake_bloom: f32, alpha_mul: f32, fog_mul: f32) -> [f32; 4] {
        let mut o = self.default_ovr();
        if !alpha_mul.is_nan() {
            o[0] = alpha_mul;
            o[1] = alpha_mul * fake_bloom;
        }
        if !fog_mul.is_nan() {
            o[2] = fog_mul;
        }
        o
    }
}

// `TubeDyn::dyn_.w` bits
pub const PART_LINE: u32 = 1;
pub const PART_BODY: u32 = 2;
/// Its controller's GameObject active.
pub const PART_SPRITE: u32 = 4;

#[derive(Clone, Debug)]
pub struct TubeDef {
    pub reg: Option<i64>,
    /// The TubeBloomPrePassLight's PathID: its OnEnable order (the pre-pass line order).
    pub tube_ref: i64,
    /// BloomPrePassLight._lightType
    pub max_line: bool,
    /// m_Enabled (a disabled one never registers its line).
    pub enabled: bool,
    pub length: f32,
    pub center: f32,
    pub width: f32,
    pub color: [f32; 4],
    pub line: ([f32; 4], [f32; 4]),
    pub box_part: Option<BoxDef>,
    /// Drawn with post-processing on (`_forceUseBakedGlow`).
    pub sprite: Option<SpriteDef>,
    /// Drawn only without post-processing; None when `sprite` is the forced one.
    pub baked_sprite: Option<SpriteDef>,
    pub disable_on_zero_alpha: bool,
    /// _multiplyLengthByAlpha: _alphaToLengthCurve / _alphaToLengthBloomFogCurve on _color.a.
    pub length_curve: Option<Vec<[f32; 4]>>,
    pub length_fog_curve: Option<Vec<[f32; 4]>>,
    /// _thickenWithDistance: (_minDistance, _maxDistance, _minWidthMultiplier, _maxWidthMultiplier,
    /// _thickenCurve).
    pub thicken: Option<(f32, f32, f32, f32, Vec<[f32; 4]>)>,
    pub overrides: u32,
}

#[derive(Clone, Debug)]
pub struct BoxDef {
    pub material: String,
    /// Below the tube; its own mesh, if any, is the box shape.
    pub node: Option<String>,
    pub alpha: [f32; 4],
    pub color_alpha_mul: f32,
    pub min_alpha: f32,
    pub length: f32,
}

#[derive(Clone, Debug)]
pub struct SpriteDef {
    pub material: String,
    pub node: Option<String>,
    pub glow_tex: Option<String>,
    pub alpha: [f32; 4],
    pub alpha_mul: f32,
    /// _fakeBloomIntensityMultiplier
    pub fake_bloom: f32,
    pub min_alpha: f32,
    pub half_width: f32,
    pub cap_uv: f32,
    pub length: f32,
    pub white_boost_multiplier: f32,
}

fn f(v: &Value, d: f32) -> f32 {
    match v {
        Value::Number(n) => n.as_f64().map_or(d, |x| x as f32),
        Value::Bool(b) => *b as u32 as f32,
        _ => d,
    }
}

fn on(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        _ => false,
    }
}

pub(crate) fn curve(v: &Value) -> Option<Vec<[f32; 4]>> {
    let a = v.as_array()?;
    let keys: Vec<[f32; 4]> = a
        .iter()
        .filter_map(|k| {
            let k = k.as_array()?;
            Some([
                f(k.first()?, 0.0),
                f(k.get(1)?, 0.0),
                k.get(2).map_or(0.0, |x| f(x, 0.0)),
                k.get(3).map_or(0.0, |x| f(x, 0.0)),
            ])
        })
        .collect();
    (!keys.is_empty()).then_some(keys)
}

/// AnimationCurve.Evaluate (cubic Hermite, clamped, a non-finite slope = a constant segment).
pub fn eval_curve(keys: &[[f32; 4]], t: f32) -> f32 {
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let last = keys[keys.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let mut i = 1;
    while i < keys.len() && keys[i][0] < t {
        i += 1;
    }
    let (k0, k1) = (keys[i - 1], keys[i]);
    let dt = k1[0] - k0[0];
    if dt <= 0.0 || !k0[3].is_finite() || !k1[2].is_finite() {
        return k0[1];
    }
    let u = (t - k0[0]) / dt;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * k0[1]
        + (u3 - 2.0 * u2 + u) * k0[3] * dt
        + (-2.0 * u3 + 3.0 * u2) * k1[1]
        + (u3 - u2) * k1[2] * dt
}

impl TubeDef {
    pub fn parse(m: &Value) -> TubeDef {
        let t = &m["tube"];
        let has_t = t.is_object();
        let length = f(&m["tubeLength"], f(&t["_length"], 1.0));
        let center = f(&m["tubeCenter"], f(&t["_center"], 0.5));
        let width = f(&m["tubeWidth"], f(&t["_width"], 0.0));
        let color = {
            let c = &m["color"];
            [0, 1, 2, 3].map(|i| f(&c[i], 1.0))
        };
        let tg = |k: &str, d: f32| if has_t { f(&t[k], d) } else { d };
        let ov_alpha = has_t && on(&t["_overrideChildrenAlpha"]);
        let ov_width = has_t && on(&t["_overrideChildrenWidth"]);
        let ov_length = has_t && on(&t["_overrideChildrenLength"]);
        let line_alpha = [
            tg("_startAlpha", 1.0),
            tg("_endAlpha", 1.0),
            tg("_startWidth", 1.0),
            tg("_endWidth", 1.0),
        ];
        // FillMeshData: _bloomFogIntensityMultiplier, _lightWidthMultiplier, _boostToWhite
        let line_b = [
            f(
                &m["bloomFogIntensityMultiplier"],
                tg("_bloomFogIntensityMultiplier", 1.0),
            ),
            f(&m["lightWidthMultiplier"], tg("_lightWidthMultiplier", 1.0)),
            f(&m["boostToWhite"], tg("_boostToWhite", 0.0)),
            0.0,
        ];
        let multiply_length = has_t && on(&t["_multiplyLengthByAlpha"]);
        let length_curve = if multiply_length {
            curve(&m["alphaToLengthCurve"])
        } else {
            None
        };
        let length_fog_curve = if multiply_length {
            curve(&m["alphaToLengthBloomFogCurve"])
        } else {
            None
        };
        let limit_alpha = has_t && on(&t["_limitAlpha"]);
        let min_alpha = if limit_alpha {
            tg("_minAlpha", 0.0)
        } else {
            0.0
        };
        let color_alpha_mul = f(&m["colorAlphaMultiplier"], tg("_colorAlphaMultiplier", 1.0));
        let part_alpha = |p: &Value, a0: &str, a1: &str, w0: &str, w1: &str| -> [f32; 4] {
            if !has_t {
                return [1.0; 4];
            }
            [
                if ov_alpha {
                    tg("_startAlpha", 1.0)
                } else {
                    f(&p[a0], 1.0)
                },
                if ov_alpha {
                    tg("_endAlpha", 1.0)
                } else {
                    f(&p[a1], 1.0)
                },
                if ov_width {
                    tg("_startWidth", 1.0)
                } else {
                    f(&p[w0], 1.0)
                },
                if ov_width {
                    tg("_endWidth", 1.0)
                } else {
                    f(&p[w1], 1.0)
                },
            ]
        };
        let box_part = on(&m["boxBody"]).then(|| {
            let b = &m["box"];
            BoxDef {
                material: m["boxMaterial"].as_str().unwrap_or("").to_string(),
                node: m["boxNode"].as_str().map(str::to_string),
                alpha: part_alpha(b, "alphaStart", "alphaEnd", "widthStart", "widthEnd"),
                color_alpha_mul,
                min_alpha,
                // ParametricBoxController.height: the tube's _length (+ _width) when it overrides
                // its children's length
                length: if ov_length {
                    tg("_length", length)
                        + if on(&t["_addWidthToLength"]) {
                            tg("_width", width)
                        } else {
                            0.0
                        }
                } else if has_t {
                    f(&b["height"], length)
                } else {
                    length
                },
            }
        });
        let baked_off = m["mainEffectEnabled"].as_bool() == Some(false) || on(&m["forceBakedGlow"]);
        let sprite_def = on(&m["bakedGlow"]).then(|| {
            let s = &m["sprite"];
            // _SizeParams.x = controller.width x _widthMultiplier, controller.width = _width x
            // _bakedGlowWidthScale
            let scale = f(&m["bakedGlowWidthScale"], 1.0) * f(&m["widthMultiplier"], 1.0);
            let half_width = ((if width > 0.0 { width } else { 0.02 }) * scale).max(0.01);
            let sprite_width = width * f(&m["bakedGlowWidthScale"], 1.0);
            SpriteDef {
                material: m["spriteMaterial"].as_str().unwrap_or("").to_string(),
                node: m["glowNode"].as_str().map(str::to_string),
                glow_tex: m["glowTex"].as_str().map(str::to_string),
                alpha: part_alpha(s, "alphaStart", "alphaEnd", "widthStart", "widthEnd"),
                // the tube's first Refresh: alphaMultiplier = _colorAlphaMultiplier x
                // _fakeBloomIntensityMultiplier
                alpha_mul: color_alpha_mul * tg("_fakeBloomIntensityMultiplier", 1.0),
                fake_bloom: tg("_fakeBloomIntensityMultiplier", 1.0),
                min_alpha,
                half_width,
                cap_uv: f(&m["capUVSize"], 0.25),
                length: if ov_length {
                    tg("_length", length)
                        + if on(&t["_addWidthToLength"]) {
                            sprite_width
                        } else {
                            0.0
                        }
                } else if has_t {
                    f(&s["length"], length)
                } else {
                    length
                },
                white_boost_multiplier: f(&m["whiteBoostMultiplier"], 1.0),
            }
        });
        let (sprite, baked_sprite) = if baked_off {
            (sprite_def, None)
        } else {
            (None, sprite_def)
        };
        let thicken = (has_t && on(&t["_thickenWithDistance"]))
            .then(|| curve(&m["thickenCurve"]))
            .flatten()
            .map(|c| {
                (
                    tg("_minDistance", 30.0),
                    tg("_maxDistance", 200.0),
                    tg("_minWidthMultiplier", 1.0),
                    tg("_maxWidthMultiplier", 1.0),
                    c,
                )
            });
        TubeDef {
            reg: m["reg"].as_i64(),
            tube_ref: m["tubeRef"].as_i64().unwrap_or(-1),
            max_line: m["lightType"].as_str() == Some("max"),
            enabled: !(has_t && t["m_Enabled"].as_f64() == Some(0.0)),
            length,
            center,
            width,
            color,
            line: (line_alpha, line_b),
            box_part,
            sprite,
            baked_sprite,
            disable_on_zero_alpha: has_t && on(&t["_disableRenderersOnZeroAlpha"]),
            length_curve,
            length_fog_curve,
            thicken,
            overrides: if ov_length { TUBE_OVERRIDE_LENGTH } else { 0 }
                | if ov_alpha { TUBE_OVERRIDE_ALPHA } else { 0 },
        }
    }

    pub fn gpu_static(
        &self,
        box_rotation: Quat,
        sprite_local: Mat4,
        sprite_bloom_mul: f32,
    ) -> TubeStatic {
        let bx = self.box_part.as_ref();
        let sp = self.sprite.as_ref();
        let box_len = bx.map_or(self.length, |b| b.length);
        // ParametricBoxController.Refresh writes localPosition and localScale, never localRotation
        TubeStatic {
            box_local: Mat4::from_quat(box_rotation).to_cols_array_2d(),
            sprite_local: sprite_local.to_cols_array_2d(),
            geom: [
                self.length,
                self.center,
                if self.width > 0.0 { self.width } else { 0.5 },
                box_len,
            ],
            line_a: self.line.0,
            line_b: self.line.1,
            box_a: bx.map_or([1.0; 4], |b| b.alpha),
            box_b: [
                bx.map_or(1.0, |b| b.color_alpha_mul),
                bx.map_or(0.0, |b| b.min_alpha),
                self.overrides as f32,
                0.0,
            ],
            spr_a: sp.map_or([1.0; 4], |s| s.alpha),
            spr_b: [
                sp.map_or(1.0, |s| s.alpha_mul),
                sp.map_or(0.0, |s| s.min_alpha),
                sp.map_or(0.1, |s| s.half_width),
                sp.map_or(0.25, |s| s.cap_uv),
            ],
            spr_c: [
                sp.map_or(self.length, |s| s.length),
                self.center,
                sp.map_or(1.0, |s| s.white_boost_multiplier),
                sprite_bloom_mul,
            ],
        }
    }

    /// A reflection segment's collisionEndAlpha lerps between them.
    pub fn alphas(&self) -> (f32, f32) {
        (self.line.0[0], self.line.0[1])
    }

    /// Refresh: InverseLerp(_minDistance, _maxDistance, position.z) through _thickenCurve.
    pub fn multipliers(&self, alpha: f32, world_z: f32) -> (f32, f32, f32) {
        let l = self
            .length_curve
            .as_ref()
            .map_or(1.0, |c| eval_curve(c, alpha));
        let lf = self
            .length_fog_curve
            .as_ref()
            .map_or(1.0, |c| eval_curve(c, alpha));
        let w = match &self.thicken {
            Some((min_d, max_d, min_w, max_w, c)) => {
                let k = if min_d != max_d {
                    ((world_z - min_d) / (max_d - min_d)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cv = eval_curve(c, k).clamp(0.0, 1.0);
                min_w + (max_w - min_w) * cv
            }
            None => 1.0,
        };
        (l, lf, w)
    }
}

/// .NET HashSet slot history (BloomPrePassLight's static Add-type set): Add takes the most recently
/// freed slot or appends, Remove frees a slot, emptying the set resets it; enumeration = slot
/// order.
pub struct LightSet<T: Copy + PartialEq> {
    slots: Vec<Option<T>>,
    free: Vec<usize>,
    count: usize,
}

impl<T: Copy + PartialEq> LightSet<T> {
    pub fn new() -> LightSet<T> {
        LightSet {
            slots: Vec::new(),
            free: Vec::new(),
            count: 0,
        }
    }

    pub fn add(&mut self, v: T) {
        if self.slots.contains(&Some(v)) {
            return;
        }
        match self.free.pop() {
            Some(i) => self.slots[i] = Some(v),
            None => self.slots.push(Some(v)),
        }
        self.count += 1;
    }

    pub fn remove(&mut self, v: T) {
        let Some(i) = self.slots.iter().position(|s| *s == Some(v)) else {
            return;
        };
        self.slots[i] = None;
        self.count -= 1;
        if self.count == 0 {
            self.slots.clear();
            self.free.clear();
        } else {
            self.free.push(i);
        }
    }

    pub fn order(&self) -> Vec<T> {
        self.slots.iter().flatten().copied().collect()
    }
}

impl<T: Copy + PartialEq> Default for LightSet<T> {
    fn default() -> Self {
        LightSet::new()
    }
}

/// The menu's logo neons or a tube.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SetMember {
    Menu(u32),
    Tube(u32),
}

/// BloomPrePassLight.lightsDataItems for the first song after boot: the menu's logo neons in slots
/// 0-4; the scene's active tubes in descending PathID (tubeRef); the menu's OnDisables free the
/// slots so the next adds take 2, 0, 3, 1, 4; TrackLaneRingsManager.Start: descending ring id, ring
/// by ring. The caller appends the unregistered tubes.
pub fn prepass_add_order(scene: &[(u32, i64)], rings: &[u32]) -> Vec<u32> {
    let mut set = LightSet::new();
    for i in 0..5 {
        set.add(SetMember::Menu(i));
    }
    let mut s: Vec<(u32, i64)> = scene.to_vec();
    s.sort_by(|a, b| b.1.cmp(&a.1));
    for (t, _) in s {
        set.add(SetMember::Tube(t));
    }
    for i in [4, 1, 3, 0, 2] {
        set.remove(SetMember::Menu(i));
    }
    for &t in rings {
        set.add(SetMember::Tube(t));
    }
    set.order()
        .into_iter()
        .filter_map(|m| {
            if let SetMember::Tube(t) = m {
                Some(t)
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_dismiss_hands_out_freed_slots() {
        // thefirst vanilla: the first five ring tubes sit before the statics in slots 2, 0, 3, 1, 4
        let scene: Vec<(u32, i64)> = (0..3).map(|i| (i, 100 - i as i64)).collect();
        let rings: Vec<u32> = (10..17).collect();
        let order = prepass_add_order(&scene, &rings);
        assert_eq!(order, vec![11, 13, 10, 12, 14, 0, 1, 2, 15, 16]);
    }
}

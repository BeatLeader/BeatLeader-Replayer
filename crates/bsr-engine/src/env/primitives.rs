//! Chroma's GeometryFactory / MaterialsManager / EnvironmentMaterialsManager: the primitives with
//! Unity's dimensions and the shader presets as materials.json-style entries.

use bsr_game::lights::environment::{is_light_shader, Geometry, GeometryMaterial, GEOMETRY_TYPES};
use serde_json::{json, Value};

use crate::env::gamma_to_linear;

fn push_vertex(
    out: &mut Vec<u8>,
    p: [f32; 3],
    n: [f32; 3],
    t: [f32; 4],
    uv0: [f32; 2],
    uv1: [f32; 2],
) {
    for f in p.iter().chain(&n).chain(&t) {
        out.extend_from_slice(&f.to_le_bytes());
    }
    // Unity: a mesh without colors reads white
    out.extend_from_slice(&[255; 4]);
    for f in uv0.iter().chain(&uv1).chain(&[0.0f32, 0.0]) {
        out.extend_from_slice(&f.to_le_bytes());
    }
}

struct MeshBuild {
    p: Vec<[f32; 3]>,
    n: Vec<[f32; 3]>,
    t: Vec<[f32; 4]>,
    uv0: Vec<[f32; 2]>,
    uv1: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

impl MeshBuild {
    fn new() -> MeshBuild {
        MeshBuild {
            p: Vec::new(),
            n: Vec::new(),
            t: Vec::new(),
            uv0: Vec::new(),
            uv1: Vec::new(),
            idx: Vec::new(),
        }
    }

    fn v(&mut self, p: [f32; 3], n: [f32; 3], t: [f32; 4], uv: [f32; 2]) -> u32 {
        self.vertex(p, n, t, uv, uv)
    }

    fn vertex(
        &mut self,
        p: [f32; 3],
        n: [f32; 3],
        t: [f32; 4],
        uv0: [f32; 2],
        uv1: [f32; 2],
    ) -> u32 {
        self.p.push(p);
        self.n.push(n);
        self.t.push(t);
        self.uv0.push(uv0);
        self.uv1.push(uv1);
        self.p.len() as u32 - 1
    }

    /// Clockwise (Unity's front face) seen from the side its normals point to.
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        let (pa, pb, pc) = (
            glam::Vec3::from(self.p[a as usize]),
            glam::Vec3::from(self.p[b as usize]),
            glam::Vec3::from(self.p[c as usize]),
        );
        let nrm = glam::Vec3::from(self.n[a as usize])
            + glam::Vec3::from(self.n[b as usize])
            + glam::Vec3::from(self.n[c as usize]);
        let cr = (pb - pa).cross(pc - pa);
        if cr.length_squared() < 1e-14 {
            return;
        }
        if cr.dot(nrm) >= 0.0 {
            self.idx.extend_from_slice(&[a, b, c]);
        } else {
            self.idx.extend_from_slice(&[a, c, b]);
        }
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }
}

/// Unity's built-in Cube; uv1 = its lightmap atlas.
fn cube() -> MeshBuild {
    #[rustfmt::skip]
    const P: [f32; 72] = [0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, -0.5, 0.5, -0.5, 0.5, -0.5, -0.5, -0.5, -0.5, -0.5, 0.5, 0.5, 0.5, -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, -0.5, 0.5, -0.5, 0.5, -0.5, -0.5, 0.5, -0.5, 0.5, -0.5, -0.5, 0.5, -0.5, -0.5, -0.5, -0.5, -0.5, 0.5, -0.5, 0.5, 0.5, -0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, 0.5];
    #[rustfmt::skip]
    const N: [f32; 72] = [0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 1., 0., 0., 1., 0., 0., 0., -1., 0., 0., -1., 0., 1., 0., 0., 1., 0., 0., 0., -1., 0., 0., -1., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0.];
    #[rustfmt::skip]
    const T: [f32; 72] = [-1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., -1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.];
    #[rustfmt::skip]
    const UV: [f32; 48] = [0., 0., 1., 0., 0., 1., 1., 1., 0., 1., 1., 1., 0., 1., 1., 1., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 0., 1., 1., 1., 1., 0., 0., 0., 0., 1., 1., 1., 1., 0., 0., 0., 0., 1., 1., 1., 1., 0.];
    #[rustfmt::skip]
    const UV1: [f32; 48] = [
        0.6909865, 0.3471644, 0.9966581, 0.3471644, 0.6909865, 0.65283585, 0.9966581, 0.65283585, 0.3097273, 0.34716424, 0.0040557664, 0.34716424,
        0.34716424, 0.65283585, 0.65283585, 0.65283585, 0.3097273, 0.65283585, 0.0040557664, 0.65283585, 0.34716424, 0.34716424, 0.65283585, 0.34716424,
        0.34716424, 0.0040557664, 0.34716424, 0.3097273, 0.65283585, 0.3097273, 0.65283585, 0.0040557664, 0.6902728, 0.3097273, 0.99594426, 0.3097273,
        0.99594426, 0.0040557664, 0.6902728, 0.0040557664, 0.3097273, 0.0040557664, 0.0040557664, 0.0040557664, 0.0040557664, 0.3097273, 0.3097273, 0.3097273,
    ];
    #[rustfmt::skip]
    const I: [u32; 36] = [0, 2, 3, 0, 3, 1, 8, 4, 5, 8, 5, 9, 10, 6, 7, 10, 7, 11, 12, 13, 14, 12, 14, 15, 16, 17, 18, 16, 18, 19, 20, 21, 22, 20, 22, 23];
    let mut m = MeshBuild::new();
    for i in 0..24 {
        m.p.push([P[i * 3], P[i * 3 + 1], P[i * 3 + 2]]);
        m.n.push([N[i * 3], N[i * 3 + 1], N[i * 3 + 2]]);
        m.t.push([T[i * 3], T[i * 3 + 1], T[i * 3 + 2], -1.0]);
        m.uv0.push([UV[i * 2], UV[i * 2 + 1]]);
        m.uv1.push([UV1[i * 2], UV1[i * 2 + 1]]);
    }
    m.idx = I.to_vec();
    m
}

/// Unity's built-in Quad. It has no uv1; the game's TEXCOORD1 reads its uv0.
fn quad() -> MeshBuild {
    let mut m = MeshBuild::new();
    for [x, y] in [[-0.5f32, -0.5], [0.5, -0.5], [-0.5, 0.5], [0.5, 0.5]] {
        m.v(
            [x, y, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0, -1.0],
            [x + 0.5, y + 0.5],
        );
    }
    m.idx = vec![0, 3, 1, 3, 0, 2];
    m
}

/// ChromaUtils.CreateTriangleMesh.
fn triangle() -> MeshBuild {
    let mut m = MeshBuild::new();
    m.v(
        [-0.5, -0.5, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
        [0.0, 0.0],
    );
    m.v(
        [0.5, -0.5, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
        [1.0, 0.0],
    );
    m.v(
        [0.0, 0.5, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
        [0.5, 1.0],
    );
    m.idx = vec![0, 1, 2];
    m
}

/// Unity's built-in Plane. It has no uv1; the game's TEXCOORD1 reads its uv0.
fn plane() -> MeshBuild {
    let mut m = MeshBuild::new();
    for j in 0..=10 {
        for i in 0..=10 {
            let (x, z) = (5.0 - i as f32, 5.0 - j as f32);
            m.v(
                [x, 0.0, z],
                [0.0, 1.0, 0.0],
                [-1.0, 0.0, 0.0, -1.0],
                [i as f32 / 10.0, j as f32 / 10.0],
            );
        }
    }
    for j in 0..10 {
        for i in 0..10 {
            let a = j * 11 + i;
            m.quad(a, a + 1, a + 12, a + 11);
        }
    }
    m
}

fn lathe(m: &mut MeshBuild, profile: &[(f32, f32, [f32; 2])], seg: u32, v0: f32, v1: f32) {
    let base = m.p.len() as u32;
    let rows = profile.len() as u32;
    for (r, &(rad, y, n)) in profile.iter().enumerate() {
        for s in 0..=seg {
            let a = s as f32 / seg as f32 * std::f32::consts::TAU;
            let (sa, ca) = a.sin_cos();
            let v = v0 + (v1 - v0) * r as f32 / (rows - 1).max(1) as f32;
            m.v(
                [rad * ca, y, rad * sa],
                [n[0] * ca, n[1], n[0] * sa],
                [-sa, 0.0, ca, -1.0],
                [s as f32 / seg as f32, v],
            );
        }
    }
    for r in 0..rows - 1 {
        for s in 0..seg {
            let a = base + r * (seg + 1) + s;
            let b = a + seg + 1;
            m.quad(a, a + 1, b + 1, b);
        }
    }
}

fn hemisphere(r: f32, cy: f32, rings: u32, up: bool) -> Vec<(f32, f32, [f32; 2])> {
    (0..=rings)
        .map(|k| {
            let th = k as f32 / rings as f32 * std::f32::consts::FRAC_PI_2;
            let (s, c) = th.sin_cos();
            let sy = if up { s } else { -s };
            (r * c, cy + r * sy, [c, sy])
        })
        .collect()
}

fn sphere() -> MeshBuild {
    let mut m = MeshBuild::new();
    let rings = 16;
    let profile: Vec<(f32, f32, [f32; 2])> = (0..=rings)
        .map(|k| {
            let th = -std::f32::consts::FRAC_PI_2 + k as f32 / rings as f32 * std::f32::consts::PI;
            let (s, c) = th.sin_cos();
            (0.5 * c, 0.5 * s, [c, s])
        })
        .collect();
    lathe(&mut m, &profile, 24, 0.0, 1.0);
    // Unity's Sphere: u = 0.5 at +x, the seam at -x
    for p in m.p.iter_mut().chain(m.n.iter_mut()) {
        p[0] = -p[0];
        p[2] = -p[2];
    }
    for t in &mut m.t {
        t[0] = -t[0];
        t[2] = -t[2];
    }
    m
}

/// Unity's built-in Cylinder: the side's u wraps twice (seams at +x and -x); uv1 is its atlas
fn cylinder() -> MeshBuild {
    const SIDES: i32 = 20;
    let mut m = MeshBuild::new();
    let step = std::f32::consts::TAU / SIDES as f32;
    for (from, to, u0_origin, u1_origin) in [(0, 10, 0, -9), (10, 11, 10, -9), (11, 20, 10, 11)] {
        let base = m.p.len() as u32;
        for s in from..=to {
            let (sa, ca) = (s as f32 * step).sin_cos();
            let u0 = 0.000694 + 0.999055 * (s - u0_origin) as f32 / 10.0;
            let u1 = 0.008290 + 0.049444 * (s - u1_origin) as f32;
            for (y, h) in [(-1.0f32, 0.0f32), (1.0, 1.0)] {
                m.vertex(
                    [0.5 * ca, y, 0.5 * sa],
                    [ca, 0.0, sa],
                    [-sa, 0.0, ca, -1.0],
                    [u0, 0.000454 + 0.998977 * h],
                    [u1, 0.002600 + 0.632147 * h],
                );
            }
        }
        for k in 0..(to - from) as u32 {
            let a = base + 2 * k;
            m.quad(a, a + 2, a + 3, a + 1);
        }
    }
    for (y, tangent_x, uv1_centre_u) in [(1.0f32, -1.0f32, 0.174819f32), (-1.0, 1.0, 0.553604)] {
        let planar = |x: f32, z: f32| {
            (
                [0.500224 + 0.992234 * tangent_x * x, 0.499944 - 0.992234 * z],
                [
                    uv1_centre_u + 0.340917 * tangent_x * x,
                    0.827422 - 0.340917 * z,
                ],
            )
        };
        let (uv0, uv1) = planar(0.0, 0.0);
        let n = [0.0, y, 0.0];
        let t = [tangent_x, 0.0, 0.0, -1.0];
        let centre = m.vertex([0.0, y, 0.0], n, t, uv0, uv1);
        let first = m.p.len() as u32;
        for s in 0..SIDES {
            let (sa, ca) = (s as f32 * step).sin_cos();
            let (x, z) = (0.5 * ca, 0.5 * sa);
            let (uv0, uv1) = planar(x, z);
            m.vertex([x, y, z], n, t, uv0, uv1);
        }
        for s in 0..SIDES as u32 {
            m.tri(centre, first + s, first + (s + 1) % SIDES as u32);
        }
    }
    m
}

fn capsule() -> MeshBuild {
    let mut m = MeshBuild::new();
    let mut bottom = hemisphere(0.5, -0.5, 8, false);
    bottom.reverse();
    let top = hemisphere(0.5, 0.5, 8, true);
    let mut profile = bottom;
    profile.extend(top);
    lathe(&mut m, &profile, 24, 0.0, 1.0);
    // Unity's Capsule: v is planar in y
    for (i, p) in m.p.iter().enumerate() {
        let v = 0.500029 + 0.492392 * p[1];
        m.uv0[i][1] = v;
        m.uv1[i][1] = v;
    }
    m
}

/// `ranges` per GeometryType: (first vertex, first index, index count).
pub struct Primitives {
    pub vertices: Vec<u8>,
    pub indices: Vec<u16>,
    pub ranges: [(u32, u32, u32); 7],
}

pub fn primitives() -> Primitives {
    let mut out = Primitives {
        vertices: Vec::new(),
        indices: Vec::new(),
        ranges: [(0, 0, 0); 7],
    };
    let mut vcount = 0u32;
    for (k, shape) in GEOMETRY_TYPES.iter().enumerate() {
        let m = match *shape {
            "Sphere" => sphere(),
            "Capsule" => capsule(),
            "Cylinder" => cylinder(),
            "Cube" => cube(),
            "Plane" => plane(),
            "Quad" => quad(),
            _ => triangle(),
        };
        out.ranges[k] = (vcount, out.indices.len() as u32, m.idx.len() as u32);
        for i in 0..m.p.len() {
            push_vertex(
                &mut out.vertices,
                m.p[i],
                m.n[i],
                m.t[i],
                m.uv0[i],
                m.uv1[i],
            );
        }
        out.indices.extend(m.idx.iter().map(|&i| i as u16));
        vcount += m.p.len() as u32;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeoKind {
    /// Custom/SimpleLit
    Lit,
    Glowing,
    /// Custom/WaterLit (BillieWater's _Color is the light's box block)
    Water,
    /// Custom/OpaqueNeonLight / TransparentNeonLight, drawn by the light's tube slot
    Neon,
}

/// MaterialsManager.InstantiateMaterialFromShader(Standard)'s keywords, verbatim.
const STANDARD_KEYWORDS: [&str; 22] = [
    "DIFFUSE",
    "ENABLE_DIFFUSE",
    "ENABLE_FOG",
    "ENABLE_HEIGHT_FOG",
    "ENABLE_SPECULAR",
    "FOG",
    "HEIGHT_FOG",
    "REFLECTION_PROBE_BOX_PROJECTION",
    "SPECULAR",
    "_EMISSION",
    "_ENABLE_FOG_TINT",
    "_RIMLIGHT_NONE",
    "_ACES_APPROACH_AFTER_EMISSIVE",
    "_DECALBLEND_ALPHABLEND",
    "_DISSOLVEAXIS_LOCALX",
    "_EMISSIONCOLORTYPE_FLAT",
    "EMISSIONTEXTURE_NONE",
    "_ROTATE_UV_NONE",
    "_VERTEXMODE_NONE",
    "WHITEBOOSTTYPE_NONE",
    "ZWRITE_ON",
    "MULTIPLY_REFLECTIONS",
];
const OPAQUE_LIGHT_KEYWORDS: [&str; 6] = [
    "DIFFUSE",
    "ENABLE_BLUE_NOISE",
    "ENABLE_DIFFUSE",
    "ENABLE_HEIGHT_FOG",
    "ENABLE_LIGHTNING",
    "USE_COLOR_FOG",
];
const TRANSPARENT_LIGHT_KEYWORDS: [&str; 3] = [
    "ENABLE_HEIGHT_FOG",
    "MULTIPLY_COLOR_WITH_ALPHA",
    "_ENABLE_MAIN_EFFECT_WHITE_BOOST",
];
const BASE_WATER_KEYWORDS: [&str; 17] = [
    "FOG",
    "HEIGHT_FOG",
    "INVERT_RIMLIGHT",
    "MASK_RED_IS_ALPHA",
    "NOISE_DITHERING",
    "NORMAL_MAP",
    "REFLECTION_PROBE",
    "REFLECTION_PROBE_BOX_PROJECTION",
    "_DECALBLEND_ALPHABLEND",
    "_DISSOLVEAXIS_LOCALX",
    "_EMISSIONCOLORTYPE_FLAT",
    "_EMISSIONTEXTURE_NONE",
    "_RIMLIGHT_NONE",
    "_ROTATE_UV_NONE",
    "_VERTEXMODE_NONE",
    "_WHITEBOOSTTYPE_NONE",
    "_ZWRITE_ON",
];

/// Unity's Material.color setter in a linear project: rgb linearized, alpha kept.
pub fn linear_color(c: [f32; 4]) -> [f32; 4] {
    [
        gamma_to_linear(c[0]),
        gamma_to_linear(c[1]),
        gamma_to_linear(c[2]),
        c[3],
    ]
}

/// Chroma sets Material.shaderKeywords directly: the variant follows the keywords, not the [Toggle]
/// properties.
fn sync_simple_lit_toggles(params: &mut serde_json::Map<String, Value>, kw: &[String]) {
    let has = |k: &str| kw.iter().any(|x| x == k);
    for (prop, k) in [
        ("_EnableDiffuse", "DIFFUSE"),
        ("_EnableSpecular", "SPECULAR"),
        ("_EnableHeightFog", "HEIGHT_FOG"),
        ("_EnableLightFalloff", "LIGHT_FALLOFF"),
        ("_PrivatePointLight", "PRIVATE_POINT_LIGHT"),
        ("_EnableNoiseDithering", "NOISE_DITHERING"),
    ] {
        params.insert(prop.into(), json!(if has(k) { 1.0 } else { 0.0 }));
    }
}

/// Err: no material (WaterfallMirror needs a MirrorRenderer, or the pack lacks the source).
pub fn material_entry(gm: &GeometryMaterial, sources: &Value) -> Result<(Value, GeoKind), String> {
    let kw_or = |dflt: &[&str]| -> Vec<String> {
        gm.keywords
            .clone()
            .unwrap_or_else(|| dflt.iter().map(|s| s.to_string()).collect())
    };
    let color = gm.color.map(linear_color);
    if gm.glowing || gm.shader == "Glowing" {
        // the shared Glowing material (also the >=1.40.8 empty-keywords quirk of Standard /
        // BTSPillar)
        let c = color.unwrap_or([0.0; 4]);
        let e = json!({"shader": "Custom/Glowing", "keywords": [], "renderQueue": 2000,
            "params": {"_Color": c, "_FogStartOffset": "Infinity", "_FogScale": 1.0}});
        return Ok((e, GeoKind::Glowing));
    }
    match gm.shader.as_str() {
        "Standard" => {
            // new Material(Custom/SimpleLit): the shader's defaults, Chroma's _Metallic 0 and
            // keywords
            let kw = kw_or(&STANDARD_KEYWORDS);
            let mut p = serde_json::Map::new();
            for (k, v) in [
                ("_Color", json!(color.unwrap_or([0.0; 4]))),
                ("_Metallic", json!(0.0)),
                ("_Smoothness", json!(0.5)),
                ("_SpecularIntensity", json!(1.0)),
                ("_AmbientMinimalValue", json!(0.0)),
                ("_NominalDiffuseLevel", json!([0.0, 0.0, 0.0, 0.0])),
                ("_AmbientMultiplier", json!(1.0)),
                ("_BothSidesDiffuseMultiplier", json!(1.0)),
                ("_ReflectionProbeIntensity", json!(1.0)),
                ("_ReflectionProbeGrayscale", json!(0.2)),
                ("_ColoredMetalMultiplier", json!(3.5)),
                ("_WhiteOffset", json!(2.0)),
                ("_AntiflickerStrength", json!(0.7)),
                ("_OcclusionIntensity", json!(1.0)),
                ("_FogStartOffset", json!(0.0)),
                ("_FogScale", json!(1.0)),
                ("_FogHeightScale", json!(1.0)),
                ("_FogHeightOffset", json!(0.0)),
                ("_Cull", json!(2.0)),
                ("_ZWrite", json!(1.0)),
                ("_ZTest", json!(4.0)),
                ("_BlendSrcFactor", json!(1.0)),
                ("_BlendDstFactor", json!(0.0)),
            ] {
                p.insert(k.into(), v);
            }
            sync_simple_lit_toggles(&mut p, &kw);
            Ok((
                json!({"shader": "Custom/SimpleLit", "keywords": kw, "renderQueue": 2000, "params": p}),
                GeoKind::Lit,
            ))
        }
        "OpaqueLight" | "TransparentLight" => {
            // the shaders' defaults; of Chroma's keywords the 1.44 shaders declare only
            // ENABLE_HEIGHT_FOG
            let opaque = gm.shader == "OpaqueLight";
            let kw = kw_or(if opaque {
                &OPAQUE_LIGHT_KEYWORDS
            } else {
                &TRANSPARENT_LIGHT_KEYWORDS
            });
            let hf = kw.iter().any(|k| k == "ENABLE_HEIGHT_FOG");
            let e = json!({
                "shader": if opaque { "Custom/OpaqueNeonLight" } else { "Custom/TransparentNeonLight" },
                "keywords": kw, "renderQueue": if opaque { 2000 } else { 3000 },
                "params": {"_Color": color.unwrap_or([0.0; 4]), "_FogStartOffset": 1.0, "_FogScale": 1.0, "_EnableHeightFog": if hf { 1.0 } else { 0.0 },
                    "_FogHeightScale": 1.0, "_FogHeightOffset": 0.0, "_CullMode": 0.0, "_BlendSrcFactor": 1.0, "_BlendDstFactor": 1.0,
                    "_BlendSrcFactorA": 1.0, "_BlendDstFactorA": 1.0, "_BlendOp": 0.0}
            });
            Ok((e, GeoKind::Neon))
        }
        "BaseWater" => {
            let kw = kw_or(&BASE_WATER_KEYWORDS);
            let e = json!({"shader": "Custom/WaterLit", "keywords": kw, "renderQueue": 2000, "params": {"_Color": color.unwrap_or([0.0; 4])}});
            Ok((e, GeoKind::Water))
        }
        "WaterfallMirror" => {
            Err("WaterfallMirror (Custom/Mirror) has no reflection of its own".into())
        }
        preset => {
            // EnvironmentMaterialsManager: Object.Instantiate(source) with the definition's color
            // and keywords
            let Some(src) = sources.get(preset).filter(|v| v.is_object()) else {
                return Err(format!("{preset}: no source material in the pack"));
            };
            let mut e = src.clone();
            let shader = e["shader"].as_str().unwrap_or("").to_string();
            if let Some(k) = &gm.keywords {
                e["keywords"] = json!(k);
            }
            // already linear: no second conversion
            e["params"]["_Color"] =
                json!(color.unwrap_or_else(|| crate::material::param4(src, "_Color", [1.0; 4])));
            if let Some(l) = e["linearParams"].as_array_mut() {
                l.retain(|p| p.as_str() != Some("_Color"));
            }
            let kw: Vec<String> = e["keywords"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let kind = match shader.as_str() {
                "Custom/SimpleLit" => {
                    if let Some(p) = e["params"].as_object_mut() {
                        sync_simple_lit_toggles(p, &kw);
                    }
                    GeoKind::Lit
                }
                "Custom/WaterLit" => GeoKind::Water,
                s => return Err(format!("{preset}: unported source shader {s}")),
            };
            Ok((e, kind))
        }
    }
}

/// Its renderer belongs to a TubeBloomPrePassLight.
pub fn is_light(rig_materials: &[GeometryMaterial], g: &Geometry) -> bool {
    rig_materials
        .get(g.material_index)
        .is_some_and(|m| is_light_shader(&m.shader))
}

/// Unknown names: Cube.
pub fn shape_index(shape: &str) -> usize {
    GEOMETRY_TYPES.iter().position(|s| *s == shape).unwrap_or(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_wind_outward() {
        let p = primitives();
        let f = |b: &[u8], at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        for (k, &(base, first, count)) in p.ranges.iter().enumerate() {
            assert!(count > 0, "{}", GEOMETRY_TYPES[k]);
            for t in 0..count / 3 {
                let v: Vec<(glam::Vec3, glam::Vec3)> = (0..3)
                    .map(|j| {
                        let i =
                            (base + p.indices[(first + t * 3 + j) as usize] as u32) as usize * 68;
                        (
                            glam::Vec3::new(
                                f(&p.vertices, i),
                                f(&p.vertices, i + 4),
                                f(&p.vertices, i + 8),
                            ),
                            glam::Vec3::new(
                                f(&p.vertices, i + 12),
                                f(&p.vertices, i + 16),
                                f(&p.vertices, i + 20),
                            ),
                        )
                    })
                    .collect();
                let cr = (v[1].0 - v[0].0).cross(v[2].0 - v[0].0);
                assert!(
                    cr.dot(v[0].1 + v[1].1 + v[2].1) > 0.0,
                    "{} triangle {t}",
                    GEOMETRY_TYPES[k]
                );
            }
        }
    }

    #[test]
    fn sphere_uv_has_unitys_seam() {
        let m = sphere();
        let at = |p: [f32; 3]| {
            let i = (0..m.p.len())
                .min_by(|&a, &b| {
                    let d = |k: usize| (glam::Vec3::from(m.p[k]) - glam::Vec3::from(p)).length();
                    d(a).total_cmp(&d(b))
                })
                .unwrap();
            m.uv0[i]
        };
        for (p, u) in [
            ([0.5, 0.0, 0.0], 0.5),
            ([0.0, 0.0, 0.5], 0.75),
            ([0.0, 0.0, -0.5], 0.25),
        ] {
            let uv = at(p);
            assert!(
                (uv[0] - u).abs() < 1e-5 && (uv[1] - 0.5).abs() < 1e-5,
                "{p:?}: {uv:?}"
            );
        }
    }

    #[test]
    fn cylinder_and_capsule_uvs_are_unitys() {
        let uvs_at = |m: &MeshBuild, p: [f32; 3], n: [f32; 3]| {
            let i = (0..m.p.len())
                .filter(|&k| glam::Vec3::from(m.n[k]).dot(glam::Vec3::from(n)) > 0.9)
                .min_by(|&a, &b| {
                    let d = |k: usize| (glam::Vec3::from(m.p[k]) - glam::Vec3::from(p)).length();
                    d(a).total_cmp(&d(b))
                })
                .unwrap();
            [m.uv0[i], m.uv1[i]]
        };
        let close = |got: [f32; 2], want: [f32; 2]| {
            (got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3
        };
        let cylinder = cylinder();
        for (p, n, want) in [
            (
                [0.0, 1.0, 0.5],
                [0.0, 0.0, 1.0],
                [[0.5002, 0.9994], [0.7005, 0.6347]],
            ),
            (
                [0.0, -1.0, -0.5],
                [0.0, 0.0, -1.0],
                [[0.5002, 0.0005], [0.2061, 0.0026]],
            ),
            (
                [0.5, -1.0, 0.0],
                [0.0, -1.0, 0.0],
                [[0.9963, 0.4999], [0.7241, 0.8274]],
            ),
            (
                [0.5, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [[0.0041, 0.4999], [0.0044, 0.8274]],
            ),
        ] {
            let got = uvs_at(&cylinder, p, n);
            assert!(
                close(got[0], want[0]) && close(got[1], want[1]),
                "{p:?}: {got:?}"
            );
        }
        let got = uvs_at(&capsule(), [0.0, 0.5, 0.5], [0.0, 0.0, 1.0]);
        assert!(close(got[0], [0.2495, 0.7463]), "capsule: {got:?}");
    }
}

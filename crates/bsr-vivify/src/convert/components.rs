use crate::Value;

pub(super) fn light(v: &Value, cookie: Option<usize>) -> crate::pack::Light {
    let c = v.get("m_Color");
    let f = |k: &str| c.and_then(|c| c.get(k)).map_or(1.0, |x| x.as_f64() as f32);
    let shadow_f = |k: &str, def: f32| {
        v.get("m_Shadows")
            .and_then(|s| s.get(k))
            .map_or(def, |x| x.as_f64() as f32)
    };
    crate::pack::Light {
        kind: v.int("m_Type"),
        enabled: v.get("m_Enabled").is_none_or(|x| x.as_i64() != 0),
        color: [f("r"), f("g"), f("b"), f("a")],
        intensity: v.get("m_Intensity").map_or(1.0, |x| x.as_f64() as f32),
        range: v.get("m_Range").map_or(10.0, |x| x.as_f64() as f32),
        spot_angle: v.get("m_SpotAngle").map_or(30.0, |x| x.as_f64() as f32),
        render_mode: v.int("m_RenderMode"),
        shadows: v.get("m_Shadows").map_or(0, |s| s.int("m_Type")),
        culling_mask: v
            .get("m_CullingMask")
            .map_or(u32::MAX, |m| m.int("m_Bits") as u32),
        // Unity's defaults when absent
        shadow_strength: shadow_f("m_Strength", 1.0),
        shadow_bias: shadow_f("m_Bias", 0.05),
        shadow_normal_bias: shadow_f("m_NormalBias", 0.4),
        shadow_near_plane: shadow_f("m_NearPlane", 0.2),
        shadow_custom_resolution: v.get("m_Shadows").map_or(-1, |s| {
            s.get("m_CustomResolution").map_or(-1, |x| x.as_i64())
        }),
        draw_halo: v.get("m_DrawHalo").is_some_and(|x| x.as_i64() != 0),
        area_size: {
            let a = v.get("m_AreaSize");
            let f = |k: &str| a.and_then(|a| a.get(k)).map_or(1.0, |x| x.as_f64() as f32);
            [f("x"), f("y")]
        },
        cookie,
        cookie_size: v.get("m_CookieSize").map_or(10.0, |x| x.as_f64() as f32),
    }
}

pub(super) fn camera(v: &Value, target: Option<usize>) -> crate::pack::Camera {
    let f = |k: &str, d: f32| v.get(k).map_or(d, |x| x.as_f64() as f32);
    let c = v.get("m_BackGroundColor");
    let cf = |k: &str| c.and_then(|c| c.get(k)).map_or(0.0, |x| x.as_f64() as f32);
    let r = v.get("m_NormalizedViewPortRect");
    let rf = |k: &str, d: f32| r.and_then(|r| r.get(k)).map_or(d, |x| x.as_f64() as f32);
    crate::pack::Camera {
        enabled: v.get("m_Enabled").is_none_or(|x| x.as_i64() != 0),
        target,
        clear: v.get("m_ClearFlags").map_or(1, |x| x.as_i64()),
        background: [cf("r"), cf("g"), cf("b"), cf("a")],
        culling_mask: v
            .get("m_CullingMask")
            .map_or(u32::MAX, |m| m.int("m_Bits") as u32),
        orthographic: v.get("orthographic").is_some_and(|x| x.as_i64() != 0),
        ortho_size: f("orthographic size", 5.0),
        fov: f("field of view", 60.0),
        near: f("near clip plane", 0.3),
        far: f("far clip plane", 1000.0),
        depth: f("m_Depth", 0.0),
        rect: [
            rf("x", 0.0),
            rf("y", 0.0),
            rf("width", 1.0),
            rf("height", 1.0),
        ],
        rendering_path: v.get("m_RenderingPath").map_or(-1, |x| x.as_i64()),
    }
}

pub(super) fn probe(v: &Value, custom: Option<usize>) -> crate::pack::ReflectionProbe {
    let f = |k: &str, d: f32| v.get(k).map_or(d, |x| x.as_f64() as f32);
    let v3 = |k: &str, d: [f32; 3]| v.get(k).map_or(d, |x| x.vec3());
    let c = v.get("m_BackGroundColor");
    let cf = |k: &str| c.and_then(|c| c.get(k)).map_or(0.0, |x| x.as_f64() as f32);
    let b = |k: &str, d: bool| v.get(k).map_or(d, |x| x.as_i64() != 0);
    crate::pack::ReflectionProbe {
        enabled: b("m_Enabled", true),
        mode: v.get("m_Mode").map_or(0, |x| x.as_i64()),
        refresh: v.get("m_RefreshMode").map_or(0, |x| x.as_i64()),
        time_slicing: v.get("m_TimeSlicingMode").map_or(0, |x| x.as_i64()),
        resolution: v
            .get("m_Resolution")
            .map_or(128, |x| x.as_i64().clamp(16, 2048) as u32),
        box_size: v3("m_BoxSize", [10.0; 3]),
        box_offset: v3("m_BoxOffset", [0.0; 3]),
        near: f("m_NearClip", 0.3),
        far: f("m_FarClip", 1000.0),
        clear: v.get("m_ClearFlags").map_or(1, |x| x.as_i64()),
        background: [cf("r"), cf("g"), cf("b"), cf("a")],
        culling_mask: v
            .get("m_CullingMask")
            .map_or(u32::MAX, |m| m.int("m_Bits") as u32),
        intensity: f("m_IntensityMultiplier", 1.0),
        blend_distance: f("m_BlendDistance", 1.0),
        hdr: b("m_HDR", true),
        box_projection: b("m_BoxProjection", false),
        importance: v.get("m_Importance").map_or(1, |x| x.as_i64()),
        custom,
    }
}

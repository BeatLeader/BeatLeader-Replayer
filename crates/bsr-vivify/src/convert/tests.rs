use super::builder::forward_adds;
use super::casters::{builtin_fallback_casts, BUILTIN_CASTER_WGSL};
use super::components::{camera, probe};
use super::materials::stencil_state;
use super::textures::render_texture;
use crate::pack::TextureFormat;
use crate::Value;

fn sv(val: f64, name: &str) -> Value {
    Value::Obj(vec![
        ("val".into(), Value::Float(val)),
        ("name".into(), Value::Str(name.into())),
    ])
}

fn op(comp: Value) -> Value {
    Value::Obj(vec![
        ("pass".into(), sv(0.0, "_SOp")),
        ("fail".into(), sv(0.0, "<noninit>")),
        ("zFail".into(), sv(0.0, "<noninit>")),
        ("comp".into(), comp),
    ])
}

fn obj(f: &[(&str, Value)]) -> Value {
    Value::Obj(f.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

#[test]
fn stencil_from_the_generic_op() {
    let unset = op(sv(8.0, "<noninit>"));
    let state = Value::Obj(vec![
        ("stencilOp".into(), op(sv(0.0, "_SComp"))),
        ("stencilOpFront".into(), unset.clone()),
        ("stencilOpBack".into(), unset),
        ("stencilReadMask".into(), sv(255.0, "<noninit>")),
        ("stencilWriteMask".into(), sv(255.0, "<noninit>")),
        ("stencilRef".into(), sv(0.0, "_SRef")),
    ]);
    let floats = vec![
        ("_SComp".to_string(), 6.0),
        ("_SOp".to_string(), 0.0),
        ("_SRef".to_string(), 45.0),
    ];
    let s = stencil_state(&state, &floats).expect("a stencil test");
    assert_eq!(
        (s.reference, s.front, s.back),
        (45, [6, 0, 0, 0], [6, 0, 0, 0])
    );
    assert!(stencil_state(&state, &[("_SComp".into(), 0.0)]).is_none());
}

#[test]
fn render_texture_asset() {
    let o = obj;
    let rt = o(&[
        ("m_Name", Value::Str("VideoTexture".into())),
        ("m_Width", Value::Int(1280)),
        ("m_Height", Value::Int(720)),
        ("m_AntiAliasing", Value::Int(1)),
        ("m_DepthFormat", Value::Int(2)),
        ("m_ColorFormat", Value::Int(8)),
        ("m_SRGB", Value::Bool(false)),
        (
            "m_TextureSettings",
            o(&[
                ("m_FilterMode", Value::Int(1)),
                ("m_Aniso", Value::Int(0)),
                ("m_WrapU", Value::Int(1)),
                ("m_WrapV", Value::Int(1)),
            ]),
        ),
    ]);
    let (t, note) = render_texture(&rt);
    assert!(note.is_none());
    assert_eq!(
        (
            t.name.as_str(),
            t.width,
            t.height,
            t.format,
            t.srgb,
            t.filter,
            t.wrap_u,
            t.levels.len()
        ),
        (
            "VideoTexture",
            1280,
            720,
            TextureFormat::Rgba8,
            false,
            1,
            1,
            0
        )
    );
    let r = t.render_target.unwrap();
    assert_eq!((r.color_format, r.depth_bits, r.samples), (8, 24, 1));
    let depth = |fields: &[(&str, Value)]| {
        render_texture(&o(fields))
            .0
            .render_target
            .unwrap()
            .depth_bits
    };
    assert_eq!(
        depth(&[
            ("m_ColorFormat", Value::Int(0)),
            ("m_DepthStencilFormat", Value::Int(90))
        ]),
        16
    );
    assert_eq!(
        depth(&[
            ("m_ColorFormat", Value::Int(8)),
            ("m_DepthStencilFormat", Value::Int(92))
        ]),
        24
    );
    assert_eq!(
        depth(&[
            ("m_ColorFormat", Value::Int(8)),
            ("m_DepthStencilFormat", Value::Int(94))
        ]),
        32
    );
    assert_eq!(
        depth(&[
            ("m_ColorFormat", Value::Int(8)),
            ("m_DepthStencilFormat", Value::Int(0))
        ]),
        0
    );
    assert_eq!(
        depth(&[
            ("m_ColorFormat", Value::Int(8)),
            ("m_DepthFormat", Value::Int(0)),
            ("m_DepthStencilFormat", Value::Int(92))
        ]),
        0
    );
    let (_, note) = render_texture(&o(&[("m_ColorFormat", Value::Int(74))]));
    assert!(note.is_some_and(|n| n.contains("74")));
    let (t, note) = render_texture(&o(&[("m_ColorFormat", Value::Int(52))]));
    assert!(t.format == TextureFormat::Rgba16f && note.is_some_and(|n| n.contains("52")));
    assert_eq!(
        camera(&o(&[("m_RenderingPath", Value::Int(0))]), None).rendering_path,
        0
    );
    assert_eq!(camera(&o(&[]), None).rendering_path, -1);
}

#[test]
fn camera_component() {
    let o = obj;
    let cam = o(&[
        ("m_Enabled", Value::Int(1)),
        ("m_ClearFlags", Value::Int(3)),
        (
            "m_BackGroundColor",
            o(&[
                ("r", Value::Float(0.2)),
                ("g", Value::Float(0.4)),
                ("b", Value::Float(0.6)),
                ("a", Value::Float(0.0)),
            ]),
        ),
        (
            "m_NormalizedViewPortRect",
            o(&[
                ("x", Value::Float(0.0)),
                ("y", Value::Float(0.25)),
                ("width", Value::Float(1.0)),
                ("height", Value::Float(0.5)),
            ]),
        ),
        ("near clip plane", Value::Float(0.5)),
        ("far clip plane", Value::Float(120.0)),
        ("field of view", Value::Float(40.0)),
        ("orthographic", Value::Bool(true)),
        ("orthographic size", Value::Float(25.0)),
        ("m_Depth", Value::Float(-1000.0)),
        ("m_CullingMask", o(&[("m_Bits", Value::Int(4294934519))])),
    ]);
    let c = camera(&cam, Some(3));
    assert_eq!(
        (c.enabled, c.target, c.clear, c.culling_mask, c.orthographic),
        (true, Some(3), 3, 0xffff_7ff7, true)
    );
    assert_eq!(
        (c.ortho_size, c.fov, c.near, c.far, c.depth),
        (25.0, 40.0, 0.5, 120.0, -1000.0)
    );
    assert_eq!(
        (c.background, c.rect),
        ([0.2, 0.4, 0.6, 0.0], [0.0, 0.25, 1.0, 0.5])
    );
    let d = camera(&o(&[]), None);
    assert_eq!(
        (
            d.enabled,
            d.clear,
            d.culling_mask,
            d.orthographic,
            d.fov,
            d.near,
            d.far,
            d.rect
        ),
        (
            true,
            1,
            u32::MAX,
            false,
            60.0,
            0.3,
            1000.0,
            [0.0, 0.0, 1.0, 1.0]
        )
    );
}

#[test]
fn probe_component() {
    let o = obj;
    let v3 = |x: f64, y: f64, z: f64| {
        o(&[
            ("x", Value::Float(x)),
            ("y", Value::Float(y)),
            ("z", Value::Float(z)),
        ])
    };
    let p = o(&[
        ("m_Enabled", Value::Int(1)),
        ("m_Mode", Value::Int(1)),
        ("m_RefreshMode", Value::Int(1)),
        ("m_TimeSlicingMode", Value::Int(2)),
        ("m_Resolution", Value::Int(256)),
        ("m_BoxSize", v3(500.0, 500.0, 500.0)),
        ("m_BoxOffset", v3(0.0, 1.0, 0.0)),
        ("m_NearClip", Value::Float(0.3)),
        ("m_FarClip", Value::Float(5000.0)),
        ("m_ClearFlags", Value::Int(1)),
        (
            "m_BackGroundColor",
            o(&[
                ("r", Value::Float(0.25)),
                ("g", Value::Float(0.5)),
                ("b", Value::Float(0.75)),
                ("a", Value::Float(0.0)),
            ]),
        ),
        ("m_CullingMask", o(&[("m_Bits", Value::Int(536887296))])),
        ("m_IntensityMultiplier", Value::Float(1.0)),
        ("m_HDR", Value::Bool(true)),
        ("m_BoxProjection", Value::Bool(false)),
        ("m_Importance", Value::Int(32767)),
    ]);
    let g = probe(&p, None);
    assert_eq!(
        (
            g.enabled,
            g.mode,
            g.refresh,
            g.time_slicing,
            g.resolution,
            g.clear,
            g.culling_mask
        ),
        (true, 1, 1, 2, 256, 1, (1 << 14) | (1 << 29))
    );
    assert_eq!(
        (
            g.box_size,
            g.box_offset,
            g.near,
            g.far,
            g.intensity,
            g.hdr,
            g.box_projection,
            g.importance
        ),
        (
            [500.0; 3],
            [0.0, 1.0, 0.0],
            0.3,
            5000.0,
            1.0,
            true,
            false,
            32767
        )
    );
    assert_eq!((g.background, g.custom), ([0.25, 0.5, 0.75, 0.0], None));
    let c = probe(&o(&[("m_Mode", Value::Int(2))]), Some(7));
    assert_eq!(
        (
            c.mode,
            c.custom,
            c.resolution,
            c.culling_mask,
            c.hdr,
            c.clear
        ),
        (2, Some(7), 128, u32::MAX, true, 1)
    );
}

#[test]
fn builtin_caster_validates() {
    let (vs, fs) = BUILTIN_CASTER_WGSL.split_once("// fragment\n").unwrap();
    crate::shader::dxbc::validate(vs).unwrap();
    crate::shader::dxbc::validate(fs).unwrap();
    assert!(
        builtin_fallback_casts("Diffuse")
            && builtin_fallback_casts("VertexLit")
            && builtin_fallback_casts("Legacy Shaders/Diffuse")
            && builtin_fallback_casts("Standard")
    );
    assert!(
        !builtin_fallback_casts("")
            && !builtin_fallback_casts("Transparent/Diffuse")
            && !builtin_fallback_casts("Legacy Shaders/Transparent/VertexLit")
            && !builtin_fallback_casts("TextMeshPro/Mobile/Distance Field")
    );
}

fn light(kind: i64, render_mode: i64, shadows: i64, cookie: i64) -> Value {
    obj(&[
        ("m_Type", Value::Int(kind)),
        ("m_RenderMode", Value::Int(render_mode)),
        ("m_Shadows", obj(&[("m_Type", Value::Int(shadows))])),
        (
            "m_Cookie",
            obj(&[
                ("m_FileID", Value::Int(0)),
                ("m_PathID", Value::Int(cookie)),
            ]),
        ),
    ])
}

#[test]
fn forward_adds_follow_the_lights() {
    use crate::pack::{AddLight::*, AddShadow::*};
    let lights = [light(0, 1, 2, 0), light(2, 0, 1, 0), light(1, 0, 1, 0)];
    assert_eq!(
        forward_adds(&lights, false, false),
        vec![(Spot, None), (Spot, Hard)]
    );
    assert_eq!(
        forward_adds(&lights, false, true),
        vec![(Spot, None), (Spot, Hard), (Spot, Soft)]
    );
    assert_eq!(
        forward_adds(&lights, true, false),
        vec![(Point, None), (Point, Hard), (Spot, None), (Spot, Hard)]
    );
    let lights = [light(1, 0, 1, 0), light(1, 1, 0, 7), light(1, 2, 0, 0)];
    assert_eq!(
        forward_adds(&lights, false, false),
        vec![(DirectionalCookie, None)]
    );
    assert_eq!(
        forward_adds(&lights, true, false),
        vec![(Directional, None), (DirectionalCookie, None)]
    );
    assert!(forward_adds(&lights[..1], true, false).is_empty());
}

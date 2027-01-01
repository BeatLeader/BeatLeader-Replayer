use super::*;

#[derive(Clone, Debug)]
pub(in crate::vivify) struct MemberPlan {
    pub(in crate::vivify) offset: u32,
    pub(in crate::vivify) kind: char,
    pub(super) comps: u8,
    pub(in crate::vivify) count: u32,
    pub(in crate::vivify) stride: u32,
    pub(in crate::vivify) write: Write,
    pub(in crate::vivify) src: ValueSource,
}

#[derive(Clone, Debug)]
pub(in crate::vivify) struct MatSlot {
    pub(in crate::vivify) name: String,
    pub(in crate::vivify) offset: u32,
    pub(in crate::vivify) kind: char,
    pub(super) comps: u8,
    pub(in crate::vivify) count: u32,
    pub(in crate::vivify) stride: u32,
    pub(in crate::vivify) event: Option<u16>,
    pub(in crate::vivify) base: Option<[f32; 4]>,
    pub(super) global: Option<u16>,
    pub(super) fallback: Option<[f32; 4]>,
    pub(in crate::vivify) hdr: bool,
}

impl MatSlot {
    pub(super) fn dynamic(&self) -> bool {
        self.event.is_some() || (self.base.is_none() && self.global.is_some())
    }

    pub(in crate::vivify) fn value(&self, dynamic_values: &[Option<[f32; 4]>]) -> Option<[f32; 4]> {
        self.event
            .and_then(|k| dynamic_values[k as usize])
            .or(self.base)
            .or_else(|| self.global.and_then(|k| dynamic_values[k as usize]))
            .or(self.fallback)
    }
}

#[derive(Clone, Debug, Default)]
pub(in crate::vivify) struct BlockPlan {
    pub(in crate::vivify) size: usize,
    pub(super) template: Vec<u8>,
    pub(in crate::vivify) members: Vec<MemberPlan>,
    pub(in crate::vivify) slots: Vec<MatSlot>,
    pub(super) by_name: Vec<(String, u16)>,
    pub(in crate::vivify) shared: bool,
}

pub(in crate::vivify) fn write_values(out: &mut [u8], at: usize, v: &[f32], kind: char) {
    for (k, x) in v.iter().enumerate() {
        let o = at + 4 * k;
        if o + 4 > out.len() {
            break;
        }
        let bytes = match kind {
            'i' => (*x as i32).to_le_bytes(),
            'u' => (*x as u32).to_le_bytes(),
            _ => x.to_le_bytes(),
        };
        out[o..o + 4].copy_from_slice(&bytes);
    }
}

pub(in crate::vivify) fn write_member(
    out: &mut [u8],
    offset: u32,
    count: u32,
    stride: u32,
    comps: u8,
    kind: char,
    v: &[f32; 4],
) {
    let c = (comps as usize).clamp(1, 4);
    let stride = if stride > 0 { stride as usize } else { 16 };
    for e in 0..count.max(1) as usize {
        write_values(out, offset as usize + e * stride, &v[..c], kind);
    }
}

fn vector_value(
    src: ValueSource,
    inp: &FrameInputs,
    d3d: bool,
    size: [u32; 2],
    object: Mat4,
    l: &Lighting,
) -> [f32; 4] {
    let st = inp.shader_time;
    let (w, h) = (size[0] as f32, size[1] as f32);
    let (n, f) = (inp.near, inp.far);
    match src {
        ValueSource::Time => [st / 20.0, st, 2.0 * st, 3.0 * st],
        ValueSource::SinTime => [
            (st / 8.0).sin(),
            (st / 4.0).sin(),
            (st / 2.0).sin(),
            st.sin(),
        ],
        ValueSource::CosTime => [
            (st / 8.0).cos(),
            (st / 4.0).cos(),
            (st / 2.0).cos(),
            st.cos(),
        ],
        ValueSource::TimeParameters => [st, st.sin(), st.cos(), 0.0],
        ValueSource::DeltaTime => [
            inp.dt,
            1.0 / inp.dt.max(1e-4),
            inp.dt,
            1.0 / inp.dt.max(1e-4),
        ],
        ValueSource::CameraPos => [inp.eye.x, inp.eye.y, inp.eye.z, 0.0],
        // x = -1: the projection is flipped (a render texture on D3D)
        ValueSource::ProjectionParams => [if d3d { -1.0 } else { 1.0 }, n, f, 1.0 / f],
        ValueSource::ScreenParams => [w, h, 1.0 + 1.0 / w, 1.0 + 1.0 / h],
        ValueSource::ScreenTexel => [1.0 / w, 1.0 / h, w, h],
        // OpenGL's depth / D3D's reversed depth (UNITY_REVERSED_Z)
        ValueSource::ZBufferParams if d3d => [-1.0 + f / n, 1.0, (-1.0 + f / n) / f, 1.0 / f],
        ValueSource::ZBufferParams => [1.0 - f / n, f / n, (1.0 - f / n) / f, (f / n) / f],
        ValueSource::Zero => [0.0; 4],
        ValueSource::One => [1.0; 4],
        ValueSource::OcclusionSelector => [1.0, 0.0, 0.0, 0.0],
        ValueSource::WorldTransform => [
            0.0,
            0.0,
            0.0,
            if object.determinant() < 0.0 {
                -1.0
            } else {
                1.0
            },
        ],
        ValueSource::LodFade | ValueSource::SpecHdr | ValueSource::StereoScaleOffset => {
            [1.0, 1.0, 0.0, 0.0]
        }
        ValueSource::LightColor => l.light.map_or([0.0; 4], |l| l.1),
        ValueSource::LightPos => l.light.map_or([0.0; 4], |l| l.0),
        ValueSource::AmbientSky => l.ambient.sky,
        ValueSource::AmbientEquator => l.ambient.equator,
        ValueSource::AmbientGround => l.ambient.ground,
        ValueSource::FogColor => l.fog.color,
        ValueSource::FogParams => l.fog.params,
        ValueSource::FogStart => [l.fog.start; 4],
        ValueSource::FogEnd => [l.fog.end; 4],
        ValueSource::FogDensity => [l.fog.density; 4],
        ValueSource::Sh(k) => l.ambient.sh[k as usize],
        ValueSource::NamedTexel(i) => l.named.get(i as usize).copied().unwrap_or([0.0; 4]),
        ValueSource::Vertex4(k) => match k {
            0 => l.vertex.x,
            1 => l.vertex.y,
            2 => l.vertex.z,
            _ => l.vertex.atten,
        },
        ValueSource::RenderingLayer => [1.0, 0.0, 0.0, 0.0],
        ValueSource::Shadow(k) => l.shadow[k as usize],
        ValueSource::OrthoParams => inp.ortho,
        ValueSource::BloomFog(g) => l.bloom_fog.uniform(g),
        _ => [0.0; 4],
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::vivify) fn fill_plan(
    plan: &BlockPlan,
    out: &mut [u8],
    fv: &FrameValues,
    inp: &FrameInputs,
    d3d: bool,
    size: [u32; 2],
    object: Mat4,
    object_inv: &mut Option<Mat4>,
    l: &Lighting,
    dynamic_values: &[Option<[f32; 4]>],
    overrides: &[&Override],
    spec: &SpecBoxes,
) {
    out[..plan.template.len()].copy_from_slice(&plan.template);
    let c = d3d as usize;
    for m in &plan.members {
        match m.write {
            Write::Columns | Write::Matrix => {
                let mm = match m.src {
                    ValueSource::Object => object,
                    ValueSource::ObjectInv => *object_inv.get_or_insert_with(|| object.inverse()),
                    ValueSource::View => fv.view,
                    ValueSource::ViewInv => fv.view_inv,
                    ValueSource::ViewProj => fv.vp[c],
                    ValueSource::ViewProjInv => fv.vp_inv[c],
                    ValueSource::Proj => fv.proj[c],
                    ValueSource::ProjInv => fv.proj_inv[c],
                    ValueSource::CamProj => fv.cam_proj,
                    ValueSource::CamProjInv => fv.cam_proj_inv,
                    ValueSource::CamView => fv.cam_view,
                    ValueSource::CamViewInv => fv.cam_view_inv,
                    ValueSource::ModelView => fv.view * object,
                    ValueSource::ModelViewProj => fv.vp[c] * object,
                    ValueSource::WorldToLight => l.world_to_light,
                    ValueSource::WorldToShadow => l.world_to_shadow,
                    _ => continue,
                };
                let cols = mm.to_cols_array();
                if matches!(m.write, Write::Columns) {
                    let stride = if m.stride > 0 { m.stride as usize } else { 16 };
                    for e in 0..m.count.max(1) as usize {
                        let col = e % 4;
                        write_values(
                            out,
                            m.offset as usize + e * stride,
                            &cols[col * 4..col * 4 + 4],
                            m.kind,
                        );
                    }
                } else {
                    let stride = if m.stride > 0 { m.stride as usize } else { 64 };
                    for e in 0..m.count.max(1) as usize {
                        write_values(out, m.offset as usize + e * stride, &cols, m.kind);
                    }
                }
            }
            // unity_LightColor[8]: the vertex lights' colours in its first four
            Write::Vector
                if matches!(m.src, ValueSource::LightColors | ValueSource::ShadowOffsets) =>
            {
                let stride = if m.stride > 0 { m.stride as usize } else { 16 };
                let list = match m.src {
                    ValueSource::LightColors => &l.vertex.colors,
                    _ => &l.shadow_offsets,
                };
                for e in 0..m.count.max(1) as usize {
                    let v = list.get(e).copied().unwrap_or([0.0; 4]);
                    write_values(
                        out,
                        m.offset as usize + e * stride,
                        &v[..(m.comps as usize).clamp(1, 4)],
                        m.kind,
                    );
                }
            }
            Write::Vector if matches!(m.src, ValueSource::SpecBox(_)) => {
                let ValueSource::SpecBox(k) = m.src else {
                    continue;
                };
                write_member(
                    out,
                    m.offset,
                    m.count,
                    m.stride,
                    m.comps,
                    m.kind,
                    &spec[k as usize],
                );
            }
            Write::Vector => {
                let v = vector_value(m.src, inp, d3d, size, object, l);
                write_member(out, m.offset, m.count, m.stride, m.comps, m.kind, &v);
            }
        }
    }
    for s in plan.slots.iter().filter(|s| s.dynamic()) {
        if let Some(v) = s.value(dynamic_values) {
            write_member(out, s.offset, s.count, s.stride, s.comps, s.kind, &v);
        }
    }
    let lin = |c: [f32; 4]| {
        [
            crate::env::gamma_to_linear(c[0]),
            crate::env::gamma_to_linear(c[1]),
            crate::env::gamma_to_linear(c[2]),
            c[3],
        ]
    };
    for (i, o) in overrides.iter().enumerate() {
        if overrides[..i].iter().any(|p| p.0 == o.0) {
            continue;
        }
        let Ok(k) = plan
            .by_name
            .binary_search_by(|(n, _)| n.as_str().cmp(o.0.as_str()))
        else {
            continue;
        };
        let s = &plan.slots[plan.by_name[k].1 as usize];
        // an animated colour is converted gamma -> linear like Material.SetColor, [HDR] or not
        // (serialized [HDR] material values stay linear as stored)
        let v = if o.3 && ANIM_COLOR_AB.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            lin(o.1)
        } else {
            o.1
        };
        let mut val = s.value(dynamic_values).unwrap_or([0.0; 4]);
        for (c, x) in val.iter_mut().enumerate() {
            if o.2 & (1 << c) != 0 {
                *x = v[c];
            }
        }
        write_member(out, s.offset, s.count, s.stride, s.comps, s.kind, &val);
    }
}

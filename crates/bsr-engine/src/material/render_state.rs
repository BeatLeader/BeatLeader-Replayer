use super::*;

/// A destination-independent blend is drawn with blending off and its alpha folded in the shader:
/// same values, but D3D12 4x MSAA with blending on stored run-to-run varying values at overlapping
/// fragments (NVIDIA).
pub fn gpu_blend(
    family: Family,
    state: &RenderState,
) -> (Option<wgpu::BlendState>, Option<&'static str>) {
    use wgpu::{BlendFactor as B, BlendOperation as O};
    let Some(b) = state.blend else {
        return (None, None);
    };
    let dst_free = b.color.dst_factor == B::Zero
        && b.alpha.dst_factor == B::Zero
        && b.color.operation == O::Add
        && b.alpha.operation == O::Add;
    if !dst_free || b.color.src_factor != B::One || !family.folds_blend() {
        return (Some(b), None);
    }
    match b.alpha.src_factor {
        B::Zero => (None, Some("BLEND_FOLD_A0")),
        B::SrcAlpha => (None, Some("BLEND_FOLD_A2")),
        B::One => (None, None),
        _ => (Some(b), None),
    }
}

/// UnityEngine.Rendering.BlendMode
pub(super) fn blend_factor(v: i64) -> Option<wgpu::BlendFactor> {
    use wgpu::BlendFactor as B;
    Some(match v {
        0 => B::Zero,
        1 => B::One,
        2 => B::Dst,
        3 => B::Src,
        4 => B::OneMinusDst,
        5 => B::SrcAlpha,
        6 => B::OneMinusSrc,
        7 => B::DstAlpha,
        8 => B::OneMinusDstAlpha,
        9 => B::SrcAlphaSaturated,
        10 => B::OneMinusSrcAlpha,
        _ => return None,
    })
}

/// UnityEngine.Rendering.BlendOp (the classic ops).
pub(super) fn blend_op(v: i64) -> wgpu::BlendOperation {
    use wgpu::BlendOperation as O;
    match v {
        1 => O::Subtract,
        2 => O::ReverseSubtract,
        3 => O::Min,
        4 => O::Max,
        _ => O::Add,
    }
}

/// Unity flips the depth CompareFunction on reversed-Z platforms (D3D11).
pub(super) fn depth_compare(v: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction as C;
    match v {
        1 => C::Never,
        2 => C::Greater,
        3 => C::Equal,
        4 => C::GreaterEqual,
        5 => C::Less,
        6 => C::NotEqual,
        7 => C::LessEqual,
        // 0 Disabled, 8 Always
        _ => C::Always,
    }
}

/// Not reversed; Disabled = Always.
pub(super) fn stencil_compare(v: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction as C;
    match v {
        1 => C::Never,
        2 => C::Less,
        3 => C::Equal,
        4 => C::LessEqual,
        5 => C::Greater,
        6 => C::NotEqual,
        7 => C::GreaterEqual,
        _ => C::Always,
    }
}

/// UnityEngine.Rendering.StencilOp.
pub(super) fn stencil_op(v: i64) -> wgpu::StencilOperation {
    use wgpu::StencilOperation as S;
    match v {
        1 => S::Zero,
        2 => S::Replace,
        3 => S::IncrementClamp,
        4 => S::DecrementClamp,
        5 => S::Invert,
        6 => S::IncrementWrap,
        7 => S::DecrementWrap,
        _ => S::Keep,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stencil {
    pub reference: u32,
    pub read_mask: u32,
    pub write_mask: u32,
    pub compare: wgpu::CompareFunction,
    pub pass: wgpu::StencilOperation,
    pub fail: wgpu::StencilOperation,
    pub depth_fail: wgpu::StencilOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderState {
    pub blend: Option<wgpu::BlendState>,
    pub depth_write: bool,
    pub depth_compare: wgpu::CompareFunction,
    pub cull: Option<wgpu::Face>,
    pub stencil: Option<Stencil>,
    /// ColorMask 0 (SetDepthOnly, SimpleStencil).
    pub color_write: bool,
}

#[derive(Clone, Copy)]
pub enum V {
    C(i64),
    P(&'static str, i64),
}

/// A ShaderLab pass state; -1 alpha factors repeat the color ones.
pub struct PassState {
    pub src: V,
    pub dst: V,
    pub src_a: V,
    pub dst_a: V,
    pub op: V,
    pub zwrite: V,
    pub ztest: V,
    pub cull: V,
    pub color_write: bool,
}

impl RenderState {
    /// The ShaderLab defaults.
    pub const OPAQUE: RenderState = RenderState {
        blend: None,
        depth_write: true,
        depth_compare: wgpu::CompareFunction::GreaterEqual,
        cull: Some(wgpu::Face::Back),
        stencil: None,
        color_write: true,
    };

    /// Unity reverses a mirrored transform's winding: the other side is culled.
    pub fn winding_flipped(self) -> RenderState {
        let cull = match self.cull {
            Some(wgpu::Face::Back) => Some(wgpu::Face::Front),
            Some(wgpu::Face::Front) => Some(wgpu::Face::Back),
            None => None,
        };
        RenderState { cull, ..self }
    }

    pub fn additive(op: wgpu::BlendOperation) -> RenderState {
        let c = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: op,
        };
        RenderState {
            blend: Some(wgpu::BlendState { color: c, alpha: c }),
            depth_write: false,
            depth_compare: wgpu::CompareFunction::Always,
            cull: None,
            stencil: None,
            color_write: true,
        }
    }

    pub fn from_entry(entry: &Value, s: &PassState) -> RenderState {
        let p = &entry["params"];
        let val = |v: V| match v {
            V::C(c) => c,
            V::P(name, d) => p[name].as_f64().map_or(d, |x| x.round() as i64),
        };
        let mut r = RenderState::OPAQUE;
        r.color_write = s.color_write;
        let src = val(s.src);
        let dst = val(s.dst);
        let src_a = match val(s.src_a) {
            -1 => src,
            v => v,
        };
        let dst_a = match val(s.dst_a) {
            -1 => dst,
            v => v,
        };
        let op = blend_op(val(s.op));
        if let (Some(sf), Some(df), Some(saf), Some(daf)) = (
            blend_factor(src),
            blend_factor(dst),
            blend_factor(src_a),
            blend_factor(dst_a),
        ) {
            let identity =
                src == 1 && dst == 0 && src_a == 1 && dst_a == 0 && op == wgpu::BlendOperation::Add;
            if !identity {
                // Min / Max ignore the factors (WebGPU requires them One)
                let minmax = matches!(op, wgpu::BlendOperation::Min | wgpu::BlendOperation::Max);
                let one = wgpu::BlendFactor::One;
                r.blend = Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: if minmax { one } else { sf },
                        dst_factor: if minmax { one } else { df },
                        operation: op,
                    },
                    alpha: wgpu::BlendComponent {
                        src_factor: if minmax { one } else { saf },
                        dst_factor: if minmax { one } else { daf },
                        operation: op,
                    },
                });
            }
        }
        r.depth_write = val(s.zwrite) != 0;
        r.depth_compare = depth_compare(val(s.ztest));
        r.cull = match val(s.cull) {
            0 => None,
            1 => Some(wgpu::Face::Front),
            _ => Some(wgpu::Face::Back),
        };
        let st = &entry["stencil"];
        if st.is_object() {
            let g = |k: &str, d: i64| st[k].as_i64().unwrap_or(d);
            r.stencil = Some(Stencil {
                reference: g("ref", 0) as u32,
                read_mask: g("readMask", 255) as u32,
                write_mask: g("writeMask", 255) as u32,
                compare: stencil_compare(g("comp", 8)),
                pass: stencil_op(g("pass", 0)),
                fail: stencil_op(g("fail", 0)),
                depth_fail: stencil_op(g("zFail", 0)),
            });
        }
        r
    }

    pub fn blended(&self) -> bool {
        self.blend.is_some()
    }
}

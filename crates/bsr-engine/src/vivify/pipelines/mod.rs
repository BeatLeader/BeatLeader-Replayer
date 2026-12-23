use super::*;

mod background;
mod create;
mod first_use;
mod programs;
#[cfg(test)]
mod tests;

pub(super) use background::{Background, PipelineEvents};
pub(super) use first_use::BEFORE_START;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum TargetKind {
    Main,
    Blit(wgpu::TextureFormat),
    Depth,
    /// a prefab camera's RenderTexture, GL-oriented (rows bottom-up)
    Camera(wgpu::TextureFormat, Option<wgpu::TextureFormat>),
    CameraDepth(wgpu::TextureFormat),
    /// the faces are sampled as D3D / WebGPU cubemaps
    Probe(wgpu::TextureFormat),
    Shadow,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct PipeKey {
    pub(super) program: usize,
    pub(super) state: [i64; STATE_KEY],
    pub(super) target: TargetKind,
    pub(super) samples: u32,
}

/// [`state_key`]'s length: blend (6), color mask, ZWrite, ZTest, cull, offset (2), stencil (on,
/// ref, read / write mask, front / back (comp, pass, fail, zFail)).
pub(super) const STATE_KEY: usize = 24;

fn unity_blend(f: i64) -> wgpu::BlendFactor {
    use wgpu::BlendFactor::*;
    match f {
        0 => Zero,
        1 => One,
        2 => Dst,
        3 => Src,
        4 => OneMinusDst,
        5 => SrcAlpha,
        6 => OneMinusSrc,
        7 => DstAlpha,
        8 => OneMinusDstAlpha,
        9 => SrcAlphaSaturated,
        10 => OneMinusSrcAlpha,
        _ => One,
    }
}

fn unity_op(o: i64) -> wgpu::BlendOperation {
    use wgpu::BlendOperation::*;
    match o {
        1 => Subtract,
        2 => ReverseSubtract,
        3 => Min,
        4 => Max,
        _ => Add,
    }
}

pub(super) fn blend_component(src: i64, dst: i64, op: i64) -> wgpu::BlendComponent {
    let operation = unity_op(op);
    // WebGPU: min / max take factors one
    let (s, d) = if matches!(
        operation,
        wgpu::BlendOperation::Min | wgpu::BlendOperation::Max
    ) {
        (wgpu::BlendFactor::One, wgpu::BlendFactor::One)
    } else {
        (unity_blend(src), unity_blend(dst))
    };
    wgpu::BlendComponent {
        src_factor: s,
        dst_factor: d,
        operation,
    }
}

/// Unity's ZTest through this engine's reversed Z (as Unity flips it on D3D11).
pub(super) fn ztest(z: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction::*;
    match z {
        1 => Never,
        2 => Greater,
        3 => Equal,
        4 => GreaterEqual,
        5 => Less,
        6 => NotEqual,
        7 => LessEqual,
        _ => Always,
    }
}

pub(super) fn color_writes(mask: i64) -> wgpu::ColorWrites {
    // Unity ColorWriteMask: A 1, B 2, G 4, R 8
    let mask = mask.clamp(0, 15);
    let mut w = wgpu::ColorWrites::empty();
    if mask & 8 != 0 {
        w |= wgpu::ColorWrites::RED;
    }
    if mask & 4 != 0 {
        w |= wgpu::ColorWrites::GREEN;
    }
    if mask & 2 != 0 {
        w |= wgpu::ColorWrites::BLUE;
    }
    if mask & 1 != 0 {
        w |= wgpu::ColorWrites::ALPHA;
    }
    w
}

pub(super) fn state_key(s: &RenderStateDesc) -> [i64; STATE_KEY] {
    let b = s.blend.unwrap_or([-1; 6]);
    let mut k = [0i64; STATE_KEY];
    k[..12].copy_from_slice(&[
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        s.color_mask,
        s.zwrite as i64,
        s.ztest,
        s.cull,
        s.offset.0.to_bits() as i64,
        s.offset.1.to_bits() as i64,
    ]);
    if let Some(st) = &s.stencil {
        k[12] = 1;
        k[13] = st.reference;
        k[14] = st.read_mask;
        k[15] = st.write_mask;
        k[16..20].copy_from_slice(&st.front);
        k[20..24].copy_from_slice(&st.back);
    }
    k
}

/// Unity CompareFunction as a stencil test (not flipped: the reversed Z only concerns depth).
fn stencil_compare(c: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction::*;
    match c {
        1 => Never,
        2 => Less,
        3 => Equal,
        4 => LessEqual,
        5 => Greater,
        6 => NotEqual,
        7 => GreaterEqual,
        _ => Always,
    }
}

fn stencil_op(o: i64) -> wgpu::StencilOperation {
    use wgpu::StencilOperation::*;
    match o {
        1 => Zero,
        2 => Replace,
        3 => IncrementClamp,
        4 => DecrementClamp,
        5 => Invert,
        6 => IncrementWrap,
        7 => DecrementWrap,
        _ => Keep,
    }
}

pub(super) fn stencil_face(f: &[i64]) -> wgpu::StencilFaceState {
    wgpu::StencilFaceState {
        compare: stencil_compare(f[0]),
        pass_op: stencil_op(f[1]),
        fail_op: stencil_op(f[2]),
        depth_fail_op: stencil_op(f[3]),
    }
}

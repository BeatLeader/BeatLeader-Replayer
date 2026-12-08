use super::*;

pub const SIMPLE_LIT_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 0),
    src_a: V::P("_BlendSrcFactorA", -1),
    dst_a: V::P("_BlendDstFactorA", -1),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 1),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_Cull", 2),
    color_write: true,
};

pub const CUSTOM_PARTICLES_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::P("_CustomZWrite", 0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

pub const FAKE_GLOW_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::C(0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::C(0),
    color_write: true,
};

pub const MIRROR_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

pub const SET_DEPTH_ONLY_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 0),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: false,
};

pub const SIMPLE_STENCIL_STATE: PassState = PassState {
    src: V::C(0),
    dst: V::C(1),
    src_a: V::C(0),
    dst_a: V::C(1),
    op: V::C(0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::P("_Cull", 2),
    color_write: false,
};

pub const SPECTROGRAM_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

pub const WATER_LIT_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 0),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 0),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 1),
    ztest: V::C(4),
    cull: V::P("_Cull", 2),
    color_write: true,
};

pub const CLOUDS_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 5),
    dst: V::P("_BlendDstFactor", 10),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 0),
    ztest: V::C(4),
    cull: V::P("_Cull", 0),
    color_write: true,
};

pub const RAIN_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

pub const TRANSPARENT_NEON_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 1),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::P("_CullMode", 2),
    color_write: true,
};

pub const OPAQUE_NEON_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

pub const SPRITE3_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 1),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

pub const CLOUDS_OPAQUE_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(-1),
    dst_a: V::C(-1),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::P("_Cull", 0),
    color_write: true,
};

pub const LIGHTNING_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 0),
    dst: V::P("_BlendDstFactor", 0),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 10),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

pub const UNLIT_SPECTROGRAM_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 10),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 10),
    op: V::C(0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::C(0),
    color_write: true,
};

pub const GLOWING_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

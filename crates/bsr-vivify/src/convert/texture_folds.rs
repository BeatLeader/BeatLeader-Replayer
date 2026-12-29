use super::builder::Builder;
use crate::assets::TextureBinding;
use crate::pack;
use crate::shader::dxbc::{FoldedTextures, TextureShape, TextureShapes};
use crate::shader::ShaderDesc;
use crate::ObjRef;

const TEXTURE_PROPERTY: i64 = 4;

const TEXTURE_2D: i64 = 2;

// renderers bind their sprite / graphic texture as _MainTex
const RENDERER_TEXTURE: &str = "_MainTex";

#[derive(Default)]
pub(super) struct MaterialTextures {
    pub(super) folds: FoldedTextures,
    pub(super) shapes: TextureShapes,
}

const ENGINE_TEXTURES: [&str; 5] = [
    "_LightTexture0",
    "_LightTextureB0",
    "_ShadowMapTexture",
    "_CameraDepthTexture",
    "_LastCameraDepthTexture",
];

impl Builder<'_> {
    pub(super) fn texture_folds(
        &self,
        material: ObjRef,
        shader: &ShaderDesc,
        textures: &[(String, TextureBinding)],
    ) -> FoldedTextures {
        let runtime = self.runtime_textures.get(&material);
        shader
            .props
            .iter()
            .filter(|p| p.kind == TEXTURE_PROPERTY && p.tex_dim == TEXTURE_2D)
            .filter(|p| p.name != RENDERER_TEXTURE)
            .filter(|p| !runtime.is_some_and(|r| r.contains(&p.name)))
            .filter(|p| {
                !textures
                    .iter()
                    .any(|(name, t)| *name == p.name && t.texture.is_some())
            })
            .filter_map(|p| pack::builtin_texture(&p.default_texture).map(|v| (p.name.clone(), v)))
            .collect()
    }

    pub(super) fn texture_shapes(
        &self,
        material: ObjRef,
        shader: &ShaderDesc,
        bound: &[pack::TextureBinding],
    ) -> TextureShapes {
        let runtime = self.runtime_textures.get(&material);
        shader
            .props
            .iter()
            .filter(|p| p.kind == TEXTURE_PROPERTY && p.tex_dim == TEXTURE_2D)
            .filter(|p| {
                p.name != RENDERER_TEXTURE
                    && !p.name.starts_with("unity_")
                    && !ENGINE_TEXTURES.contains(&p.name.as_str())
            })
            .filter(|p| !runtime.is_some_and(|r| r.contains(&p.name)))
            .filter_map(|p| {
                let ti = bound.iter().find(|b| b.name == p.name)?.texture?;
                let t = &self.out.textures[ti];
                let plain =
                    t.faces <= 1 && t.layers == 0 && t.depth == 0 && t.render_target.is_none();
                plain.then(|| {
                    (
                        p.name.clone(),
                        TextureShape {
                            width: t.width,
                            height: t.height,
                            mips: t.mips,
                            format: t.format,
                            srgb: t.srgb,
                            filter: t.filter,
                            wrap: [t.wrap_u, t.wrap_v],
                            aniso: t.aniso,
                        },
                    )
                })
            })
            .collect()
    }
}

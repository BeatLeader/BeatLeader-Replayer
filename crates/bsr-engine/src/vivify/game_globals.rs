use std::cell::Cell;

use super::*;

const MAIN_EFFECT_KEYWORD: &str = "MAIN_EFFECT_ENABLED";
const BLOOM_FOG_KEYWORD: &str = "ENABLE_BLOOM_FOG";
pub(super) const BLOOM_PRE_PASS_TEXTURE: &str = "_BloomPrePassTexture";

/// BloomFogSO.SetParams and BloomPrePassRendererSO.SetDataToShaders, as the main camera sets them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BloomFogValues {
    pub attenuation: f32,
    pub offset: f32,
    pub height_fog_start_y: f32,
    pub height_fog_height: f32,
    pub texture_to_screen_ratio: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum BloomFogGlobal {
    Attenuation,
    Offset,
    HeightFogStartY,
    HeightFogHeight,
    TextureToScreenRatio,
    StereoCameraEyeOffset,
}

impl BloomFogGlobal {
    pub(super) fn named(name: &str) -> Option<BloomFogGlobal> {
        Some(match name {
            "_CustomFogAttenuation" => BloomFogGlobal::Attenuation,
            "_CustomFogOffset" => BloomFogGlobal::Offset,
            "_CustomFogHeightFogStartY" => BloomFogGlobal::HeightFogStartY,
            "_CustomFogHeightFogHeight" => BloomFogGlobal::HeightFogHeight,
            "_CustomFogTextureToScreenRatio" => BloomFogGlobal::TextureToScreenRatio,
            "_StereoCameraEyeOffset" => BloomFogGlobal::StereoCameraEyeOffset,
            _ => return None,
        })
    }
}

impl BloomFogValues {
    pub(super) fn uniform(&self, global: BloomFogGlobal) -> [f32; 4] {
        let [rx, ry] = self.texture_to_screen_ratio;
        match global {
            BloomFogGlobal::Attenuation => [self.attenuation; 4],
            BloomFogGlobal::Offset => [self.offset; 4],
            BloomFogGlobal::HeightFogStartY => [self.height_fog_start_y; 4],
            BloomFogGlobal::HeightFogHeight => [self.height_fog_height; 4],
            BloomFogGlobal::TextureToScreenRatio => [rx, ry, 0.0, 0.0],
            // a mono camera's (BloomPrePassRendererSO.GetCameraParams)
            BloomFogGlobal::StereoCameraEyeOffset => [0.0; 4],
        }
    }
}

#[derive(Default)]
pub(super) struct GameGlobals {
    pub(super) bloom_fog: BloomFogValues,
    bloom_fog_texture: Option<wgpu::TextureView>,
    soft_particles: bool,
    pub(super) game_camera_bits: Vec<u32>,
    plain_camera: Cell<bool>,
}

impl VivifyRenderer {
    pub(crate) fn set_bloom_fog(
        &mut self,
        device: &wgpu::Device,
        values: BloomFogValues,
        texture: &wgpu::TextureView,
    ) {
        self.game.bloom_fog = values;
        if self.game.bloom_fog_texture.as_ref() == Some(texture) {
            return;
        }
        self.game.bloom_fog_texture = Some(texture.clone());
        for i in 0..self.draws.len() {
            if self.pack.tables.programs[self.draws[i].program]
                .reflection
                .textures
                .iter()
                .any(|t| t.name == BLOOM_PRE_PASS_TEXTURE)
            {
                self.regroup(device, i);
            }
        }
    }

    pub(super) fn bloom_fog_texture(&self) -> Option<&wgpu::TextureView> {
        self.game.bloom_fog_texture.as_ref()
    }

    pub(super) fn update_game_globals(&mut self, t: f32) {
        // SetRenderingSettings' bool handler: Convert.ToBoolean of the float
        self.game.soft_particles = matches!(
            self.show.value(&Target::QualitySettings, "softParticles", t),
            Some(PropValue::V(v)) if v[0] != 0.0
        );
    }

    /// The main camera's: BloomPrePass enables ENABLE_BLOOM_FOG; its depth texture SOFTPARTICLES_ON.
    pub(super) fn game_keyword_on(&self, keyword: &str) -> bool {
        match keyword {
            MAIN_EFFECT_KEYWORD => self.main_effect,
            BLOOM_FOG_KEYWORD => true,
            pack::SOFT_PARTICLES_KEYWORD => self.game.soft_particles,
            _ => false,
        }
    }

    pub(super) fn is_camera_keyword(keyword: &str) -> bool {
        keyword == BLOOM_FOG_KEYWORD || keyword == pack::SOFT_PARTICLES_KEYWORD
    }

    pub(super) fn game_camera_bits(&self, material: usize) -> u32 {
        self.game
            .game_camera_bits
            .get(material)
            .copied()
            .unwrap_or(0)
    }

    pub(super) fn in_plain_camera(&self) -> bool {
        self.game.plain_camera.get()
    }

    /// No BloomPrePass, depthTextureMode None: a prefab Camera serializes no depth texture mode.
    pub(super) fn with_plain_camera<R>(&self, f: impl FnOnce() -> R) -> R {
        self.game.plain_camera.set(true);
        let r = f();
        self.game.plain_camera.set(false);
        r
    }
}

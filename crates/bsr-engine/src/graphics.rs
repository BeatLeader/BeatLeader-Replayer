//! The game's QualitySettings options the viewer applies.
//!
//! MirrorRendererGraphicsSettingsPresets: Off renders no mirror (Mirror renderers draw _noMirrorMaterial,
//! DisableWhenMirrorIsEnabled objects stay active); Medium and High render it. The game's Low (FakeMirror) is not
//! offered.

/// QualitySettings.MirrorQuality.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MirrorQuality {
    Off,
    Medium,
    /// The PC preset and the pcref harness's.
    #[default]
    High,
}

impl MirrorQuality {
    pub fn from_index(i: u32) -> MirrorQuality {
        match i {
            0 => MirrorQuality::Off,
            1 => MirrorQuality::Medium,
            _ => MirrorQuality::High,
        }
    }

    /// RenderMirrorTexture returns null without reflect layers.
    pub fn renders(self) -> bool {
        self.reflect_layers() != 0
    }

    /// MirrorRendererSO's mirror camera culling mask: -17 & the preset's reflectLayers.
    pub fn reflect_layers(self) -> u32 {
        match self {
            MirrorQuality::Off => 0,
            MirrorQuality::Medium => 536_885_504 & !16,
            MirrorQuality::High => 537_952_032 & !16,
        }
    }

    pub fn reflects(self, layer: u32) -> bool {
        (self.reflect_layers() >> layer.min(31)) & 1 == 1
    }

    /// The preset's monoTextureWidth / monoTextureHeight (square).
    pub fn mono_size(self) -> u32 {
        match self {
            MirrorQuality::Off => 2,
            MirrorQuality::Medium => 512,
            MirrorQuality::High => 1024,
        }
    }
}

/// NoPostProcessMainEffectSO._baseColorBoost: the global _BaseColorBoost while the Bloom is off (PyramidBloom's is 1).
pub const NO_POST_PROCESS_BASE_COLOR_BOOST: f32 = 1.05;

/// The main camera's sample count for QualitySettings.antiAliasing (Off or 4x). The game's mirror takes min(level, 2);
/// it is drawn at the main pass's count here, sharing its object pipelines.
pub fn main_samples(anti_aliasing_level: u32) -> u32 {
    if anti_aliasing_level == 0 {
        1
    } else {
        4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_presets() {
        let layers = |q: MirrorQuality| (0..32).filter(|&l| q.reflects(l)).collect::<Vec<u32>>();
        assert_eq!(layers(MirrorQuality::High), [5, 8, 9, 10, 11, 12, 13, 14, 20, 29]);
        assert_eq!(layers(MirrorQuality::Medium), [8, 11, 12, 13, 29]);
        assert!(!MirrorQuality::Off.renders() && MirrorQuality::Medium.renders());
        assert_eq!((MirrorQuality::Medium.mono_size(), MirrorQuality::High.mono_size()), (512, 1024));
        assert_eq!([0, 1, 2].map(MirrorQuality::from_index), [MirrorQuality::Off, MirrorQuality::Medium, MirrorQuality::High]);
        assert_eq!([0, 4].map(main_samples), [1, 4]);
    }
}

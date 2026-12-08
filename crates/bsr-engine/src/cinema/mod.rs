//! Ported from BeatSaberTheater (github.com/BeatSaberTheater/BeatSaberTheater, GPL-3.0):
//! Screen/CurvedSurface.cs, Screen/ScreenManager.cs and its VideoShader.

use glam::{Mat4, Quat, Vec3};

mod draw;
mod glow;
mod gpu;
mod light;
mod pictures;
mod prepare;
mod surface;
#[cfg(test)]
mod tests;

pub use glow::{glow_boost, GlowView};
use glow::{
    glow_plan, Glow, KawaseParams, GLOW, GLOW_SECOND_ALPHA, GLOW_SOURCE, PASS_KAWASE_GAMMA_ADD,
};
use gpu::{texture_sampler_entries, texture_sampler_group, FogGroup, Gpu, SCREEN_LAYOUT};
pub use light::{light_direction, TheaterLight};
use light::{LightGpu, LIGHT_RADIUS};
use pictures::VideoTexture;
use surface::{surface, DISTANCE_STEP};

const UNIFORM_SLOT: u64 = 256;
/// MAX_BRIGHTNESS at fade 1, minus float noise: the body shows from it.
const BODY_BRIGHTNESS: f32 = 0.92 - 1e-4;
/// Chroma's `duplicate` has no cap of its own.
pub const MAX_COPIES: usize = 64;
pub const MAX_SCREENS: usize = 512;

/// A CinemaScreen GameObject: the mod's own first, then Chroma's duplicates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenCopy {
    pub model: Mat4,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub position: Vec3,
    /// Euler angles in degrees.
    pub rotation: Vec3,
    pub width: f32,
    pub height: f32,
    /// Degrees; None: automatic (an arc around the origin through the screen).
    pub curvature: Option<f32>,
    pub subsurfaces: Option<u32>,
    pub curve_y: bool,
    /// Elliptical, radius, softness.
    pub vignette: (bool, f32, f32),
    pub body: bool,
    /// colorCorrection as ScreenManager clamps it: brightness, contrast, saturation, hue (degrees),
    /// exposure, gamma.
    pub cc: Option<[f32; 6]>,
    /// World position, world euler angles (degrees), local scale.
    pub additional: Vec<[Vec3; 3]>,
    /// CustomBloomPrePass.BloomIntensity, 0..2.
    pub bloom: f32,
    /// Intensity and the world euler x (degrees) set at the menu placement.
    pub light: (f32, f32),
}

/// The mod sets `brightness` through Material.color, which a linear-space project linearizes.
fn color_scale(brightness: f32) -> f32 {
    crate::env::srgb_to_linear(brightness.clamp(0.0, 1.0))
}

pub struct BodyFog<'a> {
    pub texture: &'a wgpu::TextureView,
    pub params: [f32; 4],
    pub fog_tex: [f32; 4],
    pub eye: Vec3,
}

const SLOT_SCREEN: usize = 0;
const SLOT_BODY: usize = 1;
const SLOT_MIRROR_SCREEN: usize = 2;
const SLOT_MIRROR_BODY: usize = 3;
const SLOTS: u64 = 4;
const SIDE_SLOTS: u64 = 2;
const UNIFORM_SIZE: u64 = 176;

fn slot_offset(k: usize, slot: usize, per: u64) -> u32 {
    ((k as u64 * per + slot as u64) * UNIFORM_SLOT) as u32
}

fn slot_bytes(
    bytes: &mut [u8],
    slot: usize,
    mvp: Mat4,
    vig: [f32; 4],
    cc: ([f32; 4], [f32; 4]),
    model: Mat4,
) {
    let o = slot * UNIFORM_SLOT as usize;
    bytes[o..o + 64].copy_from_slice(bytemuck::bytes_of(&mvp.to_cols_array()));
    bytes[o + 64..o + 80].copy_from_slice(bytemuck::bytes_of(&vig));
    bytes[o + 80..o + 96].copy_from_slice(bytemuck::bytes_of(&cc.0));
    bytes[o + 96..o + 112].copy_from_slice(bytemuck::bytes_of(&cc.1));
    bytes[o + 112..o + 176].copy_from_slice(bytemuck::bytes_of(&model.to_cols_array()));
}

struct Mesh {
    buffer: wgpu::Buffer,
    /// Per drawn screen: (first vertex, count) of the screen and of the body.
    ranges: Vec<((u32, u32), Option<(u32, u32)>)>,
    built: Vec<(f32, f32)>,
}

#[derive(Clone, Copy)]
struct Prepared {
    model: Mat4,
    body: Mat4,
    vig: [f32; 4],
    cc: ([f32; 4], [f32; 4]),
}

#[derive(Default)]
pub struct Cinema {
    screen: Option<Screen>,
    /// Empty: the screen alone at its placement.
    copies: Vec<ScreenCopy>,
    /// MAX_BRIGHTNESS x the mod's fades.
    pub brightness: f32,
    gpu: Option<Gpu>,
    mesh: Option<Mesh>,
    mesh_dirty: bool,
    on: bool,
    drawn: Vec<bool>,
    prepared: Vec<Prepared>,
    mirror_on: bool,
    video: Option<VideoTexture>,
    pub video_ready: bool,
    fog: Option<FogGroup>,
    still: Option<VideoTexture>,
    pub still_ready: bool,
    still_on: bool,
    glow: Option<Glow>,
    glow_on: bool,
    light_gpu: Option<LightGpu>,
    /// sRGB.
    light_rgb: Option<[u8; 3]>,
    light: Option<TheaterLight>,
    new_frame: bool,
}

impl Cinema {
    pub fn set_screen(&mut self, screen: Option<Screen>) {
        if self.screen != screen {
            self.screen = screen;
            self.mesh_dirty = true;
        }
    }

    pub fn screen(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    pub fn set_copies(&mut self, screens: &[(bsr_game::Trs, bool)]) {
        self.copies.clear();
        self.copies.extend(
            screens
                .iter()
                .take(MAX_COPIES)
                .map(|(t, active)| ScreenCopy {
                    model: Mat4::from_scale_rotation_translation(
                        t.scale,
                        t.rotation,
                        t.translation,
                    ),
                    active: *active && t.is_finite(),
                }),
        );
    }

    pub fn active(&self) -> bool {
        self.screen.is_some()
    }
}

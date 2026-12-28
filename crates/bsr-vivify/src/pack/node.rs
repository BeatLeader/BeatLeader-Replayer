use serde::{Deserialize, Serialize};

use super::Blob;

/// As serialized: the color gamma, the intensity its multiplier.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Light {
    /// LightType: 0 spot, 1 directional, 2 point, 3 area (baked only)
    pub kind: i64,
    pub enabled: bool,
    pub color: [f32; 4],
    pub intensity: f32,
    pub range: f32,
    pub spot_angle: f32,
    /// LightRenderMode: 0 auto, 1 important (per pixel), 2 not important (per vertex)
    pub render_mode: i64,
    /// LightShadows: 0 none, 1 hard, 2 soft
    pub shadows: i64,
    pub culling_mask: u32,
    /// m_Shadows: m_Bias in world units (the depth bias is -bias times the projection's z scale),
    /// m_NormalBias in shadow-map texels, m_CustomResolution > 0: the map's size
    pub shadow_strength: f32,
    pub shadow_bias: f32,
    pub shadow_normal_bias: f32,
    pub shadow_near_plane: f32,
    pub shadow_custom_resolution: i64,
    pub draw_halo: bool,
    /// m_AreaSize: a rectangle's or disc's halo size
    pub area_size: [f32; 2],
    /// a spot or directional light's m_Cookie (a texture index)
    #[serde(default)]
    pub cookie: Option<usize>,
    /// a directional cookie's world size
    pub cookie_size: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MeshRef {
    Bundle(usize),
    /// a Unity built-in mesh's path id (10202 Cube ... 10210 Quad)
    Builtin(i64),
    /// "wall_core", "wall_frame"
    Game(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Renderer {
    /// None for a SkinnedMeshRenderer: drawn once skinned
    pub mesh: Option<MeshRef>,
    pub materials: Vec<Option<usize>>,
    pub kind: String,
    pub enabled: bool,
    #[serde(default)]
    pub skinned: Option<SkinnedRenderer>,
    /// ShadowCastingMode: 0 Off, 1 On, 2 TwoSided, 3 ShadowsOnly
    pub cast_shadows: i64,
    /// SHADOWS_SCREEN on for it while the main light casts
    pub receive_shadows: bool,
    #[serde(default)]
    pub sorting_order: i16,
    #[serde(default)]
    pub canvas: Option<CanvasPlace>,
    #[serde(default)]
    pub graphic: Option<Graphic>,
    /// the serialized sprite first, then those its Animators' m_Sprite curves show
    #[serde(default)]
    pub frames: Vec<SpriteFrame>,
    /// a TrailRenderer's settings (kind "trail"), in the particle systems' form
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteFrame {
    pub sprite: u32,
    pub mesh: usize,
    pub materials: Vec<Option<usize>>,
}

/// A world-space Canvas sorts as one renderer at its root's position; its graphics draw in
/// hierarchy order, a Mask's pop after the Mask's children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasPlace {
    pub root: usize,
    pub order: u32,
}

/// A UGUI Graphic (or TextMeshPro) whose vertices all have its colour as Color32: a Canvas in a
/// Linear project linearises rgb (8-bit again, inferred).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Graphic {
    /// gamma, as serialized
    pub color: [f32; 4],
    pub linear: bool,
    /// (texture, material) per sprite an Animator's m_Sprite curve shows
    pub sprites: Vec<(usize, usize)>,
}

impl Graphic {
    pub fn vertex_color(&self, color: [f32; 4]) -> [f32; 4] {
        let q8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() / 255.0;
        let c = color.map(q8);
        if self.linear {
            [
                q8(srgb_to_linear(c[0])),
                q8(srgb_to_linear(c[1])),
                q8(srgb_to_linear(c[2])),
                c[3],
            ]
        } else {
            c
        }
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Unity's skinning: bone i's matrix `W(bones[i]) * bind_pose[i]` (a bone outside the prefab:
/// identity), a vertex `sum_k w_k * M[idx_k] * (position, 1)`, normals / tangents through the 3x3
/// parts, normalized; drawn with `root`'s matrix (else the node's); `bounds` (center, extent) in
/// the root bone's space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinnedRenderer {
    pub mesh: usize,
    /// in m_Bones order (= the bind poses' and the vertex indices')
    pub bones: Vec<Option<usize>>,
    pub root: Option<usize>,
    pub bounds: ([f32; 3], [f32; 3]),
    /// bones per vertex (0 auto, 1, 2, 4)
    pub quality: i64,
    pub update_when_offscreen: bool,
}

/// `paths`: CRC-32 of each node's path relative to the Animator ("" its own node).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Animator {
    pub controller: Option<usize>,
    pub enabled: bool,
    pub paths: Vec<(u32, usize)>,
    #[serde(default)]
    pub avatar: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub active: bool,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub renderers: Vec<Renderer>,
    pub animator: Option<Animator>,
    /// every component class but (Rect)Transform, MeshFilter, MeshRenderer, Animator and Light
    pub other: Vec<i32>,
    #[serde(default)]
    pub lights: Vec<Light>,
    #[serde(default)]
    pub particle: Option<ParticleSystem>,
    #[serde(default)]
    pub video: Option<VideoPlayer>,
    #[serde(default)]
    pub layer: u32,
    #[serde(default)]
    pub camera: Option<Camera>,
    #[serde(default)]
    pub probe: Option<ReflectionProbe>,
    #[serde(default)]
    pub force_field: Option<ForceField>,
    /// what World-type particle collisions hit
    #[serde(default)]
    pub colliders: Vec<Collider>,
    /// A Terrain's surface: drawn at its parent's world position, never rotated or scaled.
    #[serde(default)]
    pub position_only: bool,
    /// A RectTransform's local x / y at m_AnchoredPosition zero.
    #[serde(default)]
    pub anchor_reference: Option<[f32; 2]>,
}

/// `class` 64 MeshCollider (a convex one is used as its triangles), 65 Box, 135 Sphere, 136 Capsule
/// (`direction` 0 x / 1 y / 2 z), 154 TerrainCollider (`heightfield`); a trigger never stops
/// particles (PhysX skips it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collider {
    pub class: i32,
    pub enabled: bool,
    pub trigger: bool,
    pub convex: bool,
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub direction: i64,
    pub mesh: Option<ColliderMesh>,
    #[serde(default)]
    pub heightfield: Option<Heightfield>,
}

/// A TerrainData's heights (f32 LE, local units, `heights[z * resolution + x]`), the samples
/// `spacing[0]` (x) and `spacing[1]` (z) apart; each cell split from (x, z) to (x + 1, z + 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Heightfield {
    pub resolution: u32,
    pub spacing: [f32; 2],
    pub heights: Blob,
}

/// positions (f32 x 3 LE), triangle-list triangles (u32 x 3 LE, base vertex added)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColliderMesh {
    Data { positions: Blob, triangles: Blob },
    Builtin(i64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceField {
    pub enabled: bool,
    pub params: serde_json::Value,
}

/// A Realtime probe renders its surroundings into a cubemap, a Custom one shows its cubemap; a
/// renderer whose bounds lie in its world-axis-aligned box samples it as `unity_SpecCube0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflectionProbe {
    pub enabled: bool,
    /// ReflectionProbeMode: 0 Baked, 1 Realtime, 2 Custom
    pub mode: i64,
    /// ReflectionProbeRefreshMode: 0 OnAwake, 1 EveryFrame, 2 ViaScripting
    pub refresh: i64,
    /// ReflectionProbeTimeSlicingMode: 0 AllFacesAtOnce, 1 IndividualFaces, 2 NoTimeSlicing
    pub time_slicing: i64,
    pub resolution: u32,
    pub box_size: [f32; 3],
    pub box_offset: [f32; 3],
    pub near: f32,
    pub far: f32,
    /// ReflectionProbeClearFlags: 1 Skybox, 2 SolidColor
    pub clear: i64,
    /// gamma, as serialized
    pub background: [f32; 4],
    pub culling_mask: u32,
    pub intensity: f32,
    pub blend_distance: f32,
    pub hdr: bool,
    pub box_projection: bool,
    pub importance: i64,
    pub custom: Option<usize>,
}

/// A camera without a target renders to the screen: not drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub enabled: bool,
    pub target: Option<usize>,
    /// CameraClearFlags: 1 Skybox, 2 SolidColor, 3 Depth, 4 Nothing
    pub clear: i64,
    /// gamma, as serialized
    pub background: [f32; 4],
    pub culling_mask: u32,
    pub orthographic: bool,
    pub ortho_size: f32,
    /// vertical, degrees
    pub fov: f32,
    pub near: f32,
    pub far: f32,
    /// the render order (lower first)
    pub depth: f32,
    /// normalized (x, y, width, height)
    pub rect: [f32; 4],
    /// -1 the player settings' (forward), 0 VertexLit ([`MaterialEntry::vertex_lit`]), 1 Forward, 2
    /// / 3 deferred (drawn as forward)
    #[serde(default = "forward_path")]
    pub rendering_path: i64,
}

fn forward_path() -> i64 {
    -1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParticleSystem {
    pub tag: serde_json::Value,
    pub material: Option<usize>,
    pub meshes: Vec<MeshRef>,
    /// m_Materials[1], when the module is on
    #[serde(default)]
    pub trail_material: Option<usize>,
}

/// Vivify song-syncs a VideoPlayer at InstantiatePrefab: it plays on the song clock from the spawn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoPlayer {
    /// None: no clip, or a URL source
    pub video: Option<usize>,
    pub enabled: bool,
    pub play_on_awake: bool,
    pub looping: bool,
    pub speed: f32,
    /// VideoRenderMode: 0 camera far plane, 1 camera near plane, 2 RenderTexture, 3
    /// MaterialOverride, 4 API only
    pub render_mode: i64,
    pub target_texture: Option<usize>,
    /// VideoAspectRatio: 0 no scaling, 1 fit vertically, 2 fit horizontally, 3 fit inside, 4 fit
    /// outside, 5 stretch
    pub aspect: i64,
}

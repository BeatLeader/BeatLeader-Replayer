//! The Vivify pack: a map's bundles converted into what the engine draws, in one file (the converter's output, the
//! viewer's input; compiled without the converter).
//!
//! Layout: `MAGIC`, the version (u32 LE), the header's length (u32 LE), the header ([`PackTables`] as JSON), zero
//! padding to 16, then the data area: buffers in the engine's layouts and each section's JSON, named by [`Blob`]s
//! (offsets from the data area's start).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const MAGIC: &[u8; 8] = b"BSRVIVPK";
/// Bumped with every layout change: a reader refuses other versions rather than misread them.
pub const VERSION: u32 = 20;

/// Bytes per vertex: position, normal, tangent, color, uv0..uv7 (f32 each).
pub const VERTEX_STRIDE: u64 = 184;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub offset: u64,
    pub len: u64,
}

// ---------------------------------------------------------------------------------------------------------------
// What the page asks the converter for

/// Passive custom saber metadata: SaberFactory's .saber bundles, CustomModels' .whacker zips and legacy .qsaber bundles.
/// Unity scripts, event handlers and assemblies are never executed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SaberInfo {
    pub name: String,
    pub author: String,
    /// The hands' prefabs; None keeps the game's saber for that hand (CustomModels without that child).
    pub sides: [Option<String>; 2],
    #[serde(default)]
    pub auxiliary: Vec<String>,
    /// (material, property) pairs the saber colors set: `_Color` the hand's color, `_OtherColor` the other hand's.
    pub color_bindings: Vec<(usize, String)>,
    pub trails: [Vec<SaberTrail>; 2],
    pub scripts_ignored: usize,
}

/// Passive custom note metadata: CustomModels' .cyoob zips and legacy .qbloq bundles. Each prefab is the child group
/// CustomModels instantiates under the game's object (at 0.4 scale) with only the named child it shows kept.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteInfo {
    pub name: String,
    pub author: String,
    /// LeftArrow, RightArrow, LeftDot, RightDot; None keeps the game's note.
    pub notes: [Option<String>; 4],
    /// LeftHead, RightHead, LeftLink, RightLink.
    pub chains: [Option<String>; 4],
    pub bomb: Option<String>,
    /// The left and right halves of Debris, ChainHeadDebris and ChainLinkDebris.
    pub debris: [[Option<String>; 2]; 3],
    /// The game's arrows and dots stay on the replaced notes.
    pub show_arrows: bool,
    /// (material, property) pairs the note colors set: `_Color` the side's color, `_OtherColor` the other side's.
    pub color_bindings: Vec<(usize, String)>,
    /// Materials the debris slices: `_SlicePos` and `_CutPlane` per piece, `_TransformOffset` baked per renderer.
    pub slice_materials: Vec<usize>,
    pub scripts_ignored: usize,
}

/// Passive custom wall metadata: CustomModels' .box zips and legacy .qwall bundles. The core and frame are one-node
/// prefabs drawn where the game's are, with the mesh CustomModels leaves them (the game's unless replaced).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WallInfo {
    pub name: String,
    pub author: String,
    /// None keeps the game's part (unless disabled).
    pub core: Option<String>,
    pub frame: Option<String>,
    pub disable_core: bool,
    pub disable_frame: bool,
    pub disable_fake_glow: bool,
    /// (material, property) pairs the wall color sets: `_Color` the scheme's wall color, `_OtherColor` black.
    pub color_bindings: Vec<(usize, String)>,
    pub scripts_ignored: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaberTrail {
    /// The trail material's name in [`PackTables::material_names`]; None: the game's trail material.
    pub material: Option<String>,
    /// The trail's start and end points in the hand's space.
    pub bottom: [f32; 3],
    pub top: [f32; 3],
    pub kind: SaberTrailKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SaberTrailKind {
    /// SaberFactory's SFTrail: one snapshot per frame for `length` frames, `granularity` rows at uv y i / granularity,
    /// rows below `white_step` lerped from white, the raw saber color as vertex color, the material's own `_Color`.
    Frames { length: u32, granularity: u32, white_step: f32 },
    /// CustomModels' CustomSaberTrail, the game's SaberTrail: `duration` seconds, the raw trail color as vertex color
    /// and as the material's `_Color`, uv y cropped at 0.98.
    Timed { duration: f32, white_section: f32, color: TrailColor, multiplier: [f32; 4] },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum TrailColor {
    /// Saber A's (0) or saber B's (1) color, whichever hand the trail is on.
    Saber(usize),
    Fixed([f32; 4]),
}

/// The converter's input besides the bundles: the container names (lower-case) the played difficulty's events use and
/// the bundles' CRCs (Info.dat `_assetBundle`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub prefabs: Vec<String>,
    pub materials: Vec<String>,
    pub windows_crc: Option<u64>,
    pub android_crc: Option<u64>,
    /// None: the Windows bundle's DXBC, the Android bundle's GLSL where a translation fails; "glsl" / "dxbc": that path
    /// only
    #[serde(default)]
    pub shaders: Option<String>,
    /// the replay's Beat Saber version ("1.40.8_7379"), for [`text_drawn`]; None: unknown
    #[serde(default)]
    pub game_version: Option<String>,
    /// SetMaterialProperty's keywords: (material asset, keyword) ([`PassEntry::variants`])
    #[serde(default)]
    pub keywords: Vec<(String, String)>,
    /// the texture assets SetMaterialProperty sets
    #[serde(default)]
    pub textures: Vec<String>,
    /// a SetRenderingSettings `pixelLightCount` above 0: the materials keep their ForwardAdd pass
    #[serde(default)]
    pub pixel_lights: bool,
}

/// The first Beat Saber version whose TextMeshPro fails on the bundles' TMP 1.1.0 font assets: the components come up
/// without font / material and throw on every rebuild, so no Vivify text shows (1.40.8 draws it; 1.41.x / 1.42.0
/// untested).
pub const TMP_TEXT_FAILS_FROM: Option<[u32; 3]> = Some([1, 42, 1]);

/// Whether the game shows TextMeshPro text for a replay of this version; an unknown version draws it.
pub fn text_drawn(game_version: Option<&str>) -> bool {
    let (Some(from), Some(v)) = (TMP_TEXT_FAILS_FROM, game_version) else { return true };
    let mut parts = v.split('_').next().unwrap_or("").split('.').map(|x| x.parse::<u32>().ok());
    let mut ver = [0u32; 3];
    for slot in ver.iter_mut() {
        match parts.next() {
            Some(Some(n)) => *slot = n,
            Some(None) => return true,
            None => break,
        }
    }
    ver < from
}

/// What of a pack converted for one replay may draw differently for another replay of the map: TextMeshPro text
/// (`has_text`), drawn or not for the converted replay's game version (`text_drawn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    pub text_drawn: bool,
    pub has_text: bool,
}

impl Content {
    pub fn new(game_version: Option<&str>, has_text: bool) -> Content {
        Content { text_drawn: text_drawn(game_version), has_text }
    }

    /// The content serves a replay of `game_version` as its own conversion would.
    pub fn fits(&self, game_version: Option<&str>) -> bool {
        !self.has_text || self.text_drawn == text_drawn(game_version)
    }
}

/// Whether a pack's prefabs hold a renderer of kind "text"; a pack that does not read: true (converted again rather than
/// kept).
pub fn has_text(pack: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Head {
        #[serde(default)]
        sections: Option<BTreeMap<String, Blob>>,
    }
    let read = || -> Option<bool> {
        let len = u32::from_le_bytes(pack.get(12..16)?.try_into().ok()?) as usize;
        let head: Head = serde_json::from_slice(pack.get(16..16usize.checked_add(len)?)?).ok()?;
        let Some(blob) = head.sections.as_ref().and_then(|s| s.get("prefabs")) else { return Some(false) };
        let at = (16 + len).div_ceil(16).checked_mul(16)?.checked_add(usize::try_from(blob.offset).ok()?)?;
        let prefabs = pack.get(at..at.checked_add(usize::try_from(blob.len).ok()?)?)?;
        Some(prefabs.windows(13).any(|w| w == b"\"kind\":\"text\""))
    };
    read().unwrap_or(true)
}

// ---------------------------------------------------------------------------------------------------------------
// Shader programs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TexDim {
    D2,
    D2Array,
    D3,
    Cube,
    CubeArray,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureSlot {
    pub name: String,
    pub dim: TexDim,
    pub shadow: bool,
    pub texture_binding: u32,
    pub sampler_binding: u32,
    /// 'f', or 'u' / 'i' sampled as integers
    pub kind: char,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub offset: u32,
    /// scalar kind: 'f', 'i', 'u', 'b'
    pub kind: char,
    /// components per element (1-4; 16 for mat4)
    pub components: u32,
    /// array length (1 when not an array) and the stride in bytes
    pub count: u32,
    pub stride: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub name: String,
    pub binding: u32,
    pub size: u32,
    pub members: Vec<Member>,
    pub vertex: bool,
    pub fragment: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VertexInput {
    pub name: String,
    pub location: u32,
    pub components: u32,
    pub kind: char,
}

/// An inline sampler state (HLSL `SamplerState sampler_linear_clamp`): Unity's packed state (bits 0-1 filter: point /
/// linear / trilinear; 2-3, 4-5, 6-7 the U / V / W wrap: repeat / clamp / mirror / mirror once; bit 8 comparison).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplerSlot {
    pub binding: u32,
    pub packed: u32,
    pub comparison: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reflection {
    pub blocks: Vec<Block>,
    pub textures: Vec<TextureSlot>,
    pub inputs: Vec<VertexInput>,
    /// fragment outputs (location, components)
    pub outputs: Vec<(u32, u32)>,
    /// inline sampler states (bound after the texture slots)
    #[serde(default)]
    pub samplers: Vec<SamplerSlot>,
    /// a Windows program: D3D conventions (the projection flipped for a render texture, reversed Z,
    /// `_ProjectionParams.x` = -1); false: the GLSL path's GL conventions
    #[serde(default)]
    pub d3d: bool,
    /// a program with a geometry or tessellation stage: its vertex module pulls the mesh from storage buffers
    #[serde(default)]
    pub geometry: Option<GeometryT>,
    /// the (texture, sampler) binding pairs the program samples with: a sampler reading an unfilterable texture (the
    /// camera's depth texture) is bound non-filtering
    #[serde(default)]
    pub sampled: Vec<(u32, u32)>,
}

/// A geometry program's pre-pass workgroup size (input primitives per workgroup).
pub const GEOMETRY_WORKGROUP: u32 = 64;

/// How a geometry program draws. Its compute module ([`Program::compute`]) runs the vertex program on each input
/// primitive's `primitive_vertices` vertices (the mesh's vertices in the pack's layout and u32 indices, read-only
/// storage at `vertex_binding` / `index_binding`) and the geometry program once on them, one invocation per primitive,
/// recording into the draw's buffer (`out_binding`): 4 header words (first index, primitive count, base vertex, 0), then
/// `record_words` u32 per primitive (the emitted count, each emitted vertex's strip position, their output registers).
/// The draw's vertex module reads it (`draw_binding`) as `vertices_per_triangle` vertices per input primitive (the
/// emitted strips' triangles, the rest degenerate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryT {
    pub vertices_per_triangle: u32,
    pub vertex_binding: u32,
    pub index_binding: u32,
    pub out_binding: u32,
    pub draw_binding: u32,
    pub primitive_vertices: u32,
    pub record_words: u32,
    /// tessellation (hull + domain [+ geometry]): the pre-pass runs the entry points `count`, `scan` and `emit` per draw
    /// over the patches (`primitive_vertices` control points each); the records are tessellated triangles
    #[serde(default)]
    pub tess: Option<TessT>,
    /// no pre-pass (a point-input program of few output vertices): the draw's vertex module runs the vertex and
    /// geometry programs for each output vertex, keeping the emitted one that is its triangle corner; the draw's buffer
    /// holds the 4 header words only
    #[serde(default)]
    pub inline: bool,
}

/// A tessellation program's draw buffer: `header_words` u32 (0 first index, 1 patch count P, 2 base vertex, 3 capacity
/// in triangle slots, 4 slots drawn, 5 slots needed, 8-11 the indirect draw arguments), then P counts, P offsets, P x
/// `patch_words` saved hull outputs, then the capacity's records. `count` and `emit` run one invocation per patch
/// ([`GEOMETRY_WORKGROUP`] per workgroup), `scan` one workgroup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TessT {
    pub patch_words: u32,
    pub header_words: u32,
    pub scan_workgroup: u32,
}

impl GeometryT {
    /// The words of a tessellation draw's buffer for `patches` patches and `capacity` triangle slots.
    pub fn tess_words(&self, patches: u32, capacity: u32) -> u64 {
        let t = self.tess.unwrap_or(TessT { patch_words: 0, header_words: 8, scan_workgroup: 256 });
        t.header_words as u64 + patches as u64 * (2 + t.patch_words as u64) + capacity as u64 * self.record_words as u64
    }
}

/// One converted program; `compute_wgsl` is empty but for a geometry program's pre-pass.
#[derive(Debug, Clone)]
pub struct Converted {
    pub vertex_wgsl: String,
    pub fragment_wgsl: String,
    pub compute_wgsl: String,
    pub reflection: Reflection,
}

/// A converted program in the pack: the shader's name, the WGSL modules as UTF-8 blobs, the reflection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub shader: String,
    pub vertex: Blob,
    pub fragment: Blob,
    #[serde(default)]
    pub compute: Option<Blob>,
    pub reflection: Reflection,
}

/// A shader's property table (Unity's m_PropInfo), shared by the materials that use the shader.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderT {
    pub name: String,
    pub props: Vec<PropDesc>,
}

// ---------------------------------------------------------------------------------------------------------------
// Materials

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RenderStateDesc {
    /// (src, dst, src alpha, dst alpha, op, op alpha) in Unity's BlendMode / BlendOp values; None = no blending
    pub blend: Option<[i64; 6]>,
    pub color_mask: i64,
    pub zwrite: bool,
    /// Unity CompareFunction (0 disabled, 1 never, 2 less, 3 equal, 4 lequal, 5 greater, 6 notequal, 7 gequal, 8 always)
    pub ztest: i64,
    /// 0 off, 1 front, 2 back
    pub cull: i64,
    pub offset: (f32, f32),
    /// None: no stencil test or write
    #[serde(default)]
    pub stencil: Option<StencilDesc>,
}

/// A pass's `Stencil {}` state, the material's properties resolved: (comp, pass, fail, zFail) per face as Unity's
/// CompareFunction (as `ztest`, disabled = always) and StencilOp (0 keep, 1 zero, 2 replace, 3 incr-sat, 4 decr-sat,
/// 5 invert, 6 incr-wrap, 7 decr-wrap).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StencilDesc {
    pub reference: i64,
    pub read_mask: i64,
    pub write_mask: i64,
    pub front: [i64; 4],
    pub back: [i64; 4],
}

/// A Light component as serialized (the color gamma, the intensity its multiplier).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightT {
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
    /// m_Shadows: m_Strength, m_Bias (world units: the shadow pass's depth bias is -bias times its projection's z
    /// scale), m_NormalBias (shadow-map texels), m_NearPlane, m_CustomResolution (> 0: the map's size)
    pub shadow_strength: f32,
    pub shadow_bias: f32,
    pub shadow_normal_bias: f32,
    pub shadow_near_plane: f32,
    pub shadow_custom_resolution: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropDesc {
    pub name: String,
    pub kind: i64,
    pub default: [f32; 4],
    pub default_texture: String,
    pub tex_dim: i64,
    /// SerializedPropertyFlags: 16 = [HDR] (serialized linear), 32 = [Gamma]
    pub flags: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassEntry {
    pub program: usize,
    pub state: RenderStateDesc,
    pub light_mode: String,
    pub keywords: Vec<String>,
    /// a program per combination of the material's [`MaterialEntry::switches`] (empty when the pass varies on none;
    /// `program` is the saved keywords' combination)
    #[serde(default)]
    pub variants: Vec<VariantT>,
}

/// A pass's program with the switchable keywords `on` (the others off).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantT {
    pub on: Vec<String>,
    pub program: usize,
}

/// The keywords the built-in renderer switches per object (Unity picks the variant per draw): VERTEXLIGHT_ON (its
/// non-important point / spot lights as vertex lights), SHADOWS_SCREEN (the main directional light's screen-space
/// shadows on a receiving renderer).
pub const ENGINE_KEYWORDS: [&str; 2] = ["VERTEXLIGHT_ON", "SHADOWS_SCREEN"];

/// A material's texture slot: the texture (index into [`PackTables::textures`]) and its `_ST`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TexEnv {
    pub name: String,
    pub texture: Option<usize>,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialEntry {
    pub name: String,
    /// index into [`PackTables::shaders`] (its name and property table)
    pub shader: Option<usize>,
    pub queue: i64,
    pub passes: Vec<PassEntry>,
    pub textures: Vec<TexEnv>,
    pub floats: Vec<(String, f32)>,
    pub colors: Vec<(String, [f32; 4])>,
    pub keywords: Vec<String>,
    /// why nothing draws, when `passes` is empty
    pub problem: Option<String>,
    #[serde(default)]
    pub grabs: Vec<GrabT>,
    /// how the material draws into the camera's depth texture (opaque queues, <= 2500): its shader's ShadowCaster pass
    /// (SHADOWS_DEPTH variant) or the built-in VertexLit caster; None: it casts nothing
    #[serde(default)]
    pub caster: Option<PassEntry>,
    /// the keywords the passes' [`PassEntry::variants`] switch (sorted: a variant's mask bit i = keyword i)
    #[serde(default)]
    pub switches: Vec<String>,
    /// the ForwardAdd pass's POINT variant: drawn additively once per per-pixel point light reaching the renderer
    #[serde(default)]
    pub add: Option<PassEntry>,
    /// the LightMode "Vertex" passes in order: drawn only by cameras on the legacy VertexLit path
    /// ([`CameraT::rendering_path`] 0)
    #[serde(default)]
    pub vertex_lit: Vec<PassEntry>,
}

/// A ShaderLab `GrabPass`: before `passes[before]`, into the texture `name` ("": `_GrabTexture`, grabbed again for
/// every object; a named one once per frame, at the first object drawing with it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrabT {
    pub before: usize,
    pub name: String,
}

impl MaterialEntry {
    pub fn float(&self, name: &str) -> Option<f32> {
        self.floats.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn color(&self, name: &str) -> Option<[f32; 4]> {
        self.colors.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Prefabs

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MeshRef {
    Bundle(usize),
    /// a Unity built-in mesh's path id (10202 Cube ... 10210 Quad)
    Builtin(i64),
    /// one of the game's meshes the viewer holds ("wall_core", "wall_frame")
    Game(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RendererT {
    /// None for a SkinnedMeshRenderer: its mesh is [`SkinnedT::mesh`], drawn once skinned
    pub mesh: Option<MeshRef>,
    pub materials: Vec<Option<usize>>,
    pub kind: String,
    pub enabled: bool,
    #[serde(default)]
    pub skinned: Option<SkinnedT>,
    /// ShadowCastingMode: 0 Off, 1 On, 2 TwoSided, 3 ShadowsOnly
    pub cast_shadows: i64,
    /// SHADOWS_SCREEN on for it while the main light casts
    pub receive_shadows: bool,
}

/// A SkinnedMeshRenderer: its mesh (with [`MeshT::skin`]) and the prefab nodes it is bound to. Unity's skinning, done
/// by the engine per frame: bone i's matrix is `W(bones[i]) * bind_pose[i]` (W: a node's world matrix; a bone outside
/// the prefab: identity), a vertex `sum_k w_k * M[idx_k] * (position, 1)`, normals / tangents through the 3x3 parts,
/// normalized. The mesh draws with `root`'s matrix (else the renderer's node) as its object-to-world; `bounds` (center,
/// extent) are in the root bone's space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinnedT {
    pub mesh: usize,
    /// node per bone, in m_Bones order (= the bind poses' and the vertex indices')
    pub bones: Vec<Option<usize>>,
    pub root: Option<usize>,
    pub bounds: ([f32; 3], [f32; 3]),
    /// m_Quality: bones per vertex (0 auto, 1, 2, 4)
    pub quality: i64,
    pub update_when_offscreen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinT {
    /// per vertex 4 bone indices (u32 LE) then 4 weights (f32 LE; unused influences 0)
    pub vertices: Blob,
    /// per bone 16 f32 LE, column-major
    pub bind_poses: Blob,
    pub bones: u32,
    /// the most influences any vertex has (1, 2 or 4)
    pub influences: u32,
}

/// An Animator: its controller, and the nodes under it by binding path hash (the CRC-32 of the path relative to it;
/// "" its own node).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorT {
    pub controller: Option<usize>,
    pub enabled: bool,
    pub paths: Vec<(u32, usize)>,
    /// the humanoid Avatar its clips' muscle curves drive
    #[serde(default)]
    pub avatar: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeT {
    pub name: String,
    pub parent: Option<usize>,
    pub active: bool,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub renderers: Vec<RendererT>,
    pub animator: Option<AnimatorT>,
    /// every component class but (Rect)Transform, MeshFilter, MeshRenderer, Animator and Light
    pub other: Vec<i32>,
    #[serde(default)]
    pub lights: Vec<LightT>,
    #[serde(default)]
    pub particle: Option<ParticleT>,
    #[serde(default)]
    pub video: Option<VideoPlayerT>,
    #[serde(default)]
    pub layer: u32,
    #[serde(default)]
    pub camera: Option<CameraT>,
    #[serde(default)]
    pub probe: Option<ProbeT>,
    #[serde(default)]
    pub force_field: Option<ForceFieldT>,
    /// what World-type particle collisions hit
    #[serde(default)]
    pub colliders: Vec<ColliderT>,
}

/// A collider component as serialized. `class`: 64 MeshCollider (`mesh`, in the node's space; a convex one is used as
/// its triangles), 65 BoxCollider (`center`, `size`), 135 SphereCollider (`center`, `radius`), 136 CapsuleCollider
/// (`center`, `radius`, `height`, `direction` 0 x / 1 y / 2 z). A trigger never stops particles (PhysX skips it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderT {
    pub class: i32,
    pub enabled: bool,
    pub trigger: bool,
    pub convex: bool,
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub direction: i64,
    pub mesh: Option<ColliderMeshT>,
}

/// A MeshCollider's mesh: positions (f32 x 3 LE) and the triangle-list submeshes' triangles (u32 x 3 LE, base vertex
/// added); or a Unity built-in mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColliderMeshT {
    Data { positions: Blob, triangles: Blob },
    Builtin(i64),
}

/// A ParticleSystemForceField: `params` its m_Parameters in the particle tag's compact form (psys.rs) plus
/// `vectorField`, whether it names a vector field texture (not carried).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceFieldT {
    pub enabled: bool,
    pub params: serde_json::Value,
}

/// A ReflectionProbe as serialized. A Realtime probe renders the scene around its node into a cubemap, a Custom one
/// shows its cubemap; a renderer whose bounds lie in its box (world-axis-aligned: the node's position + `box_offset`,
/// `box_size`) samples it as `unity_SpecCube0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeT {
    pub enabled: bool,
    /// ReflectionProbeMode: 0 Baked, 1 Realtime, 2 Custom
    pub mode: i64,
    /// ReflectionProbeRefreshMode: 0 OnAwake, 1 EveryFrame, 2 ViaScripting
    pub refresh: i64,
    /// ReflectionProbeTimeSlicingMode: 0 AllFacesAtOnce, 1 IndividualFaces, 2 NoTimeSlicing
    pub time_slicing: i64,
    /// the cubemap's face size (pixels)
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
    /// a Custom probe's cubemap
    pub custom: Option<usize>,
}

/// A Camera as serialized: it renders from its node into its target RenderTexture each frame while enabled (one
/// without a target renders to the screen: not drawn).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraT {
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
    /// m_RenderingPath: -1 the player settings' (forward), 0 VertexLit ([`MaterialEntry::vertex_lit`]), 1 Forward,
    /// 2 / 3 deferred (drawn as forward)
    #[serde(default = "forward_path")]
    pub rendering_path: i64,
}

fn forward_path() -> i64 {
    -1
}

/// A ParticleSystem (+ its ParticleSystemRenderer): the bsr-particles tag (psys.rs), the renderer's particle material
/// and Mesh-mode meshes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParticleT {
    pub tag: serde_json::Value,
    pub material: Option<usize>,
    pub meshes: Vec<MeshRef>,
    /// the TrailModule's material (m_Materials[1]) when the module is on
    #[serde(default)]
    pub trail_material: Option<usize>,
}

// ---------------------------------------------------------------------------------------------------------------
// Animation

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateT {
    pub name: String,
    pub clip: Option<usize>,
    pub speed: f32,
    pub cycle_offset: f32,
    pub looped: bool,
    #[serde(default)]
    pub transitions: Vec<TransitionT>,
    /// the Float parameter (name hash) the speed is multiplied by
    #[serde(default)]
    pub speed_param: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerT {
    pub default_state: usize,
    pub states: Vec<StateT>,
    pub weight: f32,
    /// checked before the current state's
    #[serde(default)]
    pub any_state: Vec<TransitionT>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerT {
    pub name: String,
    pub layers: Vec<LayerT>,
    #[serde(default)]
    pub params: Vec<ParamT>,
}

/// An AnimatorControllerParameter: the name's hash (Animator.StringToHash = the CRC-32), its type (1 Float, 3 Int, 4
/// Bool, 9 Trigger) and its default (bools / triggers 0 / 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamT {
    pub hash: u32,
    pub name: String,
    pub kind: u8,
    pub default: f32,
}

/// An AnimatorCondition: `mode` (1 If, 2 IfNot, 3 Greater, 4 Less, 6 Equals, 7 NotEqual) on the parameter `param`
/// (name hash) against `threshold`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CondT {
    pub mode: u8,
    pub param: u32,
    pub threshold: f32,
}

/// An AnimatorStateTransition. `dest`: the state entered (exit / entry selectors followed); `duration` in seconds when
/// `fixed_duration`, else a fraction of the source state's length; `offset` the destination's normalized start;
/// `exit_time` normalized (below 1: every loop; from 1 on: once); `interruption` 0 None, 1 Source, 2 Destination,
/// 3 SourceThenDestination, 4 DestinationThenSource.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionT {
    pub dest: usize,
    pub duration: f32,
    pub offset: f32,
    pub exit_time: f32,
    pub has_exit_time: bool,
    pub fixed_duration: bool,
    pub interruption: u8,
    pub can_self: bool,
    pub conditions: Vec<CondT>,
}

/// What a curve writes. `comp` is the component: of a Transform's local TRS (Euler in degrees, localEulerAnglesRaw),
/// of a material property on the renderer's animated property block (x .. w, colors r .. a in gamma like
/// Material.SetColor), or the material slot (the value indexes [`ClipT::pptr`]). Active and RendererEnabled are on
/// above 0.5; `Human(i)` is the Animator's human value i ([`crate::humanoid`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimTarget {
    Position,
    Rotation,
    Euler,
    Scale,
    Active,
    Material(String),
    MaterialColor(String),
    MaterialSlot,
    Other(String),
    Human(u16),
    /// "EmissionModule.rateOverTime.scalar" ...
    Particle(String),
    /// one of [`CAMERA_PROPERTIES`]
    Camera(String),
    RendererEnabled,
}

/// The Camera properties a clip can animate that the engine applies, as Unity's binding names: [`CameraT::ortho_size`],
/// [`CameraT::fov`], [`CameraT::near`], [`CameraT::far`].
pub const CAMERA_PROPERTIES: [&str; 4] = ["orthographic size", "field of view", "near clip plane", "far clip plane"];

/// One float curve: piecewise cubics `((a d + b) d + c) d + e` (d = time - the key's time) to the next key, as
/// Unity's streamed clips store them (dense clips become linear pieces, constant clips one key). `keys`: f32 x 5 per key
/// (time, a, b, c, e), ascending time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurveT {
    pub path: u32,
    pub target: AnimTarget,
    pub comp: u8,
    pub keys: Blob,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipT {
    pub name: String,
    pub start: f32,
    pub stop: f32,
    pub looped: bool,
    pub curves: Vec<CurveT>,
    /// pptrCurveMapping's materials
    pub pptr: Vec<Option<usize>>,
}

/// A humanoid Avatar (m_Avatar.m_Human): what turns muscle values into bone rotations ([`crate::humanoid`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AvatarT {
    pub name: String,
    /// the Avatar's path id (the converter's cache key)
    pub source: i64,
    /// the human skeleton, parents before children
    pub nodes: Vec<HumanNodeT>,
    pub axes: Vec<AxesT>,
    /// per body bone in Mecanim's order (25: Hips, Left / Right UpperLeg, LowerLeg, Foot, Spine, Chest, UpperChest,
    /// Neck, Head, Left / Right Shoulder, UpperArm, LowerArm, Hand, Toes, Eye, Jaw) its node, -1 when not mapped
    pub body: Vec<i32>,
    /// per hand: thumb, index, middle, ring, little x (proximal, intermediate, distal), node or -1
    pub hands: Vec<Vec<i32>>,
    /// the body's default-pose transform (m_RootX) and the human scale (a clip's RootT is in its units)
    pub root_t: [f32; 3],
    pub root_q: [f32; 4],
    pub scale: f32,
}

/// A human skeleton node: its transform's binding path hash, its parent (-1 the root), its axes (-1 none) and its
/// default-pose local transform.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HumanNodeT {
    pub path: u32,
    pub parent: i32,
    pub axes: i32,
    pub t: [f32; 3],
    pub q: [f32; 4],
    pub s: [f32; 3],
}

/// A human bone's Axes: the rotations before / after its degrees of freedom, the signs and limits (radians) of its x
/// (twist), y and z axes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AxesT {
    pub pre: [f32; 4],
    pub post: [f32; 4],
    pub sgn: [f32; 3],
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub length: f32,
    pub kind: u32,
}

/// A curve's value at clip time `t` (seconds); before the first key its first key's value.
pub fn eval_curve(keys: &[f32], t: f32) -> f32 {
    let n = keys.len() / 5;
    if n == 0 {
        return 0.0;
    }
    // the last key at or before t
    let (mut lo, mut hi) = (0usize, n);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if keys[mid * 5] <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let k = &keys[lo * 5..lo * 5 + 5];
    // (a streamed clip's first frame sits at -infinity)
    let d = if k[0].is_finite() { (t - k[0]).max(0.0) } else { 0.0 };
    ((k[1] * d + k[2]) * d + k[3]) * d + k[4]
}

/// The clip time a state shows `elapsed` seconds in: looped states wrap over [start, stop], others hold the ends.
pub fn clip_time(clip: &ClipT, state: &StateT, elapsed: f32) -> f32 {
    let len = (clip.stop - clip.start).max(1e-6);
    let x = elapsed * state.speed + state.cycle_offset * len;
    if state.looped || clip.looped {
        clip.start + x.rem_euclid(len)
    } else {
        clip.start + x.clamp(0.0, len)
    }
}

/// When an m_IsActive curve (a step function, as Unity's bool curves) last switched on at or before `elapsed` (the
/// state's play time); None when off at `elapsed` or on since the state began.
///
/// Vivify song-synchronizes only the ParticleSystems active when a prefab spawns (SongSynchronize skips inactive
/// children); one switched on later plays on its own clock from then: `elapsed - the last switch-on`.
pub fn last_rise(clip: &ClipT, state: &StateT, keys: &[f32], elapsed: f32) -> Option<f32> {
    let n = keys.len() / 5;
    let on = |x: f32| eval_curve(keys, x) > 0.5;
    if n == 0 || elapsed < 0.0 || !on(clip_time(clip, state, elapsed)) {
        return None;
    }
    let len = (clip.stop - clip.start).max(1e-6);
    let speed = if state.speed.abs() > 1e-6 { state.speed } else { return None };
    let looped = state.looped || clip.looped;
    // clip time -> play time within the cycle that contains `elapsed`
    let x_now = elapsed * speed + state.cycle_offset * len;
    let cycle = if looped { (x_now / len).floor() } else { 0.0 };
    let to_elapsed = |ct: f32, cyc: f32| ((ct - clip.start) + cyc * len - state.cycle_offset * len) / speed;
    let ct_now = clip_time(clip, state, elapsed);
    let times = |i: usize| keys[i * 5];
    // past the latest key at or before the current clip time
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if times(mid) <= ct_now {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let mut i = lo;
    // walk back while the curve stays on; the first segment found off ends the run
    let mut cyc = cycle;
    loop {
        while i > 0 {
            // a key's value at its own time is its constant term
            let val_on = keys[(i - 1) * 5 + 4] > 0.5;
            if !val_on {
                // the segment after it switched on: its start is the rise
                let rise = if i < n { times(i) } else { return None };
                let e = to_elapsed(rise.max(clip.start), cyc);
                return (e > 0.0).then_some(e);
            }
            i -= 1;
        }
        // on from the clip's start: before it, the previous cycle's end (looped) or the state's start
        if !looped || cyc <= 0.0 || !on(clip.stop - 1e-4) {
            let e = to_elapsed(clip.start, cyc);
            return if cyc > 0.0 && looped && e > 0.0 { Some(e) } else { None };
        }
        cyc -= 1.0;
        i = n;
    }
}

/// When `node` of a prefab instance last became active in the hierarchy at or before `elapsed`: the latest
/// [`last_rise`] of the m_IsActive curves on it and its parents, 0 when active since the spawn. `animators`: (node,
/// controller, binding path hash -> node) of the enabled Animators; `keys(clip, curve)`: that curve's keys.
pub fn activation<'a>(nodes: &[NodeT], animators: &[(usize, usize, std::collections::HashMap<u32, usize>)], tables: &PackTables, keys: &dyn Fn(usize, usize) -> &'a [f32], node: usize, elapsed: f32) -> f32 {
    let mut best = 0f32;
    let mut n = Some(node);
    while let Some(k) = n {
        for (_, ci, paths) in animators {
            let Some(ctrl) = tables.controllers.get(*ci) else { continue };
            for (&hash, _) in paths.iter().filter(|(_, &m)| m == k) {
                for layer in ctrl.layers.iter().filter(|l| l.weight > 0.0) {
                    let Some(state) = layer.states.get(layer.default_state) else { continue };
                    let Some(clip_index) = state.clip else { continue };
                    let clip = &tables.clips[clip_index];
                    for (c, _) in clip.curves.iter().enumerate().filter(|(_, cv)| cv.path == hash && cv.target == AnimTarget::Active) {
                        if let Some(r) = last_rise(clip, state, keys(clip_index, c), elapsed) {
                            best = best.max(r);
                        }
                    }
                }
            }
        }
        n = nodes.get(k).and_then(|x| x.parent);
    }
    best
}

// ---------------------------------------------------------------------------------------------------------------
// Meshes and textures

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshT {
    pub name: String,
    pub vertex_count: u32,
    /// [`VERTEX_STRIDE`] bytes per vertex
    pub vertices: Blob,
    /// u32 indices
    pub indices: Blob,
    /// (first index, index count, base vertex) of the triangle and point submeshes
    pub submeshes: Vec<(u32, u32, i32)>,
    /// per submesh: a point list (drawn only by a point-input geometry program)
    #[serde(default)]
    pub points: Vec<bool>,
    #[serde(default)]
    pub skin: Option<SkinT>,
}

/// The block-compressed formats need the device's BC feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TexFormat {
    Bc1,
    Bc3,
    Bc4,
    Bc5,
    Bc7,
    Rgba8,
    Bgra8,
    R8,
    Rg8,
    Rgba16f,
    /// unsigned (BC6H_UF16)
    Bc6h,
}

impl TexFormat {
    pub fn block_compressed(self) -> bool {
        matches!(self, TexFormat::Bc1 | TexFormat::Bc3 | TexFormat::Bc4 | TexFormat::Bc5 | TexFormat::Bc6h | TexFormat::Bc7)
    }
}

/// One level of one face as `write_texture` takes it (block rows for BC).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelT {
    /// the cubemap face or Texture2DArray slice
    pub face: u32,
    pub level: u32,
    /// the copy extent (block-aligned for BC)
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: u32,
    pub rows: u32,
    pub data: Blob,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureT {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// 1, or 6 for a cubemap
    pub faces: u32,
    /// a Texture2DArray's slice count (the levels' [`LevelT::face`]; `faces` 1); 0 for any other texture
    pub layers: u32,
    pub mips: u32,
    pub format: TexFormat,
    pub srgb: bool,
    /// FilterMode (0 point, 1 bilinear, 2 trilinear), TextureWrapMode (0 repeat, 1 clamp, 2 / 3 mirror)
    pub filter: i64,
    pub wrap_u: i64,
    pub wrap_v: i64,
    pub aniso: i64,
    pub levels: Vec<LevelT>,
    /// a RenderTexture: no levels; a render attachment materials sample like any texture
    #[serde(default)]
    pub render_target: Option<RenderTargetT>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderTargetT {
    /// m_ColorFormat, a GraphicsFormat
    pub color_format: i64,
    /// 0 (none), 16, 24 or 32
    pub depth_bits: u32,
    pub samples: u32,
    /// the VideoClip a VideoPlayer plays into it
    #[serde(default)]
    pub video: Option<usize>,
}

/// A VideoClip: the encoded file as the bundle stores it (its `.resource` stream: WebM / MP4 for a video element).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoT {
    pub name: String,
    pub data: Blob,
    /// m_OriginalPath's extension ("webm", "mp4", ...)
    pub container: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f64,
    pub frame_count: u64,
    pub srgb: bool,
}

/// A VideoPlayer: Vivify song-syncs it at InstantiatePrefab, so it plays on the song clock from the prefab's spawn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoPlayerT {
    /// None: no clip, or a URL source
    pub video: Option<usize>,
    pub enabled: bool,
    pub play_on_awake: bool,
    pub looping: bool,
    pub speed: f32,
    /// VideoRenderMode: 0 camera far plane, 1 camera near plane, 2 RenderTexture, 3 MaterialOverride, 4 API only
    pub render_mode: i64,
    pub target_texture: Option<usize>,
    /// VideoAspectRatio: 0 no scaling, 1 fit vertically, 2 fit horizontally, 3 fit inside, 4 fit outside, 5 stretch
    pub aspect: i64,
}

// ---------------------------------------------------------------------------------------------------------------
// The tables

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub programs_ok: usize,
    pub programs_failed: usize,
    pub materials: usize,
    pub materials_drawn: usize,
    pub meshes: usize,
    pub textures: usize,
    pub texture_bytes: usize,
    pub clips: usize,
    /// converter steps (ms)
    pub timings: BTreeMap<String, f64>,
    #[serde(default)]
    pub programs_dxbc: usize,
    #[serde(default)]
    pub programs_glsl: usize,
    /// the programs drawn from the GLSL path because their DXBC translation failed: "shader pass n: why"
    #[serde(default)]
    pub glsl_fallbacks: Vec<String>,
    #[serde(default)]
    pub crunched: usize,
    #[serde(default)]
    pub skinned: usize,
    #[serde(default)]
    pub texts: usize,
    #[serde(default)]
    pub videos: usize,
    #[serde(default)]
    pub render_textures: usize,
}

/// Everything the converter wrote: the small fields are the file's header, every table of [`SECTIONS`] its own JSON
/// blob in the data area, so a reader can parse one section per slice of work ([`Pack::load_section`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PackTables {
    /// A locally converted custom saber. None for ordinary Vivify maps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saber: Option<SaberInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<WallInfo>,
    pub version: u32,
    /// the Windows bundle's CRC-32 when the whole bundle was decoded
    pub windows_crc: Option<u32>,
    pub android: bool,
    pub log: Vec<String>,
    pub stats: Stats,
    /// section name -> its JSON
    pub sections: BTreeMap<String, Blob>,
    #[serde(default)]
    pub videos: Vec<VideoT>,
    #[serde(skip)]
    pub programs: Vec<Program>,
    #[serde(skip)]
    pub shaders: Vec<ShaderT>,
    #[serde(skip)]
    pub materials: Vec<MaterialEntry>,
    /// lower-case container name -> material
    #[serde(skip)]
    pub material_names: BTreeMap<String, usize>,
    /// lower-case container name -> texture ([`Request::textures`]; in the materials section)
    #[serde(skip)]
    pub texture_names: BTreeMap<String, usize>,
    /// lower-case container name -> node tree (parents before children)
    #[serde(skip)]
    pub prefabs: BTreeMap<String, Vec<NodeT>>,
    #[serde(skip)]
    pub meshes: Vec<MeshT>,
    #[serde(skip)]
    pub textures: Vec<TextureT>,
    #[serde(skip)]
    pub controllers: Vec<ControllerT>,
    #[serde(skip)]
    pub clips: Vec<ClipT>,
    /// in the animation section
    #[serde(skip)]
    pub avatars: Vec<AvatarT>,
}

/// The table sections in load order.
pub const SECTIONS: &[&str] = &["textures", "meshes", "programs", "shaders", "materials", "prefabs", "animation"];

#[derive(Serialize, Deserialize)]
struct MaterialsSection {
    materials: Vec<MaterialEntry>,
    material_names: BTreeMap<String, usize>,
    #[serde(default)]
    texture_names: BTreeMap<String, usize>,
}

#[derive(Serialize, Deserialize)]
struct AnimationSection {
    controllers: Vec<ControllerT>,
    clips: Vec<ClipT>,
    #[serde(default)]
    avatars: Vec<AvatarT>,
}

/// A pack in memory: the tables and the data area.
pub struct Pack {
    pub tables: PackTables,
    bytes: Vec<u8>,
    data_at: usize,
}

impl Pack {
    /// Reads a pack's header; the sections are read by [`Pack::load_section`] / [`Pack::load_all`].
    pub fn from_vec(bytes: Vec<u8>) -> Result<Pack, String> {
        if bytes.len() < 16 || &bytes[..8] != MAGIC {
            return Err("not a Vivify pack".into());
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != VERSION {
            return Err(format!("Vivify pack version {version}, the viewer reads {VERSION}"));
        }
        let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let json = bytes.get(16..16 + len).ok_or("Vivify pack truncated")?;
        let tables: PackTables = serde_json::from_slice(json).map_err(|e| format!("Vivify pack header: {e}"))?;
        let data_at = (16 + len).div_ceil(16) * 16;
        if data_at > bytes.len() {
            return Err("Vivify pack truncated".into());
        }
        Ok(Pack { tables, bytes, data_at })
    }

    /// Parses one section into the tables.
    pub fn load_section(&mut self, name: &str) -> Result<(), String> {
        let Some(&b) = self.tables.sections.get(name) else { return Ok(()) };
        let s = self.data_at + b.offset as usize;
        let json = self.bytes.get(s..s + b.len as usize).ok_or("Vivify pack truncated")?;
        let err = |e: serde_json::Error| format!("Vivify pack {name}: {e}");
        let t = &mut self.tables;
        match name {
            "textures" => t.textures = serde_json::from_slice(json).map_err(err)?,
            "meshes" => t.meshes = serde_json::from_slice(json).map_err(err)?,
            "programs" => t.programs = serde_json::from_slice(json).map_err(err)?,
            "shaders" => t.shaders = serde_json::from_slice(json).map_err(err)?,
            "materials" => {
                let m: MaterialsSection = serde_json::from_slice(json).map_err(err)?;
                t.materials = m.materials;
                t.material_names = m.material_names;
                t.texture_names = m.texture_names;
            }
            "prefabs" => t.prefabs = serde_json::from_slice(json).map_err(err)?,
            "animation" => {
                let a: AnimationSection = serde_json::from_slice(json).map_err(err)?;
                t.controllers = a.controllers;
                t.clips = a.clips;
                t.avatars = a.avatars;
            }
            _ => return Err(format!("unknown Vivify pack section {name}")),
        }
        Ok(())
    }

    pub fn load_all(&mut self) -> Result<(), String> {
        for s in SECTIONS {
            self.load_section(s)?;
        }
        Ok(())
    }

    /// A program's vertex and fragment WGSL.
    pub fn wgsl(&self, p: &Program) -> (&str, &str) {
        (std::str::from_utf8(self.blob(p.vertex)).unwrap_or(""), std::str::from_utf8(self.blob(p.fragment)).unwrap_or(""))
    }

    /// A geometry program's compute module ("" for the others).
    pub fn compute_wgsl(&self, p: &Program) -> &str {
        p.compute.map_or("", |b| std::str::from_utf8(self.blob(b)).unwrap_or(""))
    }

    /// A material's shader property table (empty without a shader).
    pub fn props(&self, material: usize) -> &[PropDesc] {
        self.tables.materials.get(material).and_then(|m| m.shader).and_then(|s| self.tables.shaders.get(s)).map(|s| s.props.as_slice()).unwrap_or(&[])
    }

    pub fn shader_name(&self, material: usize) -> &str {
        self.tables.materials.get(material).and_then(|m| m.shader).and_then(|s| self.tables.shaders.get(s)).map(|s| s.name.as_str()).unwrap_or("")
    }

    pub fn blob(&self, b: Blob) -> &[u8] {
        let s = self.data_at + b.offset as usize;
        self.bytes.get(s..s + b.len as usize).unwrap_or(&[])
    }

    pub fn floats(&self, b: Blob) -> Vec<f32> {
        self.blob(b).chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// A pack's data area, built while the tables are filled.
#[derive(Default)]
pub struct PackWriter {
    pub data: Vec<u8>,
}

impl PackWriter {
    /// Appends bytes, 4-aligned.
    pub fn blob(&mut self, bytes: &[u8]) -> Blob {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let offset = self.data.len() as u64;
        self.data.extend_from_slice(bytes);
        Blob { offset, len: bytes.len() as u64 }
    }

    pub fn floats(&mut self, values: &[f32]) -> Blob {
        let mut bytes = Vec::with_capacity(values.len() * 4);
        for v in values {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        self.blob(&bytes)
    }

    /// The pack file: the sections' JSON appended to the data area, then the header.
    pub fn finish(mut self, tables: &PackTables) -> Vec<u8> {
        let mut head = PackTables {
            version: tables.version,
            windows_crc: tables.windows_crc,
            android: tables.android,
            log: tables.log.clone(),
            stats: tables.stats.clone(),
            videos: tables.videos.clone(),
            saber: tables.saber.clone(),
            note: tables.note.clone(),
            wall: tables.wall.clone(),
            ..Default::default()
        };
        fn ser<T: Serialize>(v: &T) -> Vec<u8> {
            serde_json::to_vec(v).expect("pack section serialize")
        }
        for name in SECTIONS {
            let json = match *name {
                "textures" => ser(&tables.textures),
                "meshes" => ser(&tables.meshes),
                "programs" => ser(&tables.programs),
                "shaders" => ser(&tables.shaders),
                "materials" => ser(&MaterialsSection { materials: tables.materials.clone(), material_names: tables.material_names.clone(), texture_names: tables.texture_names.clone() }),
                "prefabs" => ser(&tables.prefabs),
                "animation" => ser(&AnimationSection { controllers: tables.controllers.clone(), clips: tables.clips.clone(), avatars: tables.avatars.clone() }),
                _ => unreachable!(),
            };
            head.sections.insert(name.to_string(), self.blob(&json));
        }
        let json = serde_json::to_vec(&head).expect("pack header serialize");
        let data_at = (16 + json.len()).div_ceil(16) * 16;
        let mut out = Vec::with_capacity(data_at + self.data.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&json);
        out.resize(data_at, 0);
        out.extend_from_slice(&self.data);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_by_game_version() {
        assert!(text_drawn(Some("1.40.8_7379")));
        assert!(text_drawn(Some("1.29.1_4575554838")));
        assert!(text_drawn(Some("1.42.0")));
        assert!(!text_drawn(Some("1.42.1_123")));
        assert!(!text_drawn(Some("1.44.1_20239")));
        assert!(text_drawn(None));
        assert!(text_drawn(Some("")));
    }

    /// A pack's layout with a prefabs section holding `prefabs`.
    fn prefabs_pack(prefabs: &str) -> Vec<u8> {
        let head = format!("{{\"sections\":{{\"prefabs\":{{\"offset\":0,\"len\":{}}}}}}}", prefabs.len());
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&VERSION.to_le_bytes());
        b.extend_from_slice(&(head.len() as u32).to_le_bytes());
        b.extend_from_slice(head.as_bytes());
        while !b.len().is_multiple_of(16) {
            b.push(0);
        }
        b.extend_from_slice(prefabs.as_bytes());
        b
    }

    #[test]
    fn packs_with_text() {
        assert!(has_text(&prefabs_pack("[{\"kind\":\"text\",\"x\":1}]")));
        assert!(!has_text(&prefabs_pack("[{\"kind\":\"mesh\"}]")));
        assert!(has_text(MAGIC));
        let mut cut = prefabs_pack("[{\"kind\":\"mesh\"}]");
        cut.truncate(cut.len() - 1);
        assert!(has_text(&cut));
        // No text: kept for any replay; text: only for the same game version's text gate.
        assert!(Content::new(Some("1.40.8_1"), false).fits(Some("1.44.1_1")));
        assert!(!Content::new(Some("1.40.8_1"), true).fits(Some("1.44.1_1")));
        assert!(Content::new(Some("1.44.0"), true).fits(Some("1.44.1_1")));
        assert!(Content::new(None, true).fits(Some("1.40.8")));
    }

    /// The header carries the videos (the writer lists the header's fields one by one).
    #[test]
    fn header_round_trip_keeps_videos() {
        let mut w = PackWriter::default();
        let data = w.blob(b"webm bytes");
        let tables = PackTables {
            version: VERSION,
            videos: vec![VideoT { name: "v".into(), data, container: "webm".into(), width: 4, height: 2, frame_rate: 60.0, frame_count: 9, srgb: true }],
            ..Default::default()
        };
        let p = Pack::from_vec(w.finish(&tables)).unwrap();
        assert_eq!(p.tables.videos.len(), 1);
        assert_eq!(p.blob(p.tables.videos[0].data), b"webm bytes");
    }

    /// A Renderer.enabled curve survives the pack, and a pack of the previous version is refused.
    #[test]
    fn renderer_enabled_round_trip_and_version_19_refused() {
        let mut w = PackWriter::default();
        let keys = w.floats(&[0.0, 0.0, 0.0, 0.0, 1.0, 150.0, 0.0, 0.0, 0.0, 0.0]);
        let tables = PackTables {
            version: VERSION,
            clips: vec![ClipT { name: "Spacescene02Fullmove".into(), start: 0.0, stop: 226.9, looped: true, curves: vec![CurveT { path: 3, target: AnimTarget::RendererEnabled, comp: 0, keys }], pptr: vec![] }],
            ..Default::default()
        };
        let bytes = w.finish(&tables);
        let mut p = Pack::from_vec(bytes.clone()).unwrap();
        p.load_all().unwrap();
        let c = &p.tables.clips[0].curves[0];
        assert_eq!(c.target, AnimTarget::RendererEnabled);
        let k = p.floats(c.keys);
        assert_eq!((eval_curve(&k, 10.0), eval_curve(&k, 151.0)), (1.0, 0.0));
        assert_eq!(VERSION, 20);
        let mut old = bytes;
        old[8..12].copy_from_slice(&19u32.to_le_bytes());
        assert_eq!(Pack::from_vec(old).err().unwrap(), "Vivify pack version 19, the viewer reads 20");
    }

    #[test]
    fn pack_round_trip() {
        let mut w = PackWriter::default();
        let keys = w.floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 0.0, 4.0]);
        let tables = PackTables {
            version: VERSION,
            clips: vec![ClipT { name: "c".into(), start: 0.0, stop: 2.0, looped: false, curves: vec![CurveT { path: 7, target: AnimTarget::Position, comp: 1, keys }], pptr: vec![] }],
            ..Default::default()
        };
        let bytes = w.finish(&tables);
        let mut p = Pack::from_vec(bytes).unwrap();
        assert!(p.tables.clips.is_empty());
        p.load_all().unwrap();
        let k = p.floats(p.tables.clips[0].curves[0].keys);
        // (a, b, c, e) = (0, 0, 1, 0): the value t over [0, 2), then a constant 4
        assert_eq!(eval_curve(&k, 0.5), 0.5);
        assert_eq!(eval_curve(&k, -1.0), 0.0);
        assert_eq!(eval_curve(&k, 3.0), 4.0);
        assert_eq!(p.tables.clips[0].curves[0].target, AnimTarget::Position);
    }

    #[test]
    fn clip_times() {
        let clip = ClipT { name: String::new(), start: 0.0, stop: 10.0, looped: false, curves: vec![], pptr: vec![] };
        let held = StateT { name: String::new(), clip: Some(0), speed: 1.0, cycle_offset: 0.0, looped: false, transitions: vec![], speed_param: None };
        let looped = StateT { looped: true, ..held.clone() };
        assert_eq!(clip_time(&clip, &held, 12.0), 10.0);
        assert_eq!(clip_time(&clip, &looped, 12.0), 2.0);
        assert_eq!(clip_time(&clip, &held, -1.0), 0.0);
    }

    #[test]
    fn activity_rises() {
        // a step curve: off from 0, on at 4, off at 6, on at 8 (keys: time, a, b, c, e)
        let keys = [0.0, 0.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 1.0, 6.0, 0.0, 0.0, 0.0, 0.0, 8.0, 0.0, 0.0, 0.0, 1.0];
        let clip = ClipT { name: String::new(), start: 0.0, stop: 10.0, looped: false, curves: vec![], pptr: vec![] };
        let held = StateT { name: String::new(), clip: Some(0), speed: 1.0, cycle_offset: 0.0, looped: false, transitions: vec![], speed_param: None };
        assert_eq!(last_rise(&clip, &held, &keys, 3.0), None);
        assert_eq!(last_rise(&clip, &held, &keys, 5.0), Some(4.0));
        assert_eq!(last_rise(&clip, &held, &keys, 7.0), None);
        assert_eq!(last_rise(&clip, &held, &keys, 9.5), Some(8.0));
        // held past the clip's end: still the rise at 8
        assert_eq!(last_rise(&clip, &held, &keys, 30.0), Some(8.0));
        // on from the start: never switched on
        let on = [0.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(last_rise(&clip, &held, &on, 5.0), None);
        // looped: on during [8, 10) and [0, 4) of the next cycle is off, so at 12 (clip 2) it's off; at 18.5: rise at 18
        let looped = StateT { looped: true, ..held.clone() };
        assert_eq!(last_rise(&clip, &looped, &keys, 12.0), None);
        assert_eq!(last_rise(&clip, &looped, &keys, 18.5), Some(18.0));
        // a looped curve on at the clip's start whose previous cycle ended on: the run continues back into it
        let wrap = [0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 0.0, 0.0, 7.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(last_rise(&clip, &looped, &wrap, 11.0), Some(7.0));
        // speed 2: the clip's 8 is play time 4
        let fast = StateT { speed: 2.0, ..held.clone() };
        assert_eq!(last_rise(&clip, &fast, &keys, 4.5), Some(4.0));
    }
}

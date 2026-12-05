//! Vivify map bundles (Unity AssetBundles; the game loads `bundleWindows2021.vivify` and `LoadAsset`s every container
//! name) read without Unity and converted into a [`pack`], the format the viewer draws.
//!
//! [`pack`], [`animator`], [`humanoid`] and [`tess`] are what the viewer runs (`default-features = false`: no naga, no
//! LZMA); the converter is feature `convert`.

pub mod animator;
pub mod humanoid;
pub mod pack;
pub mod tess;

#[cfg(feature = "convert")]
pub mod anim;
#[cfg(feature = "convert")]
pub mod assets;
#[cfg(feature = "convert")]
pub mod bundle;
#[cfg(feature = "convert")]
pub mod convert;
#[cfg(feature = "convert")]
pub mod crunch;
#[cfg(feature = "convert")]
pub mod custom;
#[cfg(feature = "convert")]
pub mod dxbc;
#[cfg(feature = "convert")]
pub mod glsl;
#[cfg(feature = "convert")]
pub mod lzma;
#[cfg(feature = "convert")]
pub mod psys;
#[cfg(feature = "convert")]
pub mod reader;
#[cfg(feature = "convert")]
pub mod scene;
#[cfg(feature = "convert")]
pub mod serialized;
#[cfg(feature = "convert")]
pub mod shader;
#[cfg(feature = "convert")]
pub mod text;
#[cfg(feature = "convert")]
pub mod value;

#[cfg(feature = "convert")]
use std::collections::HashMap;

#[cfg(feature = "convert")]
pub use value::Value;

#[derive(Debug)]
pub enum Error {
    Eof,
    Format(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Eof => write!(f, "unexpected end of data"),
            Error::Format(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

/// Unity class ids the viewer cares about.
pub mod class {
    pub const GAME_OBJECT: i32 = 1;
    pub const TRANSFORM: i32 = 4;
    pub const CAMERA: i32 = 20;
    pub const MATERIAL: i32 = 21;
    pub const MESH_RENDERER: i32 = 23;
    pub const TEXTURE_2D: i32 = 28;
    pub const MESH_FILTER: i32 = 33;
    pub const MESH: i32 = 43;
    pub const SHADER: i32 = 48;
    pub const TEXT_ASSET: i32 = 49;
    pub const ANIMATION_CLIP: i32 = 74;
    pub const ANIMATOR_CONTROLLER: i32 = 91;
    pub const ANIMATOR: i32 = 95;
    pub const TEXT_MESH: i32 = 102;
    pub const LIGHT: i32 = 108;
    pub const ANIMATION: i32 = 111;
    pub const MONO_BEHAVIOUR: i32 = 114;
    pub const MONO_SCRIPT: i32 = 115;
    pub const TEXTURE_3D: i32 = 117;
    pub const FONT: i32 = 128;
    pub const SKINNED_MESH_RENDERER: i32 = 137;
    pub const ASSET_BUNDLE: i32 = 142;
    pub const AVATAR: i32 = 90;
    pub const PARTICLE_SYSTEM: i32 = 198;
    pub const PARTICLE_SYSTEM_RENDERER: i32 = 199;
    pub const SPRITE: i32 = 213;
    pub const RECT_TRANSFORM: i32 = 224;
    pub const LINE_RENDERER: i32 = 120;
    pub const TRAIL_RENDERER: i32 = 96;
    pub const REFLECTION_PROBE: i32 = 215;
    pub const VIDEO_PLAYER: i32 = 328;
    pub const VIDEO_CLIP: i32 = 329;
    pub const PARTICLE_SYSTEM_FORCE_FIELD: i32 = 330;
    pub const CUBEMAP: i32 = 89;
    pub const RENDER_TEXTURE: i32 = 84;
    pub const TEXTURE_2D_ARRAY: i32 = 187;
    pub const CUSTOM_RENDER_TEXTURE: i32 = 86;
    pub const AUDIO_CLIP: i32 = 83;
    pub const AUDIO_SOURCE: i32 = 82;

    pub fn name(id: i32) -> &'static str {
        match id {
            1 => "GameObject",
            4 => "Transform",
            20 => "Camera",
            21 => "Material",
            23 => "MeshRenderer",
            25 => "Renderer",
            28 => "Texture2D",
            33 => "MeshFilter",
            43 => "Mesh",
            48 => "Shader",
            49 => "TextAsset",
            54 => "Rigidbody",
            64 => "MeshCollider",
            65 => "BoxCollider",
            74 => "AnimationClip",
            82 => "AudioSource",
            83 => "AudioClip",
            84 => "RenderTexture",
            89 => "Cubemap",
            90 => "Avatar",
            91 => "AnimatorController",
            95 => "Animator",
            96 => "TrailRenderer",
            102 => "TextMesh",
            104 => "RenderSettings",
            108 => "Light",
            111 => "Animation",
            114 => "MonoBehaviour",
            115 => "MonoScript",
            117 => "Texture3D",
            120 => "LineRenderer",
            128 => "Font",
            135 => "SphereCollider",
            136 => "CapsuleCollider",
            137 => "SkinnedMeshRenderer",
            142 => "AssetBundle",
            198 => "ParticleSystem",
            199 => "ParticleSystemRenderer",
            205 => "LODGroup",
            212 => "SpriteRenderer",
            213 => "Sprite",
            215 => "ReflectionProbe",
            221 => "AnimatorOverrideController",
            222 => "CanvasRenderer",
            223 => "Canvas",
            224 => "RectTransform",
            225 => "CanvasGroup",
            320 => "PlayableDirector",
            328 => "VideoPlayer",
            329 => "VideoClip",
            330 => "ParticleSystemForceField",
            331 => "SpriteMask",
            1953259897 => "TerrainData",
            86 => "CustomRenderTexture",
            187 => "Texture2DArray",
            _ => "?",
        }
    }
}

/// A loaded bundle: its serialized files and the container (asset name -> object).
#[cfg(feature = "convert")]
pub struct AssetBundle {
    pub bundle: bundle::Bundle,
    pub files: Vec<(String, serialized::SerializedFile)>,
    /// (lower-case container name, file index, path id)
    pub container: Vec<(String, usize, i64)>,
    index: HashMap<(usize, i64), usize>,
}

/// (file index in `AssetBundle::files`, path id)
pub type ObjRef = (usize, i64);

/// The Windows bundle's nodes: everything but the `.resource` streams (video / audio data, read only on demand).
#[cfg(feature = "convert")]
pub fn keep_drawable(n: &bundle::Node) -> bool {
    !n.path.ends_with(".resource")
}

/// The Android bundle's nodes: the serialized files (its shaders).
#[cfg(feature = "convert")]
pub fn keep_serialized(n: &bundle::Node) -> bool {
    !n.path.ends_with(".resS") && !n.path.ends_with(".resource")
}

#[cfg(feature = "convert")]
impl AssetBundle {
    pub fn parse(bytes: &[u8]) -> Result<AssetBundle, Error> {
        AssetBundle::parse_nodes(bytes, &|_| true)
    }

    /// [`AssetBundle::parse`] decoding only what `keep` needs ([`bundle::Bundle::parse_nodes`]).
    pub fn parse_nodes(bytes: &[u8], keep: &dyn Fn(&bundle::Node) -> bool) -> Result<AssetBundle, Error> {
        let bundle = bundle::Bundle::parse_nodes(bytes, keep)?;
        AssetBundle::from_bundle(bundle, keep)
    }

    pub fn from_bundle(bundle: bundle::Bundle, keep: &dyn Fn(&bundle::Node) -> bool) -> Result<AssetBundle, Error> {
        let mut files = Vec::new();
        for n in &bundle.nodes {
            if !keep_serialized(n) || !keep(n) {
                continue;
            }
            let f = serialized::SerializedFile::parse(bundle.node_data(n)).map_err(|e| Error::Format(format!("{}: {e}", n.path)))?;
            files.push((n.path.clone(), f));
        }
        let mut index = HashMap::new();
        for (fi, (_, f)) in files.iter().enumerate() {
            for (oi, o) in f.objects.iter().enumerate() {
                index.insert((fi, o.path_id), oi);
            }
        }
        let mut ab = AssetBundle { bundle, files, container: Vec::new(), index };
        for fi in 0..ab.files.len() {
            let objs: Vec<_> = ab.files[fi].1.objects.iter().filter(|o| o.class_id == class::ASSET_BUNDLE).cloned().collect();
            for o in objs {
                let v = ab.files[fi].1.read(&o)?;
                // vector<pair<string, AssetInfo>>, read as a map
                let Some(Value::Map(pairs)) = v.get("m_Container") else { continue };
                for (k, info) in pairs {
                    let (file_id, path_id) = info.get("asset").map_or((0, 0), |a| a.pptr());
                    if let Some(t) = ab.resolve_file(fi, file_id) {
                        ab.container.push((k.as_str().unwrap_or("").to_string(), t, path_id));
                    }
                }
            }
        }
        Ok(ab)
    }

    /// The file a PPtr's m_FileID names, seen from file `from` (0 = itself, n = externals[n-1]).
    pub fn resolve_file(&self, from: usize, file_id: i64) -> Option<usize> {
        if file_id == 0 {
            return Some(from);
        }
        let ext = self.files[from].1.externals.get(file_id as usize - 1)?;
        let name = ext.path.rsplit('/').next().unwrap_or(&ext.path).to_ascii_lowercase();
        self.files.iter().position(|(p, _)| p.to_ascii_lowercase() == name)
    }

    pub fn resolve(&self, from: usize, pptr: &Value) -> Option<ObjRef> {
        let (file_id, path_id) = pptr.pptr();
        if path_id == 0 {
            return None;
        }
        Some((self.resolve_file(from, file_id)?, path_id))
    }

    pub fn info(&self, r: ObjRef) -> Option<&serialized::ObjectInfo> {
        let oi = *self.index.get(&r)?;
        Some(&self.files[r.0].1.objects[oi])
    }

    pub fn class_of(&self, r: ObjRef) -> i32 {
        self.info(r).map(|o| o.class_id).unwrap_or(-1)
    }

    pub fn read(&self, r: ObjRef) -> Result<Value, Error> {
        let o = self.info(r).ok_or_else(|| Error::Format(format!("no object {r:?}")))?;
        self.files[r.0].1.read(o)
    }

    pub fn find(&self, name: &str) -> Option<ObjRef> {
        let lname = name.to_ascii_lowercase();
        self.container.iter().find(|(n, _, _)| *n == lname).map(|(_, f, p)| (*f, *p))
    }

    /// All objects: (file, info).
    pub fn objects(&self) -> impl Iterator<Item = (usize, &serialized::ObjectInfo)> {
        self.files.iter().enumerate().flat_map(|(fi, (_, f))| f.objects.iter().map(move |o| (fi, o)))
    }

    /// A StreamingInfo's bytes in the bundle's resource node.
    pub fn stream(&self, si: &Value) -> Option<&[u8]> {
        let path = si.s("path");
        if path.is_empty() {
            return None;
        }
        let off = si.i("offset").max(0) as usize;
        let size = si.i("size").max(0) as usize;
        self.bundle.resource(path)?.get(off..off + size)
    }

    /// The path id of a PPtr into Unity's built-in resources (Cube, Sphere, Quad ...: the engine's built-in meshes).
    pub(crate) fn builtin(&self, from: usize, pptr: &Value) -> Option<i64> {
        let (file_id, path_id) = pptr.pptr();
        let ext = self.files.get(from)?.1.externals.get((file_id - 1).max(0) as usize)?;
        (file_id > 0 && ext.path.to_ascii_lowercase().contains("unity default resources")).then_some(path_id)
    }
}

/// The IEEE CRC-32: Unity's bundle CRC (reported, not enforced), Animator.StringToHash and binding path hashes.
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

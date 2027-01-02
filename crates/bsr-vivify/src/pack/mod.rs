mod animation;
mod anonymous;
mod custom;
mod forward_add;
mod material;
mod node;
mod program;
mod request;
mod resources;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use animation::*;
pub use anonymous::anonymous;
pub use custom::*;
pub use forward_add::*;
pub use material::*;
pub use node::*;
pub use program::*;
pub use request::*;
pub use resources::*;

pub const MAGIC: &[u8; 8] = b"BSRVIVPK";

/// a reader refuses other versions rather than misread them
pub const VERSION: u32 = 27;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub offset: u64,
    pub len: u64,
}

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
    /// ms
    pub timings: BTreeMap<String, f64>,
    #[serde(default)]
    pub programs_dxbc: usize,
    #[serde(default)]
    pub programs_glsl: usize,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PackTables {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saber: Option<SaberInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<WallInfo>,
    pub version: u32,
    /// when the whole bundle was decoded
    pub windows_crc: Option<u32>,
    pub android: bool,
    pub log: Vec<String>,
    pub stats: Stats,
    pub sections: BTreeMap<String, Blob>,
    #[serde(default)]
    pub videos: Vec<VideoClip>,
    #[serde(skip)]
    pub programs: Vec<Program>,
    #[serde(skip)]
    pub shaders: Vec<Shader>,
    #[serde(skip)]
    pub materials: Vec<MaterialEntry>,
    #[serde(skip)]
    pub material_names: BTreeMap<String, usize>,
    #[serde(skip)]
    pub material_follows: Vec<MaterialFollow>,
    #[serde(skip)]
    pub texture_names: BTreeMap<String, usize>,
    /// parents before children
    #[serde(skip)]
    pub prefabs: BTreeMap<String, Vec<Node>>,
    #[serde(skip)]
    pub meshes: Vec<Mesh>,
    #[serde(skip)]
    pub textures: Vec<Texture>,
    #[serde(skip)]
    pub controllers: Vec<AnimatorController>,
    #[serde(skip)]
    pub clips: Vec<Clip>,
    #[serde(skip)]
    pub avatars: Vec<Avatar>,
}

/// in load order
pub const SECTIONS: &[&str] = &[
    "textures",
    "meshes",
    "programs",
    "shaders",
    "materials",
    "prefabs",
    "animation",
];

/// A renderer's copy of a material Unity draws as the asset plus a property block: the asset's
/// events reach it, except on the block's properties.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialFollow {
    pub variant: usize,
    pub material: usize,
    pub block: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct MaterialsSection {
    materials: Vec<MaterialEntry>,
    material_names: BTreeMap<String, usize>,
    #[serde(default)]
    material_follows: Vec<MaterialFollow>,
    #[serde(default)]
    texture_names: BTreeMap<String, usize>,
}

#[derive(Serialize, Deserialize)]
struct AnimationSection {
    controllers: Vec<AnimatorController>,
    clips: Vec<Clip>,
    #[serde(default)]
    avatars: Vec<Avatar>,
}

pub struct Pack {
    pub tables: PackTables,
    bytes: Vec<u8>,
    data_at: usize,
}

impl Pack {
    pub fn from_vec(bytes: Vec<u8>) -> Result<Pack, String> {
        if bytes.len() < 16 || &bytes[..8] != MAGIC {
            return Err("not a Vivify pack".into());
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != VERSION {
            return Err(format!(
                "Vivify pack version {version}, the viewer reads {VERSION}"
            ));
        }
        let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let json = bytes.get(16..16 + len).ok_or("Vivify pack truncated")?;
        let tables: PackTables =
            serde_json::from_slice(json).map_err(|e| format!("Vivify pack header: {e}"))?;
        let data_at = (16 + len).div_ceil(16) * 16;
        if data_at > bytes.len() {
            return Err("Vivify pack truncated".into());
        }
        Ok(Pack {
            tables,
            bytes,
            data_at,
        })
    }

    pub fn load_section(&mut self, name: &str) -> Result<(), String> {
        let Some(&b) = self.tables.sections.get(name) else {
            return Ok(());
        };
        let s = self.data_at + b.offset as usize;
        let json = self
            .bytes
            .get(s..s + b.len as usize)
            .ok_or("Vivify pack truncated")?;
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
                t.material_follows = m.material_follows;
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

    pub fn wgsl(&self, p: &Program) -> (&str, &str) {
        (
            std::str::from_utf8(self.blob(p.vertex)).unwrap_or(""),
            std::str::from_utf8(self.blob(p.fragment)).unwrap_or(""),
        )
    }

    pub fn compute_wgsl(&self, p: &Program) -> &str {
        p.compute
            .map_or("", |b| std::str::from_utf8(self.blob(b)).unwrap_or(""))
    }

    pub fn props(&self, material: usize) -> &[PropDesc] {
        self.tables
            .materials
            .get(material)
            .and_then(|m| m.shader)
            .and_then(|s| self.tables.shaders.get(s))
            .map(|s| s.props.as_slice())
            .unwrap_or(&[])
    }

    pub fn shader_name(&self, material: usize) -> &str {
        self.tables
            .materials
            .get(material)
            .and_then(|m| m.shader)
            .and_then(|s| self.tables.shaders.get(s))
            .map(|s| s.name.as_str())
            .unwrap_or("")
    }

    pub fn blob(&self, b: Blob) -> &[u8] {
        let s = self.data_at + b.offset as usize;
        self.bytes.get(s..s + b.len as usize).unwrap_or(&[])
    }

    pub fn floats(&self, b: Blob) -> Vec<f32> {
        self.blob(b)
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

#[derive(Default)]
pub struct PackWriter {
    pub data: Vec<u8>,
}

impl PackWriter {
    pub fn blob(&mut self, bytes: &[u8]) -> Blob {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let offset = self.data.len() as u64;
        self.data.extend_from_slice(bytes);
        Blob {
            offset,
            len: bytes.len() as u64,
        }
    }

    pub fn floats(&mut self, values: &[f32]) -> Blob {
        let mut bytes = Vec::with_capacity(values.len() * 4);
        for v in values {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        self.blob(&bytes)
    }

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
                "materials" => ser(&MaterialsSection {
                    materials: tables.materials.clone(),
                    material_names: tables.material_names.clone(),
                    material_follows: tables.material_follows.clone(),
                    texture_names: tables.texture_names.clone(),
                }),
                "prefabs" => ser(&tables.prefabs),
                "animation" => ser(&AnimationSection {
                    controllers: tables.controllers.clone(),
                    clips: tables.clips.clone(),
                    avatars: tables.avatars.clone(),
                }),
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
    use crate::runtime::clip::eval_curve;

    #[test]
    fn header_round_trip_keeps_videos() {
        let mut w = PackWriter::default();
        let data = w.blob(b"webm bytes");
        let tables = PackTables {
            version: VERSION,
            videos: vec![VideoClip {
                name: "v".into(),
                data,
                container: "webm".into(),
                width: 4,
                height: 2,
                frame_rate: 60.0,
                frame_count: 9,
                srgb: true,
            }],
            ..Default::default()
        };
        let p = Pack::from_vec(w.finish(&tables)).unwrap();
        assert_eq!(p.tables.videos.len(), 1);
        assert_eq!(p.blob(p.tables.videos[0].data), b"webm bytes");
    }

    #[test]
    fn an_anonymous_pack_keeps_its_data_and_loses_its_names() {
        let mut w = PackWriter::default();
        let (vertices, indices) = (w.blob(b"vertices"), w.blob(b"indices!"));
        let mut tables = PackTables {
            version: VERSION,
            log: vec!["SecretShader: no fallback".into()],
            meshes: vec![Mesh {
                name: "SecretBlade".into(),
                vertex_count: 1,
                vertices,
                indices,
                submeshes: vec![(0, 2, 0)],
                points: Vec::new(),
                skin: None,
            }],
            shaders: vec![Shader {
                name: "Secret/Shader".into(),
                props: Vec::new(),
                load_order: 0,
            }],
            ..Default::default()
        };
        tables.saber = Some(SaberInfo {
            name: "Shown".into(),
            ..Default::default()
        });
        let bytes = anonymous(w.finish(&tables)).unwrap();
        assert!(!bytes.windows(6).any(|b| b == b"Secret"));
        let mut pack = Pack::from_vec(bytes).unwrap();
        pack.load_all().unwrap();
        assert_eq!(pack.tables.saber.as_ref().unwrap().name, "Shown");
        let mesh = &pack.tables.meshes[0];
        assert_eq!(mesh.submeshes, [(0, 2, 0)]);
        assert_eq!(pack.blob(mesh.vertices), b"vertices");
        assert_eq!(pack.blob(mesh.indices), b"indices!");
    }

    #[test]
    fn renderer_enabled_round_trip_and_version_19_refused() {
        let mut w = PackWriter::default();
        let keys = w.floats(&[0.0, 0.0, 0.0, 0.0, 1.0, 150.0, 0.0, 0.0, 0.0, 0.0]);
        let tables = PackTables {
            version: VERSION,
            clips: vec![Clip {
                name: "Spacescene02Fullmove".into(),
                start: 0.0,
                stop: 226.9,
                looped: true,
                curves: vec![Curve {
                    path: 3,
                    target: AnimTarget::RendererEnabled,
                    comp: 0,
                    keys,
                }],
                pptr: vec![],
                sprites: vec![],
                frames: vec![],
            }],
            ..Default::default()
        };
        let bytes = w.finish(&tables);
        let mut p = Pack::from_vec(bytes.clone()).unwrap();
        p.load_all().unwrap();
        let c = &p.tables.clips[0].curves[0];
        assert_eq!(c.target, AnimTarget::RendererEnabled);
        let k = p.floats(c.keys);
        assert_eq!((eval_curve(&k, 10.0), eval_curve(&k, 151.0)), (1.0, 0.0));
        assert_eq!(VERSION, 27);
        let mut old = bytes;
        old[8..12].copy_from_slice(&19u32.to_le_bytes());
        assert_eq!(
            Pack::from_vec(old).err().unwrap(),
            "Vivify pack version 19, the viewer reads 27"
        );
    }

    #[test]
    fn pack_round_trip() {
        let mut w = PackWriter::default();
        let keys = w.floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 0.0, 4.0]);
        let tables = PackTables {
            version: VERSION,
            clips: vec![Clip {
                name: "c".into(),
                start: 0.0,
                stop: 2.0,
                looped: false,
                curves: vec![Curve {
                    path: 7,
                    target: AnimTarget::Position,
                    comp: 1,
                    keys,
                }],
                pptr: vec![],
                sprites: vec![],
                frames: vec![],
            }],
            ..Default::default()
        };
        let bytes = w.finish(&tables);
        let mut p = Pack::from_vec(bytes).unwrap();
        assert!(p.tables.clips.is_empty());
        p.load_all().unwrap();
        let k = p.floats(p.tables.clips[0].curves[0].keys);
        assert_eq!(eval_curve(&k, 0.5), 0.5);
        assert_eq!(eval_curve(&k, -1.0), 0.0);
        assert_eq!(eval_curve(&k, 3.0), 4.0);
        assert_eq!(p.tables.clips[0].curves[0].target, AnimTarget::Position);
    }

    #[test]
    fn sprite_frames_and_material_follows_round_trip() {
        let mut w = PackWriter::default();
        let keys = w.floats(&[0.0, 0.0, 0.0, 0.0, 1.0]);
        let tables = PackTables {
            version: VERSION,
            clips: vec![Clip {
                name: "Ralsei".into(),
                start: 0.0,
                stop: 1.0,
                looped: true,
                curves: vec![Curve {
                    path: 0,
                    target: AnimTarget::RendererSprite,
                    comp: 0,
                    keys,
                }],
                pptr: vec![None, None],
                sprites: vec![None, None],
                frames: vec![Some(4), None],
            }],
            material_follows: vec![MaterialFollow {
                variant: 9,
                material: 2,
                block: vec!["_MainTex".into()],
            }],
            ..Default::default()
        };
        let mut p = Pack::from_vec(w.finish(&tables)).unwrap();
        p.load_all().unwrap();
        assert_eq!(
            p.tables.clips[0].curves[0].target,
            AnimTarget::RendererSprite
        );
        assert_eq!(p.tables.clips[0].frames, vec![Some(4), None]);
        assert_eq!(p.tables.material_follows, tables.material_follows);
    }
}

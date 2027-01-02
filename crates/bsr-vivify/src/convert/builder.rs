use std::collections::HashMap;
use std::rc::Rc;

use super::programs::{DxbcKey, FoldKey, ShaderPrograms, ShapeKey};
use crate::assets::text::Font;
use crate::assets::Prefab;
use crate::pack::{self, AddLight, AddShadow, PackTables, PackWriter, Program, RenderStateDesc};
use crate::{class, AssetBundle, ObjRef, Value};

pub(super) fn push_unique(list: &mut Vec<String>, line: String) {
    if !list.contains(&line) {
        list.push(line);
    }
}

#[derive(Debug, Clone)]
pub struct PendingPass {
    pub material: usize,
    pub at: usize,
    pub grabs_at: usize,
    pub shader_ref: ObjRef,
    pub shader: String,
    pub pass: usize,
    pub enabled: Vec<String>,
    pub state: RenderStateDesc,
    pub light_mode: String,
    pub why: String,
}

/// TerrainData, pixel error bits, the origins' bits
type TerrainKey = (ObjRef, u32, Vec<[u32; 3]>);

pub(crate) struct Builder<'a> {
    pub win: &'a AssetBundle,
    pub(super) android_src: Option<&'a [u8]>,
    pub(super) android: Option<Result<AssetBundle, String>>,
    pub android_ms: Option<(f64, f64)>,
    pub out: PackTables,
    pub writer: PackWriter,
    pub(super) mesh_index: HashMap<ObjRef, usize>,
    pub(super) collider_meshes: HashMap<ObjRef, Option<pack::ColliderMesh>>,
    pub(super) texture_index: HashMap<ObjRef, Option<usize>>,
    pub material_index: HashMap<ObjRef, usize>,
    pub(super) patched_index: HashMap<(ObjRef, super::materials::MaterialVariant), usize>,
    pub(super) shader_index: HashMap<ObjRef, usize>,
    pub(super) program_index: HashMap<(i64, usize), Result<usize, String>>,
    pub(super) dxbc_index: HashMap<DxbcKey, Result<usize, String>>,
    pub(super) dxbc_folded: HashMap<(DxbcKey, FoldKey), Result<usize, String>>,
    pub(super) dxbc_arrays: HashMap<(DxbcKey, FoldKey, ShapeKey), Option<usize>>,
    pub(super) program_texts: HashMap<(String, String, String, String), usize>,
    pub(super) windows_cache: HashMap<i64, Option<Rc<ShaderPrograms>>>,
    pub(super) android_cache: HashMap<i64, Option<Rc<ShaderPrograms>>>,
    pub shaders: Option<String>,
    pub dxbc_ms: f64,
    pub(super) failures: std::collections::HashSet<(String, usize)>,
    pub controller_index: HashMap<ObjRef, Option<usize>>,
    pub clip_index: HashMap<ObjRef, Option<usize>>,
    pub(super) android_shaders: Option<HashMap<i64, ObjRef>>,
    pub convert_ms: f64,
    pub anim_ms: f64,
    pub crunch_ms: f64,
    pub text_ms: f64,
    pub(super) scripts: HashMap<ObjRef, String>,
    pub(super) fonts: HashMap<ObjRef, Result<Font, String>>,
    pub game_version: Option<String>,
    pub defer_glsl: bool,
    pub pending: Vec<PendingPass>,
    pub property_names: Option<HashMap<u32, String>>,
    pub(super) video_index: HashMap<ObjRef, Option<usize>>,
    pub video_streams: Vec<(usize, String, u64, u64)>,
    pub now: &'a dyn Fn() -> f64,
    pub(super) builtin_caster: Option<usize>,
    pub switch_keywords: HashMap<ObjRef, Vec<String>>,
    pub runtime_textures: HashMap<ObjRef, Vec<String>>,
    pub engine_switches: Vec<String>,
    pub forward_adds: Vec<(AddLight, AddShadow)>,
    pub soft_particles: bool,
    /// its shaders were written for the universal render pipeline
    pub universal: bool,
    pub(super) caster_pending: Vec<(
        usize,
        ObjRef,
        usize,
        Vec<String>,
        Vec<(String, f32)>,
        String,
    )>,
    pub(super) override_copies: Vec<(usize, usize)>,
    pub(super) sprite_meshes: HashMap<super::sprites::SpriteMeshKey, (usize, ObjRef)>,
    pub(super) heightmaps: HashMap<ObjRef, Option<Rc<crate::assets::Heightmap>>>,
    pub(super) terrain_meshes: HashMap<TerrainKey, Option<usize>>,
    /// per prefab root GameObject: the events' spawned roots
    pub(super) prefab_roots: HashMap<ObjRef, Vec<pack::PrefabRoot>>,
    pub canvases_drawn: bool,
    pub(super) ui_default_programs: [Option<usize>; 2],
    pub(super) ui_default_materials:
        HashMap<(Option<usize>, Option<crate::assets::ugui::Stencil>), usize>,
    /// per clip with m_Sprite curves: its pptrCurveMapping's sprites
    pub(super) clip_sprites: HashMap<usize, Vec<Option<ObjRef>>>,
    pub(super) block_variants: Vec<(usize, ObjRef, &'static [&'static str])>,
    pub(super) sprite_ids: HashMap<ObjRef, u32>,
}

pub(crate) fn prefab_lights(win: &AssetBundle, prefabs: &[String]) -> Vec<Value> {
    prefabs
        .iter()
        .filter_map(|name| win.find(name))
        .filter_map(|r| Prefab::load(win, r).ok())
        .flat_map(|pf| pf.nodes.into_iter().flat_map(|n| n.components.into_iter()))
        .filter(|(c, _)| *c == class::LIGHT)
        .filter_map(|(_, r)| win.read(r).ok())
        .collect()
}

/// An Important (LightRenderMode 1) light is per-pixel at any pixelLightCount.
pub(crate) fn forward_adds(
    lights: &[Value],
    pixel_lights: bool,
    soft_shadows: bool,
) -> Vec<(AddLight, AddShadow)> {
    let per_pixel = |v: &&Value| match v.int("m_RenderMode") {
        1 => true,
        2 => false,
        _ => pixel_lights,
    };
    let shadows = |v: &Value| v.get("m_Shadows").map_or(0, |s| s.int("m_Type"));
    let mut out = Vec::new();
    for v in lights.iter().filter(per_pixel) {
        let light = match v.int("m_Type") {
            0 => AddLight::Spot,
            2 => AddLight::Point,
            _ => continue,
        };
        out.push((light, AddShadow::None));
        if shadows(v) != 0 {
            out.push((light, AddShadow::Hard));
        }
        if shadows(v) == 2 && soft_shadows {
            out.push((light, AddShadow::Soft));
        }
    }
    let directional: Vec<&Value> = lights
        .iter()
        .filter(|v| v.int("m_Type") == 1 && v.int("m_RenderMode") != 2)
        .collect();
    if directional.len() >= 2 {
        for v in directional.into_iter().filter(per_pixel) {
            let cookie = v.get("m_Cookie").is_some_and(|c| c.pptr().1 != 0);
            let light = if cookie {
                AddLight::DirectionalCookie
            } else {
                AddLight::Directional
            };
            out.push((light, AddShadow::None));
        }
    }
    out.sort_by_key(|&(l, s)| (l as u8, s as u8));
    out.dedup();
    out
}

pub fn engine_switches(lights: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    // LightType 0 spot, 2 point
    if lights.iter().any(|v| matches!(v.int("m_Type"), 0 | 2)) {
        out.push("VERTEXLIGHT_ON".to_string());
    }
    if lights
        .iter()
        .any(|v| v.int("m_Type") == 1 && v.get("m_Shadows").is_some_and(|s| s.int("m_Type") != 0))
    {
        out.push("SHADOWS_SCREEN".to_string());
    }
    out
}

pub fn switch_keywords(
    win: &AssetBundle,
    keywords: &[(String, String)],
) -> HashMap<ObjRef, Vec<String>> {
    let mut out: HashMap<ObjRef, Vec<String>> = HashMap::new();
    for (asset, kw) in keywords {
        if let Some(r) = win.find(asset) {
            push_unique(out.entry(r).or_default(), kw.clone());
        }
    }
    out
}

impl<'a> Builder<'a> {
    pub fn new(
        win: &'a AssetBundle,
        android: Option<&'a [u8]>,
        now: &'a dyn Fn() -> f64,
    ) -> Builder<'a> {
        Builder {
            win,
            android_src: android,
            android: None,
            android_ms: None,
            out: PackTables {
                version: pack::VERSION,
                android: android.is_some(),
                ..Default::default()
            },
            writer: PackWriter::default(),
            mesh_index: HashMap::new(),
            collider_meshes: HashMap::new(),
            texture_index: HashMap::new(),
            material_index: HashMap::new(),
            patched_index: HashMap::new(),
            shader_index: HashMap::new(),
            program_index: HashMap::new(),
            dxbc_index: HashMap::new(),
            dxbc_folded: HashMap::new(),
            dxbc_arrays: HashMap::new(),
            program_texts: HashMap::new(),
            windows_cache: HashMap::new(),
            android_cache: HashMap::new(),
            shaders: None,
            dxbc_ms: 0.0,
            failures: Default::default(),
            controller_index: HashMap::new(),
            clip_index: HashMap::new(),
            android_shaders: None,
            convert_ms: 0.0,
            anim_ms: 0.0,
            crunch_ms: 0.0,
            text_ms: 0.0,
            scripts: HashMap::new(),
            fonts: HashMap::new(),
            game_version: None,
            defer_glsl: false,
            pending: Vec::new(),
            property_names: None,
            video_index: HashMap::new(),
            video_streams: Vec::new(),
            now,
            builtin_caster: None,
            switch_keywords: HashMap::new(),
            runtime_textures: HashMap::new(),
            engine_switches: Vec::new(),
            forward_adds: Vec::new(),
            soft_particles: false,
            universal: false,
            caster_pending: Vec::new(),
            override_copies: Vec::new(),
            sprite_meshes: HashMap::new(),
            heightmaps: HashMap::new(),
            terrain_meshes: HashMap::new(),
            prefab_roots: HashMap::new(),
            canvases_drawn: true,
            ui_default_programs: [None; 2],
            ui_default_materials: HashMap::new(),
            clip_sprites: HashMap::new(),
            block_variants: Vec::new(),
            sprite_ids: HashMap::new(),
        }
    }
}

pub(crate) fn build(
    b: &mut Builder,
    prefabs: &[String],
    materials: &[String],
    textures: &[String],
) {
    for name in prefabs {
        if b.out.prefabs.contains_key(name) {
            continue;
        }
        match b.win.find(name) {
            Some(r) if b.win.class_of(r) == class::GAME_OBJECT => {
                let nodes = b.prefab(r);
                b.out.prefabs.insert(name.clone(), nodes);
            }
            _ => b.out.log.push(format!("prefab {name}: not in the bundle")),
        }
    }
    for name in materials {
        match b.win.find(name) {
            Some(r) if b.win.class_of(r) == class::MATERIAL => {
                if let Some(i) = b.material(r) {
                    b.out.material_names.insert(name.clone(), i);
                }
            }
            _ => b
                .out
                .log
                .push(format!("material {name}: not in the bundle")),
        }
    }
    // SetMaterialProperty targets container materials by name
    for (name, f, p) in &b.win.container {
        if let Some(i) = b.material_index.get(&(*f, *p)) {
            b.out.material_names.insert(name.clone(), *i);
        }
    }
    // the events set the material asset, not a MaterialOverride copy
    for &(copy, source) in &b.override_copies {
        if let Some(name) = materials
            .iter()
            .find(|n| b.out.material_names.get(*n) == Some(&source))
        {
            b.out.log.push(format!("material {name}: a VideoPlayer's MaterialOverride copy (material {copy}) does not follow its events"));
        }
    }
    for name in textures {
        match b.win.find(name) {
            Some(r) => {
                if let Some(i) = b.texture(r) {
                    b.out.texture_names.insert(name.clone(), i);
                }
            }
            None => b.out.log.push(format!("texture {name}: not in the bundle")),
        }
    }
    b.resolve_casters();
    b.resolve_follows();
}

pub(crate) fn finish_tables(out: &mut PackTables) {
    out.stats.materials_drawn = out
        .materials
        .iter()
        .filter(|m| !m.passes.is_empty())
        .count();
    let undrawn: Vec<String> = out
        .materials
        .iter()
        .filter(|m| m.passes.is_empty())
        .filter_map(|m| {
            m.problem.as_ref().map(|p| {
                format!(
                    "material {} ({}): {p}",
                    m.name,
                    m.shader
                        .and_then(|s| out.shaders.get(s))
                        .map_or("", |s| s.name.as_str())
                )
            })
        })
        .collect();
    out.log.extend(undrawn);
    trim_properties(out);
    out.stats.meshes = out.meshes.len();
    out.stats.textures = out.textures.len();
    out.stats.clips = out.clips.len();
}

/// Uniforms are filled by name: an unread property never reaches the GPU (Poiyomi materials save
/// ~1000).
fn trim_properties(out: &mut PackTables) {
    use std::collections::HashSet;
    let program_names = |p: &Program| -> Vec<String> {
        let mut v: Vec<String> = p
            .reflection
            .blocks
            .iter()
            .flat_map(|b| b.members.iter().map(|m| m.name.clone()))
            .collect();
        v.extend(
            p.reflection
                .textures
                .iter()
                .flat_map(|t| t.names().map(str::to_string)),
        );
        v
    };
    let mut by_shader: HashMap<usize, HashSet<String>> = HashMap::new();
    for m in out.materials.iter_mut() {
        let entries = m
            .passes
            .iter()
            .chain(m.caster.iter())
            .chain(m.cube_caster.iter())
            .chain(m.add.iter().map(|a| &a.pass))
            .chain(m.vertex_lit.iter());
        let programs: Vec<usize> = entries
            .flat_map(|p| std::iter::once(p.program).chain(p.variants.iter().map(|v| v.program)))
            .collect();
        let used: HashSet<String> = programs
            .iter()
            .flat_map(|&p| program_names(&out.programs[p]))
            .collect();
        // `<tex>_ST` / `<tex>_TexelSize` members read a texture slot
        let keep = |n: &str| {
            used.contains(n)
                || used.contains(&format!("{n}_ST"))
                || used.contains(&format!("{n}_TexelSize"))
        };
        m.floats.retain(|(n, _)| keep(n));
        m.colors.retain(|(n, _)| keep(n));
        if let Some(s) = m.shader {
            by_shader.entry(s).or_default().extend(used);
        }
    }
    for (i, s) in out.shaders.iter_mut().enumerate() {
        let used = by_shader.remove(&i).unwrap_or_default();
        s.props.retain(|p| used.contains(&p.name));
    }
}

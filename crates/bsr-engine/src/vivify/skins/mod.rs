use super::*;

mod lookup;
mod objects;
mod sources;

pub use sources::{custom_show, CustomParts, CustomSources, MAX_CUSTOM_SOURCES};

/// Vivify's PrefabPool.
#[derive(Clone, Debug)]
pub struct SkinnedObject {
    pub prefab: usize,
    /// the note's first child (NoteCube), the debris' mesh child, the saber
    pub parent: Mat4,
    pub mpb: Vec<(&'static str, [f32; 4])>,
    /// only the materials its mod sets them on read them
    pub values: Vec<(&'static str, [f32; 4])>,
    pub start: f32,
    /// A saber's hand and its model's offset: its TrailRenderers replay the recorded frames.
    pub follow: Option<(usize, Mat4)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomKind {
    Saber = 0,
    Note = 1,
    Wall = 2,
}

impl CustomKind {
    pub fn parse(s: &str) -> Option<CustomKind> {
        match s {
            "saber" => Some(CustomKind::Saber),
            "note" => Some(CustomKind::Note),
            "wall" => Some(CustomKind::Wall),
            _ => None,
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            CustomKind::Saber => "saber",
            CustomKind::Note => "note",
            CustomKind::Wall => "wall",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CustomNotes {
    /// LeftArrow, RightArrow, LeftDot, RightDot
    pub notes: [Option<usize>; 4],
    /// LeftHead, RightHead, LeftLink, RightLink
    pub chains: [Option<usize>; 4],
    pub chain_dots: [Option<usize>; 2],
    pub bomb: Option<usize>,
    pub debris: [[Option<usize>; 2]; 3],
    pub show_arrows: bool,
    pub color_strength: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct CustomWalls {
    pub core: Option<usize>,
    pub frame: Option<usize>,
    pub disable_core: bool,
    pub disable_frame: bool,
    pub disable_fake_glow: bool,
}

/// StretchableObstacle's _coreOffset and the frame's _SizeParams.w (edgeSize / 2).
pub(super) const WALL_CORE_OFFSET: f32 = 0.01;

pub(super) const WALL_FRAME_EDGE: f32 = 0.025;

pub struct WallValues {
    /// the wall transform: the bottom centre of its near face
    pub world: Mat4,
    pub frame_dims: [f32; 3],
    pub core_dims: [f32; 3],
    pub color: [f32; 4],
    pub tint: [f32; 4],
    pub add: [f32; 4],
    pub cutout: f32,
    pub frame_offset: [f32; 4],
    pub core_offset: [f32; 4],
    /// _UVManualOffset.x: the song time at Init
    pub uv_offset: f32,
    /// the frame's ConditionalActivation (PostProcessEnabled)
    pub frame_active: bool,
}

pub struct ObjectSkins {
    pub(super) show: VivifyShow,
    pub prefabs: Vec<String>,
    pub(super) index: HashMap<String, usize>,
    /// the lists' under the track ""
    pub(super) keyed: HashMap<(PrefabSlot, String), Vec<usize>>,
    pub(super) trail_materials: HashMap<String, usize>,
    /// bit k of [`Self::layer_cameras`] is camera k
    pub cameras: Vec<bsr_game::vivify::CameraEvent>,
    pub custom_trails: Option<[Vec<CustomTrail>; 2]>,
    pub custom_notes: Option<CustomNotes>,
    pub custom_walls: Option<CustomWalls>,
    pub(super) custom: bool,
}

pub const MAX_LAYER_CAMERAS: usize = 4;

#[derive(Clone, Debug)]
pub struct CustomTrail {
    pub material: Option<usize>,
    pub bottom: Vec3,
    pub top: Vec3,
    pub kind: bsr_vivify::pack::SaberTrailKind,
    /// CustomModels sets the material's _OtherColor too
    pub other_color: bool,
    /// a .saber2's: the only properties set on the material
    pub tints: Option<Vec<bsr_vivify::pack::SchemeTint>>,
}

/// Vivify's FollowedSaberTrail or a custom saber's.
#[derive(Clone, Debug)]
pub struct SkinnedTrail {
    pub hand: usize,
    pub slot: usize,
    pub material: usize,
    pub granularity: usize,
    pub rows: Vec<bsr_game::objects::saber_trail::TrailVertex>,
    pub mpb: Vec<(std::borrow::Cow<'static, str>, [f32; 4])>,
}

/// ColorVisuals' colors, DebrisVisuals' slice.
pub(super) fn bound_values(pack: &Pack) -> Vec<Vec<String>> {
    let t = &pack.tables;
    let mut out = vec![Vec::new(); t.materials.len()];
    let colors = t
        .saber
        .iter()
        .flat_map(|s| &s.color_bindings)
        .chain(t.note.iter().flat_map(|n| &n.color_bindings))
        .chain(t.wall.iter().flat_map(|w| &w.color_bindings));
    for (m, p) in colors {
        if let Some(list) = out.get_mut(*m) {
            list.push(p.clone());
        }
    }
    for &m in t.note.iter().flat_map(|n| &n.slice_materials) {
        if let Some(list) = out.get_mut(m) {
            list.extend(["_SlicePos".to_owned(), "_CutPlane".to_owned()]);
        }
    }
    out
}

/// An empty prefab hides the object in the game too.
fn undrawable(pack: &Pack, nodes: &[bsr_vivify::pack::Node]) -> Option<String> {
    let mut materials: Vec<usize> = nodes
        .iter()
        .flat_map(|n| {
            n.renderers
                .iter()
                .filter(|r| r.enabled && (r.mesh.is_some() || r.skinned.is_some()))
                .flat_map(|r| r.materials.iter().flatten().copied())
        })
        .collect();
    materials.extend(
        nodes
            .iter()
            .filter_map(|n| n.particle.as_ref().and_then(|p| p.material)),
    );
    materials.sort();
    materials.dedup();
    let game = |m: usize| {
        pack.tables
            .note
            .as_ref()
            .is_some_and(|n| n.game_materials.iter().any(|g| g.0 == m))
    };
    if materials.is_empty()
        || materials
            .iter()
            .any(|&m| !pack.tables.materials[m].passes.is_empty() || game(m))
    {
        return None;
    }
    let why: Vec<String> = materials
        .iter()
        .map(|&m| {
            let e = &pack.tables.materials[m];
            format!(
                "{} ({}): {}",
                e.name,
                pack.shader_name(m),
                e.problem.as_deref().unwrap_or("no forward pass")
            )
        })
        .collect();
    Some(why.join("; "))
}

impl ObjectSkins {
    pub(crate) fn new(
        show: &VivifyShow,
        pack: &Pack,
        log: &mut Vec<String>,
    ) -> Option<ObjectSkins> {
        let main_culling = show
            .camera_props
            .iter()
            .any(|e| e.id == "_Main" && e.props.culling.is_some());
        let cameras: Vec<bsr_game::vivify::CameraEvent> = show
            .cameras
            .iter()
            .filter(|c| c.texture.is_some() || c.depth_texture.is_some())
            .take(MAX_LAYER_CAMERAS)
            .cloned()
            .collect();
        let t = &pack.tables;
        if show.assigns.is_empty()
            && !main_culling
            && cameras.is_empty()
            && t.saber.is_none()
            && t.note.is_none()
            && t.wall.is_none()
        {
            return None;
        }
        let prefabs = skin_prefabs(show, pack, log);
        let index: HashMap<String, usize> = prefabs
            .iter()
            .enumerate()
            .map(|(i, p)| (p.clone(), i))
            .collect();
        let at = |a: &Option<String>| a.as_ref().and_then(|a| index.get(a).copied());
        let custom_notes = t.note.as_ref().map(|n| CustomNotes {
            notes: n.notes.each_ref().map(at),
            chains: n.chains.each_ref().map(at),
            chain_dots: n.chain_dots.each_ref().map(at),
            bomb: at(&n.bomb),
            debris: n.debris.each_ref().map(|d| d.each_ref().map(at)),
            show_arrows: n.show_arrows,
            color_strength: n.color_strength,
        });
        let custom_walls = t.wall.as_ref().map(|w| CustomWalls {
            core: at(&w.core),
            frame: at(&w.frame),
            disable_core: w.disable_core,
            disable_frame: w.disable_frame,
            disable_fake_glow: w.disable_fake_glow,
        });
        let custom = t.saber.is_some() || t.note.is_some() || t.wall.is_some();
        let keyed = keyed_assigns(show);
        let trail_materials = trail_materials(show, pack, log);
        let ids: Vec<&str> = cameras.iter().map(|c| c.id.as_str()).collect();
        let show = VivifyShow {
            assigns: show.assigns.clone(),
            camera_props: show
                .camera_props
                .iter()
                .filter(|e| e.id == "_Main" || ids.contains(&e.id.as_str()))
                .cloned()
                .collect(),
            ..Default::default()
        };
        let custom_trails = custom_trails(pack, log);
        Some(ObjectSkins {
            show,
            prefabs,
            index,
            keyed,
            trail_materials,
            cameras,
            custom_trails,
            custom_notes,
            custom_walls,
            custom,
        })
    }
}

fn skin_prefabs(show: &VivifyShow, pack: &Pack, log: &mut Vec<String>) -> Vec<String> {
    let t = &pack.tables;
    let mut prefabs: Vec<String> = show
        .assigns
        .iter()
        .filter(|a| !matches!(a.slot, PrefabSlot::TrailA | PrefabSlot::TrailB))
        .filter_map(|a| a.asset.clone())
        .collect();
    prefabs.extend(
        t.note
            .iter()
            .flat_map(|n| {
                n.notes
                    .iter()
                    .chain(&n.chains)
                    .chain(&n.chain_dots)
                    .chain([&n.bomb])
                    .chain(n.debris.iter().flatten())
            })
            .flatten()
            .cloned(),
    );
    prefabs.extend(
        t.wall
            .iter()
            .flat_map(|w| [&w.core, &w.frame])
            .flatten()
            .cloned(),
    );
    prefabs.retain(|a| t.prefabs.contains_key(a));
    prefabs.sort();
    prefabs.dedup();
    prefabs.retain(|p| match undrawable(pack, &t.prefabs[p]) {
        Some(why) => {
            log.push(format!(
                "{p}: nothing of it can draw, the standard object stays ({why})"
            ));
            false
        }
        None => true,
    });
    prefabs
}

fn keyed_assigns(show: &VivifyShow) -> HashMap<(PrefabSlot, String), Vec<usize>> {
    let mut keyed: HashMap<(PrefabSlot, String), Vec<usize>> = HashMap::new();
    for (i, a) in show.assigns.iter().enumerate() {
        if a.slot.is_list() {
            keyed.entry((a.slot, String::new())).or_default().push(i);
        } else {
            for t in &a.tracks {
                keyed.entry((a.slot, t.clone())).or_default().push(i);
            }
        }
    }
    keyed
}

fn trail_materials(
    show: &VivifyShow,
    pack: &Pack,
    log: &mut Vec<String>,
) -> HashMap<String, usize> {
    let mut trail_materials = HashMap::new();
    for a in show
        .assigns
        .iter()
        .filter(|a| matches!(a.slot, PrefabSlot::TrailA | PrefabSlot::TrailB))
    {
        let Some(asset) = &a.asset else { continue };
        match pack.tables.material_names.get(asset) {
            Some(&m) if !pack.tables.materials[m].passes.is_empty() => {
                trail_materials.insert(asset.clone(), m);
            }
            Some(&m) => {
                let line = format!(
                    "saber trail {asset}: nothing of it can draw, the saber's own trail stays ({})",
                    pack.tables.materials[m]
                        .problem
                        .as_deref()
                        .unwrap_or("no forward pass")
                );
                if !log.contains(&line) {
                    log.push(line);
                }
            }
            None => {}
        }
    }
    trail_materials
}

fn custom_trails(pack: &Pack, log: &mut Vec<String>) -> Option<[Vec<CustomTrail>; 2]> {
    pack.tables.saber.as_ref().map(|info| {
        info.trails.clone().map(|trails| {
            trails
                .into_iter()
                .filter_map(|t| {
                    let material = match &t.material {
                        Some(asset) => match pack.tables.material_names.get(asset) {
                            Some(&m) if !pack.tables.materials[m].passes.is_empty() => Some(m),
                            found => {
                                let why = found
                                    .and_then(|&m| pack.tables.materials[m].problem.clone())
                                    .unwrap_or_else(|| "no forward pass".into());
                                log.push(format!(
                                    "saber trail {asset}: nothing of it can draw ({why})"
                                ));
                                return None;
                            }
                        },
                        None => None,
                    };
                    let other_color = material.is_some_and(|m| {
                        info.color_bindings
                            .iter()
                            .any(|(b, p)| *b == m && p == "_OtherColor")
                    });
                    Some(CustomTrail {
                        material,
                        bottom: Vec3::from(t.bottom),
                        top: Vec3::from(t.top),
                        kind: t.kind,
                        other_color,
                        tints: t.tints,
                    })
                })
                .collect()
        })
    })
}

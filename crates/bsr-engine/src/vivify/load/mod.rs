use super::*;

mod keys;
mod stages;

pub use stages::VivifyLoad;

pub(super) fn skybox_materials(show: &VivifyShow) -> Vec<String> {
    let mut v: Vec<String> = show
        .props
        .iter()
        .filter(|e| e.target == Target::RenderSettings)
        .flat_map(|e| e.props.iter())
        .filter(|p| p.id == "skybox")
        .filter_map(|p| match &p.source {
            bsr_game::vivify::PropSource::Texture(t) if !t.is_empty() => Some(t.clone()),
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The played difficulty requires Vivify (the mod is off elsewhere).
pub fn required(map: &bsr_format::LoadedMap) -> bool {
    bsr_game::vivify::requires_vivify(map.difficulty.custom_data.as_deref().map(|r| r.get()))
}

/// None when the played difficulty does not require Vivify.
pub fn request(map: &bsr_format::LoadedMap) -> Option<(VivifyShow, pack::Request)> {
    if !required(map) {
        return None;
    }
    let timeline = bsr_format::timing::BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let show = VivifyShow::new(&map.beatmap, &timeline);
    let is_trail = |s: PrefabSlot| matches!(s, PrefabSlot::TrailA | PrefabSlot::TrailB);
    let mut prefabs: Vec<String> = show
        .prefabs
        .iter()
        .map(|p| p.asset.clone())
        .chain(
            show.assigns
                .iter()
                .filter(|a| !is_trail(a.slot))
                .filter_map(|a| a.asset.clone()),
        )
        .collect();
    prefabs.sort();
    prefabs.dedup();
    let mut materials: Vec<String> = show
        .blits
        .iter()
        .filter_map(|b| b.asset.clone())
        .chain(show.props.iter().filter_map(|e| match &e.target {
            Target::Material(m) => Some(m.clone()),
            _ => None,
        }))
        .chain(
            show.assigns
                .iter()
                .filter(|a| is_trail(a.slot))
                .filter_map(|a| a.asset.clone()),
        )
        .chain(skybox_materials(&show))
        .collect();
    materials.sort();
    materials.dedup();
    let bundle = map
        .info
        .custom_data
        .as_deref()
        .and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok())
        .map(|v| v["_assetBundle"].clone())
        .unwrap_or_default();
    let mut keywords: Vec<(String, String)> = show
        .props
        .iter()
        .filter_map(|e| match &e.target {
            Target::Material(m) => Some(
                e.props
                    .iter()
                    .filter(|p| p.kind == bsr_game::vivify::PropKind::Keyword)
                    .map(move |p| (m.clone(), p.id.clone())),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    keywords.sort();
    keywords.dedup();
    let mut textures: Vec<String> = show
        .props
        .iter()
        .filter(|e| matches!(e.target, Target::Material(_)))
        .flat_map(|e| e.props.iter())
        .filter_map(|p| match &p.source {
            bsr_game::vivify::PropSource::Texture(t)
                if p.kind == bsr_game::vivify::PropKind::Texture && !t.is_empty() =>
            {
                Some(t.clone())
            }
            _ => None,
        })
        .collect();
    textures.sort();
    textures.dedup();
    let mut texture_props: Vec<(String, String)> = show
        .props
        .iter()
        .filter_map(|e| match &e.target {
            Target::Material(m) => Some(
                e.props
                    .iter()
                    .filter(|p| p.kind == bsr_game::vivify::PropKind::Texture)
                    .map(move |p| (m.clone(), p.id.clone())),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    texture_props.sort();
    texture_props.dedup();
    // the game's quality level has pixelLightCount 0 and softParticles off
    let pixel_lights = quality_can_turn_on(&show, "pixelLightCount", |v| v > 0.0);
    let soft_particles = quality_can_turn_on(&show, "softParticles", |v| v != 0.0);
    let soft_shadows = quality_can_turn_on(&show, "shadows", |v| v >= 2.0);
    let mut prefab_roots: Vec<pack::PrefabRoot> = Vec::new();
    for p in &show.prefabs {
        let td = &p.transform;
        let root = pack::PrefabRoot {
            prefab: p.asset.clone(),
            position: td.local_position.or(td.position),
            rotation: td.local_rotation.or(td.rotation),
            scale: td.scale,
        };
        if !prefab_roots.contains(&root) {
            prefab_roots.push(root);
        }
    }
    let req = pack::Request {
        prefabs,
        materials,
        windows_crc: bundle["_windows2021"].as_u64(),
        android_crc: bundle["_android2021"].as_u64(),
        shaders: None,
        game_version: None,
        keywords,
        textures,
        texture_props,
        pixel_lights,
        soft_particles,
        soft_shadows,
        prefab_roots,
    };
    Some((show, req))
}

fn quality_can_turn_on(show: &VivifyShow, id: &str, on: impl Fn(f32) -> bool) -> bool {
    show.props
        .iter()
        .filter(|e| e.target == Target::QualitySettings)
        .flat_map(|e| e.props.iter())
        .any(|p| {
            p.id == id
                && match &p.source {
                    bsr_game::vivify::PropSource::Const(v) => on(v[0]),
                    bsr_game::vivify::PropSource::Def(_) => true,
                    bsr_game::vivify::PropSource::Texture(_) => false,
                }
        })
}

#[cfg(feature = "vivify")]
pub fn convert_map(
    files: &bsr_format::MapFiles,
    map: &bsr_format::LoadedMap,
    shaders: Option<&str>,
    game_version: Option<&str>,
) -> Option<(VivifyShow, Result<Pack, String>)> {
    let (show, mut req) = request(map)?;
    req.shaders = shaders.map(str::to_string);
    req.game_version = game_version.map(str::to_string);
    let win = files.resolve("bundleWindows2021.vivify")?;
    let android = files.resolve("bundleAndroid2021.vivify");
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let pack =
        bsr_vivify::convert::convert(&win.data, android.map(|a| a.data.as_slice()), &req, &now)
            .and_then(Pack::from_vec);
    Some((show, pack))
}

#[cfg(feature = "vivify")]
#[allow(clippy::too_many_arguments)]
pub fn attach(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &crate::Renderer,
    files: &bsr_format::MapFiles,
    map: &bsr_format::LoadedMap,
    shaders: Option<&str>,
    game_version: Option<&str>,
    prime_all: bool,
) -> Option<VivifyRenderer> {
    let (show, pack) = convert_map(files, map, shaders, game_version)?;
    let pack = match pack {
        Ok(p) => p,
        Err(e) => {
            log::error!("vivify: {e}");
            return None;
        }
    };
    let mut load = VivifyLoad::new(device, queue, show, pack, renderer);
    load.prime_all(prime_all);
    let t0 = std::time::Instant::now();
    let now = move || t0.elapsed().as_secs_f64() * 1000.0;
    while !load.step(device, queue, None, &now, f64::INFINITY) {}
    Some(load.finish())
}

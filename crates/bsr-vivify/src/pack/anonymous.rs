use super::{AnimTarget, Pack, PackWriter, SECTIONS};

/// `pack` without what it kept of the source file's names: assets, objects, shaders and animations.
/// They are only read for reports, so it draws the same. Shader property names stay, the values are
/// bound by them.
pub fn anonymous(pack: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut pack = Pack::from_vec(pack)?;
    pack.load_all()?;

    let t = &mut pack.tables;
    for program in &mut t.programs {
        program.shader.clear();
    }
    for shader in &mut t.shaders {
        shader.name.clear();
    }
    for material in &mut t.materials {
        material.name.clear();
        material.problem = material.problem.take().map(|_| "not drawn".into());
    }
    for mesh in &mut t.meshes {
        mesh.name.clear();
    }
    for texture in &mut t.textures {
        texture.name.clear();
    }
    for node in t.prefabs.values_mut().flatten() {
        node.name.clear();
    }
    for controller in &mut t.controllers {
        controller.name.clear();
        for parameter in &mut controller.params {
            parameter.name.clear();
        }
        for state in controller.layers.iter_mut().flat_map(|l| &mut l.states) {
            state.name.clear();
        }
    }
    for clip in &mut t.clips {
        clip.name.clear();
        for curve in &mut clip.curves {
            if let AnimTarget::Other(what) = &mut curve.target {
                what.clear();
            }
        }
    }
    t.log.clear();
    t.stats.timings.clear();
    t.stats.glsl_fallbacks.clear();
    t.windows_crc = None;

    // the old sections hold the names and are written last
    let sections = SECTIONS.iter().filter_map(|s| t.sections.get(*s));
    let end = sections.map(|s| s.offset).min().unwrap_or(0) as usize;
    let data = pack
        .bytes
        .get(pack.data_at..pack.data_at + end)
        .ok_or("Vivify pack truncated")?
        .to_vec();
    Ok(PackWriter { data }.finish(&pack.tables))
}

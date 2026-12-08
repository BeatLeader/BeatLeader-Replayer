use super::*;

/// SDFArrayManager's _SDFPointArray capacity.
pub(super) const SDF_POINTS: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct DebugParams {
    pub(super) color: [f32; 4],
    pub(super) flags: [f32; 4],
}

/// LightManager's five directional-light slots.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SceneUniforms {
    pub dir_direction: [[f32; 4]; 5],
    pub dir_color: [[f32; 4]; 5],
    pub dir_pos_radius: [[f32; 4]; 5],
    /// BakedReflectionProbe.Start: _ReflectionProbePosition, _ReflectionProbeBoundsMin/Max.
    pub probe_pos: [f32; 4],
    pub probe_min: [f32; 4],
    pub probe_max: [f32; 4],
    /// _LightProbeLightBakeIdA..F (0 at load).
    pub probe_bake: [[f32; 4]; 6],
    /// _LightmapLightBakeIdA..F (linear rgb).
    pub lightmap_bake: [[f32; 4]; 6],
    pub spectrum: [[f32; 4]; 16],
    /// World position and sqrtRadius per SDFPoint.
    pub sdf_points: [[f32; 4]; SDF_POINTS],
    /// Every ColorArrayLightWithIds' _ColorsArray (linear) back to back; DrawData.params =
    /// (_MeshPackingId, the array's first entry, _ColorsArrayOffset, length).
    pub color_arrays: [[f32; 4]; COLOR_ARRAY_CAPACITY],
}

/// The game's environments use 136 at most.
pub const COLOR_ARRAY_CAPACITY: usize = 256;

/// LightManager.OnCameraPreRender: the first five enabled lights whose GameObject is active, in
/// registration order; unused slots black with radius 100. Event-driven lights start from their
/// exported color.
pub(super) fn dir_light_rig(
    lighting: &Value,
    extras: &[Value],
    world: &[Mat4],
    visible: &[bool],
    stats: &mut EnvStats,
) -> SceneUniforms {
    let mut s = SceneUniforms::zeroed();
    for k in 0..5 {
        s.dir_pos_radius[k][3] = 100.0;
    }
    let rp = &lighting["reflectionProbe"];
    if rp.is_object() {
        let v = |k: &str| {
            [0, 1, 2].map(|i| rp[k].get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32)
        };
        let (p, o, size) = (v("position"), v("offset"), v("size"));
        s.probe_pos = [p[0], p[1], p[2], 1.0];
        for i in 0..3 {
            s.probe_min[i] = p[i] + o[i] - size[i] / 2.0;
            s.probe_max[i] = p[i] + o[i] + size[i] / 2.0;
        }
    }
    let Some(defs) = lighting["directionalLights"].as_array() else {
        return s;
    };
    let mut node_of = HashMap::new();
    for (i, ex) in extras.iter().enumerate() {
        if let Some(d) = ex["dirLight"].as_u64() {
            node_of.insert(d, i);
        }
    }
    let mut slot = 0;
    for (i, d) in defs.iter().enumerate() {
        if slot >= 5 {
            break;
        }
        let index = d["index"].as_u64().unwrap_or(i as u64);
        let Some(&node) = node_of.get(&index) else {
            continue;
        };
        if d["enabled"].as_bool() == Some(false) || !visible[node] {
            continue;
        }
        let w = world[node];
        let forward = w.transform_vector3(Vec3::Z).normalize();
        let pos = w.transform_point3(Vec3::ZERO);
        let c = |k: usize| d["color"].get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let it = d["intensity"].as_f64().unwrap_or(0.0) as f32;
        s.dir_direction[slot] = [-forward.x, -forward.y, -forward.z, 0.0];
        s.dir_color[slot] = [
            srgb_to_linear(c(0) * it),
            srgb_to_linear(c(1) * it),
            srgb_to_linear(c(2) * it),
            1.0,
        ];
        s.dir_pos_radius[slot] = [
            pos.x,
            pos.y,
            pos.z,
            d["radius"].as_f64().unwrap_or(100.0) as f32,
        ];
        slot += 1;
    }
    stats.dir_lights = slot;
    s
}

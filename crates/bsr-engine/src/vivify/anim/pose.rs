use super::*;
use crate::vivify::GraphicValues;

#[derive(Clone)]
pub(super) struct Pose {
    pub(super) local: Vec<(Vec3, Quat, Vec3)>,
    pub(super) eulers: HashMap<usize, [f32; 3]>,
    pub(super) active: Vec<bool>,
    pub(super) overrides: Vec<Vec<Override>>,
    pub(super) slots: Vec<Vec<(usize, usize)>>,
    pub(super) human: Vec<f32>,
    pub(super) human_set: bool,
    pub(super) camera_values: Vec<[Option<f32>; 4]>,
    pub(super) renderer_enabled: Vec<Option<bool>>,
    pub(super) light_values: Vec<LightValues>,
    pub(super) graphics: Vec<GraphicValues>,
    pub(super) particle_max_size: Vec<Option<f32>>,
}

fn serialized_max_size(node: &pack::Node) -> f32 {
    node.particle
        .as_ref()
        .and_then(|p| p.tag["renderer"]["m_MaxParticleSize"].as_f64())
        .unwrap_or(0.5) as f32
}

pub(in crate::vivify) type LightValues = [Option<f32>; pack::LIGHT_PROPERTIES.len()];

/// The serialized values in [`pack::LIGHT_PROPERTIES`] order.
fn light_own(l: &pack::Light) -> [f32; pack::LIGHT_PROPERTIES.len()] {
    let c = l.color;
    [
        l.intensity,
        c[0],
        c[1],
        c[2],
        c[3],
        l.range,
        l.spot_angle,
        l.enabled as i32 as f32,
        l.shadow_strength,
    ]
}

/// The light with its animated values.
pub(in crate::vivify) fn light_with(l: &pack::Light, v: Option<&LightValues>) -> pack::Light {
    let mut out = l.clone();
    let Some(v) = v else { return out };
    let own = light_own(l);
    let at = |k: usize| v[k].unwrap_or(own[k]);
    out.intensity = at(0);
    out.color = [at(1), at(2), at(3), at(4)];
    out.range = at(5);
    out.spot_angle = at(6);
    out.enabled = at(7) > 0.5;
    out.shadow_strength = at(8);
    out
}

impl Pose {
    pub(super) fn bake_eulers(&mut self) {
        for (node, e) in self.eulers.drain() {
            self.local[node].1 = euler(e);
        }
    }
}

pub(super) fn apply_clip(
    r: &VivifyRenderer,
    nodes: &[pack::Node],
    clip_index: usize,
    ct: f32,
    paths: &HashMap<u32, usize>,
    pose: &mut Pose,
) {
    let clip = &r.pack.tables.clips[clip_index];
    for (k, cv) in clip.curves.iter().enumerate() {
        let Some(&node) = paths.get(&cv.path) else {
            continue;
        };
        let v = clip::eval_curve(&r.clip_keys[clip_index][k], ct);
        let c = cv.comp as usize;
        match &cv.target {
            AnimTarget::Position if c < 3 => pose.local[node].0[c] = v,
            AnimTarget::AnchoredPosition if c < 2 => {
                if let Some(reference) = nodes.get(node).and_then(|n| n.anchor_reference) {
                    pose.local[node].0[c] = reference[c] + v;
                }
            }
            AnimTarget::Scale if c < 3 => pose.local[node].2[c] = v,
            AnimTarget::Rotation if c < 4 => {
                let mut q = pose.local[node].1.to_array();
                q[c] = v;
                pose.local[node].1 = Quat::from_array(q);
            }
            AnimTarget::Euler if c < 3 => {
                let rest = pose.local[node].1;
                let e = pose.eulers.entry(node).or_insert_with(|| euler_of(rest));
                e[c] = v;
            }
            AnimTarget::Active => pose.active[node] = v > 0.5,
            AnimTarget::Material(name) | AnimTarget::MaterialColor(name) if c < 4 => {
                let color = matches!(cv.target, AnimTarget::MaterialColor(_));
                let list = &mut pose.overrides[node];
                match list.iter_mut().find(|o| o.0 == *name) {
                    Some(o) => {
                        o.1[c] = v;
                        o.2 |= 1 << c;
                    }
                    None => {
                        let mut val = [0.0; 4];
                        val[c] = v;
                        list.push((name.clone(), val, 1 << c, color));
                    }
                }
            }
            AnimTarget::MaterialSlot => {
                if let Some(Some(m)) = clip.pptr.get(v.round().max(0.0) as usize) {
                    let s = &mut pose.slots[node];
                    s.retain(|(slot, _)| *slot != c);
                    s.push((c, *m));
                }
            }
            AnimTarget::Human(i) => {
                if let Some(x) = pose.human.get_mut(*i as usize) {
                    *x = v;
                    pose.human_set = true;
                }
            }
            AnimTarget::Camera(name) => {
                if let Some(k) = pack::CAMERA_PROPERTIES.iter().position(|p| p == name) {
                    pose.camera_values[node][k] = Some(v);
                }
            }
            // a bool property: on above 0.5, as m_IsActive
            AnimTarget::RendererEnabled => pose.renderer_enabled[node] = Some(v > 0.5),
            AnimTarget::Light(name) => {
                if let Some(k) = pack::LIGHT_PROPERTIES.iter().position(|p| p == name) {
                    pose.light_values[node][k] = Some(v);
                }
            }
            AnimTarget::ParticleMaxSize => pose.particle_max_size[node] = Some(v),
            AnimTarget::GraphicColor if c < 4 => pose.graphics[node].color[c] = Some(v),
            AnimTarget::GraphicSprite => {
                if let Some(Some(t)) = clip.sprites.get(v.round().max(0.0) as usize) {
                    pose.graphics[node].sprite = Some(*t);
                }
            }
            AnimTarget::RendererSprite => {
                if let Some(Some(id)) = clip.frames.get(v.round().max(0.0) as usize) {
                    pose.graphics[node].frame = Some(*id);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn apply_human(
    r: &VivifyRenderer,
    nodes: &[pack::Node],
    root: usize,
    avatar: usize,
    paths: &HashMap<u32, usize>,
    pose: &mut Pose,
) {
    let Some(a) = r.pack.tables.avatars.get(avatar) else {
        return;
    };
    let hp = bsr_vivify::runtime::humanoid::pose(a, &pose.human);
    for (k, q) in hp.rotations {
        if let Some(&n) = a.nodes.get(k).and_then(|x| paths.get(&x.path)) {
            pose.local[n].1 = Quat::from_array(q);
        }
    }
    let Some((k, x)) = hp.hips else { return };
    let Some(&hips) = a.nodes.get(k).and_then(|x| paths.get(&x.path)) else {
        return;
    };
    let mut m = glam::Mat4::IDENTITY;
    let mut p = nodes[hips].parent;
    while let Some(i) = p {
        if i == root {
            break;
        }
        let (t, q, s) = pose.local[i];
        m = glam::Mat4::from_scale_rotation_translation(s, q.normalize(), t) * m;
        p = nodes[i].parent;
    }
    let target =
        glam::Mat4::from_rotation_translation(Quat::from_array(x.q).normalize(), Vec3::from(x.t));
    let (_, q, t) = (m.inverse() * target).to_scale_rotation_translation();
    pose.local[hips].0 = t;
    pose.local[hips].1 = q;
}

fn material_default(
    r: &VivifyRenderer,
    node: &pack::Node,
    name: &str,
    color: bool,
) -> Option<[f32; 4]> {
    node.renderers
        .iter()
        .flat_map(|re| re.materials.iter().flatten())
        .find_map(|&m| {
            let mt = r.pack.tables.materials.get(m)?;
            if color {
                mt.color(name)
            } else {
                mt.float(name).map(|f| [f, 0.0, 0.0, 0.0])
            }
        })
}

/// Unity's layer blend: rotations as sign-aligned normalized sums, activity by its weighted share
/// (> 0.5), material slots from the heaviest pose, a missing material value as the material's own.
pub(super) fn blend(
    r: &VivifyRenderer,
    nodes: &[pack::Node],
    poses: &[(Pose, f32)],
    out: &mut Pose,
) {
    let n = out.local.len();
    for i in 0..n {
        let (mut p, mut s, mut q, mut a) = (Vec3::ZERO, Vec3::ZERO, glam::Vec4::ZERO, 0.0f32);
        let first = poses[0].0.local[i].1;
        for (pose, w) in poses {
            let (pp, pq, ps) = pose.local[i];
            p += pp * *w;
            s += ps * *w;
            let pq = if pq.dot(first) < 0.0 { -pq } else { pq };
            q += glam::Vec4::from(pq) * *w;
            a += pose.active[i] as i32 as f32 * *w;
        }
        out.local[i] = (p, Quat::from_vec4(q).normalize(), s);
        out.active[i] = a > 0.5;
        let mut names: Vec<(String, bool)> = Vec::new();
        for (pose, _) in poses {
            for o in &pose.overrides[i] {
                if !names.iter().any(|(nm, _)| *nm == o.0) {
                    names.push((o.0.clone(), o.3));
                }
            }
        }
        out.overrides[i].clear();
        for (name, color) in names {
            let default = material_default(r, &nodes[i], &name, color);
            let (mut val, mut mask, mut wsum) = ([0.0f32; 4], 0u8, 0.0f32);
            for (pose, w) in poses {
                match pose.overrides[i].iter().find(|o| o.0 == name) {
                    Some(o) => {
                        for c in 0..4 {
                            val[c] += if o.2 & (1 << c) != 0 {
                                o.1[c]
                            } else {
                                default.map_or(o.1[c], |d| d[c])
                            } * w;
                        }
                        mask |= o.2;
                        wsum += w;
                    }
                    None => {
                        if let Some(d) = default {
                            for c in 0..4 {
                                val[c] += d[c] * w;
                            }
                            wsum += w;
                        }
                    }
                }
            }
            if wsum > 0.0 {
                out.overrides[i].push((name, val.map(|x| x / wsum), mask, color));
            }
        }
        out.slots[i].clear();
        let mut heaviest: Vec<(usize, usize, f32)> = Vec::new();
        for (pose, w) in poses {
            for &(slot, m) in &pose.slots[i] {
                match heaviest.iter_mut().find(|h| h.0 == slot) {
                    Some(h) if h.2 < *w => *h = (slot, m, *w),
                    Some(_) => {}
                    None => heaviest.push((slot, m, *w)),
                }
            }
        }
        out.slots[i].extend(heaviest.into_iter().map(|(slot, m, _)| (slot, m)));
        if poses.iter().any(|(p, _)| p.renderer_enabled[i].is_some()) {
            let own = renderer_enabled_own(&nodes[i]);
            let on: f32 = poses
                .iter()
                .map(|(p, w)| p.renderer_enabled[i].unwrap_or(own) as i32 as f32 * w)
                .sum();
            out.renderer_enabled[i] = Some(on > 0.5);
        }
        if let Some(l) = nodes[i].lights.first() {
            let own = light_own(l);
            for k in 0..own.len() {
                if poses.iter().any(|(p, _)| p.light_values[i][k].is_some()) {
                    out.light_values[i][k] = Some(
                        poses
                            .iter()
                            .map(|(p, w)| p.light_values[i][k].unwrap_or(own[k]) * w)
                            .sum(),
                    );
                }
            }
        }
        if poses.iter().any(|(p, _)| p.particle_max_size[i].is_some()) {
            let own = serialized_max_size(&nodes[i]);
            out.particle_max_size[i] = Some(
                poses
                    .iter()
                    .map(|(p, w)| p.particle_max_size[i].unwrap_or(own) * w)
                    .sum(),
            );
        }
        let own_color = nodes[i]
            .renderers
            .iter()
            .find_map(|r| r.graphic.as_ref())
            .map_or([1.0; 4], |g| g.color);
        for k in 0..4 {
            if poses.iter().any(|(p, _)| p.graphics[i].color[k].is_some()) {
                out.graphics[i].color[k] = Some(
                    poses
                        .iter()
                        .map(|(p, w)| p.graphics[i].color[k].unwrap_or(own_color[k]) * w)
                        .sum(),
                );
            }
        }
        out.graphics[i].sprite =
            heaviest_value(poses.iter().map(|(p, w)| (p.graphics[i].sprite, *w)));
        out.graphics[i].frame =
            heaviest_value(poses.iter().map(|(p, w)| (p.graphics[i].frame, *w)));
        if let Some(c) = &nodes[i].camera {
            let own = [c.ortho_size, c.fov, c.near, c.far];
            for k in 0..4 {
                if poses.iter().any(|(p, _)| p.camera_values[i][k].is_some()) {
                    out.camera_values[i][k] = Some(
                        poses
                            .iter()
                            .map(|(p, w)| p.camera_values[i][k].unwrap_or(own[k]) * w)
                            .sum(),
                    );
                }
            }
        }
    }
    if !out.human.is_empty() {
        use bsr_vivify::runtime::humanoid::ROOT_Q;
        let q0 = &poses[0].0.human[ROOT_Q..ROOT_Q + 4];
        for k in 0..out.human.len() {
            out.human[k] = poses
                .iter()
                .map(|(p, w)| {
                    p.human[k]
                        * w
                        * if (ROOT_Q..ROOT_Q + 4).contains(&k)
                            && p.human[ROOT_Q..ROOT_Q + 4]
                                .iter()
                                .zip(q0)
                                .map(|(a, b)| a * b)
                                .sum::<f32>()
                                < 0.0
                        {
                            -1.0
                        } else {
                            1.0
                        }
                })
                .sum();
        }
        let q = glam::Vec4::from_slice(&out.human[ROOT_Q..ROOT_Q + 4]).normalize_or_zero();
        out.human[ROOT_Q..ROOT_Q + 4].copy_from_slice(&q.to_array());
        out.human_set = poses.iter().any(|(p, _)| p.human_set);
    }
}

fn heaviest_value<T: Copy>(values: impl Iterator<Item = (Option<T>, f32)>) -> Option<T> {
    values
        .filter_map(|(v, w)| v.map(|v| (v, w)))
        .fold(None, |best: Option<(T, f32)>, (v, w)| match best {
            Some((_, bw)) if bw >= w => best,
            _ => Some((v, w)),
        })
        .map(|(v, _)| v)
}

#[cfg(test)]
mod tests {
    #[test]
    fn object_reference_blend_takes_the_heaviest() {
        let values = [
            (Some(1u32), 0.3),
            (None, 0.5),
            (Some(2), 0.7),
            (Some(3), 0.7),
        ];
        assert_eq!(super::heaviest_value(values.into_iter()), Some(2));
        assert_eq!(
            super::heaviest_value([(None::<u32>, 1.0)].into_iter()),
            None
        );
    }
}

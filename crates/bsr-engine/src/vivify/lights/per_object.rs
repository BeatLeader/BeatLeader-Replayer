use super::*;
use glam::Mat3;

/// One renderer's ForwardBase lights: its main light (_WorldSpaceLightPos0, _LightColor0 linear),
/// up to four vertex lights, the SH of the other lights (in the shader constants' layout, added to
/// the ambient's), and the per-pixel table entries reaching it.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(in crate::vivify) struct ObjectLights {
    pub(in crate::vivify) main: Option<([f32; 4], [f32; 4])>,
    pub(in crate::vivify) vertex: VertexLights,
    pub(in crate::vivify) sh: [[f32; 4]; 7],
    pub(in crate::vivify) pixel: u8,
}

/// A light the main camera sees (Unity's ActiveLights): the main directional light first, then the
/// other directional, spot and point lights.
#[derive(Clone, Copy, Debug)]
struct ActiveLight {
    kind: i64,
    pos: Vec3,
    /// spot: forward, right, up
    axes: [Vec3; 3],
    range: f32,
    tan_half: f32,
    mask: u32,
    mode: i64,
    importance: f32,
    shadows: bool,
    color: [f32; 4],
    pixel: Option<u8>,
}

/// A renderer's world box (center, extent) and, for a mesh, its local box under its matrix.
pub(in crate::vivify) type Bounds = (Vec3, Vec3, Option<(Mat4, Vec3, Vec3)>);

fn frustum_planes(clip: Mat4) -> [Vec4; 6] {
    let (r0, r1, r2, r3) = (clip.row(0), clip.row(1), clip.row(2), clip.row(3));
    [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r3 + r2, r3 - r2].map(|p| {
        let n = p.truncate().length();
        if n > 0.0 {
            p / n
        } else {
            p
        }
    })
}

/// Strict, as Unity's tests.
pub(in crate::vivify) fn box_sphere(center: Vec3, extent: Vec3, p: Vec3, r: f32) -> bool {
    let d = ((p - center).abs() - extent).max(Vec3::ZERO);
    d.length_squared() < r * r
}

fn box_outside_plane(center: Vec3, extent: Vec3, n: Vec3, d: f32) -> bool {
    n.dot(center) + d + n.abs().dot(extent) < 0.0
}

fn world_box(m: Mat4, center: Vec3, extent: Vec3) -> (Vec3, Vec3) {
    let a = Mat3::from_mat4(m);
    let abs = Mat3::from_cols(a.x_axis.abs(), a.y_axis.abs(), a.z_axis.abs());
    (m.transform_point3(center), abs * extent)
}

/// SphericalHarmonicsL2.AddDirectionalLight in the shader constants' layout.
pub(super) fn add_sh(sh: &mut [[f32; 4]; 7], d: Vec3, c: [f32; 4]) {
    let (x, y, z) = (d.x, d.y, d.z);
    for ch in 0..3 {
        let c = c[ch];
        let s0 = 4.0 / 17.0 * c;
        let s1 = 8.0 / 17.0 * c * y;
        let s2 = 8.0 / 17.0 * c * z;
        let s3 = 8.0 / 17.0 * c * x;
        let s4 = 15.0 / 17.0 * c * x * y;
        let s5 = 15.0 / 17.0 * c * y * z;
        let s6 = 15.0 / 68.0 * c * (z * z - 1.0 / 3.0);
        let s7 = 15.0 / 17.0 * c * x * z;
        let s8 = 15.0 / 68.0 * c * (x * x - y * y);
        let a = &mut sh[ch];
        a[0] += s3;
        a[1] += s1;
        a[2] += s2;
        a[3] += s0 - s6;
        let b = &mut sh[3 + ch];
        b[0] += s4;
        b[1] += s5;
        b[2] += 3.0 * s6;
        b[3] += s7;
        sh[6][ch] += s8;
    }
}

impl VivifyRenderer {
    /// `l` with the draw's own main light, vertex lights and SH lights over the ambient.
    pub(in crate::vivify) fn light_object(&self, di: usize, l: &mut Lighting) {
        let Some(o) = self.object_lights.get(di) else {
            l.light = self.light;
            l.vertex = VertexLights::default();
            l.ambient.sh = self.ambient.sh;
            return;
        };
        l.light = o.main;
        l.vertex = o.vertex;
        for (out, (a, b)) in l
            .ambient
            .sh
            .iter_mut()
            .zip(self.ambient.sh.iter().zip(&o.sh))
        {
            *out = std::array::from_fn(|k| a[k] + b[k]);
        }
    }

    /// The main camera's lights: off-screen ones (a range sphere outside the frustum) light no
    /// ForwardBase pass.
    fn active_lights(&self, clip: Mat4) -> Vec<ActiveLight> {
        let planes = frustum_planes(clip);
        let main = self.main_light_node();
        let mut lights: Vec<((usize, usize, usize), ActiveLight)> = Vec::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                let (rotation, pos) = (inst.world_rotation(ni), inst.world[ni].w_axis.truncate());
                for li in 0..n.lights.len() {
                    let l = inst.light(ni, li);
                    if !self.realtime_light(&l) {
                        continue;
                    }
                    if l.kind != 1 {
                        let m = planes
                            .iter()
                            .map(|p| p.truncate().dot(pos) + p.w)
                            .fold(0.0f32, f32::min);
                        if l.range <= -m {
                            continue;
                        }
                    }
                    let id = (ii, ni, li);
                    let v = &self.vertex_lights;
                    lights.push((
                        id,
                        ActiveLight {
                            kind: l.kind,
                            pos,
                            axes: [rotation * Vec3::Z, rotation * Vec3::X, rotation * Vec3::Y],
                            range: l.range,
                            tan_half: (l.spot_angle.min(179.0) * 0.5).to_radians().tan(),
                            mask: l.culling_mask,
                            mode: l.render_mode,
                            importance: light_importance(&l),
                            shadows: l.shadows != 0,
                            color: linear_light_color(&l),
                            pixel: v.pixel[..v.pixel_count]
                                .iter()
                                .position(|p| p.id == id)
                                .map(|k| k as u8),
                        },
                    ));
                }
            }
        }
        let group = |(id, l): &((usize, usize, usize), ActiveLight)| match l.kind {
            1 if Some(*id) == main => 0,
            1 => 1,
            0 => 2,
            _ => 3,
        };
        lights.sort_by_key(group);
        lights.into_iter().map(|(_, l)| l).collect()
    }

    pub(in crate::vivify) fn draw_bounds(&self, di: usize) -> Option<Bounds> {
        let d = &self.draws[di];
        let inst = &self.instances[d.instance];
        if let Some(p) = d.particle {
            let s = &self.particle_slots[p];
            // a trail lies about its system's particles
            let b = s.bounds.or_else(|| {
                self.particle_slots
                    .iter()
                    .find(|o| o.instance == s.instance && o.node == s.node && !o.trail)
                    .and_then(|o| o.bounds)
            })?;
            return Some((b.0, b.1, None));
        }
        let (m, center, extent) = match d.skin {
            Some(s) => {
                let r = inst.nodes[d.node].renderers.get(d.renderer)?;
                let (c, e) = r.skinned.as_ref()?.bounds;
                let root = self.skinned[s].root.unwrap_or(d.node);
                (inst.world[root], Vec3::from(c), Vec3::from(e))
            }
            None => {
                let (c, e) = self.meshes.get(d.mesh)?.bounds;
                (inst.world[d.node], c, e)
            }
        };
        let (wc, we) = world_box(m, center, extent);
        Some((wc, we, Some((m, center, extent))))
    }

    /// Unity's per-object light culling and FindForwardLightsForObject for every draw, as the main
    /// camera sees the lights. Not modelled: the pixel lights' cross-fade (pixelLightCount > 0).
    pub(in crate::vivify) fn update_object_lights(&mut self, inp: &FrameInputs) {
        let active = self.active_lights(inp.proj_gl * inp.view_rh);
        let pixel_count = self.pixel_light_count(self.last_time);
        let has_main = active
            .first()
            .is_some_and(|l| l.kind == 1 && self.light.is_some());
        let frame = ObjectLights {
            main: self.light,
            ..Default::default()
        };
        let mut out = vec![frame; self.draws.len()];
        let mut culled: Vec<(usize, f32)> = Vec::with_capacity(active.len());
        for (di, o) in out.iter_mut().enumerate() {
            let d = &self.draws[di];
            if !self.active.get(d.instance).copied().unwrap_or(false) {
                continue;
            }
            let Some((center, extent, local)) = self.draw_bounds(di) else {
                continue;
            };
            let layer = 1u32 << self.instances[d.instance].nodes[d.node].layer.min(31);
            let sky = self.is_sky_instance(d.instance);
            culled.clear();
            for (k, l) in active.iter().enumerate() {
                if l.mask & layer == 0 {
                    continue;
                }
                let reaches = match l.kind {
                    1 => true,
                    0 => {
                        let [f, r, u] = l.axes;
                        let far = l.pos + f * l.range;
                        let s = l.range * l.tan_half;
                        let corners = [-1.0f32, 1.0].into_iter().flat_map(|a| {
                            [-1.0f32, 1.0]
                                .into_iter()
                                .map(move |b| far + r * (a * s) + u * (b * s))
                        });
                        let (lo, hi) =
                            corners.fold((l.pos, l.pos), |(lo, hi), p| (lo.min(p), hi.max(p)));
                        let (lc, le) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
                        let overlap = ((center - lc).abs() - (extent + le)).max_element() < 0.0;
                        overlap
                            && [r, -r, u, -u].iter().all(|&a| {
                                let n = (f * l.tan_half - a).normalize_or_zero();
                                !box_outside_plane(center, extent, n, -n.dot(l.pos))
                            })
                            && !box_outside_plane(center, extent, -f, f.dot(l.pos) + l.range)
                    }
                    _ => {
                        box_sphere(center, extent, l.pos, l.range)
                            && local.is_none_or(|(m, c, e)| {
                                let s = Vec3::new(
                                    m.x_axis.truncate().length(),
                                    m.y_axis.truncate().length(),
                                    m.z_axis.truncate().length(),
                                );
                                // a non-uniform scale: the world box's test only
                                if (s.max_element() - s.min_element()) > 1e-5 * s.max_element()
                                    || s.x <= 0.0
                                {
                                    return true;
                                }
                                let p = m.inverse().transform_point3(l.pos);
                                box_sphere(c, e, p, l.range / s.x)
                            })
                    }
                };
                if !reaches {
                    continue;
                }
                let mut key = if l.kind == 1 {
                    l.importance * if l.shadows { 16.0 } else { 1.0 }
                } else {
                    l.importance
                        / (1.0 + (center - l.pos).length_squared() * 25.0 / (l.range * l.range))
                };
                key += match l.mode {
                    1 => 1000.0,
                    2 => -1000.0,
                    _ => 0.0,
                };
                culled.push((k, key));
            }
            // std::sort on at most 32 entries is an insertion sort: stable
            culled.sort_by(|a, b| b.1.total_cmp(&a.1));
            let (mut pixel, mut vertex) = (0usize, 0usize);
            let mut slots = [0usize; 4];
            // outside the main light's culling mask the first directional (not NotImportant) is
            // the main light, else none (_LightColor0 0)
            let mut main = (has_main && active[0].mask & layer != 0).then_some(0);
            for &(k, _) in culled.iter() {
                let l = &active[k];
                if main.is_some() && k == 0 {
                    continue;
                }
                if main.is_none() && l.kind == 1 && l.mode != 2 {
                    main = Some(k);
                    continue;
                }
                let per_pixel = match l.mode {
                    1 => true,
                    2 => false,
                    _ => pixel < pixel_count,
                };
                if per_pixel {
                    pixel += 1;
                    if let Some(p) = l.pixel {
                        o.pixel |= 1 << p;
                    }
                } else if l.kind != 1 && vertex < 4 {
                    slots[vertex] = k;
                    vertex += 1;
                } else if l.kind == 1 {
                    add_sh(&mut o.sh, -l.axes[0], l.color);
                } else {
                    let v = l.pos - center;
                    let dir = if v.length_squared() > 1e-30 {
                        v.normalize()
                    } else {
                        Vec3::ZERO
                    };
                    let (r2, e2) = (l.range * l.range, extent.length_squared());
                    let mut att = 1.0 / (1.0 + v.length_squared().max(e2) * 25.0 / r2);
                    if r2 < e2 {
                        att *= r2 / e2;
                    }
                    add_sh(&mut o.sh, dir, l.color.map(|c| c * att));
                }
            }
            // the last vertex light fades with its key's place between its neighbours' (the
            // index counts the culled list, directional lights included)
            let mut fade = 1.0;
            let e = pixel + vertex;
            if e >= 4 && e < culled.len() {
                let (prev, cur, next) = (culled[e - 2].1, culled[e - 1].1, culled[e].1);
                if prev - next < 1000.0 {
                    fade = ((cur - next) / (prev - next + 0.001)).clamp(0.0, 1.0);
                }
            }
            let v = &mut o.vertex;
            v.atten = [1.0; 4];
            for (j, &k) in slots[..vertex].iter().enumerate() {
                let l = &active[k];
                let f = if j + 1 == vertex { fade } else { 1.0 };
                v.x[j] = l.pos.x;
                v.y[j] = l.pos.y;
                v.z[j] = l.pos.z;
                v.atten[j] = 25.0 / (l.range * l.range);
                v.colors[j] = l.color.map(|c| c * f);
            }
            v.count = vertex;
            if !sky {
                o.main = main.map(|k| {
                    let f = active[k].axes[0];
                    ([-f.x, -f.y, -f.z, 0.0], active[k].color)
                });
            }
        }
        self.object_lights = out;
    }
}

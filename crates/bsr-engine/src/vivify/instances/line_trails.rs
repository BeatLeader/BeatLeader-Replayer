//! TrailRenderers: Unity's point history replayed from the saber's recorded frames, the line
//! built on the CPU for the main view into a world-space mesh of its own instance (as Unity's).

use super::*;
use bsr_particles::line::{self, Alignment, LineInput, LineMesh, LineParams};
use bsr_particles::trail_renderer::{TrailParams, TrailState};

/// The recorded saber frames the models' TrailRenderers replay.
#[derive(Clone, Copy)]
pub struct SaberHistory<'a> {
    pub trails: &'a bsr_game::objects::saber_trail::SaberTrails,
    pub song_time: f32,
    pub hands: [bool; 2],
}

/// Points a trail's mesh holds: its time at 240 frames a second.
const POINTS_PER_SECOND: f32 = 240.0;
const MAX_POINTS: usize = 4096;

pub(in crate::vivify) struct LineTrail {
    owner: usize,
    node: usize,
    renderer: usize,
    params: TrailParams,
    points_cap: usize,
    /// (instance, mesh) once drawn
    built: Option<(usize, usize)>,
    state: TrailState,
    /// the replay frames simulated, the last one's position and the follow they ran with
    next: usize,
    prev: Option<Vec3>,
    follow: Option<(usize, Mat4)>,
    points: Vec<Vec3>,
    widths: Vec<f32>,
    mesh: LineMesh,
    floats: Vec<f32>,
}

impl LineTrail {
    pub(super) fn new(
        owner: usize,
        node: usize,
        renderer: usize,
        settings: &serde_json::Value,
    ) -> LineTrail {
        let params = TrailParams::parse(settings);
        let points_cap =
            ((params.time.max(0.0) * POINTS_PER_SECOND).ceil() as usize + 4).clamp(8, MAX_POINTS);
        LineTrail {
            owner,
            node,
            renderer,
            params,
            points_cap,
            built: None,
            state: TrailState::default(),
            next: 0,
            prev: None,
            follow: None,
            points: Vec::new(),
            widths: Vec::new(),
            mesh: LineMesh::default(),
            floats: Vec::new(),
        }
    }

    fn reset(&mut self, follow: Option<(usize, Mat4)>) {
        self.state.clear();
        self.next = 0;
        self.prev = None;
        self.follow = follow;
    }

    /// The game frames before `song_time`, then this one with the model where it is now; the
    /// line's points and static texture offset.
    fn simulate(
        &mut self,
        history: &SaberHistory,
        hand: usize,
        offset: Mat4,
        local: Vec3,
        head: Vec3,
    ) -> Option<f32> {
        let trails = history.trails;
        let times = trails.times();
        let ts = trails.time_scale();
        let end = times.partition_point(|&t| t < history.song_time);
        if self.follow != Some((hand, offset)) || end < self.next {
            self.reset(Some((hand, offset)));
        }
        let p = &self.params;
        for (k, &t) in times.iter().enumerate().take(end).skip(self.next) {
            let pos = (trails.saber_matrix(hand, k) * offset).transform_point3(local);
            let time = t / ts;
            match self.prev {
                None => self.state.place(pos),
                Some(q) if q != pos => self.state.moved(p, time, pos, p.emitting),
                Some(_) => {}
            }
            self.state.remove_old(time, p.time);
            self.prev = Some(pos);
        }
        self.next = end;
        let now = history.song_time / ts;
        let mut state = self.state.clone();
        match self.prev {
            None => state.place(head),
            Some(q) if q != head => state.moved(p, now, head, p.emitting),
            Some(_) => {}
        }
        state.remove_old(now, p.time);
        let offset = state.line_points(
            now,
            p.time,
            head,
            p.emitting,
            &mut self.points,
            &mut self.widths,
        )?;
        self.points.truncate(self.points_cap);
        self.widths.truncate(self.points_cap);
        Some(offset)
    }
}

/// LineBuilder's vertex and index counts for `n` points.
fn capacity(p: &LineParams, n: usize) -> (usize, usize) {
    let (c, caps) = (p.corner_vertices as usize, p.cap_vertices as usize);
    let mut v = 2 * n + c * (2 * n).saturating_sub(4);
    let mut i = 6 * n.saturating_sub(1) + 3 * c * n.saturating_sub(2);
    if caps > 0 {
        v += 2 * caps + 6;
        i += 6 * caps + 6;
    }
    (v, i)
}

impl VivifyRenderer {
    fn build_line_trail(&mut self, device: &wgpu::Device, k: usize) -> (usize, usize) {
        let lt = &self.line_trails[k];
        let owner = &self.instances[lt.owner].nodes[lt.node];
        let name = owner.name.clone();
        let mut renderer = owner.renderers[lt.renderer].clone();
        renderer.enabled = true;
        let (vertices, indices) = capacity(&lt.params.line, lt.points_cap);
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        self.meshes.push(GpuMesh {
            vertex_buffer: buffer(
                "vivify trail renderer",
                vertices as u64 * STRIDE,
                wgpu::BufferUsages::VERTEX,
            ),
            index_buffer: buffer(
                "vivify trail renderer",
                indices as u64 * 4,
                wgpu::BufferUsages::INDEX,
            ),
            submeshes: vec![(0, 0, 0)],
            bounds: (Vec3::ZERO, Vec3::ZERO),
            index_count: indices as u32,
        });
        let mesh = self.meshes.len() - 1;
        let node: pack::Node = serde_json::from_value(serde_json::json!({
            "name": name, "parent": null, "active": true, "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0], "renderers": [renderer], "animator": null, "other": []
        }))
        .expect("a trail renderer node");
        let instance = self.instances.len();
        self.instances.push(Instance {
            nodes: vec![node.clone()],
            start: 0.0,
            lead: None,
            parent: Mat4::IDENTITY,
            mpb: Vec::new(),
            values: Vec::new(),
            local: vec![(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)],
            active: vec![true],
            world: vec![Mat4::IDENTITY],
            rotation: vec![Quat::IDENTITY],
            overrides: vec![Vec::new()],
            slots: vec![Vec::new()],
            animators: Vec::new(),
            particles: None,
            machines: Vec::new(),
            root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
            moving: Vec::new(),
            camera_values: Vec::new(),
            renderer_enabled: Vec::new(),
            light_values: Vec::new(),
            graphics: Vec::new(),
        });
        self.active.resize(self.instances.len(), false);
        let r = &node.renderers[0];
        let face = DrawSource {
            instance,
            node: 0,
            renderer: 0,
            mesh,
            submesh: 0,
            slot: 0,
            skin: None,
            sorting_order: r.sorting_order,
        };
        let first = self.draws.len();
        self.build_slot_draws(device, face, &node, r, &r.materials, &HashMap::new());
        self.order.extend(first..self.draws.len());
        (instance, mesh)
    }

    /// After the animators: each saber TrailRenderer's line for this frame.
    pub(in crate::vivify) fn update_line_trails(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        history: Option<SaberHistory>,
    ) {
        let Some(inp) = self.inputs else {
            return;
        };
        for k in 0..self.line_trails.len() {
            let (owner, node, renderer) = {
                let lt = &self.line_trails[k];
                (lt.owner, lt.node, lt.renderer)
            };
            let follow = self.follow.get(owner).copied().flatten();
            let inst = &self.instances[owner];
            let enabled = inst
                .renderer_enabled
                .get(node)
                .copied()
                .flatten()
                .unwrap_or(inst.nodes[node].renderers[renderer].enabled);
            let shown = self.active.get(owner).copied().unwrap_or(false)
                && inst.active.get(node).copied().unwrap_or(false)
                && enabled;
            let history = history.filter(|h| follow.is_some_and(|(hand, _)| h.hands[hand]));
            let (Some(history), Some((hand, offset)), true) = (history, follow, shown) else {
                if let Some((ii, _)) = self.line_trails[k].built {
                    self.active[ii] = false;
                }
                continue;
            };
            let world = inst.world[node];
            let local = inst
                .parent
                .inverse()
                .transform_point3(world.w_axis.truncate());
            let (mpb, values) = (inst.mpb.clone(), inst.values.clone());
            let built = match self.line_trails[k].built {
                Some(b) => b,
                None => {
                    let b = self.build_line_trail(device, k);
                    self.line_trails[k].built = Some(b);
                    b
                }
            };
            let (ii, mesh) = built;
            let lt = &mut self.line_trails[k];
            let head = world.w_axis.truncate();
            let count = match lt.simulate(&history, hand, offset, local, head) {
                Some(static_offset) => {
                    let (to_line, from_line) = match lt.params.line.alignment {
                        Alignment::View => (inp.view_rh, inp.view_rh.inverse()),
                        Alignment::TransformZ => line::transform_z_frame(world),
                    };
                    let input = LineInput {
                        points: &lt.points,
                        widths: &lt.widths,
                        to_line,
                        from_line,
                        static_offset,
                        linear: lt.params.apply_active_color_space,
                    };
                    line::build(&lt.params.line, &input, &mut lt.mesh);
                    lt.mesh.indices.len()
                }
                None => 0,
            };
            if count > 0 {
                write_line_mesh(queue, &self.meshes[mesh], &lt.mesh, &mut lt.floats);
                let (lo, hi) = lt.mesh.vertices.iter().fold(
                    (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                    |(lo, hi), v| (lo.min(v.position), hi.max(v.position)),
                );
                self.meshes[mesh].bounds = ((lo + hi) * 0.5, (hi - lo) * 0.5);
                self.sort_origins.insert(ii, (lo + hi) * 0.5);
            }
            self.meshes[mesh].submeshes[0].1 = count as u32;
            self.active[ii] = count > 0;
            let inst = &mut self.instances[ii];
            inst.mpb = mpb;
            inst.values = values;
        }
    }
}

fn write_line_mesh(queue: &wgpu::Queue, gpu: &GpuMesh, mesh: &LineMesh, floats: &mut Vec<f32>) {
    let stride = (STRIDE / 4) as usize;
    floats.clear();
    floats.resize(mesh.vertices.len() * stride, 0.0);
    for (v, x) in mesh.vertices.iter().zip(floats.chunks_exact_mut(stride)) {
        x[0..3].copy_from_slice(&v.position.to_array());
        x[6..10].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
        for (c, b) in x[10..14].iter_mut().zip(v.color) {
            *c = b as f32 / 255.0;
        }
        x[14..18].copy_from_slice(&[v.uv.x, v.uv.y, 0.0, 1.0]);
        for j in 1..8 {
            x[14 + 4 * j + 3] = 1.0;
        }
    }
    queue.write_buffer(&gpu.vertex_buffer, 0, bytemuck::cast_slice(floats));
    queue.write_buffer(&gpu.index_buffer, 0, bytemuck::cast_slice(&mesh.indices));
}

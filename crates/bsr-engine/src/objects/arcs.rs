use super::*;

impl ObjectRenderer {
    pub(super) fn stage_arcs(&mut self, frame: &FrameState, stats: &mut ObjectStats) -> bool {
        let colors = self.colors;
        let hidden_kinds = self.hidden_objects;
        let mut arcs_changed = self.update_arc_points(frame);
        let base_len = self
            .arc_offsets
            .last()
            .map_or(0, |&(o, c)| (o + c) as usize);
        self.arc_scratch.truncate(base_len);
        let ghost_arc = match &self.editor.ghost {
            Some(EditorGhost::Arc { state, path }) => Some((state, path)),
            _ => None,
        };
        let ghost_meta = if let Some((_, path)) = ghost_arc {
            bsr_game::build_arc_mesh(path, &mut self.arc_mesh);
            let offset = self.arc_scratch.len() as u32;
            let count = self.arc_mesh.points.len() as u32;
            self.arc_scratch
                .extend(self.arc_mesh.points.iter().map(|p| ArcPointGpu {
                    a: [p.position.x, p.position.y, p.path_t, p.z_normalized],
                    n: Vec4::from((p.normal, 0.0)).to_array(),
                    b: Vec4::from((p.binormal, 0.0)).to_array(),
                }));
            arcs_changed = true;
            Some((offset, count, self.arc_mesh.length))
        } else {
            None
        };
        let start = self.instances.len() as u32;
        let mut max_points = 0u32;
        for (k, a) in frame.arcs.iter().enumerate() {
            // hidden arcs keep their meshes: the point buffer follows the live arcs
            if hidden_kinds & hidden::ARCS != 0 {
                break;
            }
            let Some(&(offset, count)) = self.arc_offsets.get(k) else {
                continue;
            };
            let Some(entry) = self.arc_cache.get(&a.arc) else {
                continue;
            };
            let path = &self.arc_paths[a.arc as usize];
            max_points = max_points.max(count);
            // InverseTransformPoint; the rotation-only inverse where the transform collapsed
            let world = a.world;
            let det = world.determinant();
            // the sabers hang under Noodle's player track
            let point = frame.player.map_or(a.attraction_point, |p| {
                p.transform_point3(a.attraction_point)
            });
            let saber = if det.is_finite() && det.abs() > 1e-12 {
                world.inverse().transform_point3(point)
            } else {
                a.rotation.inverse() * (point - a.position)
            };
            // SliderShaderHelper.SetColor: initColor · intensity (all four channels); Chroma's
            // SliderColorizer sets _initColor
            let c = a
                .chroma_color
                .map_or_else(|| colors.for_type(a.color as i32), |c| c.to_array());
            let k_i = a.intensity;
            let col = linear([c[0] * k_i, c[1] * k_i, c[2] * k_i, 1.0]);
            self.instances.push(Instance {
                model: world.to_cols_array_2d(),
                p: [
                    [saber.x, saber.y, saber.z, a.attraction],
                    [a.time_since_head_jump, a.njs, a.jump_distance, a.z_length],
                    [
                        a.head_jump.x,
                        a.head_jump.y,
                        a.head_jump.z,
                        a.tail_head_jump_offset_difference,
                    ],
                    [a.tail_jump.x, a.tail_jump.y, a.tail_jump.z, entry.length],
                    // _Random: SpawnSlider's IRandom draw (the harness's fixed answer, else
                    // bsr-game's stand-in); _Cutout = 1 - Noodle dissolve
                    [
                        path.head_fade_length,
                        path.tail_fade_length,
                        self.fixed_random
                            .filter(|_| self.ab & AB_ARC_RANDOM == 0)
                            .unwrap_or(a.random),
                        1.0 - a.dissolve,
                    ],
                    [col[0], col[1], col[2], c[3] * k_i],
                    [offset as f32, count as f32, 0.0, 0.0],
                    [0.0; 4],
                    [0.0; 4],
                ],
            });
        }
        if let (Some((a, path)), Some((offset, count, length))) = (ghost_arc, ghost_meta) {
            if count > 1 {
                max_points = max_points.max(count);
                let c = colors.for_type(a.color as i32);
                let k_i = a.intensity;
                let col = linear([c[0] * k_i, c[1] * k_i, c[2] * k_i, 1.0]);
                self.instances.push(Instance {
                    model: a.world.to_cols_array_2d(),
                    p: [
                        [0.0, 0.0, 1000.0, 0.0],
                        [a.time_since_head_jump, a.njs, a.jump_distance, a.z_length],
                        [0.0; 4],
                        [0.0, 0.0, 0.0, length],
                        [path.head_fade_length, path.tail_fade_length, a.random, 0.0],
                        [col[0], col[1], col[2], c[3] * k_i],
                        [offset as f32, count as f32, 0.0, 0.0],
                        [0.0; 4],
                        [0.0; 4],
                    ],
                });
            }
        }
        let arc_range = start..self.instances.len() as u32;
        stats.arcs = arc_range.len();
        if !arc_range.is_empty() && max_points > 1 {
            self.draws.push(DrawCmd {
                kind: Kind::Arc,
                mesh: None,
                vertices: 12 * (max_points - 1),
                instances: arc_range,
            });
        }
        arcs_changed
    }

    pub(super) fn update_arc_points(&mut self, frame: &FrameState) -> bool {
        let same = self.live_arcs.len() == frame.arcs.len()
            && self
                .live_arcs
                .iter()
                .zip(&frame.arcs)
                .all(|(a, b)| *a == b.arc);
        if same {
            return false;
        }
        self.live_arcs.clear();
        self.live_arcs.extend(frame.arcs.iter().map(|a| a.arc));
        // SliderMeshController builds a mesh once at the spawn, from the spawn-time path
        for &arc in &self.live_arcs {
            if self.arc_cache.contains_key(&arc) {
                continue;
            }
            let Some(path) = self.arc_paths.get(arc as usize) else {
                continue;
            };
            bsr_game::build_arc_mesh(path, &mut self.arc_mesh);
            let points = self
                .arc_mesh
                .points
                .iter()
                .map(|p| ArcPointGpu {
                    a: [p.position.x, p.position.y, p.path_t, p.z_normalized],
                    n: Vec4::from((p.normal, 0.0)).to_array(),
                    b: Vec4::from((p.binormal, 0.0)).to_array(),
                })
                .collect();
            self.arc_cache.insert(
                arc,
                ArcEntry {
                    points,
                    length: self.arc_mesh.length,
                },
            );
        }
        let live: std::collections::HashSet<u32> = self.live_arcs.iter().copied().collect();
        self.arc_cache.retain(|k, _| live.contains(k));
        self.arc_scratch.clear();
        self.arc_offsets.clear();
        for &arc in &self.live_arcs {
            match self.arc_cache.get(&arc) {
                Some(e) => {
                    self.arc_offsets
                        .push((self.arc_scratch.len() as u32, e.points.len() as u32));
                    self.arc_scratch.extend_from_slice(&e.points);
                }
                None => self.arc_offsets.push((0, 0)),
            }
        }
        true
    }
}

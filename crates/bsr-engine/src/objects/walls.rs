use super::update::push_draw;
use super::*;

impl ObjectRenderer {
    /// Custom/ScreenDisplacementHD's INSTANCING_ON fragment never sets up the instance id: a batch
    /// reads its first instance's object origin, _CutoutTexOffset and _Cutout. A batch = unculled
    /// cores at the same sort distance with equal _Color and spawn time; in a tie the smaller x
    /// draws first. Call after `update`, before the main pass.
    pub fn batch_wall_cores(&mut self, queue: &wgpu::Queue, eye: Vec3, view_proj: Mat4) {
        const SORT_TIE: f32 = 1e-5;
        const SAME_SPAWN: f32 = 1e-4;
        let range = self.wall_range.clone();
        if range.len() < 2 || self.gpu.is_none() {
            return;
        }
        let mut order = std::mem::take(&mut self.core_order);
        order.clear();
        for k in range.clone() {
            let inst = &mut self.instances[k as usize];
            let own = inst.p[6];
            inst.p[8] = [own[0], own[1], own[2], inst.p[1][3]];
            if inst.p[2][3] < 0.5 {
                continue;
            }
            let model = Mat4::from_cols_array_2d(&inst.model);
            let dims = Vec3::new(inst.p[2][0], inst.p[2][1], inst.p[2][2]);
            let offset = Vec3::new(0.0, dims.y * 0.5, dims.z * 0.5);
            let half = (dims - Vec3::splat(0.01)) * 0.5;
            // reversed Z: 0 <= z <= w
            let corners = (0..8).map(|c| {
                let s = Vec3::new(
                    if c & 1 == 0 { -1.0 } else { 1.0 },
                    if c & 2 == 0 { -1.0 } else { 1.0 },
                    if c & 4 == 0 { -1.0 } else { 1.0 },
                );
                view_proj * model * (offset + s * half).extend(1.0)
            });
            let mut out = [true; 6];
            for c in corners {
                let tests = [
                    c.x + c.w >= 0.0,
                    c.w - c.x >= 0.0,
                    c.y + c.w >= 0.0,
                    c.w - c.y >= 0.0,
                    c.z >= 0.0,
                    c.w - c.z >= 0.0,
                ];
                for (o, t) in out.iter_mut().zip(tests) {
                    *o &= !t;
                }
            }
            if out.iter().any(|&o| o) {
                continue;
            }
            let center = model.transform_point3(offset);
            order.push((k, center, center.distance(eye)));
        }
        sort_wall_cores(&mut order, SORT_TIE);
        let mut first: Option<(u32, Vec3, f32)> = None;
        for &(k, center, dist) in &order {
            let same = first.is_some_and(|(f, _, fd)| {
                let (a, b) = (&self.instances[f as usize], &self.instances[k as usize]);
                (fd - dist).abs() < SORT_TIE
                    && (self.wall_spawn[(f - range.start) as usize]
                        - self.wall_spawn[(k - range.start) as usize])
                        .abs()
                        < SAME_SPAWN
                    && a.p[0] == b.p[0]
            });
            if !same {
                first = Some((k, center, dist));
                continue;
            }
            let (f, fc, _) = first.unwrap();
            let src = self.instances[f as usize].p[8];
            let d = center - fc;
            self.instances[k as usize].p[8] = [src[0] + d.x, src[1] + d.y, src[2] + d.z, src[3]];
        }
        self.core_order = order;
        let size = std::mem::size_of::<Instance>();
        let bytes: &[u8] =
            bytemuck::cast_slice(&self.instances[range.start as usize..range.end as usize]);
        queue.write_buffer(
            &self.instance_buffer,
            (range.start as usize * size) as u64,
            bytes,
        );
    }
}

/// Two total sorts: a comparator calling cores within `tie` equal is not transitive, and Rust's
/// sort panics on it.
pub(super) fn sort_wall_cores(order: &mut [(u32, Vec3, f32)], tie: f32) {
    order.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && (order[i].2 - order[j].2).abs() < tie {
            j += 1;
        }
        if j - i > 1 {
            order[i..j].sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then(a.0.cmp(&b.0)));
        }
        i = j;
    }
}

impl ObjectRenderer {
    pub(super) fn stage_walls(
        &mut self,
        level: &bsr_game::Level,
        frame: &FrameState,
        stats: &mut ObjectStats,
    ) {
        let colors = self.colors;
        let hidden_kinds = self.hidden_objects;
        // StretchableObstacle.SetAllProperties (colors linearized after the C# math): _Color = the
        // scheme or Chroma color, _TintColor = Lerp(color, white, _obstacleCoreLerpToWhiteFactor),
        // _AddColor = color · _addColorMultiplier with alpha 0.
        let start = self.instances.len() as u32;
        let lerp = |a: f32, b: f32| a + (b - a) * CORE_LERP_TO_WHITE;
        let wall_colors = |oc: [f32; 4]| {
            (
                linear(oc),
                linear([
                    lerp(oc[0], 1.0),
                    lerp(oc[1], 1.0),
                    lerp(oc[2], 1.0),
                    lerp(oc[3], 1.0),
                ]),
                linear([
                    oc[0] * ADD_COLOR_MUL,
                    oc[1] * ADD_COLOR_MUL,
                    oc[2] * ADD_COLOR_MUL,
                    0.0,
                ]),
            )
        };
        let scheme_wall = wall_colors(colors.obstacle);
        let custom_walls = self.custom[CustomKind::Wall as usize]
            .as_ref()
            .filter(|s| s.custom_walls.is_some());
        let wall_bits =
            hidden_kinds & (hidden::WALLS | hidden::DECOR_WALLS | hidden::INTERACTABLE_WALLS);
        let wall_hidden = |o: &bsr_game::ObstacleState| {
            if o.obstacle == u32::MAX || wall_bits == 0 {
                return false;
            }
            let i = o.obstacle as usize;
            (wall_bits & hidden::INTERACTABLE_WALLS != 0 && !level.wall_is_non_interactable(i))
                || wall_bits
                    & (if level.wall_is_decorative(i) {
                        hidden::DECOR_WALLS
                    } else {
                        hidden::WALLS
                    })
                    != 0
        };
        for o in frame
            .obstacles
            .iter()
            .filter(|o| o.obstacle != u32::MAX && !wall_hidden(o))
        {
            if self
                .only_walls
                .is_some_and(|(a, b)| o.obstacle < a || o.obstacle > b)
            {
                continue;
            }
            let frame_dims = [o.width * INIT_WIDTH_MUL, o.height, o.length];
            let drawable = frame_dims.iter().all(|&d| d != 0.0);
            let core_dims = [o.render_width, o.height, o.length];
            let (frame_color, tint, add) = o
                .chroma_color
                .map_or(scheme_wall, |c| wall_colors(c.to_array()));
            let core_offset = cutout_offset(
                o.obstacle.wrapping_mul(4).wrapping_add(1) ^ 0x4000_0000,
                self.fixed_random,
            );
            let frame_offset =
                cutout_offset(o.obstacle.wrapping_mul(4) ^ 0x4000_0000, self.fixed_random);
            if let Some(skins) = custom_walls {
                let spawn = level
                    .obstacles
                    .get(o.obstacle as usize)
                    .map_or(frame.song_time, |d| d.spawn_time);
                let w = crate::vivify::WallValues {
                    world: o.world,
                    frame_dims,
                    core_dims,
                    color: frame_color,
                    tint,
                    add,
                    cutout: 1.0 - o.dissolve,
                    frame_offset,
                    core_offset,
                    uv_offset: spawn,
                    frame_active: self.post_process_enabled && drawable,
                };
                skins.custom_wall(
                    level,
                    &w,
                    linear(colors.obstacle),
                    spawn,
                    &mut self.custom_objects[CustomKind::Wall as usize],
                );
            }
            self.instances.push(Instance {
                model: o.world.to_cols_array_2d(),
                p: [
                    frame_color,
                    // ObstacleDissolve's _Cutout (frame and core) = 1 - Noodle dissolve
                    [
                        frame_dims[0],
                        frame_dims[1],
                        frame_dims[2],
                        1.0 - o.dissolve,
                    ],
                    [
                        core_dims[0],
                        core_dims[1],
                        core_dims[2],
                        (if drawable { 1.0 } else { 0.0 }) + (if o.selected { 2.0 } else { 0.0 }),
                    ],
                    tint,
                    add,
                    frame_offset,
                    core_offset,
                    [
                        frame_dims[0] + FAKE_GLOW_OFFSET,
                        frame_dims[1] + FAKE_GLOW_OFFSET,
                        frame_dims[2] + FAKE_GLOW_OFFSET,
                        FAKE_GLOW_EDGE,
                    ],
                    // the HD core's own until batch_wall_cores groups it
                    [
                        core_offset[0],
                        core_offset[1],
                        core_offset[2],
                        1.0 - o.dissolve,
                    ],
                ],
            });
            self.wall_spawn.push(o.jump_elapsed);
        }
        let walls = start..self.instances.len() as u32;
        self.wall_range = walls.clone();
        stats.obstacles = walls.len();
        if let Some(o) = frame.obstacles.iter().find(|o| o.obstacle == u32::MAX) {
            let g_start = self.instances.len() as u32;
            let (frame_color, tint, add) = o
                .chroma_color
                .map_or(scheme_wall, |c| wall_colors(c.to_array()));
            let frame_dims = [o.width * INIT_WIDTH_MUL, o.height, o.length];
            let core_dims = [o.render_width, o.height, o.length];
            let drawable = frame_dims.iter().all(|&d| d != 0.0);
            self.instances.push(Instance {
                model: o.world.to_cols_array_2d(),
                p: [
                    frame_color,
                    [frame_dims[0], frame_dims[1], frame_dims[2], 0.0],
                    [
                        core_dims[0],
                        core_dims[1],
                        core_dims[2],
                        (if drawable { 1.0 } else { 0.0 }) + (if o.selected { 2.0 } else { 0.0 }),
                    ],
                    tint,
                    add,
                    [0.0; 4],
                    [0.0; 4],
                    [
                        frame_dims[0] + FAKE_GLOW_OFFSET,
                        frame_dims[1] + FAKE_GLOW_OFFSET,
                        frame_dims[2] + FAKE_GLOW_OFFSET,
                        FAKE_GLOW_EDGE,
                    ],
                    [0.0; 4],
                ],
            });
            self.ghost_wall_range = g_start..self.instances.len() as u32;
        }
        // a custom wall's InitWall: the DepthWrite renderer off, the parts it replaces or disables
        // without their mesh
        let custom = custom_walls.and_then(|s| s.custom_walls.as_ref());
        let (frame_shown, core_shown, glow_shown) = custom.map_or((true, true, true), |c| {
            (
                c.frame.is_none() && !c.disable_frame,
                c.core.is_none() && !c.disable_core,
                !c.disable_fake_glow,
            )
        });
        // ConditionalActivations on PostProcessEnabled: the frame only with it, the fake glow only
        // without
        if self.post_process_enabled && frame_shown {
            push_draw(
                &mut self.draws,
                Kind::WallFrame,
                MeshId::WallFrame,
                walls.clone(),
            );
        }
        // the DepthWrite box under the core: the soft-depth pass's wall caster
        if custom.is_none() {
            push_draw(
                &mut self.draws,
                Kind::WallDepth,
                MeshId::WallCore,
                walls.clone(),
            );
        }
        if core_shown {
            push_draw(
                &mut self.draws,
                if self.screen_displacement {
                    Kind::WallCoreGrab
                } else {
                    Kind::WallCoreLW
                },
                MeshId::WallCore,
                walls.clone(),
            );
        }
        if !self.post_process_enabled && glow_shown {
            push_draw(
                &mut self.draws,
                Kind::WallFakeGlow,
                MeshId::WallFakeGlow,
                walls,
            );
        }
    }
}

use super::*;

/// common.wgsl `paint_at`: p[0..8] its stops (C# gamma rgb), p[8].x their count.
pub(super) fn paint_instance(paint: &crate::viewer::HighlightPaint) -> Instance {
    let mut slot = Instance::zeroed();
    let n = (paint.count as usize).min(crate::viewer::MAX_STOPS);
    for (k, s) in paint.stops.iter().take(n).enumerate() {
        slot.p[k] = [s[0], s[1], s[2], 1.0];
    }
    slot.p[8] = [n as f32, 0.0, 0.0, 0.0];
    slot
}

pub(super) fn append_groups<const N: usize>(
    instances: &mut Vec<Instance>,
    groups: &[Vec<Instance>; N],
) -> [Range<u32>; N] {
    let mut ranges: [Range<u32>; N] = std::array::from_fn(|_| 0..0);
    for (r, g) in ranges.iter_mut().zip(groups) {
        let start = instances.len() as u32;
        instances.extend_from_slice(g);
        *r = start..instances.len() as u32;
    }
    ranges
}

pub(super) fn push_draw(draws: &mut Vec<DrawCmd>, kind: Kind, mesh: MeshId, r: Range<u32>) {
    if !r.is_empty() {
        draws.push(DrawCmd {
            kind,
            mesh: Some(mesh),
            vertices: 0,
            instances: r,
        });
    }
}

impl ObjectRenderer {
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        level: &bsr_game::Level,
        frame: &FrameState,
    ) {
        self.draws.clear();
        self.passed_draws.clear();
        self.instances.clear();
        self.vivify_objects.clear();
        self.custom_objects.iter_mut().for_each(Vec::clear);
        self.custom_saber_trails.clear();
        self.vivify_trails.clear();
        self.wall_spawn.clear();
        self.wall_range = 0..0;
        self.ghost_wall_range = 0..0;
        self.ghost_note = None;
        if self.ghost_wall_pipeline.is_none()
            && frame.obstacles.iter().any(|o| o.obstacle == u32::MAX)
        {
            self.ghost_wall_pipeline = self.pipeline_source.wireframe_wall_pipeline(device);
        }
        if self.ghost_note_pipelines.is_none()
            && (self.transparent_passed_notes || frame.notes.iter().any(|n| n.note == u32::MAX))
        {
            self.ghost_note_pipelines = Some(self.pipeline_source.ghost_note_pipelines(device));
        }
        for s in &mut self.scratch {
            s.clear();
        }
        for s in &mut self.passed_scratch {
            s.clear();
        }
        let cameras = self.vivify.as_ref().map_or(0, |s| s.cameras.len());
        self.layer_scratch.resize_with(cameras, Default::default);
        self.layer_draws.resize_with(cameras, Vec::new);
        for (l, d) in self
            .layer_scratch
            .iter_mut()
            .zip(self.layer_draws.iter_mut())
        {
            l.iter_mut().for_each(Vec::clear);
            d.clear();
        }
        let mut stats = ObjectStats::default();
        // instance 0: the globals (common.wgsl globals())
        let mut g = Instance::zeroed();
        let lane_y = if self.noodle_features && self.ab & AB_NOODLE_UNCAPPER == 0 {
            NOODLE_TRACK_LANE_Y
        } else {
            self.track_lane_y
        };
        g.p[0] = [frame.song_time, lane_y, 0.0, 0.0];
        // _BaseColorBoost (NoPostProcessMainEffectSO's without post-processing),
        // _BaseColorBoostThreshold 0
        g.p[1] = [
            if self.post_process_enabled {
                1.0
            } else {
                crate::graphics::NO_POST_PROCESS_BASE_COLOR_BOOST
            },
            0.0,
            -self.spawn_rotation.to_radians(),
            0.0,
        ];
        let style = self.viewer.highlight;
        g.p[2] = [
            style.gradient_speed,
            style.outline_width,
            if style.outline_glow { 1.0 } else { 0.0 },
            0.0,
        ];
        self.instances.push(g);
        self.stage_notes(level, frame, &mut stats);
        let debris_rows = self.stage_debris(level, frame);
        self.stage_spawn_flashes(level, frame);
        self.stage_shockwave(level, frame);
        self.stage_cut_sparks(level, frame);
        self.stage_lane_lights(frame);
        self.stage_walls(level, frame, &mut stats);
        let arcs_changed = self.stage_arcs(frame, &mut stats);
        self.stage_sabers(level, frame, debris_rows);
        let trail_bytes = self.stage_trails(queue, frame);

        let hidden_kinds = self.hidden_objects;
        // stable: keeps the per-kind order above
        self.draws.sort_by_key(|d| d.kind);
        // an extension module's headset replaces it, the side views too
        if let Some((model, opacity)) = self.headset.filter(|_| {
            hidden_kinds & hidden::HEADSET == 0
                && self.headset_vertices > 0
                && !self.ext_hide.headset
        }) {
            let grey = gamma_to_linear(0.85);
            let start = self.instances.len() as u32;
            let mut p = [[0.0; 4]; 9];
            p[0] = [grey, grey, grey, opacity.clamp(0.0, 1.0)];
            self.instances.push(Instance {
                model: model.to_cols_array_2d(),
                p,
            });
            let kind = if opacity >= 1.0 {
                Kind::HeadsetOpaque
            } else {
                Kind::HeadsetBlend
            };
            self.draws.push(DrawCmd {
                kind,
                mesh: None,
                vertices: self.headset_vertices,
                instances: start..start + 1,
            });
        }
        // the viewer's reducedDebris
        if !self.viewer.debris {
            self.draws.retain(|d| d.kind != Kind::Debris);
        }
        if !self.viewer.cut_sparks {
            self.draws
                .retain(|d| !matches!(d.kind, Kind::NoteSparkles | Kind::BombSparkles));
        }
        if !self.hidden.is_empty() {
            let hidden = &self.hidden;
            self.draws.retain(|d| !hidden.contains(&d.kind));
            if hidden.contains(&Kind::BeatEffectSprite) {
                self.effect_lights.clear();
            }
        }
        if self.hide_beat_lines {
            self.beat_line_lights.clear();
            self.floor_tile_lights.clear();
        }

        let mut regroup = false;
        if self.instances.len() > self.instance_capacity {
            self.instance_capacity = self.instances.len().next_power_of_two();
            self.instance_buffer = Self::buffer(
                device,
                "object instances",
                self.instance_capacity * std::mem::size_of::<Instance>(),
            );
            regroup = true;
        }
        if arcs_changed && self.arc_scratch.len() > self.point_capacity {
            self.point_capacity = self.arc_scratch.len().next_power_of_two();
            self.point_buffer = Self::buffer(
                device,
                "arc points",
                self.point_capacity * std::mem::size_of::<ArcPointGpu>(),
            );
            regroup = true;
        }
        if regroup {
            self.rebuild_group(device);
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.instances);
        queue.write_buffer(&self.instance_buffer, 0, bytes);
        stats.upload_bytes = bytes.len() + trail_bytes;
        stats.debris = self.debris_states.len();
        if arcs_changed && !self.arc_scratch.is_empty() {
            let pb: &[u8] = bytemuck::cast_slice(&self.arc_scratch);
            queue.write_buffer(&self.point_buffer, 0, pb);
            stats.upload_bytes += pb.len();
            stats.arc_point_uploads = 1;
        }
        stats.instances = self.instances.len();
        stats.draws = self.draws.len();
        self.stats = stats;
    }

    fn stage_notes(
        &mut self,
        level: &bsr_game::Level,
        frame: &FrameState,
        stats: &mut ObjectStats,
    ) {
        let style = self.viewer.highlight;
        // Notes far to near (the spawn order is near to far)
        let colors = self.colors;
        let scratch = &mut self.scratch;
        let passed_scratch = &mut self.passed_scratch;
        let transparent_passed = self.transparent_passed_notes;
        let layer_scratch = &mut self.layer_scratch;
        let note_scale = self.viewer.note_scale;
        let scale = (note_scale != 1.0).then(|| Mat4::from_scale(Vec3::splat(note_scale)));
        // 0: not yet made
        let mut paint_slots = [[0u32; 3]; 4];
        let hidden_kinds = self.hidden_objects;
        // CustomModels leaves GN and DA notes to the game (integrity); its colors are the scheme's
        // sabers', not Chroma's
        let custom_notes = self.custom[CustomKind::Note as usize]
            .as_ref()
            .filter(|_| !level.modifiers.ghost_notes && !level.modifiers.disappearing_arrows);
        let show_arrows = custom_notes
            .and_then(|s| s.custom_notes.as_ref())
            .is_none_or(|c| c.show_arrows);
        let sides = [linear(colors.saber_a), linear(colors.saber_b)];
        for n in frame.notes.iter().rev() {
            if !n.visible || hidden_kinds & hidden::note_bit(n.gameplay) != 0 {
                continue;
            }
            let (ext_cube, ext_decals) = ext_hidden_parts(&self.ext_hide, level, n);
            if ext_cube && ext_decals {
                continue;
            }
            let model = scale.map_or(n.world, |s| n.world * s);
            // BombColorizer sets _SimpleColor to the Chroma color (HDR kept), alpha 1.
            // NoteColorizer replaces ColorForType's rgb on every ColorNoteVisuals block, alpha
            // kept.
            let c = if n.gameplay == GameplayType::Bomb {
                n.chroma_color.map_or(
                    self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]),
                    |c| [c.x, c.y, c.z],
                )
            } else {
                let c = n
                    .chroma_color
                    .map_or_else(|| colors.for_type(n.color as i32), |c| c.to_array());
                [c[0], c[1], c[2]]
            };
            let color = linear([c[0], c[1], c[2], 1.0]);
            let mut flags = if n.hide_cube { 0 } else { FLAG_CUBE };
            // ColorNoteVisuals: arrow and circle renderers off at 3/4 of the jump
            if n.show_decals {
                flags |= FLAG_DECALS;
            }
            if n.gameplay == GameplayType::BurstSliderElement {
                flags |= FLAG_LINK;
            }
            if ext_cube {
                flags &= !FLAG_CUBE;
            }
            if ext_decals {
                flags &= !FLAG_DECALS;
            }
            let (cube_offset, arrow_offset) = note_cutouts(n, self.fixed_random);
            // `layers`: the CreateCamera cameras whose whitelist culling still draws it
            let mut main_shown = true;
            let mut layers = 0u32;
            let map_skins = self.vivify_objects.len();
            if let Some(skins) = self.vivify.as_ref().filter(|_| (n.note as usize) < level.notes.len()) {
                layers = skins.note_layers(level, n, frame.song_time);
                if skins.note(
                    level,
                    n,
                    color,
                    cube_offset,
                    frame.song_time,
                    &mut self.vivify_objects,
                ) {
                    if layers == 0 {
                        continue;
                    }
                    main_shown = false;
                }
            }
            if let Some(skins) = custom_notes
                .filter(|_| main_shown && !ext_cube && self.vivify_objects.len() == map_skins)
            {
                if skins.custom_note(
                    level,
                    n,
                    model,
                    sides,
                    &mut self.custom_objects[CustomKind::Note as usize],
                ) {
                    flags &= !FLAG_CUBE;
                    if !show_arrows {
                        flags &= !FLAG_DECALS;
                    }
                }
            }
            // p[4] = the paint slots of its outline, arrow / dot and tint (0: none) and the
            // outline's mesh code
            let mut highlight = [0.0f32; 4];
            if let Some(cat) =
                crate::viewer::NoteHighlightStyle::category(n.highlight).filter(|_| main_shown)
            {
                for (e, paint) in style.paints[cat].iter().enumerate() {
                    if !paint.on() {
                        continue;
                    }
                    if paint_slots[cat][e] == 0 {
                        paint_slots[cat][e] = self.instances.len() as u32;
                        self.instances.push(paint_instance(paint));
                    }
                    highlight[e] = paint_slots[cat][e] as f32;
                }
            }
            let mesh_code = match n.gameplay {
                GameplayType::Normal => 0,
                GameplayType::BurstSliderHead => 1,
                GameplayType::BurstSliderElement => 2,
                GameplayType::Bomb => 3,
            };
            highlight[3] = mesh_code as f32;
            let inst = Instance {
                model: model.to_cols_array_2d(),
                p: [
                    color,
                    cube_offset,
                    arrow_offset,
                    [n.arrow_alpha, flags as f32, 0.0, 0.0],
                    if n.highlight == bsr_game::replay::view::NoteHighlight::None {
                        [0.0; 4]
                    } else {
                        highlight
                    },
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                ],
            };
            // ColorNoteVisuals: cutDirection Any shows the circle, else the arrow
            let dot = n.cut_direction == 8;
            let group = match n.gameplay {
                GameplayType::Normal => usize::from(dot),
                GameplayType::BurstSliderHead => 2 + usize::from(dot),
                GameplayType::BurstSliderElement => 4,
                GameplayType::Bomb => 5,
            };
            // the Vivify cameras draw the game's note, without the viewer's highlight
            for (k, l) in layer_scratch.iter_mut().enumerate() {
                if layers >> k & 1 == 1 {
                    let mut plain = inst;
                    plain.p[4] = [0.0; 4];
                    l[group].push(plain);
                }
            }
            if !main_shown {
                continue;
            }
            if n.note == u32::MAX {
                let mut ghost_inst = inst;
                ghost_inst.p[3][0] = 0.55;
                let idx = self.instances.len() as u32;
                self.instances.push(ghost_inst);
                let is_bomb = n.gameplay == GameplayType::Bomb;
                self.ghost_note = Some((idx, is_bomb, dot));
                continue;
            }
            if transparent_passed
                && level
                    .notes
                    .get(n.note as usize)
                    .is_some_and(|nd| nd.time < frame.song_time - 1e-3)
            {
                let mut passed_inst = inst;
                passed_inst.p[3][0] *= 0.35;
                passed_inst.p[3][2] = 0.28;
                passed_scratch[group].push(passed_inst);
            } else {
                scratch[group].push(inst);
            }
            // no cube outline while GN hides the cube
            if highlight[crate::viewer::HL_OUTLINE] > 0.0 && flags & FLAG_CUBE != 0 {
                scratch[OUTLINE_GROUP + mesh_code].push(inst);
            }
            match n.gameplay {
                GameplayType::Bomb => stats.bombs += 1,
                GameplayType::BurstSliderElement => stats.chain_links += 1,
                _ => stats.notes += 1,
            }
        }
        let ranges = append_groups(&mut self.instances, &self.scratch);
        let join = |a: &Range<u32>, b: &Range<u32>| a.start..b.end;
        // without the main effect the ConditionalMaterialSwitchers take the LW materials
        let hd = self.post_process_enabled;
        let (cube, bomb, arrow) = if hd {
            (Kind::NoteCube, Kind::Bomb, Kind::Arrow)
        } else {
            (Kind::NoteCubeLW, Kind::BombLW, Kind::ArrowLW)
        };
        let note_draws = |draws: &mut Vec<DrawCmd>, ranges: &[Range<u32>]| {
            push_draw(draws, cube, MeshId::NoteCube, join(&ranges[0], &ranges[1]));
            push_draw(draws, cube, MeshId::ChainHead, join(&ranges[2], &ranges[3]));
            push_draw(draws, cube, MeshId::ChainLink, ranges[4].clone());
            push_draw(draws, bomb, MeshId::Bomb, ranges[5].clone());
            push_draw(draws, arrow, MeshId::Arrow, ranges[0].clone());
            push_draw(draws, arrow, MeshId::Arrow, ranges[2].clone());
            push_draw(draws, Kind::ArrowGlow, MeshId::Quad, ranges[0].clone());
            push_draw(draws, Kind::ArrowGlow, MeshId::Quad, ranges[2].clone());
            push_draw(draws, Kind::CircleGlow, MeshId::Quad, ranges[1].clone());
            push_draw(draws, Kind::CircleGlow, MeshId::Quad, ranges[3].clone());
            push_draw(draws, Kind::CircleGlow, MeshId::Quad, ranges[4].clone());
        };
        note_draws(&mut self.draws, &ranges);
        if self.passed_scratch.iter().any(|g| !g.is_empty()) {
            let passed_ranges = append_groups(&mut self.instances, &self.passed_scratch);
            note_draws(&mut self.passed_draws, &passed_ranges);
        }
        for (k, mesh) in [
            MeshId::NoteCube,
            MeshId::ChainHead,
            MeshId::ChainLink,
            MeshId::Bomb,
        ]
        .into_iter()
        .enumerate()
        {
            push_draw(
                &mut self.draws,
                Kind::NoteOutline,
                mesh,
                ranges[OUTLINE_GROUP + k].clone(),
            );
        }
        for k in 0..self.layer_scratch.len() {
            let lr = append_groups(&mut self.instances, &self.layer_scratch[k]);
            note_draws(&mut self.layer_draws[k], &lr);
        }
    }
}

use super::update::push_draw;
use super::*;

impl ObjectRenderer {
    pub(super) fn stage_debris(
        &mut self,
        level: &bsr_game::Level,
        frame: &FrameState,
    ) -> Vec<bsr_ext::DebrisInstance> {
        let colors = self.colors;
        let hidden_kinds = self.hidden_objects;
        let debris_hidden = self.hidden.contains(&Kind::Debris);
        let note_scale = self.viewer.note_scale;
        let scale = (note_scale != 1.0).then(|| Mat4::from_scale(Vec3::splat(note_scale)));
        // CustomModels' InitNote puts its debris on NoteDebris: reducedDebris culls it as the
        // vanilla halves
        let custom_debris = self
            .custom
            .part(CustomParts::DEBRIS)
            .filter(|_| !level.modifiers.ghost_notes && !level.modifiers.disappearing_arrows)
            .filter(|_| self.viewer.debris);
        let sides = [linear(colors.saber_a), linear(colors.saber_b)];
        // Cut debris, one draw per pool prefab's mesh. _Color is ColorForType (Chroma's note color
        // at the cut).
        if let Some(d) = &mut self.debris {
            let (frozen, dt) = self.debris_freeze.unwrap_or((0, 0.0));
            d.prepare(level, &self.cut_infos, frame.song_time);
            d.frame_frozen(frame.song_time, frozen, dt, &mut self.debris_states);
        } else {
            self.debris_states.clear();
        }
        let debris_rows = if self.ext_on {
            ext_debris_rows(level, &self.debris_states, &colors, scale, hidden_kinds)
        } else {
            Vec::new()
        };
        for (mesh, gameplay) in [
            (MeshId::NoteCube, GameplayType::Normal),
            (MeshId::ChainHead, GameplayType::BurstSliderHead),
            (MeshId::ChainLink, GameplayType::BurstSliderElement),
        ] {
            let start = self.instances.len() as u32;
            for s in self.debris_states.iter().filter(|s| {
                !debris_hidden
                    && s.gameplay == gameplay
                    && hidden_kinds & hidden::note_bit(s.gameplay) == 0
            }) {
                // as a note whose every part the module replaces
                if ext_hides_debris(&self.ext_hide, s) {
                    continue;
                }
                let c = debris_color(s, &colors);
                let o = s.cutout_offset;
                let map_skins = self.vivify_objects.len();
                if let Some(skins) = &self.vivify {
                    if skins.debris(level, s, c, frame.song_time, &mut self.vivify_objects) {
                        continue;
                    }
                }
                let world = debris_world(s, scale);
                if let Some((k, skins)) =
                    custom_debris.filter(|_| self.vivify_objects.len() == map_skins)
                {
                    if skins.custom_debris(
                        level,
                        s,
                        world,
                        sides,
                        frame.song_time,
                        &mut self.custom_objects[k],
                    ) {
                        continue;
                    }
                }
                self.instances.push(Instance {
                    model: world.to_cols_array_2d(),
                    p: [
                        c,
                        [o.x, o.y, o.z, s.cutout],
                        s.cut_plane.to_array(),
                        [1.0, FLAG_CUBE as f32, 0.0, 0.0],
                        [0.0; 4],
                        [0.0; 4],
                        [0.0; 4],
                        [0.0; 4],
                        [0.0; 4],
                    ],
                });
            }
            push_draw(
                &mut self.draws,
                Kind::Debris,
                mesh,
                start..self.instances.len() as u32,
            );
        }
        debris_rows
    }

    pub(super) fn stage_spawn_flashes(&mut self, level: &bsr_game::Level, frame: &FrameState) {
        let colors = self.colors;
        let hidden_kinds = self.hidden_objects;
        // The note spawn flashes: ColorForType (bombs: _bombColorEffect) · noteSpawnIntensity
        self.effect_lights.clear();
        if let Some(fx) = self.beat_effects.as_ref().filter(|_| !frame.editor_track) {
            fx.frame(frame.song_time, &mut self.effect_states);
        } else {
            self.effect_states.clear();
        }
        let start = self.instances.len() as u32;
        for e in &self.effect_states {
            // ChromaNoteData.SpawnEffect gates the flash; NoteEffectsColorize hands it the note
            // colorizer's color (a bomb: the bomb colorizer's, else BombNoteHD's _SimpleColor)
            let chroma = self.fx_chroma.get(e.note as usize).copied();
            if chroma == Some(false) {
                continue;
            }
            if hidden_kinds != 0
                && level
                    .notes
                    .get(e.note as usize)
                    .is_some_and(|n| hidden_kinds & hidden::note_bit(n.gameplay) != 0)
            {
                continue;
            }
            let base = match (e.bomb, chroma, e.chroma_color) {
                (_, Some(_), Some(c)) => [c.x, c.y, c.z],
                (true, Some(_), None) => [BOMB_SIMPLE_COLOR; 3],
                (true, None, _) => [BOMB_COLOR_EFFECT; 3],
                (false, _, _) => {
                    let c = colors.for_type(e.color as i32);
                    [c[0], c[1], c[2]]
                }
            };
            let k = self.note_spawn_intensity;
            let c = [base[0] * k, base[1] * k, base[2] * k];
            let root = Mat4::from_rotation_translation(e.rotation, e.position);
            // the C# color: the pre-pass line shader linearizes it
            self.effect_lights
                .push((root, [c[0], c[1], c[2], e.light_alpha]));
            // SpriteRenderer.color is a vertex color: clamped, built in the linear color space
            let c01 = |x: f32| x.clamp(0.0, 1.0);
            let vc = [
                gamma_to_linear(c01(c[0])),
                gamma_to_linear(c01(c[1])),
                gamma_to_linear(c01(c[2])),
                c01(e.sprite_alpha),
            ];
            // SpriteV x the FullRect sprite (pivot (0.5, 0)) on Unity's ±0.5 Quad
            let model = root
                * Mat4::from_translation(Vec3::new(0.0, SPRITE_LOCAL_Y, 0.0))
                * Mat4::from_scale(Vec3::new(e.sprite_scale[0], e.sprite_scale[1], 1.0))
                * Mat4::from_translation(Vec3::new(0.0, SPRITE_HEIGHT * 0.5, 0.0))
                * Mat4::from_scale(Vec3::new(SPRITE_WIDTH, SPRITE_HEIGHT, 1.0));
            self.instances.push(Instance {
                model: model.to_cols_array_2d(),
                p: [
                    vc, [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4],
                    [0.0; 4],
                ],
            });
        }
        push_draw(
            &mut self.draws,
            Kind::BeatEffectSprite,
            MeshId::Quad,
            start..self.instances.len() as u32,
        );
    }

    pub(super) fn stage_shockwave(&mut self, level: &bsr_game::Level, frame: &FrameState) {
        let hidden_kinds = self.hidden_objects;
        // its HorizontalBillboard quad is generated in the vertex stage
        self.ring = self.shockwaves.as_ref().and_then(|s| {
            s.ring(
                frame.song_time,
                &Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level),
                self.shot_freeze,
                self.fixed_random,
            )
        });
        // a hidden kind's ring (an unmatched cut: a bomb by its id, else a note)
        if let Some(r) = self.ring.filter(|_| hidden_kinds != 0) {
            let bit = match level
                .event_note(r.event as usize)
                .and_then(|i| level.notes.get(i as usize))
            {
                Some(n) => hidden::note_bit(n.gameplay),
                None if r.bomb => hidden::BOMBS,
                None => hidden::NOTES,
            };
            if hidden_kinds & bit != 0 {
                self.ring = None;
            }
        }
        if let Some(r) = self.ring {
            let start = self.instances.len() as u32;
            self.instances.push(Instance {
                model: Mat4::IDENTITY.to_cols_array_2d(),
                p: [
                    [r.center.x, r.center.y, r.center.z, r.side],
                    [r.rotation, r.alpha, 0.0, 0.0],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                ],
            });
            self.draws.push(DrawCmd {
                kind: Kind::Shockwave,
                mesh: None,
                vertices: 6,
                instances: start..start + 1,
            });
        }
    }

    pub(super) fn stage_cut_sparks(&mut self, level: &bsr_game::Level, frame: &FrameState) {
        let (Some(sparks), Some(debris)) = (&mut self.cut_sparks, &mut self.debris) else {
            self.spark_states.iter_mut().for_each(Vec::clear);
            self.debris_pieces.clear();
            return;
        };
        sparks.set_colors(self.colors);
        sparks.frame(
            level,
            &self.cut_infos,
            debris,
            frame.song_time,
            self.viewer.cut_sparks,
            &mut self.spark_states,
            &mut self.debris_pieces,
        );
        let hidden_kinds = self.hidden_objects;
        if hidden_kinds & hidden::BOMBS == 0 {
            // BombNoteHD's own _SimpleColor: no property block
            let bomb_rgb = self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]);
            let color = linear([bomb_rgb[0], bomb_rgb[1], bomb_rgb[2], 1.0]);
            let start = self.instances.len() as u32;
            self.instances
                .extend(self.debris_pieces.iter().map(|piece| {
                    Instance {
                        model: Mat4::from_scale_rotation_translation(
                            Vec3::splat(piece.size),
                            piece.rotation,
                            piece.position,
                        )
                        .to_cols_array_2d(),
                        p: [
                            color,
                            [0.0; 4],
                            [0.0; 4],
                            [1.0, FLAG_CUBE as f32, 0.0, 0.0],
                            [0.0; 4],
                            [0.0; 4],
                            [0.0; 4],
                            [0.0; 4],
                            [0.0; 4],
                        ],
                    }
                }));
            push_draw(
                &mut self.draws,
                Kind::BombDebrisPS,
                MeshId::BombDebris,
                start..self.instances.len() as u32,
            );
        }
        for (system, sparks) in cut_sparks::SPARK_SYSTEMS.iter().zip(&self.spark_states) {
            let stretch = system.stretch();
            let params = [
                stretch.size,
                stretch.length_scale,
                stretch.velocity_scale,
                0.0,
            ];
            let start = self.instances.len() as u32;
            let mut count = 0u32;
            for spark in sparks
                .iter()
                .filter(|spark| hidden_kinds & spark.hidden_bit == 0)
            {
                let lane = count as usize % cut_sparks::SPARKS_PER_INSTANCE;
                if lane == 0 {
                    let mut slot = Instance::zeroed();
                    slot.p[8] = params;
                    self.instances.push(slot);
                }
                let [r, g, b, a] = spark.color.map(f32::from);
                let slot = self.instances.last_mut().expect("slot");
                let rgb = r + 256.0 * g + 65536.0 * b;
                let pos = [spark.position.x, spark.position.y, spark.position.z, rgb];
                let vel = [spark.velocity.x, spark.velocity.y, spark.velocity.z, a];
                for (row, value) in [(2 * lane, pos), (2 * lane + 1, vel)] {
                    if row < 4 {
                        slot.model[row] = value;
                    } else {
                        slot.p[row - 4] = value;
                    }
                }
                count += 1;
            }
            if count > 0 {
                self.draws.push(DrawCmd {
                    kind: match system {
                        cut_sparks::SparkSystem::Bomb => Kind::BombSparkles,
                        _ => Kind::NoteSparkles,
                    },
                    mesh: None,
                    vertices: 6 * count,
                    instances: start..start + 1,
                });
            }
        }
    }

    pub(super) fn stage_lane_lights(&mut self, frame: &FrameState) {
        let colors = self.colors;
        // FloorLightTile tweens ColorForType
        self.floor_tile_lights.clear();
        if let Some(tiles) = &self.floor_tiles {
            tiles.frame(frame.song_time, &mut self.floor_tile_states);
            for s in &self.floor_tile_states {
                let c = colors.for_type(s.color as i32);
                self.floor_tile_lights.push((
                    s.line,
                    s.row,
                    [c[0] * s.k, c[1] * s.k, c[2] * s.k, c[3] * s.k],
                ));
            }
        }

        // BeatLine.ManualUpdate: the light's color = _color.ColorWithAlpha(sum)
        self.beat_line_lights.clear();
        if let Some(lines) = &self.beat_lines {
            lines.frame(frame.song_time, &mut self.beat_line_states);
            let c = self.beat_line_color;
            self.beat_line_lights.extend(
                self.beat_line_states
                    .iter()
                    .map(|s| (s.light, [c[0], c[1], c[2], s.alpha])),
            );
        }
    }
}

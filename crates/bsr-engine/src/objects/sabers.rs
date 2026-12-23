use super::update::push_draw;
use super::*;

/// SlashTrail _MainTex: 128² RGB24 sRGB, one level, texels in Unity's storage order.
pub(super) const FULL_TRAIL: &[u8] = include_bytes!("full_trail.rgb");

pub(super) const FULL_TRAIL_SIZE: u32 = 128;

/// trail.wgsl TRAIL_VERTICES: the rows of the longest, SaberFactory's fallback trail, × 3.
pub(super) const TRAIL_VERTICES: usize = 70 * 3;

pub(super) const TRAIL_SLOTS: usize = 8;

pub(super) const TRAIL_BUFFER_VERTICES: usize = TRAIL_SLOTS * TRAIL_VERTICES;

pub(super) fn stage_trail(staging: &mut Vec<[f32; 8]>, rows: &[TrailVertex]) -> bool {
    if staging.len() + TRAIL_VERTICES > TRAIL_BUFFER_VERTICES {
        return false;
    }
    for k in 0..TRAIL_VERTICES {
        let v = rows.get(k).copied().unwrap_or_default();
        staging.push([
            v.position.x,
            v.position.y,
            v.position.z,
            v.uv.y,
            v.color.x,
            v.color.y,
            v.color.z,
            v.color.w,
        ]);
    }
    true
}

impl ObjectRenderer {
    pub(crate) fn trail_kind(&self) -> Kind {
        if self.post_process_enabled {
            Kind::SaberTrail
        } else {
            Kind::SaberTrailLW
        }
    }

    pub(super) fn stage_sabers(
        &mut self,
        level: &bsr_game::Level,
        frame: &FrameState,
        debris_rows: Vec<bsr_ext::DebrisInstance>,
    ) {
        let colors = self.colors;
        let hidden_kinds = self.hidden_objects;
        let hidden_hand = level.hidden_saber_hand();
        let note_scale = self.viewer.note_scale;
        let scale = (note_scale != 1.0).then(|| Mat4::from_scale(Vec3::splat(note_scale)));
        let hd = self.post_process_enabled;
        // Sabers in room space under Noodle's player track; the scheme colors or Chroma's last cut
        // recolor
        let start = self.instances.len() as u32;
        let player = frame.player.unwrap_or(Mat4::IDENTITY);
        let saber_color =
            |k: usize, scheme: [f32; 4]| frame.saber_colors[k].map_or(scheme, |c| c.to_array());
        let hands = [
            (frame.left_saber, saber_color(0, colors.saber_a)),
            (frame.right_saber, saber_color(1, colors.saber_b)),
        ];
        if self.ext_on {
            let world = |p: &bsr_game::Pose| {
                let (_, rotation, position) = (player
                    * Mat4::from_rotation_translation(p.rotation, p.position))
                .to_scale_rotation_translation();
                bsr_ext::Pose {
                    position: position.to_array(),
                    rotation: rotation.to_array(),
                }
            };
            let visible = hidden_kinds & hidden::SABERS == 0;
            // per color, the earliest note time of the notes spawned and not yet cut or despawned
            let mut closest = [f32::MAX; 2];
            for n in frame
                .notes
                .iter()
                .filter(|n| n.gameplay != bsr_game::level::time_rows::GameplayType::Bomb && !n.fake)
            {
                let k = match n.color {
                    bsr_format::beatmap::ColorType::A => 0,
                    bsr_format::beatmap::ColorType::B => 1,
                    bsr_format::beatmap::ColorType::None => continue,
                };
                let time = level.notes[n.note as usize].time;
                if time <= closest[k] {
                    closest[k] = time;
                }
            }
            let history = self.ext_history(level, frame.song_time, player);
            let bomb_color = self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]);
            let notes = frame
                .notes
                .iter()
                .map(|n| {
                    ext_note(
                        level,
                        n,
                        &colors,
                        bomb_color,
                        scale,
                        self.fixed_random,
                        hidden_kinds,
                    )
                })
                .collect();
            self.ext_time_scale = level.replay.time_scale;
            self.ext_frame = Some(bsr_ext::FrameInput {
                song_time: frame.song_time,
                hands: std::array::from_fn(|k| bsr_ext::Hand {
                    pose: world(&hands[k].0),
                    color: hands[k].1,
                    visible: visible && hidden_hand != Some(k),
                    closest_note_time: closest[k],
                }),
                head: world(&frame.head),
                history,
                light_layers: self.ext_light_layers,
                notes,
                debris: debris_rows,
                ..Default::default()
            });
        }
        for (hand, (pose, color)) in hands.into_iter().enumerate() {
            let custom_sabers = self.custom[CustomKind::Saber as usize].as_ref();
            if hidden_kinds & hidden::SABERS != 0
                || hidden_hand == Some(hand)
                || (custom_sabers.is_none_or(|s| !s.owns_saber(hand, frame.song_time))
                    && self.ext_hide.sabers[hand])
            {
                continue;
            }
            let saber = player * Mat4::from_rotation_translation(pose.rotation, pose.position);
            let map_owned = self
                .vivify
                .as_ref()
                .is_some_and(|s| s.owns_saber(hand, frame.song_time));
            let other = linear(hands[1 - hand].1);
            if let Some(skins) = &self.vivify {
                if skins.saber(
                    hand,
                    saber,
                    linear(color),
                    other,
                    frame.song_time,
                    &mut self.vivify_objects,
                ) {
                    continue;
                }
            }
            if let Some(skins) = custom_sabers.filter(|_| !map_owned) {
                let w = self.viewer.saber_width;
                if skins.saber(
                    hand,
                    saber * Mat4::from_scale(Vec3::new(w, w, 1.0)),
                    linear(color),
                    other,
                    frame.song_time,
                    &mut self.custom_objects[CustomKind::Saber as usize],
                ) {
                    continue;
                }
            }
            let model = if self.viewer.saber_width != 1.0 {
                let w = self.viewer.saber_width;
                saber
                    * Mat4::from_scale(Vec3::new(w, w, 1.0))
                    * Mat4::from_quat(SABER_CHILD_ROTATION)
            } else {
                saber * Mat4::from_quat(SABER_CHILD_ROTATION)
            };
            let full = linear(color);
            self.instances.push(Instance {
                model: model.to_cols_array_2d(),
                p: [
                    [full[0], full[1], full[2], color[3]],
                    linear([
                        color[0] * HANDLE_TINT,
                        color[1] * HANDLE_TINT,
                        color[2] * HANDLE_TINT,
                        0.0,
                    ]),
                    [full[0], full[1], full[2], color[3]],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                ],
            });
        }
        let sabers = start..self.instances.len() as u32;
        push_draw(
            &mut self.draws,
            if hd {
                Kind::SaberEdges
            } else {
                Kind::SaberEdgesLW
            },
            MeshId::SaberEdges,
            sabers.clone(),
        );
        push_draw(
            &mut self.draws,
            if hd {
                Kind::SaberBlade
            } else {
                Kind::SaberBladeOff
            },
            MeshId::SaberBlade,
            sabers.clone(),
        );
        push_draw(
            &mut self.draws,
            Kind::SaberHandle,
            MeshId::SaberHandle,
            sabers,
        );
        // without the main effect: SetSaberFakeGlowColor's color = saber color · _tintColor;
        // Parametric3SliceSprite's _SizeParams = (width · _widthMultiplier, length, center, width ·
        // 2 · _widthMultiplier)
        if !hd {
            let start = self.instances.len() as u32;
            for (hand, (pose, color)) in hands.into_iter().enumerate() {
                let custom_sabers = self.custom[CustomKind::Saber as usize].as_ref();
                if hidden_kinds & hidden::SABERS != 0
                    || hidden_hand == Some(hand)
                    || (custom_sabers.is_none_or(|s| !s.owns_saber(hand, frame.song_time))
                        && self.ext_hide.sabers[hand])
                    || self
                        .vivify
                        .as_ref()
                        .filter(|s| s.owns_saber(hand, frame.song_time))
                        .or(custom_sabers)
                        .is_some_and(|s| s.hides_saber(hand, frame.song_time))
                {
                    continue;
                }
                let w = self.viewer.saber_width;
                let base = player
                    * Mat4::from_rotation_translation(pose.rotation, pose.position)
                    * Mat4::from_scale(Vec3::new(w, w, 1.0));
                let c = linear([
                    color[0],
                    color[1],
                    color[2],
                    color[3] * SABER_FAKE_GLOW_TINT_ALPHA,
                ]);
                for (z, width, length, center, width_multiplier) in
                    [(1.0, 1.0, 1.0, 1.0, 0.1), (-0.17, 1.7, 0.0, 1.0, 0.05)]
                {
                    let model = base
                        * Mat4::from_rotation_translation(
                            SABER_FAKE_GLOW_ROTATION,
                            Vec3::new(0.0, 0.0, z),
                        );
                    let mut p = [[0.0; 4]; 9];
                    p[0] = c;
                    p[1] = [
                        width * width_multiplier,
                        length,
                        center,
                        width * 2.0 * width_multiplier,
                    ];
                    p[2] = [1.0, 1.0, 1.0, 1.0];
                    self.instances.push(Instance {
                        model: model.to_cols_array_2d(),
                        p,
                    });
                }
            }
            self.draws.push(DrawCmd {
                kind: Kind::SaberFakeGlow,
                mesh: None,
                vertices: 18,
                instances: start..self.instances.len() as u32,
            });
        }
    }

    pub(super) fn stage_trails(
        &mut self,
        queue: &wgpu::Queue,
        level: &bsr_game::Level,
        frame: &FrameState,
    ) -> usize {
        let colors = self.colors;
        let hidden_kinds = self.hidden_objects;
        let hidden_hand = level.hidden_saber_hand();
        let saber_color =
            |k: usize, scheme: [f32; 4]| frame.saber_colors[k].map_or(scheme, |c| c.to_array());
        let hands = [
            (frame.left_saber, saber_color(0, colors.saber_a)),
            (frame.right_saber, saber_color(1, colors.saber_b)),
        ];
        // SaberModelController.Init's (color · trailTintColor white).linear. SiraUtil's SetColor
        // writes a Chroma recolor as the gamma color with the old alpha; the intended linear color
        // is kept here.
        let mut trail_bytes = 0;
        let custom_trails = self.custom[CustomKind::Saber as usize]
            .as_ref()
            .and_then(|s| s.custom_trails.as_ref());
        // a Vivify map that sets the saber trails, or a custom saber, wins over the viewer's trail
        // styles
        let vivify_trails =
            self.vivify.as_ref().is_some_and(|s| s.sets_trails()) || custom_trails.is_some();
        let (trail_duration, trail_cover) = if vivify_trails {
            (bsr_game::objects::saber_trail::TRAIL_DURATION, 1.0)
        } else {
            (self.viewer.trail_duration, self.viewer.trail_cover)
        };
        if let Some(t) = self.trails.as_ref().filter(|_| {
            (self.show_trails || (vivify_trails && self.trail_styled))
                && hidden_kinds & hidden::SABERS == 0
        }) {
            self.trail_staging.clear();
            let (now, player) = (frame.song_time, frame.player);
            let game_kind = self.trail_kind();
            let mut game_trails: Vec<(Kind, usize)> = Vec::new();
            for (hand, (pose, color)) in hands.into_iter().enumerate() {
                if hidden_hand == Some(hand) {
                    continue;
                }
                let mut c = linear(color);
                // exact at the default 1
                c[3] *= self.viewer.trail_alpha;
                let mut own = true;
                if let Some(skins) = self.vivify.as_ref().filter(|s| s.owns_trail(hand, now)) {
                    // the saber's own trail is off when the trail list has no null pool
                    let (list, hide) = skins.trails(hand, now);
                    own = !hide;
                    for (material, params) in list {
                        let mut rows = Vec::new();
                        if t.frame_params(
                            hand,
                            now,
                            pose,
                            player,
                            Vec4::from_array(c),
                            &params,
                            &mut rows,
                        ) {
                            self.vivify_trails.push(crate::vivify::SkinnedTrail {
                                hand,
                                slot: 0,
                                material,
                                granularity: params.granularity,
                                rows,
                                mpb: vec![("_Color", c)],
                            });
                        }
                    }
                } else if let Some(list) = custom_trails {
                    own = false;
                    let w = self.viewer.saber_width;
                    let scale = Vec3::new(w, w, 1.0);
                    for (slot, trail) in list[hand].iter().enumerate() {
                        let (bottom, top) = (trail.bottom * scale, trail.top * scale);
                        let mut rows = Vec::new();
                        let mut mpb = Vec::new();
                        let drawn = match &trail.kind {
                            // SFTrail: the saber color as set (gamma) is the vertex color; the
                            // material's _Color stays
                            SaberTrailKind::Frames {
                                length,
                                granularity,
                                white_step,
                            } => {
                                let raw = Vec4::new(
                                    color[0],
                                    color[1],
                                    color[2],
                                    color[3] * self.viewer.trail_alpha,
                                );
                                let p = FrameTrailParams {
                                    length: *length as usize,
                                    granularity: *granularity as usize,
                                    white_step: *white_step,
                                    bottom,
                                    top,
                                };
                                t.frame_counted(hand, now, pose, player, raw, &p, &mut rows)
                            }
                            // CustomSaberTrail: the trail color (gamma) is the vertex color and the
                            // material's color; ColorVisuals adds _OtherColor from the swapped
                            // saber colors
                            SaberTrailKind::Timed {
                                duration,
                                white_section,
                                color: source,
                                multiplier,
                            } => {
                                let pick = |swap: usize| {
                                    let base = match source {
                                        TrailColor::Saber(s) => hands[(s ^ swap) & 1].1,
                                        TrailColor::Fixed(f) => *f,
                                    };
                                    Vec4::from_array(base) * Vec4::from_array(*multiplier)
                                };
                                let own_color = pick(0);
                                mpb.push(("_Color", linear(own_color.to_array())));
                                if trail.other_color {
                                    mpb.push(("_OtherColor", linear(pick(1).to_array())));
                                }
                                let p = TrailParams {
                                    duration: *duration,
                                    sampling_frequency:
                                        bsr_game::objects::saber_trail::SAMPLING_FREQUENCY,
                                    granularity: bsr_game::objects::saber_trail::GRANULARITY,
                                    white_section: *white_section,
                                    bottom,
                                    top,
                                };
                                let drawn = t.frame_params(
                                    hand,
                                    now,
                                    pose,
                                    player,
                                    own_color * Vec4::new(1.0, 1.0, 1.0, self.viewer.trail_alpha),
                                    &p,
                                    &mut rows,
                                );
                                // CustomModels crops the trail's uv y at 0.98
                                for r in &mut rows {
                                    r.uv.y = r.uv.y.min(0.98);
                                }
                                drawn
                            }
                        };
                        if !drawn {
                            continue;
                        }
                        match trail.material {
                            Some(material) => {
                                let granularity = crate::vivify::custom_trail_rows(&trail.kind);
                                self.custom_saber_trails.push(crate::vivify::SkinnedTrail {
                                    hand,
                                    slot,
                                    material,
                                    granularity,
                                    rows,
                                    mpb,
                                });
                            }
                            None => {
                                // CustomModels skips the trail's ConditionalMaterialSwitcher: the
                                // PC material
                                let kind = if matches!(trail.kind, SaberTrailKind::Timed { .. }) {
                                    Kind::SaberTrail
                                } else {
                                    game_kind
                                };
                                if stage_trail(&mut self.trail_staging, &rows) {
                                    game_trails.push((kind, rows.len() / 3));
                                }
                            }
                        }
                    }
                }
                if own
                    && !self.ext_hide.trails[hand]
                    && t.frame_styled(
                        hand,
                        now,
                        pose,
                        player,
                        Vec4::from_array(c),
                        trail_duration,
                        trail_cover,
                        &mut self.trail_rows,
                    )
                    && stage_trail(&mut self.trail_staging, &self.trail_rows)
                {
                    game_trails.push((game_kind, self.trail_rows.len() / 3));
                }
            }
            if !game_trails.is_empty() {
                let bytes: &[u8] = bytemuck::cast_slice(&self.trail_staging);
                queue.write_buffer(&self.trail_buffer, 0, bytes);
                trail_bytes = bytes.len();
                for (k, (kind, rows)) in game_trails.into_iter().enumerate() {
                    let segments = rows.min(TRAIL_VERTICES / 3).saturating_sub(1) as u32;
                    self.draws.push(DrawCmd {
                        kind,
                        mesh: None,
                        vertices: segments * 12,
                        instances: k as u32..k as u32 + 1,
                    });
                }
            }
        }
        trail_bytes
    }
}

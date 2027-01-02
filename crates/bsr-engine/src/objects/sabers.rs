use super::update::push_draw;
use super::*;
use crate::viewer::HandTrail;

/// SlashTrail _MainTex: 128² RGB24 sRGB, one level, texels in Unity's storage order.
pub(super) const FULL_TRAIL: &[u8] = include_bytes!("full_trail.rgb");

pub(super) const FULL_TRAIL_SIZE: u32 = 128;

/// trail.wgsl TRAIL_VERTICES
pub(super) const TRAIL_VERTICES: usize = bsr_game::objects::saber_trail::GRANULARITY * 3;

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

pub(super) fn ext_hides_saber(
    custom: &crate::vivify::CustomSources,
    ext_hide: &bsr_ext::HideVanilla,
    hand: usize,
    song_time: f32,
) -> bool {
    custom
        .part(CustomParts::saber(hand))
        .is_none_or(|(_, s)| !s.owns_saber(hand, song_time))
        && ext_hide.sabers[hand]
}

pub(super) fn drawn_saber_length(
    vivify: Option<&crate::vivify::ObjectSkins>,
    custom: &crate::vivify::CustomSources,
    ext_hide: &bsr_ext::HideVanilla,
    length: f32,
    hand: usize,
    song_time: f32,
) -> f32 {
    let map_replaced = vivify.is_some_and(|s| s.hides_saber(hand, song_time));
    let ext_owned = ext_hides_saber(custom, ext_hide, hand, song_time);
    if map_replaced || ext_owned {
        1.0
    } else {
        length
    }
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
        self.saber_colors = hands.map(|(_, color)| color);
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
            let offsets = self.cutout_offsets();
            let notes = frame
                .notes
                .iter()
                .map(|n| ext_note(level, n, &colors, bomb_color, scale, offsets, hidden_kinds))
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
            if hidden_kinds & hidden::SABERS != 0
                || hidden_hand == Some(hand)
                || self.ext_hides_saber(hand, frame.song_time)
            {
                continue;
            }
            let saber = player * Mat4::from_rotation_translation(pose.rotation, pose.position);
            let other = linear(hands[1 - hand].1);
            if let Some(skins) = &self.vivify {
                if skins.saber(
                    hand,
                    saber,
                    Mat4::IDENTITY,
                    linear(color),
                    other,
                    frame.song_time,
                    &mut self.vivify_objects,
                ) {
                    continue;
                }
            }
            if let Some((k, skins)) = self.custom.part(CustomParts::saber(hand)) {
                if skins.saber(
                    hand,
                    saber,
                    self.viewer.hand(hand),
                    linear(color),
                    other,
                    frame.song_time,
                    &mut self.custom_objects[k],
                ) {
                    continue;
                }
            }
            let model = if self.viewer.reshapes_sabers() {
                saber * self.viewer.hand(hand) * Mat4::from_quat(SABER_CHILD_ROTATION)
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
                let custom_saber = self.custom.part(CustomParts::saber(hand)).map(|(_, s)| s);
                if hidden_kinds & hidden::SABERS != 0
                    || hidden_hand == Some(hand)
                    || self.ext_hides_saber(hand, frame.song_time)
                    || self
                        .vivify
                        .as_deref()
                        .into_iter()
                        .chain(custom_saber)
                        .any(|s| s.hides_saber(hand, frame.song_time))
                {
                    continue;
                }
                let base = player
                    * Mat4::from_rotation_translation(pose.rotation, pose.position)
                    * self.viewer.hand(hand);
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
        let map_trails = self.vivify.as_ref().is_some_and(|s| s.sets_trails());
        let models = map_trails || self.custom.any(CustomParts::SABERS | CustomParts::TRAILS);
        let (trail_duration, trail_cover) = if map_trails {
            (bsr_game::objects::saber_trail::TRAIL_DURATION, 1.0)
        } else {
            (self.viewer.trail_duration, self.viewer.trail_cover)
        };
        let styles = self.viewer.trails;
        // a styled hand draws the game's trail under a Vivify map that sets the saber trails
        let own_trails = styles.map(|style| match style {
            HandTrail::None => false,
            HandTrail::Bright => true,
            _ => map_trails,
        });
        let sabers_shown = hidden_kinds & hidden::SABERS == 0;
        self.line_trails_shown = std::array::from_fn(|hand| {
            sabers_shown
                && (own_trails[hand]
                    || (styles[hand].styled() && models)
                    || self.custom.trails(hand).is_some())
        });
        self.line_trail_time = frame.song_time;
        let blade_lengths = [0, 1].map(|hand| self.drawn_saber_length(hand, frame.song_time));
        if let Some(t) = self
            .trails
            .as_ref()
            .filter(|_| self.line_trails_shown.contains(&true))
        {
            self.trail_staging.clear();
            let (now, player) = (frame.song_time, frame.player);
            let game_kind = self.trail_kind();
            let mut game_trails: Vec<(Kind, usize)> = Vec::new();
            let scheme = self.scheme_colors();
            for (hand, (pose, color)) in hands.into_iter().enumerate() {
                if hidden_hand == Some(hand) || !self.line_trails_shown[hand] {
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
                                mpb: vec![("_Color".into(), c)],
                            });
                        }
                    }
                } else if let Some((owner, list)) = self.custom.trails(hand) {
                    own = false;
                    for (slot, trail) in list.iter().enumerate() {
                        let (bottom, top) =
                            self.viewer.custom_trail_points(trail.bottom, trail.top);
                        let mut rows = Vec::new();
                        let mut mpb = Vec::new();
                        // the trail color (gamma) is the vertex color and the material's color;
                        // CustomModels' ColorVisuals adds _OtherColor from the swapped saber colors
                        let k = &trail.kind;
                        let source = match k.color {
                            TrailColor::Fixed(_) if self.viewer.custom_trail_saber_colors => {
                                TrailColor::Saber(hand)
                            }
                            c => c,
                        };
                        let pick = |swap: usize| {
                            let base = match source {
                                TrailColor::Saber(s) => hands[(s ^ swap) & 1].1,
                                TrailColor::Fixed(f) => f,
                                TrailColor::Scheme(c) => scheme.of(c, true),
                            };
                            Vec4::from_array(base) * Vec4::from_array(k.multiplier)
                        };
                        let own_color = pick(0);
                        if let Some(tints) = &trail.tints {
                            mpb.extend(
                                tints
                                    .iter()
                                    .map(|t| (t.property.clone().into(), scheme.tint(t))),
                            );
                        } else {
                            mpb.push(("_Color".into(), linear(own_color.to_array())));
                            if trail.other_color {
                                mpb.push(("_OtherColor".into(), linear(pick(1).to_array())));
                            }
                        }
                        let p = TrailParams {
                            duration: k.duration * self.viewer.custom_trail_length,
                            sampling_frequency: bsr_game::objects::saber_trail::SAMPLING_FREQUENCY,
                            granularity: bsr_game::objects::saber_trail::GRANULARITY,
                            white_section: k.white_section,
                            bottom,
                            top,
                        };
                        if !t.frame_params(
                            hand,
                            now,
                            pose,
                            player,
                            own_color * Vec4::new(1.0, 1.0, 1.0, self.viewer.trail_alpha),
                            &p,
                            &mut rows,
                        ) {
                            continue;
                        }
                        if let Some(crop) = k.uv_crop {
                            for r in &mut rows {
                                r.uv.y = r.uv.y.min(crop);
                            }
                        }
                        match trail.material {
                            Some(material) => {
                                self.custom_saber_trails[owner].push(crate::vivify::SkinnedTrail {
                                    hand,
                                    slot,
                                    material,
                                    granularity: bsr_game::objects::saber_trail::GRANULARITY,
                                    rows,
                                    mpb,
                                });
                            }
                            // CustomModels skips the trail's ConditionalMaterialSwitcher: the PC
                            // material
                            None => {
                                if stage_trail(&mut self.trail_staging, &rows) {
                                    game_trails.push((Kind::SaberTrail, rows.len() / 3));
                                }
                            }
                        }
                    }
                }
                if own
                    && own_trails[hand]
                    && !self.ext_hide.trails[hand]
                    && t.frame_styled(
                        hand,
                        now,
                        pose,
                        player,
                        Vec4::from_array(c),
                        trail_duration,
                        trail_cover,
                        blade_lengths[hand],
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

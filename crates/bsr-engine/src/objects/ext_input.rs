use super::*;

/// CutoutEffect.Start's Random.onUnitSphere · 10. The harness's fixed random answers both draws;
/// else a stable hash of the object and renderer stands in.
pub(super) fn cutout_offset(seed: u32, fixed: Option<f32>) -> [f32; 4] {
    let h = |x: u32| {
        let mut v = x.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
        v ^= v >> 16;
        v = v.wrapping_mul(0x7FEB_352D);
        v ^= v >> 15;
        v = v.wrapping_mul(0x846C_A68B);
        v ^= v >> 16;
        (v >> 8) as f32 / (1u32 << 24) as f32
    };
    let (u, v) = match fixed {
        Some(p) => (p, p),
        None => (h(seed), h(seed ^ 0x5bd1_e995)),
    };
    let z = 2.0 * u - 1.0;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let phi = std::f32::consts::TAU * v;
    [r * phi.cos() * 10.0, r * phi.sin() * 10.0, z * 10.0, 0.0]
}

/// CutoutEffect's useRandomCutoutOffset is the post-process setting. Off, the cube's and walls'
/// prefab _cutoutOffset is 0, and SetArrowTransparency passes the arrow Vector3.zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CutoutOffsets {
    Random(Option<f32>),
    Zero,
}

impl ObjectRenderer {
    pub(super) fn cutout_offsets(&self) -> CutoutOffsets {
        if self.post_process_enabled {
            CutoutOffsets::Random(self.fixed_random)
        } else {
            CutoutOffsets::Zero
        }
    }
}

/// Vivify's NoteMaterialProperties: not random, it reads NoteArrow's prefab _cutoutOffset.
pub(super) fn vivify_arrow_cutout(arrow: [f32; 4], offsets: CutoutOffsets) -> [f32; 4] {
    match offsets {
        CutoutOffsets::Random(_) => arrow,
        CutoutOffsets::Zero => [0.0, 0.108, -0.2535, arrow[3]],
    }
}

/// GameplayNotesManager.IsLastLink: timeToNextColorNote 1 there, 0.4 on the others.
pub(super) fn is_last_link(level: &bsr_game::Level, note: u32) -> bool {
    level.notes[note as usize].chain.is_some_and(|c| {
        level
            .chains
            .get(c as usize)
            .is_some_and(|c| c.links.last() == Some(&note))
    })
}

/// VanillaNotesManager's VanillaNotePart: (the cube, the arrow or dot). A chain link's body and dot
/// are one part; a bomb is whole.
pub(super) fn ext_hidden_parts(
    hide: &bsr_ext::HideVanilla,
    level: &bsr_game::Level,
    n: &bsr_game::NoteState,
) -> (bool, bool) {
    use bsr_ext::vanilla_note as v;
    let bits = match n.color {
        bsr_format::beatmap::ColorType::A => hide.notes[0],
        bsr_format::beatmap::ColorType::B => hide.notes[1],
        bsr_format::beatmap::ColorType::None => 0,
    };
    let dot = n.cut_direction == 8;
    let has = |part: u16| bits & part != 0;
    match n.gameplay {
        GameplayType::Bomb => (hide.bomb, hide.bomb),
        GameplayType::Normal => (
            has(v::NOTE_BODY),
            has(if dot { v::NOTE_DOT } else { v::NOTE_ARROW }),
        ),
        GameplayType::BurstSliderHead => (
            has(v::CHAIN_HEAD_BODY),
            has(if dot {
                v::CHAIN_HEAD_DOT
            } else {
                v::CHAIN_HEAD_ARROW
            }),
        ),
        GameplayType::BurstSliderElement => {
            let whole = has(if is_last_link(level, n.note) {
                v::CHAIN_TAIL
            } else {
                v::CHAIN_LINK
            });
            (whole, whole)
        }
    }
}

pub(super) fn note_cutouts(
    n: &bsr_game::NoteState,
    offsets: CutoutOffsets,
) -> ([f32; 4], [f32; 4]) {
    let (mut cube, mut arrow) = match offsets {
        CutoutOffsets::Random(fixed) => (
            cutout_offset(n.note.wrapping_mul(4), fixed),
            cutout_offset(n.note.wrapping_mul(4) + 1, fixed),
        ),
        CutoutOffsets::Zero => ([0.0; 4], [0.0; 4]),
    };
    // Noodle dissolve is the cube's _Cutout (1 - dissolve)
    cube[3] = 1.0 - n.dissolve;
    // SetArrowTransparency (DA / GN ramp, Noodle dissolveArrow): the arrow's _Cutout = 1 -
    // transparency, the glows' alpha = transparency
    arrow[3] = 1.0 - n.arrow_alpha;
    (cube, arrow)
}

/// GameplayNotesManager's RiddenNote at `world` in `rgba` (linear), the note's index as `id`, no
/// dissolve.
pub(super) fn ext_note_base(
    level: &bsr_game::Level,
    note: u32,
    gameplay: GameplayType,
    color: bsr_format::beatmap::ColorType,
    cut_direction: i32,
    world: Mat4,
    rgba: [f32; 4],
) -> bsr_ext::NoteInstance {
    use bsr_ext::{note_flag, note_kind};
    let def = &level.notes[note as usize];
    let kind = match gameplay {
        GameplayType::Normal => note_kind::NOTE,
        GameplayType::BurstSliderHead => note_kind::CHAIN_HEAD,
        GameplayType::BurstSliderElement => note_kind::CHAIN_LINK,
        GameplayType::Bomb => note_kind::BOMB,
    };
    let mut flags = 0;
    if cut_direction == 8 && gameplay != GameplayType::Bomb {
        flags |= note_flag::DOT;
    }
    if gameplay == GameplayType::BurstSliderElement && is_last_link(level, note) {
        flags |= note_flag::LAST_LINK;
    }
    let column = |v: Vec4| [v.x, v.y, v.z];
    let w = [
        column(world.x_axis),
        column(world.y_axis),
        column(world.z_axis),
        column(world.w_axis),
    ];
    // RiddenNote.CutAngle: Repeat(270 + RotationAngle(cutDirection) + cutDirectionAngleOffset, 360)
    let cut_angle =
        (270.0 + bsr_game::level::time_rows::cut_direction_angle(cut_direction) + def.angle_offset)
            .rem_euclid(360.0);
    bsr_ext::NoteInstance {
        id: note,
        kind,
        color: u8::from(color == bsr_format::beatmap::ColorType::B),
        flags,
        lane: def.line_index,
        row: def.line_layer,
        hit_time: def.time,
        cut_angle,
        world: [
            w[0][0], w[0][1], w[0][2], w[1][0], w[1][1], w[1][2], w[2][0], w[2][1], w[2][2],
            w[3][0], w[3][1], w[3][2],
        ],
        rgba,
        body_cutout: 0.0,
        body_noise: [0.0; 3],
        arrow_cutout: 0.0,
        arrow_noise: [0.0; 3],
    }
}

/// `scale`: the viewer's note scale (as drawn, so its halves start where it was). A kind in
/// `hidden_kinds` ([`hidden`] bits) is HIDDEN: drawn by nothing, its host kept.
pub(super) fn ext_note(
    level: &bsr_game::Level,
    n: &bsr_game::NoteState,
    colors: &ObjectColors,
    bomb_color: [f32; 3],
    scale: Option<Mat4>,
    offsets: CutoutOffsets,
    hidden_kinds: u32,
) -> bsr_ext::NoteInstance {
    use bsr_ext::note_flag;
    let c = if n.gameplay == GameplayType::Bomb {
        n.chroma_color.map_or(bomb_color, |c| [c.x, c.y, c.z])
    } else {
        let c = n
            .chroma_color
            .map_or_else(|| colors.for_type(n.color as i32), |c| c.to_array());
        [c[0], c[1], c[2]]
    };
    let world = scale.map_or(n.world, |k| n.world * k);
    let mut out = ext_note_base(
        level,
        n.note,
        n.gameplay,
        n.color,
        n.cut_direction,
        world,
        linear([c[0], c[1], c[2], 1.0]),
    );
    if n.fake {
        out.flags |= note_flag::FAKE;
    }
    if !n.visible || hidden_kinds & hidden::note_bit(n.gameplay) != 0 {
        out.flags |= note_flag::HIDDEN;
    }
    let (cube, arrow) = note_cutouts(n, offsets);
    (out.body_cutout, out.body_noise) = (cube[3], [cube[0], cube[1], cube[2]]);
    // RiddenNote.ArrowCutoutBlock: none on a chain link (its dot is the body's part) or a bomb
    if !matches!(
        n.gameplay,
        GameplayType::BurstSliderElement | GameplayType::Bomb
    ) {
        (out.arrow_cutout, out.arrow_noise) = (arrow[3], [arrow[0], arrow[1], arrow[2]]);
    }
    out
}

/// ColorForType, or Chroma's note color at the cut.
pub(super) fn debris_color(s: &DebrisState, colors: &ObjectColors) -> [f32; 4] {
    linear(
        s.chroma_color
            .map_or_else(|| colors.for_type(s.color as i32), |c| c.to_array()),
    )
}

/// Under the viewer's note `scale` the halves start as the scaled note (the mesh's -centroid offset
/// is unscaled).
pub(super) fn debris_world(s: &DebrisState, scale: Option<Mat4>) -> Mat4 {
    scale.map_or(s.world, |k| s.world * k)
}

/// Id = the note's index · 2 + the half: one cut per note, the same over the flight and after a
/// seek.
pub(super) fn ext_debris(
    level: &bsr_game::Level,
    s: &DebrisState,
    world: Mat4,
    rgba: [f32; 4],
) -> bsr_ext::DebrisInstance {
    let cut_direction =
        bsr_game::objects::notes::drawn_cut_direction(level, &level.notes[s.note as usize]);
    let mut note = ext_note_base(
        level,
        s.note,
        s.gameplay,
        s.color,
        cut_direction,
        world,
        rgba,
    );
    note.id = s.note * 2 + u32::from(s.half);
    let noise = s.cutout_offset.to_array();
    (
        note.body_cutout,
        note.body_noise,
        note.arrow_cutout,
        note.arrow_noise,
    ) = (s.cutout, noise, s.cutout, noise);
    bsr_ext::DebrisInstance {
        note,
        cut_plane: s.cut_plane.to_array(),
    }
}

/// Every half, those of a kind in `hidden_kinds` HIDDEN. reducedDebris spawns them too: the main
/// camera's mask leaves out NoteDebris (MainCameraCullingMask), the views' layers carry it.
pub(super) fn ext_debris_rows(
    level: &bsr_game::Level,
    states: &[DebrisState],
    colors: &ObjectColors,
    scale: Option<Mat4>,
    hidden_kinds: u32,
) -> Vec<bsr_ext::DebrisInstance> {
    states
        .iter()
        .map(|s| {
            let mut row = ext_debris(level, s, debris_world(s, scale), debris_color(s, colors));
            if hidden_kinds & hidden::note_bit(s.gameplay) != 0 {
                row.note.flags |= bsr_ext::note_flag::HIDDEN;
            }
            row
        })
        .collect()
}

/// VanillaNotePart.DebrisBody, the body of its note's kind.
pub(super) fn ext_hides_debris(hide: &bsr_ext::HideVanilla, s: &DebrisState) -> bool {
    use bsr_ext::vanilla_debris as v;
    let bits = match s.color {
        bsr_format::beatmap::ColorType::A => hide.debris[0],
        bsr_format::beatmap::ColorType::B => hide.debris[1],
        bsr_format::beatmap::ColorType::None => 0,
    };
    let part = match s.gameplay {
        GameplayType::Normal => v::NOTE,
        GameplayType::BurstSliderHead => v::CHAIN_HEAD,
        GameplayType::BurstSliderElement => v::CHAIN_LINK,
        GameplayType::Bomb => 0,
    };
    bits & part != 0
}

impl ObjectRenderer {
    pub fn set_ext_events(
        &mut self,
        level: &bsr_game::Level,
        notes: &[bsr_format::bsor::NoteEvent],
    ) {
        let timeline =
            Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
        self.ext_events = crate::ext::note_events(level, notes, &timeline);
    }

    /// bsr_ext::FrameInput::history, newest first, at the frame clock's history_times. `player`:
    /// this frame's player track.
    pub(super) fn ext_history(
        &self,
        level: &bsr_game::Level,
        now: f32,
        player: Mat4,
    ) -> Vec<[bsr_ext::Pose; 2]> {
        let world = |m: Mat4, p: &bsr_game::Pose| {
            let (_, rotation, position) =
                (m * Mat4::from_rotation_translation(p.rotation, p.position))
                    .to_scale_rotation_translation();
            bsr_ext::Pose {
                position: position.to_array(),
                rotation: rotation.to_array(),
            }
        };
        let times: &[f32] = self
            .effect_clock
            .as_ref()
            .map_or(&level.replay.times, |c| &c.times);
        // a direct sample of the player track where nothing else moves it (as the saber trails)
        let heck = level.heck.as_deref().filter(|h| {
            !h.player[bsr_game::heck::PLAYER_ROOT].is_empty() && h.providers.is_empty()
        });
        let no_providers = bsr_game::heck::ProviderFrame::default();
        let poses = |t: f32| {
            let m = match heck {
                Some(h) => bsr_game::heck::noodle::player_matrix(
                    &bsr_game::heck::noodle::AtTime {
                        heck: h,
                        t,
                        providers: &no_providers,
                    },
                    bsr_game::heck::PLAYER_ROOT,
                )
                .unwrap_or(Mat4::IDENTITY),
                None => player,
            };
            let pose = |which| {
                level
                    .view
                    .saber_pose(&level.replay, t, which)
                    .unwrap_or_default()
            };
            [
                world(m, &pose(bsr_game::Tracked::Left)),
                world(m, &pose(bsr_game::Tracked::Right)),
            ]
        };
        crate::ext::history_times(times, now)
            .into_iter()
            .map(poses)
            .collect()
    }
}

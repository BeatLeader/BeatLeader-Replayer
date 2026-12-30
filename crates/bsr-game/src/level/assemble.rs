use super::defs::{
    decorative_wall, wall_is_uninteractable, ArcDef, ChainDef, NoteDef, NoteResult, NoteSpawn,
    ObjectOverrides, ObstacleDef,
};
use super::layout::{ne_slider_lanes, override_movement, Layout};
use super::options::{Mods, Options, VisualModifier};
use super::placement::{
    bezier2, disappear_distances, jump_rotations, movement_model, ne_highest, ne_x, ne_y,
    noodle_ahead, note_overrides, object_movement, obstacle_length, obstacle_spawn,
};
use super::setup::Candidate;
use super::{Level, SpawnFilters};
use crate::heck::noodle::{NoodleObject, ObjectMovement};
use crate::heck::ProviderInputs;
use crate::level::mapping_extensions::{self as mx};
use crate::level::movement::{
    NoteJumpValue, AVOID_MARK_TIME_OFFSET, NOTE_Z_OFFSET, OBSTACLE_TOP_POS_Y,
    OBSTACLE_VERTICAL_OFFSET,
};
use crate::level::time_rows::{cut_direction_angle, GameplayType, ScoringType, CUT_ANY};
use crate::objects::arcs::{build_arc_path, ArcPath};
use crate::replay::ReplayTrack;
use crate::unity_math::{d, signed_angle2_deg, st, yaw_deg};
use bsr_format::beatmap::ColorType;
use bsr_format::bsor::Replay;
use bsr_format::LoadedMap;
use glam::{Vec2, Vec3};
use std::sync::Arc;

impl Level {
    pub(super) fn assemble(
        layout: &Arc<Layout>,
        map: &LoadedMap,
        replay: &Replay,
        track: &ReplayTrack,
        options: &Options,
    ) -> Candidate {
        let Layout {
            mirror,
            ref timeline,
            modifiers,
            rotation_mode,
            one_saber,
            mods,
            ref heck,
            ref notes,
            ref keep,
            ref sliders,
            first_chain,
            obstacles: ref build_obstacles,
        } = **layout;
        let mods = Mods {
            no_note_colors: mods.chroma && options.chroma.note_colors_disabled,
            ..mods
        };
        let me = mods.me;
        let movement = movement_model(map, replay, timeline, options);

        let spawn_ahead = movement.spawn_ahead_time;
        let map_offset = map.difficulty.note_jump_start_beat_offset;
        // an object's Noodle movement override and spawn time
        let spawn_of =
            |noodle: Option<&NoodleObject>, time: f32| -> (Option<ObjectMovement>, f32) {
                let obj_mv = noodle
                    .filter(|_| mods.noodle)
                    .and_then(|o| object_movement(o, &movement, map_offset, time - spawn_ahead));
                let spawn_time = if mods.noodle {
                    (time - noodle_ahead(&movement, obj_mv, time)).max(0.0)
                } else {
                    (time - spawn_ahead).max(0.0)
                };
                (obj_mv, spawn_time)
            };
        let small = if modifiers.small_cubes { 0.5 } else { 1.0 };
        // BasicBeatmapObjectManager: the first spawned note (or chain) is never a ghost
        let first_basic_time = notes
            .iter()
            .zip(keep)
            .filter(|(_, k)| **k)
            .map(|(n, _)| n.row.time)
            .chain(sliders[first_chain..].iter().map(|s| s.row.time))
            .fold(f32::INFINITY, f32::min);
        let visual_for = |time: f32, gameplay: GameplayType| -> VisualModifier {
            if gameplay == GameplayType::Bomb {
                return VisualModifier::Normal;
            }
            if modifiers.ghost_notes && time != first_basic_time {
                VisualModifier::Ghost
            } else if modifiers.disappearing_arrows {
                VisualModifier::DisappearingArrow
            } else {
                VisualModifier::Normal
            }
        };
        let head_z_at = |t: f32| {
            if rotation_mode {
                0.0
            } else {
                track.head_position(t).z
            }
        };
        let disappear = |visual: VisualModifier, spawn: f32, move_offset_z: f32| -> (f32, f32) {
            disappear_distances(&movement, head_z_at(spawn), visual, spawn, move_offset_z)
        };

        let mut defs: Vec<NoteDef> = Vec::with_capacity(notes.len());
        let mut note_map: Vec<Option<u32>> = vec![None; notes.len()];
        for (i, n) in notes.iter().enumerate() {
            if !keep[i] {
                continue;
            }
            let r = &n.row;
            let (obj_mv, spawn_time) = spawn_of(n.noodle.as_ref(), r.time);
            let joy = track.jump_offset_y_at(spawn_time);
            // GetJumpingNoteSpawnData: the jump ends on the note's lane
            let (mut note_off, mut start_off) = {
                let note_off = mx::note_offset(me, r.line_index, r.before_jump_layer);
                let start_off = if r.color != ColorType::None {
                    mx::note_offset(me, r.flip_line_index, r.before_jump_layer)
                } else {
                    note_off
                };
                (note_off, start_off)
            };
            let mut ne_gravity: Option<f32> = None;
            let mut ne_flip_y: Option<f32> = None;
            if mods.noodle {
                // SpawnDataManager.GetJumpingNoteSpawnData
                let o = n.noodle.as_ref();
                let grav_off = o.is_some_and(|o| o.disable_gravity);
                let line = n.ne.x.map(|x| x + 2.0).unwrap_or(r.line_index as f32);
                let layer = n.ne.y.unwrap_or(r.layer as f32);
                let start_layer = n.ne.start_layer;
                note_off = Vec3::new(ne_x(line), ne_y(start_layer), 0.0);
                start_off = if r.color != ColorType::None {
                    Vec3::new(
                        ne_x(n.ne.flip_line_index),
                        ne_y(if grav_off { layer } else { start_layer }),
                        0.0,
                    )
                } else if grav_off {
                    Vec3::new(ne_x(line), ne_y(layer), 0.0)
                } else {
                    note_off
                };
                ne_gravity =
                    Some(st(d(ne_highest(layer, joy))
                        - d(ne_y(if grav_off { layer } else { start_layer }))));
                ne_flip_y = Some(n.ne.flip_y_side);
            }
            let bomb = r.gameplay == GameplayType::Bomb;
            let end_angle = if bomb {
                0.0
            } else {
                st(d(mx::rotation_angle(me, r.cut_direction)) + d(r.angle_offset))
            };
            let towards = matches!(r.gameplay, GameplayType::Normal | GameplayType::Bomb);
            let jump_end = Vec3::new(note_off.x, note_off.y, st(d(note_off.z) + d(NOTE_Z_OFFSET)));
            let (end_rotation, middle_rotation) =
                jump_rotations(r.time, end_angle, jump_end, towards);
            let visual = visual_for(r.time, r.gameplay);
            let move_offset = Vec3::new(
                start_off.x,
                start_off.y,
                st(d(start_off.z) + d(NOTE_Z_OFFSET)),
            );
            let (dmin, dmax) = disappear(visual, spawn_time, move_offset.z);
            let flip_y = ne_flip_y.unwrap_or(r.flip_y_side);
            let lane_world = yaw_deg(n.rotation as f32);
            // a Noodle world rotation replaces the lane rotation
            let world_rotation = n
                .noodle
                .as_ref()
                .filter(|_| mods.noodle)
                .and_then(|o| o.world_rotation)
                .unwrap_or(lane_world);
            let gb = ne_gravity
                .unwrap_or_else(|| mx::gravity_base(me, r.layer, r.before_jump_layer, joy));
            let spawn = NoteSpawn {
                jump_offset_y: joy,
                move_offset,
                jump_end_offset: jump_end,
                gravity_base: gb,
                end_rotation,
                middle_rotation,
                // NoteJump._yAvoidanceUp / _yAvoidanceDown
                y_avoidance: if flip_y > 0.0 {
                    st(d(flip_y) * 0.45f32 as f64)
                } else {
                    st(d(flip_y) * 0.15f32 as f64)
                },
                world_rotation,
                inverse_world_rotation: world_rotation.inverse(),
                rotate_towards_player: towards,
                ramped_head: false,
                uniform_scale: if bomb { 1.0 } else { small },
                visual,
                disappear_min: dmin,
                disappear_max: dmax,
            };
            let overrides = note_overrides(
                n.noodle.clone(),
                n.chroma.clone(),
                mods,
                obj_mv,
                world_rotation,
                move_offset,
                jump_end,
                gb,
            );
            note_map[i] = Some(defs.len() as u32);
            defs.push(NoteDef {
                gameplay: r.gameplay,
                scoring: r.scoring,
                color: r.color,
                cut_direction: r.cut_direction,
                beat: n.beat,
                time: r.time,
                line_index: r.line_index,
                line_layer: r.layer,
                before_jump_layer: r.before_jump_layer,
                flip_line_index: r.flip_line_index,
                flip_y_side: r.flip_y_side,
                angle_offset: r.angle_offset,
                rotation: n.rotation,
                fake: n.fake,
                chain: None,
                slice_index: 0,
                spawn_time,
                time_to_prev_color_note: r.time_to_prev_color_note,
                spawn,
                replay_event: None,
                result: NoteResult::None,
                cut_at: f32::INFINITY,
                end_bound: f32::INFINITY,
                overrides,
            });
        }

        // chains: BurstSliderSpawner.ProcessSliderData at the chain's spawn
        let mut chains: Vec<ChainDef> = Vec::with_capacity(sliders.len() - first_chain);
        for s in &sliders[first_chain..] {
            let r = &s.row;
            let chain_index = chains.len() as u32;
            let head_note = r.head_note.and_then(|h| note_map[h as usize]);
            if let Some(h) = head_note {
                defs[h as usize].chain = Some(chain_index);
            }
            let (obj_mv, spawn_time) = spawn_of(s.noodle.as_ref(), r.time);
            let joy = track.jump_offset_y_at(spawn_time);
            let mv = obj_mv.map_or_else(|| movement.at(r.time - spawn_ahead), override_movement);
            let hjd = mv.half_jump_duration;
            let mut head_off = mx::note_offset(me, r.head_line, r.head_before_jump_layer);
            let mut tail_off = mx::note_offset(me, r.tail_line, r.tail_before_jump_layer);
            let mut head_gb = mx::gravity_base(me, r.head_layer, r.head_before_jump_layer, joy);
            let mut tail_gb = mx::gravity_base(me, r.tail_layer, r.tail_before_jump_layer, joy);
            if mods.noodle {
                let ([hx, hy, hs], [tx, ty, ts]) = ne_slider_lanes(s);
                head_off = Vec3::new(ne_x(hx), ne_y(hs), 0.0);
                tail_off = Vec3::new(ne_x(tx), ne_y(ts), 0.0);
                head_gb = st(d(ne_highest(hy, joy)) - d(ne_y(hs)));
                tail_gb = st(d(ne_highest(ty, joy)) - d(ne_y(ts)));
            }
            let g_head = mv.gravity(head_gb);
            let g_tail = mv.gravity(tail_gb);
            let chain_world = s
                .noodle
                .as_ref()
                .filter(|_| mods.noodle)
                .and_then(|o| o.world_rotation)
                .unwrap_or(yaw_deg(s.rotation as f32));
            let half = |g: f32| st(d(g) * d(hjd) * d(hjd) * 0.5);
            let v = Vec2::new(head_off.x, st(d(head_off.y) + d(half(g_head))));
            let tail_v = Vec2::new(tail_off.x, st(d(tail_off.y) + d(half(g_tail))));
            let p = tail_v - v;
            let magnitude = p.length();
            let f = st(
                (d(mx::rotation_angle(me, s.head_cut)) - 90.0 + d(r.head_angle_offset))
                    * (std::f32::consts::PI as f64 / 180.0),
            );
            let k = st(0.5 * d(magnitude));
            let p2 = Vec2::new(st(d(k) * d(f.cos())), st(d(k) * d(f.sin())));
            let mut links = Vec::new();
            let num3 = st((d(r.tail_time) - d(r.time)) * 0.5);
            for i in 1..s.slice_count.max(0) {
                let num4 = st(i as f64 / (s.slice_count - 1) as f64);
                let last = i == s.slice_count - 1;
                let (line, layer) = if last {
                    (r.tail_line, r.tail_layer)
                } else {
                    (r.head_line, r.head_layer)
                };
                let time = crate::unity_math::lerp_unclamped(r.time, r.tail_time, num4);
                let beat = crate::unity_math::lerp_unclamped(s.beat, s.tail_beat, num4);
                let (pos, tangent) = bezier2(Vec2::ZERO, p2, p, st(d(num4) * d(s.squish)));
                let angle = signed_angle2_deg(Vec2::new(0.0, -1.0), tangent);
                let offset = Vec3::new(
                    st(d(head_off.x) + d(pos.x)),
                    head_off.y,
                    st(d(head_off.z) + d(NOTE_Z_OFFSET)),
                );
                let end_angle = st(d(cut_direction_angle(CUT_ANY)) + d(angle));
                let (end_rotation, middle_rotation) =
                    jump_rotations(time, end_angle, offset, false);
                let visual = visual_for(time, GameplayType::BurstSliderElement);
                let (dmin, dmax) = disappear(visual, spawn_time, offset.z);
                let link_gb = st(d(half(g_head)) + d(pos.y));
                let spawn = NoteSpawn {
                    jump_offset_y: joy,
                    move_offset: offset,
                    jump_end_offset: offset,
                    gravity_base: link_gb,
                    end_rotation,
                    middle_rotation,
                    y_avoidance: 0.0,
                    world_rotation: chain_world,
                    inverse_world_rotation: chain_world.inverse(),
                    rotate_towards_player: false,
                    ramped_head: false,
                    uniform_scale: small,
                    visual,
                    disappear_min: dmin,
                    disappear_max: dmax,
                };
                // BurstSliderDataRegisterer: the links carry a copy of the chain's object data
                let link_overrides = note_overrides(
                    s.noodle.clone(),
                    s.chroma.clone(),
                    mods,
                    obj_mv,
                    chain_world,
                    offset,
                    offset,
                    link_gb,
                );
                links.push(defs.len() as u32);
                defs.push(NoteDef {
                    gameplay: GameplayType::BurstSliderElement,
                    scoring: ScoringType::ChainLink,
                    color: s.color,
                    cut_direction: CUT_ANY,
                    beat,
                    time,
                    line_index: line,
                    line_layer: layer,
                    before_jump_layer: r.head_before_jump_layer,
                    flip_line_index: line,
                    flip_y_side: 0.0,
                    angle_offset: angle,
                    rotation: s.rotation,
                    fake: s.fake,
                    chain: Some(chain_index),
                    slice_index: i,
                    spawn_time,
                    time_to_prev_color_note: st(d(num4) * d(num3)),
                    spawn,
                    replay_event: None,
                    result: NoteResult::None,
                    cut_at: f32::INFINITY,
                    end_bound: f32::INFINITY,
                    overrides: link_overrides,
                });
            }
            let chain_overrides = ObjectOverrides {
                noodle: s.noodle.clone().map(Box::new),
                chroma: s.chroma.clone().map(Box::new),
            };
            chains.push(ChainDef {
                color: s.color,
                beat: s.beat,
                time: r.time,
                tail_beat: s.tail_beat,
                tail_time: r.tail_time,
                slice_count: s.slice_count,
                squish_amount: s.squish,
                head_line_index: r.head_line,
                head_line_layer: r.head_layer,
                tail_line_index: r.tail_line,
                tail_line_layer: r.tail_layer,
                head_note,
                links,
                rotation: s.rotation,
                fake: s.fake,
                overrides: chain_overrides,
            });
        }

        let mut arcs: Vec<ArcDef> = Vec::with_capacity(first_chain);
        for s in &sliders[..first_chain] {
            let r = &s.row;
            if s.beat == s.tail_beat {
                continue;
            }
            let (obj_mv, spawn_time) = spawn_of(s.noodle.as_ref(), r.time);
            let joy = track.jump_offset_y_at(spawn_time);
            // SliderController.Init: the ends' z distance at the NJS of the spawn moment
            let njs_spawn = obj_mv.map_or_else(|| movement.njs_at(r.time - spawn_ahead), |m| m.njs);
            let (mut ne_head, mut ne_tail, mut head_gb, mut tail_gb) = (
                None,
                None,
                mx::gravity_base(me, r.head_layer, r.head_before_jump_layer, joy),
                mx::gravity_base(me, r.tail_layer, r.tail_before_jump_layer, joy),
            );
            if mods.noodle {
                let ([hx, hy, hs], [tx, ty, ts]) = ne_slider_lanes(s);
                ne_head = Some(Vec2::new(ne_x(hx), ne_highest(hy, 0.0)));
                ne_tail = Some(Vec2::new(ne_x(tx), ne_highest(ty, 0.0)));
                head_gb = st(d(ne_highest(hy, joy)) - d(ne_y(hs)));
                tail_gb = st(d(ne_highest(ty, joy)) - d(ne_y(ts)));
            }
            let arc_world = s
                .noodle
                .as_ref()
                .filter(|_| mods.noodle)
                .and_then(|o| o.world_rotation)
                .unwrap_or(yaw_deg(s.rotation as f32));
            let arc_overrides = ObjectOverrides {
                noodle: s.noodle.clone().map(|mut o| {
                    o.movement = obj_mv;
                    o.init_world_rotation = arc_world;
                    Box::new(o)
                }),
                chroma: s.chroma.clone().map(Box::new),
            };
            let mut def = ArcDef {
                color: s.color,
                beat: s.beat,
                time: r.time,
                tail_beat: s.tail_beat,
                tail_time: r.tail_time,
                head_line_index: r.head_line,
                head_line_layer: r.head_layer,
                head_cut_direction: s.head_cut,
                head_control_point_length_multiplier: s.head_mult,
                head_angle_offset: r.head_angle_offset,
                tail_line_index: r.tail_line,
                tail_line_layer: r.tail_layer,
                tail_cut_direction: s.tail_cut,
                tail_control_point_length_multiplier: s.tail_mult,
                tail_angle_offset: r.tail_angle_offset,
                mid_anchor_mode: s.mid_anchor,
                rotation: s.rotation,
                tail_rotation: s.tail_rotation,
                has_head_note: r.has_head_note,
                has_tail_note: r.has_tail_note,
                head_before_jump_layer: r.head_before_jump_layer,
                tail_before_jump_layer: r.tail_before_jump_layer,
                head_note: r.head_note.and_then(|h| note_map[h as usize]),
                tail_note: r.tail_note.and_then(|h| note_map[h as usize]),
                fake: s.fake,
                spawn_time,
                jump_offset_y: joy,
                ne_head,
                ne_tail,
                head_gravity_base: head_gb,
                tail_gravity_base: tail_gb,
                world_rotation: arc_world,
                path: ArcPath::default(),
                random: 0.0,
                attract_from: f32::INFINITY,
                head_result: None,
                end_bound: f32::INFINITY,
                overrides: arc_overrides,
            };
            def.path = build_arc_path(&def, njs_spawn, me);
            def.random = crate::objects::arcs::arc_random(&def);
            // SliderMovement: despawned once the tail is past 3/4 of its jump (at the slowest NJS)
            let max_hjd = obj_mv.map_or(movement.max_half_jump_duration, |m| m.half_jump_duration);
            def.end_bound = r.tail_time + 0.5 * max_hjd + 1e-3;
            arcs.push(def);
        }

        let mut obstacles: Vec<ObstacleDef> = Vec::with_capacity(build_obstacles.len());
        for o in build_obstacles {
            let (time, duration, layer, line_index, width, rotation) = (
                o.time,
                o.duration,
                o.layer,
                o.line_index,
                o.width,
                o.rotation,
            );
            let (mut noodle, chroma) = (o.noodle.clone(), o.chroma.clone());
            let (obj_mv, spawn_time) = spawn_of(noodle.as_ref(), time);
            let joy = track.jump_offset_y_at(spawn_time);
            let (mut move_offset, mut w, mut h) =
                obstacle_spawn(me, line_index, layer, width, o.height, joy);
            let mut init_mv = movement.at(time - spawn_ahead);
            let mut mark_mv = movement.at(st(d(time) + d(duration) + d(AVOID_MARK_TIME_OFFSET)));
            let mut world_rotation = yaw_deg(rotation as f32);
            if let (true, Some(n)) = (mods.noodle, noodle.as_mut()) {
                // SpawnDataManager.GetObstacleSpawnData: no 0.1 floor
                let width_lanes = n.size[0].unwrap_or(width as f32);
                if mirror {
                    if let Some(x) = n.start_x {
                        n.start_x = Some(-(x + width_lanes));
                    } else if n.size[0].is_some() {
                        n.start_x = Some((o.map_line_index - 2) as f32 - width_lanes);
                    }
                }
                let li = n.start_x.map(|x| x + 2.0).unwrap_or(line_index as f32);
                let ll = n.start_y.unwrap_or(layer as f32);
                let y = st(d(st(d(ne_y(ll)) + d(OBSTACLE_VERTICAL_OFFSET))) + d(joy));
                h = match n.size[1] {
                    Some(sh) => st(d(sh) * 0.6f32 as f64),
                    None => {
                        st(o.height as f64 * 0.6f32 as f64).min(st(d(OBSTACLE_TOP_POS_Y) - d(y)))
                    }
                };
                w = st(d(width_lanes) * 0.6f32 as f64);
                let x = st(d(ne_x(li)) + (d(w) - 0.6f32 as f64) * 0.5);
                move_offset = Vec3::new(x, y, 0.0);
                if let Some(r) = n.world_rotation {
                    world_rotation = r;
                }
                if let Some(om) = obj_mv {
                    init_mv = override_movement(om);
                    mark_mv = init_mv;
                }
                n.movement = obj_mv;
                n.init_world_rotation = world_rotation;
                // InternalNoteOffset: the wall's lane x / y
                n.note_offset = Vec3::new(move_offset.x, move_offset.y, 0.0);
            }
            if let Some(z) = options.zen {
                let noodle_ref = noodle.as_ref().filter(|_| mods.noodle);
                match z.walls {
                    crate::replay::preview::ZenWalls::Decorative
                        if !decorative_wall(o.fake, noodle_ref, move_offset.x, w) =>
                    {
                        continue
                    }
                    crate::replay::preview::ZenWalls::NonInteractable
                        if !wall_is_uninteractable(o.fake, noodle_ref) =>
                    {
                        continue
                    }
                    _ => {}
                }
            }
            let mut init_length = obstacle_length(&init_mv, duration);
            if let Some(len) = noodle
                .as_ref()
                .filter(|_| mods.noodle)
                .and_then(|n| n.size[2])
            {
                init_length = st(d(len) * 0.6f32 as f64);
            }
            obstacles.push(ObstacleDef {
                beat: o.beat,
                time,
                duration,
                line_index,
                line_layer: layer,
                width,
                height: o.height,
                rotation,
                fake: o.fake,
                spawn_time,
                jump_offset_y: joy,
                move_offset,
                obstacle_width: w,
                obstacle_height: h,
                init_length,
                world_rotation,
                end_bound: time + mark_mv.half_jump_duration + duration.max(0.0) + 1e-3,
                overrides: ObjectOverrides {
                    noodle: noodle.map(Box::new),
                    chroma: chroma.map(Box::new),
                },
            });
        }

        let provider_inputs = ProviderInputs {
            njs: movement.init_njs,
            note_jump_value: match movement.value {
                NoteJumpValue::BeatOffset(o) => o,
                NoteJumpValue::JumpDuration(h) => h,
            },
            jump_distance: movement.at(0.0).jump_distance,
            song_length: map.info.song_duration,
            ..ProviderInputs::default()
        };
        let mut level = Level {
            notes: defs,
            obstacles,
            arcs,
            chains,
            movement,
            rotation_mode,
            one_saber,
            mirrored: mirror,
            modifiers,
            replay: track.clone(),
            timeline: timeline.clone(),
            options: options.clone(),
            view: crate::replay::view::View::default(),
            unmatched_events: 0,
            unmatched_notes: 0,
            mods,
            heck: heck.clone(),
            provider_inputs,
            noodle_filtered: 0,
            spawn_filters: None,
            events_by_delivery: Vec::new(),
            event_note: Vec::new(),
            layout: layout.clone(),
        };
        let broken = level.match_replay();
        level.finish_replay_results();
        level.retime_bounds();
        if mods.noodle {
            level.spawn_filters = Some(SpawnFilters {
                note_spawn: level.notes.iter().map(|n| n.spawn_time).collect(),
                obstacle_end: level.obstacles.iter().map(|o| o.end_bound).collect(),
                arc_end: level.arcs.iter().map(|a| a.end_bound).collect(),
            });
            level.apply_spawn_filters(None);
        }
        let beatmap = &map.beatmap;
        let mentioned = beatmap
            .custom_events
            .iter()
            .filter_map(|e| e.data.as_deref())
            .chain(
                ["pointDefinitions", "_pointDefinitions"]
                    .iter()
                    .filter_map(|k| beatmap.custom_data.get(*k)),
            )
            .any(|r| crate::heck::providers::mentions_scores(r.get()));
        if mentioned
            || level
                .heck
                .as_ref()
                .is_some_and(|h| h.providers.reads_scores())
        {
            let scoring = crate::scoring::Scoring::new(&level, replay);
            level.provider_inputs.scores = scoring.provider_values(&replay.info.modifiers);
        }
        Candidate { level, broken }
    }
}

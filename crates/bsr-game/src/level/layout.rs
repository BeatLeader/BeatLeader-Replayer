use super::options::{ChromaSettings, Modifiers, Mods};
use super::rotation::{object_rotation, RotationTable};
use super::setup::ObjectData;
use crate::heck::noodle::{ChromaObject, NoodleObject, ObjectMovement};
use crate::heck::Heck;
use crate::level::mapping_extensions::{self as mx};
use crate::level::movement::Movement;
use crate::level::time_rows::{
    feed_order, process_noodle, process_with, realign_dots, GameplayType, NoodleRowNote,
    NoodleRowSlider, RowItem, RowNote, RowSlider, CUT_ANY,
};
use crate::unity_math::{d, st};
use bsr_format::beatmap::{ColorType, MapVersion, NoteKind};
use bsr_format::{BpmTimeline, LoadedMap};
use std::sync::Arc;

pub(super) struct BuildNote {
    pub(super) row: RowNote,
    pub(super) beat: f32,
    pub(super) rotation: i32,
    pub(super) fake: bool,
    pub(super) noodle: Option<NoodleObject>,
    pub(super) chroma: Option<ChromaObject>,
    pub(super) ne: NoodleRowNote,
}

pub(super) struct BuildSlider {
    pub(super) noodle: Option<NoodleObject>,
    pub(super) chroma: Option<ChromaObject>,
    pub(super) ne: NoodleRowSlider,
    pub(super) row: RowSlider,
    pub(super) beat: f32,
    pub(super) tail_beat: f32,
    pub(super) color: ColorType,
    pub(super) head_cut: i32,
    pub(super) tail_cut: i32,
    pub(super) head_mult: f32,
    pub(super) tail_mult: f32,
    pub(super) mid_anchor: i32,
    pub(super) rotation: i32,
    pub(super) tail_rotation: i32,
    pub(super) slice_count: i32,
    pub(super) squish: f32,
    pub(super) fake: bool,
}

pub(super) struct BuildObstacle {
    pub(super) beat: f32,
    pub(super) time: f32,
    pub(super) duration: f32,
    pub(super) layer: i32,
    /// The lane after the mirror, and the map's own
    pub(super) line_index: i32,
    pub(super) map_line_index: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) rotation: i32,
    pub(super) fake: bool,
    pub(super) noodle: Option<NoodleObject>,
    pub(super) chroma: Option<ChromaObject>,
}

/// The setup no jump setting changes
pub(super) struct Layout {
    pub(super) mirror: bool,
    pub(super) timeline: BpmTimeline,
    pub(super) modifiers: Modifiers,
    pub(super) rotation_mode: bool,
    pub(super) one_saber: bool,
    pub(super) mods: Mods,
    pub(super) heck: Option<Arc<Heck>>,
    pub(super) notes: Vec<BuildNote>,
    pub(super) keep: Vec<bool>,
    pub(super) sliders: Vec<BuildSlider>,
    pub(super) first_chain: usize,
    pub(super) obstacles: Vec<BuildObstacle>,
}

impl std::fmt::Debug for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layout")
            .field("mirror", &self.mirror)
            .finish_non_exhaustive()
    }
}

/// NoteCutDirectionExtensions.Mirrored (Mapping Extensions' precise directions mirror their angle).
pub(super) fn mirrored_cut(dir: i32) -> i32 {
    if let Some(m) = mx::mirrored_precise_cut(dir) {
        return m;
    }
    match dir {
        2 => 3,
        3 => 2,
        4 => 5,
        5 => 4,
        6 => 7,
        7 => 6,
        other => other,
    }
}

pub(super) fn slider_row_ne(o: Option<&NoodleObject>) -> NoodleRowSlider {
    o.map_or_else(NoodleRowSlider::default, |o| NoodleRowSlider {
        x: o.start_x,
        y: o.start_y,
        tail_x: o.tail_x,
        tail_y: o.tail_y,
        ..Default::default()
    })
}

/// SpawnDataManager.GetSliderSpawnData's head and tail (lane x, layer, start layer).
pub(super) fn ne_slider_lanes(s: &BuildSlider) -> ([f32; 3], [f32; 3]) {
    let r = &s.row;
    let grav_off = s.noodle.as_ref().is_some_and(|o| o.disable_gravity);
    let (hx, hy) = (
        s.ne.x.map(|x| x + 2.0).unwrap_or(r.head_line as f32),
        s.ne.y.unwrap_or(r.head_layer as f32),
    );
    let (tx, ty) = (
        s.ne.tail_x.map(|x| x + 2.0).unwrap_or(r.tail_line as f32),
        s.ne.tail_y.unwrap_or(r.tail_layer as f32),
    );
    let (hs, ts) = (
        if grav_off { hy } else { s.ne.start_layer },
        if grav_off { ty } else { s.ne.tail_start_layer },
    );
    ([hx, hy, hs], [tx, ty, ts])
}

/// A Noodle override's fixed movement.
pub(super) fn override_movement(om: ObjectMovement) -> Movement {
    Movement {
        njs: om.njs,
        half_jump_duration: om.half_jump_duration,
        jump_duration: om.jump_duration,
        jump_distance: om.half_jump_distance * 2.0,
        half_jump_distance: om.half_jump_distance,
        waiting_duration: 0.0,
    }
}

pub(super) fn opposite(c: ColorType) -> ColorType {
    match c {
        ColorType::A => ColorType::B,
        ColorType::B => ColorType::A,
        ColorType::None => ColorType::None,
    }
}

impl Layout {
    /// `data`: the objects' data in [`object_source`] order (empty without the mods).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        map: &LoadedMap,
        modifiers: Modifiers,
        mirror: bool,
        timeline: BpmTimeline,
        heck: Option<Heck>,
        data: Vec<ObjectData>,
        chroma: &ChromaSettings,
        zen: Option<crate::replay::preview::ZenMode>,
    ) -> Layout {
        let beatmap = &map.beatmap;
        let ch = map.characteristic.to_ascii_lowercase();
        let rotation_mode = ch.contains("360degree") || ch.contains("90degree");
        let one_saber = ch.contains("onesaber");
        let mods = Mods::of(map, chroma);
        let me = mods.me;
        let v2 = beatmap.version == MapVersion::V2;
        let table = if me.installed && v2 && rotation_mode {
            // Mapping Extensions' SpawnRotationForEventValue
            RotationTable::from_events(
                beatmap
                    .basic_events
                    .iter()
                    .filter(|e| e.event_type == 14 || e.event_type == 15)
                    .take(beatmap.rotation_events.len())
                    .map(|e| bsr_format::beatmap::RotationEvent {
                        beat: e.beat,
                        rotation: mx::v2_spawn_rotation(me, e.value) as f32,
                    })
                    .collect(),
            )
        } else {
            RotationTable::new(beatmap)
        };
        let mut data = data.into_iter();
        let mut object_data = || data.next().unwrap_or((None, None));

        let mut notes: Vec<BuildNote> = Vec::with_capacity(beatmap.notes.len());
        for n in &beatmap.notes {
            let bomb = n.kind == NoteKind::Bomb;
            let row = RowNote::new(
                timeline.beat_to_time(n.beat),
                n.line_index,
                mx::note_line_layer(me, n.line_layer),
                n.color,
                mx::cut_direction(me, n.cut_direction),
                n.angle_offset as f32,
                bomb,
            );
            let (noodle, chroma) = object_data();
            let ne = noodle
                .as_ref()
                .map_or_else(NoodleRowNote::default, |o| NoodleRowNote {
                    x: o.start_x,
                    y: o.start_y,
                    flip: o.flip,
                    ..Default::default()
                });
            notes.push(BuildNote {
                row,
                beat: n.beat,
                rotation: object_rotation(n.rotation, &table, n.beat),
                fake: n.fake,
                noodle,
                chroma,
                ne,
            });
        }
        let mut sliders: Vec<BuildSlider> =
            Vec::with_capacity(beatmap.arcs.len() + beatmap.chains.len());
        for a in &beatmap.arcs {
            let row = RowSlider::new(
                false,
                timeline.beat_to_time(a.beat),
                timeline.beat_to_time(a.tail_beat),
                (a.line_index, mx::note_line_layer(me, a.line_layer)),
                (
                    a.tail_line_index,
                    mx::note_line_layer(me, a.tail_line_layer),
                ),
            );
            let (noodle, chroma) = object_data();
            let ne = slider_row_ne(noodle.as_ref());
            sliders.push(BuildSlider {
                noodle,
                chroma,
                ne,
                row,
                beat: a.beat,
                tail_beat: a.tail_beat,
                color: a.color,
                head_cut: mx::cut_direction(me, a.cut_direction),
                tail_cut: mx::cut_direction(me, a.tail_cut_direction),
                head_mult: a.control_point_length_multiplier,
                tail_mult: a.tail_control_point_length_multiplier,
                mid_anchor: a.mid_anchor_mode,
                rotation: object_rotation(a.rotation, &table, a.beat),
                tail_rotation: object_rotation(a.tail_rotation, &table, a.tail_beat),
                slice_count: 0,
                squish: 1.0,
                fake: a.fake,
            });
        }
        let mut first_chain = sliders.len();
        for c in &beatmap.chains {
            let row = RowSlider::new(
                true,
                timeline.beat_to_time(c.beat),
                timeline.beat_to_time(c.tail_beat),
                (c.line_index, mx::note_line_layer(me, c.line_layer)),
                (
                    c.tail_line_index,
                    mx::note_line_layer(me, c.tail_line_layer),
                ),
            );
            let (noodle, chroma) = object_data();
            let ne = slider_row_ne(noodle.as_ref());
            sliders.push(BuildSlider {
                noodle,
                chroma,
                ne,
                row,
                beat: c.beat,
                tail_beat: c.tail_beat,
                color: c.color,
                head_cut: mx::cut_direction(me, c.cut_direction),
                tail_cut: CUT_ANY,
                head_mult: 0.0,
                tail_mult: 0.0,
                mid_anchor: 0,
                rotation: object_rotation(c.rotation, &table, c.beat),
                tail_rotation: object_rotation(c.tail_rotation, &table, c.tail_beat),
                slice_count: c.slice_count,
                squish: c.squish_amount,
                fake: c.fake,
            });
        }

        // BeatmapObjectsInTimeRowProcessor in MultipleSortedBeatmapObjectsListsEnumerator order
        {
            let by_beat = |mut items: Vec<(f32, RowItem)>| -> (Vec<f32>, Vec<RowItem>) {
                items.sort_by(|a, b| a.0.total_cmp(&b.0));
                items.into_iter().unzip()
            };
            let notes_of = |bombs: Option<bool>| -> Vec<(f32, RowItem)> {
                notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| {
                        bombs.is_none_or(|b| (n.row.gameplay == GameplayType::Bomb) == b)
                    })
                    .map(|(i, n)| (n.beat, RowItem::Note(i as u32)))
                    .collect()
            };
            let arcs_list: Vec<(f32, RowItem)> = (0..first_chain)
                .map(|i| (sliders[i].beat, RowItem::Slider(i as u32)))
                .collect();
            let chains_list: Vec<(f32, RowItem)> = (first_chain..sliders.len())
                .map(|i| (sliders[i].beat, RowItem::Slider(i as u32)))
                .collect();
            let lists = match beatmap.version {
                MapVersion::V2 => vec![by_beat(notes_of(None)), by_beat(arcs_list)],
                MapVersion::V3 => vec![
                    by_beat(notes_of(Some(false))),
                    by_beat(notes_of(Some(true))),
                    by_beat(arcs_list),
                    by_beat(chains_list),
                ],
                MapVersion::V4 => vec![
                    by_beat(notes_of(Some(false))),
                    by_beat(notes_of(Some(true))),
                    by_beat(chains_list),
                    by_beat(arcs_list),
                ],
            };
            let order = feed_order(&lists);
            let mut rows: Vec<RowNote> = notes.iter().map(|n| n.row.clone()).collect();
            let mut srows: Vec<RowSlider> = sliders.iter().map(|s| s.row.clone()).collect();
            process_with(&mut rows, &mut srows, &order, !mods.noodle, me);
            if mods.noodle {
                // ProcessNotesNoodleDataInTimeRow on top of the transpiled processor
                let mut ne_notes: Vec<NoodleRowNote> = notes.iter().map(|n| n.ne).collect();
                let mut ne_sliders: Vec<NoodleRowSlider> = sliders.iter().map(|s| s.ne).collect();
                process_noodle(
                    &mut rows,
                    &mut srows,
                    &mut ne_notes,
                    &mut ne_sliders,
                    &order,
                );
                for (n, ne) in notes.iter_mut().zip(ne_notes) {
                    n.ne = ne;
                }
                for (s, ne) in sliders.iter_mut().zip(ne_sliders) {
                    s.ne = ne;
                }
            }
            for (n, r) in notes.iter_mut().zip(rows) {
                n.row = r;
            }
            for (s, r) in sliders.iter_mut().zip(srows) {
                s.row = r;
            }
        }
        if mods.noodle && v2 {
            // NoodleNoteData: `_cutDirection` sets the angle offset
            for n in notes.iter_mut() {
                if let Some(a) = n.noodle.as_ref().and_then(|o| o.cut_direction_angle) {
                    n.row.angle_offset = a;
                    if n.row.cut_direction != CUT_ANY && n.row.gameplay != GameplayType::Bomb {
                        n.row.cut_direction = 1;
                    }
                }
            }
        }

        let mut keep: Vec<bool> = vec![true; notes.len()];
        if modifiers.no_bombs {
            for (k, n) in keep.iter_mut().zip(&notes) {
                if n.row.gameplay == GameplayType::Bomb {
                    *k = false;
                }
            }
        }
        if modifiers.no_arrows {
            for n in notes
                .iter_mut()
                .filter(|n| n.row.gameplay != GameplayType::Bomb)
            {
                n.row.cut_direction = CUT_ANY;
            }
            if !mods.noodle {
                let mut rows: Vec<RowNote> = notes.iter().map(|n| n.row.clone()).collect();
                realign_dots(&mut rows, me);
                for (n, r) in notes.iter_mut().zip(rows) {
                    n.row = r;
                }
            }
        }
        if zen.is_some() {
            keep.iter_mut().for_each(|k| *k = false);
            sliders.clear();
            first_chain = 0;
        }

        // left-handed mirror (BeatmapDataMirrorTransform)
        if mirror {
            for n in notes.iter_mut() {
                let r = &mut n.row;
                r.line_index = mx::mirror_line_index(me, r.line_index);
                r.flip_line_index = mx::mirror_line_index(me, r.flip_line_index);
                r.color = opposite(r.color);
                r.cut_direction = mirrored_cut(r.cut_direction);
                r.angle_offset = -r.angle_offset;
                n.rotation = -n.rotation;
            }
            for s in sliders.iter_mut() {
                // SliderData.Mirror keeps both angle offsets and flips the mid anchor direction
                s.row.head_line = mx::mirror_line_index(me, s.row.head_line);
                s.row.tail_line = mx::mirror_line_index(me, s.row.tail_line);
                s.rotation = -s.rotation;
                s.tail_rotation = -s.tail_rotation;
                s.head_cut = mirrored_cut(s.head_cut);
                s.tail_cut = mirrored_cut(s.tail_cut);
                s.mid_anchor = match s.mid_anchor {
                    1 => 2,
                    2 => 1,
                    m => m,
                };
                s.color = opposite(s.color);
            }
        }

        // obstacles: ObstacleConverter, the mirror, the object data
        let mut obstacles: Vec<BuildObstacle> = Vec::new();
        if !modifiers.no_obstacles
            && zen.is_none_or(|z| z.walls != crate::replay::preview::ZenWalls::None)
        {
            obstacles.reserve(beatmap.obstacles.len());
            for o in &beatmap.obstacles {
                // ObstacleConverter: duration = BeatToTime(beat + duration) - time, all floats
                let time = timeline.beat_to_time(o.beat);
                let end_beat = st(d(o.beat) + d(o.duration));
                let duration = st(d(timeline.beat_to_time(end_beat)) - d(time));
                // Mapping Extensions: v2 types 1000..=4005000 decode to a precise layer and height
                let (layer, height) = match o.v2_type.and_then(|k| mx::v2_obstacle(me, k)) {
                    Some(lh) if v2 => lh,
                    _ => (
                        mx::obstacle_line_layer(me, beatmap.version, o.line_layer),
                        o.height,
                    ),
                };
                let mut line_index = o.line_index;
                let mut rotation = object_rotation(o.rotation, &table, o.beat);
                if mirror {
                    line_index = mx::mirror_obstacle_line_index(me, line_index, o.width);
                    rotation = -rotation;
                }
                let (noodle, chroma) = object_data();
                obstacles.push(BuildObstacle {
                    beat: o.beat,
                    time,
                    duration,
                    layer,
                    line_index,
                    map_line_index: o.line_index,
                    width: o.width,
                    height,
                    rotation,
                    fake: o.fake,
                    noodle,
                    chroma,
                });
            }
        }
        Layout {
            mirror,
            timeline,
            modifiers,
            rotation_mode,
            one_saber,
            mods,
            heck: heck.map(Arc::new),
            notes,
            keep,
            sliders,
            first_chain,
            obstacles,
        }
    }
}

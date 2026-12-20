use crate::doc::Difficulty;
use crate::model::*;
use bsr_format::beatmap::{self as fmt, ColorType, IndexFilter, NoteKind};
use bsr_format::{Beatmap, MapVersion};

/// The shortest decimal that reads back as `x`: 171.062f32 becomes 171.062, not 171.06199645996094.
pub fn clean(x: f32) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    format!("{x}").parse().unwrap_or(x as f64)
}

fn color(c: ColorType) -> i32 {
    match c {
        ColorType::A => 0,
        ColorType::B => 1,
        ColorType::None => -1,
    }
}

fn filter(f: &IndexFilter) -> Filter {
    Filter {
        f: f.kind,
        p: f.param0,
        t: f.param1,
        r: f.reversed as i32,
        c: f.chunks,
        n: f.random,
        s: f.seed,
        l: clean(f.limit),
        d: f.limit_also_affects,
    }
}

fn transition(use_previous: bool, ease: i32) -> i32 {
    if use_previous {
        2
    } else if ease == -1 {
        0
    } else {
        1
    }
}

fn color_event(e: &fmt::LightColorEvent) -> ColorEvent {
    let mut event = ColorEvent {
        b: clean(e.beat),
        i: transition(e.use_previous, e.ease),
        c: e.color,
        s: clean(e.brightness),
        f: e.strobe_frequency,
        sb: clean(e.strobe_brightness),
        sf: e.strobe_fade as i32,
        e: None,
    };
    if event.i != 0 && event.ease() != e.ease {
        event.e = Some(e.ease);
    }
    event
}

/// v4.1 objects carry their lane rotation (`r`): rotation events that give every object the same one. An event
/// turns the objects after its beat (RotationTimeProcessor), so it sits just before the object it turns.
fn object_rotations(map: &Beatmap, warnings: &mut Vec<String>) -> Vec<Rotation> {
    let mut points: Vec<(f32, i32)> = Vec::new();
    for n in &map.notes {
        points.extend(n.rotation.map(|r| (n.beat, r)));
    }
    for o in &map.obstacles {
        points.extend(o.rotation.map(|r| (o.beat, r)));
    }
    for a in &map.arcs {
        points.extend(a.rotation.map(|r| (a.beat, r)));
        points.extend(a.tail_rotation.map(|r| (a.tail_beat, r)));
    }
    for c in &map.chains {
        points.extend(c.rotation.map(|r| (c.beat, r)));
        points.extend(c.tail_rotation.map(|r| (c.tail_beat, r)));
    }
    if points.iter().all(|p| p.1 == 0) {
        return Vec::new();
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Rotation> = Vec::new();
    let mut current = 0;
    let mut previous: Option<f64> = None;
    let mut mixed = 0;
    let mut at = 0;
    while at < points.len() {
        let beat = points[at].0;
        let end = at + points[at..].iter().take_while(|p| p.0 == beat).count();
        let want = points[at].1;
        if points[at..end].iter().any(|p| p.1 != want) {
            mixed += 1;
        }
        let object_beat = clean(beat);
        if want != current {
            let delta = want - current;
            let place = match previous {
                None => 0.0,
                Some(previous) => {
                    let before = (object_beat - 1.0 / 16.0).max(previous);
                    if before == 0.0 && out.is_empty() && delta > 0 {
                        object_beat / 2.0
                    } else {
                        before
                    }
                }
            };
            if object_beat == 0.0 && delta < 0 {
                mixed += 1;
            }
            out.push(Rotation {
                b: place,
                e: 0,
                r: delta as f64,
            });
            current = want;
        }
        previous = Some(object_beat);
        at = end;
    }
    if mixed > 0 {
        warnings.push(format!(
            "{mixed} beats have objects with different lane rotations: each keeps one rotation."
        ));
    }
    out
}

pub struct Loaded {
    pub difficulty: Difficulty,
    pub warnings: Vec<String>,
}

pub fn difficulty(map: &Beatmap) -> Loaded {
    let mut warnings = Vec::new();
    let mut doc = Difficulty::new(map.version);
    for n in &map.notes {
        let id = doc.next_id();
        match n.kind {
            NoteKind::Note => doc.notes.push(
                id,
                Note {
                    b: clean(n.beat),
                    x: n.line_index,
                    y: n.line_layer,
                    c: color(n.color),
                    d: n.cut_direction,
                    a: n.angle_offset,
                    fake: n.fake,
                    custom_data: n.custom_data.clone(),
                },
            ),
            NoteKind::Bomb => doc.bombs.push(
                id,
                Bomb {
                    b: clean(n.beat),
                    x: n.line_index,
                    y: n.line_layer,
                    fake: n.fake,
                    custom_data: n.custom_data.clone(),
                },
            ),
        }
    }
    for o in &map.obstacles {
        let id = doc.next_id();
        doc.walls.push(
            id,
            Wall {
                b: clean(o.beat),
                x: o.line_index,
                y: o.line_layer,
                d: clean(o.duration),
                w: o.width,
                h: o.height,
                fake: o.fake,
                custom_data: o.custom_data.clone(),
            },
        );
    }
    for a in &map.arcs {
        let id = doc.next_id();
        doc.arcs.push(
            id,
            Arc {
                c: color(a.color),
                b: clean(a.beat),
                x: a.line_index,
                y: a.line_layer,
                d: a.cut_direction,
                mu: clean(a.control_point_length_multiplier),
                tb: clean(a.tail_beat),
                tx: a.tail_line_index,
                ty: a.tail_line_layer,
                tc: a.tail_cut_direction,
                tmu: clean(a.tail_control_point_length_multiplier),
                m: a.mid_anchor_mode,
                fake: a.fake,
                custom_data: a.custom_data.clone(),
            },
        );
    }
    for c in &map.chains {
        let id = doc.next_id();
        doc.chains.push(
            id,
            Chain {
                c: color(c.color),
                b: clean(c.beat),
                x: c.line_index,
                y: c.line_layer,
                d: c.cut_direction,
                tb: clean(c.tail_beat),
                tx: c.tail_line_index,
                ty: c.tail_line_layer,
                sc: c.slice_count,
                s: clean(c.squish_amount),
                fake: c.fake,
                custom_data: c.custom_data.clone(),
            },
        );
    }
    for e in &map.basic_events {
        // v2 rotation steps are kept as basic events; v3 has its own list
        let id = doc.next_id();
        doc.events.push(
            id,
            BasicEvent {
                b: clean(e.beat),
                et: e.event_type,
                i: e.value,
                f: clean(e.float_value),
                custom_data: e.custom_data.clone(),
            },
        );
    }
    for e in &map.color_boost_events {
        let id = doc.next_id();
        doc.boosts.push(
            id,
            Boost {
                b: clean(e.beat),
                o: e.boost,
            },
        );
    }
    if map.version == MapVersion::V4 {
        for r in object_rotations(map, &mut warnings) {
            let id = doc.next_id();
            doc.rotations.push(id, r);
        }
    }
    if map.version != MapVersion::V2 {
        for e in &map.rotation_events {
            let id = doc.next_id();
            doc.rotations.push(
                id,
                Rotation {
                    b: clean(e.beat),
                    e: 0,
                    r: clean(e.rotation),
                },
            );
        }
    }
    for e in &map.bpm_events {
        let id = doc.next_id();
        doc.bpms.push(
            id,
            Bpm {
                b: clean(e.beat),
                m: clean(e.bpm),
            },
        );
    }
    if map.version == MapVersion::V4 {
        if let Some(audio) = &map.audio_data {
            if audio.regions.len() > 1 {
                // each tempo reaches the next region's start sample (BpmTimeProcessor starts regions at si)
                let rate = audio.song_frequency as f64;
                for (k, r) in audio.regions.iter().enumerate() {
                    let (end_beat, end_sample) = match audio.regions.get(k + 1) {
                        Some(next) => (next.start_beat, next.start_sample),
                        None => (r.end_beat, r.end_sample),
                    };
                    let beats = (end_beat - r.start_beat) as f64;
                    let seconds = (end_sample - r.start_sample) as f64 / rate;
                    if beats > 0.0 && seconds > 0.0 {
                        let id = doc.next_id();
                        doc.bpms.push(
                            id,
                            Bpm {
                                b: clean(r.start_beat),
                                m: clean((60.0 * beats / seconds) as f32),
                            },
                        );
                    }
                }
            }
        }
        doc.meta.njs_events = map
            .njs_events
            .iter()
            .map(|e| NjsEvent {
                b: clean(e.beat),
                p: e.use_previous as i32,
                e: e.ease,
                d: clean(e.delta),
            })
            .collect();
    }
    for g in &map.light_color_event_box_groups {
        let id = doc.next_id();
        doc.light_colors.push(
            id,
            Group {
                b: clean(g.beat),
                g: g.group_id,
                custom_data: g.custom_data.clone(),
                e: g.boxes
                    .iter()
                    .map(|b| ColorBox {
                        f: filter(&b.filter),
                        w: clean(b.beat_distribution_param),
                        d: b.beat_distribution_type,
                        r: clean(b.brightness_distribution_param),
                        t: b.brightness_distribution_type,
                        b: b.brightness_distribution_affects_first as i32,
                        i: b.brightness_distribution_ease,
                        e: b.events.iter().map(color_event).collect(),
                    })
                    .collect(),
            },
        );
    }
    for g in &map.light_rotation_event_box_groups {
        let id = doc.next_id();
        doc.light_rotations.push(
            id,
            Group {
                b: clean(g.beat),
                g: g.group_id,
                custom_data: g.custom_data.clone(),
                e: g.boxes
                    .iter()
                    .map(|b| RotationBox {
                        f: filter(&b.filter),
                        w: clean(b.beat_distribution_param),
                        d: b.beat_distribution_type,
                        s: clean(b.rotation_distribution_param),
                        t: b.rotation_distribution_type,
                        b: b.rotation_distribution_affects_first as i32,
                        i: b.rotation_distribution_ease,
                        a: b.axis,
                        r: b.flip as i32,
                        l: b.events
                            .iter()
                            .map(|e| RotationEvent {
                                b: clean(e.beat),
                                p: e.use_previous as i32,
                                e: e.ease,
                                l: e.loops,
                                r: clean(e.rotation),
                                o: e.direction,
                            })
                            .collect(),
                    })
                    .collect(),
            },
        );
    }
    for g in &map.light_translation_event_box_groups {
        let id = doc.next_id();
        doc.light_translations.push(
            id,
            Group {
                b: clean(g.beat),
                g: g.group_id,
                custom_data: g.custom_data.clone(),
                e: g.boxes
                    .iter()
                    .map(|b| TranslationBox {
                        f: filter(&b.filter),
                        w: clean(b.beat_distribution_param),
                        d: b.beat_distribution_type,
                        s: clean(b.gap_distribution_param),
                        t: b.gap_distribution_type,
                        b: b.gap_distribution_affects_first as i32,
                        i: b.gap_distribution_ease,
                        a: b.axis,
                        r: b.flip as i32,
                        l: b.events
                            .iter()
                            .map(|e| TranslationEvent {
                                b: clean(e.beat),
                                p: e.use_previous as i32,
                                e: e.ease,
                                t: clean(e.translation),
                            })
                            .collect(),
                    })
                    .collect(),
            },
        );
    }
    for g in &map.fx_event_box_groups {
        let id = doc.next_id();
        doc.fx.push(id, fx_group(g));
    }
    doc.meta.keywords = map
        .special_event_keywords
        .iter()
        .map(|k| Keyword {
            k: k.keyword.clone(),
            e: k.event_types.clone(),
        })
        .collect();
    doc.meta.use_normal_events_as_compatible = map.use_normal_events_as_compatible_events;
    doc.meta.custom_events = map
        .custom_events
        .iter()
        .map(|e| CustomEvent {
            b: clean(e.beat),
            t: e.kind.clone(),
            d: e.data.clone(),
        })
        .collect();
    doc.meta.custom_data = map.custom_data.entries.clone();
    doc.meta
        .custom_data
        .extend(map.lightshow_custom_data.entries.iter().cloned());
    doc.sort_all();
    Loaded {
        difficulty: doc,
        warnings,
    }
}

fn fx_group(g: &fmt::FxEventBoxGroup) -> FxGroup {
    FxGroup {
        b: clean(g.beat),
        g: g.group_id,
        t: g.kind,
        custom_data: g.custom_data.clone(),
        e: g.boxes
            .iter()
            .map(|b| FxBox {
                f: filter(&b.filter),
                w: clean(b.beat_distribution_param),
                d: b.beat_distribution_type,
                s: clean(b.fx_distribution_param),
                t: b.fx_distribution_type,
                b: b.fx_distribution_affects_first as i32,
                i: b.fx_distribution_ease,
                l: b.events
                    .iter()
                    .map(|e| FxEvent {
                        b: clean(e.beat),
                        p: e.use_previous as i32,
                        i: e.ease,
                        v: clean(e.value),
                    })
                    .collect(),
            })
            .collect(),
    }
}

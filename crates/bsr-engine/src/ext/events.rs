use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtEvent {
    /// ReplayNoteEvent::queue_time: its CutTime, a running maximum.
    pub queue: f32,
    pub at: f32,
    pub after_crossing: bool,
    pub event: ext::NoteEvent,
}

/// The frame after the first frame at or past `queue` (ReplayBeatmapEventsProcessor ticks before
/// the song time moves); a freeze's crossing frame defers to the first frozen frame. On a pcref
/// clock an event before its first frame or in a gap over MAX_STEP is raised at `queue` itself.
pub fn delivery(timeline: &crate::objects::shockwave::Timeline<'_>, queue: f32) -> (f32, bool) {
    let f = timeline.times;
    let k = f.partition_point(|&x| x < queue);
    let unheld = timeline.run_clock
        && match k {
            _ if k >= f.len() => false,
            0 => queue < f[0],
            _ => f[k] - f[k - 1] > MAX_STEP,
        };
    if unheld {
        return (queue, false);
    }
    let (at, seen) = timeline.delivery(queue);
    (at, at == seen && timeline.is_freeze_crossing(seen))
}

/// Equal deliveries in the replayer's queue order; a good cut scored by the game's rules
/// (CutScoreBuffer, the scoring type of the id form the event matched).
pub fn note_events(
    level: &bsr_game::Level,
    notes: &[bsr_format::bsor::NoteEvent],
    timeline: &crate::objects::shockwave::Timeline<'_>,
) -> Vec<ExtEvent> {
    use bsr_format::beatmap::ColorType;
    use bsr_format::bsor::NoteEventType;
    use bsr_game::level::time_rows::{GameplayType, ScoringType};
    let mut out: Vec<ExtEvent> = level
        .replay
        .events
        .iter()
        .enumerate()
        .filter(|(_, ev)| !ev.event_time.is_nan())
        .filter_map(|(e, ev)| {
            let note = level.event_note(e).map(|n| &level.notes[n as usize]);
            // an event no map note matched: its BeatLeader id's scoring type (old ids carry none:
            // Normal) and color
            let scoring = match note {
                Some(_) => level.event_scoring(e),
                None if ev.id >= 10_000 => ScoringType::from_value(ev.id / 10_000 - 2),
                None => Some(ScoringType::Normal),
            };
            let definition = scoring.and_then(bsr_game::scoring::score_definition);
            let bomb = ev.is_bomb || note.is_some_and(|n| n.gameplay == GameplayType::Bomb);
            let color = match note.map(|n| n.color) {
                Some(ColorType::A) => 0,
                Some(ColorType::B) => 1,
                Some(ColorType::None) => 255,
                None => match ev.id.rem_euclid(100) / 10 {
                    c @ 0..=1 => c as u8,
                    _ => 255,
                },
            };
            let saber = if (0..=1).contains(&ev.saber_type) {
                ev.saber_type as u8
            } else {
                255
            };
            let (kind, hand) = match ev.event_type {
                NoteEventType::Good | NoteEventType::Bad | NoteEventType::Bomb if bomb => {
                    (ext::NoteEventKind::Bomb, saber)
                }
                NoteEventType::Good => (ext::NoteEventKind::Good, saber),
                NoteEventType::Bad => (ext::NoteEventKind::Bad, saber),
                NoteEventType::Bomb => (ext::NoteEventKind::Bomb, saber),
                NoteEventType::Miss => (ext::NoteEventKind::Miss, if bomb { 255 } else { color }),
                NoteEventType::Other(_) => return None,
            };
            let cut = notes
                .get(ev.index as usize)
                .and_then(|n| n.cut.as_ref())
                .filter(|_| matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad));
            let ([before, after, accuracy], total) = match (kind, definition, cut) {
                (ext::NoteEventKind::Good, Some(d), Some(c)) => bsr_game::scoring::cut_score(
                    &d,
                    c.before_cut_rating,
                    c.after_cut_rating,
                    c.cut_distance_to_center,
                ),
                _ => ([0; 3], 0),
            };
            let points = |v: i32| v.max(0) as u32;
            let event = ext::NoteEvent {
                kind,
                hand,
                song_time: ev.event_time,
                scored: definition.is_some(),
                before: points(before),
                after: points(after),
                accuracy: points(accuracy),
                total: points(total),
                center_distance: cut.map_or(0.0, |c| c.cut_distance_to_center),
            };
            let (at, after_crossing) = delivery(timeline, ev.queue_time);
            Some(ExtEvent {
                queue: ev.queue_time,
                at,
                after_crossing,
                event,
            })
        })
        .collect();
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

pub fn redeliver(events: &mut [ExtEvent], timeline: &crate::objects::shockwave::Timeline<'_>) {
    for e in events.iter_mut() {
        (e.at, e.after_crossing) = delivery(timeline, e.queue);
    }
    events.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.queue.total_cmp(&b.queue)));
}

/// `scheme`: saber colors A and B (gamma); `fpfc`: the game runs without an HMD.
pub fn replay_info<'a>(
    level: &bsr_game::Level,
    custom_data: &'a [bsr_format::bsor::CustomDataEntry],
    song_duration: f32,
    modifiers: &'a str,
    scheme: [[f32; 4]; 2],
    fpfc: bool,
) -> ext::ReplayInfo<'a> {
    let movement = &level.movement;
    let timeline = &level.timeline;
    let bpm = if timeline.regions.is_empty() {
        vec![[0.0, timeline.start_bpm]]
    } else {
        timeline
            .regions
            .iter()
            .map(|r| [r.start_time, r.bpm])
            .collect()
    };
    let notes = level
        .notes
        .iter()
        .filter(|n| n.gameplay != bsr_game::level::time_rows::GameplayType::Bomb && !n.fake);
    ext::ReplayInfo {
        blobs: custom_data
            .iter()
            .map(|e| ext::Blob {
                key: &e.key,
                data: &e.data,
            })
            .collect(),
        bpm,
        note_jump_duration: 2.0 * movement.half_jump_duration_in_beats * movement.one_beat_duration,
        song_duration,
        last_note_time: notes.fold(0.0, |last, n| if n.time > last { n.time } else { last }),
        modifiers,
        scheme,
        fpfc,
    }
}

/// As ReeSabers' replay host scores it: misses without the wall entries, no relative score before
/// the first scored note.
pub fn game_state(
    score: &bsr_game::scoring::ScoreState,
    walls: &[bsr_format::bsor::WallEvent],
) -> ext::GameState {
    // the scoring takes a wall entry at the first frame at or after it
    let entered = walls.iter().filter(|w| w.time <= score.time).count() as i32;
    ext::GameState {
        combo: score.combo.max(0) as u32,
        multiplier: score.multiplier.max(0) as u32,
        energy: score.energy,
        misses: (score.mistakes - entered).max(0) as u32,
        relative_score: if score.max_score > 0 {
            score.score as f32 / score.max_score as f32
        } else {
            0.0
        },
    }
}

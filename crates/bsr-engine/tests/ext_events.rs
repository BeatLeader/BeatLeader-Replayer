//! Over the pcref catalog: events by delivery, a good cut's total as the replayed scoring took it,
//! a cut's hand its saber, the misses without the wall entries. Passes vacuously without the
//! catalog on disk.

use bsr_ext::NoteEventKind;
use bsr_format::bsor::{self, NoteEventType};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::scoring::Scoring;
use bsr_game::{Level, Options};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[test]
fn ext_events_catalog() {
    let Ok(bytes) = std::fs::read(CATALOG) else {
        return;
    };
    let cat: Vec<serde_json::Value> = serde_json::from_slice(&bytes).expect("catalog.json");
    let (mut replays, mut events_seen, mut scored) = (0, 0, 0);
    for e in &cat {
        let s = |k: &str| e[k].as_str().unwrap_or_default().to_string();
        let Ok(zip) = std::fs::read(std::path::Path::new(MAPS).join(format!("{}.zip", s("hash"))))
        else {
            continue;
        };
        let files = MapFiles::from_entries(read_zip(&zip).expect("zip"));
        let Ok(Some(map)) = files.load(&s("characteristic"), &s("difficulty")) else {
            continue;
        };
        let Ok(rb) = std::fs::read(s("replayFile")) else {
            continue;
        };
        let replay = bsor::decode(&rb).expect("bsor");
        let level = Level::new(&map, &replay, &Options::default());
        let id = e["beatleaderScoreId"].as_u64().unwrap_or(0);
        let timeline = bsr_engine::objects::shockwave::Timeline {
            times: &level.replay.times,
            dts: None,
            freezes: &[],
            run_clock: false,
        };
        let delivered = bsr_engine::ext::note_events(&level, &replay.notes, &timeline);
        assert!(
            delivered.windows(2).all(|w| w[0].at <= w[1].at),
            "{id}: not by delivery"
        );
        let by_queue: Vec<f32> = level
            .replay
            .events
            .iter()
            .filter(|ev| {
                !matches!(ev.event_type, NoteEventType::Other(_)) && !ev.event_time.is_nan()
            })
            .map(|ev| ev.delivered_at)
            .collect();
        let mut ours: Vec<f32> = delivered.iter().map(|e| e.at).collect();
        let mut theirs = by_queue.clone();
        ours.sort_by(f32::total_cmp);
        theirs.sort_by(f32::total_cmp);
        assert_eq!(ours, theirs, "{id}: deliveries");
        assert!(
            delivered
                .iter()
                .all(|e| !e.after_crossing && e.at >= e.queue),
            "{id}"
        );
        let events: Vec<bsr_ext::NoteEvent> = delivered.iter().map(|e| e.event).collect();
        let recorded = level
            .replay
            .events
            .iter()
            .filter(|ev| {
                !matches!(ev.event_type, NoteEventType::Other(_)) && !ev.event_time.is_nan()
            })
            .count();
        assert_eq!(events.len(), recorded, "{id}");
        for ev in &events {
            assert!(ev.hand <= 1 || ev.hand == 255, "{id}: {ev:?}");
            if matches!(ev.kind, NoteEventKind::Good | NoteEventKind::Bad) {
                assert!(ev.hand <= 1, "{id}: a cut without its saber {ev:?}");
            }
        }
        let info = bsr_engine::ext::replay_info(
            &level,
            &replay.custom_data,
            0.0,
            &replay.info.modifiers,
            [[1.0; 4]; 2],
            false,
        );
        assert!(
            !info.bpm.is_empty() && info.last_note_time > 0.0 && info.note_jump_duration > 0.0,
            "{id}: {:?} {} {}",
            info.bpm,
            info.last_note_time,
            info.note_jump_duration
        );
        replays += 1;
        events_seen += events.len();
        if level.unmatched_events > 0 {
            continue;
        }
        let scoring = Scoring::new(&level, &replay);
        let mut ours: Vec<(u32, u32)> = events
            .iter()
            .filter(|ev| ev.kind == NoteEventKind::Good && ev.scored)
            .map(|ev| (ev.song_time.to_bits(), ev.total))
            .collect();
        ours.sort_unstable();
        let mut taken = 0;
        for n in &scoring.notes {
            let ev = &level.replay.events[n.event as usize];
            if ev.event_type != NoteEventType::Good {
                continue;
            }
            let key = (ev.event_time.to_bits(), n.cut_score as u32);
            assert!(
                ours.binary_search(&key).is_ok(),
                "{id}: the scoring's cut {key:?} isn't an event"
            );
            taken += 1;
        }
        assert!(
            taken > 0 && taken <= ours.len(),
            "{id}: {taken} of {}",
            ours.len()
        );
        let last = *level.replay.times.last().unwrap();
        let state = scoring.at(last);
        let misses = events
            .iter()
            .filter(|ev| {
                ev.song_time <= last
                    && ev.scored
                    && (matches!(ev.kind, NoteEventKind::Bad | NoteEventKind::Bomb)
                        || (ev.kind == NoteEventKind::Miss && ev.hand != 255))
            })
            .count();
        let game = bsr_engine::ext::game_state(&state, &replay.walls);
        assert_eq!(
            game.misses as usize,
            misses,
            "{id}: mistakes {} walls {}",
            state.mistakes,
            replay.walls.len()
        );
        assert_eq!(
            (game.combo, game.multiplier),
            (state.combo as u32, state.multiplier as u32)
        );
        scored += 1;
    }
    eprintln!("{replays} replays, {events_seen} note events; scores and misses checked on {scored} (no unmatched event)");
}

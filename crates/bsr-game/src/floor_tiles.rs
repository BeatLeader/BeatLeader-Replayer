//! gaga's Ice floor-light streaks (LadyGaga.dll Ice: FloorLightStreakTileEffect, FloorLightTilesGrid, FloorLightTile).
//!
//! - Every good or bad cut -> FloorLightStreakTileEffect.SpawnEffect(lineIndex, ColorForType(colorType)): row 0 lights
//!   at once, then one row further every _stayOnTileDuration of song time (ManualUpdate subtracts the frame's song time
//!   delta from a float remainder, adding the stay back each time it drops below 0) up to the grid's row count.
//! - Each highlight is a fresh tile: a ColorTween clear -> color over 0.1 s, then (restarted on the first frame whose
//!   float progress reaches 1, at that frame's song time) color -> clear over 0.4 s, linear.
//! - BeatLeader's replayer delivers the cut in the frame after the first frame at or past its queue time, before the
//!   song time advances: row 0 starts at the previous frame's song time; the first ManualUpdate runs in the delivery
//!   frame.
//!
//! Seek-pure: each cut's per-row start / fade-out times are fixed at setup from the frame timeline.

use bsr_format::beatmap::ColorType;
use bsr_format::bsor::NoteEventType;

use crate::level::Level;

/// FloorLightStreakTileEffect.HighlightTile(x, y, 0.1f, 0.4f, color).
pub const FADE_IN: f32 = 0.1;
pub const FADE_OUT: f32 = 0.4;
/// BeatmapObjectSpawnController.noteLinesCount: the grid's columns.
pub const NOTE_LINES: i32 = 4;

/// The environment's grid (the exporter's `floorLightTiles`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloorTileParams {
    pub rows: u32,
    pub tile_width: f32,
    pub tile_height: f32,
    pub stay_on_tile: f32,
}

#[derive(Clone, Debug)]
struct Streak {
    line: u32,
    color: ColorType,
    /// Per row: the song times its fade-in and fade-out start.
    start: Vec<f32>,
    out: Vec<f32>,
    /// When the last row is dark.
    end: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileState {
    pub line: u32,
    pub row: u32,
    pub color: ColorType,
    /// The tween's progress: the tile's color = ColorForType · k with alpha k.
    pub k: f32,
}

#[derive(Clone, Copy, Debug)]
struct Cut {
    queue_time: f32,
    line: u32,
    color: ColorType,
}

/// Every cut's streak, evaluated at any song time.
#[derive(Clone, Debug, Default)]
pub struct FloorTiles {
    cuts: Vec<Cut>,
    /// The frames the game ran at.
    frames: Vec<f32>,
    streaks: Vec<Streak>,
    params: Option<FloorTileParams>,
    /// The longest streak (the evaluation window).
    span: f32,
}

impl FloorTiles {
    /// The cuts of `level` on the frames the game ran at (`clock`, else the replay's); the streaks are scheduled once
    /// the environment's grid is known ([`FloorTiles::set_params`]).
    pub fn new(level: &Level, clock: Option<&[f32]>) -> FloorTiles {
        let frames = clock.unwrap_or(&level.replay.times).to_vec();
        let mut cuts = Vec::new();
        for (e, ev) in level.replay.events.iter().enumerate() {
            if !matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad) {
                continue;
            }
            let Some(n) = level.event_note(e).map(|i| &level.notes[i as usize]) else { continue };
            // ColorForType(None) is black (nothing drawn); a line outside the grid throws in the game (_grid[x])
            if n.color == ColorType::None || n.line_index < 0 || n.line_index >= NOTE_LINES {
                continue;
            }
            cuts.push(Cut { queue_time: ev.queue_time, line: n.line_index as u32, color: n.color });
        }
        FloorTiles { cuts, frames, ..Default::default() }
    }

    /// The environment's grid (None: nothing drawn): schedules every cut's rows.
    pub fn set_params(&mut self, params: Option<FloorTileParams>) {
        self.params = params;
        self.streaks.clear();
        self.span = 0.0;
        let Some(params) = params.filter(|p| p.rows > 0) else { return };
        let frames = &self.frames;
        let rows = params.rows as usize;
        let stay = params.stay_on_tile;
        let mut streaks = Vec::with_capacity(self.cuts.len());
        for cut in &self.cuts {
            let mut start = Vec::with_capacity(rows);
            // the replayer's delivery on these frames
            let k = frames.partition_point(|&x| x < cut.queue_time);
            if k > 0 && k < frames.len() {
                let index = (k + 1).min(frames.len() - 1);
                // row 0 at the song time the delivering tick reads (the frame before)
                start.push(frames[index - 1]);
                let mut rem = stay;
                let mut j = index;
                while j < frames.len() && start.len() < rows {
                    rem -= frames[j] - frames[j - 1];
                    while rem < 0.0 && start.len() < rows {
                        rem += stay;
                        start.push(frames[j]);
                    }
                    j += 1;
                }
            }
            while start.len() < rows {
                let t = start.last().map_or(cut.queue_time, |&s| s + stay);
                start.push(t);
            }
            // the fade-out restarts on the first frame whose float progress (songTime - start) / duration reaches 1
            let out: Vec<f32> = start
                .iter()
                .map(|&s| {
                    let m = frames.partition_point(|&x| x < s);
                    frames[m..].iter().copied().find(|&f| (f - s) / FADE_IN >= 1.0).unwrap_or(s + FADE_IN)
                })
                .collect();
            let end = out.last().map_or(cut.queue_time, |&o| o + FADE_OUT);
            streaks.push(Streak { line: cut.line, color: cut.color, start, out, end });
        }
        streaks.sort_by(|a, b| a.start[0].total_cmp(&b.start[0]));
        self.span = streaks.iter().map(|s| s.end - s.start[0]).fold(0.0, f32::max);
        self.streaks = streaks;
    }

    pub fn params(&self) -> Option<FloorTileParams> {
        self.params
    }

    pub fn frame(&self, now: f32, out: &mut Vec<TileState>) {
        out.clear();
        let lo = self.streaks.partition_point(|s| s.start[0] < now - self.span);
        for s in &self.streaks[lo..] {
            if s.start[0] > now {
                break;
            }
            if s.end <= now {
                continue;
            }
            for (y, (&st, &o)) in s.start.iter().zip(&s.out).enumerate() {
                if st > now {
                    break;
                }
                let k = if now < o { ((now - st) / FADE_IN).min(1.0) } else { 1.0 - (now - o) / FADE_OUT };
                if k > 0.0 {
                    out.push(TileState { line: s.line, row: y as u32, color: s.color, k });
                }
            }
        }
    }
}

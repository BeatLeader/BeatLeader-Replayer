use crate::hooks::Clock;
use crate::session::Session;
use crate::Player;
use bsr_engine::song_view::{
    BeatMark, BookmarkMark, ChannelIcon, Layer, SongLine, SongViewFrame, SpectrogramStyle,
};
use bsr_format::BpmTimeline;
use bsr_game::song_view::{layout, Rotations};
use bsr_timing::{DetailBuilder, DETAIL_BINS, DETAIL_RATE};
use serde_json::json;

/// Half the four lanes' width.
const LANES: f32 = 1.2;
const LANE_WIDTH: f32 = 0.6;
const GAP: f32 = 0.65;
const NUMBERS_GAP: f32 = 0.15;
const NUMBERS_X: f32 = LANES + 0.12;
const SPECTROGRAM_WIDTH: f32 = 1.8;
const SPECTROGRAM_HEIGHT: f32 = 0.6;
const EDITOR_FLOOR_Y: f32 = 0.55;
const EDITOR_EXTRA_PAST_BEATS: f32 = 1.0;
const EDITOR_EXTRA_FUTURE_BEATS: f32 = 3.0;
const CHANNEL_WIDTH: f32 = 0.3;
/// The icons stand this part of the way to the window's far end (at now: beside the player).
const ICONS_LEAD: f32 = 0.25;
const CHANNEL_GAP: f32 = 0.06;
/// Over the floor, under the spectrogram's quiet parts.
const LINE_Y: f32 = 0.012;
/// Lines per beat.
const VIEWER_DIVISIONS: u32 = 4;
const MAX_DIVISIONS: u32 = 64;
const BEATS_PER_BAR: u32 = 4;
/// Gimmick maps' tempos (thousands of BPM) would want millions.
const MAX_GRID_LINES: u32 = 1 << 18;
/// Times past every window: a rail's ends.
const ALWAYS: f32 = 1e9;
const SPECTROGRAM_BUDGET_MS: f64 = 4.0;
const WAVEFORM_RATE: f32 = 400.0;
/// A grid line beside the lanes, over the strips.
const SIDE_ALPHA: f32 = 0.4;
const BAR_WIDTH: f32 = 0.11;
const BEAT_WIDTH: f32 = 0.05;
const SUB_WIDTH: f32 = 0.024;
const RAIL_WIDTH: f32 = 0.025;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SongViewSwitches {
    pub grid: bool,
    pub spectrogram: bool,
    pub channels: bool,
    /// Lines per beat (the editor's snap).
    pub divisions: u32,
    /// The spectrogram as a height field, else flat.
    pub relief: bool,
    /// Show the audio waveform in place of the spectrogram.
    pub waveform: bool,
}

impl SongViewSwitches {
    fn any(&self) -> bool {
        self.grid || self.spectrogram || self.channels
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundChannel {
    /// sRGB 0..1.
    pub color: [f32; 3],
    /// Song seconds, ascending.
    pub times: Vec<f32>,
    /// 0..1.
    pub strengths: Vec<f32>,
    /// Atlas pixels: x, y, width, height.
    pub icon: Option<[f32; 4]>,
}

/// The song's (pcm serial, length) or the given source's serial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Song(u64, usize),
    Given(u64),
}

#[derive(Default)]
pub(crate) struct SongView {
    settings: SongViewSwitches,
    pub(crate) editor: Option<SongViewSwitches>,
    /// Mono samples and their rate in place of the song's.
    given: Option<(Vec<f32>, u32)>,
    given_serial: u64,
    /// The spectrogram in the engine and its builder until done.
    built: Option<(Source, Option<Box<DetailBuilder>>)>,
    /// The waveform source uploaded to the engine.
    built_waveform: Option<Source>,
    channels: Vec<SoundChannel>,
    channels_dirty: bool,
    /// Divisions and last second; None for a new session's.
    grid: Option<(u32, i64)>,
    rails: Option<(bool, usize)>,
    pub(crate) pcm_serial: u64,
    pub(crate) last_span: [f32; 2],
}

impl SongView {
    fn switches(&self) -> SongViewSwitches {
        self.editor.unwrap_or(SongViewSwitches {
            divisions: VIEWER_DIVISIONS,
            ..self.settings
        })
    }
}

fn lane_rails(out: &mut Vec<SongLine>) {
    for k in 0..=4 {
        out.push(SongLine {
            t0: -ALWAYS,
            t1: ALWAYS,
            x0: -LANES + k as f32 * LANE_WIDTH,
            x1: -LANES + k as f32 * LANE_WIDTH,
            color: [0.8, 0.85, 1.0, 0.22],
            width: RAIL_WIDTH,
            y: LINE_Y,
            ..Default::default()
        });
    }
}

fn column(i: usize) -> (f32, f32) {
    let x0 = LANES + GAP + i as f32 * (CHANNEL_WIDTH + CHANNEL_GAP);
    (x0, x0 + CHANNEL_WIDTH)
}

// the song's length is infinite until its audio is known
fn grid_end(last_note: f32, song_length: f32) -> f32 {
    let song_length = if song_length.is_finite() {
        song_length
    } else {
        0.0
    };
    last_note.max(song_length) + 1.0
}

/// Bars brightest and widest, sub-beats dimmest and thinnest; each fades near the next of its kind.
fn grid_lines(timeline: &BpmTimeline, divisions: u32, end: f32) -> Vec<SongLine> {
    let divisions = divisions.clamp(1, MAX_DIVISIONS);
    let last = ((timeline.time_to_beat(end).max(0.0) * divisions as f32).ceil() as u32)
        .min(MAX_GRID_LINES);
    let at = |k: u32| timeline.beat_to_time(k as f32 / divisions as f32);
    (0..=last)
        .map(|k| {
            let time = at(k);
            let (color, width, every) = if k % (divisions * BEATS_PER_BAR) == 0 {
                ([1.0, 1.0, 1.0, 0.9], BAR_WIDTH, divisions * BEATS_PER_BAR)
            } else if k % divisions == 0 {
                ([0.85, 0.9, 1.0, 0.6], BEAT_WIDTH, divisions)
            } else {
                ([0.7, 0.8, 1.0, 0.35], SUB_WIDTH, 1)
            };
            SongLine {
                t0: time,
                t1: time,
                color,
                width,
                y: LINE_Y,
                flags: SongLine::GRID,
                spacing: at(k + every) - time,
                ..Default::default()
            }
        })
        .collect()
}

fn bookmark_marks(
    beatmap: &bsr_format::Beatmap,
    timeline: &BpmTimeline,
    bpm: f32,
) -> Vec<BookmarkMark> {
    bsr_game::level::bookmarks::bookmarks(beatmap, timeline, bpm)
        .into_iter()
        .map(|b| {
            let name = if b.name.is_empty() {
                format!("Beat {:.2}", b.beat)
            } else {
                b.name
            };
            let color = b.color.map_or([0.227, 0.627, 1.0, 1.0], |[r, g, bl, a]| {
                [r as f32, g as f32, bl as f32, a as f32]
            });
            BookmarkMark {
                time: b.time as f32,
                name,
                color,
            }
        })
        .collect()
}

fn beat_marks(timeline: &BpmTimeline, end: f32) -> Vec<BeatMark> {
    let last = (timeline.time_to_beat(end).max(0.0).ceil() as u32).min(MAX_GRID_LINES);
    (0..=last)
        .map(|beat| BeatMark {
            time: timeline.beat_to_time(beat as f32),
            beat,
        })
        .collect()
}

impl Player {
    pub fn set_song_view(&mut self, grid: bool, spectrogram: bool, channels: bool, relief: bool) {
        self.song_view.settings = SongViewSwitches {
            grid,
            spectrogram,
            channels,
            divisions: VIEWER_DIVISIONS,
            relief,
            waveform: false,
        };
    }

    pub fn set_editor_song_view(&mut self, view: Option<SongViewSwitches>) {
        self.song_view.editor = view;
        let no_look = view.is_some();
        if self.view.no_note_look != no_look {
            self.view.no_note_look = no_look;
            if let Some(session) = &mut self.session {
                session.game.set_view(self.view);
            }
        }
    }

    pub fn set_song_view_source(&mut self, samples: Vec<f32>, rate: f32) {
        let sv = &mut self.song_view;
        sv.given = (!samples.is_empty() && rate > 0.0).then(|| (samples, rate.round() as u32));
        sv.given_serial += 1;
    }

    pub fn set_song_channels(&mut self, channels: Vec<SoundChannel>) {
        self.song_view.channels = channels;
        self.song_view.channels_dirty = true;
        self.song_view.rails = None;
    }

    pub fn song_view_state(&self) -> String {
        let sv = &self.song_view;
        let s = sv.switches();
        let (source, progress) = match &sv.built {
            Some((source, builder)) => (
                Some(match source {
                    Source::Song(..) => "song",
                    Source::Given(_) => "given",
                }),
                Some(builder.as_ref().map_or(1.0, |b| b.progress())),
            ),
            None => (None, None),
        };
        json!({
            "grid": s.grid, "spectrogram": s.spectrogram, "channels": s.channels, "divisions": s.divisions,
            "relief": s.relief, "waveform": s.waveform, "editor": sv.editor.is_some(), "shown": self.renderer.song_view.is_shown(),
            "source": source, "progress": progress,
            "hits": sv.channels.iter().map(|c| c.times.len()).sum::<usize>(),
        })
        .to_string()
    }

    /// After the frame's objects.
    pub(crate) fn song_view_frame(&mut self, session: &mut Session, time: f32) {
        let s = self.song_view.switches();
        if !s.any() {
            self.song_view.last_span = [-LANES, LANES];
            self.renderer.song_view.set_frame(None);
            return;
        }
        let sv = &mut self.song_view;
        let view = &mut self.renderer.song_view;
        let level = session.game.level();
        // a new session: a new map
        let rotations = match &mut session.song_view {
            Some(r) => r,
            none => {
                sv.grid = None;
                none.insert(Rotations::new(level))
            }
        };
        if s.grid {
            let end = grid_end(
                level.notes.last().map_or(0.0, |n| n.time),
                session.song_length,
            );
            let key = (s.divisions, end.ceil() as i64);
            if sv.grid != Some(key) {
                view.set_lines(Layer::Grid, grid_lines(&level.timeline, s.divisions, end));
                view.set_beats(beat_marks(&level.timeline, end));
                view.set_bookmarks(bookmark_marks(
                    &session.map.beatmap,
                    &level.timeline,
                    session.map.info.beats_per_minute,
                ));
                sv.grid = Some(key);
            }
        }
        let shown_channels = if s.channels { sv.channels.len() } else { 0 };
        if std::mem::take(&mut sv.channels_dirty) {
            let mut lines = Vec::new();
            for (i, c) in sv.channels.iter().enumerate() {
                let (x0, x1) = column(i);
                for (&t, &strength) in c.times.iter().zip(&c.strengths) {
                    let strength = strength.clamp(0.0, 1.0);
                    lines.push(SongLine {
                        t0: t,
                        t1: t,
                        x0,
                        x1,
                        color: [c.color[0], c.color[1], c.color[2], 0.45 + 0.55 * strength],
                        width: 0.03 + 0.04 * strength,
                        y: LINE_Y + 0.002,
                        ..Default::default()
                    });
                }
            }
            view.set_lines(Layer::Channels, lines);
            view.set_channel_icons(
                sv.channels
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let (x0, x1) = column(i);
                        ChannelIcon {
                            x: [x0, x1],
                            color: c.color,
                            rect: c.icon.unwrap_or_default(),
                        }
                    })
                    .collect(),
            );
        }
        let rails_key = (s.grid, shown_channels);
        if sv.rails != Some(rails_key) {
            let mut rails = Vec::new();
            if s.grid {
                lane_rails(&mut rails);
            }
            for (i, c) in sv.channels.iter().enumerate().take(shown_channels) {
                let (x0, x1) = column(i);
                for x in [x0, x1] {
                    rails.push(SongLine {
                        t0: -ALWAYS,
                        t1: ALWAYS,
                        x0: x,
                        x1: x,
                        color: [c.color[0], c.color[1], c.color[2], 0.3],
                        width: RAIL_WIDTH,
                        y: LINE_Y,
                        ..Default::default()
                    });
                }
            }
            view.set_lines(Layer::Rails, rails);
            sv.rails = Some(rails_key);
        }
        let in_editor = self.song_view.editor.is_some();
        let (extra_past, extra_future) = if in_editor {
            (EDITOR_EXTRA_PAST_BEATS, EDITOR_EXTRA_FUTURE_BEATS)
        } else {
            (0.0, 0.0)
        };
        let knots = layout(
            level,
            rotations,
            time,
            self.editor.track.as_ref(),
            extra_past,
            extra_future,
        )
        .knots;
        let Some((first, last)) = knots.first().zip(knots.last()) else {
            self.renderer.song_view.set_frame(None);
            return;
        };
        if s.spectrogram {
            if s.waveform {
                self.song_view_waveform();
            } else {
                self.song_view_spectrogram(first.time);
            }
        }
        let length = (last.z - first.z).abs();
        let turns = knots.windows(2).any(|w| w[0].yaw != w[1].yaw);
        let spectrogram = if !s.spectrogram {
            None
        } else if s.waveform {
            self.renderer
                .song_view
                .has_waveform()
                .then_some(SpectrogramStyle::Waveform)
        } else {
            self.renderer
                .song_view
                .has_spectrogram()
                .then_some(if s.relief {
                    SpectrogramStyle::Relief
                } else {
                    SpectrogramStyle::Flat
                })
        };
        let channels = shown_channels > 0;
        let icons_at = channels.then_some(time + ICONS_LEAD * (last.time - time).max(0.0));
        let spectrogram_x = [
            -(LANES + NUMBERS_GAP + SPECTROGRAM_WIDTH),
            -(LANES + NUMBERS_GAP),
        ];
        let left = if spectrogram.is_some() {
            spectrogram_x[0]
        } else {
            -LANES
        };
        let right = if channels {
            column(shown_channels - 1).1
        } else {
            LANES
        };
        self.song_view.last_span = [left, right];
        let frame = SongViewFrame {
            layers: [s.grid, channels, (s.grid || channels) && !turns],
            spectrogram,
            grid_x: [left, right],
            lanes: LANES,
            side_alpha: SIDE_ALPHA,
            fade: [0.5, (0.2 * length).min(4.0)],
            spectrogram_x,
            spectrogram_height: SPECTROGRAM_HEIGHT,
            spectrogram_tilt: 0.0,
            numbers_x: s.grid.then_some(NUMBERS_X),
            icons_at,
            floor_y: if in_editor { EDITOR_FLOOR_Y } else { 0.0 },
            knots,
        };
        self.renderer.song_view.set_frame(Some(frame));
    }

    /// The given source's, else the song's once its samples are in; from the window's start on.
    fn song_view_spectrogram(&mut self, near: f32) {
        let sv = &mut self.song_view;
        let (pcm, rate, source) = match &sv.given {
            Some((pcm, rate)) => (pcm.as_slice(), *rate, Source::Given(sv.given_serial)),
            None => {
                let Some((pcm, rate)) = self.spectrogram.whole_pcm() else {
                    if matches!(sv.built, Some((Source::Given(_), _))) {
                        self.renderer.song_view.begin_spectrogram(None);
                        sv.built = None;
                    }
                    return;
                };
                (
                    pcm,
                    rate.round() as u32,
                    Source::Song(sv.pcm_serial, pcm.len()),
                )
            }
        };
        let view = &mut self.renderer.song_view;
        if sv.built.as_ref().is_none_or(|(s, _)| *s != source) {
            let builder = DetailBuilder::new(pcm.len(), rate);
            view.begin_spectrogram(Some((
                DETAIL_BINS as u32,
                builder.frames() as u32,
                DETAIL_RATE as f32,
            )));
            sv.built = Some((source, Some(Box::new(builder))));
        }
        let Some((_, slot @ Some(_))) = &mut sv.built else {
            return;
        };
        let clock = Clock::new();
        let near = (near as f64 * DETAIL_RATE).max(0.0) as usize;
        let done = slot.as_mut().unwrap().step(
            pcm,
            near,
            &mut || clock.elapsed() < SPECTROGRAM_BUDGET_MS,
            &mut |first, data| view.write_spectrogram(first as u32, data),
        );
        if done {
            *slot = None;
        }
    }

    fn song_view_waveform(&mut self) {
        let sv = &mut self.song_view;
        let (pcm, rate, source) = match &sv.given {
            Some((pcm, rate)) => (pcm.as_slice(), *rate as f64, Source::Given(sv.given_serial)),
            None => {
                let Some((pcm, rate)) = self.spectrogram.whole_pcm() else {
                    if matches!(sv.built_waveform, Some(Source::Given(_))) {
                        self.renderer.song_view.set_waveform(None);
                        sv.built_waveform = None;
                    }
                    return;
                };
                (pcm, rate as f64, Source::Song(sv.pcm_serial, pcm.len()))
            }
        };
        if sv.built_waveform == Some(source) {
            return;
        }
        if pcm.is_empty() || rate <= 0.0 {
            self.renderer.song_view.set_waveform(None);
            sv.built_waveform = Some(source);
            return;
        }
        let per = rate / WAVEFORM_RATE as f64;
        let count = (pcm.len() as f64 / per).ceil() as usize;
        let mut peaks = Vec::with_capacity(count);
        for p in 0..count {
            let start = (p as f64 * per) as usize;
            let end = (((p + 1) as f64 * per) as usize).min(pcm.len());
            let mut max = 0.0f32;
            for &sample in &pcm[start..end] {
                let a = sample.abs();
                if a > max {
                    max = a;
                }
            }
            peaks.push((max.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        self.renderer
            .song_view
            .set_waveform(Some((WAVEFORM_RATE, &peaks)));
        sv.built_waveform = Some(source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_ends_with_the_map_while_the_song_length_is_unknown() {
        assert_eq!(grid_end(10.0, f32::INFINITY), 11.0);
        assert_eq!(grid_end(10.0, 100.0), 101.0);
        assert_eq!(grid_end(10.0, 5.0), 11.0);
    }

    #[test]
    fn grid_lines_space_by_their_kind() {
        let timeline = BpmTimeline {
            start_bpm: 120.0,
            regions: Vec::new(),
        };
        let lines = grid_lines(&timeline, 4, 4.0);
        // 0.5 s a beat
        let spacing = |k: usize| lines[k].spacing;
        assert!((spacing(0) - 2.0).abs() < 1e-5, "a bar: {}", spacing(0));
        assert!((spacing(4) - 0.5).abs() < 1e-5, "a beat: {}", spacing(4));
        assert!(
            (spacing(1) - 0.125).abs() < 1e-5,
            "a sub-beat: {}",
            spacing(1)
        );
        assert_eq!(lines[0].width, BAR_WIDTH);
        assert_eq!(lines[4].width, BEAT_WIDTH);
        assert_eq!(lines[1].width, SUB_WIDTH);
        let marks = beat_marks(&timeline, 4.0);
        assert_eq!(marks.len(), 9);
        assert_eq!(marks[3], BeatMark { time: 1.5, beat: 3 });
    }
}

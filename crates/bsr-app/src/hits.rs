//! Hit sound scheduling (web/hitsounds.js) with the mixer as its AudioContext: each sound starts at the context time
//! the song clock maps its song time to, planned LOOKAHEAD ahead. The page polls every 10 ms; the app plans once per
//! frame (the lookahead covers a frame).

use std::sync::Arc;

use bsr_shell::hitplan::{
    self, Choice, PlannedSound, BAD_GAIN, GAME_GAIN, HIT, REAL_LEAD, REAL_WINDOW, RESULT_BAD,
    RESULT_MISS, STATIC_WINDOW, STRIDE, SWAP_LATENCY,
};

use crate::audio::mixer::{Clip, Cmd, Hit};
use crate::audio::Audio;

const LOOKAHEAD: f64 = 0.3;
const MOVE_TOLERANCE: f64 = 0.0002;
const MIN_AHEAD: f64 = 0.015;

/// In hitplan::SOUNDS's order.
const SOUND_FILES: [&[u8]; 7] = [
    include_bytes!("../../../web/assets/sounds/defaulthitsound.ogg"),
    include_bytes!("../../../web/assets/sounds/attack-snap.ogg"),
    include_bytes!("../../../web/assets/sounds/ios-keyboard-click.ogg"),
    include_bytes!("../../../web/assets/sounds/phonk-cowbell.ogg"),
    include_bytes!("../../../web/assets/sounds/quiet-hihat.ogg"),
    include_bytes!("../../../web/assets/sounds/tick.ogg"),
    include_bytes!("../../../web/assets/sounds/tongue-click.ogg"),
];

/// b"BSSFX1\0\0", u32 header length, the JSON header, int16 samples.
pub struct GameClips {
    pub long: Vec<Arc<Clip>>,
    pub short: Vec<Arc<Clip>>,
    pub bad: Vec<Arc<Clip>>,
}

pub fn parse_game_clips(bytes: &[u8]) -> Result<GameClips, String> {
    if bytes.len() < 12 || &bytes[..6] != b"BSSFX1" {
        return Err("not a game clips file".into());
    }
    let n = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let header: serde_json::Value =
        serde_json::from_slice(&bytes[12..12 + n]).map_err(|e| e.to_string())?;
    let base = 12 + n;
    let rate = header["rate"].as_f64().unwrap_or(44100.0);
    let mut sets = GameClips {
        long: Vec::new(),
        short: Vec::new(),
        bad: Vec::new(),
    };
    for c in header["clips"].as_array().ok_or("no clips")? {
        let samples = c["samples"].as_u64().unwrap_or(0) as usize;
        let offset = base + c["offset"].as_u64().unwrap_or(0) as usize;
        let mut pcm = Vec::with_capacity(samples * 2);
        for k in 0..samples {
            let s = i16::from_le_bytes(
                bytes[offset + 2 * k..offset + 2 * k + 2]
                    .try_into()
                    .unwrap(),
            ) as f32
                / 32768.0;
            pcm.push(s);
            pcm.push(s);
        }
        let clip = Arc::new(Clip { rate, pcm });
        match c["set"].as_str() {
            Some("long") => sets.long.push(clip),
            Some("short") => sets.short.push(clip),
            _ => sets.bad.push(clip),
        }
    }
    Ok(sets)
}

struct Pending {
    i: usize,
    t: f64,
    h: f64,
    when: f64,
    ids: Vec<u64>,
}

pub struct Inputs<'a> {
    pub sound_delay: f64,
    /// realHitsounds
    pub real: bool,
    /// badCutSound 'game'
    pub bad_game: bool,
    /// Called only when the times are refreshed.
    pub cut_sounds: &'a dyn Fn() -> Vec<f32>,
    pub hit_times: &'a dyn Fn() -> Vec<f32>,
    pub envelopes: &'a dyn Fn() -> Vec<f32>,
}

pub struct HitSounds {
    pub choice: Choice,
    buffer: Option<Arc<Clip>>,
    hit: f64,
    level: f64,
    pub game: Option<GameClips>,
    times: Option<Vec<f32>>,
    sounds: Option<Vec<PlannedSound>>,
    envs: Vec<Option<(Vec<f32>, Vec<f32>)>>,
    real_clips: Option<Vec<usize>>,
    real: bool,
    next: usize,
    pending: Vec<Pending>,
    done: f64,
    under: Option<String>,
    voice: Option<u64>,
    seek_reset: bool,
    next_id: u64,
    /// [i, h, when, ctxNow, late] per started sound.
    pub log: Vec<[f64; 5]>,
}

impl Default for HitSounds {
    fn default() -> HitSounds {
        HitSounds::new()
    }
}

impl HitSounds {
    pub fn new() -> HitSounds {
        HitSounds {
            choice: Choice::Bundled(0),
            buffer: None,
            hit: hitplan::SOUNDS[0].hit,
            level: 1.0,
            game: None,
            times: None,
            sounds: None,
            envs: Vec::new(),
            real_clips: None,
            real: false,
            next: 0,
            pending: Vec::new(),
            done: f64::NEG_INFINITY,
            under: None,
            voice: None,
            seek_reset: true,
            next_id: 1,
            log: Vec::new(),
        }
    }

    /// `custom`: the uploaded sound (a custom choice without one plays nothing).
    pub fn set_choice(&mut self, choice: Choice, custom: Option<&[u8]>) -> Result<(), String> {
        let (buffer, hit, level) = match choice {
            Choice::Bundled(i) => (
                Some(Arc::new(crate::audio::decode_clip(SOUND_FILES[i])?)),
                hitplan::SOUNDS[i].hit,
                10f64.powf(hitplan::SOUNDS[i].db / 20.0),
            ),
            Choice::Game => (None, HIT, GAME_GAIN),
            Choice::Custom => (
                custom
                    .map(crate::audio::decode_clip)
                    .transpose()?
                    .map(Arc::new),
                HIT,
                1.0,
            ),
        };
        self.choice = choice;
        self.buffer = buffer;
        self.hit = hit;
        self.level = level;
        Ok(())
    }

    /// Note times, or the deliveries with realHitsounds.
    pub fn times(&self) -> &[f32] {
        self.times.as_deref().unwrap_or(&[])
    }

    /// Empty with realHitsounds.
    pub fn pitches(&self) -> Vec<f64> {
        self.sounds
            .as_ref()
            .map_or_else(Vec::new, |s| s.iter().map(|x| x.pitch).collect())
    }

    pub fn reset(&mut self, audio: &mut Audio) {
        self.cancel(audio);
        self.times = None;
        self.sounds = None;
        self.real_clips = None;
        self.next = 0;
        self.done = f64::NEG_INFINITY;
        self.seek_reset = true;
    }

    /// After a seek or restart: the notes passed before it stay silent.
    pub fn resync(&mut self) {
        self.seek_reset = true;
    }

    fn hit_point(&self) -> f64 {
        if self.choice == Choice::Game {
            HIT
        } else {
            self.hit
        }
    }

    fn ready(&self, bad_game: bool) -> bool {
        if (self.choice == Choice::Game || bad_game) && self.game.is_none() {
            return false;
        }
        self.choice == Choice::Game || self.buffer.is_some()
    }

    pub fn refresh_times(&mut self, audio: &mut Audio, inputs: &Inputs) {
        let changed = inputs.real != self.real || self.times.is_none();
        self.real = inputs.real;
        let game = self.choice == Choice::Game;
        if self.real {
            let times = (inputs.hit_times)();
            self.real_clips = Some(hitplan::plan_real_clips(&times));
            self.times = Some(times);
            self.sounds = None;
        } else {
            let c = (inputs.cut_sounds)();
            let sounds = hitplan::plan_static(&c, game, inputs.bad_game);
            let n = c.len() / STRIDE;
            self.envs = vec![None; n];
            if game {
                let e = (inputs.envelopes)();
                let mut at = 0usize;
                for i in 0..n {
                    if at >= e.len() {
                        break;
                    }
                    let m = e[at] as usize;
                    at += 1;
                    if m > 0 && at + 2 * m <= e.len() {
                        let t = (0..m).map(|k| e[at + 2 * k]).collect();
                        let v = (0..m).map(|k| e[at + 2 * k + 1]).collect();
                        self.envs[i] = Some((t, v));
                    }
                    at += 2 * m;
                }
            }
            self.times = Some(sounds.iter().map(|s| s.time).collect());
            self.sounds = Some(sounds);
            self.real_clips = None;
        }
        self.replan(audio);
        if changed {
            self.resync();
        }
    }

    fn sound_time(&self, i: usize, speed: f64, sound_delay: f64) -> f64 {
        let t = self.times.as_ref().unwrap()[i] as f64;
        if self.real {
            t - sound_delay
        } else {
            t - (self.hit_point() / self.sounds.as_ref().unwrap()[i].pitch) * speed
        }
    }

    fn first_after(&self, t: f64, after: bool) -> usize {
        let times = self.times.as_ref().unwrap();
        times.partition_point(|&x| if after { x as f64 <= t } else { (x as f64) < t })
    }

    fn cancel(&mut self, audio: &mut Audio) {
        let now = audio.ctx();
        let mut from: Option<usize> = None;
        let mut stop = Vec::new();
        for p in self.pending.drain(..) {
            if p.when > now + MIN_AHEAD {
                stop.extend(p.ids);
                from = Some(from.map_or(p.i, |f| f.min(p.i)));
            } else {
                self.done = self.done.max(p.t);
            }
        }
        if !stop.is_empty() {
            audio.send(Cmd::Cancel(stop));
        }
        if let Some(f) = from {
            self.next = self.next.min(f);
        }
    }

    fn replan(&mut self, audio: &mut Audio) {
        self.cancel(audio);
        if self.times.is_none() {
            return;
        }
        if self.done.is_finite() {
            self.next = self.first_after(self.done, true);
        } else {
            self.seek_reset = true;
        }
    }

    /// Starts the sounds due within the lookahead.
    pub fn plan(&mut self, audio: &mut Audio, playing: bool, inputs: &Inputs) {
        if self.times.is_none() || !self.ready(inputs.bad_game) {
            return;
        }
        if !playing || !audio.clock.playing {
            if !self.pending.is_empty() {
                self.cancel(audio);
            }
            self.under = None;
            return;
        }
        let now = audio.current_time();
        let speed = audio.clock.speed;
        let ctx_now = audio.ctx();
        let window = if self.real {
            REAL_WINDOW
        } else {
            STATIC_WINDOW * speed
        };
        let mut skip_passed = false;
        if self.seek_reset {
            self.seek_reset = false;
            self.cancel(audio);
            let from = if self.real {
                now + inputs.sound_delay
            } else {
                now - window + (self.hit_point() / hitplan::PITCH_MAX) * speed
            };
            self.next = self.first_after(from, false);
            self.done = f64::NEG_INFINITY;
            skip_passed = true;
        }
        let under = format!(
            "{speed}|{}",
            if self.real { inputs.sound_delay } else { 0.0 }
        );
        let voice = audio.clock.voice().map(|_| audio.clock.voice_serial);
        if self.under.as_deref() != Some(under.as_str()) || voice != self.voice {
            self.under = Some(under);
            self.voice = voice;
            self.replan(audio);
        }
        // Reschedule the planned sounds the clock moved.
        let mut keep = Vec::new();
        let mut stop = Vec::new();
        for p in std::mem::take(&mut self.pending) {
            if p.when <= ctx_now + MIN_AHEAD {
                self.done = self.done.max(p.t);
                continue;
            }
            match audio.clock.context_time_at(p.h) {
                Some(w) if (w - p.when).abs() <= MOVE_TOLERANCE => keep.push(p),
                _ => {
                    self.next = self.next.min(p.i);
                    stop.extend(p.ids);
                }
            }
        }
        if !stop.is_empty() {
            audio.send(Cmd::Cancel(stop));
        }
        self.pending = keep;
        let horizon = ctx_now + LOOKAHEAD;
        let n = self.times.as_ref().unwrap().len();
        let mut i = self.next;
        while i < n {
            if self.pending.iter().any(|p| p.i == i) {
                self.next = i + 1;
                i += 1;
                continue;
            }
            let h = self.sound_time(i, speed, inputs.sound_delay);
            let Some(when) = audio.clock.context_time_at(h) else {
                break;
            };
            if when > horizon {
                break;
            }
            self.next = i + 1;
            if when >= ctx_now {
                self.start(audio, i, h, when, ctx_now, 0.0, inputs);
            } else {
                // Already due (a late plan, a resume, a seek).
                let late = now - h;
                if late < window {
                    self.start(audio, i, h, ctx_now, ctx_now, late, inputs);
                } else if !self.real && !skip_passed {
                    skip_passed = true;
                    self.start(audio, i, h, ctx_now, ctx_now, late, inputs);
                } else {
                    self.done = self.done.max(self.times.as_ref().unwrap()[i] as f64);
                }
            }
            i += 1;
        }
    }

    fn clip_of(&self, i: usize) -> Option<Arc<Clip>> {
        if self.choice != Choice::Game {
            return self.buffer.clone();
        }
        let game = self.game.as_ref()?;
        if self.real {
            return game.long.get(self.real_clips.as_ref()?[i]).cloned();
        }
        let s = &self.sounds.as_ref()?[i];
        let set = if s.set == hitplan::ClipSet::Short {
            &game.short
        } else {
            &game.long
        };
        set.get(s.clip?).cloned()
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        audio: &mut Audio,
        i: usize,
        h: f64,
        when: f64,
        ctx_now: f64,
        late: f64,
        inputs: &Inputs,
    ) {
        let Some(clip) = self.clip_of(i) else { return };
        let id = self.id();
        let mut ids = vec![id];
        let mut gains: Vec<(f64, f32)> = Vec::new();
        let mut curve = None;
        let mut stop_at = None;
        let mut rate = 1.0;
        let s = if self.real {
            None
        } else {
            self.sounds.as_ref().map(|v| v[i].clone())
        };
        if let Some(s) = &s {
            let game = self.choice == Choice::Game;
            let base = s.mult as f64 * self.level;
            rate = s.pitch;
            gains.push((f64::NEG_INFINITY, base as f32));
            let note_at = when + self.hit_point() / s.pitch;
            if game && self.envs.get(i).is_some_and(|e| e.is_some()) {
                // The game's before-cut volume per replay frame (one mixer update late), then a good cut's level.
                let (et, ev) = self.envs[i].clone().unwrap();
                let mut first = true;
                for k in 0..et.len() {
                    let Some(c) = audio.clock.context_time_at(et[k] as f64) else {
                        continue;
                    };
                    let v = (base * ev[k] as f64) as f32;
                    if first || c + SWAP_LATENCY <= when {
                        gains.push((ctx_now.max(when), v));
                        first = false;
                    } else {
                        gains.push((c + SWAP_LATENCY, v));
                    }
                }
                if (s.result == 1 || s.result == RESULT_BAD) && s.delivered.is_finite() {
                    if let Some(c) = audio.clock.context_time_at(s.delivered as f64) {
                        gains.push((ctx_now.max(c + SWAP_LATENCY), base as f32));
                    }
                }
            } else if s.result == RESULT_MISS {
                let length = (clip.duration() - self.hit_point()) / s.pitch;
                if length > 0.01 {
                    let values = hitplan::miss_curve(length)
                        .into_iter()
                        .map(|v| v * base as f32)
                        .collect();
                    curve = Some((note_at.max(ctx_now), length, values));
                }
            }
            if s.result == RESULT_BAD && s.delivered.is_finite() {
                if let Some(at) = audio.clock.context_time_at(s.delivered as f64) {
                    if inputs.bad_game {
                        // The hit stops and a BadCut clip starts at the sound's pitch.
                        let swap = (at + SWAP_LATENCY).max(ctx_now);
                        stop_at = Some(swap.max(when));
                        if let (Some(b), Some(game)) = (s.bad, &self.game) {
                            if let Some(bad) = game.bad.get(b).cloned() {
                                let bid = self.id();
                                ids.push(bid);
                                audio.send(Cmd::Hit(Box::new(Hit {
                                    id: bid,
                                    clip: bad,
                                    when: swap,
                                    offset: 0.0,
                                    rate: s.pitch,
                                    gains: vec![(f64::NEG_INFINITY, (BAD_GAIN * GAME_GAIN) as f32)],
                                    curve: None,
                                    stop_at: None,
                                })));
                            }
                        }
                    } else {
                        // 'none': the hit stops at the delivery.
                        stop_at = Some(at.max(when));
                    }
                }
            }
        } else {
            gains.push((f64::NEG_INFINITY, self.level as f32));
        }
        // setValueAtTime events in time order, the initial value first.
        gains.sort_by(|a, b| a.0.total_cmp(&b.0));
        // realHitsounds: the hit point lands REAL_LEAD after `when` (a hit point nearer the file's start starts later).
        let (mut at, mut offset) = (when, 0.0);
        if self.real {
            offset = self.hit_point() - REAL_LEAD;
            if offset < 0.0 {
                at = when - offset;
                offset = 0.0;
            }
        }
        audio.send(Cmd::Hit(Box::new(Hit {
            id,
            clip,
            when: at,
            offset,
            rate,
            gains,
            curve,
            stop_at,
        })));
        let t = self.times.as_ref().unwrap()[i] as f64;
        if when > ctx_now + MIN_AHEAD {
            self.pending.push(Pending { i, t, h, when, ids });
        } else {
            self.done = self.done.max(t);
        }
        self.log.push([i as f64, h, when, ctx_now, late]);
        if self.log.len() > 100_000 {
            self.log.drain(..50_000);
        }
    }
}

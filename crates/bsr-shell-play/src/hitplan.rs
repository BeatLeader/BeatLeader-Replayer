//! web/hitsounds.js's data side: the choices, their hit points and levels, the per-sound draws (pitch, the game clips'
//! and bad-cut picks), the miss fade, and when each sound starts in song time. Scheduling is the platform's.

/// NoteCutSoundEffectManager._audioSamplesBeatAlignOffset: the hit point of the game's clips (and custom sounds).
pub const HIT: f64 = 0.185;
/// NoteCutSoundEffect._goodCutVolume / _badCutVolume.
pub const BAD_GAIN: f64 = 0.9 / 0.5;
/// The game's clips over the Click's base level.
pub const GAME_GAIN: f64 = 1.0;
/// The bad-cut swap and the before-cut volume steps reach the output one mixer update after the frame.
pub const SWAP_LATENCY: f64 = 0.0105;
/// RandomObjectPicker(_badCutSoundEffectAudioClips, 0.01f): a pick within 10 ms of the last returns none.
pub const BAD_PICK_INTERVAL: f64 = 0.01;
/// NoteCutSoundEffect.Init: _pitch = Random.Range(0.9f, 1.2f).
pub const PITCH_MIN: f64 = 0.9;
pub const PITCH_MAX: f64 = 1.2;
/// The miss fade's target falls to 0 over MISS_FADE s after the note time, followed at FOLLOW_RATE per second.
pub const MISS_FADE: f64 = 0.15;
pub const FOLLOW_RATE: f64 = 4.0;
/// A passed note within this × speed of its time still sounds.
pub const STATIC_WINDOW: f64 = 0.01;
/// |timeToScore| < 0.1.
pub const REAL_WINDOW: f64 = 0.1;
/// The real mode plays the Click from 0.15 s: every sound's hit lands REAL_LEAD after the delivery.
pub const REAL_OFFSET: f64 = 0.15;
pub const REAL_LEAD: f64 = 0.17993 - REAL_OFFSET;
/// The hit sounds' level = master × their part × this.
pub const GAIN: f64 = 0.3;
/// Player.cut_sounds: [time, colour, short set, multiplier, result, delivery] per sound.
pub const STRIDE: usize = 6;
pub const RESULT_GOOD: u8 = 1;
pub const RESULT_BAD: u8 = 2;
pub const RESULT_MISS: u8 = 3;

/// A bundled sound under web/assets/sounds. `hit`: the attack (first sample above -20 dB of the peak), s into the
/// decoded file; `db`: the level that matches the Click's loudness as browsers play it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub key: &'static str,
    pub file: &'static str,
    pub hit: f64,
    pub db: f64,
}

pub const SOUNDS: [Sound; 7] = [
    Sound { key: "click", file: "defaulthitsound.ogg", hit: 0.17993, db: 0.0 },
    Sound { key: "attack-snap", file: "attack-snap.ogg", hit: 0.18002, db: 12.14 },
    Sound { key: "ios-keyboard-click", file: "ios-keyboard-click.ogg", hit: 0.18125, db: 9.59 },
    Sound { key: "phonk-cowbell", file: "phonk-cowbell.ogg", hit: 0.00009, db: 7.49 },
    Sound { key: "quiet-hihat", file: "quiet-hihat.ogg", hit: 0.18043, db: 15.59 },
    Sound { key: "tick", file: "tick.ogg", hit: 0.18007, db: 34.84 },
    Sound { key: "tongue-click", file: "tongue-click.ogg", hit: 0.17921, db: 9.41 },
];

/// The setting hitSoundChoice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Index into [`SOUNDS`].
    Bundled(usize),
    /// The game's 20 cut clips.
    Game,
    /// The uploaded sound (settings `hitSound`, base64).
    Custom,
}

impl Choice {
    /// An unknown key is the Click.
    pub fn from_setting(value: &str) -> Choice {
        match value {
            "game" => Choice::Game,
            "custom" => Choice::Custom,
            v => Choice::Bundled(SOUNDS.iter().position(|s| s.key == v).unwrap_or(0)),
        }
    }

    /// Seconds into the file.
    pub fn hit_point(self) -> f64 {
        match self {
            Choice::Bundled(i) => SOUNDS[i].hit,
            Choice::Game | Choice::Custom => HIT,
        }
    }

    /// A gain.
    pub fn level(self) -> f64 {
        match self {
            Choice::Bundled(i) => 10f64.powf(SOUNDS[i].db / 20.0),
            Choice::Game => GAME_GAIN,
            Choice::Custom => 1.0,
        }
    }
}

/// JS ToInt32, as its u32 bits.
fn to_int32(d: f64) -> u32 {
    if !d.is_finite() {
        return 0;
    }
    d.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// A seek-stable uniform draw in [0, 1) per sound from its note time and index; `salt` picks the stream.
pub fn draw(time: f32, i: usize, salt: u32) -> f64 {
    let a = to_int32(time as f64 * 1000003.0);
    let b = ((i as u32).wrapping_add(1)).wrapping_mul(0x9e37_79b1);
    let c = salt.wrapping_mul(0x85eb_ca77);
    let mut h = a ^ b ^ c;
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    (h ^ (h >> 16)) as f64 / 4_294_967_296.0
}

/// RandomObjectPicker.PickRandomObject: index Random.Range(0, n - 1) of the current order, swapped with the last, so the
/// last pick never repeats.
#[derive(Clone, Debug)]
pub struct Picker {
    order: Vec<usize>,
}

impl Picker {
    pub fn new(n: usize) -> Picker {
        Picker { order: (0..n).collect() }
    }

    pub fn pick(&mut self, u: f64) -> usize {
        let n = self.order.len();
        if n == 1 {
            return self.order[0];
        }
        let k = ((u * (n - 1) as f64).floor() as usize).min(n - 2);
        let v = self.order[k];
        self.order[k] = self.order[n - 1];
        self.order[n - 1] = v;
        v
    }
}

/// The miss fade from the note time over `duration` s, 200 points per second (at least 2): v(0) = 1, dv/dt =
/// FOLLOW_RATE · (target - v), target = max(0, 1 - t / MISS_FADE) (the per-frame Lerp's continuous form).
pub fn miss_curve(duration: f64) -> Vec<f32> {
    let n = ((duration * 200.0).ceil() as usize).max(2);
    let k = FOLLOW_RATE;
    let at_fade = 1.0 / (MISS_FADE * k) * (1.0 - (-k * MISS_FADE).exp());
    (0..n)
        .map(|j| {
            let t = (j as f64 / (n - 1) as f64) * duration;
            let v = if t <= MISS_FADE { 1.0 - t / MISS_FADE + (1.0 / (MISS_FADE * k)) * (1.0 - (-k * t).exp()) } else { at_fade * (-k * (t - MISS_FADE)).exp() };
            v as f32
        })
        .collect()
}

/// The game's clips: 10 long, 10 short (and 4 bad-cut clips).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSet {
    Long,
    Short,
}

/// One static-mode sound.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedSound {
    /// The note time: the sound's hit.
    pub time: f32,
    pub pitch: f64,
    /// 0.9 for both hands / dense notes.
    pub mult: f32,
    pub set: ClipSet,
    /// 0 none, 1 good, 2 bad, 3 miss.
    pub result: u8,
    /// BeatLeader's delivery in song time; infinite: none yet.
    pub delivered: f32,
    /// The Game choice's clip.
    pub clip: Option<usize>,
    /// The bad-cut clip (bad cut sound 'game', not within BAD_PICK_INTERVAL of the last pick).
    pub bad: Option<usize>,
}

/// The static (game) mode's plan from Player.cut_sounds. Picks are drawn in hitsounds.js's order.
pub fn plan_static(cut_sounds: &[f32], game_clips: bool, bad_game: bool) -> Vec<PlannedSound> {
    let n = cut_sounds.len() / STRIDE;
    let mut long = Picker::new(10);
    let mut short = Picker::new(10);
    let mut bad = Picker::new(4);
    let mut last_bad = f64::NEG_INFINITY;
    (0..n)
        .map(|i| {
            let c = &cut_sounds[i * STRIDE..(i + 1) * STRIDE];
            let t = c[0];
            let set = if c[2] != 0.0 { ClipSet::Short } else { ClipSet::Long };
            let mut s = PlannedSound { time: t, pitch: PITCH_MIN + (PITCH_MAX - PITCH_MIN) * draw(t, i, 0), mult: c[3], set, result: c[4] as u8, delivered: c[5], clip: None, bad: None };
            if game_clips {
                let picker = if set == ClipSet::Short { &mut short } else { &mut long };
                s.clip = Some(picker.pick(draw(t, i, 1)));
            }
            if bad_game && s.result == RESULT_BAD && s.delivered.is_finite() && s.delivered as f64 - last_bad >= BAD_PICK_INTERVAL {
                s.bad = Some(bad.pick(draw(t, i, 2)));
                last_bad = s.delivered as f64;
            }
            s
        })
        .collect()
}

/// The real mode's game clips: the long set, picked per delivery in order (`times` = hit_times(true)).
pub fn plan_real_clips(times: &[f32]) -> Vec<usize> {
    let mut picker = Picker::new(10);
    times.iter().enumerate().map(|(i, &t)| picker.pick(draw(t, i, 1))).collect()
}

/// The song time a static sound starts at so its hit, played at `pitch`, lands on the note time.
pub fn static_start(time: f32, pitch: f64, hit_point: f64, speed: f64) -> f64 {
    time as f64 - (hit_point / pitch) * speed
}

/// The delivery (scene time = music time + sound delay) in music time.
pub fn real_start(delivery: f32, sound_delay: f64) -> f64 {
    delivery as f64 - sound_delay
}

/// (extra delay, offset into the file), s: the hit lands REAL_LEAD after the start; a hit nearer the file's start than
/// that delays the sound instead.
pub fn real_offset(hit_point: f64) -> (f64, f64) {
    let offset = hit_point - REAL_LEAD;
    if offset < 0.0 { (-offset, 0.0) } else { (0.0, offset) }
}

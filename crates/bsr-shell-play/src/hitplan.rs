use bsr_shell_core::number::to_uint32;

/// Game: NoteCutSoundEffectManager._audioSamplesBeatAlignOffset.
pub const GAME_HIT_POINT: f64 = 0.185;
/// NoteCutSoundEffect._goodCutVolume / _badCutVolume.
pub const BAD_GAIN: f64 = 0.9 / 0.5;
pub const GAME_GAIN: f64 = 1.0;
/// The bad-cut swap and before-cut volume steps reach the output one mixer update late.
pub const SWAP_LATENCY: f64 = 0.0105;
/// Game RandomObjectPicker: a pick within 10 ms of the last returns none.
const BAD_PICK_INTERVAL: f64 = 0.01;
pub const PITCH_MIN: f64 = 0.9;
pub const PITCH_MAX: f64 = 1.2;
const MISS_FADE: f64 = 0.15;
const FOLLOW_RATE: f64 = 4.0;
/// A passed note within this × speed of its time still sounds.
pub const STATIC_WINDOW: f64 = 0.01;
pub const REAL_WINDOW: f64 = 0.1;
/// The real mode plays the Click from 0.15 s: every hit lands REAL_LEAD after the delivery.
const REAL_OFFSET: f64 = 0.15;
const REAL_LEAD: f64 = 0.17993 - REAL_OFFSET;
pub const GAIN: f64 = 0.3;
pub const STRIDE: usize = 6;
const MISS_CURVE_POINTS_PER_SECOND: f64 = 200.0;
const GAME_CLIPS_PER_SET: usize = 10;
const BAD_CUT_CLIPS: usize = 4;

const PITCH_DRAWS: u32 = 0;
const CLIP_DRAWS: u32 = 1;
const BAD_CLIP_DRAWS: u32 = 2;

/// `hit`: the attack (first sample above -20 dB of the peak), s; `db`: the Click's loudness as browsers play it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub key: &'static str,
    pub file: &'static str,
    pub hit: f64,
    pub db: f64,
}

pub const SOUNDS: [Sound; 7] = [
    Sound {
        key: "click",
        file: "defaulthitsound.ogg",
        hit: 0.17993,
        db: 0.0,
    },
    Sound {
        key: "attack-snap",
        file: "attack-snap.ogg",
        hit: 0.18002,
        db: 12.14,
    },
    Sound {
        key: "ios-keyboard-click",
        file: "ios-keyboard-click.ogg",
        hit: 0.18125,
        db: 9.59,
    },
    Sound {
        key: "phonk-cowbell",
        file: "phonk-cowbell.ogg",
        hit: 0.00009,
        db: 7.49,
    },
    Sound {
        key: "quiet-hihat",
        file: "quiet-hihat.ogg",
        hit: 0.18043,
        db: 15.59,
    },
    Sound {
        key: "tick",
        file: "tick.ogg",
        hit: 0.18007,
        db: 34.84,
    },
    Sound {
        key: "tongue-click",
        file: "tongue-click.ogg",
        hit: 0.17921,
        db: 9.41,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Bundled(usize),
    Game,
    Custom,
}

impl Choice {
    pub fn from_setting(value: &str) -> Choice {
        match value {
            "game" => Choice::Game,
            "custom" => Choice::Custom,
            key => Choice::Bundled(
                SOUNDS
                    .iter()
                    .position(|sound| sound.key == key)
                    .unwrap_or(0),
            ),
        }
    }

    pub fn hit_point(self) -> f64 {
        match self {
            Choice::Bundled(i) => SOUNDS[i].hit,
            Choice::Game | Choice::Custom => GAME_HIT_POINT,
        }
    }

    pub fn level(self) -> f64 {
        match self {
            Choice::Bundled(i) => 10f64.powf(SOUNDS[i].db / 20.0),
            Choice::Game => GAME_GAIN,
            Choice::Custom => 1.0,
        }
    }
}

pub fn draw(time: f32, i: usize, salt: u32) -> f64 {
    let a = to_uint32(time as f64 * 1000003.0);
    let b = ((i as u32).wrapping_add(1)).wrapping_mul(0x9e37_79b1);
    let c = salt.wrapping_mul(0x85eb_ca77);
    let mut h = a ^ b ^ c;
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    (h ^ (h >> 16)) as f64 / 4_294_967_296.0
}

/// Game RandomObjectPicker: the last pick never repeats.
#[derive(Clone, Debug)]
pub struct Picker {
    order: Vec<usize>,
}

impl Picker {
    pub fn new(count: usize) -> Picker {
        Picker {
            order: (0..count).collect(),
        }
    }

    pub fn pick(&mut self, draw: f64) -> usize {
        let count = self.order.len();
        if count == 1 {
            return self.order[0];
        }
        let index = ((draw * (count - 1) as f64).floor() as usize).min(count - 2);
        self.order.swap(index, count - 1);
        self.order[count - 1]
    }
}

/// The game's per-frame Lerp in closed form: dv/dt = FOLLOW_RATE · (target - v), target = max(0, 1 - t / MISS_FADE).
pub fn miss_curve(duration: f64) -> Vec<f32> {
    let points = ((duration * MISS_CURVE_POINTS_PER_SECOND).ceil() as usize).max(2);
    let k = FOLLOW_RATE;
    let at_fade = 1.0 / (MISS_FADE * k) * (1.0 - (-k * MISS_FADE).exp());
    (0..points)
        .map(|j| {
            let t = (j as f64 / (points - 1) as f64) * duration;
            let v = if t <= MISS_FADE {
                1.0 - t / MISS_FADE + (1.0 / (MISS_FADE * k)) * (1.0 - (-k * t).exp())
            } else {
                at_fade * (-k * (t - MISS_FADE)).exp()
            };
            v as f32
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSet {
    Long,
    Short,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutResult {
    None,
    Good,
    Bad,
    Miss,
}

impl CutResult {
    fn from_code(code: f32) -> CutResult {
        match code as u8 {
            1 => CutResult::Good,
            2 => CutResult::Bad,
            3 => CutResult::Miss,
            _ => CutResult::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedSound {
    pub time: f32,
    pub pitch: f64,
    pub multiplier: f32,
    pub set: ClipSet,
    pub result: CutResult,
    /// Infinite: not delivered yet.
    pub delivered: f32,
    pub clip: Option<usize>,
    pub bad_clip: Option<usize>,
}

pub fn plan_static(cut_sounds: &[f32], game_clips: bool, bad_game: bool) -> Vec<PlannedSound> {
    let mut long = Picker::new(GAME_CLIPS_PER_SET);
    let mut short = Picker::new(GAME_CLIPS_PER_SET);
    let mut bad = Picker::new(BAD_CUT_CLIPS);
    let mut last_bad = f64::NEG_INFINITY;
    cut_sounds
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .enumerate()
        .map(
            |(i, &[time, _colour, short_set, multiplier, result, delivered])| {
                let set = if short_set != 0.0 {
                    ClipSet::Short
                } else {
                    ClipSet::Long
                };
                let mut sound = PlannedSound {
                    time,
                    pitch: PITCH_MIN + (PITCH_MAX - PITCH_MIN) * draw(time, i, PITCH_DRAWS),
                    multiplier,
                    set,
                    result: CutResult::from_code(result),
                    delivered,
                    clip: None,
                    bad_clip: None,
                };
                if game_clips {
                    let picker = if set == ClipSet::Short {
                        &mut short
                    } else {
                        &mut long
                    };
                    sound.clip = Some(picker.pick(draw(time, i, CLIP_DRAWS)));
                }
                if bad_game
                    && sound.result == CutResult::Bad
                    && sound.delivered.is_finite()
                    && sound.delivered as f64 - last_bad >= BAD_PICK_INTERVAL
                {
                    sound.bad_clip = Some(bad.pick(draw(time, i, BAD_CLIP_DRAWS)));
                    last_bad = sound.delivered as f64;
                }
                sound
            },
        )
        .collect()
}

pub fn plan_real_clips(times: &[f32]) -> Vec<usize> {
    let mut picker = Picker::new(GAME_CLIPS_PER_SET);
    times
        .iter()
        .enumerate()
        .map(|(i, &time)| picker.pick(draw(time, i, CLIP_DRAWS)))
        .collect()
}

pub fn static_start(time: f32, pitch: f64, hit_point: f64, speed: f64) -> f64 {
    time as f64 - (hit_point / pitch) * speed
}

pub fn real_start(delivery: f32, sound_delay: f64) -> f64 {
    delivery as f64 - sound_delay
}

/// (extra delay, offset into the file).
pub fn real_offset(hit_point: f64) -> (f64, f64) {
    let offset = hit_point - REAL_LEAD;
    if offset < 0.0 {
        (-offset, 0.0)
    } else {
        (0.0, offset)
    }
}

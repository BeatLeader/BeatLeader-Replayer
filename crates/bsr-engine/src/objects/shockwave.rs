//! The note-cut ShockwaveEffect: one particle (maxParticles 1, PauseUntilReplaced).

use bsr_format::bsor::{NoteEvent, NoteEventType};
use bsr_game::objects::beat_effects::eval_curve;
use bsr_game::objects::GAMEPLAY_CORE_OFFSET;
use glam::Vec3;

use super::timeline::{is_bomb, queue_times, Timeline, LATE_CUT};

/// NoteCutEffectSpawner._shockWaveYPos (the scene's 0.2 overrides the initializer's 0.1).
const SHOCKWAVE_Y: f32 = 0.2;
/// SpawnShockwave's minimum Time.timeSinceLevelLoad since the last accepted spawn.
const MIN_SPAWN_INTERVAL: f32 = 0.06;
// ShockwavePS main module
const LIFETIME: f32 = 0.9;
const START_SIZE: f32 = 30.0;
/// The HorizontalBillboard quad's side per size.
const SIDE_PER_SIZE: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// (time, value, in slope, out slope)
const SIZE_CURVE: [[f32; 4]; 4] = [
    [0.0, 0.0, 6.058_623_3, 6.058_623_3],
    [0.258_412_27, 0.819_005_55, 0.891_467_33, 0.891_467_33],
    [0.99, 1.0, -0.011_873_987, -0.011_873_987],
    [1.0, 0.0, 0.0, 0.0],
];
/// Blend: white color keys at these u16 times, alpha keys (u16 time, alpha).
const COLOR_KEY_TIMES: [u32; 2] = [0, 65535];
const ALPHA_KEYS: [(u32, f32); 4] = [(0, 0.0), (3662, 1.0), (37008, 0.203_120_95), (65342, 0.0)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spawn {
    pub at: f32,
    /// The frame before: the song time its handler sees, where the age counts from.
    pub seen: f32,
    pub x: f32,
    pub z: f32,
    /// Its index in the BSOR note events.
    pub event: u32,
    pub bomb: bool,
}

/// Centre (Unity world), quad side, rotation about +Y (radians), vertex alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub center: Vec3,
    pub side: f32,
    pub rotation: f32,
    pub alpha: f32,
    pub event: u32,
    pub bomb: bool,
}

/// A key at every color or alpha key time, the gradient's alpha there as a byte, and 1 / (key gap).
struct OptGradient {
    t: Vec<f32>,
    alpha: Vec<i32>,
    inv: Vec<f32>,
}

fn opt_gradient() -> OptGradient {
    let mut times: Vec<u32> = COLOR_KEY_TIMES
        .iter()
        .copied()
        .chain(ALPHA_KEYS.iter().map(|k| k.0))
        .collect();
    times.sort_unstable();
    times.dedup();
    let t: Vec<f32> = times.iter().map(|&u| u as f32 / 65535.0).collect();
    let alpha = times
        .iter()
        .map(|&u| {
            let mut v = ALPHA_KEYS[ALPHA_KEYS.len() - 1].1;
            if u <= ALPHA_KEYS[0].0 {
                v = ALPHA_KEYS[0].1;
            } else {
                for i in 1..ALPHA_KEYS.len() {
                    if u <= ALPHA_KEYS[i].0 {
                        let (k0, k1) = (ALPHA_KEYS[i - 1], ALPHA_KEYS[i]);
                        v = k0.1 + (k1.1 - k0.1) * (u - k0.0) as f32 / (k1.0 - k0.0) as f32;
                        break;
                    }
                }
            }
            (v.clamp(0.0, 1.0) * 255.0 + 0.5).trunc() as i32
        })
        .collect();
    let inv = (0..t.len())
        .map(|i| if i > 0 { 1.0 / (t[i] - t[i - 1]) } else { 0.0 })
        .collect();
    OptGradient { t, alpha, inv }
}

/// OptimizedGradient::Evaluate<Blend> in 8-bit fixed point.
fn eval_alpha(g: &OptGradient, t: f32) -> f32 {
    let mut i = 1;
    while i < g.t.len() - 1 && t >= g.t[i] {
        i += 1;
    }
    let f = ((t - g.t[i - 1]) * g.inv[i]).clamp(0.0, 1.0);
    let w = (f * 255.0).trunc() as i32;
    ((g.alpha[i - 1] + (((g.alpha[i] - g.alpha[i - 1]) * w + 128) >> 8)) & 255) as f32 / 255.0
}

/// A stand-in in [0, 1) for a spawn's startRotation draw.
fn spawn_random(i: u32) -> f32 {
    let mut h = i.wrapping_add(0x9e37_79b9).wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h as f32 / 4_294_967_296.0
}

pub struct Shockwaves {
    spawns: Vec<Spawn>,
    gradient: OptGradient,
    time_scale: f32,
}

impl Shockwaves {
    /// Notes spawn one for allIsOK cuts, bombs always (at BeatLeader's zero cut point).
    pub fn new(notes: &[NoteEvent], timeline: &Timeline<'_>, time_scale: f32) -> Shockwaves {
        let ts = time_scale.max(1e-3);
        let queue = queue_times(notes);
        let mut events: Vec<Spawn> = Vec::new();
        for (event, (n, &q)) in notes.iter().zip(&queue).enumerate() {
            if matches!(n.event_type, NoteEventType::Miss) {
                continue;
            }
            // the handlers see the previous frame's songTime
            let (at, seen) = timeline.delivery(q);
            // BSOR spawnTime is the note's time
            if !(seen <= n.spawn_time + LATE_CUT) {
                continue;
            }
            let event = event as u32;
            if is_bomb(n) {
                events.push(Spawn {
                    at,
                    seen,
                    x: 0.0,
                    z: 0.0,
                    event,
                    bomb: true,
                });
                continue;
            }
            let Some(c) = n.cut.as_ref().filter(|c| {
                matches!(n.event_type, NoteEventType::Good)
                    && c.speed_ok
                    && c.direction_ok
                    && c.saber_type_ok
                    && !c.was_cut_too_soon
            }) else {
                continue;
            };
            events.push(Spawn {
                at,
                seen,
                x: c.cut_point.x,
                z: c.cut_point.z,
                event,
                bomb: false,
            });
        }
        // stable: same-frame cuts keep the replay's order
        events.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut spawns: Vec<Spawn> = Vec::with_capacity(events.len());
        let mut prev: Option<f32> = None;
        for e in events {
            if prev.is_none_or(|p| timeline.level_elapsed(p, e.at, ts) > MIN_SPAWN_INTERVAL) {
                prev = Some(e.at);
                spawns.push(e);
            }
        }
        Shockwaves {
            spawns,
            gradient: opt_gradient(),
            time_scale: ts,
        }
    }

    pub fn spawns(&self) -> &[Spawn] {
        &self.spawns
    }

    /// `freeze`: a pcref capture's crossing frame.
    pub fn ring(
        &self,
        now: f32,
        timeline: &Timeline<'_>,
        freeze: Option<f32>,
        fixed_random: Option<f32>,
    ) -> Option<Ring> {
        let lo = self.spawns.partition_point(|s| s.at <= now);
        let i = lo.checked_sub(1)?;
        let s = self.spawns[i];
        let t = timeline.real_elapsed(s.seen, now, self.time_scale, freeze) / LIFETIME;
        if !(0.0..1.0).contains(&t) {
            return None;
        }
        let r = fixed_random.unwrap_or_else(|| spawn_random(i as u32));
        let rotation = (-90.0 + r * 180.0f32).to_radians();
        let size = START_SIZE * eval_curve(&SIZE_CURVE, t);
        Some(Ring {
            center: Vec3::new(
                s.x + GAMEPLAY_CORE_OFFSET[0],
                SHOCKWAVE_Y + GAMEPLAY_CORE_OFFSET[1],
                s.z + GAMEPLAY_CORE_OFFSET[2],
            ),
            side: size * SIDE_PER_SIZE,
            rotation,
            alpha: eval_alpha(&self.gradient, t),
            event: s.event,
            bomb: s.bomb,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_bytes() {
        let g = opt_gradient();
        // key bytes at 0, 3662, 37008, 65342, 65535
        assert_eq!(g.alpha, vec![0, 255, 52, 0, 0]);
        assert_eq!(eval_alpha(&g, 0.0), 0.0);
        assert!((eval_alpha(&g, 3662.0 / 65535.0) - 1.0).abs() < 1e-6);
        assert_eq!(eval_alpha(&g, 1.0), 0.0);
    }

    #[test]
    fn size_curve_ends() {
        assert_eq!(eval_curve(&SIZE_CURVE, 0.0), 0.0);
        assert!((eval_curve(&SIZE_CURVE, 0.99) - 1.0).abs() < 1e-6);
        assert_eq!(eval_curve(&SIZE_CURVE, 1.0), 0.0);
    }

    #[test]
    fn throttle_and_lifetime() {
        let cut = |t: f32, x: f32| NoteEvent {
            note_id: 1,
            event_time: t,
            spawn_time: t,
            event_type: NoteEventType::Good,
            cut: Some(bsr_format::bsor::NoteCutInfo {
                speed_ok: true,
                direction_ok: true,
                saber_type_ok: true,
                cut_point: bsr_format::bsor::Vec3 { x, y: 1.0, z: 0.5 },
                ..Default::default()
            }),
        };
        let times: Vec<f32> = (0..1000).map(|k| k as f32 / 100.0).collect();
        let tl = Timeline {
            times: &times,
            dts: None,
            freezes: &[],
            run_clock: false,
        };
        let s = Shockwaves::new(&[cut(1.0, 0.1), cut(1.03, 0.2), cut(1.2, 0.3)], &tl, 1.0);
        assert_eq!(s.spawns().len(), 2);
        assert_eq!(s.spawns()[0].at, 1.01);
        assert!(s.ring(1.005, &tl, None, None).is_none());
        let r = s.ring(1.1, &tl, None, Some(0.25)).unwrap();
        assert!(
            (r.center.x - (0.1 - 0.007)).abs() < 1e-6
                && (r.rotation.to_degrees() + 45.0).abs() < 1e-4
        );
        assert!(s.ring(1.21 + LIFETIME + 0.01, &tl, None, None).is_none());
    }
}

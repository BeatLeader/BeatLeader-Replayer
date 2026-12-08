//! BeatLineManager / BeatLine: the floor lane lines under approaching notes (90 / 360).

use glam::{Mat4, Vec3};

use crate::level::time_rows::GameplayType;
use crate::level::{Level, NoteResult};

const MOVE_DURATION: f32 = crate::level::movement::MOVE_DURATION;

/// The BeatLine prefab and BeatLineManager._linesYPosition
#[derive(Clone, Debug)]
pub struct BeatLineParams {
    pub lines_y: f32,
    pub alpha_mul: f32,
    pub max_alpha: f32,
    /// AnimationCurve keys (time, value, inSlope, outSlope).
    pub arrive_fade: Vec<[f32; 4]>,
    pub jump_fade: Vec<[f32; 4]>,
    /// The LightWithId id.
    pub id: usize,
}

impl BeatLineParams {
    /// None: the environment has no BeatLine data.
    pub fn from_lighting(lighting: &serde_json::Value) -> Option<BeatLineParams> {
        let b = &lighting["spawnRotation"]["beatLines"];
        if !b.is_object() {
            return None;
        }
        let f = |v: &serde_json::Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        let curve = |v: &serde_json::Value| -> Vec<[f32; 4]> {
            v.as_array().map_or(Vec::new(), |a| {
                a.iter()
                    .map(|k| [f(&k[0], 0.0), f(&k[1], 0.0), f(&k[2], 0.0), f(&k[3], 0.0)])
                    .collect()
            })
        };
        Some(BeatLineParams {
            lines_y: f(&b["linesYPosition"], 0.05),
            alpha_mul: f(&b["alphaMul"], 1.0),
            max_alpha: f(&b["maxAlpha"], 1.0),
            arrive_fade: curve(&b["arriveFadeCurve"]),
            jump_fade: curve(&b["jumpFadeCurve"]),
            id: b["id"].as_u64().unwrap_or(5) as usize,
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Highlight {
    spawn: f32,
    time: f32,
    x: f32,
    y: f32,
    rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatLineState {
    /// The Light child's (TubeBloomPrePassLight's) world matrix.
    pub light: Mat4,
    pub alpha: f32,
}

#[derive(Clone, Debug)]
pub struct BeatLines {
    highlights: Vec<Highlight>,
    max_lead: f32,
    pub params: Option<BeatLineParams>,
    movement: crate::level::movement::MovementModel,
}

/// AnimationCurve.Evaluate with a default for an empty curve.
fn curve_or(keys: &[[f32; 4]], t: f32, default: f32) -> f32 {
    if keys.is_empty() {
        default
    } else {
        crate::objects::beat_effects::eval_curve(keys, t)
    }
}

impl BeatLines {
    pub fn new(level: &Level, clock: Option<&[f32]>) -> BeatLines {
        let mut out = BeatLines {
            highlights: Vec::new(),
            max_lead: 0.0,
            params: None,
            movement: level.movement.clone(),
        };
        if !level.rotation_mode {
            return out;
        }
        let frames = clock.unwrap_or(&level.replay.times);
        let lower = |t: f32| frames.partition_point(|&x| x < t) as i64;
        struct Rec {
            spawn: f32,
            time: f32,
            pool: u8,
            own: (f32, f32),
            jump_start: f32,
            despawn: f32,
            rotation: f32,
        }
        let mut recs: Vec<Rec> = Vec::with_capacity(level.notes.len());
        let mut events: Vec<(i64, u8, i64, usize)> = Vec::with_capacity(level.notes.len() * 2);
        for (i, n) in level.notes.iter().enumerate() {
            let hjd = level.movement.at(n.time).half_jump_duration;
            let pool = match n.gameplay {
                GameplayType::Normal => 0,
                GameplayType::BurstSliderHead => 1,
                GameplayType::BurstSliderElement => 2,
                GameplayType::Bomb => 3,
            };
            let cut = n
                .replay_event
                .map(|e| &level.replay.events[e as usize])
                .filter(|_| {
                    matches!(
                        n.result,
                        NoteResult::Good | NoteResult::Bad | NoteResult::Bomb
                    )
                });
            let (despawn, delivered, order) = match cut {
                Some(ev) => (ev.queue_time, true, ev.index as i64),
                None => (n.time + hjd, false, i64::MAX),
            };
            let sp = &n.spawn;
            let own = (
                (sp.move_offset.x + sp.jump_end_offset.x) * 0.5,
                (sp.move_offset.y + sp.jump_end_offset.y) * 0.5,
            );
            let rotation = (n.rotation as f32).rem_euclid(360.0);
            let k = recs.len();
            events.push((lower(n.spawn_time), 1, i as i64, k));
            events.push((
                lower(despawn) + i64::from(delivered),
                0,
                if delivered { order } else { i as i64 },
                k,
            ));
            recs.push(Rec {
                spawn: n.spawn_time,
                time: n.time,
                pool,
                own,
                jump_start: n.time - hjd,
                despawn,
                rotation,
            });
        }
        events.sort();
        let mut stacks: [Vec<(f32, f32)>; 4] = Default::default();
        let mut held: Vec<Option<(f32, f32)>> = vec![None; recs.len()];
        for &(_, kind, _, k) in &events {
            let r = &recs[k];
            if kind == 1 {
                let inst = stacks[r.pool as usize].pop().unwrap_or((0.0, 0.0));
                held[k] = Some(inst);
                out.highlights.push(Highlight {
                    spawn: r.spawn,
                    time: r.time,
                    x: inst.0,
                    y: inst.1,
                    rotation: r.rotation,
                });
            } else if let Some(spawned) = held[k].take() {
                let jumped = r.despawn > r.jump_start;
                stacks[r.pool as usize].push(if jumped { r.own } else { spawned });
            }
        }
        out.highlights.sort_by(|a, b| a.time.total_cmp(&b.time));
        out.max_lead = out
            .highlights
            .iter()
            .map(|h| h.time - h.spawn)
            .fold(0.0, f32::max);
        out
    }

    /// The BeatLine's LightWithId id, None without lines.
    pub fn light_id(&self) -> Option<usize> {
        self.params
            .as_ref()
            .filter(|_| !self.highlights.is_empty())
            .map(|p| p.id)
    }

    pub fn frame(&self, now: f32, out: &mut Vec<BeatLineState>) {
        out.clear();
        let Some(p) = &self.params else { return };
        if self.highlights.is_empty() {
            return;
        }
        let hjd = self.movement.at(now).half_jump_duration;
        let lo = self.highlights.partition_point(|h| h.time <= now);
        let mut keys: Vec<(f32, f32, f32, f32)> = Vec::new();
        for h in &self.highlights[lo..] {
            if h.time > now + self.max_lead {
                break;
            }
            if h.spawn > now {
                continue;
            }
            let num4 = now - h.time + MOVE_DURATION + hjd;
            let c = if num4 < MOVE_DURATION {
                curve_or(&p.arrive_fade, num4 / MOVE_DURATION, 1.0) * p.alpha_mul
            } else {
                curve_or(&p.jump_fade, (num4 - MOVE_DURATION) / hjd, 0.0) * p.alpha_mul
            };
            match keys
                .iter_mut()
                .find(|k| k.0 == h.x && k.1 == h.y && k.2 == h.rotation)
            {
                Some(k) => k.3 += c,
                None => keys.push((h.x, h.y, h.rotation, c)),
            }
        }
        for (x, y, rotation, a) in keys {
            // BeatLine.Init: root eulerAngles (90, rotation, 0); the Light child at (x, y, -linesY)
            let root = Mat4::from_quat(crate::unity_math::euler_deg(90.0, rotation, 0.0));
            let light = root * Mat4::from_translation(Vec3::new(x, y, -p.lines_y));
            out.push(BeatLineState {
                light,
                alpha: a.min(p.max_alpha),
            });
        }
    }
}

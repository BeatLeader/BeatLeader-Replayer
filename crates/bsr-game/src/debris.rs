//! Note cut debris: NoteCutCoreEffectsSpawner, NoteDebrisSpawner and NoteDebris.
//!
//! BeatLeader's replayer cuts a note in its delivery frame before the notes and the song clock update, so a cut sees
//! the previous frame's note pose and song time. HD prefabs run NoteDebrisRigidbodyPhysics: simple physics until the
//! second FixedUpdate after Init, then a Rigidbody (gravity, no drag, interpolated). Collider contacts are not ported.
//!
//! Seek-pure: a half's pose is replayed from its cut over the recorded frames and the fixed-step grid. IRandom draws
//! are hashes of the event (any value is a valid session), or a pcref harness's fixed random.

use bsr_format::beatmap::ColorType;
use bsr_format::bsor::NoteEventType;
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::level::Level;
use crate::notes::{LookState, NoteState};
use crate::timerow::GameplayType;
use crate::umath::euler_deg;

// NoteDebrisSpawner prefab values.
pub const ROTATION: f32 = 4.0;
pub const CUT_DIR_MULTIPLIER: f32 = 0.12;
pub const FROM_CENTER_SPEED: f32 = 4.0;
pub const MOVE_SPEED_MULTIPLIER: f32 = 0.5;
pub const MAX_CUT_POINT_CENTER_DISTANCE: f32 = 0.25;
/// NoteDebris._cutoutCurve: t².
pub const CUTOUT_CURVE: &[[f32; 4]] = &[[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 2.0, 2.0]];
const MIN_LIFE: f32 = 0.2;
const MAX_LIFE: f32 = 2.0;
const LIFE_OFFSET: f32 = 0.05;
/// NoteCutCoreEffectsSpawner skips the effects of a note cut more than this after its time (rewind respawns).
const LATE_CUT: f32 = 0.5;
pub const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const FIXED_DT: f32 = 0.02;
// The game's own rounded conversions.
const RAD_TO_DEG: f32 = 57.29578;
const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

/// NoteDebris._centroidComputationMesh vertices.
#[allow(clippy::excessive_precision)]
const CENTROID_MESH: [[f32; 3]; 23] = [
    [1.4872992615266867e-08, 0.28284263610839844, 0.2828427255153656],
    [1.4872992615266867e-08, 0.3999999761581421, -2.3963321993392128e-08],
    [1.4872992615266867e-08, 0.28284263610839844, -0.2828427255153656],
    [-0.22113533318042755, 0.1763494908809662, 0.2828427255153656],
    [-0.31273260712623596, 0.24939583241939545, -2.3963321993392128e-08],
    [-0.22113533318042755, 0.1763494908809662, -0.2828427255153656],
    [-0.2757512629032135, -0.06293851882219315, 0.2828427255153656],
    [-0.38997116684913635, -0.08900848031044006, -2.3963321993392128e-08],
    [-0.2757512629032135, -0.06293851882219315, -0.2828427255153656],
    [-0.12272084504365921, -0.2548326253890991, 0.2828427255153656],
    [-0.1735534816980362, -0.3603877127170563, -2.3963321993392128e-08],
    [-0.12272084504365921, -0.2548326253890991, -0.2828427255153656],
    [0.12272090464830399, -0.2548326253890991, 0.2828427255153656],
    [0.17355357110500336, -0.3603877127170563, -2.3963321993392128e-08],
    [0.12272090464830399, -0.2548326253890991, -0.2828427255153656],
    [4.8965361543196195e-08, -9.22948615311725e-08, 0.4000000059604645],
    [0.27575135231018066, -0.06293851137161255, 0.2828427255153656],
    [0.3899712860584259, -0.08900845795869827, -2.3963321993392128e-08],
    [0.27575135231018066, -0.06293851137161255, -0.2828427255153656],
    [0.2211354374885559, 0.17634953558444977, 0.2828427255153656],
    [0.3127326965332031, 0.24939590692520142, -2.3963321993392128e-08],
    [0.2211354374885559, 0.17634953558444977, -0.2828427255153656],
    [1.4872992615266867e-08, -8.451350907989763e-08, -0.4000000059604645],
];

/// A delivered good or bad cut of a color note or chain part.
#[derive(Clone, Copy, Debug)]
pub struct CutRecord {
    pub event: u32,
    pub note: u32,
    pub gameplay: GameplayType,
    pub color: ColorType,
    pub delivered_at: f32,
    /// The previous frame's song time: what the cut sees.
    pub song_time: f32,
    /// NoteCutInfo.allIsOK.
    pub all_ok: bool,
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
    pub saber_dir: Vec3,
    pub saber_speed: f32,
    pub saber_type: i32,
    pub note_pos: Vec3,
    pub note_rot: Quat,
    pub note_scale: Vec3,
    pub move_vec: Vec3,
    pub time_to_next_color_note: f32,
    pub chroma_color: Option<Vec4>,
    pub disable_debris: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebrisState {
    pub note: u32,
    /// SpawnDebris' debris0 (0, along -cutNormal) or debris1 (1).
    pub half: u8,
    pub gameplay: GameplayType,
    pub color: ColorType,
    /// None: the scheme's color.
    pub chroma_color: Option<Vec4>,
    pub world: Mat4,
    /// _CutPlane in the mesh's object space.
    pub cut_plane: Vec4,
    pub cutout: f32,
    pub cutout_offset: Vec3,
    /// SpawnDebris' world cut point and this half's world normal (debris0 -cutNormal, debris1 +cutNormal).
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Half {
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    /// The NoteDebrisMesh child's localPosition (-centroid).
    mesh_offset: Vec3,
    cut_plane: Vec4,
    velocity: Vec3,
    angular_deg: Vec3,
    cutout_offset: Vec3,
    cut_normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Pair {
    life: f32,
    halves: [Half; 2],
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    delivered_at: f32,
    /// The song time the cut's handlers read: the frame before the delivering one, or the capture crossing whose first
    /// frozen frame delivers it.
    seen: f32,
    event: u32,
}

/// A pcref run's own clock: its frames' song times, ascending, the capture crossings its harness froze at, and per
/// frame the deltaTime the run logged (NaN where it logged none: the song step / timeScale stands in).
#[derive(Clone, Debug, Default)]
pub struct RunClock {
    pub times: Vec<f32>,
    pub freezes: Vec<f32>,
    pub dts: Vec<f32>,
}

#[derive(Clone, Copy, Debug)]
enum Resolved {
    Pending,
    Skipped,
    /// No pair with Chroma's disableDebris.
    Cut(CutRecord, Option<Pair>),
}

/// The debris of every cut, evaluated at any song time.
#[derive(Clone, Debug, Default)]
pub struct NoteDebrisSpawner {
    candidates: Vec<Candidate>,
    resolved: Vec<Resolved>,
    eager: bool,
    /// The frame times the game ran at: the replay's, or a pcref run's own.
    times: Vec<f32>,
    /// `times` follow the replay's (streamed) frames.
    replay_clock: bool,
    /// A pcref run's capture crossings.
    freezes: Vec<f32>,
    /// Per frame of `times`, how far the run's logged deltaTimes moved the halves' clock from the song time (song
    /// seconds, summed from the first frame); empty when none was logged.
    shift: Vec<f32>,
    time_scale: f32,
    ttn: Vec<f32>,
    /// The replay's last frame time and reordered-frame count at the last placement.
    placed: (Option<f32>, u32),
    /// Every IRandom draw (a pcref harness's fixed random), else the stand-ins.
    fixed_random: Option<f32>,
}

/// A stable stand-in for an IRandom draw in [0, 1).
fn draw(event: u32, k: u32) -> f32 {
    let mut v = event.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B) ^ 0x27d4_eb2f;
    v ^= v >> 16;
    v = v.wrapping_mul(0x7FEB_352D);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846C_A68B);
    v ^= v >> 16;
    (v >> 8) as f32 / (1u32 << 24) as f32
}

fn on_unit_sphere(event: u32, k: u32) -> Vec3 {
    let z = draw(event, k) * 2.0 - 1.0;
    let phi = draw(event, k + 1) * std::f32::consts::TAU;
    let r = (1.0 - z * z).max(0.0).sqrt();
    Vec3::new(r * phi.cos(), r * phi.sin(), z)
}

fn inside_unit_sphere(event: u32, k: u32) -> Vec3 {
    on_unit_sphere(event, k) * draw(event, k + 2).cbrt()
}

/// UnitySpecificRandomExtensions.InsideUnitSphere when every draw is `p`: the first (x, y, z) = 2p - 1 inside the
/// sphere; OnUnitSphere is its normalized.
fn fixed_inside_unit_sphere(p: f32) -> Vec3 {
    Vec3::splat(p * 2.0 - 1.0)
}

/// Vector3.ProjectOnPlane.
fn project_on_plane(v: Vec3, n: Vec3) -> Vec3 {
    let num = n.dot(n);
    if num < f32::EPSILON {
        return v;
    }
    v - n * v.dot(n) / num
}

/// NoteData.timeToNextColorNote (BeatmapObjectsInTimeRowProcessor): per 0.001 s time slice of color notes, the next
/// slice's time minus the note's own (float.MaxValue in the last slice). Chain links get 0.4, the last link 1.
pub fn time_to_next_color_note(level: &Level) -> Vec<f32> {
    let mut out = vec![f32::MAX; level.notes.len()];
    let mut order: Vec<u32> = (0..level.notes.len() as u32)
        .filter(|&i| {
            let n = &level.notes[i as usize];
            n.gameplay != GameplayType::BurstSliderElement && n.color != ColorType::None && n.cut_direction != 9
        })
        .collect();
    order.sort_by(|&a, &b| level.notes[a as usize].time.total_cmp(&level.notes[b as usize].time));
    let mut slice_time = -1.0f32;
    let mut slice: Vec<u32> = Vec::new();
    let finish = |slice: &mut Vec<u32>, next: f32, out: &mut Vec<f32>| {
        for &i in slice.iter() {
            out[i as usize] = next - level.notes[i as usize].time;
        }
        slice.clear();
    };
    for &i in &order {
        let t = level.notes[i as usize].time;
        if t > slice_time + 0.001 {
            finish(&mut slice, t, &mut out);
            slice_time = t;
        }
        slice.push(i);
    }
    finish(&mut slice, f32::MAX, &mut out);
    for c in &level.chains {
        for (k, &l) in c.links.iter().enumerate() {
            out[l as usize] = if k + 1 == c.links.len() { 1.0 } else { 0.4 };
        }
    }
    out
}

/// NoteController.moveVec: worldRotation · (jump end - start) / jumpDuration. The head z of both ends cancels.
fn move_vec(level: &Level, note: u32, t: f32) -> Vec3 {
    let n = &level.notes[note as usize];
    let sp = &n.spawn;
    let o = n.overrides.noodle.as_deref().filter(|_| level.mods.noodle && level.heck.is_some());
    let missed = n.time + crate::movement::MISSED_TIME_OFFSET;
    let (dz, jd, world) = match (o, o.and_then(|o| o.movement)) {
        (Some(o), Some(m)) => (-2.0 * m.half_jump_distance, m.jump_duration, o.init_world_rotation),
        (o, _) => {
            let mv = level.movement.at(t.min(missed));
            (mv.jump_end_z() - mv.move_end_z(), mv.jump_duration, o.map_or(sp.world_rotation, |o| o.init_world_rotation))
        }
    };
    let diff = (sp.jump_end_offset - sp.move_offset) + Vec3::new(0.0, 0.0, dz);
    world * (diff / jd)
}

/// The note as drawn at `t` into `state`; false when it isn't drawn. Noodle without base providers samples the tracks
/// directly (equal to the whole frame table).
pub(crate) fn drawn_note(level: &Level, note: u32, t: f32, look: &mut LookState, state: &mut NoteState, tracks: &mut crate::heck::TrackFrame) -> bool {
    t < level.notes[note as usize].cut_at && drawn_uncut_note(level, note, t, look, state, tracks)
}

/// [`drawn_note`] as if the note weren't cut yet.
fn drawn_uncut_note(level: &Level, note: u32, t: f32, look: &mut LookState, state: &mut NoteState, tracks: &mut crate::heck::TrackFrame) -> bool {
    match level.heck.as_deref() {
        Some(h) if level.mods.noodle => {
            if h.providers.is_empty() {
                let none = crate::heck::ProviderFrame::default();
                crate::notes::evaluate_uncut_noodle_note(level, note, t, look, &crate::noodle::AtTime { heck: h, t, providers: &none }, state)
            } else {
                h.evaluate(t, &level.replay, &level.provider_inputs, tracks);
                crate::notes::evaluate_uncut_noodle_note(level, note, t, look, &crate::noodle::FrameView { heck: h, frame: tracks }, state)
            }
        }
        _ => crate::notes::evaluate_uncut_note(level, note, t, look, state),
    }
}

/// NoteDebris.Init for one half.
fn init_half(c: &CutRecord, normal: Vec3, velocity: Vec3, angular: Vec3, cutout_offset: Vec3) -> Half {
    let q = c.note_rot.inverse();
    let mut p = q * (c.cut_point - c.note_pos);
    let n = q * normal;
    let sq = p.length_squared();
    if sq > MAX_CUT_POINT_CENTER_DISTANCE * MAX_CUT_POINT_CENTER_DISTANCE {
        p = MAX_CUT_POINT_CENTER_DISTANCE * p / sq.sqrt();
    }
    let plane = Vec4::new(n.x, n.y, n.z, -n.dot(p));
    // the game takes the plane's length as a Vector3 (w dropped)
    let len = n.dot(n).sqrt();
    let count = CENTROID_MESH.len() as f32;
    let mut zero = Vec3::ZERO;
    for v in CENTROID_MESH {
        let v = Vec3::from(v);
        let d = n.dot(v) + plane.w;
        if d < 0.0 {
            zero += (v - n * (d / len)) / count;
        } else {
            zero += v / count;
        }
    }
    // the spawner's transform is the identity
    Half {
        position: c.note_pos + c.note_rot * zero,
        rotation: c.note_rot,
        scale: c.note_scale,
        mesh_offset: -zero,
        cut_plane: plane,
        velocity,
        angular_deg: angular * RAD_TO_DEG,
        cutout_offset,
        cut_normal: normal,
    }
}

/// NoteDebrisSpawner.SpawnDebris.
fn spawn(c: &CutRecord, fixed_random: Option<f32>) -> Pair {
    let ttn = c.time_to_next_color_note;
    let magnitude = c.move_vec.length();
    let life = (ttn + LIFE_OFFSET).clamp(MIN_LIFE, MAX_LIFE);
    let v = project_on_plane(c.saber_dir, c.move_vec / magnitude);
    let mut v2 = v * (c.saber_speed * CUT_DIR_MULTIPLIER) + c.move_vec * MOVE_SPEED_MULTIPLIER;
    if c.cut_point.y < 1.3 {
        v2.y = v2.y.min(0.0);
    } else if c.cut_point.y > 1.3 {
        v2.y = v2.y.max(0.0);
    }
    let e = c.event;
    let (jitter, jitter2, cutout, cutout2) = match fixed_random {
        Some(p) => {
            let inside = fixed_inside_unit_sphere(p);
            (inside.normalize(), inside.normalize(), inside, inside)
        }
        None => (on_unit_sphere(e, 0), on_unit_sphere(e, 3), inside_unit_sphere(e, 6), inside_unit_sphere(e, 9)),
    };
    let force = -(c.cut_normal + jitter * 0.1) * FROM_CENTER_SPEED + v2;
    let force2 = (c.cut_normal + jitter2 * 0.1) * FROM_CENTER_SPEED + v2;
    let torque = c.cut_normal.cross(v) * ROTATION / (ttn * 2.0).max(1.0);
    Pair { life, halves: [init_half(c, -c.cut_normal, force, -torque, cutout), init_half(c, c.cut_normal, force2, torque, cutout2)] }
}

#[derive(Clone, Copy, Debug)]
struct Body {
    p: Vec3,
    q: Quat,
}

struct Sim {
    body: Body,
    v: Vec3,
    w_deg: Vec3,
    simple_first: bool,
    rigid_first: bool,
    /// The Rigidbody took over; `prev` is the pose one step before, for the interpolation.
    rigid: bool,
    prev: Body,
}

impl Sim {
    fn new(h: &Half) -> Sim {
        let body = Body { p: h.position, q: h.rotation };
        Sim { body, v: h.velocity, w_deg: h.angular_deg, simple_first: true, rigid_first: true, rigid: false, prev: body }
    }

    /// NoteDebrisSimplePhysics.LateUpdate.
    fn simple_step(&mut self, dt: f32) {
        self.body.p += self.v * dt;
        let w = self.w_deg * dt;
        self.body.q = (self.body.q * euler_deg(w.x, w.y, w.z)).normalize();
        self.v += GRAVITY * dt;
    }

    /// `n` more PhysX steps in closed form: gravity only, constant angular velocity.
    fn rigid_steps(&mut self, n: u32) {
        if n == 0 {
            return;
        }
        let at = |k: f32| -> Body {
            let p = self.body.p + self.v * (k * FIXED_DT) + GRAVITY * (FIXED_DT * FIXED_DT * k * (k + 1.0) * 0.5);
            let q = (Quat::from_scaled_axis(self.w_deg * (DEG_TO_RAD * FIXED_DT * k)) * self.body.q).normalize();
            Body { p, q }
        };
        let n = n as f32;
        self.prev = at(n - 1.0);
        let last = at(n);
        self.v += GRAVITY * (FIXED_DT * n);
        self.body = last;
    }

    fn fixed_step(&mut self) {
        if !self.rigid {
            if self.rigid_first {
                self.rigid_first = false;
                return;
            }
            // NoteDebrisRigidbodyPhysics.FixedUpdate: one more simple step, then the Rigidbody takes over
            if self.simple_first {
                self.simple_first = false;
            } else {
                self.simple_step(FIXED_DT);
            }
            self.rigid = true;
        }
        // PhysX: velocity first, then position
        self.prev = self.body;
        self.v += GRAVITY * FIXED_DT;
        self.body.p += self.v * FIXED_DT;
        let w = self.w_deg * (DEG_TO_RAD * FIXED_DT);
        self.body.q = (Quat::from_scaled_axis(w) * self.body.q).normalize();
    }
}

/// (the first frame index at or after `delivered`, the first at or after `now`).
fn frame_span(times: &[f32], delivered: f32, now: f32) -> (usize, usize) {
    (times.partition_point(|&x| x < delivered), times.partition_point(|&x| x < now))
}

/// [`crate::replay::ReplayTrack::delivery`] on a pcref run's own frames: BeatLeader's replayer handles the cut in that
/// run's frame after the first frame at or past `queue`. Its queue ticks on under the capture's Time.timeScale 0, so a
/// cut a crossing frame reaches arrives in the first frozen frame. (delivering frame's song time, song time it reads).
fn run_delivery(times: &[f32], freezes: &[f32], queue: f32) -> (f32, f32) {
    let k = times.partition_point(|&x| x < queue);
    let Some(&seen) = times.get(k) else { return (queue, queue) };
    let crossing = freezes.iter().any(|&f| (f - seen).abs() < 1e-6);
    let at = if crossing { seen } else { times.get(k + 1).copied().unwrap_or(seen) };
    (at, seen)
}

/// [`NoteDebrisSpawner::shift`]: the halves run on Time.deltaTime, which a capture's crossing frame keeps whole while the
/// harness trims its song step to the capture time.
fn run_shift(times: &[f32], dts: &[f32], time_scale: f32) -> Vec<f32> {
    if !dts.iter().any(|d| d.is_finite()) {
        return Vec::new();
    }
    let mut sum = 0.0f64;
    let mut prev = None;
    times
        .iter()
        .enumerate()
        .map(|(k, &s)| {
            if let (Some(&dt), Some(p)) = (dts.get(k).filter(|d| d.is_finite()), prev) {
                sum += f64::from(dt * time_scale - (s - p));
            }
            prev = Some(s);
            sum as f32
        })
        .collect()
}

impl NoteDebrisSpawner {
    /// Resolves every cut now. `clock`: a pcref run's, when the game didn't run at the replay's frames.
    pub fn new(level: &Level, notes: &[bsr_format::bsor::NoteEvent], clock: Option<RunClock>) -> NoteDebrisSpawner {
        let mut s = NoteDebrisSpawner::lazy(level, notes, clock);
        s.eager = true;
        s.resolve(level, notes, 0..s.candidates.len());
        s
    }

    /// Like `new`, but cuts resolve in `prepare` as frames reach them.
    pub fn lazy(level: &Level, notes: &[bsr_format::bsor::NoteEvent], clock: Option<RunClock>) -> NoteDebrisSpawner {
        let replay_clock = clock.is_none();
        let RunClock { times, freezes, dts } = clock.unwrap_or_default();
        let ttn = time_to_next_color_note(level);
        let time_scale = level.replay.time_scale.max(1e-3);
        let shift = run_shift(&times, &dts, time_scale);
        let mut s = NoteDebrisSpawner { time_scale, ttn, times, replay_clock, freezes, shift, ..Default::default() };
        s.place(level, notes, None);
        s
    }

    /// Every IRandom draw `p` (a pcref harness's fixed random), for a `lazy` spawner before its cuts resolve.
    pub fn with_fixed_random(mut self, p: Option<f32>) -> NoteDebrisSpawner {
        assert!(!self.eager, "with_fixed_random on a resolved spawner");
        self.fixed_random = p;
        self
    }

    /// A streamed replay got frames: the cuts from the last placed frame on are placed again (their delivery may have
    /// moved); all of them after an out-of-order frame.
    pub fn append_frames(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent]) {
        let (last, reordered) = self.placed;
        let from = if reordered != level.replay.reordered_frames { None } else { last };
        let keep = self.place(level, notes, from);
        if self.eager {
            self.resolve(level, notes, keep..self.candidates.len());
        }
    }

    /// Resolves the pending cuts a frame at `now` can show.
    pub fn prepare(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent], now: f32) {
        let (lo, hi) = self.window(now);
        if self.resolved[lo..hi].iter().any(|r| matches!(r, Resolved::Pending)) {
            self.resolve(level, notes, lo..hi);
        }
    }

    pub fn cuts(&self) -> impl Iterator<Item = &CutRecord> {
        self.resolved.iter().filter_map(|r| match r {
            Resolved::Cut(c, _) => Some(c),
            _ => None,
        })
    }

    /// The candidates delivered in (now - the longest life, now].
    fn window(&self, now: f32) -> (usize, usize) {
        let window = MAX_LIFE * self.time_scale + 0.5;
        let lo = self.candidates.partition_point(|c| c.delivered_at < now - window);
        let hi = self.candidates.partition_point(|c| c.delivered_at <= now);
        (lo, hi.max(lo))
    }

    /// Lists the candidate cuts delivered at or after `from` (None: all) as pending; returns the first index placed.
    fn place(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent], from: Option<f32>) -> usize {
        self.placed = (level.replay.last_frame_time(), level.replay.reordered_frames);
        if self.replay_clock {
            self.times.clone_from(&level.replay.times);
        }
        let keep = from.map_or(0, |f| self.candidates.partition_point(|c| c.delivered_at < f));
        self.candidates.truncate(keep);
        self.resolved.truncate(keep);
        let lo = from.unwrap_or(f32::NEG_INFINITY);
        let track = &level.replay;
        let delivery = |e: u32| {
            let ev = &track.events[e as usize];
            let (at, seen) = if self.replay_clock {
                (ev.delivered_at, track.frame_before(ev.delivered_at))
            } else {
                run_delivery(&self.times, &self.freezes, ev.queue_time)
            };
            (at, seen, e)
        };
        let mut events: Vec<(f32, f32, u32)> = (0..track.events.len() as u32).map(delivery).filter(|d| d.0 >= lo).collect();
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (delivered_at, seen, e) in events {
            let ev = &track.events[e as usize];
            if !matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad) || ev.is_bomb {
                continue;
            }
            let Some(note) = level.event_note(e as usize) else { continue };
            if level.notes[note as usize].gameplay == GameplayType::Bomb {
                continue;
            }
            if !notes.get(ev.index as usize).is_some_and(|b| b.cut.is_some()) || ev.cut_point.is_none() || ev.cut_normal.is_none() {
                continue;
            }
            self.candidates.push(Candidate { delivered_at, seen, event: e });
            self.resolved.push(Resolved::Pending);
        }
        keep
    }

    fn resolve(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent], range: std::ops::Range<usize>) {
        let track = &level.replay;
        let heck = level.heck.as_deref();
        let noodle = level.mods.noodle && heck.is_some();
        let chroma = level.mods.chroma && heck.is_some();
        let mut tracks = crate::heck::TrackFrame::default();
        let direct = heck.is_some_and(|h| h.providers.is_empty());
        let no_providers = crate::heck::ProviderFrame::default();
        for i in range {
            if !matches!(self.resolved[i], Resolved::Pending) {
                continue;
            }
            self.resolved[i] = Resolved::Skipped;
            let Candidate { delivered_at, seen: t, event: e } = self.candidates[i];
            let ev = &track.events[e as usize];
            let Some(note) = level.event_note(e as usize) else { continue };
            let n = &level.notes[note as usize];
            let Some(info) = notes.get(ev.index as usize).and_then(|b| b.cut.as_ref()) else { continue };
            let (Some(cut_point), Some(cut_normal)) = (ev.cut_point, ev.cut_normal) else { continue };
            if n.time + LATE_CUT < t {
                continue;
            }
            let o = n.overrides.noodle.as_deref();
            let animated = o.is_some_and(|o| o.animated());
            let mut look = LookState::default();
            let mut state = NoteState::default();
            let drawn = match heck {
                // the note lives until its cut's delivering frame: a pcref run's, which the level's cut times don't follow
                _ if self.replay_clock && t >= n.cut_at => false,
                Some(_) if noodle => drawn_uncut_note(level, note, t, &mut look, &mut state, &mut tracks),
                Some(h) if chroma => {
                    let drawn = crate::notes::evaluate_uncut_note(level, note, t, &mut look, &mut state);
                    state.chroma_color = if direct {
                        crate::notes::chroma_note_color(level, n, t, &crate::noodle::AtTime { heck: h, t, providers: &no_providers })
                    } else {
                        if animated {
                            h.evaluate(t, track, &level.provider_inputs, &mut tracks);
                        }
                        crate::notes::chroma_note_color(level, n, t, &crate::noodle::FrameView { heck: h, frame: &tracks })
                    };
                    drawn
                }
                _ => crate::notes::evaluate_uncut_note(level, note, t, &mut look, &mut state),
            };
            if !drawn {
                continue;
            }
            // a map preview's perfect cut goes through the drawn note's centre along its arrow
            let (cut_point, cut_normal, saber_dir) = if level.options.preview {
                crate::preview::cut_geometry(state.position, state.rotation, state.root_rotation)
            } else {
                (cut_point, cut_normal, Vec3::new(info.saber_dir.x, info.saber_dir.y, info.saber_dir.z))
            };
            let rec = CutRecord {
                event: e,
                note,
                gameplay: n.gameplay,
                color: n.color,
                delivered_at,
                song_time: t,
                all_ok: info.speed_ok && info.direction_ok && info.saber_type_ok && !info.was_cut_too_soon,
                cut_point,
                cut_normal,
                saber_dir,
                saber_speed: info.saber_speed,
                saber_type: info.saber_type,
                note_pos: state.position,
                note_rot: state.rotation,
                note_scale: Vec3::splat(n.spawn.uniform_scale),
                move_vec: move_vec(level, note, t),
                time_to_next_color_note: self.ttn[note as usize],
                chroma_color: if chroma { state.chroma_color } else { None },
                disable_debris: chroma && n.overrides.chroma.as_ref().is_some_and(|c| c.disable_debris),
            };
            self.resolved[i] = Resolved::Cut(rec, (!rec.disable_debris).then(|| spawn(&rec, self.fixed_random)));
        }
    }

    pub fn frame(&self, now: f32, out: &mut Vec<DebrisState>) {
        self.frame_frozen(now, 0, 0.0, out);
    }

    /// `frame` after `frozen` more frames of real `dt` at the paused song time `now`. A pcref capture's freeze has
    /// timeScale 0 (dt 0): the halves hold still, their _Cutout from the time elapsed through the crossing frame.
    pub fn frame_frozen(&self, now: f32, frozen: u32, dt: f32, out: &mut Vec<DebrisState>) {
        out.clear();
        let (lo, hi) = self.window(now);
        for r in &self.resolved[lo..hi] {
            let Resolved::Cut(c, Some(p)) = r else { continue };
            for (half, h) in p.halves.iter().enumerate() {
                if let Some((body, cutout)) = self.simulate(h, p.life, c, now, frozen, dt) {
                    let world = Mat4::from_scale_rotation_translation(h.scale, body.q, body.p) * Mat4::from_translation(h.mesh_offset);
                    out.push(DebrisState {
                        note: c.note,
                        half: half as u8,
                        gameplay: c.gameplay,
                        color: c.color,
                        chroma_color: c.chroma_color,
                        world,
                        cut_plane: h.cut_plane,
                        cutout,
                        cutout_offset: h.cutout_offset,
                        cut_point: c.cut_point,
                        cut_normal: h.cut_normal,
                    });
                }
            }
        }
    }

    /// One half from Init through the frame at `now`: its drawn pose and _Cutout, None once despawned. Frame K's real
    /// deltaTime is (s_K - s_K-1) / timeScale (s moved by [`Self::shift`]); its FixedUpdates are the grid steps in
    /// (s_K-1, s_K], before its Update.
    fn simulate(&self, h: &Half, life: f32, c: &CutRecord, now: f32, frozen: u32, dt: f32) -> Option<(Body, f32)> {
        let ts = self.time_scale;
        let span = FIXED_DT * ts;
        let delivered = c.delivered_at;
        let (k0, end) = frame_span(&self.times, delivered, now);
        // the frames after the Init frame: the recorded ones in (delivered, now), then `now`, then the frozen ones
        let first = if self.times.get(k0) == Some(&delivered) { k0 + 1 } else { k0 };
        let recorded = first.min(end)..end;
        let shift = |k: usize| self.shift.get(k).copied().unwrap_or(0.0);
        let base = first.checked_sub(1).map_or(0.0, shift);
        let moved = |k: usize| self.times[k] + (shift(k) - base);
        let now_moved = if self.times.get(end) == Some(&now) { moved(end) } else { now + end.checked_sub(1).map_or(0.0, |k| shift(k) - base) };
        let has_now = usize::from(now > delivered);
        let count = recorded.len() + has_now + frozen as usize;
        let frame_at = |i: usize| {
            if i < recorded.len() {
                moved(recorded.start + i)
            } else if i < recorded.len() + has_now {
                now_moved
            } else {
                now_moved + (i - recorded.len() - has_now + 1) as f32 * dt * ts
            }
        };
        let last = if count > 0 { frame_at(count - 1) } else { delivered };
        // NoteDebris.Update reads the elapsed time before this frame. The pool activates the half in the Update phase,
        // so Unity runs its first Update in the next frame (its first LateUpdate in this one).
        let cutout = match count {
            0 => crate::beat_effects::eval_curve(CUTOUT_CURVE, 0.0),
            _ => {
                let prev_of_now = if count >= 2 { frame_at(count - 2) } else { delivered };
                let elapsed = (prev_of_now - delivered) / ts;
                if elapsed >= life {
                    return None;
                }
                crate::beat_effects::eval_curve(CUTOUT_CURVE, elapsed / life)
            }
        };
        let mut sim = Sim::new(h);
        // the Init frame's LateUpdate is skipped
        sim.simple_first = false;
        let mut prev_time = delivered;
        let mut last_step = (delivered / span).floor();
        for i in 0..count {
            let s = frame_at(i);
            if s <= prev_time {
                continue;
            }
            let steps = (s / span).floor();
            while last_step < steps {
                last_step += 1.0;
                sim.fixed_step();
            }
            if sim.rigid {
                break;
            }
            sim.simple_step((s - prev_time) / ts);
            prev_time = s;
        }
        let drawn = if sim.rigid {
            let steps = (last / span).floor();
            sim.rigid_steps((steps - last_step).max(0.0) as u32);
            last_step = last_step.max(steps);
            // RigidbodyInterpolation.Interpolate: (Time.time - Time.fixedTime) / fixedDeltaTime
            let a = ((last - last_step * span) / span).clamp(0.0, 1.0);
            Body { p: sim.prev.p.lerp(sim.body.p, a), q: sim.prev.q.slerp(sim.body.q, a) }
        } else {
            sim.body
        };
        Some((drawn, cutout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutout_curve_is_t_squared() {
        for t in [0.0f32, 0.25, 0.5, 0.9, 1.0] {
            assert!((crate::beat_effects::eval_curve(CUTOUT_CURVE, t) - t * t).abs() < 1e-6);
        }
    }

    #[test]
    fn centroid_of_the_whole_sphere_is_the_origin() {
        let mut z = Vec3::ZERO;
        for v in CENTROID_MESH {
            z += Vec3::from(v) / CENTROID_MESH.len() as f32;
        }
        assert!(z.length() < 1e-6);
    }

    fn cut_record() -> CutRecord {
        CutRecord {
            event: 7,
            note: 0,
            gameplay: GameplayType::Normal,
            color: ColorType::A,
            delivered_at: 1.0,
            song_time: 0.99,
            all_ok: true,
            cut_point: Vec3::new(0.0, 1.0, 1.0),
            cut_normal: Vec3::X,
            saber_dir: Vec3::NEG_Y,
            saber_speed: 5.0,
            saber_type: 0,
            note_pos: Vec3::new(0.0, 1.0, 1.0),
            note_rot: Quat::IDENTITY,
            note_scale: Vec3::ONE,
            move_vec: Vec3::new(0.0, 0.0, -16.0),
            time_to_next_color_note: 0.5,
            chroma_color: None,
            disable_debris: false,
        }
    }

    #[test]
    fn fixed_random_draws_are_the_harness_ones() {
        let c = cut_record();
        let p = spawn(&c, Some(0.25));
        let inside = Vec3::splat(-0.5);
        assert_eq!((p.halves[0].cutout_offset, p.halves[1].cutout_offset), (inside, inside));
        // the halves' forces differ by 2 (cutNormal + OnUnitSphere * 0.1) * _fromCenterSpeed
        let apart = (c.cut_normal + inside.normalize() * 0.1) * 2.0 * FROM_CENTER_SPEED;
        assert!((p.halves[1].velocity - p.halves[0].velocity).abs_diff_eq(apart, 1e-5), "{:?}", p.halves);
    }

    #[test]
    fn halves_move_apart_along_the_normal() {
        let c = cut_record();
        let p = spawn(&c, None);
        assert!(p.halves[0].position.x < -0.05 && p.halves[1].position.x > 0.05);
        assert!(p.halves[0].velocity.x < 0.0 && p.halves[1].velocity.x > 0.0);
        let s = run_spawner(c, p, (0..300).map(|i| i as f32 / 90.0).collect());
        let mut out = Vec::new();
        s.frame(1.0, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].half, out[1].half), (0, 1));
        assert_eq!(out[0].cutout, 0.0);
        s.frame(1.3, &mut out);
        assert!(out[0].world.w_axis.x < out[1].world.w_axis.x);
        // falls under gravity, despawned past the lifetime (0.55 s)
        assert!(out[0].world.w_axis.y < 1.0);
        s.frame(1.6, &mut out);
        assert!(out.is_empty());
        // seek-pure
        let mut a = Vec::new();
        let mut b = Vec::new();
        s.frame(1.2, &mut a);
        s.frame(1.4, &mut b);
        s.frame(1.2, &mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn the_first_update_is_in_the_frame_after_the_init() {
        let c = cut_record();
        let p = spawn(&c, None);
        let times: Vec<f32> = (0..300).map(|i| i as f32 / 90.0).collect();
        let (next, second) = (times[91], times[92]);
        let s = run_spawner(c, p, times);
        let mut out = Vec::new();
        s.frame(next, &mut out);
        assert_eq!(out[0].cutout, 0.0);
        s.frame(second, &mut out);
        assert_eq!(out[0].cutout, crate::beat_effects::eval_curve(CUTOUT_CURVE, (next - c.delivered_at) / p.life));
    }

    fn run_spawner(c: CutRecord, p: Pair, times: Vec<f32>) -> NoteDebrisSpawner {
        NoteDebrisSpawner {
            candidates: vec![Candidate { delivered_at: c.delivered_at, seen: c.song_time, event: c.event }],
            resolved: vec![Resolved::Cut(c, Some(p))],
            eager: true,
            times,
            replay_clock: false,
            freezes: Vec::new(),
            shift: Vec::new(),
            time_scale: 1.0,
            ttn: vec![0.5],
            placed: (None, 0),
            fixed_random: None,
        }
    }

    #[test]
    fn run_clock_delivers_in_the_frame_after() {
        let times = [1.0, 1.02, 1.04, 1.06];
        assert_eq!(run_delivery(&times, &[], 1.01), (1.04, 1.02));
        assert_eq!(run_delivery(&times, &[], 1.02), (1.04, 1.02));
        assert_eq!(run_delivery(&times, &[], 0.5), (1.02, 1.0));
        assert_eq!(run_delivery(&times, &[], 1.07), (1.07, 1.07));
        // reached by a capture's crossing frame: the first frozen frame
        assert_eq!(run_delivery(&times, &[1.02], 1.01), (1.02, 1.02));
    }

    #[test]
    fn a_frozen_frame_delivery_holds_the_init_pose() {
        let mut c = cut_record();
        c.song_time = c.delivered_at;
        let p = spawn(&c, None);
        let s = run_spawner(c, p, vec![0.98, 0.99, 1.0, 1.02]);
        let mut out = Vec::new();
        s.frame_frozen(1.0, 4, 0.0, &mut out);
        assert_eq!(out.len(), 2);
        for (o, h) in out.iter().zip(&p.halves) {
            assert_eq!(o.cutout, 0.0);
            assert_eq!(o.world, Mat4::from_scale_rotation_translation(h.scale, h.rotation, h.position) * Mat4::from_translation(h.mesh_offset));
        }
    }

    #[test]
    fn a_crossing_counts_its_whole_delta_time() {
        let c = cut_record();
        let p = spawn(&c, None);
        // the crossing at 1.045: a 5 ms song step, a 20 ms frame
        let times = vec![0.98, 0.99, 1.0, 1.02, 1.04, 1.045];
        let mut dts = vec![f32::NAN; times.len()];
        dts[5] = 0.02;
        let mut s = run_spawner(c, p, times.clone());
        s.shift = run_shift(&times, &dts, 1.0);
        let mut out = Vec::new();
        s.frame_frozen(1.045, 4, 0.0, &mut out);
        let elapsed = 1.04 + 0.02 - c.delivered_at;
        assert!((out[0].cutout - crate::beat_effects::eval_curve(CUTOUT_CURVE, elapsed / p.life)).abs() < 1e-5, "{}", out[0].cutout);
        assert!(run_shift(&times, &[f32::NAN; 6], 1.0).is_empty());
    }

    /// A red down note at 2 s (120 BPM, beat 4, lane 1) cut with a 5 ms deviation, replay frames every 10 ms.
    fn one_cut_level() -> (Level, bsr_format::bsor::Replay) {
        use bsr_format::bsor::{Frame, NoteCutInfo, NoteEvent, Pose, Quat as BQuat, Replay, Vec3 as BVec3};
        let info = r#"{"_version":"2.0.0","_songName":"debris","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
            "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
            "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
            "_difficultyBeatmaps":[{"_difficulty":"Hard","_difficultyRank":5,"_beatmapFilename":"Hard.dat","_noteJumpMovementSpeed":10,
            "_noteJumpStartBeatOffset":0}]}]}"#;
        let beatmap = r#"{"_version":"2.0.0","_events":[],"_notes":[{"_time":4,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1}],"_obstacles":[]}"#;
        let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry { name: name.into(), data: data.as_bytes().to_vec(), crc_ok: true };
        let files = bsr_format::package::MapFiles::from_entries(vec![entry("Info.dat", info), entry("Hard.dat", beatmap)]);
        let map = files.load("Standard", "Hard").unwrap().unwrap();
        let v = |x, y, z| BVec3 { x, y, z };
        let pose = |x, y, z| Pose { position: v(x, y, z), rotation: BQuat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 } };
        let mut r = Replay::default();
        r.info.game_version = "1.40.8_7379".into();
        r.frames = (1..=400).map(|i| Frame { time: i as f32 * 0.01, fps: 100, head: pose(0.0, 1.7, 0.0), left: pose(-0.3, 1.0, 0.3), right: pose(0.3, 1.0, 0.3) }).collect();
        let cut = NoteCutInfo {
            speed_ok: true,
            direction_ok: true,
            saber_type_ok: true,
            was_cut_too_soon: false,
            saber_speed: 30.0,
            saber_dir: v(0.0, -1.0, 0.0),
            saber_type: 0,
            time_deviation: 0.005,
            cut_dir_deviation: 0.0,
            cut_point: v(-0.3, 0.8, 0.5),
            cut_normal: v(-1.0, 0.0, 0.0),
            cut_distance_to_center: 0.0,
            cut_angle: -90.0,
            before_cut_rating: 1.0,
            after_cut_rating: 1.0,
        };
        r.notes = vec![NoteEvent { note_id: 1001, event_time: 1.995, spawn_time: 2.0, event_type: NoteEventType::Good, cut: Some(cut) }];
        (Level::new(&map, &r, &crate::Options::default()), r)
    }

    #[test]
    fn a_run_cut_read_after_the_replay_delivery_spawns() {
        let (level, replay) = one_cut_level();
        let cut_at = level.notes[0].cut_at;
        let read = |s: &NoteDebrisSpawner| s.cuts().map(|c| (c.delivered_at, c.song_time)).collect::<Vec<_>>();
        assert_eq!(read(&NoteDebrisSpawner::new(&level, &replay.notes, None)), [(cut_at, level.replay.frame_before(cut_at))]);
        // the run's frame reading the cut (the first at or past 1.995) comes after the replay's delivery
        assert!(cut_at < 2.012);
        let clock = RunClock { times: vec![1.97, 1.99, 2.012, 2.03, 2.05], freezes: Vec::new(), dts: Vec::new() };
        let on_run = NoteDebrisSpawner::new(&level, &replay.notes, Some(clock));
        assert_eq!(read(&on_run), [(2.03, 2.012)]);
        let (mut look, mut state) = (LookState::default(), NoteState::default());
        assert!(crate::notes::evaluate_uncut_note(&level, 0, 2.012, &mut look, &mut state));
        assert_eq!(on_run.cuts().next().unwrap().note_pos, state.position);
    }

    /// `lazy` + `prepare` give the halves of `new`, forward and seeking back, on every catalog replay. Needs the pcref
    /// catalog (passes vacuously without it): `cargo test -p bsr-game --release --lib debris -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lazy_equals_eager() {
        const ROOT: &str = r"D:\bsq-perf\pcref\webparity";
        let Ok(bytes) = std::fs::read(format!(r"{ROOT}\catalog.json")) else { return };
        let catalog: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        let (mut frames, mut failures) = (0usize, Vec::new());
        for e in &catalog {
            let s = |k: &str| e[k].as_str().unwrap().to_string();
            let Ok(zip) = std::fs::read(format!(r"{ROOT}\maps\{}.zip", s("hash"))) else { continue };
            let files = bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
            let map = files.load(&s("characteristic"), &s("difficulty")).unwrap().unwrap();
            let replay = bsr_format::bsor::decode(&std::fs::read(s("replayFile")).unwrap()).unwrap();
            let level = Level::new(&map, &replay, &crate::Options::default());
            let t0 = std::time::Instant::now();
            let eager = NoteDebrisSpawner::new(&level, &replay.notes, None);
            let eager_ms = t0.elapsed().as_secs_f64() * 1e3;
            let t0 = std::time::Instant::now();
            let mut lazy = NoteDebrisSpawner::lazy(&level, &replay.notes, None);
            let lazy_ms = t0.elapsed().as_secs_f64() * 1e3;
            let end = level.replay.times.last().copied().unwrap_or(0.0);
            let (mut a, mut b) = (Vec::new(), Vec::new());
            let (mut worst_us, mut t, mut k) = (0.0f64, 0.0f32, 0usize);
            // forward at 60 Hz, then every 7th frame time backwards
            let mut times: Vec<f32> = Vec::new();
            while t < end + 1.0 {
                times.push(t);
                t += 1.0 / 60.0;
            }
            let back: Vec<f32> = times.iter().rev().step_by(7).copied().collect();
            for &t in times.iter().chain(&back) {
                let t1 = std::time::Instant::now();
                lazy.prepare(&level, &replay.notes, t);
                worst_us = worst_us.max(t1.elapsed().as_secs_f64() * 1e6);
                eager.frame(t, &mut a);
                lazy.frame(t, &mut b);
                if a != b {
                    failures.push(format!("{} {}: debris at {t:.4} differ ({} vs {})", e["beatleaderScoreId"], e["category"], a.len(), b.len()));
                    break;
                }
                k += 1;
            }
            frames += k;
            println!("{} {:<8} {:>5} cuts: new {eager_ms:6.1} ms, lazy {lazy_ms:5.2} ms + prepare at most {:6.0} us/frame", e["beatleaderScoreId"], s("category"), eager.cuts().count(), worst_us);
        }
        println!("frames compared: {frames}");
        assert!(failures.is_empty(), "{}", failures[..failures.len().min(20)].join("\n"));
    }

    /// Without base providers, the cut records' directly sampled note poses and colors equal the whole track table's
    /// on every Chroma / Noodle catalog replay. Needs the pcref catalog, like `lazy_equals_eager`.
    #[test]
    #[ignore]
    fn direct_track_sample_equals_the_table() {
        const ROOT: &str = r"D:\bsq-perf\pcref\webparity";
        let Ok(bytes) = std::fs::read(format!(r"{ROOT}\catalog.json")) else { return };
        let catalog: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        let (mut checked, mut failures) = (0, Vec::new());
        for e in catalog.iter().filter(|e| e["category"] != "vanilla") {
            let s = |k: &str| e[k].as_str().unwrap().to_string();
            let Ok(zip) = std::fs::read(format!(r"{ROOT}\maps\{}.zip", s("hash"))) else { continue };
            let files = bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
            let map = files.load(&s("characteristic"), &s("difficulty")).unwrap().unwrap();
            let replay = bsr_format::bsor::decode(&std::fs::read(s("replayFile")).unwrap()).unwrap();
            let level = Level::new(&map, &replay, &crate::Options::default());
            let Some(h) = level.heck.as_deref().filter(|h| h.providers.is_empty()) else { continue };
            let t0 = std::time::Instant::now();
            let spawner = NoteDebrisSpawner::new(&level, &replay.notes, None);
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            let mut tracks = crate::heck::TrackFrame::default();
            for c in spawner.cuts() {
                h.evaluate(c.song_time, &level.replay, &level.provider_inputs, &mut tracks);
                let view = crate::noodle::FrameView { heck: h, frame: &tracks };
                let mut state = NoteState::default();
                let n = &level.notes[c.note as usize];
                let table = if level.mods.noodle {
                    crate::notes::evaluate_noodle_note(&level, c.note, c.song_time, &mut LookState::default(), &view, &mut state);
                    (state.position, state.rotation, state.chroma_color)
                } else {
                    (c.note_pos, c.note_rot, crate::notes::chroma_note_color(&level, n, c.song_time, &view))
                };
                let color = if level.mods.chroma { table.2 } else { None };
                if (table.0, table.1, color) != (c.note_pos, c.note_rot, c.chroma_color) {
                    failures.push(format!("{} note {} at {}: {:?} vs {:?}", e["beatleaderScoreId"], c.note, c.song_time, (table.0, table.1, color), (c.note_pos, c.note_rot, c.chroma_color)));
                }
                checked += 1;
            }
            println!("{} {}: {} cuts, NoteDebrisSpawner::new {ms:.1} ms", e["beatleaderScoreId"], e["category"], spawner.cuts().count());
        }
        println!("cuts checked: {checked}");
        assert!(failures.is_empty(), "{}", failures[..failures.len().min(20)].join("\n"));
    }
}

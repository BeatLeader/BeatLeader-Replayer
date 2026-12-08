use crate::level::Level;
use crate::replay::Tracked;
use crate::unity_math::{d, st};
use glam::Vec3;

/// SliderController._closeInteractionSaberPosSmoothParam on the slider prefabs
pub(super) const ATTRACTION_SMOOTH: f32 = 4.0;

/// Time.fixedDeltaTime.
pub(super) const FIXED_DELTA: f32 = 0.02;

pub(super) const ATTRACTION_HISTORY: usize = 48;

/// Saber.GetSaberInteractionPoint: 0.7 along the blade (local +z 0..1).
pub(super) const INTERACTION_POINT: f32 = 0.7;

#[derive(Clone, Debug, Default)]
pub struct RunClock {
    /// Per FixedUpdate in order, the beatmap callbacks' song time it saw
    pub cuts: Vec<f32>,
    pub frames: Vec<f32>,
    pub steps: Vec<(f32, usize)>,
    /// (capture song time, TimeHelper.InterpolationFactor).
    pub interp: Vec<(f32, f32)>,
}

impl RunClock {
    pub(super) fn delivery_time(&self, t: f32) -> f32 {
        let k = self.frames.partition_point(|&x| x < t);
        self.frames.get(k).copied().unwrap_or(t)
    }

    pub(super) fn frame_before(&self, t: f32) -> f32 {
        let k = self.frames.partition_point(|&x| x < t);
        if k > 0 {
            self.frames[k - 1]
        } else {
            t
        }
    }
}

/// Per-frame cache of the fixed-step saber samples (both hands share the steps)
#[derive(Default)]
pub(crate) struct AttractionCache {
    pub(super) key: Option<(u32, usize)>,
    pub(super) base: usize,
    pub(super) samples: [Vec<Option<Vec3>>; 2],
    pub(crate) run_clock: Option<RunClock>,
}

pub(super) fn interaction_point(level: &Level, left: bool, t: f32) -> Option<Vec3> {
    let p = level
        .replay
        .pose_at(t, if left { Tracked::Left } else { Tracked::Right })?;
    Some(p.position + p.rotation * Vec3::new(0.0, 0.0, INTERACTION_POINT))
}

/// SliderController._closeSmoothedSaberInteractionPos: cur
pub(super) fn attraction_point(
    level: &Level,
    cache: &mut AttractionCache,
    left: bool,
    now: f32,
    spawn_time: f32,
) -> Option<Vec3> {
    let track = &level.replay;
    if !track.has_frames() {
        return None;
    }
    let clock = cache.run_clock.take();
    let p = attraction_point_with(level, cache, clock.as_ref(), left, now, spawn_time);
    cache.run_clock = clock;
    p
}

pub(super) fn attraction_point_with(
    level: &Level,
    cache: &mut AttractionCache,
    clock: Option<&RunClock>,
    left: bool,
    now: f32,
    spawn_time: f32,
) -> Option<Vec3> {
    let track = &level.replay;
    let span = FIXED_DELTA * track.time_scale;
    let (n, interp) = match clock.filter(|c| !c.cuts.is_empty()) {
        Some(c) => {
            let n = c
                .steps
                .iter()
                .find(|s| (s.0 - now).abs() < 0.01)
                .map_or_else(
                    || c.cuts.partition_point(|&x| x < now - 1e-4),
                    |s| s.1.min(c.cuts.len()),
                );
            (
                n,
                c.interp
                    .iter()
                    .find(|s| (s.0 - now).abs() < 0.01)
                    .map_or(1.0, |s| s.1),
            )
        }
        None => {
            let last = (d(now) / d(span) + 1e-9).floor().max(-1.0) as i64;
            (
                (last + 1).max(0) as usize,
                (((d(now) - last as f64 * d(span)) / d(span)) as f32).clamp(0.0, 1.0),
            )
        }
    };
    let frame_before = |t: f32| clock.map_or_else(|| track.frame_before(t), |c| c.frame_before(t));
    let cut_of = |k: usize| match clock.filter(|c| !c.cuts.is_empty()) {
        Some(c) => c.cuts[k],
        None => frame_before(st(k as f64 * d(span))),
    };
    let init_frame = clock.map_or_else(
        || track.delivery_time(spawn_time),
        |c| c.delivery_time(spawn_time),
    );

    let hand = if left { 0 } else { 1 };
    let base = n.saturating_sub(ATTRACTION_HISTORY + 1);
    let frame_key = (now.to_bits(), n);
    if cache.key != Some(frame_key) {
        cache.key = Some(frame_key);
        cache.base = base;
        for s in cache.samples.iter_mut() {
            s.clear();
            s.resize(n - base, None);
        }
    }
    let mut sample = |k: usize| -> Option<Vec3> {
        if k >= cache.base && k < n {
            let slot = &mut cache.samples[hand][k - cache.base];
            if slot.is_none() {
                *slot = interaction_point(level, left, frame_before(cut_of(k)));
            }
            return *slot;
        }
        interaction_point(level, left, frame_before(cut_of(k)))
    };

    let mut first = n;
    while first > 0 && n - first < ATTRACTION_HISTORY && cut_of(first - 1) >= init_frame {
        first -= 1;
    }
    let truncated = first > 0 && cut_of(first - 1) >= init_frame;
    let start = if truncated {
        sample(first - 1)?
    } else {
        interaction_point(level, left, frame_before(init_frame))?
    };
    let mut cur = start;
    let mut prev = start;
    for k in first..n {
        let p = sample(k)?;
        prev = cur;
        cur = cur + (p - cur) * (1.0 / ATTRACTION_SMOOTH);
    }
    Some(prev + (cur - prev) * interp)
}

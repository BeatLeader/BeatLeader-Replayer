//! The Motion Presets' drivers: FloatTextureProcessor3DPresetEffectTarget and FloatTextureProcessor3DParameterEffectTarget.
//!
//! Every FloatFx target gets SetValue(0) at FloatFxGroupEffectManager.Start, then SetValue at each of its events and
//! every frame of a tween toward an eased next event. The preset target sets `activePresetIndex` =
//! RoundToInt(|lerp(min, max, (v + 1) / 2)|); a parameter target's write lands in the preset active at the next
//! TextureProcessor3D.LateUpdate and stays there (`_presetArray` is mutable). So the state at a song time replays the
//! writes in order: at each event instant the tweening targets' values reach the preset active before it, then the
//! preset index moves, then every target writing at the instant lands in the new active preset.

use super::v3::{fx_at, FxEv};
use crate::motion_presets::{round_to_int, set_parameter, Preset, TextureProcessor3D};

/// A FloatTextureProcessor3D*EffectTarget's fx timeline and bounds.
#[derive(Clone, Debug)]
pub(crate) struct Driver {
    /// None: no events, only the Start write.
    pub timeline: Option<usize>,
    pub min: f32,
    pub max: f32,
    /// Parameter targets: (channel 0-3, TextureProcessor3DParameter).
    pub parameter: Option<(usize, i32)>,
}

impl Driver {
    fn value(&self, timelines: &[Vec<FxEv>], t: f32) -> f32 {
        let mut c = 0;
        let v = self.timeline.map_or(0.0, |tl| fx_at(&timelines[tl], t, &mut c));
        self.min + (self.max - self.min) * 0.5 * (v + 1.0)
    }

    /// A parameter target's write into a preset.
    fn write(&self, preset: &mut Preset, value: f32) {
        let (c, k) = self.parameter.unwrap_or((0, -1));
        set_parameter(&mut preset[c.min(3)], k, value);
    }

    /// Writes at `t`: an event exactly at `t`, or a tween toward an eased next event in progress at `t`.
    fn writes_at(&self, timelines: &[Vec<FxEv>], t: f32) -> bool {
        let Some(tl) = self.timeline else { return false };
        let list = &timelines[tl];
        let i = list.partition_point(|e| e.t <= t);
        if i == 0 {
            return false;
        }
        list[i - 1].t == t || list.get(i).is_some_and(|n| n.ease != -1 && t < n.t)
    }

    /// Tweening between `from` and the next instant: the event active after `from` tweens toward an eased next one.
    fn tweens_after(&self, timelines: &[Vec<FxEv>], from: f32) -> bool {
        let Some(tl) = self.timeline else { return false };
        let list = &timelines[tl];
        let i = list.partition_point(|e| e.t <= from);
        i > 0 && list.get(i).is_some_and(|n| n.ease != -1)
    }
}

pub(crate) struct MotionPresetsRt {
    pub tp: TextureProcessor3D,
    pub preset: Option<Driver>,
    pub params: Vec<Driver>,
    /// Every event time of the drivers, ascending, deduplicated.
    instants: Vec<f32>,
    /// The state after the instants before index `.0` (forward play resumes from it): presets, active preset.
    cache: Option<(usize, Vec<Preset>, usize)>,
    /// The volume of the last frame (AnimateTextures keeps it without input textures).
    volume: Vec<[f32; 4]>,
}

impl MotionPresetsRt {
    pub fn new(tp: TextureProcessor3D, preset: Option<Driver>, params: Vec<Driver>, timelines: &[Vec<FxEv>]) -> MotionPresetsRt {
        let mut instants: Vec<f32> = preset.iter().chain(params.iter()).filter_map(|d| d.timeline).flat_map(|tl| timelines[tl].iter().map(|e| e.t)).collect();
        instants.sort_by(f32::total_cmp);
        instants.dedup();
        let cells = tp.cells();
        MotionPresetsRt { tp, preset, params, instants, cache: None, volume: vec![[0.0; 4]; cells] }
    }

    fn active_at(&self, timelines: &[Vec<FxEv>], t: f32, current: usize) -> usize {
        let n = self.tp.presets.len();
        match &self.preset {
            Some(d) if n > 0 => (round_to_int(d.value(timelines, t).abs()).max(0) as usize).min(n - 1),
            _ => current,
        }
    }

    /// The Start state: the serialized presets and every target's SetValue(0).
    fn start(&self) -> (Vec<Preset>, usize) {
        let mut presets = self.tp.presets.clone();
        let n = presets.len();
        let active = match &self.preset {
            Some(d) if n > 0 => (round_to_int((d.min + (d.max - d.min) * 0.5).abs()).max(0) as usize).min(n - 1),
            _ => self.tp.active_preset.min(n.saturating_sub(1)),
        };
        if let Some(p) = presets.get_mut(active) {
            for d in &self.params {
                d.write(p, d.min + (d.max - d.min) * 0.5);
            }
        }
        (presets, active)
    }

    /// The lookup volume at `t` (rgba = channels A-D per cell, x fastest).
    pub fn frame(&mut self, timelines: &[Vec<FxEv>], t: f32, out: &mut Vec<[f32; 4]>) {
        let upto = self.instants.partition_point(|&x| x <= t);
        let (mut k, mut presets, mut active) = match self.cache.take() {
            Some((k, p, a)) if k <= upto => (k, p, a),
            _ => {
                let (p, a) = self.start();
                (0, p, a)
            }
        };
        while k < upto {
            let tau = self.instants[k];
            let prev = if k == 0 { f32::NEG_INFINITY } else { self.instants[k - 1] };
            // the frames before the instant: the tweening targets' last values reach the preset active then
            if let Some(p) = presets.get_mut(active) {
                for d in self.params.iter().filter(|d| d.tweens_after(timelines, prev)) {
                    d.write(p, d.value(timelines, tau));
                }
            }
            active = self.active_at(timelines, tau, active);
            if let Some(p) = presets.get_mut(active) {
                for d in self.params.iter().filter(|d| d.writes_at(timelines, tau)) {
                    d.write(p, d.value(timelines, tau));
                }
            }
            k += 1;
        }
        self.cache = Some((k, presets.clone(), active));
        // this frame: the preset index (a tweening preset target moves it between instants) and the tweens in progress
        let active = self.active_at(timelines, t, active);
        if let Some(p) = presets.get_mut(active) {
            for d in self.params.iter().filter(|d| d.writes_at(timelines, t)) {
                d.write(p, d.value(timelines, t));
            }
            self.tp.animate(p, t, &mut self.volume);
        }
        out.clear();
        out.extend_from_slice(&self.volume);
    }
}

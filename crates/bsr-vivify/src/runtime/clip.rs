use crate::pack::{AnimTarget, AnimatorState, Clip, Node, PackTables};

pub fn eval_curve(keys: &[f32], t: f32) -> f32 {
    let n = keys.len() / 5;
    if n == 0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0usize, n);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if keys[mid * 5] <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let k = &keys[lo * 5..lo * 5 + 5];
    // a streamed clip's first frame sits at -infinity
    let d = if k[0].is_finite() {
        (t - k[0]).max(0.0)
    } else {
        0.0
    };
    ((k[1] * d + k[2]) * d + k[3]) * d + k[4]
}

pub fn clip_time(clip: &Clip, state: &AnimatorState, elapsed: f32) -> f32 {
    let len = (clip.stop - clip.start).max(1e-6);
    let x = elapsed * state.speed + state.cycle_offset * len;
    if state.looped || clip.looped {
        clip.start + x.rem_euclid(len)
    } else {
        clip.start + x.clamp(0.0, len)
    }
}

/// Vivify song-synchronizes only the ParticleSystems active when a prefab spawns (SongSynchronize
/// skips inactive children): one switched on later plays on its own clock from its last switch-on.
pub fn last_rise(clip: &Clip, state: &AnimatorState, keys: &[f32], elapsed: f32) -> Option<f32> {
    let n = keys.len() / 5;
    let on = |x: f32| eval_curve(keys, x) > 0.5;
    if n == 0 || elapsed < 0.0 || !on(clip_time(clip, state, elapsed)) {
        return None;
    }
    let len = (clip.stop - clip.start).max(1e-6);
    let speed = if state.speed.abs() > 1e-6 {
        state.speed
    } else {
        return None;
    };
    let looped = state.looped || clip.looped;
    let x_now = elapsed * speed + state.cycle_offset * len;
    let cycle = if looped { (x_now / len).floor() } else { 0.0 };
    let to_elapsed =
        |ct: f32, cyc: f32| ((ct - clip.start) + cyc * len - state.cycle_offset * len) / speed;
    let ct_now = clip_time(clip, state, elapsed);
    let times = |i: usize| keys[i * 5];
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if times(mid) <= ct_now {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let mut i = lo;
    let mut cyc = cycle;
    loop {
        while i > 0 {
            let val_on = keys[(i - 1) * 5 + 4] > 0.5;
            if !val_on {
                let rise = if i < n { times(i) } else { return None };
                let e = to_elapsed(rise.max(clip.start), cyc);
                return (e > 0.0).then_some(e);
            }
            i -= 1;
        }
        if !looped || cyc <= 0.0 || !on(clip.stop - 1e-4) {
            let e = to_elapsed(clip.start, cyc);
            return if cyc > 0.0 && looped && e > 0.0 {
                Some(e)
            } else {
                None
            };
        }
        cyc -= 1.0;
        i = n;
    }
}

pub fn activation<'a>(
    nodes: &[Node],
    animators: &[(usize, usize, std::collections::HashMap<u32, usize>)],
    tables: &PackTables,
    keys: &dyn Fn(usize, usize) -> &'a [f32],
    node: usize,
    elapsed: f32,
) -> f32 {
    let mut best = 0f32;
    let mut n = Some(node);
    while let Some(k) = n {
        for (_, ci, paths) in animators {
            let Some(ctrl) = tables.controllers.get(*ci) else {
                continue;
            };
            for (&hash, _) in paths.iter().filter(|(_, &m)| m == k) {
                for layer in ctrl.layers.iter().filter(|l| l.weight > 0.0) {
                    let Some(state) = layer.states.get(layer.default_state) else {
                        continue;
                    };
                    let Some(clip_index) = state.clip else {
                        continue;
                    };
                    let clip = &tables.clips[clip_index];
                    for (c, _) in clip
                        .curves
                        .iter()
                        .enumerate()
                        .filter(|(_, cv)| cv.path == hash && cv.target == AnimTarget::Active)
                    {
                        if let Some(r) = last_rise(clip, state, keys(clip_index, c), elapsed) {
                            best = best.max(r);
                        }
                    }
                }
            }
        }
        n = nodes.get(k).and_then(|x| x.parent);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_times() {
        let clip = Clip {
            name: String::new(),
            start: 0.0,
            stop: 10.0,
            looped: false,
            curves: vec![],
            pptr: vec![],
            sprites: vec![],
            frames: vec![],
        };
        let held = AnimatorState {
            name: String::new(),
            clip: Some(0),
            speed: 1.0,
            cycle_offset: 0.0,
            looped: false,
            transitions: vec![],
            speed_param: None,
        };
        let looped = AnimatorState {
            looped: true,
            ..held.clone()
        };
        assert_eq!(clip_time(&clip, &held, 12.0), 10.0);
        assert_eq!(clip_time(&clip, &looped, 12.0), 2.0);
        assert_eq!(clip_time(&clip, &held, -1.0), 0.0);
    }

    #[test]
    fn activity_rises() {
        let keys = [
            0.0, 0.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 1.0, 6.0, 0.0, 0.0, 0.0, 0.0, 8.0, 0.0,
            0.0, 0.0, 1.0,
        ];
        let clip = Clip {
            name: String::new(),
            start: 0.0,
            stop: 10.0,
            looped: false,
            curves: vec![],
            pptr: vec![],
            sprites: vec![],
            frames: vec![],
        };
        let held = AnimatorState {
            name: String::new(),
            clip: Some(0),
            speed: 1.0,
            cycle_offset: 0.0,
            looped: false,
            transitions: vec![],
            speed_param: None,
        };
        assert_eq!(last_rise(&clip, &held, &keys, 3.0), None);
        assert_eq!(last_rise(&clip, &held, &keys, 5.0), Some(4.0));
        assert_eq!(last_rise(&clip, &held, &keys, 7.0), None);
        assert_eq!(last_rise(&clip, &held, &keys, 9.5), Some(8.0));
        assert_eq!(last_rise(&clip, &held, &keys, 30.0), Some(8.0));
        let on = [0.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(last_rise(&clip, &held, &on, 5.0), None);
        let looped = AnimatorState {
            looped: true,
            ..held.clone()
        };
        assert_eq!(last_rise(&clip, &looped, &keys, 12.0), None);
        assert_eq!(last_rise(&clip, &looped, &keys, 18.5), Some(18.0));
        let wrap = [
            0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 0.0, 0.0, 7.0, 0.0, 0.0, 0.0, 1.0,
        ];
        assert_eq!(last_rise(&clip, &looped, &wrap, 11.0), Some(7.0));
        let fast = AnimatorState {
            speed: 2.0,
            ..held.clone()
        };
        assert_eq!(last_rise(&clip, &fast, &keys, 4.5), Some(4.0));
    }
}

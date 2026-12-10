//! [`bsr_ext::FrameInput::target_fps`] where the host can't read the display's refresh rate: the
//! ReeSabers editor's CalculateTargetFramerate (its WebGL build samples the requestAnimationFrame
//! cadence), once, with the PC game's clamp (FramerateManager: 60..244; the editor's 240).

const WAIT: f64 = 2.0;
const FRAMES: usize = 30;
/// PluginState.TargetFps before a host sets it.
pub const DEFAULT_TARGET_FPS: i32 = 60;
pub const MIN_TARGET_FPS: i32 = 60;
pub const MAX_TARGET_FPS: i32 = 244;

#[derive(Clone, Debug, Default)]
pub struct TargetFpsProbe {
    start: Option<f64>,
    last: Option<f64>,
    frames: usize,
    deltas: Vec<f32>,
    done: bool,
    value: Option<i32>,
}

impl TargetFpsProbe {
    /// A presented frame at `now` (wall seconds): the measured value once known.
    pub fn frame(&mut self, now: f64) -> Option<i32> {
        if self.done {
            return self.value;
        }
        let start = *self.start.get_or_insert(now);
        let last = self.last.replace(now);
        if now - start < WAIT {
            return None;
        }
        if let Some(last) = last {
            let dt = (now - last) as f32;
            self.frames += 1;
            // stalls and first-frame outliers
            if (1e-6..=0.2).contains(&dt) {
                self.deltas.push(dt);
            }
        }
        if self.frames < FRAMES {
            return None;
        }
        self.done = true;
        self.value = interquartile_rate(&mut self.deltas);
        self.value
    }
}

/// 1 / the interquartile mean of frame intervals (seconds), clamped and rounded; None without any.
pub fn interquartile_rate(deltas: &mut [f32]) -> Option<i32> {
    if deltas.is_empty() {
        return None;
    }
    deltas.sort_by(f32::total_cmp);
    let trim = deltas.len() / 4;
    let kept = &deltas[trim..deltas.len() - trim];
    let mean = kept.iter().sum::<f32>() / kept.len() as f32;
    let fps = (1.0 / mean).clamp(MIN_TARGET_FPS as f32, MAX_TARGET_FPS as f32);
    Some(fps.round_ties_even() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames `steps` apart after the one at `from`.
    fn run(probe: &mut TargetFpsProbe, from: f64, steps: &[f64]) -> (f64, Option<i32>) {
        let mut now = from;
        let mut value = None;
        for &dt in steps {
            now += dt;
            value = probe.frame(now);
        }
        (now, value)
    }

    fn started(at: f64) -> TargetFpsProbe {
        let mut p = TargetFpsProbe::default();
        assert_eq!(p.frame(at), None);
        p
    }

    #[test]
    fn measures_once_after_two_seconds() {
        let mut p = started(10.0);
        // the frame that ends the wait is the first of the 30 (a stall: no sample)
        let (now, v) = run(&mut p, 10.0, &[1.0, 1.0]);
        assert_eq!(v, None);
        let mut steps = vec![1.0 / 144.0; 29];
        // dropped frames stay out of the mean
        steps[3] = 2.0 / 144.0;
        steps[9] = 3.0 / 144.0;
        let (now, v) = run(&mut p, now, &steps[..28]);
        assert_eq!(v, None);
        let (now, v) = run(&mut p, now, &steps[28..]);
        assert_eq!(v, Some(144));
        // never again: a later rate change keeps the session's value
        let (_, v) = run(&mut p, now, &[1.0 / 60.0; 200]);
        assert_eq!(v, Some(144));
    }

    #[test]
    fn clamps_like_framerate_manager() {
        let mut p = started(0.0);
        assert_eq!(run(&mut p, 0.0, &[1.0 / 30.0; 100]).1, Some(MIN_TARGET_FPS));
        let mut p = started(0.0);
        assert_eq!(
            run(&mut p, 0.0, &[1.0 / 360.0; 800]).1,
            Some(MAX_TARGET_FPS)
        );
    }

    #[test]
    fn only_stalls_keep_the_default() {
        let mut p = started(0.0);
        assert_eq!(run(&mut p, 0.0, &[0.5; 40]).1, None);
    }
}

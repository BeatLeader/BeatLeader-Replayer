use super::ParticleScene;
use crate::sim::{path_frame, MAX_PARTICLE_DT};

const MAX_PROFILE_FRAMES: usize = 1 << 17;

pub(super) fn profile_integral(step: f64, prefix: &[f64], t: f64) -> f64 {
    let x = (t / step).max(0.0);
    let j = x.floor() as usize;
    if j + 1 >= prefix.len() {
        let n = prefix.len() - 1;
        let last = if n > 0 {
            (prefix[n] - prefix[n - 1]) / step
        } else {
            0.0
        };
        return prefix[n] + last * (x - n as f64) * step;
    }
    prefix[j] + (prefix[j + 1] - prefix[j]) * (x - j as f64)
}

impl ParticleScene {
    pub(super) fn schedule_steps(&mut self, i: usize, tau: f64) {
        let system = &mut self.systems[i];
        let sim = &mut system.sim;
        if sim.path_step().is_none() && !sim.steps_noise() {
            sim.step_schedule.clear();
            return;
        }
        let origin = (sim.prewarm_span, sim.force_origin);
        if !system.run_frames.is_empty() {
            sim.step_schedule.set_run_frames(origin, &system.run_frames);
            return;
        }
        let Some((step, _, prefix)) = system.speed_profile.as_ref() else {
            sim.step_schedule.clear();
            return;
        };
        let until = tau + sim.orbit_lead() + MAX_PARTICLE_DT;
        if sim.step_schedule.covers(origin, until) {
            return;
        }
        let (frame, since) = (path_frame(), sim.force_origin);
        let start = profile_integral(*step, prefix, since);
        let n = prefix.len() - 1;
        let profile_end = n as f64 * step;
        let stalls = n == 0 || prefix[n] <= prefix[n - 1];
        let mut ends = Vec::new();
        let mut complete = false;
        while ends.len() < MAX_PROFILE_FRAMES {
            let t = since + (ends.len() + 1) as f64 * frame;
            let end = profile_integral(*step, prefix, t) - start + origin.0;
            ends.push(end);
            if t > profile_end && stalls {
                complete = true;
                break;
            }
            if end > until + 1.0 {
                break;
            }
        }
        sim.step_schedule.set(origin, &ends, complete);
    }
}

#[cfg(test)]
mod tests {
    use crate::scene::{NodePose, NodeView, ParticleScene};
    use glam::{Mat4, Vec3};
    use serde_json::json;

    #[test]
    fn a_profiled_speed_steps_the_orbit_on_its_frames() {
        let drawn = |speed: f64, profile: Option<f64>| {
            let extras = json!({"psys": {"lengthInSec": 5.0, "looping": false, "playOnAwake": true, "simulationSpeed": speed,
                "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 30.0}, "startSpeed": {"m": 0, "s": 1.0}},
                "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 0.0}, "m_Bursts": [{"countCurve": {"m": 0, "s": 1.0}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]},
                "VelocityModule": {"enabled": true, "orbitalY": {"m": 0, "s": 2.0}, "orbitalOffsetX": {"m": 0, "s": -1.0}, "radial": {"m": 0, "s": 0.3}}}}});
            let views = [NodeView {
                name: "Swirl",
                parent: None,
                extras: &extras,
            }];
            let mut scene = ParticleScene::new(&views, false, 1);
            scene.set_drawn(0, true);
            scene.set_orbital(true);
            if let Some(speed) = profile {
                scene.set_speed_profile(0, 1.0 / 60.0, &[speed; 600]);
            }
            scene.set_control_time(0, Some(3.0));
            scene.debug = Some(Vec::new());
            let pose = |_: u32| NodePose {
                world: Mat4::IDENTITY,
                local_scale: Vec3::ONE,
                visible: true,
            };
            let (mut out, mut ranges) = (Vec::new(), Vec::new());
            scene.frame_history(3.0, &pose, None, &mut out, &mut ranges);
            scene.debug.take().unwrap()[0].3
        };
        let off =
            |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
        let (tagged, profiled, plain) =
            (drawn(18.0, None), drawn(1.0, Some(18.0)), drawn(1.0, None));
        assert!(off(tagged, profiled) < 1e-9, "{tagged:?} {profiled:?}");
        assert!(off(plain, profiled) > 0.01, "{plain:?} {profiled:?}");
    }

    #[test]
    fn run_frames_step_the_path() {
        let drawn = |frames: Option<Vec<f64>>| {
            let extras = json!({"psys": {"lengthInSec": 5.0, "looping": false, "playOnAwake": true,
                "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 30.0}, "startSpeed": {"m": 0, "s": 0.0}},
                "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 0.0}, "m_Bursts": [{"countCurve": {"m": 0, "s": 1.0}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]},
                "VelocityModule": {"enabled": true, "x": {"m": 0, "s": 2.0}, "orbitalOffsetZ": {"m": 0, "s": 1.0}, "radial": {"m": 0, "s": -1.5}}}}});
            let views = [NodeView {
                name: "Side",
                parent: None,
                extras: &extras,
            }];
            let mut scene = ParticleScene::new(&views, false, 1);
            scene.set_drawn(0, true);
            scene.set_orbital(true);
            if let Some(frames) = frames {
                scene.set_run_frames(0, &frames);
            }
            scene.set_control_time(0, Some(3.0));
            scene.debug = Some(Vec::new());
            let pose = |_: u32| NodePose {
                world: Mat4::IDENTITY,
                local_scale: Vec3::ONE,
                visible: true,
            };
            let (mut out, mut ranges) = (Vec::new(), Vec::new());
            scene.frame_history(3.0, &pose, None, &mut out, &mut ranges);
            scene.debug.take().unwrap()[0].3
        };
        let off =
            |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
        let frames = |n: usize, h: f64| Some((1..=n).map(|k| k as f64 * h).collect::<Vec<_>>());
        let (plain, even) = (drawn(None), drawn(frames(270, 1.0 / 90.0)));
        let (long, quarters) = (drawn(frames(3, 1.0)), drawn(frames(12, 0.25)));
        assert!(off(plain, even) < 1e-9, "{plain:?} {even:?}");
        assert!(off(long, quarters) < 1e-9, "{long:?} {quarters:?}");
        assert!(off(plain, long) > 0.01, "{plain:?} {long:?}");
    }
}

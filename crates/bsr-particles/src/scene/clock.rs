use super::ParticleScene;
use crate::sim::DumpParticle;
use std::collections::HashMap;

/// The env scene's play time at song 0 (game seconds), the harness dumps' median.
pub const ENV_SCENE_LEAD: f64 = 0.476;

/// The default anchor: the env systems' Play at song −0.45 s in undisturbed play.
const ANCHOR_SYSTEM: &str = "BigSmokePS";
const SCENE_PLAY_SONG: f64 = -0.45;

pub struct DumpAnchor<'a> {
    pub seed: u32,
    pub clock: f64,
    pub origin: f64,
    pub particles: &'a [DumpParticle],
    pub frames: &'a [f64],
}

/// The pcref handoffs (None / 0 in normal viewing).
#[derive(Clone, Debug, Default)]
pub struct ClockParams {
    /// ParticleSystem.time minus the song time.
    pub particle_clock_offset: Option<f64>,
    pub reference: Option<(String, f64)>,
    /// Snaps every frame to the anchor's grid step (None: the time asked).
    pub reference_time: Option<f64>,
    pub shader_clock_offset: Option<f64>,
    /// The level clock's run past the song since the run's first capture.
    pub harness_drift: f64,
}

/// [age, life, size, rotDeg] in any order.
#[derive(Clone, Debug)]
pub struct SeedRef {
    pub seed: Option<u32>,
    pub particles: Vec<[f64; 4]>,
}

/// Recorded Time.deltaTime, NaN where unrecorded.
#[derive(Clone, Debug, Default)]
pub struct FrameTimes {
    pub times: Vec<f64>,
    pub delta_times: Vec<f64>,
    pub freeze_time: Option<f64>,
}

impl ParticleScene {
    fn find_named(&self, name: &str, rate_only: bool) -> Option<usize> {
        self.systems.iter().position(|s| {
            s.name == name
                && s.parent.is_none()
                && s.event_spawn.is_none()
                && (!rate_only || s.sim.rate_const > 0.0)
        })
    }

    /// A reference particle moves it to put that system's emission grid that age behind the clock.
    pub fn clock_offset(&self, song_time: Option<f64>) -> f64 {
        let clock = &self.clock;
        let base = match clock.particle_clock_offset {
            Some(offset) => offset,
            None => {
                if clock.reference.is_none() && clock.shader_clock_offset.is_none() {
                    return self.anchored_offset(ENV_SCENE_LEAD);
                }
                let base = clock.shader_clock_offset.unwrap_or(0.0);
                if clock.reference.is_none() {
                    return self.anchored_offset(base);
                }
                base
            }
        };
        let (Some((name, age)), Some(t)) = (&clock.reference, clock.reference_time.or(song_time))
        else {
            return base;
        };
        let Some(i) = self.find_named(name, true) else {
            return base;
        };
        let sim = &self.systems[i].sim;
        let step = 1.0 / sim.rate_const;
        let grid_offset = age + sim.start_delay - t / self.time_scale - sim.prewarm_span;
        grid_offset + ((base - grid_offset) / step + 0.5).floor() * step
    }

    /// Its phase against the song is nearly fixed while the shader clock's lead varies per run.
    fn anchored_offset(&self, base: f64) -> f64 {
        let Some(i) = self.find_named(ANCHOR_SYSTEM, true) else {
            return base;
        };
        let step = 1.0 / self.systems[i].sim.rate_const;
        let grid_offset = -self.scene_play_song();
        grid_offset + ((base - grid_offset) / step + 0.5).floor() * step
    }

    fn scene_play_song(&self) -> f64 {
        SCENE_PLAY_SONG - self.clock.harness_drift
    }

    /// A rate over 30/s batches on the frames: it needs the run's frames and an anchoring dump.
    pub fn setup_game_random(
        &mut self,
        song_time: f64,
        seeds: Option<&HashMap<String, SeedRef>>,
        frames: Option<&FrameTimes>,
    ) -> Vec<String> {
        let mut log = Vec::new();
        let offset = self.clock_offset(Some(song_time));
        let play = -self.scene_play_song();
        for i in 0..self.systems.len() {
            let system = &self.systems[i];
            if system.parent.is_some()
                || system.event_spawn.is_some()
                || system.control_time.is_some()
            {
                continue;
            }
            // same-named systems with one seed draw the same layout (dragons2's lanes)
            let reference = seeds
                .and_then(|m| m.get(&system.path))
                .filter(|r| !r.particles.is_empty())
                .cloned();
            let ages = if system.sim.fast_candidate() && reference.is_some() {
                frames.and_then(|f| self.frame_ages(i, song_time, f))
            } else {
                None
            };
            let system = &mut self.systems[i];
            system.sim.fast_anchored = ages.is_some();
            if !system.sim.game_eligible() {
                continue;
            }
            let seed = reference
                .as_ref()
                .and_then(|r| r.seed)
                .unwrap_or(system.game_seed);
            let rate = system.sim.rate_const;
            let init_offset = ((play - offset) * rate + 0.5).floor() as i64;
            system.sim.set_game_random(Some((seed, init_offset)));
            if let Some(reference) = reference {
                system.sim.set_game_random(Some((seed, 0)));
                let mut particles = reference.particles.clone();
                particles.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let tau = song_time / self.time_scale + offset + system.sim.prewarm_span;
                let window = (240.0 * rate).ceil() as i64 + 64;
                let anchor = match &ages {
                    Some((ages, proof)) => system
                        .sim
                        .game_anchor_frames(&particles, tau, window, ages, *proof),
                    None => system.sim.game_anchor(&particles, tau, window),
                };
                if anchor.is_none() && ages.is_some() {
                    system.sim.set_game_random(None);
                    system.sim.fast_anchored = false;
                } else if anchor.is_none() {
                    system.sim.set_game_random(Some((seed, init_offset)));
                }
                log.push(format!(
                    "{}: game sequence seed {seed}, {}, {} reference particle(s)",
                    system.path,
                    match anchor {
                        Some(emission) => format!(
                            "emission {emission}, time shift {:.3} s, jumps {:?}",
                            system.sim.tau_shift,
                            system
                                .sim
                                .game_sequence
                                .as_ref()
                                .and_then(|g| g.jumps.clone())
                        ),
                        None => "no anchor".into(),
                    },
                    particles.len()
                ));
            }
        }
        self.anchored = true;
        log
    }

    pub fn anchor_dump(&mut self, i: usize, dump: Option<DumpAnchor>) -> String {
        let system = &mut self.systems[i];
        if std::mem::take(&mut system.dump_burst) {
            system.sim.set_game_burst(None);
        }
        let burst = system
            .sim
            .game_burst_seed()
            .map(|seed| format!("{}: game burst draws, seed {seed}", system.path));
        let Some(DumpAnchor {
            seed,
            clock,
            origin,
            particles,
            frames,
        }) = dump
        else {
            system.run_frames.clear();
            system.sim.set_game_random(None);
            return burst.unwrap_or_else(|| format!("{}: hashed draws", system.path));
        };
        system.sim.set_animator_origin(origin);
        if let Some(burst) = burst {
            return burst;
        }
        if system.sim.game_burst_eligible() {
            return match system.sim.anchor_burst_dump(seed, particles) {
                Ok(summary) => {
                    system.dump_burst = true;
                    format!("{}: {summary}", system.path)
                }
                Err(why) => format!("{}: hashed draws ({why})", system.path),
            };
        }
        let span = system.sim.prewarm_span;
        let frames: Vec<f64> = frames.iter().map(|&f| f + span).collect();
        let tau = clock + span;
        system.run_frames.clone_from(&frames);
        self.schedule_steps(i, tau);
        let system = &mut self.systems[i];
        match system.sim.anchor_dump(seed, tau, particles, &frames) {
            Ok(summary) => format!("{}: {summary}", system.path),
            Err(why) => format!("{}: hashed draws ({why})", system.path),
        }
    }

    pub fn set_run_frames(&mut self, i: usize, frames: &[f64]) {
        let system = &mut self.systems[i];
        let span = system.sim.prewarm_span;
        system.run_frames = frames.iter().map(|&f| f + span).collect();
    }

    /// ages[0] = 0: the crossing frame's full Time.deltaTime counts; song steps before the records.
    fn frame_ages(&self, i: usize, song_time: f64, frames: &FrameTimes) -> Option<(Vec<f64>, f64)> {
        let times = &frames.times;
        if times.len() < 2 {
            return None;
        }
        let t = frames.freeze_time.unwrap_or(song_time);
        let crossing = times.partition_point(|&x| x < t);
        let life_max = self.systems[i].sim.life_max;
        let mut ages = vec![0.0];
        let (mut age, mut proof, mut exact) = (0.0, 0.0, true);
        let mut k = crossing.min(times.len() - 1);
        while k >= 1 && age < life_max + 1.0 {
            let dt = frames.delta_times.get(k).copied().unwrap_or(f64::NAN);
            exact = exact && dt.is_finite();
            age += if dt.is_finite() {
                dt
            } else {
                (times[k] - times[k - 1]) / self.time_scale
            };
            ages.push(age);
            if exact {
                proof = age;
            }
            k -= 1;
        }
        Some((ages, proof))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::NodeView;
    use crate::sim::BURST_INDEX_BASE;
    use serde_json::json;

    fn dump(seed: u32, clock: f64, particles: &[DumpParticle]) -> Option<DumpAnchor<'_>> {
        Some(DumpAnchor {
            seed,
            clock,
            origin: 0.0,
            particles,
            frames: &[],
        })
    }

    fn burst_tag(auto: bool) -> serde_json::Value {
        json!({"psys": {"lengthInSec": 5.0, "looping": false, "playOnAwake": true, "autoRandomSeed": auto, "randomSeed": 7,
            "modules": {"InitialModule": {"maxNumParticles": 100.0, "startLifetime": {"m": 0, "s": 5.0}, "startSpeed": {"m": 0, "s": 1.0}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 0.0}, "m_Bursts": [{"countCurve": {"m": 0, "s": 12.0}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]}}}})
    }

    #[test]
    fn an_auto_seeded_burst_draws_from_the_dump_seed_until_the_next_anchor() {
        let (auto, fixed) = (burst_tag(true), burst_tag(false));
        let views = [
            NodeView {
                name: "Explosion",
                parent: None,
                extras: &auto,
            },
            NodeView {
                name: "Fixed",
                parent: None,
                extras: &fixed,
            },
        ];
        let mut scene = ParticleScene::new(&views, false, 1);
        let seed = 1_774_202_538u32;
        let sim = &mut scene.systems[0].sim;
        assert!(sim.set_game_burst(Some(seed)));
        let parts: Vec<DumpParticle> = [0u64, 5, 11]
            .iter()
            .map(|&q| DumpParticle {
                age: 0.3,
                life: 5.0,
                random_seed: Some(sim.random_seed_of(BURST_INDEX_BASE + q, 0.0)),
                ..Default::default()
            })
            .collect();
        sim.set_game_burst(None);
        let log = scene.anchor_dump(0, dump(seed, 0.3, &parts));
        assert!(
            log.ends_with("dump seed 1774202538: 3 of 3 listed found"),
            "{log}"
        );
        assert_eq!(scene.systems[0].sim.game_burst_seed(), Some(seed));
        let log = scene.anchor_dump(0, dump(seed ^ 1, 0.3, &parts));
        assert!(log.contains("hashed draws (dump seed"), "{log}");
        assert_eq!(scene.systems[0].sim.game_burst_seed(), None);
        let blind: Vec<DumpParticle> = parts
            .iter()
            .map(|p| DumpParticle {
                random_seed: None,
                ..*p
            })
            .collect();
        let log = scene.anchor_dump(0, dump(seed, 0.3, &blind));
        assert!(
            log.ends_with("hashed draws (the dump shows none of the draws)"),
            "{log}"
        );
        assert_eq!(scene.systems[0].sim.game_burst_seed(), None);
        scene.anchor_dump(0, dump(seed, 0.3, &parts));
        assert!(scene.anchor_dump(0, None).ends_with("hashed draws"));
        assert_eq!(scene.systems[0].sim.game_burst_seed(), None);
        assert_eq!(scene.systems[1].sim.game_burst_seed(), Some(7));
        assert!(scene
            .anchor_dump(1, None)
            .ends_with("game burst draws, seed 7"));
        assert_eq!(scene.systems[1].sim.game_burst_seed(), Some(7));
    }

    #[test]
    fn without_listed_seeds_a_burst_is_proven_by_its_draws_in_buffer_order() {
        let mut tag = burst_tag(true);
        tag["psys"]["modules"]["InitialModule"]["startLifetime"] =
            json!({"m": 3, "n": 2.0, "s": 4.0});
        let views = [NodeView {
            name: "Sky",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        let seed = 897_524_100u32;
        let sim = &mut scene.systems[0].sim;
        assert!(sim.set_game_burst(Some(seed)));
        let mut alive = Vec::new();
        sim.alive(0.3, &mut alive);
        alive.sort_by_key(|a| a.index);
        let parts: Vec<DumpParticle> = alive[..4]
            .iter()
            .map(|a| DumpParticle {
                age: 0.3,
                life: a.life,
                ..Default::default()
            })
            .collect();
        sim.set_game_burst(None);
        let log = scene.anchor_dump(0, dump(seed, 0.3, &parts));
        assert!(
            log.ends_with("4 of 4 listed found in buffer order"),
            "{log}"
        );
        assert_eq!(scene.systems[0].sim.game_burst_seed(), Some(seed));
        let swapped = [parts[1], parts[0], parts[2], parts[3]];
        let log = scene.anchor_dump(0, dump(seed, 0.3, &swapped));
        assert!(
            log.ends_with("2 of 4 listed found in buffer order)"),
            "{log}"
        );
        assert_eq!(scene.systems[0].sim.game_burst_seed(), None);
    }
}

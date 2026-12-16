use serde_json::Value;
use std::collections::HashMap;

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

pub fn particle_handoff(
    freezes: &[(f64, Value)],
    t: f64,
    shader_off: Option<f64>,
    first_off: Option<f64>,
) -> (
    bsr_particles::ClockParams,
    HashMap<String, bsr_particles::SeedRef>,
) {
    let mut clock = bsr_particles::ClockParams {
        shader_clock_offset: shader_off.map(r4),
        ..Default::default()
    };
    if let (Some(a), Some(b)) = (shader_off, first_off) {
        clock.harness_drift = r4(r4(a) - r4(b));
    }
    let mut seeds = HashMap::new();
    let Some((_, dump)) = freezes.iter().find(|(s, _)| (s - t).abs() < 0.01) else {
        return (clock, seeds);
    };
    let systems: Vec<&Value> = dump["components"]["ParticleSystem"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    // SaberBurnMarkSparklePS (PlayersPlace) lives in the environment scene but plays on saber
    // contact
    let mut env: Vec<&Value> = systems
        .iter()
        .copied()
        .filter(|s| {
            let p = s["path"].as_str().unwrap_or("");
            p.split(':').next().unwrap_or("").ends_with("Environment")
                && s["particles"]["isPlaying"].as_bool() == Some(true)
                && !p.contains("/SaberBurnMarksParticles/")
        })
        .collect();
    env.sort_by_key(|s| {
        if s["path"].as_str().unwrap_or("").ends_with("/BigSmokePS") {
            0
        } else {
            1
        }
    });
    if let Some(e0) = env.first() {
        let phase = e0["particles"]["time"].as_f64().unwrap_or(0.0) - t;
        let scene_t = dump["timeHelper"][0]["time"]
            .as_f64()
            .map_or(phase, |x| x - t);
        clock.particle_clock_offset = Some(r4(phase + 5.0 * ((scene_t - phase) / 5.0).round()));
        if let Some(rf) = env.iter().find(|s| {
            s["particles"]["list"]
                .as_array()
                .is_some_and(|l| !l.is_empty())
        }) {
            let name = rf["path"]
                .as_str()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string();
            let age = rf["particles"]["list"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|p| p["age"].as_f64())
                .fold(f64::INFINITY, f64::min);
            clock.reference = Some((name, r4(age)));
            clock.reference_time = Some(t);
        }
    }
    for s in &systems {
        let path = s["path"].as_str().unwrap_or("");
        let (scene_name, sys_path) = path.split_once(':').unwrap_or(("", path));
        let p = &s["particles"];
        let parts: Vec<[f64; 4]> = p["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|q| q.get("localPos").is_some() && q.get("rot").is_some())
            .filter_map(|q| {
                Some([
                    q["age"].as_f64()?,
                    q["life"].as_f64()?,
                    q["size"].as_f64()?,
                    q["rot"].as_f64()?,
                ])
            })
            .collect();
        if !scene_name.ends_with("Environment")
            || p["isPlaying"].as_bool() != Some(true)
            || parts.is_empty()
            || seeds.contains_key(sys_path)
        {
            continue;
        }
        seeds.insert(
            sys_path.to_string(),
            bsr_particles::SeedRef {
                seed: p["randomSeed"].as_u64().map(|x| x as u32),
                particles: parts,
            },
        );
    }
    (clock, seeds)
}

pub const BOMB_DEBRIS_PATH: &str = "BombExplosionEffect/DebrisPS";

/// A ParticleSystem's entry in a freeze dump, by the end of its path.
pub fn particle_system_entry<'a>(dump: &'a Value, path_end: &str) -> Option<&'a Value> {
    dump["components"]["ParticleSystem"]
        .as_array()?
        .iter()
        .find(|entry| {
            entry["path"]
                .as_str()
                .is_some_and(|path| path.ends_with(path_end))
        })
}

/// The run's DebrisPS seed: its SetParticleSystemSeed (_useRandom) takes Environment.TickCount,
/// once a session.
pub fn bomb_debris_seed(freezes: &[(f64, Value)]) -> Option<u32> {
    freezes.iter().find_map(|(_, dump)| {
        let seed =
            particle_system_entry(dump, BOMB_DEBRIS_PATH)?["particles"]["randomSeed"].as_u64()?;
        Some(seed as u32)
    })
}

use super::*;
use serde_json::{json, Value};

mod anchor;
mod anchor_origin;
mod animated;
mod burst_spread;
mod emission;
mod forces;
mod limit_velocity;
mod noise;
mod orbit;
mod prewarm_plan;
mod rotation_by_speed;

fn tag(burst: f64, rate: f64, max: f64, life: f64, duration: f64) -> Value {
    json!({
        "lengthInSec": duration, "looping": true, "playOnAwake": true, "autoRandomSeed": false, "randomSeed": 7,
        "modules": {
            "InitialModule": {"maxNumParticles": max, "startLifetime": {"m": 0, "s": life}, "startSpeed": {"m": 0, "s": 0.0}, "startSize": {"m": 0, "s": 1.0}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": rate}, "m_Bursts": if burst > 0.0 { json!([{"countCurve": {"m": 0, "s": burst}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]) } else { json!([]) }}
        }
    })
}

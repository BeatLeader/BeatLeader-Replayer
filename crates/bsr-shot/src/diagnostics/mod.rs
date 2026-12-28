pub mod debris;
pub mod renders;
pub mod show;
pub mod sparkles;
pub mod survey;

use glam::Vec3;
use serde_json::Value;

fn number(value: &Value) -> f32 {
    value.as_f64().unwrap_or(f64::NAN) as f32
}

/// A dumped [x, y, z], NaN where a component is missing.
fn vec3(value: &Value) -> Vec3 {
    Vec3::new(number(&value[0]), number(&value[1]), number(&value[2]))
}

/// A dumped [x, y, z], None when a component is missing.
fn try_vec3(value: &Value) -> Option<Vec3> {
    Some(Vec3::new(
        value[0].as_f64()? as f32,
        value[1].as_f64()? as f32,
        value[2].as_f64()? as f32,
    ))
}

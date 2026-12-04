use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use egui::Id;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(in crate::ui) enum Motion {
    Full = 0,
    Reduced = 1,
    Off = 2,
}

static MOTION: AtomicU8 = AtomicU8::new(Motion::Full as u8);

const REDUCED_SECONDS: f32 = 0.15;

pub(in crate::ui) fn set_motion(motion: Motion) {
    MOTION.store(motion as u8, Relaxed);
}

pub(in crate::ui) fn motion() -> Motion {
    match MOTION.load(Relaxed) {
        0 => Motion::Full,
        1 => Motion::Reduced,
        _ => Motion::Off,
    }
}

pub(in crate::ui) fn anim(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
    let secs = match motion() {
        Motion::Full => secs,
        Motion::Reduced => secs.min(REDUCED_SECONDS),
        Motion::Off => 0.0,
    };
    ctx.animate_bool_with_time(id, on, secs)
}

/// CSS cubic-bezier(0.2, 0.8, 0.2, 1) for t in 0..1: Newton on x(s) = t, then y(s).
pub(in crate::ui) fn ease(t: f32) -> f32 {
    let (x1, y1, x2, y2) = (0.2f32, 0.8f32, 0.2f32, 1.0f32);
    let bezier = |s: f32, a: f32, b: f32| {
        3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s
    };
    let mut s = t.clamp(0.0, 1.0);
    for _ in 0..8 {
        let x = bezier(s, x1, x2) - t;
        let dx =
            3.0 * x1 * (1.0 - s) * (1.0 - 3.0 * s) + 3.0 * x2 * s * (2.0 - 3.0 * s) + 3.0 * s * s;
        if dx.abs() < 1e-5 {
            break;
        }
        s = (s - x / dx).clamp(0.0, 1.0);
    }
    bezier(s, y1, y2)
}

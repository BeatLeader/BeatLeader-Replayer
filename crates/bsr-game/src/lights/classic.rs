//! The classic environment's own light behaviour: bsr-classic's pack opts in per element, no game environment carries
//! these tags.
//!
//! - Switches with a `classic` block ([`super::v2::Switch::new`]): value 0 tweens from the current color to the off
//!   color over 500 ms linear; 1 / 2 (5 / 6) to the normal color in 5 ms; 3 (7) from the bright color to the normal one
//!   over 500 ms linear; other values change nothing. Every tween starts from the color shown at the event's song time.
//!   The lasers' switches fade out in 5 ms.
//! - [`Twister`] on the ring events 8 and 9.

use super::rng::Mulberry32;
use super::v2::BasicEv;

/// Each pulse (event 8 or 9) sets the twist target: value 0 -> 0.03 + random · 0.25, else min(value · 0.4, 0.4), with
/// a random sign. The twist approaches the target exponentially (1 s time constant); segment s of the ring stack stands
/// at 3 · 1.05^s · twist radians. Closed form: twist(t) = T_k + (c_k - T_k) · e^-(t - t_k) after pulse k. The random
/// draws are a hash of the pulse's time (the harness's fixed random when given).
pub(crate) struct Twister {
    /// (song time, target, the twist at that time)
    pulses: Vec<(f32, f32, f32)>,
}

impl Twister {
    /// `events`: the basic events of types 8 and 9, time-sorted.
    pub fn new(events: &[BasicEv], fixed_random: Option<f32>) -> Twister {
        let mut pulses: Vec<(f32, f32, f32)> = Vec::with_capacity(events.len());
        for e in events {
            let (r1, r2) = match fixed_random {
                Some(p) => (p as f64, p as f64),
                None => {
                    let mut m = Mulberry32::new((super::rng::js_round(e.t as f64 * 1000.0) as i64 as u32) ^ 0x7c1a_55e3);
                    (m.sample(), m.sample())
                }
            };
            let mut target = if e.value == 0 { 0.03 + r1 * 0.25 } else { (e.value as f64 * 0.4).min(0.4) };
            if r2 < 0.5 {
                target = -target;
            }
            let current = Self::at(&pulses, e.t);
            pulses.push((e.t, target as f32, current));
        }
        Twister { pulses }
    }

    fn at(pulses: &[(f32, f32, f32)], t: f32) -> f32 {
        let n = pulses.partition_point(|p| p.0 <= t);
        let Some(&(t0, target, c0)) = n.checked_sub(1).map(|i| &pulses[i]) else { return 0.0 };
        (target as f64 + (c0 as f64 - target as f64) * (-(t as f64 - t0 as f64)).exp()) as f32
    }

    /// Radians at ring 0 / 3.
    pub fn twist(&self, t: f32) -> f32 {
        Self::at(&self.pulses, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f32, value: i32) -> BasicEv {
        BasicEv { t, value, fv: 1.0, ord: 0 }
    }

    #[test]
    fn twister_approaches_its_targets() {
        // fixed random 0.75: positive signs, value 0 -> 0.03 + 0.1875
        let tw = Twister::new(&[ev(1.0, 1), ev(3.0, 0), ev(10.0, 5)], Some(0.75));
        assert_eq!(tw.twist(0.5), 0.0);
        assert_eq!(tw.twist(1.0), 0.0);
        assert!((tw.twist(2.0) - 0.4 * (1.0 - (-1.0f32).exp())).abs() < 1e-5);
        let c3 = 0.4 * (1.0 - (-2.0f32).exp());
        assert!((tw.twist(3.0) - c3).abs() < 1e-5);
        let t0 = 0.03 + 0.25 * 0.75;
        assert!((tw.twist(4.0) - (t0 + (c3 - t0) * (-1.0f32).exp())).abs() < 1e-5);
        // value 5: min(2, 0.4)
        assert!((tw.twist(30.0) - 0.4).abs() < 1e-5);
    }
}

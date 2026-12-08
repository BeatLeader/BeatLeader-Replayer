//! The classic environment's own light behaviour

use super::rng::Mulberry32;
use super::v2::BasicEv;

pub(crate) struct Twister {
    pulses: Vec<(f32, f32, f32)>,
}

impl Twister {
    pub fn new(events: &[BasicEv], fixed_random: Option<f32>) -> Twister {
        let mut pulses: Vec<(f32, f32, f32)> = Vec::with_capacity(events.len());
        for e in events {
            let (r1, r2) = match fixed_random {
                Some(p) => (p as f64, p as f64),
                None => {
                    let mut m = Mulberry32::new(
                        (super::rng::js_round(e.t as f64 * 1000.0) as i64 as u32) ^ 0x7c1a_55e3,
                    );
                    (m.sample(), m.sample())
                }
            };
            let mut target = if e.value == 0 {
                0.03 + r1 * 0.25
            } else {
                (e.value as f64 * 0.4).min(0.4)
            };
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
        let Some(&(t0, target, c0)) = n.checked_sub(1).map(|i| &pulses[i]) else {
            return 0.0;
        };
        (target as f64 + (c0 as f64 - target as f64) * (-(t as f64 - t0 as f64)).exp()) as f32
    }

    pub fn twist(&self, t: f32) -> f32 {
        Self::at(&self.pulses, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f32, value: i32) -> BasicEv {
        BasicEv {
            t,
            value,
            float_value: 1.0,
            ord: 0,
        }
    }

    #[test]
    fn twister_approaches_its_targets() {
        let tw = Twister::new(&[ev(1.0, 1), ev(3.0, 0), ev(10.0, 5)], Some(0.75));
        assert_eq!(tw.twist(0.5), 0.0);
        assert_eq!(tw.twist(1.0), 0.0);
        assert!((tw.twist(2.0) - 0.4 * (1.0 - (-1.0f32).exp())).abs() < 1e-5);
        let c3 = 0.4 * (1.0 - (-2.0f32).exp());
        assert!((tw.twist(3.0) - c3).abs() < 1e-5);
        let t0 = 0.03 + 0.25 * 0.75;
        assert!((tw.twist(4.0) - (t0 + (c3 - t0) * (-1.0f32).exp())).abs() < 1e-5);
        assert!((tw.twist(30.0) - 0.4).abs() < 1e-5);
    }
}

use super::*;
use crate::sim::AnimatedProperty;

fn sim(tag: &Value) -> Sim {
    Sim::new(tag, 1, Rc::new(GameStreams::default()))
}

fn samples(step: f64, until: f64, f: impl Fn(f64) -> f64) -> Vec<[f64; 3]> {
    (0..=(until / step).round() as usize)
        .map(|i| [f(i as f64 * step), 0.0, 0.0])
        .collect()
}

/// A lifetime read at emission: the particles born after the Animator's switch live 3 s.
#[test]
fn start_lifetime_at_emission() {
    let mut s = sim(&tag(0.0, 10.0, 1000.0, 1.0, 5.0));
    let step = 0.1;
    let life = samples(step, 4.0, |t| if t < 1.0 { 1.0 } else { 3.0 });
    s.set_animated(AnimatedProperty::StartLifetime, step, &life, &life)
        .unwrap();
    assert_eq!(s.life_max, 3.0);
    let mut out = Vec::new();
    s.alive(0.85, &mut out);
    assert!(
        !out.is_empty() && out.iter().all(|a| a.life == 1.0),
        "{out:?}"
    );
    out.clear();
    s.alive(3.5, &mut out);
    assert!(out.iter().filter(|a| a.birth >= 1.0).count() >= 20);
    for a in out.iter().filter(|a| a.birth >= 1.0) {
        assert_eq!(a.life, 3.0, "{a:?}");
    }
}

/// Gravity integrated over the Animator's values: a step from 0 to 2 at 1 s.
#[test]
fn gravity_modifier_profile() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["InitialModule"]["gravityModifier"] = json!({"m": 0, "s": 0.0});
    let mut s = sim(&t);
    let step = 0.01;
    let g = samples(step, 6.0, |t| if t < 1.0 { 0.0 } else { 2.0 });
    s.set_animated(AnimatedProperty::GravityModifier, step, &g, &g)
        .unwrap();
    let frame = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let birth = 0.5;
    let p = s.position_at(0, birth, 2.5, 10.0, &frame);
    // 2 for the last 2 s: -g * 2 * 2² / 2, the linear ramp over one step adds ~step
    let want = -GRAVITY * 2.0 * 2.0 * 2.0 / 2.0;
    assert!(
        (p[1] - want).abs() < GRAVITY * 2.0 * 2.0 * step,
        "{p:?} {want}"
    );
    // seek-pure: the same answer after a later query
    let _ = s.position_at(0, birth, 4.0, 10.0, &frame);
    assert_eq!(s.position_at(0, birth, 2.5, 10.0, &frame), p);
}

/// Velocity over lifetime from an Animator: the displacement is the values' integral.
#[test]
fn velocity_profile() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["VelocityModule"] = json!({"enabled": true, "x": {"m": 0, "s": 0.0}, "y": {"m": 0, "s": 1.0}, "z": {"m": 0, "s": 0.0}});
    let mut s = sim(&t);
    let step = 0.01;
    let v: Vec<[f64; 3]> = (0..=600)
        .map(|i| [0.0, if (i as f64) * step < 2.0 { 1.0 } else { 5.0 }, 0.0])
        .collect();
    s.set_animated(AnimatedProperty::Velocity, step, &v, &v)
        .unwrap();
    let frame = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let st = s.state(0, 1.0, 3.0, 10.0, &frame);
    // 1 for 1 s then 5 for 2 s
    assert!(
        (st.position[1] - 11.0).abs() < 5.0 * step,
        "{:?}",
        st.position
    );
    assert!((st.velocity[1] - 5.0).abs() < 1e-9, "{:?}", st.velocity);
}

/// The combinations the sim does not integrate stay as serialized.
#[test]
fn animated_refusals() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["InitialModule"]["gravityModifier"] =
        json!({"m": 1, "s": 1.0, "maxCurve": {"m_Curve": []}});
    let mut s = sim(&t);
    let g = samples(0.1, 1.0, |_| 1.0);
    assert!(s
        .set_animated(AnimatedProperty::GravityModifier, 0.1, &g, &g)
        .is_err());
    assert!(s
        .set_animated(AnimatedProperty::Radial, 0.1, &g, &g)
        .is_err());
}

/// An Animator's speedModifier scales each frame's position step: velocity -5 m/s, 1 then 3.
#[test]
fn speed_modifier_profile() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["VelocityModule"] = json!({"enabled": true, "x": {"m": 0, "s": 0.0}, "y": {"m": 0, "s": 0.0}, "z": {"m": 0, "s": -5.0}, "speedModifier": {"m": 0, "s": 1.0}});
    let mut s = sim(&t);
    let step = 0.01;
    let sm = samples(step, 6.0, |t| if t < 2.0 { 1.0 } else { 3.0 });
    s.set_animated(AnimatedProperty::SpeedModifier, step, &sm, &sm)
        .unwrap();
    let frame = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let st = s.state(0, 1.0, 2.0, 10.0, &frame);
    // 1 over 0.99 s, the one-step ramp, 3 over 1 s
    let want = -5.0 * (0.99 + 0.02 + 3.0);
    assert!((st.position[2] - want).abs() < 1e-6, "{:?}", st.position);
    assert!((st.velocity[2] + 15.0).abs() < 1e-9, "{:?}", st.velocity);
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["VelocityModule"] = json!({"enabled": true, "x": {"m": 0, "s": 0.0}, "y": {"m": 0, "s": 0.0}, "z": {"m": 1, "s": -5.0, "maxCurve": {"m_Curve": []}}});
    assert!(sim(&t)
        .set_animated(AnimatedProperty::SpeedModifier, step, &sm, &sm)
        .is_err());
}

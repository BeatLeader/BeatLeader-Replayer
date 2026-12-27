use super::*;
use std::f64::consts::TAU;

fn shaped(burst: f64, rate: f64, max: f64, shape: Value) -> Sim {
    let mut t = tag(burst, rate, max, 1.0e10, 300.0);
    t["modules"]["ShapeModule"] = shape;
    Sim::new(&t, 1, Rc::new(GameStreams::default()))
}

fn directions(s: &mut Sim, tau: f64) -> Vec<(u64, Vector3)> {
    let frame = SystemFrame::identity([0.0, 0.0, 0.0]);
    let mut out = Vec::new();
    s.alive(tau, &mut out);
    out.sort_by_key(|a| a.index);
    out.iter()
        .map(|a| {
            let st = s.state(a.index, a.birth, a.age, a.life, &frame);
            (a.index, st.direction)
        })
        .collect()
}

fn angle(d: &Vector3) -> f64 {
    d[1].atan2(d[0]).rem_euclid(TAU)
}

/// One burst of 500 round a full circle, 2π / 500 apart from angle 0.
#[test]
fn burst_spread_circle_steps_the_full_arc() {
    let shape = json!({"enabled": true, "type": 10, "radius": {"value": 0.0001, "mode": 0}, "radiusThickness": 0.0, "arc": {"value": 360.0, "mode": 3, "spread": 0.0}});
    let mut s = shaped(500.0, 0.0, 10000.0, shape);
    let dirs = directions(&mut s, 0.06);
    assert_eq!(dirs.len(), 500);
    for (k, d) in &dirs {
        let q = k - BURST_INDEX_BASE;
        let want = (q as f64 * TAU / 500.0).rem_euclid(TAU);
        let diff = (angle(d) - want).abs();
        assert!(diff.min(TAU - diff) < 1e-9, "{q} {} {want}", angle(d));
    }
}

/// A part arc spans its ends: particle i of n at i / (n − 1); a spread snaps down to its steps.
#[test]
fn burst_spread_part_arc_and_spread() {
    let shape = json!({"enabled": true, "type": 10, "radius": {"value": 1.0}, "arc": {"value": 180.0, "mode": 3, "spread": 0.0}});
    let mut s = shaped(5.0, 0.0, 100.0, shape);
    let got: Vec<f64> = directions(&mut s, 0.1)
        .iter()
        .map(|(_, d)| angle(d))
        .collect();
    for (i, a) in got.iter().enumerate() {
        assert!((a - i as f64 * TAU / 8.0).abs() < 1e-9, "{got:?}");
    }
    let shape = json!({"enabled": true, "type": 10, "radius": {"value": 1.0}, "arc": {"value": 180.0, "mode": 3, "spread": 0.5}});
    let mut s = shaped(5.0, 0.0, 100.0, shape);
    let got: Vec<f64> = directions(&mut s, 0.1)
        .iter()
        .map(|(_, d)| angle(d))
        .collect();
    let want = [0.0, 0.0, 0.5, 0.5, 1.0].map(|f| f * TAU / 2.0);
    for (a, w) in got.iter().zip(want) {
        assert!((a - w).abs() < 1e-9, "{got:?}");
    }
}

/// Random arc draws snap to the spread's steps too.
#[test]
fn random_arc_snaps_to_the_spread() {
    let shape = json!({"enabled": true, "type": 10, "radius": {"value": 1.0}, "arc": {"value": 360.0, "mode": 0, "spread": 0.25}});
    let mut s = shaped(64.0, 0.0, 100.0, shape);
    for (_, d) in directions(&mut s, 0.1) {
        let steps = angle(&d) / (TAU / 4.0);
        let near = steps.round();
        assert!(
            (steps - near).abs() < 1e-9 || (near - 4.0).abs() < 1e-9,
            "{steps}"
        );
    }
}

/// An edge's radius in BurstSpread: from −radius to +radius in count − 1 steps.
#[test]
fn burst_spread_edge() {
    let shape =
        json!({"enabled": true, "type": 12, "radius": {"value": 2.0, "mode": 3, "spread": 0.0}});
    let mut s = shaped(5.0, 0.0, 100.0, shape);
    let frame = SystemFrame::identity([0.0, 0.0, 0.0]);
    let mut out = Vec::new();
    s.alive(0.0, &mut out);
    out.sort_by_key(|a| a.index);
    let xs: Vec<f64> = out
        .iter()
        .map(|a| s.position_at(a.index, a.birth, 0.0, a.life, &frame)[0])
        .collect();
    assert_eq!(xs.len(), 5);
    for (i, x) in xs.iter().enumerate() {
        assert!((x - (i as f64 - 2.0)).abs() < 1e-9, "{xs:?}");
    }
}

/// A rate far past the cap fills it in one call, spread evenly.
#[test]
fn burst_spread_rate_fills_the_cap_in_one_call() {
    let shape = json!({"enabled": true, "type": 17, "radius": {"value": 5.0}, "donutRadius": 0.5, "arc": {"value": 360.0, "mode": 3, "spread": 0.0}});
    let mut s = shaped(0.0, 1.0e7, 8.0, shape);
    assert!(s.cap_binds);
    let frame = SystemFrame::identity([0.0, 0.0, 0.0]);
    let mut out = Vec::new();
    s.alive(1.0, &mut out);
    out.sort_by_key(|a| a.index);
    assert_eq!(out.len(), 8);
    for (i, a) in out.iter().enumerate() {
        let p = s.position_at(a.index, a.birth, a.age, a.life, &frame);
        let diff = (p[1].atan2(p[0]).rem_euclid(TAU) - i as f64 * TAU / 8.0).abs();
        assert!(diff.min(TAU - diff) < 1e-6, "{i} {p:?}");
    }
}

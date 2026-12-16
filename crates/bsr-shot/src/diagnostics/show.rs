use bsr_game::{FrameState, Game, LightFrame, LightShow};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn fx(show: &mut LightShow, pack: &bsr_pack::Pack, shots: &[Value], scan: Option<&str>) {
    let fx = show.rig().fx.clone();
    let mut by: BTreeMap<String, Vec<String>> = Default::default();
    for f in &fx {
        let name = pack
            .nodes
            .get(f.target.node as usize)
            .map_or("?", |n| n.name.as_str());
        by.entry(format!("{:?} {:?}", f.kind, f.property))
            .or_default()
            .push(format!("{name}#{}", f.target.instance));
    }
    for (k, v) in &by {
        println!(
            "fx {k}: {} targets, e.g. {:?}",
            v.len(),
            &v[..v.len().min(4)]
        );
    }
    let mut lf = LightFrame::default();
    if let Some(kind) = scan {
        let mut last = String::new();
        let mut t = 0.0;
        while t < 600.0 {
            show.frame(t, &mut lf);
            let (mut mn, mut mx) = (f32::MAX, f32::MIN);
            for (i, f) in fx.iter().enumerate() {
                if format!("{:?}", f.kind).contains(kind) {
                    mn = mn.min(lf.fx[i][0]);
                    mx = mx.max(lf.fx[i][0]);
                }
            }
            let now = format!("{mn:.2}..{mx:.2}");
            if now != last {
                println!("  t {t:.2}: {kind} {now}");
                last = now;
            }
            t += 0.25;
        }
        return;
    }
    for shot in shots {
        let t = shot["songTime"].as_f64().unwrap();
        show.frame(t, &mut lf);
        let mut vals: BTreeMap<String, Vec<f32>> = Default::default();
        for (i, f) in fx.iter().enumerate() {
            vals.entry(format!("{:?} {:?}", f.kind, f.property))
                .or_default()
                .push(lf.fx[i][0]);
        }
        for (k, v) in &vals {
            let (mn, mx) = v
                .iter()
                .fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
            println!("  t {t}: {k} values {mn:.3}..{mx:.3}");
        }
    }
}

pub fn chroma_report(show: &LightShow, details: bool) {
    let (objs, errs) = show.env_objects();
    let rig = show.rig();
    if !objs.is_empty() || !rig.geometry.is_empty() {
        let lights = rig.geometry_units.iter().filter(|u| u.is_some()).count();
        println!(
            "chroma: {} objects, {} entries threw, {} geometry ({} registered lights), {} materials",
            objs.len(),
            errs.len(),
            rig.geometry.len(),
            lights,
            rig.geometry_materials.len()
        );
        if details {
            for e in errs.iter().take(10) {
                println!("  threw: {e}");
            }
            for m in &rig.geometry_materials {
                println!(
                    "  material {:?} {} color {:?} keywords {:?} tracks {:?} glowing {}",
                    m.name, m.shader, m.color, m.keywords, m.tracks, m.glowing
                );
            }
        }
    }
}

pub fn track_sweep(
    game: &mut Game,
    show: &mut LightShow,
    frame: &mut FrameState,
    lf: &mut LightFrame,
    end: f64,
) {
    if let Some(heck) = game.level().heck.clone() {
        let mut cost = Vec::new();
        let mut t = 0.0;
        while t < end {
            game.frame(t, frame);
            show.frame(t, lf);
            let started = std::time::Instant::now();
            show.frame_tracks(&heck, game.track_frame(), lf);
            cost.push((started.elapsed().as_secs_f64() * 1e6, t));
            t += 1.0 / 60.0;
        }
        let mut sorted: Vec<f64> = cost.iter().map(|c| c.0).collect();
        sorted.sort_by(f64::total_cmp);
        let q = |p: f64| sorted[((p * sorted.len() as f64) as usize).min(sorted.len() - 1)];
        println!(
            "track sweep {} frames: p50 {:.0} us p95 {:.0} p99 {:.0} max {:.0}",
            sorted.len(),
            q(0.5),
            q(0.95),
            q(0.99),
            q(1.0)
        );
        cost.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (us, t) in cost.iter().take(12) {
            println!("  {t:.3} s: {us:.0} us");
        }
    }
}

use crate::clocks::{clock_freezes, frame_dts};
use crate::pcref::Pair;
use crate::readback::{mean_diff, read_rgba};
use crate::shots::{Capture, Shots};
use bsr_game::{FrameState, Game, LightFrame, LightShow};
use glam::Vec3;
use serde_json::Value;
use std::collections::BTreeMap;

const SPLIT_ALL: &str =
    "cubes+arrows+glows+bombs+walls+arcs+sabers+debris+beateffect+trails+shockwave+beatlines";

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

pub fn debris_scan(
    game: &Game,
    pair: &Pair,
    frames: &[f32],
    gameclock: Option<&Value>,
    crossing_dts: &[(f64, f32)],
) {
    let settle = pair.captures["settle"].as_u64().unwrap_or(60) as u32;
    let run_clock = (!frames.is_empty()).then(|| bsr_game::objects::debris::RunClock {
        times: frames.to_vec(),
        freezes: clock_freezes(gameclock),
        dts: frame_dts(gameclock, frames, crossing_dts),
    });
    let spawner = bsr_game::objects::debris::NoteDebrisSpawner::new(
        game.level(),
        &pair.replay.notes,
        run_clock,
    );
    let mut states = Vec::new();
    let shots = pair.shots();
    for (k, shot) in shots.iter().enumerate() {
        let t_shot = shot["songTime"].as_f64().unwrap();
        let pose_index = shots[..k]
            .iter()
            .rev()
            .take_while(|s| s["songTime"].as_f64() == Some(t_shot))
            .count() as u32
            + 1;
        let t = frames
            .iter()
            .copied()
            .filter(|&x| x as f64 >= t_shot - 1e-4)
            .fold(f32::INFINITY, f32::min)
            .min((t_shot + 0.1) as f32);
        spawner.frame_frozen(t, (settle + 1) * pose_index, 0.0, &mut states);
        let n_frozen = states.len();
        spawner.frame(t, &mut states);
        println!(
            "debris-scan shot {} t {t_shot}: {} halves live at the crossing, {n_frozen} after the freeze",
            k + 1,
            states.len()
        );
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

pub fn per_render(run: &mut Shots, capture: &Capture) {
    let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
    let diagnostics = &run.options.diagnostics;
    if let Some(count) = diagnostics.render_bench {
        let mut ms = Vec::with_capacity(count);
        for _ in 0..count {
            let c = std::time::Instant::now();
            run.renderer.render(
                &run.gpu.device,
                &run.gpu.queue,
                &capture.target,
                w,
                h,
                t as f32,
            );
            let _ = run.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            ms.push(c.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "render bench shot {n}: {count} frames, median {:.3} ms, p95 {:.3} ms",
            ms[count / 2],
            ms[(count * 95 / 100).min(count - 1)]
        );
    }
    if diagnostics.fire {
        for l in run.renderer.fire_debug(t as f32) {
            println!("  {l}");
        }
    }
    if let (Some(part), Some(particles)) =
        (&diagnostics.particle_states, run.renderer.particles_mut())
    {
        for (i, a, st, wpos) in particles.debug.take().unwrap_or_default() {
            let path = &particles.systems[i].path;
            if path.contains(part.as_str()) {
                println!(
                    "  psys {path} k {} age {:.4} life {:.4} size {:.4?} rot {:.3} deg dir {:.4?} color8 {:?} world {:.3?}",
                    a.index,
                    a.age,
                    a.life,
                    st.size,
                    st.rotation.to_degrees(),
                    st.direction,
                    st.color32,
                    wpos
                );
            }
        }
    }
}

pub fn after_render(run: &mut Shots) {
    let diagnostics = &run.options.diagnostics;
    let renderer = &mut run.renderer;
    let game = &run.game;
    let frame = &run.frame;
    let show = &mut run.show;
    let lf = &mut run.lights;
    let pack = run.pack;
    if diagnostics.debris {
        for s in renderer.objects.debris_states() {
            let w = s.world.w_axis;
            let cut = renderer
                .objects
                .debris()
                .and_then(|d| d.cuts().filter(|c| c.note == s.note).last());
            if let Some(c) = cut {
                println!(
                    "  debris note {} (time {:.4}) {:?} at {:.3?} cutout {:.3}; cut delivered {:.4} (t {:.4}) note pos {:.3?} cut point {:.3?} normal {:.2?} saber dir {:.2?} speed {:.2} move {:.2?} ttn {:.3} half {} plane {:.4?} note rot {:.4?}",
                    s.note,
                    game.level().notes[s.note as usize].time,
                    s.gameplay,
                    [w.x, w.y, w.z],
                    s.cutout,
                    c.delivered_at,
                    c.song_time,
                    c.note_pos.to_array(),
                    c.cut_point.to_array(),
                    c.cut_normal.to_array(),
                    c.saber_dir.to_array(),
                    c.saber_speed,
                    c.move_vec.to_array(),
                    c.time_to_next_color_note,
                    s.half,
                    s.cut_plane.to_array(),
                    c.note_rot.to_array()
                );
            }
        }
    }
    if diagnostics.tiles {
        let tiles = renderer.objects.floor_tile_lights();
        println!("  floor tiles: {} lit", tiles.len());
        for (line, row, c) in tiles.iter().take(12) {
            println!("    line {line} row {row} color {c:.3?}");
        }
    }
    if diagnostics.arcs {
        // the values SliderShaderHelper / SliderController put on the live arcs' blocks
        for a in &frame.arcs {
            let def = &game.level().arcs[a.arc as usize];
            println!(
                "  arc {} head {:.4} tail {:.4} pos {:.4?} tshj {:.6} z_len {:.5} njs {:.3} hjd {:.5} jd {:.4} head_jump {:.5?} attract {} point {:.5?} intensity {:.4} random {:.3} tail_off {:.4}",
                a.arc,
                def.time,
                def.tail_time,
                a.position.to_array(),
                a.time_since_head_jump,
                a.z_length,
                a.njs,
                a.half_jump_duration,
                a.jump_distance,
                a.head_jump.to_array(),
                a.attraction,
                a.attraction_point.to_array(),
                a.intensity,
                a.random,
                a.tail_head_jump_offset_difference
            );
        }
    }
    if diagnostics.walls {
        println!("  fog params {:?}", renderer.fog_params());
        for o in &frame.obstacles {
            println!(
                "  wall {} world scale {:.2?} pos {:.2?} rot {:.3?} size {:.5}x{:.5}x{:.5} render_w {:.5} dissolve {:.3} color {:?}",
                o.obstacle,
                o.world.to_scale_rotation_translation().0.to_array(),
                o.position.to_array(),
                o.rotation.to_array(),
                o.width,
                o.height,
                o.length,
                o.render_width,
                o.dissolve,
                o.chroma_color.map(|c| c.to_array())
            );
        }
    }
    if diagnostics.transforms {
        let rig = show.rig();
        for (i, r) in rig.transforms.iter().enumerate() {
            let (Some(t), Some(rest)) = (lf.transforms.get(i), rig.transform_rest.get(i)) else {
                continue;
            };
            let name = pack
                .nodes
                .get(r.node as usize)
                .map_or("?", |n| n.name.as_str());
            let e = t.rotation.to_euler(glam::EulerRot::YXZ);
            let er = rest.rotation.to_euler(glam::EulerRot::YXZ);
            println!(
                "  tf {i} inst {} node {} {name}: pos {:.3?} rot(yxz deg) {:.2?} (rest {:.3?} {:.2?})",
                r.instance,
                r.node,
                t.translation.to_array(),
                [e.0.to_degrees(), e.1.to_degrees(), e.2.to_degrees()],
                rest.translation.to_array(),
                [er.0.to_degrees(), er.1.to_degrees(), er.2.to_degrees()]
            );
        }
    }
    if diagnostics.time_tracks {
        if let Some(heck) = game.level().heck.as_deref() {
            let n = 200;
            let started = std::time::Instant::now();
            for _ in 0..n {
                show.frame_tracks(heck, game.track_frame(), lf);
            }
            println!(
                "  frame_tracks {:.1} us",
                started.elapsed().as_secs_f64() * 1e6 / n as f64
            );
        }
    }
    if diagnostics.mirror {
        let (plane, drawn) = renderer.debug_mirror();
        println!("  mirror plane {plane:?} drawn {drawn}");
    }
    if diagnostics.chroma {
        println!(
            "  fog {:?}  tube multipliers {}  material colors {:?}",
            lf.fog,
            lf.tube_multipliers.len(),
            lf.material_colors.iter().take(16).collect::<Vec<_>>()
        );
        let rig = show.rig();
        let fwd = renderer.camera.rotation * Vec3::Z;
        let mut shown = 0;
        for (k, g) in rig.geometry.iter().enumerate() {
            let Some(t) = lf.geometry.get(k) else {
                continue;
            };
            let d = t.translation - renderer.camera.position;
            if !g.active
                || rig.geometry_units[k].is_some()
                || d.dot(fwd) <= 0.0
                || d.normalize().dot(fwd) < 0.8
                || shown >= 12
            {
                continue;
            }
            shown += 1;
            println!(
                "  geometry {k} {} {}: pos {:.2?} scale {:.3?} tracks {:?}",
                g.shape,
                rig.geometry_materials[g.material_index].shader,
                t.translation.to_array(),
                t.scale.to_array(),
                g.tracks
            );
        }
    }
    if diagnostics.tubes {
        let fwd = renderer.camera.rotation * Vec3::Z;
        for (name, p, len, c, parts, ovr) in renderer.tube_debug() {
            let d = p - renderer.camera.position;
            if parts == 0 || c[3] <= 0.0 || d.dot(fwd) <= 0.0 {
                continue;
            }
            let ang = d.normalize().dot(fwd).clamp(-1.0, 1.0).acos().to_degrees();
            if ang < 20.0 {
                println!(
                    "  tube {name}: pos {:.1?} scale {:.2?} angle {ang:.1} color {:.2?} parts {parts} ovr {:.2?}",
                    p.to_array(),
                    len.to_array(),
                    c,
                    ovr
                );
            }
        }
    }
    if diagnostics.collisions {
        // every tube a collision / reflection effect drives: world origin, current _length,
        // collisionLength (-1: no hit), flags (1 useCollision, 2 length, 4 start alpha),
        // _startAlpha
        if diagnostics.reflections {
            for l in renderer.reflection_debug() {
                println!("  {l}");
            }
        }
        for (name, p, up, c, hit) in renderer.collision_debug() {
            println!(
                "  coll {name}: pos {:.3?} len {:.3} coll {:.3} flags {} start {:.3} up {:.3?} hit {hit}",
                p.to_array(),
                c[0],
                if c[1] >= f32::MAX { -1.0 } else { c[1] },
                c[2],
                c[3],
                up.to_array()
            );
        }
    }
    if let Some(filter) = &diagnostics.tube_name {
        for (name, p, len, c, parts, ovr) in renderer.tube_debug() {
            if name.contains(filter.as_str()) {
                println!(
                    "  tube {name}: pos {:.1?} scale {:.2?} color {:.3?} parts {parts} ovr {:.2?}",
                    p.to_array(),
                    len.to_array(),
                    c,
                    ovr
                );
            }
        }
    }
    if let Some(filter) = &diagnostics.units {
        let rig = show.rig();
        for (u, unit) in rig.units.iter().enumerate() {
            let name = pack
                .nodes
                .get(unit.target.node as usize)
                .map_or("?", |n| n.name.as_str());
            if !name.contains(filter.as_str()) {
                continue;
            }
            let uf = lf.units.get(u);
            println!(
                "  unit {u} inst {} node {} {name}: {:?} {} {:?} ids {:?} color {:?} visible {:?}",
                unit.target.instance,
                unit.target.node,
                unit.kind,
                unit.class,
                unit.property,
                if unit.light_ids.is_empty() {
                    vec![unit.light_id]
                } else {
                    unit.light_ids.iter().take(4).copied().collect()
                },
                uf.map(|x| x.color),
                uf.map(|x| x.visible)
            );
        }
    }
    if let Some(filter) = &diagnostics.node {
        for (i, n) in pack.nodes.iter().enumerate() {
            if !n.name.contains(filter.as_str()) {
                continue;
            }
            if let Some(w) = renderer.node_world(i as u32) {
                let (s, r, t) = w.to_scale_rotation_translation();
                let e = r.to_euler(glam::EulerRot::YXZ);
                println!(
                    "  node {i} {}: pos {:.2?} rot(yxz deg) {:.1?} scale {:.2?} active {}",
                    n.name,
                    t.to_array(),
                    [e.0.to_degrees(), e.1.to_degrees(), e.2.to_degrees()],
                    s.to_array(),
                    renderer.node_active(i as u32)
                );
            }
        }
    }
    if diagnostics.ids {
        for id in 0..lf.id_colors.len().min(12) {
            println!("  id {id}: {:?}", lf.id_colors[id]);
        }
        println!("  lightmap bake ids {:?}", lf.lightmap_bake_ids);
        println!("  probe bake ids {:?}", lf.probe_bake_ids);
        for (k, d) in lf.dir_lights.iter().enumerate() {
            println!(
                "  dir light slot {k}: light {} color {:?} radius {}",
                d.light, d.color, d.radius
            );
        }
    }
}

pub fn split(run: &mut Shots, capture: &Capture, shot: &Value, groups: &[String], pixels: &[u8]) {
    let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
    let game_raw = image::open(run.pair.run_dir.join(shot["file"].as_str().unwrap()))
        .map(|i| i.to_rgba8())
        .ok()
        .filter(|g| g.width() == w && g.height() == h);
    for g in groups {
        let g = g.as_str();
        run.renderer.objects.unhide_all();
        let parts = if g == "all" { SPLIT_ALL } else { g };
        for part in parts.split('+').filter(|p| *p != "none") {
            assert!(
                run.renderer.objects.hide_group(part),
                "--split: unknown group {part}"
            );
        }
        run.renderer.objects.update(
            &run.gpu.device,
            &run.gpu.queue,
            run.game.level(),
            &run.frame,
        );
        run.renderer.render(
            &run.gpu.device,
            &run.gpu.queue,
            &capture.target,
            w,
            h,
            t as f32,
        );
        let hp = read_rgba(run.gpu, &capture.texture, w, h);
        let mask: Vec<u8> = pixels
            .chunks_exact(4)
            .zip(hp.chunks_exact(4))
            .map(|(a, b)| {
                if (0..3).any(|c| (a[c] as i32 - b[c] as i32).abs() > 2) {
                    255
                } else {
                    0
                }
            })
            .collect();
        let changed = mask.iter().filter(|&&m| m != 0).count();
        image::save_buffer(
            run.options
                .out
                .join(format!("shot-{n}.mask-{}.png", g.replace('+', "_"))),
            &mask,
            w,
            h,
            image::ExtendedColorType::L8,
        )
        .expect("mask png");
        let dh = game_raw
            .as_ref()
            .map_or(f64::NAN, |gi| mean_diff(&hp, gi.as_raw()));
        println!(
            "split shot {n} {g}: changed {changed} px ({:.3} %) hidden vs game {dh:.3}",
            changed as f64 * 100.0 / (w * h) as f64
        );
    }
    run.renderer.objects.unhide_all();
    for g in &run.options.hide_objects {
        run.renderer.objects.hide_group(g);
    }
}

pub fn dump_fog(run: &mut Shots, n: usize) {
    for (name, (fw, fh, px)) in ["light", "fog"]
        .iter()
        .zip(run.renderer.read_fog(&run.gpu.device, &run.gpu.queue))
    {
        let mut raw = Vec::with_capacity(px.len() * 16);
        for p in &px {
            for v in [p[0], p[1], p[2], 1.0] {
                raw.extend_from_slice(&v.to_le_bytes());
            }
        }
        std::fs::write(
            run.options
                .out
                .join(format!("shot-{n}.{name}.{fw}x{fh}.rgbaf32")),
            raw,
        )
        .unwrap();
    }
}

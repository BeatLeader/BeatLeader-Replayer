use crate::readback::read_rgba;
use crate::shots::{Capture, Shots};
use bsr_engine::vivify::DebugHide;
use serde_json::Value;

const OBJECTS: &str =
    "cubes+arrows+glows+bombs+outlines+walls+arcs+sabers+beateffect+shockwave+trails+beatlines";
const OBJECT_EFFECTS: &str = "debris+sparkles+bombdebris";

enum Hide {
    Nothing,
    Env,
    Objects(&'static str),
    Post,
    Probes,
    Vivify(DebugHide),
}

pub fn shot(run: &mut Shots, capture: &Capture, shot: &Value, pixels: &[u8]) {
    let (n, w, h) = (capture.n, capture.w, capture.h);
    let Some(game) = image::open(run.pair.run_dir.join(shot["file"].as_str().unwrap()))
        .map(|i| i.to_rgba8())
        .ok()
        .filter(|g| g.width() == w && g.height() == h)
    else {
        return;
    };
    let game = game.as_raw();
    let vivify = |f: fn(&mut DebugHide)| {
        let mut hide = DebugHide::default();
        f(&mut hide);
        Hide::Vivify(hide)
    };
    let mut groups: Vec<(String, Hide)> = vec![
        ("none".into(), Hide::Nothing),
        ("objfx".into(), Hide::Objects(OBJECT_EFFECTS)),
    ];
    let particle_groups = if run.renderer.vivify.is_some() {
        groups.push(("vparticles".into(), vivify(|h| h.particles = true)));
        3
    } else {
        2
    };
    groups.push(("env".into(), Hide::Env));
    groups.push(("objects".into(), Hide::Objects(OBJECTS)));
    groups.push(("post".into(), Hide::Post));
    if let Some(v) = &run.renderer.vivify {
        groups.push(("probes".into(), Hide::Probes));
        groups.push(("ui".into(), vivify(|h| h.canvases = true)));
        groups.push(("blits".into(), vivify(|h| h.blits = true)));
        groups.push(("sky".into(), vivify(|h| h.sky = true)));
        for (i, node, depth, name, draws) in v.debug_top_objects() {
            let kind = ["prefab", "object", "part"][depth.min(2) as usize];
            groups.push((
                format!("{kind} {i}/{node} {name} ({draws} draws)"),
                Hide::Vivify(DebugHide {
                    subtree: Some((i, node)),
                    ..Default::default()
                }),
            ));
        }
    }
    groups.push(("none".into(), Hide::Nothing));
    let size = (w * h) as usize;
    let percent = |px: u64| px as f64 * 100.0 / size as f64;
    let norm = 3.0 * size as f64;
    let errors: Vec<u64> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(game.as_chunks::<4>().0.iter())
        .map(|(a, g)| error(a, g))
        .collect();
    println!(
        "survey shot {n}: vs game {:.3}",
        errors.iter().sum::<u64>() as f64 / norm
    );
    let post = run.renderer.post_process;
    let (mut union, mut particles) = (vec![false; size], vec![false; size]);
    for (k, (name, hide)) in groups.iter().enumerate() {
        set(run, hide, true, post);
        let hp = rerender(run, capture);
        set(run, hide, false, post);
        let joins = !matches!(hide, Hide::Nothing | Hide::Post);
        let of_particles = (1..particle_groups).contains(&k);
        let mut sums = [0u64; 7];
        for (i, (a, b)) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(hp.as_chunks::<4>().0.iter())
            .enumerate()
        {
            let eb = error(b, &game[4 * i..4 * i + 4]);
            sums[0] += eb;
            if (0..3).all(|c| (a[c] as i32 - b[c] as i32).abs() <= 2) {
                continue;
            }
            sums[1] += 1;
            sums[2] += errors[i];
            sums[3] += eb;
            union[i] |= joins;
            if of_particles {
                particles[i] = true;
            } else if !particles[i] {
                sums[4] += 1;
                sums[5] += errors[i];
                sums[6] += eb;
            }
        }
        println!(
            "survey shot {n} {name}: px {:.3} % err {:.3} hidden {:.3} np px {:.3} % err {:.3} hidden {:.3} total hidden {:.3}",
            percent(sums[1]),
            sums[2] as f64 / norm,
            sums[3] as f64 / norm,
            percent(sums[4]),
            sums[5] as f64 / norm,
            sums[6] as f64 / norm,
            sums[0] as f64 / norm
        );
    }
    let mut sums = [0u64; 4];
    for (i, &e) in errors.iter().enumerate() {
        if particles[i] {
            sums[0] += 1;
            sums[1] += e;
        } else if !union[i] {
            sums[2] += 1;
            sums[3] += e;
        }
    }
    println!(
        "survey shot {n} particles: px {:.3} % err {:.3} outside px {:.3} % err {:.3}",
        percent(sums[0]),
        sums[1] as f64 / norm,
        percent(sums[2]),
        sums[3] as f64 / norm
    );
}

fn error(a: &[u8], b: &[u8]) -> u64 {
    (0..3)
        .map(|c| (a[c] as i32 - b[c] as i32).unsigned_abs() as u64)
        .sum()
}

fn set(run: &mut Shots, hide: &Hide, on: bool, post: bool) {
    match hide {
        Hide::Nothing => {}
        Hide::Env => run.renderer.debug_hide_env = on,
        Hide::Objects(groups) => {
            if on {
                for g in groups.split('+') {
                    run.renderer.objects.hide_group(g);
                }
            } else {
                run.renderer.objects.unhide_all();
                crate::setup::hide_object_groups(&mut run.renderer, run.options, run.pair);
            }
        }
        Hide::Post => run.renderer.set_post_process(post && !on),
        Hide::Probes => {
            if let Some(v) = &mut run.renderer.vivify {
                v.probes_off = on || run.options.vivify.no_probes;
            }
        }
        Hide::Vivify(h) => {
            if let Some(v) = &mut run.renderer.vivify {
                v.debug_hide = if on { h.clone() } else { DebugHide::default() };
            }
        }
    }
}

fn rerender(run: &mut Shots, capture: &Capture) -> Vec<u8> {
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
        capture.w,
        capture.h,
        capture.t as f32,
    );
    read_rgba(run.gpu, &capture.texture, capture.w, capture.h)
}

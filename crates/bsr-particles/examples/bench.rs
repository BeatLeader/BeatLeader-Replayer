//! Per-frame cost: `--example bench -- <pack.bsenv.gz> [from s] [seconds] [fps]`.

use bsr_particles::{NodePose, NodeView, ParticleScene};
use glam::{Mat4, Quat, Vec3};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).unwrap();
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).unwrap();
    let pack = bsr_pack::Pack::read(&raw).unwrap();
    let from: f64 = args.get(2).map_or(60.0, |v| v.parse().unwrap());
    let secs: f64 = args.get(3).map_or(10.0, |v| v.parse().unwrap());
    let fps: f64 = args.get(4).map_or(90.0, |v| v.parse().unwrap());
    let views: Vec<NodeView> = pack
        .nodes
        .iter()
        .map(|n| NodeView {
            name: &n.name,
            parent: n.parent,
            extras: &n.extras,
        })
        .collect();
    let mut world = vec![Mat4::IDENTITY; pack.nodes.len()];
    let mut order: Vec<usize> = (0..pack.nodes.len())
        .filter(|&i| pack.nodes[i].parent.is_none())
        .collect();
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        let n = &pack.nodes[i];
        world[i] = n.parent.map_or(Mat4::IDENTITY, |p| world[p as usize])
            * Mat4::from_scale_rotation_translation(
                Vec3::from(n.scale),
                Quat::from_array(n.rotation),
                Vec3::from(n.translation),
            );
        order.extend(n.children.iter().map(|&c| c as usize));
        k += 1;
    }
    let pose = |node: u32| NodePose {
        world: world[node as usize],
        local_scale: Vec3::from(pack.nodes[node as usize].scale),
        visible: true,
    };
    let t0 = std::time::Instant::now();
    let mut scene = ParticleScene::new(&views, false, 7);
    for i in 0..scene.systems.len() {
        scene.set_drawn(i, true);
    }
    let (mut out, mut ranges) = (Vec::new(), Vec::new());
    out.clear();
    scene.frame(from, &pose, &mut out, &mut ranges);
    println!(
        "setup + first frame {:.2} ms, {} systems, {} particles",
        t0.elapsed().as_secs_f64() * 1000.0,
        scene.systems.len(),
        ranges.iter().map(|r: &(u32, u32)| r.1).sum::<u32>()
    );
    let n = (secs * fps) as usize;
    let mut times = Vec::with_capacity(n);
    let mut total = 0;
    for f in 1..=n {
        let t = from + f as f64 / fps;
        let c = std::time::Instant::now();
        out.clear();
        scene.frame(t, &pose, &mut out, &mut ranges);
        times.push(c.elapsed().as_secs_f64() * 1e6);
        total += ranges.iter().map(|r| r.1 as usize).sum::<usize>();
    }
    times.sort_by(|a, b| a.total_cmp(b));
    println!(
        "{n} frames: median {:.0} us, p95 {:.0} us, max {:.0} us, {:.0} particles / frame",
        times[n / 2],
        times[n * 95 / 100],
        times[n - 1],
        total as f64 / n as f64
    );
    for (i, s) in scene.systems.iter().enumerate() {
        println!(
            "  {} mode {} align {}: {} live",
            s.path, s.render.mode, s.render.align, ranges[i].1
        );
    }
    if std::env::var("PHASES").is_ok() {
        phases(&mut scene, from, n, fps);
    }
    // a seek back and forth (seek-pure: the same particles)
    out.clear();
    scene.frame(from + 5.0, &pose, &mut out, &mut ranges);
    let a: Vec<[u32; 4]> = out.iter().map(|p| p.map(f32::to_bits)).collect();
    out.clear();
    scene.frame(from + 100.0, &pose, &mut out, &mut ranges);
    let c = std::time::Instant::now();
    out.clear();
    scene.frame(from + 5.0, &pose, &mut out, &mut ranges);
    let b: Vec<[u32; 4]> = out.iter().map(|p| p.map(f32::to_bits)).collect();
    println!(
        "seek back {:.0} us, identical: {}",
        c.elapsed().as_secs_f64() * 1e6,
        a == b
    );
    if a != b {
        println!("  counts {} vs {}", a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            if x != y {
                let sys = ranges.iter().enumerate().position(|(k, r)| {
                    (r.0..r.0 + r.1 * scene.systems[k].stride).contains(&(i as u32))
                });
                println!(
                    "  first diff at {i} (system {:?}): {:?} vs {:?}",
                    sys.map(|s| &scene.systems[s].path),
                    x,
                    y
                );
                break;
            }
        }
    }
}

fn phases(scene: &mut ParticleScene, from: f64, n: usize, fps: f64) {
    let ctx = bsr_particles::sim::SystemFrame::identity([0.0, -9.81, 0.0]);
    for i in 0..scene.systems.len() {
        let s = &mut scene.systems[i];
        if s.parent.is_some() || s.event_spawn.is_some() {
            continue;
        }
        let (mut ta, mut ts, mut cnt) = (0.0, 0.0, 0);
        let mut alive = Vec::new();
        for f in 0..n {
            let tau = from + f as f64 / fps + s.sim.prewarm_span;
            alive.clear();
            let c = std::time::Instant::now();
            s.sim.alive(tau, &mut alive);
            ta += c.elapsed().as_secs_f64();
            let c = std::time::Instant::now();
            for a in &alive {
                std::hint::black_box(s.sim.state(a.index, a.birth, a.age, a.life, &ctx));
            }
            ts += c.elapsed().as_secs_f64();
            s.sim.prune(alive.len());
            cnt += alive.len();
        }
        let per = |t: f64| t * 1e9 / cnt.max(1) as f64;
        println!(
            "  {}: {} / frame, alive {:.0} ns / particle, state {:.0} ns / particle",
            s.path,
            cnt / n,
            per(ta),
            per(ts)
        );
    }
}

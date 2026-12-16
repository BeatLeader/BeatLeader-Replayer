//! Terrain heightmaps: `--example terrain -- <bundle> [<origin x,y,z> <x,z> ...]`: sizes, the mesh
//! per tolerance, heights at world points (z-major and x-major sample order).
use bsr_vivify::assets::Heightmap;
use bsr_vivify::AssetBundle;

fn parse(s: &str) -> Vec<f32> {
    s.split(',').map(|v| v.parse().unwrap()).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    for (fi, o) in ab.objects() {
        if o.class_id != 156 {
            continue;
        }
        let t = std::time::Instant::now();
        let hm = match Heightmap::load(&ab, (fi, o.path_id)) {
            Ok(h) => h,
            Err(e) => {
                println!("terrain data {}: {e}", o.path_id);
                continue;
            }
        };
        let load_ms = t.elapsed().as_secs_f64() * 1000.0;
        let (lo, hi) = hm
            .heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        println!(
            "{:?}: resolution {} scale {:?} size {:?} heights {:.3}..{:.3} m holes {} (load {load_ms:.1} ms)",
            hm.name,
            hm.resolution,
            hm.scale,
            hm.size(),
            lo * hm.scale[1],
            hi * hm.scale[1],
            hm.holes
        );
        let report = |label: String, tol: &dyn Fn(usize, usize) -> f32| {
            let t = std::time::Instant::now();
            let m = hm.mesh(tol).unwrap();
            let mut hist = [0usize; 5];
            for s in hm.patch_steps(tol) {
                hist[s.trailing_zeros() as usize] += 1;
            }
            println!(
                "  {label}: {} vertices, {} triangles, patches by step 1/2/4/8/16 {hist:?} ({:.1} ms)",
                m.vertex_count,
                m.indices.len() / 3,
                t.elapsed().as_secs_f64() * 1000.0
            );
        };
        for tol in [0.0, 0.02, 0.1] {
            report(format!("tolerance {tol} m"), &|_, _| tol);
        }
        if args.len() > 2 {
            let origin = parse(&args[2]);
            // the head at (0, 1.7, 0) in the terrain's space
            let eye = [-origin[0], 1.7 - origin[1], -origin[2]];
            for k in [500.0f32, 1000.0, 2000.0] {
                for px_err in [1.0f32, 5.0] {
                    report(
                        format!("{px_err} px at {k} px per unit angle"),
                        &|px, pz| px_err * hm.patch_distance(px, pz, eye) / k,
                    );
                }
            }
        }
        if args.len() > 3 {
            let origin = parse(&args[2]);
            let res = hm.resolution;
            for p in &args[3..] {
                let w = parse(p);
                let (fx, fz) = (
                    (w[0] - origin[0]) / hm.scale[0],
                    (w[1] - origin[2]) / hm.scale[2],
                );
                if fx < 0.0 || fz < 0.0 || fx > (res - 1) as f32 || fz > (res - 1) as f32 {
                    println!("  ({}, {}): outside", w[0], w[1]);
                    continue;
                }
                let (x, z) = (fx.round() as usize, fz.round() as usize);
                let zx = hm.heights[z * res + x] * hm.scale[1] + origin[1];
                let xz = hm.heights[x * res + z] * hm.scale[1] + origin[1];
                println!(
                    "  ({}, {}): world height z-major {zx:.3}, x-major {xz:.3}",
                    w[0], w[1]
                );
            }
        }
    }
}

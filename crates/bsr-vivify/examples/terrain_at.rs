//! `--example terrain_at -- <bundle> <terrain x> <terrain y> <terrain z> [<world x> <world z>]...`: the
//! heightmap's world height under world points, with the terrain at the given position.
use bsr_vivify::assets::Heightmap;
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    let origin: Vec<f32> = args[2..5].iter().map(|a| a.parse().unwrap()).collect();
    let points: Vec<f32> = args[5..].iter().map(|a| a.parse().unwrap()).collect();
    for (fi, o) in ab.objects() {
        if o.class_id != class::TERRAIN_DATA {
            continue;
        }
        let h = Heightmap::load(&ab, (fi, o.path_id)).unwrap();
        println!("{} resolution {} scale {:?}", h.name, h.resolution, h.scale);
        for p in points.chunks(2) {
            let (lx, lz) = (p[0] - origin[0], p[1] - origin[2]);
            let (fx, fz) = (lx / h.scale[0], lz / h.scale[2]);
            let (x, z) = (fx.floor() as usize, fz.floor() as usize);
            let (tx, tz) = (fx - x as f32, fz - z as f32);
            let y = h.height(x, z) * (1.0 - tx) * (1.0 - tz)
                + h.height(x + 1, z) * tx * (1.0 - tz)
                + h.height(x, z + 1) * (1.0 - tx) * tz
                + h.height(x + 1, z + 1) * tx * tz;
            println!("  world ({}, {}): height {:.3}", p[0], p[1], y + origin[1]);
        }
    }
}

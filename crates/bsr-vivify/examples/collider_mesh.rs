//! Mesh collider triangles: `--example collider_mesh -- <windows bundle> <mesh> [x,y,z ...]`.
use bsr_vivify::assets::MeshData;
use bsr_vivify::{class, AssetBundle};

type V = [f64; 3];

fn sub(a: &V, b: &V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: &V, b: &V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: &V, b: &V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    let want = &args[2];
    let mut found = None;
    for (fi, f) in ab.files.iter().enumerate() {
        for o in &f.1.objects {
            if o.class_id == class::MESH {
                if let Ok(m) = MeshData::load(&ab, (fi, o.path_id)) {
                    if &m.name == want {
                        found = Some(m);
                    }
                }
            }
        }
    }
    let m = found.expect("mesh not found");
    let p: Vec<V> = m
        .positions
        .iter()
        .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
        .collect();
    let nrm: Vec<V> = m
        .normals
        .iter()
        .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
        .collect();
    let mut tris = Vec::new();
    for s in m.submeshes.iter().filter(|s| s.topology == 0) {
        let (a, n) = (s.first_index as usize, s.index_count as usize);
        for t in m.indices[a..a + n].chunks_exact(3) {
            tris.push([
                t[0] as usize + s.base_vertex as usize,
                t[1] as usize + s.base_vertex as usize,
                t[2] as usize + s.base_vertex as usize,
            ]);
        }
    }
    let (mut agree, mut against) = (0, 0);
    let (mut mn, mut mx) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in &p {
        for k in 0..3 {
            mn[k] = mn[k].min(q[k]);
            mx[k] = mx[k].max(q[k]);
        }
    }
    for t in &tris {
        let c = cross(&sub(&p[t[1]], &p[t[0]]), &sub(&p[t[2]], &p[t[0]]));
        if !nrm.is_empty() {
            let vn = [0, 1, 2].map(|k| nrm[t[0]][k] + nrm[t[1]][k] + nrm[t[2]][k]);
            if dot(&c, &vn) >= 0.0 {
                agree += 1;
            } else {
                against += 1;
            }
        }
    }
    println!(
        "mesh {} vertices {} triangles {} bounds {:?} .. {:?}",
        m.name,
        p.len(),
        tris.len(),
        mn,
        mx
    );
    println!("cross product with the vertex normals: {agree} agree, {against} against");
    for a in &args[3..] {
        let q: Vec<f64> = a.split(',').map(|x| x.parse().unwrap()).collect();
        let q = [q[0], q[1], q[2]];
        println!("probe {q:?}:");
        let mut hits = Vec::new();
        for (ti, t) in tris.iter().enumerate() {
            let (a, b, c) = (p[t[0]], p[t[1]], p[t[2]]);
            let n = cross(&sub(&b, &a), &sub(&c, &a));
            if n[1].abs() < 1e-12 {
                continue;
            }
            let d = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
            let u = ((q[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (q[2] - a[2])) / d;
            let v = ((b[0] - a[0]) * (q[2] - a[2]) - (q[0] - a[0]) * (b[2] - a[2])) / d;
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                let y = a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]);
                let l = dot(&n, &n).sqrt();
                hits.push((y, ti, [n[0] / l, n[1] / l, n[2] / l]));
            }
        }
        hits.sort_by(|x, y| y.0.total_cmp(&x.0));
        for (y, ti, n) in hits {
            println!(
                "   y {y:9.3} tri {ti} cross normal [{:.3}, {:.3}, {:.3}] {}",
                n[0],
                n[1],
                n[2],
                if n[1] > 0.0 { "up" } else { "down" }
            );
        }
    }
}

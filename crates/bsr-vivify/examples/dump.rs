//! Bundle survey: `--example dump -- <bundle.vivify> [--objects] [--read <path_id>]`.
use bsr_vivify::{class, AssetBundle};
use std::collections::BTreeMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let bytes = std::fs::read(path).expect("read bundle");
    let t = std::time::Instant::now();
    let ab = match AssetBundle::parse(&bytes) {
        Ok(a) => a,
        Err(e) => {
            println!("PARSE ERROR {path}: {e}");
            return;
        }
    };
    let parse_ms = t.elapsed().as_secs_f64() * 1000.0;
    let h = &ab.bundle.header;
    println!(
        "{path}: {} bytes, UnityFS v{} {} {} | {} | uncompressed {} bytes | crc32 {} | parse {:.1} ms",
        bytes.len(),
        h.format_version,
        h.unity_version,
        h.unity_revision,
        ab.bundle.compression_summary(),
        ab.bundle.data.len(),
        bsr_vivify::crc32(&ab.bundle.data),
        parse_ms
    );
    for n in &ab.bundle.nodes {
        println!("  node {} {} bytes flags {}", n.path, n.size, n.flags);
    }
    for (name, f) in &ab.files {
        println!(
            "  file {name}: serialized v{} unity {} platform {} typetree {} types {} objects {}",
            f.version,
            f.unity_version,
            f.target_platform,
            f.type_tree,
            f.types.len(),
            f.objects.len()
        );
        if args.iter().any(|a| a == "--types") {
            for t in &f.types {
                let v = t.nodes.first().map(|n| n.version);
                println!(
                    "    type {} ({}) version {v:?}",
                    class::name(t.class_id),
                    t.class_id
                );
            }
        }
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = 0;
    let t = std::time::Instant::now();
    for (fi, o) in ab.objects() {
        *counts
            .entry(format!("{} ({})", class::name(o.class_id), o.class_id))
            .or_default() += 1;
        if let Err(e) = ab.read((fi, o.path_id)) {
            failures += 1;
            if failures < 10 {
                println!("  READ FAIL {} {}: {e}", class::name(o.class_id), o.path_id);
            }
        }
    }
    println!(
        "  read all objects {:.1} ms, failures {failures}",
        t.elapsed().as_secs_f64() * 1000.0
    );
    for (k, v) in &counts {
        println!("  class {k}: {v}");
    }
    println!("  container: {} entries", ab.container.len());
    for (n, f, p) in &ab.container {
        println!("    {n} -> {} {p}", class::name(ab.class_of((*f, *p))));
    }
    if args.iter().any(|a| a == "--objects") {
        for (fi, o) in ab.objects() {
            if let Ok(v) = ab.read((fi, o.path_id)) {
                println!(
                    "  obj {} {} {}",
                    o.path_id,
                    class::name(o.class_id),
                    v.summary(3, 6)
                );
            }
        }
    }
    if let Some(i) = args.iter().position(|a| a == "--read") {
        let pid: i64 = args[i + 1].parse().unwrap();
        let depth: usize = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(6);
        for (fi, o) in ab.objects() {
            if o.path_id == pid {
                let v = ab.read((fi, pid)).unwrap();
                println!("{}", v.summary(depth, 40));
            }
        }
    }
}

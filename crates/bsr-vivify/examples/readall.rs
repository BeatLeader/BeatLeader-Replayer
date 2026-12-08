//! `--example readall -- <bundle> <path_id | class name> [depth]`.
use bsr_vivify::{class, AssetBundle, Value};

fn print(v: &Value, depth: usize, indent: usize, out: &mut String) {
    use std::fmt::Write;
    let pad = "  ".repeat(indent);
    match v {
        Value::Obj(fields) if depth > 0 => {
            out.push_str("{\n");
            for (k, x) in fields {
                write!(out, "{pad}  {k}: ").ok();
                print(x, depth - 1, indent + 1, out);
                out.push('\n');
            }
            write!(out, "{pad}}}").ok();
        }
        Value::Array(a) if depth > 0 => {
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                write!(out, "{pad}  [{i}] ").ok();
                print(x, depth - 1, indent + 1, out);
                out.push('\n');
            }
            write!(out, "{pad}]").ok();
        }
        Value::Floats(f) => {
            write!(out, "<{} floats> {:?}", f.len(), f).ok();
        }
        Value::Words(w) => {
            write!(out, "<{} words> {:?}", w.len(), &w[..w.len().min(64)]).ok();
        }
        other => out.push_str(&other.summary(depth, 1_000_000)),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    let depth: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(40);
    let want: Option<i64> = args[2].parse().ok();
    for (fi, o) in ab.objects() {
        let hit = match want {
            Some(p) => o.path_id == p,
            None => class::name(o.class_id) == args[2],
        };
        if !hit {
            continue;
        }
        let v = ab.read((fi, o.path_id)).unwrap();
        let mut out = String::new();
        print(&v, depth, 0, &mut out);
        println!(
            "== {} {} {}",
            class::name(o.class_id),
            o.path_id,
            v.string("m_Name")
        );
        println!("{out}");
    }
}

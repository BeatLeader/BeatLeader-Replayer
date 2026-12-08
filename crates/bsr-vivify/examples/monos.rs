//! MonoBehaviours: `--example monos -- <bundle> [script class] [--full <depth>]`.
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(
        &std::fs::read(&args[1]).expect("bundle"),
        &bsr_vivify::keep_drawable,
    )
    .expect("parse");
    let want = args.get(2).filter(|a| !a.starts_with("--")).cloned();
    let full = args
        .iter()
        .position(|a| a == "--full")
        .map(|i| args[i + 1].parse::<usize>().unwrap());
    for (fi, o) in ab.objects() {
        if o.class_id != class::MONO_BEHAVIOUR {
            continue;
        }
        let Ok(v) = ab.read((fi, o.path_id)) else {
            continue;
        };
        let script = v
            .get("m_Script")
            .and_then(|p| ab.resolve(fi, p))
            .and_then(|s| ab.read(s).ok())
            .map(|s| s.string("m_ClassName").to_string())
            .unwrap_or_default();
        if want.as_ref().is_some_and(|w| *w != script) {
            continue;
        }
        let go = v
            .get("m_GameObject")
            .and_then(|p| ab.resolve(fi, p))
            .and_then(|g| ab.read(g).ok())
            .map(|g| g.string("m_Name").to_string())
            .unwrap_or_default();
        println!(
            "{} {script} go {go:?} name {:?}",
            o.path_id,
            v.string("m_Name")
        );
        if let Some(d) = full {
            println!("{}", v.summary(d, 12));
        }
    }
}

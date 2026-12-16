//! A shader's passes and variants: `--example passes -- <bundle> <shader name substring>`.
use bsr_vivify::shader::ShaderDesc;
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(
        &std::fs::read(&args[1]).expect("bundle"),
        &bsr_vivify::keep_drawable,
    )
    .expect("parse");
    let want = args[2].to_ascii_lowercase();
    for (fi, o) in ab.objects() {
        if o.class_id != class::SHADER {
            continue;
        }
        let v = ab.read((fi, o.path_id)).unwrap();
        let d = ShaderDesc::from_value(&v);
        if !d.name.to_ascii_lowercase().contains(&want) {
            continue;
        }
        println!(
            "shader {:?} path id {} platforms {:?} fallback {:?}",
            d.name, o.path_id, d.platforms, d.fallback
        );
        for (si, (tags, passes)) in d.subshaders.iter().enumerate() {
            println!("  subshader {si} tags {tags:?}");
            for (pi, p) in passes.iter().enumerate() {
                println!(
                    "    pass {pi} kind {} name {:?} use {:?} tags {:?} variants {}",
                    p.kind,
                    p.name,
                    p.use_name,
                    p.tags,
                    p.variants.len()
                );
                if args.iter().any(|a| a == "--state") {
                    println!("      state {}", p.state.summary(3, 30));
                }
                let shown = if args.iter().any(|a| a == "--all") {
                    usize::MAX
                } else {
                    24
                };
                for var in p.variants.iter().take(shown) {
                    println!(
                        "      {} gpu {} tier {} blob {} keywords {:?}",
                        var.stage, var.gpu_type, var.tier, var.blob_index, var.keywords
                    );
                }
            }
        }
    }
}

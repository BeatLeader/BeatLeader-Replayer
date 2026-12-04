//! Convert real .saber bundles using the shared shader converter: --example saber -- <output directory> <files...>.
use bsr_vivify::{pack::Pack, saber};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = std::path::Path::new(args.first().expect("output directory"));
    std::fs::create_dir_all(out).unwrap();
    for path in &args[1..] {
        let start = std::time::Instant::now();
        let now = || start.elapsed().as_secs_f64() * 1000.0;
        let bytes = std::fs::read(path).unwrap();
        match saber::convert(&bytes, &now).and_then(|bytes| {
            let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy();
            std::fs::write(out.join(format!("{name}.bsviv")), &bytes).unwrap();
            Pack::from_vec(bytes)
        }) {
            Ok(mut pack) => {
                pack.load_all().unwrap();
                let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy();
                println!("{}", serde_json::json!({"file": name, "ms": now(), "saber":pack.tables.saber, "stats":pack.tables.stats,"log":pack.tables.log}));
            }
            Err(error) => {
                eprintln!("{path}: {error}");
                std::process::exit(1);
            }
        }
    }
}

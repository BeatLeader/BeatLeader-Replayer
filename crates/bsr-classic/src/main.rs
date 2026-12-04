//! Writes the page's copy of the classic pack (the app builds its own).
//!
//!   bsr-classic [--out web/assets/classic.bsenv.gz] [--assets <folder>, default: the crate's assets/]

use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let assets = arg("--assets").map_or_else(bsr_classic::assets, PathBuf::from);
    let out = PathBuf::from(arg("--out").unwrap_or_else(|| "web/assets/classic.bsenv.gz".into()));
    let t0 = Instant::now();
    let bytes = bsr_classic::build(&assets);
    let packed = bsr_classic::gzip(&bytes);
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).expect("out dir");
    }
    std::fs::write(&out, &packed).expect("write pack");
    println!(
        "classic: {} bytes ({} raw) in {:.2} s -> {}",
        packed.len(),
        bytes.len(),
        t0.elapsed().as_secs_f64(),
        out.display()
    );
}

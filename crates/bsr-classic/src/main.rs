//! bsr-classic [--out web/assets/classic.bsenv.gz] [--assets <folder>]

use clap::Parser;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Instant;

#[derive(Parser)]
#[command(args_override_self = true)]
struct Options {
    #[arg(long, value_parser = PathBuf::from_str, allow_hyphen_values = true)]
    assets: Option<PathBuf>,
    #[arg(
        long,
        value_parser = PathBuf::from_str,
        allow_hyphen_values = true,
        default_value = "web/assets/classic.bsenv.gz"
    )]
    out: PathBuf,
}

fn main() {
    let options = Options::parse();
    let assets = options.assets.unwrap_or_else(bsr_classic::assets);
    let out = options.out;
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

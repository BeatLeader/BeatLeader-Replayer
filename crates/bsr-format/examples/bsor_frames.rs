//! `--example bsor_frames -- <replay.bsor> [time...]`: the first frames' song times and fps, and
//! the frames around each time given.
use std::{env, fs};

fn main() {
    let args: Vec<String> = env::args().collect();
    let bytes = fs::read(&args[1]).expect("read replay");
    let replay = bsr_format::bsor::decode(&bytes).expect("decode BSOR");
    let f = &replay.frames;
    let show = |k: usize| {
        let dt = if k > 0 {
            f[k].time - f[k - 1].time
        } else {
            f32::NAN
        };
        println!(
            "  [{k}] time {:.5} fps {} song dt {:.5}",
            f[k].time, f[k].fps, dt
        );
    };
    println!("first frames");
    for k in 0..f.len().min(12) {
        show(k);
    }
    for t in args.iter().skip(2).filter_map(|a| a.parse::<f32>().ok()) {
        let k = f.partition_point(|x| x.time < t);
        println!("around {t}");
        for j in k.saturating_sub(3)..(k + 3).min(f.len()) {
            show(j);
        }
    }
}

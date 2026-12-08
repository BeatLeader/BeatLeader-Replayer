//! Cinema / BeatSaberTheater's environment modifications on a real pack: what was moved

use std::io::Read;
use std::path::Path;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::lights::cinema::CinemaEnv;
use bsr_game::{LightOptions, LightShow};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .map(|i| args[i + 1].clone())
    };
    let zip_path = arg("--zip").expect("--zip");
    let env = arg("--env").expect("--env");
    let envs = arg("--envs").map_or(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs"),
        |d| Path::new(&d).to_path_buf(),
    );
    let entries = read_zip(&std::fs::read(&zip_path).expect("zip")).expect("zip entries");
    let config = entries.iter().find(|e| {
        let n = e.name.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
        n == "cinema-video.json" || n == "theater-video.json"
    });
    let cfg: serde_json::Value = config
        .map(|e| {
            serde_json::from_slice(e.data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&e.data))
                .expect("config json")
        })
        .unwrap_or(serde_json::Value::Null);
    let defaults = !args.iter().any(|a| a == "--no-defaults")
        && cfg["disableDefaultModifications"].as_bool() != Some(true);
    let json = serde_json::json!({"defaults": defaults, "environment": cfg["environment"]});
    let cinema = CinemaEnv::parse(&json.to_string()).expect("cinema env");
    let files = MapFiles::from_entries(entries);
    let info = files.info().expect("info").expect("info parse");
    let (mode, difficulty) = match (arg("--mode"), arg("--difficulty")) {
        (Some(m), Some(d)) => (m, d),
        _ => {
            let set = info.difficulty_sets.first().expect("a set");
            (
                set.characteristic.clone(),
                set.difficulties
                    .last()
                    .expect("a difficulty")
                    .difficulty
                    .clone(),
            )
        }
    };
    let map = files
        .load(&mode, &difficulty)
        .expect("map")
        .expect("complete");
    let gz = std::fs::read(envs.join(format!("{env}.bsenv.gz"))).expect("pack");
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut bytes)
        .unwrap();
    let pack = bsr_pack::Pack::read(&bytes).expect("pack");
    let frames: Vec<f32> = (0..30000).map(|i| i as f32 / 90.0).collect();
    let options = LightOptions {
        cinema: Some(cinema.clone()),
        ..LightOptions::default()
    };
    let t = std::time::Instant::now();
    let show = LightShow::new(&map, &pack, &frames, &options);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let base = LightShow::new(&map, &pack, &frames, &LightOptions::default());
    let a = show.cinema_applied().expect("applied");
    println!(
        "{zip_path} {mode} {difficulty} env {env} scene {:?}",
        pack.env_data["lighting"]["sceneName"]
    );
    println!(
        "config: {} entries, defaults {}; setup {ms:.1} ms",
        cinema.mods.len(),
        cinema.defaults
    );
    println!(
        "moved {} toggled {} skipped {}",
        a.moved,
        a.toggled,
        a.skipped.len()
    );
    for s in &a.skipped {
        println!("  skipped: {s}");
    }
    for s in &a.touched {
        println!("  {s}");
    }
    println!(
        "rig transforms {} -> {}, toggles {} -> {}",
        base.rig().transforms.len(),
        show.rig().transforms.len(),
        base.rig().toggles.len(),
        show.rig().toggles.len()
    );
}

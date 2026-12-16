use crate::cli::Options;
use bsr_format::bsor::Replay;
use bsr_format::package::{LoadedMap, MapFiles};
use bsr_format::zip::read_zip;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub static PATH_MAP: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();

pub fn mapped(p: &str) -> PathBuf {
    let norm = |s: &str| s.replace('/', "\\").to_ascii_lowercase();
    for (from, to) in PATH_MAP.get().into_iter().flatten() {
        if norm(p).starts_with(&norm(from)) {
            return PathBuf::from(format!("{to}{}", &p[from.len()..]));
        }
    }
    PathBuf::from(p)
}

pub fn read_json(p: &Path) -> Value {
    let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn maybe_gunzip(bytes: Vec<u8>, what: &str) -> Vec<u8> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return bytes;
    }
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw)
        .expect(what);
    raw
}

fn read_pack(p: &Path) -> Vec<u8> {
    maybe_gunzip(
        std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
        "gunzip pack",
    )
}

/// BeatmapLevel.GetEnvironmentName.
pub fn environment_scene(map: &LoadedMap) -> String {
    let info = &map.info;
    if let Some(idx) = map.difficulty.environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    if map.characteristic == "360Degree" || map.characteristic == "90Degree" {
        return if info.all_directions_environment_name.is_empty() {
            "GlassDesertEnvironment".into()
        } else {
            info.all_directions_environment_name.clone()
        };
    }
    info.environment_name.clone()
}

pub struct Pair {
    pub dir: PathBuf,
    pub run_dir: PathBuf,
    pub run: Value,
    pub replay_path: PathBuf,
    pub captures: Value,
    pub replay: Replay,
    pub files: MapFiles,
    pub map: LoadedMap,
    #[cfg(feature = "vivify")]
    pub game_version: Option<String>,
}

impl Pair {
    pub fn load(options: &Options) -> Pair {
        let dir = options.pair.clone();
        let summary = read_json(&dir.join("summary.json"));
        let run_dir = mapped(summary["gameRun"].as_str().expect("summary gameRun"));
        let run = read_json(&run_dir.join("run.json"));
        let replay_path = mapped(run["replay"].as_str().expect("run.json replay"));
        let hash = summary["replay"]["hash"].as_str().expect("replay hash");
        let catalog = mapped(r"D:\bsq-perf\pcref\webparity");
        let map_path = catalog.join("maps").join(format!("{hash}.zip"));
        let captures_path = std::fs::read_dir(&run_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().ends_with(".captures.json"))
            .expect("captures.json");
        let captures = read_json(&captures_path);

        let replay = bsr_format::bsor::decode(&std::fs::read(&replay_path).unwrap()).expect("bsor");
        // Vivify draws no TextMeshPro text from 1.42.1: the run log's game version, else the
        // replay's
        #[cfg(feature = "vivify")]
        let game_version: Option<String> = options
            .vivify
            .game_version
            .clone()
            .or_else(|| {
                let log = std::fs::read_to_string(run_dir.join("bsipa.log")).ok()?;
                let at =
                    log.find("Game version set early to ")? + "Game version set early to ".len();
                log[at..].split_whitespace().next().map(str::to_string)
            })
            .or_else(|| Some(replay.info.game_version.clone()).filter(|v| !v.is_empty()));
        let files =
            MapFiles::from_entries(read_zip(&std::fs::read(&map_path).unwrap()).expect("zip"));
        let map = files
            .load(&replay.info.mode, &replay.info.difficulty)
            .expect("map")
            .expect("difficulty");
        Pair {
            dir,
            run_dir,
            run,
            replay_path,
            captures,
            replay,
            files,
            map,
            #[cfg(feature = "vivify")]
            game_version,
        }
    }

    pub fn shots(&self) -> &[Value] {
        self.captures["shots"].as_array().unwrap()
    }

    pub fn environment_pack(&self, options: &Options) -> Vec<u8> {
        let scene = environment_scene(&self.map);
        let scenes = read_json(&options.envs.join("scenes.json"));
        let stem = scenes[&scene].as_str().unwrap_or("weave").to_string();
        let file = format!("{stem}.bsenv.gz");
        let astc_build = options.astc_envs().join(&file);
        let path = if options.textures == crate::cli::TexturePath::Astc && astc_build.exists() {
            astc_build
        } else {
            options.envs.join(&file)
        };
        let mut pack_bytes = read_pack(&path);
        println!(
            "pair {} env {scene} ({}) replay {}",
            self.dir.display(),
            path.display(),
            self.replay_path.display()
        );
        for spec in &options.texture_overrides {
            override_texture(&mut pack_bytes, spec);
        }
        pack_bytes
    }
}

fn override_texture(pack_bytes: &mut [u8], spec: &str) {
    let (part, png) = spec
        .split_once('=')
        .expect("--tex-override <file part>=<png>");
    let img = image::open(png)
        .unwrap_or_else(|e| panic!("{png}: {e}"))
        .to_rgba8();
    let edits: Vec<(usize, Vec<u8>, String)> = {
        let p = bsr_pack::Pack::read(pack_bytes).expect("pack");
        let base = p.texels.as_ptr() as usize - pack_bytes.as_ptr() as usize;
        let mut edits = Vec::new();
        for t in p.textures.iter().filter(|t| t.file.contains(part)) {
            let bpp = match t.format {
                bsr_pack::TexelFormat::R8Unorm => 1,
                bsr_pack::TexelFormat::Rgba8Unorm | bsr_pack::TexelFormat::Rgba8UnormSrgb => 4,
                f => panic!("--tex-override: {} is {f:?} (R8 / RGBA8 only)", t.file),
            };
            for l in &t.levels {
                let mut data = Vec::with_capacity((l.width * l.height) as usize * bpp);
                for row in 0..l.height {
                    let sy = (img.height() - 1).saturating_sub(row * img.height() / l.height);
                    for col in 0..l.width {
                        let px = img.get_pixel(col * img.width() / l.width, sy).0;
                        data.extend_from_slice(&px[..bpp]);
                    }
                }
                edits.push((base + l.offset as usize, data, t.file.clone()));
            }
        }
        edits
    };
    for (at, data, file) in edits {
        println!("texture override {file}: {} bytes from {png}", data.len());
        pack_bytes[at..at + data.len()].copy_from_slice(&data);
    }
}

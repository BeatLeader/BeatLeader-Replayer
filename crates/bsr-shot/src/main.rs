//! Renders the shots of a PC reference capture natively and compares them with the game's frames.
//!
//!   bsr-shot --pair <webparity cmp dir> [--shots 1,3] [--out <dir>] [--envs <packs dir>] [--default-limits]
//!       [--path-map <from>=<to>[;...]]
//!
//! The pair's summary.json names the game run (its captures.json: per shot the song time, size, Unity's
//! worldToCameraMatrix and projection) and the map hash; run.json names the replay. Each shot is rendered at the
//! capture's size from its camera (with the harness's fixed random 0.25), saved as `<out>/shot-<k>.png` and compared
//! with the game PNG (and the JS player's of the pair, when present): the mean per-pixel |difference| over r, g, b in
//! 8-bit units. Most other flags are diagnostics, documented where they are read.

use bsr_engine::{gpu, Gpu, Renderer};
use bsr_format::package::{LoadedMap, MapFiles};
use bsr_format::zip::read_zip;
use bsr_game::{FrameState, Game, LightFrame, LightOptions, LightShow, Level, Options, ReplayTrack};
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// `--path-map <from>=<to>[;...]`: the absolute paths a pair names and the harness roots read under another prefix (a
/// copy of the pair data on another machine). A prefix matches case-insensitively with either slash.
static PATH_MAP: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();

fn mapped(p: &str) -> PathBuf {
    let norm = |s: &str| s.replace('/', "\\").to_ascii_lowercase();
    for (from, to) in PATH_MAP.get().into_iter().flatten() {
        if norm(p).starts_with(&norm(from)) {
            return PathBuf::from(format!("{to}{}", &p[from.len()..]));
        }
    }
    PathBuf::from(p)
}

fn read_json(p: &Path) -> Value {
    let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn maybe_gunzip(bytes: Vec<u8>, what: &str) -> Vec<u8> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return bytes;
    }
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).expect(what);
    raw
}

fn read_pack(p: &Path) -> Vec<u8> {
    maybe_gunzip(std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())), "gunzip pack")
}

/// BeatmapLevel.GetEnvironmentName.
fn environment_scene(map: &LoadedMap) -> String {
    let info = &map.info;
    if let Some(idx) = map.difficulty.environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    if map.characteristic == "360Degree" || map.characteristic == "90Degree" {
        return if info.all_directions_environment_name.is_empty() { "GlassDesertEnvironment".into() } else { info.all_directions_environment_name.clone() };
    }
    info.environment_name.clone()
}

/// `--vivify-harness-play WxH[:fov]`: the pcref harness renders its play between freezes into its desktop window (e.g.
/// 320 x 180, fov 90), and Vivify sizes its declared textures from the first frame's source once.
#[cfg(feature = "vivify")]
fn harness_play(args: &[String]) -> Option<(u32, u32, f32)> {
    let s = args.windows(2).find(|w| w[0] == "--vivify-harness-play").map(|w| w[1].clone())?;
    let (size, fov) = s.split_once(':').map_or((s.as_str(), "90"), |(a, b)| (a, b));
    let (w, h) = size.split_once('x').expect("--vivify-harness-play WxH[:fov]");
    Some((w.parse().expect("width"), h.parse().expect("height"), fov.parse().expect("fov")))
}

/// Unity's worldToCameraMatrix (row-major, camera space −Z forward) -> the camera pose (+Z forward).
fn camera_from_view(v: &[f64]) -> (Vec3, Quat) {
    let m = Mat4::from_cols(
        Vec4::new(v[0] as f32, v[4] as f32, v[8] as f32, v[12] as f32),
        Vec4::new(v[1] as f32, v[5] as f32, v[9] as f32, v[13] as f32),
        Vec4::new(v[2] as f32, v[6] as f32, v[10] as f32, v[14] as f32),
        Vec4::new(v[3] as f32, v[7] as f32, v[11] as f32, v[15] as f32),
    );
    let c = m.inverse();
    let pos = c.transform_point3(Vec3::ZERO);
    let right = c.transform_vector3(Vec3::X).normalize();
    let up = c.transform_vector3(Vec3::Y).normalize();
    let fwd = -c.transform_vector3(Vec3::Z).normalize();
    (pos, Quat::from_mat3(&Mat3::from_cols(right, up, fwd)).normalize())
}

/// Channels 0 and 1 of an Ogg Vorbis song (a mono song: channel 0 twice) and its rate.
fn decode_ogg(bytes: &[u8]) -> Result<(Vec<f32>, Vec<f32>, f32), String> {
    let mut r = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let channels = r.ident_hdr.audio_channels.max(1) as usize;
    let rate = r.ident_hdr.audio_sample_rate as f32;
    let (mut pcm, mut right) = (Vec::new(), Vec::new());
    while let Some(packet) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
        pcm.extend(packet.iter().step_by(channels).map(|&s| s as f32 / 32768.0));
        right.extend(packet.iter().skip(1.min(channels - 1)).step_by(channels).map(|&s| s as f32 / 32768.0));
    }
    Ok((pcm, right, rate))
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    let mut sum = 0u64;
    let mut n = 0u64;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for k in 0..3 {
            sum += (pa[k] as i32 - pb[k] as i32).unsigned_abs() as u64;
        }
        n += 3;
    }
    sum as f64 / n.max(1) as f64
}

/// The shot texture read back as tight rgba8 rows (alpha forced to 255: the frame alpha is the bloom mask).
fn read_rgba(gpu: &Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } }, texture.size());
    gpu.queue.submit(Some(enc.finish()));
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let s = (y * row) as usize;
        pixels.extend_from_slice(&data[s..s + (w * 4) as usize]);
    }
    drop(data);
    readback.unmap();
    for a in pixels.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    pixels
}

/// `--split all`
const SPLIT_ALL: &str = "cubes+arrows+glows+bombs+walls+arcs+sabers+debris+beateffect+trails+shockwave+beatlines";

fn mean_rgb(a: &[u8]) -> [f64; 3] {
    let mut s = [0f64; 3];
    let n = (a.len() / 4).max(1) as f64;
    for p in a.chunks_exact(4) {
        for k in 0..3 {
            s[k] += p[k] as f64;
        }
    }
    s.map(|x| x / n)
}

/// The capture run's WebParityProbe freeze dumps by capture song time: the cmp folder `<label>-<date>-<time>` within a
/// few seconds of the run dir "<yyyymmdd>-<hhmmss>-wp-<label>", holding `probe/freeze-*.json`.
fn probe_freezes(run_dir: &Path) -> Vec<(f64, Value)> {
    let name = run_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut parts = name.splitn(4, '-');
    let (Some(date), Some(time), Some(_), Some(label)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Vec::new() };
    let secs = |hms: &str| -> Option<i64> {
        let v: i64 = hms.parse().ok()?;
        Some(v / 10000 * 3600 + v / 100 % 100 * 60 + v % 100)
    };
    let Some(t0) = secs(time) else { return Vec::new() };
    let cmp = mapped(r"D:\bsq-perf\pcref\webparity\cmp");
    let Ok(dir) = std::fs::read_dir(&cmp) else { return Vec::new() };
    for e in dir.filter_map(|e| e.ok()) {
        let d = e.file_name().to_string_lossy().to_string();
        let Some(rest) = d.strip_prefix(&format!("{label}-{date}-")) else { continue };
        if !secs(rest).is_some_and(|t| (t - t0).abs() <= 5) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(e.path().join("probe")) else { continue };
        let mut out = Vec::new();
        for f in files.filter_map(|f| f.ok()).map(|f| f.path()) {
            // texel dumps (freeze-N-t<time>.<name>.rgbaf32) sit beside them
            if !f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("freeze-")) || f.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let j = read_json(&f);
            let Some(song) = j["songTime"].as_str().and_then(|s| s.parse::<f64>().ok()).or(j["songTime"].as_f64()) else { continue };
            out.push((song, j));
        }
        if !out.is_empty() {
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("probe freezes: {d}");
            return out;
        }
    }
    Vec::new()
}

/// Per capture song time, the game shaders' clock (timeSinceLevelLoad + _TimeHelperOffset.y) minus the song time.
fn probe_clocks(freezes: &[(f64, Value)]) -> Vec<(f64, f32)> {
    let out: Vec<(f64, f32)> = freezes
        .iter()
        .filter_map(|(song, j)| Some((*song, (j["clocks"]["timeSinceLevelLoad"].as_f64()? + j["clocks"]["timeHelperOffset"][1].as_f64()? - song) as f32)))
        .collect();
    if !out.is_empty() {
        println!("probe clocks: {:?}", out);
    }
    out
}

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

/// The environment particle systems' state at a capture, as the JS player's pcref handoffs: the shader clock offset and
/// its drift since the run's first capture, the systems' loop phase (BigSmokePS first) on the TimeHelper scene clock,
/// one live particle's age as the reference, and each dumped system's per-run randomSeed + particles [age, life, size,
/// rotation].
fn particle_handoff(freezes: &[(f64, Value)], t: f64, shader_off: Option<f64>, first_off: Option<f64>) -> (bsr_particles::ClockParams, std::collections::HashMap<String, bsr_particles::SeedRef>) {
    let mut clock = bsr_particles::ClockParams { shader_clock_offset: shader_off.map(r4), ..Default::default() };
    if let (Some(a), Some(b)) = (shader_off, first_off) {
        clock.harness_drift = r4(r4(a) - r4(b));
    }
    let mut seeds = std::collections::HashMap::new();
    let Some((_, d)) = freezes.iter().find(|(s, _)| (s - t).abs() < 0.01) else { return (clock, seeds) };
    let systems: Vec<&Value> = d["components"]["ParticleSystem"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    // SaberBurnMarkSparklePS (PlayersPlace) lives in the environment scene but plays on saber contact
    let mut env: Vec<&Value> = systems
        .iter()
        .copied()
        .filter(|s| {
            let p = s["path"].as_str().unwrap_or("");
            p.split(':').next().unwrap_or("").ends_with("Environment") && s["particles"]["isPlaying"].as_bool() == Some(true) && !p.contains("/SaberBurnMarksParticles/")
        })
        .collect();
    env.sort_by_key(|s| if s["path"].as_str().unwrap_or("").ends_with("/BigSmokePS") { 0 } else { 1 });
    if let Some(e0) = env.first() {
        let phase = e0["particles"]["time"].as_f64().unwrap_or(0.0) - t;
        let scene_t = d["timeHelper"][0]["time"].as_f64().map_or(phase, |x| x - t);
        clock.particle_clock_offset = Some(r4(phase + 5.0 * ((scene_t - phase) / 5.0).round()));
        if let Some(rf) = env.iter().find(|s| s["particles"]["list"].as_array().is_some_and(|l| !l.is_empty())) {
            let name = rf["path"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            let age = rf["particles"]["list"].as_array().unwrap().iter().filter_map(|p| p["age"].as_f64()).fold(f64::INFINITY, f64::min);
            clock.reference = Some((name, r4(age)));
            // the age is the capture's: the shot's frame (the crossing frame, a few ms on) keeps the anchor's grid step
            clock.reference_time = Some(t);
        }
    }
    for s in &systems {
        let path = s["path"].as_str().unwrap_or("");
        let (scene_name, sys_path) = path.split_once(':').unwrap_or(("", path));
        let p = &s["particles"];
        let parts: Vec<[f64; 4]> = p["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|q| q.get("localPos").is_some() && q.get("rot").is_some())
            .filter_map(|q| Some([q["age"].as_f64()?, q["life"].as_f64()?, q["size"].as_f64()?, q["rot"].as_f64()?]))
            .collect();
        if !scene_name.ends_with("Environment") || p["isPlaying"].as_bool() != Some(true) || parts.is_empty() || seeds.contains_key(sys_path) {
            continue;
        }
        seeds.insert(sys_path.to_string(), bsr_particles::SeedRef { seed: p["randomSeed"].as_u64().map(|x| x as u32), parts });
    }
    (clock, seeds)
}

/// The pair's probe dump of AudioLink's `_AudioTexture` at song time `t` (`freeze-N-t<t>.AudioTexture.rgbaf32`: 128 x 64
/// float RGBA, rows bottom first), with its file name.
#[cfg(feature = "vivify")]
fn vivify_audio_dump(pair: &Path, t: f64) -> Option<(String, Vec<f32>)> {
    let suffix = format!("-t{t:.3}.AudioTexture.rgbaf32");
    let f = std::fs::read_dir(pair.join("probe")).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&suffix)))?;
    let bytes = std::fs::read(&f).ok()?;
    let px: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Some((f.file_name()?.to_string_lossy().to_string(), px))
}

/// Our AudioLink texture against a capture's dump (both 128 x 64 RGBA, row 0 first): per row group the mean / max |d| of
/// the channels AudioLink writes, and the chronotensity cells decoded (ours, the game's).
#[cfg(feature = "vivify")]
fn audio_link_cmp(ours: &[f32], game: &[f32]) -> Vec<String> {
    let px = |t: &[f32], x: usize, y: usize, c: usize| t.get((y * 128 + x) * 4 + c).copied().unwrap_or(0.0);
    let group = |name: &str, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, cs: &[usize]| {
        let (mut sum, mut max, mut n) = (0.0f64, 0.0f32, 0usize);
        for y in ys.clone() {
            for x in xs.clone() {
                for &c in cs {
                    let (a, b) = (px(ours, x, y, c), px(game, x, y, c));
                    if a.is_nan() || b.is_nan() {
                        continue;
                    }
                    let d = (a - b).abs();
                    sum += d as f64;
                    max = max.max(d);
                    n += 1;
                }
            }
        }
        let mean_ours = ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y))).map(|(x, y)| px(ours, x, y, cs[0]) as f64).sum::<f64>() / (xs.len() * ys.len()).max(1) as f64;
        let mean_game = ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y))).map(|(x, y)| px(game, x, y, cs[0]) as f64).sum::<f64>() / (xs.len() * ys.len()).max(1) as f64;
        format!("{name}: mean |d| {:.4} max {:.4} (means ours {mean_ours:.4} game {mean_game:.4})", sum / n.max(1) as f64, max)
    };
    let mut out = vec![
        group("4-band head (x 0)", 0..1, 0..4, &[0]),
        group("4-band history (x 1..127)", 1..128, 0..4, &[0]),
        group("DFT magEQ / filtered", 0..128, 4..6, &[1, 2]),
        group("VU RMS / peak (8, 22)", 8..9, 22..23, &[0, 1, 2, 3]),
        group("VU markers (9, 22)", 9..10, 22..23, &[0, 1, 2, 3]),
        group("autogain (11, 22)", 11..12, 22..23, &[0, 1]),
        group("history timing (4, 23)", 4..5, 23..24, &[0]),
        group("filtered bands", 0..16, 28..32, &[0]),
        group("filtered VU", 24..28, 28..32, &[0]),
    ];
    for b in 0..4 {
        out.push(group(&format!("history band {b}"), 1..128, b..b + 1, &[0]));
        out.push(group(&format!("filtered band {b}"), 0..16, 28 + b..29 + b, &[0]));
    }
    let chrono = |t: &[f32], x: usize, y: usize| (0..4).map(|c| px(t, x, y, c) as u32 * (1u32 << (10 * c))).fold(0u32, |a, v| a.wrapping_add(v)) as i64 - (1i64 << 30);
    let cells: Vec<String> = (0..4)
        .flat_map(|y| (16..24).map(move |x| (x, 28 + y)))
        .map(|(x, y)| format!("({x},{y}) {}/{}", chrono(ours, x, y), chrono(game, x, y)))
        .collect();
    out.push(format!("chronotensity - 2^30 (ours/game): {}", cells.join(" ")));
    out
}

/// The Vivify prefabs' playing particle systems of the freeze dump at capture time `t`, in the dump's order: the path
/// without its scene ("<Prefab>(Clone)/<path>"), the randomSeed, the listed particles.
#[cfg(feature = "vivify")]
fn vivify_particle_dumps(freezes: &[(f64, Value)], t: f64) -> Vec<(String, u32, Vec<bsr_particles::sim::DumpParticle>)> {
    let Some((_, d)) = freezes.iter().find(|(s, _)| (s - t).abs() < 0.01) else { return Vec::new() };
    let mut out = Vec::new();
    for s in d["components"]["ParticleSystem"].as_array().into_iter().flatten() {
        let path = s["path"].as_str().unwrap_or("");
        let Some((_, rest)) = path.split_once(':') else { continue };
        let p = &s["particles"];
        if !rest.split('/').next().unwrap_or("").ends_with("(Clone)") || p["isPlaying"].as_bool() != Some(true) {
            continue;
        }
        let Some(seed) = p["randomSeed"].as_u64() else { continue };
        let parts = p["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|q| {
                let r3 = q["rot3"].as_array().filter(|a| a.len() == 3).map(|a| [0, 1, 2].map(|i| a[i].as_f64().unwrap_or(0.0)));
                Some(bsr_particles::sim::DumpParticle { age: q["age"].as_f64()?, life: q["startLife"].as_f64().or(q["life"].as_f64())?, rs: q["seed"].as_u64().map(|x| x as u32), size: q["size"].as_f64(), rot3: r3 })
            })
            .collect();
        out.push((rest.to_string(), seed as u32, parts));
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pair = PathBuf::from(arg(&args, "--pair").expect("--pair <cmp dir>"));
    let envs = PathBuf::from(arg(&args, "--envs").unwrap_or_else(|| "web/envs".into()));
    let out = PathBuf::from(arg(&args, "--out").unwrap_or_else(|| "shots".into()));
    let only: Option<Vec<usize>> = arg(&args, "--shots").map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let repeat: usize = arg(&args, "--repeat").map_or(1, |v| v.parse().unwrap());
    std::fs::create_dir_all(&out).expect("out dir");
    if let Some(spec) = arg(&args, "--path-map") {
        let pairs = spec.split(';').filter(|s| !s.is_empty()).map(|s| s.split_once('=').map(|(f, t)| (f.to_string(), t.to_string())).expect("--path-map <from>=<to>[;...]")).collect();
        PATH_MAP.set(pairs).expect("path map");
    }

    let summary = read_json(&pair.join("summary.json"));
    let run_dir = mapped(summary["gameRun"].as_str().expect("summary gameRun"));
    let run = read_json(&run_dir.join("run.json"));
    let replay_path = mapped(run["replay"].as_str().expect("run.json replay"));
    let hash = summary["replay"]["hash"].as_str().expect("replay hash");
    let catalog = mapped(r"D:\bsq-perf\pcref\webparity");
    let map_path = catalog.join("maps").join(format!("{hash}.zip"));
    let captures_path = std::fs::read_dir(&run_dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".captures.json")).expect("captures.json");
    let captures = read_json(&captures_path);

    let replay = bsr_format::bsor::decode(&std::fs::read(&replay_path).unwrap()).expect("bsor");
    // the game version the capture ran, for version-dependent Vivify behaviour (no TextMeshPro text from 1.42.1):
    // --vivify-game-version, else the run log's, else the replay's
    #[cfg(feature = "vivify")]
    let vivify_game_version: Option<String> = arg(&args, "--vivify-game-version").or_else(|| {
        let log = std::fs::read_to_string(run_dir.join("bsipa.log")).ok()?;
        let at = log.find("Game version set early to ")? + "Game version set early to ".len();
        log[at..].split_whitespace().next().map(str::to_string)
    }).or_else(|| Some(replay.info.game_version.clone()).filter(|v| !v.is_empty()));
    let files = MapFiles::from_entries(read_zip(&std::fs::read(&map_path).unwrap()).expect("zip"));
    let map = files.load(&replay.info.mode, &replay.info.difficulty).expect("map").expect("difficulty");
    let scene = environment_scene(&map);
    let scenes = read_json(&envs.join("scenes.json"));
    let stem = scenes[&scene].as_str().unwrap_or("weave").to_string();
    let mut pack_bytes = read_pack(&envs.join(format!("{stem}.bsenv.gz")));
    println!("pair {} env {scene} ({stem}) replay {}", pair.display(), replay_path.display());
    // --tex-override <texture file part>=<png>[,...]: the texture's stored levels replaced by a PNG (as the probe's
    // _MainTex override), nearest-resampled to each level, rows flipped into Unity order; R8 / RGBA8 textures only
    for spec in arg(&args, "--tex-override").into_iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()) {
        let (part, png) = spec.split_once('=').expect("--tex-override <file part>=<png>");
        let img = image::open(png).unwrap_or_else(|e| panic!("{png}: {e}")).to_rgba8();
        let edits: Vec<(usize, Vec<u8>, String)> = {
            let p = bsr_pack::Pack::read(&pack_bytes).expect("pack");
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
    let pack_bytes = pack_bytes;

    // Chroma's player settings (none: the mod's defaults, the harness's)
    let chroma = bsr_game::ChromaSettings {
        events_disabled: args.iter().any(|a| a == "--no-chroma-events"),
        environment_disabled: args.iter().any(|a| a == "--no-chroma-environment"),
        note_colors_disabled: args.iter().any(|a| a == "--no-chroma-note-colors"),
    };
    if chroma != bsr_game::ChromaSettings::default() {
        let m = bsr_game::level::Mods::of(&map, &chroma);
        println!("chroma settings: {chroma:?} (Chroma runs: {}, note colors off: {})", m.chroma, m.no_note_colors);
    }
    let level = Level::new(&map, &replay, &Options { chroma, ..Options::default() });
    let mut game = Game::new(level);
    let track = ReplayTrack::new(&replay);
    let pack = bsr_pack::Pack::read(&pack_bytes).expect("pack");
    // the capture run's own frames (gameclock.json, or --frames <file>: another run's): the frame-quantized light
    // effects run on them, with the harness's fixed random (IRandom.Sample = 0.25)
    let clock = std::fs::read(pair.join("gameclock.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let clock = arg(&args, "--frames").map(|p| read_json(Path::new(&p))).or(clock);
    let frames: Vec<f32> = clock.as_ref().and_then(|c| c["frames"].as_array()).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect());
    // each capture's crossing frame deltaTime: the whole frame, only its song step is trimmed to the capture time
    // (bsipa.log: "freeze step: crossing <T> at song time <S> (delta <D> -> <d>)")
    let crossing_dts: Vec<(f64, f32)> = std::fs::read(run_dir.join("bsipa.log"))
        .map(|b| {
            String::from_utf8_lossy(&b)
                .lines()
                .filter_map(|l| {
                    let rest = &l[l.find("freeze step: crossing ")? + "freeze step: crossing ".len()..];
                    let at: f64 = rest.split_whitespace().next()?.parse().ok()?;
                    let delta = &rest[rest.find("(delta ")? + "(delta ".len()..];
                    Some((at, delta.split_whitespace().next()?.parse().ok()?))
                })
                .collect()
        })
        .unwrap_or_default();
    let options = LightOptions { time_scale: track.time_scale, fixed_random: Some(0.25), frame_times: (!frames.is_empty()).then(|| frames.clone()), ..LightOptions::default() };
    // the run's fixed steps for the ring simulation (--no-fixed-steps: the song-time grid), each capture's
    // TimeHelper.Time, and the capture times the harness froze at (--no-freeze-rule: none)
    let (fixed_steps, time_helper) = lights_pcref_clocks(clock.as_ref(), &run_dir, &args);
    let freezes: Vec<f32> = if args.iter().any(|a| a == "--no-freeze-rule") { Vec::new() } else { captures["shots"].as_array().into_iter().flatten().filter_map(|s| s["songTime"].as_f64()).map(|t| t as f32).collect() };
    let options = LightOptions { fixed_steps, time_helper, freezes, ..options };
    // the viewer's graphics options (all off = the pcref harness's settings)
    let no_bloom = args.iter().any(|a| a == "--no-bloom");
    let no_displacement = args.iter().any(|a| a == "--no-screen-displacement");
    let no_smoke = args.iter().any(|a| a == "--no-smoke");
    let no_effects = args.iter().any(|a| a == "--no-effects");
    let arc_intensity: f32 = arg(&args, "--arc-visibility").map_or(1.0, |v| match v.as_str() {
        "none" => 0.0,
        "low" => 0.5,
        "standard" => 1.0,
        "high" => 1.5,
        _ => panic!("--arc-visibility none|low|standard|high"),
    });
    let options = LightOptions { quality: bsr_game::lights::GraphicsQuality { post_process: !no_bloom, screen_displacement: !no_displacement, smoke: !no_smoke }, chroma, ..options };
    let preset_map = if args.iter().any(|a| a == "--strobe-filter") {
        let (m, st) = bsr_game::strobe_filter::filtered(&map, &environment_scene(&map));
        println!("strobe filter: {st:?}");
        Some(m)
    } else if no_effects {
        let (m, source) = bsr_game::no_effects::filtered(&map, &environment_scene(&map));
        println!("no effects: {source:?} ({} basic events, {} event box groups)", m.beatmap.basic_events.len(), m.beatmap.light_color_event_box_groups.len() + m.beatmap.light_rotation_event_box_groups.len() + m.beatmap.light_translation_event_box_groups.len() + m.beatmap.fx_event_box_groups.len());
        Some(m)
    } else {
        None
    };
    let light_map = preset_map.as_ref().unwrap_or(&map);
    // the arcs' saber attraction on the run's own clock; --no-arc-clock: the song-time grid and the replay's frames
    // (normal viewing)
    if !args.iter().any(|a| a == "--no-arc-clock") {
        if let Some(c) = clock.as_ref() {
            let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
            let mut frames: Vec<f32> = c["frames"].as_array().into_iter().flatten().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
            frames.sort_by(f32::total_cmp);
            let run_clock = bsr_game::arcs::RunClock {
                cuts: c["cuts"].as_array().into_iter().flatten().map(|x| x.as_f64().map_or(f32::NEG_INFINITY, |v| v as f32)).collect(),
                frames,
                steps: c["freezes"].as_array().into_iter().flatten().filter_map(|f| Some((num(&f["songTime"])? as f32, f["steps"].as_u64()? as usize))).collect(),
                interp: probe_freezes(&run_dir).iter().filter_map(|(t, v)| Some((*t as f32, v["timeHelper"][0]["interpolationFactor"].as_f64()? as f32))).collect(),
            };
            game.set_arc_run_clock(Some(run_clock));
        }
    }
    let mut show = LightShow::new(light_map, &pack, &track.times, &options);
    // 90 / 360 lane rotation and the chevron clones, before the rig is bound (--no-lane-rotation: A/B)
    if !args.iter().any(|a| a == "--no-lane-rotation") {
        show.set_level(game.level());
    }

    if args.iter().any(|a| a == "--fx") {
        // diagnostics: the light show's FloatFx targets by kind and property (node names), and their values at the shots
        let fx = show.rig().fx.clone();
        let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for f in &fx {
            let name = pack.nodes.get(f.target.node as usize).map_or("?", |n| n.name.as_str());
            by.entry(format!("{:?} {:?}", f.kind, f.property)).or_default().push(format!("{name}#{}", f.target.instance));
        }
        for (k, v) in &by {
            println!("fx {k}: {} targets, e.g. {:?}", v.len(), &v[..v.len().min(4)]);
        }
        let mut lf = LightFrame::default();
        if let Some(kind) = arg(&args, "--fx-scan") {
            // the song every 0.25 s: the times the targets of kinds containing `kind` change value (min..max)
            let mut last = String::new();
            let mut t = 0.0;
            while t < 600.0 {
                show.frame(t, &mut lf);
                let (mut mn, mut mx) = (f32::MAX, f32::MIN);
                for (i, f) in fx.iter().enumerate() {
                    if format!("{:?}", f.kind).contains(kind.as_str()) {
                        mn = mn.min(lf.fx[i][0]);
                        mx = mx.max(lf.fx[i][0]);
                    }
                }
                let now = format!("{mn:.2}..{mx:.2}");
                if now != last {
                    println!("  t {t:.2}: {kind} {now}");
                    last = now;
                }
                t += 0.25;
            }
            return;
        }
        for shot in captures["shots"].as_array().unwrap() {
            let t = shot["songTime"].as_f64().unwrap();
            show.frame(t, &mut lf);
            let mut vals: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
            for (i, f) in fx.iter().enumerate() {
                vals.entry(format!("{:?} {:?}", f.kind, f.property)).or_default().push(lf.fx[i][0]);
            }
            for (k, v) in &vals {
                let (mn, mx) = v.iter().fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
                println!("  t {t}: {k} values {mn:.3}..{mx:.3}");
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--debris-scan") {
        // diagnostics without rendering: the cut debris each capture shows (the harness freeze emulated as in the render)
        let settle = captures["settle"].as_u64().unwrap_or(60) as u32;
        let run_clock = (!frames.is_empty()).then(|| bsr_game::debris::RunClock { times: frames.clone(), freezes: clock_freezes(clock.as_ref()), dts: frame_dts(clock.as_ref(), &frames, &crossing_dts) });
        let spawner = bsr_game::debris::NoteDebrisSpawner::new(game.level(), &replay.notes, run_clock);
        let mut states = Vec::new();
        let shots = captures["shots"].as_array().unwrap();
        for (k, shot) in shots.iter().enumerate() {
            let t_shot = shot["songTime"].as_f64().unwrap();
            let pose_index = shots[..k].iter().rev().take_while(|s| s["songTime"].as_f64() == Some(t_shot)).count() as u32 + 1;
            let t = frames.iter().copied().filter(|&x| x as f64 >= t_shot - 1e-4).fold(f32::INFINITY, f32::min).min((t_shot + 0.1) as f32);
            spawner.frame_frozen(t, (settle + 1) * pose_index, 0.0, &mut states);
            let n_frozen = states.len();
            spawner.frame(t, &mut states);
            println!("debris-scan shot {} t {t_shot}: {} halves live at the crossing, {n_frozen} after the freeze", k + 1, states.len());
        }
        return;
    }
    // --default-limits: the WebGPU spec's default limits instead of the adapter's (what a browser offering nothing more
    // gives)
    let limits = if args.iter().any(|a| a == "--default-limits") { gpu::LimitsChoice::SpecDefault } else { gpu::LimitsChoice::Adapter };
    // --vulkan instead of D3D12 (diagnostics: programs D3D12's FXC refuses compile through SPIR-V there)
    let instance = if args.iter().any(|a| a == "--vulkan") {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        println!("backend: Vulkan (--vulkan)");
        wgpu::Instance::new(desc)
    } else {
        gpu::instance()
    };
    let gpu = pollster::block_on(Gpu::with_limits(instance, None, limits)).expect("gpu");
    if limits == gpu::LimitsChoice::SpecDefault {
        println!("device limits: the WebGPU defaults (--default-limits)");
    }
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, format);
    renderer.random_value = Some(0.25);
    // the harness's probe answers CutoutEffect.Start's Random.onUnitSphere with the same fixed random
    renderer.objects.fixed_random = Some(0.25);
    // a pcref render: per-run particle seeds take a fixed stand-in until the run's dump names them
    renderer.particle_harness = true;
    // the game shaders' clock minus the song time per capture: --shader-clock <s>, else the run's probe clocks
    let fixed_clock: Option<f32> = arg(&args, "--shader-clock").map(|v| v.parse().expect("--shader-clock"));
    let freezes = probe_freezes(&run_dir);
    let clocks = probe_clocks(&freezes);
    if fixed_clock.is_none() && clocks.is_empty() {
        println!("no probe clocks for this run: shader clock = song time");
    }
    // --engine-ab <bits>: material features as before a change (bsr_engine::material::AB_*; same-build A/B)
    if let Some(bits) = arg(&args, "--engine-ab") {
        bsr_engine::material::ENGINE_AB.store(bits.parse().expect("--engine-ab <bits>"), std::sync::atomic::Ordering::Relaxed);
    }
    // --no-bundles: the environment's draw lists encoded every frame instead of replayed from render bundles.
    // --vivify-full-layout: every reflected binding in both stages (A/B); --vivify-max-textures N: at most N sampled
    // textures per stage (the programs over it fail, their draws skipped)
    if args.iter().any(|a| a == "--no-bundles") {
        renderer.set_direct_draws(&gpu.device, true);
    }
    if args.iter().any(|a| a == "--vivify-full-layout") {
        bsr_engine::vivify::PROGRAM_LAYOUT_AB.store(bsr_engine::vivify::AB_FULL_LAYOUT, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(n) = arg(&args, "--vivify-max-textures") {
        bsr_engine::vivify::PROGRAM_TEXTURE_LIMIT.store(n.parse().expect("--vivify-max-textures <n>"), std::sync::atomic::Ordering::Relaxed);
    }
    // --vivify-anim-colors raw|hdr|nonhdr: Animator colour curves written as the clip holds them, or only the [HDR] /
    // the other colour properties converted gamma -> linear (diagnostics)
    if let Some(mode) = arg(&args, "--vivify-anim-colors") {
        let m = match mode.as_str() {
            "raw" => 1,
            "hdr" => 2,
            "nonhdr" => 3,
            _ => 0,
        };
        bsr_engine::vivify::ANIM_COLOR_AB.store(m, std::sync::atomic::Ordering::Relaxed);
    }
    // --hide-parts <env part keys, e.g. light:back-laser,obj:platform,sky; --list-parts prints them>
    if let Some(aa) = arg(&args, "--aa") {
        let level: u32 = aa.parse().expect("--aa <0|4>");
        assert!(level == 0 || level == 4, "--aa <0|4>");
        renderer.set_samples(&gpu.device, bsr_engine::graphics::main_samples(level));
    }
    if let Some(q) = arg(&args, "--mirror-quality") {
        let i = ["off", "medium", "high"].iter().position(|n| *n == q).expect("--mirror-quality off|medium|high");
        renderer.mirror_quality = bsr_engine::graphics::MirrorQuality::from_index(i as u32);
    }
    renderer.set_post_process(!no_bloom);
    let hide_parts: Vec<String> = arg(&args, "--hide-parts").into_iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()).collect();
    for v in arg(&args, "--side-views").into_iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()) {
        let (i, d) = match v.as_str() {
            "back" => (0, bsr_engine::side_views::SideView::BACK),
            "right" => (1, bsr_engine::side_views::SideView::RIGHT),
            "top" => (2, bsr_engine::side_views::SideView::TOP),
            _ => panic!("--side-views: unknown view {v}"),
        };
        renderer.side_views.set(i, bsr_engine::side_views::SideView { enabled: true, ..d });
    }
    // --side-fullscreen <back|right|top>: that (enabled) side view fullscreen, the main view in the top-left quarter
    if let Some(v) = arg(&args, "--side-fullscreen") {
        renderer.side_views.fullscreen = Some(["back", "right", "top"].iter().position(|n| *n == v).expect("--side-fullscreen back|right|top"));
    }
    let t0 = std::time::Instant::now();
    let stats = renderer.load_env(&gpu.device, &gpu.queue, &pack_bytes).expect("load pack");
    if args.iter().any(|a| a == "--list-parts") {
        println!("parts {}", renderer.env_parts_json());
    }
    for k in &hide_parts {
        assert!(renderer.env_parts_json().contains(&format!("\"key\":\"{k}\"")) || k == "chroma", "--hide-parts: no part {k} in this environment");
    }
    if !hide_parts.is_empty() {
        let name = renderer.env_name().unwrap_or("").to_string();
        renderer.hidden_env_parts.insert(name, hide_parts);
    }
    // --hide <name part>[,<name part>...]: scene nodes left out (diagnostics: which renderer draws what)
    for filter in arg(&args, "--hide").into_iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()) {
        println!("hidden {} nodes matching {filter:?}", renderer.debug_hide_nodes(&filter));
    }
    // --node-pos <node name>=x,y,z[;...]: the probe's localPosition override (diagnostics)
    for spec in arg(&args, "--node-pos").into_iter().flat_map(|s| s.split(';').map(str::to_string).collect::<Vec<_>>()) {
        let (name, v) = spec.split_once('=').expect("--node-pos <name>=x,y,z");
        let c: Vec<f32> = v.split(',').map(|x| x.parse().expect("--node-pos x,y,z")).collect();
        println!("moved {} nodes named {name:?} to {c:?}", renderer.debug_set_local_position(name, Vec3::new(c[0], c[1], c[2])));
    }
    // the legacy Animations' clock: a playing state's time = phase + the game time since its start (phase = p · length
    // with RandomAnimationStartTime). Culled states read stale, so the start is the earliest over every freeze's playing
    // states; a Chroma duplicate's random start runs later (the clone lag). --no-anim-clock: the normal-viewing clock
    {
        let p = renderer.random_value;
        let mut clock = bsr_engine::legacy_anim::AnimClock { time_scale: track.time_scale, fixed_random: p, ..Default::default() };
        let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
        let (mut starts, mut clone_starts) = (Vec::new(), Vec::new());
        let dumps: Vec<(f64, f64)> = freezes.iter().filter_map(|(t, d)| Some((*t, num(&d["timeSinceLevelLoad"])?))).collect();
        for (_, d) in freezes.iter().filter(|_| p.is_some() && !args.iter().any(|a| a == "--no-anim-clock")) {
            let Some(tsll) = num(&d["timeSinceLevelLoad"]) else { continue };
            let comps = &d["components"];
            let random: std::collections::HashSet<&str> = comps["RandomAnimationStartTime"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["enabled"].as_bool() == Some(true) && r["active"].as_bool() == Some(true))
                .filter_map(|r| r["fields"]["_animation"].as_str())
                .collect();
            for a in comps["Animation"].as_array().into_iter().flatten() {
                let path = a["path"].as_str().unwrap_or("");
                if !path.split(':').next().unwrap_or("").ends_with("Environment") || a["animation"]["isPlaying"].as_bool() != Some(true) {
                    continue;
                }
                let rs = random.contains(format!("Animation@{path}").as_str());
                for s in a["animation"]["states"].as_array().into_iter().flatten().filter(|s| s["enabled"].as_bool() == Some(true)) {
                    let (Some(time), Some(len)) = (s["time"].as_f64(), s["length"].as_f64()) else { continue };
                    let phase = if rs { p.unwrap_or(0.0) as f64 * len } else { 0.0 };
                    if rs && path.contains("(Clone)") { clone_starts.push(tsll - (time - phase)) } else { starts.push(tsll - (time - phase)) }
                }
            }
        }
        let min = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
        let mut start = (!starts.is_empty()).then(|| min(&starts));
        if !clone_starts.is_empty() {
            let cs = min(&clone_starts);
            let s = *start.get_or_insert(cs - bsr_engine::legacy_anim::CLONE_START_LAG as f64);
            clock.clone_lag = (cs - s) as f32;
        }
        if let Some(s) = start {
            clock.offsets = dumps.iter().map(|(t, tsll)| (*t as f32, (tsll - s - t) as f32)).collect();
            println!("anim clock: start {s:.4}, clone lag {:.4}, offsets {:?}", clock.clone_lag, clock.offsets);
        }
        renderer.set_anim_clock(clock);
    }
    renderer.bind_light_show(&gpu.device, show.rig());
    if args.iter().any(|a| a == "--list-parts") {
        // with the show bound: a Chroma show's "chroma" part
        println!("parts bound {}", renderer.env_parts_json());
    }
    // --no-coll: the tube collision / reflection effects left out (same-build A/B)
    renderer.debug_set_collisions(!args.iter().any(|a| a == "--no-coll"));
    renderer.set_color_scheme(&gpu.device, &gpu.queue, show.scheme());
    // the particle clock runs song time / the time scale
    renderer.set_particle_events(&bsr_particles::BasicEvents::from_map(light_map), show.scheme());
    if let Some(ps) = renderer.particles_mut() {
        ps.set_time_scale(track.time_scale as f64);
    }
    let no_particle_dump = args.iter().any(|a| a == "--no-particle-dump");
    // f64: the anchors place emissions within a frame's microseconds
    let frames64: Vec<f64> = clock.as_ref().and_then(|c| c["frames"].as_array()).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_f64()).collect());
    // the run's FrameDetail deltaTimes ([songTime, deltaTime, ...] per frame within 3 s before each capture), by the
    // frame's f32 song time
    let mut detail_dts = std::collections::HashMap::new();
    for row in clock.as_ref().and_then(|c| c["detail"].as_array()).into_iter().flatten() {
        if let (Some(t), Some(dt)) = (row.get(0).and_then(Value::as_f64), row.get(1).and_then(Value::as_f64)) {
            detail_dts.insert((t as f32).to_bits(), dt);
        }
    }
    let frame_times = bsr_particles::FrameTimes {
        times: frames64.clone(),
        dts: frames64.iter().map(|t| detail_dts.get(&(*t as f32).to_bits()).copied().unwrap_or(f64::NAN)).collect(),
        freeze: None,
    };
    // the Vivify prefabs' stepped particle paths on the run's median frame step, as the game stepped them (the page steps
    // at 90 Hz); --vivify-path-hz <hz> sets one
    #[cfg(feature = "vivify")]
    {
        let mut steps: Vec<f64> = frames64.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 1e-4 && *d < 0.1).collect();
        steps.sort_by(f64::total_cmp);
        let dt = match arg(&args, "--vivify-path-hz") {
            Some(hz) => Some(1.0 / hz.parse::<f64>().expect("--vivify-path-hz <hz>")),
            None => steps.get(steps.len() / 2).map(|d| *d / track.time_scale as f64),
        };
        bsr_particles::sim::set_path_frame(dt);
        if let Some(dt) = dt {
            println!("vivify particle paths: {:.3} ms steps ({:.1} Hz)", dt * 1000.0, 1.0 / dt);
        }
    }
    let first_clock = clocks.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1 as f64);
    // the object colors (the environment's scheme, the beatmap's and SongCore's overrides); Heck's base providers read
    // the resolved scheme
    let colors = {
        use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors};
        let gc = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
        let beatmap = beatmap_scheme(&map.info, &map.difficulty).filter(|b| b.override_notes).map(|b| [gc(&b.saber_a), gc(&b.saber_b), gc(&b.obstacles)]);
        let sc = songcore_colors(&map.info, &map.difficulty);
        bsr_engine::objects::colors::ObjectColors::from_environment(&pack.env_data["lighting"]["colorScheme"]).with_overrides(beatmap, [sc.color_left, sc.color_right, sc.obstacle])
    };
    let mirrored = game.level().mirrored;
    game.set_provider_colors(colors.provider_colors(show.scheme(), mirrored));
    let objects_path = envs.parent().unwrap_or(Path::new(".")).join("objects.bsobj.gz");
    if !args.iter().any(|a| a == "--no-objects") {
        if let Ok(bytes) = std::fs::read(&objects_path) {
            let raw = maybe_gunzip(bytes, "gunzip");
            match renderer.objects.load_assets(&gpu.device, &gpu.queue, &raw) {
                Ok(st) => println!("objects: {st:?}"),
                Err(e) => println!("objects: {e}"),
            }
            // the note spawn flashes and the cut debris run on the run's own frames and the deltaTimes it logged
            if !frames.is_empty() {
                let dts = frame_dts(clock.as_ref(), &frames, &crossing_dts);
                renderer.objects.set_frame_clock(Some(bsr_game::beat_effects::FrameClock { times: frames.clone(), dts }));
                // a cut the capture's crossing frame reaches arrives in the first frozen frame (the shockwave's and
                // the debris' delivery)
                renderer.objects.capture_freezes = clock_freezes(clock.as_ref());
            }
            renderer.objects.set_level(game.level());
            if !args.iter().any(|a| a == "--no-debris") {
                renderer.objects.set_cut_infos(game.level(), &replay.notes);
            }
            // the capture's debris: the main camera culls NoteDebris under reduceDebris (the pair's PlayerData.dat, else
            // the harness's quest-PlayerData.dat: on), and BSQBenchmark disables the NoteDebris renderers unless
            // captureEffects=1
            let player = std::fs::read(pair.join("PlayerData.dat")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            renderer.objects.viewer.debris = player.is_some_and(|p| p["localPlayers"][0]["playerSpecificSettings"]["reduceDebris"] == Value::Bool(false));
            if run["tweaks"]["captureEffects"].as_str() != Some("1") {
                renderer.objects.hide_group("debris");
            }
            // the captures hide the saber trails (BSQBenchmark Capture.HideTrails)
            renderer.objects.show_trails = args.iter().any(|a| a == "--trails");
            // --trail-intensity <x>: saberTrailIntensity (the harness's 0.5)
            if let Some(v) = arg(&args, "--trail-intensity") {
                renderer.objects.viewer.trail_alpha = v.parse().expect("--trail-intensity <x>");
            }
            // without screen displacement: the wall cores' ObstacleCoreLW, no note-cut ring
            if no_displacement {
                renderer.objects.screen_displacement = false;
                renderer.objects.hide_group("shockwave");
            }
            // --objects-ab <bits>: the object behaviour before a change (same-build A/B)
            renderer.objects.ab = arg(&args, "--objects-ab").map_or(0, |v| v.parse().expect("--objects-ab <bits>"));
            for g in arg(&args, "--hide-objects").into_iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()) {
                assert!(renderer.objects.hide_group(&g), "--hide-objects: unknown group {g}");
            }
            renderer.objects.set_colors(colors);
            let lane = &pack.env_data["lighting"]["environmentSizeData"]["trackLaneType"];
            renderer.objects.track_lane_y = if lane.as_i64() == Some(0) { -100.0 } else { 0.0 };
        }
    }
    // Vivify (feature `vivify`) for difficulties that require it
    #[cfg(feature = "vivify")]
    if !args.iter().any(|a| a == "--no-vivify") {
        let v0 = std::time::Instant::now();
        // --vivify-shaders glsl|dxbc: one shader path only (default: the Windows programs, GLSL where they fail);
        // --vivify-prime-all: every pipeline created during the load (by default each at the first frame showing it)
        let v = bsr_engine::vivify::attach(&gpu.device, &gpu.queue, &renderer, &files, &map, arg(&args, "--vivify-shaders").as_deref(), vivify_game_version.as_deref(), args.iter().any(|a| a == "--vivify-prime-all"));
        renderer.set_vivify(v);
        if let Some(v) = &renderer.vivify {
            println!("vivify: {} ({:.0} ms)", v.report, v0.elapsed().as_secs_f64() * 1000.0);
            println!("vivify load: {}", v.load_report);
            for l in v.log.iter().take(40) {
                println!("  vivify: {l}");
            }
        }
    }
    // --ext <library>: an extension module (bsr-ext) drawing through the renderer, as the harness runs the game (FPFC:
    // the main view a desktop camera). --ext-setup <setup.json>: what it equips, a SetupDocument whose groups name local
    // preset files (`file`, relative to the JSON's folder); --ext-preset <file>: one preset as the first group of both
    // saber lists (the colors of the same hand's notes).
    if let Some(lib) = arg(&args, "--ext") {
        let bridge = bsr_engine::ext::LibraryBridge::open(Path::new(&lib)).unwrap_or_else(|e| panic!("--ext {lib}: {e}"));
        let name = renderer.set_ext(&gpu.device, &gpu.queue, Some(Box::new(bridge))).unwrap_or_else(|e| panic!("--ext {lib}: {e}"));
        println!("extension: {name}");
        // the frames at a capture's paused time are the harness's frozen frames; the poses are a frame late as BeatLeader's
        // replayer shows them in the game (--ext-no-lag: the frame's own poses)
        if let Some(x) = renderer.ext.as_mut() {
            x.frozen_frames = true;
            x.pose_lag = !args.iter().any(|a| a == "--ext-no-lag");
            x.sync_pipelines = true;
        }
        renderer.ext_eye = bsr_ext::Eye::Desktop;
        let scheme = [colors.saber_a, colors.saber_b];
        renderer.ext_send(&gpu.device, &gpu.queue, &bsr_ext::Message::Replay(bsr_engine::ext::replay_info(game.level(), &replay.custom_data, 0.0, &replay.info.modifiers, scheme, true)));
        renderer.objects.set_ext_events(game.level(), &replay.notes);
        let mut groups: Vec<(bsr_ext::Slot, String, bsr_ext::GroupSettings)> = Vec::new();
        if let Some(p) = arg(&args, "--ext-setup") {
            let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("--ext-setup {p}: {e}"))).unwrap_or_else(|e| panic!("--ext-setup {p}: {e}"));
            let dir = Path::new(&p).parent().unwrap_or(Path::new("."));
            for g in bsr_engine::ext::setup_groups(&doc) {
                let file = g.file.unwrap_or_else(|| panic!("--ext-setup {p}: a group without a local `file` (presetId {}, fileId {})", g.preset_id, g.file_id));
                groups.push((g.slot, dir.join(file).to_string_lossy().into_owned(), g.settings));
            }
        }
        if let Some(p) = arg(&args, "--ext-preset") {
            for hand in 0..2 {
                groups.push((bsr_ext::Slot { category: bsr_ext::category::SABERS, hand, index: 0 }, p.clone(), bsr_ext::GroupSettings::notes_color()));
            }
        }
        // each file once, under keys 1, 2, ... in the order they come
        let mut files: Vec<String> = Vec::new();
        for (slot, file, settings) in &groups {
            let at = match files.iter().position(|f| f == file) {
                Some(at) => at,
                None => {
                    let data = std::fs::read(file).unwrap_or_else(|e| panic!("--ext preset {file}: {e}"));
                    let name = Path::new(file).file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    renderer.ext_send(&gpu.device, &gpu.queue, &bsr_ext::Message::Asset { key: files.len() as u32 + 1, name: &name, data: &data });
                    files.push(file.clone());
                    files.len() - 1
                }
            };
            renderer.ext_send(&gpu.device, &gpu.queue, &bsr_ext::Message::Equip { slot: *slot, asset: at as u32 + 1, settings: *settings });
        }
    }
    // --vivify-digest prints the Vivify log's lines added by each shot's frames
    #[cfg(feature = "vivify")]
    let mut vivify_log_seen = renderer.vivify.as_ref().map_or(0, |v| v.log.len());
    // --vivify-ab: the GLSL path's renderer beside the default one, for the per-shader comparison of each shot
    #[cfg(feature = "vivify")]
    let mut ab_glsl = if args.iter().any(|a| a == "--vivify-ab") { bsr_engine::vivify::attach(&gpu.device, &gpu.queue, &renderer, &files, &map, Some("glsl"), vivify_game_version.as_deref(), false) } else { None };
    println!("loaded in {:.0} ms: {:?}", t0.elapsed().as_secs_f64() * 1000.0, renderer.env_stats().unwrap_or(stats));
    {
        // what Chroma's environment enhancement DelayedStart did
        let (objs, errs) = show.env_objects();
        let rig = show.rig();
        if !objs.is_empty() || !rig.geometry.is_empty() {
            let lights = rig.geometry_units.iter().filter(|u| u.is_some()).count();
            println!("chroma: {} objects, {} entries threw, {} geometry ({} registered lights), {} materials", objs.len(), errs.len(), rig.geometry.len(), lights, rig.geometry_materials.len());
            if args.iter().any(|a| a == "--chroma") {
                for e in errs.iter().take(10) {
                    println!("  threw: {e}");
                }
                for m in &rig.geometry_materials {
                    println!("  material {:?} {} color {:?} keywords {:?} tracks {:?} glowing {}", m.name, m.shader, m.color, m.keywords, m.tracks, m.glowing);
                }
            }
        }
    }
    // _SpectrogramData from the song's channel 0 (the Spectrogram resamples a rate other than the mixer's 44.1 kHz);
    // --no-spectrum leaves the bands at the Awake zeros
    let mut spectrogram = bsr_game::spectrogram::Spectrogram::new();
    let mut song_length = f32::INFINITY;
    // both channels for AudioLink
    #[allow(unused_mut, unused_variables)]
    let mut song_stereo: Option<(Vec<f32>, Vec<f32>, f32)> = None;
    match files.song_entry(&map.info).map(|e| decode_ogg(&e.data)) {
        Some(Ok((pcm, right, rate))) => {
            song_length = pcm.len() as f32 / rate;
            println!("song {rate} Hz, {song_length:.1} s");
            #[cfg(feature = "vivify")]
            {
                song_stereo = Some((pcm.clone(), right, rate));
            }
            #[cfg(not(feature = "vivify"))]
            drop(right);
            if !args.iter().any(|a| a == "--no-spectrum") {
                spectrogram.set_pcm(pcm, rate, true);
            }
        }
        Some(Err(e)) => println!("song decode failed: {e}"),
        None => println!("no song entry"),
    }
    // a continuous FireEffect's last segment ends with the song
    renderer.set_fire_events(show.fire_color_events(), song_length);
    // pyro's video screen shows the map's cover without a map event of its type; a clip is not drawn. --no-cover: the
    // empty screen
    if let Some(event_type) = renderer.video_event_type().filter(|_| !args.iter().any(|a| a == "--no-cover")) {
        if map.beatmap.basic_events.iter().any(|e| e.event_type == event_type) {
            println!("video screen: the map picks a clip (event type {event_type}): not drawn");
        } else {
            match files.cover_entry(&map.info).map(|e| image::load_from_memory(&e.data)) {
                Some(Ok(img)) => {
                    let rgba = img.to_rgba8();
                    renderer.set_video_cover(&gpu.device, &gpu.queue, Some((rgba.as_raw(), rgba.width(), rgba.height())));
                    println!("video screen: cover {}x{}", rgba.width(), rgba.height());
                }
                Some(Err(e)) => println!("video screen: cover decode failed: {e}"),
                None => println!("video screen: no cover entry"),
            }
        }
    }
    let mut frame = FrameState::default();
    let mut lf = LightFrame::default();
    if let Some(end) = arg(&args, "--track-sweep").map(|v| v.parse::<f64>().expect("--track-sweep <end seconds>")) {
        // plays the song at 60 fps and times the environment's track frame per frame
        if let Some(heck) = game.level().heck.clone() {
            let mut cost = Vec::new();
            let mut t = 0.0;
            while t < end {
                game.frame(t, &mut frame);
                show.frame(t, &mut lf);
                let c0 = std::time::Instant::now();
                show.frame_tracks(&heck, game.track_frame(), &mut lf);
                cost.push((c0.elapsed().as_secs_f64() * 1e6, t));
                t += 1.0 / 60.0;
            }
            let mut sorted: Vec<f64> = cost.iter().map(|c| c.0).collect();
            sorted.sort_by(f64::total_cmp);
            let q = |p: f64| sorted[((p * sorted.len() as f64) as usize).min(sorted.len() - 1)];
            println!("track sweep {} frames: p50 {:.0} us p95 {:.0} p99 {:.0} max {:.0}", sorted.len(), q(0.5), q(0.95), q(0.99), q(1.0));
            cost.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (us, t) in cost.iter().take(12) {
                println!("  {t:.3} s: {us:.0} us");
            }
        }
    }
    // The harness freeze before each capture: captureSettle + 1 frames per pose at the paused song time under
    // Time.timeScale 0 (BSQBenchmark Capture.Shoot): deltaTime 0 and no FixedUpdate, so the cut debris hold still
    let settle = captures["settle"].as_u64().unwrap_or(60) as u32;
    let run_dts: Vec<(f32, f32)> = std::fs::read_dir(&run_dir)
        .ok()
        .and_then(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".frames.csv")))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            let mut lines = text.lines();
            let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
            let (Some(dt_col), Some(t_col)) = (header.iter().position(|h| *h == "dt_ms"), header.iter().position(|h| *h == "song_time")) else { return Vec::new() };
            lines
                .filter_map(|l| {
                    let f: Vec<&str> = l.split(',').collect();
                    Some((f.get(t_col)?.parse().ok()?, f.get(dt_col)?.parse::<f32>().ok()? / 1000.0))
                })
                .collect()
        })
        .unwrap_or_default();
    // an extension module's frames take the game's deltaTime (at most maximumDeltaTime, 0.3 s) and Time.time (their
    // sum) where the run logged its frames (--ext-song-dt: the song steps, the clock the song time). frames.csv logs a
    // frame's interval at the start of its Update, before AudioTimeSyncController moves the song time, so a row's song
    // time is the previous frame's: the frame at a row's song time took the row before's interval. Around a hitch the
    // two differ: the capped deltaTime against the audio's catch-up.
    let game_dts: Vec<(f32, f32)> = if args.iter().any(|a| a == "--ext-song-dt") { Vec::new() } else { run_dts.windows(2).filter(|w| w[1].0 != w[0].0).map(|w| (w[1].0, w[0].1.min(0.3))).collect() };
    let game_dt = |song: f64| -> Option<f32> {
        let at = game_dts.partition_point(|g| (g.0 as f64) < song - 5e-4);
        game_dts.get(at).filter(|g| (g.0 as f64 - song).abs() < 5e-4).map(|g| g.1)
    };
    // the module's Time.time and the song time of its last frame (None without the run's frame times)
    let mut game_clock: Option<(f64, f64)> = None;
    // the capture time an extension module's last frames were at: (time, frames sent at it, the module's frame count)
    let mut ext_at: Option<(f64, u32, u64)> = None;
    let mut totals = Vec::new();
    // AudioLink's analysis, kept across the shots
    #[cfg(feature = "vivify")]
    let mut audio_link: Option<bsr_game::audio_link::AudioLink> = None;
    for (k, shot) in captures["shots"].as_array().unwrap().iter().enumerate() {
        let n = k + 1;
        if only.as_ref().is_some_and(|o| !o.contains(&n)) {
            continue;
        }
        let t_shot = shot["songTime"].as_f64().unwrap();
        // the pose's place in its freeze: the shots before it at the same song time
        let pose_index = captures["shots"].as_array().unwrap()[..k].iter().rev().take_while(|s| s["songTime"].as_f64() == Some(t_shot)).count() as u32 + 1;
        renderer.objects.debris_freeze = if args.iter().any(|a| a == "--no-freeze") { None } else { Some(((settle + 1) * pose_index, 0.0)) };
        renderer.shader_clock_offset = fixed_clock.or_else(|| clocks.iter().find(|c| (c.0 - t_shot).abs() < 0.01).map(|c| c.1)).unwrap_or(0.0);
        // a Vivify map's shaders read Unity's raw _Time.y (timeSinceLevelLoad): the clock above minus _TimeHelperOffset.y
        if let Some(v) = &mut renderer.vivify {
            v.time_helper_offset = freezes.iter().find(|(s, _)| (s - t_shot).abs() < 0.01).and_then(|(_, j)| j["clocks"]["timeHelperOffset"][1].as_f64()).unwrap_or(0.0) as f32;
            // --vivify-ambient r,g,b: a flat linear ambient in place of SetRenderingSettings'
            if let Some(spec) = arg(&args, "--vivify-ambient") {
                let c: Vec<f32> = spec.split(',').filter_map(|x| x.parse().ok()).collect();
                v.ambient_override = (c.len() == 3).then(|| [c[0], c[1], c[2]]);
            }
            // --vivify-mpb name=x,y,z,w;...: AssignObjectPrefab MaterialPropertyBlock values replaced
            if let Some(spec) = arg(&args, "--vivify-mpb") {
                v.mpb_override = spec
                    .split(';')
                    .filter_map(|e| {
                        let (n, vals) = e.split_once('=')?;
                        let mut f = [0.0f32; 4];
                        for (k, x) in vals.split(',').take(4).enumerate() {
                            f[k] = x.parse().ok()?;
                        }
                        Some((n.to_string(), f))
                    })
                    .collect();
            }
            // diagnostics: no reflection probe renders (the default reflection), no main-light shadows, no stencil state
            // in the Vivify pipelines, the draws of named materials hidden
            v.probes_off = args.iter().any(|a| a == "--vivify-no-probes");
            v.shadows_off = args.iter().any(|a| a == "--vivify-no-shadows");
            v.stencil_off = args.iter().any(|a| a == "--vivify-no-stencil");
            v.hide_materials = arg(&args, "--vivify-hide-materials").map(|s| s.split(',').map(str::to_string).collect()).unwrap_or_default();
        }
        // the particle clock and the game-sequence anchors of this capture
        {
            let shader_off = clocks.iter().find(|c| (c.0 - t_shot).abs() < 0.01).map(|c| c.1 as f64);
            let (mut pclock, seeds) = particle_handoff(if no_particle_dump { &[] } else { &freezes }, t_shot, shader_off, first_clock);
            // --no-ref-pin: the reference age snapped at each frame's own song time (same-build A/B)
            if args.iter().any(|a| a == "--no-ref-pin") {
                pclock.reference_time = None;
            }
            let mut ft = frame_times.clone();
            ft.freeze = Some(t_shot);
            if let Some(ps) = renderer.particles_mut() {
                ps.clock = pclock;
                let log = ps.setup_game_random(t_shot, Some(&seeds), Some(&ft));
                if args.iter().any(|a| a == "--particles") {
                    println!("  particle clock {:?}", ps.clock);
                    for l in log {
                        println!("  {l}");
                    }
                }
            }
        }
        // the crossing frame: the first frame of the run whose song time reaches the capture
        let t = frames.iter().copied().filter(|&x| x as f64 >= t_shot - 1e-4).fold(f32::INFINITY, f32::min).min((t_shot + 0.1) as f32) as f64;
        let t = if t.is_finite() { t } else { t_shot };
        // the Vivify prefabs' particle systems on the game's random sequences of this capture's freeze dump
        // (--vivify-no-game-seeds: their hashed draws)
        #[cfg(feature = "vivify")]
        if let Some(v) = renderer.vivify.as_mut() {
            let dumps = if no_particle_dump || args.iter().any(|a| a == "--vivify-no-game-seeds") { Vec::new() } else { vivify_particle_dumps(&freezes, t_shot) };
            for l in v.anchor_particle_dumps(t as f32, &dumps) {
                println!("  vivify particles: {l}");
            }
            // the capture's own AudioLink texture at this freeze in place of the stand-in's silent analysis rows
            // (--vivify-no-audio-dump: the stand-in, as the page draws)
            let audio = if args.iter().any(|a| a == "--vivify-no-audio-dump") { None } else { vivify_audio_dump(&pair, t_shot) };
            if let Some((name, _)) = &audio {
                println!("  vivify: AudioLink texture from the capture's {name}");
            }
            v.set_audio_link_texels(&gpu.queue, audio.as_ref().map(|(_, px)| px.as_slice()));
            // --vivify-audio-ours: our AudioLink analysis over the run's frames as the shot sees it after the capture's
            // freeze (61 frozen frames per pose); --audio-link-cmp: ours at the probe's dump (20 frozen frames) against the
            // capture's dump, per row group
            let ours = args.iter().any(|a| a == "--vivify-audio-ours");
            let cmp = args.iter().any(|a| a == "--audio-link-cmp");
            if let (true, true, Some((l, r, rate))) = (v.reads_audio_link(), ours || cmp, &song_stereo) {
                let pcm = bsr_game::audio_link::Pcm { left: l, right: r, rate: *rate };
                let al = audio_link.get_or_insert_with(|| {
                    let mut a = bsr_game::audio_link::AudioLink::new();
                    a.newest_last = !args.iter().any(|a| a == "--audio-link-reversed");
                    // --audio-link-replay-frames: the replay's frames (the page's timeline) instead of the run's
                    a.set_frames(if frames.is_empty() || args.iter().any(|a| a == "--audio-link-replay-frames") { &game.level().replay.times } else { &frames });
                    a
                });
                let mut tex = Vec::new();
                let c0 = std::time::Instant::now();
                // exact: every frame from the level's start (the page fills that prefix in the background)
                al.prepare(pcm, t_shot as f32, &mut || true);
                // --audio-link-dump: ours as the page draws it (no freeze), 128 x 64 RGBA f32, row 0 first
                if args.iter().any(|a| a == "--audio-link-dump") {
                    al.texture(pcm, t_shot as f32, None, song_length, &[[0.0; 4]; 4], &mut tex);
                    let bytes: Vec<u8> = tex.iter().flat_map(|v| v.to_le_bytes()).collect();
                    let file = out.join(format!("audiolink-t{t_shot:.3}.rgbaf32"));
                    std::fs::write(&file, bytes).expect("audio link dump");
                    println!("  audio-link: ours (play) -> {}", file.display());
                }
                if cmp {
                    al.texture(pcm, t_shot as f32, Some(20), song_length, &[[0.0; 4]; 4], &mut tex);
                    if let Some((name, game_px)) = vivify_audio_dump(&pair, t_shot) {
                        for l in audio_link_cmp(&tex, &game_px) {
                            println!("  audio-link vs {name}: {l}");
                        }
                    }
                }
                if ours {
                    al.texture(pcm, t_shot as f32, Some(61 * pose_index), song_length, &[[0.0; 4]; 4], &mut tex);
                    v.set_audio_link_analysis(&gpu.queue, &tex);
                    println!("  vivify: AudioLink analysis ({} frames, {:.1} ms)", al.frame_count(), c0.elapsed().as_secs_f64() * 1000.0);
                }
            }
        }
        let (w, h) = (shot["width"].as_u64().unwrap() as u32, shot["height"].as_u64().unwrap() as u32);
        let view: Vec<f64> = shot["views"][0].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let proj: Vec<f64> = shot["projections"][0].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let (pos, rot) = camera_from_view(&view);
        renderer.camera.position = pos;
        renderer.camera.rotation = rot;
        renderer.camera.fov_y = shot["fov"].as_f64().unwrap_or_else(|| (2.0 * (1.0 / proj[5]).atan()).to_degrees()) as f32;
        renderer.camera.near = 0.01;
        renderer.camera.far = 20000.0;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = texture.create_view(&Default::default());
        // the shockwave's age at a capture: the FrameDetail deltaTimes through the crossing frame
        renderer.objects.shot_freeze = (!frames.is_empty()).then_some(t as f32);
        // a CreateScreenTexture texture the shot samples holds an earlier frame: those frames drawn first, oldest first
        #[cfg(feature = "vivify")]
        for _ in 0..16 {
            let Some(tc) = renderer.vivify.as_mut().and_then(|v| v.pending_capture(t as f32, 1.0 / 90.0)) else { break };
            let tc = tc as f64;
            game.frame(tc, &mut frame);
            show.frame(tc, &mut lf);
            if let Some(heck) = game.level().heck.as_deref() {
                show.frame_tracks(heck, game.track_frame(), &mut lf);
            }
            renderer.apply_light_frame(&gpu.queue, show.rig(), &lf);
            renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
            if let Some(v) = renderer.vivify.as_mut() {
                v.set_tracks(game.level(), game.track_frame(), tc as f32);
            }
            // from the shot's camera, as the page does (the harness's desktop camera then is neither this pose nor the
            // head's)
            renderer.render(&gpu.device, &gpu.queue, &target, w, h, tc as f32);
            println!("  vivify: the frame at {tc:.3} s drawn first (a screen texture's content)");
        }
        // --vivify-no-collisions: particles collide with nothing; --vivify-dump-before <dir>: the MainEffect's source
        // (after the BeforeMainEffect Blits) of each shot as raw float RGBA, rows bottom-up (the probe's layout)
        #[cfg(feature = "vivify")]
        if let Some(v) = renderer.vivify.as_mut() {
            v.collisions_off = args.iter().any(|a| a == "--vivify-no-collisions");
            v.dump_before = arg(&args, "--vivify-dump-before").is_some();
            v.screen_base = harness_play(&args).map(|(w, h, _)| [w, h]);
        }
        // a feedback texture the shot samples (a Blit over a duration copying the frame into a texture a program reads):
        // the frames since the Blit began drawn first, at the run's frame times (else 90 Hz), at most the last 1200, each
        // reading the one before; --vivify-no-history skips them (the shot's frame is then the first after a seek)
        #[cfg(feature = "vivify")]
        if let Some(from) = renderer.vivify.as_ref().and_then(|v| v.feedback_from(t as f32, 1.0 / 90.0)).filter(|_| !args.iter().any(|a| a == "--vivify-no-history")) {
            let mut times: Vec<f64> = if frames.is_empty() {
                let n = ((t - from as f64) * 90.0).floor().max(0.0) as usize;
                (0..n).map(|k| from as f64 + k as f64 / 90.0).collect()
            } else {
                frames.iter().map(|&f| f as f64).filter(|&f| f >= from as f64 && f < t - 1e-4).collect()
            };
            if times.len() > 1200 {
                times.drain(..times.len() - 1200);
            }
            // the history frames at the harness window's size and fov
            let play = harness_play(&args).map(|(pw, ph, fov)| {
                let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("harness play"),
                    size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                (tex.create_view(&Default::default()), pw, ph, fov)
            });
            let shot_fov = renderer.camera.fov_y;
            if let Some((_, _, _, fov)) = &play {
                renderer.camera.fov_y = *fov;
            }
            for &tc in &times {
                game.frame(tc, &mut frame);
                show.frame(tc, &mut lf);
                if let Some(heck) = game.level().heck.as_deref() {
                    show.frame_tracks(heck, game.track_frame(), &mut lf);
                }
                renderer.apply_light_frame(&gpu.queue, show.rig(), &lf);
                renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
                if let Some(v) = renderer.vivify.as_mut() {
                    v.set_tracks(game.level(), game.track_frame(), tc as f32);
                }
                match &play {
                    Some((view, pw, ph, _)) => renderer.render(&gpu.device, &gpu.queue, view, *pw, *ph, tc as f32),
                    None => renderer.render(&gpu.device, &gpu.queue, &target, w, h, tc as f32),
                }
            }
            renderer.camera.fov_y = shot_fov;
            // then the harness's freeze: its captureSettle 60 frames at the shot's camera and size, the time stopped
            if play.is_some() {
                for _ in 0..60 {
                    game.frame(t, &mut frame);
                    show.frame(t, &mut lf);
                    if let Some(heck) = game.level().heck.as_deref() {
                        show.frame_tracks(heck, game.track_frame(), &mut lf);
                    }
                    renderer.apply_light_frame(&gpu.queue, show.rig(), &lf);
                    renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
                    if let Some(v) = renderer.vivify.as_mut() {
                        v.set_tracks(game.level(), game.track_frame(), t as f32);
                    }
                    renderer.render(&gpu.device, &gpu.queue, &target, w, h, t as f32);
                }
            }
            println!("  vivify: {} feedback frames from {from:.3} s drawn first{}", times.len(), play.as_ref().map_or(String::new(), |p| format!(" (harness play {} x {}, fov {})", p.1, p.2, p.3)));
        }
        // an extension module sees the game's frames, sent without rendering: the run's frames of the last --ext-warmup
        // seconds (default 1; 90 Hz without the run's frames), the crossing frame with its whole deltaTime, then the
        // freeze's frames at the paused time (captureSettle + 1 per pose, dt 0), the shot drawn on the last. A pose at the
        // capture time of the one before goes on from it. With the poses a frame late, the crossing frame (the previous
        // frame's poses over its whole deltaTime) and the freeze's first frame (the poses at the capture time) are apart:
        // one frame more.
        let ext_lag = renderer.ext.as_ref().is_some_and(|x| x.pose_lag);
        let shot_debris_freeze = renderer.objects.debris_freeze;
        let ext_frames_at_t = if args.iter().any(|a| a == "--no-freeze") { 1 } else { (settle + 1) * pose_index } + u32::from(ext_lag);
        let mut ext_mark = None;
        if let Some(sent_total) = renderer.ext.as_ref().map(|x| x.frames_sent()) {
            let sent = match ext_at {
                Some((at, n, total)) if at == t && n < ext_frames_at_t && total == sent_total => n,
                _ => 0,
            };
            if sent == 0 {
                let warm: f64 = arg(&args, "--ext-warmup").map_or(1.0, |v| v.parse().expect("--ext-warmup <seconds>"));
                let times: Vec<f64> = if frames.is_empty() {
                    let n = (warm * 90.0) as usize;
                    (1..=n).rev().map(|k| t - k as f64 / 90.0).collect()
                } else {
                    frames.iter().map(|&f| f as f64).filter(|&f| f >= t - warm && f < t - 1e-4).collect()
                };
                for &tc in &times {
                    // before the freeze: its debris (FrameInput::debris) as the game ran
                    renderer.objects.debris_freeze = None;
                    game.frame(tc, &mut frame);
                    renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
                    if let (Some(x), false) = (renderer.ext.as_mut(), game_dts.is_empty()) {
                        // as ExtRenderer::frame: a jump back or of more than its MAX_STEP (0.5 s) is a seek, from the song time
                        let (clock, dt) = match game_clock {
                            Some((clock, last)) if (0.0..=0.5).contains(&(tc - last)) => {
                                let dt = game_dt(tc).unwrap_or((tc - last) as f32);
                                (clock + dt as f64, Some(dt))
                            }
                            _ => (tc, None),
                        };
                        (x.next_dt, x.next_clock, game_clock) = (dt, Some(clock), Some((clock, tc)));
                    }
                    renderer.ext_advance(&gpu.device, &gpu.queue, w, h);
                }
                if let Some(x) = renderer.ext.as_mut() {
                    x.next_dt = crossing_dts.iter().find(|c| (c.0 - t_shot).abs() < 1e-3).map(|c| c.1);
                    // the crossing frame's own deltaTime (the probe's crossing delta is its song step)
                    if let Some((clock, last)) = game_clock.filter(|_| !game_dts.is_empty()) {
                        let dt = game_dt(t).or(x.next_dt).unwrap_or((t - last) as f32);
                        x.next_dt = Some(dt);
                        game_clock = Some((clock + dt as f64, t));
                    }
                }
            }
            for at_t in sent + 1..ext_frames_at_t {
                // the freeze's frames: the time stopped, the debris too (the shot's at the last)
                if let (Some(x), Some((clock, _))) = (renderer.ext.as_mut(), game_clock.filter(|_| !game_dts.is_empty())) {
                    x.next_clock = Some(clock);
                }
                renderer.objects.debris_freeze = shot_debris_freeze.map(|(_, dt)| (at_t - 1, dt));
                game.frame(t, &mut frame);
                renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
                renderer.ext_advance(&gpu.device, &gpu.queue, w, h);
            }
            renderer.objects.debris_freeze = shot_debris_freeze;
            ext_mark = renderer.ext.as_ref().map(|x| (ext_frames_at_t - 1, x.frames_sent()));
        }
        let mut cpu = Vec::new();
        for _ in 0..repeat.max(1) {
            let c0 = std::time::Instant::now();
            game.frame(t, &mut frame);
            if arc_intensity != 1.0 {
                frame.arcs.iter_mut().for_each(|a| a.intensity *= arc_intensity);
            }
            // the frame crossing the capture reads the song's AudioSource already paused (zero samples: ProcessSamples
            // decays once)
            if spectrogram.has_pcm() {
                let bands = *spectrogram.at_paused(t as f32, &frames, track.time_scale, Some(t as f32));
                renderer.set_spectrum(&gpu.queue, &bands);
                show.set_spectrum(&bands);
                if args.iter().any(|a| a == "--spectrum") {
                    println!("  spectrum {:.3?}", &bands[..]);
                }
            }
            show.frame(t, &mut lf);
            // Chroma's track-driven environment objects at the game's track frame (--no-frame-tracks: left out)
            if let Some(heck) = game.level().heck.as_deref().filter(|_| !args.iter().any(|a| a == "--no-frame-tracks")) {
                show.frame_tracks(heck, game.track_frame(), &mut lf);
            }
            if let Some(force) = arg(&args, "--force-fx") {
                // FloatFx values forced (`<kind part>[@<groupId>]=<value>,...`, e.g. `GoSwitch@24=1,tpMatSwitch=3`), their
                // GameObject switches following
                for spec in force.split(',') {
                    let Some((kind, v)) = spec.split_once('=') else { continue };
                    let v: f32 = v.parse().expect("--force-fx <kind>=<value>");
                    let (kind, group) = kind.split_once('@').map_or((kind, None), |(k, g)| (k, g.parse::<i32>().ok()));
                    for (i, f) in show.rig().fx.iter().enumerate() {
                        if format!("{:?}", f.kind).contains(kind) && group.is_none_or(|g| g == f.group_id as i32) {
                            lf.fx[i][0] = v;
                        }
                    }
                }
                show.refresh_fx_toggles(&mut lf);
            }
            let c_lights = c0.elapsed().as_secs_f64() * 1000.0;
            renderer.apply_light_frame(&gpu.queue, show.rig(), &lf);
            renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
            // the Vivify prefabs' tracks and the base providers of the property events
            if let Some(v) = renderer.vivify.as_mut() {
                v.set_tracks(game.level(), game.track_frame(), t as f32);
            }
            let states = arg(&args, "--particle-states");
            if let (Some(_), Some(ps)) = (&states, renderer.particles_mut()) {
                ps.debug = Some(Vec::new());
            }
            // --vivify-particle-states <system path part>: the drawn particles of the matching Vivify systems
            #[cfg(feature = "vivify")]
            if let (Some(part), Some(v)) = (arg(&args, "--vivify-particle-states"), renderer.vivify.as_mut()) {
                v.particle_debug = Some((part, Vec::new()));
            }
            let c_objects = c0.elapsed().as_secs_f64() * 1000.0;
            if let (Some(x), Some((clock, _))) = (renderer.ext.as_mut(), game_clock.filter(|_| !game_dts.is_empty())) {
                x.next_clock = Some(clock);
            }
            renderer.render(&gpu.device, &gpu.queue, &target, w, h, t as f32);
            cpu.push(c0.elapsed().as_secs_f64() * 1000.0);
            // --vivify-split: this render's CPU time by part (ms), then the GPU's finish (a device wait;
            // --vivify-split-nowait: none, the next render meets the GPU's back-pressure)
            let nowait = args.iter().any(|a| a == "--vivify-split-nowait");
            if nowait || args.iter().any(|a| a == "--vivify-split") {
                let c_render = c0.elapsed().as_secs_f64() * 1000.0;
                if !nowait {
                    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                }
                let c_gpu = c0.elapsed().as_secs_f64() * 1000.0;
                println!("vivify split, shot {n}: game+lights {c_lights:.3}, objects {:.3}, render {:.3}, gpu wait {:.3} (ms)", c_objects - c_lights, c_render - c_objects, c_gpu - c_render);
            }
            #[cfg(feature = "vivify")]
            if let (true, Some(v)) = (args.iter().any(|a| a == "--vivify-frame"), &renderer.vivify) {
                println!("vivify frame, shot {n}:\n{}", v.frame_report());
            }
            // --vivify-digest: hashes of the Vivify renderer's CPU-side state this frame (two renders of one shot compared
            // state by state)
            #[cfg(feature = "vivify")]
            if let (true, Some(v)) = (args.iter().any(|a| a == "--vivify-digest"), &renderer.vivify) {
                for l in v.state_digest() {
                    println!("vivify digest, shot {n}: {l}");
                }
                for l in v.tess_headers(&gpu.device, &gpu.queue) {
                    println!("vivify digest, shot {n}: {l}");
                }
                // and the renderer's log lines since the last shot's
                for l in v.log.iter().skip(vivify_log_seen) {
                    println!("vivify log, shot {n}: {l}");
                }
                vivify_log_seen = v.log.len();
            }
            #[cfg(feature = "vivify")]
            if let Some((_, lines)) = renderer.vivify.as_mut().and_then(|v| v.particle_debug.take()) {
                println!("vivify particles, shot {n}: {}", lines.len());
                for l in lines {
                    println!("  vpsys {l}");
                }
            }
            // --vivify-probe-dump <dir>: the Realtime reflection probes' faces, one PNG per probe (+X -X +Y -Y +Z -Z left to
            // right, linear values clamped and sRGB-encoded)
            #[cfg(feature = "vivify")]
            if let (Some(dir), Some(v)) = (arg(&args, "--vivify-probe-dump"), &renderer.vivify) {
                for (k, size, faces) in v.probe_faces_rgba8(&gpu.device, &gpu.queue) {
                    let mut img = image::RgbaImage::new(size * 6, size);
                    for (f, px) in faces.iter().enumerate() {
                        let face = image::RgbaImage::from_raw(size, size, px.clone()).expect("probe face");
                        image::imageops::replace(&mut img, &face, (f as u32 * size) as i64, 0);
                    }
                    let path = std::path::Path::new(&dir).join(format!("probe{k}-shot{n}.png"));
                    img.save(&path).expect("--vivify-probe-dump: write");
                    println!("  vivify: probe {k} faces -> {}", path.display());
                }
            }
            // --vivify-dump-rt <name>[,<name>...]: RenderTextures' texels and stencil after this frame
            #[cfg(feature = "vivify")]
            if let (Some(names), Some(v)) = (arg(&args, "--vivify-dump-rt"), &renderer.vivify) {
                for name in names.split(',') {
                    println!("vivify rt dump, shot {n}:");
                    for l in v.render_texture_dump(&gpu.device, &gpu.queue, name) {
                        println!("{l}");
                    }
                    // --vivify-dump-rt-raw <dir>: the texels as raw float RGBA (the game probe's layout)
                    if let (Some(dir), Some((w, h, px))) = (arg(&args, "--vivify-dump-rt-raw"), v.render_texture_texels(&gpu.device, &gpu.queue, name)) {
                        let path = std::path::Path::new(&dir).join(format!("{name}-shot{n}.rgbaf32"));
                        let bytes: Vec<u8> = px.iter().flat_map(|p| p.iter().flat_map(|c| c.to_le_bytes())).collect();
                        std::fs::write(&path, bytes).expect("--vivify-dump-rt-raw: write");
                        println!("  vivify: {name} {w} x {h} -> {}", path.display());
                    }
                }
            }
            #[cfg(feature = "vivify")]
            if let (Some(dir), Some(v)) = (arg(&args, "--vivify-dump-before"), &renderer.vivify) {
                if let Some((w, h, px)) = v.before_texels(&gpu.device, &gpu.queue) {
                    let path = std::path::Path::new(&dir).join(format!("before-shot{n}.rgbaf32"));
                    let bytes: Vec<u8> = px.iter().flat_map(|p| p.iter().flat_map(|c| c.to_le_bytes())).collect();
                    std::fs::write(&path, bytes).expect("--vivify-dump-before: write");
                    println!("  vivify: the MainEffect's source {w} x {h} -> {}", path.display());
                } else {
                    println!("  vivify: no BeforeMainEffect image this frame");
                }
            }
            #[cfg(feature = "vivify")]
            if let (true, Some(v)) = (args.iter().any(|a| a == "--vivify-cost"), &renderer.vivify) {
                println!("vivify cost, shot {n}: {}", v.frame_cost_report());
            }
            // --vivify-uniforms <material>[,<material>...]: the materials' draws' uniform values and the base providers
            #[cfg(feature = "vivify")]
            if let (Some(names), Some(v)) = (arg(&args, "--vivify-uniforms"), &renderer.vivify) {
                for name in names.split(',') {
                    for l in v.draw_uniforms(name) {
                        println!("vivify uniforms, shot {n}: {l}");
                    }
                }
                for (key, val) in v.provider_values() {
                    println!("vivify providers, shot {n}: {key} = {val:?}");
                }
            }
            // --render-bench <n>: the shot's frame rendered n more times, each waited for on the GPU (wall time per render)
            if let Some(count) = arg(&args, "--render-bench").map(|v| v.parse::<usize>().expect("--render-bench <n>").max(1)) {
                let mut ms = Vec::with_capacity(count);
                for _ in 0..count {
                    let c = std::time::Instant::now();
                    renderer.render(&gpu.device, &gpu.queue, &target, w, h, t as f32);
                    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                    ms.push(c.elapsed().as_secs_f64() * 1000.0);
                }
                ms.sort_by(f64::total_cmp);
                println!("render bench shot {n}: {count} frames, median {:.3} ms, p95 {:.3} ms", ms[count / 2], ms[(count * 95 / 100).min(count - 1)]);
            }
            if args.iter().any(|a| a == "--fire") {
                for l in renderer.fire_debug(t as f32) {
                    println!("  {l}");
                }
            }
            // --particle-states <system path part>: the drawn particles of the matching systems
            if let (Some(part), Some(ps)) = (&states, renderer.particles_mut()) {
                for (i, a, st, wpos) in ps.debug.take().unwrap_or_default() {
                    let path = &ps.systems[i].path;
                    if path.contains(part.as_str()) {
                        println!(
                            "  psys {path} k {} age {:.4} life {:.4} size {:.4?} rot {:.3} deg dir {:.4?} color8 {:?} world {:.3?}",
                            a.k, a.age, a.life, st.size, st.rot.to_degrees(), st.dir, st.color8, wpos
                        );
                    }
                }
            }
        }
        // the renders' frames at the capture time
        if let (Some((n, total)), Some(x)) = (ext_mark, renderer.ext.as_ref()) {
            ext_at = Some((t, n + (x.frames_sent() - total) as u32, x.frames_sent()));
        }
        if args.iter().any(|a| a == "--debris") {
            for s in renderer.objects.debris_states() {
                let w = s.world.w_axis;
                let cut = renderer.objects.debris().and_then(|d| d.cuts().filter(|c| c.note == s.note).last());
                if let Some(c) = cut {
                    println!(
                        "  debris note {} (time {:.4}) {:?} at {:.3?} cutout {:.3}; cut delivered {:.4} (t {:.4}) note pos {:.3?} cut point {:.3?} normal {:.2?} saber dir {:.2?} speed {:.2} move {:.2?} ttn {:.3} half {} plane {:.4?} note rot {:.4?}",
                        s.note, game.level().notes[s.note as usize].time, s.gameplay, [w.x, w.y, w.z], s.cutout, c.delivered_at, c.song_time, c.note_pos.to_array(), c.cut_point.to_array(), c.cut_normal.to_array(), c.saber_dir.to_array(), c.saber_speed, c.move_vec.to_array(), c.time_to_next_color_note, s.half, s.cut_plane.to_array(), c.note_rot.to_array()
                    );
                }
            }
        }
        if args.iter().any(|a| a == "--tiles") {
            // gaga's floor-light streak tiles lit this frame
            let tiles = renderer.objects.floor_tile_lights();
            println!("  floor tiles: {} lit", tiles.len());
            for (line, row, c) in tiles.iter().take(12) {
                println!("    line {line} row {row} color {c:.3?}");
            }
        }
        if args.iter().any(|a| a == "--arcs") {
            // the values SliderShaderHelper / SliderController put on the live arcs' blocks
            for a in &frame.arcs {
                let def = &game.level().arcs[a.arc as usize];
                println!(
                    "  arc {} head {:.4} tail {:.4} pos {:.4?} tshj {:.6} z_len {:.5} njs {:.3} hjd {:.5} jd {:.4} head_jump {:.5?} attract {} point {:.5?} intensity {:.4} random {:.3} tail_off {:.4}",
                    a.arc,
                    def.time,
                    def.tail_time,
                    a.position.to_array(),
                    a.time_since_head_jump,
                    a.z_length,
                    a.njs,
                    a.half_jump_duration,
                    a.jump_distance,
                    a.head_jump.to_array(),
                    a.attraction,
                    a.attraction_point.to_array(),
                    a.intensity,
                    a.random,
                    a.tail_head_jump_offset_difference
                );
            }
        }
        if args.iter().any(|a| a == "--walls") {
            println!("  fog params {:?}", renderer.fog_params());
            for o in &frame.obstacles {
                println!(
                    "  wall {} world scale {:.2?} pos {:.2?} rot {:.3?} size {:.5}x{:.5}x{:.5} render_w {:.5} dissolve {:.3} color {:?}",
                    o.obstacle,
                    o.world.to_scale_rotation_translation().0.to_array(),
                    o.position.to_array(),
                    o.rotation.to_array(),
                    o.width,
                    o.height,
                    o.length,
                    o.render_width,
                    o.dissolve,
                    o.chroma_color.map(|c| c.to_array())
                );
            }
        }
        if args.iter().any(|a| a == "--transforms") {
            // the light show's driven transforms: node name, rest and current TRS
            let rig = show.rig();
            for (i, r) in rig.transforms.iter().enumerate() {
                let (Some(t), Some(rest)) = (lf.transforms.get(i), rig.transform_rest.get(i)) else { continue };
                let name = pack.nodes.get(r.node as usize).map_or("?", |n| n.name.as_str());
                let e = t.rotation.to_euler(glam::EulerRot::YXZ);
                let er = rest.rotation.to_euler(glam::EulerRot::YXZ);
                println!(
                    "  tf {i} inst {} node {} {name}: pos {:.3?} rot(yxz deg) {:.2?} (rest {:.3?} {:.2?})",
                    r.instance,
                    r.node,
                    t.translation.to_array(),
                    [e.0.to_degrees(), e.1.to_degrees(), e.2.to_degrees()],
                    rest.translation.to_array(),
                    [er.0.to_degrees(), er.1.to_degrees(), er.2.to_degrees()]
                );
            }
        }
        if args.iter().any(|a| a == "--time-tracks") {
            // the cost of the environment's track frame at this time, warm
            if let Some(heck) = game.level().heck.as_deref() {
                let n = 200;
                let c0 = std::time::Instant::now();
                for _ in 0..n {
                    show.frame_tracks(heck, game.track_frame(), &mut lf);
                }
                println!("  frame_tracks {:.1} us", c0.elapsed().as_secs_f64() * 1e6 / n as f64);
            }
        }
        if args.iter().any(|a| a == "--mirror") {
            let (plane, drawn) = renderer.debug_mirror();
            println!("  mirror plane {plane:?} drawn {drawn}");
        }
        if args.iter().any(|a| a == "--chroma") {
            println!("  fog {:?}  tube multipliers {}  material colors {:?}", lf.fog, lf.tube_multipliers.len(), lf.material_colors.iter().take(16).collect::<Vec<_>>());
            // the active non-light geometry in front of the camera
            let rig = show.rig();
            let fwd = renderer.camera.rotation * Vec3::Z;
            let mut shown = 0;
            for (k, g) in rig.geometry.iter().enumerate() {
                let Some(t) = lf.geometry.get(k) else { continue };
                let d = t.translation - renderer.camera.position;
                if !g.active || rig.geometry_units[k].is_some() || d.dot(fwd) <= 0.0 || d.normalize().dot(fwd) < 0.8 || shown >= 12 {
                    continue;
                }
                shown += 1;
                println!("  geometry {k} {} {}: pos {:.2?} scale {:.3?} tracks {:?}", g.shape, rig.geometry_materials[g.material_index].shader, t.translation.to_array(), t.scale.to_array(), g.tracks);
            }
        }
        if args.iter().any(|a| a == "--tubes") {
            // the lit tubes in front of the camera
            let fwd = renderer.camera.rotation * Vec3::Z;
            for (name, p, len, c, parts, ovr) in renderer.tube_debug() {
                let d = p - renderer.camera.position;
                if parts == 0 || c[3] <= 0.0 || d.dot(fwd) <= 0.0 {
                    continue;
                }
                let ang = d.normalize().dot(fwd).clamp(-1.0, 1.0).acos().to_degrees();
                if ang < 20.0 {
                    println!("  tube {name}: pos {:.1?} scale {:.2?} angle {ang:.1} color {:.2?} parts {parts} ovr {:.2?}", p.to_array(), len.to_array(), c, ovr);
                }
            }
        }
        if args.iter().any(|a| a == "--coll") {
            // every tube a collision / reflection effect drives: world origin, current _length, collisionLength (-1: no
            // hit), flags (1 useCollision, 2 length, 4 start alpha), _startAlpha
            if args.iter().any(|a| a == "--refl") {
                for l in renderer.reflection_debug() {
                    println!("  {l}");
                }
            }
            for (name, p, up, c, hit) in renderer.collision_debug() {
                println!("  coll {name}: pos {:.3?} len {:.3} coll {:.3} flags {} start {:.3} up {:.3?} hit {hit}", p.to_array(), c[0], if c[1] >= f32::MAX { -1.0 } else { c[1] }, c[2], c[3], up.to_array());
            }
        }
        if let Some(filter) = arg(&args, "--tube-name") {
            // every tube slot whose node name contains the filter, drawn or not
            for (name, p, len, c, parts, ovr) in renderer.tube_debug() {
                if name.contains(filter.as_str()) {
                    println!("  tube {name}: pos {:.1?} scale {:.2?} color {:.3?} parts {parts} ovr {:.2?}", p.to_array(), len.to_array(), c, ovr);
                }
            }
        }
        if let Some(filter) = arg(&args, "--units") {
            // the light units whose target node's name contains the filter
            let rig = show.rig();
            for (u, unit) in rig.units.iter().enumerate() {
                let name = pack.nodes.get(unit.target.node as usize).map_or("?", |n| n.name.as_str());
                if !name.contains(filter.as_str()) {
                    continue;
                }
                let uf = lf.units.get(u);
                println!(
                    "  unit {u} inst {} node {} {name}: {:?} {} {:?} ids {:?} color {:?} visible {:?}",
                    unit.target.instance,
                    unit.target.node,
                    unit.kind,
                    unit.class,
                    unit.property,
                    if unit.light_ids.is_empty() { vec![unit.light_id] } else { unit.light_ids.iter().take(4).copied().collect() },
                    uf.map(|x| x.color),
                    uf.map(|x| x.visible)
                );
            }
        }
        if let Some(filter) = arg(&args, "--node") {
            // the scene nodes whose name contains the filter
            for (i, n) in pack.nodes.iter().enumerate() {
                if !n.name.contains(filter.as_str()) {
                    continue;
                }
                if let Some(w) = renderer.node_world(i as u32) {
                    let (s, r, t) = w.to_scale_rotation_translation();
                    let e = r.to_euler(glam::EulerRot::YXZ);
                    println!("  node {i} {}: pos {:.2?} rot(yxz deg) {:.1?} scale {:.2?} active {}", n.name, t.to_array(), [e.0.to_degrees(), e.1.to_degrees(), e.2.to_degrees()], s.to_array(), renderer.node_active(i as u32));
                }
            }
        }
        if args.iter().any(|a| a == "--ids") {
            for id in 0..lf.id_colors.len().min(12) {
                println!("  id {id}: {:?}", lf.id_colors[id]);
            }
            println!("  lightmap bake ids {:?}", lf.lightmap_bake_ids);
            println!("  probe bake ids {:?}", lf.probe_bake_ids);
            for (k, d) in lf.dir_lights.iter().enumerate() {
                println!("  dir light slot {k}: light {} color {:?} radius {}", d.light, d.color, d.radius);
            }
        }
        let pixels = read_rgba(&gpu, &texture, w, h);
        if let Some(spec) = arg(&args, "--split") {
            // per group (`a+b` = several, `all` = every object group, `none` = the same frame again: the run-to-run
            // noise), the shot rendered again with those object groups hidden; the pixels whose largest channel differs
            // by more than 2 are written as `shot-<n>.mask-<group>.png` (L8, 255 = changed)
            let game_raw = image::open(run_dir.join(shot["file"].as_str().unwrap())).map(|i| i.to_rgba8()).ok().filter(|g| g.width() == w && g.height() == h);
            for g in spec.split(',') {
                renderer.objects.unhide_all();
                let parts = if g == "all" { SPLIT_ALL } else { g };
                for part in parts.split('+').filter(|p| *p != "none") {
                    assert!(renderer.objects.hide_group(part), "--split: unknown group {part}");
                }
                renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
                renderer.render(&gpu.device, &gpu.queue, &target, w, h, t as f32);
                let hp = read_rgba(&gpu, &texture, w, h);
                let mask: Vec<u8> = pixels.chunks_exact(4).zip(hp.chunks_exact(4)).map(|(a, b)| if (0..3).any(|c| (a[c] as i32 - b[c] as i32).abs() > 2) { 255 } else { 0 }).collect();
                let changed = mask.iter().filter(|&&m| m != 0).count();
                image::save_buffer(out.join(format!("shot-{n}.mask-{}.png", g.replace('+', "_"))), &mask, w, h, image::ExtendedColorType::L8).expect("mask png");
                let dh = game_raw.as_ref().map_or(f64::NAN, |gi| mean_diff(&hp, gi.as_raw()));
                println!("split shot {n} {g}: changed {changed} px ({:.3} %) hidden vs game {dh:.3}", changed as f64 * 100.0 / (w * h) as f64);
            }
            renderer.objects.unhide_all();
            for g in arg(&args, "--hide-objects").into_iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()) {
                renderer.objects.hide_group(&g);
            }
        }
        // --vivify-ab: the shot rendered with the DXBC and the GLSL programs, the whole frame and then each shader alone
        // (only its Vivify draws and Blits): mean |d| between the paths and the pixels off by > 8
        #[cfg(feature = "vivify")]
        if let (Some(_), true) = (&ab_glsl, renderer.vivify.is_some()) {
            let mut names = renderer.vivify.as_ref().unwrap().shader_names();
            for s in ab_glsl.as_ref().unwrap().shader_names() {
                if !names.contains(&s) {
                    names.push(s);
                }
            }
            names.sort();
            let offset = renderer.vivify.as_ref().unwrap().time_helper_offset;
            let render_with = |renderer: &mut bsr_engine::Renderer, glsl: &mut Option<bsr_engine::vivify::VivifyRenderer>, use_glsl: bool, only: Option<&str>| -> Vec<u8> {
                if use_glsl {
                    let dx = renderer.vivify.take();
                    renderer.set_vivify(glsl.take());
                    *glsl = dx;
                }
                if let Some(v) = renderer.vivify.as_mut() {
                    v.time_helper_offset = offset;
                    v.only_shader = only.map(str::to_string);
                    v.set_tracks(game.level(), game.track_frame(), t as f32);
                }
                renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
                renderer.render(&gpu.device, &gpu.queue, &target, w, h, t as f32);
                let px = read_rgba(&gpu, &texture, w, h);
                if let Some(v) = renderer.vivify.as_mut() {
                    v.only_shader = None;
                }
                if use_glsl {
                    let gl = renderer.vivify.take();
                    renderer.set_vivify(glsl.take());
                    *glsl = gl;
                }
                px
            };
            let stat = |a: &[u8], b: &[u8]| (mean_diff(a, b), a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| (0..3).any(|c| (x[c] as i32 - y[c] as i32).abs() > 8)).count());
            let a = render_with(&mut renderer, &mut ab_glsl, false, None);
            let b = render_with(&mut renderer, &mut ab_glsl, true, None);
            let (m, px) = stat(&a, &b);
            println!("ab shot {n} frame: dxbc vs glsl {m:.3} ({px} px > 8)");
            for s in &names {
                let a = render_with(&mut renderer, &mut ab_glsl, false, Some(s));
                let b = render_with(&mut renderer, &mut ab_glsl, true, Some(s));
                let (m, px) = stat(&a, &b);
                println!("ab shot {n} shader {s}: dxbc vs glsl {m:.3} ({px} px > 8)");
            }
            renderer.objects.update(&gpu.device, &gpu.queue, game.level(), &frame);
        }
        if args.iter().any(|a| a == "--dump-fog") {
            // the pre-pass buffers as raw rgba f32, rows top first
            for (name, (fw, fh, px)) in ["light", "fog"].iter().zip(renderer.read_fog(&gpu.device, &gpu.queue)) {
                let mut raw = Vec::with_capacity(px.len() * 16);
                for p in &px {
                    for v in [p[0], p[1], p[2], 1.0] {
                        raw.extend_from_slice(&v.to_le_bytes());
                    }
                }
                std::fs::write(out.join(format!("shot-{n}.{name}.{fw}x{fh}.rgbaf32")), raw).unwrap();
            }
        }
        // --no-png: the shot compared, not written
        if !args.iter().any(|a| a == "--no-png") {
            let path = out.join(format!("shot-{n}.png"));
            image::save_buffer(&path, &pixels, w, h, image::ExtendedColorType::Rgba8).expect("png");
        }
        let game_png = run_dir.join(shot["file"].as_str().unwrap());
        let game_img = image::open(&game_png).map(|i| i.to_rgba8()).ok();
        let web_png = std::fs::read_dir(pair.join("web")).ok().and_then(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(&format!("-cap-{n}.png"))));
        let web_img = web_png.and_then(|p| image::open(p).ok()).map(|i| i.to_rgba8());
        let d_game = game_img.as_ref().filter(|g| g.width() == w && g.height() == h).map(|g| mean_diff(&pixels, g.as_raw()));
        let d_web = web_img.as_ref().filter(|g| g.width() == w && g.height() == h).map(|g| mean_diff(&pixels, g.as_raw()));
        let d_js = match (&game_img, &web_img) {
            (Some(g), Some(wi)) if g.dimensions() == wi.dimensions() => Some(mean_diff(g.as_raw(), wi.as_raw())),
            _ => None,
        };
        let ours = mean_rgb(&pixels);
        let theirs = game_img.as_ref().map(|g| mean_rgb(g.as_raw()));
        cpu.sort_by(|a, b| a.total_cmp(b));
        let (psys, pdrawn) = renderer.particle_stats();
        println!(
            "shot {n} t {t:.2} pose {}: vs game {:.2}  vs JS {:.2}  (JS vs game {:.2})  rgb ours {:.1}/{:.1}/{:.1} game {}  cpu {:.2} ms  particles {pdrawn} ({psys} systems)",
            shot["pose"].as_str().unwrap_or("?"),
            d_game.unwrap_or(f64::NAN),
            d_web.unwrap_or(f64::NAN),
            d_js.unwrap_or(f64::NAN),
            ours[0],
            ours[1],
            ours[2],
            theirs.map_or("-".into(), |g| format!("{:.1}/{:.1}/{:.1}", g[0], g[1], g[2])),
            cpu[cpu.len() / 2]
        );
        totals.push((d_game.unwrap_or(f64::NAN), d_js.unwrap_or(f64::NAN)));
    }
    if !totals.is_empty() {
        let n = totals.len() as f64;
        println!("mean vs game {:.2}, JS vs game {:.2}", totals.iter().map(|x| x.0).sum::<f64>() / n, totals.iter().map(|x| x.1).sum::<f64>() / n);
    }
}

/// Each run frame's deltaTime where the run logged one, NaN elsewhere: its FrameDetail rows (gameclock.json "detail",
/// [songTime, deltaTime, ...]) and the capture crossings' (`crossings`, by capture time).
fn frame_dts(clock: Option<&Value>, frames: &[f32], crossings: &[(f64, f32)]) -> Vec<f32> {
    let detail: std::collections::HashMap<u32, f32> = clock
        .and_then(|c| c["detail"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| Some(((row.get(0)?.as_f64()? as f32).to_bits(), row.get(1)?.as_f64()? as f32)))
        .collect();
    frames
        .iter()
        .map(|&t| detail.get(&t.to_bits()).copied().or_else(|| crossings.iter().find(|c| (c.0 - f64::from(t)).abs() < 1e-4).map(|c| c.1)).unwrap_or(f32::NAN))
        .collect()
}

/// The song times a capture run's harness froze at (gameclock.json "freezes").
fn clock_freezes(clock: Option<&Value>) -> Vec<f32> {
    clock
        .and_then(|c| c["freezes"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|f| f["songTime"].as_str().and_then(|s| s.parse::<f32>().ok()).or_else(|| f["songTime"].as_f64().map(|x| x as f32)))
        .collect()
}

/// The capture run's clocks for the light show: its FixedUpdates for the ring simulation (gameclock.json and each freeze
/// dump's InterpolationFactor; None with --no-fixed-steps or without cuts) and each freeze dump's TimeHelper.Time.
fn lights_pcref_clocks(clock: Option<&Value>, run_dir: &Path, args: &[String]) -> (Option<bsr_game::lights::FixedSteps>, Vec<(f32, f64)>) {
    let freezes = probe_freezes(run_dir);
    let time_helper = freezes.iter().filter_map(|(t, v)| Some((*t as f32, v["timeHelper"][0]["time"].as_f64()?))).collect();
    let steps = clock.filter(|_| !args.iter().any(|a| a == "--no-fixed-steps")).and_then(bsr_game::lights::FixedSteps::from_gameclock).map(|mut s| {
        s.interp = freezes.iter().filter_map(|(t, v)| Some((*t as f32, v["timeHelper"][0]["interpolationFactor"].as_f64()? as f32))).collect();
        s
    });
    (steps, time_helper)
}

//! The player natively: a catalog replay set up whole (Player::load_replay), its environment pack and the objects,
//! frames prepared and rendered into an offscreen texture as a native app draws them. Skipped without an adapter, the
//! packs (web/envs, web/objects.bsobj.gz) or the pcref catalog (D:\bsq-perf\pcref\webparity).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const REPLAYS: &str = r"D:\bsq-perf\pcref\webparity\replays";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn gz(p: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(p).ok()?;
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).ok()?;
    Some(raw)
}

/// The frame read back as tight RGBA rows.
fn read_back(gpu: &bsr_engine::Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } }, texture.size());
    gpu.queue.submit(Some(enc.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    (0..h).flat_map(|y| data[(y * row) as usize..(y * row + w * 4) as usize].to_vec()).collect()
}

/// bigmirror vanilla (score 35110440, the catalog's first pair): set up, the environment loaded, two held frames drawn.
#[test]
fn replay_renders_natively() {
    let r = root();
    let (Some(objects), Ok(bsor), Ok(zip)) = (
        gz(&r.join("web/objects.bsobj.gz")),
        std::fs::read(Path::new(REPLAYS).join("35110440.bsor")),
        std::fs::read(Path::new(MAPS).join("559113D5C4247438C6ECAD852C61D03D79396AF1.zip")),
    ) else {
        eprintln!("no objects file or catalog replay: skipped");
        return;
    };
    let Ok(gpu) = pollster::block_on(bsr_engine::Gpu::new(bsr_engine::gpu::instance(), None)) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let errors: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = errors.clone();
    gpu.device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| sink.lock().unwrap().push(e.to_string())));
    // the app's frame format (Chrome gives the page bgra8unorm on Windows)
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let mut p = bsr_player::Player::new(gpu, format, bsr_player::Hooks::default());
    p.set_comparison(true);
    p.load_objects(&objects).expect("objects");
    let session: serde_json::Value = serde_json::from_str(&p.load_replay(&zip, &bsor).expect("load_replay")).unwrap();
    assert_eq!(session["environment"], "BigMirrorEnvironment");
    assert!(session["notes"].as_u64().unwrap() > 100, "{session}");
    let scenes: serde_json::Value = serde_json::from_slice(&std::fs::read(r.join("web/envs/scenes.json")).expect("scenes.json")).unwrap();
    let pack = gz(&r.join(format!("web/envs/{}.bsenv.gz", scenes["BigMirrorEnvironment"].as_str().unwrap()))).expect("pack");
    p.load_env(&pack).expect("load_env");
    let status: serde_json::Value = serde_json::from_str(&p.status()).unwrap();
    assert_eq!(status["started"], true);
    assert_eq!(status["lightsComplete"], true);

    let (w, h) = (320, 180);
    let target = p.gpu().device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test frame"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut shots = Vec::new();
    for t in [30.0, 60.0] {
        // a first frame compiles what the time needs; the second is the held frame
        for _ in 0..2 {
            assert!(p.prepare(t, w, h).expect("prepare"), "held at {t}");
            p.render(&view, w, h, t);
            p.finish_frame();
        }
        shots.push(read_back(p.gpu(), &target, w, h));
    }
    let errors = errors.lock().unwrap();
    assert!(errors.is_empty(), "{} validation errors, the first: {}", errors.len(), errors[0]);
    for (k, px) in shots.iter().enumerate() {
        // something drawn: lit pixels and more than one colour
        let lit = px.chunks_exact(4).filter(|c| c[0] as u32 + c[1] as u32 + c[2] as u32 > 60).count();
        assert!(lit > (w * h / 50) as usize, "shot {k}: {lit} lit pixels");
    }
    assert_ne!(shots[0], shots[1], "the two times drew the same frame");
    eprintln!("bigmirror frames at 30 / 60 s rendered natively through bsr-player");
}

//! bsr-saber-gif --saber <file> --objects <objects.bsobj.gz> --out <file.gif|.webp> [--environment <pack.bsenv.gz>]
//! [--size 360] [--fps 25] [--seconds 4] [--background 101218]: a custom saber (a .saber bundle or a Quest .qsaber /
//! .whacker package) converted as the page converts it, shown by the player's saber showcase over an empty map with
//! the environment's parts hidden (the backdrop is the scene's clear colour), and written as a GIF (or an animated WebP,
//! about a twelfth of the size, for an `--out` ending in .webp) that loops after one turn. The objects file is the one the page loads (its name is `objects` in shared/data.json, served by the data CDN);
//! without `--environment` the Classic stage is built from its assets, and another pack lends its reflections.

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bsr_engine::gpu::{self, Gpu};
use bsr_player::{Hooks, Player, SaberShowcase};
use clap::Parser;

enum Writer {
    Gif(bsr_gif::GifWriter<BufWriter<File>>),
    Webp(bsr_webp::WebpWriter<BufWriter<File>>),
}

/// Buffer rows of a texture copy are aligned to this many bytes.
const ROW_ALIGNMENT: u32 = 256;
/// A pipeline compile or a texture upload holding a step is waited for at most this long.
const HOLD_LIMIT: Duration = Duration::from_secs(60);

#[derive(Parser)]
#[command(about = "A custom saber turning on a dark background, as a looping GIF or animated WebP")]
struct Options {
    #[arg(long)]
    saber: PathBuf,
    /// The game's object meshes and materials, gzipped as the data CDN serves them.
    #[arg(long)]
    objects: PathBuf,
    /// The GIF to write; a name ending in .webp writes an animated WebP instead.
    #[arg(long)]
    out: PathBuf,
    /// An environment pack whose reflections light the saber; the Classic stage when left out.
    #[arg(long)]
    environment: Option<PathBuf>,
    /// The square frame's side in pixels.
    #[arg(long, default_value_t = 360)]
    size: u32,
    #[arg(long, default_value_t = 25.0)]
    fps: f64,
    /// One whole turn, which is also the loop.
    #[arg(long, default_value_t = 4.0)]
    seconds: f64,
    /// The flat background behind the sabers, as RRGGBB.
    #[arg(long, default_value = "101218")]
    background: String,
}

fn background(hex: &str) -> [u8; 3] {
    let hex = hex.trim_start_matches('#');
    let channel =
        |at: usize| u8::from_str_radix(hex.get(at..at + 2).unwrap_or("00"), 16).unwrap_or(0);
    [channel(0), channel(2), channel(4)]
}

fn read_gzip(path: &PathBuf) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return bytes;
    }
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw)
        .unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
    raw
}

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("bsr-saber-gif: {message}");
    std::process::exit(1)
}

/// Repeats `step` (true when done) while the GPU works on what held it.
fn until(gpu: &Gpu, what: &str, mut step: impl FnMut() -> bool) {
    let started = Instant::now();
    while !step() {
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        if started.elapsed() > HOLD_LIMIT {
            fail(format!(
                "{what} did not finish within {} s",
                HOLD_LIMIT.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The frame as tight RGBA rows.
fn read_frame(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    let row = (width * 4).div_ceil(ROW_ALIGNMENT) * ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("saber frame"),
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.expect("map the frame"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        out.extend_from_slice(&data[(y * row) as usize..(y * row + width * 4) as usize]);
    }
    out.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
    out
}

fn main() {
    let options = Options::parse();
    let bytes = std::fs::read(&options.saber)
        .unwrap_or_else(|e| fail(format!("{}: {e}", options.saber.display())));
    let started = Instant::now();
    let now = move || started.elapsed().as_secs_f64() * 1000.0;
    let pack = bsr_vivify::custom::convert(bsr_vivify::custom::ModelKind::Saber, &bytes, &now)
        .unwrap_or_else(|e| fail(e));
    eprintln!(
        "converted in {:.0} ms ({} bytes as a pack)",
        now(),
        pack.len()
    );

    let gpu = pollster::block_on(Gpu::with_limits(
        gpu::instance(),
        None,
        gpu::LimitsChoice::Adapter,
    ))
    .unwrap_or_else(|e| fail(format!("no GPU: {e:?}")));
    eprintln!("adapter: {}", gpu.adapter.get_info().name);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut player = Player::new(gpu.clone(), format, Hooks::default());
    let objects = read_gzip(&options.objects);
    player.load_objects(&objects).unwrap_or_else(|e| fail(e.0));
    let environment = match &options.environment {
        Some(path) => read_gzip(path),
        None => bsr_classic::build(&bsr_classic::assets()),
    };
    player.load_env(&environment).unwrap_or_else(|e| fail(e.0));

    player.reset(
        bsr_player::SHOWCASE_MODE,
        bsr_player::SHOWCASE_DIFFICULTY_NAME,
    );
    player.map_file("Info.dat", bsr_player::SHOWCASE_INFO.as_bytes());
    player.map_file("ExpertPlus.dat", bsr_player::SHOWCASE_DIFFICULTY.as_bytes());
    player.map_files_done();
    player.set_song_length((options.seconds + 1.0) as f32);
    if !player.start_preview(false).unwrap_or_else(|e| fail(e.0)) {
        fail("the showcase map did not load");
    }
    until(&gpu, "the showcase session", || {
        player
            .setup_step(50.0)
            .unwrap_or_else(|e| fail(e.0))
            .is_some()
    });
    player
        .custom_begin("saber", pack)
        .unwrap_or_else(|e| fail(e.0));
    until(&gpu, "the saber", || {
        player
            .custom_step("saber", 50.0)
            .unwrap_or_else(|e| fail(e.0))
            == 2
    });
    player.set_saber_showcase(Some(SaberShowcase {
        turn_seconds: options.seconds as f32,
        background: background(&options.background),
    }));

    let size = options.size.clamp(64, 1024);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("saber showcase"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let out = BufWriter::new(
        File::create(&options.out)
            .unwrap_or_else(|e| fail(format!("{}: {e}", options.out.display()))),
    );
    let webp = options
        .out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("webp"));
    let mut writer = if webp {
        Writer::Webp(
            bsr_webp::WebpWriter::new(out, size, size, &bsr_webp::Options::default())
                .unwrap_or_else(|e| fail(e)),
        )
    } else {
        Writer::Gif(
            bsr_gif::GifWriter::new(out, size as u16, size as u16, &bsr_gif::Options::default())
                .unwrap_or_else(|e| fail(e)),
        )
    };
    let frames = (options.seconds * options.fps).round().max(1.0) as u64;
    for index in 0..frames {
        let time = index as f64 / options.fps;
        until(&gpu, "a frame", || {
            player
                .prepare(time, size, size)
                .unwrap_or_else(|e| fail(e.0))
        });
        player.render(&view, size, size, time);
        player.finish_frame();
        let rgba = read_frame(&gpu, &texture);
        match &mut writer {
            Writer::Gif(gif) => gif
                .frame(&rgba, bsr_gif::delay(index, options.fps))
                .unwrap_or_else(|e| fail(e)),
            Writer::Webp(webp) => webp
                .frame(&rgba, bsr_webp::delay(index, options.fps))
                .unwrap_or_else(|e| fail(e)),
        }
    }
    match writer {
        Writer::Gif(gif) => drop(gif.finish().unwrap_or_else(|e| fail(e))),
        Writer::Webp(webp) => drop(webp.finish().unwrap_or_else(|e| fail(e))),
    }
    eprintln!(
        "{} frames in {:.0} ms: {}",
        frames,
        now(),
        options.out.display()
    );
}

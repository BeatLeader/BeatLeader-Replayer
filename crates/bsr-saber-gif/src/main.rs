//! bsr-saber-gif --saber <file> --objects <objects.bsobj.gz> --out <file.gif|.webp|.png>... [--environment <pack.bsenv.gz>]
//! [--size 360] [--fps 25] [--seconds 4] [--background 101218] [--pack <file>] [--info <file>]: a custom saber (a .saber or .saber2, or a Quest .qsaber /
//! .whacker package) converted as the page converts it, shown by the player's saber showcase over an empty map with
//! the environment's parts hidden (the backdrop is the scene's clear colour), and written as a GIF (or an animated WebP,
//! about a twelfth of the size, for an `--out` ending in .webp) that loops after one turn. The objects file is the one the page loads (its name is `objects` in shared/data.json, served by the data CDN);
//! without `--environment` the Classic stage is built from its assets, and another pack lends its reflections.
//! `--pack` keeps the converted saber without its source's names, which the player loads like the file itself, and
//! `--info` its name, author and pack version as JSON. `--pack-version` alone prints the version this build writes.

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
    Png(BufWriter<File>),
}

/// Buffer rows of a texture copy are aligned to this many bytes.
const ROW_ALIGNMENT: u32 = 256;
/// The custom model source the saber goes into, and the parts it draws there: both hands, without their trails.
const SOURCE: usize = 0;
const BOTH_SABERS: u32 = 0b11;
/// A pipeline compile or a texture upload holding a step is waited for at most this long.
const HOLD_LIMIT: Duration = Duration::from_secs(60);

#[derive(Parser)]
#[command(about = "A custom saber turning on a dark background, as a looping GIF or animated WebP")]
struct Options {
    #[arg(long)]
    /// The saber file, or a pack `--pack` wrote.
    saber: PathBuf,
    /// The game's object meshes and materials, gzipped as the data CDN serves them.
    #[arg(long)]
    objects: PathBuf,
    /// The GIF to write; a name ending in .webp writes an animated WebP instead, one ending in .png a still. Can be
    /// given more than once.
    #[arg(long)]
    out: Vec<PathBuf>,
    /// Keeps the converted saber here.
    #[arg(long)]
    pack: Option<PathBuf>,
    /// Keeps the saber's name, author and pack version here, as JSON.
    #[arg(long)]
    info: Option<PathBuf>,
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
    /// The camera's height and distance in metres, instead of the ones that fit the whole saber in the frame.
    #[arg(long, value_parser = camera)]
    camera: Option<(f32, f32)>,
    /// The flat background behind the sabers, as RRGGBB.
    #[arg(long, default_value = "101218")]
    background: String,
}

fn camera(text: &str) -> Result<(f32, f32), String> {
    let (height, distance) = text.split_once(',').ok_or("<height>,<distance>")?;
    let number = |t: &str| t.trim().parse::<f32>().map_err(|e| e.to_string());
    Ok((number(height)?, number(distance)?))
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

fn write(path: &PathBuf, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
}

/// A saber's name without the rich text tags some carry for the game's menus.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        out.push_str(&rest[..open]);
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out.trim().to_owned()
}

/// The saber converted as the page converts it, unnamed.
fn converted(bytes: Vec<u8>, now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    if bytes.starts_with(bsr_vivify::pack::MAGIC) {
        return Ok(bytes);
    }
    let pack = bsr_vivify::custom::convert(bsr_vivify::custom::ModelKind::Saber, &bytes, now)?;
    bsr_vivify::pack::anonymous(pack)
}

fn info(pack: &[u8]) -> Result<Vec<u8>, String> {
    let pack = bsr_vivify::pack::Pack::from_vec(pack.to_vec())?;
    let saber = pack.tables.saber.as_ref().ok_or("not a saber")?;
    let stats = &pack.tables.stats;
    let info = serde_json::json!({
        "name": plain(&saber.name),
        "author": plain(&saber.author),
        "packVersion": bsr_vivify::pack::VERSION,
        "trails": [saber.trails[0].len(), saber.trails[1].len()],
        "materials": stats.materials,
        "undrawnMaterials": stats.materials - stats.materials_drawn.min(stats.materials),
    });
    serde_json::to_vec(&info).map_err(|e| e.to_string())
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

/// A square target the showcase draws into, readable afterwards.
fn target(gpu: &Gpu, format: wgpu::TextureFormat, size: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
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
    })
}

fn draw(gpu: &Gpu, player: &mut Player, texture: &wgpu::Texture, time: f64) -> Vec<u8> {
    let size = texture.width();
    let view = texture.create_view(&Default::default());
    until(gpu, "a frame", || {
        player
            .prepare(time, size, size)
            .unwrap_or_else(|e| fail(e.0))
    });
    player.render(&view, size, size, time);
    player.finish_frame();
    read_frame(gpu, texture)
}

/// The camera height and distance that fit what the sabers draw over one turn: their extent is measured on small
/// frames taken from far away, which also covers particles and animated parts that the meshes' bounds would miss.
fn fitted_camera(
    gpu: &Gpu,
    player: &mut Player,
    format: wgpu::TextureFormat,
    showcase: SaberShowcase,
) -> (f32, f32) {
    const SIZE: u32 = 256;
    const FAR: f32 = 7.0;
    const SAMPLES: u32 = 8;
    /// How far a channel has to be from the background to count: the glow's faint edge may leave the frame.
    const VISIBLE: u8 = 40;
    /// The part of the frame's side the sabers may fill.
    const FILL: f32 = 0.9;
    let far = SaberShowcase {
        camera_distance: FAR,
        ..showcase
    };
    player.set_saber_showcase(Some(far));
    let texture = target(gpu, format, SIZE);
    let (mut left, mut right, mut top, mut bottom) = (SIZE, 0, SIZE, 0);
    for sample in 0..SAMPLES {
        let time = (sample as f32 / SAMPLES as f32 * showcase.turn_seconds) as f64;
        let frame = draw(gpu, player, &texture, time);
        for (at, pixel) in frame.chunks_exact(4).enumerate() {
            let visible = pixel
                .iter()
                .zip(showcase.background)
                .any(|(a, b)| a.abs_diff(b) > VISIBLE);
            if visible {
                let (x, y) = (at as u32 % SIZE, at as u32 / SIZE);
                (left, right) = (left.min(x), right.max(x + 1));
                (top, bottom) = (top.min(y), bottom.max(y + 1));
            }
        }
    }
    if right <= left || bottom <= top {
        return (showcase.camera_height, showcase.camera_distance);
    }
    let half_view = (bsr_player::SHOWCASE_FOV.to_radians() / 2.0).tan();
    let metres = 2.0 * FAR * half_view / SIZE as f32;
    let middle = SIZE as f32 / 2.0;
    let half_width = (middle - left as f32).max(right as f32 - middle) * metres;
    let half_height = (bottom - top) as f32 / 2.0 * metres;
    let height = far.camera_height + (middle - (top + bottom) as f32 / 2.0) * metres;
    let distance = half_width.max(half_height) / FILL / half_view;
    (height, distance.clamp(0.8, FAR))
}

/// One written file of the showcase.
struct Output<'a> {
    path: &'a PathBuf,
    writer: Writer,
}

impl Output<'_> {
    fn create(path: &PathBuf, size: u32) -> Output<'_> {
        let file = File::create(path).unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
        let out = BufWriter::new(file);
        let is = |extension: &str| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        };
        let writer = if is("png") {
            Writer::Png(out)
        } else if is("webp") {
            let options = bsr_webp::Options::default();
            Writer::Webp(
                bsr_webp::WebpWriter::new(out, size, size, &options).unwrap_or_else(|e| fail(e)),
            )
        } else {
            let (options, side) = (bsr_gif::Options::default(), size as u16);
            Writer::Gif(
                bsr_gif::GifWriter::new(out, side, side, &options).unwrap_or_else(|e| fail(e)),
            )
        };
        Output { path, writer }
    }

    fn still(&self) -> bool {
        matches!(self.writer, Writer::Png(_))
    }

    fn frame(&mut self, rgba: &[u8], size: u32, index: u64, fps: f64) {
        match &mut self.writer {
            Writer::Gif(gif) => gif
                .frame(rgba, bsr_gif::delay(index, fps))
                .unwrap_or_else(|e| fail(e)),
            Writer::Webp(webp) => webp
                .frame(rgba, bsr_webp::delay(index, fps))
                .unwrap_or_else(|e| fail(e)),
            Writer::Png(out) => {
                let encoder = image::codecs::png::PngEncoder::new(out);
                let color = image::ExtendedColorType::Rgba8;
                image::ImageEncoder::write_image(encoder, rgba, size, size, color)
                    .unwrap_or_else(|e| fail(e))
            }
        }
    }

    fn finish(self) {
        match self.writer {
            Writer::Gif(gif) => drop(gif.finish().unwrap_or_else(|e| fail(e))),
            Writer::Webp(webp) => drop(webp.finish().unwrap_or_else(|e| fail(e))),
            Writer::Png(out) => drop(out.into_inner().unwrap_or_else(|e| fail(e))),
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--pack-version") {
        println!("{}", bsr_vivify::pack::VERSION);
        return;
    }
    let options = Options::parse();
    let bytes = std::fs::read(&options.saber)
        .unwrap_or_else(|e| fail(format!("{}: {e}", options.saber.display())));
    let started = Instant::now();
    let now = move || started.elapsed().as_secs_f64() * 1000.0;
    let pack = converted(bytes, &now).unwrap_or_else(|e| fail(e));
    eprintln!(
        "converted in {:.0} ms ({} bytes as a pack)",
        now(),
        pack.len()
    );
    if let Some(path) = &options.pack {
        write(path, &pack);
    }
    if let Some(path) = &options.info {
        write(path, &info(&pack).unwrap_or_else(|e| fail(e)));
    }
    if options.out.is_empty() {
        return;
    }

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
        .custom_begin(SOURCE, "saber", pack)
        .unwrap_or_else(|e| fail(e.0));
    until(&gpu, "the saber", || {
        player
            .custom_step(SOURCE, 50.0)
            .unwrap_or_else(|e| fail(e.0))
            == 2
    });
    player
        .custom_parts(SOURCE, BOTH_SABERS)
        .unwrap_or_else(|e| fail(e.0));
    let mut showcase = SaberShowcase {
        turn_seconds: options.seconds as f32,
        background: background(&options.background),
        ..Default::default()
    };
    (showcase.camera_height, showcase.camera_distance) = options
        .camera
        .unwrap_or_else(|| fitted_camera(&gpu, &mut player, format, showcase));
    player.set_saber_showcase(Some(showcase));

    let size = options.size.clamp(64, 4096);
    let texture = target(&gpu, format, size);
    let mut outputs: Vec<Output> = options
        .out
        .iter()
        .map(|path| Output::create(path, size))
        .collect();
    // a still is taken where both sabers' animations and particles have run for a while
    let still = (options.seconds * options.fps / 2.0) as u64;
    let turn = (options.seconds * options.fps).round().max(1.0) as u64;
    let frames = if outputs.iter().all(Output::still) {
        still..still + 1
    } else {
        0..turn.max(still + 1)
    };
    for index in frames {
        let rgba = draw(&gpu, &mut player, &texture, index as f64 / options.fps);
        for output in &mut outputs {
            let wanted = if output.still() {
                index == still
            } else {
                index < turn
            };
            if wanted {
                output.frame(&rgba, size, index, options.fps);
            }
        }
    }
    for output in outputs {
        eprintln!("{} at {:.0} ms", output.path.display(), now());
        output.finish();
    }
}

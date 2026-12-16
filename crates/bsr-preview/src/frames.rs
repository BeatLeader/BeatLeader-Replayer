use crate::options::Options;
use crate::readback::{color_target, downsample, read_rgba};
use crate::scene::Scene;
use crate::{draw_step, ms, LIGHT_LAYERS};
use bsr_engine::{Gpu, Renderer};
use std::path::Path;
use std::time::Instant;

pub(crate) struct FrameTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    pub(crate) w: u32,
    pub(crate) h: u32,
    supersample: u32,
}

impl FrameTarget {
    pub(crate) fn new(
        device: &wgpu::Device,
        o: &Options,
        format: wgpu::TextureFormat,
    ) -> FrameTarget {
        let (w, h) = (o.width * o.supersample, o.height * o.supersample);
        let texture = color_target(device, w, h, format);
        let view = texture.create_view(&Default::default());
        FrameTarget {
            texture,
            view,
            w,
            h,
            supersample: o.supersample,
        }
    }

    pub(crate) fn read(&self, gpu: &Gpu) -> Vec<u8> {
        let rgba = read_rgba(gpu, &self.texture, self.w, self.h);
        if self.supersample > 1 {
            downsample(&rgba, self.w, self.h, self.supersample)
        } else {
            rgba
        }
    }
}

pub(crate) fn advance(renderer: &mut Renderer, gpu: &Gpu, scene: &Scene, k: u32, w: u32, h: u32) {
    renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
    renderer.ext_advance(&gpu.device, &gpu.queue, w, h);
}

pub(crate) fn step(
    renderer: &mut Renderer,
    gpu: &Gpu,
    scene: &Scene,
    objects: bool,
    k: u32,
    target: &FrameTarget,
    draw: bool,
) {
    if draw {
        draw_step(
            renderer,
            gpu,
            scene,
            objects,
            k,
            &target.view,
            target.w,
            target.h,
        );
    } else {
        advance(renderer, gpu, scene, k, target.w, target.h);
    }
}

/// `each(k, draw)` runs step `k`, drawing each frame's last substep; (frames, each one's ms).
pub(crate) fn render_frames(
    o: &Options,
    base: u32,
    gpu: &Gpu,
    target: &FrameTarget,
    mut each: impl FnMut(u32, bool),
) -> (Vec<Vec<u8>>, Vec<u64>) {
    let mut frames = Vec::with_capacity(o.frames as usize);
    let mut frame_ms = Vec::with_capacity(o.frames as usize);
    for i in 0..o.frames {
        let started = Instant::now();
        for s in 1..=o.substeps {
            each(base + i * o.substeps + s, s == o.substeps);
        }
        frames.push(target.read(gpu));
        frame_ms.push(ms(started));
    }
    (frames, frame_ms)
}

pub(crate) fn print_module_notes(renderer: &Renderer, hand: usize, on_anchor: bool) {
    if on_anchor && !renderer.objects.ext_hide.sabers[hand] {
        eprintln!(
            "bsr-preview: warning: the module draws nothing on the saber's anchor for this preset"
        );
    }
    if let Some(x) = &renderer.ext {
        for e in &x.errors {
            eprintln!("bsr-preview: module: {e}");
        }
    }
}

/// `frame-NNN.png` per frame; their bytes.
pub(crate) fn write_frames(
    dir: &Path,
    frames: &[Vec<u8>],
    w: u32,
    h: u32,
    write: fn(&Path, &[u8], u32, u32) -> Result<u64, String>,
) -> Result<u64, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let per = frames.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = frames
            .chunks(per)
            .enumerate()
            .map(|(c, chunk)| {
                scope.spawn(move || {
                    chunk.iter().enumerate().try_fold(0, |bytes, (j, f)| {
                        let p = dir.join(format!("frame-{:03}.png", c * per + j));
                        Ok::<u64, String>(bytes + write(&p, f, w, h)?)
                    })
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().expect("png writer"))
            .sum()
    })
}

pub(crate) fn write_rgb_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<u64, String> {
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    image::save_buffer(path, &rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file_size(path)
}

pub(crate) fn write_rgba_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<u64, String> {
    image::save_buffer(path, rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file_size(path)
}

fn file_size(path: &Path) -> Result<u64, String> {
    std::fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| format!("{}: {e}", path.display()))
}

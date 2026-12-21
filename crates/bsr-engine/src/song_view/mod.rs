use bytemuck::{Pod, Zeroable};
use glam::Mat4;

mod gpu;
mod labels;
mod shader;
mod store;
#[cfg(test)]
mod tests;

pub use bsr_game::song_view::{Knot, MAX_KNOTS};
pub use labels::{BeatMark, BookmarkMark, ChannelIcon};
pub(crate) use shader::SHADER;

use crate::overlay::HudQuad;
use bsr_game::song_view::SongLayout;

/// From (x0, z(t0)) to (x1, z(t1)) at height `y`, in the lane frame of its time.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct SongLine {
    /// Song times; a rail along the lane runs from -inf to inf.
    pub t0: f32,
    pub t1: f32,
    pub x0: f32,
    pub x1: f32,
    /// sRGB rgb, alpha.
    pub color: [f32; 4],
    /// Metres wide on the floor.
    pub width: f32,
    pub y: f32,
    /// [`SongLine::GRID`]: across the frame's `grid_x` in place of x0 / x1.
    pub flags: f32,
    /// Seconds to the next line of its kind: it fades where that is a few pixels away (0: never).
    pub spacing: f32,
}

impl SongLine {
    pub const GRID: f32 = 1.0;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Grid = 0,
    Channels = 1,
    /// Left out while the window turns (their ends would cut across).
    Rails = 2,
}

const LAYERS: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpectrogramStyle {
    #[default]
    Flat,
    /// Intensity as height.
    Relief,
    /// Symmetric peak amplitude waveform.
    Waveform,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spectrogram {
    pub bins: u32,
    /// Frames per second; frame i is centred on song time i / rate.
    pub rate: f32,
    /// Frame-major, 0..255.
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SongViewFrame {
    /// At least two, by time.
    pub knots: Vec<Knot>,
    pub layers: [bool; LAYERS],
    pub spectrogram: Option<SpectrogramStyle>,
    pub grid_x: [f32; 2],
    /// Half width: grid lines beside the lanes are drawn at `side_alpha`.
    pub lanes: f32,
    pub side_alpha: f32,
    /// Fade metres at the near and the far end of the window.
    pub fade: [f32; 2],
    /// Low edge (away from the lanes) and high edge across.
    pub spectrogram_x: [f32; 2],
    pub spectrogram_height: f32,
    /// Degrees the flat image's far edge rises about its edge by the lanes (0: on the floor).
    pub spectrogram_tilt: f32,
    /// Right edge across.
    pub numbers_x: Option<f32>,
    /// The song time the icons stand at.
    pub icons_at: Option<f32>,
    pub floor_y: f32,
}

#[derive(Default)]
struct LayerData {
    lines: Vec<SongLine>,
    /// min(t0, t1) per line, ascending.
    starts: Vec<f32>,
    dirty: bool,
}

pub struct SongView {
    layers: [LayerData; LAYERS],
    spectrogram: Option<store::Store>,
    spectrogram_dirty: bool,
    waveform: Option<store::Store>,
    waveform_dirty: bool,
    max_texture: u32,
    beats: Vec<BeatMark>,
    bookmarks: Vec<BookmarkMark>,
    icons: Vec<ChannelIcon>,
    frame: Option<SongViewFrame>,
    gpu: Option<gpu::Gpu>,
    draws: [std::ops::Range<u32>; LAYERS],
    spectrogram_draw: Option<(SpectrogramStyle, u32, u32)>,
    labels: Vec<HudQuad>,
    active: bool,
}

impl Default for SongView {
    fn default() -> SongView {
        SongView {
            layers: Default::default(),
            spectrogram: None,
            spectrogram_dirty: false,
            waveform: None,
            waveform_dirty: false,
            // WebGPU's default limit
            max_texture: 8192,
            beats: Vec::new(),
            bookmarks: Vec::new(),
            icons: Vec::new(),
            frame: None,
            gpu: None,
            draws: Default::default(),
            spectrogram_draw: None,
            labels: Vec::new(),
            active: false,
        }
    }
}

/// A long window shows the peaks of several frames per row.
const MAX_ROWS: u32 = 384;
/// Each the peak of its bins.
const RELIEF_COLUMNS: u32 = 128;

impl SongView {
    pub fn set_texture_limit(&mut self, max: u32) {
        self.max_texture = max.max(1);
    }

    pub fn set_lines(&mut self, layer: Layer, mut lines: Vec<SongLine>) {
        lines.sort_by(|a, b| a.t0.min(a.t1).total_cmp(&b.t0.min(b.t1)));
        let data = &mut self.layers[layer as usize];
        data.starts = lines.iter().map(|l| l.t0.min(l.t1)).collect();
        data.lines = lines;
        data.dirty = true;
    }

    /// By time.
    pub fn set_beats(&mut self, beats: Vec<BeatMark>) {
        self.beats = beats;
    }

    pub fn set_bookmarks(&mut self, mut bookmarks: Vec<BookmarkMark>) {
        bookmarks.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.bookmarks = bookmarks;
    }

    /// Column by column, as the channels' lines.
    pub fn set_channel_icons(&mut self, icons: Vec<ChannelIcon>) {
        self.icons = icons;
    }

    /// (bins, frames, frames per second), all zero until written.
    pub fn begin_spectrogram(&mut self, shape: Option<(u32, u32, f32)>) {
        self.spectrogram = shape.and_then(|(bins, frames, rate)| {
            store::Store::new(bins, frames, rate, self.max_texture)
        });
        self.spectrogram_dirty = true;
    }

    pub fn write_spectrogram(&mut self, first: u32, frames: &[u8]) {
        if let Some(s) = &mut self.spectrogram {
            s.write(first, frames);
        }
    }

    pub fn set_spectrogram(&mut self, spectrogram: Option<Spectrogram>) {
        match spectrogram {
            Some(s) => {
                let frames = s.data.len() as u32 / s.bins.max(1);
                self.begin_spectrogram(Some((s.bins, frames, s.rate)));
                self.write_spectrogram(0, &s.data);
            }
            None => self.begin_spectrogram(None),
        }
    }

    pub fn has_spectrogram(&self) -> bool {
        self.spectrogram.is_some()
    }

    pub fn set_waveform(&mut self, waveform: Option<(f32, &[u8])>) {
        self.waveform = waveform.and_then(|(rate, peaks)| {
            let mut s = store::Store::new_peaks(peaks.len() as u32, rate, self.max_texture)?;
            s.write(0, peaks);
            Some(s)
        });
        self.waveform_dirty = true;
    }

    pub fn has_waveform(&self) -> bool {
        self.waveform.is_some()
    }

    pub fn set_frame(&mut self, frame: Option<SongViewFrame>) {
        self.frame = frame.filter(|f| f.knots.len() >= 2);
    }

    pub fn is_shown(&self) -> bool {
        self.frame.is_some()
    }

    /// Of the last prepare, for the overlay.
    pub fn labels(&self) -> &[HudQuad] {
        &self.labels
    }

    /// `atlas`: the overlay's atlas size, None before it has one.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
        view: Mat4,
        proj: Mat4,
        viewport: [u32; 2],
        atlas: Option<(u32, u32)>,
    ) {
        self.active = false;
        self.labels.clear();
        let Some(frame) = &self.frame else {
            return;
        };
        if self.gpu.as_ref().is_none_or(|g| g.formats != formats) {
            self.gpu = Some(gpu::Gpu::new(device, queue, formats));
            self.layers.iter_mut().for_each(|l| l.dirty = true);
            if let Some(s) = &mut self.spectrogram {
                s.mark_all();
            }
            self.spectrogram_dirty = true;
            if let Some(w) = &mut self.waveform {
                w.mark_all();
            }
            self.waveform_dirty = true;
        }
        let gpu = self.gpu.as_mut().unwrap();
        if std::mem::take(&mut self.spectrogram_dirty) {
            gpu.set_spectrogram(device, queue, self.spectrogram.as_ref());
        }
        if let Some(s) = &mut self.spectrogram {
            gpu.upload_spectrogram(queue, s);
        }
        if std::mem::take(&mut self.waveform_dirty) {
            gpu.set_waveform(device, queue, self.waveform.as_ref());
        }
        if let Some(w) = &mut self.waveform {
            gpu.upload_waveform(queue, w);
        }
        let n = frame.knots.len().min(MAX_KNOTS);
        let (t0, t1) = (frame.knots[0].time, frame.knots[n - 1].time);
        for (k, layer) in self.layers.iter_mut().enumerate() {
            if std::mem::take(&mut layer.dirty) {
                gpu.lines[k].write(device, queue, bytemuck::cast_slice(&layer.lines));
            }
            self.draws[k] = if frame.layers[k] && !layer.lines.is_empty() {
                // rails span every time; lines across start inside the window
                let from = layer.starts.partition_point(|&s| s < t0);
                let to = layer.starts.partition_point(|&s| s <= t1);
                if k == Layer::Rails as usize {
                    0..to as u32
                } else {
                    from as u32..to as u32
                }
            } else {
                0..0
            };
        }
        let mut spec_layout = [0u32; 4];
        let mut spec_levels = [0u32; 4];
        let mut counts = [0u32; 4];
        let mut rate = 1.0;
        let mut shift = 0.0;
        self.spectrogram_draw = None;
        if let Some(style) = frame.spectrogram {
            let store = match style {
                SpectrogramStyle::Waveform => self.waveform.as_ref(),
                SpectrogramStyle::Flat | SpectrogramStyle::Relief => self.spectrogram.as_ref(),
            };
            if let Some(s) = store {
                rate = s.rate;
                // a merged frame's middle
                shift = (s.merge - 1) as f32 / (2 * s.merge) as f32;
                spec_levels = [
                    s.levels[0][0],
                    s.levels[0][1],
                    s.levels[1][0],
                    s.levels[1][1],
                ];
                spec_layout = [s.bins, s.frames, s.per_row, 0];
                match style {
                    SpectrogramStyle::Flat | SpectrogramStyle::Waveform => {
                        self.spectrogram_draw = Some((style, 6, n as u32 - 1));
                    }
                    SpectrogramStyle::Relief => {
                        let first = (t0 * s.rate).floor().max(0.0) as i64;
                        let last = ((t1 * s.rate).ceil() as i64).min(s.frames as i64);
                        if last > first {
                            let span = (last - first) as u32;
                            let step = span.div_ceil(MAX_ROWS).max(1);
                            let first = first as u32 / step * step;
                            let rows = (last as u32 - first).div_ceil(step);
                            spec_layout[3] = first;
                            counts[0] = step;
                            counts[1] = rows;
                            counts[3] = RELIEF_COLUMNS;
                            self.spectrogram_draw = Some((style, 2 * (RELIEF_COLUMNS + 1), rows));
                        }
                    }
                }
            }
        }
        counts[2] = n as u32;
        let mut knots = [[0f32; 4]; MAX_KNOTS];
        for (k, knot) in frame.knots.iter().take(n).enumerate() {
            knots[k] = [knot.time, knot.z, knot.yaw, 0.0];
        }
        let last = &frame.knots[n - 1];
        let tilt = frame.spectrogram_tilt.to_radians();
        let uniforms = gpu::Uniforms {
            view_proj: (proj * view).to_cols_array_2d(),
            viewport: [
                viewport[0] as f32,
                viewport[1] as f32,
                1.0 / viewport[0].max(1) as f32,
                1.0 / viewport[1].max(1) as f32,
            ],
            window: [t0, t1, frame.knots[0].z, last.z],
            grid: [
                frame.grid_x[0],
                frame.grid_x[1],
                frame.lanes,
                frame.side_alpha,
            ],
            fade: [frame.fade[0], frame.fade[1], frame.floor_y, 0.0],
            spec: [
                frame.spectrogram_x[0],
                frame.spectrogram_x[1],
                frame.spectrogram_height,
                rate,
            ],
            spec_shape: [tilt.cos(), tilt.sin(), FLAT_Y, shift],
            spec_layout,
            spec_levels,
            counts,
            knots,
        };
        queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.active = self.spectrogram_draw.is_some() || self.draws.iter().any(|d| !d.is_empty());
        if let Some((w, h)) = atlas {
            let layout = SongLayout {
                knots: frame.knots[..n].to_vec(),
            };
            let camera = labels::Camera::new(view, proj, viewport);
            let atlas = [w as f32, h as f32];
            if let Some(x) = frame.numbers_x {
                let fade = labels::Fade {
                    z: [frame.knots[0].z, last.z],
                    metres: frame.fade,
                };
                labels::beat_numbers(
                    &mut self.labels,
                    &self.beats,
                    &layout,
                    &fade,
                    x,
                    frame.floor_y,
                    atlas,
                );
                labels::bookmark_labels(
                    &mut self.labels,
                    &self.bookmarks,
                    &layout,
                    &fade,
                    frame.lanes,
                    x + 0.65,
                    frame.floor_y,
                    atlas,
                );
            }
            if let Some(time) = frame.icons_at {
                labels::channel_icons(
                    &mut self.labels,
                    &self.icons,
                    &layout,
                    time,
                    frame.floor_y,
                    &camera,
                    atlas,
                );
            }
        }
    }

    /// The flat image writes no depth: it covers lines drawn before it and stays under the numbers.
    pub fn encode<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        pass.set_bind_group(0, &gpu.group, &[]);
        match self.spectrogram_draw {
            Some((SpectrogramStyle::Relief, vertices, instances)) => {
                pass.set_pipeline(&gpu.relief);
                pass.draw(0..vertices, 0..instances);
                self.encode_lines(gpu, pass);
            }
            Some((SpectrogramStyle::Flat, vertices, instances)) => {
                self.encode_lines(gpu, pass);
                pass.set_pipeline(&gpu.flat);
                pass.draw(0..vertices, 0..instances);
            }
            Some((SpectrogramStyle::Waveform, vertices, instances)) => {
                self.encode_lines(gpu, pass);
                pass.set_bind_group(0, &gpu.wave_group, &[]);
                pass.set_pipeline(&gpu.waveform);
                pass.draw(0..vertices, 0..instances);
            }
            None => self.encode_lines(gpu, pass),
        }
    }

    fn encode_lines<'a>(&'a self, gpu: &'a gpu::Gpu, pass: &mut wgpu::RenderPass<'a>) {
        pass.set_pipeline(&gpu.line);
        let stride = std::mem::size_of::<SongLine>() as u64;
        for (k, range) in self.draws.iter().enumerate() {
            let Some(buffer) = gpu.lines[k].buffer.as_ref().filter(|_| !range.is_empty()) else {
                continue;
            };
            pass.set_vertex_buffer(
                0,
                buffer.slice(range.start as u64 * stride..range.end as u64 * stride),
            );
            pass.draw(0..6, 0..range.end - range.start);
        }
    }
}

/// Over the floor, under the lines.
const FLAT_Y: f32 = 0.004;

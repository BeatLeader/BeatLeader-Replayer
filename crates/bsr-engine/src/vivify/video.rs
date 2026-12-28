//! VideoPlayerSyncController plays every playOnAwake player on the song clock; a new RenderTexture
//! starts transparent black. Not drawn: camera-plane / API render modes, URL sources, audio.

use super::*;

use bsr_vivify::pack::{Node, RenderTexture, Texture, VideoClip};

pub(crate) struct RenderTarget {
    pub color: wgpu::Texture,
    pub depth: Option<wgpu::Texture>,
}

/// Natively only with a decoder (bsr-app); the page always makes it.
static VIDEO_TARGETS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_video_targets(on: bool) {
    VIDEO_TARGETS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Natively without a decoder None: the materials' default texture is closer to the game than
/// black.
pub(crate) fn create_target(
    device: &wgpu::Device,
    pack: &bsr_vivify::pack::Pack,
    t: &Texture,
    rt: &RenderTexture,
    format: wgpu::TextureFormat,
) -> Option<RenderTarget> {
    let (w, h) = match rt.video.and_then(|v| pack.tables.videos.get(v)) {
        Some(_)
            if cfg!(not(target_arch = "wasm32"))
                && !VIDEO_TARGETS.load(std::sync::atomic::Ordering::Relaxed) =>
        {
            return None
        }
        Some(v) if v.width > 0 && v.height > 0 => (v.width, v.height),
        _ => (t.width, t.height),
    };
    let size = wgpu::Extent3d {
        width: w.max(1),
        height: h.max(1),
        depth_or_array_layers: 1,
    };
    let color = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify render texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth = (rt.depth_bits > 0).then(|| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify render texture depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: if cfg!(target_arch = "wasm32") {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
            },
            view_formats: &[],
        })
    });
    Some(RenderTarget { color, depth })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoFrame {
    pub video: usize,
    pub texture: usize,
    pub time: f64,
    pub playing: bool,
}

pub(crate) fn frames<'a>(
    instances: impl Iterator<Item = (&'a [Node], f32, &'a [bool])>,
    videos: &[VideoClip],
    time: f32,
    out: &mut Vec<VideoFrame>,
) {
    out.clear();
    for (nodes, start, active) in instances {
        for (ni, n) in nodes.iter().enumerate() {
            let Some(p) = &n.video else { continue };
            let (Some(video), Some(texture)) = (p.video, p.target_texture) else {
                continue;
            };
            // RenderTexture (2) or MaterialOverride (3)
            if !p.enabled
                || !p.play_on_awake
                || !matches!(p.render_mode, 2 | 3)
                || !active.get(ni).copied().unwrap_or(false)
            {
                continue;
            }
            let Some(clip) = videos.get(video) else {
                continue;
            };
            let local = (time - start) as f64;
            if local < 0.0 {
                continue;
            }
            let duration = if clip.frame_rate > 0.0 {
                clip.frame_count as f64 / clip.frame_rate
            } else {
                0.0
            };
            let (t, playing) = if duration <= 0.0 {
                (local, true)
            } else if p.looping {
                (local % duration, true)
            } else if local < duration {
                (local, true)
            } else {
                // the last frame stays
                ((duration - 1.0 / clip.frame_rate).max(0.0), false)
            };
            out.push(VideoFrame {
                video,
                texture,
                time: t,
                playing,
            });
        }
    }
}

impl VivifyRenderer {
    pub fn video_frames(&self) -> &[crate::vivify::video::VideoFrame] {
        &self.video_frames
    }

    pub fn video_clip(&self, video: usize) -> Option<(&bsr_vivify::pack::VideoClip, &[u8])> {
        self.pack
            .tables
            .videos
            .get(video)
            .map(|v| (v, self.pack.blob(v.data)))
    }

    pub fn video_target(&self, texture: usize) -> Option<&wgpu::Texture> {
        self.textures
            .get(texture)?
            .as_ref()?
            .target
            .as_ref()
            .map(|t| &t.color)
    }

    /// The pack's VideoPlayers that draw into a RenderTexture, as (clip, texture), active or not.
    pub fn video_players(&self) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = self
            .pack
            .tables
            .prefabs
            .values()
            .flatten()
            .filter_map(|n| n.video.as_ref())
            .filter(|p| p.enabled && matches!(p.render_mode, 2 | 3))
            .filter_map(|p| Some((p.video?, p.target_texture?)))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// A decoded frame (RGBA8, the top row first) into video RenderTexture `texture`: flipped vertically, the smaller
    /// of the two sizes, the encoded sRGB values as they are (Rgba16Float: byte / 255). False: no target, or a format
    /// it does not take.
    pub fn write_video_frame(
        &self,
        queue: &wgpu::Queue,
        texture: usize,
        (frame_width, frame_height, rgba): (u32, u32, &[u8]),
        scratch: &mut Vec<u8>,
    ) -> bool {
        let Some(target) = self.video_target(texture) else {
            return false;
        };
        let (width, height) = (
            frame_width.min(target.width()),
            frame_height.min(target.height()),
        );
        if width == 0 || height == 0 || rgba.len() < (frame_width * frame_height * 4) as usize {
            return false;
        }
        scratch.clear();
        let row = |y: u32| {
            let start = ((frame_height - 1 - y) * frame_width * 4) as usize;
            &rgba[start..start + (width * 4) as usize]
        };
        let bytes_per_pixel = match target.format() {
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
                for y in 0..height {
                    scratch.extend_from_slice(row(y));
                }
                4
            }
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
                for y in 0..height {
                    for p in row(y).as_chunks::<4>().0 {
                        scratch.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                    }
                }
                4
            }
            wgpu::TextureFormat::Rgba16Float => {
                for y in 0..height {
                    for &c in row(y) {
                        scratch.extend_from_slice(
                            &super::lights::f16_bits(f32::from(c) / 255.0).to_le_bytes(),
                        );
                    }
                }
                8
            }
            _ => return false,
        };
        queue.write_texture(
            target.as_image_copy(),
            scratch.as_slice(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * bytes_per_pixel),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_vivify::pack::VideoPlayer;

    fn node(video: Option<VideoPlayer>) -> Node {
        Node {
            name: "tv".into(),
            parent: None,
            active: true,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            renderers: Vec::new(),
            animator: None,
            other: Vec::new(),
            lights: Vec::new(),
            particle: None,
            video,
            layer: 0,
            camera: None,
            probe: None,
            force_field: None,
            colliders: Vec::new(),
            position_only: false,
            anchor_reference: None,
        }
    }

    #[test]
    fn frame_bytes_as_halves() {
        let h = crate::vivify::lights::f16_bits;
        assert_eq!(h(1.0), 0x3c00);
        assert_eq!(h(0.5), 0x3800);
        assert_eq!(h(0.0), 0);
        assert_eq!(h(1.0 / 255.0), 0x1c04);
    }

    #[test]
    fn players_on_the_song_clock() {
        let clip = VideoClip {
            name: "v".into(),
            data: Default::default(),
            container: "webm".into(),
            width: 4,
            height: 4,
            frame_rate: 10.0,
            frame_count: 50,
            srgb: true,
        };
        let p = VideoPlayer {
            video: Some(0),
            enabled: true,
            play_on_awake: true,
            looping: false,
            speed: 1.0,
            render_mode: 2,
            target_texture: Some(3),
            aspect: 5,
        };
        let nodes = vec![node(Some(p.clone()))];
        let mut out = Vec::new();
        frames(
            [(nodes.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            12.0,
            &mut out,
        );
        assert_eq!(
            out,
            vec![VideoFrame {
                video: 0,
                texture: 3,
                time: 2.0,
                playing: true
            }]
        );
        frames(
            [(nodes.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            9.0,
            &mut out,
        );
        assert!(out.is_empty());
        frames(
            [(nodes.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            17.0,
            &mut out,
        );
        assert_eq!((out[0].time, out[0].playing), (4.9, false));
        let looped = vec![node(Some(VideoPlayer {
            looping: true,
            ..p.clone()
        }))];
        frames(
            [(looped.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            17.0,
            &mut out,
        );
        assert!((out[0].time - 2.0).abs() < 1e-9 && out[0].playing);
        let over = vec![node(Some(VideoPlayer {
            render_mode: 3,
            ..p.clone()
        }))];
        frames(
            [(over.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            12.0,
            &mut out,
        );
        assert_eq!(
            out,
            vec![VideoFrame {
                video: 0,
                texture: 3,
                time: 2.0,
                playing: true
            }]
        );
        let plane = vec![node(Some(VideoPlayer {
            render_mode: 0,
            ..p.clone()
        }))];
        frames(
            [(plane.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            12.0,
            &mut out,
        );
        assert!(out.is_empty());
        let off = vec![node(Some(VideoPlayer {
            enabled: false,
            ..p
        }))];
        frames(
            [(off.as_slice(), 10.0, &[true][..])].into_iter(),
            &[clip.clone()],
            12.0,
            &mut out,
        );
        assert!(out.is_empty());
        frames(
            [(nodes.as_slice(), 10.0, &[false][..])].into_iter(),
            &[clip],
            12.0,
            &mut out,
        );
        assert!(out.is_empty());
    }
}

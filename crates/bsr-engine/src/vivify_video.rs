//! Vivify's RenderTextures and VideoPlayers.
//!
//! A RenderTexture asset is one GPU texture the materials sample, also a render attachment (+ a depth buffer when the
//! asset has one). It starts transparent black, as a new RenderTexture does.
//!
//! VideoPlayerSyncController plays every playOnAwake player of an instantiated prefab on the song clock (`songTime -
//! startTime`). [`frames`] lists which clip shows in which RenderTexture at which video time; the page decodes the clip
//! and copies its frame into the texture (rows flipped to Unity's bottom-up order). MaterialOverride players get a
//! converter-made RenderTexture of the clip's size. Not drawn: camera-plane / API render modes, URL sources, audio.

use bsr_vivify::pack::{NodeT, RenderTargetT, TextureT, VideoT};

pub(crate) struct RenderTarget {
    pub color: wgpu::Texture,
    pub depth: Option<wgpu::Texture>,
}

/// Natively, whether a VideoPlayer's RenderTexture is made (bsr-app, which decodes the clips, turns it on). The page
/// always makes it.
static VIDEO_TARGETS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_video_targets(on: bool) {
    VIDEO_TARGETS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The textures of a RenderTexture asset in `format`. A VideoPlayer's: natively without a decoder None (the materials'
/// default texture is closer to the game than black), else the clip's size (frames stretched; aspect modes not
/// reproduced).
pub(crate) fn create_target(device: &wgpu::Device, pack: &bsr_vivify::pack::Pack, t: &TextureT, rt: &RenderTargetT, format: wgpu::TextureFormat) -> Option<RenderTarget> {
    let (w, h) = match rt.video.and_then(|v| pack.tables.videos.get(v)) {
        Some(_) if cfg!(not(target_arch = "wasm32")) && !VIDEO_TARGETS.load(std::sync::atomic::Ordering::Relaxed) => return None,
        Some(v) if v.width > 0 && v.height > 0 => (v.width, v.height),
        _ => (t.width, t.height),
    };
    let size = wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 };
    let color = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify render texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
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
            // COPY_SRC natively, for the diagnostic stencil read-back
            usage: if cfg!(target_arch = "wasm32") { wgpu::TextureUsages::RENDER_ATTACHMENT } else { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC },
            view_formats: &[],
        })
    });
    Some(RenderTarget { color, depth })
}

/// One VideoPlayer this frame: clip `video` shows in RenderTexture `texture` at `time` seconds of the clip; `playing`
/// false once a non-looping clip ended (its last frame stays).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoFrame {
    pub video: usize,
    pub texture: usize,
    pub time: f64,
    pub playing: bool,
}

/// The frame's VideoPlayers: of every active instance (nodes, start time, node active in hierarchy), each enabled
/// playOnAwake RenderTexture / MaterialOverride player on an active node.
pub(crate) fn frames<'a>(instances: impl Iterator<Item = (&'a [NodeT], f32, &'a [bool])>, videos: &[VideoT], time: f32, out: &mut Vec<VideoFrame>) {
    out.clear();
    for (nodes, start, active) in instances {
        for (ni, n) in nodes.iter().enumerate() {
            let Some(p) = &n.video else { continue };
            let (Some(video), Some(texture)) = (p.video, p.target_texture) else { continue };
            // RenderTexture (2) or MaterialOverride (3)
            if !p.enabled || !p.play_on_awake || !matches!(p.render_mode, 2 | 3) || !active.get(ni).copied().unwrap_or(false) {
                continue;
            }
            let Some(clip) = videos.get(video) else { continue };
            let local = (time - start) as f64;
            if local < 0.0 {
                continue;
            }
            let duration = if clip.frame_rate > 0.0 { clip.frame_count as f64 / clip.frame_rate } else { 0.0 };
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
            out.push(VideoFrame { video, texture, time: t, playing });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_vivify::pack::VideoPlayerT;

    fn node(video: Option<VideoPlayerT>) -> NodeT {
        NodeT { name: "tv".into(), parent: None, active: true, position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], renderers: Vec::new(), animator: None, other: Vec::new(), lights: Vec::new(), particle: None, video, layer: 0, camera: None, probe: None, force_field: None, colliders: Vec::new() }
    }

    #[test]
    fn players_on_the_song_clock() {
        let clip = VideoT { name: "v".into(), data: Default::default(), container: "webm".into(), width: 4, height: 4, frame_rate: 10.0, frame_count: 50, srgb: true };
        let p = VideoPlayerT { video: Some(0), enabled: true, play_on_awake: true, looping: false, speed: 1.0, render_mode: 2, target_texture: Some(3), aspect: 5 };
        let nodes = vec![node(Some(p.clone()))];
        let mut out = Vec::new();
        // 2 s after the instance's start; before it nothing
        frames([(nodes.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 12.0, &mut out);
        assert_eq!(out, vec![VideoFrame { video: 0, texture: 3, time: 2.0, playing: true }]);
        frames([(nodes.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 9.0, &mut out);
        assert!(out.is_empty());
        // past the end (5 s): the last frame, stopped; looping wraps
        frames([(nodes.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 17.0, &mut out);
        assert_eq!((out[0].time, out[0].playing), (4.9, false));
        let looped = vec![node(Some(VideoPlayerT { looping: true, ..p.clone() }))];
        frames([(looped.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 17.0, &mut out);
        assert!((out[0].time - 2.0).abs() < 1e-9 && out[0].playing);
        // MaterialOverride plays into its texture as well; a camera-plane player does not
        let over = vec![node(Some(VideoPlayerT { render_mode: 3, ..p.clone() }))];
        frames([(over.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 12.0, &mut out);
        assert_eq!(out, vec![VideoFrame { video: 0, texture: 3, time: 2.0, playing: true }]);
        let plane = vec![node(Some(VideoPlayerT { render_mode: 0, ..p.clone() }))];
        frames([(plane.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 12.0, &mut out);
        assert!(out.is_empty());
        // a disabled player, an inactive node: nothing
        let off = vec![node(Some(VideoPlayerT { enabled: false, ..p }))];
        frames([(off.as_slice(), 10.0, &[true][..])].into_iter(), &[clip.clone()], 12.0, &mut out);
        assert!(out.is_empty());
        frames([(nodes.as_slice(), 10.0, &[false][..])].into_iter(), &[clip], 12.0, &mut out);
        assert!(out.is_empty());
    }
}

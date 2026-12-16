//! Vivify's VideoPlayers: each clip plays in its own decoder, kept on the player's clip time as Vivify's
//! VideoPlayerSyncController keeps it on the song (the song's rate, a seek past 0.2 s of drift; paused with the replay,
//! then on the exact time); each new frame is copied into the RenderTextures that show it.

use std::collections::HashMap;

use serde_json::json;

use super::App;
use crate::video::{Frame, Input, VideoElement};

/// VideoPlayerSyncController's drift before a seek, seconds.
const DRIFT: f64 = 0.2;

#[derive(Default)]
pub(super) struct VivifyVideos {
    serial: u32,
    /// Per clip: its decoder (None: it cannot play) and container.
    clips: HashMap<usize, (Option<VideoElement>, String)>,
    last_ms: Option<f64>,
    /// A clip's newest frame not yet in every texture that shows it.
    pending: HashMap<usize, Frame>,
    /// Textures whose target was logged.
    logged: Vec<usize>,
    copies: u64,
    copy_ms: f64,
    seeks: u64,
    /// The flipped rows, reused: a fresh 3.7 MB buffer each frame costs ~1.2 ms in new pages from the OS.
    scratch: Vec<u8>,
}

/// A clip as the player shows it this frame.
struct ClipFrame {
    clip: usize,
    time: f64,
    on: bool,
    textures: Vec<usize>,
}

impl App {
    /// Once per frame before the player's frame.
    pub(super) fn vivify_videos_tick(&mut self, playing: bool) {
        if self.vivify_videos.serial != self.serial {
            self.vivify_videos = VivifyVideos {
                serial: self.serial,
                ..VivifyVideos::default()
            };
        }
        if self.player.vivify_video_clip_type(0).is_none() {
            return;
        }
        let frames: Vec<(usize, usize, f64, bool)> =
            serde_json::from_str(&self.player.vivify_video_frames()).unwrap_or_default();
        let now = self.ms();
        let dt = self
            .vivify_videos
            .last_ms
            .map_or(0.0, |p| (now - p) / 1000.0);
        self.vivify_videos.last_ms = Some(now);
        // One decoder per clip.
        let mut by_clip: Vec<ClipFrame> = Vec::new();
        for (clip, texture, time, on) in frames {
            match by_clip.iter_mut().find(|c| c.clip == clip) {
                Some(c) => c.textures.push(texture),
                None => by_clip.push(ClipFrame {
                    clip,
                    time,
                    on,
                    textures: vec![texture],
                }),
            }
        }
        for frame in by_clip {
            if !self.vivify_videos.clips.contains_key(&frame.clip) {
                self.vivify_video_open(frame.clip, &frame.textures);
            }
            if self.vivify_video_sync(&frame, playing, dt) {
                self.vivify_video_show(frame.clip, &frame.textures);
            }
        }
    }

    fn vivify_video_open(&mut self, clip: usize, textures: &[usize]) {
        let kind = self
            .player
            .vivify_video_clip_type(clip)
            .unwrap_or_else(|| "webm".into());
        let video = self
            .player
            .vivify_video_clip(clip)
            .map(|bytes| VideoElement::open(Input::Clip(bytes, kind.clone())));
        self.event(
            "vivifyVideo",
            json!({"clip": clip, "type": kind, "textures": textures}),
        );
        self.vivify_videos.clips.insert(clip, (video, kind));
    }

    /// The decoder on the clip's time and rate, its newest frame kept; false when the clip cannot play.
    fn vivify_video_sync(&mut self, frame: &ClipFrame, playing: bool, dt: f64) -> bool {
        let speed = self.audio.clock.speed;
        let clip = frame.clip;
        let Some((Some(video), kind)) = self.vivify_videos.clips.get_mut(&clip) else {
            return false;
        };
        if let Some(why) = video.failed.take() {
            eprintln!("Vivify video {clip} ({kind}): {why}");
            let kind = kind.clone();
            self.vivify_videos.clips.insert(clip, (None, kind.clone()));
            self.event(
                "vivifyVideoFailed",
                json!({"clip": clip, "type": kind, "why": why}),
            );
            return false;
        }
        let run = frame.on && playing;
        video.rate(speed);
        if run {
            video.play();
        } else {
            video.pause();
        }
        let element = video.element(false, true);
        let drift = (element.time - frame.time).abs();
        if element.ready && !element.seeking && (drift > DRIFT || (!run && drift > 1e-3)) {
            video.seek(frame.time);
            self.vivify_videos.seeks += 1;
        }
        if let Some(passed) = video
            .tick(dt)
            .and_then(|newest| self.vivify_videos.pending.insert(clip, newest))
        {
            passed.recycle();
        }
        true
    }

    /// A frame waits for its RenderTexture: the engine makes it at its first use.
    fn vivify_video_show(&mut self, clip: usize, textures: &[usize]) {
        let Some(frame) = self.vivify_videos.pending.remove(&clip) else {
            return;
        };
        let started = std::time::Instant::now();
        let mut all = true;
        for &texture in textures {
            all &= copy_frame(self, texture, &frame);
        }
        if all {
            self.vivify_videos.copies += 1;
            self.vivify_videos.copy_ms += started.elapsed().as_secs_f64() * 1000.0;
            frame.recycle();
        } else {
            self.vivify_videos.pending.insert(clip, frame);
        }
    }

    /// Held shots wait until every clip shows its frame for the held time, or cannot play.
    pub(super) fn vivify_videos_settled(&self) -> bool {
        self.vivify_videos.pending.is_empty()
            && self.vivify_videos.clips.values().all(|(video, _)| {
                video.as_ref().is_none_or(|video| {
                    let element = video.element(false, true);
                    video.failed.is_some() || (element.ready && !element.seeking && video.shown > 0)
                })
            })
    }

    pub(super) fn vivify_videos_report(&self) -> serde_json::Value {
        let v = &self.vivify_videos;
        let clips: Vec<serde_json::Value> = v.clips.iter().map(|(k, (e, kind))| json!({"clip": k, "type": kind, "playing": e.is_some(), "hardware": e.as_ref().map(|e| e.hardware), "size": e.as_ref().map(|e| [e.width, e.height]), "decoded": e.as_ref().map(|e| e.decoded)})).collect();
        json!({"clips": clips, "copies": v.copies, "copyMs": (v.copy_ms * 100.0).round() / 100.0, "seeks": v.seeks})
    }
}

/// Flipped vertically, the smaller of the two sizes, the encoded sRGB values as they are (Rgba16Float: byte / 255).
fn copy_frame(app: &mut App, texture: usize, frame: &Frame) -> bool {
    let first = !app.vivify_videos.logged.contains(&texture);
    let Some(target) = app
        .player
        .renderer()
        .vivify
        .as_ref()
        .and_then(|v| v.video_target(texture))
    else {
        return false;
    };
    let (width, height) = (
        frame.width.min(target.width()),
        frame.height.min(target.height()),
    );
    let (format, size) = (
        target.format(),
        [target.width(), target.height(), target.mip_level_count()],
    );
    if first {
        app.vivify_videos.logged.push(texture);
        println!(
            "{}",
            json!({"event": "vivifyVideoTarget", "texture": texture, "format": format!("{format:?}"), "size": size, "frame": [frame.width, frame.height]})
        );
    }
    let (gpu, renderer) = app.player.parts_mut();
    let Some(target) = renderer
        .vivify
        .as_ref()
        .and_then(|v| v.video_target(texture))
    else {
        return false;
    };
    if width == 0 || height == 0 {
        return false;
    }
    let data = &mut app.vivify_videos.scratch;
    data.clear();
    let row = |y: u32| {
        let start = ((frame.height - 1 - y) * frame.width * 4) as usize;
        &frame.rgba[start..start + (width * 4) as usize]
    };
    let bytes_per_pixel = match target.format() {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
            for y in 0..height {
                data.extend_from_slice(row(y));
            }
            4
        }
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
            for y in 0..height {
                for p in row(y).as_chunks::<4>().0 {
                    data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            4
        }
        wgpu::TextureFormat::Rgba16Float => {
            for y in 0..height {
                for &c in row(y) {
                    data.extend_from_slice(&f16_bits(f32::from(c) / 255.0).to_le_bytes());
                }
            }
            8
        }
        _ => return false,
    };
    gpu.queue.write_texture(
        target.as_image_copy(),
        data.as_slice(),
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

/// IEEE half bits of a value in 0..1 (ties round up).
fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let man = b & 0x7f_ffff;
    if v == 0.0 {
        return sign;
    }
    if exp <= 0 {
        // Subnormal half.
        let m = (man | 0x80_0000) >> (14 - exp);
        let round = ((man | 0x80_0000) >> (13 - exp)) & 1;
        return sign | (m + round) as u16;
    }
    let m = man >> 13;
    let round = (man >> 12) & 1;
    let h = ((exp as u32) << 10 | m) + round;
    sign | h as u16
}

#[cfg(test)]
mod tests {
    #[test]
    fn half_bits() {
        assert_eq!(super::f16_bits(1.0), 0x3c00);
        assert_eq!(super::f16_bits(0.5), 0x3800);
        assert_eq!(super::f16_bits(0.0), 0);
        // 1 / 255 = 0.0039215... -> 0.003921508...
        assert_eq!(super::f16_bits(1.0 / 255.0), 0x1c04);
    }
}

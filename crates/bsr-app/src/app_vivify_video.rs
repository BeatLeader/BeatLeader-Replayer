//! Vivify's VideoPlayers (web/vivify.js playVideos): each clip plays in its own decoder, kept on the player's clip time
//! as Vivify's VideoPlayerSyncController keeps it on the song (the song's rate, a seek past 0.2 s of drift; paused with
//! the replay, then on the exact time); each new frame is copied into the RenderTextures that show it.

use std::collections::HashMap;

use serde_json::json;

use super::App;
use crate::video::{Frame, Input, VideoElement};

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
    pub copies: u64,
    pub copy_ms: f64,
    pub seeks: u64,
    /// The flipped rows, reused: a fresh 3.7 MB buffer each frame costs ~1.2 ms in new pages from the OS.
    scratch: Vec<u8>,
}

/// VideoPlayerSyncController's drift before a seek, seconds.
const DRIFT: f64 = 0.2;

impl App {
    /// Once per frame before the player's frame.
    pub(super) fn vivify_videos_tick(&mut self, playing: bool) {
        if self.vvideos.serial != self.serial {
            self.vvideos = VivifyVideos {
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
        let dt = self.vvideos.last_ms.map_or(0.0, |p| (now - p) / 1000.0);
        self.vvideos.last_ms = Some(now);
        let speed = self.audio.clock.speed;
        // One decoder per clip: (clip, time, on, textures).
        let mut by_clip: Vec<(usize, f64, bool, Vec<usize>)> = Vec::new();
        for (clip, texture, time, on) in frames {
            match by_clip.iter_mut().find(|c| c.0 == clip) {
                Some(c) => c.3.push(texture),
                None => by_clip.push((clip, time, on, vec![texture])),
            }
        }
        for (clip, time, on, textures) in by_clip {
            if !self.vvideos.clips.contains_key(&clip) {
                let kind = self
                    .player
                    .vivify_video_clip_type(clip)
                    .unwrap_or_else(|| "webm".into());
                let v = self
                    .player
                    .vivify_video_clip(clip)
                    .map(|b| VideoElement::open(Input::Clip(b, kind.clone())));
                self.event(
                    "vivifyVideo",
                    json!({"clip": clip, "type": kind, "textures": textures}),
                );
                self.vvideos.clips.insert(clip, (v, kind));
            }
            let Some((Some(v), kind)) = self.vvideos.clips.get_mut(&clip) else {
                continue;
            };
            if let Some(e) = v.failed.take() {
                eprintln!("Vivify video {clip} ({kind}): {e}");
                let kind = kind.clone();
                self.vvideos.clips.insert(clip, (None, kind.clone()));
                self.event(
                    "vivifyVideoFailed",
                    json!({"clip": clip, "type": kind, "why": e}),
                );
                continue;
            }
            let run = on && playing;
            v.rate(speed);
            if run {
                v.play();
            } else {
                v.pause();
            }
            let el = v.element(false, true);
            if el.ready
                && !el.seeking
                && ((el.time - time).abs() > DRIFT || (!run && (el.time - time).abs() > 1e-3))
            {
                v.seek(time);
                self.vvideos.seeks += 1;
            }
            if let Some(f) = v.tick(dt) {
                self.vvideos.pending.insert(clip, f);
            }
            // A frame waits for its RenderTexture: the engine makes it at its first use.
            let Some(f) = self.vvideos.pending.remove(&clip) else {
                continue;
            };
            let a = std::time::Instant::now();
            let mut all = true;
            for &texture in &textures {
                all &= copy_frame(self, texture, &f);
            }
            if all {
                self.vvideos.copies += 1;
                self.vvideos.copy_ms += a.elapsed().as_secs_f64() * 1000.0;
            } else {
                self.vvideos.pending.insert(clip, f);
            }
        }
    }

    /// Held shots wait until every clip shows its frame for the held time, or cannot play.
    pub(super) fn vivify_videos_settled(&self) -> bool {
        self.vvideos.pending.is_empty()
            && self.vvideos.clips.values().all(|(v, _)| {
                v.as_ref().is_none_or(|v| {
                    let e = v.element(false, true);
                    v.failed.is_some() || (e.ready && !e.seeking && v.shown > 0)
                })
            })
    }

    pub(super) fn vivify_videos_report(&self) -> serde_json::Value {
        let v = &self.vvideos;
        let clips: Vec<serde_json::Value> = v.clips.iter().map(|(k, (e, kind))| json!({"clip": k, "type": kind, "playing": e.is_some(), "hardware": e.as_ref().map(|e| e.hardware), "size": e.as_ref().map(|e| [e.width, e.height]), "decoded": e.as_ref().map(|e| e.decoded)})).collect();
        json!({"clips": clips, "copies": v.copies, "copyMs": (v.copy_ms * 100.0).round() / 100.0, "seeks": v.seeks})
    }
}

/// As the page's copyExternalImageToTexture with flipY: the smaller of the two sizes, the encoded sRGB values as they
/// are (Rgba16Float: byte / 255).
fn copy_frame(app: &mut App, texture: usize, f: &Frame) -> bool {
    let first = !app.vvideos.logged.contains(&texture);
    let Some(tex) = app
        .player
        .renderer()
        .vivify
        .as_ref()
        .and_then(|v| v.video_target(texture))
    else {
        return false;
    };
    let (w, h) = (f.width.min(tex.width()), f.height.min(tex.height()));
    let (format, size) = (
        tex.format(),
        [tex.width(), tex.height(), tex.mip_level_count()],
    );
    if first {
        app.vvideos.logged.push(texture);
        println!(
            "{}",
            json!({"event": "vivifyVideoTarget", "texture": texture, "format": format!("{format:?}"), "size": size, "frame": [f.width, f.height]})
        );
    }
    let (gpu, renderer) = app.player.parts_mut();
    let Some(tex) = renderer
        .vivify
        .as_ref()
        .and_then(|v| v.video_target(texture))
    else {
        return false;
    };
    if w == 0 || h == 0 {
        return false;
    }
    let d = &mut app.vvideos.scratch;
    d.clear();
    let row = |y: u32| {
        let s = ((f.height - 1 - y) * f.width * 4) as usize;
        &f.rgba[s..s + (w * 4) as usize]
    };
    let bpp = match tex.format() {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
            for y in 0..h {
                d.extend_from_slice(row(y));
            }
            4
        }
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
            for y in 0..h {
                for p in row(y).chunks_exact(4) {
                    d.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            4
        }
        wgpu::TextureFormat::Rgba16Float => {
            for y in 0..h {
                for &c in row(y) {
                    d.extend_from_slice(&f16_bits(f32::from(c) / 255.0).to_le_bytes());
                }
            }
            8
        }
        _ => return false,
    };
    gpu.queue.write_texture(
        tex.as_image_copy(),
        d.as_slice(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * bpp),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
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

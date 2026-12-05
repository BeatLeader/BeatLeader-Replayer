//! The live view's pictures as textures, once each: avatars, covers, emotes; animated GIF, WebP and APNG emotes play
//! their frames.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use image::AnimationDecoder;

use crate::ui::Ui;

const SIDE: u32 = 128;
const MAX_FRAMES: usize = 200;

/// A picture's frames with their end times (s); one for a still.
pub(crate) struct Picture {
    frames: Vec<(egui::TextureHandle, f64)>,
    size: egui::Vec2,
}

/// Pictures by URL (None: unreadable).
pub(crate) type Pictures = HashMap<String, Option<Picture>>;

fn texture(ctx: &egui::Context, name: String, img: image::RgbaImage) -> egui::TextureHandle {
    let img = image::DynamicImage::ImageRgba8(img)
        .thumbnail(SIDE, SIDE)
        .to_rgba8();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

/// A frame's delay; one under 20 ms plays as 100 ms, as browsers do.
fn seconds(delay: image::Delay) -> f64 {
    let (numerator, denominator) = delay.numer_denom_ms();
    let ms = if denominator == 0 {
        100.0
    } else {
        f64::from(numerator) / f64::from(denominator)
    };
    if ms < 20.0 {
        0.1
    } else {
        ms / 1000.0
    }
}

fn frames_of<'a>(decoder: impl AnimationDecoder<'a>) -> Vec<(image::RgbaImage, f64)> {
    let mut out = Vec::new();
    let mut end = 0.0;
    for frame in decoder.into_frames().take(MAX_FRAMES) {
        let Ok(frame) = frame else { break };
        end += seconds(frame.delay());
        out.push((frame.into_buffer(), end));
    }
    out
}

/// An animation's frames; empty for a still or another format.
fn animation(bytes: &[u8]) -> Vec<(image::RgbaImage, f64)> {
    use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
    let cursor = || std::io::Cursor::new(bytes);
    let frames = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Gif) => GifDecoder::new(cursor()).map(frames_of).ok(),
        Ok(image::ImageFormat::WebP) => WebPDecoder::new(cursor())
            .ok()
            .filter(WebPDecoder::has_animation)
            .map(frames_of),
        Ok(image::ImageFormat::Png) => PngDecoder::new(cursor()).ok().and_then(|d| {
            d.is_apng()
                .unwrap_or(false)
                .then(|| d.apng().ok().map(frames_of))
                .flatten()
        }),
        _ => None,
    };
    frames.filter(|f| f.len() > 1).unwrap_or_default()
}

fn picture(ctx: &egui::Context, url: &str, bytes: &[u8]) -> Option<Picture> {
    let frames = animation(bytes);
    if !frames.is_empty() {
        let size = frames[0].0.dimensions();
        let frames = frames
            .into_iter()
            .enumerate()
            .map(|(k, (img, end))| (texture(ctx, format!("live-{url}-{k}"), img), end))
            .collect();
        return Some(Picture {
            frames,
            size: egui::vec2(size.0 as f32, size.1 as f32),
        });
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = egui::vec2(img.width() as f32, img.height() as f32);
    Some(Picture {
        frames: vec![(texture(ctx, format!("live-{url}"), img), 0.0)],
        size,
    })
}

impl Ui {
    /// A picture the live view sent: its frame now and its natural size.
    pub(super) fn live_picture(
        &mut self,
        url: &str,
        images: &HashMap<String, Arc<Vec<u8>>>,
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        if !self.live_pictures.contains_key(url) {
            let bytes = images.get(url)?;
            let made = picture(&self.ctx, url, bytes);
            self.live_pictures.insert(url.to_owned(), made);
        }
        let p = self.live_pictures.get(url)?.as_ref()?;
        if p.frames.len() == 1 {
            return Some((p.frames[0].0.id(), p.size));
        }
        let total = p.frames.last().map_or(1.0, |f| f.1);
        let t = self.live_chat.started.elapsed().as_secs_f64() % total;
        let k = p.frames.iter().position(|f| t < f.1).unwrap_or(0);
        self.ctx
            .request_repaint_after(Duration::from_secs_f64((p.frames[k].1 - t).max(0.01)));
        Some((p.frames[k].0.id(), p.size))
    }

    pub(super) fn live_texture(
        &mut self,
        url: &str,
        images: &HashMap<String, Arc<Vec<u8>>>,
    ) -> Option<egui::TextureId> {
        self.live_picture(url, images).map(|(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::animation;

    fn gif(delays_ms: &[u32]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            for (k, ms) in delays_ms.iter().enumerate() {
                let img =
                    image::RgbaImage::from_pixel(4, 4, image::Rgba([k as u8 * 80, 0, 0, 255]));
                let delay = image::Delay::from_numer_denom_ms(*ms, 1);
                encoder
                    .encode_frame(image::Frame::from_parts(img, 0, 0, delay))
                    .unwrap();
            }
        }
        bytes
    }

    #[test]
    fn animated_gifs_play_their_frames() {
        let frames = animation(&gif(&[500, 10, 250]));
        let ends: Vec<f64> = frames.iter().map(|f| f.1).collect();
        assert_eq!(ends.len(), 3);
        assert!(
            (ends[0] - 0.5).abs() < 1e-9
                && (ends[1] - 0.6).abs() < 1e-9
                && (ends[2] - 0.85).abs() < 1e-9
        );
        assert!(animation(&gif(&[100])).is_empty());
        assert!(animation(b"not a picture").is_empty());
    }
}

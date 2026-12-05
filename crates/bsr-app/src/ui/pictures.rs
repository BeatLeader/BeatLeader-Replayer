use std::sync::Arc;

use crate::ui::{Ui, View};

const THUMBNAIL_SIDE: u32 = 128;
const GIF_MAX_FRAMES: usize = 200;

type PictureBytes = Option<Arc<Vec<u8>>>;

fn address(bytes: &PictureBytes) -> usize {
    bytes.as_ref().map_or(0, |b| Arc::as_ptr(b) as usize)
}

fn thumbnail(ctx: &egui::Context, name: &str, bytes: &PictureBytes) -> Option<egui::TextureHandle> {
    bytes
        .as_ref()
        .and_then(|b| image::load_from_memory(b).ok())
        .map(|img| {
            let img = img.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE).to_rgba8();
            ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        })
}

impl Ui {
    pub fn memory_warning(&mut self) -> usize {
        let n = self.start_covers.len()
            + self.avatars.len()
            + self.flags.len()
            + self.live_pictures.len();
        self.start_covers.clear();
        self.avatars.clear();
        self.flags.clear();
        self.live_pictures.clear();
        n
    }

    pub(super) fn update_pictures(&mut self, ctx: &egui::Context, view: &View) {
        let cover_key = address(&view.cover) as u32 ^ view.serial;
        if self.cover.as_ref().map(|c| c.0) != Some(cover_key) && view.loaded {
            self.cover = Some((cover_key, thumbnail(ctx, "cover", &view.cover)));
        }
        let avatar_key = address(&view.player_avatar);
        if self.avatar.as_ref().map(|c| c.0) != Some(avatar_key) {
            self.avatar = Some((avatar_key, thumbnail(ctx, "avatar", &view.player_avatar)));
            self.avatar_anim = view
                .player_avatar
                .as_ref()
                .filter(|b| b.starts_with(b"GIF8"))
                .map_or_else(Vec::new, |b| gif_frames(ctx, b));
        }
        if self.avatar_anim.len() > 1 {
            let total = self.avatar_anim.last().map_or(1.0, |f| f.1);
            let t = self.avatar_start.elapsed().as_secs_f64() % total;
            if let Some(k) = self.avatar_anim.iter().position(|f| t < f.1) {
                if let Some(a) = &mut self.avatar {
                    a.1 = Some(self.avatar_anim[k].0.clone());
                }
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    (self.avatar_anim[k].1 - t).max(0.01),
                ));
            }
        }
    }
}

/// A GIF's frames as thumbnails with their end times (s); empty for a still. A delay under 20 ms plays as 100 ms, as
/// browsers do.
fn gif_frames(ctx: &egui::Context, bytes: &[u8]) -> Vec<(egui::TextureHandle, f64)> {
    use image::AnimationDecoder;
    let Ok(decoder) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut end = 0.0;
    for (k, frame) in decoder.into_frames().take(GIF_MAX_FRAMES).enumerate() {
        let Ok(frame) = frame else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let ms = if denominator == 0 {
            100.0
        } else {
            f64::from(numerator) / f64::from(denominator)
        };
        end += if ms < 20.0 { 0.1 } else { ms / 1000.0 };
        let img = image::DynamicImage::ImageRgba8(frame.into_buffer())
            .thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE)
            .to_rgba8();
        let tex = ctx.load_texture(
            format!("avatar-frame-{k}"),
            egui::ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        out.push((tex, end));
    }
    if out.len() < 2 {
        out.clear();
    }
    out
}

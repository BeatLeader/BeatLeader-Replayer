//! The YouTube thumbnail shown before the video's first frame.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use bsr_shell_play::cinema::Still;
use serde_json::json;

use crate::app::App;
use crate::net::uri::encode_component;
use crate::net::{Cache, Reply};

/// The YouTube thumbnail names, tried in this order.
const STILL_NAMES: [&str; 3] = ["oar2.jpg", "maxresdefault.jpg", "mqdefault.jpg"];

type Decoded = Option<(Arc<Vec<u8>>, u32, u32)>;

/// Off: not a YouTube video; Loading / Decoding: STILL_NAMES[i].
#[derive(Default)]
pub(super) enum StillState {
    #[default]
    Off,
    Loading(usize, u64),
    Decoding(usize, Receiver<Decoded>),
    None,
    /// `aspect`: the video's, as the thumbnail tells it.
    Image {
        rgba: Arc<Vec<u8>>,
        width: u32,
        height: u32,
        aspect: f64,
    },
}

/// The centred (x, y, width, height) of a `width` x `height` picture that covers a screen of `aspect`.
fn cover_crop(width: u32, height: u32, aspect: f64) -> (u32, u32, u32, u32) {
    let a = if aspect > 0.0 {
        aspect
    } else {
        width as f64 / height as f64
    };
    let (crop_width, crop_height) = if width as f64 / height as f64 > a {
        (((height as f64) * a).round() as u32, height)
    } else {
        (width, ((width as f64) / a).round() as u32)
    };
    let (crop_width, crop_height) = (crop_width.clamp(1, width), crop_height.clamp(1, height));
    (
        (width - crop_width) / 2,
        (height - crop_height) / 2,
        crop_width,
        crop_height,
    )
}

fn decode(bytes: Vec<u8>) -> Receiver<Decoded> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("cinema still".into())
        .spawn(move || {
            let image = image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8());
            let _ = sender.send(
                image
                    .map(|i| (i.width(), i.height(), i.into_raw()))
                    .map(|(w, h, v)| (Arc::new(v), w, h)),
            );
        });
    receiver
}

impl App {
    /// A name that fails: the next one.
    pub(super) fn cinema_still_reply(&mut self, reply: &Reply) -> bool {
        let StillState::Loading(i, id) = self.cinema.still else {
            return false;
        };
        if id != reply.id {
            return false;
        }
        match &reply.result {
            Ok(bytes) => self.cinema.still = StillState::Decoding(i, decode(bytes.clone())),
            Err(_) => self.cinema_still_next(i + 1),
        }
        true
    }

    /// STILL_NAMES[i] from i.ytimg.com, or none left.
    pub(super) fn cinema_still_next(&mut self, i: usize) {
        let Some(id) = self.cinema.youtube.clone() else {
            return;
        };
        match STILL_NAMES.get(i) {
            Some(name) => {
                let url = format!("https://i.ytimg.com/vi/{}/{name}", encode_component(&id));
                let request = self.net.get(&url, Cache::Immutable, false);
                self.cinema.still = StillState::Loading(i, request);
            }
            None => {
                self.cinema.still = StillState::None;
                println!("Cinema: no thumbnail for {id}");
                self.event("cinemaStill", json!({"none": id}));
            }
        }
    }

    pub(super) fn cinema_still_decoded(&mut self) {
        let StillState::Decoding(i, receiver) = &self.cinema.still else {
            return;
        };
        let i = *i;
        match receiver.try_recv() {
            Ok(Some((rgba, width, height))) if width > 120 && height > 0 => {
                let aspect = if STILL_NAMES[i] == "oar2.jpg" {
                    width as f64 / height as f64
                } else {
                    16.0 / 9.0
                };
                self.event(
                    "cinemaStill",
                    json!({"loaded": STILL_NAMES[i], "size": [width, height], "aspect": aspect}),
                );
                self.cinema.still = StillState::Image {
                    rgba,
                    width,
                    height,
                    aspect,
                };
            }
            Ok(_) | Err(TryRecvError::Disconnected) => self.cinema_still_next(i + 1),
            Err(TryRecvError::Empty) => {}
        }
    }

    pub(super) fn cinema_still_input(&self) -> Still {
        match &self.cinema.still {
            StillState::Off => Still::Off,
            StillState::Loading(..) | StillState::Decoding(..) => Still::Loading,
            StillState::None => Still::None,
            StillState::Image { aspect, .. } => Still::Image(*aspect),
        }
    }

    /// The thumbnail cropped to the screen's aspect into the engine's still texture, once that texture exists (else
    /// the next frame).
    pub(super) fn cinema_still_upload(&mut self) {
        let Some(aspect) = self.cinema.sync.as_ref().and_then(|s| s.aspect) else {
            return;
        };
        let StillState::Image {
            rgba,
            width,
            height,
            ..
        } = &self.cinema.still
        else {
            return;
        };
        let (rgba, width, height) = (rgba.clone(), *width, *height);
        let (x0, y0, crop_width, crop_height) = cover_crop(width, height, aspect);
        let mut cropped = Vec::with_capacity((crop_width * crop_height * 4) as usize);
        for y in y0..y0 + crop_height {
            let start = ((y * width + x0) * 4) as usize;
            cropped.extend_from_slice(&rgba[start..start + (crop_width * 4) as usize]);
        }
        let (gpu, renderer) = self.player.parts_mut();
        let Some(texture) = renderer
            .cinema
            .still_texture(&gpu.device, crop_width, crop_height)
        else {
            return;
        };
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &cropped,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(crop_width * 4),
                rows_per_image: Some(crop_height),
            },
            wgpu::Extent3d {
                width: crop_width,
                height: crop_height,
                depth_or_array_layers: 1,
            },
        );
        renderer.cinema.still_ready = true;
        self.cinema.still_aspect = Some(aspect);
        self.event(
            "cinemaStill",
            json!({"copied": [crop_width, crop_height], "from": [width, height], "aspect": aspect}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::cover_crop;

    #[test]
    fn crops_to_cover() {
        assert_eq!(cover_crop(1280, 720, 16.0 / 9.0), (0, 0, 1280, 720));
        assert_eq!(cover_crop(1280, 720, 2.39), (0, 92, 1280, 536));
        assert_eq!(cover_crop(1280, 720, 4.0 / 3.0), (160, 0, 960, 720));
        // An odd remainder rounds down.
        assert_eq!(cover_crop(321, 180, 16.0 / 9.0), (0, 0, 320, 180));
    }
}

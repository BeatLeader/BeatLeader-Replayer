use image::RgbaImage;
use tiny_skia::{Color, Path, PathBuilder, Pixmap, Rect};

use super::{box_shadow, circle_coverage, fill, RoundedRect};
use crate::colors::Rgb;
use crate::images;
use crate::layout::{self, Area, Shadow, View};
use crate::raster::{self, to_byte, Blend, Layer, Region};
use crate::shapes;

/// A square picture, cropped to fill, with rounded corners, a circle when the radius is half its size; device px.
pub(crate) struct Picture {
    view: View,
    center: (f32, f32),
    size: f32,
    radius: f32,
}

impl Picture {
    /// `area` and `radius` in CSS px.
    pub(crate) fn new(view: &View, area: Area, radius: f32) -> Picture {
        Picture {
            view: *view,
            center: (view.px(area.center_x()), view.px(area.center_y())),
            size: view.px(area.width),
            radius: view.px(radius),
        }
    }

    fn round(&self) -> bool {
        2.0 * self.radius >= self.size
    }

    fn rect(&self) -> Option<Rect> {
        let half = self.size / 2.0;
        Rect::from_xywh(
            self.center.0 - half,
            self.center.1 - half,
            self.size,
            self.size,
        )
    }

    fn path(&self) -> Option<Path> {
        if self.round() {
            PathBuilder::from_circle(self.center.0, self.center.1, self.radius)
        } else {
            shapes::rounded_rect(self.rect()?, self.radius)
        }
    }

    /// Of device pixel (x, y), with the shape's centre moved by `offset`.
    fn coverage(&self, offset: (f32, f32), x: usize, y: usize) -> f32 {
        let center = (self.center.0 - offset.0, self.center.1 - offset.1);
        if self.round() {
            circle_coverage(center, self.radius, x, y)
        } else {
            let half = self.size / 2.0;
            Rect::from_xywh(center.0 - half, center.1 - half, self.size, self.size).map_or(
                0.0,
                |rect| {
                    RoundedRect {
                        rect,
                        radius: self.radius,
                    }
                    .coverage(x, y)
                },
            )
        }
    }

    /// Its box shadow (outside the shape only), then the image cropped to the shape; a grey shape without one.
    pub(crate) fn draw(
        &self,
        canvas: &mut Pixmap,
        image: Option<RgbaImage>,
        shadow: Option<&Shadow>,
    ) {
        self.draw_ringed(canvas, image, shadow, None);
    }

    /// With a ring of `spread` device px around it in `color` (a box shadow without blur, over the other).
    pub(crate) fn draw_ringed(
        &self,
        canvas: &mut Pixmap,
        image: Option<RgbaImage>,
        shadow: Option<&Shadow>,
        ring: Option<(f32, Rgb)>,
    ) {
        let Some(shape) = self.path() else {
            return;
        };
        let width = canvas.width() as usize;
        if let Some(shadow) = shadow {
            box_shadow(
                canvas,
                &self.view,
                shadow,
                (&shape, shape.bounds()),
                4,
                |x, y| self.coverage((0.0, 0.0), x, y),
            );
        }
        if let Some((spread, color)) = ring {
            self.draw_ring(canvas, spread, color);
        }

        let Some(image) = image else {
            fill(canvas, &shape, Color::from_rgba8(60, 58, 70, 255));
            return;
        };
        let layer = cover_layer(image, self.center, self.size);
        let offset = (layer.left as f32, layer.top as f32);
        layer.draw(canvas.data_mut(), width, Blend::Over, |x, y| {
            self.coverage(offset, x, y)
        });
    }

    fn draw_ring(&self, canvas: &mut Pixmap, spread: f32, color: Rgb) {
        let outer = Picture {
            size: self.size + 2.0 * spread,
            radius: self.radius + spread,
            ..*self
        };
        let Some(bounds) = outer.rect().and_then(|rect| rect.round_out()) else {
            return;
        };
        let (width, height) = (canvas.width() as usize, canvas.height() as usize);
        let pixels = canvas.data_mut();
        let [red, green, blue] = color.channels();
        let color = [red, green, blue, 255].map(f32::from);
        let rows = bounds.top().max(0) as usize..(bounds.bottom().max(0) as usize).min(height);
        let columns = bounds.left().max(0) as usize..(bounds.right().max(0) as usize).min(width);
        for y in rows {
            for x in columns.clone() {
                let amount =
                    outer.coverage((0.0, 0.0), x, y) * (1.0 - self.coverage((0.0, 0.0), x, y));
                if amount <= 0.0 {
                    continue;
                }
                for (channel, value) in pixels[(y * width + x) * 4..][..4].iter_mut().zip(color) {
                    let current = f32::from(*channel);
                    *channel = to_byte(current + (value - current) * amount);
                }
            }
        }
    }
}

/// The image premultiplied and centre-cropped to a `size` square around `center` (device px).
fn cover_layer(mut image: RgbaImage, center: (f32, f32), size: f32) -> Layer {
    images::premultiply(&mut image);
    let px = (size + 0.5).max(1.0) as usize;
    let region = Region::cover(image.width(), image.height(), px as u32, px as u32);
    let data = raster::resample(&image, image.width() as usize, 4, region, px, px);
    let half = px as f32 / 2.0;
    Layer {
        data,
        width: px,
        left: (center.0 - half + 0.5).floor() as i32,
        top: (center.1 - half + 0.5).floor() as i32,
    }
}

/// BeatLeader's avatar effect, recoloured and added over the avatar.
pub(crate) fn draw_effect(
    canvas: &mut Pixmap,
    view: &View,
    bytes: &[u8],
    hue_degrees: f32,
    saturation: f32,
) {
    let Some(mut image) = images::decode(bytes) else {
        return;
    };
    images::hue_and_saturation(&mut image, hue_degrees, saturation);
    let area = layout::EFFECT;
    let center = (view.px(area.center_x()), view.px(area.center_y()));
    let layer = cover_layer(image, center, view.px(area.width));
    let width = canvas.width() as usize;
    layer.draw(canvas.data_mut(), width, Blend::Plus, |_, _| 1.0);
}

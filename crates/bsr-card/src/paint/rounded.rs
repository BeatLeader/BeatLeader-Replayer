use tiny_skia::{Path, Pixmap, Rect};

use crate::colors::Rgb;
use crate::layout::{Shadow, View};
use crate::raster::to_byte;
use crate::shapes;

/// A rectangle with rounded corners, in device px.
#[derive(Clone, Copy)]
pub(crate) struct RoundedRect {
    pub(crate) rect: Rect,
    pub(crate) radius: f32,
}

impl RoundedRect {
    pub(crate) fn path(&self) -> Option<Path> {
        shapes::rounded_rect(self.rect, self.radius)
    }

    /// Its coverage of the device pixel (x, y).
    pub(crate) fn coverage(&self, x: usize, y: usize) -> f32 {
        let rect = self.rect;
        let (half_width, half_height) = (rect.width() / 2.0, rect.height() / 2.0);
        let qx = (x as f32 + 0.5 - rect.left() - half_width).abs() - half_width + self.radius;
        let qy = (y as f32 + 0.5 - rect.top() - half_height).abs() - half_height + self.radius;
        let (ox, oy) = (qx.max(0.0), qy.max(0.0));
        let distance = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - self.radius;
        (0.5 - distance).clamp(0.0, 1.0)
    }

    /// Its box shadow, outside it only, from `shape` (its path) made at 1/`divisor` of the card's resolution.
    pub(crate) fn shadow(
        &self,
        canvas: &mut Pixmap,
        view: &View,
        shape: &Path,
        shadow: &Shadow,
        divisor: usize,
    ) {
        super::box_shadow(canvas, view, shadow, (shape, self.rect), divisor, |x, y| {
            self.coverage(x, y)
        });
    }

    /// A linear gradient at `angle_deg` from `from` to `to`, both at `alpha`.
    pub(crate) fn fill_gradient(
        &self,
        canvas: &mut Pixmap,
        angle_deg: f32,
        [from, to]: [Rgb; 2],
        alpha: f32,
    ) {
        let rect = self.rect;
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        let length = rect.width() * sin.abs() + rect.height() * cos.abs();
        let (center_x, center_y) = (
            rect.left() + rect.width() / 2.0,
            rect.top() + rect.height() / 2.0,
        );
        let start = (center_x - sin * length / 2.0, center_y + cos * length / 2.0);
        let direction = (sin / length, -cos / length);
        let (from, to) = (from.channels().map(f32::from), to.channels().map(f32::from));
        let width = canvas.width() as usize;
        let height = canvas.height() as usize;
        let Some(bounds) = rect.round_out() else {
            return;
        };
        let pixels = canvas.data_mut();
        let rows = bounds.top().max(0) as usize..(bounds.bottom().max(0) as usize).min(height);
        let columns = bounds.left().max(0) as usize..(bounds.right().max(0) as usize).min(width);
        for y in rows {
            for x in columns.clone() {
                let coverage = self.coverage(x, y);
                if coverage <= 0.0 {
                    continue;
                }
                let (px, py) = (x as f32 + 0.5 - start.0, y as f32 + 0.5 - start.1);
                let t = (px * direction.0 * length + py * direction.1 * length) / length;
                let t = t.clamp(0.0, 1.0);
                let amount = alpha * coverage;
                let pixel = &mut pixels[(y * width + x) * 4..][..4];
                for channel in 0..3 {
                    let value = from[channel] + (to[channel] - from[channel]) * t;
                    let current = f32::from(pixel[channel]);
                    pixel[channel] = to_byte(current + (value - current) * amount);
                }
                pixel[3] = to_byte(f32::from(pixel[3]) + (255.0 - f32::from(pixel[3])) * amount);
            }
        }
    }
}

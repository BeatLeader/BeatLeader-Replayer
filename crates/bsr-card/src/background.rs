//! The card's body: the panel (the cover softened, the saber colours' glows, the overlay and a vertical shade), the
//! carve's floor shade along the panel's edge, and around them the frame of frosted glass (the cover blurred, the
//! overlay, the tint, the saber gradient, the difficulty's glow and grain). The blurred covers and the floor shade are
//! kept at lower resolutions.

use std::sync::OnceLock;

use image::RgbaImage;
use tiny_skia::{Mask, Pixmap};

use crate::images;
use crate::layout::{self as l, Colors, Filter, View};
use crate::noise::Turbulence;
use crate::overlay::Overlay;
use crate::raster::{self, to_byte, Bilinear, Region};
use crate::score::Rgb;

/// A cover drawn as the page's `.cover` with its CSS filter, at 1/`divisor` of the card's resolution and with a margin.
/// A cover with transparency keeps its alpha: blurred premultiplied, filtered unpremultiplied, stored premultiplied.
struct Field {
    width: usize,
    channels: usize,
    data: Vec<f32>,
    columns: Bilinear,
    rows: Bilinear,
}

impl Field {
    fn new(cover: &RgbaImage, view: &View, filter: &Filter, divisor: usize) -> Field {
        let scale = divisor as f32;
        let margin = (3.0 * view.px(filter.blur)).ceil();
        let width = ((view.width as f32 + 2.0 * margin) / scale).ceil() as usize;
        let height = ((view.height as f32 + 2.0 * margin) / scale).ceil() as usize;
        let area = l::COVER_BOX;
        let (image_width, image_height) = (cover.width() as f32, cover.height() as f32);
        let css_per_pixel = (area.width / image_width).max(area.height / image_height);
        let to_image = |device: f32, center: f32, size: f32| {
            (device / view.scale - center) / css_per_pixel + size / 2.0
        };
        let region = Region {
            x: to_image(-margin, area.center_x(), image_width),
            y: to_image(-margin, area.top + area.height / 2.0, image_height),
            width: width as f32 * scale / view.scale / css_per_pixel,
            height: height as f32 * scale / view.scale / css_per_pixel,
        };
        let opaque = cover.pixels().all(|pixel| pixel[3] == 255);
        let channels = if opaque { 3 } else { 4 };
        let source: Vec<u8> = if opaque {
            cover
                .pixels()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect()
        } else {
            let mut rgba = cover.as_raw().clone();
            images::premultiply(&mut rgba);
            rgba
        };
        let mut pixels = raster::resample(
            &source,
            cover.width() as usize,
            channels,
            region,
            width,
            height,
        );
        raster::blur(&mut pixels, width, channels, view.px(filter.blur) / scale);
        let saturate = images::saturate(filter.saturate);
        let filtered = |rgb: [f32; 3]| images::apply(&saturate, rgb).map(|c| c * filter.brightness);
        let data = if opaque {
            pixels
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|pixel| filtered(pixel.map(|c| f32::from(c) / 255.0)))
                .collect()
        } else {
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|pixel| {
                    let alpha = f32::from(pixel[3]) / 255.0;
                    let rgb = if alpha > 0.0 {
                        filtered([0, 1, 2].map(|c| (f32::from(pixel[c]) / 255.0 / alpha).min(1.0)))
                            .map(|c| c * alpha)
                    } else {
                        [0.0; 3]
                    };
                    [rgb[0], rgb[1], rgb[2], alpha]
                })
                .collect()
        };
        Field {
            width,
            channels,
            data,
            columns: Bilinear::new(view.width as usize, width, scale, -margin),
            rows: Bilinear::new(view.height as usize, height, scale, -margin),
        }
    }

    /// Row `y` of the card, interpolated between the field's rows.
    fn row_len(&self) -> usize {
        self.width * self.channels
    }

    fn row(&self, y: usize, out: &mut [f32]) {
        let (low, high, t) = self.rows.pairs[y];
        let len = self.row_len();
        let row = |i: usize| &self.data[i * len..(i + 1) * len];
        for ((value, a), b) in out.iter_mut().zip(row(low)).zip(row(high)) {
            *value = a + (b - a) * t;
        }
    }

    /// The filtered cover over `under`.
    fn sample(&self, row: &[f32], x: usize, under: [f32; 3]) -> [f32; 3] {
        let (low, high, t) = self.columns.pairs[x];
        let n = self.channels;
        let at = |c: usize| row[low * n + c] + (row[high * n + c] - row[low * n + c]) * t;
        if n == 3 {
            return std::array::from_fn(at);
        }
        let keep = 1.0 - at(3);
        std::array::from_fn(|c| at(c) + under[c] * keep)
    }
}

/// The carve's floor (the page's #carve filter): the frame's ring grown by FLOOR_DEPTH and blurred, minus the ring
/// blurred by WALL_WIDTH, at half the card's resolution. 0 to 255, before FLOOR_SHADE.
struct Floor {
    width: usize,
    data: Vec<u8>,
    columns: Bilinear,
    rows: Bilinear,
}

impl Floor {
    fn new(view: &View, panel: &Mask) -> Floor {
        let (width, height) = (view.width as usize, view.height as usize);
        let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
        let panel = panel.data();
        let ring_at = |x: usize, y: usize| {
            255 - u32::from(panel[y.min(height - 1) * width + x.min(width - 1)])
        };
        let mut ring = Vec::with_capacity(half_width * half_height);
        for y in 0..half_height {
            for x in 0..half_width {
                let sum = ring_at(2 * x, 2 * y)
                    + ring_at(2 * x + 1, 2 * y)
                    + ring_at(2 * x, 2 * y + 1)
                    + ring_at(2 * x + 1, 2 * y + 1);
                ring.push(((sum + 2) / 4) as u8);
            }
        }
        let mut near = ring.clone();
        raster::blur(&mut near, half_width, 1, view.px(l::WALL_WIDTH) / 2.0);
        let mut far = ring;
        raster::dilate(
            &mut far,
            half_width,
            (view.px(l::FLOOR_DEPTH) / 2.0).round() as usize,
        );
        raster::blur(&mut far, half_width, 1, view.px(l::FLOOR_BLUR) / 2.0);
        for (far, near) in far.iter_mut().zip(near) {
            *far = far.saturating_sub(near);
        }
        Floor {
            width: half_width,
            data: far,
            columns: Bilinear::new(width, half_width, 2.0, 0.0),
            rows: Bilinear::new(height, half_height, 2.0, 0.0),
        }
    }

    fn row(&self, y: usize, out: &mut [f32]) {
        let (low, high, t) = self.rows.pairs[y];
        let row = |i: usize| &self.data[i * self.width..(i + 1) * self.width];
        for ((value, &a), &b) in out.iter_mut().zip(row(low)).zip(row(high)) {
            *value = f32::from(a) + (f32::from(b) - f32::from(a)) * t;
        }
    }

    fn sample(&self, row: &[f32], x: usize) -> f32 {
        let (low, high, t) = self.columns.pairs[x];
        (row[low] + (row[high] - row[low]) * t) / 255.0
    }
}

fn unit(color: Rgb) -> [f32; 3] {
    [color.0, color.1, color.2].map(|c| f32::from(c) / 255.0)
}

fn unit_bytes(color: [u8; 3]) -> [f32; 3] {
    color.map(|c| f32::from(c) / 255.0)
}

fn over(color: &mut [f32; 3], top: [f32; 3], alpha: f32) {
    for (c, top) in color.iter_mut().zip(top) {
        *c += (top - *c) * alpha;
    }
}

/// sRGB-encoded linear values, as Chrome converts the grain filter's linearRGB result.
fn srgb_encode(linear: f32) -> f32 {
    const STEPS: usize = 4096;
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..=STEPS)
            .map(|i| {
                let v = i as f32 / STEPS as f32;
                if v <= 0.003_130_8 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                }
            })
            .collect()
    });
    table[(linear.clamp(0.0, 1.0) * STEPS as f32 + 0.5) as usize]
}

/// A linear gradient's position: 0 at `start`, 1 at `start + direction`.
struct Ramp {
    start: (f32, f32),
    step: (f32, f32),
}

impl Ramp {
    fn new(start: (f32, f32), direction: (f32, f32)) -> Ramp {
        let length_squared = direction.0 * direction.0 + direction.1 * direction.1;
        Ramp {
            start,
            step: (direction.0 / length_squared, direction.1 / length_squared),
        }
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        (x - self.start.0) * self.step.0 + (y - self.start.1) * self.step.1
    }
}

/// A radial glow fading from `alpha` at its centre to nothing at `end` of its ellipse.
struct Glow {
    center: (f32, f32),
    inverse_radii: (f32, f32),
    end: f32,
    color: [f32; 3],
    alpha: f32,
}

impl Glow {
    fn apply(&self, color: &mut [f32; 3], x: f32, y: f32) {
        let (dx, dy) = (
            (x - self.center.0) * self.inverse_radii.0,
            (y - self.center.1) * self.inverse_radii.1,
        );
        let squared = dx * dx + dy * dy;
        if squared < self.end * self.end {
            over(
                color,
                self.color,
                self.alpha * (1.0 - squared.sqrt() / self.end),
            );
        }
    }
}

/// The panel's vertical shade's alpha at `t` of the card's height.
fn shade_alpha(t: f32) -> f32 {
    let stops = l::SHADE_STOPS;
    for pair in stops.windows(2) {
        let ((t0, a0), (t1, a1)) = (pair[0], pair[1]);
        if t <= t1 {
            return a0 + (a1 - a0) * ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
        }
    }
    stops[stops.len() - 1].1
}

pub fn draw(
    canvas: &mut Pixmap,
    view: &View,
    cover: Option<&RgbaImage>,
    colors: &Colors,
    panel: &Mask,
    overlay: Option<&Overlay>,
) {
    let panel_field = cover.map(|cover| Field::new(cover, view, &l::PANEL_FILTER, 2));
    let frame_field = cover.map(|cover| Field::new(cover, view, &l::FRAME_FILTER, 4));
    let floor = Floor::new(view, panel);
    let grain = Turbulence::new(
        l::GRAIN_FREQUENCY,
        l::GRAIN_OCTAVES,
        [view.px(l::WIDTH), view.px(l::HEIGHT)],
        view.scale,
    );
    let (left, right) = (unit(colors.sabers.0), unit(colors.sabers.1));
    let background = unit_bytes(l::BACKGROUND);
    let (tint, shade_color) = (unit_bytes(l::TINT), unit_bytes(l::SHADE_COLOR));
    let px = |css: f32| view.px(css);

    let [from, to] = l::LOGO_GRADIENT;
    let logo_ramp = Ramp::new(
        (px(from.0), px(from.1)),
        (px(to.0 - from.0), px(to.1 - from.1)),
    );
    let radii = (
        1.0 / px(l::GLOW_RADII.0 * l::WIDTH),
        1.0 / px(l::GLOW_RADII.1 * l::HEIGHT),
    );
    // CSS backgrounds: the first listed on top
    let glows = [
        Glow {
            center: (px(l::WIDTH), 0.0),
            inverse_radii: radii,
            end: l::GLOW_END,
            color: right,
            alpha: l::GLOW * l::GLOW_RIGHT,
        },
        Glow {
            center: (0.0, px(l::HEIGHT)),
            inverse_radii: radii,
            end: l::GLOW_END,
            color: left,
            alpha: l::GLOW,
        },
    ];
    let diff_glow = colors.diff.map(|color| Glow {
        center: (px(l::WIDTH), 0.0),
        inverse_radii: (
            1.0 / px(l::DIFF_GLOW_RADII * l::WIDTH),
            1.0 / px(l::DIFF_GLOW_RADII * l::HEIGHT),
        ),
        end: 1.0,
        color: unit(color),
        alpha: l::DIFF_GLOW,
    });
    // CSS linear-gradient(angle): along (sin, -cos), its length the box's extent in that direction
    let (sin, cos) = colors.saber_angle_deg.to_radians().sin_cos();
    let length = px(l::WIDTH * sin.abs() + l::HEIGHT * cos.abs());
    let saber_ramp = Ramp::new(
        (
            px(l::WIDTH / 2.0) - sin * length / 2.0,
            px(l::HEIGHT / 2.0) + cos * length / 2.0,
        ),
        (sin * length, -cos * length),
    );
    let (clear_from, clear_to) = l::SABER_CLEAR;

    let (width, height) = (view.width as usize, view.height as usize);
    let mut panel_row = vec![0.0; panel_field.as_ref().map_or(0, Field::row_len)];
    let mut frame_row = vec![0.0; frame_field.as_ref().map_or(0, Field::row_len)];
    let mut floor_row = vec![0.0; floor.width];
    let panel_data = panel.data();
    let (logo_data, logo_frame, logo_panel) = overlay.map_or((&[][..], 0.0, 0.0), |overlay| {
        (overlay.mask.data(), overlay.frame, overlay.panel)
    });
    let pixels = canvas.data_mut();
    for y in 0..height {
        let yc = y as f32 + 0.5;
        if let Some(field) = &panel_field {
            field.row(y, &mut panel_row);
        }
        if let Some(field) = &frame_field {
            field.row(y, &mut frame_row);
        }
        floor.row(y, &mut floor_row);
        let shade = shade_alpha(yc / px(l::HEIGHT));
        let out = &mut pixels[y * width * 4..(y + 1) * width * 4];
        for x in 0..width {
            let xc = x as f32 + 0.5;
            let i = y * width + x;
            let ring = 1.0 - f32::from(panel_data[i]) / 255.0;
            let logo_coverage = logo_data
                .get(i)
                .map_or(0.0, |&value| f32::from(value) / 255.0);
            let logo_color = if logo_coverage > 0.0 {
                let t = logo_ramp.at(xc, yc).clamp(0.0, 1.0);
                std::array::from_fn(|c| left[c] + (right[c] - left[c]) * t)
            } else {
                [0.0; 3]
            };

            let mut color = panel_field
                .as_ref()
                .map_or(background, |field| field.sample(&panel_row, x, background));
            for glow in &glows {
                glow.apply(&mut color, xc, yc);
            }
            if logo_coverage > 0.0 {
                over(&mut color, logo_color, logo_panel * logo_coverage);
            }
            over(&mut color, shade_color, shade);
            let floor_alpha = l::FLOOR_SHADE * floor.sample(&floor_row, x) * (1.0 - ring);
            color = color.map(|c| c * (1.0 - floor_alpha));

            if ring > 0.0 {
                let mut glass = frame_field
                    .as_ref()
                    .map_or(color, |field| field.sample(&frame_row, x, color));
                if logo_coverage > 0.0 {
                    over(&mut glass, logo_color, logo_frame * logo_coverage);
                }
                over(&mut glass, tint, l::FROST);
                let t = saber_ramp.at(xc, yc);
                if t < clear_from {
                    over(&mut glass, left, l::SABER * (1.0 - t.max(0.0) / clear_from));
                } else if t > clear_to {
                    over(
                        &mut glass,
                        right,
                        l::SABER * ((t.min(1.0) - clear_to) / (1.0 - clear_to)),
                    );
                }
                if let Some(glow) = &diff_glow {
                    glow.apply(&mut glass, xc, yc);
                }
                let [r, g, b, a] = grain.at(x, y);
                let grey = srgb_encode(0.213 * r + 0.715 * g + 0.072 * b);
                let amount = l::GRAIN * a;
                for c in &mut glass {
                    let overlay = if *c <= 0.5 {
                        2.0 * *c * grey
                    } else {
                        1.0 - 2.0 * (1.0 - *c) * (1.0 - grey)
                    };
                    *c += (overlay - *c) * amount;
                }
                over(&mut color, glass, ring);
            }

            let pixel = &mut out[x * 4..x * 4 + 4];
            for (channel, value) in pixel.iter_mut().zip(color) {
                *channel = to_byte(value * 255.0);
            }
            pixel[3] = 255;
        }
    }
}

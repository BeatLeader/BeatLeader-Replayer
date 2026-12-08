//! Resampling and blurring of 8-bit pixel rows (`image`'s generic versions took 5-20 ms per card on these sizes).

/// Rounded and clamped: float to int `as` casts saturate, and `f32::round` is a libm call on wasm and baseline x86.
#[inline]
pub fn to_byte(value: f32) -> u8 {
    (value + 0.5) as u8
}

/// A source region in pixels.
#[derive(Clone, Copy)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Region {
    /// The centred region with the aspect ratio of `width` x `height` (CSS `object-fit: cover`).
    pub fn cover(source_width: u32, source_height: u32, width: u32, height: u32) -> Region {
        let (source_width, source_height) = (source_width as f32, source_height as f32);
        let aspect = width as f32 / height as f32;
        let (crop_width, crop_height) = if source_width / source_height > aspect {
            (source_height * aspect, source_height)
        } else {
            (source_width, source_width / aspect)
        };
        Region {
            x: (source_width - crop_width) / 2.0,
            y: (source_height - crop_height) / 2.0,
            width: crop_width,
            height: crop_height,
        }
    }
}

/// Triangle filter taps: wider than a source pixel when shrinking, so every source pixel counts.
struct Taps {
    first: Vec<usize>,
    count: usize,
    weights: Vec<f32>,
}

impl Taps {
    fn new(source_len: usize, start: f32, span: f32, len: usize) -> Taps {
        let scale = span / len as f32;
        let support = scale.max(1.0);
        let count = (support * 2.0).ceil() as usize + 1;
        let mut first = Vec::with_capacity(len);
        let mut weights = vec![0.0; len * count];
        for i in 0..len {
            let center = start + (i as f32 + 0.5) * scale;
            let low = ((center - support).floor().max(0.0) as usize).min(source_len - 1);
            let taps = &mut weights[i * count..(i + 1) * count];
            let mut total = 0.0;
            for (k, weight) in taps.iter_mut().enumerate() {
                let j = low + k;
                if j >= source_len {
                    break;
                }
                *weight = (1.0 - ((j as f32 + 0.5 - center) / support).abs()).max(0.0);
                total += *weight;
            }
            if total > 0.0 {
                taps.iter_mut().for_each(|weight| *weight /= total);
            } else {
                taps[0] = 1.0;
            }
            first.push(low);
        }
        Taps {
            first,
            count,
            weights,
        }
    }

    fn of(&self, i: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let weights = &self.weights[i * self.count..(i + 1) * self.count];
        weights
            .iter()
            .enumerate()
            .filter(|(_, weight)| **weight != 0.0)
            .map(move |(k, weight)| (self.first[i] + k, *weight))
    }

    fn rows(&self) -> std::ops::Range<usize> {
        let low = self.first.iter().copied().min().unwrap_or(0);
        let high = (0..self.first.len())
            .flat_map(|i| self.of(i).map(|(j, _)| j + 1))
            .max()
            .unwrap_or(low);
        low..high
    }
}

/// `region` of an image with `channels` bytes per pixel, resampled to `width` x `height`.
pub fn resample(
    source: &[u8],
    source_width: usize,
    channels: usize,
    region: Region,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let source_height = source.len() / (source_width * channels).max(1);
    let mut output = vec![0; width * height * channels];
    if source_width == 0 || source_height == 0 || width == 0 || height == 0 {
        return output;
    }
    let columns = Taps::new(source_width, region.x, region.width, width);
    let rows = Taps::new(source_height, region.y, region.height, height);
    let used = rows.rows();
    let row_len = width * channels;

    let mut horizontal = vec![0.0f32; used.len() * row_len];
    for (row, y) in horizontal.chunks_exact_mut(row_len).zip(used.clone()) {
        let line = &source[y * source_width * channels..(y + 1) * source_width * channels];
        for x in 0..width {
            let out = &mut row[x * channels..(x + 1) * channels];
            for (j, weight) in columns.of(x) {
                for (value, &byte) in out.iter_mut().zip(&line[j * channels..(j + 1) * channels]) {
                    *value += f32::from(byte) * weight;
                }
            }
        }
    }

    let mut accumulated = vec![0.0f32; row_len];
    for (y, out) in output.chunks_exact_mut(row_len).enumerate() {
        accumulated.fill(0.0);
        for (j, weight) in rows.of(y) {
            let row = &horizontal[(j - used.start) * row_len..(j - used.start + 1) * row_len];
            for (sum, value) in accumulated.iter_mut().zip(row) {
                *sum += value * weight;
            }
        }
        for (byte, value) in out.iter_mut().zip(&accumulated) {
            *byte = to_byte(*value);
        }
    }
    output
}

/// Three box blurs approximating a Gaussian of `sigma` (Kovesi, "Fast Almost-Gaussian Filtering"), edges extended.
pub fn blur(data: &mut [u8], width: usize, channels: usize, sigma: f32) {
    let height = data.len() / (width * channels).max(1);
    if width == 0 || height == 0 || sigma <= 0.0 {
        return;
    }
    let stride = width * channels;
    let mut scratch = vec![0; data.len()];
    let mut sums = vec![0; stride];
    for radius in box_radii(sigma).into_iter().filter(|&radius| radius > 0) {
        let window = Window::new(radius);
        for (source, target) in data
            .chunks_exact(stride)
            .zip(scratch.chunks_exact_mut(stride))
        {
            box_row(source, target, channels, &window);
        }
        box_columns(&scratch, data, stride, &window, &mut sums);
    }
}

/// A box of `2 * radius + 1` pixels; its average by a multiply instead of a division.
struct Window {
    radius: usize,
    reciprocal: u32,
}

impl Window {
    const SHIFT: u32 = 16;

    fn new(radius: usize) -> Window {
        let size = 2 * radius as u32 + 1;
        Window {
            radius,
            reciprocal: ((1 << Self::SHIFT) + size / 2) / size,
        }
    }

    fn average(&self, sum: u32) -> u8 {
        ((sum * self.reciprocal + (1 << (Self::SHIFT - 1))) >> Self::SHIFT).min(255) as u8
    }
}

fn box_row(source: &[u8], target: &mut [u8], channels: usize, window: &Window) {
    let len = source.len() / channels;
    let radius = window.radius;
    let at = |i: usize, channel: usize| u32::from(source[i.min(len - 1) * channels + channel]);
    for channel in 0..channels {
        let mut sum = at(0, channel) * (radius as u32 + 1)
            + (1..=radius).map(|i| at(i, channel)).sum::<u32>();
        for i in 0..len {
            target[i * channels + channel] = window.average(sum);
            sum = sum + at(i + radius + 1, channel) - at(i.saturating_sub(radius), channel);
        }
    }
}

/// Every column at once, a row at a time.
fn box_columns(source: &[u8], target: &mut [u8], stride: usize, window: &Window, sums: &mut [u32]) {
    let height = source.len() / stride;
    let radius = window.radius;
    let row = |y: usize| &source[y.min(height - 1) * stride..][..stride];
    for (sum, &value) in sums.iter_mut().zip(row(0)) {
        *sum = u32::from(value) * (radius as u32 + 1);
    }
    for y in 1..=radius {
        for (sum, &value) in sums.iter_mut().zip(row(y)) {
            *sum += u32::from(value);
        }
    }
    for (y, out) in target.chunks_exact_mut(stride).enumerate() {
        let (entering, leaving) = (row(y + radius + 1), row(y.saturating_sub(radius)));
        for (((value, sum), &entering), &leaving) in out
            .iter_mut()
            .zip(sums.iter_mut())
            .zip(entering)
            .zip(leaving)
        {
            *value = window.average(*sum);
            *sum = *sum + u32::from(entering) - u32::from(leaving);
        }
    }
}

fn box_radii(sigma: f32) -> [usize; 3] {
    const PASSES: f32 = 3.0;
    let ideal = (12.0 * sigma * sigma / PASSES + 1.0).sqrt();
    let mut lower = ideal.floor() as i32;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1) as f32;
    let upper = lower + 2.0;
    let lower_count =
        ((12.0 * sigma * sigma - PASSES * lower * lower - 4.0 * PASSES * lower - 3.0 * PASSES)
            / (-4.0 * lower - 4.0))
            .round();
    std::array::from_fn(|i| {
        let size = if (i as f32) < lower_count {
            lower
        } else {
            upper
        };
        ((size - 1.0) / 2.0) as usize
    })
}

#[derive(Clone, Copy)]
pub enum Blend {
    Over,
    /// Added and clamped (tiny-skia's `BlendMode::Plus`).
    Plus,
}

/// Premultiplied RGBA pixels placed on the canvas at whole pixels.
pub struct Layer {
    pub data: Vec<u8>,
    pub width: usize,
    pub left: i32,
    pub top: i32,
}

impl Layer {
    /// Onto a premultiplied RGBA canvas, each layer pixel scaled by `coverage(x, y)`.
    pub fn draw(
        &self,
        canvas: &mut [u8],
        canvas_width: usize,
        blend: Blend,
        coverage: impl Fn(usize, usize) -> f32,
    ) {
        let height = self.data.len() / (self.width * 4).max(1);
        let canvas_height = canvas.len() / (canvas_width * 4).max(1);
        for y in 0..height {
            let Ok(canvas_y) = usize::try_from(self.top + y as i32) else {
                continue;
            };
            if canvas_y >= canvas_height {
                break;
            }
            for x in 0..self.width {
                let Ok(canvas_x) = usize::try_from(self.left + x as i32) else {
                    continue;
                };
                if canvas_x >= canvas_width {
                    break;
                }
                let amount = coverage(x, y);
                if amount <= 0.0 {
                    continue;
                }
                let at = (y * self.width + x) * 4;
                let source = &self.data[at..at + 4];
                let at = (canvas_y * canvas_width + canvas_x) * 4;
                let target = &mut canvas[at..at + 4];
                let keep = match blend {
                    Blend::Over => 1.0 - f32::from(source[3]) * amount / 255.0,
                    Blend::Plus => 1.0,
                };
                for (target, &source) in target.iter_mut().zip(source) {
                    let value = f32::from(source) * amount + f32::from(*target) * keep;
                    *target = to_byte(value);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_clip_to_the_canvas() {
        let mut canvas = vec![0u8; 3 * 2 * 4];
        let layer = Layer {
            data: [255u8, 0, 0, 255].repeat(4),
            width: 2,
            left: 2,
            top: -1,
        };
        layer.draw(&mut canvas, 3, Blend::Over, |_, _| 1.0);
        assert_eq!(&canvas[8..12], &[255, 0, 0, 255]);
        assert_eq!(canvas.iter().map(|&v| u32::from(v)).sum::<u32>(), 510);
    }

    #[test]
    fn resample_keeps_flat_colour() {
        let source = [10u8, 20, 30, 255].repeat(7 * 5);
        let region = Region::cover(7, 5, 3, 2);
        let output = resample(&source, 7, 4, region, 3, 2);
        assert!(output.chunks(4).all(|pixel| pixel == [10, 20, 30, 255]));
    }

    #[test]
    fn resample_halves_by_averaging() {
        let source = [0u8, 255, 0, 255];
        let output = resample(
            &source,
            4,
            1,
            Region {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 1.0,
            },
            2,
            1,
        );
        assert!(output.iter().all(|&value| (100..=155).contains(&value)));
    }

    #[test]
    fn blur_spreads_and_keeps_the_total() {
        let mut data = vec![0u8; 21];
        data[10] = 210;
        blur(&mut data, 21, 1, 2.0);
        assert!(data[10] < 210 && data[7] > 0);
        let total: u32 = data.iter().map(|&v| u32::from(v)).sum();
        assert!((190..=230).contains(&total));
    }

    #[test]
    fn cover_region_is_centred() {
        let region = Region::cover(200, 100, 1, 1);
        assert_eq!(
            (region.x, region.width, region.height),
            (50.0, 100.0, 100.0)
        );
    }
}

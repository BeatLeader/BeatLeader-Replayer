//! Resampling, blurring and dilating of 8-bit pixel rows (`image`'s generic versions took 5-20 ms per card on these
//! sizes), and soft masks for shadows.

use tiny_skia::{FillRule, Mask, Path, Rect, Transform};

/// Rounded and clamped: float to int `as` casts saturate, and `f32::round` is a libm call on wasm and baseline x86.
#[inline]
pub fn to_byte(value: f32) -> u8 {
    (value + 0.5) as u8
}

/// Chrome on Windows passes glyph masks through Skia's mask gamma with DirectWrite's default rendering parameters
/// (gamma 1.8, grayscale enhanced contrast 1): SkTMaskGamma_build_correcting_lut for the 3-bit luminance bucket of the
/// text colour. Plain coverage^(1/1.8) for white; drawn paths and icons don't get it.
pub fn glyph_gamma(color: [f32; 3]) -> [u8; 256] {
    const GAMMA: f32 = 1.8;
    const CONTRAST: f32 = 1.0;
    let to_luma = |value: f32| value.powf(GAMMA);
    let from_luma = |luma: f32| luma.powf(1.0 / GAMMA);
    let [r, g, b] = color.map(|c| to_luma(f32::from(to_byte(c.clamp(0.0, 1.0) * 255.0)) / 255.0));
    let luminance = to_byte(from_luma(0.2126 * r + 0.7152 * g + 0.0722 * b) * 255.0) >> 5;
    let src = f32::from((luminance << 5) | (luminance << 2) | (luminance >> 1)) / 255.0;
    let dst = 1.0 - src;
    let (src_luma, dst_luma) = (to_luma(src), to_luma(dst));
    let contrast = CONTRAST * dst_luma;
    let mut table = [0; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let raw = i as f32 / 255.0;
        let alpha = raw + (1.0 - raw) * contrast * raw;
        let value = if (src - dst).abs() < 1.0 / 256.0 {
            alpha
        } else {
            (from_luma(src_luma * alpha + (1.0 - alpha) * dst_luma) - dst) / (src - dst)
        };
        *entry = to_byte(value.clamp(0.0, 1.0) * 255.0);
    }
    table
}

/// A path's coverage over its whole device px bounds within the canvas.
pub struct Coverage {
    pub mask: Mask,
    pub left: usize,
    pub top: usize,
}

impl Coverage {
    pub fn new(path: &Path, width: u32, height: u32) -> Option<Coverage> {
        let bounds = path.bounds();
        let left = bounds.left().floor().max(0.0);
        let top = bounds.top().floor().max(0.0);
        let right = bounds.right().ceil().min(width as f32);
        let bottom = bounds.bottom().ceil().min(height as f32);
        if right <= left || bottom <= top {
            return None;
        }
        let mut mask = Mask::new((right - left) as u32, (bottom - top) as u32)?;
        mask.fill_path(
            path,
            FillRule::Winding,
            true,
            Transform::from_translate(-left, -top),
        );
        Some(Coverage {
            mask,
            left: left as usize,
            top: top as usize,
        })
    }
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

/// CSS `feMorphology operator="dilate"`: the largest value in a square `2 * radius + 1` wide, edges extended (van
/// Herk / Gil-Werman, three comparisons a pixel whatever the radius).
pub fn dilate(data: &mut [u8], width: usize, radius: usize) {
    let height = data.len() / width.max(1);
    if width == 0 || height == 0 || radius == 0 {
        return;
    }
    let mut prefix = Vec::new();
    let mut suffix = Vec::new();
    for row in data.chunks_exact_mut(width) {
        let line = row.to_vec();
        max_window(&line, row, 1, radius, &mut prefix, &mut suffix);
    }
    let source = data.to_vec();
    max_window(&source, data, width, radius, &mut prefix, &mut suffix);
}

/// `target[i] = max(source[i - radius..=i + radius])` over items of `stride` values (a value, or a whole row).
fn max_window(
    source: &[u8],
    target: &mut [u8],
    stride: usize,
    radius: usize,
    prefix: &mut Vec<u8>,
    suffix: &mut Vec<u8>,
) {
    let len = source.len() / stride;
    let window = 2 * radius + 1;
    let padded = len + 2 * radius;
    let item = |k: usize| {
        let i = k.saturating_sub(radius).min(len - 1);
        &source[i * stride..(i + 1) * stride]
    };
    prefix.clear();
    prefix.resize(padded * stride, 0);
    suffix.clear();
    suffix.resize(padded * stride, 0);
    for k in 0..padded {
        let (done, rest) = prefix.split_at_mut(k * stride);
        let out = &mut rest[..stride];
        if k % window == 0 {
            out.copy_from_slice(item(k));
        } else {
            let previous = &done[(k - 1) * stride..];
            for ((out, &a), &b) in out.iter_mut().zip(previous).zip(item(k)) {
                *out = a.max(b);
            }
        }
    }
    for k in (0..padded).rev() {
        let (out, after) = suffix.split_at_mut((k + 1) * stride);
        let out = &mut out[k * stride..];
        if k % window == window - 1 || k == padded - 1 {
            out.copy_from_slice(item(k));
        } else {
            for ((out, &a), &b) in out.iter_mut().zip(&after[..stride]).zip(item(k)) {
                *out = a.max(b);
            }
        }
    }
    for (i, out) in target.chunks_exact_mut(stride).enumerate() {
        let (low, high) = (
            &suffix[i * stride..(i + 1) * stride],
            &prefix[(i + window - 1) * stride..(i + window) * stride],
        );
        for ((out, &a), &b) in out.iter_mut().zip(low).zip(high) {
            *out = a.max(b);
        }
    }
}

/// Bilinear sampling positions along one axis of an image `scale` times smaller, whose first pixel starts at `offset`;
/// edges extended.
pub struct Bilinear {
    pub pairs: Vec<(usize, usize, f32)>,
}

impl Bilinear {
    pub fn new(len: usize, source_len: usize, scale: f32, offset: f32) -> Bilinear {
        let last = source_len.saturating_sub(1);
        let pairs = (0..len)
            .map(|i| {
                let position = ((i as f32 + 0.5 - offset) / scale - 0.5).max(0.0);
                let low = (position as usize).min(last);
                (low, (low + 1).min(last), (position - low as f32).min(1.0))
            })
            .collect();
        Bilinear { pairs }
    }
}

/// A blurred copy of shapes (a shadow), covering their bounds and three deviations around them at 1/`divisor` of the
/// canvas's resolution.
pub struct Soft {
    data: Vec<u8>,
    width: usize,
    height: usize,
    /// Device px of the first pixel's corner.
    left: f32,
    top: f32,
    divisor: f32,
}

impl Soft {
    pub fn new(bounds: Rect, sigma: f32, divisor: usize) -> Soft {
        let divisor = divisor.max(1) as f32;
        let margin = 3.0 * sigma + divisor;
        let left = (bounds.left() - margin).floor();
        let top = (bounds.top() - margin).floor();
        let width = ((bounds.right() + margin - left) / divisor).ceil().max(1.0) as usize;
        let height = ((bounds.bottom() + margin - top) / divisor).ceil().max(1.0) as usize;
        Soft {
            data: vec![0; width * height],
            width,
            height,
            left,
            top,
            divisor,
        }
    }

    /// Adds the path's coverage times `weight`.
    pub fn add(&mut self, path: &Path, weight: f32) {
        let Some(mut mask) = Mask::new(self.width as u32, self.height as u32) else {
            return;
        };
        let scale = 1.0 / self.divisor;
        let transform = Transform::from_translate(-self.left, -self.top).post_scale(scale, scale);
        mask.fill_path(path, FillRule::Winding, true, transform);
        for (value, &coverage) in self.data.iter_mut().zip(mask.data()) {
            *value = value.saturating_add(to_byte(f32::from(coverage) * weight));
        }
    }

    /// `sigma` in device px.
    pub fn blur(&mut self, sigma: f32) {
        blur(&mut self.data, self.width, 1, sigma / self.divisor);
    }

    /// Darkens a premultiplied, opaque canvas by the copy moved down by `y` device px, times `alpha` and `keep(x, y)`.
    pub fn shade(
        &self,
        canvas: &mut [u8],
        canvas_width: usize,
        y: f32,
        alpha: f32,
        keep: impl Fn(usize, usize) -> f32,
    ) {
        let canvas_height = canvas.len() / (canvas_width * 4).max(1);
        let span = |start: f32, len: usize, limit: usize| {
            let first = start.max(0.0) as usize;
            let end = ((start + len as f32 * self.divisor).ceil().max(0.0) as usize).min(limit);
            first..end.max(first)
        };
        let columns = span(self.left, self.width, canvas_width);
        let rows = span(self.top + y, self.height, canvas_height);
        let column_taps = Bilinear::new(columns.end, self.width, self.divisor, self.left);
        let row_taps = Bilinear::new(rows.end, self.height, self.divisor, self.top + y);
        let mut line = vec![0.0; self.width];
        for py in rows {
            let (low, high, t) = row_taps.pairs[py];
            for (value, (&a, &b)) in line.iter_mut().zip(
                self.data[low * self.width..(low + 1) * self.width]
                    .iter()
                    .zip(&self.data[high * self.width..(high + 1) * self.width]),
            ) {
                *value = f32::from(a) + (f32::from(b) - f32::from(a)) * t;
            }
            for px in columns.clone() {
                let (low, high, t) = column_taps.pairs[px];
                let value = line[low] + (line[high] - line[low]) * t;
                if value <= 0.0 {
                    continue;
                }
                let amount = alpha * value / 255.0 * keep(px, py);
                let pixel = &mut canvas[(py * canvas_width + px) * 4..][..3];
                for channel in pixel {
                    *channel = to_byte(f32::from(*channel) * (1.0 - amount));
                }
            }
        }
    }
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

    #[test]
    fn glyph_gamma_brightens_white_edges() {
        let white = glyph_gamma([1.0; 3]);
        assert_eq!((white[0], white[255]), (0, 255));
        // (128/255)^(1/1.8)
        assert_eq!(white[128], 174);
        assert!(white.windows(2).all(|pair| pair[0] <= pair[1]));
        let tinted = glyph_gamma([0.62, 0.56, 0.67]);
        assert_eq!((tinted[0], tinted[255]), (0, 255));
        assert!(tinted[128] > 128 && tinted[128] < white[128]);
    }
}

//! Looping GIFs of RGBA frames. A frame after the first draws only the pixels that moved further than a threshold from
//! their value when last drawn, quantized to a palette of their own; the rest stays transparent over the frames before
//! (GIF's "keep" disposal, imagequant's background remapping).

use std::borrow::Cow;
use std::fmt;
use std::io::Write;

use imagequant::RGBA;

#[derive(Debug)]
pub enum Error {
    Size(&'static str),
    Quantize(imagequant::Error),
    Encode(gif::EncodingError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Size(what) => write!(f, "GIF: {what}"),
            Error::Quantize(error) => write!(f, "GIF palette: {error}"),
            Error::Encode(error) => write!(f, "GIF: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<imagequant::Error> for Error {
    fn from(error: imagequant::Error) -> Self {
        Error::Quantize(error)
    }
}

impl From<gif::EncodingError> for Error {
    fn from(error: gif::EncodingError) -> Self {
        Error::Encode(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// imagequant's target quality, 0 to 100.
    pub quality: u8,
    /// imagequant's speed, 1 (best) to 10 (fastest).
    pub speed: i32,
    /// Floyd-Steinberg dithering, 0 to 1.
    pub dithering: f32,
    /// A pixel is drawn again once a channel moved further than this from its value when last drawn.
    pub threshold: u8,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            quality: 90,
            speed: 8,
            dithering: 0.75,
            threshold: 3,
        }
    }
}

/// The delay after frame `index` at `fps` frames per second, in hundredths of a second: whole hundredths that keep each
/// frame within half of one from its time.
pub fn delay(index: u64, fps: f64) -> u16 {
    let hundredths_at = |frame: u64| (frame as f64 * 100.0 / fps).round() as u64;
    (hundredths_at(index + 1) - hundredths_at(index)).min(u16::MAX as u64) as u16
}

const OPAQUE_BLACK: RGBA = RGBA::new(0, 0, 0, 255);
const CLEAR: RGBA = RGBA::new(0, 0, 0, 0);

/// Inclusive.
#[derive(Clone, Copy)]
struct Bounds {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Bounds {
    fn width(&self) -> usize {
        self.right - self.left + 1
    }

    fn height(&self) -> usize {
        self.bottom - self.top + 1
    }

    fn pixels(&self) -> usize {
        self.width() * self.height()
    }

    fn frame_index(&self, k: usize, frame_width: usize) -> usize {
        (self.top + k / self.width()) * frame_width + self.left + k % self.width()
    }
}

pub struct GifWriter<W: Write> {
    encoder: gif::Encoder<W>,
    attributes: imagequant::Attributes,
    dithering: f32,
    threshold: u8,
    width: usize,
    height: usize,
    /// What the file shows after the frames written.
    shown: Vec<RGBA>,
    /// Each pixel's value when it was last drawn.
    drawn: Vec<RGBA>,
    changed: Vec<bool>,
    /// The last frame, held while the next ones change nothing (their delays are its own).
    pending: Option<gif::Frame<'static>>,
    frames: u64,
}

impl<W: Write> GifWriter<W> {
    pub fn new(out: W, width: u16, height: u16, options: &Options) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::Size("an empty frame"));
        }
        let mut attributes = imagequant::new();
        attributes.set_quality(0, options.quality)?;
        attributes.set_speed(options.speed)?;
        let mut encoder = gif::Encoder::new(out, width, height, &[])?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        let pixels = width as usize * height as usize;
        Ok(GifWriter {
            encoder,
            attributes,
            dithering: options.dithering,
            threshold: options.threshold,
            width: width as usize,
            height: height as usize,
            shown: vec![OPAQUE_BLACK; pixels],
            drawn: vec![OPAQUE_BLACK; pixels],
            changed: vec![true; pixels],
            pending: None,
            frames: 0,
        })
    }

    /// `rgba`: the frame's pixels row by row, alpha ignored; `delay` in hundredths of a second.
    pub fn frame(&mut self, rgba: &[u8], delay: u16) -> Result<()> {
        if rgba.len() != self.width * self.height * 4 {
            return Err(Error::Size("a frame of another size"));
        }
        let input: Vec<RGBA> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[r, g, b, _]| RGBA::new(*r, *g, *b, 255))
            .collect();
        let first = self.frames == 0;
        self.frames += 1;
        let Some(bounds) = self.mark_changed(&input, first) else {
            if let Some(frame) = &mut self.pending {
                frame.delay = frame.delay.saturating_add(delay);
            }
            return Ok(());
        };
        let (palette, indices) = self.quantize(&input, bounds, first)?;
        let transparent = palette
            .iter()
            .enumerate()
            .filter(|(_, color)| color.a < 128)
            .min_by_key(|(_, color)| color.a)
            .map(|(index, _)| index as u8);
        self.remember(&input, bounds, &palette, &indices, transparent);
        let frame = gif::Frame {
            delay,
            dispose: gif::DisposalMethod::Keep,
            transparent,
            left: bounds.left as u16,
            top: bounds.top as u16,
            width: bounds.width() as u16,
            height: bounds.height() as u16,
            palette: Some(
                palette
                    .iter()
                    .flat_map(|color| [color.r, color.g, color.b])
                    .collect(),
            ),
            buffer: Cow::Owned(indices),
            ..Default::default()
        };
        if let Some(previous) = self.pending.replace(frame) {
            self.encoder.write_frame(&previous)?;
        }
        Ok(())
    }

    fn mark_changed(&mut self, input: &[RGBA], first: bool) -> Option<Bounds> {
        let mut bounds: Option<Bounds> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                let i = y * self.width + x;
                let (new, old) = (input[i], self.drawn[i]);
                let changed = first
                    || new.r.abs_diff(old.r) > self.threshold
                    || new.g.abs_diff(old.g) > self.threshold
                    || new.b.abs_diff(old.b) > self.threshold;
                self.changed[i] = changed;
                if changed {
                    bounds = Some(bounds.map_or(
                        Bounds {
                            left: x,
                            top: y,
                            right: x,
                            bottom: y,
                        },
                        |b| Bounds {
                            left: b.left.min(x),
                            top: b.top,
                            right: b.right.max(x),
                            bottom: y,
                        },
                    ));
                }
            }
        }
        bounds
    }

    fn quantize(
        &mut self,
        input: &[RGBA],
        bounds: Bounds,
        first: bool,
    ) -> Result<(Vec<RGBA>, Vec<u8>)> {
        let (width, height) = (bounds.width(), bounds.height());
        let pixels: Vec<RGBA> = (0..bounds.pixels())
            .map(|k| {
                let i = bounds.frame_index(k, self.width);
                if self.changed[i] {
                    input[i]
                } else {
                    CLEAR
                }
            })
            .collect();
        let mut image = self.attributes.new_image(pixels, width, height, 0.0)?;
        if !first {
            let background: Vec<RGBA> = (0..bounds.pixels())
                .map(|k| self.shown[bounds.frame_index(k, self.width)])
                .collect();
            image.set_background(self.attributes.new_image(background, width, height, 0.0)?)?;
        }
        let mut result = self.attributes.quantize(&mut image)?;
        result.set_dithering_level(self.dithering)?;
        Ok(result.remapped(&mut image)?)
    }

    fn remember(
        &mut self,
        input: &[RGBA],
        bounds: Bounds,
        palette: &[RGBA],
        indices: &[u8],
        transparent: Option<u8>,
    ) {
        for (k, &index) in indices.iter().enumerate() {
            let i = bounds.frame_index(k, self.width);
            if Some(index) != transparent {
                let color = palette[index as usize];
                self.shown[i] = RGBA::new(color.r, color.g, color.b, 255);
            }
            if self.changed[i] {
                self.drawn[i] = input[i];
            }
        }
    }

    /// The output so far (the last frame is still held).
    pub fn output(&self) -> &W {
        self.encoder.get_ref()
    }

    pub fn finish(mut self) -> Result<W> {
        if let Some(frame) = self.pending.take() {
            self.encoder.write_frame(&frame)?;
        }
        Ok(self.encoder.into_inner()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 64;
    const H: usize = 48;

    /// A gradient with a square moving over it.
    fn frame(k: usize) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(W * H * 4);
        for y in 0..H {
            for x in 0..W {
                let inside = (k * 4..k * 4 + 10).contains(&x) && (10..20).contains(&y);
                rgba.extend(if inside {
                    [250, 40, 30, 255]
                } else {
                    [(x * 4) as u8, (y * 5) as u8, 128, 255]
                });
            }
        }
        rgba
    }

    /// The frames as shown, with each frame's delay.
    fn decode(bytes: &[u8]) -> Vec<(Vec<u8>, u16)> {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes).expect("a GIF");
        let mut canvas = vec![0u8; W * H * 4];
        let mut shown = Vec::new();
        while let Some(frame) = decoder.read_next_frame().expect("a frame") {
            let (left, top) = (frame.left as usize, frame.top as usize);
            for y in 0..frame.height as usize {
                for x in 0..frame.width as usize {
                    let p = &frame.buffer[(y * frame.width as usize + x) * 4..][..4];
                    if p[3] != 0 {
                        let i = ((top + y) * W + left + x) * 4;
                        canvas[i..i + 4].copy_from_slice(p);
                    }
                }
            }
            shown.push((canvas.clone(), frame.delay));
        }
        shown
    }

    fn worst(a: &[u8], b: &[u8]) -> u8 {
        a.iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn draws_what_changed_over_the_frames_before() {
        let mut writer =
            GifWriter::new(Vec::new(), W as u16, H as u16, &Options::default()).unwrap();
        for k in 0..6 {
            writer.frame(&frame(k), 4).unwrap();
        }
        let bytes = writer.finish().unwrap();
        let shown = decode(&bytes);
        assert_eq!(shown.len(), 6);
        // imagequant stops at its quality target, and dithers; a square left behind would be ~200 off
        for (k, (rgba, delay)) in shown.iter().enumerate() {
            assert_eq!(*delay, 4);
            assert!(
                worst(rgba, &frame(k)) <= 40,
                "frame {k}: {}",
                worst(rgba, &frame(k))
            );
        }
    }

    #[test]
    fn frames_that_change_nothing_lengthen_the_one_before() {
        let mut writer =
            GifWriter::new(Vec::new(), W as u16, H as u16, &Options::default()).unwrap();
        for (k, delay) in [(0, 3), (0, 4), (0, 3), (1, 4)] {
            writer.frame(&frame(k), delay).unwrap();
        }
        let shown = decode(&writer.finish().unwrap());
        assert_eq!(shown.iter().map(|s| s.1).collect::<Vec<_>>(), [10, 4]);
    }

    #[test]
    fn rejects_a_frame_of_another_size() {
        let mut writer = GifWriter::new(Vec::new(), 4, 4, &Options::default()).unwrap();
        assert!(writer.frame(&[0; 12], 4).is_err());
    }

    #[test]
    fn delays_add_up_to_the_frame_times() {
        let thirty: Vec<u16> = (0..6).map(|k| delay(k, 30.0)).collect();
        assert_eq!(thirty, [3, 4, 3, 3, 4, 3]);
        assert_eq!((0..15).map(|k| delay(k, 15.0) as u32).sum::<u32>(), 100);
        assert_eq!(delay(7, 25.0), 4);
    }
}

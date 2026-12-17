//! Looping animated WebPs of RGBA frames, written as they come: each frame a lossy VP8 key frame of the whole canvas
//! (oxideav-webp) in an ANMF chunk of its own (RFC 9649 §2.7). The RIFF header's size is written last.

use std::fmt;
use std::io::{self, Seek, SeekFrom, Write};

use oxideav_webp::{EncodeOptions, WebpError};

#[derive(Debug)]
pub enum Error {
    Frame(&'static str),
    Encode(WebpError),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Frame(what) => write!(f, "WebP: {what}"),
            Error::Encode(error) => write!(f, "WebP: {error}"),
            Error::Io(error) => write!(f, "WebP: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<WebpError> for Error {
    fn from(error: WebpError) -> Self {
        Error::Encode(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// VP8's quality, 0 to 100.
    pub quality: f32,
    /// The encoder's effort, 0 (fastest) to 6 (smallest).
    pub method: u8,
    /// The encoder's threads: 1 runs on the calling thread, 0 as many as the system has.
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            quality: 85.0,
            method: 4,
            threads: 1,
        }
    }
}

/// VP8's sides are 14-bit.
pub const MAX_SIDE: u32 = (1 << 14) - 1;
/// A frame's duration is 24-bit.
const MAX_DURATION: u32 = (1 << 24) - 1;
/// RIFF, VP8X and ANIM.
const HEADER_BYTES: u64 = 12 + 18 + 14;

/// The duration of frame `index` at `fps` frames per second, in milliseconds: whole milliseconds that keep each frame
/// within half of one from its time.
pub fn delay(index: u64, fps: f64) -> u32 {
    let ms_at = |frame: u64| (frame as f64 * 1000.0 / fps).round() as u64;
    (ms_at(index + 1) - ms_at(index)).min(MAX_DURATION as u64) as u32
}

fn u24(value: u32) -> [u8; 3] {
    let [a, b, c, _] = value.to_le_bytes();
    [a, b, c]
}

/// The `VP8 ` chunk, its header and padding with it, of a still lossy WebP.
fn vp8_chunk(file: &[u8]) -> Option<&[u8]> {
    let mut at = 12;
    while at + 8 <= file.len() {
        let length = u32::from_le_bytes(file[at + 4..at + 8].try_into().ok()?) as usize;
        let end = at + 8 + length + (length & 1);
        if &file[at..at + 4] == b"VP8 " {
            return file.get(at..end);
        }
        at = end;
    }
    None
}

pub struct WebpWriter<W: Write + Seek> {
    out: W,
    options: EncodeOptions,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    /// Where the file starts in `out`, and its bytes so far.
    start: u64,
    written: u64,
}

impl<W: Write + Seek> WebpWriter<W> {
    pub fn new(mut out: W, width: u32, height: u32, options: &Options) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::Frame("an empty frame"));
        }
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(Error::Frame("a side over 16383"));
        }
        let start = out.stream_position()?;
        let mut header = Vec::with_capacity(HEADER_BYTES as usize);
        header.extend(b"RIFF\0\0\0\0WEBP");
        // the animation flag
        header.extend(b"VP8X\x0a\0\0\0\x02\0\0\0");
        header.extend(u24(width - 1));
        header.extend(u24(height - 1));
        // a clear background, looping forever
        header.extend(b"ANIM\x06\0\0\0\0\0\0\0\0\0");
        out.write_all(&header)?;
        Ok(WebpWriter {
            out,
            options: EncodeOptions::new()
                .with_quality(options.quality)
                .with_method(options.method)
                .with_threads(options.threads),
            width,
            height,
            rgb: vec![0; width as usize * height as usize * 3],
            start,
            written: HEADER_BYTES,
        })
    }

    /// `rgba`: the frame's pixels row by row, alpha ignored; `duration` in milliseconds.
    pub fn frame(&mut self, rgba: &[u8], duration: u32) -> Result<()> {
        if rgba.len() != self.rgb.len() / 3 * 4 {
            return Err(Error::Frame("a frame of another size"));
        }
        for (rgb, [r, g, b, _]) in self
            .rgb
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            *rgb = [*r, *g, *b];
        }
        let file = oxideav_webp::encode_rgb8(self.width, self.height, &self.rgb, &self.options)?;
        let vp8 = vp8_chunk(&file).ok_or(Error::Frame("the encoder wrote no VP8 chunk"))?;
        let mut header = Vec::with_capacity(24);
        header.extend(b"ANMF");
        header.extend((16 + vp8.len() as u32).to_le_bytes());
        // at the canvas's origin, all of it
        header.extend([0; 6]);
        header.extend(u24(self.width - 1));
        header.extend(u24(self.height - 1));
        header.extend(u24(duration.min(MAX_DURATION)));
        // not blended over the frame before, not disposed of
        header.push(0b10);
        self.out.write_all(&header)?;
        self.out.write_all(vp8)?;
        self.written += (header.len() + vp8.len()) as u64;
        Ok(())
    }

    /// The output so far (the RIFF header's size is still 0).
    pub fn output(&self) -> &W {
        &self.out
    }

    pub fn finish(mut self) -> Result<W> {
        if self.written == HEADER_BYTES {
            return Err(Error::Frame("no frames"));
        }
        let riff = u32::try_from(self.written - 8).map_err(|_| Error::Frame("over 4 GB"))?;
        self.out.seek(SeekFrom::Start(self.start + 4))?;
        self.out.write_all(&riff.to_le_bytes())?;
        self.out.seek(SeekFrom::Start(self.start + self.written))?;
        self.out.flush()?;
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::Duration;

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

    fn mean_error(a: &[u8], b: &[u8]) -> f64 {
        let (sum, count) = a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .flat_map(|(p, q)| (0..3).map(move |c| p[c].abs_diff(q[c]) as u64))
            .fold((0, 0), |(s, n), d| (s + d, n + 1));
        sum as f64 / count as f64
    }

    #[test]
    fn writes_each_frame_whole_with_its_duration() {
        let mut writer = WebpWriter::new(
            Cursor::new(Vec::new()),
            W as u32,
            H as u32,
            &Options::default(),
        )
        .unwrap();
        let durations = [33, 34, 33, 40];
        for (k, duration) in durations.into_iter().enumerate() {
            writer.frame(&frame(k), duration).unwrap();
        }
        let bytes = writer.finish().unwrap().into_inner();
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize,
            bytes.len() - 8
        );
        assert_eq!(
            oxideav_webp::animation_params(&bytes).unwrap(),
            Some((0, [0, 0, 0, 0]))
        );
        let frames = oxideav_webp::decode_all(&bytes).unwrap();
        assert_eq!(frames.len(), durations.len());
        for (k, (shown, duration)) in frames.iter().zip(durations).enumerate() {
            assert_eq!(
                (shown.image.width, shown.image.height),
                (W as u32, H as u32)
            );
            assert_eq!(shown.delay, Some(Duration::from_millis(duration as u64)));
            let error = mean_error(&shown.image.to_rgba8(), &frame(k));
            assert!(error < 4.0, "frame {k}: {error}");
            // the square left behind by the frame before would be ~5 off on average
            if k > 0 {
                assert!(mean_error(&shown.image.to_rgba8(), &frame(k - 1)) > error);
            }
        }
    }

    #[test]
    fn starts_where_the_output_stands() {
        let mut out = Cursor::new(b"before".to_vec());
        out.set_position(6);
        let mut writer = WebpWriter::new(out, W as u32, H as u32, &Options::default()).unwrap();
        writer.frame(&frame(0), 40).unwrap();
        let bytes = writer.finish().unwrap().into_inner();
        assert_eq!(&bytes[..6], b"before");
        assert_eq!(oxideav_webp::decode_all(&bytes[6..]).unwrap().len(), 1);
    }

    #[test]
    fn rejects_what_webp_cannot_hold() {
        let new = |w, h| WebpWriter::new(Cursor::new(Vec::new()), w, h, &Options::default());
        assert!(new(0, 4).is_err());
        assert!(new(MAX_SIDE + 1, 4).is_err());
        let mut writer = new(4, 4).unwrap();
        assert!(writer.frame(&[0; 12], 40).is_err());
        assert!(new(4, 4).unwrap().finish().is_err());
    }

    #[test]
    fn delays_add_up_to_the_frame_times() {
        let thirty: Vec<u32> = (0..6).map(|k| delay(k, 30.0)).collect();
        assert_eq!(thirty, [33, 34, 33, 33, 34, 33]);
        assert_eq!((0..15).map(|k| delay(k, 15.0)).sum::<u32>(), 1000);
        assert_eq!(delay(7, 25.0), 40);
    }
}

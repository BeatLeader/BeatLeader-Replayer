//! The audio outputs: the default device through cpal (WASAPI shared mode on Windows), or a null device (`--audio null`)
//! that renders on a thread paced by the clock, as the device would, and opens nothing. Either can record the mix
//! (before the master gain) to a WAV file (`--mix-out`).

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::mixer::Mixer;

/// 32-bit float stereo WAV, written as it records (the sizes patched at the end).
pub struct WavWriter {
    file: std::io::BufWriter<std::fs::File>,
    path: PathBuf,
    frames: u64,
    rate: u32,
}

impl WavWriter {
    pub fn create(path: PathBuf, rate: u32) -> std::io::Result<WavWriter> {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path)?);
        file.write_all(&Self::header(rate, 0))?;
        Ok(WavWriter {
            file,
            path,
            frames: 0,
            rate,
        })
    }

    fn header(rate: u32, frames: u64) -> Vec<u8> {
        let data = (frames * 8).min(u32::MAX as u64 - 64) as u32;
        let mut h = Vec::with_capacity(58);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(50 + data).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&18u32.to_le_bytes());
        h.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&(rate * 8).to_le_bytes());
        h.extend_from_slice(&8u16.to_le_bytes());
        h.extend_from_slice(&32u16.to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(b"fact");
        h.extend_from_slice(&4u32.to_le_bytes());
        h.extend_from_slice(&(frames as u32).to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&data.to_le_bytes());
        h
    }

    pub fn write(&mut self, stereo: &[f32]) {
        for s in stereo {
            let _ = self.file.write_all(&s.to_le_bytes());
        }
        self.frames += (stereo.len() / 2) as u64;
    }

    pub fn finish(mut self) -> std::io::Result<PathBuf> {
        use std::io::Seek;
        self.file.flush()?;
        let mut f = self.file.into_inner().map_err(|e| e.into_error())?;
        f.seek(std::io::SeekFrom::Start(0))?;
        f.write_all(&Self::header(self.rate, self.frames))?;
        Ok(self.path)
    }
}

pub enum Output {
    Null {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<Option<WavWriter>>>,
    },
    Device {
        stream: cpal::Stream,
        wav: Arc<Mutex<Option<WavWriter>>>,
    },
}

/// The null device's rate: the usual WASAPI mix rate.
pub const NULL_RATE: u32 = 48000;
/// The null device's buffer (10 ms, WASAPI shared mode's period).
const NULL_FRAMES: usize = 480;

/// The null device: renders NULL_FRAMES every 10 ms of the app's clock, the first frame playing at its render time.
pub fn null(mut mixer: Mixer, epoch: Instant, wav: Option<WavWriter>) -> Output {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("audio (null)".into())
        .spawn(move || {
            let mut wav = wav;
            let mut out = vec![0f32; NULL_FRAMES * 2];
            let mut tap = Vec::with_capacity(NULL_FRAMES * 2);
            let period = Duration::from_secs_f64(NULL_FRAMES as f64 / NULL_RATE as f64);
            let mut next = Instant::now();
            while !flag.load(Ordering::Relaxed) {
                let playback = next.duration_since(epoch).as_secs_f64();
                tap.clear();
                mixer.render(&mut out, 2, playback, wav.as_ref().map(|_| &mut tap));
                if let Some(w) = &mut wav {
                    w.write(&tap);
                }
                next += period;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else if now - next > Duration::from_millis(200) {
                    // after a machine stall the clock does not catch up in a burst
                    next = now;
                }
            }
            wav
        })
        .expect("the audio thread");
    Output::Null {
        stop,
        thread: Some(thread),
    }
}

/// The default output device, its rate and channels.
pub fn device(
    make: impl FnOnce(f64) -> Mixer,
    epoch: Instant,
    wav_path: Option<PathBuf>,
) -> Result<(Output, u32, u16), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("no audio output device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    // WASAPI shared mode mixes in f32
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!(
            "the output device mixes {:?}, not f32",
            supported.sample_format()
        ));
    }
    let rate = supported.sample_rate() as u32;
    let channels = supported.channels() as u16;
    let config: cpal::StreamConfig = supported.into();
    let mut mixer = make(rate as f64);
    let wav = Arc::new(Mutex::new(match wav_path {
        Some(p) => Some(WavWriter::create(p, rate).map_err(|e| e.to_string())?),
        None => None,
    }));
    let tap_wav = wav.clone();
    let mut tap = Vec::with_capacity(1 << 16);
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let ts = info.timestamp();
                // the playback instant's lead over the callback, moved onto the app's clock
                let ahead = ts
                    .playback
                    .saturating_duration_since(ts.callback)
                    .as_secs_f64();
                let playback = Instant::now().duration_since(epoch).as_secs_f64() + ahead;
                tap.clear();
                let recording = tap_wav.try_lock().map(|w| w.is_some()).unwrap_or(false);
                mixer.render(
                    data,
                    channels as usize,
                    playback,
                    recording.then_some(&mut tap),
                );
                if recording {
                    if let Ok(mut w) = tap_wav.try_lock() {
                        if let Some(w) = w.as_mut() {
                            w.write(&tap);
                        }
                    }
                }
            },
            |e: cpal::Error| eprintln!("audio output: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Output::Device { stream, wav }, rate, channels))
}

impl Output {
    /// Stops the output; returns the recording's file.
    pub fn finish(self) -> Option<PathBuf> {
        match self {
            Output::Null { stop, mut thread } => {
                stop.store(true, Ordering::Relaxed);
                let wav = thread.take()?.join().ok()??;
                wav.finish().ok()
            }
            Output::Device { stream, wav } => {
                drop(stream);
                let w = wav.lock().ok()?.take()?;
                w.finish().ok()
            }
        }
    }
}

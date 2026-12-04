use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::Output;
use crate::audio::mixer::Mixer;
use crate::audio::wav::WavWriter;

/// The device's own buffer, but PulseAudio's default is the server's (about 2 s of mix ahead of the speakers, so a pause
/// or seek would be heard 2 s late): 20 ms periods there, which cpal double-buffers to a 40 ms latency target.
fn buffer_size(host: &cpal::Host, rate: u32) -> cpal::BufferSize {
    #[cfg(target_os = "linux")]
    if host.id() == cpal::HostId::PulseAudio {
        return cpal::BufferSize::Fixed((rate / 50).max(1));
    }
    let _ = (host, rate);
    cpal::BufferSize::Default
}

/// The default output device, its rate and channels; `make_mixer` gets the device's rate.
pub(in crate::audio) fn open_device(
    make_mixer: impl FnOnce(f64) -> Mixer,
    epoch: Instant,
    recording_path: Option<PathBuf>,
) -> Result<(Output, u32, u16), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("no audio output device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = supported.sample_rate();
    let channels = supported.channels();
    // The mixer renders f32. WASAPI shared mode mixes in f32; a PulseAudio sink reports its hardware format (s32le,
    // s16le) but converts any stream, so f32 at the device's own rate and channels is asked for wherever it is offered.
    if supported.sample_format() != cpal::SampleFormat::F32 {
        let offers_f32 = device
            .supported_output_configs()
            .map_err(|e| e.to_string())?
            .any(|range| {
                range.sample_format() == cpal::SampleFormat::F32
                    && range.channels() == channels
                    && (range.min_sample_rate()..=range.max_sample_rate()).contains(&rate)
            });
        if !offers_f32 {
            return Err(format!(
                "the output device mixes {:?}, not f32",
                supported.sample_format()
            ));
        }
    }
    let config = cpal::StreamConfig {
        channels,
        sample_rate: rate,
        buffer_size: buffer_size(&host, rate),
    };
    let rate = rate as u32;
    let channels = channels as u16;
    let mut mixer = make_mixer(rate as f64);
    let recording = Arc::new(Mutex::new(match recording_path {
        Some(path) => Some(WavWriter::create(path, rate).map_err(|e| e.to_string())?),
        None => None,
    }));
    let callback_recording = recording.clone();
    let mut tap = Vec::with_capacity(1 << 16);
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let timestamp = info.timestamp();
                // the playback instant's lead over the callback, moved onto the app's clock
                let ahead = timestamp
                    .playback
                    .saturating_duration_since(timestamp.callback)
                    .as_secs_f64();
                let playback = Instant::now().duration_since(epoch).as_secs_f64() + ahead;
                tap.clear();
                let is_recording = callback_recording
                    .try_lock()
                    .map(|w| w.is_some())
                    .unwrap_or(false);
                mixer.render(
                    data,
                    channels as usize,
                    playback,
                    is_recording.then_some(&mut tap),
                );
                if is_recording {
                    if let Ok(mut writer) = callback_recording.try_lock() {
                        if let Some(writer) = writer.as_mut() {
                            writer.write(&tap);
                        }
                    }
                }
            },
            |e: cpal::Error| eprintln!("audio output: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Output::Device { stream, recording }, rate, channels))
}

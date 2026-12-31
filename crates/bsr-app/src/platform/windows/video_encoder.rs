use bsr_video::platform::windows::HardwareDevice;
use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::{
    eAVEncAV1VProfile_Main_420_8, eAVEncCommonRateControlMode_UnconstrainedVBR,
    eAVEncH264VProfile_High, eAVEncH265VProfile_Main_420_8, CODECAPI_AVEncCommonMeanBitRate,
    CODECAPI_AVEncCommonQualityVsSpeed, CODECAPI_AVEncCommonRateControlMode, IMFAttributes,
    IMFMediaType, IMFSinkWriter, IMFTransform, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFNominalRange_16_235,
    MFShutdown, MFStartup, MFT_ENUM_HARDWARE_URL_Attribute, MFTranscodeContainerType_MPEG4,
    MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoTransFunc_709,
    MFVideoTransferMatrix_BT709, MFSTARTUP_NOSOCKET, MF_MT_ALL_SAMPLES_INDEPENDENT,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_D3D_MANAGER,
    MF_TRANSCODE_CONTAINERTYPE, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use crate::platform::EncoderSpec;
use crate::render::{CodecSupport, VideoCodec};

pub(crate) const NO_VIDEO_ENCODER: Option<&str> = None;

pub(crate) fn no_codecs_found() -> &'static str {
    "Media Foundation encodes no video here: Windows N editions need the Media Feature Pack."
}

const TICKS_PER_SECOND: f64 = 1e7;
/// The AAC encoder's highest rate: 192 kbps.
const AAC_BYTES_PER_SECOND: u32 = 24000;
const QUALITY_OVER_SPEED: u32 = 70;
const PROBE_SIZE: (u32, u32) = (1920, 1080);
const PROBE_FPS: u32 = 60;
const PROBE_BITRATE: u32 = 8_000_000;

/// H.264, HEVC or AV1 + AAC into an MP4 through Media Foundation's sink writer: the GPU's encoder where it takes the
/// stream, else a software one. Lives on the thread that made it.
pub(crate) struct VideoEncoder {
    writer: IMFSinkWriter,
    video: u32,
    audio: u32,
    frame_ticks: f64,
    audio_rate: f64,
    channels: u32,
    pub(crate) hardware: bool,
    _device: Option<HardwareDevice>,
}

/// MFSetAttributeSize / MFSetAttributeRatio (inline in mfapi.h).
fn packed(high: u32, low: u32) -> u64 {
    ((high as u64) << 32) | low as u64
}

fn com<T>(result: windows::core::Result<T>, what: &str) -> Result<T, String> {
    result.map_err(|e| format!("{what}: {e}"))
}

impl VideoEncoder {
    pub(crate) fn create(spec: &EncoderSpec) -> Result<VideoEncoder, String> {
        // SAFETY: COM and Media Foundation for this thread, shut down by finish or discard
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                CoUninitialize();
                return Err(format!("Media Foundation: {e}"));
            }
        }
        let _ = std::fs::remove_file(&spec.path);
        // SAFETY: COM and Media Foundation started above
        let hardware = unsafe { HardwareDevice::new() }
            .ok()
            .and_then(|device| unsafe { Self::open(spec, Some(device)) }.ok());
        match hardware {
            Some(encoder) => Ok(encoder),
            None => {
                let _ = std::fs::remove_file(&spec.path);
                // SAFETY: as above
                unsafe { Self::open(spec, None) }.inspect_err(|_| Self::shutdown())
            }
        }
    }

    /// # Safety
    /// COM and Media Foundation are started on this thread.
    unsafe fn open(
        spec: &EncoderSpec,
        device: Option<HardwareDevice>,
    ) -> Result<VideoEncoder, String> {
        // SAFETY: Media Foundation calls with objects made here
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            com(MFCreateAttributes(&mut attributes, 3), "attributes")?;
            let attributes = attributes.ok_or("attributes")?;
            com(
                attributes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4),
                "container",
            )?;
            if let Some(device) = &device {
                com(
                    attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1),
                    "hardware",
                )?;
                com(
                    attributes.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &device.manager),
                    "device",
                )?;
            }
            let writer = com(
                MFCreateSinkWriterFromURL(&HSTRING::from(spec.path.as_os_str()), None, &attributes),
                "the output file",
            )?;
            let codec = spec.codec.label();
            let video = com(writer.AddStream(&video_type(spec, true)?), codec)?;
            com(
                writer.SetInputMediaType(
                    video,
                    &video_type(spec, false)?,
                    &encoding_parameters(spec.bitrate)?,
                ),
                &format!("the {codec} encoder"),
            )?;
            let audio = com(writer.AddStream(&audio_type(spec, true)?), "AAC")?;
            com(
                writer.SetInputMediaType(audio, &audio_type(spec, false)?, None),
                "the AAC encoder",
            )?;
            com(writer.BeginWriting(), "writing")?;
            let hardware = device.is_some() && on_hardware(&writer, video).unwrap_or(true);
            Ok(VideoEncoder {
                writer,
                video,
                audio,
                frame_ticks: TICKS_PER_SECOND / spec.fps as f64,
                audio_rate: spec.audio_rate as f64,
                channels: spec.channels,
                hardware,
                _device: device,
            })
        }
    }

    /// Frame `index` as NV12 (the luma rows, then the interleaved chroma rows).
    pub(crate) fn video(&mut self, nv12: &[u8], index: u64) -> Result<(), String> {
        let start = (index as f64 * self.frame_ticks).round() as i64;
        let end = ((index + 1) as f64 * self.frame_ticks).round() as i64;
        self.write(self.video, nv12, start, end - start)
    }

    /// Interleaved 16-bit samples starting at sample frame `first`.
    pub(crate) fn audio(&mut self, pcm: &[i16], first: u64) -> Result<(), String> {
        if pcm.is_empty() {
            return Ok(());
        }
        let frames = (pcm.len() / self.channels as usize) as u64;
        let at = |frame: u64| (frame as f64 * TICKS_PER_SECOND / self.audio_rate).round() as i64;
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.write(
            self.audio,
            &bytes,
            at(first),
            at(first + frames) - at(first),
        )
    }

    fn write(
        &mut self,
        stream: u32,
        bytes: &[u8],
        start: i64,
        duration: i64,
    ) -> Result<(), String> {
        // SAFETY: a sample of our own bytes, written on the writer's thread
        unsafe {
            let buffer = com(MFCreateMemoryBuffer(bytes.len() as u32), "a buffer")?;
            let mut data = std::ptr::null_mut();
            com(buffer.Lock(&mut data, None, None), "a buffer")?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
            com(buffer.Unlock(), "a buffer")?;
            com(buffer.SetCurrentLength(bytes.len() as u32), "a buffer")?;
            let sample = com(MFCreateSample(), "a sample")?;
            com(sample.AddBuffer(&buffer), "a sample")?;
            com(sample.SetSampleTime(start), "a sample")?;
            com(sample.SetSampleDuration(duration), "a sample")?;
            com(self.writer.WriteSample(stream, &sample), "encoding")
        }
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        // SAFETY: the writer's own thread
        let result = com(unsafe { self.writer.Finalize() }, "finishing the file");
        self.discard();
        result
    }

    /// Ends without finalizing: the file is left incomplete.
    pub(crate) fn discard(self) {
        drop(self.writer);
        drop(self._device);
        Self::shutdown();
    }

    fn shutdown() {
        // SAFETY: the startup calls' counterparts on the same thread
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

/// The writer's encoder of `stream` is a hardware MFT (which has a hardware URL): the device lets a software one in
/// where there is no other.
///
/// # Safety
/// The writer's own thread.
unsafe fn on_hardware(writer: &IMFSinkWriter, stream: u32) -> Option<bool> {
    // SAFETY: an interface pointer the writer hands over, owned from here
    unsafe {
        let mut raw = std::ptr::null_mut();
        writer
            .GetServiceForStream(stream, &GUID::zeroed(), &IMFTransform::IID, &mut raw)
            .ok()?;
        let transform = IMFTransform::from_raw(raw);
        let attributes = transform.GetAttributes().ok()?;
        Some(
            attributes
                .GetStringLength(&MFT_ENUM_HARDWARE_URL_Attribute)
                .is_ok(),
        )
    }
}

/// Each codec whose encoder opens as a render's does (a 1080p60 MP4 in temp, removed after).
pub(crate) fn probe_video_codecs() -> Vec<CodecSupport> {
    let folder = std::env::temp_dir();
    VideoCodec::ALL
        .into_iter()
        .filter_map(|codec| {
            let path = folder.join(format!(
                "bsr-codec-probe-{}-{}.mp4",
                std::process::id(),
                codec.id()
            ));
            let spec = EncoderSpec {
                path: path.clone(),
                width: PROBE_SIZE.0,
                height: PROBE_SIZE.1,
                fps: PROBE_FPS,
                bitrate: PROBE_BITRATE,
                codec,
                audio_rate: 48_000,
                channels: 2,
            };
            let opened = VideoEncoder::create(&spec).map(|encoder| {
                let hardware = encoder.hardware;
                encoder.discard();
                hardware
            });
            let _ = std::fs::remove_file(&path);
            opened.ok().map(|hardware| CodecSupport { codec, hardware })
        })
        .collect()
}

/// `encoded`: the file's video, else the NV12 frames it takes.
fn video_type(spec: &EncoderSpec, encoded: bool) -> Result<IMFMediaType, String> {
    // SAFETY: attributes of a media type made here
    unsafe {
        let t = com(MFCreateMediaType(), "a media type")?;
        let set = |result: windows::core::Result<()>| com(result, "the video type");
        set(t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video))?;
        set(t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32))?;
        set(t.SetUINT64(&MF_MT_FRAME_SIZE, packed(spec.width, spec.height)))?;
        set(t.SetUINT64(&MF_MT_FRAME_RATE, packed(spec.fps, 1)))?;
        set(t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, packed(1, 1)))?;
        set(t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32))?;
        set(t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32))?;
        set(t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32))?;
        set(t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32))?;
        if encoded {
            let (subtype, profile) = match spec.codec {
                VideoCodec::H264 => (MFVideoFormat_H264, eAVEncH264VProfile_High.0),
                VideoCodec::Hevc => (MFVideoFormat_HEVC, eAVEncH265VProfile_Main_420_8.0),
                VideoCodec::Av1 => (MFVideoFormat_AV1, eAVEncAV1VProfile_Main_420_8.0),
            };
            set(t.SetGUID(&MF_MT_SUBTYPE, &subtype))?;
            set(t.SetUINT32(&MF_MT_AVG_BITRATE, spec.bitrate))?;
            set(t.SetUINT32(&MF_MT_MPEG2_PROFILE, profile as u32))?;
        } else {
            set(t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12))?;
            set(t.SetUINT32(&MF_MT_DEFAULT_STRIDE, spec.width))?;
            set(t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1))?;
        }
        Ok(t)
    }
}

/// `encoded`: the file's AAC, else the 16-bit PCM it takes.
fn audio_type(spec: &EncoderSpec, encoded: bool) -> Result<IMFMediaType, String> {
    // SAFETY: attributes of a media type made here
    unsafe {
        let t = com(MFCreateMediaType(), "a media type")?;
        let set = |result: windows::core::Result<()>| com(result, "the audio type");
        let block = 2 * spec.channels;
        set(t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio))?;
        set(t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16))?;
        set(t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, spec.audio_rate))?;
        set(t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, spec.channels))?;
        if encoded {
            set(t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC))?;
            set(t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND))?;
        } else {
            set(t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM))?;
            set(t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block))?;
            set(t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, block * spec.audio_rate))?;
        }
        Ok(t)
    }
}

/// Variable bitrate around the mean.
fn encoding_parameters(bitrate: u32) -> Result<IMFAttributes, String> {
    // SAFETY: an attribute store made here
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        com(MFCreateAttributes(&mut attributes, 3), "attributes")?;
        let attributes = attributes.ok_or("attributes")?;
        let set = |result: windows::core::Result<()>| com(result, "the encoder's settings");
        set(attributes.SetUINT32(
            &CODECAPI_AVEncCommonRateControlMode,
            eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32,
        ))?;
        set(attributes.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, bitrate))?;
        set(attributes.SetUINT32(&CODECAPI_AVEncCommonQualityVsSpeed, QUALITY_OVER_SPEED))?;
        Ok(attributes)
    }
}

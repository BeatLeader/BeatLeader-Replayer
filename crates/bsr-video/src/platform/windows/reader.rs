use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::Instant;

use windows::core::{Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MFCreateAttributes,
    MFCreateMFByteStreamOnStream, MFCreateMediaType, MFCreateSourceReaderFromByteStream,
    MFCreateSourceReaderFromURL, MFMediaType_Video, MFNominalRange_0_255, MFVideoFormat_RGB32,
    MF_BYTESTREAM_CONTENT_TYPE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_MT_VIDEO_NOMINAL_RANGE, MF_PD_DURATION, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READER_MEDIASOURCE,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;

use super::device::HardwareDevice;
use crate::decode::{landing, next_seek, send_frame, Container, Event, Seek, Timed};
use crate::frame::{Frame, Pool};
use crate::platform::video_frames::{
    copy_rows, first_output, first_row_alpha, take_buffer, thread_pool,
};
use crate::{FORCE_BGRA, STATS};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const TICKS_PER_SECOND: f64 = 1e7;

/// mfapi.h's MFVideoFormat_ABGR32 (D3DFMT_A8B8G8R8: R G B A in memory; Windows 10+), missing from the windows crate.
const MF_VIDEO_FORMAT_ABGR32: GUID = GUID::from_u128(0x00000020_0000_0010_8000_00aa00389b71);

pub(super) enum ReaderSource<'a> {
    File(&'a Path),
    Memory(&'a [u8], Container),
}

pub(crate) struct Reader {
    reader: IMFSourceReader,
    pub(super) width: u32,
    pub(super) height: u32,
    duration: f64,
    pub(super) hardware: bool,
    /// R G B A in memory (ABGR32), else B G R X (RGB32, swapped here).
    pub(super) rgba_out: bool,
    // a whole file's reader keeps its own hardware device alive
    _device: Option<HardwareDevice>,
}

impl Reader {
    /// # Safety
    /// COM and Media Foundation are started on this thread.
    pub(super) unsafe fn open(
        source: &ReaderSource,
        hardware: bool,
    ) -> windows::core::Result<Reader> {
        // SAFETY: the caller's thread state
        unsafe {
            let device = if hardware {
                Some(HardwareDevice::new()?)
            } else {
                None
            };
            let mut reader = Self::open_with(source, device.as_ref())?;
            reader._device = device;
            Ok(reader)
        }
    }

    /// `device` None: software decoding.
    ///
    /// # Safety
    /// COM and Media Foundation are started on this thread.
    pub(super) unsafe fn open_with(
        source: &ReaderSource,
        device: Option<&HardwareDevice>,
    ) -> windows::core::Result<Reader> {
        // SAFETY: Media Foundation calls with objects made here
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 4)?;
            let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
            let hardware = device.is_some();
            if let Some(device) = device {
                attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &device.manager)?;
                attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
                attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            } else {
                attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            }
            let reader = match source {
                ReaderSource::File(path) => {
                    MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attributes)?
                }
                ReaderSource::Memory(bytes, container) => {
                    let stream =
                        SHCreateMemStream(Some(*bytes)).ok_or_else(windows::core::Error::empty)?;
                    let byte_stream = MFCreateMFByteStreamOnStream(&stream)?;
                    let content_type = match container {
                        Container::WebM => "video/webm\0",
                        Container::Mp4 => "video/mp4\0",
                    };
                    if let Ok(stream_attributes) = byte_stream.cast::<IMFAttributes>() {
                        let content_type: Vec<u16> = content_type.encode_utf16().collect();
                        let _ = stream_attributes
                            .SetString(&MF_BYTESTREAM_CONTENT_TYPE, PCWSTR(content_type.as_ptr()));
                    }
                    MFCreateSourceReaderFromByteStream(&byte_stream, &attributes)?
                }
            };
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let output =
                |subtype: &GUID, full_range: bool| -> windows::core::Result<IMFMediaType> {
                    let media_type = MFCreateMediaType()?;
                    media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    media_type.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                    if full_range {
                        media_type
                            .SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255.0 as u32)?;
                    }
                    Ok(media_type)
                };
            let mut rgba_out = false;
            if !FORCE_BGRA.load(Relaxed) {
                // the full 0-255 range, as RGB32 gives by default: the D3D11 video processor's ABGR32 is 16-235
                // without it
                rgba_out = reader
                    .SetCurrentMediaType(VIDEO, None, &output(&MF_VIDEO_FORMAT_ABGR32, true)?)
                    .is_ok();
            }
            if !rgba_out {
                reader.SetCurrentMediaType(VIDEO, None, &output(&MFVideoFormat_RGB32, false)?)?;
            }
            let current = reader.GetCurrentMediaType(VIDEO)?;
            rgba_out = rgba_out
                && current
                    .GetGUID(&MF_MT_SUBTYPE)
                    .is_ok_and(|subtype| subtype == MF_VIDEO_FORMAT_ABGR32);
            let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((size >> 32) as u32, size as u32);
            let duration = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .and_then(|p: PROPVARIANT| u64::try_from(&p).ok())
                .map_or(0.0, |d| d as f64 / TICKS_PER_SECOND);
            Ok(Reader {
                reader,
                width,
                height,
                duration,
                hardware,
                rgba_out,
                _device: None,
            })
        }
    }

    /// # Safety
    /// On the reader's thread.
    pub(super) unsafe fn seek(&self, t: f64) -> windows::core::Result<()> {
        // SAFETY: the reader's own source
        unsafe {
            let position = PROPVARIANT::from((t.max(0.0) * TICKS_PER_SECOND).round() as i64);
            self.reader.SetCurrentPosition(&GUID::zeroed(), &position)
        }
    }

    /// As Segment::next, on the file's own timeline.
    ///
    /// # Safety
    /// On the reader's thread.
    pub(super) unsafe fn next(
        &self,
        skip: &mut Option<f64>,
    ) -> windows::core::Result<Option<Frame>> {
        loop {
            let (mut flags, mut timestamp) = (0u32, 0i64);
            let mut sample: Option<IMFSample> = None;
            let read_started = Instant::now();
            // SAFETY: out pointers made here
            unsafe {
                self.reader.ReadSample(
                    VIDEO,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                )
            }?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(windows::core::Error::new(
                    windows::core::HRESULT(-1),
                    format!("the stream failed (flags {flags:#x})"),
                ));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
            let Some(sample) = sample else { continue };
            STATS.read_sample.add(read_started.elapsed());
            let t = timestamp as f64 / TICKS_PER_SECOND;
            let duration = sample_duration(&sample);
            if let Some(s) = *skip {
                if t + duration <= s + 1e-4 {
                    continue;
                }
                *skip = None;
            }
            // SAFETY: the sample read above
            return unsafe { self.frame(&sample, t, duration) }.map(Some);
        }
    }

    unsafe fn frame(&self, sample: &IMFSample, ts: f64, dur: f64) -> windows::core::Result<Frame> {
        let pool = thread_pool();
        // SAFETY: the caller's sample
        let rgba = unsafe { self.pixels(sample, &pool) }?;
        Ok(Frame {
            ts,
            dur,
            width: self.width,
            height: self.height,
            rgba,
            pool: Some(pool),
        })
    }

    /// A sample's pixels as RGBA rows, read by the 2D buffer's pitch.
    unsafe fn pixels(&self, sample: &IMFSample, pool: &Pool) -> windows::core::Result<Vec<u8>> {
        let (width, height) = (self.width as usize, self.height as usize);
        let lock_started = Instant::now();
        let mut out = take_buffer(pool, width * height * 4);
        let rgba = self.rgba_out;
        let copy = |base: *const u8, pitch: isize, out: &mut Vec<u8>| {
            // the lock's wait (the frame's way from the GPU) apart from the copy
            STATS.lock.add(lock_started.elapsed());
            // SAFETY: the buffer locked by the caller: `height` rows of `pitch` bytes
            unsafe { copy_rows(base, pitch, width, height, rgba, out) };
            if first_output() {
                println!(
                    "{}",
                    serde_json::json!({"event": "videoOut", "order": if rgba { "rgba" } else { "bgrx" }, "pitch": pitch, "width": width, "alpha": first_row_alpha(out, width), "px0": &out[..4]})
                );
            }
        };
        // SAFETY: the sample's buffer, locked around the copy
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            if let Ok(buffer_2d) = buffer.cast::<IMF2DBuffer>() {
                let mut base = std::ptr::null_mut();
                let mut pitch = 0i32;
                buffer_2d.Lock2D(&mut base, &mut pitch)?;
                copy(base, pitch as isize, &mut out);
                buffer_2d.Unlock2D()?;
            } else {
                let mut base = std::ptr::null_mut();
                let mut len = 0u32;
                buffer.Lock(&mut base, None, Some(&mut len))?;
                if (len as usize) >= width * height * 4 {
                    copy(base, (width * 4) as isize, &mut out);
                }
                buffer.Unlock()?;
            }
        }
        Ok(out)
    }

    /// The decode loop, until the element is gone.
    ///
    /// # Safety
    /// On the reader's thread.
    pub(super) unsafe fn run(self, commands: Receiver<Seek>, events: SyncSender<Event>) {
        if events
            .send(Event::Opened {
                width: self.width,
                height: self.height,
                duration: self.duration,
                hardware: self.hardware,
            })
            .is_err()
        {
            return;
        }
        let (mut generation, mut skip, mut ended) = (0u32, None::<f64>, false);
        let mut held = None;
        loop {
            // the seeks first
            let queued = if ended {
                commands.recv().map(Some).map_err(|_| ())
            } else {
                next_seek(&commands)
            };
            let Ok(mut seek) = queued else {
                return;
            };
            while let Some(Seek {
                time,
                generation: seek_generation,
            }) = seek
            {
                // SAFETY: on the reader's thread
                if let Err(e) = unsafe { self.seek(time) } {
                    let _ = events.send(Event::Failed(format!("seek: {e}")));
                    return;
                }
                generation = seek_generation;
                skip = Some(time);
                held = None;
                ended = false;
                let Ok(next) = next_seek(&commands) else {
                    return;
                };
                seek = next;
            }
            if ended {
                continue;
            }
            let (mut flags, mut timestamp) = (0u32, 0i64);
            let mut sample: Option<IMFSample> = None;
            let read_started = Instant::now();
            // SAFETY: out pointers made here
            if let Err(e) = unsafe {
                self.reader.ReadSample(
                    VIDEO,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                )
            } {
                let _ = events.send(Event::Failed(format!("decode: {e}")));
                return;
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                let _ = events.send(Event::Failed(format!(
                    "the stream failed (flags {flags:#x})"
                )));
                return;
            }
            let end = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            let next = if end {
                None
            } else {
                let Some(sample) = sample else { continue };
                STATS.read_sample.add(read_started.elapsed());
                let t = timestamp as f64 / TICKS_PER_SECOND;
                let duration = sample_duration(&sample);
                Some(Timed {
                    item: sample,
                    t,
                    duration,
                })
            };
            let mut seeked = false;
            // a seek's frames that end before its target are not converted
            for timed in landing(&mut skip, &mut held, next).into_iter().flatten() {
                // SAFETY: the sample read above
                let frame = match unsafe { self.frame(&timed.item, timed.t, timed.duration) } {
                    Ok(frame) => frame,
                    Err(e) => {
                        let _ = events.send(Event::Failed(format!("frame: {e}")));
                        return;
                    }
                };
                match send_frame(&events, &commands, Event::Frame { generation, frame }) {
                    Err(()) => return,
                    Ok(Some(Seek {
                        time,
                        generation: seek_generation,
                    })) => {
                        // SAFETY: on the reader's thread
                        if unsafe { self.seek(time) }.is_err() {
                            return;
                        }
                        generation = seek_generation;
                        skip = Some(time);
                        held = None;
                        seeked = true;
                        break;
                    }
                    Ok(None) => {}
                }
            }
            if end && !seeked {
                ended = true;
                if events.send(Event::End { generation }).is_err() {
                    return;
                }
            }
        }
    }
}

fn sample_duration(sample: &IMFSample) -> f64 {
    // SAFETY: a plain property read of a sample
    unsafe { sample.GetSampleDuration() }.map_or(1.0 / 30.0, |d| d as f64 / TICKS_PER_SECOND)
}

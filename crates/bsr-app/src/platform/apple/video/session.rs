use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use objc2_core_foundation::{
    kCFAllocatorNull, CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    kCMFormatDescriptionColorPrimaries_ITU_R_709_2, kCMFormatDescriptionColorPrimaries_SMPTE_C,
    kCMFormatDescriptionExtension_ColorPrimaries, kCMFormatDescriptionExtension_FullRangeVideo,
    kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms,
    kCMFormatDescriptionExtension_TransferFunction, kCMFormatDescriptionExtension_YCbCrMatrix,
    kCMFormatDescriptionTransferFunction_ITU_R_709_2, kCMFormatDescriptionYCbCrMatrix_ITU_R_601_4,
    kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2, kCMVideoCodecType_VP9, CMBlockBuffer,
    CMFormatDescription, CMSampleBuffer, CMSampleTimingInfo, CMTime, CMTimeFlags,
    CMVideoFormatDescriptionCreate, CMVideoFormatDescriptionCreateFromH264ParameterSets,
    CMVideoFormatDescriptionGetPresentationDimensions,
};
use objc2_core_video::{
    kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_32BGRA, kCVPixelFormatType_32RGBA, CVImageBuffer,
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};
use objc2_video_toolbox::{
    kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, VTDecodeFrameFlags,
    VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord, VTDecompressionSession,
    VTSessionCopyProperty,
};

use super::codec::Codec;
use crate::platform::video_frames::{
    copy_rows, first_output, first_row_alpha, take_buffer, thread_pool,
};
use crate::video::container::CodedSample;
use crate::video::frame::Frame;
use crate::video::STATS;

const MICROSECONDS: i32 = 1_000_000;

fn cm_time(seconds: f64) -> CMTime {
    CMTime {
        value: (seconds * f64::from(MICROSECONDS)).round() as i64,
        timescale: MICROSECONDS,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

fn seconds(time: CMTime) -> Option<f64> {
    (time.flags.contains(CMTimeFlags::Valid) && time.timescale > 0)
        .then(|| time.value as f64 / f64::from(time.timescale))
}

/// 32RGBA refused once (the M1's decoder: kCVReturnInvalidPixelFormat at the first frame): later sessions ask for
/// 32BGRA at once.
static RGBA_REFUSED: AtomicBool = AtomicBool::new(false);

/// What the output callback collects during one (synchronous) decode call.
#[derive(Default)]
struct Outputs {
    frames: Vec<Frame>,
    failed: Option<i32>,
    dropped: u64,
    /// The first frame's pixel order: RGBA, else BGRA.
    rgba: Option<bool>,
}

pub(super) struct Session {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    /// The output callback's refcon, boxed to stay in place for the session's life.
    outputs: Box<RefCell<Outputs>>,
    pub(super) hardware: bool,
    pub(super) width: u32,
    pub(super) height: u32,
    codec: Codec,
    asked_pixel_format: u32,
}

/// `refcon`: the session's Outputs; `wanted`: non-null for a frame wanted, null for one decoded only as a reference.
unsafe extern "C-unwind" fn on_frame(
    refcon: *mut c_void,
    wanted: *mut c_void,
    status: i32,
    flags: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    presentation_time: CMTime,
    duration: CMTime,
) {
    // SAFETY: the session's Outputs outlive it (Box in the Session, the session invalidated before it drops)
    let outputs = unsafe { &*(refcon as *const RefCell<Outputs>) };
    let Ok(mut outputs) = outputs.try_borrow_mut() else {
        return;
    };
    if status != 0 {
        if !wanted.is_null() {
            outputs.failed = Some(status);
        }
        return;
    }
    if image.is_null() || flags.contains(VTDecodeInfoFlags::FrameDropped) {
        outputs.dropped += 1;
        return;
    }
    // SAFETY: a valid image buffer for the callback's duration
    let image = unsafe { &*image };
    let lock_started = Instant::now();
    // SAFETY: locked read-only, read within its rows, unlocked below
    if unsafe { CVPixelBufferLockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        outputs.dropped += 1;
        return;
    }
    STATS.lock.add(lock_started.elapsed());
    let (width, height, pitch) = (
        CVPixelBufferGetWidth(image),
        CVPixelBufferGetHeight(image),
        CVPixelBufferGetBytesPerRow(image),
    );
    let format = CVPixelBufferGetPixelFormatType(image);
    let base = CVPixelBufferGetBaseAddress(image) as *const u8;
    let rgba = format == kCVPixelFormatType_32RGBA;
    if base.is_null() || !(rgba || format == kCVPixelFormatType_32BGRA) || pitch < width * 4 {
        // SAFETY: as locked above
        unsafe { CVPixelBufferUnlockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) };
        outputs.dropped += 1;
        return;
    }
    let pool = thread_pool();
    let mut buffer = take_buffer(&pool, width * height * 4);
    // SAFETY: `height` rows of `pitch` bytes at `base` while locked
    unsafe {
        copy_rows(base, pitch as isize, width, height, rgba, &mut buffer);
        CVPixelBufferUnlockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly);
    }
    outputs.rgba.get_or_insert(rgba);
    if first_output() {
        println!(
            "{}",
            serde_json::json!({"event": "videoOut", "decoder": "VideoToolbox", "order": if rgba { "rgba" } else { "bgrx" }, "pitch": pitch, "width": width, "alpha": first_row_alpha(&buffer, width), "px0": &buffer[..4]})
        );
    }
    outputs.frames.push(Frame {
        ts: seconds(presentation_time).unwrap_or(0.0),
        dur: seconds(duration).filter(|d| *d > 0.0).unwrap_or(1.0 / 30.0),
        width: width as u32,
        height: height as u32,
        rgba: buffer,
        pool: Some(pool),
    });
}

impl Session {
    /// 32RGBA out where VideoToolbox gives it, else 32BGRA.
    pub(super) fn new(codec: &Codec, width: u32, height: u32) -> Result<Session, String> {
        if RGBA_REFUSED.load(Relaxed) {
            return Self::with_format(codec, width, height, kCVPixelFormatType_32BGRA);
        }
        Self::with_format(codec, width, height, kCVPixelFormatType_32RGBA)
            .or_else(|_| Self::with_format(codec, width, height, kCVPixelFormatType_32BGRA))
    }

    fn with_format(
        codec: &Codec,
        width: u32,
        height: u32,
        pixel_format: u32,
    ) -> Result<Session, String> {
        let format = format_description(codec, width, height)?;
        let outputs: Box<RefCell<Outputs>> = Box::default();
        let record = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(on_frame),
            decompressionOutputRefCon: (&*outputs as *const RefCell<Outputs>).cast_mut().cast(),
        };
        // frames at the presentation size (the pixel aspect ratio applied, as a <video> and Media Foundation give them)
        // SAFETY: the format description made above
        let shown =
            unsafe { CMVideoFormatDescriptionGetPresentationDimensions(&format, true, false) };
        let (shown_width, shown_height) = (shown.width.round() as u32, shown.height.round() as u32);
        let (width, height) =
            if shown_width > 0 && shown_height > 0 && shown_width <= 8192 && shown_height <= 8192 {
                (shown_width, shown_height)
            } else {
                (width, height)
            };
        let pixel_format_number = CFNumber::new_i32(pixel_format as i32);
        let (width_number, height_number) = (
            CFNumber::new_i32(width as i32),
            CFNumber::new_i32(height as i32),
        );
        // SAFETY: extern constant strings
        let keys: [&CFString; 3] = unsafe {
            [
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferWidthKey,
                kCVPixelBufferHeightKey,
            ]
        };
        let values: [&CFType; 3] = [
            pixel_format_number.as_ref(),
            width_number.as_ref(),
            height_number.as_ref(),
        ];
        let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        let mut created: *mut VTDecompressionSession = std::ptr::null_mut();
        // SAFETY: a format description and attributes made here, the callback record copied by the call, an out pointer
        let status = unsafe {
            VTDecompressionSession::create(
                None,
                &format,
                None,
                Some(attributes.as_opaque()),
                &record,
                NonNull::from(&mut created),
            )
        };
        if status != 0 || created.is_null() {
            return Err(format!(
                "VTDecompressionSessionCreate ({}): {status}",
                codec.name()
            ));
        }
        // SAFETY: created above with a +1 count
        let session = unsafe { CFRetained::from_raw(NonNull::new_unchecked(created)) };
        let mut using_hardware: *const c_void = std::ptr::null();
        // SAFETY: the session as a VTSession, a property key constant, an out pointer for a CFBoolean (+1)
        let status = unsafe {
            VTSessionCopyProperty(
                (*session).as_ref(),
                kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder,
                None,
                (&mut using_hardware as *mut *const c_void).cast(),
            )
        };
        let hardware = status == 0
            && NonNull::new(using_hardware.cast_mut().cast::<CFBoolean>()).is_some_and(|p| {
                // SAFETY: a copied (+1) CFBoolean
                unsafe { CFRetained::from_raw(p) }.as_bool()
            });
        Ok(Session {
            session,
            format,
            outputs,
            hardware,
            width,
            height,
            codec: codec.clone(),
            asked_pixel_format: pixel_format,
        })
    }

    /// One sample (`show`: its frame is wanted, else it is a reference only); returns its frames (none or one).
    pub(super) fn decode(
        &mut self,
        bytes: &[u8],
        sample: &CodedSample,
        show: bool,
    ) -> Result<Vec<Frame>, String> {
        let started = Instant::now();
        let decoded = match self.decode_once(bytes, sample, show) {
            // 32RGBA refused at the first decode: the same (sync) sample again with 32BGRA
            Err(e)
                if self.asked_pixel_format == kCVPixelFormatType_32RGBA
                    && self.outputs.borrow().rgba.is_none() =>
            {
                eprintln!("video: {e} with 32RGBA out: 32BGRA");
                RGBA_REFUSED.store(true, Relaxed);
                *self = Self::with_format(
                    &self.codec.clone(),
                    self.width,
                    self.height,
                    kCVPixelFormatType_32BGRA,
                )?;
                self.decode_once(bytes, sample, show)
            }
            decoded => decoded,
        };
        STATS.read_sample.add(started.elapsed());
        decoded
    }

    fn decode_once(
        &mut self,
        bytes: &[u8],
        sample: &CodedSample,
        show: bool,
    ) -> Result<Vec<Frame>, String> {
        let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
        // SAFETY: a block buffer over `bytes` without a copy (kCFAllocatorNull: never freed by it); the decode is
        // synchronous, so the bytes outlive its use
        let status = unsafe {
            CMBlockBuffer::create_with_memory_block(
                None,
                bytes.as_ptr() as *mut c_void,
                bytes.len(),
                kCFAllocatorNull,
                std::ptr::null(),
                0,
                bytes.len(),
                0,
                NonNull::from(&mut block),
            )
        };
        if status != 0 || block.is_null() {
            return Err(format!("CMBlockBufferCreateWithMemoryBlock: {status}"));
        }
        // SAFETY: created above (+1)
        let block = unsafe { CFRetained::from_raw(NonNull::new_unchecked(block)) };
        let timing = CMSampleTimingInfo {
            duration: cm_time(sample.duration),
            presentationTimeStamp: cm_time(sample.pts),
            decodeTimeStamp: cm_time(sample.dts),
        };
        let size = bytes.len();
        let mut sample_buffer: *mut CMSampleBuffer = std::ptr::null_mut();
        // SAFETY: one sample of `size` bytes with its timing, the session's format description, an out pointer
        let status = unsafe {
            CMSampleBuffer::create_ready(
                None,
                Some(&block),
                Some(&self.format),
                1,
                1,
                &timing,
                1,
                &size,
                NonNull::from(&mut sample_buffer),
            )
        };
        if status != 0 || sample_buffer.is_null() {
            return Err(format!("CMSampleBufferCreateReady: {status}"));
        }
        // SAFETY: created above (+1)
        let sample_buffer = unsafe { CFRetained::from_raw(NonNull::new_unchecked(sample_buffer)) };
        let flags = if show {
            VTDecodeFrameFlags::empty()
        } else {
            VTDecodeFrameFlags::Frame_DoNotOutputFrame
        };
        let mut info = VTDecodeInfoFlags::empty();
        // SAFETY: the session's own sample buffer; synchronous (no asynchronous / temporal flag): the callback has run
        // when this returns; the frame's refcon only tags it (wanted or not)
        let status = unsafe {
            self.session.decode_frame(
                &sample_buffer,
                flags,
                if show {
                    1usize as *mut c_void
                } else {
                    std::ptr::null_mut()
                },
                &mut info,
            )
        };
        let mut outputs = self.outputs.borrow_mut();
        let frames = std::mem::take(&mut outputs.frames);
        if let Some(e) = outputs.failed.take() {
            return Err(format!("decode ({}): {e}", self.codec.name()));
        }
        if status != 0 && show {
            return Err(format!(
                "VTDecompressionSessionDecodeFrame ({}): {status}",
                self.codec.name()
            ));
        }
        Ok(frames)
    }

    pub(super) fn log(&self, input: &str) {
        println!(
            "{}",
            serde_json::json!({"event": "videoDecoder", "decoder": "VideoToolbox", "codec": self.codec.name(), "size": [self.width, self.height], "hardware": self.hardware, "asked": if self.asked_pixel_format == kCVPixelFormatType_32RGBA { "32RGBA" } else { "32BGRA" }, "input": input})
        );
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session's own teardown, before its callback's state goes
        unsafe { self.session.invalidate() };
    }
}

fn format_description(
    codec: &Codec,
    width: u32,
    height: u32,
) -> Result<CFRetained<CMFormatDescription>, String> {
    let mut description: *const CMFormatDescription = std::ptr::null();
    let status = match codec {
        Codec::H264 {
            parameter_sets,
            nal_length_size,
        } => {
            let pointers: Vec<NonNull<u8>> = parameter_sets
                .iter()
                .map(|s| NonNull::new(s.as_ptr().cast_mut()).unwrap_or(NonNull::dangling()))
                .collect();
            let sizes: Vec<usize> = parameter_sets.iter().map(Vec::len).collect();
            // SAFETY: the parameter sets' pointers and sizes, alive through the call; an out pointer
            unsafe {
                CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    None,
                    parameter_sets.len(),
                    NonNull::new_unchecked(pointers.as_ptr().cast_mut()),
                    NonNull::new_unchecked(sizes.as_ptr().cast_mut()),
                    *nal_length_size,
                    NonNull::from(&mut description),
                )
            }
        }
        Codec::Vp9 {
            vpcc,
            full_range,
            matrix,
            primaries,
            transfer,
        } => {
            // macOS 11+: Apple's VP9 decoder is registered on request (iOS has none)
            // SAFETY: a plain call with a codec type
            #[cfg(target_os = "macos")]
            unsafe {
                objc2_video_toolbox::VTRegisterSupplementalVideoDecoderIfAvailable(
                    kCMVideoCodecType_VP9,
                )
            };
            let atom_key = CFString::from_str("vpcC");
            let atom = CFData::from_bytes(vpcc);
            let atom_value: &CFType = atom.as_ref();
            let atoms = CFDictionary::<CFString, CFType>::from_slices(&[&*atom_key], &[atom_value]);
            let mut keys: Vec<&CFString> = Vec::new();
            let mut values: Vec<&CFType> = Vec::new();
            // SAFETY: extern constant strings
            unsafe {
                keys.push(kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms);
                values.push(atoms.as_ref());
                keys.push(kCMFormatDescriptionExtension_FullRangeVideo);
                values.push(CFBoolean::new(*full_range).as_ref());
                match matrix {
                    1 => {
                        keys.push(kCMFormatDescriptionExtension_YCbCrMatrix);
                        values.push(kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2.as_ref());
                    }
                    5 | 6 => {
                        keys.push(kCMFormatDescriptionExtension_YCbCrMatrix);
                        values.push(kCMFormatDescriptionYCbCrMatrix_ITU_R_601_4.as_ref());
                    }
                    _ => {}
                }
                match primaries {
                    1 => {
                        keys.push(kCMFormatDescriptionExtension_ColorPrimaries);
                        values.push(kCMFormatDescriptionColorPrimaries_ITU_R_709_2.as_ref());
                    }
                    6 => {
                        keys.push(kCMFormatDescriptionExtension_ColorPrimaries);
                        values.push(kCMFormatDescriptionColorPrimaries_SMPTE_C.as_ref());
                    }
                    _ => {}
                }
                if matches!(transfer, 1 | 6) {
                    keys.push(kCMFormatDescriptionExtension_TransferFunction);
                    values.push(kCMFormatDescriptionTransferFunction_ITU_R_709_2.as_ref());
                }
            }
            let extensions = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
            // SAFETY: the extensions are copied by the call; an out pointer
            unsafe {
                CMVideoFormatDescriptionCreate(
                    None,
                    kCMVideoCodecType_VP9,
                    width as i32,
                    height as i32,
                    Some(extensions.as_opaque()),
                    NonNull::from(&mut description),
                )
            }
        }
    };
    if status != 0 || description.is_null() {
        return Err(format!("the {} format description: {status}", codec.name()));
    }
    // SAFETY: created above (+1)
    Ok(unsafe { CFRetained::from_raw(NonNull::new_unchecked(description.cast_mut())) })
}

//! The Apple (macOS, iOS) decoder behind video.rs's VideoElement: VideoToolbox (VTDecompressionSession, hardware where
//! the system has one) fed with the coded samples mp4.rs and webm.rs read:
//!   - H.264 in MP4: the format description from the avcC's parameter sets; a fragmented file through video.rs's shared
//!     fragment loop (one session for all fragments), a progressive one from its sample table;
//!   - VP9 in WebM (Vivify clips): Apple's supplemental VP9 decoder (macOS 11+; iOS has none), its
//!     VPCodecConfigurationRecord made from the first keyframe's header and the track's Colour;
//!   - VP8 and other codecs: the element fails with the reason.
//! The decode is synchronous (each sample's frame comes before DecodeFrame returns); frames go out in presentation
//! order; a seek decodes from the sync sample before its target without output (DoNotOutputFrame). 32RGBA out where the
//! session gives that order, else 32BGRA swapped.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, SyncSender};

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

use super::{send_frame, Cmd, Ev, Fragments, Frame, Input, Pool, Segment, STATS};
use crate::mp4::{Entry, Fragmented, VSample};

/// CMTime timescale: microseconds.
const SCALE: i32 = 1_000_000;

fn cm(t: f64) -> CMTime {
    CMTime {
        value: (t * f64::from(SCALE)).round() as i64,
        timescale: SCALE,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

fn secs(t: CMTime) -> Option<f64> {
    (t.flags.contains(CMTimeFlags::Valid) && t.timescale > 0)
        .then(|| t.value as f64 / f64::from(t.timescale))
}

thread_local! {
    /// One video per decode thread.
    static POOL: Pool = Pool::default();
}

static OUT_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 32RGBA refused once (the M1's decoder: kCVReturnInvalidPixelFormat at the first frame): later sessions ask for
/// 32BGRA at once.
static RGBA_REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Debug)]
pub enum Codec {
    H264 {
        sets: Vec<Vec<u8>>,
        nal_len: i32,
    },
    Vp9 {
        vpcc: Vec<u8>,
        full_range: bool,
        matrix: u8,
        primaries: u8,
        transfer: u8,
    },
}

impl Codec {
    pub fn name(&self) -> &'static str {
        match self {
            Codec::H264 { .. } => "H.264",
            Codec::Vp9 { .. } => "VP9",
        }
    }
}

/// An MP4 sample entry's codec: avc1 / avc3 with an avcC (its SPS and PPS), or vp09 with a vpcC.
pub fn codec_of(e: &Entry) -> Result<Codec, String> {
    let fourcc = String::from_utf8_lossy(&e.codec).into_owned();
    match &e.codec {
        b"avc1" | b"avc3" if &e.config_kind == b"avcC" => {
            let c = &e.config;
            let bad = || format!("the {fourcc} configuration cannot be read");
            let nal_len = i32::from(*c.get(4).ok_or_else(bad)? & 3) + 1;
            let mut sets = Vec::new();
            let mut at = 5;
            for kind in 0..2 {
                let count =
                    usize::from(*c.get(at).ok_or_else(bad)? & if kind == 0 { 0x1f } else { 0xff });
                at += 1;
                for _ in 0..count {
                    let len = usize::from(u16::from_be_bytes([
                        *c.get(at).ok_or_else(bad)?,
                        *c.get(at + 1).ok_or_else(bad)?,
                    ]));
                    sets.push(c.get(at + 2..at + 2 + len).ok_or_else(bad)?.to_vec());
                    at += 2 + len;
                }
            }
            if sets.len() < 2 {
                return Err(bad());
            }
            Ok(Codec::H264 { sets, nal_len })
        }
        b"vp09" if &e.config_kind == b"vpcC" && e.config.len() >= 12 => {
            let c = &e.config;
            Ok(Codec::Vp9 {
                vpcc: c.clone(),
                full_range: c[6] & 1 == 1,
                primaries: c[7],
                transfer: c[8],
                matrix: c[9],
            })
        }
        _ => Err(format!(
            "the video is {fourcc}, which the app does not decode on macOS (H.264 and VP9 only)"
        )),
    }
}

/// A WebM track's codec: VP9 only, its record made from the first keyframe's header and the track's Colour.
pub fn codec_of_webm(t: &crate::webm::Track, bytes: &[u8]) -> Result<Codec, String> {
    match t.codec.as_str() {
        // iOS has no public VP9 decoder (the supplemental decoder's registration is macOS only)
        "V_VP9" if cfg!(target_os = "ios") => {
            Err("the clip is VP9 (WebM), which iOS has no decoder for".into())
        }
        "V_VP8" if cfg!(target_os = "ios") => {
            Err("the clip is VP8 (WebM), which iOS has no decoder for".into())
        }
        "V_VP9" => {
            let key = t
                .samples
                .iter()
                .find(|s| s.sync)
                .ok_or("the VP9 track has no keyframe")?;
            let h = crate::webm::vp9_keyframe(&bytes[key.offset..key.offset + key.size])
                .ok_or("the VP9 keyframe's header cannot be read")?;
            // the colour: the track's own Colour, else the header's colour space (ISO/IEC 23091-4 codes)
            let (p, tr, m) = match h.color_space {
                2 => (1, 1, 1),
                1 | 3 => (6, 6, 6),
                4 => (7, 7, 7),
                5 => (9, 14, 9),
                7 => (1, 13, 0),
                _ => (2, 2, 2),
            };
            let primaries = t.colour.primaries.unwrap_or(p);
            let transfer = t.colour.transfer.unwrap_or(tr);
            let matrix = t.colour.matrix.unwrap_or(m);
            let full_range = t.colour.range.map_or(h.full_range, |r| r == 2);
            let sub = match (h.subsampling_x, h.subsampling_y) {
                (true, true) => 1,
                (true, false) => 2,
                _ => 3,
            };
            let px = h.width * h.height;
            let level = if px <= 1280 * 720 {
                31
            } else if px <= 1920 * 1080 {
                41
            } else {
                51
            };
            // VPCodecConfigurationRecord version 1 (a full box's payload)
            let vpcc = vec![
                1,
                0,
                0,
                0,
                h.profile,
                level,
                (h.bit_depth << 4) | (sub << 1) | u8::from(full_range),
                primaries,
                transfer,
                matrix,
                0,
                0,
            ];
            Ok(Codec::Vp9 {
                vpcc,
                full_range,
                matrix,
                primaries,
                transfer,
            })
        }
        "V_VP8" => Err("the clip is VP8 (WebM), which macOS has no decoder for".into()),
        other => Err(format!(
            "the clip is {other} (WebM), which the app does not decode on macOS (VP9 only)"
        )),
    }
}

/// What the output callback collects during one (synchronous) decode call.
#[derive(Default)]
struct Outputs {
    frames: Vec<Frame>,
    failed: Option<i32>,
    dropped: u64,
    /// The first frame's pixel order: RGBA, else BGRA.
    rgba: Option<bool>,
}

pub struct Session {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    /// The output callback's refcon, boxed to stay in place for the session's life.
    out: Box<RefCell<Outputs>>,
    pub hardware: bool,
    pub width: u32,
    pub height: u32,
    codec: Codec,
    /// The pixel format asked for.
    asked: u32,
}

/// `refcon`: the session's Outputs; `wanted`: non-null for a frame wanted, null for one decoded only as a reference.
unsafe extern "C-unwind" fn on_frame(
    refcon: *mut c_void,
    wanted: *mut c_void,
    status: i32,
    flags: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    pts: CMTime,
    dur: CMTime,
) {
    // SAFETY: the session's Outputs outlive it (Box in the Session, the session invalidated before it drops)
    let out = unsafe { &*(refcon as *const RefCell<Outputs>) };
    let Ok(mut o) = out.try_borrow_mut() else {
        return;
    };
    if status != 0 {
        if !wanted.is_null() {
            o.failed = Some(status);
        }
        return;
    }
    if image.is_null() || flags.contains(VTDecodeInfoFlags::FrameDropped) {
        o.dropped += 1;
        return;
    }
    // SAFETY: a valid image buffer for the callback's duration
    let img = unsafe { &*image };
    let lock_at = std::time::Instant::now();
    // SAFETY: locked read-only, read within its rows, unlocked below
    if unsafe { CVPixelBufferLockBaseAddress(img, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        o.dropped += 1;
        return;
    }
    STATS.add(1, lock_at.elapsed());
    let (w, h, pitch) = (
        CVPixelBufferGetWidth(img),
        CVPixelBufferGetHeight(img),
        CVPixelBufferGetBytesPerRow(img),
    );
    let format = CVPixelBufferGetPixelFormatType(img);
    let base = CVPixelBufferGetBaseAddress(img) as *const u8;
    let rgba = format == kCVPixelFormatType_32RGBA;
    if base.is_null() || !(rgba || format == kCVPixelFormatType_32BGRA) || pitch < w * 4 {
        // SAFETY: as locked above
        unsafe { CVPixelBufferUnlockBaseAddress(img, CVPixelBufferLockFlags::ReadOnly) };
        o.dropped += 1;
        return;
    }
    let pool = POOL.with(Pool::clone);
    let mut buf = pool.take(w * h * 4);
    let sw = std::time::Instant::now();
    // SAFETY: `h` rows of `pitch` bytes at `base` while locked
    unsafe {
        if rgba && pitch == w * 4 {
            buf.copy_from_slice(std::slice::from_raw_parts(base, w * h * 4));
        } else {
            for y in 0..h {
                let row = std::slice::from_raw_parts(base.add(pitch * y), w * 4);
                let d = &mut buf[y * w * 4..(y + 1) * w * 4];
                if rgba {
                    d.copy_from_slice(row);
                } else {
                    super::bgrx_to_rgba(row, d);
                }
            }
        }
        CVPixelBufferUnlockBaseAddress(img, CVPixelBufferLockFlags::ReadOnly);
    }
    STATS.add(2, sw.elapsed());
    if rgba {
        STATS.0[5].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    o.rgba.get_or_insert(rgba);
    if !OUT_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let a = buf[..w * 4].chunks_exact(4).map(|p| p[3]);
        let (lo, hi) = a.fold((255u8, 0u8), |(lo, hi), x| (lo.min(x), hi.max(x)));
        println!(
            "{}",
            serde_json::json!({"event": "videoOut", "decoder": "VideoToolbox", "order": if rgba { "rgba" } else { "bgrx" }, "pitch": pitch, "width": w, "alpha": [lo, hi], "px0": &buf[..4]})
        );
    }
    let ts = secs(pts).unwrap_or(0.0);
    let dur = secs(dur).filter(|d| *d > 0.0).unwrap_or(1.0 / 30.0);
    o.frames.push(Frame {
        ts,
        dur,
        width: w as u32,
        height: h as u32,
        rgba: buf,
        pool: Some(pool),
    });
}

impl Session {
    /// A session for `codec` (32RGBA out where VideoToolbox gives it, else 32BGRA).
    pub fn new(codec: &Codec, width: u32, height: u32) -> Result<Session, String> {
        if RGBA_REFUSED.load(std::sync::atomic::Ordering::Relaxed) {
            return Self::with_format(codec, width, height, kCVPixelFormatType_32BGRA);
        }
        Self::with_format(codec, width, height, kCVPixelFormatType_32RGBA)
            .or_else(|_| Self::with_format(codec, width, height, kCVPixelFormatType_32BGRA))
    }

    fn with_format(codec: &Codec, width: u32, height: u32, pixel: u32) -> Result<Session, String> {
        let format = format_description(codec, width, height)?;
        let out: Box<RefCell<Outputs>> = Box::default();
        let record = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(on_frame),
            decompressionOutputRefCon: (&*out as *const RefCell<Outputs>).cast_mut().cast(),
        };
        // frames at the presentation size (the pixel aspect ratio applied, as a <video> and Media Foundation give them)
        // SAFETY: the format description made above
        let shown =
            unsafe { CMVideoFormatDescriptionGetPresentationDimensions(&format, true, false) };
        let (sw, sh) = (shown.width.round() as u32, shown.height.round() as u32);
        let (width, height) = if sw > 0 && sh > 0 && sw <= 8192 && sh <= 8192 {
            (sw, sh)
        } else {
            (width, height)
        };
        let px = CFNumber::new_i32(pixel as i32);
        let (nw, nh) = (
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
        let values: [&CFType; 3] = [px.as_ref(), nw.as_ref(), nh.as_ref()];
        let attrs = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        let mut s: *mut VTDecompressionSession = std::ptr::null_mut();
        // SAFETY: a format description and attributes made here, the callback record copied by the call, an out pointer
        let status = unsafe {
            VTDecompressionSession::create(
                None,
                &format,
                None,
                Some(attrs.as_opaque()),
                &record,
                NonNull::from(&mut s),
            )
        };
        if status != 0 || s.is_null() {
            return Err(format!(
                "VTDecompressionSessionCreate ({}): {status}",
                codec.name()
            ));
        }
        // SAFETY: created above with a +1 count
        let session = unsafe { CFRetained::from_raw(NonNull::new_unchecked(s)) };
        let mut hw: *const c_void = std::ptr::null();
        // SAFETY: the session as a VTSession, a property key constant, an out pointer for a CFBoolean (+1)
        let st = unsafe {
            VTSessionCopyProperty(
                (*session).as_ref(),
                kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder,
                None,
                (&mut hw as *mut *const c_void).cast(),
            )
        };
        let hardware = st == 0
            && NonNull::new(hw.cast_mut().cast::<CFBoolean>()).is_some_and(|p| {
                // SAFETY: a copied (+1) CFBoolean
                unsafe { CFRetained::from_raw(p) }.as_bool()
            });
        Ok(Session {
            session,
            format,
            out,
            hardware,
            width,
            height,
            codec: codec.clone(),
            asked: pixel,
        })
    }

    /// One sample (`show`: its frame is wanted, else it is a reference only); returns its frames (none or one).
    fn decode(&mut self, bytes: &[u8], s: &VSample, show: bool) -> Result<Vec<Frame>, String> {
        let at = std::time::Instant::now();
        let r = self.decode_once(bytes, s, show);
        // 32RGBA refused at the first decode: the same (sync) sample again with 32BGRA
        let r = match r {
            Err(e)
                if self.asked == kCVPixelFormatType_32RGBA && self.out.borrow().rgba.is_none() =>
            {
                eprintln!("video: {e} with 32RGBA out: 32BGRA");
                RGBA_REFUSED.store(true, std::sync::atomic::Ordering::Relaxed);
                *self = Self::with_format(
                    &self.codec.clone(),
                    self.width,
                    self.height,
                    kCVPixelFormatType_32BGRA,
                )?;
                self.decode_once(bytes, s, show)
            }
            r => r,
        };
        STATS.add(0, at.elapsed());
        r
    }

    fn decode_once(&mut self, bytes: &[u8], s: &VSample, show: bool) -> Result<Vec<Frame>, String> {
        let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
        // SAFETY: a block buffer over `bytes` without a copy (kCFAllocatorNull: never freed by it); the decode is
        // synchronous, so the bytes outlive its use
        let st = unsafe {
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
        if st != 0 || block.is_null() {
            return Err(format!("CMBlockBufferCreateWithMemoryBlock: {st}"));
        }
        // SAFETY: created above (+1)
        let block = unsafe { CFRetained::from_raw(NonNull::new_unchecked(block)) };
        let timing = CMSampleTimingInfo {
            duration: cm(s.dur),
            presentationTimeStamp: cm(s.pts),
            decodeTimeStamp: cm(s.dts),
        };
        let size = bytes.len();
        let mut sample: *mut CMSampleBuffer = std::ptr::null_mut();
        // SAFETY: one sample of `size` bytes with its timing, the session's format description, an out pointer
        let st = unsafe {
            CMSampleBuffer::create_ready(
                None,
                Some(&block),
                Some(&self.format),
                1,
                1,
                &timing,
                1,
                &size,
                NonNull::from(&mut sample),
            )
        };
        if st != 0 || sample.is_null() {
            return Err(format!("CMSampleBufferCreateReady: {st}"));
        }
        // SAFETY: created above (+1)
        let sample = unsafe { CFRetained::from_raw(NonNull::new_unchecked(sample)) };
        let flags = if show {
            VTDecodeFrameFlags::empty()
        } else {
            VTDecodeFrameFlags::Frame_DoNotOutputFrame
        };
        let mut info = VTDecodeInfoFlags::empty();
        // SAFETY: the session's own sample buffer; synchronous (no asynchronous / temporal flag): the callback has run
        // when this returns; the frame's refcon only tags it (wanted or not)
        let st = unsafe {
            self.session.decode_frame(
                &sample,
                flags,
                if show {
                    1usize as *mut c_void
                } else {
                    std::ptr::null_mut()
                },
                &mut info,
            )
        };
        let mut o = self.out.borrow_mut();
        let frames = std::mem::take(&mut o.frames);
        if let Some(e) = o.failed.take() {
            return Err(format!("decode ({}): {e}", self.codec.name()));
        }
        if st != 0 && show {
            return Err(format!(
                "VTDecompressionSessionDecodeFrame ({}): {st}",
                self.codec.name()
            ));
        }
        Ok(frames)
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
    let mut f: *const CMFormatDescription = std::ptr::null();
    let st = match codec {
        Codec::H264 { sets, nal_len } => {
            let ptrs: Vec<NonNull<u8>> = sets
                .iter()
                .map(|s| NonNull::new(s.as_ptr().cast_mut()).unwrap_or(NonNull::dangling()))
                .collect();
            let sizes: Vec<usize> = sets.iter().map(Vec::len).collect();
            // SAFETY: the parameter sets' pointers and sizes, alive through the call; an out pointer
            unsafe {
                CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    None,
                    sets.len(),
                    NonNull::new_unchecked(ptrs.as_ptr().cast_mut()),
                    NonNull::new_unchecked(sizes.as_ptr().cast_mut()),
                    *nal_len,
                    NonNull::from(&mut f),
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
            // macOS 11+: Apple's VP9 decoder is registered on request (codec_of_webm refuses VP9 on iOS)
            // SAFETY: a plain call with a codec type
            #[cfg(target_os = "macos")]
            unsafe {
                objc2_video_toolbox::VTRegisterSupplementalVideoDecoderIfAvailable(
                    kCMVideoCodecType_VP9,
                )
            };
            let atom_key = CFString::from_str("vpcC");
            let atom = CFData::from_bytes(vpcc);
            let atom_v: &CFType = atom.as_ref();
            let atoms = CFDictionary::<CFString, CFType>::from_slices(&[&*atom_key], &[atom_v]);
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
            let ext = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
            // SAFETY: the extensions are copied by the call; an out pointer
            unsafe {
                CMVideoFormatDescriptionCreate(
                    None,
                    kCMVideoCodecType_VP9,
                    width as i32,
                    height as i32,
                    Some(ext.as_opaque()),
                    NonNull::from(&mut f),
                )
            }
        }
    };
    if st != 0 || f.is_null() {
        return Err(format!("the {} format description: {st}", codec.name()));
    }
    // SAFETY: created above (+1)
    Ok(unsafe { CFRetained::from_raw(NonNull::new_unchecked(f.cast_mut())) })
}

/// A run of samples decoded in order (a fragment, or a whole track), their frames out in presentation order.
pub struct VtSeg {
    session: Rc<RefCell<Session>>,
    data: Vec<u8>,
    samples: Vec<VSample>,
    /// The min presentation time of samples[i..].
    later_min: Vec<f64>,
    next: usize,
    ready: Vec<Frame>,
}

impl VtSeg {
    fn new(session: Rc<RefCell<Session>>, data: Vec<u8>, samples: Vec<VSample>) -> VtSeg {
        let mut later_min = vec![f64::INFINITY; samples.len() + 1];
        for i in (0..samples.len()).rev() {
            later_min[i] = later_min[i + 1].min(samples[i].pts);
        }
        VtSeg {
            session,
            data,
            samples,
            later_min,
            next: 0,
            ready: Vec::new(),
        }
    }
}

impl Segment for VtSeg {
    fn size(&self) -> (u32, u32) {
        let s = self.session.borrow();
        (s.width, s.height)
    }

    fn hardware(&self) -> bool {
        self.session.borrow().hardware
    }

    fn seek(&mut self, t: f64) {
        // from the last sync sample showing at or before `t` (none: the first)
        let k = self
            .samples
            .iter()
            .rposition(|s| s.sync && s.pts <= t + 1e-4)
            .unwrap_or(0);
        self.next = k;
        self.ready.clear();
    }

    fn next(&mut self, skip: &mut Option<f64>) -> Result<Option<Frame>, String> {
        loop {
            // a decoded frame leaves once no sample still to decode shows before it
            let bound = self.later_min[self.next];
            if self.ready.first().is_some_and(|f| f.ts < bound - 1e-6) {
                let f = self.ready.remove(0);
                if let Some(s) = *skip {
                    if f.ts + f.dur <= s + 1e-4 {
                        continue;
                    }
                    *skip = None;
                }
                return Ok(Some(f));
            }
            let Some(&s) = self.samples.get(self.next) else {
                // the end: whatever is left, in order
                if self.ready.is_empty() {
                    return Ok(None);
                }
                let f = self.ready.remove(0);
                return Ok(Some(f));
            };
            self.next += 1;
            let show = skip.is_none_or(|k| s.pts + s.dur > k + 1e-4);
            let bytes = self
                .data
                .get(s.offset..s.offset + s.size)
                .ok_or("a sample past the data")?;
            let frames = self
                .session
                .borrow_mut()
                .decode(bytes, &s, show)
                .map_err(|e| format!("decode: {e}"))?;
            for f in frames {
                let at = self.ready.partition_point(|r| r.ts <= f.ts);
                self.ready.insert(at, f);
            }
        }
    }
}

/// One session for all fragments, made at the first from the moov's sample entry; each fragment's sample bytes copied
/// out of the growing download.
#[derive(Default)]
pub struct VtFragments {
    session: Option<Rc<RefCell<Session>>>,
    entry: Option<Entry>,
}

impl Fragments for VtFragments {
    type Seg = VtSeg;

    fn open(
        &mut self,
        index: &Fragmented,
        head: &[u8],
        data: &[u8],
        k: usize,
    ) -> Result<VtSeg, String> {
        if self.entry.is_none() {
            self.entry = Some(
                index
                    .entry(head)
                    .ok_or("the video's sample entry cannot be read")?,
            );
        }
        let entry = self.entry.as_ref().unwrap();
        let samples = index
            .samples(k, entry.shift)
            .ok_or_else(|| format!("fragment {k} cannot be read"))?;
        let session = match &self.session {
            Some(s) => s.clone(),
            None => {
                let s = Rc::new(RefCell::new(Session::new(
                    &codec_of(entry)?,
                    entry.width,
                    entry.height,
                )?));
                log_session(&s.borrow(), "fragments");
                self.session = Some(s.clone());
                s
            }
        };
        let mut bytes = Vec::with_capacity(samples.iter().map(|s| s.size).sum());
        let mut own = Vec::with_capacity(samples.len());
        for s in samples {
            let b = data
                .get(s.offset..s.offset + s.size)
                .ok_or_else(|| format!("fragment {k} cannot be read"))?;
            own.push(VSample {
                offset: bytes.len(),
                ..s
            });
            bytes.extend_from_slice(b);
        }
        Ok(VtSeg::new(session, bytes, own))
    }

    fn whole(&mut self, bytes: Vec<u8>, cmd: Receiver<Cmd>, ev: &SyncSender<Ev>) {
        run_mp4(bytes, cmd, ev);
    }
}

fn log_session(s: &Session, what: &str) {
    println!(
        "{}",
        serde_json::json!({"event": "videoDecoder", "decoder": "VideoToolbox", "codec": s.codec.name(), "size": [s.width, s.height], "hardware": s.hardware, "asked": if s.asked == kCVPixelFormatType_32RGBA { "32RGBA" } else { "32BGRA" }, "input": what})
    );
}

pub fn decode(input: Input, cmd: Receiver<Cmd>, ev: SyncSender<Ev>) {
    let (bytes, kind) = match input {
        Input::Stream(rx, opener) => {
            super::stream(rx, opener, cmd, &ev, &mut VtFragments::default());
            return;
        }
        Input::Bytes(b) => (b, "mp4".to_owned()),
        Input::Clip(b, kind) => (b, kind),
        Input::File(p) => match std::fs::read(&p) {
            Ok(b) => {
                let webm = p
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("webm"));
                (b, if webm { "webm" } else { "mp4" }.to_owned())
            }
            Err(e) => {
                let _ = ev.send(Ev::Failed(format!("the video cannot be read ({e})")));
                return;
            }
        },
    };
    if kind.eq_ignore_ascii_case("webm") {
        let track = match crate::webm::demux(&bytes) {
            Ok(t) => t,
            Err(e) => {
                let _ = ev.send(Ev::Failed(format!("the WebM cannot be read ({e})")));
                return;
            }
        };
        let codec = match codec_of_webm(&track, &bytes) {
            Ok(c) => c,
            Err(e) => {
                let _ = ev.send(Ev::Failed(e));
                return;
            }
        };
        let (w, h, duration) = (track.width, track.height, track.duration);
        run_track(
            &codec,
            w,
            h,
            bytes,
            track.samples,
            duration,
            cmd,
            &ev,
            "webm",
        );
        return;
    }
    // an MP4 in memory: fragmented (the shared loop over the whole bytes at once), else its sample table
    let mut probe = Fragmented::default();
    if probe.feed(&bytes).is_ok() && !probe.progressive && !probe.frags.is_empty() {
        let (tx, rx) = std::sync::mpsc::channel();
        let n = bytes.len();
        let _ = tx.send(crate::net::Stream::Data(bytes));
        let _ = tx.send(crate::net::Stream::Done {
            from: "memory",
            status: None,
            ms: 0.0,
            bytes: n,
        });
        super::stream(rx, None, cmd, &ev, &mut VtFragments::default());
        return;
    }
    run_mp4(bytes, cmd, &ev);
}

/// A progressive MP4, from its sample table.
fn run_mp4(bytes: Vec<u8>, cmd: Receiver<Cmd>, ev: &SyncSender<Ev>) {
    let Some((entry, samples, duration)) = crate::mp4::progressive_track(&bytes) else {
        let _ = ev.send(Ev::Failed(
            "the video cannot be opened (no MP4 video track this reads)".into(),
        ));
        return;
    };
    match codec_of(&entry) {
        Ok(codec) => run_track(
            &codec,
            entry.width,
            entry.height,
            bytes,
            samples,
            duration,
            cmd,
            ev,
            "mp4",
        ),
        Err(e) => {
            let _ = ev.send(Ev::Failed(e));
        }
    }
}

/// A whole track's decode loop (as mf::Reader::run on Windows), until Stop or the element is gone.
#[allow(clippy::too_many_arguments)]
fn run_track(
    codec: &Codec,
    width: u32,
    height: u32,
    data: Vec<u8>,
    samples: Vec<VSample>,
    duration: f64,
    cmd: Receiver<Cmd>,
    ev: &SyncSender<Ev>,
    what: &str,
) {
    let session = match Session::new(codec, width, height) {
        Ok(s) => s,
        Err(e) => {
            let _ = ev.send(Ev::Failed(format!("the video cannot be opened ({e})")));
            return;
        }
    };
    log_session(&session, what);
    let (hardware, width, height) = (session.hardware, session.width, session.height);
    let mut seg = VtSeg::new(Rc::new(RefCell::new(session)), data, samples);
    if ev
        .send(Ev::Opened {
            width,
            height,
            duration,
            hardware,
        })
        .is_err()
    {
        return;
    }
    let (mut gen, mut skip, mut ended) = (0u32, None::<f64>, false);
    loop {
        let next = if ended {
            match cmd.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else {
            cmd.try_recv().ok()
        };
        let mut c = next;
        while let Some(x) = c {
            match x {
                Cmd::Stop => return,
                Cmd::Seek(t, g) => {
                    seg.seek(t);
                    gen = g;
                    skip = Some(t);
                    ended = false;
                }
            }
            c = cmd.try_recv().ok();
        }
        if ended {
            continue;
        }
        match seg.next(&mut skip) {
            Ok(Some(f)) => match send_frame(ev, &cmd, Ev::Frame(gen, f)) {
                Err(()) | Ok(Some(Cmd::Stop)) => return,
                Ok(Some(Cmd::Seek(t, g))) => {
                    seg.seek(t);
                    gen = g;
                    skip = Some(t);
                }
                Ok(None) => {}
            },
            Ok(None) => {
                ended = true;
                if ev.send(Ev::End(gen)).is_err() {
                    return;
                }
            }
            Err(e) => {
                let _ = ev.send(Ev::Failed(e));
                return;
            }
        }
    }
}

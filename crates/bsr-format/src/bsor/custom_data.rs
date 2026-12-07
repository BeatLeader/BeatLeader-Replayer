use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct HeartBeatFrame {
    pub time: f32,
    pub heartrate: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeartBeatQuest {
    pub frames: Vec<HeartBeatFrame>,
    pub device: String,
}

/// "HeartBeatQuest" version 1.
pub(crate) fn decode_heart_beat(data: &[u8]) -> Option<HeartBeatQuest> {
    let mut reader = Reader::new(data);
    (|| -> Result<Option<HeartBeatQuest>, Eof> {
        if reader.i32()? != 1 {
            return Ok(None);
        }
        let count = reader.i32()?.max(0) as usize;
        let mut frames = Vec::with_capacity(count.min(reader.remaining() / 8 + 1));
        for _ in 0..count {
            frames.push(HeartBeatFrame {
                time: reader.f32()?,
                heartrate: reader.i32()?,
            });
        }
        Ok(Some(HeartBeatQuest {
            frames,
            device: reader.string()?,
        }))
    })()
    .ok()
    .flatten()
}

const EYE_GAZE: u8 = 1;

const EYE_LEFT_CLOSED: u8 = 2;

const EYE_RIGHT_CLOSED: u8 = 4;

const EYE_GAZE_FROM_OPENXR: u8 = 8;

const EYE_TRACKING_VERSION: u8 = 2;

const EYE_SAMPLE_SIZE: usize = 4 + 1 + 3 * 4 + 2 * 4;

#[derive(Clone, Debug, PartialEq)]
pub struct GazeSample {
    pub time: f32,
    pub direction: Vec3,
    pub from_openxr: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EyelidSample {
    pub time: f32,
    pub left: f32,
    pub right: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EyeTracking {
    pub source: String,
    pub runtime: String,
    pub gaze_pose_prediction: f32,
    pub gaze: Vec<GazeSample>,
    pub eyelids: Vec<EyelidSample>,
}

/// "EyeTracking" version 2. An eyelid sample with one eye missing takes the other eye's value for it.
pub fn decode_eye_tracking(data: &[u8]) -> Option<EyeTracking> {
    let mut reader = Reader::new(data);
    (|| -> Result<Option<EyeTracking>, Eof> {
        if reader.u8()? != EYE_TRACKING_VERSION {
            return Ok(None);
        }
        let source = reader.string()?;
        let runtime = reader.string()?;
        let gaze_pose_prediction = reader.f32()?;
        let count = reader.i32()?;
        if count < 0 || count as usize * EYE_SAMPLE_SIZE > reader.remaining() {
            return Ok(None);
        }
        let mut out = EyeTracking {
            source,
            runtime,
            gaze_pose_prediction,
            gaze: Vec::new(),
            eyelids: Vec::new(),
        };
        for _ in 0..count {
            let time = reader.f32()?;
            let flags = reader.u8()?;
            let direction = reader.vec3()?;
            let left_closed = reader.f32()?;
            let right_closed = reader.f32()?;
            if flags & EYE_GAZE != 0 {
                out.gaze.push(GazeSample {
                    time,
                    direction,
                    from_openxr: flags & EYE_GAZE_FROM_OPENXR != 0,
                });
            }
            let has_left = flags & EYE_LEFT_CLOSED != 0;
            let has_right = flags & EYE_RIGHT_CLOSED != 0;
            if has_left || has_right {
                out.eyelids.push(EyelidSample {
                    time,
                    left: if has_left { left_closed } else { right_closed },
                    right: if has_right { right_closed } else { left_closed },
                });
            }
        }
        Ok(Some(out))
    })()
    .ok()
    .flatten()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrickFrame {
    pub song_time: f32,
    pub pose: Pose,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TricksReplay {
    pub version: i32,
    pub left: Vec<Vec<TrickFrame>>,
    pub right: Vec<Vec<TrickFrame>>,
}

const TRICKS_MAGIC: i32 = 1_630_166_513;

/// "reesabers:tricks-replay".
pub fn decode_tricks(data: &[u8]) -> Option<TricksReplay> {
    let mut reader = Reader::new(data);
    fn hand(reader: &mut Reader) -> Result<Vec<Vec<TrickFrame>>, Eof> {
        let segments = reader.i32()?.max(0) as usize;
        let mut out = Vec::with_capacity(segments.min(reader.remaining() / 4 + 1));
        for _ in 0..segments {
            let frames = reader.i32()?.max(0) as usize;
            let mut seg = Vec::with_capacity(frames.min(reader.remaining() / 32 + 1));
            for _ in 0..frames {
                seg.push(TrickFrame {
                    song_time: reader.f32()?,
                    pose: reader.pose()?,
                });
            }
            out.push(seg);
        }
        Ok(out)
    }
    (|| -> Result<Option<TricksReplay>, Eof> {
        if reader.i32()? != TRICKS_MAGIC {
            return Ok(None);
        }
        let version = reader.i32()?;
        let left = hand(&mut reader)?;
        let right = hand(&mut reader)?;
        Ok(Some(TricksReplay {
            version,
            left,
            right,
        }))
    })()
    .ok()
    .flatten()
}

/// AddTricksToReplay: each trick frame overrides the saber pose of the last replay frame at or before its song time.
/// Per-frame (left, right) overrides.
pub fn trick_poses(
    frames: &[Frame],
    tricks: &TricksReplay,
) -> (Vec<Option<Pose>>, Vec<Option<Pose>>) {
    fn hand(frames: &[Frame], segments: &[Vec<TrickFrame>]) -> Vec<Option<Pose>> {
        let mut out = vec![None; frames.len()];
        if frames.is_empty() {
            return out;
        }
        let mut index = 0;
        for trick in segments.iter().flatten() {
            while index < frames.len() - 1 && frames[index + 1].time <= trick.song_time {
                index += 1;
            }
            out[index] = Some(trick.pose);
        }
        out
    }
    (hand(frames, &tricks.left), hand(frames, &tricks.right))
}

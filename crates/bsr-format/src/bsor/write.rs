//! BSOR written: the inverse of the reader. Strings as an i32 byte length and UTF-8; the pauses section, its i64
//! duration, after the heights; the controller offsets and custom data sections only when the replay has them.

use super::{
    ControllerOffsets, CustomDataEntry, Frame, HeightEvent, NoteEvent, NoteEventType, PauseEvent,
    Pose, Quat, Replay, ReplayInfo, Vec3, WallEvent, FRAME_SIZE, MAGIC, SECTION_CUSTOM_DATA,
    SECTION_FRAMES, SECTION_HEIGHTS, SECTION_INFO, SECTION_NOTES, SECTION_OFFSETS, SECTION_PAUSES,
    SECTION_WALLS,
};

const NOTE_SIZE: usize = 16;
const CUT_SIZE: usize = 72;

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }

    fn bool(&mut self, v: bool) {
        self.0.push(u8::from(v));
    }

    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn len(&mut self, n: usize) {
        self.i32(n as i32);
    }

    fn string(&mut self, s: &str) {
        self.len(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }

    fn vec3(&mut self, v: Vec3) {
        for x in [v.x, v.y, v.z] {
            self.f32(x);
        }
    }

    fn quat(&mut self, q: Quat) {
        for x in [q.x, q.y, q.z, q.w] {
            self.f32(x);
        }
    }

    fn pose(&mut self, p: &Pose) {
        self.vec3(p.position);
        self.quat(p.rotation);
    }

    fn info(&mut self, info: &ReplayInfo) {
        for s in [
            &info.version,
            &info.game_version,
            &info.timestamp,
            &info.player_id,
            &info.player_name,
            &info.platform,
            &info.tracking_system,
            &info.hmd,
            &info.controller,
            &info.hash,
            &info.song_name,
            &info.mapper,
            &info.difficulty,
        ] {
            self.string(s);
        }
        self.i32(info.score);
        for s in [&info.mode, &info.environment, &info.modifiers] {
            self.string(s);
        }
        self.f32(info.jump_distance);
        self.bool(info.left_handed);
        for x in [info.height, info.start_time, info.fail_time, info.speed] {
            self.f32(x);
        }
    }

    fn frame(&mut self, f: &Frame) {
        self.f32(f.time);
        self.i32(f.fps);
        for pose in [&f.head, &f.left, &f.right] {
            self.pose(pose);
        }
    }

    fn note(&mut self, n: &NoteEvent) {
        self.i32(n.note_id);
        self.f32(n.event_time);
        self.f32(n.spawn_time);
        self.i32(match n.event_type {
            NoteEventType::Good => 0,
            NoteEventType::Bad => 1,
            NoteEventType::Miss => 2,
            NoteEventType::Bomb => 3,
            NoteEventType::Other(v) => v,
        });
        if let Some(c) = &n.cut {
            for flag in [
                c.speed_ok,
                c.direction_ok,
                c.saber_type_ok,
                c.was_cut_too_soon,
            ] {
                self.bool(flag);
            }
            self.f32(c.saber_speed);
            self.vec3(c.saber_dir);
            self.i32(c.saber_type);
            self.f32(c.time_deviation);
            self.f32(c.cut_dir_deviation);
            self.vec3(c.cut_point);
            self.vec3(c.cut_normal);
            for x in [
                c.cut_distance_to_center,
                c.cut_angle,
                c.before_cut_rating,
                c.after_cut_rating,
            ] {
                self.f32(x);
            }
        }
    }

    fn wall(&mut self, w: &WallEvent) {
        self.i32(w.wall_id);
        self.f32(w.energy);
        self.f32(w.time);
        self.f32(w.spawn_time);
    }

    fn height(&mut self, h: &HeightEvent) {
        self.f32(h.height);
        self.f32(h.time);
    }

    fn pause(&mut self, p: &PauseEvent) {
        self.i64(p.duration);
        self.f32(p.time);
    }

    fn offsets(&mut self, o: &ControllerOffsets) {
        self.pose(&o.left);
        self.pose(&o.right);
    }

    fn custom(&mut self, e: &CustomDataEntry) {
        self.string(&e.key);
        self.len(e.data.len());
        self.0.extend_from_slice(&e.data);
    }

    fn list<T>(&mut self, kind: u8, items: &[T], item: fn(&mut Writer, &T)) {
        self.u8(kind);
        self.len(items.len());
        for x in items {
            item(self, x);
        }
    }
}

/// A whole replay: magic, version 1, the info, the frames, the notes, walls, heights and pauses (each even when
/// empty), the controller offsets and the custom data when there are any.
pub fn encode(replay: &Replay) -> Vec<u8> {
    let mut w = Writer::default();
    w.i32(MAGIC);
    w.u8(1);
    w.u8(SECTION_INFO);
    w.info(&replay.info);
    w.list(SECTION_FRAMES, &replay.frames, Writer::frame);
    w.list(SECTION_NOTES, &replay.notes, Writer::note);
    w.list(SECTION_WALLS, &replay.walls, Writer::wall);
    w.list(SECTION_HEIGHTS, &replay.heights, Writer::height);
    w.list(SECTION_PAUSES, &replay.pauses, Writer::pause);
    if let Some(o) = &replay.controller_offsets {
        w.u8(SECTION_OFFSETS);
        w.offsets(o);
    }
    if !replay.custom_data.is_empty() {
        w.list(SECTION_CUSTOM_DATA, &replay.custom_data, Writer::custom);
    }
    w.0
}

/// The ReplayInfo struct alone (a live stream's info and end messages).
pub fn encode_info(info: &ReplayInfo) -> Vec<u8> {
    let mut w = Writer::default();
    w.info(info);
    w.0
}

/// Frame records without the section's type and count (a live stream's frames).
pub fn encode_frames(frames: &[Frame]) -> Vec<u8> {
    let mut w = Writer(Vec::with_capacity(frames.len() * FRAME_SIZE));
    for f in frames {
        w.frame(f);
    }
    w.0
}

/// The notes section: its type, count and records.
pub fn encode_notes(notes: &[NoteEvent]) -> Vec<u8> {
    let size = notes
        .iter()
        .map(|n| NOTE_SIZE + if n.cut.is_some() { CUT_SIZE } else { 0 })
        .sum::<usize>();
    let mut w = Writer(Vec::with_capacity(5 + size));
    w.list(SECTION_NOTES, notes, Writer::note);
    w.0
}

/// The heights section: its type, count and records.
pub fn encode_heights(heights: &[HeightEvent]) -> Vec<u8> {
    let mut w = Writer::default();
    w.list(SECTION_HEIGHTS, heights, Writer::height);
    w.0
}

#[cfg(test)]
mod tests {
    use super::super::{decode, NoteCutInfo};
    use super::*;

    #[test]
    fn decode_reads_what_encode_writes() {
        let pose = |x: f32| Pose {
            position: Vec3 {
                x,
                y: 1.5,
                z: -0.25,
            },
            rotation: Quat {
                x: 0.0,
                y: 0.5,
                z: 0.0,
                w: 0.75,
            },
        };
        let replay = Replay {
            info: ReplayInfo {
                version: "0.9.42".into(),
                player_name: "Näme".into(),
                platform: "oculus".into(),
                hash: "547697d4b7139c67e9823b7af6c7f9bc8c31b0ec".into(),
                difficulty: "Expert".into(),
                score: -5,
                mode: "Standard".into(),
                jump_distance: 17.5,
                left_handed: true,
                height: 1.7,
                ..ReplayInfo::default()
            },
            frames: vec![
                Frame {
                    time: 0.5,
                    fps: 90,
                    head: pose(0.1),
                    left: pose(0.2),
                    right: pose(0.3),
                },
                Frame {
                    time: 0.6,
                    fps: 72,
                    head: pose(0.4),
                    left: pose(0.5),
                    right: pose(0.6),
                },
            ],
            dropped_frames: 0,
            notes: vec![
                NoteEvent {
                    note_id: 31234,
                    event_time: 1.5,
                    spawn_time: 1.75,
                    event_type: NoteEventType::Bad,
                    cut: Some(NoteCutInfo {
                        speed_ok: true,
                        saber_speed: 3.5,
                        saber_type: 1,
                        cut_angle: 45.0,
                        ..NoteCutInfo::default()
                    }),
                },
                NoteEvent {
                    note_id: 3218,
                    event_time: 1.6,
                    spawn_time: 1.6,
                    event_type: NoteEventType::Miss,
                    cut: None,
                },
            ],
            walls: vec![WallEvent {
                wall_id: 201,
                energy: 0.8,
                time: 4.1,
                spawn_time: 4.0,
            }],
            heights: vec![HeightEvent {
                height: 1.65,
                time: 0.5,
            }],
            pauses: vec![PauseEvent {
                duration: 2,
                time: 6.0,
            }],
            controller_offsets: Some(ControllerOffsets {
                left: pose(0.01),
                right: pose(0.02),
            }),
            custom_data: vec![CustomDataEntry {
                key: "HeartBeatQuest".into(),
                data: vec![1, 2, 3],
            }],
        };
        let bytes = encode(&replay);
        assert_eq!(decode(&bytes).unwrap(), replay);
        let without = Replay {
            controller_offsets: None,
            custom_data: Vec::new(),
            ..replay.clone()
        };
        let short = encode(&without);
        assert_eq!(short.len(), bytes.len() - 57 - 5 - (4 + 14 + 4 + 3));
        assert_eq!(decode(&short).unwrap(), without);
    }
}

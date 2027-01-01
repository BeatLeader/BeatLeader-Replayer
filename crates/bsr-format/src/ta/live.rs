//! TA live: binary ReplayStreamPacket messages (protocols/replay_stream.proto) as BSOR.

use std::fmt;

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{js_number, to_int32};

use super::saber::{self, SaberReference};
use super::schema::live::{
    ReplayChunk, ReplayColor, ReplayCompletion, ReplayNoteEvent, ReplayPlatform, ReplayPose,
    ReplayStreamEnd, ReplayStreamPacket, ReplayStreamStart, ReplayVector3,
};
use super::scoresaber_hsv;
use super::wire::{self, WireError};
use super::{bsor_modifiers, bsor_platform, effects_filter, js_f32, quat, scheme_json, vec3};
use crate::bsor::{self, NoteCutInfo, NoteEventType, Pose, ReplayInfo};

const PROTOCOL_VERSION: u32 = 1;
const HASH_LENGTH: usize = 40;
const LEVEL_PREFIX: &str = "custom_level_";
const PLAY_SETTINGS: &str = "ta.play-settings";
// Released TA plugins stream the same payload under ScoreSaber's id
const SCORESABER_PLAY_SETTINGS: &str = "scoresaber.play-settings";
const HSV_PROFILE: &str = "ta.hsv-profile";
const MAX_HSV_PROFILE: usize = 256 << 10;

pub fn decode_packet(bytes: &[u8]) -> Result<ReplayStreamPacket, WireError> {
    wire::decode(bytes)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    NoHash,
    Version(u32),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::NoHash => write!(f, "TA start packet has no BeatSaver hash"),
            StartError::Version(v) => write!(f, "unsupported TA live version {v}"),
        }
    }
}

impl std::error::Error for StartError {}

#[derive(Clone, Debug, PartialEq)]
pub struct StartInfo {
    pub version: String,
    pub game_version: Option<String>,
    pub timestamp: String,
    /// Also the player's name.
    pub player_id: String,
    pub platform: &'static str,
    pub hash: String,
    pub difficulty: String,
    pub mode: String,
    pub environment: String,
    pub modifiers: String,
    pub jump_distance: f64,
    pub left_handed: bool,
    pub height: f64,
}

impl StartInfo {
    pub fn bsor(&self, score: f64, fail_time: f64) -> ReplayInfo {
        ReplayInfo {
            version: self.version.clone(),
            game_version: self.game_version.clone().unwrap_or_default(),
            timestamp: self.timestamp.clone(),
            player_id: self.player_id.clone(),
            player_name: self.player_id.clone(),
            platform: self.platform.to_owned(),
            hash: self.hash.clone(),
            difficulty: self.difficulty.clone(),
            score: to_int32(score),
            mode: self.mode.clone(),
            environment: self.environment.clone(),
            modifiers: self.modifiers.clone(),
            jump_distance: js_f32(self.jump_distance),
            left_handed: self.left_handed,
            height: js_f32(self.height),
            fail_time: js_f32(fail_time),
            ..ReplayInfo::default()
        }
    }

    /// The page's object: BSOR's ReplayInfo names (`playerID`), no tracking system, HMD or controller; BSOR's speed
    /// is the practice speed, which TA streams lack, so the modifiers decide.
    pub fn to_json(&self) -> Json {
        let text = |s: &str| Json::Str(s.to_owned());
        let mut object = vec![("version", text(&self.version))];
        if let Some(v) = &self.game_version {
            object.push(("gameVersion", text(v)));
        }
        object.extend([
            ("timestamp", text(&self.timestamp)),
            ("playerID", text(&self.player_id)),
            ("playerName", text(&self.player_id)),
            ("platform", text(self.platform)),
            ("hash", text(&self.hash)),
            ("songName", text("")),
            ("mapper", text("")),
            ("difficulty", text(&self.difficulty)),
            ("mode", text(&self.mode)),
            ("environment", text(&self.environment)),
            ("modifiers", text(&self.modifiers)),
            ("jumpDistance", Json::Num(self.jump_distance)),
            ("leftHanded", Json::Bool(self.left_handed)),
            ("height", Json::Num(self.height)),
            ("startTime", Json::Num(0.0)),
            ("failTime", Json::Num(0.0)),
            ("speed", Json::Num(0.0)),
            ("score", Json::Num(0.0)),
        ]);
        Json::Obj(object.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }
}

/// TA's difficulty values (the game's BeatmapDifficulty serialized: 1, 3, 5, 7, 9).
fn difficulty_name(value: i32) -> Option<&'static str> {
    match value {
        1 => Some("Easy"),
        3 => Some("Normal"),
        5 => Some("Hard"),
        7 => Some("Expert"),
        9 => Some("ExpertPlus"),
        _ => None,
    }
}

/// `value || fallback` of JavaScript numbers.
fn or(value: f32, fallback: f64) -> f64 {
    if value == 0.0 || value.is_nan() {
        fallback
    } else {
        f64::from(value)
    }
}

fn first_text<'s>(texts: &[&'s str]) -> &'s str {
    texts.iter().copied().find(|t| !t.is_empty()).unwrap_or("")
}

impl ReplayStreamPacket {
    pub fn target(&self) -> &str {
        let start = self.start.as_ref().and_then(|s| s.player.as_ref());
        first_text(&[&self.player_id, start.map_or("", |p| p.player_id.as_str())])
    }

    pub fn sequence(&self) -> Option<u64> {
        let chunk = self.chunk.as_ref().map(|c| &c.cursor);
        let end = self.end.as_ref().map(|e| &e.cursor);
        chunk.or(end)?.as_ref().map(|c| c.sequence)
    }
}

impl ReplayStreamStart {
    pub fn info(&self, player_id: &str) -> Result<StartInfo, StartError> {
        let beatmap = self.beatmap.clone().unwrap_or_default();
        let metadata = self.replay_metadata.clone().unwrap_or_default();
        let player = self.player.as_ref();
        let level = first_text(&[&beatmap.map_hash, &metadata.level_id, &beatmap.level_id]);
        let hash = match level.get(..LEVEL_PREFIX.len()) {
            Some(prefix) if prefix.eq_ignore_ascii_case(LEVEL_PREFIX) => {
                &level[LEVEL_PREFIX.len()..]
            }
            _ => level,
        };
        let hash = hash
            .get(..HASH_LENGTH)
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(StartError::NoHash)?;
        if self.protocol_version > PROTOCOL_VERSION {
            return Err(StartError::Version(self.protocol_version));
        }
        let platform = match player.map(|p| p.platform) {
            Some(ReplayPlatform::Steam) => "steam",
            Some(ReplayPlatform::OculusPc) => "oculuspc",
            Some(ReplayPlatform::MetaQuest) => "oculus",
            _ => &metadata.platform,
        };
        let difficulty = match beatmap.difficulty_name.as_str() {
            "" => difficulty_name(if beatmap.difficulty != 0 {
                beatmap.difficulty
            } else {
                metadata.difficulty
            })
            .unwrap_or("ExpertPlus")
            .to_owned(),
            name => name.to_owned(),
        };
        let mode = first_text(&[
            &beatmap.characteristic,
            &metadata.characteristic,
            "Standard",
        ]);
        let mode = match mode.get(..4) {
            Some(solo) if solo.eq_ignore_ascii_case("solo") => &mode[4..],
            _ => mode,
        };
        let server = self.server_start_time_unix_ms;
        let start_ms = if server != 0 {
            server
        } else {
            self.client_start_time_unix_ms
        };
        Ok(StartInfo {
            version: first_text(&[&metadata.replay_version, "TA live"]).to_owned(),
            game_version: if metadata.game_version.is_empty() {
                player.map(|p| p.game_version.clone())
            } else {
                Some(metadata.game_version.clone())
            },
            timestamp: js_number((start_ms as f64 / 1000.0).floor()),
            player_id: first_text(&[player.map_or("", |p| p.player_id.as_str()), player_id])
                .to_owned(),
            platform: bsor_platform(platform),
            hash: hash.to_owned(),
            difficulty,
            mode: mode.to_owned(),
            environment: metadata.environment,
            modifiers: bsor_modifiers(if beatmap.modifiers.is_empty() {
                &metadata.modifiers
            } else {
                &beatmap.modifiers
            }),
            jump_distance: or(metadata.jump_distance, 0.0),
            left_handed: metadata.left_handed,
            height: or(metadata.initial_height, 1.7),
        })
    }

    /// The player's whole color scheme from the play settings extension, else the saber colors of the metadata.
    pub fn colors_json(&self) -> Option<String> {
        let settings = [PLAY_SETTINGS, SCORESABER_PLAY_SETTINGS];
        if let Some(scheme) = settings
            .iter()
            .find_map(|id| self.extension(id).and_then(play_settings_colors))
        {
            return Some(scheme);
        }
        let metadata = self.replay_metadata.as_ref()?;
        let rgba = |c: &Option<ReplayColor>| c.as_ref().map(|c| [c.r, c.g, c.b, c.a]);
        let colors = [
            rgba(&metadata.left_saber_color),
            rgba(&metadata.right_saber_color),
        ];
        let mut scheme = [None; 9];
        scheme[..2].copy_from_slice(&colors);
        Some(scheme_json(scheme, None))
    }

    /// The player's environment effects for this difficulty from the play settings extension, as the viewer's
    /// filter: all effects 0, strobe filter 1, none 2.
    pub fn effects_preset(&self) -> Option<i32> {
        [PLAY_SETTINGS, SCORESABER_PLAY_SETTINGS]
            .iter()
            .find_map(|id| self.extension(id).and_then(play_settings_effects))
            .and_then(effects_filter)
    }

    /// The HitScoreVisualizer profile the player shares, as it is on disk, else as a released TA plugin encodes it.
    pub fn hsv_json(&self) -> Option<String> {
        self.hsv_profile()
            .or_else(|| scoresaber_hsv::profile_json(self.extension(scoresaber_hsv::EXTENSION)?))
    }

    fn hsv_profile(&self) -> Option<String> {
        let bytes = self
            .extension(HSV_PROFILE)
            .filter(|b| b.len() <= MAX_HSV_PROFILE)?;
        let text = std::str::from_utf8(bytes).ok()?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        json::parse(text).ok()?.as_object()?;
        Some(text.to_owned())
    }

    pub fn saber(&self) -> Option<SaberReference> {
        SaberReference::from_extension(self.extension(saber::LIVE_EXTENSION)?)
    }

    /// The payload of the last extension with this id.
    fn extension(&self, id: &str) -> Option<&[u8]> {
        self.replay_extensions
            .iter()
            .rev()
            .find(|e| e.id == id)
            .map(|e| e.payload.as_slice())
    }
}

/// The colors of TA's play settings extension (ReplayPlaySettings.cs): a version and the jump distance as floats,
/// nine colors each as a presence byte and four floats, then whether the environment supports boost colors.
fn play_settings_colors(payload: &[u8]) -> Option<String> {
    let mut reader = LittleEndian {
        bytes: payload,
        at: 0,
    };
    if reader.float()? != 1.0 {
        return None;
    }
    reader.float()?;

    let mut colors = [None; 9];
    for color in &mut colors {
        if reader.byte()? != 0 {
            let rgba = [
                reader.float()?,
                reader.float()?,
                reader.float()?,
                reader.float()?,
            ];
            *color = rgba.iter().all(|c| c.is_finite()).then_some(rgba);
        }
    }
    let boost = reader.byte()? != 0;

    colors[..2]
        .iter()
        .all(Option::is_some)
        .then(|| scheme_json(colors, Some(boost)))
}

/// The effects preset of the same payload, after the colors: the environment's name, the default and Expert+
/// presets, then the one the played difficulty uses.
fn play_settings_effects(payload: &[u8]) -> Option<i32> {
    let mut reader = LittleEndian {
        bytes: payload,
        at: 0,
    };
    if reader.float()? != 1.0 {
        return None;
    }
    reader.float()?;
    for _ in 0..9 {
        if reader.byte()? != 0 {
            reader.skip(16)?;
        }
    }
    reader.byte()?;
    let name = reader.int()?;
    reader.skip(usize::try_from(name).ok()?)?;
    reader.int()?;
    reader.int()?;
    reader.int()
}

struct LittleEndian<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl LittleEndian<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = self.bytes.get(self.at..self.at + N)?;
        self.at += N;
        bytes.try_into().ok()
    }

    fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|[b]| b)
    }

    fn float(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }

    fn int(&mut self) -> Option<i32> {
        self.take().map(i32::from_le_bytes)
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        let end = self.at.checked_add(count)?;
        (end <= self.bytes.len()).then(|| self.at = end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pause {
    pub time: f32,
    pub paused: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChunkRecords {
    pub frames: Vec<u8>,
    pub frame_count: usize,
    pub first_time: Option<f32>,
    pub sections: Vec<Vec<u8>>,
    pub pauses: Vec<Pause>,
    /// The song time of the chunk's earliest cut, miss or bomb: cuts arrive once scored, behind the frames.
    pub earliest_note: Option<f32>,
}

fn vector(v: Option<&ReplayVector3>) -> bsor::Vec3 {
    v.map_or_else(bsor::Vec3::default, |v| vec3(v.x, v.y, v.z))
}

fn pose(p: Option<&ReplayPose>) -> Pose {
    Pose {
        position: vector(p.and_then(|p| p.position.as_ref())),
        rotation: p
            .and_then(|p| p.rotation.as_ref())
            .map_or_else(|| quat(0.0, 0.0, 0.0, 1.0), |q| quat(q.x, q.y, q.z, q.w)),
    }
}

fn note(n: &ReplayNoteEvent) -> bsor::NoteEvent {
    let kind = n.event_type.value();
    let id = n.note_id.as_ref();
    let f = |v: f32| js_f32(f64::from(v));
    bsor::NoteEvent {
        // TA's identities match by time, cell, color and direction (the loaded map supplies scoring types)
        note_id: id.map_or(0, |id| {
            to_int32(
                f64::from(id.line_index) * 1000.0
                    + f64::from(id.line_layer) * 100.0
                    + f64::from(id.color_type) * 10.0
                    + f64::from(id.cut_direction),
            )
        }),
        event_time: f(n.time_seconds),
        spawn_time: id.map_or(0.0, |id| f(id.time_seconds)),
        event_type: NoteEventType::from_raw(kind - 1),
        // TA's schema has no speed or early-cut flags: speed is always OK, the cut never too soon
        cut: matches!(kind, 1 | 2).then(|| NoteCutInfo {
            speed_ok: true,
            direction_ok: n.direction_ok,
            saber_type_ok: id.is_some_and(|id| id.color_type == n.saber_type),
            was_cut_too_soon: false,
            saber_speed: f(n.saber_speed),
            saber_dir: vector(n.saber_direction.as_ref()),
            saber_type: n.saber_type,
            time_deviation: f(n.time_deviation),
            cut_dir_deviation: f(n.cut_direction_deviation),
            cut_point: vector(n.cut_point.as_ref()),
            cut_normal: vector(n.cut_normal.as_ref()),
            cut_distance_to_center: f(n.cut_distance_to_center),
            cut_angle: f(n.cut_angle),
            before_cut_rating: f(n.before_cut_rating),
            after_cut_rating: f(n.after_cut_rating),
        }),
    }
}

impl ReplayChunk {
    pub fn records(&self) -> ChunkRecords {
        let Some(events) = &self.events else {
            return ChunkRecords::default();
        };
        let frames: Vec<bsor::Frame> = events
            .pose_frames
            .iter()
            .filter(|f| f.time_seconds.is_finite())
            .map(|f| bsor::Frame {
                time: js_f32(f64::from(f.time_seconds)),
                fps: f.fps,
                head: pose(f.head.as_ref()),
                left: pose(f.left.as_ref()),
                right: pose(f.right.as_ref()),
            })
            .collect();
        let notes: Vec<bsor::NoteEvent> = events
            .note_events
            .iter()
            .filter(|n| matches!(n.event_type.value(), 1..=4))
            .map(note)
            .collect();
        let heights: Vec<bsor::HeightEvent> = events
            .height_events
            .iter()
            .map(|h| bsor::HeightEvent {
                height: js_f32(f64::from(h.height)),
                time: js_f32(f64::from(h.time_seconds)),
            })
            .collect();
        let earliest_note = notes
            .iter()
            .map(|n| n.event_time)
            .filter(|t| t.is_finite())
            .reduce(f32::min);
        let mut sections = Vec::new();
        if !notes.is_empty() {
            sections.push(bsor::encode_notes(&notes));
        }
        if !heights.is_empty() {
            sections.push(bsor::encode_heights(&heights));
        }
        ChunkRecords {
            frames: bsor::encode_frames(&frames),
            frame_count: frames.len(),
            first_time: events
                .pose_frames
                .iter()
                .find(|f| f.time_seconds.is_finite())
                .map(|f| f.time_seconds),
            sections,
            pauses: events
                .pause_events
                .iter()
                .filter(|p| p.time_seconds.is_finite())
                .map(|p| Pause {
                    time: p.time_seconds,
                    paused: p.paused,
                })
                .collect(),
            earliest_note,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamEnd {
    pub score: u32,
    /// The player's end code: 1 passed, 2 failed, 4 quit, 0 otherwise.
    pub completion: u8,
    pub fail_time: f64,
}

impl ReplayStreamEnd {
    pub fn summary(&self) -> StreamEnd {
        StreamEnd {
            score: self.score.as_ref().map_or(0, |s| s.score),
            completion: match self.completion {
                ReplayCompletion::Passed => 1,
                ReplayCompletion::Failed => 2,
                ReplayCompletion::Quit => 4,
                _ => 0,
            },
            fail_time: if self.completion == ReplayCompletion::Failed {
                self.cursor.as_ref().map_or(0, |c| c.song_time_ms) as f64 / 1000.0
            } else {
                0.0
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ta::schema::live::ReplayExtension;

    fn start(extensions: &[(&str, Vec<u8>)]) -> ReplayStreamStart {
        ReplayStreamStart {
            replay_metadata: Some(Default::default()),
            replay_extensions: extensions
                .iter()
                .map(|(id, payload)| ReplayExtension {
                    id: id.to_string(),
                    version: 1,
                    payload: payload.clone(),
                })
                .collect(),
            ..Default::default()
        }
    }

    fn play_settings(colors: &[Option<[f32; 4]>]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(1f32.to_le_bytes());
        out.extend(20f32.to_le_bytes());
        for color in colors {
            match color {
                Some(rgba) => {
                    out.push(1);
                    rgba.iter().for_each(|c| out.extend(c.to_le_bytes()));
                }
                None => out.push(0),
            }
        }
        out.push(1);
        out
    }

    fn with_effects(mut settings: Vec<u8>, current: i32) -> Vec<u8> {
        let environment = b"TheFirstEnvironment";
        settings.extend((environment.len() as i32).to_le_bytes());
        settings.extend(environment);
        for preset in [0, 2, current] {
            settings.extend(preset.to_le_bytes());
        }
        settings.extend(b"rest of the settings");
        settings
    }

    #[test]
    fn play_settings_colors() {
        let red = Some([1.0, 0.0, 0.0, 1.0]);
        let blue = Some([0.0, 0.0, 1.0, 1.0]);
        let colors = [red, blue, None, red, blue, None, red, blue, None];
        let json = start(&[(PLAY_SETTINGS, play_settings(&colors))])
            .colors_json()
            .unwrap();
        let value = json::parse(&json).unwrap();

        assert!(value.get("obstacle").is_none());
        assert_eq!(value.get("environment1Boost"), value.get("saberB"));
        assert_eq!(
            value.get("supportsEnvironmentBoost"),
            Some(&Json::Bool(true))
        );

        let truncated = play_settings(&colors)[..30].to_vec();
        assert_eq!(
            start(&[(PLAY_SETTINGS, truncated)])
                .colors_json()
                .as_deref(),
            Some("{}")
        );
    }

    #[test]
    fn effects_preset() {
        let red = Some([1.0, 0.0, 0.0, 1.0]);
        let colors = [red, red, None, red, None, None, None, None, None];
        let preset = |payload: Vec<u8>| start(&[(PLAY_SETTINGS, payload)]).effects_preset();

        assert_eq!(preset(with_effects(play_settings(&colors), 1)), Some(1));
        assert_eq!(preset(with_effects(play_settings(&colors), 10)), Some(2));
        assert_eq!(preset(with_effects(play_settings(&colors), 2)), None);
        assert_eq!(preset(play_settings(&colors)), None);
        assert_eq!(start(&[]).effects_preset(), None);
    }

    #[test]
    fn hsv_profile() {
        let profile = br#"{"majorVersion":3,"judgments":[]}"#.to_vec();
        let start_with = |payload: &[u8]| start(&[(HSV_PROFILE, payload.to_vec())]).hsv_json();

        assert_eq!(
            start_with(&profile).as_deref(),
            Some(r#"{"majorVersion":3,"judgments":[]}"#)
        );
        assert_eq!(start_with(b"[1, 2]"), None);
        assert_eq!(start_with(b"\x01\x02 not JSON"), None);
        assert_eq!(start(&[]).hsv_json(), None);
    }

    #[test]
    fn released_plugin_extensions() {
        let red = Some([1.0, 0.0, 0.0, 1.0]);
        let blue = Some([0.0, 0.0, 1.0, 1.0]);
        let green = Some([0.0, 1.0, 0.0, 1.0]);
        let scheme = |left| [left, blue, None, red, blue, None, red, blue, None];
        let colors = |start: ReplayStreamStart| json::parse(&start.colors_json().unwrap()).unwrap();

        let legacy = colors(start(&[(
            SCORESABER_PLAY_SETTINGS,
            play_settings(&scheme(red)),
        )]));
        assert_eq!(legacy.get("environment0"), legacy.get("saberA"));
        let both = colors(start(&[
            (SCORESABER_PLAY_SETTINGS, play_settings(&scheme(red))),
            (PLAY_SETTINGS, play_settings(&scheme(green))),
        ]));
        assert_ne!(both.get("saberA"), both.get("environment0"));

        // ScoreSaber's codec: version 3.4.0, Format, no flags, precision 1 and offset 2, one judgment, nothing else
        let mut codec = vec![3, 4, 0, 1, 0, 1, 2, 1];
        codec.extend(115u16.to_le_bytes());
        codec.extend(2u16.to_le_bytes());
        codec.extend(b"%s");
        codec.extend([255, 255, 255, 255, 0]);
        codec.extend([0; 7]);
        let profile = br#"{"majorVersion":3,"judgments":[]}"#.to_vec();
        let encoded = start(&[(scoresaber_hsv::EXTENSION, codec.clone())])
            .hsv_json()
            .unwrap();
        assert!(encoded.contains(r#""threshold":115"#));
        assert_eq!(
            start(&[
                (scoresaber_hsv::EXTENSION, codec),
                (HSV_PROFILE, profile.clone())
            ])
            .hsv_json()
            .as_deref(),
            Some(r#"{"majorVersion":3,"judgments":[]}"#)
        );
    }

    #[test]
    fn saber_extension() {
        let payload = br#"{"guid":"d1945aaa-1a84-88ff-b612-89092f0e0cc2","endpoint":"https://ta.example/api/sabers/"}"#;
        let saber = start(&[(saber::LIVE_EXTENSION, payload.to_vec())])
            .saber()
            .unwrap();

        assert_eq!(
            saber.url,
            "https://ta.example/api/sabers/d1945aaa-1a84-88ff-b612-89092f0e0cc2"
        );
        assert_eq!(start(&[]).saber(), None);
    }
}

//! Level setup: the played difficulty + the replay -> every spawnable object with its spawn data, the movement model,
//! and each object's replay result (when BeatLeader's replayer cuts it).
//!
//! The game's order: the loaders' objects (BpmTimeProcessor times, RotationTimeProcessor or v4.1 rotations),
//! BeatmapObjectsInTimeRowProcessor, the gameplay modifiers and the left-handed mirror, then the spawn data taken at
//! each object's spawn moment, chain links from BurstSliderSpawner.

use bsr_format::beatmap::{Beatmap, ColorType, MapVersion, NoteKind};
use bsr_format::bsor::{NoteEventType, Replay};
use bsr_format::{BpmTimeline, LoadedMap};
use glam::{Quat, Vec2, Vec3};

use std::sync::Arc;

use crate::arcs::{build_arc_path, ArcPath};
use crate::heck::{Heck, ProviderInputs};
use crate::mapping_extensions::{self as mx, Me};
use crate::movement::{
    half_jump_duration_in_beats, highest_jump_y, note_jump_movement_speed, Movement, MovementModel,
    NjsEventTime, NoteJumpValue, AVOID_MARK_TIME_OFFSET, MAX_HALF_JUMP_DISTANCE, MISSED_TIME_OFFSET, MOVE_DURATION, NOTE_Z_OFFSET,
    OBSTACLE_TOP_POS_Y, OBSTACLE_VERTICAL_OFFSET, START_HALF_JUMP_BEATS, VERTICAL_OBSTACLE_POS_Y,
};
use crate::noodle::{ChromaObject, NoodleObject, ObjectMovement};
use crate::replay::ReplayTrack;
use crate::timerow::{cut_direction_angle, feed_order, process_noodle, process_with, GameplayType, NoodleRowNote, NoodleRowSlider, RowItem, RowNote, RowSlider, ScoringType, CUT_ANY};
use crate::umath::{d, euler_deg, round_to_int, signed_angle2_deg, st, wrap360, yaw_deg};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JumpSetting {
    /// The jump distance BeatLeader recorded when it is > 5: a fixed half jump duration JD / (2 · base NJS)
    /// (NoteJumpValueType.JumpDuration), which is what the game runs under BeatLeader's replayer, NJS events included.
    Replay,
    /// The map's dynamic jump (BeatOffset with the difficulty's offset).
    Map,
    /// A fixed jump distance in metres.
    Distance(f32),
    /// The game's Dynamic note jump: BeatOffset(the difficulty's offset + the player's).
    BeatOffset(f32),
    /// The game's Static note jump: a fixed half jump duration in seconds.
    Duration(f32),
}

#[derive(Clone)]
pub struct Options {
    pub jump: JumpSetting,
    /// Apply the replay's gameplay modifiers (NA, NB, NO, SC, DA, GN).
    pub apply_modifiers: bool,
    /// Left-handed mirroring: None = mirror when more than 10 % of the replay's notes match no map note and mirroring
    /// matches more; Some(x) = forced.
    pub mirror: Option<bool>,
    /// How long recent cut events stay in [`crate::FrameState::cuts`] (seconds of song time).
    pub cut_history: f32,
    /// pcref harness only, not game behaviour in play: a capture freeze, where NoteJump's look recursion converges
    /// toward its fixed point.
    pub harness_freeze: Option<HarnessFreeze>,
    /// Chroma's player settings; the default is the mod's (all off).
    pub chroma: ChromaSettings,
    /// A map preview: the replay is a stand-in player's, its cuts the level's own perfect cuts, and no arc follows a
    /// saber.
    pub preview: bool,
    /// A map preview's Zen Mode (BeatmapDataZenModeTransform).
    pub zen: Option<crate::preview::ZenMode>,
}

impl std::fmt::Debug for Options {
    /// The derived form with the later fields only when set (the setup digests' text stays as before).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Options");
        d.field("jump", &self.jump)
            .field("apply_modifiers", &self.apply_modifiers)
            .field("mirror", &self.mirror)
            .field("cut_history", &self.cut_history)
            .field("harness_freeze", &self.harness_freeze);
        if self.chroma != ChromaSettings::default() {
            d.field("chroma", &self.chroma);
        }
        if self.preview {
            d.field("preview", &self.preview);
        }
        if let Some(zen) = &self.zen {
            d.field("zen", zen);
        }
        d.finish()
    }
}

/// A pcref capture freeze (see [`Options::harness_freeze`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarnessFreeze {
    /// The crossing frame's song time.
    pub time: f32,
    /// NoteJump updates at the frozen time before the state of interest.
    pub frames: u32,
    /// A rewound capture (BeatLeader Rewind): the live notes were re-created at the shot, so the recursion starts from
    /// identity instead of the played history.
    pub rewound: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { jump: JumpSetting::Replay, apply_modifiers: true, mirror: None, cut_history: 1.0, harness_freeze: None, chroma: ChromaSettings::default(), preview: false, zen: None }
    }
}

/// The replay's gameplay modifiers that change what is spawned or how it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modifiers {
    /// NA: every note is Any.
    pub no_arrows: bool,
    pub no_bombs: bool,
    pub no_obstacles: bool,
    /// SC: notesUniformScale 0.5.
    pub small_cubes: bool,
    pub disappearing_arrows: bool,
    pub ghost_notes: bool,
}

impl Modifiers {
    pub fn parse(s: &str) -> Modifiers {
        let has = |m: &str| s.split(',').any(|x| x.trim() == m);
        Modifiers {
            no_arrows: has("NA"),
            no_bombs: has("NB"),
            no_obstacles: has("NO"),
            small_cubes: has("SC"),
            disappearing_arrows: has("DA"),
            ghost_notes: has("GN"),
        }
    }
}

/// NoteVisualModifierType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualModifier {
    Normal,
    DisappearingArrow,
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteResult {
    /// No replay event (fake, bomb not hit, unmatched).
    None,
    Good,
    Bad,
    Miss,
    /// A bomb hit.
    Bomb,
}

/// Noodle Extensions' and Chroma's per-object data; None on maps that do not activate the mods.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectOverrides {
    pub noodle: Option<Box<crate::noodle::NoodleObject>>,
    pub chroma: Option<Box<crate::noodle::ChromaObject>>,
}

impl ObjectOverrides {
    pub fn tracks(&self) -> &[u32] {
        self.noodle.as_ref().map_or(&[], |n| n.tracks.as_slice())
    }

    /// The static Chroma color.
    pub fn color(&self) -> Option<glam::Vec4> {
        self.chroma.as_ref().and_then(|c| c.color)
    }
}

/// Chroma's player settings (its gameplay setup tab), read when the level starts. All false = Chroma's defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChromaSettings {
    /// Disable Chroma Events: a difficulty that REQUIRES "Chroma" still runs it; one that only suggests it (or the
    /// legacy "Chroma Lighting Events") gets no Chroma at all (no light ids, colors or environment enhancements).
    pub events_disabled: bool,
    /// Disable Environment Enhancements: no `environment` entries, v2 LegacyEnvironmentRemoval or `materials`. Every
    /// Chroma lighting feature, object colors, Heck's tracks and the GradientBackground removal still apply.
    pub environment_disabled: bool,
    /// Disable Note Coloring: color notes and chain links skip their static Chroma color (bombs keep theirs) and no
    /// note or bomb takes an animated color; the spawn flash, cut effects, debris and saber recolor follow the scheme.
    /// Arcs and walls keep their Chroma colors.
    pub note_colors_disabled: bool,
}

/// Which mods the difficulty activates (Heck ModuleManager over the info's capabilities and Chroma's settings).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub noodle: bool,
    pub chroma: bool,
    /// Disable Note Coloring on a Chroma difficulty.
    pub no_note_colors: bool,
    pub me: Me,
}

impl std::fmt::Debug for Mods {
    /// The derived form; `no_note_colors` and `me` only when set (the setup digests' text stays as before).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Mods");
        d.field("noodle", &self.noodle).field("chroma", &self.chroma);
        if self.no_note_colors {
            d.field("no_note_colors", &self.no_note_colors);
        }
        if self.me.installed {
            d.field("me", &self.me);
        }
        d.finish()
    }
}

impl Mods {
    pub fn of(map: &LoadedMap, chroma: &ChromaSettings) -> Mods {
        let req = map.difficulty.requirements(map.info.format);
        let sug = map.difficulty.suggestions(map.info.format);
        let on = Self::chroma_runs(&req, &sug, chroma);
        Mods { noodle: req.iter().any(|s| s == "Noodle Extensions"), chroma: on, no_note_colors: on && chroma.note_colors_disabled, me: Me::of(&req) }
    }

    /// Chroma's FeaturesModule.Condition: "Chroma" required, or "Chroma" suggested / the legacy "Chroma Lighting Events"
    /// required or suggested without Disable Chroma Events.
    pub fn chroma_runs(requirements: &[String], suggestions: &[String], chroma: &ChromaSettings) -> bool {
        let legacy = |l: &[String]| l.iter().any(|s| s == "Chroma Lighting Events");
        let offered = suggestions.iter().any(|s| s == "Chroma") || legacy(requirements) || legacy(suggestions);
        requirements.iter().any(|s| s == "Chroma") || (offered && !chroma.events_disabled)
    }

    pub fn heck(self) -> bool {
        self.noodle || self.chroma
    }
}

/// NoteSpawnData + what NoteMovement.Init / NoteJump.Init derive from it.
#[derive(Clone, Copy, Debug)]
pub struct NoteSpawn {
    pub jump_offset_y: f32,
    /// moveStartOffset = moveEndOffset (+ _zOffset): the floor movement and the jump start (the flip lane for a rabbit
    /// jump).
    pub move_offset: Vec3,
    /// jumpEndOffset (+ _zOffset): the note's own lane.
    pub jump_end_offset: Vec3,
    pub gravity_base: f32,
    /// Lane space; the start rotation is identity.
    pub end_rotation: Quat,
    pub middle_rotation: Quat,
    pub y_avoidance: f32,
    pub world_rotation: Quat,
    pub inverse_world_rotation: Quat,
    pub rotate_towards_player: bool,
    /// SC: 0.5.
    pub uniform_scale: f32,
    pub visual: VisualModifier,
    /// DisappearingArrowControllerBase min / max distance (DA, GN).
    pub disappear_min: f32,
    pub disappear_max: f32,
}

/// A spawnable note: color note, bomb, chain head or chain link.
#[derive(Clone, Debug)]
pub struct NoteDef {
    pub gameplay: GameplayType,
    pub scoring: ScoringType,
    pub color: ColorType,
    /// 0 up .. 7 down-right, 8 any, 9 none.
    pub cut_direction: i32,
    pub beat: f32,
    pub time: f32,
    pub line_index: i32,
    pub line_layer: i32,
    pub before_jump_layer: i32,
    pub flip_line_index: i32,
    pub flip_y_side: f32,
    pub angle_offset: f32,
    /// 90/360 lane rotation in degrees (game sign, Unity yaw).
    pub rotation: i32,
    pub fake: bool,
    /// The chain this note heads or belongs to, and the slice index (head 0).
    pub chain: Option<u32>,
    pub slice_index: i32,
    /// time - spawnAheadTime, at least 0; chain links spawn with their chain.
    pub spawn_time: f32,
    /// NoteData.timeToPrevColorNote (chain links: the slice fraction × half the chain's duration).
    pub time_to_prev_color_note: f32,
    pub spawn: NoteSpawn,
    /// Index into [`ReplayTrack::events`].
    pub replay_event: Option<u32>,
    pub result: NoteResult,
    /// The frame song time BeatLeader's replayer cuts it (good / bad cuts, bomb hits); infinity otherwise.
    pub cut_at: f32,
    /// An upper bound of its life: min(cut_at, the end of its jump).
    pub end_bound: f32,
    pub overrides: ObjectOverrides,
}

#[derive(Clone, Debug)]
pub struct ObstacleDef {
    /// Visibility classes computed once from the source object and its tracks, never from an animated frame.
    pub decorative: bool,
    pub non_interactable: bool,
    pub beat: f32,
    pub time: f32,
    pub duration: f32,
    pub line_index: i32,
    pub line_layer: i32,
    /// In lanes and layers as the map gives them (signed).
    pub width: i32,
    pub height: i32,
    pub rotation: i32,
    pub fake: bool,
    pub spawn_time: f32,
    pub jump_offset_y: f32,
    /// ObstacleSpawnData.moveOffset: x = the wall's centre, y = its bottom.
    pub move_offset: Vec3,
    /// Metres; negative sizes keep their sign, like the game's StretchableObstacle.
    pub obstacle_width: f32,
    pub obstacle_height: f32,
    /// ObstacleController.Init's _length (the movement at the spawn).
    pub init_length: f32,
    pub world_rotation: Quat,
    pub end_bound: f32,
    pub overrides: ObjectOverrides,
}

/// The 4-lane grid's half width in metres (lane centres at (i - 1.5) · 0.6).
pub const GRID_HALF_WIDTH: f32 = 1.2;

/// Whether a non-fake wall can become interactable during playback: either it lacks `uninteractable: true`,
/// its own animation drives `interactable`, or one of its tracks animates `interactable`.
pub fn wall_can_become_interactable(noodle: Option<&crate::noodle::NoodleObject>, heck: Option<&Heck>) -> bool {
    let Some(n) = noodle else {
        return true;
    };
    if !n.uninteractable {
        return true;
    }
    if n.anim[crate::heck::PathProp::Interactable as usize].is_some() {
        return true;
    }
    if let Some(h) = heck {
        if n.tracks.iter().any(|&t| h.has_prop_value(t, crate::heck::Prop::Interactable) || h.has_path_value(t, crate::heck::PathProp::Interactable)) {
            return true;
        }
    }
    false
}

/// A decorative wall: one that cannot touch a player standing in the grid. Fake walls and permanently uninteractable
/// Noodle walls (cannot become interactable through object or track animation) are decorative; otherwise the wall's
/// horizontal extent at its spawn placement (lane space, Noodle x scale about the centre) must lie outside [-1.2, 1.2].
pub fn decorative_wall_with_heck(fake: bool, noodle: Option<&crate::noodle::NoodleObject>, heck: Option<&Heck>, centre_x: f32, width: f32) -> bool {
    if fake || !wall_can_become_interactable(noodle, heck) {
        return true;
    }
    let half = width.abs() * 0.5 * noodle.map_or(1.0, |n| n.scale.x.abs());
    const EPS: f32 = 1e-4;
    centre_x + half <= -GRID_HALF_WIDTH + EPS || centre_x - half >= GRID_HALF_WIDTH - EPS
}

/// [`decorative_wall_with_heck`] without track lookup (for standalone tests and callers without Heck state).
pub fn decorative_wall(fake: bool, noodle: Option<&crate::noodle::NoodleObject>, centre_x: f32, width: f32) -> bool {
    decorative_wall_with_heck(fake, noodle, None, centre_x, width)
}

/// An arc (SliderData.Type.Normal).
#[derive(Clone, Debug)]
pub struct ArcDef {
    pub color: ColorType,
    pub beat: f32,
    pub time: f32,
    pub tail_beat: f32,
    pub tail_time: f32,
    pub head_line_index: i32,
    pub head_line_layer: i32,
    pub head_cut_direction: i32,
    pub head_control_point_length_multiplier: f32,
    pub head_angle_offset: f32,
    pub tail_line_index: i32,
    pub tail_line_layer: i32,
    pub tail_cut_direction: i32,
    pub tail_control_point_length_multiplier: f32,
    pub tail_angle_offset: f32,
    pub mid_anchor_mode: i32,
    pub rotation: i32,
    pub tail_rotation: i32,
    pub has_head_note: bool,
    pub has_tail_note: bool,
    pub head_before_jump_layer: i32,
    pub tail_before_jump_layer: i32,
    /// None for an arc headed by a chain tail.
    pub head_note: Option<u32>,
    pub tail_note: Option<u32>,
    pub fake: bool,
    pub spawn_time: f32,
    pub jump_offset_y: f32,
    /// Noodle maps: the head / tail lane x in metres and the highest jump y without the jump offset. None: vanilla.
    pub ne_head: Option<Vec2>,
    pub ne_tail: Option<Vec2>,
    pub head_gravity_base: f32,
    pub tail_gravity_base: f32,
    pub world_rotation: Quat,
    /// The bezier the mesh is built from (the NJS at the spawn).
    pub path: ArcPath,
    /// The `_Random` shift of the MistNoise streaks (a stable per-arc hash).
    pub random: f32,
    /// Song time from which the saber attraction is on (infinity: never).
    pub attract_from: f32,
    /// For SliderIntensityEffect's dip: (event time, missed or badly cut).
    pub head_result: Option<(f32, bool)>,
    pub end_bound: f32,
    pub overrides: ObjectOverrides,
}

/// A chain; its head and links are notes.
#[derive(Clone, Debug)]
pub struct ChainDef {
    pub color: ColorType,
    pub beat: f32,
    pub time: f32,
    pub tail_beat: f32,
    pub tail_time: f32,
    pub slice_count: i32,
    pub squish_amount: f32,
    pub head_line_index: i32,
    pub head_line_layer: i32,
    pub tail_line_index: i32,
    pub tail_line_layer: i32,
    pub head_note: Option<u32>,
    /// Slice 1 ..
    pub links: Vec<u32>,
    pub rotation: i32,
    pub fake: bool,
    pub overrides: ObjectOverrides,
}

/// The values the Noodle spawn filter replaces, unfiltered.
#[derive(Clone, Debug)]
struct SpawnFilters {
    note_spawn: Vec<f32>,
    obstacle_end: Vec<f32>,
    arc_end: Vec<f32>,
}

/// What frames of a streamed replay changed in the level.
#[derive(Clone, Debug, Default)]
pub struct FrameChanges {
    /// (note, previous end bound) of every note whose live bound moved with a settled delivery.
    pub moved: Vec<(u32, f32)>,
    /// Per kind (notes, walls, arcs): the earliest spawn of an object the Noodle spawn filter flipped with the new frames
    /// (infinity: none).
    pub refiltered: [f32; 3],
}

/// Everything the frame evaluation needs, fixed after setup.
#[derive(Clone, Debug)]
pub struct Level {
    pub notes: Vec<NoteDef>,
    pub obstacles: Vec<ObstacleDef>,
    pub arcs: Vec<ArcDef>,
    pub chains: Vec<ChainDef>,
    pub movement: MovementModel,
    /// The characteristic has rotation events: PlayerTransforms then never updates headPseudoLocalZOnlyPos, so nothing
    /// follows the head's z.
    pub rotation_mode: bool,
    pub mirrored: bool,
    pub modifiers: Modifiers,
    pub replay: ReplayTrack,
    pub timeline: BpmTimeline,
    pub options: Options,
    /// The viewer's drawing options; the default draws what the game draws.
    pub view: crate::view::View,
    /// Replay note events that matched no map object / map scoring objects no event matched.
    pub unmatched_events: usize,
    pub unmatched_notes: usize,
    pub mods: Mods,
    pub heck: Option<Arc<Heck>>,
    pub provider_inputs: ProviderInputs,
    /// Objects the Noodle spawn filter drops (processed at or after their end).
    pub noodle_filtered: usize,
    spawn_filters: Option<SpawnFilters>,
    /// Indices into replay.events by delivery time, for the recent-cut list.
    pub(crate) events_by_delivery: Vec<u32>,
    pub(crate) event_note: Vec<Option<u32>>,
    /// The setup a jump setting does not change ([`Level::with_jump`]).
    layout: Arc<Layout>,
}

/// RotationTimeProcessor: the cumulative lane rotation, looked up STRICTLY before an object's beat; a positive first
/// event at beat 0 seeds the baseline. The 1.44 game ignores ExecutionTime.
#[derive(Clone, Debug)]
pub struct RotationTable {
    beats: Vec<f32>,
    rotations: Vec<i32>,
}

impl RotationTable {
    pub fn new(beatmap: &Beatmap) -> RotationTable {
        Self::from_events(beatmap.rotation_events.clone())
    }

    pub fn from_events(mut events: Vec<bsr_format::beatmap::RotationEvent>) -> RotationTable {
        events.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        let mut rotation = 0i32;
        let mut first = 0;
        if let Some(e) = events.first() {
            if e.beat == 0.0 && e.rotation > 0.0 {
                rotation = e.rotation as i32;
                first = 1;
            }
        }
        let mut beats = vec![0.0];
        let mut rotations = vec![rotation];
        for e in &events[first.min(events.len())..] {
            rotation += e.rotation as i32;
            beats.push(e.beat);
            rotations.push(rotation);
        }
        RotationTable { beats, rotations }
    }

    /// ConvertBeatToRotation.
    pub fn at(&self, beat: f32) -> i32 {
        let n = self.beats.partition_point(|&b| b < beat);
        self.rotations[n.saturating_sub(1)]
    }
}

/// The v4.1 per-object rotation, else the table.
fn object_rotation(own: Option<i32>, table: &RotationTable, beat: f32) -> i32 {
    own.unwrap_or_else(|| table.at(beat))
}

fn movement_model(map: &LoadedMap, replay: &Replay, timeline: &BpmTimeline, options: &Options) -> MovementModel {
    let info = &map.info;
    let diff = &map.difficulty;
    let bpm = info.beats_per_minute;
    let njs = note_jump_movement_speed(&diff.difficulty, diff.note_jump_movement_speed);
    let offset = diff.note_jump_start_beat_offset;
    // v4 `njsEvents`; `p` (use previous) repeats the previous event's delta
    let mut events = Vec::with_capacity(map.beatmap.njs_events.len());
    let mut sorted = map.beatmap.njs_events.clone();
    sorted.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    let mut prev: Option<f32> = None;
    for e in &sorted {
        let delta = match prev {
            Some(p) if e.use_previous => p,
            _ => e.delta,
        };
        prev = Some(delta);
        events.push(NjsEventTime { time: timeline.beat_to_time(e.beat), relative_njs: delta, ease: e.ease });
    }
    let dynamic = MovementModel::new(bpm, njs, NoteJumpValue::BeatOffset(offset), events.clone());
    let fixed = |jd: f32| {
        let hjd = st(d(jd) / (2.0 * d(njs)));
        MovementModel::new(bpm, njs, NoteJumpValue::JumpDuration(hjd), events.clone())
    };
    match options.jump {
        JumpSetting::Map => dynamic,
        JumpSetting::Distance(jd) => fixed(jd),
        // GetNoteJumpValues: a float sum
        JumpSetting::BeatOffset(player) => MovementModel::new(bpm, njs, NoteJumpValue::BeatOffset(st(d(offset) + d(player))), events.clone()),
        JumpSetting::Duration(hjd) => MovementModel::new(bpm, njs, NoteJumpValue::JumpDuration(hjd), events.clone()),
        JumpSetting::Replay => {
            let jd = replay.info.jump_distance;
            if jd > 5.0 {
                fixed(jd)
            } else {
                dynamic
            }
        }
    }
}

/// BeatmapObjectSpawnMovementData.GetObstacleSpawnData, with Mapping Extensions' lanes, width and height.
fn obstacle_spawn(me: Me, line_index: i32, layer: i32, width: i32, height: i32, jump_offset_y: f32) -> (Vec3, f32, f32) {
    let mut x = mx::line_x(me, line_index);
    let mut y = st(d(mx::line_y(me, layer)) + d(OBSTACLE_VERTICAL_OFFSET));
    y = st(d(y) + d(jump_offset_y));
    y = y.max(VERTICAL_OBSTACLE_POS_Y);
    let h = st(height as f64 * 0.6f32 as f64).min(st(d(OBSTACLE_TOP_POS_Y) - d(y)));
    let w = st(d(mx::obstacle_width_lanes(me, width)) * 0.6f32 as f64);
    x = st(d(x) + (d(w) - 0.6f32 as f64) * 0.5);
    (Vec3::new(x, y, 0.0), w, mx::obstacle_height(me, height, h))
}

/// ObstacleController.Init's _length (the head z and the zero offset cancel, under 1 µm).
pub(crate) fn obstacle_length(mv: &Movement, duration: f32) -> f32 {
    let center = crate::movement::CENTER_Z;
    let mag = (st(d(st(d(center) - d(mv.half_jump_distance))) - d(st(d(center) + d(mv.half_jump_distance))))).abs();
    let num = st(d(mag) / d(mv.jump_duration));
    st(d(num) * d(duration))
}

struct BuildNote {
    row: RowNote,
    beat: f32,
    rotation: i32,
    fake: bool,
    noodle: Option<NoodleObject>,
    chroma: Option<ChromaObject>,
    ne: NoodleRowNote,
}

struct BuildSlider {
    noodle: Option<NoodleObject>,
    chroma: Option<ChromaObject>,
    ne: NoodleRowSlider,
    row: RowSlider,
    beat: f32,
    tail_beat: f32,
    color: ColorType,
    head_cut: i32,
    tail_cut: i32,
    head_mult: f32,
    tail_mult: f32,
    mid_anchor: i32,
    rotation: i32,
    tail_rotation: i32,
    slice_count: i32,
    squish: f32,
    fake: bool,
}

struct BuildObstacle {
    beat: f32,
    time: f32,
    duration: f32,
    layer: i32,
    /// The lane after the mirror, and the map's own (Noodle mirrors a sized wall from the map's lane).
    line_index: i32,
    map_line_index: i32,
    width: i32,
    height: i32,
    rotation: i32,
    fake: bool,
    noodle: Option<NoodleObject>,
    chroma: Option<ChromaObject>,
}

/// The setup steps no jump setting changes (objects, Heck's parse and object data, the time-row processor, modifiers,
/// mirror), kept so [`Level::with_jump`] redoes only the movement and what is placed from it.
struct Layout {
    mirror: bool,
    timeline: BpmTimeline,
    modifiers: Modifiers,
    rotation_mode: bool,
    mods: Mods,
    heck: Option<Arc<Heck>>,
    notes: Vec<BuildNote>,
    /// Per note: spawned (NB drops bombs).
    keep: Vec<bool>,
    /// Arcs, then chains from `first_chain`.
    sliders: Vec<BuildSlider>,
    first_chain: usize,
    /// Empty with NO (no wall is read).
    obstacles: Vec<BuildObstacle>,
}

impl std::fmt::Debug for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layout").field("mirror", &self.mirror).finish_non_exhaustive()
    }
}

/// NoteCutDirectionExtensions.Mirrored (Mapping Extensions' precise directions mirror their angle).
fn mirrored_cut(dir: i32) -> i32 {
    if let Some(m) = mx::mirrored_precise_cut(dir) {
        return m;
    }
    match dir {
        2 => 3,
        3 => 2,
        4 => 5,
        5 => 4,
        6 => 7,
        7 => 6,
        other => other,
    }
}

fn slider_row_ne(o: Option<&NoodleObject>) -> NoodleRowSlider {
    o.map_or_else(NoodleRowSlider::default, |o| NoodleRowSlider { x: o.start_x, y: o.start_y, tail_x: o.tail_x, tail_y: o.tail_y, ..Default::default() })
}

/// SpawnDataManager.GetSliderSpawnData's head and tail (lane x, layer, start layer).
fn ne_slider_lanes(s: &BuildSlider) -> ([f32; 3], [f32; 3]) {
    let r = &s.row;
    let grav_off = s.noodle.as_ref().is_some_and(|o| o.disable_gravity);
    let (hx, hy) = (s.ne.x.map(|x| x + 2.0).unwrap_or(r.head_line as f32), s.ne.y.unwrap_or(r.head_layer as f32));
    let (tx, ty) = (s.ne.tail_x.map(|x| x + 2.0).unwrap_or(r.tail_line as f32), s.ne.tail_y.unwrap_or(r.tail_layer as f32));
    let (hs, ts) = (if grav_off { hy } else { s.ne.start_layer }, if grav_off { ty } else { s.ne.tail_start_layer });
    ([hx, hy, hs], [tx, ty, ts])
}

/// A Noodle override's fixed movement.
fn override_movement(om: ObjectMovement) -> Movement {
    Movement { njs: om.njs, half_jump_duration: om.half_jump_duration, jump_duration: om.jump_duration, jump_distance: om.half_jump_distance * 2.0, half_jump_distance: om.half_jump_distance, waiting_duration: 0.0 }
}

fn opposite(c: ColorType) -> ColorType {
    match c {
        ColorType::A => ColorType::B,
        ColorType::B => ColorType::A,
        ColorType::None => ColorType::None,
    }
}

/// One candidate build (mirrored or not) and its replay match.
struct Candidate {
    level: Level,
    broken: usize,
}

impl Level {
    pub fn new(map: &LoadedMap, replay: &Replay, options: &Options) -> Level {
        Self::with_track(map, replay, ReplayTrack::new(replay), options)
    }

    /// A streamed replay: `replay` has the info, the note events and the frames received so far (the setup reads no
    /// frame); the rest arrive through [`Level::append_frames`].
    pub fn streaming(map: &LoadedMap, replay: &Replay, options: &Options) -> Level {
        Self::with_track(map, replay, ReplayTrack::streaming(replay), options)
    }

    fn with_track(map: &LoadedMap, replay: &Replay, track: ReplayTrack, options: &Options) -> Level {
        let mut setup = LevelSetup::with_track(map, replay, track, options);
        loop {
            if let Some(level) = setup.step(map, replay, usize::MAX) {
                return level;
            }
        }
    }

    /// The level set up again with another jump setting, from this level's layout: equal to [`Level::new`] (or
    /// [`Level::streaming`]) with that jump (the replay match and the mirror decision read no movement). `replay` has the
    /// frames received so far.
    pub fn with_jump(&self, map: &LoadedMap, replay: &Replay, jump: JumpSetting) -> Level {
        let options = Options { jump, ..self.options.clone() };
        let track = if self.replay.frames_complete() { ReplayTrack::new(replay) } else { ReplayTrack::streaming(replay) };
        Self::assemble(&self.layout, map, replay, &track, &options).level
    }
}

/// One object's Noodle / Chroma data (none on a map without the mods).
type ObjectData = (Option<NoodleObject>, Option<ChromaObject>);

enum Stage {
    /// Heck's parse of the custom events from `next` on.
    Events { heck: Heck, next: usize },
    /// The objects' data from `next` on, in [`object_source`] order; no Heck without the mods.
    Objects { heck: Option<Heck>, data: Vec<ObjectData>, next: usize },
    /// The candidate's layout, movement and replay match.
    Assemble { heck: Option<Heck>, data: Vec<ObjectData> },
    Done(Level),
    Taken,
}

/// A level set up in steps, so the web player can spread big maps' customData over frames. The result equals
/// [`Level::new`] / [`Level::streaming`].
pub struct LevelSetup {
    options: Options,
    track: ReplayTrack,
    timeline: BpmTimeline,
    modifiers: Modifiers,
    /// The candidate being built is the mirrored map (a left-handed play).
    mirror: bool,
    /// The plain candidate while the mirrored one is built.
    plain: Option<Candidate>,
    stage: Stage,
}

/// [`LevelSetup::step`] budget units of one object or event beyond its customData's JSON bytes, and of assembling a
/// candidate.
const ITEM_COST: usize = 64;
const ASSEMBLE_COST: usize = 1 << 20;

/// The `i`-th object whose customData the mods read, in the loaders' order (notes, arcs, chains, walls): its raw data
/// and (note, obstacle, slider).
fn object_source(beatmap: &Beatmap, i: usize) -> (&Option<bsr_format::json::RawJson>, (bool, bool, bool)) {
    let (n, a, c) = (beatmap.notes.len(), beatmap.arcs.len(), beatmap.chains.len());
    if i < n {
        (&beatmap.notes[i].custom_data, (true, false, false))
    } else if i < n + a {
        (&beatmap.arcs[i - n].custom_data, (false, false, true))
    } else if i < n + a + c {
        (&beatmap.chains[i - n - a].custom_data, (false, false, true))
    } else {
        (&beatmap.obstacles[i - n - a - c].custom_data, (false, true, false))
    }
}

impl LevelSetup {
    pub fn new(map: &LoadedMap, replay: &Replay, options: &Options) -> LevelSetup {
        Self::with_track(map, replay, ReplayTrack::new(replay), options)
    }

    pub fn streaming(map: &LoadedMap, replay: &Replay, options: &Options) -> LevelSetup {
        Self::with_track(map, replay, ReplayTrack::streaming(replay), options)
    }

    fn with_track(map: &LoadedMap, replay: &Replay, track: ReplayTrack, options: &Options) -> LevelSetup {
        let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
        let modifiers = if options.apply_modifiers { Modifiers::parse(&replay.info.modifiers) } else { Modifiers::default() };
        let mirror = options.mirror.unwrap_or(false);
        let stage = Self::first_stage(map, &options.chroma);
        LevelSetup { options: options.clone(), track, timeline, modifiers, mirror, plain: None, stage }
    }

    fn first_stage(map: &LoadedMap, chroma: &ChromaSettings) -> Stage {
        if Mods::of(map, chroma).heck() {
            Stage::Events { heck: Heck::begin(&map.beatmap), next: 0 }
        } else {
            Stage::Assemble { heck: None, data: Vec::new() }
        }
    }

    /// Runs setup work worth about `budget` (bytes of customData JSON; usize::MAX: to the end); the level once done.
    pub fn step(&mut self, map: &LoadedMap, replay: &Replay, budget: usize) -> Option<Level> {
        let beatmap = &map.beatmap;
        let mut spent = 0usize;
        loop {
            match std::mem::replace(&mut self.stage, Stage::Taken) {
                Stage::Events { mut heck, mut next } => {
                    let events = &beatmap.custom_events;
                    let from = next;
                    while next < events.len() && spent < budget {
                        spent = spent.saturating_add(events[next].data.as_ref().map_or(0, |d| d.get().len()) + ITEM_COST);
                        next += 1;
                    }
                    heck.add_events(&events[from..next], from, &self.timeline);
                    self.stage = if next < events.len() {
                        Stage::Events { heck, next }
                    } else {
                        heck.finish_events();
                        Stage::Objects { heck: Some(heck), data: Vec::new(), next: 0 }
                    };
                }
                Stage::Objects { mut heck, mut data, mut next } => {
                    let walls = if self.modifiers.no_obstacles { 0 } else { beatmap.obstacles.len() };
                    let total = beatmap.notes.len() + beatmap.arcs.len() + beatmap.chains.len() + walls;
                    let v2 = beatmap.version == MapVersion::V2;
                    data.reserve(total.saturating_sub(data.len()));
                    while next < total && spent < budget {
                        let (raw, (note, obstacle, slider)) = object_source(beatmap, next);
                        spent = spent.saturating_add(raw.as_ref().map_or(0, |d| d.get().len()) + ITEM_COST);
                        data.push(match heck.as_mut() {
                            Some(h) => {
                                let cd = raw.as_deref().and_then(|r| crate::heck::json::object(r.get())).unwrap_or_default();
                                let (n, c) = NoodleObject::parse(&cd, h, v2, self.mirror, note, obstacle, slider);
                                (Some(n), Some(c))
                            }
                            None => (None, None),
                        });
                        next += 1;
                    }
                    self.stage = if next < total { Stage::Objects { heck, data, next } } else { Stage::Assemble { heck, data } };
                }
                Stage::Assemble { heck, data } => {
                    spent = spent.saturating_add(ASSEMBLE_COST);
                    let layout = Layout::new(map, self.modifiers, self.mirror, self.timeline.clone(), heck, data, &self.options.chroma, self.options.zen);
                    let candidate = Level::assemble(&Arc::new(layout), map, replay, &self.track, &self.options);
                    self.stage = match (self.options.mirror, self.plain.take()) {
                        (Some(_), _) => Stage::Done(candidate.level),
                        // more than a tenth of the replay's notes unmatched: try the mirrored map (a left-handed play)
                        // and keep it when it matches more
                        (None, None) => {
                            let total = self.track.events.iter().filter(|e| !e.is_bomb).count();
                            if candidate.broken * 10 > total {
                                self.plain = Some(candidate);
                                self.mirror = true;
                                Self::first_stage(map, &self.options.chroma)
                            } else {
                                Stage::Done(candidate.level)
                            }
                        }
                        (None, Some(plain)) => Stage::Done(if candidate.broken < plain.broken { candidate.level } else { plain.level }),
                    };
                }
                Stage::Done(level) => return Some(level),
                Stage::Taken => panic!("LevelSetup::step after the level was taken"),
            }
            if spent >= budget {
                if let Stage::Done(_) = self.stage {
                    continue;
                }
                return None;
            }
        }
    }
}

impl Layout {
    /// `data`: the objects' data in [`object_source`] order (empty without the mods). Zen Mode drops objects after the
    /// loader, as the game's transform runs on the loaded data.
    #[allow(clippy::too_many_arguments)]
    fn new(map: &LoadedMap, modifiers: Modifiers, mirror: bool, timeline: BpmTimeline, heck: Option<Heck>, data: Vec<ObjectData>, chroma: &ChromaSettings, zen: Option<crate::preview::ZenMode>) -> Layout {
        let beatmap = &map.beatmap;
        let rotation_mode = matches!(map.characteristic.as_str(), "360Degree" | "90Degree");
        let mods = Mods::of(map, chroma);
        let me = mods.me;
        let v2 = beatmap.version == MapVersion::V2;
        let table = if me.installed && v2 && rotation_mode {
            // Mapping Extensions' SpawnRotationForEventValue: the v2 rotation events again from their raw values (a
            // default lightshow's events come after the file's)
            RotationTable::from_events(
                beatmap
                    .basic_events
                    .iter()
                    .filter(|e| e.event_type == 14 || e.event_type == 15)
                    .take(beatmap.rotation_events.len())
                    .map(|e| bsr_format::beatmap::RotationEvent { beat: e.beat, rotation: mx::v2_spawn_rotation(me, e.value) as f32 })
                    .collect(),
            )
        } else {
            RotationTable::new(beatmap)
        };
        let mut data = data.into_iter();
        let mut object_data = || data.next().unwrap_or((None, None));

        // loaders: notes and sliders with times and rotations
        let mut notes: Vec<BuildNote> = Vec::with_capacity(beatmap.notes.len());
        for n in &beatmap.notes {
            let bomb = n.kind == NoteKind::Bomb;
            let row = RowNote::new(
                timeline.beat_to_time(n.beat),
                n.line_index,
                mx::note_line_layer(me, n.line_layer),
                n.color,
                mx::cut_direction(me, n.cut_direction),
                n.angle_offset as f32,
                bomb,
            );
            let (noodle, chroma) = object_data();
            let ne = noodle.as_ref().map_or_else(NoodleRowNote::default, |o| NoodleRowNote { x: o.start_x, y: o.start_y, flip: o.flip, ..Default::default() });
            notes.push(BuildNote { row, beat: n.beat, rotation: object_rotation(n.rotation, &table, n.beat), fake: n.fake, noodle, chroma, ne });
        }
        let mut sliders: Vec<BuildSlider> = Vec::with_capacity(beatmap.arcs.len() + beatmap.chains.len());
        for a in &beatmap.arcs {
            let row = RowSlider::new(
                false,
                timeline.beat_to_time(a.beat),
                timeline.beat_to_time(a.tail_beat),
                (a.line_index, mx::note_line_layer(me, a.line_layer)),
                (a.tail_line_index, mx::note_line_layer(me, a.tail_line_layer)),
            );
            let (noodle, chroma) = object_data();
            let ne = slider_row_ne(noodle.as_ref());
            sliders.push(BuildSlider {
                noodle,
                chroma,
                ne,
                row,
                beat: a.beat,
                tail_beat: a.tail_beat,
                color: a.color,
                head_cut: mx::cut_direction(me, a.cut_direction),
                tail_cut: mx::cut_direction(me, a.tail_cut_direction),
                head_mult: a.control_point_length_multiplier,
                tail_mult: a.tail_control_point_length_multiplier,
                mid_anchor: a.mid_anchor_mode,
                rotation: object_rotation(a.rotation, &table, a.beat),
                tail_rotation: object_rotation(a.tail_rotation, &table, a.tail_beat),
                slice_count: 0,
                squish: 1.0,
                fake: a.fake,
            });
        }
        let mut first_chain = sliders.len();
        for c in &beatmap.chains {
            let row = RowSlider::new(
                true,
                timeline.beat_to_time(c.beat),
                timeline.beat_to_time(c.tail_beat),
                (c.line_index, mx::note_line_layer(me, c.line_layer)),
                (c.tail_line_index, mx::note_line_layer(me, c.tail_line_layer)),
            );
            let (noodle, chroma) = object_data();
            let ne = slider_row_ne(noodle.as_ref());
            sliders.push(BuildSlider {
                noodle,
                chroma,
                ne,
                row,
                beat: c.beat,
                tail_beat: c.tail_beat,
                color: c.color,
                head_cut: mx::cut_direction(me, c.cut_direction),
                tail_cut: CUT_ANY,
                head_mult: 0.0,
                tail_mult: 0.0,
                mid_anchor: 0,
                rotation: object_rotation(c.rotation, &table, c.beat),
                tail_rotation: object_rotation(c.tail_rotation, &table, c.tail_beat),
                slice_count: c.slice_count,
                squish: c.squish_amount,
                fake: c.fake,
            });
        }

        // BeatmapObjectsInTimeRowProcessor in MultipleSortedBeatmapObjectsListsEnumerator order
        {
            let by_beat = |mut items: Vec<(f32, RowItem)>| -> (Vec<f32>, Vec<RowItem>) {
                items.sort_by(|a, b| a.0.total_cmp(&b.0));
                items.into_iter().unzip()
            };
            let notes_of = |bombs: Option<bool>| -> Vec<(f32, RowItem)> {
                notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| bombs.is_none_or(|b| (n.row.gameplay == GameplayType::Bomb) == b))
                    .map(|(i, n)| (n.beat, RowItem::Note(i as u32)))
                    .collect()
            };
            let arcs_list: Vec<(f32, RowItem)> = (0..first_chain).map(|i| (sliders[i].beat, RowItem::Slider(i as u32))).collect();
            let chains_list: Vec<(f32, RowItem)> = (first_chain..sliders.len()).map(|i| (sliders[i].beat, RowItem::Slider(i as u32))).collect();
            // the loaders' list order per version
            let lists = match beatmap.version {
                MapVersion::V2 => vec![by_beat(notes_of(None)), by_beat(arcs_list)],
                MapVersion::V3 => vec![by_beat(notes_of(Some(false))), by_beat(notes_of(Some(true))), by_beat(arcs_list), by_beat(chains_list)],
                MapVersion::V4 => vec![by_beat(notes_of(Some(false))), by_beat(notes_of(Some(true))), by_beat(chains_list), by_beat(arcs_list)],
            };
            let order = feed_order(&lists);
            let mut rows: Vec<RowNote> = notes.iter().map(|n| n.row.clone()).collect();
            let mut srows: Vec<RowSlider> = sliders.iter().map(|s| s.row.clone()).collect();
            process_with(&mut rows, &mut srows, &order, !mods.noodle, me);
            if mods.noodle {
                // ProcessNotesNoodleDataInTimeRow on top of the transpiled processor
                let mut ne_notes: Vec<NoodleRowNote> = notes.iter().map(|n| n.ne).collect();
                let mut ne_sliders: Vec<NoodleRowSlider> = sliders.iter().map(|s| s.ne).collect();
                process_noodle(&mut rows, &mut srows, &mut ne_notes, &mut ne_sliders, &order);
                for (n, ne) in notes.iter_mut().zip(ne_notes) {
                    n.ne = ne;
                }
                for (s, ne) in sliders.iter_mut().zip(ne_sliders) {
                    s.ne = ne;
                }
            }
            for (n, r) in notes.iter_mut().zip(rows) {
                n.row = r;
            }
            for (s, r) in sliders.iter_mut().zip(srows) {
                s.row = r;
            }
        }
        if mods.noodle && v2 {
            // NoodleNoteData: `_cutDirection` sets the angle offset; the direction becomes Down unless Any
            for n in notes.iter_mut() {
                if let Some(a) = n.noodle.as_ref().and_then(|o| o.cut_direction_angle) {
                    n.row.angle_offset = a;
                    if n.row.cut_direction != CUT_ANY && n.row.gameplay != GameplayType::Bomb {
                        n.row.cut_direction = 1;
                    }
                }
            }
        }

        // gameplay modifiers, after the processor
        let mut keep: Vec<bool> = vec![true; notes.len()];
        if modifiers.no_bombs {
            for (k, n) in keep.iter_mut().zip(&notes) {
                if n.row.gameplay == GameplayType::Bomb {
                    *k = false;
                }
            }
        }
        if modifiers.no_arrows {
            for n in notes.iter_mut().filter(|n| n.row.gameplay != GameplayType::Bomb) {
                n.row.cut_direction = CUT_ANY;
            }
        }
        // Zen Mode spawns no note, bomb, chain or arc (their custom data was still read: the tracks they name exist)
        if zen.is_some() {
            keep.iter_mut().for_each(|k| *k = false);
            sliders.clear();
            first_chain = 0;
        }

        // left-handed mirror (BeatmapDataMirrorTransform)
        if mirror {
            for n in notes.iter_mut() {
                let r = &mut n.row;
                r.line_index = mx::mirror_line_index(me, r.line_index);
                r.flip_line_index = mx::mirror_line_index(me, r.flip_line_index);
                r.color = opposite(r.color);
                r.cut_direction = mirrored_cut(r.cut_direction);
                r.angle_offset = -r.angle_offset;
                n.rotation = -n.rotation;
            }
            for s in sliders.iter_mut() {
                // SliderData.Mirror keeps both angle offsets and flips the mid anchor direction
                s.row.head_line = mx::mirror_line_index(me, s.row.head_line);
                s.row.tail_line = mx::mirror_line_index(me, s.row.tail_line);
                s.rotation = -s.rotation;
                s.tail_rotation = -s.tail_rotation;
                s.head_cut = mirrored_cut(s.head_cut);
                s.tail_cut = mirrored_cut(s.tail_cut);
                s.mid_anchor = match s.mid_anchor {
                    1 => 2,
                    2 => 1,
                    m => m,
                };
                s.color = opposite(s.color);
            }
        }

        // obstacles: ObstacleConverter, the mirror, the object data (read after the notes' and sliders'); Zen Mode keeps
        // them only with Chroma's Force Zen Mode Walls or the viewer's decorative ones (sorted out in Level::assemble)
        let mut obstacles: Vec<BuildObstacle> = Vec::new();
        if !modifiers.no_obstacles && zen.is_none_or(|z| z.walls != crate::preview::ZenWalls::None) {
            obstacles.reserve(beatmap.obstacles.len());
            for o in &beatmap.obstacles {
                // ObstacleConverter: duration = BeatToTime(beat + duration) - time, all floats
                let time = timeline.beat_to_time(o.beat);
                let end_beat = st(d(o.beat) + d(o.duration));
                let duration = st(d(timeline.beat_to_time(end_beat)) - d(time));
                // Mapping Extensions: v2 types 1000..=4005000 decode to a precise layer and height; v3 / v4 keep the
                // layers above 2 (v4: below 0 too).
                let (layer, height) = match o.v2_type.and_then(|k| mx::v2_obstacle(me, k)) {
                    Some(lh) if v2 => lh,
                    _ => (mx::obstacle_line_layer(me, beatmap.version, o.line_layer), o.height),
                };
                let mut line_index = o.line_index;
                let mut rotation = object_rotation(o.rotation, &table, o.beat);
                if mirror {
                    // ObstacleData.Mirror (Mapping Extensions: precise lanes / widths mirror their span).
                    line_index = mx::mirror_obstacle_line_index(me, line_index, o.width);
                    rotation = -rotation;
                }
                let (noodle, chroma) = object_data();
                obstacles.push(BuildObstacle {
                    beat: o.beat,
                    time,
                    duration,
                    layer,
                    line_index,
                    map_line_index: o.line_index,
                    width: o.width,
                    height,
                    rotation,
                    fake: o.fake,
                    noodle,
                    chroma,
                });
            }
        }
        Layout { mirror, timeline, modifiers, rotation_mode, mods, heck: heck.map(Arc::new), notes, keep, sliders, first_chain, obstacles }
    }
}

impl Level {
    /// The movement and spawn data over a layout, the replay match and the live bounds.
    fn assemble(layout: &Arc<Layout>, map: &LoadedMap, replay: &Replay, track: &ReplayTrack, options: &Options) -> Candidate {
        let Layout { mirror, ref timeline, modifiers, rotation_mode, mods, ref heck, ref notes, ref keep, ref sliders, first_chain, obstacles: ref build_obstacles } = **layout;
        // Disable Note Coloring changes no setup: the options' value (a level set up again keeps a live change)
        let mods = Mods { no_note_colors: mods.chroma && options.chroma.note_colors_disabled, ..mods };
        let me = mods.me;
        let movement = movement_model(map, replay, timeline, options);

        let spawn_ahead = movement.spawn_ahead_time;
        let map_offset = map.difficulty.note_jump_start_beat_offset;
        // an object's Noodle movement override and spawn time (Noodle spawns at time - (moveDuration + the object's own
        // half jump))
        let spawn_of = |noodle: Option<&NoodleObject>, time: f32| -> (Option<ObjectMovement>, f32) {
            let obj_mv = noodle.filter(|_| mods.noodle).and_then(|o| object_movement(o, &movement, map_offset, time - spawn_ahead));
            let spawn_time = if mods.noodle { (time - noodle_ahead(&movement, obj_mv, time)).max(0.0) } else { (time - spawn_ahead).max(0.0) };
            (obj_mv, spawn_time)
        };
        let small = if modifiers.small_cubes { 0.5 } else { 1.0 };
        // BasicBeatmapObjectManager: the first spawned note (or chain) is never a ghost
        let first_basic_time = notes
            .iter()
            .zip(keep)
            .filter(|(_, k)| **k)
            .map(|(n, _)| n.row.time)
            .chain(sliders[first_chain..].iter().map(|s| s.row.time))
            .fold(f32::INFINITY, f32::min);
        let visual_for = |time: f32, gameplay: GameplayType| -> VisualModifier {
            if gameplay == GameplayType::Bomb {
                return VisualModifier::Normal;
            }
            if modifiers.ghost_notes && time != first_basic_time {
                VisualModifier::Ghost
            } else if modifiers.disappearing_arrows {
                VisualModifier::DisappearingArrow
            } else {
                VisualModifier::Normal
            }
        };
        let head_z_at = |t: f32| if rotation_mode { 0.0 } else { track.head_position(t).z };
        let disappear = |visual: VisualModifier, spawn: f32, move_offset_z: f32| -> (f32, f32) {
            disappear_distances(&movement, head_z_at(spawn), visual, spawn, move_offset_z)
        };

        let mut defs: Vec<NoteDef> = Vec::with_capacity(notes.len());
        let mut note_map: Vec<Option<u32>> = vec![None; notes.len()];
        for (i, n) in notes.iter().enumerate() {
            if !keep[i] {
                continue;
            }
            let r = &n.row;
            let (obj_mv, spawn_time) = spawn_of(n.noodle.as_ref(), r.time);
            let joy = track.jump_offset_y_at(spawn_time);
            // GetJumpingNoteSpawnData: the jump ends on the note's lane; color notes start from the flip lane
            let (mut note_off, mut start_off) = {
                let note_off = mx::note_offset(me, r.line_index, r.before_jump_layer);
                let start_off = if r.color != ColorType::None { mx::note_offset(me, r.flip_line_index, r.before_jump_layer) } else { note_off };
                (note_off, start_off)
            };
            let mut ne_gravity: Option<f32> = None;
            let mut ne_flip_y: Option<f32> = None;
            if mods.noodle {
                // SpawnDataManager.GetJumpingNoteSpawnData: gravity base from the linear highest-jump fit
                let o = n.noodle.as_ref();
                let grav_off = o.is_some_and(|o| o.disable_gravity);
                let line = n.ne.x.map(|x| x + 2.0).unwrap_or(r.line_index as f32);
                let layer = n.ne.y.unwrap_or(r.layer as f32);
                let start_layer = n.ne.start_layer;
                note_off = Vec3::new(ne_x(line), ne_y(start_layer), 0.0);
                start_off = if r.color != ColorType::None {
                    Vec3::new(ne_x(n.ne.flip_line_index), ne_y(if grav_off { layer } else { start_layer }), 0.0)
                } else if grav_off {
                    Vec3::new(ne_x(line), ne_y(layer), 0.0)
                } else {
                    note_off
                };
                ne_gravity = Some(st(d(ne_highest(layer, joy)) - d(ne_y(if grav_off { layer } else { start_layer }))));
                ne_flip_y = Some(n.ne.flip_y_side);
            }
            let bomb = r.gameplay == GameplayType::Bomb;
            // rotateTowardsPlayer for gameplay Normal and bombs only
            let end_angle = if bomb { 0.0 } else { st(d(mx::rotation_angle(me, r.cut_direction)) + d(r.angle_offset)) };
            let towards = matches!(r.gameplay, GameplayType::Normal | GameplayType::Bomb);
            let jump_end = Vec3::new(note_off.x, note_off.y, st(d(note_off.z) + d(NOTE_Z_OFFSET)));
            let (end_rotation, middle_rotation) = jump_rotations(r.time, end_angle, jump_end, towards);
            let visual = visual_for(r.time, r.gameplay);
            let move_offset = Vec3::new(start_off.x, start_off.y, st(d(start_off.z) + d(NOTE_Z_OFFSET)));
            let (dmin, dmax) = disappear(visual, spawn_time, move_offset.z);
            let flip_y = ne_flip_y.unwrap_or(r.flip_y_side);
            let lane_world = yaw_deg(n.rotation as f32);
            // a Noodle world rotation replaces the lane rotation
            let world_rotation = n.noodle.as_ref().filter(|_| mods.noodle).and_then(|o| o.world_rotation).unwrap_or(lane_world);
            let gb = ne_gravity.unwrap_or_else(|| mx::gravity_base(me, r.layer, r.before_jump_layer, joy));
            let spawn = NoteSpawn {
                jump_offset_y: joy,
                move_offset,
                jump_end_offset: jump_end,
                gravity_base: gb,
                end_rotation,
                middle_rotation,
                // NoteJump._yAvoidanceUp / _yAvoidanceDown
                y_avoidance: if flip_y > 0.0 { st(d(flip_y) * 0.45f32 as f64) } else { st(d(flip_y) * 0.15f32 as f64) },
                world_rotation,
                inverse_world_rotation: world_rotation.inverse(),
                rotate_towards_player: towards,
                uniform_scale: if bomb { 1.0 } else { small },
                visual,
                disappear_min: dmin,
                disappear_max: dmax,
            };
            let overrides = note_overrides(n.noodle.clone(), n.chroma.clone(), mods, obj_mv, world_rotation, move_offset, jump_end, gb);
            note_map[i] = Some(defs.len() as u32);
            defs.push(NoteDef {
                gameplay: r.gameplay,
                scoring: r.scoring,
                color: r.color,
                cut_direction: r.cut_direction,
                beat: n.beat,
                time: r.time,
                line_index: r.line_index,
                line_layer: r.layer,
                before_jump_layer: r.before_jump_layer,
                flip_line_index: r.flip_line_index,
                flip_y_side: r.flip_y_side,
                angle_offset: r.angle_offset,
                rotation: n.rotation,
                fake: n.fake,
                chain: None,
                slice_index: 0,
                spawn_time,
                time_to_prev_color_note: r.time_to_prev_color_note,
                spawn,
                replay_event: None,
                result: NoteResult::None,
                cut_at: f32::INFINITY,
                end_bound: f32::INFINITY,
                overrides,
            });
        }

        // chains: BurstSliderSpawner.ProcessSliderData at the chain's spawn
        let mut chains: Vec<ChainDef> = Vec::with_capacity(sliders.len() - first_chain);
        for s in &sliders[first_chain..] {
            let r = &s.row;
            let chain_index = chains.len() as u32;
            let head_note = r.head_note.and_then(|h| note_map[h as usize]);
            if let Some(h) = head_note {
                defs[h as usize].chain = Some(chain_index);
            }
            let (obj_mv, spawn_time) = spawn_of(s.noodle.as_ref(), r.time);
            let joy = track.jump_offset_y_at(spawn_time);
            let mv = obj_mv.map_or_else(|| movement.at(r.time - spawn_ahead), override_movement);
            let hjd = mv.half_jump_duration;
            let mut head_off = mx::note_offset(me, r.head_line, r.head_before_jump_layer);
            let mut tail_off = mx::note_offset(me, r.tail_line, r.tail_before_jump_layer);
            let mut head_gb = mx::gravity_base(me, r.head_layer, r.head_before_jump_layer, joy);
            let mut tail_gb = mx::gravity_base(me, r.tail_layer, r.tail_before_jump_layer, joy);
            if mods.noodle {
                let ([hx, hy, hs], [tx, ty, ts]) = ne_slider_lanes(s);
                head_off = Vec3::new(ne_x(hx), ne_y(hs), 0.0);
                tail_off = Vec3::new(ne_x(tx), ne_y(ts), 0.0);
                head_gb = st(d(ne_highest(hy, joy)) - d(ne_y(hs)));
                tail_gb = st(d(ne_highest(ty, joy)) - d(ne_y(ts)));
            }
            let g_head = mv.gravity(head_gb);
            let g_tail = mv.gravity(tail_gb);
            let chain_world = s.noodle.as_ref().filter(|_| mods.noodle).and_then(|o| o.world_rotation).unwrap_or(yaw_deg(s.rotation as f32));
            let half = |g: f32| st(d(g) * d(hjd) * d(hjd) * 0.5);
            let v = Vec2::new(head_off.x, st(d(head_off.y) + d(half(g_head))));
            let tail_v = Vec2::new(tail_off.x, st(d(tail_off.y) + d(half(g_tail))));
            let p = tail_v - v;
            let magnitude = p.length();
            let f = st((d(mx::rotation_angle(me, s.head_cut)) - 90.0 + d(r.head_angle_offset)) * (std::f32::consts::PI as f64 / 180.0));
            let k = st(0.5 * d(magnitude));
            let p2 = Vec2::new(st(d(k) * d(f.cos())), st(d(k) * d(f.sin())));
            let mut links = Vec::new();
            // the links' timeToPrevColorNote = num4 * num3
            let num3 = st((d(r.tail_time) - d(r.time)) * 0.5);
            for i in 1..s.slice_count.max(0) {
                let num4 = st(i as f64 / (s.slice_count - 1) as f64);
                let last = i == s.slice_count - 1;
                let (line, layer) = if last { (r.tail_line, r.tail_layer) } else { (r.head_line, r.head_layer) };
                let time = crate::umath::lerp_unclamped(r.time, r.tail_time, num4);
                let beat = crate::umath::lerp_unclamped(s.beat, s.tail_beat, num4);
                let (pos, tangent) = bezier2(Vec2::ZERO, p2, p, st(d(num4) * d(s.squish)));
                let angle = signed_angle2_deg(Vec2::new(0.0, -1.0), tangent);
                let offset = Vec3::new(st(d(head_off.x) + d(pos.x)), head_off.y, st(d(head_off.z) + d(NOTE_Z_OFFSET)));
                let end_angle = st(d(cut_direction_angle(CUT_ANY)) + d(angle));
                let (end_rotation, middle_rotation) = jump_rotations(time, end_angle, offset, false);
                let visual = visual_for(time, GameplayType::BurstSliderElement);
                let (dmin, dmax) = disappear(visual, spawn_time, offset.z);
                let link_gb = st(d(half(g_head)) + d(pos.y));
                let spawn = NoteSpawn {
                    jump_offset_y: joy,
                    move_offset: offset,
                    jump_end_offset: offset,
                    gravity_base: link_gb,
                    end_rotation,
                    middle_rotation,
                    y_avoidance: 0.0,
                    world_rotation: chain_world,
                    inverse_world_rotation: chain_world.inverse(),
                    rotate_towards_player: false,
                    uniform_scale: small,
                    visual,
                    disappear_min: dmin,
                    disappear_max: dmax,
                };
                // BurstSliderDataRegisterer: the links carry a copy of the chain's object data
                let link_overrides = note_overrides(s.noodle.clone(), s.chroma.clone(), mods, obj_mv, chain_world, offset, offset, link_gb);
                links.push(defs.len() as u32);
                defs.push(NoteDef {
                    gameplay: GameplayType::BurstSliderElement,
                    scoring: ScoringType::ChainLink,
                    color: s.color,
                    cut_direction: CUT_ANY,
                    beat,
                    time,
                    line_index: line,
                    line_layer: layer,
                    before_jump_layer: r.head_before_jump_layer,
                    flip_line_index: line,
                    flip_y_side: 0.0,
                    angle_offset: angle,
                    rotation: s.rotation,
                    fake: s.fake,
                    chain: Some(chain_index),
                    slice_index: i,
                    spawn_time,
                    time_to_prev_color_note: st(d(num4) * d(num3)),
                    spawn,
                    replay_event: None,
                    result: NoteResult::None,
                    cut_at: f32::INFINITY,
                    end_bound: f32::INFINITY,
                    overrides: link_overrides,
                });
            }
            let chain_overrides = ObjectOverrides { noodle: s.noodle.clone().map(Box::new), chroma: s.chroma.clone().map(Box::new) };
            chains.push(ChainDef {
                color: s.color,
                beat: s.beat,
                time: r.time,
                tail_beat: s.tail_beat,
                tail_time: r.tail_time,
                slice_count: s.slice_count,
                squish_amount: s.squish,
                head_line_index: r.head_line,
                head_line_layer: r.head_layer,
                tail_line_index: r.tail_line,
                tail_line_layer: r.tail_layer,
                head_note,
                links,
                rotation: s.rotation,
                fake: s.fake,
                overrides: chain_overrides,
            });
        }

        let mut arcs: Vec<ArcDef> = Vec::with_capacity(first_chain);
        for s in &sliders[..first_chain] {
            let r = &s.row;
            // arcs with head time == tail time are skipped
            if s.beat == s.tail_beat {
                continue;
            }
            let (obj_mv, spawn_time) = spawn_of(s.noodle.as_ref(), r.time);
            let joy = track.jump_offset_y_at(spawn_time);
            // SliderController.Init: the ends' z distance at the NJS of the spawn moment (Noodle: the arc's own NJS)
            let njs_spawn = obj_mv.map_or_else(|| movement.njs_at(r.time - spawn_ahead), |m| m.njs);
            let (mut ne_head, mut ne_tail, mut head_gb, mut tail_gb) =
                (None, None, mx::gravity_base(me, r.head_layer, r.head_before_jump_layer, joy), mx::gravity_base(me, r.tail_layer, r.tail_before_jump_layer, joy));
            if mods.noodle {
                let ([hx, hy, hs], [tx, ty, ts]) = ne_slider_lanes(s);
                ne_head = Some(Vec2::new(ne_x(hx), ne_highest(hy, 0.0)));
                ne_tail = Some(Vec2::new(ne_x(tx), ne_highest(ty, 0.0)));
                head_gb = st(d(ne_highest(hy, joy)) - d(ne_y(hs)));
                tail_gb = st(d(ne_highest(ty, joy)) - d(ne_y(ts)));
            }
            let arc_world = s.noodle.as_ref().filter(|_| mods.noodle).and_then(|o| o.world_rotation).unwrap_or(yaw_deg(s.rotation as f32));
            let arc_overrides = ObjectOverrides {
                noodle: s.noodle.clone().map(|mut o| {
                    o.movement = obj_mv;
                    o.init_world_rotation = arc_world;
                    Box::new(o)
                }),
                chroma: s.chroma.clone().map(Box::new),
            };
            let mut def = ArcDef {
                color: s.color,
                beat: s.beat,
                time: r.time,
                tail_beat: s.tail_beat,
                tail_time: r.tail_time,
                head_line_index: r.head_line,
                head_line_layer: r.head_layer,
                head_cut_direction: s.head_cut,
                head_control_point_length_multiplier: s.head_mult,
                head_angle_offset: r.head_angle_offset,
                tail_line_index: r.tail_line,
                tail_line_layer: r.tail_layer,
                tail_cut_direction: s.tail_cut,
                tail_control_point_length_multiplier: s.tail_mult,
                tail_angle_offset: r.tail_angle_offset,
                mid_anchor_mode: s.mid_anchor,
                rotation: s.rotation,
                tail_rotation: s.tail_rotation,
                has_head_note: r.has_head_note,
                has_tail_note: r.has_tail_note,
                head_before_jump_layer: r.head_before_jump_layer,
                tail_before_jump_layer: r.tail_before_jump_layer,
                head_note: r.head_note.and_then(|h| note_map[h as usize]),
                tail_note: r.tail_note.and_then(|h| note_map[h as usize]),
                fake: s.fake,
                spawn_time,
                jump_offset_y: joy,
                ne_head,
                ne_tail,
                head_gravity_base: head_gb,
                tail_gravity_base: tail_gb,
                world_rotation: arc_world,
                path: ArcPath::default(),
                random: 0.0,
                attract_from: f32::INFINITY,
                head_result: None,
                end_bound: f32::INFINITY,
                overrides: arc_overrides,
            };
            def.path = build_arc_path(&def, njs_spawn, me);
            def.random = crate::arcs::arc_random(&def);
            // SliderMovement: despawned once the tail is past 3/4 of its jump (at the slowest NJS)
            let max_hjd = obj_mv.map_or(movement.max_half_jump_duration, |m| m.half_jump_duration);
            def.end_bound = r.tail_time + 0.5 * max_hjd + 1e-3;
            arcs.push(def);
        }

        let mut obstacles: Vec<ObstacleDef> = Vec::with_capacity(build_obstacles.len());
        for o in build_obstacles {
            let (time, duration, layer, line_index, width, rotation) = (o.time, o.duration, o.layer, o.line_index, o.width, o.rotation);
            let (mut noodle, chroma) = (o.noodle.clone(), o.chroma.clone());
            let (obj_mv, spawn_time) = spawn_of(noodle.as_ref(), time);
            let joy = track.jump_offset_y_at(spawn_time);
            let (mut move_offset, mut w, mut h) = obstacle_spawn(me, line_index, layer, width, o.height, joy);
            let mut init_mv = movement.at(time - spawn_ahead);
            let mut mark_mv = movement.at(st(d(time) + d(duration) + d(AVOID_MARK_TIME_OFFSET)));
            let mut world_rotation = yaw_deg(rotation as f32);
            if let (true, Some(n)) = (mods.noodle, noodle.as_mut()) {
                // SpawnDataManager.GetObstacleSpawnData: no 0.1 floor, the height cap only without a custom height
                let width_lanes = n.size[0].unwrap_or(width as f32);
                if mirror {
                    if let Some(x) = n.start_x {
                        n.start_x = Some(-(x + width_lanes));
                    } else if n.size[0].is_some() {
                        n.start_x = Some((o.map_line_index - 2) as f32 - width_lanes);
                    }
                }
                let li = n.start_x.map(|x| x + 2.0).unwrap_or(line_index as f32);
                let ll = n.start_y.unwrap_or(layer as f32);
                let y = st(d(st(d(ne_y(ll)) + d(OBSTACLE_VERTICAL_OFFSET))) + d(joy));
                h = match n.size[1] {
                    Some(sh) => st(d(sh) * 0.6f32 as f64),
                    None => st(o.height as f64 * 0.6f32 as f64).min(st(d(OBSTACLE_TOP_POS_Y) - d(y))),
                };
                w = st(d(width_lanes) * 0.6f32 as f64);
                let x = st(d(ne_x(li)) + (d(w) - 0.6f32 as f64) * 0.5);
                move_offset = Vec3::new(x, y, 0.0);
                if let Some(r) = n.world_rotation {
                    world_rotation = r;
                }
                if let Some(om) = obj_mv {
                    init_mv = override_movement(om);
                    mark_mv = init_mv;
                }
                n.movement = obj_mv;
                n.init_world_rotation = world_rotation;
                // InternalNoteOffset: the wall's lane x / y
                n.note_offset = Vec3::new(move_offset.x, move_offset.y, 0.0);
            }
            // a Zen preview keeping decorative or strictly non-interactable walls only
            if let Some(z) = options.zen {
                let noodle_ref = noodle.as_ref().filter(|_| mods.noodle);
                let heck_ref = heck.as_deref().filter(|_| mods.noodle);
                match z.walls {
                    crate::preview::ZenWalls::Decorative if !decorative_wall_with_heck(o.fake, noodle_ref, heck_ref, move_offset.x, w) => continue,
                    crate::preview::ZenWalls::NonInteractable if !o.fake && wall_can_become_interactable(noodle_ref, heck_ref) => continue,
                    _ => {}
                }
            }
            let mut init_length = obstacle_length(&init_mv, duration);
            if let Some(len) = noodle.as_ref().filter(|_| mods.noodle).and_then(|n| n.size[2]) {
                init_length = st(d(len) * 0.6f32 as f64);
            }
            let noodle_ref = noodle.as_ref().filter(|_| mods.noodle);
            let heck_ref = heck.as_deref().filter(|_| mods.noodle);
            obstacles.push(ObstacleDef {
                decorative: decorative_wall_with_heck(o.fake, noodle_ref, heck_ref, move_offset.x, w),
                non_interactable: o.fake || !wall_can_become_interactable(noodle_ref, heck_ref),
                beat: o.beat,
                time,
                duration,
                line_index,
                line_layer: layer,
                width,
                height: o.height,
                rotation,
                fake: o.fake,
                spawn_time,
                jump_offset_y: joy,
                move_offset,
                obstacle_width: w,
                obstacle_height: h,
                init_length,
                world_rotation,
                // finishedMovement: elapsed > moveDuration + jumpDuration + duration (the avoided mark's values)
                end_bound: time + mark_mv.half_jump_duration + duration.max(0.0) + 1e-3,
                overrides: ObjectOverrides { noodle: noodle.map(Box::new), chroma: chroma.map(Box::new) },
            });
        }

        let provider_inputs = ProviderInputs {
            njs: movement.init_njs,
            note_jump_value: match movement.value {
                NoteJumpValue::BeatOffset(o) => o,
                NoteJumpValue::JumpDuration(h) => h,
            },
            jump_distance: movement.at(0.0).jump_distance,
            song_length: map.info.song_duration,
            ..ProviderInputs::default()
        };
        let mut level = Level {
            notes: defs,
            obstacles,
            arcs,
            chains,
            movement,
            rotation_mode,
            mirrored: mirror,
            modifiers,
            replay: track.clone(),
            timeline: timeline.clone(),
            options: options.clone(),
            view: crate::view::View::default(),
            unmatched_events: 0,
            unmatched_notes: 0,
            mods,
            heck: heck.clone(),
            provider_inputs,
            noodle_filtered: 0,
            spawn_filters: None,
            events_by_delivery: Vec::new(),
            event_note: Vec::new(),
            layout: layout.clone(),
        };
        let broken = level.match_replay();
        level.finish_replay_results();
        level.retime_bounds();
        if mods.noodle {
            level.spawn_filters = Some(SpawnFilters {
                note_spawn: level.notes.iter().map(|n| n.spawn_time).collect(),
                obstacle_end: level.obstacles.iter().map(|o| o.end_bound).collect(),
                arc_end: level.arcs.iter().map(|a| a.end_bound).collect(),
            });
            level.apply_spawn_filters(None);
        }
        Candidate { level, broken }
    }

    /// The Noodle spawn filter ([`noodle_filtered`]) over the objects spawning after `from` (None: every object). It
    /// reads the first frame at or past the spawn, so a streamed replay decides it again for objects spawning past the
    /// frames it had. Returns, per kind (notes, walls, arcs), the earliest spawn the filter flipped (infinity: none).
    fn apply_spawn_filters(&mut self, from: Option<f32>) -> [f32; 3] {
        let mut flipped = [f32::INFINITY; 3];
        let Some(f) = self.spawn_filters.take() else { return flipped };
        let pending = |spawn: f32| from.is_none_or(|t| spawn > t);
        for (i, &spawn) in f.note_spawn.iter().enumerate() {
            if !pending(spawn) {
                continue;
            }
            let s = if noodle_filtered(&self.replay, spawn, self.notes[i].time) { f32::INFINITY } else { spawn };
            if s.to_bits() != self.notes[i].spawn_time.to_bits() {
                self.notes[i].spawn_time = s;
                self.notes[i].end_bound = self.note_end_bound(i);
                flipped[0] = flipped[0].min(spawn);
            }
        }
        for (o, &end) in self.obstacles.iter_mut().zip(&f.obstacle_end) {
            if !pending(o.spawn_time) {
                continue;
            }
            let b = if noodle_filtered(&self.replay, o.spawn_time, st(d(o.time) + d(o.duration))) { f32::NEG_INFINITY } else { end };
            if b.to_bits() != o.end_bound.to_bits() {
                o.end_bound = b;
                flipped[1] = flipped[1].min(o.spawn_time);
            }
        }
        for (a, &end) in self.arcs.iter_mut().zip(&f.arc_end) {
            if !pending(a.spawn_time) {
                continue;
            }
            let b = if noodle_filtered(&self.replay, a.spawn_time, a.tail_time) { f32::NEG_INFINITY } else { end };
            if b.to_bits() != a.end_bound.to_bits() {
                a.end_bound = b;
                flipped[2] = flipped[2].min(a.spawn_time);
            }
        }
        self.noodle_filtered = self.notes.iter().filter(|n| n.spawn_time == f32::INFINITY).count()
            + self.obstacles.iter().filter(|o| o.end_bound == f32::NEG_INFINITY).count()
            + self.arcs.iter().filter(|a| a.end_bound == f32::NEG_INFINITY).count();
        self.spawn_filters = Some(f);
        flipped
    }

    /// A Noodle `time` property re-times the despawn: such objects' live window stays open and the evaluation decides.
    fn retime_bounds(&mut self) {
        let Some(heck) = self.heck.clone() else { return };
        if !self.mods.noodle {
            return;
        }
        let timed = |o: &ObjectOverrides| o.tracks().iter().any(|&t| heck.has_prop(t, crate::heck::Prop::Time));
        for o in self.obstacles.iter_mut() {
            if o.end_bound.is_finite() && timed(&o.overrides) {
                o.end_bound = f32::MAX;
            }
        }
        for a in self.arcs.iter_mut() {
            if a.end_bound.is_finite() && timed(&a.overrides) {
                a.end_bound = f32::MAX;
            }
        }
    }

    /// Set by whoever resolves the color scheme (the light show).
    pub fn set_provider_colors(&mut self, colors: [[f32; 4]; 11]) {
        self.provider_inputs.colors = colors;
    }

    /// Every BSOR note event to its map object (the replay loader's setIds + tryFindingNotes + the bomb match). Returns
    /// the number of non-bomb events left unmatched after the time pass (the left-handed test).
    fn match_replay(&mut self) -> usize {
        let game_minor = self.replay.game_minor_version;
        // scoring objects: color notes and chain links (fakes excluded), in beat order (stable)
        let mut scoring: Vec<u32> = (0..self.notes.len() as u32)
            .filter(|&i| {
                let n = &self.notes[i as usize];
                !n.fake && n.gameplay != GameplayType::Bomb && n.color != ColorType::None
            })
            .collect();
        scoring.sort_by(|&a, &b| self.notes[a as usize].beat.total_cmp(&self.notes[b as usize].beat));
        let ids: Vec<[i32; 4]> = scoring.iter().map(|&i| self.note_ids(i, game_minor)).collect();

        let mut event_note: Vec<Option<u32>> = vec![None; self.replay.events.len()];
        // non-bomb events by spawn time (stable)
        let mut remaining: Vec<u32> = (0..self.replay.events.len() as u32).filter(|&e| !self.replay.events[e as usize].is_bomb).collect();
        remaining.sort_by(|&a, &b| self.replay.events[a as usize].spawn_time.total_cmp(&self.replay.events[b as usize].spawn_time));
        let mut found = vec![false; scoring.len()];
        for (j, &ni) in scoring.iter().enumerate() {
            let t = self.notes[ni as usize].time;
            let mut m = 0;
            while m < remaining.len() {
                let ev = &self.replay.events[remaining[m] as usize];
                let diff = d(ev.spawn_time) - d(t);
                if diff > 1.0 {
                    break;
                }
                if diff.abs() < 0.0005 && ids[j].contains(&ev.id) {
                    event_note[remaining[m] as usize] = Some(ni);
                    found[j] = true;
                    remaining.remove(m);
                    break;
                }
                m += 1;
            }
        }
        let broken = remaining.len();
        // second pass: unmatched map notes take the first unmatched event with one of their ids
        for (j, &ni) in scoring.iter().enumerate() {
            if found[j] {
                continue;
            }
            if let Some(pos) = remaining.iter().position(|&e| ids[j].contains(&self.replay.events[e as usize].id)) {
                event_note[remaining[pos] as usize] = Some(ni);
                found[j] = true;
                remaining.remove(pos);
            }
        }
        // bombs: the first bomb event within 10 ms of the bomb's time with its id (or no id)
        for bi in 0..self.notes.len() {
            let n = &self.notes[bi];
            if n.gameplay != GameplayType::Bomb || n.fake {
                continue;
            }
            let id = n.line_index * 1000 + n.line_layer * 100 + 3 * 10 + CUT_ANY;
            let id_scoring = id + (ScoringType::NoScore.value() + 2) * 10000;
            let hit = self.replay.events.iter().position(|e| {
                e.is_bomb && e.spawn_time < n.time + 0.01 && e.spawn_time > n.time - 0.01 && (e.id == 0 || e.id == id || e.id == id_scoring)
            });
            if let Some(e) = hit {
                if event_note[e].is_none() {
                    event_note[e] = Some(bi as u32);
                }
            }
        }
        self.unmatched_events = remaining.len();
        self.unmatched_notes = found.iter().filter(|f| !**f).count();
        self.event_note = event_note;
        broken
    }

    /// The BeatLeader note ids a map scoring object can carry: plain, with scoring, alternative and legacy.
    pub(crate) fn note_ids(&self, i: u32, game_minor: i32) -> [i32; 4] {
        self.note_id_forms(i, game_minor).map(|f| f.0)
    }

    /// The scoring type the recorded session gave replay event `e`'s object: the one its matched id form carries (the
    /// alternative and legacy forms are other versions' assignments); the level's own for a plain id.
    pub fn event_scoring(&self, e: usize) -> Option<ScoringType> {
        let ni = self.event_note(e)?;
        let id = self.replay.events[e].id;
        let forms = self.note_id_forms(ni, self.replay.game_minor_version);
        Some(match forms.iter().position(|f| f.0 == id) {
            Some(k) if k > 0 => ScoringType::from_value(forms[k].1 - 2).unwrap_or(self.notes[ni as usize].scoring),
            _ => self.notes[ni as usize].scoring,
        })
    }

    /// [`Level::note_ids`] with the scoring type value (+ 2) each form carries (0 for the plain id).
    fn note_id_forms(&self, i: u32, game_minor: i32) -> [(i32, i32); 4] {
        let n = &self.notes[i as usize];
        let color = match n.color {
            ColorType::A => 0,
            ColorType::B => 1,
            ColorType::None => 3,
        };
        let link = n.gameplay == GameplayType::BurstSliderElement;
        // links carry the chain's HEAD lane in the id; from game 1.29 on the last link uses its own (the tail's)
        let (line, layer) = match n.chain {
            Some(c) if link => (self.chains[c as usize].head_line_index, self.chains[c as usize].head_line_layer),
            _ => (n.line_index, n.line_layer),
        };
        let cut = if link { CUT_ANY } else { n.cut_direction };
        let mut id = line * 1000 + layer * 100 + color * 10 + cut;
        // a link is ChainLinkArcHead when an arc starts on it
        let mut scoring = n.scoring;
        if link && self.arcs.iter().any(|a| (a.beat - n.beat).abs() < 0.005 && a.head_line_index == line && a.head_line_layer == layer) {
            scoring = ScoringType::ChainLinkArcHead;
        }
        let st_v = scoring.value() + 2;
        let id_with_scoring = id + st_v * 10000;
        let last_link = link && n.chain.is_some_and(|c| n.slice_index == self.chains[c as usize].slice_count - 1);
        let alt = match scoring {
            ScoringType::ChainHead => ScoringType::ArcHead.value() + 2,
            ScoringType::ArcHead => ScoringType::ChainHead.value() + 2,
            ScoringType::ChainHeadArcTail => ScoringType::ArcTail.value() + 2,
            ScoringType::ChainHeadArcHead => ScoringType::ArcHead.value() + 2,
            ScoringType::ChainHeadArcHeadArcTail => ScoringType::ArcTail.value() + 2,
            ScoringType::ChainLinkArcHead => {
                if game_minor >= 29 && last_link {
                    id = n.line_index * 1000 + n.line_layer * 100 + color * 10 + cut;
                }
                ScoringType::ChainLink.value() + 2
            }
            ScoringType::ArcHeadArcTail => ScoringType::ArcHead.value() + 2,
            ScoringType::ChainLink if game_minor >= 29 && last_link => {
                id = n.line_index * 1000 + n.line_layer * 100 + color * 10 + cut;
                st_v
            }
            _ => st_v,
        };
        let legacy = match scoring {
            ScoringType::ArcTail => ScoringType::Normal.value() + 2,
            ScoringType::ArcHeadArcTail => ScoringType::ArcTail.value() + 2,
            ScoringType::ChainHeadArcTail => ScoringType::ChainHead.value() + 2,
            ScoringType::ChainLinkArcHead => ScoringType::ChainLink.value() + 2,
            ScoringType::ChainHeadArcHead => ScoringType::ChainHead.value() + 2,
            ScoringType::ChainHeadArcHeadArcTail => ScoringType::ChainHeadArcTail.value() + 2,
            _ => st_v,
        };
        let base = line * 1000 + layer * 100 + color * 10 + cut;
        [(base, 0), (id_with_scoring, st_v), (id + alt * 10000, alt), (id + legacy * 10000, legacy)]
    }

    /// Results, cut times and live bounds from the match.
    fn finish_replay_results(&mut self) {
        for (e, note) in self.event_note.iter().enumerate() {
            let Some(ni) = note else { continue };
            let ev = &self.replay.events[e];
            let n = &mut self.notes[*ni as usize];
            n.replay_event = Some(e as u32);
            n.result = if ev.is_bomb {
                NoteResult::Bomb
            } else {
                match ev.event_type {
                    NoteEventType::Good => NoteResult::Good,
                    NoteEventType::Bad => NoteResult::Bad,
                    NoteEventType::Miss => NoteResult::Miss,
                    NoteEventType::Bomb => NoteResult::Bomb,
                    NoteEventType::Other(_) => NoteResult::None,
                }
            };
            // cut notes and hit bombs disappear in the replayer's delivery frame; missed ones fly to the end of the jump
            if matches!(n.result, NoteResult::Good | NoteResult::Bad | NoteResult::Bomb) {
                n.cut_at = ev.delivered_at;
            }
        }
        for i in 0..self.notes.len() {
            self.notes[i].end_bound = self.note_end_bound(i);
        }
        for a in self.arcs.iter_mut() {
            let head = a.head_note.map(|h| &self.notes[h as usize]);
            a.head_result = head.and_then(|h| h.replay_event).map(|e| {
                let ev = &self.replay.events[e as usize];
                (ev.event_time, ev.event_type != NoteEventType::Good)
            });
            // SliderController.SetSaberAttraction: on at the head note's good cut, or when the intensity fade-in starts
            // (a headless arc at its head time, a missed / badly cut head after the dip); an arc headed by a chain tail
            // has a head but no head note: never attracted
            a.attract_from = if self.options.preview {
                f32::INFINITY
            } else if !a.has_head_note {
                a.time
            } else if a.head_note.is_none() {
                f32::INFINITY
            } else {
                match a.head_result {
                    Some((t, true)) => t + crate::arcs::FADE_OUT_DURATION + crate::arcs::STAY_OFF_DURATION,
                    Some((t, false)) => t,
                    None => a.time,
                }
            };
        }
        let mut by_delivery: Vec<u32> = (0..self.replay.events.len() as u32).collect();
        by_delivery.sort_by(|&a, &b| self.replay.events[a as usize].delivered_at.total_cmp(&self.replay.events[b as usize].delivered_at));
        self.events_by_delivery = by_delivery;
    }

    /// Live bound of note `i`: its cut, or the end of its jump (note time + the half jump duration of the missed mark).
    fn note_end_bound(&self, i: usize) -> f32 {
        let n = &self.notes[i];
        let hjd = match n.overrides.noodle.as_ref().and_then(|o| o.movement) {
            Some(m) => m.half_jump_duration,
            None => self.movement.at(st(d(n.time) + d(MISSED_TIME_OFFSET))).half_jump_duration,
        };
        if !n.spawn_time.is_finite() {
            return f32::NEG_INFINITY;
        }
        // a Noodle `time` property re-times the despawn: the evaluation decides
        if let (true, Some(h)) = (self.mods.noodle, self.heck.as_ref()) {
            if n.overrides.tracks().iter().any(|&t| h.has_prop(t, crate::heck::Prop::Time)) {
                return n.cut_at.min(f32::MAX);
            }
        }
        n.cut_at.min(n.time + hjd + 1e-3)
    }

    /// Adds frames of a streamed replay: moves the cuts whose delivery they settle and decides the Noodle spawn filter
    /// again past the frames setup (or the previous append) had.
    pub fn append_frames(&mut self, frames: &[bsr_format::bsor::Frame]) -> FrameChanges {
        let previous_last = self.replay.last_frame_time();
        let reordered = self.replay.reordered_frames;
        let changed = self.replay.append_frames(frames);
        let from = if self.replay.reordered_frames != reordered { None } else { previous_last };
        let moved = self.apply_deliveries(&changed);
        let refiltered = self.apply_spawn_filters(from);
        self.refresh_spawn_head(from);
        FrameChanges { moved, refiltered }
    }

    /// The streamed replay's last frame is in.
    pub fn finish_frames(&mut self) -> FrameChanges {
        let previous_last = self.replay.last_frame_time();
        let changed = self.replay.finish_frames();
        let moved = self.apply_deliveries(&changed);
        let refiltered = self.apply_spawn_filters(previous_last);
        self.refresh_spawn_head(previous_last);
        FrameChanges { moved, refiltered }
    }

    /// The DA / GN arrow distances read the head at a note's spawn: notes spawning past the frames setup (or the
    /// previous append) had take the frames received now. `from` None = every note (frames arrived out of order).
    fn refresh_spawn_head(&mut self, from: Option<f32>) {
        if self.rotation_mode {
            return;
        }
        for i in 0..self.notes.len() {
            let n = &self.notes[i];
            // a note the spawn filter drops keeps the distances of its unfiltered spawn (as in setup)
            let spawn = self.spawn_filters.as_ref().map_or(n.spawn_time, |f| f.note_spawn[i]);
            if from.is_some_and(|f| spawn < f) {
                continue;
            }
            let hz = self.replay.head_position(spawn).z;
            let (min, max) = disappear_distances(&self.movement, hz, n.spawn.visual, spawn, n.spawn.move_offset.z);
            let sp = &mut self.notes[i].spawn;
            sp.disappear_min = min;
            sp.disappear_max = max;
        }
    }

    fn apply_deliveries(&mut self, events: &[u32]) -> Vec<(u32, f32)> {
        let mut moved = Vec::new();
        for &e in events {
            let Some(ni) = self.event_note(e as usize) else { continue };
            let i = ni as usize;
            if !matches!(self.notes[i].result, NoteResult::Good | NoteResult::Bad | NoteResult::Bomb) {
                continue;
            }
            let previous = self.notes[i].end_bound;
            self.notes[i].cut_at = self.replay.events[e as usize].delivered_at;
            self.notes[i].end_bound = self.note_end_bound(i);
            if self.notes[i].end_bound.to_bits() != previous.to_bits() {
                moved.push((ni, previous));
            }
        }
        if !events.is_empty() {
            let ev = &self.replay.events;
            self.events_by_delivery.sort_by(|&a, &b| ev[a as usize].delivered_at.total_cmp(&ev[b as usize].delivered_at).then(a.cmp(&b)));
        }
        moved
    }

    /// A map preview's note events changed: the replay track, the match, results, cut times and live bounds again (the
    /// layout and the spawn filters stay).
    pub fn rematch(&mut self, replay: &Replay) {
        self.replay = ReplayTrack::new(replay);
        for n in self.notes.iter_mut() {
            n.replay_event = None;
            n.result = NoteResult::None;
            n.cut_at = f32::INFINITY;
        }
        self.match_replay();
        self.finish_replay_results();
    }

    /// [`decorative_wall_with_heck`] (Noodle's data and tracks only on a Noodle map).
    pub fn wall_is_decorative(&self, i: usize) -> bool {
        self.obstacles.get(i).is_some_and(|o| o.decorative)
    }

    /// Whether wall `i` is strictly non-interactable (fake or permanently uninteractable Noodle wall).
    pub fn wall_is_non_interactable(&self, i: usize) -> bool {
        self.obstacles.get(i).is_some_and(|o| o.non_interactable)
    }

    pub fn event_note(&self, event: usize) -> Option<u32> {
        self.event_note.get(event).copied().flatten()
    }

    /// headPseudoLocalZOnlyPos.z, which every lane position follows; 0 in 90/360.
    #[inline]
    pub fn head_z(&self, t: f32) -> f32 {
        if self.rotation_mode {
            0.0
        } else {
            self.replay.head_position(t).z
        }
    }

    /// Without the jump offset.
    pub fn highest_jump_y(layer: i32) -> f32 {
        highest_jump_y(layer)
    }
}

/// SpawnDataManager.Get2DNoteOffset x for a float lane.
fn ne_x(line: f32) -> f32 {
    st((d(st(-1.5)) + d(line)) * 0.6f32 as f64)
}

/// SpawnDataManager.LineYPosForLineLayer for a float layer.
fn ne_y(layer: f32) -> f32 {
    st(0.25f32 as f64 + d(layer) * 0.6f32 as f64)
}

/// SpawnDataManager.HighestJumpPosYForLineLayer: Noodle's linear fit for every object (vanilla: 0.85 / 1.4 / 1.9).
fn ne_highest(layer: f32, joy: f32) -> f32 {
    st(0.525f32 as f64 * d(layer) + 0.858_333f32 as f64 + d(joy))
}

/// NoodleMovementDataProvider.InitObject: an object with its own NJS or spawn offset gets a fixed BeatOffset jump.
/// Mod bug not ported: the default offset is InitData.noteJumpValue, a duration in seconds under BeatLeader's fixed jump
/// duration; the difficulty's offset is used.
fn object_movement(o: &NoodleObject, base: &MovementModel, map_offset: f32, spawn: f32) -> Option<ObjectMovement> {
    if o.njs.is_none() && o.spawn_offset.is_none() {
        return None;
    }
    let njs = o.njs.unwrap_or_else(|| base.njs_at(spawn));
    let offset = o.spawn_offset.unwrap_or(map_offset);
    let beats = half_jump_duration_in_beats(START_HALF_JUMP_BEATS, MAX_HALF_JUMP_DISTANCE, njs, base.one_beat_duration, offset);
    let hjd = st(d(base.one_beat_duration) * d(beats));
    let jd = st(d(hjd) * 2.0);
    let dist = st(d(njs) * d(jd));
    Some(ObjectMovement { njs, half_jump_duration: hjd, jump_duration: jd, half_jump_distance: st(d(dist) * 0.5) })
}

/// SpawnDataManager.GetSpawnAheadTime: moveDuration + jumpDuration / 2.
fn noodle_ahead(base: &MovementModel, obj: Option<ObjectMovement>, time: f32) -> f32 {
    let hjd = obj.map_or_else(|| base.at(time).half_jump_duration, |m| m.half_jump_duration);
    st(d(MOVE_DURATION) + d(hjd))
}

/// NoodleObjectsCallbacksManager: an object is processed on the first frame at or past its spawn and spawned only if
/// that frame's song time is before its end.
fn noodle_filtered(track: &ReplayTrack, spawn: f32, end: f32) -> bool {
    let processed = if track.has_frames() { track.delivery_time(spawn) } else { spawn };
    !(processed < end)
}

/// A note's overrides with the NoteInitNoodlifier values Noodle derives at Init.
#[allow(clippy::too_many_arguments)]
fn note_overrides(
    noodle: Option<NoodleObject>,
    chroma: Option<ChromaObject>,
    mods: Mods,
    obj_mv: Option<ObjectMovement>,
    world_rotation: Quat,
    move_offset: Vec3,
    jump_end: Vec3,
    gravity_base: f32,
) -> ObjectOverrides {
    let noodle = noodle.map(|mut o| {
        if mods.noodle {
            o.movement = obj_mv;
            o.init_world_rotation = world_rotation;
            // InternalNoteOffset: the jump end's x at the apex height
            o.note_offset = Vec3::new(jump_end.x, st(d(move_offset.y) + d(gravity_base)), 0.0);
        }
        Box::new(o)
    });
    ObjectOverrides { noodle, chroma: chroma.map(Box::new) }
}

/// DisappearingArrowControllerBase.CalculateMinMaxDistance; `head_z` at the spawn.
fn disappear_distances(movement: &MovementModel, head_z: f32, visual: VisualModifier, spawn: f32, move_offset_z: f32) -> (f32, f32) {
    let mv = movement.at(spawn);
    let move_end_z = st(d(st(d(head_z) + d(mv.move_end_z()))) + d(move_offset_z));
    let ghost = visual == VisualModifier::Ghost;
    let max = st(d(move_end_z) * 0.8f32 as f64).min(if ghost { 10.0 } else { 14.0 });
    let min = st(d(move_end_z) * 0.5).min(if ghost { 4.0 } else { 8.0 });
    (min, max)
}

/// NoteJump.Init's (end, middle) rotations: with random rotation the middle one adds a _randomRotations entry picked
/// by the note time and the jump end's lane x / before-jump y.
fn jump_rotations(note_time: f32, end_angle: f32, jump_end_offset: Vec3, random: bool) -> (Quat, Quat) {
    const RANDOM_ROTATIONS: [[f32; 3]; 10] = [
        [-0.954_387_1, -0.118_378_4, 0.274_101_9],
        [0.768_085_4, -0.088_055_21, 0.634_264_2],
        [-0.678_015_7, 0.306_681, -0.668_013_1],
        [0.125_501_4, 0.939_864_3, 0.317_654_6],
        [0.365_105, -0.366_497_4, -0.855_790_9],
        [-0.879_065_3, -0.062_447_48, -0.472_593_4],
        [0.018_863_05, -0.806_579_8, 0.590_824_1],
        [-0.145_543_5, 0.890_144_5, 0.431_809_9],
        [0.076_511_93, 0.947_472_5, -0.310_550_8],
        [0.130_698_3, -0.250_843_8, -0.959_163_9],
    ];
    let end = euler_deg(0.0, 0.0, end_angle);
    if !random {
        return (end, end);
    }
    let v = jump_end_offset;
    let key = round_to_int(st(d(note_time) * 10.0 + d(v.x) * 2.0 + d(v.y) * 2.0));
    let index = (key % 10).unsigned_abs() as usize;
    let r = RANDOM_ROTATIONS[index];
    // _endRotation.eulerAngles (0, 0, end mod 360) + random · 20
    let ez = wrap360(end_angle);
    let middle = euler_deg(st(d(r[0]) * 20.0), st(d(r[1]) * 20.0), st(d(ez) + d(r[2]) * 20.0));
    (end, middle)
}

/// BurstSliderSpawner.BezierCurve: position and tangent.
fn bezier2(p0: Vec2, p1: Vec2, p2: Vec2, t: f32) -> (Vec2, Vec2) {
    let num = 1.0 - t;
    let pos = num * num * p0 + 2.0 * num * t * p1 + t * t * p2;
    let tangent = 2.0 * (1.0 - t) * (p1 - p0) + 2.0 * t * (p2 - p1);
    (pos, tangent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_middle_rotation_index() {
        // a game dump: the note at 42.12556 (x -0.3, y 0.25) with _endRotation (0, 0, 180) -> index 1
        let (_, m) = jump_rotations(42.125_56, -180.0, Vec3::new(-0.3, 0.25, 0.25), true);
        let want = euler_deg(15.36171, 358.23889, 192.68529);
        assert!(m.dot(want).abs() > 0.999_999, "{m:?} vs {want:?}");
    }

    #[test]
    fn obstacle_spawn_data() {
        // a full-height wall of width 2 in lane 1
        let (o, w, h) = obstacle_spawn(Me::default(), 1, 0, 2, 5, 0.0);
        assert!(o.x.abs() < 1e-6 && (o.y - 0.1).abs() < 1e-6);
        assert!((w - 1.2).abs() < 1e-6 && (h - 3.0).abs() < 1e-6);
        // a crouch wall, raised by the jump offset
        let (o, _, h) = obstacle_spawn(Me::default(), 0, 2, 1, 3, 0.1);
        assert!((o.y - 1.4).abs() < 1e-6 && (h - 1.7).abs() < 1e-5);
    }

    #[test]
    fn rotation_table_strictly_before() {
        use bsr_format::beatmap::RotationEvent;
        let mut m = Beatmap::parse(br#"{"version":"3.0.0","colorNotes":[]}"#, None, None).unwrap();
        m.rotation_events = vec![RotationEvent { beat: 0.0, rotation: 15.0 }, RotationEvent { beat: 4.0, rotation: -30.0 }];
        let t = RotationTable::new(&m);
        // a positive first event at beat 0 seeds the baseline; an event at beat 4 affects objects after beat 4 only
        assert_eq!(t.at(0.0), 15);
        assert_eq!(t.at(4.0), 15);
        assert_eq!(t.at(4.01), -15);
    }
}

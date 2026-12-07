//! The protocol between the viewer and an extension module: a separately built program (a wasm module the page loads,
//! a library linked into a native build) that draws through the viewer. The viewer owns the GPU, the passes and the
//! per-view frame bindings; it sends [`Message`]s and the module answers each with a command stream ([`Command`]s).
//! Both are little-endian byte strings, so the two sides share no code but this crate.
//!
//! Preset files reach the module once each ([`Message::Asset`]); slots of the mod's equipped lists take them with a
//! group's settings ([`Message::Equip`], [`Message::Settings`], [`Message::Unequip`]).
//!
//! Ids are chosen by the module, one namespace per [`Kind`]. A module's work ([`Command::Dispatch`],
//! [`Command::OffscreenPass`]) runs at the start of the viewer's next frame, in order (work waiting on a pipeline still
//! being built later: [`FrameInput::ready_through`]); each [`Message::Frame`] answer's
//! [`Command::Draw`]s and [`Command::ScreenPass`] replace the previous frame's. Scene draws bind the viewer's frame at
//! group 0 ([`FRAME_WGSL`]) and the module's bind groups from group 1; screen draws bind the viewer's screen textures at
//! group 0 ([`SCREEN_WGSL`]) and the module's from group 1; offscreen draws and dispatches bind the module's from group 0.
//!
//! MIT licensed (crates/bsr-ext/LICENSE), unlike the rest of the workspace.

#![forbid(unsafe_code)]

use std::fmt;

/// Bumped on any change to the messages, the commands or [`FRAME_WGSL`]; the viewer refuses a module of another version.
pub const VERSION: u32 = 8;

/// The WGSL declarations of group 0 of a scene draw.
pub const FRAME_WGSL: &str = include_str!("frame.wgsl");

/// The WGSL declarations of group 0 of a screen draw ([`Target::Screen`]).
pub const SCREEN_WGSL: &str = include_str!("screen.wgsl");

/// ReeSabers' EquipCategory: the mod's equipped lists (EquippedPresets) by category.
pub mod category {
    pub const SABERS: u8 = 0;
    pub const CONTROLLERS: u8 = 1;
    pub const MENU: u8 = 2;
    pub const PLATFORM: u8 = 3;
    pub const HEADSET: u8 = 4;
    pub const NOTES: u8 = 5;
    pub const BOMBS: u8 = 6;
}

/// The groups a list holds at most (BeatLeader's profile setups).
pub const MAX_GROUPS: u8 = 4;

/// Unity layers (CameraUtils' VisibilityLayer) and the culling masks the mod's CameraUtils gives its cameras.
pub mod layer {
    pub const HMD_ONLY: u8 = 7;
    pub const NOTE: u8 = 8;
    pub const NOTE_DEBRIS: u8 = 9;
    pub const SABER: u8 = 12;
    pub const DESKTOP_ONLY: u8 = 18;
    pub const ALWAYS_VISIBLE: u8 = 21;
    pub const DESKTOP_ONLY_AND_REFLECTED: u8 = 23;
    pub const HMD_ONLY_AND_REFLECTED: u8 = 24;
    pub const ALWAYS_VISIBLE_AND_REFLECTED: u8 = 26;

    const fn bit(layer: u8) -> u32 {
        1 << layer
    }

    /// CullingMaskUtils.SetupHMDCamera: a stereo camera's mask.
    pub const fn hmd(mask: u32) -> u32 {
        (mask | bit(ALWAYS_VISIBLE) | bit(ALWAYS_VISIBLE_AND_REFLECTED) | bit(HMD_ONLY) | bit(HMD_ONLY_AND_REFLECTED)) & !(bit(DESKTOP_ONLY) | bit(DESKTOP_ONLY_AND_REFLECTED))
    }

    /// CullingMaskUtils.SetupDesktopCamera: a mono camera's mask (FPFC's main camera too).
    pub const fn desktop(mask: u32) -> u32 {
        (mask | bit(ALWAYS_VISIBLE) | bit(ALWAYS_VISIBLE_AND_REFLECTED) | bit(DESKTOP_ONLY) | bit(DESKTOP_ONLY_AND_REFLECTED)) & !(bit(HMD_ONLY) | bit(HMD_ONLY_AND_REFLECTED))
    }

    /// CullingMaskUtils.SetupMirrorCamera: the mirror camera's mask through ToMirrorMask, within the mask of the camera
    /// it reflects for.
    pub const fn mirror(mirror_mask: u32, camera_mask: u32) -> u32 {
        ((mirror_mask | bit(ALWAYS_VISIBLE_AND_REFLECTED) | bit(DESKTOP_ONLY_AND_REFLECTED) | bit(HMD_ONLY_AND_REFLECTED)) & !(bit(ALWAYS_VISIBLE) | bit(DESKTOP_ONLY) | bit(HMD_ONLY))) & camera_mask
    }
}

/// [`NoteInstance::kind`]: ReeSabers' NoteKind.
pub mod note_kind {
    pub const NOTE: u8 = 0;
    pub const CHAIN_HEAD: u8 = 1;
    pub const CHAIN_LINK: u8 = 2;
    pub const BOMB: u8 = 3;
}

/// [`NoteInstance::flags`] bits.
pub mod note_flag {
    /// Cut direction Any.
    pub const DOT: u8 = 1;
    /// A chain's last link (GameplayNotesManager.IsLastLink: timeToNextColorNote over 0.4 s).
    pub const LAST_LINK: u8 = 2;
    pub const FAKE: u8 = 4;
    /// The viewer doesn't draw it now (NoteState.visible false: before its jump, a Noodle note out of view).
    pub const HIDDEN: u8 = 8;
}

/// [`HideVanilla::notes`] bits: the base game's note parts (VanillaNotePart) a color's equipped notes replace.
pub mod vanilla_note {
    pub const NOTE_BODY: u16 = 1;
    pub const NOTE_ARROW: u16 = 2;
    pub const NOTE_DOT: u16 = 4;
    pub const CHAIN_HEAD_BODY: u16 = 8;
    pub const CHAIN_HEAD_ARROW: u16 = 16;
    pub const CHAIN_HEAD_DOT: u16 = 32;
    pub const CHAIN_LINK: u16 = 64;
    /// A chain's last link ([`super::note_flag::LAST_LINK`]).
    pub const CHAIN_TAIL: u16 = 128;
}

/// [`HideVanilla::debris`] bits: the note kinds whose cut halves the viewer leaves out.
pub mod vanilla_debris {
    pub const NOTE: u8 = 1;
    pub const CHAIN_HEAD: u8 = 2;
    pub const CHAIN_LINK: u8 = 4;
}

/// [`HideVanilla::scene`] bits: VanillaGameplayScenePart.
pub mod vanilla_scene {
    pub const PLATFORM: u8 = 1;
    pub const TRACK: u8 = 2;
    pub const DYNAMIC_SCENERY: u8 = 4;
    pub const STATIC_SCENERY: u8 = 8;
    pub const PARTICLES: u8 = 16;
    pub const SKYBOX: u8 = 32;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub &'static str);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------------------------------------------------------------
// Wire encoding

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(Error("truncated"));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().unwrap())
    }
}

/// A value's encoding: fixed-width little-endian numbers, u32-counted lists and byte strings, a u8 flag before an
/// option.
pub trait Wire<'a>: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(r: &mut Reader<'a>) -> Result<Self>;
}

macro_rules! wire_num {
    ($($t:ty),*) => {$(
        impl<'a> Wire<'a> for $t {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                Ok(<$t>::from_le_bytes(r.array()?))
            }
        }
    )*};
}
wire_num!(u8, u16, u32, u64, i32, f32, f64);

impl<'a> Wire<'a> for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        match u8::get(r)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error("bad bool")),
        }
    }
}

impl<'a> Wire<'a> for &'a [u8] {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        out.extend_from_slice(self);
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        let n = u32::get(r)? as usize;
        r.take(n)
    }
}

impl<'a> Wire<'a> for &'a str {
    fn put(&self, out: &mut Vec<u8>) {
        self.as_bytes().put(out);
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        std::str::from_utf8(<&[u8]>::get(r)?).map_err(|_| Error("bad utf-8"))
    }
}

impl<'a, T: Wire<'a>> Wire<'a> for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            None => out.push(0),
            Some(v) => {
                out.push(1);
                v.put(out);
            }
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        match u8::get(r)? {
            0 => Ok(None),
            1 => Ok(Some(T::get(r)?)),
            _ => Err(Error("bad option")),
        }
    }
}

impl<'a, T: Wire<'a>> Wire<'a> for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        let n = u32::get(r)? as usize;
        // every element takes at least a byte: a corrupt count can't reserve past the input
        if n > r.remaining() {
            return Err(Error("bad count"));
        }
        (0..n).map(|_| T::get(r)).collect()
    }
}

impl<'a, T: Wire<'a>, const N: usize> Wire<'a> for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        let v = (0..N).map(|_| T::get(r)).collect::<Result<Vec<T>>>()?;
        v.try_into().map_err(|_| Error("array"))
    }
}

macro_rules! wire_struct {
    ($name:ident { $($field:ident),* $(,)? }) => {
        impl<'a> Wire<'a> for $name {
            fn put(&self, out: &mut Vec<u8>) {
                $(self.$field.put(out);)*
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                Ok($name { $($field: Wire::get(r)?),* })
            }
        }
    };
    ($name:ident<'a> { $($field:ident),* $(,)? }) => {
        impl<'a> Wire<'a> for $name<'a> {
            fn put(&self, out: &mut Vec<u8>) {
                $(self.$field.put(out);)*
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                Ok($name { $($field: Wire::get(r)?),* })
            }
        }
    };
}

macro_rules! wire_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident = $value:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name {
            $($(#[$vm])* $variant = $value),*
        }
        impl<'a> Wire<'a> for $name {
            fn put(&self, out: &mut Vec<u8>) {
                out.push(*self as u8);
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                match u8::get(r)? {
                    $($value => Ok($name::$variant),)*
                    _ => Err(Error(concat!("bad ", stringify!($name)))),
                }
            }
        }
    };
}

// ---------------------------------------------------------------------------------------------------------------------
// Viewer -> module

/// A group's place in the mod's equipped lists (EquippedPresets.Get(category, hand)): `category` ([`category`]),
/// `hand` (0 left / color A, 1 right / color B; 0 for Platform, Headset and Bombs), `index` the group's place in the
/// list (0 first, below [`MAX_GROUPS`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Slot {
    pub category: u8,
    pub hand: u8,
    pub index: u8,
}
wire_struct!(Slot { category, hand, index });

/// ColorControllerSettings: `ty` ColorTransformType (Original 0, HueOverride 1, HueShift 2, NotesColor 3),
/// `color_source` NotesColorSource (SameHand 0, OppositeHand 1, Left 2, Right 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSettings {
    pub ty: u8,
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
    pub hue_shift_per_second: f32,
    pub fake_glow_multiplier: f32,
    pub color_source: u8,
}
wire_struct!(ColorSettings { ty, hue, saturation, value, hue_shift_per_second, fake_glow_multiplier, color_source });

impl ColorSettings {
    /// ColorControllerSettings.Identity.
    pub const IDENTITY: ColorSettings = ColorSettings { ty: 0, hue: 0.0, saturation: 1.0, value: 1.0, hue_shift_per_second: 0.0, fake_glow_multiplier: 1.0, color_source: 0 };
}

impl Default for ColorSettings {
    fn default() -> ColorSettings {
        ColorSettings::IDENTITY
    }
}

/// TweaksConfig: multipliers, 1 for none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tweaks {
    pub scale: f32,
    pub thickness: f32,
    pub blur: f32,
    pub trail_length: f32,
    pub trail_width: f32,
    pub particles_count: f32,
    pub distortion: f32,
}
wire_struct!(Tweaks { scale, thickness, blur, trail_length, trail_width, particles_count, distortion });

impl Tweaks {
    /// TweaksConfig.Identity.
    pub const IDENTITY: Tweaks = Tweaks { scale: 1.0, thickness: 1.0, blur: 1.0, trail_length: 1.0, trail_width: 1.0, particles_count: 1.0, distortion: 1.0 };
}

impl Default for Tweaks {
    fn default() -> Tweaks {
        Tweaks::IDENTITY
    }
}

/// VisibilitySettings: `mode` VisibilityMode (Simple 0, Advanced 1), `layer_override` the Advanced mode's Unity layer
/// (None: Saber, the mod's default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    pub mode: u8,
    pub hmd: bool,
    pub desktop: bool,
    pub reflections: bool,
    pub layer_override: Option<u8>,
    pub in_game: bool,
    pub in_menu: bool,
    pub in_vr: bool,
    pub in_fpfc: bool,
}
wire_struct!(Visibility { mode, hmd, desktop, reflections, layer_override, in_game, in_menu, in_vr, in_fpfc });

impl Visibility {
    /// VisibilitySettings.Everything.
    pub const EVERYTHING: Visibility = Visibility { mode: 0, hmd: true, desktop: true, reflections: true, layer_override: None, in_game: true, in_menu: true, in_vr: true, in_fpfc: true };
}

impl Default for Visibility {
    fn default() -> Visibility {
        Visibility::EVERYTHING
    }
}

/// A group's settings (ModuleGroupConfig without its preset), field for field BeatLeader's SetupDocument group.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroupSettings {
    pub color: ColorSettings,
    pub tweaks: Tweaks,
    pub ignore_smoothing: bool,
    pub visibility: Visibility,
}
wire_struct!(GroupSettings { color, tweaks, ignore_smoothing, visibility });

impl GroupSettings {
    /// The group a single preset is equipped with where no setup says otherwise (the page's `?reesaber=`, bsr-shot's
    /// `--ext-preset`): the mod's identity, but the color of the same hand's notes (ColorSettings NotesColor, SameHand).
    pub fn notes_color() -> GroupSettings {
        GroupSettings { color: ColorSettings { ty: 3, ..ColorSettings::IDENTITY }, ..GroupSettings::default() }
    }
}

/// A pose in the viewer's world (Unity space, after Noodle's player track).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: [f32; 3],
    /// x, y, z, w
    pub rotation: [f32; 4],
}
wire_struct!(Pose { position, rotation });

impl Default for Pose {
    fn default() -> Pose {
        Pose { position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    /// The saber's pose as the viewer draws it (smoothing, the saber offset, tricks applied): the blade along +Z.
    pub pose: Pose,
    /// The saber color: the scheme's (or a Chroma recolor), gamma space.
    pub color: [f32; 4],
    /// False where the viewer hides this saber (a hidden-objects filter, a Vivify prefab).
    pub visible: bool,
    /// The earliest note time among the spawned notes of this saber's color (not bombs, not fakes); f32::MAX when none.
    pub closest_note_time: f32,
}
wire_struct!(Hand { pose, color, visible, closest_note_time });

impl Default for Hand {
    fn default() -> Hand {
        Hand { pose: Pose::default(), color: [0.0; 4], visible: false, closest_note_time: f32::MAX }
    }
}

/// The replay's game state at the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameState {
    pub combo: u32,
    pub multiplier: u32,
    /// 0..1
    pub energy: f32,
    /// Bad cuts, missed notes and bomb hits so far (walls don't count).
    pub misses: u32,
    /// The score so far over the maximum score so far, 0..1; 0 before the first scored note.
    pub relative_score: f32,
}
wire_struct!(GameState { combo, multiplier, energy, misses, relative_score });

wire_enum!(NoteEventKind { Good = 0, Bad = 1, Miss = 2, Bomb = 3 });

/// A replay note event, in the frame BeatLeader's replayer raises it: the frame after the first game frame at or past
/// its cut time (spawnTime - timeDeviation; a freeze's first frozen frame for one the crossing frame reaches).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteEvent {
    pub kind: NoteEventKind,
    /// The cutting saber (0 left, 1 right) for cuts; the note's color for a miss; 255 when none (a bomb hit, a passed
    /// bomb).
    pub hand: u8,
    /// The event's own time (the replay's eventTime).
    pub song_time: f32,
    /// False for notes the score ignores (scoring type Ignore): the game starts no scoring for them.
    pub scored: bool,
    /// The cut's pre-swing / post-swing / accuracy points, their total, and the cut's distance to the note's center.
    pub before: u32,
    pub after: u32,
    pub accuracy: u32,
    pub total: u32,
    pub center_distance: f32,
}
wire_struct!(NoteEvent { kind, hand, song_time, scored, before, after, accuracy, total, center_distance });

wire_enum!(ViewKind { Main = 0, Mirror = 1, Side = 2, Camera = 3 });

wire_enum!(
    /// Which camera a view stands for in CameraUtils' terms: a mono (desktop, FPFC) or a stereo (HMD) camera.
    Eye { Desktop = 0, Hmd = 1 }
);

/// A view the frame renders; a draw's `views` mask selects kinds by `1 << kind`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub kind: ViewKind,
    pub index: u8,
    pub view: [[f32; 4]; 4],
    pub view_proj: [[f32; 4]; 4],
    pub position: [f32; 3],
    pub size: [u32; 2],
    /// The Unity layers it renders (a culling mask, `1 << layer`): the game camera's, through CameraUtils' masks
    /// ([`layer::hmd`], [`layer::desktop`], a mirror's [`layer::mirror`]).
    pub layers: u32,
    /// The camera it stands for (a mirror: the camera it reflects for).
    pub eye: Eye,
}
wire_struct!(View { kind, index, view, view_proj, position, size, layers, eye });

/// A live note, bomb, chain head or chain link (GameplayNotesManager's hosted notes, RiddenNote).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteInstance {
    /// Stable while the note lives; another spawn of the same note (after a seek) keeps it.
    pub id: u32,
    /// [`note_kind`]
    pub kind: u8,
    /// 0 color A, 1 color B (bombs 0).
    pub color: u8,
    /// [`note_flag`] bits.
    pub flags: u8,
    /// NoteData.lineIndex, noteLineLayer.
    pub lane: i32,
    pub row: i32,
    /// NoteData.time.
    pub hit_time: f32,
    /// RiddenNote.CutAngle: Repeat(270 + RotationAngle(cutDirection) + cutDirectionAngleOffset, 360), degrees.
    pub cut_angle: f32,
    /// The note cube's world matrix (Noodle's scale and shear kept) as affine columns: x, y, z axes, then the position.
    pub world: [f32; 12],
    /// The note's color as its material block holds it (the scheme's or Chroma's), linear.
    pub rgba: [f32; 4],
    /// The cube's `_Cutout` as its block holds it (1 - Noodle's dissolve, unclamped) and `_CutoutTexOffset`.
    pub body_cutout: f32,
    pub body_noise: [f32; 3],
    /// The arrow's (or dot's) `_Cutout` (1 - its transparency: DA / GN ramp, Noodle's dissolveArrow) and
    /// `_CutoutTexOffset`; zeros on chain links and bombs.
    pub arrow_cutout: f32,
    pub arrow_noise: [f32; 3],
}
wire_struct!(NoteInstance { id, kind, color, flags, lane, row, hit_time, cut_angle, world, rgba, body_cutout, body_noise, arrow_cutout, arrow_noise });

/// A cut note's half (NoteDebris) as the viewer draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebrisInstance {
    /// The note it was cut from, but: `id` the half's own (stable while it flies), `world` the half's note mesh frame
    /// (the note's frame as the half carries it, the note's scale kept), and both cutouts and noises the half's block
    /// (`_Cutout` over its life, its `_CutoutTexOffset`).
    pub note: NoteInstance,
    /// NoteDebris' `_CutPlane` in that frame: the half keeps dot(p, xyz) + w >= 0.
    pub cut_plane: [f32; 4],
}
wire_struct!(DebrisInstance { note, cut_plane });

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameInput {
    pub index: u64,
    /// The viewer's clock (Unity's Time.time), seconds: the song time, so it goes back with a seek.
    pub clock: f64,
    pub song_time: f32,
    /// The frame's step: the replay frame's where the viewer follows the replay's frames. A pcref capture's crossing
    /// frame has its whole deltaTime (the harness trims only the song step), its frozen frames 0.
    pub dt: f32,
    /// The playhead jumped (a seek, a restart): history-based effects start over.
    pub seek: bool,
    /// The same game frame drawn again (the page paused, the camera free): view-dependent work only. Per-frame state
    /// (trail points, smoothing, counters) stays as it was. A pcref capture's frozen frames are game frames, not redraws.
    pub redraw: bool,
    pub hands: [Hand; 2],
    pub head: Pose,
    pub game: GameState,
    pub events: Vec<NoteEvent>,
    pub views: Vec<View>,
    /// The sabers' poses (as `hands`) at the game's previous frames, newest first, up to [`HISTORY_FRAMES`]: the frames of
    /// the game's clock (the replay's recorded frames; a pcref capture run's own) spaced back from this frame, so a
    /// frame between two recorded ones keeps the recorded spacing. A pcref capture's frozen frames come first. Empty
    /// where the viewer has no clock.
    pub history: Vec<[Pose; 2]>,
    /// The MainEffect (bloom) is on: shaders take their MAIN_EFFECT_ENABLED variant, else their fake glow.
    pub main_effect: bool,
    /// Four colors of the environment's lights (LightWithIdManager's current colors, rgb premultiplied by alpha, a 0),
    /// one per layer: an even split of the v3 light groups (each group's first, middle and last light averaged), else
    /// the first light switch of event types 1 to 4, else every lit light's average in all four. ReeSabers' host takes
    /// them for its environment map's light layers (EnvironmentMapManager, the Baked reflections). Zeros without an
    /// environment.
    pub light_layers: [[f32; 4]; 4],
    /// Every live note, bomb, chain head and link, in the viewer's order. A new id is a spawn, a missing one a despawn;
    /// a seek starts over.
    pub notes: Vec<NoteInstance>,
    /// Every cut half the viewer draws now (none while it hides debris), as `notes`: a new id is a spawn.
    pub debris: Vec<DebrisInstance>,
    /// How many of the module's calls (its Hello the first) are done: their answers' pipelines all built (the viewer
    /// builds them off its frame thread) and their queued work all run. Draws of a pipeline still building are skipped,
    /// and work touching anything made at or after the oldest such pipeline waits, in order, until it is built.
    /// u64::MAX: the viewer builds what an answer makes in the call that makes it, so this frame's answer is built when
    /// used too.
    pub ready_through: u64,
}
wire_struct!(FrameInput { index, clock, song_time, dt, seek, redraw, hands, head, game, events, views, history, main_effect, light_layers, notes, debris, ready_through });

/// The game frames [`FrameInput::history`] holds at most.
pub const HISTORY_FRAMES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blob<'a> {
    pub key: &'a str,
    pub data: &'a [u8],
}
wire_struct!(Blob<'a> { key, data });

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayInfo<'a> {
    /// The replay's custom data entries.
    pub blobs: Vec<Blob<'a>>,
    /// (song time s, bpm) where each tempo starts; empty when unknown.
    pub bpm: Vec<[f32; 2]>,
    pub note_jump_duration: f32,
    pub song_duration: f32,
    /// The map's last note time (not bombs, not fakes); 0 without notes.
    pub last_note_time: f32,
    /// The replay's modifiers string (BeatLeader's, e.g. "DA,GN"): Ghost Notes and Disappearing Arrows leave the
    /// color notes unhosted (GameplayNotesManager.ColorNotesHosted).
    pub modifiers: &'a str,
    /// The color scheme's saber colors A and B, gamma (NoteColorsLookAlike).
    pub scheme: [[f32; 4]; 2],
    /// The game runs in FPFC (no HMD; the pcref harness): groups take their visibility's `in_fpfc`, else `in_vr`.
    pub fpfc: bool,
}
wire_struct!(ReplayInfo<'a> { blobs, bpm, note_jump_duration, song_duration, last_note_time, modifiers, scheme, fpfc });

#[derive(Clone, Debug, PartialEq)]
pub enum Message<'a> {
    /// The first message; answered with [`Command::Version`].
    Hello { version: u32 },
    /// A preset file (a `.reesaber` zip or a JSON preset) under a key of the viewer's choosing (the presets portal's
    /// file id): sent once however many slots equip it.
    Asset { key: u32, name: &'a str, data: &'a [u8] },
    /// No slot equips the asset any more.
    DropAsset { key: u32 },
    Replay(ReplayInfo<'a>),
    Frame(FrameInput),
    /// The slot's group (re)placed: the asset's preset with `settings`.
    Equip { slot: Slot, asset: u32, settings: GroupSettings },
    /// The slot's group keeps its preset and takes `settings`.
    Settings { slot: Slot, settings: GroupSettings },
    /// The slot empty; the list's later groups keep their slots.
    Unequip { slot: Slot },
}

impl<'a> Message<'a> {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Message::Hello { version } => {
                0u32.put(&mut out);
                version.put(&mut out);
            }
            Message::Asset { key, name, data } => {
                1u32.put(&mut out);
                key.put(&mut out);
                name.put(&mut out);
                data.put(&mut out);
            }
            Message::DropAsset { key } => {
                2u32.put(&mut out);
                key.put(&mut out);
            }
            Message::Replay(r) => {
                3u32.put(&mut out);
                r.put(&mut out);
            }
            Message::Frame(f) => {
                4u32.put(&mut out);
                f.put(&mut out);
            }
            Message::Equip { slot, asset, settings } => {
                5u32.put(&mut out);
                slot.put(&mut out);
                asset.put(&mut out);
                settings.put(&mut out);
            }
            Message::Settings { slot, settings } => {
                6u32.put(&mut out);
                slot.put(&mut out);
                settings.put(&mut out);
            }
            Message::Unequip { slot } => {
                7u32.put(&mut out);
                slot.put(&mut out);
            }
        }
        out
    }

    pub fn decode(bytes: &'a [u8]) -> Result<Message<'a>> {
        let mut r = Reader::new(bytes);
        let m = match u32::get(&mut r)? {
            0 => Message::Hello { version: Wire::get(&mut r)? },
            1 => Message::Asset { key: Wire::get(&mut r)?, name: Wire::get(&mut r)?, data: Wire::get(&mut r)? },
            2 => Message::DropAsset { key: Wire::get(&mut r)? },
            3 => Message::Replay(Wire::get(&mut r)?),
            4 => Message::Frame(Wire::get(&mut r)?),
            5 => Message::Equip { slot: Wire::get(&mut r)?, asset: Wire::get(&mut r)?, settings: Wire::get(&mut r)? },
            6 => Message::Settings { slot: Wire::get(&mut r)?, settings: Wire::get(&mut r)? },
            7 => Message::Unequip { slot: Wire::get(&mut r)? },
            _ => return Err(Error("unknown message")),
        };
        if r.remaining() != 0 {
            return Err(Error("trailing message bytes"));
        }
        Ok(m)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Module -> viewer: resources

wire_enum!(
    /// The id namespaces.
    Kind { Shader = 0, Layout = 1, RenderPipeline = 2, ComputePipeline = 3, Buffer = 4, Texture = 5, View = 6, Sampler = 7, BindGroup = 8 }
);

wire_enum!(
    /// The color formats a module's textures and offscreen targets can take.
    TextureFormat {
        R8Unorm = 0, Rg8Unorm = 1, Rgba8Unorm = 2, Rgba8UnormSrgb = 3, R16Float = 4, Rg16Float = 5, Rgba16Float = 6,
        R32Float = 7, Rg32Float = 8, Rgba32Float = 9, R32Uint = 10, Rg32Uint = 11, Rgba32Uint = 12, Rg11b10Ufloat = 13,
    }
);

impl TextureFormat {
    /// Bytes per texel.
    pub fn texel_size(self) -> u32 {
        use TextureFormat::*;
        match self {
            R8Unorm => 1,
            Rg8Unorm | R16Float => 2,
            Rgba8Unorm | Rgba8UnormSrgb | Rg16Float | R32Float | R32Uint | Rg11b10Ufloat => 4,
            Rgba16Float | Rg32Float | Rg32Uint => 8,
            Rgba32Float | Rgba32Uint => 16,
        }
    }
}

wire_enum!(TextureDim { D2 = 0, D2Array = 1, Cube = 2, CubeArray = 3, D3 = 4 });

/// Texture usages (COPY_DST always).
pub mod texture_usage {
    pub const SAMPLED: u8 = 1;
    pub const RENDER: u8 = 2;
    pub const STORAGE: u8 = 4;
    pub const COPY_SRC: u8 = 8;
}

/// Buffer usages (COPY_DST always).
pub mod buffer_usage {
    pub const VERTEX: u8 = 1;
    pub const INDEX: u8 = 2;
    pub const UNIFORM: u8 = 4;
    pub const STORAGE: u8 = 8;
    pub const INDIRECT: u8 = 16;
    pub const COPY_SRC: u8 = 32;
}

/// Shader stages.
pub mod stage {
    pub const VERTEX: u8 = 1;
    pub const FRAGMENT: u8 = 2;
    pub const COMPUTE: u8 = 4;
}

wire_enum!(SampleType { Float = 0, UnfilterableFloat = 1, Depth = 2, Sint = 3, Uint = 4 });
wire_enum!(StorageAccess { WriteOnly = 0, ReadOnly = 1, ReadWrite = 2 });
wire_enum!(SamplerKind { Filtering = 0, NonFiltering = 1, Comparison = 2 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingType {
    Uniform,
    Storage { read_only: bool },
    Texture { sample: SampleType, dim: TextureDim, multisampled: bool },
    StorageTexture { format: TextureFormat, access: StorageAccess, dim: TextureDim },
    Sampler(SamplerKind),
}

impl<'a> Wire<'a> for BindingType {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            BindingType::Uniform => out.push(0),
            BindingType::Storage { read_only } => {
                out.push(1);
                read_only.put(out);
            }
            BindingType::Texture { sample, dim, multisampled } => {
                out.push(2);
                sample.put(out);
                dim.put(out);
                multisampled.put(out);
            }
            BindingType::StorageTexture { format, access, dim } => {
                out.push(3);
                format.put(out);
                access.put(out);
                dim.put(out);
            }
            BindingType::Sampler(k) => {
                out.push(4);
                k.put(out);
            }
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        Ok(match u8::get(r)? {
            0 => BindingType::Uniform,
            1 => BindingType::Storage { read_only: Wire::get(r)? },
            2 => BindingType::Texture { sample: Wire::get(r)?, dim: Wire::get(r)?, multisampled: Wire::get(r)? },
            3 => BindingType::StorageTexture { format: Wire::get(r)?, access: Wire::get(r)?, dim: Wire::get(r)? },
            4 => BindingType::Sampler(Wire::get(r)?),
            _ => return Err(Error("bad BindingType")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutEntry {
    pub binding: u32,
    /// [`stage`] bits
    pub visibility: u8,
    pub ty: BindingType,
}
wire_struct!(LayoutEntry { binding, visibility, ty });

wire_enum!(AddressMode { ClampToEdge = 0, Repeat = 1, MirrorRepeat = 2 });
wire_enum!(FilterMode { Nearest = 0, Linear = 1 });
wire_enum!(Compare { Never = 0, Less = 1, Equal = 2, LessEqual = 3, Greater = 4, NotEqual = 5, GreaterEqual = 6, Always = 7 });

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerDesc {
    pub address: [AddressMode; 3],
    pub mag: FilterMode,
    pub min: FilterMode,
    pub mip: FilterMode,
    pub lod_min: f32,
    pub lod_max: f32,
    pub compare: Option<Compare>,
    /// 1 = off
    pub anisotropy: u16,
}
wire_struct!(SamplerDesc { address, mag, min, mip, lod_min, lod_max, compare, anisotropy });

wire_enum!(VertexFormat {
    Float32 = 0, Float32x2 = 1, Float32x3 = 2, Float32x4 = 3, Uint32 = 4, Uint32x2 = 5, Uint32x3 = 6, Uint32x4 = 7,
    Sint32 = 8, Sint32x2 = 9, Sint32x3 = 10, Sint32x4 = 11, Unorm8x4 = 12, Uint8x4 = 13, Float16x2 = 14, Float16x4 = 15,
    Uint16x2 = 16, Uint16x4 = 17, Unorm16x2 = 18, Unorm16x4 = 19,
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexAttribute {
    pub format: VertexFormat,
    pub offset: u64,
    pub location: u32,
}
wire_struct!(VertexAttribute { format, offset, location });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VertexBufferLayout {
    pub stride: u64,
    /// Stepped per instance instead of per vertex.
    pub instance: bool,
    pub attributes: Vec<VertexAttribute>,
}
wire_struct!(VertexBufferLayout { stride, instance, attributes });

wire_enum!(Topology { TriangleList = 0, TriangleStrip = 1, LineList = 2, LineStrip = 3, PointList = 4 });
wire_enum!(Cull { None = 0, Front = 1, Back = 2 });
wire_enum!(BlendFactor {
    Zero = 0, One = 1, Src = 2, OneMinusSrc = 3, SrcAlpha = 4, OneMinusSrcAlpha = 5, Dst = 6, OneMinusDst = 7,
    DstAlpha = 8, OneMinusDstAlpha = 9, SrcAlphaSaturated = 10,
});
wire_enum!(BlendOp { Add = 0, Subtract = 1, ReverseSubtract = 2, Min = 3, Max = 4 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendComponent {
    pub src: BlendFactor,
    pub dst: BlendFactor,
    pub op: BlendOp,
}
wire_struct!(BlendComponent { src, dst, op });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blend {
    pub color: BlendComponent,
    pub alpha: BlendComponent,
}
wire_struct!(Blend { color, alpha });

/// Color write mask bits.
pub mod write {
    pub const R: u8 = 1;
    pub const G: u8 = 2;
    pub const B: u8 = 4;
    pub const A: u8 = 8;
    pub const RGB: u8 = 7;
    pub const ALL: u8 = 15;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthState {
    pub write: bool,
    /// Reversed-Z: nearer is greater.
    pub compare: Compare,
}
wire_struct!(DepthState { write, compare });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The viewer's scene passes (the main view, the mirror, the side views): their color format, samples and depth.
    Scene,
    /// A module texture, one sample, no depth.
    Offscreen(TextureFormat),
    /// The resolved frame of a [`Command::ScreenPass`]'s composite: the scene's color format, one sample, no depth;
    /// group 0 the viewer's screen textures ([`SCREEN_WGSL`]), the module's layouts from group 1.
    Screen,
}

impl<'a> Wire<'a> for Target {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Target::Scene => out.push(0),
            Target::Offscreen(f) => {
                out.push(1);
                f.put(out);
            }
            Target::Screen => out.push(2),
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        Ok(match u8::get(r)? {
            0 => Target::Scene,
            1 => Target::Offscreen(Wire::get(r)?),
            2 => Target::Screen,
            _ => return Err(Error("bad Target")),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderPipelineDesc<'a> {
    pub id: u32,
    pub shader: u32,
    pub vertex_entry: &'a str,
    pub fragment_entry: Option<&'a str>,
    pub target: Target,
    /// The module's layouts: groups 1.. of a scene or screen pipeline (group 0 is the viewer's), groups 0.. offscreen.
    pub layouts: Vec<u32>,
    pub buffers: Vec<VertexBufferLayout>,
    pub topology: Topology,
    pub cull: Cull,
    /// Unity's front faces wind clockwise; true for counter-clockwise.
    pub front_ccw: bool,
    /// None: no depth test or write (a scene pipeline still declares the scene's depth format).
    pub depth: Option<DepthState>,
    pub blend: Option<Blend>,
    /// [`write`] bits
    pub write_mask: u8,
}
wire_struct!(RenderPipelineDesc<'a> { id, shader, vertex_entry, fragment_entry, target, layouts, buffers, topology, cull, front_ccw, depth, blend, write_mask });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// size 0: to the buffer's end
    Buffer { id: u32, offset: u64, size: u64 },
    View(u32),
    Sampler(u32),
}

impl<'a> Wire<'a> for Resource {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Resource::Buffer { id, offset, size } => {
                out.push(0);
                id.put(out);
                offset.put(out);
                size.put(out);
            }
            Resource::View(id) => {
                out.push(1);
                id.put(out);
            }
            Resource::Sampler(id) => {
                out.push(2);
                id.put(out);
            }
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        Ok(match u8::get(r)? {
            0 => Resource::Buffer { id: Wire::get(r)?, offset: Wire::get(r)?, size: Wire::get(r)? },
            1 => Resource::View(Wire::get(r)?),
            2 => Resource::Sampler(Wire::get(r)?),
            _ => return Err(Error("bad Resource")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindEntry {
    pub binding: u32,
    pub resource: Resource,
}
wire_struct!(BindEntry { binding, resource });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureDesc {
    pub dim: TextureDim,
    pub format: TextureFormat,
    pub width: u32,
    pub height: u32,
    /// Array layers (6 per cube); the depth of a 3D texture.
    pub layers: u32,
    pub mips: u32,
    /// [`texture_usage`] bits
    pub usage: u8,
}
wire_struct!(TextureDesc { dim, format, width, height, layers, mips, usage });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewDesc {
    pub texture: u32,
    pub dim: TextureDim,
    pub base_mip: u32,
    pub mips: u32,
    pub base_layer: u32,
    pub layers: u32,
}
wire_struct!(ViewDesc { texture, dim, base_mip, mips, base_layer, layers });

wire_enum!(IndexFormat { Uint16 = 0, Uint32 = 1 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexSlot {
    pub buffer: u32,
    pub offset: u64,
}
wire_struct!(VertexSlot { buffer, offset });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexSlot {
    pub buffer: u32,
    pub offset: u64,
    pub format: IndexFormat,
}
wire_struct!(IndexSlot { buffer, offset, format });

#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// `1 << ViewKind` bits (scene draws); ignored in an offscreen pass.
    pub views: u8,
    /// The Unity render queue the draw belongs to (scene draws): the viewer draws it in that queue's place, after the
    /// environment's draws of the same queue, module draws of one queue in the order given.
    pub queue: i32,
    pub pipeline: u32,
    /// Bind groups from group 1 (scene) or group 0 (offscreen).
    pub groups: Vec<u32>,
    pub vertex: Vec<VertexSlot>,
    pub index: Option<IndexSlot>,
    /// Vertices, or indices with `index`.
    pub count: u32,
    pub instances: u32,
    pub first: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}
wire_struct!(Draw { views, queue, pipeline, groups, vertex, index, count, instances, first, base_vertex, first_instance });

impl Draw {
    /// A non-indexed draw of `count` vertices, one instance, no vertex buffers.
    pub fn new(views: u8, queue: i32, pipeline: u32, groups: Vec<u32>, count: u32) -> Draw {
        Draw { views, queue, pipeline, groups, vertex: Vec::new(), index: None, count, instances: 1, first: 0, base_vertex: 0, first_instance: 0 }
    }
}

/// Every scene view kind.
pub const ALL_VIEWS: u8 = 0x0f;

wire_enum!(LogLevel { Error = 0, Warn = 1, Info = 2, Debug = 3 });

/// The viewer's own objects the module's groups stand in for (the mod's Auto modes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HideVanilla {
    /// Per hand: the saber, its trail.
    pub sabers: [bool; 2],
    pub trails: [bool; 2],
    /// Per note color (0 A, 1 B): [`vanilla_note`] bits. Arcs stay.
    pub notes: [u16; 2],
    pub bomb: bool,
    /// [`vanilla_scene`] bits.
    pub scene: u8,
    /// The viewer's headset model.
    pub headset: bool,
    /// Per note color: [`vanilla_debris`] bits.
    pub debris: [u8; 2],
}
wire_struct!(HideVanilla { sabers, trails, notes, bomb, scene, headset, debris });

#[derive(Clone, Debug, PartialEq)]
pub enum Command<'a> {
    Version { version: u32, name: &'a str },
    /// A line for the viewer's log (the page's console: web/ext.js), e.g. a preset's module that can't be drawn.
    Log { level: LogLevel, text: &'a str },
    /// WGSL source.
    Shader { id: u32, source: &'a str },
    Layout { id: u32, entries: Vec<LayoutEntry> },
    RenderPipeline(RenderPipelineDesc<'a>),
    ComputePipeline { id: u32, shader: u32, entry: &'a str, layouts: Vec<u32> },
    /// Size in bytes; `usage`: [`buffer_usage`] bits.
    Buffer { id: u32, size: u64, usage: u8 },
    Texture { id: u32, desc: TextureDesc },
    View { id: u32, desc: ViewDesc },
    Sampler { id: u32, desc: SamplerDesc },
    BindGroup { id: u32, layout: u32, entries: Vec<BindEntry> },
    Free { kind: Kind, id: u32 },
    WriteBuffer { id: u32, offset: u64, data: &'a [u8] },
    /// Rows of `bytes_per_row` (tightly packed is fine), `size` = width, height, layers from `origin`.
    WriteTexture { id: u32, mip: u32, origin: [u32; 3], size: [u32; 3], bytes_per_row: u32, data: &'a [u8] },
    CopyBuffer { src: u32, src_offset: u64, dst: u32, dst_offset: u64, size: u64 },
    /// Workgroups x, y, z; `groups` from group 0.
    Dispatch { pipeline: u32, groups: Vec<u32>, count: [u32; 3] },
    /// Draws into one of the module's views; `clear`: rgba, else the contents are kept.
    OffscreenPass { color: u32, clear: Option<[f32; 4]>, draws: Vec<Draw> },
    Draw(Draw),
    /// The viewer's own parts hidden from now on, in place of the last such command's.
    HideVanilla(HideVanilla),
    /// This frame's pass over the main view after all its scene draws and before the MainEffect (Unity's
    /// CameraEvent.BeforeImageEffects): the viewer copies the resolved frame into its screen grab, clears the scene's
    /// color target to transparent black keeping its depth and stencil, runs `draws` there (scene pipelines, the frame
    /// at group 0; their `views` and `queue` unused), resolves them into its screen pass texture, then runs
    /// `composite` over the frame ([`Target::Screen`] pipelines). A frame's answer without one runs no pass.
    ScreenPass { draws: Vec<Draw>, composite: Vec<Draw> },
}

impl<'a> Command<'a> {
    fn tag(&self) -> u16 {
        match self {
            Command::Version { .. } => 0,
            Command::Log { .. } => 1,
            Command::Shader { .. } => 2,
            Command::Layout { .. } => 3,
            Command::RenderPipeline(_) => 4,
            Command::ComputePipeline { .. } => 5,
            Command::Buffer { .. } => 6,
            Command::Texture { .. } => 7,
            Command::View { .. } => 8,
            Command::Sampler { .. } => 9,
            Command::BindGroup { .. } => 10,
            Command::Free { .. } => 11,
            Command::WriteBuffer { .. } => 12,
            Command::WriteTexture { .. } => 13,
            Command::CopyBuffer { .. } => 14,
            Command::Dispatch { .. } => 15,
            Command::OffscreenPass { .. } => 16,
            Command::Draw(_) => 17,
            Command::HideVanilla(_) => 18,
            Command::ScreenPass { .. } => 19,
        }
    }

    fn put_payload(&self, out: &mut Vec<u8>) {
        match self {
            Command::Version { version, name } => {
                version.put(out);
                name.put(out);
            }
            Command::Log { level, text } => {
                level.put(out);
                text.put(out);
            }
            Command::Shader { id, source } => {
                id.put(out);
                source.put(out);
            }
            Command::Layout { id, entries } => {
                id.put(out);
                entries.put(out);
            }
            Command::RenderPipeline(d) => d.put(out),
            Command::ComputePipeline { id, shader, entry, layouts } => {
                id.put(out);
                shader.put(out);
                entry.put(out);
                layouts.put(out);
            }
            Command::Buffer { id, size, usage } => {
                id.put(out);
                size.put(out);
                usage.put(out);
            }
            Command::Texture { id, desc } => {
                id.put(out);
                desc.put(out);
            }
            Command::View { id, desc } => {
                id.put(out);
                desc.put(out);
            }
            Command::Sampler { id, desc } => {
                id.put(out);
                desc.put(out);
            }
            Command::BindGroup { id, layout, entries } => {
                id.put(out);
                layout.put(out);
                entries.put(out);
            }
            Command::Free { kind, id } => {
                kind.put(out);
                id.put(out);
            }
            Command::WriteBuffer { id, offset, data } => {
                id.put(out);
                offset.put(out);
                data.put(out);
            }
            Command::WriteTexture { id, mip, origin, size, bytes_per_row, data } => {
                id.put(out);
                mip.put(out);
                origin.put(out);
                size.put(out);
                bytes_per_row.put(out);
                data.put(out);
            }
            Command::CopyBuffer { src, src_offset, dst, dst_offset, size } => {
                src.put(out);
                src_offset.put(out);
                dst.put(out);
                dst_offset.put(out);
                size.put(out);
            }
            Command::Dispatch { pipeline, groups, count } => {
                pipeline.put(out);
                groups.put(out);
                count.put(out);
            }
            Command::OffscreenPass { color, clear, draws } => {
                color.put(out);
                clear.put(out);
                draws.put(out);
            }
            Command::Draw(d) => d.put(out),
            Command::HideVanilla(h) => h.put(out),
            Command::ScreenPass { draws, composite } => {
                draws.put(out);
                composite.put(out);
            }
        }
    }

    fn get_payload(tag: u16, r: &mut Reader<'a>) -> Result<Command<'a>> {
        let g = r;
        Ok(match tag {
            0 => Command::Version { version: Wire::get(g)?, name: Wire::get(g)? },
            1 => Command::Log { level: Wire::get(g)?, text: Wire::get(g)? },
            2 => Command::Shader { id: Wire::get(g)?, source: Wire::get(g)? },
            3 => Command::Layout { id: Wire::get(g)?, entries: Wire::get(g)? },
            4 => Command::RenderPipeline(Wire::get(g)?),
            5 => Command::ComputePipeline { id: Wire::get(g)?, shader: Wire::get(g)?, entry: Wire::get(g)?, layouts: Wire::get(g)? },
            6 => Command::Buffer { id: Wire::get(g)?, size: Wire::get(g)?, usage: Wire::get(g)? },
            7 => Command::Texture { id: Wire::get(g)?, desc: Wire::get(g)? },
            8 => Command::View { id: Wire::get(g)?, desc: Wire::get(g)? },
            9 => Command::Sampler { id: Wire::get(g)?, desc: Wire::get(g)? },
            10 => Command::BindGroup { id: Wire::get(g)?, layout: Wire::get(g)?, entries: Wire::get(g)? },
            11 => Command::Free { kind: Wire::get(g)?, id: Wire::get(g)? },
            12 => Command::WriteBuffer { id: Wire::get(g)?, offset: Wire::get(g)?, data: Wire::get(g)? },
            13 => Command::WriteTexture { id: Wire::get(g)?, mip: Wire::get(g)?, origin: Wire::get(g)?, size: Wire::get(g)?, bytes_per_row: Wire::get(g)?, data: Wire::get(g)? },
            14 => Command::CopyBuffer { src: Wire::get(g)?, src_offset: Wire::get(g)?, dst: Wire::get(g)?, dst_offset: Wire::get(g)?, size: Wire::get(g)? },
            15 => Command::Dispatch { pipeline: Wire::get(g)?, groups: Wire::get(g)?, count: Wire::get(g)? },
            16 => Command::OffscreenPass { color: Wire::get(g)?, clear: Wire::get(g)?, draws: Wire::get(g)? },
            17 => Command::Draw(Wire::get(g)?),
            18 => Command::HideVanilla(Wire::get(g)?),
            19 => Command::ScreenPass { draws: Wire::get(g)?, composite: Wire::get(g)? },
            _ => return Err(Error("unknown command")),
        })
    }

    /// Appends the command: u16 tag, u32 payload length, payload.
    pub fn put(&self, out: &mut Vec<u8>) {
        self.tag().put(out);
        let at = out.len();
        0u32.put(out);
        self.put_payload(out);
        let len = (out.len() - at - 4) as u32;
        out[at..at + 4].copy_from_slice(&len.to_le_bytes());
    }
}

/// Encodes commands one by one into an answer.
#[derive(Default)]
pub struct Commands {
    pub bytes: Vec<u8>,
}

impl Commands {
    pub fn push(&mut self, c: &Command<'_>) {
        c.put(&mut self.bytes);
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// The commands of an answer, in order.
pub fn decode_commands(bytes: &[u8]) -> Result<Vec<Command<'_>>> {
    let mut r = Reader::new(bytes);
    let mut out = Vec::new();
    while r.remaining() > 0 {
        let tag = u16::get(&mut r)?;
        let len = u32::get(&mut r)? as usize;
        let mut payload = Reader::new(r.take(len)?);
        out.push(Command::get_payload(tag, &mut payload)?);
        if payload.remaining() != 0 {
            return Err(Error("trailing command bytes"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let frame = FrameInput {
            index: 7,
            clock: 12.5,
            song_time: 3.25,
            dt: 1.0 / 90.0,
            seek: true,
            redraw: true,
            hands: [Hand { pose: Pose { position: [1.0, 2.0, 3.0], rotation: [0.0, 0.5, 0.0, 0.866] }, color: [1.0, 0.0, 0.0, 1.0], visible: true, closest_note_time: 3.5 }, Hand::default()],
            head: Pose::default(),
            game: GameState { combo: 12, multiplier: 4, energy: 0.75, misses: 1, relative_score: 0.9 },
            events: vec![NoteEvent { kind: NoteEventKind::Good, hand: 1, song_time: 3.2, scored: true, before: 70, after: 30, accuracy: 14, total: 114, center_distance: 0.05 }],
            views: vec![View { kind: ViewKind::Mirror, index: 0, view: [[1.0, 0.0, 0.0, 0.0]; 4], view_proj: [[0.0; 4]; 4], position: [0.0, 1.7, 0.0], size: [1920, 1080], layers: layer::mirror(1 << layer::SABER, layer::hmd(0x7fff_ffff)), eye: Eye::Hmd }],
            history: vec![[Pose { position: [0.5, 1.0, 0.25], rotation: [0.0, 0.0, 0.0, 1.0] }, Pose::default()]; 2],
            main_effect: true,
            light_layers: [[0.5, 0.25, 0.0, 0.0], [0.0; 4], [1.0, 1.0, 1.0, 0.0], [0.1, 0.2, 0.3, 0.0]],
            notes: vec![
                NoteInstance { id: 12, kind: note_kind::CHAIN_LINK, color: 1, flags: note_flag::LAST_LINK | note_flag::HIDDEN, lane: 2, row: -1, hit_time: 3.5, cut_angle: 270.0, world: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.25, 1.0, 9.0], rgba: [0.75, 0.0, 0.1, 1.0], body_cutout: 0.25, body_noise: [1.0, -2.0, 3.0], arrow_cutout: 0.0, arrow_noise: [0.0; 3] },
                NoteInstance { id: 13, kind: note_kind::BOMB, color: 0, flags: 0, lane: 0, row: 0, hit_time: 4.0, cut_angle: 90.0, world: [0.0; 12], rgba: [0.0; 4], body_cutout: -0.5, body_noise: [0.0; 3], arrow_cutout: 1.0, arrow_noise: [4.0, 5.0, -6.0] },
            ],
            debris: vec![DebrisInstance {
                note: NoteInstance { id: 25, kind: note_kind::NOTE, color: 0, flags: note_flag::DOT, lane: 1, row: 2, hit_time: 3.0, cut_angle: 180.0, world: [0.5; 12], rgba: [0.1, 0.2, 0.3, 1.0], body_cutout: 0.4, body_noise: [0.1, 0.2, 0.3], arrow_cutout: 0.4, arrow_noise: [0.1, 0.2, 0.3] },
                cut_plane: [0.0, 0.6, 0.8, -0.05],
            }],
            ready_through: 5,
        };
        let blob = [1u8, 2, 3];
        let settings = GroupSettings {
            color: ColorSettings { ty: 2, hue: -0.25, saturation: 0.5, value: 2.0, hue_shift_per_second: 0.1, fake_glow_multiplier: 3.0, color_source: 3 },
            tweaks: Tweaks { scale: 1.5, thickness: 2.0, blur: 0.0, trail_length: 0.5, trail_width: 10.0, particles_count: 0.25, distortion: 1.0 },
            ignore_smoothing: true,
            visibility: Visibility { mode: 1, hmd: false, layer_override: Some(layer::DESKTOP_ONLY_AND_REFLECTED), in_fpfc: false, ..Visibility::EVERYTHING },
        };
        let slot = Slot { category: category::SABERS, hand: 1, index: 3 };
        let messages = [
            Message::Hello { version: VERSION },
            Message::Asset { key: 41, name: "a.reesaber", data: &[9, 8, 7] },
            Message::DropAsset { key: 41 },
            Message::Replay(ReplayInfo { blobs: vec![Blob { key: "reesabers:drivers-replay", data: &blob }], bpm: vec![[0.0, 120.0]], note_jump_duration: 0.5, song_duration: 180.0, last_note_time: 175.25, modifiers: "DA,FS", scheme: [[0.78, 0.08, 0.08, 1.0], [0.16, 0.56, 0.82, 1.0]], fpfc: true }),
            Message::Frame(frame),
            Message::Equip { slot, asset: 41, settings },
            Message::Equip { slot: Slot { category: category::NOTES, hand: 0, index: 0 }, asset: 7, settings: GroupSettings::notes_color() },
            Message::Settings { slot, settings: GroupSettings::default() },
            Message::Unequip { slot },
        ];
        for m in &messages {
            let bytes = m.encode();
            assert_eq!(&Message::decode(&bytes).unwrap(), m);
        }
        // a note instance is 119 bytes on the wire, a debris half 135
        let note = NoteInstance { id: 0, kind: 0, color: 0, flags: 0, lane: 0, row: 0, hit_time: 0.0, cut_angle: 0.0, world: [0.0; 12], rgba: [0.0; 4], body_cutout: 0.0, body_noise: [0.0; 3], arrow_cutout: 0.0, arrow_noise: [0.0; 3] };
        let mut b = Vec::new();
        note.put(&mut b);
        assert_eq!(b.len(), 119);
        b.clear();
        DebrisInstance { note, cut_plane: [0.0; 4] }.put(&mut b);
        assert_eq!(b.len(), 135);
    }

    #[test]
    fn camera_masks_follow_camera_utils() {
        let everything = 0x7fff_ffffu32;
        let has = |mask: u32, l: u8| mask >> l & 1 == 1;
        let hmd = layer::hmd(everything);
        assert!(has(hmd, layer::HMD_ONLY) && has(hmd, layer::HMD_ONLY_AND_REFLECTED) && !has(hmd, layer::DESKTOP_ONLY) && !has(hmd, layer::DESKTOP_ONLY_AND_REFLECTED) && has(hmd, layer::SABER));
        let desktop = layer::desktop(everything);
        assert!(!has(desktop, layer::HMD_ONLY) && has(desktop, layer::DESKTOP_ONLY) && has(desktop, layer::ALWAYS_VISIBLE));
        // the mirror reflects the *AndReflected layers its camera renders, never the unreflected ones
        let mirror = layer::mirror(1 << layer::SABER, hmd);
        assert!(has(mirror, layer::SABER) && has(mirror, layer::ALWAYS_VISIBLE_AND_REFLECTED) && has(mirror, layer::HMD_ONLY_AND_REFLECTED));
        assert!(!has(mirror, layer::DESKTOP_ONLY_AND_REFLECTED) && !has(mirror, layer::ALWAYS_VISIBLE) && !has(mirror, layer::HMD_ONLY) && !has(mirror, layer::NOTE));
    }

    #[test]
    fn commands_round_trip() {
        let cmds = vec![
            Command::Version { version: VERSION, name: "test" },
            Command::Log { level: LogLevel::Warn, text: "blur saber \"tip\": texture glow.png: MissingTexture stands in" },
            Command::Log { level: LogLevel::Error, text: "" },
            Command::Shader { id: 1, source: "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }" },
            Command::Layout { id: 2, entries: vec![LayoutEntry { binding: 0, visibility: stage::VERTEX | stage::FRAGMENT, ty: BindingType::Storage { read_only: true } }, LayoutEntry { binding: 1, visibility: stage::FRAGMENT, ty: BindingType::Texture { sample: SampleType::Float, dim: TextureDim::D2Array, multisampled: false } }] },
            Command::RenderPipeline(RenderPipelineDesc {
                id: 3,
                shader: 1,
                vertex_entry: "vs",
                fragment_entry: Some("fs"),
                target: Target::Scene,
                layouts: vec![2],
                buffers: vec![VertexBufferLayout { stride: 12, instance: false, attributes: vec![VertexAttribute { format: VertexFormat::Float32x3, offset: 0, location: 0 }] }],
                topology: Topology::TriangleList,
                cull: Cull::Back,
                front_ccw: false,
                depth: Some(DepthState { write: false, compare: Compare::GreaterEqual }),
                blend: Some(Blend { color: BlendComponent { src: BlendFactor::SrcAlpha, dst: BlendFactor::OneMinusSrcAlpha, op: BlendOp::Add }, alpha: BlendComponent { src: BlendFactor::One, dst: BlendFactor::One, op: BlendOp::Add } }),
                write_mask: write::RGB,
            }),
            Command::Texture { id: 4, desc: TextureDesc { dim: TextureDim::Cube, format: TextureFormat::Rgba16Float, width: 64, height: 64, layers: 6, mips: 7, usage: texture_usage::SAMPLED | texture_usage::RENDER } },
            Command::WriteBuffer { id: 5, offset: 16, data: &[1, 2, 3, 4] },
            Command::OffscreenPass { color: 6, clear: Some([0.0; 4]), draws: vec![Draw::new(0, 0, 3, vec![7], 3)] },
            Command::Draw(Draw { index: Some(IndexSlot { buffer: 8, offset: 0, format: IndexFormat::Uint32 }), ..Draw::new(ALL_VIEWS, 3002, 3, vec![7], 36) }),
            Command::HideVanilla(HideVanilla { sabers: [true, false], trails: [true, true], notes: [vanilla_note::NOTE_BODY | vanilla_note::CHAIN_TAIL, 0], bomb: true, scene: vanilla_scene::PLATFORM, headset: true, debris: [vanilla_debris::NOTE, vanilla_debris::CHAIN_HEAD | vanilla_debris::CHAIN_LINK] }),
            Command::RenderPipeline(RenderPipelineDesc { id: 9, shader: 1, vertex_entry: "vs", fragment_entry: Some("fs"), target: Target::Screen, layouts: Vec::new(), buffers: Vec::new(), topology: Topology::TriangleList, cull: Cull::None, front_ccw: false, depth: None, blend: None, write_mask: write::ALL }),
            Command::ScreenPass { draws: vec![Draw::new(1, 3000, 3, vec![7], 600)], composite: vec![Draw::new(1, 0, 9, Vec::new(), 3)] },
            Command::Free { kind: Kind::Texture, id: 4 },
        ];
        let mut out = Commands::default();
        for c in &cmds {
            out.push(c);
        }
        assert_eq!(decode_commands(&out.bytes).unwrap(), cmds);
    }

    #[test]
    fn corrupt_input_is_an_error() {
        assert!(Message::decode(&[4, 0, 0, 0, 1]).is_err());
        assert!(decode_commands(&[2, 0, 255, 255, 255, 255]).is_err());
        // a list count past the input
        let mut b = Vec::new();
        3u16.put(&mut b);
        8u32.put(&mut b);
        1u32.put(&mut b);
        u32::MAX.put(&mut b);
        assert!(decode_commands(&b).is_err());
    }
}

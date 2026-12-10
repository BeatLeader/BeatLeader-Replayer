use crate::wire::{Reader, Wire};
use crate::{Error, Result};

/// CameraUtils' VisibilityLayer and the culling masks the mod gives its cameras.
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

    /// CullingMaskUtils.SetupHMDCamera.
    pub const fn hmd(mask: u32) -> u32 {
        (mask
            | bit(ALWAYS_VISIBLE)
            | bit(ALWAYS_VISIBLE_AND_REFLECTED)
            | bit(HMD_ONLY)
            | bit(HMD_ONLY_AND_REFLECTED))
            & !(bit(DESKTOP_ONLY) | bit(DESKTOP_ONLY_AND_REFLECTED))
    }

    /// CullingMaskUtils.SetupDesktopCamera (FPFC's main camera too).
    pub const fn desktop(mask: u32) -> u32 {
        (mask
            | bit(ALWAYS_VISIBLE)
            | bit(ALWAYS_VISIBLE_AND_REFLECTED)
            | bit(DESKTOP_ONLY)
            | bit(DESKTOP_ONLY_AND_REFLECTED))
            & !(bit(HMD_ONLY) | bit(HMD_ONLY_AND_REFLECTED))
    }

    /// CullingMaskUtils.SetupMirrorCamera, within the reflected camera's mask.
    pub const fn mirror(mirror_mask: u32, camera_mask: u32) -> u32 {
        ((mirror_mask
            | bit(ALWAYS_VISIBLE_AND_REFLECTED)
            | bit(DESKTOP_ONLY_AND_REFLECTED)
            | bit(HMD_ONLY_AND_REFLECTED))
            & !(bit(ALWAYS_VISIBLE) | bit(DESKTOP_ONLY) | bit(HMD_ONLY)))
            & camera_mask
    }
}

/// ReeSabers' NoteKind.
pub mod note_kind {
    pub const NOTE: u8 = 0;
    pub const CHAIN_HEAD: u8 = 1;
    pub const CHAIN_LINK: u8 = 2;
    pub const BOMB: u8 = 3;
}

pub mod note_flag {
    /// Cut direction Any.
    pub const DOT: u8 = 1;
    /// GameplayNotesManager.IsLastLink: timeToNextColorNote over 0.4 s.
    pub const LAST_LINK: u8 = 2;
    pub const FAKE: u8 = 4;
    /// Drawn by nothing: NoteState.visible false (before its jump, a Noodle note out of view), or
    /// a kind the viewer hides.
    pub const HIDDEN: u8 = 8;
}

/// Unity space, after Noodle's player track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: [f32; 3],
    /// x, y, z, w
    pub rotation: [f32; 4],
}
wire_struct!(Pose { position, rotation });

impl Default for Pose {
    fn default() -> Pose {
        Pose {
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    /// As drawn (smoothing, offset, tricks applied); the blade along +Z.
    pub pose: Pose,
    /// Gamma space (the scheme's or a Chroma recolor).
    pub color: [f32; 4],
    pub visible: bool,
    /// Spawned notes of this color only (not bombs, not fakes); f32::MAX when none.
    pub closest_note_time: f32,
}
wire_struct!(Hand {
    pose,
    color,
    visible,
    closest_note_time
});

impl Default for Hand {
    fn default() -> Hand {
        Hand {
            pose: Pose::default(),
            color: [0.0; 4],
            visible: false,
            closest_note_time: f32::MAX,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameState {
    pub combo: u32,
    pub multiplier: u32,
    /// 0..1
    pub energy: f32,
    /// Bad cuts, missed notes and bomb hits (walls don't count).
    pub misses: u32,
    /// 0..1; 0 before the first scored note.
    pub relative_score: f32,
}
wire_struct!(GameState {
    combo,
    multiplier,
    energy,
    misses,
    relative_score
});

wire_enum!(NoteEventKind { Good = 0, Bad = 1, Miss = 2, Bomb = 3 });

/// In BeatLeader's replayer frame: the one after the first frame at or past its cut time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteEvent {
    pub kind: NoteEventKind,
    /// The cutting saber for cuts, the note color for a miss, 255 for bombs.
    pub hand: u8,
    /// The replay's eventTime.
    pub song_time: f32,
    /// False for scoring type Ignore.
    pub scored: bool,
    /// Cut points (pre / post swing, accuracy, total) and the distance to the note's center.
    pub before: u32,
    pub after: u32,
    pub accuracy: u32,
    pub total: u32,
    pub center_distance: f32,
}
wire_struct!(NoteEvent {
    kind,
    hand,
    song_time,
    scored,
    before,
    after,
    accuracy,
    total,
    center_distance
});

wire_enum!(ViewKind { Main = 0, Mirror = 1, Side = 2, Camera = 3 });

wire_enum!(
    /// CameraUtils' camera kind: mono (desktop, FPFC) or stereo (HMD).
    Eye { Desktop = 0, Hmd = 1 }
);

/// A Camera view is a Vivify prefab camera's: its own culling mask, outside CameraUtils. The
/// viewer's side views (orthographic) draw the Main view's draws with their own frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub kind: ViewKind,
    /// Its position in [`FrameInput::views`] (at most [`MAX_VIEWS`]): a draw's `views` bit.
    pub index: u8,
    pub view: [[f32; 4]; 4],
    pub view_proj: [[f32; 4]; 4],
    pub position: [f32; 3],
    pub size: [u32; 2],
    /// Culling mask (`1 << layer`) through CameraUtils' masks ([`layer::hmd`], ...).
    pub layers: u32,
    /// A mirror: the camera it reflects for.
    pub eye: Eye,
}
wire_struct!(View {
    kind,
    index,
    view,
    view_proj,
    position,
    size,
    layers,
    eye
});

pub const MAX_VIEWS: usize = 32;

impl View {
    /// Its bit in a draw's `views`.
    pub fn bit(&self) -> u32 {
        1 << self.index
    }
}

/// GameplayNotesManager's hosted notes (RiddenNote).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteInstance {
    /// Kept across a respawn of the same note (after a seek).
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
    /// RiddenNote.CutAngle, degrees.
    pub cut_angle: f32,
    /// Affine columns (x, y, z axes, position); Noodle's scale and shear kept.
    pub world: [f32; 12],
    /// Linear, as the material block holds it.
    pub rgba: [f32; 4],
    /// `_Cutout` (1 - Noodle's dissolve, unclamped) and `_CutoutTexOffset`.
    pub body_cutout: f32,
    pub body_noise: [f32; 3],
    /// Arrow / dot `_Cutout` (DA / GN ramp, dissolveArrow) and offset; zeros on links and bombs.
    pub arrow_cutout: f32,
    pub arrow_noise: [f32; 3],
}
wire_struct!(NoteInstance {
    id,
    kind,
    color,
    flags,
    lane,
    row,
    hit_time,
    cut_angle,
    world,
    rgba,
    body_cutout,
    body_noise,
    arrow_cutout,
    arrow_noise
});

/// NoteDebris as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebrisInstance {
    /// The half's own id, frame and block values (`_Cutout` over its life, `_CutoutTexOffset`).
    pub note: NoteInstance,
    /// NoteDebris' `_CutPlane` in that frame: kept where dot(p, xyz) + w >= 0.
    pub cut_plane: [f32; 4],
}
wire_struct!(DebrisInstance { note, cut_plane });

#[derive(Clone, Debug, PartialEq)]
pub struct FrameInput {
    pub index: u64,
    /// Unity's Time.time in the replay's game seconds (song time / the speed modifier's or
    /// practice speed), so it goes back with a seek.
    pub clock: f64,
    pub song_time: f32,
    /// Unity's Time.deltaTime: the frame's song step in game seconds; a pcref crossing frame
    /// keeps its whole deltaTime, frozen ones 0.
    pub dt: f32,
    /// ModulesCore.State.TargetFps, the host's: the PC game sets the display's refresh rate
    /// (RoundToInt, clamped 60..244); 60 until the host knows it.
    pub target_fps: i32,
    /// History-based effects start over.
    pub seek: bool,
    /// The same game frame again: view-dependent work only, per-frame state unchanged.
    pub redraw: bool,
    pub hands: [Hand; 2],
    pub head: Pose,
    pub game: GameState,
    pub events: Vec<NoteEvent>,
    pub views: Vec<View>,
    /// Saber poses at the game's previous frames, newest first, at most [`HISTORY_FRAMES`].
    pub history: Vec<[Pose; 2]>,
    /// Shaders take MAIN_EFFECT_ENABLED, else their fake glow.
    pub main_effect: bool,
    /// LightWithIdManager colors per layer (rgb x alpha) for EnvironmentMapManager; zeros: no env.
    pub light_layers: [[f32; 4]; 4],
    /// In the viewer's order; a new id is a spawn, a missing one a despawn.
    pub notes: Vec<NoteInstance>,
    /// As `notes`. Under reducedDebris too: the views' layers leave NoteDebris out.
    pub debris: Vec<DebrisInstance>,
    /// Calls (Hello first) whose pipelines are built and work has run; u64::MAX: built at once.
    pub ready_through: u64,
}
wire_struct!(FrameInput {
    index,
    clock,
    song_time,
    dt,
    target_fps,
    seek,
    redraw,
    hands,
    head,
    game,
    events,
    views,
    history,
    main_effect,
    light_layers,
    notes,
    debris,
    ready_through
});

impl Default for FrameInput {
    fn default() -> FrameInput {
        FrameInput {
            index: 0,
            clock: 0.0,
            song_time: 0.0,
            dt: 0.0,
            target_fps: 60,
            seek: false,
            redraw: false,
            hands: Default::default(),
            head: Default::default(),
            game: Default::default(),
            events: Vec::new(),
            views: Vec::new(),
            history: Vec::new(),
            main_effect: false,
            light_layers: Default::default(),
            notes: Vec::new(),
            debris: Vec::new(),
            ready_through: 0,
        }
    }
}

pub const HISTORY_FRAMES: usize = 8;

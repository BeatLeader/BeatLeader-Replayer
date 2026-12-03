//! Beat Saber gameplay logic without a GPU: beatmap objects, replay poses, the light show.
//!
//! - [`Level::new`] sets up a played difficulty with its replay: the movement model, every object with its spawn data,
//!   the replay's modifiers and left-handed mirroring, and when BeatLeader's replayer cuts each note.
//! - [`Game::frame`] evaluates any song time into a reused [`FrameState`]. Seek-pure: a frame at any time equals the
//!   frame continuous playback gives.
//! - [`lights::LightShow`]: the light show of the difficulty in an environment pack, per frame.
//!
//! Space: Unity's (left-handed, +Z forward, +Y up, metres), no axis flipped anywhere; times are song seconds.
//!
//! Float evaluation: the game's C# float math runs in double inside an expression and rounds at stores; [`umath::st`]
//! mirrors the decompiled statements where the exact numbers matter.

pub mod arcs;
pub mod audio_link;
pub mod beat_effects;
pub mod beat_lines;
pub mod bookmarks;
pub mod cut_sounds;
pub mod debris;
pub mod floor_tiles;
pub mod game;
pub mod heck;
pub mod hit_scores;
pub mod level;
pub mod lights;
pub mod live;
pub mod mapping_extensions;
pub mod motion_presets;
pub mod movement;
pub mod no_effects;
pub mod noodle;
pub mod notes;
pub mod obstacles;
pub mod preview;
pub mod replay;
pub mod saber_trail;
pub mod scoring;
pub mod spectrogram;
pub mod strobe_filter;
pub mod timerow;
pub mod umath;
pub mod view;
pub mod vivify;

pub use arcs::{build_arc_mesh, ArcMesh, ArcPath, ArcPoint, ArcState};
pub use game::{CutState, FrameState, Game};
pub use lights::{LightFrame, LightOptions, LightRig, LightShow, LightShowSetup, NodeRef, Trs};
pub use level::{ArcDef, ChainDef, ChromaSettings, HarnessFreeze, JumpSetting, Level, LevelSetup, Modifiers, NoteDef, NoteResult, ObstacleDef, Options, VisualModifier};
pub use movement::{Movement, MovementModel, NoteJumpValue};
pub use notes::{NotePhase, NoteState};
pub use obstacles::ObstacleState;
pub use replay::{Pose, ReplayNoteEvent, ReplayTrack, Tracked};
pub use timerow::{GameplayType, ScoringType};
pub use view::ViewOptions;

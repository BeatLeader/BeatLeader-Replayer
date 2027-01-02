//! Beat Saber gameplay logic without a GPU: beatmap objects, replay poses, the light show.

pub mod audio;
pub mod editor;
pub mod game;
pub mod heck;
pub mod inspect;
pub mod level;
pub mod lights;
pub mod objects;
pub mod replay;
pub mod scoring;
pub mod song_view;
pub mod unity_math;
pub mod vivify;

pub use game::{CutState, FrameState, Game};
pub use level::movement::{Movement, MovementModel, NoteJumpValue};
pub use level::time_rows::{GameplayType, ScoringType};
pub use level::{
    ArcDef, ChainDef, ChromaSettings, HarnessFreeze, JumpSetting, Level, LevelSetup, Modifiers,
    NoteDef, NoteResult, ObstacleDef, Options, VisualModifier,
};
pub use lights::{LightFrame, LightOptions, LightRig, LightShow, LightShowSetup, NodeRef, Trs};
pub use objects::arcs::{build_arc_mesh, preview_arc_path, ArcMesh, ArcPath, ArcPoint, ArcState};
pub use objects::notes::{NotePhase, NoteState};
pub use objects::obstacles::ObstacleState;
pub use replay::view::ViewOptions;
pub use replay::{Pose, ReplayNoteEvent, ReplayTrack, Tracked};

//! Level setup: the played difficulty and the replay -> every spawnable object with its spawn data

mod assemble;
pub mod bookmarks;
mod defs;
mod layout;
pub mod mapping_extensions;
pub mod movement;
mod options;
mod placement;
mod results;
mod rotation;
mod setup;
pub mod time_rows;
pub(crate) use defs::wall_is_uninteractable;
pub use defs::{
    decorative_wall, ArcDef, ChainDef, NoteDef, NoteResult, NoteSpawn, ObjectOverrides, ObstacleDef,
};
use layout::Layout;
pub use options::{
    ChromaSettings, HarnessFreeze, JumpSetting, Modifiers, Mods, Options, VisualModifier,
};
pub(crate) use placement::obstacle_length;
pub use rotation::RotationTable;
pub use setup::LevelSetup;

use bsr_format::bsor::Replay;
use bsr_format::{BpmTimeline, LoadedMap};

use std::sync::Arc;

use crate::heck::{Heck, ProviderInputs};
use crate::level::movement::{highest_jump_y, MovementModel};
use crate::replay::ReplayTrack;

/// The values the Noodle spawn filter replaces, unfiltered.
#[derive(Clone, Debug)]
struct SpawnFilters {
    note_spawn: Vec<f32>,
    obstacle_end: Vec<f32>,
    arc_end: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct FrameChanges {
    pub moved: Vec<(u32, f32)>,
    pub refiltered: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct Level {
    pub notes: Vec<NoteDef>,
    pub obstacles: Vec<ObstacleDef>,
    pub arcs: Vec<ArcDef>,
    pub chains: Vec<ChainDef>,
    pub movement: MovementModel,
    /// Rotation characteristics: PlayerTransforms never updates headPseudoLocalZOnlyPos
    pub rotation_mode: bool,
    /// One Saber characteristic: only the active gameplay saber is shown.
    pub one_saber: bool,
    pub mirrored: bool,
    pub modifiers: Modifiers,
    pub replay: ReplayTrack,
    pub timeline: BpmTimeline,
    pub options: Options,
    pub view: crate::replay::view::View,
    pub unmatched_events: usize,
    pub unmatched_notes: usize,
    pub mods: Mods,
    pub heck: Option<Arc<Heck>>,
    pub provider_inputs: ProviderInputs,
    /// Objects the Noodle spawn filter drops (processed at or after their end).
    pub noodle_filtered: usize,
    spawn_filters: Option<SpawnFilters>,
    pub(crate) events_by_delivery: Vec<u32>,
    pub(crate) event_note: Vec<Option<u32>>,
    layout: Arc<Layout>,
}

impl Level {
    pub fn new(map: &LoadedMap, replay: &Replay, options: &Options) -> Level {
        Self::with_track(map, replay, ReplayTrack::new(replay), options)
    }

    pub fn streaming(map: &LoadedMap, replay: &Replay, options: &Options) -> Level {
        Self::with_track(map, replay, ReplayTrack::streaming(replay), options)
    }

    fn with_track(
        map: &LoadedMap,
        replay: &Replay,
        track: ReplayTrack,
        options: &Options,
    ) -> Level {
        let mut setup = LevelSetup::with_track(map, replay, track, options);
        loop {
            if let Some(level) = setup.step(map, replay, usize::MAX) {
                return level;
            }
        }
    }

    pub fn with_jump(&self, map: &LoadedMap, replay: &Replay, jump: JumpSetting) -> Level {
        let options = Options {
            jump,
            ..self.options.clone()
        };
        let track = if self.replay.frames_complete() {
            ReplayTrack::new(replay)
        } else {
            ReplayTrack::streaming(replay)
        };
        Self::assemble(&self.layout, map, replay, &track, &options).level
    }
}

impl Level {
    pub fn set_provider_colors(&mut self, colors: [[f32; 4]; 11]) {
        self.provider_inputs.colors = colors;
    }

    /// In One Saber mode, returns the unused saber hand to hide (`0` = left, `1` = right).
    pub fn hidden_saber_hand(&self) -> Option<usize> {
        self.one_saber
            .then(|| usize::from(self.mirrored || self.replay.left_handed))
    }
}

impl Level {
    fn wall_noodle<'a>(&self, o: &'a ObstacleDef) -> Option<&'a crate::heck::noodle::NoodleObject> {
        o.overrides.noodle.as_deref().filter(|_| self.mods.noodle)
    }

    pub fn wall_is_decorative(&self, i: usize) -> bool {
        self.obstacles.get(i).is_some_and(|o| {
            decorative_wall(
                o.fake,
                self.wall_noodle(o),
                o.move_offset.x,
                o.obstacle_width,
            )
        })
    }

    pub fn wall_is_non_interactable(&self, i: usize) -> bool {
        self.obstacles
            .get(i)
            .is_some_and(|o| wall_is_uninteractable(o.fake, self.wall_noodle(o)))
    }

    pub fn event_note(&self, event: usize) -> Option<u32> {
        self.event_note.get(event).copied().flatten()
    }

    #[inline]
    pub fn head_z(&self, t: f32) -> f32 {
        if self.rotation_mode {
            0.0
        } else {
            self.replay.head_position(t).z
        }
    }

    pub fn highest_jump_y(layer: i32) -> f32 {
        highest_jump_y(layer)
    }
}

#[cfg(test)]
mod tests {
    use super::mapping_extensions::Me;
    use super::placement::{jump_rotations, obstacle_spawn};
    use super::*;
    use crate::unity_math::euler_deg;
    use bsr_format::beatmap::Beatmap;
    use glam::Vec3;

    #[test]
    fn random_middle_rotation_index() {
        // a game dump: the note at 42.12556 (x -0.3, y 0.25) with _endRotation (0, 0, 180)
        let (_, m) = jump_rotations(42.125_56, -180.0, Vec3::new(-0.3, 0.25, 0.25), true);
        let want = euler_deg(15.36171, 358.23889, 192.68529);
        assert!(m.dot(want).abs() > 0.999_999, "{m:?} vs {want:?}");
    }

    #[test]
    fn obstacle_spawn_data() {
        let (o, w, h) = obstacle_spawn(Me::default(), 1, 0, 2, 5, 0.0);
        assert!(o.x.abs() < 1e-6 && (o.y - 0.1).abs() < 1e-6);
        assert!((w - 1.2).abs() < 1e-6 && (h - 3.0).abs() < 1e-6);
        let (o, _, h) = obstacle_spawn(Me::default(), 0, 2, 1, 3, 0.1);
        assert!((o.y - 1.4).abs() < 1e-6 && (h - 1.7).abs() < 1e-5);
    }

    #[test]
    fn rotation_table_strictly_before() {
        use bsr_format::beatmap::RotationEvent;
        let mut m = Beatmap::parse(br#"{"version":"3.0.0","colorNotes":[]}"#, None, None).unwrap();
        m.rotation_events = vec![
            RotationEvent {
                beat: 0.0,
                rotation: 15.0,
            },
            RotationEvent {
                beat: 4.0,
                rotation: -30.0,
            },
        ];
        let t = RotationTable::new(&m);
        assert_eq!(t.at(0.0), 15);
        assert_eq!(t.at(4.0), 15);
        assert_eq!(t.at(4.01), -15);
    }
}

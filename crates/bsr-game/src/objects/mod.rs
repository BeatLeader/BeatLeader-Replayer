pub mod arcs;
pub mod beat_effects;
pub mod beat_lines;
pub mod debris;
pub mod floor_tiles;
pub mod notes;
pub mod obstacles;
pub mod saber_trail;

/// GameplayCore's localPosition in the StandardGameplay scene: the world position of the effect
/// spawners under it (NoteDebrisSpawner, NoteCutParticlesEffect, ShockwaveEffect).
pub const GAMEPLAY_CORE_OFFSET: [f32; 3] = [-0.007, 0.0, -0.006];

use glam::Vec3;

pub(super) const MAX_BOXES: usize = 3;

/// An axis-aligned static box and its material averaged with NoteDebris (friction 0, bounciness
/// 0.5, combine Average).
#[derive(Clone, Copy, Debug)]
pub(super) struct StaticBox {
    pub(super) center: Vec3,
    pub(super) half_extents: Vec3,
    pub(super) friction: f32,
    pub(super) restitution: f32,
}

/// PlayersPlace (material Ground: friction 1, bounciness 0.5), 3 x 4 x 2 under the platform.
const GROUND_BOX: StaticBox = StaticBox {
    center: Vec3::new(0.0, -2.0, 0.0),
    half_extents: Vec3::new(1.5, 2.0, 1.0),
    friction: 0.5,
    restitution: 0.5,
};

/// Its child Collider at y -0.09, 3 x 0.2 x 2 (the default material: 0.6, 0).
const COLLIDER_BOX: StaticBox = StaticBox {
    center: Vec3::new(0.0, -0.09, 0.0),
    half_extents: Vec3::new(1.5, 0.1, 1.0),
    friction: 0.3,
    restitution: 0.25,
};

const STANDARD: [StaticBox; 2] = [GROUND_BOX, COLLIDER_BOX];

/// Environment/Collider, a 15 x 1 x 15 Ground box under the PlayersPlace.
const GLASS_DESERT: [StaticBox; 3] = [
    StaticBox {
        center: Vec3::new(0.0, -0.6, 0.0),
        half_extents: Vec3::new(7.5, 0.5, 7.5),
        friction: 0.5,
        restitution: 0.5,
    },
    GROUND_BOX,
    COLLIDER_BOX,
];

/// The child Collider is 15 x 0.2 x 15.
const INTERSCOPE: [StaticBox; 2] = [
    GROUND_BOX,
    StaticBox {
        half_extents: Vec3::new(7.5, 0.1, 7.5),
        ..COLLIDER_BOX
    },
];

/// A 37.87 m deep PlayersPlace box, no child Collider.
#[allow(clippy::excessive_precision)]
const COLLIDER: [StaticBox; 1] = [StaticBox {
    center: Vec3::new(0.0, -18.93468475341797, 0.0),
    half_extents: Vec3::new(1.5, 18.93468475341797, 1.0),
    ..GROUND_BOX
}];

/// The static colliders NoteDebris collides with in an environment's scene (its pack or scene
/// name): every base environment's PlayersPlace but these four (MultiplayerEnvironment has none).
pub(super) fn players_place(environment: &str) -> &'static [StaticBox] {
    let name = environment.to_ascii_lowercase();
    match name.strip_suffix("environment").unwrap_or(&name) {
        "glassdesert" => &GLASS_DESERT,
        "interscope" => &INTERSCOPE,
        "collider" => &COLLIDER,
        "multiplayer" => &[],
        _ => &STANDARD,
    }
}

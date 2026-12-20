use bsr_editor::songcore::EnvironmentDefaults;
use bsr_format::info::{DifficultyInfo, SchemeColor};
use bsr_format::Info;
use bsr_game::lights::scheme::{beatmap_scheme, resolve, songcore_colors, Color, ColorScheme};

/// Equal within the rounding of a v4 hex color.
pub fn close(a: Color, b: Color) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 0.6 / 255.0)
}

/// The difficulty's environment as the game picks it.
pub fn environment(info: &Info, characteristic: &str, d: &DifficultyInfo) -> String {
    let named = d
        .environment_name_idx
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| info.environment_names.get(i));
    match named {
        Some(name) => name.clone(),
        None if characteristic == "360Degree" || characteristic == "90Degree" => {
            info.all_directions_environment_name.clone()
        }
        None => info.environment_name.clone(),
    }
}

/// What the game shows on the map's environment, through the player's ports: the Info scheme, then SongCore.
/// (sabers A / B, obstacles), (lights 0 / 1, boosted 0 / 1).
pub fn shown(
    info: &Info,
    d: &DifficultyInfo,
    defaults: &EnvironmentDefaults,
) -> ([Color; 3], [Color; 4]) {
    let c = defaults.colors.as_ref().unwrap();
    let env = ColorScheme {
        color0: c.color0,
        color1: c.color1,
        color_w: [0.7, 0.7, 0.7, 1.0],
        color0_boost: c.color0_boost,
        color1_boost: c.color1_boost,
        color_w_boost: [0.0; 4],
        supports_boost: defaults.boost,
    };
    let lights = resolve(&env, info, d, true);
    let game = |s: &SchemeColor| [s.r, s.g, s.b, s.a.unwrap_or(0.0)];
    let mut notes = match beatmap_scheme(info, d).filter(|s| s.override_notes) {
        Some(s) => [game(&s.saber_a), game(&s.saber_b), game(&s.obstacles)],
        None => [c.saber_a, c.saber_b, c.obstacle],
    };
    let sc = songcore_colors(info, d);
    for (n, s) in notes
        .iter_mut()
        .zip([sc.color_left, sc.color_right, sc.obstacle])
    {
        *n = s.unwrap_or(*n);
    }
    let light = [
        lights.for_type(0, false),
        lights.for_type(1, false),
        lights.for_type(0, true),
        lights.for_type(1, true),
    ];
    (notes, light)
}

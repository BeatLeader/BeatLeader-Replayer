/// The difficulties: (name, the badge's name, its CSS color).
pub const DIFFICULTIES: [(&str, &str, &str); 5] = [
    ("Easy", "Easy", "MediumSeaGreen"),
    ("Normal", "Normal", "#59b0f4"),
    ("Hard", "Hard", "tomato"),
    ("Expert", "Expert", "#bf2a42"),
    ("ExpertPlus", "Expert+", "#8f48db"),
];

/// A difficulty's badge name and CSS color.
pub fn difficulty(name: &str) -> Option<(&'static str, &'static str)> {
    DIFFICULTIES
        .iter()
        .find(|known| known.0 == name)
        .map(|known| (known.1, known.2))
}

const MODIFIERS: [(&str, &str); 9] = [
    ("DA", "Disappearing Arrows"),
    ("FS", "\"Faster Song\" - song is 25% faster"),
    ("SS", "\"Slower Song\" - song is 25% slower"),
    ("SF", "\"Super Fast Song\" - song is 50% faster"),
    ("GN", "Ghost Notes"),
    ("NA", "No Arrows"),
    ("NB", "No Bombs"),
    ("NF", "No Fail"),
    ("NO", "No Obstacles(Walls)"),
];

pub(super) fn modifier_title(modifier: &str) -> String {
    MODIFIERS
        .iter()
        .find(|known| known.0 == modifier)
        .map_or_else(
            || format!("Modifier {modifier}"),
            |known| known.1.to_owned(),
        )
}

/// BeatLeader's map types as the website shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapType {
    pub bit: u32,
    pub name: &'static str,
    pub title: &'static str,
    /// CSS colors: the border, the fill.
    pub fg: &'static str,
    pub bg: &'static str,
    /// Its icon (an SVG's name).
    pub icon: &'static str,
}

const fn map_type(
    bit: u32,
    name: &'static str,
    title: &'static str,
    fg: &'static str,
    bg: &'static str,
    icon: &'static str,
) -> MapType {
    MapType {
        bit,
        name,
        title,
        fg,
        bg,
        icon,
    }
}

pub(super) const MAP_TYPES: [MapType; 7] = [
    map_type(
        1,
        "acc",
        "Slower map suitable for high accuracy plays.",
        "purple",
        "#80008036",
        "seal",
    ),
    map_type(
        2,
        "tech",
        "Tech map with quirky patterns",
        "red",
        "#ff000036",
        "snek",
    ),
    map_type(
        4,
        "midspeed",
        "Medium speed map with regular patterns",
        "green",
        "#00800036",
        "midspeed",
    ),
    map_type(
        8,
        "speed",
        "High speed map. Please warm up before playing!",
        "orange",
        "#ffa50036",
        "speed",
    ),
    map_type(
        16,
        "fitbeat",
        "Maps that focus on moving the player with walls (mostly crouch walls, but also dodge walls)",
        "purple",
        "#80008036",
        "fitbeat",
    ),
    map_type(
        32,
        "linear",
        "Maps with low amount of repositioning and rotation required.",
        "blue",
        "#0000ff36",
        "linear",
    ),
    map_type(
        64,
        "bombReset",
        "Maps that contains bomb avoidances.",
        "red",
        "#ff000036",
        "bombavoidance",
    ),
];

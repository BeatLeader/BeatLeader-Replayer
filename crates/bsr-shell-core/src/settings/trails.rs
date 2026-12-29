use crate::json::Json;

pub const TRAIL_TYPE: &str = "trailType";
pub const CUSTOM_SABERS: &str = "customSaberEnabled";
pub const HAND_KEYS: [&str; 2] = ["customTrailLeft", "customTrailRight"];
pub const CUSTOM_SELECTION: &str = "custom";
pub const CUSTOM_TRAIL_COLOR: &str = "customSaberTrailColor";
pub const CUSTOM_TRAIL_FLIP: &str = "customTrailFlip";
pub const CUSTOM_TRAIL_CLAMP: &str = "customTrailClamp";
pub const SABER_LENGTH: &str = "saberLength";
pub const SABER_ROTATION: &str = "saberRotation";
pub const GAME_TRAIL_LENGTH: &str = "gameTrailLength";
pub const TRAIL_WIDTH: &str = "trailWidth";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrailStyle {
    Bright,
    Dim,
    TimeDependence,
    Slim,
    None,
}

impl TrailStyle {
    pub const ALL: [TrailStyle; 5] = [
        TrailStyle::Bright,
        TrailStyle::Dim,
        TrailStyle::TimeDependence,
        TrailStyle::Slim,
        TrailStyle::None,
    ];

    pub fn id(self) -> &'static str {
        match self {
            TrailStyle::Bright => "bright",
            TrailStyle::Dim => "dim",
            TrailStyle::TimeDependence => "timeDependence",
            TrailStyle::Slim => "slim",
            TrailStyle::None => "none",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TrailStyle::Bright => "Bright",
            TrailStyle::Dim => "Dim",
            TrailStyle::TimeDependence => "Time dependence",
            TrailStyle::Slim => "Slim",
            TrailStyle::None => "None",
        }
    }

    pub fn parse(text: &str) -> Option<TrailStyle> {
        TrailStyle::ALL.into_iter().find(|style| style.id() == text)
    }

    pub fn read(text: &str) -> Option<TrailStyle> {
        TrailStyle::parse(text.trim())
    }

    fn stored(value: Option<&Json>) -> Option<TrailStyle> {
        TrailStyle::read(&super::text(value))
    }
}

fn custom_on(get: &dyn Fn(&str) -> Option<Json>) -> bool {
    get(CUSTOM_SABERS).is_some_and(|value| value.truthy())
}

fn hand_styles(get: &dyn Fn(&str) -> Option<Json>) -> [Option<TrailStyle>; 2] {
    HAND_KEYS.map(|key| TrailStyle::stored(get(key).as_ref()))
}

pub fn hand_trails(get: &dyn Fn(&str) -> Option<Json>) -> [TrailStyle; 2] {
    if !custom_on(get) {
        let style = TrailStyle::stored(get(TRAIL_TYPE).as_ref()).unwrap_or(TrailStyle::None);
        return [style; 2];
    }
    hand_styles(get).map(|style| style.unwrap_or(TrailStyle::Bright))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrailRows {
    pub bright: bool,
    pub styled: bool,
    pub any: bool,
    pub time_dependence: bool,
    pub custom_sabers: bool,
}

pub fn trail_rows(get: &dyn Fn(&str) -> Option<Json>) -> TrailRows {
    let styles = hand_trails(get);
    let has = |wanted: &[TrailStyle]| styles.iter().any(|s| wanted.contains(s));
    TrailRows {
        bright: has(&[TrailStyle::Bright]),
        styled: has(&[
            TrailStyle::Dim,
            TrailStyle::TimeDependence,
            TrailStyle::Slim,
        ]),
        any: styles.iter().any(|s| *s != TrailStyle::None),
        time_dependence: has(&[TrailStyle::TimeDependence]),
        custom_sabers: custom_on(get),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrailTypeRow {
    pub options: Vec<(&'static str, &'static str)>,
    pub value: String,
    pub keys: &'static [&'static str],
    pub reset: Option<&'static str>,
}

pub fn trail_type_row(get: &dyn Fn(&str) -> Option<Json>) -> TrailTypeRow {
    if !custom_on(get) {
        let value = get(TRAIL_TYPE);
        return TrailTypeRow {
            options: Vec::new(),
            value: match TrailStyle::stored(value.as_ref()) {
                Some(style) => style.id().to_owned(),
                None => value.map_or_else(String::new, |v| v.to_js_string()),
            },
            keys: &[TRAIL_TYPE],
            reset: None,
        };
    }
    let [left, right] = hand_styles(get);
    let value = match (left, right) {
        (Some(left), Some(right)) if left == right => left.id(),
        _ => CUSTOM_SELECTION,
    };
    TrailTypeRow {
        options: std::iter::once((CUSTOM_SELECTION, "Custom selection"))
            .chain(TrailStyle::ALL.map(|style| (style.id(), style.label())))
            .collect(),
        value: value.to_owned(),
        keys: &HAND_KEYS,
        reset: Some(CUSTOM_SELECTION),
    }
}

pub fn trail_type_pick(
    get: &dyn Fn(&str) -> Option<Json>,
    value: &str,
) -> Vec<(&'static str, Json)> {
    if !custom_on(get) {
        return if value == CUSTOM_SELECTION {
            Vec::new()
        } else {
            vec![(TRAIL_TYPE, Json::str(value))]
        };
    }
    if value == CUSTOM_SELECTION {
        return HAND_KEYS.map(|key| (key, Json::str(""))).into();
    }
    match TrailStyle::parse(value) {
        Some(style) => HAND_KEYS
            .into_iter()
            .chain([TRAIL_TYPE])
            .map(|key| (key, Json::str(style.id())))
            .collect(),
        None => Vec::new(),
    }
}

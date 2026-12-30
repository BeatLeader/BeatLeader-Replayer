use serde_json::Value;

/// What stands for the sabers and the head.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Markers {
    /// The game's sabers and the viewer's headset.
    #[default]
    Models,
    /// A dot on each hand, blade tip and the head.
    Dots,
    /// The dots, joined along the blades.
    Blades,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Figures {
    None,
    #[default]
    Flagged,
    All,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct InspectOptions {
    pub on: bool,
    pub markers: Markers,
    /// The boxes of the notes on their way.
    pub boxes: bool,
    pub cuts: Figures,
    /// Seconds a cut's figure stays.
    pub hold: f32,
    /// Seconds of the tips' and the head's way behind the play, and ahead of it.
    pub path: f32,
    pub ahead: f32,
    /// A dot on each recorded frame of the paths.
    pub frames: bool,
    pub hilts: bool,
    pub floor: bool,
    /// Lines between a point and the same one on another recording.
    pub links: bool,
    pub place_notes: bool,
    /// [from, to, hand (0 left, 1 right, 2 head)]: a part of the play shown whatever the time.
    pub highlight: Option<([f32; 2], usize)>,
}

impl Default for InspectOptions {
    fn default() -> InspectOptions {
        InspectOptions {
            on: false,
            markers: Markers::default(),
            boxes: false,
            cuts: Figures::default(),
            hold: 0.5,
            path: 0.0,
            ahead: 0.0,
            frames: false,
            hilts: false,
            floor: false,
            links: true,
            place_notes: true,
            highlight: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Follow {
    #[default]
    Room,
    Head,
    Left,
    Right,
    Sabers,
    Cut,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FreeOptions {
    pub follow: Follow,
    /// Metres from what it follows.
    pub offset: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub half_height: f32,
    pub depth: f32,
    pub objects_only: bool,
    pub grid: bool,
}

fn number(value: &Value, default: f32, range: std::ops::RangeInclusive<f32>) -> f32 {
    value
        .as_f64()
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .map_or(default, |v| v.clamp(*range.start(), *range.end()))
}

fn parse(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|e| e.to_string())
}

impl InspectOptions {
    pub(super) fn parse(json: &str) -> Result<InspectOptions, String> {
        let value = parse(json)?;
        let default = InspectOptions::default();
        if value.is_null() {
            return Ok(default);
        }
        let switch = |key: &str, default: bool| value[key].as_bool().unwrap_or(default);
        let highlight = value["highlight"].as_array().and_then(|part| {
            let at = |k: usize| part.get(k).and_then(Value::as_f64).map(|v| v as f32);
            let (from, to, hand) = (at(0)?, at(1)?, at(2)?);
            (from.is_finite() && to >= from && (0.0..=2.0).contains(&hand))
                .then_some(([from, to], hand as usize))
        });
        Ok(InspectOptions {
            on: switch("on", true),
            markers: match value["markers"].as_str() {
                Some("dots") => Markers::Dots,
                Some("blades") => Markers::Blades,
                _ => Markers::Models,
            },
            boxes: switch("boxes", default.boxes),
            cuts: match value["cuts"].as_str() {
                Some("none") => Figures::None,
                Some("all") => Figures::All,
                _ => Figures::Flagged,
            },
            hold: number(&value["hold"], default.hold, 0.0..=10.0),
            path: number(&value["path"], default.path, 0.0..=10.0),
            ahead: number(&value["ahead"], default.ahead, 0.0..=10.0),
            frames: switch("frames", default.frames),
            hilts: switch("hilts", default.hilts),
            floor: switch("floor", default.floor),
            links: switch("links", default.links),
            place_notes: switch("placeNotes", default.place_notes),
            highlight,
        })
    }
}

impl FreeOptions {
    pub(super) fn parse(json: &str) -> Result<Option<FreeOptions>, String> {
        let value = parse(json)?;
        if value.is_null() {
            return Ok(None);
        }
        let offset =
            std::array::from_fn(|axis| number(&value["offset"][axis], 0.0, -1000.0..=1000.0));
        Ok(Some(FreeOptions {
            follow: match value["follow"].as_str() {
                Some("head") => Follow::Head,
                Some("left") => Follow::Left,
                Some("right") => Follow::Right,
                Some("sabers") => Follow::Sabers,
                Some("cut") => Follow::Cut,
                _ => Follow::Room,
            },
            offset,
            yaw: number(&value["yaw"], 0.0, -3600.0..=3600.0),
            pitch: number(&value["pitch"], 0.0, -90.0..=90.0),
            half_height: number(&value["halfHeight"], 1.2, 0.005..=100.0),
            depth: number(&value["depth"], 20.0, 0.05..=500.0),
            objects_only: value["objectsOnly"].as_bool().unwrap_or(true),
            grid: value["grid"].as_bool().unwrap_or(true),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_fall_back_and_clamp() {
        assert!(!InspectOptions::parse("null").unwrap().on);
        let options = InspectOptions::parse(
            r#"{"markers":"dots","cuts":"all","hold":99,"path":"x","highlight":[1,2,1]}"#,
        )
        .unwrap();
        assert!(options.on && options.place_notes && options.links);
        assert_eq!(options.markers, Markers::Dots);
        assert_eq!(options.cuts, Figures::All);
        assert_eq!((options.hold, options.path), (10.0, 0.0));
        assert_eq!(options.highlight, Some(([1.0, 2.0], 1)));
        assert!(InspectOptions::parse(r#"{"highlight":[2,1,0]}"#)
            .unwrap()
            .highlight
            .is_none());
        assert!(InspectOptions::parse("{").is_err());
    }

    #[test]
    fn a_free_view_is_a_flat_front_view_by_default() {
        assert_eq!(FreeOptions::parse("null").unwrap(), None);
        let free = FreeOptions::parse(r#"{"follow":"cut","offset":[0,1.2],"pitch":200}"#)
            .unwrap()
            .unwrap();
        assert_eq!(free.follow, Follow::Cut);
        assert_eq!(free.offset, [0.0, 1.2, 0.0]);
        assert_eq!((free.yaw, free.pitch), (0.0, 90.0));
        assert!(free.objects_only && free.grid);
    }
}

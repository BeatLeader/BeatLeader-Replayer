//! Keyframe light tracks: one environment light group's color, rotation, translation and fx as keys over time.
//!
//! A key is the format's own unit: an event of a box in the group's event box groups, at the group's beat plus the
//! event's. Several boxes with different filters at one beat are per-light keys. Within one event box group the first
//! box that takes a light wins it; a later group takes the light from its beat on (bsr-game `claim_elements`).

mod boxes;
mod edit;
mod elements;
mod eval;
mod write;

pub(crate) use boxes::{by_group, get, put, LightGroup};
pub use bsr_game::lights::v3::track::GroupTrack;
pub use edit::{copy_keys, delete_keys, move_keys, remove_keys, remove_keys_on};
pub(crate) use elements::index_filter;
pub use elements::{filter_elements, filters_for, ALL};
pub use eval::{group_track, samples, scheme, values, ElementValues, Samples, TrackValues};
pub use write::{write_key, KeyWrite};

use crate::doc::{Difficulty, Id};
use crate::model::{Filter, FxGroup, Kind};
use crate::spread::{Shaped, Spread};
use boxes::{ordered, BoxOf, ColorGroup, LightBox, RotationGroup, TranslationGroup};
use elements::{axes, Claims};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Two key beats closer than this are the same beat.
const EPS: f64 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Prop {
    Color,
    RotationX,
    RotationY,
    RotationZ,
    TranslationX,
    TranslationY,
    TranslationZ,
    Fx,
}

impl Prop {
    pub const ALL: [Prop; 8] = [
        Prop::Color,
        Prop::RotationX,
        Prop::RotationY,
        Prop::RotationZ,
        Prop::TranslationX,
        Prop::TranslationY,
        Prop::TranslationZ,
        Prop::Fx,
    ];

    pub fn kind(self) -> Kind {
        match self {
            Prop::Color => Kind::LightColor,
            Prop::RotationX | Prop::RotationY | Prop::RotationZ => Kind::LightRotation,
            Prop::TranslationX | Prop::TranslationY | Prop::TranslationZ => Kind::LightTranslation,
            Prop::Fx => Kind::Fx,
        }
    }

    pub fn axis(self) -> i32 {
        match self {
            Prop::RotationY | Prop::TranslationY => 1,
            Prop::RotationZ | Prop::TranslationZ => 2,
            _ => 0,
        }
    }

    pub fn of(kind: Kind, axis: i32) -> Option<Prop> {
        Some(match (kind, axis) {
            (Kind::LightColor, _) => Prop::Color,
            (Kind::Fx, _) => Prop::Fx,
            (Kind::LightRotation, 0) => Prop::RotationX,
            (Kind::LightRotation, 1) => Prop::RotationY,
            (Kind::LightRotation, 2) => Prop::RotationZ,
            (Kind::LightTranslation, 0) => Prop::TranslationX,
            (Kind::LightTranslation, 1) => Prop::TranslationY,
            (Kind::LightTranslation, 2) => Prop::TranslationZ,
            _ => return None,
        })
    }
}

/// How the value arrives at a key: held from the key on, eased from the previous key, or the previous key's value
/// kept (the format's "use previous" / color "extend").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transition {
    Hold,
    Ease,
    Extend,
}

/// A key's content. Every field is optional so that the same shape patches a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyContent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Rotation, translation and fx: the easing id (-1 none). Color fades are linear.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ease: Option<i32>,
    /// 0 color A (red), 1 color B (blue), 2 white.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strobe: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strobe_brightness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strobe_fade: Option<bool>,
    /// Degrees, translation (event units) or the fx value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loops: Option<i32>,
    /// 0 automatic, 1 clockwise, 2 counter-clockwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<i32>,
}

impl KeyContent {
    fn sets_value(&self) -> bool {
        self.color.is_some() || self.brightness.is_some() || self.value.is_some()
    }

    /// `self` with the fields it lacks taken from `fill`.
    pub fn or(&self, fill: &KeyContent) -> KeyContent {
        KeyContent {
            transition: self.transition.or(fill.transition),
            ease: self.ease.or(fill.ease),
            color: self.color.or(fill.color),
            brightness: self.brightness.or(fill.brightness),
            strobe: self.strobe.or(fill.strobe),
            strobe_brightness: self.strobe_brightness.or(fill.strobe_brightness),
            strobe_fade: self.strobe_fade.or(fill.strobe_fade),
            value: self.value.or(fill.value),
            loops: self.loops.or(fill.loops),
            direction: self.direction.or(fill.direction),
        }
    }
}

mod kind_name {
    use crate::model::Kind;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(kind: &Kind, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(kind.name())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Kind, D::Error> {
        let name = String::deserialize(deserializer)?;
        Kind::from_name(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown kind {name}")))
    }
}

/// Where a key lives: the event box group object, the box in it and the event in the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KeyRef {
    #[serde(with = "kind_name")]
    pub kind: Kind,
    pub id: Id,
    #[serde(rename = "box")]
    pub box_index: usize,
    pub event: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    pub prop: Prop,
    pub beat: f64,
    #[serde(flatten)]
    pub at: KeyRef,
    /// The lights the box takes, in element order.
    pub elements: Vec<i32>,
    /// The lights the key reaches: a later box taking a light ends this one there.
    pub live: Vec<i32>,
    pub filter: Filter,
    /// How the box spreads its keys over its lights: in time (a chase), in value (a fan).
    pub spread: Spread,
    #[serde(flatten)]
    pub content: KeyContent,
}

fn keys_of<G: LightGroup>(diff: &Difficulty, group_id: i32, count: i32, out: &mut Vec<Key>) {
    let groups = ordered::<G>(diff, group_id);
    let claims: HashMap<i32, Claims> = axes(&groups)
        .into_iter()
        .map(|axis| (axis, Claims::new(&groups, count, axis)))
        .collect();
    for (id, group) in &groups {
        for (box_index, light_box) in group.boxes().iter().enumerate() {
            let Some(prop) = Prop::of(G::KIND, light_box.axis()) else {
                continue;
            };
            let elements = filter_elements(light_box.filter(), count);
            let claims = &claims[&light_box.axis()];
            for (event_index, event) in light_box.events().iter().enumerate() {
                let beat = group.beat() + BoxOf::<G>::beat_of(event);
                out.push(Key {
                    prop,
                    beat,
                    at: KeyRef {
                        kind: G::KIND,
                        id: *id,
                        box_index,
                        event: event_index,
                    },
                    live: elements
                        .iter()
                        .copied()
                        .filter(|&element| claims.live(element, *id, box_index, beat))
                        .collect(),
                    elements: elements.clone(),
                    filter: *light_box.filter(),
                    spread: Spread::of(&light_box.shape(), count),
                    content: BoxOf::<G>::content(event),
                });
            }
        }
    }
}

/// Every key of light group `group_id` (a group of `count` lights), by beat.
pub fn keys(diff: &Difficulty, group_id: i32, count: i32) -> Vec<Key> {
    let mut out = Vec::new();
    keys_of::<ColorGroup>(diff, group_id, count, &mut out);
    keys_of::<RotationGroup>(diff, group_id, count, &mut out);
    keys_of::<TranslationGroup>(diff, group_id, count, &mut out);
    keys_of::<FxGroup>(diff, group_id, count, &mut out);
    out.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    out
}

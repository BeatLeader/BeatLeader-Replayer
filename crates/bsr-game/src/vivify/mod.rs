//! Vivify 1.1.0 (Aeroluna/Vivify, MIT) custom events; the mod runs only where REQUIRED.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde_json::Value;

use glam::{Mat4, Quat, Vec3};

use crate::heck::noodle::{AtTime, TrackView};
use crate::heck::providers::ProviderFrame;
use crate::heck::transform::{transform_controller_local_with, ParentInverse};
use crate::heck::{Heck, Prop, StartTransform};

#[derive(Clone, Debug, Default)]
pub struct VivifyShow {
    pub heck: Heck,
    pub prefabs: Vec<PrefabEvent>,
    pub props: Vec<PropEvent>,
    pub blits: Vec<BlitEvent>,
    pub assigns: Vec<AssignEvent>,
    pub animator_events: Vec<AnimatorEvent>,
    pub screen_textures: Vec<ScreenTextureEvent>,
    pub cameras: Vec<CameraEvent>,
    pub camera_props: Vec<CameraPropEvent>,
    pub unsupported: BTreeMap<String, usize>,
    /// Events the mod drops (malformed data).
    pub dropped: usize,
    pub providers: ShowProviders,
    pub level_heck: Option<Arc<Heck>>,
}

/// Heck's base providers as the property events read them (one BaseProviderManager per level).
#[derive(Clone, Debug, Default)]
pub struct ShowProviders {
    pub now: ProviderFrame,
    frozen: HashMap<usize, ProviderFrame>,
    events: Vec<usize>,
    colors: [[f32; 4]; 11],
}

impl ShowProviders {
    pub fn events(&self) -> &[usize] {
        &self.events
    }
}

#[derive(Clone, Debug, Default)]
pub struct Writers {
    events: Vec<usize>,
    starts: Vec<f32>,
    max_duration: f32,
}

impl Writers {
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    V([f32; 4]),
    Texture(String),
}

/// The difficulty's info `_requirements` / v4 `requirements` name Vivify.
pub fn requires_vivify(difficulty_custom_data: Option<&str>) -> bool {
    let Some(text) = difficulty_custom_data else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    ["_requirements", "requirements"].iter().any(|k| {
        v.get(*k)
            .and_then(|r| r.as_array())
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some("Vivify")))
    })
}

/// Heck's TransformController on an InstantiatePrefab instance's root over `rest`
pub fn prefab_root<V: TrackView>(
    view: &V,
    tracks: &[u32],
    spawn: f32,
    rest: (Vec3, Quat, Vec3),
) -> (Mat4, (Vec3, Quat, Vec3)) {
    let heck = view.heck();
    let t = view.time();
    let providers = view.providers();
    let start = |(p, r, s): (Vec3, Quat, Vec3)| StartTransform {
        position: None,
        local_position: Some(p),
        rotation: None,
        local_rotation: Some(r),
        scale: Some(s),
    };
    let now = |p: Prop| {
        crate::lights::environment::controller_value(tracks, p, heck.v2, |tr| view.value(tr, p))
    };
    // the controller is added to the active instance: its OnEnable runs before it has tracks
    let updated = tracks
        .iter()
        .map(|&tr| heck.last_update_time(tr, t))
        .fold(f32::NEG_INFINITY, f32::max);
    let Some(a) = crate::heck::noodle::object_parent(heck, tracks, spawn, t) else {
        let local = if updated > spawn {
            transform_controller_local_with(&start(rest), &now, None)
        } else {
            rest
        };
        return (Mat4::IDENTITY, local);
    };
    // the hand-over: at the callback when the assignment fired first, else in ParentObject.Init
    let rest_m = Mat4::from_scale_rotation_translation(rest.2, rest.1, rest.0);
    let attach = a.t.max(spawn);
    let reparented = if a.t > spawn { a.t } else { f32::NEG_INFINITY };
    let pa = if a.t <= spawn {
        crate::heck::noodle::parent_world(
            &AtTime {
                heck,
                t: spawn,
                providers,
            },
            a,
            false,
            0,
        )
    } else {
        crate::lights::environment::creation_world(heck, a, providers)
    };
    let under = if a.world_position_stays {
        pa.inverse() * rest_m
    } else {
        rest_m
    };
    let (s0, r0, p0) = under.to_scale_rotation_translation();
    let pw = crate::heck::noodle::parent_world(view, a, false, 0);
    let tw = updated.max(reparented).min(t);
    let local = if tw <= spawn {
        (p0, r0, s0)
    } else if tw >= t {
        transform_controller_local_with(&start((p0, r0, s0)), &now, Some(ParentInverse::of(pw)))
    } else {
        let pwt = if tw <= attach {
            pa
        } else {
            crate::heck::noodle::parent_world(
                &AtTime {
                    heck,
                    t: tw,
                    providers,
                },
                a,
                false,
                0,
            )
        };
        let then = |p: Prop| {
            crate::lights::environment::controller_value(tracks, p, heck.v2, |tr| {
                heck.value_at(tr, p, tw, providers)
            })
        };
        transform_controller_local_with(&start((p0, r0, s0)), &then, Some(ParentInverse::of(pwt)))
    };
    (pw, local)
}

mod events;
mod parse;
mod rendering_settings;
#[cfg(test)]
mod tests;
mod values;
pub use events::{
    AnimatorEvent, AnimatorKind, AnimatorProp, AnimatorWrites, AssignEvent, BlitEvent, BlitOrder,
    CameraEvent, CameraPropEvent, CameraProps, CullingT, PrefabEvent, PrefabSlot, PropEvent,
    PropKind, PropSet, PropSource, ScreenTextureEvent, Target, TrailProps, TransformData,
};

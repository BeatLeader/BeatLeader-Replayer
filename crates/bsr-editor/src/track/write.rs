use super::boxes::{
    add, ordered, put, BoxOf, ColorGroup, LightBox, LightGroup, RotationGroup, TranslationGroup,
};
use super::elements::{filter_elements, filters_for, Claims, ALL};
use super::{KeyContent, Prop, Transition, EPS};
use crate::doc::{Editing, Id};
use crate::model::{Filter, FxGroup, Kind};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

/// What to write at a beat: `patch` on keys that exist, `patch` over `fill` for new ones. `elements` picks the lights
/// (None: all); `perElement` gives each light its own content (lights with equal contents share a box).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyWrite {
    pub prop: Prop,
    pub beat: f64,
    #[serde(default)]
    pub elements: Option<Filter>,
    #[serde(default)]
    pub patch: KeyContent,
    #[serde(default)]
    pub fill: KeyContent,
    #[serde(default)]
    pub per_element: Vec<(i32, KeyContent)>,
}

/// One write of the same content to a set of lights on one axis.
struct SetWrite<'a> {
    group_id: i32,
    count: i32,
    axis: i32,
    beat: f64,
    set: &'a [i32],
    preferred: Option<&'a Filter>,
    patch: &'a KeyContent,
    fill: &'a KeyContent,
}

fn write_set<G: LightGroup>(edit: &mut Editing, write: &SetWrite) -> Result<(), String> {
    let SetWrite {
        group_id,
        count,
        axis,
        beat,
        set,
        preferred,
        patch,
        fill,
    } = *write;
    let mut changed: BTreeMap<Id, G> = BTreeMap::new();
    let rest: Vec<i32>;
    let at_beat: Option<Id>;
    let mut clip: Option<(Id, usize)> = None;
    {
        let diff = &*edit.diff;
        let groups = ordered::<G>(diff, group_id);
        let claims = Claims::new(&groups, count, axis);
        let mut handled: HashSet<i32> = HashSet::new();
        let mut seen = HashSet::new();
        for &element in set {
            let Some(by) = claims.governing(element, beat) else {
                continue;
            };
            if !seen.insert(by) {
                continue;
            }
            let group = groups.iter().find(|entry| entry.0 == by.0).unwrap().1;
            let light_box = &group.boxes()[by.1];
            let Some(event_index) = light_box
                .events()
                .iter()
                .position(|event| (group.beat() + BoxOf::<G>::beat_of(event) - beat).abs() < EPS)
            else {
                continue;
            };
            let governed = claims.governed(count, beat, by);
            if !governed.iter().all(|light| set.contains(light)) {
                continue;
            }
            let target = changed.entry(by.0).or_insert_with(|| group.clone());
            let event = &mut target.boxes_mut()[by.1].events_mut()[event_index];
            let mut key_patch = *patch;
            if key_patch.transition.is_none()
                && key_patch.sets_value()
                && BoxOf::<G>::content(event).transition == Some(Transition::Extend)
            {
                key_patch.transition = Some(fill.transition.unwrap_or(Transition::Ease));
                key_patch.ease = key_patch.ease.or(fill.ease);
            }
            BoxOf::<G>::apply(event, &key_patch);
            handled.extend(governed);
        }
        rest = set
            .iter()
            .copied()
            .filter(|element| !handled.contains(element))
            .collect();
        // the last group at the beat: a later group takes the lights it shares with an earlier one
        at_beat = groups
            .iter()
            .rev()
            .find(|entry| (entry.1.beat() - beat).abs() < EPS)
            .map(|entry| entry.0);
        // inside a clip that drives exactly these lights: the key joins its events
        if !rest.is_empty() {
            let by = claims.governing(rest[0], beat);
            if let Some(by) = by.filter(|&by| claims.governed(count, beat, by) == rest) {
                let group = groups.iter().find(|entry| entry.0 == by.0).unwrap().1;
                let later = group.boxes()[by.1]
                    .events()
                    .iter()
                    .any(|event| group.beat() + BoxOf::<G>::beat_of(event) > beat + EPS);
                if later {
                    clip = Some(by);
                }
            }
        }
    }
    if !rest.is_empty() {
        let content = patch.or(fill);
        if let Some((id, box_index)) = clip {
            let group = changed
                .entry(id)
                .or_insert_with(|| G::store(edit.diff).get(id).unwrap().clone());
            let local = beat - group.beat();
            let events = group.boxes_mut()[box_index].events_mut();
            let at = events.partition_point(|event| BoxOf::<G>::beat_of(event) <= local);
            events.insert(at, BoxOf::<G>::new_event(local, &content));
        } else {
            let boxes: Vec<BoxOf<G>> = filters_for(&rest, count, preferred)
                .into_iter()
                .map(|f| BoxOf::<G>::create(f, axis, vec![BoxOf::<G>::new_event(0.0, &content)]))
                .collect();
            match at_beat {
                // first in its group: the first box that takes a light wins it
                Some(id) => {
                    let group = changed
                        .entry(id)
                        .or_insert_with(|| G::store(edit.diff).get(id).unwrap().clone());
                    group.boxes_mut().splice(0..0, boxes);
                }
                None => {
                    add(edit, G::create(beat, group_id, boxes))?;
                }
            }
        }
    }
    for (id, group) in changed {
        put(edit, id, group)?;
    }
    Ok(())
}

fn write_key_of<G: LightGroup>(
    edit: &mut Editing,
    group_id: i32,
    count: i32,
    write: &KeyWrite,
) -> Result<(), String> {
    let chosen = filter_elements(write.elements.as_ref().unwrap_or(&ALL), count);
    let all_chosen = SetWrite {
        group_id,
        count,
        axis: write.prop.axis(),
        beat: write.beat,
        set: &chosen,
        preferred: write.elements.as_ref(),
        patch: &write.patch,
        fill: &write.fill,
    };
    if write.per_element.is_empty() {
        return write_set::<G>(edit, &all_chosen);
    }
    let mut classes: Vec<(KeyContent, Vec<i32>)> = Vec::new();
    for (element, content) in &write.per_element {
        if !chosen.contains(element) {
            continue;
        }
        let content = content.or(&write.patch);
        match classes.iter_mut().find(|class| class.0 == content) {
            Some(class) => class.1.push(*element),
            None => classes.push((content, vec![*element])),
        }
    }
    for (content, mut set) in classes {
        set.sort_unstable();
        set.dedup();
        write_set::<G>(
            edit,
            &SetWrite {
                set: &set,
                patch: &content,
                ..all_chosen
            },
        )?;
    }
    Ok(())
}

/// Sets a key of light group `group_id` at `write.beat`: keys there that drive only chosen lights change; chosen
/// lights without one get a new box (first in the group at that beat, or inside a clip that drives exactly them, or a
/// new group).
pub fn write_key(
    edit: &mut Editing,
    group_id: i32,
    count: i32,
    write: &KeyWrite,
) -> Result<(), String> {
    match write.prop.kind() {
        Kind::LightColor => write_key_of::<ColorGroup>(edit, group_id, count, write),
        Kind::LightRotation => write_key_of::<RotationGroup>(edit, group_id, count, write),
        Kind::LightTranslation => write_key_of::<TranslationGroup>(edit, group_id, count, write),
        _ => write_key_of::<FxGroup>(edit, group_id, count, write),
    }
}

use super::boxes::{
    add, by_group, get, json, ordered, put, BoxOf, ColorGroup, EventOf, LightBox, LightGroup,
    RotationGroup, TranslationGroup,
};
use super::elements::filter_elements;
use super::{KeyRef, Prop, EPS};
use crate::doc::{Difficulty, Editing, Id};
use crate::model::{Filter, FxGroup, Kind};

const LIGHT_KINDS: [Kind; 4] = [
    Kind::LightColor,
    Kind::LightRotation,
    Kind::LightTranslation,
    Kind::Fx,
];

fn remove_of<G: LightGroup>(
    edit: &mut Editing,
    group_id: i32,
    count: i32,
    axis: Option<i32>,
    beat: f64,
    chosen: Option<&[i32]>,
) -> Result<usize, String> {
    let mut changed: Vec<(Id, G)> = Vec::new();
    let mut removed = 0;
    for (id, group) in ordered::<G>(edit.diff, group_id) {
        let mut copy = group.clone();
        let mut any = false;
        let mut emptied = Vec::new();
        for (box_index, light_box) in copy.boxes_mut().iter_mut().enumerate() {
            if axis.is_some_and(|axis| axis != light_box.axis()) {
                continue;
            }
            if let Some(chosen) = chosen {
                if !filter_elements(light_box.filter(), count)
                    .iter()
                    .all(|element| chosen.contains(element))
                {
                    continue;
                }
            }
            let before = light_box.events().len();
            let base = group.beat();
            light_box
                .events_mut()
                .retain(|event| (base + BoxOf::<G>::beat_of(event) - beat).abs() >= EPS);
            if light_box.events().len() != before {
                any = true;
                removed += before - light_box.events().len();
                if light_box.events().is_empty() {
                    emptied.push(box_index);
                }
            }
        }
        if any {
            for box_index in emptied.into_iter().rev() {
                copy.boxes_mut().remove(box_index);
            }
            changed.push((id, copy));
        }
    }
    for (id, group) in changed {
        put(edit, id, group)?;
    }
    Ok(removed)
}

/// Removes the keys of light group `group_id` at `beat` (one property or all) on boxes that take only chosen lights
/// (None: all).
pub fn remove_keys(
    edit: &mut Editing,
    group_id: i32,
    count: i32,
    prop: Option<Prop>,
    beat: f64,
    elements: Option<&Filter>,
) -> Result<usize, String> {
    let chosen = elements.map(|f| filter_elements(f, count));
    remove_keys_on(edit, group_id, count, prop, beat, chosen.as_deref())
}

/// `remove_keys` with the chosen lights by index.
pub fn remove_keys_on(
    edit: &mut Editing,
    group_id: i32,
    count: i32,
    prop: Option<Prop>,
    beat: f64,
    chosen: Option<&[i32]>,
) -> Result<usize, String> {
    let mut removed = 0;
    for kind in LIGHT_KINDS {
        if prop.is_some_and(|prop| prop.kind() != kind) {
            continue;
        }
        let axis = prop.map(|prop| prop.axis());
        removed += match kind {
            Kind::LightColor => remove_of::<ColorGroup>(edit, group_id, count, axis, beat, chosen)?,
            Kind::LightRotation => {
                remove_of::<RotationGroup>(edit, group_id, count, axis, beat, chosen)?
            }
            Kind::LightTranslation => {
                remove_of::<TranslationGroup>(edit, group_id, count, axis, beat, chosen)?
            }
            _ => remove_of::<FxGroup>(edit, group_id, count, None, beat, chosen)?,
        };
    }
    Ok(removed)
}

fn delete_of<G: LightGroup>(edit: &mut Editing, refs: &[KeyRef]) -> Result<usize, String> {
    let mut removed = 0;
    for (id, list) in by_group(refs, G::KIND) {
        let mut group: G = get(edit.diff, id)?;
        let mut emptied = Vec::new();
        for &(box_index, event_index) in list.iter().rev() {
            if let Some(light_box) = group.boxes_mut().get_mut(box_index) {
                if event_index < light_box.events().len() {
                    light_box.events_mut().remove(event_index);
                    removed += 1;
                    if light_box.events().is_empty() {
                        emptied.push(box_index);
                    }
                }
            }
        }
        emptied.sort_unstable();
        emptied.dedup();
        for box_index in emptied.into_iter().rev() {
            group.boxes_mut().remove(box_index);
        }
        put(edit, id, group)?;
    }
    Ok(removed)
}

/// Removes these keys; boxes and groups left without events go too.
pub fn delete_keys(edit: &mut Editing, refs: &[KeyRef]) -> Result<usize, String> {
    Ok(delete_of::<ColorGroup>(edit, refs)?
        + delete_of::<RotationGroup>(edit, refs)?
        + delete_of::<TranslationGroup>(edit, refs)?
        + delete_of::<FxGroup>(edit, refs)?)
}

fn key_beat<G: LightGroup>(diff: &Difficulty, key: &KeyRef) -> Option<f64> {
    let group = G::store(diff).get(key.id)?;
    let event = group.boxes().get(key.box_index)?.events().get(key.event)?;
    Some(group.beat() + BoxOf::<G>::beat_of(event))
}

fn ref_beat(diff: &Difficulty, key: &KeyRef) -> Option<f64> {
    match key.kind {
        Kind::LightColor => key_beat::<ColorGroup>(diff, key),
        Kind::LightRotation => key_beat::<RotationGroup>(diff, key),
        Kind::LightTranslation => key_beat::<TranslationGroup>(diff, key),
        Kind::Fx => key_beat::<FxGroup>(diff, key),
        _ => None,
    }
}

/// A box leaving its group for another beat; `moved` marks the events that were dragged.
struct Detached<B> {
    group_id: i32,
    beat: f64,
    light_box: B,
    moved: Vec<bool>,
}

fn move_of<G: LightGroup>(
    edit: &mut Editing,
    refs: &[KeyRef],
    delta: f64,
) -> Result<Vec<KeyRef>, String> {
    let key_ref = |id, box_index, event| KeyRef {
        kind: G::KIND,
        id,
        box_index,
        event,
    };
    let mut out = Vec::new();
    let mut detached: Vec<Detached<BoxOf<G>>> = Vec::new();
    for (id, list) in by_group(refs, G::KIND) {
        let mut group: G = get(edit.diff, id)?;
        let group_beat = group.beat();
        let selected =
            |box_index, event_index| list.binary_search(&(box_index, event_index)).is_ok();
        let whole = group
            .boxes()
            .iter()
            .enumerate()
            .all(|(box_index, light_box)| {
                (0..light_box.events().len()).all(|event_index| selected(box_index, event_index))
            });
        if whole {
            group.set_beat(group_beat + delta);
            put(edit, id, group)?;
            out.extend(
                list.iter()
                    .map(|&(box_index, event_index)| key_ref(id, box_index, event_index)),
            );
            continue;
        }
        let mut kept: Vec<BoxOf<G>> = Vec::new();
        let mut kept_moved: Vec<(usize, Vec<usize>)> = Vec::new();
        for (box_index, light_box) in group.boxes().iter().enumerate() {
            let moved: Vec<bool> = (0..light_box.events().len())
                .map(|event_index| selected(box_index, event_index))
                .collect();
            if !moved.contains(&true) {
                kept.push(light_box.clone());
                continue;
            }
            if !moved.contains(&false) {
                detached.push(Detached {
                    group_id: group.group_id(),
                    beat: group_beat + delta,
                    light_box: light_box.clone(),
                    moved,
                });
                continue;
            }
            let mut events: Vec<(EventOf<G>, bool)> = light_box
                .events()
                .iter()
                .cloned()
                .zip(moved)
                .map(|(mut event, dragged)| {
                    if dragged {
                        let beat = BoxOf::<G>::beat_of(&event) + delta;
                        BoxOf::<G>::set_beat(&mut event, beat);
                    }
                    (event, dragged)
                })
                .collect();
            events.sort_by(|a, b| BoxOf::<G>::beat_of(&a.0).total_cmp(&BoxOf::<G>::beat_of(&b.0)));
            let first = BoxOf::<G>::beat_of(&events[0].0);
            let mut new_box = light_box.clone();
            if first < -EPS {
                // a key dragged before its group's beat: the box moves to a group of its own there
                for (event, _) in events.iter_mut() {
                    let beat = BoxOf::<G>::beat_of(event) - first;
                    BoxOf::<G>::set_beat(event, beat);
                }
                *new_box.events_mut() = events.iter().map(|entry| entry.0.clone()).collect();
                detached.push(Detached {
                    group_id: group.group_id(),
                    beat: group_beat + first,
                    light_box: new_box,
                    moved: events.iter().map(|entry| entry.1).collect(),
                });
                continue;
            }
            *new_box.events_mut() = events.iter().map(|entry| entry.0.clone()).collect();
            kept_moved.push((
                kept.len(),
                events
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| entry.1)
                    .map(|(event_index, _)| event_index)
                    .collect(),
            ));
            kept.push(new_box);
        }
        *group.boxes_mut() = kept;
        put(edit, id, group)?;
        for (box_index, events) in kept_moved {
            out.extend(
                events
                    .into_iter()
                    .map(|event_index| key_ref(id, box_index, event_index)),
            );
        }
    }
    // the detached boxes join a group of theirs at the new beat (first in it), else form one
    let mut targets: Vec<Vec<Detached<BoxOf<G>>>> = Vec::new();
    for moving in detached {
        match targets.iter_mut().find(|block| {
            block[0].group_id == moving.group_id && (block[0].beat - moving.beat).abs() < EPS
        }) {
            Some(block) => block.push(moving),
            None => targets.push(vec![moving]),
        }
    }
    for block in targets {
        let (group_id, beat) = (block[0].group_id, block[0].beat);
        let existing = ordered::<G>(edit.diff, group_id)
            .into_iter()
            .find(|entry| (entry.1.beat() - beat).abs() < EPS)
            .map(|entry| entry.0);
        let boxes: Vec<BoxOf<G>> = block
            .iter()
            .map(|moving| moving.light_box.clone())
            .collect();
        let id = match existing {
            Some(id) => {
                let mut group: G = get(edit.diff, id)?;
                group.boxes_mut().splice(0..0, boxes);
                put(edit, id, group)?;
                for key in out
                    .iter_mut()
                    .filter(|key| key.id == id && key.kind == G::KIND)
                {
                    key.box_index += block.len();
                }
                id
            }
            None => add(edit, G::create(beat.max(0.0), group_id, boxes))?,
        };
        for (box_index, moving) in block.iter().enumerate() {
            for (event_index, &dragged) in moving.moved.iter().enumerate() {
                if dragged {
                    out.push(key_ref(id, box_index, event_index));
                }
            }
        }
    }
    Ok(out)
}

/// Moves these keys by `delta` beats (no key goes before beat 0) and returns where they are now. A whole group moves
/// as it is; a whole box leaves for a group at its new beat; single events of a clip move inside it.
pub fn move_keys(edit: &mut Editing, refs: &[KeyRef], delta: f64) -> Result<Vec<KeyRef>, String> {
    let earliest = refs
        .iter()
        .filter_map(|key| ref_beat(edit.diff, key))
        .fold(f64::INFINITY, f64::min);
    let delta = if earliest.is_finite() {
        delta.max(-earliest)
    } else {
        delta
    };
    if delta == 0.0 {
        // keys at beat 0 dragged earlier stay: re-placing their boxes would reorder them
        let mut out = Vec::new();
        for kind in LIGHT_KINDS {
            for (id, list) in by_group(refs, kind) {
                out.extend(list.into_iter().map(|(box_index, event)| KeyRef {
                    kind,
                    id,
                    box_index,
                    event,
                }));
            }
        }
        out.retain(|key| ref_beat(edit.diff, key).is_some());
        return Ok(out);
    }
    let mut out = move_of::<ColorGroup>(edit, refs, delta)?;
    out.extend(move_of::<RotationGroup>(edit, refs, delta)?);
    out.extend(move_of::<TranslationGroup>(edit, refs, delta)?);
    out.extend(move_of::<FxGroup>(edit, refs, delta)?);
    Ok(out)
}

fn copy_of<G: LightGroup>(diff: &Difficulty, refs: &[KeyRef], out: &mut Vec<String>) {
    for (id, list) in by_group(refs, G::KIND) {
        let Some(group) = G::store(diff).get(id) else {
            continue;
        };
        let mut copy = group.clone();
        for (box_index, light_box) in copy.boxes_mut().iter_mut().enumerate() {
            let mut event_index = 0;
            light_box.events_mut().retain(|_| {
                let keep = list.binary_search(&(box_index, event_index)).is_ok();
                event_index += 1;
                keep
            });
        }
        copy.boxes_mut()
            .retain(|light_box| !light_box.events().is_empty());
        let first = copy
            .boxes()
            .iter()
            .flat_map(|light_box| light_box.events().iter().map(BoxOf::<G>::beat_of))
            .fold(f64::INFINITY, f64::min);
        if !first.is_finite() {
            continue;
        }
        // the copy starts at its first key
        for light_box in copy.boxes_mut() {
            for event in light_box.events_mut() {
                let beat = BoxOf::<G>::beat_of(event) - first;
                BoxOf::<G>::set_beat(event, beat);
            }
        }
        let group_beat = copy.beat();
        copy.set_beat(group_beat + first);
        out.push(json(&copy));
    }
}

/// The keys as event box groups holding only them, per kind: `[{kind, items}]` for the clipboard.
pub fn copy_keys(diff: &Difficulty, refs: &[KeyRef]) -> String {
    let mut parts = Vec::new();
    for kind in LIGHT_KINDS {
        let mut items = Vec::new();
        match kind {
            Kind::LightColor => copy_of::<ColorGroup>(diff, refs, &mut items),
            Kind::LightRotation => copy_of::<RotationGroup>(diff, refs, &mut items),
            Kind::LightTranslation => copy_of::<TranslationGroup>(diff, refs, &mut items),
            _ => copy_of::<FxGroup>(diff, refs, &mut items),
        }
        if !items.is_empty() {
            parts.push(format!(
                "{{\"kind\":\"{}\",\"items\":[{}]}}",
                kind.name(),
                items.join(",")
            ));
        }
    }
    format!("[{}]", parts.join(","))
}

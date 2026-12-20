use super::boxes::{LightBox, LightGroup};
use super::EPS;
use crate::doc::Id;
use crate::model::Filter;
use bsr_format::beatmap::IndexFilter;
use bsr_game::lights::v3::preview::{box_elements, BoxShape};
use std::collections::HashSet;

/// The v3 loader's IndexFilter (filter `r` > 0 reverses).
pub(crate) fn index_filter(f: &Filter) -> IndexFilter {
    IndexFilter {
        kind: f.f,
        param0: f.p,
        param1: f.t,
        reversed: f.r > 0,
        chunks: f.c,
        random: f.n,
        seed: f.s,
        limit: f.l as f32,
        limit_also_affects: f.d,
    }
}

/// The lights a filter takes in a group of `count`, in element order.
pub fn filter_elements(f: &Filter, count: i32) -> Vec<i32> {
    let filter = index_filter(f);
    let mut out: Vec<i32> = box_elements(
        &BoxShape {
            filter: &filter,
            beat_param: 0.0,
            beat_type: 1,
            last_event_beat: 0.0,
            value_param: 0.0,
            value_type: 1,
            value_ease: 0,
        },
        count,
    )
    .iter()
    .map(|preview| preview.element)
    .collect();
    out.sort_unstable();
    out.dedup();
    out
}

pub const ALL: Filter = Filter {
    f: 1,
    p: 1,
    t: 0,
    r: 0,
    c: 0,
    n: 0,
    s: 0,
    l: 0.0,
    d: 0,
};

fn step(p: i32, t: i32) -> Filter {
    Filter { f: 2, p, t, ..ALL }
}

/// Filters that together take exactly `set`: `preferred` when it does, else one division or step filter when one
/// does, else one box per light.
pub fn filters_for(set: &[i32], count: i32, preferred: Option<&Filter>) -> Vec<Filter> {
    if set.is_empty() {
        return Vec::new();
    }
    if let Some(f) = preferred {
        if filter_elements(f, count) == set {
            return vec![*f];
        }
    }
    if set.len() as i32 == count {
        return vec![ALL];
    }
    if set.len() == 1 {
        return vec![step(set[0], 0)];
    }
    let gap = set[1] - set[0];
    if set.windows(2).all(|pair| pair[1] - pair[0] == gap) && set[set.len() - 1] + gap >= count {
        return vec![step(set[0], gap)];
    }
    for p in 2..=count {
        for t in 0..p {
            let f = Filter { f: 1, p, t, ..ALL };
            if filter_elements(&f, count) == set {
                return vec![f];
            }
        }
    }
    set.iter().map(|&element| step(element, 0)).collect()
}

/// One box that takes a light: its group's beat, the group and the box.
#[derive(Clone, Copy)]
struct Claim {
    beat: f64,
    id: Id,
    box_index: usize,
}

/// Per light, the boxes that take it on one axis, in game order.
pub(super) struct Claims {
    per_light: Vec<Vec<Claim>>,
}

impl Claims {
    pub(super) fn new<G: LightGroup>(groups: &[(Id, &G)], count: i32, axis: i32) -> Claims {
        let mut per_light = vec![Vec::new(); count.max(0) as usize];
        for (id, group) in groups {
            let mut claimed = HashSet::new();
            for (box_index, light_box) in group.boxes().iter().enumerate() {
                if light_box.axis() != axis {
                    continue;
                }
                for element in filter_elements(light_box.filter(), count) {
                    if !claimed.insert(element) {
                        continue;
                    }
                    // the game skips elements outside the group (a negative filter param makes some)
                    if let Some(claims) = per_light.get_mut(element as usize) {
                        claims.push(Claim {
                            beat: group.beat(),
                            id: *id,
                            box_index,
                        });
                    }
                }
            }
        }
        Claims { per_light }
    }

    /// The box that drives light `element` at `beat`.
    pub(super) fn governing(&self, element: i32, beat: f64) -> Option<(Id, usize)> {
        self.per_light
            .get(element as usize)?
            .iter()
            .rev()
            .find(|claim| claim.beat <= beat + EPS)
            .map(|claim| (claim.id, claim.box_index))
    }

    /// Whether an event of box (id, box_index) at `beat` reaches light `element`: the box takes it and no later box
    /// took it over.
    pub(super) fn live(&self, element: i32, id: Id, box_index: usize, beat: f64) -> bool {
        let Some(claims) = self.per_light.get(element as usize) else {
            return false;
        };
        let Some(at) = claims
            .iter()
            .position(|claim| claim.id == id && claim.box_index == box_index)
        else {
            return false;
        };
        claims.get(at + 1).is_none_or(|next| beat < next.beat - EPS)
    }

    pub(super) fn governed(&self, count: i32, beat: f64, by: (Id, usize)) -> Vec<i32> {
        (0..count)
            .filter(|&element| self.governing(element, beat) == Some(by))
            .collect()
    }
}

pub(super) fn axes<G: LightGroup>(groups: &[(Id, &G)]) -> Vec<i32> {
    let mut out: Vec<i32> = groups
        .iter()
        .flat_map(|(_, group)| group.boxes().iter().map(|light_box| light_box.axis()))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

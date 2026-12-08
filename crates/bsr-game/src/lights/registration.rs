use super::apply::Params;
use super::env::{i32v, Env};
use super::rig::{LightEntry, LightRig, LightUnit, NodeRef, Slot, UnitKind, GEOMETRY_INSTANCE};
use super::runtime::UnitRt;
use super::scheme::Color;
use super::{env, environment, valid_id, MAX_LIGHT_ID};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One lighting.json `registration` entry, in LightWithIdManager registration order.
pub(super) struct RegEntry {
    pub(super) reg: i64,
    pub(super) component_class: String,
    pub(super) ids: Vec<i32>,
}

pub(super) fn registration_entries(lighting: &Value) -> Vec<RegEntry> {
    lighting["registration"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let component_class = r["cls"].as_str().unwrap_or("").to_owned();
            if component_class.ends_with("GroupEntry") {
                return None;
            }
            let ids = r["ids"].as_array().map_or(Vec::new(), |a| {
                a.iter()
                    .filter_map(|x| x.as_i64())
                    .map(|x| x as i32)
                    .collect()
            });
            Some(RegEntry {
                reg: r["reg"].as_i64()?,
                component_class,
                ids,
            })
        })
        .collect()
}

pub(super) type EntryMap = HashMap<(u32, i64), Vec<Option<u32>>>;

/// The registered entries of a LightWithIds consumer's `n` entries
pub(super) fn consumer_entries(
    map: &EntryMap,
    instance: u32,
    reg: Option<i64>,
    n: usize,
) -> Vec<Option<u32>> {
    let list = reg.and_then(|r| map.get(&(instance, r)));
    (0..n)
        .map(|j| list.and_then(|l| l.get(j).copied().flatten()))
        .collect()
}

pub(super) fn registered_slots(
    rig: &mut LightRig,
    registration: &[RegEntry],
    reg_node: &HashMap<i64, u32>,
    env: &Env,
) -> EntryMap {
    let mut slots: Vec<Vec<Slot>> = vec![Vec::new(); MAX_LIGHT_ID + 1];
    let mut entries: Vec<LightEntry> = Vec::new();
    let mut map: EntryMap = HashMap::new();
    let mut shared: Vec<(u32, u32)> = Vec::new();
    let mut placed = vec![Vec::<i32>::new(); rig.units.len()];
    let mut by_reg: HashMap<i64, Vec<u32>> = HashMap::new();
    for (u, unit) in rig.units.iter().enumerate() {
        if let Some(r) = unit.reg.filter(|_| unit.target.instance == 0) {
            by_reg.entry(r).or_default().push(u as u32);
        }
    }
    for r in registration {
        for (k, &id) in r.ids.iter().enumerate() {
            if !valid_id(id) {
                continue;
            }
            let unit = by_reg.get(&r.reg).and_then(|us| {
                us.iter().copied().find(|&u| {
                    rig.units[u as usize].light_ids.contains(&id)
                        && !placed[u as usize].contains(&id)
                })
            });
            match unit {
                // Mixed units read their entries (LightWithIds)
                Some(u) if rig.units[u as usize].kind != UnitKind::Mixed => {
                    slots[id as usize].push(Slot::Unit(u));
                    placed[u as usize].push(id);
                    for &u2 in &by_reg[&r.reg] {
                        let o = &rig.units[u2 as usize];
                        if u2 != u
                            && o.kind != UnitKind::Mixed
                            && o.light_ids == [id]
                            && rig.units[u as usize].light_ids.len() == 1
                            && !placed[u2 as usize].contains(&id)
                        {
                            placed[u2 as usize].push(id);
                            shared.push((u2, u));
                        }
                    }
                }
                _ => {
                    let e = entries.len() as u32;
                    entries.push(LightEntry {
                        reg: r.reg,
                        instance: 0,
                        index: k as u32,
                        id,
                        node: reg_node.get(&r.reg).copied(),
                    });
                    let list = map
                        .entry((0, r.reg))
                        .or_insert_with(|| vec![None; r.ids.len()]);
                    list[k] = Some(e);
                    slots[id as usize].push(Slot::Entry(e));
                }
            }
        }
    }
    let mut first: HashMap<(u32, i64, i32), u32> = HashMap::new();
    let mut rest = |ring: bool,
                    slots: &mut Vec<Vec<Slot>>,
                    placed: &mut Vec<Vec<i32>>,
                    shared: &mut Vec<(u32, u32)>| {
        for (u, unit) in rig.units.iter().enumerate() {
            let is_ring = unit.target.instance != 0
                && rig.instances[unit.target.instance as usize - 1].manager != u32::MAX;
            if unit.kind == UnitKind::Mixed
                || is_ring != ring
                || (!ring && unit.target.instance != 0)
            {
                continue;
            }
            if !ring && env.activator_off_at(unit.target.node) {
                continue;
            }
            for &id in unit.light_ids.iter().filter(|&&i| valid_id(i)) {
                if placed[u].contains(&id) {
                    continue;
                }
                placed[u].push(id);
                if let Some(reg) = unit.reg.filter(|_| unit.light_ids.len() == 1) {
                    match first.get(&(unit.target.instance, reg, id)) {
                        Some(&p) => {
                            shared.push((u as u32, p));
                            continue;
                        }
                        None => {
                            first.insert((unit.target.instance, reg, id), u as u32);
                        }
                    }
                }
                slots[id as usize].push(Slot::Unit(u as u32));
            }
        }
    };
    rest(true, &mut slots, &mut placed, &mut shared);
    rest(false, &mut slots, &mut placed, &mut shared);
    rig.id_slots = slots;
    rig.entries = entries;
    rig.shared = shared;
    map
}

/// Chroma's light registration result: LightIDTableManager's active table per light id
pub(super) struct Registration {
    pub(super) tables: Vec<Option<BTreeMap<i64, i64>>>,
    pub(super) late: Vec<bool>,
    pub(super) entry_late: Vec<bool>,
}

/// Chroma's light registration (LightWithIdRegisterer, LightIDTableManager.RegisterIndex).
#[allow(clippy::too_many_arguments)]
pub(super) fn chroma_registration(
    env: &Env,
    lighting: &Value,
    id_table: Option<&Value>,
    p: Option<&environment::Plan>,
    rig: &mut LightRig,
    units: &mut Vec<UnitRt>,
    entry_map: &mut EntryMap,
) -> Registration {
    let mut tables: Vec<Option<BTreeMap<i64, i64>>> = vec![None; MAX_LIGHT_ID + 1];
    match id_table.and_then(Value::as_object) {
        Some(t) => {
            for (id, keys) in t {
                if let (Ok(id), Some(keys)) = (id.parse::<usize>(), keys.as_object()) {
                    if id <= MAX_LIGHT_ID {
                        tables[id] = Some(
                            keys.iter()
                                .filter_map(|(k, v)| Some((k.parse().ok()?, v.as_i64()?)))
                                .collect(),
                        );
                    }
                }
            }
        }
        None => tables
            .iter_mut()
            .take(10)
            .for_each(|t| *t = Some(BTreeMap::new())),
    }
    // RingAwakeInstantiator spawns the ring clones uninjected
    let mut late: Vec<bool> = rig
        .units
        .iter()
        .map(|u| {
            u.target.instance != 0
                && u.target.instance != GEOMETRY_INSTANCE
                && rig.instances[u.target.instance as usize - 1].manager != u32::MAX
        })
        .collect();
    let mut entry_late = vec![false; rig.entries.len()];
    let Some(p) = p else {
        return Registration {
            tables,
            late,
            entry_late,
        };
    };
    let register = |tables: &mut Vec<Option<BTreeMap<i64, i64>>>,
                    id: i32,
                    index: usize,
                    requested: Option<i32>| {
        let Some(t) = tables[id as usize].as_mut() else {
            return;
        };
        let key = match requested {
            Some(k) => {
                let mut k = k as i64;
                while t.contains_key(&k) {
                    k += 1;
                }
                k
            }
            None => t.keys().next_back().map_or(0, |m| m + 1),
        };
        t.insert(key, index as i64);
    };
    // ForceUnregister: the slot nulled, then UnregisterIndex drops the first key naming the index
    let unregister =
        |rig: &mut LightRig, tables: &mut Vec<Option<BTreeMap<i64, i64>>>, id: i32, pos: usize| {
            rig.id_slots[id as usize][pos] = Slot::Empty;
            if let Some(t) = tables[id as usize].as_mut() {
                if let Some(k) = t.iter().find(|e| *e.1 == pos as i64).map(|e| *e.0) {
                    t.remove(&k);
                }
            }
        };
    let switch_id = |ty: i32| {
        lighting["switches"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| i32v(&s["eventType"], -1) == ty)
            .map(|s| i32v(&s["lightsId"], -1))
    };
    // !activeInHierarchy after DelayedStart: OnDisable left the slot
    let inactive = |r: NodeRef| {
        let mut n = Some(r);
        while let Some(x) = n {
            match p.active.get(&x) {
                Some(false) => return true,
                Some(true) => {}
                None if env.nodes[x.node as usize].inactive => return true,
                None => {}
            }
            n = env::parent_ref(env, x);
        }
        false
    };
    let set_id = |rig: &mut LightRig, units: &mut Vec<UnitRt>, u: usize, id: i32| {
        if rig.units[u].light_id == id {
            return;
        }
        for &old in &rig.units[u].light_ids {
            if valid_id(old) {
                rig.id_units[old as usize].retain(|&x| x != u as u32);
            }
        }
        rig.units[u].light_id = id;
        rig.units[u].light_ids = vec![id];
        units[u].ids = vec![id];
        if valid_id(id) {
            rig.id_units[id as usize].push(u as u32);
        }
    };
    // The LightWithIds components on a node and their entry records in `instance`
    let lightwithids_regs = |node: u32, map: &EntryMap| -> Vec<i64> {
        env.ex(node)["lightRegs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .filter(|r| map.contains_key(&(0, *r)))
            .collect()
    };
    let records = |rig: &mut LightRig,
                   map: &mut EntryMap,
                   entry_late: &mut Vec<bool>,
                   instance: u32,
                   node: u32,
                   reg: i64|
     -> Vec<Option<u32>> {
        if let Some(l) = map.get(&(instance, reg)) {
            return l.clone();
        }
        let scene = map.get(&(0, reg)).cloned().unwrap_or_default();
        let list: Vec<Option<u32>> = scene
            .iter()
            .map(|s| {
                s.map(|e| {
                    let src = rig.entries[e as usize];
                    rig.entries.push(LightEntry {
                        instance,
                        node: Some(node),
                        ..src
                    });
                    entry_late.push(false);
                    rig.entries.len() as u32 - 1
                })
            })
            .collect();
        map.insert((instance, reg), list.clone());
        list
    };
    let entry_pos = |rig: &LightRig, e: u32| -> Option<usize> {
        let id = rig.entries[e as usize].id;
        if !valid_id(id) {
            return None;
        }
        rig.id_slots[id as usize]
            .iter()
            .position(|s| *s == Slot::Entry(e))
    };
    // DelayedStart
    let mut requested: Vec<Option<i32>> = vec![None; rig.units.len()];
    let mut entry_requested: HashMap<u32, i32> = HashMap::new();
    for c in &p.light_custom {
        let new_id = match c.light_type {
            Some(ty) => match switch_id(ty) {
                Some(id) => Some(id),
                None => continue,
            },
            None => None,
        };
        let sub_order = env.subtree(c.target.node);
        for &n in &sub_order {
            for reg in lightwithids_regs(n, entry_map) {
                for e in records(rig, entry_map, &mut entry_late, c.target.instance, n, reg)
                    .into_iter()
                    .flatten()
                {
                    let old = rig.entries[e as usize].id;
                    let id = new_id.unwrap_or(old);
                    let node = NodeRef {
                        instance: c.target.instance,
                        node: rig.entries[e as usize].node.unwrap_or(n),
                    };
                    match entry_pos(rig, e) {
                        Some(pos) if !inactive(node) => {
                            unregister(rig, &mut tables, old, pos);
                            rig.entries[e as usize].id = id;
                            if valid_id(id) {
                                let index = rig.id_slots[id as usize].len();
                                rig.id_slots[id as usize].push(Slot::Entry(e));
                                register(&mut tables, id, index, c.light_id);
                            }
                            entry_late[e as usize] = true;
                        }
                        _ => {
                            rig.entries[e as usize].id = id;
                            if let Some(k) = c.light_id {
                                entry_requested.insert(e, k);
                            }
                        }
                    }
                }
            }
        }
        // the LightWithIdMonoBehaviours
        let sub: HashSet<u32> = sub_order.iter().copied().collect();
        for u in 0..rig.units.len() {
            let unit = &rig.units[u];
            if unit.target.instance != c.target.instance
                || !sub.contains(&unit.target.node)
                || unit.kind == UnitKind::Mixed
            {
                continue;
            }
            let old = unit.light_id;
            let id = new_id.unwrap_or(old);
            let pos = if valid_id(old) {
                rig.id_slots[old as usize]
                    .iter()
                    .position(|s| *s == Slot::Unit(u as u32))
            } else {
                None
            };
            match pos {
                Some(pos) if !inactive(unit.target) => {
                    unregister(rig, &mut tables, old, pos);
                    set_id(rig, units, u, id);
                    if valid_id(id) {
                        let index = rig.id_slots[id as usize].len();
                        rig.id_slots[id as usize].push(Slot::Unit(u as u32));
                        register(&mut tables, id, index, c.light_id);
                    }
                    late[u] = true;
                }
                _ => {
                    set_id(rig, units, u, id);
                    if c.light_id.is_some() {
                        requested[u] = c.light_id;
                    }
                }
            }
        }
    }
    // Start: per copy in creation order, its GameObjects in hierarchy order: the node's units
    let mut node_units: HashMap<NodeRef, Vec<usize>> = HashMap::new();
    for (u, unit) in rig.units.iter().enumerate() {
        node_units.entry(unit.target).or_default().push(u);
    }
    let mut copy_first: HashMap<(u32, i64, i32), u32> = HashMap::new();
    for k in 0..rig.instances.len() {
        if rig.instances[k].manager != u32::MAX {
            continue;
        }
        let instance = k as u32 + 1;
        for n in env.subtree(rig.instances[k].template) {
            let r = NodeRef { instance, node: n };
            if inactive(r) {
                continue;
            }
            let mut regs: Vec<i64> = Vec::new();
            for &u in node_units.get(&r).map_or(&[][..], |v| v.as_slice()) {
                let unit = &rig.units[u];
                if unit.kind == UnitKind::Mixed {
                    // a copied LightWithIds with a unit
                    if let Some(reg) = unit.reg.filter(|x| !regs.contains(x)) {
                        regs.push(reg);
                    }
                    continue;
                }
                if !valid_id(unit.light_id) {
                    continue;
                }
                let id = unit.light_id;
                if let Some(reg) = unit.reg.filter(|_| unit.light_ids.len() == 1) {
                    if let Some(&p) = copy_first.get(&(instance, reg, id)) {
                        rig.shared.push((u as u32, p));
                        continue;
                    }
                    copy_first.insert((instance, reg, id), u as u32);
                }
                let index = rig.id_slots[id as usize].len();
                rig.id_slots[id as usize].push(Slot::Unit(u as u32));
                register(&mut tables, id, index, requested[u]);
                late[u] = true;
            }
            for reg in lightwithids_regs(n, entry_map) {
                if !regs.contains(&reg) {
                    regs.push(reg);
                }
            }
            for reg in regs {
                if !entry_map.contains_key(&(0, reg)) && !entry_map.contains_key(&(instance, reg)) {
                    let ids: Vec<i32> = node_units
                        .get(&r)
                        .into_iter()
                        .flatten()
                        .map(|&u| &rig.units[u])
                        .find(|u| u.kind == UnitKind::Mixed && u.reg == Some(reg))
                        .map_or(Vec::new(), |u| u.light_ids.clone());
                    let list: Vec<Option<u32>> = ids
                        .iter()
                        .enumerate()
                        .map(|(j, &id)| {
                            rig.entries.push(LightEntry {
                                reg,
                                instance,
                                index: j as u32,
                                id,
                                node: Some(n),
                            });
                            entry_late.push(false);
                            Some(rig.entries.len() as u32 - 1)
                        })
                        .collect();
                    entry_map.insert((instance, reg), list);
                }
                for e in records(rig, entry_map, &mut entry_late, instance, n, reg)
                    .into_iter()
                    .flatten()
                {
                    let id = rig.entries[e as usize].id;
                    if !valid_id(id) || entry_pos(rig, e).is_some() {
                        continue;
                    }
                    let index = rig.id_slots[id as usize].len();
                    rig.id_slots[id as usize].push(Slot::Entry(e));
                    register(&mut tables, id, index, entry_requested.get(&e).copied());
                    entry_late[e as usize] = true;
                }
            }
        }
    }
    // Start: the geometry light presets (a TubeBloomPrePassLightWithId on the primitive's renderer)
    rig.geometry_units = vec![None; p.geometry.len()];
    for (k, g) in p.geometry.iter().enumerate() {
        if !environment::is_light_shader(&p.materials[g.material_index].shader) || !g.active {
            continue;
        }
        let Some(id) = g.light_type.and_then(switch_id).filter(|&id| valid_id(id)) else {
            continue;
        };
        let u = rig.units.len() as u32;
        rig.units.push(LightUnit {
            light_id: id,
            light_ids: vec![id],
            target: NodeRef {
                instance: GEOMETRY_INSTANCE,
                node: k as u32,
            },
            kind: UnitKind::Tube,
            class: "TubeBloomPrePassLightWithId".into(),
            property: None,
            alpha_property: None,
            array_index: 0,
            reg: None,
        });
        units.push(UnitRt {
            params: Params::Tube {
                set_color_only: false,
                own_alpha: 0.0,
            },
            ids: vec![id],
            entries: Vec::new(),
        });
        late.push(true);
        rig.id_units[id as usize].push(u);
        let index = rig.id_slots[id as usize].len();
        rig.id_slots[id as usize].push(Slot::Unit(u));
        rig.geometry_units[k] = Some(u);
        register(&mut tables, id, index, g.light_id);
    }
    Registration {
        tables,
        late,
        entry_late,
    }
}

/// A Chroma plan's component customizations resolved to the rig
pub(super) fn environment_components(
    env: &Env,
    rig: &LightRig,
    p: &environment::Plan,
) -> environment::EnvComponents {
    let is_tube = |u: &LightUnit| matches!(u.kind, UnitKind::Tube | UnitKind::StaticTube);
    let tubes_under = |r: NodeRef| -> Vec<u32> {
        if r.instance == GEOMETRY_INSTANCE {
            return rig
                .geometry_units
                .get(r.node as usize)
                .copied()
                .flatten()
                .into_iter()
                .collect();
        }
        let sub: HashSet<u32> = env.subtree(r.node).into_iter().collect();
        rig.units
            .iter()
            .enumerate()
            .filter(|(_, u)| {
                is_tube(u) && u.target.instance == r.instance && sub.contains(&u.target.node)
            })
            .map(|(i, _)| i as u32)
            .collect()
    };
    let mut c = environment::EnvComponents {
        v2: p.v2,
        fog_static: p.fog,
        ..Default::default()
    };
    c.materials = p
        .materials
        .iter()
        .map(|m| (m.tracks.clone(), m.glowing))
        .collect();
    for &(r, a, f) in &p.tube_components {
        for u in tubes_under(r) {
            c.tube_static.push((u, a, f));
        }
    }
    for (k, g) in p.geometry.iter().enumerate() {
        if let (Some(u), true) = (
            rig.geometry_units.get(k).copied().flatten(),
            g.tube_alpha_mul.is_some() || g.tube_fog_mul.is_some(),
        ) {
            c.tube_static.push((u, g.tube_alpha_mul, g.tube_fog_mul));
        }
    }
    let mut by_track: Vec<(String, Vec<NodeRef>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut add = |name: &str, r: NodeRef| match index.get(name) {
        Some(&i) => by_track[i].1.push(r),
        None => {
            index.insert(name.to_owned(), by_track.len());
            by_track.push((name.to_owned(), vec![r]));
        }
    };
    for (r, names) in &p.tracks {
        for n in names {
            add(n, *r);
        }
    }
    for (k, g) in p.geometry.iter().enumerate() {
        for n in &g.tracks {
            add(
                n,
                NodeRef {
                    instance: GEOMETRY_INSTANCE,
                    node: k as u32,
                },
            );
        }
    }
    for (name, objs) in by_track {
        if objs
            .iter()
            .any(|r| r.instance != GEOMETRY_INSTANCE && environment::has_fog_component(env, r.node))
        {
            c.fog_tracks.push(name.clone());
        }
        let mut units: Vec<u32> = objs.iter().flat_map(|&r| tubes_under(r)).collect();
        units.sort_unstable();
        units.dedup();
        if !units.is_empty() {
            c.tube_tracks.push((name, units));
        }
    }
    c
}

/// LightColorizer.LightsPropagationGrouped's key: 1000 + its ring's index under a TrackLaneRing
pub(super) fn chroma_propagation_key(env: &Env, r: NodeRef) -> i64 {
    match env.instance_of(r) {
        Some(inst) if inst.manager != u32::MAX => 1000 + inst.index as i64,
        _ => env.world_rest(r.node).translation.z.round_ties_even() as i64,
    }
}

/// Material.GetColor(prop) of the node's material as authored, else white.
pub(super) fn authored_color(env: &Env, node: u32, prop: &str) -> Color {
    let Some(entry) = env.node_material[node as usize] else {
        return [1.0; 4];
    };
    let v = &entry["params"][prop];
    let v = if v.is_null() && prop == "_Color" {
        &entry["color"]
    } else {
        v
    };
    v.as_array().filter(|a| a.len() >= 3).map_or([1.0; 4], |a| {
        let f = |i: usize, def: f64| a.get(i).and_then(Value::as_f64).unwrap_or(def) as f32;
        [f(0, 1.0), f(1, 1.0), f(2, 1.0), f(3, 1.0)]
    })
}

pub(super) fn register_units(rig: &mut LightRig, env: &Env) -> (Vec<RegEntry>, EntryMap) {
    let lighting = env.lighting;
    let mut reg_list = registration_entries(lighting);
    // each registrant's GameObject
    let mut reg_node: HashMap<i64, u32> = HashMap::new();
    for n in env.scene_preorder() {
        for r in env.ex(n)["lightRegs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
        {
            reg_node.entry(r).or_insert(n);
        }
    }
    reg_list.retain(|r| {
        reg_node
            .get(&r.reg)
            .is_none_or(|&n| !env.activator_off_at(n))
    });
    // A color array unit without a reg sits below the component
    {
        let ca: HashMap<i64, &RegEntry> = reg_list
            .iter()
            .filter(|r| r.component_class == "ColorArrayLightWithIds")
            .map(|r| (r.reg, r))
            .collect();
        for unit in rig
            .units
            .iter_mut()
            .filter(|u| u.kind == UnitKind::ColorArray && u.reg.is_none())
        {
            let mut n = Some(unit.target.node);
            while let Some(x) = n {
                let hit = env.ex(x)["lightRegs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                    .find(|r| ca.get(r).is_some_and(|e| e.ids.contains(&unit.light_id)));
                if hit.is_some() {
                    unit.reg = hit;
                    break;
                }
                n = env.nodes[x as usize].parent;
            }
        }
    }
    let reg_rank: HashMap<i64, usize> = reg_list
        .iter()
        .enumerate()
        .map(|(i, r)| (r.reg, i))
        .collect();
    let mut id_units: Vec<Vec<u32>> = vec![Vec::new(); MAX_LIGHT_ID + 1];
    let mut order: Vec<u32> = (0..rig.units.len() as u32).collect();
    order.sort_by_key(|&u| {
        let unit = &rig.units[u as usize];
        let ring = unit.target.instance != 0;
        let rank = if ring {
            0
        } else {
            unit.reg
                .and_then(|r| reg_rank.get(&r).copied())
                .unwrap_or(usize::MAX)
        };
        (!ring, rank, u)
    });
    for u in order {
        for &id in &rig.units[u as usize].light_ids {
            if valid_id(id) && !id_units[id as usize].contains(&u) {
                id_units[id as usize].push(u);
            }
        }
    }
    rig.id_units = id_units;
    let entry_map = registered_slots(rig, &reg_list, &reg_node, env);
    (reg_list, entry_map)
}

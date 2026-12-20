use super::apply::Params;
use super::builder::{copy_followers, light_units, Builder};
use super::clock::{BoostTimeline, Clock};
use super::consumers::{bake_lights, directional_lights, light_switches, tint_drivers};
use super::env::Env;
use super::groups::{v3_groups, V3Groups};
use super::node_effects::{node_effects, NodeEffects};
use super::options::LightOptions;
use super::registration::{chroma_registration, consumer_entries, register_units};
use super::rig::{LightRig, NodeRef, RingInstance, ToggleKind, Trs};
use super::runtime::{Clocked, ToggleOp};
use super::scene_setup::{
    enhancement_state, ring_systems, spawn_rings, spawn_rotation_setup, Enhancement,
};
use super::scheme::{ColorScheme, CLEAR};
use super::v2::BasicEv;
use super::{
    chroma, cinema, classic, environment, motion, scheme, EnvTables, LightShow, MAX_LIGHT_ID,
};
use bsr_format::beatmap::Beatmap;
use bsr_format::{BpmTimeline, LoadedMap};
use bsr_pack::Pack;
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn basic_lists(
    map: &Beatmap,
    timeline: &BpmTimeline,
) -> (HashMap<i32, Vec<BasicEv>>, HashMap<i32, Vec<BasicEv>>) {
    let mut idx: Vec<(f32, usize)> = map
        .basic_events
        .iter()
        .enumerate()
        .map(|(i, e)| (timeline.beat_to_time(e.beat), i))
        .collect();
    // Callback order: BeatmapData keeps events time-sorted with equal times in insertion
    idx.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut all: HashMap<i32, Vec<BasicEv>> = HashMap::new();
    let mut plain: HashMap<i32, Vec<BasicEv>> = HashMap::new();
    for (ord, &(t, i)) in idx.iter().enumerate() {
        let e = &map.basic_events[i];
        let ev = BasicEv {
            t,
            value: e.value,
            float_value: e.float_value,
            ord: ord as u32,
        };
        all.entry(e.event_type).or_default().push(ev);
        // Chroma's legacy packed-RGB values (>= 2e9) stay light-switch events
        if e.value < 2_000_000_000 {
            plain.entry(e.event_type).or_default().push(ev);
        }
    }
    (all, plain)
}

/// What [`LightShowSetup`]'s first stages hand the body
pub(super) struct SetupPre {
    pub(super) chroma_on: bool,
    pub(super) events: Option<(HashMap<i32, Vec<chroma::ChromaEv>>, chroma::EventDataMap)>,
    pub(super) plan: Option<(environment::Plan, Vec<RingInstance>)>,
}

pub(super) enum SetupStage {
    /// Chroma: every basic event's ChromaEventData.
    Events(chroma::ChromaEvents),
    /// Chroma: DelayedStart's environment entries (`dups`: the duplicates so far).
    Plan {
        events: Option<(HashMap<i32, Vec<chroma::ChromaEv>>, chroma::EventDataMap)>,
        plan: Option<environment::PlanBuilder>,
        dups: Vec<RingInstance>,
    },
    Body(Option<SetupPre>),
    Clocked(Box<LightShow>),
    /// Chroma: the ChromaLightSwitchEventEffects, one per step.
    Switches(Box<LightShow>),
    Done(Box<LightShow>),
}

pub struct LightShowSetup {
    pub(super) frames: Vec<f32>,
    pub(super) options: LightOptions,
    pub(super) stage: SetupStage,
}

impl LightShowSetup {
    pub fn new(map: &LoadedMap, replay_frames: &[f32], options: &LightOptions) -> LightShowSetup {
        let chroma_on = crate::level::Mods::of(map, &options.chroma).chroma;
        let stage = if chroma_on {
            let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
            SetupStage::Events(chroma::ChromaEvents::new(&map.beatmap, &timeline))
        } else {
            SetupStage::Body(Some(SetupPre {
                chroma_on: false,
                events: None,
                plan: None,
            }))
        };
        LightShowSetup {
            frames: replay_frames.to_vec(),
            options: options.clone(),
            stage,
        }
    }

    pub fn step(
        &mut self,
        map: &LoadedMap,
        pack: &EnvTables<'_>,
        more: &mut dyn FnMut() -> bool,
    ) -> bool {
        loop {
            let stage = std::mem::replace(&mut self.stage, SetupStage::Body(None));
            self.stage = match stage {
                SetupStage::Events(mut ev) => {
                    let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
                    if ev.step(&map.beatmap, &timeline, more) {
                        SetupStage::Plan {
                            events: Some(ev.finish()),
                            plan: None,
                            dups: Vec::new(),
                        }
                    } else {
                        self.stage = SetupStage::Events(ev);
                        return false;
                    }
                }
                SetupStage::Plan { events, plan, dups } => {
                    let mut env = Env::with_quality(pack, &self.options.quality);
                    let lighting = env.lighting;
                    let ring_managers = spawn_rings(&mut env, lighting, true).0.len();
                    let rings = env.instances.len();
                    env.instances.extend(dups);
                    let mut plan = plan.unwrap_or_else(|| {
                        let beatmap = &map.beatmap;
                        let v2 = beatmap.version == bsr_format::beatmap::MapVersion::V2;
                        let scene = lighting["sceneName"].as_str().unwrap_or("");
                        let theater = self.options.cinema.as_ref().and_then(|c| c.screen);
                        if self.options.chroma.environment_disabled {
                            // Disable Environment Enhancements: no entries
                            return environment::PlanBuilder::new(
                                &mut env,
                                None,
                                None,
                                None,
                                v2,
                                scene,
                                theater,
                                ring_managers,
                            );
                        }
                        let entries = beatmap.custom_data.parse::<Value>(if v2 {
                            "_environment"
                        } else {
                            "environment"
                        });
                        let materials = beatmap.custom_data.parse::<Value>(if v2 {
                            "_materials"
                        } else {
                            "materials"
                        });
                        let info_cd: Value = map
                            .difficulty
                            .custom_data
                            .as_deref()
                            .and_then(|r| serde_json::from_str(r.get()).ok())
                            .unwrap_or(Value::Null);
                        environment::PlanBuilder::new(
                            &mut env,
                            entries,
                            materials,
                            info_cd.get("_environmentRemoval").cloned(),
                            v2,
                            scene,
                            theater,
                            ring_managers,
                        )
                    });
                    let done = plan.step(&mut env, more);
                    let dups = env.instances.split_off(rings);
                    if done {
                        SetupStage::Body(Some(SetupPre {
                            chroma_on: true,
                            events,
                            plan: Some((plan.finish(), dups)),
                        }))
                    } else {
                        self.stage = SetupStage::Plan {
                            events,
                            plan: Some(plan),
                            dups,
                        };
                        return false;
                    }
                }
                SetupStage::Body(pre) => SetupStage::Clocked(Box::new(LightShow::setup_body(
                    map,
                    pack,
                    &self.frames,
                    &self.options,
                    pre.expect("setup stage"),
                ))),
                SetupStage::Clocked(mut show) => {
                    if show.add_clocked() {
                        SetupStage::Clocked(show)
                    } else if show.clocked.chroma.is_empty() {
                        SetupStage::Done(show)
                    } else {
                        SetupStage::Switches(show)
                    }
                }
                SetupStage::Switches(mut show) => {
                    let k = show.chroma.len();
                    let s = show.clocked.chroma_switch(k, &show.boost, &show.clock);
                    show.chroma.push(s);
                    if show.chroma.len() == show.clocked.chroma.len() {
                        SetupStage::Done(show)
                    } else {
                        SetupStage::Switches(show)
                    }
                }
                done @ SetupStage::Done(_) => {
                    self.stage = done;
                    return true;
                }
            };
            if matches!(self.stage, SetupStage::Done(_)) {
                return true;
            }
            if !more() {
                return false;
            }
        }
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn stage(&self) -> &'static str {
        match &self.stage {
            SetupStage::Events(_) => "events",
            SetupStage::Plan { .. } => "plan",
            SetupStage::Body(_) => "body",
            SetupStage::Clocked(_) => "clocked",
            SetupStage::Switches(_) => "switches",
            SetupStage::Done(_) => "done",
        }
    }

    pub fn finish(self) -> LightShow {
        match self.stage {
            SetupStage::Done(show) => *show,
            _ => panic!("LightShowSetup::finish before the setup is done"),
        }
    }
}

impl LightShow {
    pub fn new(
        map: &LoadedMap,
        pack: &Pack<'_>,
        replay_frames: &[f32],
        options: &LightOptions,
    ) -> LightShow {
        LightShow::from_tables(map, &EnvTables::of(pack), replay_frames, options)
    }

    pub fn from_tables(
        map: &LoadedMap,
        pack: &EnvTables<'_>,
        replay_frames: &[f32],
        options: &LightOptions,
    ) -> LightShow {
        let mut setup = LightShowSetup::new(map, replay_frames, options);
        while !setup.step(map, pack, &mut || true) {}
        setup.finish()
    }

    /// The setup after the Chroma events and environment plan; spins
    pub(super) fn setup_body(
        map: &LoadedMap,
        pack: &EnvTables<'_>,
        replay_frames: &[f32],
        options: &LightOptions,
        pre: SetupPre,
    ) -> LightShow {
        let mut env = Env::with_quality(pack, &options.quality);
        let lighting = env.lighting;
        let beatmap = &map.beatmap;
        let timeline = BpmTimeline::new(beatmap, map.info.beats_per_minute);
        let clock = Clock::new(
            options
                .frame_times
                .clone()
                .unwrap_or_else(|| replay_frames.to_vec()),
        );
        let env_scheme =
            ColorScheme::from_lighting(&lighting["colorScheme"]).unwrap_or(ColorScheme {
                color0: [1.0, 0.0, 0.0, 1.0],
                color1: [0.0, 0.5, 1.0, 1.0],
                color_w: [1.0; 4],
                color0_boost: CLEAR,
                color1_boost: CLEAR,
                color_w_boost: CLEAR,
                supports_boost: false,
            });
        let resolved = scheme::resolve(
            &env_scheme,
            &map.info,
            &map.difficulty,
            options.map_environment,
        );
        let over = options.scheme_override.filter(|o| !o.is_empty());
        let scheme = over.map_or(resolved, |o| o.lights(&resolved));
        let back_scheme = over.map_or(resolved, |o| o.back(&resolved));
        let boost = BoostTimeline::new(
            beatmap
                .color_boost_events
                .iter()
                .map(|e| (timeline.beat_to_time(e.beat), e.boost))
                .collect(),
        );
        let events = BasicLists::new(beatmap, &timeline);
        let chroma_on = pre.chroma_on;
        let chroma_pre = pre.events;
        let chroma_event_data = chroma_pre.as_ref().map(|p| p.1.clone());
        let mut clocked = Clocked {
            fixed: options.frame_times.is_some(),
            fixed_random: options.fixed_random,
            chroma_data: chroma_event_data.clone(),
            ..Clocked::default()
        };

        let (ring_managers, ring_systems_args) = spawn_rings(&mut env, lighting, chroma_on);
        // Chroma's DelayedStart plan: its duplicates follow the ring clones
        let enh = pre.plan.map(|(plan, dups)| {
            env.instances.extend(dups);
            plan
        });
        let enh_rest: HashMap<NodeRef, Trs> =
            enh.as_ref().map_or(HashMap::new(), |p| p.rest.clone());
        let mut b = Builder {
            env: &env,
            rig: LightRig::default(),
            driven: Vec::new(),
            driven_of: HashMap::new(),
            toggle_of: HashMap::new(),
            toggle_ops: Vec::new(),
            rest_override: enh_rest,
        };
        b.rig.instances = env.instances.clone();
        b.rig.ring_managers = ring_managers;
        let inputs = SetupInputs {
            env: &env,
            beatmap,
            timeline: &timeline,
            options,
            events: &events,
            enhancement: enh.as_ref(),
        };
        let (mut rings, ring_out) = ring_systems(
            &mut b,
            &inputs,
            ring_systems_args,
            chroma_event_data.as_ref(),
        );

        let mut walk: Vec<NodeRef> = env
            .scene_preorder()
            .into_iter()
            .map(NodeRef::scene)
            .collect();
        for (k, inst) in env.instances.iter().enumerate() {
            walk.extend(env.subtree(inst.template).into_iter().map(|n| NodeRef {
                instance: k as u32 + 1,
                node: n,
            }));
        }
        let mut units = light_units(&mut b, &walk);
        let (reg_list, mut entry_map) = register_units(&mut b.rig, &env);

        let registration = chroma_on.then(|| {
            chroma_registration(
                &env,
                lighting,
                pack.light_id_table,
                enh.as_ref(),
                &mut b.rig,
                &mut units,
                &mut entry_map,
            )
        });
        for (u, unit) in b.rig.units.iter().enumerate() {
            if let Params::Mixed(m) = &units[u].params {
                units[u].entries =
                    consumer_entries(&entry_map, unit.target.instance, unit.reg, m.entries.len());
            }
        }
        let chroma_lists = chroma_pre.map(|p| p.0);
        let (switches, startup) = light_switches(
            &inputs,
            &b.rig,
            &scheme,
            &back_scheme,
            registration.as_ref(),
            chroma_lists,
            &mut clocked,
        );

        let groups = v3_groups(&inputs, &walk, &mut b.rig);
        let effects = node_effects(&inputs, &mut b, &mut clocked, &walk, &rings, &groups);
        let copies = copy_followers(&mut b, &walk);
        let dir_rt = directional_lights(&mut b.rig, &env, &walk, &reg_list, &entry_map);
        let bakes = bake_lights(lighting, &entry_map);
        let tints = tint_drivers(&env, &entry_map);
        let enhancement = enhancement_state(&mut b, enh.as_ref(), &rings, &copies);
        // quality activators deactivate their objects at the scene start (Chroma's `active` wins)
        for n in env.scene_preorder() {
            let r = NodeRef::scene(n);
            if env.nodes[n as usize].activator_off && !b.toggle_of.contains_key(&(r, false)) {
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Fixed { on: false });
            }
        }
        let spawn_setup = spawn_rotation_setup(&env);

        let twister = lighting["classicTwister"].is_object().then(|| {
            let mut evs: Vec<BasicEv> = events
                .all(8)
                .iter()
                .chain(events.all(9).iter())
                .copied()
                .collect();
            evs.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.ord.cmp(&b.ord)));
            classic::Twister::new(&evs, options.fixed_random)
        });
        // Cinema's environment modifications, after Chroma's (the mod runs later)
        let cinema_applied = options.cinema.as_ref().map(|c| {
            cinema::apply(
                &env,
                c,
                &mut b,
                &mut rings,
                lighting["sceneName"].as_str().unwrap_or(""),
            )
        });
        let Builder {
            rig,
            driven,
            toggle_ops,
            ..
        } = b;
        let mut driven_of_node = vec![u32::MAX; env.nodes.len()];
        for (k, r) in rig.transforms.iter().enumerate() {
            if r.instance == 0 {
                driven_of_node[r.node as usize] = k as u32;
            }
        }
        let parents = env.nodes.iter().map(|n| n.parent).collect();
        let scene_rest = env.nodes.iter().map(|n| n.rest).collect();
        let V3Groups {
            fire_events,
            fires,
            colors,
            rot_timelines,
            trans_timelines,
            fx_timelines,
            ..
        } = groups;
        let color_cursors = vec![0; colors.len()];
        let NodeEffects {
            lists,
            smooth,
            smooth_lists,
            moves,
            fx_rt,
            vec4_states,
            tex_ops,
            tp3d,
            tp_preset,
            tp_params,
        } = effects;
        let Enhancement {
            env_tracks,
            env_components,
            geometry,
            cinema_screens,
            chroma_frozen,
            entry_frozen,
        } = enhancement;
        let vec4_defaults = vec4_states.clone();
        let motion =
            tp3d.map(|tp| motion::MotionPresetsRt::new(tp, tp_preset, tp_params, &fx_timelines));
        let mut show = LightShow {
            motion,
            rig,
            scheme,
            clock,
            boost,
            switches,
            chroma: Vec::new(),
            chroma_set: Vec::new(),
            chroma_frozen,
            entry_frozen,
            env_tracks,
            env_components,
            geometry,
            env_objects: enh.as_ref().map_or(Vec::new(), |p| p.objects.clone()),
            env_entry_targets: enh.as_ref().map_or(Vec::new(), |p| p.entry_targets.clone()),
            env_errors: enh.as_ref().map_or(Vec::new(), |p| p.errors.clone()),
            cinema: cinema_applied,
            cinema_screens,
            startup,
            colors,
            color_cursors,
            rot_timelines,
            trans_timelines,
            fx_timelines,
            units,
            driven,
            ring_raw: vec![Vec::new(); rings.len()],
            time_helper: options.time_helper.clone(),
            fire_events,
            fires,
            rings,
            ring_out,
            spins: Vec::new(),
            smooth,
            moves,
            sins: Vec::new(),
            twister,
            clocked,
            lists,
            smooth_lists,
            toggle_ops,
            fx_rt,
            vec4_states,
            vec4_defaults,
            tex_ops,
            dir_rt,
            dir_order: Vec::new(),
            bakes,
            copies,
            driven_of_node,
            parents,
            scene_rest,
            tints,
            tint_active: Vec::new(),
            id_ord: vec![u32::MAX; MAX_LIGHT_ID + 1],
            id_seq: vec![0; MAX_LIGHT_ID + 1],
            smooth_scratch: Vec::new(),
            bake_scratch: Vec::new(),
            spectrum: [0.0; 64],
            spawn_setup,
            lane: None,
            chevrons: None,
            time_scale: options.time_scale,
            freeze_frames: Vec::new(),
            freeze_spins: Vec::new(),
        };
        show.build_activity_timelines(&env);
        show.freeze_frames = options
            .freezes
            .iter()
            .filter_map(|&c| show.clock.frames().iter().copied().find(|&f| f >= c - 1e-4))
            .collect();
        show
    }
}

pub(super) struct BasicLists {
    pub(super) all: HashMap<i32, Vec<BasicEv>>,
    pub(super) plain: HashMap<i32, Vec<BasicEv>>,
    pub(super) empty: Vec<BasicEv>,
}

impl BasicLists {
    pub(super) fn new(map: &Beatmap, timeline: &BpmTimeline) -> BasicLists {
        let (all, plain) = basic_lists(map, timeline);
        BasicLists {
            all,
            plain,
            empty: Vec::new(),
        }
    }

    pub(super) fn all(&self, event_type: i32) -> &Vec<BasicEv> {
        self.all.get(&event_type).unwrap_or(&self.empty)
    }

    pub(super) fn plain(&self, event_type: i32) -> &Vec<BasicEv> {
        self.plain.get(&event_type).unwrap_or(&self.empty)
    }
}

pub(super) struct SetupInputs<'a, 'p> {
    pub(super) env: &'a Env<'p>,
    pub(super) beatmap: &'a Beatmap,
    pub(super) timeline: &'a BpmTimeline,
    pub(super) options: &'a LightOptions,
    pub(super) events: &'a BasicLists,
    pub(super) enhancement: Option<&'a environment::Plan>,
}

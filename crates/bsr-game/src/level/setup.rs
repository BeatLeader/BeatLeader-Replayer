use super::layout::Layout;
use super::options::{ChromaSettings, Modifiers, Mods, Options};
use super::Level;
use crate::heck::noodle::{ChromaObject, NoodleObject};
use crate::heck::Heck;
use crate::replay::ReplayTrack;
use bsr_format::beatmap::{Beatmap, MapVersion};
use bsr_format::bsor::Replay;
use bsr_format::{BpmTimeline, LoadedMap};
use std::sync::Arc;

pub(super) struct Candidate {
    pub(super) level: Level,
    pub(super) broken: usize,
}

/// One object's Noodle / Chroma data (none on a map without the mods).
pub(super) type ObjectData = (Option<NoodleObject>, Option<ChromaObject>);

pub(super) enum Stage {
    /// Heck's parse of the custom events from `next` on.
    Events {
        heck: Heck,
        next: usize,
    },
    /// The objects' data from `next` on, in [`object_source`] order; no Heck without the mods.
    Objects {
        heck: Option<Heck>,
        data: Vec<ObjectData>,
        next: usize,
    },
    Assemble {
        heck: Option<Heck>,
        data: Vec<ObjectData>,
    },
    Done(Level),
    Taken,
}

pub struct LevelSetup {
    pub(super) options: Options,
    pub(super) track: ReplayTrack,
    pub(super) timeline: BpmTimeline,
    pub(super) modifiers: Modifiers,
    pub(super) mirror: bool,
    pub(super) plain: Option<Candidate>,
    pub(super) stage: Stage,
}

pub(super) const ITEM_COST: usize = 64;

pub(super) const ASSEMBLE_COST: usize = 1 << 20;

/// The `i`-th object whose customData the mods read, in the loaders' order
pub(super) fn object_source(
    beatmap: &Beatmap,
    i: usize,
) -> (&Option<bsr_format::json::RawJson>, (bool, bool, bool)) {
    let (n, a, c) = (
        beatmap.notes.len(),
        beatmap.arcs.len(),
        beatmap.chains.len(),
    );
    if i < n {
        (&beatmap.notes[i].custom_data, (true, false, false))
    } else if i < n + a {
        (&beatmap.arcs[i - n].custom_data, (false, false, true))
    } else if i < n + a + c {
        (&beatmap.chains[i - n - a].custom_data, (false, false, true))
    } else {
        (
            &beatmap.obstacles[i - n - a - c].custom_data,
            (false, true, false),
        )
    }
}

impl LevelSetup {
    pub fn new(map: &LoadedMap, replay: &Replay, options: &Options) -> LevelSetup {
        Self::with_track(map, replay, ReplayTrack::new(replay), options)
    }

    pub fn streaming(map: &LoadedMap, replay: &Replay, options: &Options) -> LevelSetup {
        Self::with_track(map, replay, ReplayTrack::streaming(replay), options)
    }

    pub(super) fn with_track(
        map: &LoadedMap,
        replay: &Replay,
        track: ReplayTrack,
        options: &Options,
    ) -> LevelSetup {
        let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
        let modifiers = if options.apply_modifiers {
            Modifiers::parse(&replay.info.modifiers)
        } else {
            Modifiers::default()
        };
        let mirror = options.mirror.unwrap_or(false);
        let stage = Self::first_stage(map, &options.chroma);
        LevelSetup {
            options: options.clone(),
            track,
            timeline,
            modifiers,
            mirror,
            plain: None,
            stage,
        }
    }

    pub(super) fn first_stage(map: &LoadedMap, chroma: &ChromaSettings) -> Stage {
        if Mods::of(map, chroma).heck() {
            Stage::Events {
                heck: Heck::begin(&map.beatmap),
                next: 0,
            }
        } else {
            Stage::Assemble {
                heck: None,
                data: Vec::new(),
            }
        }
    }

    pub fn step(&mut self, map: &LoadedMap, replay: &Replay, budget: usize) -> Option<Level> {
        let beatmap = &map.beatmap;
        let mut spent = 0usize;
        loop {
            match std::mem::replace(&mut self.stage, Stage::Taken) {
                Stage::Events { mut heck, mut next } => {
                    let events = &beatmap.custom_events;
                    let from = next;
                    while next < events.len() && spent < budget {
                        spent = spent.saturating_add(
                            events[next].data.as_ref().map_or(0, |d| d.get().len()) + ITEM_COST,
                        );
                        next += 1;
                    }
                    heck.add_events(&events[from..next], from, &self.timeline);
                    self.stage = if next < events.len() {
                        Stage::Events { heck, next }
                    } else {
                        heck.finish_events();
                        Stage::Objects {
                            heck: Some(heck),
                            data: Vec::new(),
                            next: 0,
                        }
                    };
                }
                Stage::Objects {
                    mut heck,
                    mut data,
                    mut next,
                } => {
                    let walls = if self.modifiers.no_obstacles {
                        0
                    } else {
                        beatmap.obstacles.len()
                    };
                    let total =
                        beatmap.notes.len() + beatmap.arcs.len() + beatmap.chains.len() + walls;
                    let v2 = beatmap.version == MapVersion::V2;
                    data.reserve(total.saturating_sub(data.len()));
                    while next < total && spent < budget {
                        let (raw, (note, obstacle, slider)) = object_source(beatmap, next);
                        spent = spent
                            .saturating_add(raw.as_ref().map_or(0, |d| d.get().len()) + ITEM_COST);
                        data.push(match heck.as_mut() {
                            Some(h) => {
                                let cd = raw
                                    .as_deref()
                                    .and_then(|r| crate::heck::json::object(r.get()))
                                    .unwrap_or_default();
                                let (n, c) = NoodleObject::parse(
                                    &cd,
                                    h,
                                    v2,
                                    self.mirror,
                                    note,
                                    obstacle,
                                    slider,
                                );
                                (Some(n), Some(c))
                            }
                            None => (None, None),
                        });
                        next += 1;
                    }
                    self.stage = if next < total {
                        Stage::Objects { heck, data, next }
                    } else {
                        Stage::Assemble { heck, data }
                    };
                }
                Stage::Assemble { heck, data } => {
                    spent = spent.saturating_add(ASSEMBLE_COST);
                    let layout = Layout::new(
                        map,
                        self.modifiers,
                        self.mirror,
                        self.timeline.clone(),
                        heck,
                        data,
                        &self.options.chroma,
                        self.options.zen,
                    );
                    let candidate =
                        Level::assemble(&Arc::new(layout), map, replay, &self.track, &self.options);
                    self.stage = match (self.options.mirror, self.plain.take()) {
                        (Some(_), _) => Stage::Done(candidate.level),
                        (None, None) => {
                            let total = self.track.events.iter().filter(|e| !e.is_bomb).count();
                            if candidate.broken * 10 > total {
                                self.plain = Some(candidate);
                                self.mirror = true;
                                Self::first_stage(map, &self.options.chroma)
                            } else {
                                Stage::Done(candidate.level)
                            }
                        }
                        (None, Some(plain)) => Stage::Done(if candidate.broken < plain.broken {
                            candidate.level
                        } else {
                            plain.level
                        }),
                    };
                }
                Stage::Done(level) => return Some(level),
                Stage::Taken => panic!("LevelSetup::step after the level was taken"),
            }
            if spent >= budget {
                if let Stage::Done(_) = self.stage {
                    continue;
                }
                return None;
            }
        }
    }
}

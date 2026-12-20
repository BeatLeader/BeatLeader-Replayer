use super::{list, num, quote, to_json, Obj};
use crate::audio::SongLength;
use crate::doc::Difficulty;
use crate::model::*;
use crate::tempo::TempoMap;
use bsr_format::beatmap::{convert, RotationEvent, FX_INT};
use bsr_format::MapVersion;
use bsr_game::level::RotationTable;
use std::collections::HashMap;

/// One v4 data table: identical entries are written once, as the game's editor does.
#[derive(Default)]
struct Table {
    items: Vec<String>,
    index: HashMap<String, usize>,
}

impl Table {
    fn add(&mut self, item: String) -> i32 {
        let next = self.items.len();
        let at = *self.index.entry(item.clone()).or_insert(next);
        if at == next {
            self.items.push(item);
        }
        at as i32
    }

    fn json(&self) -> String {
        format!("[{}]", self.items.join(","))
    }
}

fn index(b: f64, i: i32) -> String {
    Obj::new().float("b", b).int("i", i).end()
}

fn object_index(b: f64, r: i32, i: i32) -> String {
    Obj::new().float("b", b).int("r", r).int("i", i).end()
}

/// The lane rotation each object spawns with (RotationTimeProcessor): v2 rotation steps or v3 rotation events.
fn rotations(diff: &Difficulty) -> RotationTable {
    let events = if diff.source_version == MapVersion::V2 {
        diff.events
            .iter()
            .filter(|e| e.et == 14 || e.et == 15)
            .map(|e| RotationEvent {
                beat: e.b as f32,
                rotation: convert::v2_spawn_rotation(e.i) as f32,
            })
            .collect()
    } else {
        diff.rotations
            .iter()
            .map(|e| RotationEvent {
                beat: e.b as f32,
                rotation: e.r as f32,
            })
            .collect()
    };
    RotationTable::from_events(events)
}

fn filter_v4(f: &Filter) -> String {
    Obj::new()
        .int("f", f.f)
        .int("p", f.p)
        .int("t", f.t)
        .int("r", f.r)
        .int("c", f.c)
        .int("n", f.n)
        .int("s", f.s)
        .float("l", f.l)
        .int("d", f.d)
        .end()
}

pub struct V4Difficulty {
    pub beatmap: String,
    pub lightshow: String,
    pub warnings: Vec<String>,
}

pub fn difficulty_v4(diff: &mut Difficulty) -> V4Difficulty {
    diff.sort_all();
    let mut warnings = Vec::new();
    let table = rotations(diff);
    let r = |b: f64| table.at(b as f32);
    let mut fakes = 0;

    let mut note_data = Table::default();
    let notes = list(diff.notes.iter().filter(|n| !n.fake), |n| {
        let i = note_data.add(
            Obj::new()
                .int("x", n.x)
                .int("y", n.y)
                .int("c", n.c)
                .int("d", n.d)
                .int("a", n.a)
                .opt("customData", n.custom_data.as_ref())
                .end(),
        );
        object_index(n.b, r(n.b), i)
    });
    let mut bomb_data = Table::default();
    let bombs = list(diff.bombs.iter().filter(|n| !n.fake), |n| {
        let i = bomb_data.add(
            Obj::new()
                .int("x", n.x)
                .int("y", n.y)
                .opt("customData", n.custom_data.as_ref())
                .end(),
        );
        object_index(n.b, r(n.b), i)
    });
    let mut wall_data = Table::default();
    let walls = list(diff.walls.iter().filter(|w| !w.fake), |w| {
        let i = wall_data.add(
            Obj::new()
                .float("d", w.d)
                .int("x", w.x)
                .int("y", w.y)
                .int("w", w.w)
                .int("h", w.h)
                .opt("customData", w.custom_data.as_ref())
                .end(),
        );
        object_index(w.b, r(w.b), i)
    });
    let mut chain_data = Table::default();
    let chains = list(diff.chains.iter().filter(|c| !c.fake), |c| {
        let head = note_data.add(
            Obj::new()
                .int("x", c.x)
                .int("y", c.y)
                .int("c", c.c)
                .int("d", c.d)
                .opt("customData", c.custom_data.as_ref())
                .end(),
        );
        let data = chain_data.add(
            Obj::new()
                .int("tx", c.tx)
                .int("ty", c.ty)
                .int("c", c.sc)
                .float("s", c.s)
                .end(),
        );
        Obj::new()
            .float("hb", c.b)
            .int("hr", r(c.b))
            .float("tb", c.tb)
            .int("tr", r(c.tb))
            .int("i", head)
            .int("ci", data)
            .end()
    });
    let mut arc_data = Table::default();
    let arcs = list(diff.arcs.iter().filter(|a| !a.fake), |a| {
        let head = note_data.add(
            Obj::new()
                .int("x", a.x)
                .int("y", a.y)
                .int("c", a.c)
                .int("d", a.d)
                .opt("customData", a.custom_data.as_ref())
                .end(),
        );
        let tail = note_data.add(
            Obj::new()
                .int("x", a.tx)
                .int("y", a.ty)
                .int("c", a.c)
                .int("d", a.tc)
                .end(),
        );
        let data = arc_data.add(
            Obj::new()
                .float("m", a.mu)
                .float("tm", a.tmu)
                .int("a", a.m)
                .end(),
        );
        Obj::new()
            .float("hb", a.b)
            .int("hi", head)
            .int("hr", r(a.b))
            .float("tb", a.tb)
            .int("ti", tail)
            .int("tr", r(a.tb))
            .int("ai", data)
            .end()
    });
    fakes += diff.notes.iter().filter(|n| n.fake).count()
        + diff.bombs.iter().filter(|n| n.fake).count()
        + diff.walls.iter().filter(|n| n.fake).count()
        + diff.chains.iter().filter(|n| n.fake).count()
        + diff.arcs.iter().filter(|n| n.fake).count();
    if fakes > 0 {
        warnings.push(format!(
            "{fakes} fake objects are dropped: v4 maps have none (Noodle Extensions reads them from v3 maps)."
        ));
    }
    let mut njs_data = Table::default();
    let njs = list(&diff.meta.njs_events, |e| {
        let i = njs_data.add(Obj::new().int("p", e.p).int("e", e.e).float("d", e.d).end());
        index(e.b, i)
    });

    let mut custom = Obj::new();
    for (key, value) in &diff.meta.custom_data {
        custom = custom.raw(key, value.get());
    }
    if !diff.meta.custom_events.is_empty() {
        custom = custom.raw("customEvents", list(&diff.meta.custom_events, to_json));
    }
    let custom = custom.end();
    let mut beatmap = Obj::new()
        .raw("version", quote("4.1.0"))
        .raw("colorNotes", notes)
        .raw("bombNotes", bombs)
        .raw("obstacles", walls)
        .raw("chains", chains)
        .raw("arcs", arcs)
        .raw("colorNotesData", note_data.json())
        .raw("bombNotesData", bomb_data.json())
        .raw("obstaclesData", wall_data.json())
        .raw("chainsData", chain_data.json())
        .raw("arcsData", arc_data.json())
        .raw("njsEvents", njs)
        .raw("njsEventData", njs_data.json());
    if custom != "{}" {
        beatmap = beatmap.raw("customData", custom);
    }

    let v2 = diff.source_version == MapVersion::V2;
    let mut event_data = Table::default();
    // Lanes in a fixed order within a beat, so that difficulties with the same lights share one lightshow.
    let mut basic: Vec<_> = diff
        .events
        .iter()
        .filter(|e| !(v2 && (e.et == 14 || e.et == 15)))
        .collect();
    basic.sort_by(|a, b| a.b.total_cmp(&b.b).then(a.et.cmp(&b.et)));
    let events = list(basic, |e| {
        let i = event_data.add(
            Obj::new()
                .int("t", e.et)
                .int("i", e.i)
                .float("f", e.f)
                .opt("customData", e.custom_data.as_ref())
                .end(),
        );
        index(e.b, i)
    });
    let mut boost_data = Table::default();
    let boosts = list(diff.boosts.iter(), |e| {
        let i = boost_data.add(Obj::new().int("b", e.o as i32).end());
        index(e.b, i)
    });

    let mut filters = Table::default();
    let mut color_boxes = Table::default();
    let mut color_events = Table::default();
    let mut rotation_boxes = Table::default();
    let mut rotation_events = Table::default();
    let mut translation_boxes = Table::default();
    let mut translation_events = Table::default();
    let mut fx_boxes = Table::default();
    let mut fx_events = Table::default();
    let mut groups: Vec<(f64, String)> = Vec::new();
    let group = |t: i32, b: f64, g: i32, boxes: String, custom: Option<&Raw>| -> (f64, String) {
        (
            b,
            Obj::new()
                .int("t", t)
                .int("g", g)
                .float("b", b)
                .raw("e", boxes)
                .opt("customData", custom)
                .end(),
        )
    };
    let event_box =
        |f: i32, e: i32, l: String| Obj::new().int("f", f).int("e", e).raw("l", l).end();
    for g in diff.light_colors.iter() {
        let boxes = list(&g.e, |b| {
            let f = filters.add(filter_v4(&b.f));
            let e = color_boxes.add(
                Obj::new()
                    .float("w", b.w)
                    .int("d", b.d)
                    .float("s", b.r)
                    .int("t", b.t)
                    .int("b", b.b)
                    .int("e", b.i)
                    .end(),
            );
            let l = list(&b.e, |x| {
                let i = color_events.add(
                    Obj::new()
                        .int("p", (x.i == 2) as i32)
                        .int("e", x.ease())
                        .int("c", x.c)
                        .float("b", x.s)
                        .int("f", x.f)
                        .float("sb", x.sb)
                        .int("sf", x.sf)
                        .end(),
                );
                index(x.b, i)
            });
            event_box(f, e, l)
        });
        groups.push(group(1, g.b, g.g, boxes, g.custom_data.as_ref()));
    }
    for g in diff.light_rotations.iter() {
        let boxes = list(&g.e, |b| {
            let f = filters.add(filter_v4(&b.f));
            let e = rotation_boxes.add(
                Obj::new()
                    .float("w", b.w)
                    .int("d", b.d)
                    .float("s", b.s)
                    .int("t", b.t)
                    .int("b", b.b)
                    .int("e", b.i)
                    .int("a", b.a)
                    .int("f", b.r)
                    .end(),
            );
            let l = list(&b.l, |x| {
                let i = rotation_events.add(
                    Obj::new()
                        .int("p", x.p)
                        .int("e", x.e)
                        .int("l", x.l)
                        .float("r", x.r)
                        .int("d", x.o)
                        .end(),
                );
                index(x.b, i)
            });
            event_box(f, e, l)
        });
        groups.push(group(2, g.b, g.g, boxes, g.custom_data.as_ref()));
    }
    for g in diff.light_translations.iter() {
        let boxes = list(&g.e, |b| {
            let f = filters.add(filter_v4(&b.f));
            let e = translation_boxes.add(
                Obj::new()
                    .float("w", b.w)
                    .int("d", b.d)
                    .float("s", b.s)
                    .int("t", b.t)
                    .int("b", b.b)
                    .int("e", b.i)
                    .int("a", b.a)
                    .int("f", b.r)
                    .end(),
            );
            let l = list(&b.l, |x| {
                let i = translation_events
                    .add(Obj::new().int("p", x.p).int("e", x.e).float("t", x.t).end());
                index(x.b, i)
            });
            event_box(f, e, l)
        });
        groups.push(group(3, g.b, g.g, boxes, g.custom_data.as_ref()));
    }
    let mut int_fx = 0;
    for g in diff.fx.iter() {
        if g.t == FX_INT {
            int_fx += 1;
            continue;
        }
        let boxes = list(&g.e, |b| {
            let f = filters.add(filter_v4(&b.f));
            let e = fx_boxes.add(
                Obj::new()
                    .float("w", b.w)
                    .int("d", b.d)
                    .float("s", b.s)
                    .int("t", b.t)
                    .int("b", b.b)
                    .int("e", b.i)
                    .end(),
            );
            let l = list(&b.l, |x| {
                let i = fx_events.add(Obj::new().int("p", x.p).int("e", x.i).float("v", x.v).end());
                index(x.b, i)
            });
            event_box(f, e, l)
        });
        groups.push(group(4, g.b, g.g, boxes, g.custom_data.as_ref()));
    }
    if int_fx > 0 {
        warnings.push(format!(
            "{int_fx} integer FX groups are dropped: v4 maps have float FX only."
        ));
    }
    groups.sort_by(|a, b| a.0.total_cmp(&b.0));
    let keywords = list(&diff.meta.keywords, |k| {
        Obj::new()
            .raw("k", quote(&k.k))
            .raw("e", list(&k.e, |e| e.to_string()))
            .end()
    });
    let mut lightshow = Obj::new()
        .raw("version", quote("4.0.0"))
        .raw("waypoints", "[]")
        .raw("waypointsData", "[]")
        .raw("basicEvents", events)
        .raw("basicEventsData", event_data.json())
        .raw("colorBoostEvents", boosts)
        .raw("colorBoostEventsData", boost_data.json())
        .raw("eventBoxGroups", list(groups, |g| g.1))
        .raw("indexFilters", filters.json())
        .raw("lightColorEventBoxes", color_boxes.json())
        .raw("lightColorEvents", color_events.json())
        .raw("lightRotationEventBoxes", rotation_boxes.json())
        .raw("lightRotationEvents", rotation_events.json())
        .raw("lightTranslationEventBoxes", translation_boxes.json())
        .raw("lightTranslationEvents", translation_events.json())
        .raw("fxEventBoxes", fx_boxes.json())
        .raw("floatFxEvents", fx_events.json())
        .raw(
            "basicEventTypesWithKeywords",
            Obj::new().raw("d", keywords).end(),
        );
    if diff.meta.use_normal_events_as_compatible {
        lightshow = lightshow.raw("useNormalEventsAsCompatibleEvents", "true");
    }
    V4Difficulty {
        beatmap: beatmap.end(),
        lightshow: lightshow.end(),
        warnings,
    }
}

/// The audio data file's tempo: one region per tempo, in song samples; the last one ends with the song.
pub fn bpm_data_v4(tempo: &TempoMap, length: SongLength) -> String {
    let rate = length.frequency as f64;
    let sample = |t: f64| (t * rate).round() as i64;
    let song_end = length.samples as f64 / rate;
    let regions = &tempo.regions;
    list(regions.iter().enumerate(), |(k, r)| {
        let (end_beat, end_time) = match regions.get(k + 1) {
            Some(next) => (next.beat, next.time),
            None => {
                let end = if song_end > r.time {
                    song_end
                } else {
                    r.time + 60.0 / r.bpm
                };
                (tempo.beat(end), end)
            }
        };
        Obj::new()
            .raw("si", sample(r.time).to_string())
            .raw("ei", sample(end_time).to_string())
            .raw("sb", num(r.beat))
            .raw("eb", num(end_beat))
            .end()
    })
}

pub fn audio_v4(length: SongLength, checksum: &str, bpm_data: &str, lufs_data: &str) -> String {
    Obj::new()
        .raw("version", quote("4.0.0"))
        .raw("songChecksum", quote(checksum))
        .raw("songSampleCount", length.samples.to_string())
        .raw("songFrequency", length.frequency.to_string())
        .raw("bpmData", bpm_data)
        .raw("lufsData", lufs_data)
        .end()
}

use super::{list, num, quote, split, to_json, unfake, v4_only, Obj};
use crate::doc::Difficulty;
use crate::model::*;

pub fn difficulty_v3(diff: &mut Difficulty) -> String {
    difficulty_v3_with_warnings(diff).0
}

pub fn difficulty_v3_with_warnings(diff: &mut Difficulty) -> (String, Vec<String>) {
    diff.sort_all();
    let warnings = v4_only(diff);
    let (notes, fake_notes) = split(&diff.notes, |n| n.fake);
    let (bombs, fake_bombs) = split(&diff.bombs, |n| n.fake);
    let (walls, fake_walls) = split(&diff.walls, |n| n.fake);
    let (chains, fake_chains) = split(&diff.chains, |n| n.fake);
    let arcs: Vec<Arc> = diff.arcs.iter().cloned().collect();
    let fake_notes = unfake(fake_notes, |n| n.fake = false);
    let fake_bombs = unfake(fake_bombs, |n| n.fake = false);
    let fake_walls = unfake(fake_walls, |n| n.fake = false);
    let fake_chains = unfake(fake_chains, |n| n.fake = false);
    let arcs = unfake(arcs, |n| n.fake = false);

    let mut float_fx: Vec<String> = Vec::new();
    let mut int_fx: Vec<String> = Vec::new();
    let fx_groups = list(diff.fx.iter(), |g| {
        let boxes = list(g.e.iter(), |b| {
            let indices = list(b.l.iter(), |e| {
                let (bucket, body) = if g.t == bsr_format::beatmap::FX_INT {
                    (
                        &mut int_fx,
                        Obj::new()
                            .raw("b", num(e.b))
                            .raw("p", e.p.to_string())
                            .raw("v", (e.v.round() as i64).to_string())
                            .end(),
                    )
                } else {
                    (
                        &mut float_fx,
                        Obj::new()
                            .raw("b", num(e.b))
                            .raw("p", e.p.to_string())
                            .raw("i", e.i.to_string())
                            .raw("v", num(e.v))
                            .end(),
                    )
                };
                bucket.push(body);
                (bucket.len() - 1).to_string()
            });
            Obj::new()
                .raw("f", to_json(&b.f))
                .raw("w", num(b.w))
                .raw("d", b.d.to_string())
                .raw("s", num(b.s))
                .raw("t", b.t.to_string())
                .raw("b", b.b.to_string())
                .raw("i", b.i.to_string())
                .raw("l", indices)
                .end()
        });
        Obj::new()
            .raw("b", num(g.b))
            .raw("g", g.g.to_string())
            .raw("t", g.t.to_string())
            .raw("e", boxes)
            .opt("customData", g.custom_data.as_ref())
            .end()
    });

    let mut custom = Obj::new();
    for (key, value) in &diff.meta.custom_data {
        custom = custom.raw(key, value.get());
    }
    if !diff.meta.custom_events.is_empty() {
        custom = custom.raw("customEvents", list(&diff.meta.custom_events, to_json));
    }
    if !fake_notes.is_empty() {
        custom = custom.raw("fakeColorNotes", list(&fake_notes, to_json));
    }
    if !fake_bombs.is_empty() {
        custom = custom.raw("fakeBombNotes", list(&fake_bombs, to_json));
    }
    if !fake_walls.is_empty() {
        custom = custom.raw("fakeObstacles", list(&fake_walls, to_json));
    }
    if !fake_chains.is_empty() {
        custom = custom.raw("fakeBurstSliders", list(&fake_chains, to_json));
    }
    let custom = custom.end();

    let mut out = Obj::new()
        .raw("version", quote("3.3.0"))
        .raw("bpmEvents", list(diff.bpms.iter(), to_json))
        .raw("rotationEvents", list(diff.rotations.iter(), to_json))
        .raw("colorNotes", list(&notes, to_json))
        .raw("bombNotes", list(&bombs, to_json))
        .raw("obstacles", list(&walls, to_json))
        .raw("sliders", list(&arcs, to_json))
        .raw("burstSliders", list(&chains, to_json))
        .raw("waypoints", "[]")
        .raw("basicBeatmapEvents", list(diff.events.iter(), to_json))
        .raw("colorBoostBeatmapEvents", list(diff.boosts.iter(), to_json))
        .raw(
            "lightColorEventBoxGroups",
            list(diff.light_colors.iter(), |g| {
                let mut g = g.clone();
                g.e.iter_mut()
                    .flat_map(|b| &mut b.e)
                    .for_each(|e| e.e = None);
                to_json(&g)
            }),
        )
        .raw(
            "lightRotationEventBoxGroups",
            list(diff.light_rotations.iter(), to_json),
        )
        .raw(
            "lightTranslationEventBoxGroups",
            list(diff.light_translations.iter(), to_json),
        )
        .raw("vfxEventBoxGroups", fx_groups)
        .raw(
            "_fxEventsCollection",
            Obj::new()
                .raw("_fl", format!("[{}]", float_fx.join(",")))
                .raw("_il", format!("[{}]", int_fx.join(",")))
                .end(),
        )
        .raw(
            "basicEventTypesWithKeywords",
            Obj::new()
                .raw("d", list(&diff.meta.keywords, to_json))
                .end(),
        )
        .raw(
            "useNormalEventsAsCompatibleEvents",
            diff.meta.use_normal_events_as_compatible.to_string(),
        );
    if custom != "{}" {
        out = out.raw("customData", custom);
    }
    (out.end(), warnings)
}

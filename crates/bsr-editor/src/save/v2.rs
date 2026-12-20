use super::{list, num, quote, v4_only, Obj};
use crate::doc::Difficulty;
use crate::info::{InfoDoc, Rgba};
use serde_json::json;

pub fn difficulty_v2(diff: &mut Difficulty) -> (String, Vec<String>) {
    diff.sort_all();
    let mut warnings = v4_only(diff);
    let mut notes: Vec<(f64, String)> = diff
        .notes
        .iter()
        .map(|n| {
            (
                n.b,
                Obj::new()
                    .raw("_time", num(n.b))
                    .raw("_lineIndex", n.x.to_string())
                    .raw("_lineLayer", n.y.to_string())
                    .raw("_type", if n.c == 1 { "1" } else { "0" })
                    .raw("_cutDirection", n.d.to_string())
                    .opt("_customData", n.custom_data.as_ref())
                    .end(),
            )
        })
        .collect();
    notes.extend(diff.bombs.iter().map(|n| {
        (
            n.b,
            Obj::new()
                .raw("_time", num(n.b))
                .raw("_lineIndex", n.x.to_string())
                .raw("_lineLayer", n.y.to_string())
                .raw("_type", "3")
                .raw("_cutDirection", "0")
                .opt("_customData", n.custom_data.as_ref())
                .end(),
        )
    }));
    notes.sort_by(|a, b| a.0.total_cmp(&b.0));
    if !diff.chains.is_empty() {
        warnings.push(format!(
            "{} chains are dropped: v2 maps have no chains.",
            diff.chains.len()
        ));
    }
    if diff.has_gls() {
        warnings.push("Group lighting events are dropped: v2 maps have none.".into());
    }
    let walls = list(diff.walls.iter(), |w| {
        let crouch = w.y >= 2;
        Obj::new()
            .raw("_time", num(w.b))
            .raw("_lineIndex", w.x.to_string())
            .raw("_type", if crouch { "1" } else { "0" })
            .raw("_duration", num(w.d))
            .raw("_width", w.w.to_string())
            .opt("_customData", w.custom_data.as_ref())
            .end()
    });
    if diff
        .walls
        .iter()
        .any(|w| !matches!((w.y, w.h), (0, 5) | (2, 3)))
    {
        warnings
            .push("Walls other than full-height and crouch walls lose their shape in v2.".into());
    }
    let arcs = list(diff.arcs.iter(), |a| {
        Obj::new()
            .raw("_colorType", a.c.to_string())
            .raw("_headTime", num(a.b))
            .raw("_headLineIndex", a.x.to_string())
            .raw("_headLineLayer", a.y.to_string())
            .raw("_headControlPointLengthMultiplier", num(a.mu))
            .raw("_headCutDirection", a.d.to_string())
            .raw("_tailTime", num(a.tb))
            .raw("_tailLineIndex", a.tx.to_string())
            .raw("_tailLineLayer", a.ty.to_string())
            .raw("_tailControlPointLengthMultiplier", num(a.tmu))
            .raw("_tailCutDirection", a.tc.to_string())
            .raw("_sliderMidAnchorMode", a.m.to_string())
            .end()
    });
    let mut events: Vec<(f64, String)> = diff
        .events
        .iter()
        .map(|e| {
            (
                e.b,
                Obj::new()
                    .raw("_time", num(e.b))
                    .raw("_type", e.et.to_string())
                    .raw("_value", e.i.to_string())
                    .raw("_floatValue", num(e.f))
                    .opt("_customData", e.custom_data.as_ref())
                    .end(),
            )
        })
        .collect();
    events.extend(diff.boosts.iter().map(|e| {
        (
            e.b,
            Obj::new()
                .raw("_time", num(e.b))
                .raw("_type", "5")
                .raw("_value", if e.o { "1" } else { "0" })
                .raw("_floatValue", "1")
                .end(),
        )
    }));
    events.extend(diff.bpms.iter().map(|e| {
        (
            e.b,
            Obj::new()
                .raw("_time", num(e.b))
                .raw("_type", "100")
                .raw("_value", "0")
                .raw("_floatValue", num(e.m))
                .end(),
        )
    }));
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut custom = Obj::new();
    for (key, value) in &diff.meta.custom_data {
        custom = custom.raw(key, value.get());
    }
    if !diff.meta.custom_events.is_empty() {
        custom = custom.raw(
            "_customEvents",
            list(&diff.meta.custom_events, |e| {
                Obj::new()
                    .raw("_time", num(e.b))
                    .raw("_type", quote(&e.t))
                    .opt("_data", e.d.as_ref())
                    .end()
            }),
        );
    }
    let custom = custom.end();
    let mut out = Obj::new()
        .raw("_version", quote("2.6.0"))
        .raw("_notes", list(notes, |n| n.1))
        .raw("_sliders", arcs)
        .raw("_obstacles", walls)
        .raw("_events", list(events, |e| e.1))
        .raw("_waypoints", "[]");
    if !diff.meta.keywords.is_empty() {
        out = out.raw(
            "_specialEventsKeywordFilters",
            Obj::new()
                .raw(
                    "_keywords",
                    list(&diff.meta.keywords, |k| {
                        json!({"_keyword": k.k, "_specialEvents": k.e}).to_string()
                    }),
                )
                .end(),
        );
    }
    if custom != "{}" {
        out = out.raw("_customData", custom);
    }
    (out.end(), warnings)
}

fn color(c: &Rgba) -> String {
    Obj::new()
        .raw("r", num(c.r))
        .raw("g", num(c.g))
        .raw("b", num(c.b))
        .raw("a", num(c.a))
        .end()
}

pub fn info_v2(info: &InfoDoc) -> String {
    let schemes = list(&info.color_schemes, |c| {
        let mut scheme = Obj::new()
            .raw("colorSchemeId", quote(&c.name))
            .raw("saberAColor", color(&c.saber_a))
            .raw("saberBColor", color(&c.saber_b))
            .raw("environmentColor0", color(&c.environment0))
            .raw("environmentColor1", color(&c.environment1))
            .raw("obstaclesColor", color(&c.obstacles))
            .raw("environmentColor0Boost", color(&c.environment0_boost))
            .raw("environmentColor1Boost", color(&c.environment1_boost));
        if let Some(w) = &c.environment_w {
            scheme = scheme.raw("environmentColorW", color(w));
        }
        if let Some(w) = &c.environment_w_boost {
            scheme = scheme.raw("environmentColorWBoost", color(w));
        }
        Obj::new()
            .raw("useOverride", c.use_override.to_string())
            .raw("colorScheme", scheme.end())
            .end()
    });
    let sets = list(&info.sets, |set| {
        Obj::new()
            .raw("_beatmapCharacteristicName", quote(&set.characteristic))
            .raw(
                "_difficultyBeatmaps",
                list(&set.difficulties, |d| {
                    let mut o = Obj::new()
                        .raw("_difficulty", quote(&d.difficulty))
                        .raw("_difficultyRank", d.rank.to_string())
                        .raw("_beatmapFilename", quote(&d.filename))
                        .raw("_noteJumpMovementSpeed", num(d.njs))
                        .raw("_noteJumpStartBeatOffset", num(d.offset));
                    if let Some(i) = d.color_scheme {
                        o = o.raw("_beatmapColorSchemeIdx", i.to_string());
                    }
                    if let Some(i) = d.environment {
                        o = o.raw("_environmentNameIdx", i.to_string());
                    }
                    o.opt("_customData", d.custom_data.as_ref()).end()
                }),
            )
            .opt("_customData", set.custom_data.as_ref())
            .end()
    });
    Obj::new()
        .raw("_version", quote("2.1.0"))
        .raw("_songName", quote(&info.song_name))
        .raw("_songSubName", quote(&info.song_sub_name))
        .raw("_songAuthorName", quote(&info.song_author_name))
        .raw("_levelAuthorName", quote(&info.level_author_name))
        .raw("_beatsPerMinute", num(info.bpm))
        .raw("_songTimeOffset", "0")
        .raw("_shuffle", num(info.shuffle))
        .raw("_shufflePeriod", num(info.shuffle_period))
        .raw("_previewStartTime", num(info.preview_start_time))
        .raw("_previewDuration", num(info.preview_duration))
        .raw("_songFilename", quote(&info.song_filename))
        .raw("_coverImageFilename", quote(&info.cover_image_filename))
        .raw("_environmentName", quote(&info.environment_name))
        .raw(
            "_allDirectionsEnvironmentName",
            quote(&info.all_directions_environment_name),
        )
        .raw(
            "_environmentNames",
            list(&info.environment_names, |n| quote(n)),
        )
        .raw("_colorSchemes", schemes)
        .opt("_customData", info.custom_data.as_ref())
        .raw("_difficultyBeatmapSets", sets)
        .end()
}

//! Chroma's player settings ([`bsr_game::ChromaSettings`]); the catalog test is `#[ignore]`

use std::io::Read;
use std::path::Path;

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::level::Mods;
use bsr_game::lights::{LightFrame, LightOptions, LightShow};
use bsr_game::{ChromaSettings, FrameState, Game, GameplayType, Level, Options, ReplayTrack};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

/// FeaturesModule.Condition: a requirement passes
#[test]
fn activation_rule() {
    let off = ChromaSettings::default();
    let no_events = ChromaSettings {
        events_disabled: true,
        ..ChromaSettings::default()
    };
    let cases: [(&[&str], &[&str], bool, bool); 8] = [
        (&[], &[], false, false),
        (&["Chroma"], &[], true, true),
        (&[], &["Chroma"], true, false),
        (&["Noodle Extensions"], &["Chroma"], true, false),
        (&["Chroma Lighting Events"], &[], true, false),
        (&[], &["Chroma Lighting Events"], true, false),
        (&["Chroma"], &["Chroma Lighting Events"], true, true),
        (&["Noodle Extensions"], &[], false, false),
    ];
    for (req, sug, on, on_no_events) in cases {
        assert_eq!(
            Mods::chroma_runs(&s(req), &s(sug), &off),
            on,
            "{req:?} {sug:?}"
        );
        assert_eq!(
            Mods::chroma_runs(&s(req), &s(sug), &no_events),
            on_no_events,
            "{req:?} {sug:?} (Disable Chroma Events)"
        );
    }
}

#[derive(Deserialize, Clone)]
struct CatalogEntry {
    glb: String,
    category: String,
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
    #[serde(rename = "beatleaderScoreId")]
    score_id: u64,
    #[serde(rename = "durationSeconds")]
    duration: f64,
}

fn load(e: &CatalogEntry) -> Option<(LoadedMap, Replay)> {
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))).ok()?;
    let files = MapFiles::from_entries(read_zip(&data).ok()?);
    let map = files.load(&e.characteristic, &e.difficulty).ok()??;
    let replay = bsor::decode(&std::fs::read(&e.replay_file).ok()?).ok()?;
    Some((map, replay))
}

fn pack_bytes(env: &str) -> Option<Vec<u8>> {
    let gz = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../web/envs/{env}.bsenv.gz")),
    )
    .ok()?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

fn frames(game: &mut Game, times: &[f64]) -> Vec<FrameState> {
    times
        .iter()
        .map(|&t| {
            let mut f = FrameState::default();
            game.frame(t, &mut f);
            f
        })
        .collect()
}

fn show_text(
    map: &LoadedMap,
    pack: &bsr_pack::Pack<'_>,
    track: &ReplayTrack,
    chroma: ChromaSettings,
    times: &[f64],
) -> (String, usize, usize) {
    let options = LightOptions {
        time_scale: track.time_scale,
        chroma,
        ..LightOptions::default()
    };
    let mut show = LightShow::new(map, pack, &track.times, &options);
    let mut out = String::new();
    let mut f = LightFrame::default();
    for &t in times {
        show.frame(t, &mut f);
        out.push_str(&format!("{f:?}"));
    }
    out.push_str(&format!("{:?}", show.rig()));
    let (objects, _) = show.env_objects();
    (out, show.rig().geometry.len(), objects.len())
}

/// On every Chroma / Noodle catalog replay: - Disable Chroma Events
#[test]
#[ignore]
fn catalog_settings() {
    let Some(bytes) = std::fs::read(CATALOG).ok() else {
        return;
    };
    let catalog: Vec<CatalogEntry> = serde_json::from_slice(&bytes).expect("catalog.json");
    let no_events = ChromaSettings {
        events_disabled: true,
        ..ChromaSettings::default()
    };
    let no_colors = ChromaSettings {
        note_colors_disabled: true,
        ..ChromaSettings::default()
    };
    let no_env = ChromaSettings {
        environment_disabled: true,
        ..ChromaSettings::default()
    };
    let mut failures: Vec<String> = Vec::new();
    let mut counts = [0usize; 6];
    for e in catalog.iter().filter(|e| e.category != "vanilla") {
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let tag = format!("{} {}-{}", e.score_id, e.glb, e.category);
        let req = map.difficulty.requirements(map.info.format);
        let required = req.iter().any(|x| x == "Chroma");
        let n = 24;
        let times: Vec<f64> = (0..n)
            .map(|k| e.duration * (k as f64 + 0.5) / n as f64)
            .collect();
        let base = Level::new(&map, &replay, &Options::default());
        if !base.mods.chroma {
            continue;
        }
        counts[0] += 1;
        let base_frames = frames(&mut Game::new(base.clone()), &times);

        // ---- Disable Chroma Events
        let ev = Level::new(
            &map,
            &replay,
            &Options {
                chroma: no_events,
                ..Options::default()
            },
        );
        if ev.mods.chroma != required {
            failures.push(format!(
                "{tag}: events off: chroma {} (required {required})",
                ev.mods.chroma
            ));
        }
        let ev_frames = frames(&mut Game::new(ev.clone()), &times);
        if required {
            counts[1] += 1;
            if ev_frames != base_frames {
                failures.push(format!(
                    "{tag}: events off on a difficulty requiring Chroma changed the frames"
                ));
            }
        } else {
            counts[2] += 1;
            if ev.heck.is_some() != ev.mods.noodle {
                failures.push(format!(
                    "{tag}: events off: heck {} with noodle {}",
                    ev.heck.is_some(),
                    ev.mods.noodle
                ));
            }
            for (f, t) in ev_frames.iter().zip(&times) {
                let colored = f.notes.iter().filter(|s| s.chroma_color.is_some()).count()
                    + f.obstacles
                        .iter()
                        .filter(|s| s.chroma_color.is_some())
                        .count()
                    + f.arcs.iter().filter(|s| s.chroma_color.is_some()).count();
                if colored > 0 || f.saber_colors != [None, None] {
                    failures.push(format!("{tag}: events off at {t:.2}: {colored} objects with a Chroma color, sabers {:?}", f.saber_colors));
                }
            }
        }

        let nc = Level::new(
            &map,
            &replay,
            &Options {
                chroma: no_colors,
                ..Options::default()
            },
        );
        let nc_frames = frames(&mut Game::new(nc.clone()), &times);
        for ((f, b), t) in nc_frames.iter().zip(&base_frames).zip(&times) {
            for st in &f.notes {
                let def = &nc.notes[st.note as usize];
                let want = if def.gameplay == GameplayType::Bomb {
                    def.overrides.color()
                } else {
                    None
                };
                if st.chroma_color != want {
                    failures.push(format!("{tag}: note colors off at {t:.2}: note {} ({:?}) color {:?}, want {want:?}", st.note, def.gameplay, st.chroma_color));
                    break;
                }
            }
            if f.saber_colors != [None, None] {
                failures.push(format!(
                    "{tag}: note colors off at {t:.2}: sabers {:?}",
                    f.saber_colors
                ));
            }
            let walls = |x: &FrameState| {
                x.obstacles
                    .iter()
                    .map(|s| s.chroma_color)
                    .collect::<Vec<_>>()
            };
            let arcs = |x: &FrameState| x.arcs.iter().map(|s| s.chroma_color).collect::<Vec<_>>();
            if walls(f) != walls(b) || arcs(f) != arcs(b) {
                failures.push(format!(
                    "{tag}: note colors off at {t:.2}: wall / arc colors changed"
                ));
            }
        }
        if nc_frames != base_frames {
            counts[3] += 1;
        }
        // live: the default game switched to it, and back
        let mut live = Game::new(base.clone());
        live.set_chroma(no_colors);
        if frames(&mut live, &times) != nc_frames {
            failures.push(format!(
                "{tag}: note colors off set live differs from a level set up with it"
            ));
        }
        live.set_chroma(ChromaSettings::default());
        if frames(&mut live, &times) != base_frames {
            failures.push(format!(
                "{tag}: note colors back on live differs from the default"
            ));
        }

        let Some(pb) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&pb).expect("pack");
        let track = ReplayTrack::new(&replay);
        let lt: Vec<f64> = times.iter().step_by(3).copied().collect();
        let (dt, _, dobj) = show_text(&map, &pack, &track, ChromaSettings::default(), &lt);
        let (et, egeo, eobj) = show_text(&map, &pack, &track, no_env, &lt);
        let v2 = map.beatmap.version == bsr_format::beatmap::MapVersion::V2;
        let has = |k: &str| {
            map.beatmap
                .custom_data
                .parse::<serde_json::Value>(k)
                .is_some_and(|v| {
                    v.as_array().is_some_and(|a| !a.is_empty())
                        || v.as_object().is_some_and(|o| !o.is_empty())
                })
        };
        let info_cd: serde_json::Value = map
            .difficulty
            .custom_data
            .as_deref()
            .and_then(|r| serde_json::from_str(r.get()).ok())
            .unwrap_or(serde_json::Value::Null);
        let removal = v2
            && info_cd["_environmentRemoval"]
                .as_array()
                .is_some_and(|a| !a.is_empty());
        let data = has(if v2 { "_environment" } else { "environment" })
            || has(if v2 { "_materials" } else { "materials" })
            || removal;
        if egeo != 0 {
            failures.push(format!("{tag}: environment off: {egeo} geometry objects"));
        }
        if data {
            counts[4] += 1;
            if et == dt {
                println!("{tag}: environment data that changes nothing in the sampled light show");
            }
            if eobj > dobj {
                failures.push(format!(
                    "{tag}: environment off lists more objects ({eobj} > {dobj})"
                ));
            }
        } else {
            counts[5] += 1;
            if et != dt {
                failures.push(format!("{tag}: environment off changed the light show of a difficulty without environment data"));
            }
        }
        println!("{tag}: required {required}, events-off chroma {}, note colors {}, environment data {data}", ev.mods.chroma, if nc_frames != base_frames { "changed" } else { "same" });
    }
    println!(
        "Chroma replays {}: required {} (events off: same frames), suggested / legacy {} (events off: no Chroma), note colors changed {}, environment data {} / none {}",
        counts[0], counts[1], counts[2], counts[3], counts[4], counts[5]
    );
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(30)].join("\n")
    );
}

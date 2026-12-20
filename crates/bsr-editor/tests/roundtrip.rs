use bsr_editor::{Format, Project};
use bsr_format::Beatmap;

mod common;

fn zips() -> Vec<std::path::PathBuf> {
    std::env::var("BSR_EDITOR_ZIPS")
        .map(|v| {
            v.split(';')
                .filter(|s| !s.is_empty())
                .map(Into::into)
                .collect()
        })
        .unwrap_or_default()
}

/// Light groups as the runtime takes them: stably sorted by beat (v4 lightshows keep file order).
fn by_beat<T: Clone>(list: &[T], beat: impl Fn(&T) -> f32) -> Vec<T> {
    let mut out = list.to_vec();
    out.sort_by(|a, b| beat(a).total_cmp(&beat(b)));
    out
}

fn summary(map: &Beatmap) -> String {
    let mut out = String::new();
    for n in &map.notes {
        out += &format!(
            "n{} {} {} {:?} {:?} {} {} {}\n",
            n.beat,
            n.line_index,
            n.line_layer,
            n.kind,
            n.color,
            n.cut_direction,
            n.angle_offset,
            n.fake
        );
    }
    for o in &map.obstacles {
        out += &format!(
            "o{} {} {} {} {} {}\n",
            o.beat, o.duration, o.line_index, o.line_layer, o.width, o.height
        );
    }
    for a in &map.arcs {
        out += &format!(
            "a{:?}\n",
            (
                a.beat,
                a.tail_beat,
                a.line_index,
                a.tail_line_index,
                a.mid_anchor_mode
            )
        );
    }
    for c in &map.chains {
        out += &format!(
            "c{:?}\n",
            (c.beat, c.tail_beat, c.slice_count, c.squish_amount)
        );
    }
    for e in &map.basic_events {
        out += &format!(
            "e{} {} {} {}\n",
            e.beat, e.event_type, e.value, e.float_value
        );
    }
    for e in &map.color_boost_events {
        out += &format!("b{} {}\n", e.beat, e.boost);
    }
    for e in &map.bpm_events {
        out += &format!("m{} {}\n", e.beat, e.bpm);
    }
    out += &format!(
        "{:?}\n",
        by_beat(&map.light_color_event_box_groups, |g| g.beat)
            .iter()
            .map(|g| (
                g.beat,
                g.group_id,
                g.boxes
                    .iter()
                    .map(|b| (
                        b.filter,
                        b.beat_distribution_param,
                        b.beat_distribution_type,
                        b.brightness_distribution_param,
                        b.brightness_distribution_type,
                        b.brightness_distribution_affects_first,
                        b.brightness_distribution_ease,
                        b.events.clone()
                    ))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );
    out += &format!(
        "{:?}\n",
        by_beat(&map.light_rotation_event_box_groups, |g| g.beat)
            .iter()
            .map(|g| (
                g.beat,
                g.group_id,
                g.boxes
                    .iter()
                    .map(|b| (
                        b.filter,
                        b.beat_distribution_param,
                        b.rotation_distribution_param,
                        b.axis,
                        b.flip,
                        b.events.clone()
                    ))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );
    out += &format!(
        "{:?}\n",
        by_beat(&map.light_translation_event_box_groups, |g| g.beat)
            .iter()
            .map(|g| (
                g.beat,
                g.group_id,
                g.boxes
                    .iter()
                    .map(|b| (
                        b.filter,
                        b.beat_distribution_param,
                        b.gap_distribution_param,
                        b.axis,
                        b.flip,
                        b.events.clone()
                    ))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );
    out += &format!(
        "{:?}\n",
        by_beat(&map.fx_event_box_groups, |g| g.beat)
            .iter()
            .map(|g| (
                g.beat,
                g.group_id,
                g.kind,
                g.boxes.iter().map(|b| b.events.clone()).collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );
    out += &format!(
        "{:?} {}\n",
        map.special_event_keywords, map.use_normal_events_as_compatible_events
    );
    out += &format!("{}\n", map.custom_events.len());
    out
}

fn find<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    let name = name.to_ascii_lowercase();
    files
        .iter()
        .find(|(n, _)| n.to_ascii_lowercase().ends_with(&name))
        .map(|(_, b)| b.as_slice())
}

/// The difficulty's beatmap as the game reads it from a map folder: Info.dat names its lightshow and audio data.
fn read(files: &[(String, Vec<u8>)], characteristic: &str, difficulty: &str) -> (Beatmap, f32) {
    let info_file = files
        .iter()
        .find(|(n, _)| {
            let n = n.to_ascii_lowercase();
            n.ends_with("info.dat") && !n.ends_with("bpminfo.dat")
        })
        .unwrap();
    let info = bsr_format::Info::parse(&info_file.1).unwrap();
    let d = info
        .difficulty_sets
        .iter()
        .filter(|s| s.characteristic == characteristic)
        .flat_map(|s| &s.difficulties)
        .find(|x| x.difficulty == difficulty)
        .unwrap();
    let v4 = info.format == bsr_format::info::InfoFormat::V4;
    let lightshow = d
        .lightshow_filename
        .as_deref()
        .filter(|_| v4)
        .and_then(|n| find(files, n));
    let audio = info
        .audio_data_filename
        .as_deref()
        .filter(|_| v4)
        .and_then(|n| find(files, n));
    let map = Beatmap::parse(find(files, &d.beatmap_filename).unwrap(), lightshow, audio).unwrap();
    (map, info.beats_per_minute)
}

/// The page's environment table (default colors for SongCore's).
fn environments() -> std::collections::HashMap<String, bsr_editor::songcore::EnvironmentDefaults> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../site/src/editor/environments.json"
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Every difficulty shows the same note, wall and light colors in the saved v4 map as in the original v2 one with
/// SongCore (a v4 original keeps its Info).
fn same_colors(originals: &[(String, Vec<u8>)], saved: &[(String, Vec<u8>)]) {
    let info = |files: &[(String, Vec<u8>)]| {
        let (_, bytes) = files
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("Info.dat"))
            .unwrap();
        bsr_format::Info::parse(bytes).unwrap()
    };
    let (a, b) = (info(originals), info(saved));
    if a.format != bsr_format::info::InfoFormat::V2 {
        return;
    }
    let environments = environments();
    let (mut compared, mut songcore) = (0, 0);
    for set in &a.difficulty_sets {
        for d in &set.difficulties {
            let Some(e) = b
                .difficulty_sets
                .iter()
                .find(|s| s.characteristic == set.characteristic)
                .and_then(|s| s.difficulties.iter().find(|x| x.difficulty == d.difficulty))
            else {
                continue;
            };
            let name = common::environment(&a, &set.characteristic, d);
            let Some(defaults) = environments.get(&name) else {
                continue;
            };
            compared += 1;
            if bsr_game::lights::scheme::songcore_colors(&a, d).any() {
                songcore += 1;
            }
            let (x, y) = (
                common::shown(&a, d, defaults),
                common::shown(&b, e, defaults),
            );
            for (p, q) in x.0.iter().chain(&x.1).zip(y.0.iter().chain(&y.1)) {
                assert!(
                    common::close(*p, *q),
                    "{} {} colors: v2 {x:?}\nv4 {y:?}",
                    set.characteristic,
                    d.difficulty
                );
            }
        }
    }
    println!("  colors match in {compared} difficulties ({songcore} with SongCore colors)");
}

#[test]
fn saved_maps_read_back_the_same() {
    for path in zips() {
        let bytes = std::fs::read(&path).unwrap();
        let originals: Vec<(String, Vec<u8>)> = bsr_format::zip::read_zip(&bytes)
            .unwrap()
            .into_iter()
            .map(|e| (e.name, e.data))
            .collect();
        for format in [Format::Legacy, Format::V4] {
            let mut project = Project::from_zip(&bytes).unwrap();
            project.environments = environments();
            project.format = format;
            let (files, warnings) = project.export();
            println!(
                "{} {format:?}: {} files, warnings {:?}",
                path.display(),
                files.len(),
                warnings
            );
            for (i, slot) in project.slots.iter().enumerate() {
                let (c, d) = (&slot.characteristic, &slot.difficulty);
                let (mut a, a_bpm) = read(&originals, c, d);
                if format == Format::V4 {
                    // v4 has no fake objects (a save warning says so)
                    a.notes.retain(|x| !x.fake);
                    a.obstacles.retain(|x| !x.fake);
                    a.arcs.retain(|x| !x.fake);
                    a.chains.retain(|x| !x.fake);
                }
                let (mut b, b_bpm) = read(&files, c, d);
                // v4 readers list color notes before bombs
                for m in [&mut a, &mut b] {
                    m.notes.sort_by(|x, y| {
                        x.beat
                            .total_cmp(&y.beat)
                            .then_with(|| format!("{:?}", x.kind).cmp(&format!("{:?}", y.kind)))
                    });
                    // the v4 writer orders a beat's events by lane; a lane's own order stays
                    m.basic_events.sort_by(|x, y| {
                        x.beat
                            .total_cmp(&y.beat)
                            .then(x.event_type.cmp(&y.event_type))
                    });
                }
                assert_eq!(b.version, project.version(i));
                // tempo: v4 keeps it in the audio data file, v2 / v3 in BPM events; compared as times below
                let keep = |s: String| -> String {
                    s.lines()
                        .filter(|l| !l.starts_with('m'))
                        .map(|l| format!("{l}\n"))
                        .collect()
                };
                let (sa, sb) = (keep(summary(&a)), keep(summary(&b)));
                if sa != sb {
                    let line = sa.lines().zip(sb.lines()).position(|(x, y)| x != y);
                    panic!(
                        "{c} {d} {format:?}: differs at line {line:?}: {:?} vs {:?}",
                        line.and_then(|l| sa.lines().nth(l)),
                        line.and_then(|l| sb.lines().nth(l))
                    );
                }
                let ta = bsr_format::timing::BpmTimeline::new(&a, a_bpm);
                let tb = bsr_format::timing::BpmTimeline::new(&b, b_bpm);
                for n in &a.notes {
                    let (x, y) = (ta.beat_to_time(n.beat), tb.beat_to_time(n.beat));
                    assert!(
                        (x - y).abs() < 2e-3,
                        "{c} {d} {format:?}: beat {} at {x} s, saved {y} s",
                        n.beat
                    );
                }
                println!("  {c} {d} identical");
            }
            if format == Format::V4 {
                same_colors(&originals, &files);
            }
            let mut again = Project::from_files(files.clone()).unwrap();
            again.environments = environments();
            assert_eq!(again.format, format);
            let (files2, _) = again.export();
            assert_eq!(files.len(), files2.len());
            for (x, y) in files.iter().zip(&files2) {
                assert_eq!(x.0, y.0);
                assert!(x.1 == y.1, "{} changes on a second save", x.0);
            }
        }
    }
}

#[test]
fn keys_on_real_maps() {
    use bsr_editor::track::{self, KeyContent, KeyWrite, Prop, Transition};
    use bsr_game::lights::v3::track::GroupTrack;
    const COUNT: i32 = 12;
    let palette = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0,
    ];
    let scheme = track::scheme(&palette);
    for path in zips() {
        let bytes = std::fs::read(&path).unwrap();
        let mut project = Project::from_zip(&bytes).unwrap();
        let bpm = project.info.bpm;
        let slot = project.slot();
        let doc = &mut slot.doc;
        let mut groups: Vec<i32> = doc
            .light_colors
            .iter()
            .map(|g| g.g)
            .chain(doc.light_rotations.iter().map(|g| g.g))
            .chain(doc.light_translations.iter().map(|g| g.g))
            .collect();
        groups.sort_unstable();
        groups.dedup();
        let saved =
            Beatmap::parse(bsr_editor::save::difficulty_v3(doc).as_bytes(), None, None).unwrap();
        let last = doc.light_colors.iter().map(|g| g.b).fold(0.0, f64::max);
        // the editor's tracks sample like the game's runtime on the saved file
        for &g in &groups {
            let ours = track::group_track(doc, bpm, g, COUNT);
            let game = GroupTrack::new(&saved, bpm as f32, g, COUNT);
            for i in 0..200 {
                let t = game.time((last * i as f64 / 200.0) as f32);
                for e in 0..COUNT {
                    assert_eq!(
                        ours.color(e, t, &scheme, &mut 0),
                        game.color(e, t, &scheme, &mut 0)
                    );
                    for a in 0..3 {
                        assert_eq!(
                            ours.rotation(a, e, t, &mut 0),
                            game.rotation(a, e, t, &mut 0)
                        );
                        assert_eq!(
                            ours.translation(a, e, t, &mut 0),
                            game.translation(a, e, t, &mut 0)
                        );
                    }
                }
            }
        }
        // a key on one group leaves every other group as it was
        let Some(&g) = groups.first() else {
            continue;
        };
        let others = |doc: &bsr_editor::Difficulty| -> String {
            let mut out = String::new();
            for x in doc.light_colors.iter().filter(|x| x.g != g) {
                out += &serde_json::to_string(x).unwrap();
            }
            for x in doc.light_rotations.iter().filter(|x| x.g != g) {
                out += &serde_json::to_string(x).unwrap();
            }
            out
        };
        let before = others(doc);
        let beat = 3.37;
        let mut e = slot.history.begin(&mut slot.doc, "key");
        track::write_key(
            &mut e,
            g,
            COUNT,
            &KeyWrite {
                prop: Prop::RotationY,
                beat,
                elements: None,
                patch: KeyContent {
                    value: Some(33.0),
                    ..KeyContent::default()
                },
                fill: KeyContent {
                    transition: Some(Transition::Hold),
                    ..KeyContent::default()
                },
                per_element: Vec::new(),
            },
        )
        .unwrap();
        slot.history.commit();
        let doc = &mut slot.doc;
        assert_eq!(before, others(doc));
        let t = track::group_track(doc, bpm, g, COUNT);
        let v = track::values(&t, beat, &scheme);
        assert!(v
            .elements
            .iter()
            .all(|e| (e.rotation[1] - 33.0).abs() < 1e-4));
        assert!(
            Beatmap::parse(bsr_editor::save::difficulty_v3(doc).as_bytes(), None, None).is_ok()
        );
        println!(
            "{}: group {g} keyed, {} groups sampled",
            path.display(),
            groups.len()
        );
    }
}

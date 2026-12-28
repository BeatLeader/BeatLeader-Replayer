use super::editor::{editor_descs, ghost_note};
use super::kinds::EffectLayer;
use super::pipelines::shader_code;
use super::update::paint_instance;
use super::walls::sort_wall_cores;
use super::*;

#[test]
fn wall_core_order() {
    let tie = 1e-5;
    let mut order = vec![
        (0, Vec3::new(2.0, 0.0, 0.0), 5.0),
        (1, Vec3::new(-1.0, 0.0, 0.0), 9.0),
        (2, Vec3::new(1.0, 0.0, 0.0), 5.0 + 0.5e-5),
        (3, Vec3::new(-3.0, 0.0, 0.0), 5.0),
    ];
    sort_wall_cores(&mut order, tie);
    assert_eq!(
        order.iter().map(|o| o.0).collect::<Vec<_>>(),
        vec![1, 3, 2, 0]
    );
    // chains: every core 0.6 tie from the next, 2000 of them, x scrambled, a NaN among them
    let mut chain: Vec<(u32, Vec3, f32)> = (0..2000u32)
        .map(|k| {
            (
                k,
                Vec3::new(((k * 7919) % 2000) as f32, 0.0, 0.0),
                10.0 + k as f32 * 0.6e-5,
            )
        })
        .collect();
    chain[777].2 = f32::NAN;
    sort_wall_cores(&mut chain, tie);
    assert_eq!(chain.len(), 2000);
    let mut seen: Vec<u32> = chain.iter().map(|o| o.0).collect();
    seen.sort();
    assert_eq!(seen, (0..2000).collect::<Vec<_>>());
    let finite: Vec<f32> = chain
        .iter()
        .map(|o| o.2)
        .filter(|d| d.is_finite())
        .collect();
    for w in finite.windows(2) {
        assert!(w[0] >= w[1] - tie, "{} then {}", w[0], w[1]);
    }
}

/// The device validates only when a pipeline is made.
#[test]
fn object_shaders_validate() {
    let game = ALL_KINDS.iter().chain(&CUSTOM_KINDS).map(|&kind| {
        let (src, defines, ..) = pipeline_desc(kind);
        (format!("{kind:?}"), src, defines)
    });
    let editor = editor_descs()
        .into_iter()
        .map(|(kind, (src, defines, ..))| (format!("editor {kind:?}"), src, defines));
    for (name, src, defines) in game.chain(editor) {
        let code = shader_code(src, defines).unwrap();
        let module = naga::front::wgsl::parse_str(&code)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&code)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&code)));
    }
}

#[test]
fn editor_ghost_notes_stand_apart_from_the_level() {
    let colors = ObjectColors::default();
    let world = Mat4::from_translation(Vec3::new(0.3, 1.2, 4.0));
    let scale = Mat4::from_scale(Vec3::splat(1.5));
    let note = EditorGhost::Note {
        world,
        color: bsr_format::beatmap::ColorType::B,
        dot: true,
    };
    let (gameplay, group, inst) = ghost_note(&note, &colors, [0.1; 3], Some(scale)).unwrap();
    assert_eq!((gameplay, group), (GameplayType::Normal, 1));
    assert_eq!(inst.model, (world * scale).to_cols_array_2d());
    let flags = (FLAG_CUBE | FLAG_DECALS) as f32;
    assert_eq!(inst.p[3], [0.55, flags, 0.55, 0.65]);
    let bomb = EditorGhost::Bomb { world };
    let (gameplay, group, inst) = ghost_note(&bomb, &colors, [0.1, 0.2, 0.3], None).unwrap();
    assert_eq!((gameplay, group), (GameplayType::Bomb, 5));
    assert_eq!(inst.p[0], linear([0.1, 0.2, 0.3, 1.0]));
    assert_eq!(inst.model, world.to_cols_array_2d());
    let wall = EditorGhost::Wall {
        world,
        width: 0.6,
        height: 1.0,
        length: 2.0,
    };
    assert!(ghost_note(&wall, &colors, [0.1; 3], None).is_none());
    let mut editor = EditorObjects::default();
    assert_eq!(editor.passed_before(3.0), None);
    editor.transparent_passed_notes = true;
    assert!(editor.passed_before(3.0).is_some_and(|t| t < 3.0));
}

#[test]
fn object_shaders_read_only_their_frame_bindings() {
    let (objects, grab) = ObjectRenderer::layout_entries();
    let (instances, reflection) = ObjectRenderer::track_mirror_layout_entries();
    let material = crate::renderer::material_entries();
    let mut sources: Vec<(String, String)> = ALL_KINDS
        .iter()
        .chain(&CUSTOM_KINDS)
        .map(|&kind| {
            let (src, defines, ..) = pipeline_desc(kind);
            (format!("{kind:?}"), shader_code(src, defines).unwrap())
        })
        .collect();
    for (name, own, defs) in [
        (
            "classic_note",
            include_str!("../shaders/objects/classic_note.wgsl"),
            &[][..],
        ),
        (
            "classic_note debris",
            include_str!("../shaders/objects/classic_note.wgsl"),
            &["NOTE_DEBRIS"][..],
        ),
        (
            "classic_wall",
            include_str!("../shaders/objects/classic_wall.wgsl"),
            &[][..],
        ),
    ] {
        sources.push((name.to_string(), shader_code(own, defs).unwrap()));
    }
    for (kind, (src, defines, ..)) in editor_descs() {
        sources.push((
            format!("editor {kind:?}"),
            shader_code(src, defines).unwrap(),
        ));
    }
    let mut most_varyings = 0;
    for (name, code) in sources {
        let groups: [&[wgpu::BindGroupLayoutEntry]; 3] = if name.starts_with("CustomMirror") {
            [&instances, &material, &reflection]
        } else {
            [&objects, &grab, &[]]
        };
        for (stage, entry, locs, builtins) in crate::limits::inter_stage(&code) {
            assert!(
                locs + builtins <= wgpu::Limits::default().max_inter_stage_shader_variables,
                "{name} {entry} ({stage:?}): {locs} locations + {builtins} built-ins"
            );
            most_varyings = most_varyings.max(locs + builtins);
        }
        for (_, entry, used) in crate::limits::used_bindings(&code) {
            for (group, binding) in used {
                let ok = match group {
                    0 => FRAME_OBJECTS & (1 << binding) != 0,
                    1..=3 => groups[group as usize - 1]
                        .iter()
                        .any(|e| e.binding == binding),
                    _ => false,
                };
                assert!(
                    ok,
                    "{name} {entry} reads group {group} binding {binding}, not in its layout"
                );
            }
        }
    }
    println!("objects: most inter-stage variables {most_varyings}");
}

#[test]
fn paint_slots() {
    let mut paint = crate::viewer::HighlightPaint {
        count: 2,
        ..Default::default()
    };
    paint.stops[0] = [1.0, 0.5, 0.0];
    paint.stops[1] = [0.0, 0.0, 1.0];
    let slot = paint_instance(&paint);
    assert_eq!(slot.p[0], [1.0, 0.5, 0.0, 1.0]);
    assert_eq!(slot.p[1], [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(slot.p[2], [0.0; 4]);
    assert_eq!(slot.p[8][0], 2.0);
    paint.count = 12;
    assert_eq!(
        paint_instance(&paint).p[8][0],
        crate::viewer::MAX_STOPS as f32
    );
}

/// A v3 level at 120 BPM, every object at beat 8: an A arrow, a B dot, an A chain (head and
/// three links to beat 8.5) and a bomb; the stand-in replay cuts every note perfectly, or misses
/// them all (`pass_through`).
fn preview_level(pass_through: bool) -> (bsr_game::Level, Vec<bsr_format::bsor::NoteEvent>) {
    let beatmap = r#"{"version":"3.3.0",
        "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1},{"b":8,"x":2,"y":0,"c":1,"d":8},{"b":8,"x":3,"y":2,"c":0,"d":1}],
        "bombNotes":[{"b":8,"x":0,"y":0}],"obstacles":[],"sliders":[],
        "burstSliders":[{"b":8,"x":3,"y":2,"c":0,"d":1,"tb":8.5,"tx":3,"ty":0,"sc":4,"s":1}],
        "basicBeatmapEvents":[]}"#;
    let info = r#"{"_version":"2.0.0","_songName":"t","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
        "_noteJumpStartBeatOffset":0}]}]}"#;
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let files = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", info),
        entry("Expert.dat", beatmap),
    ]);
    let map = files.load("Standard", "Expert").unwrap().unwrap();
    let mut replay = bsr_game::replay::preview::replay(&map, "Standard");
    let mut level = bsr_game::Level::new(
        &map,
        &replay,
        &bsr_game::Options {
            preview: true,
            ..Default::default()
        },
    );
    replay.notes = bsr_game::replay::preview::cut_events(&level, pass_through);
    level.rematch(&replay);
    (level, replay.notes)
}

fn first(level: &bsr_game::Level, gameplay: GameplayType) -> u32 {
    level
        .notes
        .iter()
        .position(|n| n.gameplay == gameplay)
        .unwrap() as u32
}

#[test]
fn ext_note_dissolve_is_the_draws() {
    let (level, _) = preview_level(false);
    let colors = ObjectColors::default();
    let state = |note: u32, dissolve: f32| {
        let def = &level.notes[note as usize];
        bsr_game::NoteState {
            note,
            gameplay: def.gameplay,
            color: def.color,
            cut_direction: def.cut_direction,
            visible: true,
            dissolve,
            arrow_alpha: 0.75,
            ..Default::default()
        }
    };
    for fixed in [None, Some(0.3)] {
        for gameplay in [
            GameplayType::Normal,
            GameplayType::BurstSliderHead,
            GameplayType::BurstSliderElement,
            GameplayType::Bomb,
        ] {
            let n = state(first(&level, gameplay), 0.25);
            let offsets = CutoutOffsets::Random(fixed);
            let (cube, arrow) = note_cutouts(&n, offsets);
            assert_eq!(cube, {
                let mut c = cutout_offset(n.note * 4, fixed);
                c[3] = 0.75;
                c
            });
            let e = ext_note(
                &level,
                &n,
                &colors,
                [BOMB_SIMPLE_COLOR; 3],
                None,
                offsets,
                0,
            );
            assert_eq!(
                (e.body_cutout, e.body_noise),
                (0.75, [cube[0], cube[1], cube[2]]),
                "{gameplay:?}"
            );
            if matches!(
                gameplay,
                GameplayType::BurstSliderElement | GameplayType::Bomb
            ) {
                assert_eq!(
                    (e.arrow_cutout, e.arrow_noise),
                    (0.0, [0.0; 3]),
                    "{gameplay:?}"
                );
            } else {
                assert_eq!(arrow, {
                    let mut a = cutout_offset(n.note * 4 + 1, fixed);
                    a[3] = 0.25;
                    a
                });
                assert_eq!(
                    (e.arrow_cutout, e.arrow_noise),
                    (0.25, [arrow[0], arrow[1], arrow[2]]),
                    "{gameplay:?}"
                );
            }
        }
    }
    // Noodle's elastic easings overshoot: the module clamps
    let n = state(first(&level, GameplayType::Normal), 1.5);
    let random = CutoutOffsets::Random(None);
    assert_eq!(
        ext_note(&level, &n, &colors, [BOMB_SIMPLE_COLOR; 3], None, random, 0).body_cutout,
        -0.5
    );
    let e = ext_note(
        &level,
        &n,
        &colors,
        [BOMB_SIMPLE_COLOR; 3],
        None,
        CutoutOffsets::Random(Some(0.3)),
        0,
    );
    assert_eq!(e.body_noise, e.arrow_noise);
    let k = Mat4::from_scale(Vec3::splat(1.5));
    let scaled = ext_note(
        &level,
        &n,
        &colors,
        [BOMB_SIMPLE_COLOR; 3],
        Some(k),
        random,
        0,
    );
    assert_eq!(&scaled.world[..3], &(n.world * k).x_axis.to_array()[..3]);
}

#[test]
fn ext_notes_of_hidden_kinds_are_hidden() {
    use bsr_ext::note_flag::HIDDEN;
    let (level, _) = preview_level(false);
    let colors = ObjectColors::default();
    for gameplay in [
        GameplayType::Normal,
        GameplayType::BurstSliderHead,
        GameplayType::BurstSliderElement,
        GameplayType::Bomb,
    ] {
        let note = first(&level, gameplay);
        let def = &level.notes[note as usize];
        let n = bsr_game::NoteState {
            note,
            gameplay,
            color: def.color,
            cut_direction: def.cut_direction,
            visible: true,
            ..Default::default()
        };
        let flags = |hidden_kinds: u32| {
            ext_note(
                &level,
                &n,
                &colors,
                [BOMB_SIMPLE_COLOR; 3],
                None,
                CutoutOffsets::Random(None),
                hidden_kinds,
            )
            .flags
                & HIDDEN
        };
        let own = hidden::note_bit(gameplay);
        assert_eq!(flags(0), 0, "{gameplay:?}");
        assert_eq!(flags(own), HIDDEN, "{gameplay:?}");
        assert_eq!(flags(!own & 0x1ff), 0, "{gameplay:?}");
        let out_of_view = bsr_game::NoteState {
            visible: false,
            ..n
        };
        assert_eq!(
            ext_note(
                &level,
                &out_of_view,
                &colors,
                [BOMB_SIMPLE_COLOR; 3],
                None,
                CutoutOffsets::Random(None),
                0
            )
            .flags
                & HIDDEN,
            HIDDEN
        );
    }
}

#[test]
fn ext_debris_rows_are_the_drawn_halves() {
    use bsr_ext::{note_flag, note_kind};
    let (level, events) = preview_level(false);
    let spawner = NoteDebrisSpawner::new(&level, &events, None);
    let colors = ObjectColors::default();
    let mut states = Vec::new();
    spawner.frame(4.3, &mut states);
    let kinds = |s: &[DebrisState], g: GameplayType| s.iter().filter(|s| s.gameplay == g).count();
    assert_eq!(
        (
            kinds(&states, GameplayType::Normal),
            kinds(&states, GameplayType::BurstSliderHead),
            kinds(&states, GameplayType::BurstSliderElement)
        ),
        (4, 2, 6)
    );
    let rows = ext_debris_rows(&level, &states, &colors, None, 0);
    assert_eq!(rows.len(), states.len());
    let mut ids: Vec<u32> = rows.iter().map(|r| r.note.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), rows.len());
    let last_link = level.chains[0].links.last().copied().unwrap();
    for (s, r) in states.iter().zip(&rows) {
        let def = &level.notes[s.note as usize];
        let n = &r.note;
        assert_eq!(n.id, s.note * 2 + u32::from(s.half));
        let kind = match s.gameplay {
            GameplayType::Normal => note_kind::NOTE,
            GameplayType::BurstSliderHead => note_kind::CHAIN_HEAD,
            _ => note_kind::CHAIN_LINK,
        };
        assert_eq!(
            (n.kind, n.color),
            (
                kind,
                u8::from(def.color == bsr_format::beatmap::ColorType::B)
            )
        );
        assert_eq!(
            n.flags & note_flag::DOT != 0,
            bsr_game::objects::notes::drawn_cut_direction(&level, def) == 8
        );
        assert_eq!(n.flags & note_flag::LAST_LINK != 0, s.note == last_link);
        assert_eq!(n.flags & (note_flag::FAKE | note_flag::HIDDEN), 0);
        assert_eq!(
            (n.lane, n.row, n.hit_time),
            (def.line_index, def.line_layer, def.time)
        );
        let w = s.world;
        assert_eq!(&n.world[9..], &w.w_axis.to_array()[..3]);
        assert_eq!(&n.world[..3], &w.x_axis.to_array()[..3]);
        assert_eq!(n.rgba, linear(colors.for_type(s.color as i32)));
        assert_eq!((n.body_cutout, n.arrow_cutout), (s.cutout, s.cutout));
        assert_eq!(
            (n.body_noise, n.arrow_noise),
            (s.cutout_offset.to_array(), s.cutout_offset.to_array())
        );
        assert_eq!(r.cut_plane, s.cut_plane.to_array());
    }
    assert!(
        rows.iter().any(|r| r.note.flags & note_flag::DOT != 0)
            && rows
                .iter()
                .any(|r| r.note.flags & note_flag::LAST_LINK != 0)
    );
    let k = Mat4::from_scale(Vec3::splat(1.5));
    let scaled = ext_debris_rows(&level, &states, &colors, Some(k), 0);
    let w = states[0].world * k;
    assert_eq!(&scaled[0].note.world[..3], &w.x_axis.to_array()[..3]);
    assert_eq!(scaled[0].cut_plane, rows[0].cut_plane);
    let mut later = Vec::new();
    spawner.frame(4.35, &mut later);
    let later_ids: Vec<u32> = ext_debris_rows(&level, &later, &colors, None, 0)
        .iter()
        .map(|r| r.note.id)
        .collect();
    assert_eq!(
        later_ids,
        rows.iter().map(|r| r.note.id).collect::<Vec<_>>()
    );
    spawner.frame(5.9, &mut later);
    spawner.frame(4.3, &mut later);
    assert_eq!(ext_debris_rows(&level, &later, &colors, None, 0), rows);
    // a hidden kind's halves stay, HIDDEN: their hosts live on
    let hidden_of = |kinds: u32| -> Vec<u8> {
        ext_debris_rows(&level, &states, &colors, None, kinds)
            .iter()
            .filter(|r| r.note.flags & note_flag::HIDDEN != 0)
            .map(|r| r.note.kind)
            .collect()
    };
    assert_eq!(hidden_of(hidden::NOTES), vec![note_kind::NOTE; 4]);
    let chains = hidden_of(hidden::CHAINS);
    assert_eq!(chains.len(), 8);
    assert!(chains.iter().all(|&k| k != note_kind::NOTE));
    let notes_hidden = ext_debris_rows(&level, &states, &colors, None, hidden::NOTES);
    assert_eq!(notes_hidden.len(), rows.len());
    for (a, b) in notes_hidden.iter().zip(&rows) {
        assert_eq!(a.note.flags & !note_flag::HIDDEN, b.note.flags);
        assert_eq!((a.note.id, a.note.world), (b.note.id, b.note.world));
    }
}

#[test]
fn ext_debris_hide_bits() {
    use bsr_ext::vanilla_debris as v;
    use bsr_format::beatmap::ColorType;
    let half = |gameplay, color| DebrisState {
        note: 0,
        half: 0,
        gameplay,
        color,
        chroma_color: None,
        position: Vec3::ZERO,
        world: Mat4::IDENTITY,
        cut_plane: Vec4::ZERO,
        cutout: 0.0,
        cutout_offset: Vec3::ZERO,
        cut_point: Vec3::ZERO,
        cut_normal: Vec3::ZERO,
    };
    let hide = bsr_ext::HideVanilla {
        debris: [v::NOTE, v::CHAIN_HEAD | v::CHAIN_LINK],
        ..Default::default()
    };
    let hidden = |g, c| ext_hides_debris(&hide, &half(g, c));
    assert!(hidden(GameplayType::Normal, ColorType::A));
    assert!(
        !hidden(GameplayType::BurstSliderHead, ColorType::A)
            && !hidden(GameplayType::BurstSliderElement, ColorType::A)
    );
    assert!(!hidden(GameplayType::Normal, ColorType::B));
    assert!(
        hidden(GameplayType::BurstSliderHead, ColorType::B)
            && hidden(GameplayType::BurstSliderElement, ColorType::B)
    );
    assert!(!hidden(GameplayType::Normal, ColorType::None));
    let notes = bsr_ext::HideVanilla {
        notes: [u16::MAX; 2],
        bomb: true,
        ..Default::default()
    };
    assert!(!ext_hides_debris(
        &notes,
        &half(GameplayType::Normal, ColorType::A)
    ));
}

#[test]
fn vanilla_effects_follow_the_modules_layers() {
    use bsr_ext::{layer, vanilla_effect as fx};
    let everything = 0x7fff_ffffu32;
    let (hmd, desktop) = (layer::hmd(everything), layer::desktop(everything));
    let sparks = [Kind::NoteSparkles, Kind::BombSparkles];
    // the game's own layers (16, 0): every main view, a prefab camera by layer; never a mirror,
    // whatever the layer
    let own = bsr_ext::HideVanilla::default();
    for kind in sparks {
        let e = effect_layer(&own, kind);
        assert_eq!(e, EffectLayer::Own);
        assert!(drawn_in(kind, e, u32::MAX, hmd) && drawn_in(kind, e, u32::MAX, desktop));
        assert!(!mirrored(kind));
    }
    assert!(drawn_in(Kind::NoteSparkles, EffectLayer::Own, 1 << 16, hmd));
    assert!(!drawn_in(Kind::NoteSparkles, EffectLayer::Own, 1, hmd));
    assert!(drawn_in(Kind::BombSparkles, EffectLayer::Own, 1, hmd));
    // Hide: no view, the other effect untouched
    let hidden = bsr_ext::HideVanilla {
        effects: fx::CUT_SPARKS,
        ..own
    };
    let e = effect_layer(&hidden, Kind::NoteSparkles);
    assert_eq!(e, EffectLayer::Hidden);
    assert!(!drawn_in(Kind::NoteSparkles, e, u32::MAX, hmd));
    assert!(!drawn_in(Kind::NoteSparkles, e, u32::MAX, desktop));
    assert_eq!(effect_layer(&hidden, Kind::BombSparkles), EffectLayer::Own);
    // Custom, the headset and reflected (24): the head camera, a prefab camera with 24
    let mut moved = own;
    moved.effect_layers[fx::index(fx::BOMB_EXPLOSION)] = Some(layer::HMD_ONLY_AND_REFLECTED);
    let e = effect_layer(&moved, Kind::BombSparkles);
    assert_eq!(e, EffectLayer::Moved(24));
    assert!(drawn_in(Kind::BombSparkles, e, u32::MAX, hmd));
    assert!(!drawn_in(Kind::BombSparkles, e, u32::MAX, desktop));
    assert!(drawn_in(Kind::BombSparkles, e, 1 << 24, desktop));
    assert!(!drawn_in(Kind::BombSparkles, e, 1, hmd));
    assert_eq!(effect_layer(&moved, Kind::NoteSparkles), EffectLayer::Own);
    // Custom, both eyes without reflections (21)
    moved.effect_layers[fx::index(fx::CUT_SPARKS)] = Some(layer::ALWAYS_VISIBLE);
    let e = effect_layer(&moved, Kind::NoteSparkles);
    assert!(drawn_in(Kind::NoteSparkles, e, u32::MAX, hmd));
    assert!(drawn_in(Kind::NoteSparkles, e, u32::MAX, desktop));
    // the effects the viewer doesn't draw leave every kind alone
    let others = bsr_ext::HideVanilla {
        effects: !(fx::CUT_SPARKS | fx::BOMB_EXPLOSION),
        effect_layers: [Some(layer::HMD_ONLY); fx::COUNT],
        ..own
    };
    assert!(ALL_KINDS
        .iter()
        .filter(|&&k| !sparks.contains(&k))
        .all(|&k| effect_layer(&others, k) == EffectLayer::Own));
}

#[test]
fn passed_notes_leave_the_level_draws() {
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (level, _) = preview_level(true);
    let notes = level.notes.len();
    let mut game = bsr_game::Game::new(level);
    game.set_view(bsr_game::replay::view::ViewOptions {
        no_note_look: true,
        ..Default::default()
    });
    let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    let track = bsr_game::editor::TrackLayout {
        beat_length: 1.0,
        ahead: 8.0,
        behind: 4.0,
    };
    let note_kinds = |draws: &[DrawCmd]| {
        draws
            .iter()
            .filter(|d| {
                matches!(
                    d.kind,
                    Kind::NoteCube
                        | Kind::NoteCubeLW
                        | Kind::Bomb
                        | Kind::BombLW
                        | Kind::Arrow
                        | Kind::ArrowLW
                )
            })
            .map(|d| d.instances.len())
            .sum::<usize>()
    };
    for layout in [None, Some(track)] {
        game.set_editor_track(layout);
        let mut frame = bsr_game::FrameState::default();
        for (time, on, passed) in [(4.3, false, false), (4.3, true, true), (3.9, true, false)] {
            game.frame(time, &mut frame);
            assert_eq!(frame.notes.len(), notes, "{layout:?} at {time}");
            r.objects.editor.transparent_passed_notes = on;
            r.objects
                .update(&gpu.device, &gpu.queue, game.level(), &frame);
            let (level_draws, passed_draws) = (
                note_kinds(&r.objects.draws),
                note_kinds(&r.objects.passed_draws),
            );
            assert_eq!(
                (level_draws == 0, passed_draws == 0),
                (passed, !passed),
                "{layout:?} at {time}, transparent {on}"
            );
        }
    }
}

#[test]
fn bloom_off_arrows_shrink_into_their_note() {
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (level, _) = preview_level(false);
    let mut game = bsr_game::Game::new(level);
    let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut frame = bsr_game::FrameState::default();
    game.frame(3.5, &mut frame);
    for post in [true, false] {
        r.set_post_process(post);
        r.objects
            .update(&gpu.device, &gpu.queue, game.level(), &frame);
        let arrows: Vec<[f32; 4]> = r
            .objects
            .draws
            .iter()
            .filter(|d| matches!(d.kind, Kind::Arrow | Kind::ArrowLW))
            .flat_map(|d| d.instances.clone())
            .map(|i| r.objects.instances[i as usize].p[2])
            .collect();
        assert!(!arrows.is_empty(), "post {post}");
        for a in arrows {
            let offset = Vec3::new(a[0], a[1], a[2]);
            if post {
                assert!((offset.length() - 10.0).abs() < 1e-3, "{offset}");
            } else {
                assert_eq!(offset, Vec3::new(0.0, 0.108, -0.2535));
            }
        }
    }
}

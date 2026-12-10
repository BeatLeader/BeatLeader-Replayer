use super::*;

#[test]
fn messages_round_trip() {
    let frame = FrameInput {
        index: 7,
        clock: 12.5,
        song_time: 3.25,
        dt: 1.0 / 90.0,
        target_fps: 144,
        seek: true,
        redraw: true,
        hands: [
            Hand {
                pose: Pose {
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.5, 0.0, 0.866],
                },
                color: [1.0, 0.0, 0.0, 1.0],
                visible: true,
                closest_note_time: 3.5,
            },
            Hand::default(),
        ],
        head: Pose::default(),
        game: GameState {
            combo: 12,
            multiplier: 4,
            energy: 0.75,
            misses: 1,
            relative_score: 0.9,
        },
        events: vec![NoteEvent {
            kind: NoteEventKind::Good,
            hand: 1,
            song_time: 3.2,
            scored: true,
            before: 70,
            after: 30,
            accuracy: 14,
            total: 114,
            center_distance: 0.05,
        }],
        views: vec![View {
            kind: ViewKind::Mirror,
            index: 0,
            view: [[1.0, 0.0, 0.0, 0.0]; 4],
            view_proj: [[0.0; 4]; 4],
            position: [0.0, 1.7, 0.0],
            size: [1920, 1080],
            layers: layer::mirror(1 << layer::SABER, layer::hmd(0x7fff_ffff)),
            eye: Eye::Hmd,
        }],
        history: vec![
            [
                Pose {
                    position: [0.5, 1.0, 0.25],
                    rotation: [0.0, 0.0, 0.0, 1.0]
                },
                Pose::default()
            ];
            2
        ],
        main_effect: true,
        light_layers: [
            [0.5, 0.25, 0.0, 0.0],
            [0.0; 4],
            [1.0, 1.0, 1.0, 0.0],
            [0.1, 0.2, 0.3, 0.0],
        ],
        notes: vec![
            NoteInstance {
                id: 12,
                kind: note_kind::CHAIN_LINK,
                color: 1,
                flags: note_flag::LAST_LINK | note_flag::HIDDEN,
                lane: 2,
                row: -1,
                hit_time: 3.5,
                cut_angle: 270.0,
                world: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.25, 1.0, 9.0],
                rgba: [0.75, 0.0, 0.1, 1.0],
                body_cutout: 0.25,
                body_noise: [1.0, -2.0, 3.0],
                arrow_cutout: 0.0,
                arrow_noise: [0.0; 3],
            },
            NoteInstance {
                id: 13,
                kind: note_kind::BOMB,
                color: 0,
                flags: 0,
                lane: 0,
                row: 0,
                hit_time: 4.0,
                cut_angle: 90.0,
                world: [0.0; 12],
                rgba: [0.0; 4],
                body_cutout: -0.5,
                body_noise: [0.0; 3],
                arrow_cutout: 1.0,
                arrow_noise: [4.0, 5.0, -6.0],
            },
        ],
        debris: vec![DebrisInstance {
            note: NoteInstance {
                id: 25,
                kind: note_kind::NOTE,
                color: 0,
                flags: note_flag::DOT,
                lane: 1,
                row: 2,
                hit_time: 3.0,
                cut_angle: 180.0,
                world: [0.5; 12],
                rgba: [0.1, 0.2, 0.3, 1.0],
                body_cutout: 0.4,
                body_noise: [0.1, 0.2, 0.3],
                arrow_cutout: 0.4,
                arrow_noise: [0.1, 0.2, 0.3],
            },
            cut_plane: [0.0, 0.6, 0.8, -0.05],
        }],
        ready_through: 5,
    };
    let blob = [1u8, 2, 3];
    let settings = GroupSettings {
        color: ColorSettings {
            ty: 2,
            hue: -0.25,
            saturation: 0.5,
            value: 2.0,
            hue_shift_per_second: 0.1,
            fake_glow_multiplier: 3.0,
            color_source: 3,
        },
        tweaks: Tweaks {
            scale: 1.5,
            thickness: 2.0,
            blur: 0.0,
            trail_length: 0.5,
            trail_width: 10.0,
            particles_count: 0.25,
            distortion: 1.0,
        },
        ignore_smoothing: true,
        visibility: Visibility {
            mode: 1,
            hmd: false,
            layer_override: Some(layer::DESKTOP_ONLY_AND_REFLECTED),
            in_fpfc: false,
            ..Visibility::EVERYTHING
        },
    };
    let slot = Slot {
        category: category::SABERS,
        hand: 1,
        index: 3,
    };
    let messages = [
        Message::Hello { version: VERSION },
        Message::Asset {
            key: 41,
            name: "a.reesaber",
            data: &[9, 8, 7],
        },
        Message::DropAsset { key: 41 },
        Message::Replay(ReplayInfo {
            blobs: vec![Blob {
                key: "reesabers:drivers-replay",
                data: &blob,
            }],
            bpm: vec![[0.0, 120.0]],
            note_jump_duration: 0.5,
            song_duration: 180.0,
            last_note_time: 175.25,
            modifiers: "DA,FS",
            scheme: [[0.78, 0.08, 0.08, 1.0], [0.16, 0.56, 0.82, 1.0]],
            fpfc: true,
        }),
        Message::Frame(frame),
        Message::Equip {
            slot,
            asset: 41,
            settings,
        },
        Message::Equip {
            slot: Slot {
                category: category::NOTES,
                hand: 0,
                index: 0,
            },
            asset: 7,
            settings: GroupSettings::notes_color(),
        },
        Message::Settings {
            slot,
            settings: GroupSettings::default(),
        },
        Message::Unequip { slot },
        Message::Preferences(Preferences::default()),
        Message::Preferences({
            let mut p = Preferences::default();
            p.effects[vanilla_effect::index(vanilla_effect::CUT_SPARKS)].mode = vanilla_mode::HIDE;
            p.effects[vanilla_effect::index(vanilla_effect::BURN_MARKS)] = VanillaSetting {
                mode: vanilla_mode::CUSTOM,
                visibility: Visibility {
                    mode: 1,
                    layer_override: Some(layer::HMD_ONLY),
                    ..Visibility::NOTHING
                },
            };
            p
        }),
    ];
    for m in &messages {
        let bytes = m.encode();
        assert_eq!(&Message::decode(&bytes).unwrap(), m);
    }
    let note = NoteInstance {
        id: 0,
        kind: 0,
        color: 0,
        flags: 0,
        lane: 0,
        row: 0,
        hit_time: 0.0,
        cut_angle: 0.0,
        world: [0.0; 12],
        rgba: [0.0; 4],
        body_cutout: 0.0,
        body_noise: [0.0; 3],
        arrow_cutout: 0.0,
        arrow_noise: [0.0; 3],
    };
    let mut b = Vec::new();
    note.put(&mut b);
    assert_eq!(b.len(), 119);
    b.clear();
    DebrisInstance {
        note,
        cut_plane: [0.0; 4],
    }
    .put(&mut b);
    assert_eq!(b.len(), 135);
}

#[test]
fn vanilla_effects_follow_the_mod() {
    use vanilla_effect::*;
    // VanillaEffect's order
    let bits = [
        CUT_SPARKS,
        ARC_SPARKS,
        BOMB_EXPLOSION,
        SABER_CLASH,
        WALL_SPARKS,
        FLOOR_SPARKS,
        BURN_MARKS,
    ];
    assert_eq!(bits.len(), COUNT);
    for (i, bit) in bits.into_iter().enumerate() {
        assert_eq!((bit, index(bit)), (1 << i, i));
    }
    assert!(Preferences::default()
        .effects
        .iter()
        .all(|s| s.mode == vanilla_mode::AUTO && s.visibility == Visibility::EVERYTHING));
    let hide = HideVanilla::default();
    assert_eq!((hide.effects, hide.effect_layers), (0, [None; COUNT]));
}

#[test]
fn camera_masks_follow_camera_utils() {
    let everything = 0x7fff_ffffu32;
    let has = |mask: u32, l: u8| mask >> l & 1 == 1;
    let hmd = layer::hmd(everything);
    assert!(
        has(hmd, layer::HMD_ONLY)
            && has(hmd, layer::HMD_ONLY_AND_REFLECTED)
            && !has(hmd, layer::DESKTOP_ONLY)
            && !has(hmd, layer::DESKTOP_ONLY_AND_REFLECTED)
            && has(hmd, layer::SABER)
    );
    let desktop = layer::desktop(everything);
    assert!(
        !has(desktop, layer::HMD_ONLY)
            && has(desktop, layer::DESKTOP_ONLY)
            && has(desktop, layer::ALWAYS_VISIBLE)
    );
    // the mirror reflects the *AndReflected layers its camera renders, never the unreflected ones
    let mirror = layer::mirror(1 << layer::SABER, hmd);
    assert!(
        has(mirror, layer::SABER)
            && has(mirror, layer::ALWAYS_VISIBLE_AND_REFLECTED)
            && has(mirror, layer::HMD_ONLY_AND_REFLECTED)
    );
    assert!(
        !has(mirror, layer::DESKTOP_ONLY_AND_REFLECTED)
            && !has(mirror, layer::ALWAYS_VISIBLE)
            && !has(mirror, layer::HMD_ONLY)
            && !has(mirror, layer::NOTE)
    );
}

#[test]
fn commands_round_trip() {
    let cmds = vec![
        Command::Version {
            version: VERSION,
            name: "test",
        },
        Command::Log {
            level: LogLevel::Warn,
            text: "blur saber \"tip\": texture glow.png: MissingTexture stands in",
        },
        Command::Log {
            level: LogLevel::Error,
            text: "",
        },
        Command::Shader {
            id: 1,
            source: "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }",
        },
        Command::Layout {
            id: 2,
            entries: vec![
                LayoutEntry {
                    binding: 0,
                    visibility: stage::VERTEX | stage::FRAGMENT,
                    ty: BindingType::Storage { read_only: true },
                },
                LayoutEntry {
                    binding: 1,
                    visibility: stage::FRAGMENT,
                    ty: BindingType::Texture {
                        sample: SampleType::Float,
                        dim: TextureDim::D2Array,
                        multisampled: false,
                    },
                },
            ],
        },
        Command::RenderPipeline(RenderPipelineDesc {
            id: 3,
            shader: 1,
            vertex_entry: "vs",
            fragment_entry: Some("fs"),
            target: Target::Scene,
            layouts: vec![2],
            buffers: vec![VertexBufferLayout {
                stride: 12,
                instance: false,
                attributes: vec![VertexAttribute {
                    format: VertexFormat::Float32x3,
                    offset: 0,
                    location: 0,
                }],
            }],
            topology: Topology::TriangleList,
            cull: Cull::Back,
            front_ccw: false,
            depth: Some(DepthState {
                write: false,
                compare: Compare::GreaterEqual,
            }),
            blend: Some(Blend {
                color: BlendComponent {
                    src: BlendFactor::SrcAlpha,
                    dst: BlendFactor::OneMinusSrcAlpha,
                    op: BlendOp::Add,
                },
                alpha: BlendComponent {
                    src: BlendFactor::One,
                    dst: BlendFactor::One,
                    op: BlendOp::Add,
                },
            }),
            write_mask: write::RGB,
        }),
        Command::Texture {
            id: 4,
            desc: TextureDesc {
                dim: TextureDim::Cube,
                format: TextureFormat::Rgba16Float,
                width: 64,
                height: 64,
                layers: 6,
                mips: 7,
                usage: texture_usage::SAMPLED | texture_usage::RENDER,
            },
        },
        Command::WriteBuffer {
            id: 5,
            offset: 16,
            data: &[1, 2, 3, 4],
        },
        Command::OffscreenPass {
            color: 6,
            clear: Some([0.0; 4]),
            draws: vec![Draw::new(0, 0, 3, vec![7], 3)],
        },
        Command::Draw(Draw {
            index: Some(IndexSlot {
                buffer: 8,
                offset: 0,
                format: IndexFormat::Uint32,
            }),
            sorting_order: -20,
            ..Draw::new(ALL_VIEWS, 3002, 3, vec![7], 36)
        }),
        Command::HideVanilla(HideVanilla {
            sabers: [true, false],
            trails: [true, true],
            notes: [vanilla_note::NOTE_BODY | vanilla_note::CHAIN_TAIL, 0],
            bomb: true,
            scene: vanilla_scene::PLATFORM,
            headset: true,
            debris: [
                vanilla_debris::NOTE,
                vanilla_debris::CHAIN_HEAD | vanilla_debris::CHAIN_LINK,
            ],
            effects: vanilla_effect::CUT_SPARKS | vanilla_effect::BURN_MARKS,
            effect_layers: [
                None,
                None,
                Some(layer::HMD_ONLY_AND_REFLECTED),
                None,
                Some(0),
                None,
                None,
            ],
        }),
        Command::RenderPipeline(RenderPipelineDesc {
            id: 9,
            shader: 1,
            vertex_entry: "vs",
            fragment_entry: Some("fs"),
            target: Target::Screen,
            layouts: Vec::new(),
            buffers: Vec::new(),
            topology: Topology::TriangleList,
            cull: Cull::None,
            front_ccw: false,
            depth: None,
            blend: None,
            write_mask: write::ALL,
        }),
        Command::ScreenPass {
            draws: vec![Draw::new(1, 3000, 3, vec![7], 600)],
            composite: vec![Draw::new(1, 0, 9, Vec::new(), 3)],
        },
        Command::Free {
            kind: Kind::Texture,
            id: 4,
        },
    ];
    let mut out = Commands::default();
    for c in &cmds {
        out.push(c);
    }
    assert_eq!(decode_commands(&out.bytes).unwrap(), cmds);
}

#[test]
fn a_views_bit_is_its_position() {
    let view = |index| View {
        kind: ViewKind::Camera,
        index,
        view: [[0.0; 4]; 4],
        view_proj: [[0.0; 4]; 4],
        position: [0.0; 3],
        size: [1, 1],
        layers: 0,
        eye: Eye::Desktop,
    };
    let bits: Vec<u32> = (0..MAX_VIEWS as u8).map(|i| view(i).bit()).collect();
    assert_eq!(bits.len(), 32);
    assert!(bits.iter().enumerate().all(|(i, &b)| b == 1 << i));
    assert_eq!(bits.iter().fold(0, |m, b| m | b), ALL_VIEWS);

    let draw = Command::Draw(Draw::new(
        view(9).bit() | view(31).bit(),
        3000,
        1,
        vec![2],
        3,
    ));
    let mut out = Commands::default();
    out.push(&draw);
    assert_eq!(decode_commands(&out.bytes).unwrap(), [draw]);
}

#[test]
fn corrupt_input_is_an_error() {
    assert!(Message::decode(&[4, 0, 0, 0, 1]).is_err());
    assert!(decode_commands(&[2, 0, 255, 255, 255, 255]).is_err());
    let mut b = Vec::new();
    3u16.put(&mut b);
    8u32.put(&mut b);
    1u32.put(&mut b);
    u32::MAX.put(&mut b);
    assert!(decode_commands(&b).is_err());
}

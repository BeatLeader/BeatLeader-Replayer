use super::*;

fn slot(name: &str, texture_binding: u32) -> pack::TextureSlot {
    pack::TextureSlot {
        name: name.into(),
        dim: TextureDimension::D2,
        shadow: false,
        texture_binding,
        sampler_binding: texture_binding + 1,
        kind: 'f',
        layers: Vec::new(),
    }
}

fn array_slot(layers: &[&str], texture_binding: u32) -> pack::TextureSlot {
    pack::TextureSlot {
        dim: TextureDimension::D2Array,
        layers: layers.iter().map(|l| l.to_string()).collect(),
        ..slot(layers[0], texture_binding)
    }
}

fn program(textures: Vec<pack::TextureSlot>) -> pack::Program {
    pack::Program {
        shader: String::new(),
        vertex: Default::default(),
        fragment: Default::default(),
        compute: None,
        reflection: pack::Reflection {
            textures,
            ..Default::default()
        },
    }
}

fn pass(program: usize, variants: &[usize]) -> pack::PassEntry {
    pack::PassEntry {
        program,
        state: Default::default(),
        light_mode: "ForwardBase".into(),
        keywords: Vec::new(),
        variants: variants
            .iter()
            .map(|&program| pack::PassVariant {
                on: Vec::new(),
                program,
            })
            .collect(),
    }
}

fn material(passes: Vec<pack::PassEntry>, caster: Option<pack::PassEntry>) -> pack::MaterialEntry {
    pack::MaterialEntry {
        name: String::new(),
        shader: None,
        queue: 2000,
        passes,
        textures: Vec::new(),
        floats: Vec::new(),
        colors: Vec::new(),
        keywords: Vec::new(),
        problem: None,
        grabs: Vec::new(),
        caster,
        switches: Vec::new(),
        add: Vec::new(),
        cube_caster: None,
        vertex_lit: Vec::new(),
        game_keywords: Vec::new(),
        load_order: 0,
    }
}

#[test]
fn array_jobs_per_material_and_layer_list() {
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    tables.programs = vec![
        program(vec![
            slot("_MainTex", 2),
            array_slot(&["_A", "_B", "_C"], 4),
        ]),
        program(vec![array_slot(&["_A", "_B"], 2)]),
        program(vec![slot("_MainTex", 2)]),
    ];
    tables.materials = vec![
        material(vec![pass(0, &[0, 2])], Some(pass(1, &[]))),
        material(vec![pass(2, &[0])], None),
        material(vec![pass(2, &[])], None),
    ];
    let mut p = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    p.load_all().unwrap();
    let jobs: Vec<(usize, Vec<String>)> = crate::vivify::arrays::array_jobs(&p)
        .into_iter()
        .map(|j| (j.material, j.layers))
        .collect();
    let names = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        jobs,
        vec![
            (0, names(&["_A", "_B", "_C"])),
            (0, names(&["_A", "_B"])),
            (1, names(&["_A", "_B", "_C"])),
        ]
    );
}

fn texture(name: &str) -> pack::Texture {
    pack::Texture {
        name: name.into(),
        width: 4,
        height: 4,
        faces: 1,
        layers: 0,
        depth: 0,
        mips: 1,
        format: pack::TextureFormat::Rgba8,
        srgb: false,
        filter: 1,
        wrap_u: 0,
        wrap_v: 0,
        wrap_w: 0,
        aniso: 0,
        levels: Vec::new(),
        render_target: None,
    }
}

#[test]
fn array_only_textures_have_no_other_reader() {
    use bsr_game::vivify::{PropEvent, PropKind, PropSet, PropSource, Target};
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    let names = ["A", "B", "C", "D", "E", "F", "G"];
    tables.textures = names.iter().map(|n| texture(n)).collect();
    tables.textures[6].render_target = Some(pack::RenderTexture {
        color_format: 8,
        depth_bits: 0,
        samples: 1,
        video: None,
    });
    tables.texture_names = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.to_string(), i))
        .collect();
    tables.programs = vec![
        program(vec![
            slot("_MainTex", 2),
            array_slot(&["_A", "_B", "_C", "_D", "_E", "_G"], 4),
        ]),
        program(vec![slot("_C", 2)]),
        program(vec![slot("_MainTex", 2)]),
    ];
    let bind = |name: &str, texture: usize| pack::TextureBinding {
        name: name.into(),
        texture: Some(texture),
        scale: [1.0; 2],
        offset: [0.0; 2],
    };
    let mut m0 = material(vec![pass(0, &[1])], None);
    m0.textures = vec![
        bind("_A", 0),
        bind("_B", 1),
        bind("_C", 2),
        bind("_D", 3),
        bind("_E", 4),
        bind("_G", 6),
        bind("_MainTex", 5),
    ];
    let mut m1 = material(vec![pass(2, &[])], None);
    m1.textures = vec![bind("_MainTex", 1)];
    tables.materials = vec![m0, m1];
    tables.clips = vec![pack::Clip {
        name: String::new(),
        start: 0.0,
        stop: 1.0,
        looped: false,
        curves: Vec::new(),
        pptr: Vec::new(),
        sprites: vec![Some(4)],
        frames: Vec::new(),
    }];
    let mut p = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    p.load_all().unwrap();
    let mut show = VivifyShow::default();
    show.props.push(PropEvent {
        time: 0.0,
        duration: 0.0,
        easing: bsr_game::heck::Easing::Linear,
        target: Target::Material("m".into()),
        props: vec![PropSet {
            id: "_X".into(),
            kind: PropKind::Texture,
            source: PropSource::Texture("D".into()),
        }],
        ord: 0,
    });
    assert_eq!(
        crate::vivify::arrays::array_only_textures(&p, &show),
        vec![true, false, false, false, false, false, false]
    );
}

#[test]
fn an_array_counts_as_one_sampled_texture() {
    let layers: Vec<String> = (0..12).map(|k| format!("_L{k}")).collect();
    let refs: Vec<&str> = layers.iter().map(String::as_str).collect();
    let mut textures: Vec<pack::TextureSlot> = (0..15)
        .map(|k| slot(&format!("_T{k}"), 2 + 2 * k))
        .collect();
    textures.push(array_slot(&refs, 32));
    let refl = pack::Reflection {
        textures,
        ..Default::default()
    };
    let mut fragment =
        String::from("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
    for k in 0..15 {
        fragment += &format!("@group(0) @binding({}) var t{k}: texture_2d<f32>;\n@group(0) @binding({}) var s{k}: sampler;\n", 2 + 2 * k, 3 + 2 * k);
    }
    fragment += "@group(0) @binding(32) var tb32: texture_2d_array<f32>;\n@group(0) @binding(33) var s15: sampler;\n";
    let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;";
    let e = program_entries(&refl, vertex, &fragment);
    assert!(e.iter().any(|x| x.binding == 32
        && matches!(
            x.ty,
            wgpu::BindingType::Texture {
                view_dimension: wgpu::TextureViewDimension::D2Array,
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                ..
            }
        )));
    assert_eq!(
        program_fits(&refl, &e, vertex, &fragment, &wgpu::Limits::default()),
        Ok(())
    );
}

#[test]
fn slot_names_list_an_arrays_layers() {
    let plain = slot("_MainTex", 2);
    assert_eq!(plain.names().collect::<Vec<_>>(), vec!["_MainTex"]);
    let array = array_slot(&["_A", "_B"], 4);
    assert_eq!(array.names().collect::<Vec<_>>(), vec!["_A", "_B"]);
}

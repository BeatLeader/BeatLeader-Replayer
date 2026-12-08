use super::runtime_mip_chain;
use super::{DirtySet, EnvScene, Instance, NodeInfo};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::HashMap;

/// A Chroma copy of a ring manager: the copy's non-uniform scale and the ring's z turn shear
/// the ring (no TRS has it). By hand: x -> (sqrt 2, sqrt 1/2, 0), y -> (-sqrt 2, sqrt 1/2, 0),
/// origin (10 + sqrt 2, sqrt 1/2, 9).
#[test]
fn nested_instance_world_shears() {
    let node = |parent: Option<u32>, children: Vec<u32>| NodeInfo {
        parent,
        children,
        name: String::new(),
        rest: Mat4::IDENTITY,
        mesh: None,
        hidden: false,
        hidden_fixed: false,
        prefab_root: false,
        inactive: false,
        layer: 0,
        tube_baked: false,
        in_tube: false,
        mirror: false,
        light_id: false,
        disable_when_mirror: false,
        part: 0,
    };
    let nodes = vec![
        node(None, vec![1]),
        node(Some(0), vec![]),
        node(None, vec![3]),
        node(Some(2), vec![]),
    ];
    let inst = |order: Vec<u32>,
                local: Vec<Mat4>,
                parent: Option<u32>,
                parent_inst: u32,
                parent_at: Option<(u32, u32)>,
                child_instances: Vec<u32>| {
        let n = order.len();
        let pos: HashMap<u32, u32> = order
            .iter()
            .enumerate()
            .map(|(p, &nd)| (nd, p as u32))
            .collect();
        let parent_pos = order
            .iter()
            .map(|&nd| {
                nodes[nd as usize]
                    .parent
                    .and_then(|par| pos.get(&par).copied())
                    .unwrap_or(u32::MAX)
            })
            .collect();
        Instance {
            order,
            pos,
            parent,
            parent_inst,
            local,
            world: vec![Mat4::IDENTITY; n],
            visible: vec![true; n],
            alive: vec![true; n],
            go_active: vec![true; n],
            go_toggled: vec![false; n],
            renderer_on: vec![true; n],
            slot: vec![None; n],
            parent_pos,
            end: vec![n as u32; n],
            parent_at,
            child_instances,
        }
    };
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let mut instances = vec![
        inst(
            vec![0, 1],
            vec![
                Mat4::from_translation(Vec3::new(0.0, 0.0, 5.0)),
                Mat4::IDENTITY,
            ],
            None,
            0,
            None,
            vec![1],
        ),
        inst(
            vec![1],
            vec![Mat4::from_scale_rotation_translation(
                Vec3::new(2.0, 1.0, 1.0),
                Quat::IDENTITY,
                Vec3::new(10.0, 0.0, 0.0),
            )],
            Some(0),
            0,
            Some((0, 0)),
            vec![2],
        ),
        inst(
            vec![2, 3],
            vec![
                Mat4::from_rotation_translation(
                    Quat::from_rotation_z(45f32.to_radians()),
                    Vec3::new(0.0, 0.0, 4.0),
                ),
                Mat4::from_translation(Vec3::X),
            ],
            Some(1),
            1,
            Some((1, 0)),
            vec![],
        ),
    ];
    let mut dirty = DirtySet::default();
    let refresh = |instances: &mut Vec<Instance>, dirty: &mut DirtySet| {
        for k in 0..3 {
            let len = instances[k].order.len();
            EnvScene::refresh_worlds(
                instances,
                &nodes,
                k,
                0,
                len,
                false,
                &[],
                &mut [],
                &[],
                dirty,
            );
        }
    };
    refresh(&mut instances, &mut dirty);
    let want = Mat4::from_cols(
        Vec4::new(2f32.sqrt(), h, 0.0, 0.0),
        Vec4::new(-(2f32.sqrt()), h, 0.0, 0.0),
        Vec4::Z,
        Vec4::new(10.0 + 2f32.sqrt(), h, 9.0, 1.0),
    );
    let cube = instances[2].world[1];
    assert!(cube.abs_diff_eq(want, 1e-5), "{cube:?}");
    assert!(
        cube.x_axis.truncate().dot(cube.y_axis.truncate()).abs() > 1.0,
        "sheared"
    );
    assert!(instances[2].visible.iter().all(|&v| v));
    instances[1].go_active[0] = false;
    refresh(&mut instances, &mut dirty);
    assert!(!instances[1].visible[0] && instances[2].visible.iter().all(|&v| !v));
}

#[test]
fn runtime_mips() {
    // each texel the 2x2 mean of the encoded bytes rounded down twice, rows in Unity order
    let img: Vec<u8> = [10u8, 20, 30, 40]
        .iter()
        .flat_map(|&v| [v, v, v, 255])
        .collect();
    let lv = runtime_mip_chain(&img, 2, 2);
    assert_eq!(lv.len(), 2);
    assert_eq!(&lv[0].0[0..4], &[30, 30, 30, 255]);
    assert_eq!((lv[1].1, lv[1].2), (1, 1));
    // h0 = (30 + 40) / 2 = 35, h1 = (10 + 20) / 2 = 15, out = (35 + 15) / 2 = 25
    assert_eq!(lv[1].0[0], 25);
    let wide: Vec<u8> = (0..8u8).flat_map(|v| [v * 10, 0, 0, 255]).collect();
    let lv = runtime_mip_chain(&wide, 8, 1);
    assert_eq!(
        lv.iter().map(|l| (l.1, l.2)).collect::<Vec<_>>(),
        vec![(8, 1), (4, 1), (2, 1), (1, 1)]
    );
}

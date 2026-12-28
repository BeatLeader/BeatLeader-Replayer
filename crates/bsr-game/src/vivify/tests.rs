use super::*;
use crate::heck::providers::ProviderInputs;
use crate::replay::ReplayTrack;
use bsr_format::timing::BpmTimeline;

fn show(events: &str) -> VivifyShow {
    let text = format!(r#"{{"version":"3.2.0","customData":{{"customEvents":{events}}}}}"#);
    let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).expect("parse");
    let timeline = BpmTimeline::new(&map, 120.0);
    VivifyShow::new(&map, &timeline)
}

#[test]
fn coroutine_overrides_constant_and_ends() {
    let s = show(
        r#"[{"b":0,"t":"SetMaterialProperty","d":{"asset":"A.mat","duration":4,"properties":[{"id":"_X","type":"Float","value":[[0,0],[10,1]]}]}},
                {"b":1,"t":"SetMaterialProperty","d":{"asset":"a.mat","properties":[{"id":"_X","type":"Float","value":5}]}}]"#,
    );
    let t = Target::Material("a.mat".into());
    assert_eq!(
        s.value(&t, "_X", 0.25),
        Some(PropValue::V([1.25, 0.0, 0.0, 0.0]))
    );
    assert_eq!(
        s.value(&t, "_X", 1.5),
        Some(PropValue::V([7.5, 0.0, 0.0, 0.0]))
    );
    assert_eq!(s.value(&t, "_Y", 1.0), None);
    assert_eq!(
        s.value(&t, "_X", 3.0),
        Some(PropValue::V([10.0, 0.0, 0.0, 0.0]))
    );
    let s2 = show(
        r#"[{"b":0,"t":"SetMaterialProperty","d":{"asset":"a.mat","duration":2,"properties":[{"id":"_X","type":"Float","value":[[0,0],[10,1]]}]}},
                {"b":4,"t":"SetMaterialProperty","d":{"asset":"a.mat","properties":[{"id":"_X","type":"Float","value":5}]}}]"#,
    );
    assert_eq!(
        s2.value(&t, "_X", 1.5),
        Some(PropValue::V([10.0, 0.0, 0.0, 0.0]))
    );
    assert_eq!(
        s2.value(&t, "_X", 2.5),
        Some(PropValue::V([5.0, 0.0, 0.0, 0.0]))
    );
}

#[test]
fn writers_value_equals_the_full_scan() {
    let mut ev = Vec::new();
    for k in 0..60 {
        let b = ((k * 37) % 50) as f32 * 0.5;
        let (asset, dur) = (
            if k % 3 == 0 { "b.mat" } else { "a.mat" },
            [0.0, 0.0, 1.0, 6.0, 0.5][k % 5],
        );
        let value = if dur > 0.0 {
            format!("[[{k},0],[{},1]]", k + 1)
        } else {
            format!("{k}")
        };
        ev.push(format!(r#"{{"b":{b},"t":"SetMaterialProperty","d":{{"asset":"{asset}","duration":{dur},"properties":[{{"id":"_X","type":"Float","value":{value}}}]}}}}"#));
    }
    let s = show(&format!("[{}]", ev.join(",")));
    let ix = s.writer_index();
    for target in [
        Target::Material("a.mat".into()),
        Target::Material("b.mat".into()),
    ] {
        let w = s.writers(&target, "_X");
        assert!(!w.is_empty());
        assert_eq!(
            s.writers_of(ix[&(target.clone(), "_X".to_string())].clone())
                .len(),
            w.len()
        );
        for i in -4..140 {
            let t = i as f32 * 0.1;
            assert_eq!(
                s.value_in(&w, &target, "_X", t),
                s.value(&target, "_X", t),
                "{target:?} at {t}"
            );
        }
    }
}

#[test]
fn blit_order_and_lifetime() {
    let s = show(
        r#"[{"b":0,"t":"Blit","d":{"asset":"a.mat","duration":2}},{"b":0,"t":"Blit","d":{"asset":"b.mat","duration":2,"priority":1}},
                {"b":0,"t":"Blit","d":{"asset":"c.mat","duration":2}}]"#,
    );
    let v: Vec<_> = s
        .active_blits(0.5, 1.0 / 60.0, BlitOrder::AfterMainEffect)
        .iter()
        .map(|b| b.asset.clone().unwrap())
        .collect();
    assert_eq!(v, vec!["b.mat", "a.mat", "c.mat"]);
    assert!(s
        .active_blits(1.0, 1.0 / 60.0, BlitOrder::AfterMainEffect)
        .is_empty());
}

#[test]
fn assign_object_prefab_sets() {
    let s = show(
        r#"[{"b":0,"t":"AssignObjectPrefab","d":{"colorNotes":{"track":["a","b"],"asset":"N.prefab","debrisAsset":"D.prefab"},"bombNotes":{"track":"a","asset":null,"debrisAsset":"x"}}},
                {"b":2,"t":"AssignObjectPrefab","d":{"loadMode":"Additive","colorNotes":{"track":"a","asset":null,"anyDirectionAsset":"dot.prefab"}}},
                {"b":4,"t":"AssignObjectPrefab","d":{"saber":{"type":"Left","asset":"s.prefab","trailAsset":"t.mat","trailDuration":0.2}}},
                {"b":6,"t":"AssignObjectPrefab","d":{"saber":{"type":"Sideways","asset":"s.prefab"}}}]"#,
    );
    assert_eq!(s.dropped, 1);
    let n = Some("n.prefab".to_string());
    assert_eq!(s.pools(PrefabSlot::ColorNote, "a", -1.0), None);
    assert_eq!(
        s.pools(PrefabSlot::ColorNote, "a", 0.5),
        Some(vec![n.clone()])
    );
    assert_eq!(
        s.pools(PrefabSlot::ColorNote, "a", 1.5),
        Some(vec![n.clone(), None])
    );
    assert_eq!(s.pools(PrefabSlot::ColorNote, "b", 1.5), Some(vec![n]));
    assert_eq!(
        s.pools(PrefabSlot::ColorNoteDebris, "b", 0.0),
        Some(vec![Some("d.prefab".into())])
    );
    assert_eq!(
        s.pools(PrefabSlot::AnyDirectionNote, "a", 1.5),
        Some(vec![None, Some("dot.prefab".into())])
    );
    assert_eq!(s.pools(PrefabSlot::BombNote, "a", 0.0), Some(vec![None]));
    assert!(s
        .assigns
        .iter()
        .all(|e| e.slot != PrefabSlot::ColorNoteDebris || e.tracks.len() == 2));
    assert_eq!(s.pools(PrefabSlot::SaberA, "", 0.0), Some(vec![None]));
    assert_eq!(
        s.pools(PrefabSlot::SaberA, "", 2.5),
        Some(vec![Some("s.prefab".into())])
    );
    assert_eq!(s.pools(PrefabSlot::SaberB, "", 2.5), Some(vec![None]));
    let tp = s.trail_props(PrefabSlot::TrailA, "t.mat", 2.5).unwrap();
    assert_eq!(
        (tp.duration, tp.sampling_frequency, tp.granularity, tp.top),
        (0.2, 50, 60, [0.0, 0.0, 1.0])
    );
}

#[test]
fn rendering_settings_values() {
    let s = show(
        r#"[{"b":0,"t":"SetRenderingSettings","d":{"renderSettings":{"ambientMode":3,"ambientLight":[0.75,0.5,1,1],"ambientIntensity":0.25,"fog":1},"qualitySettings":{"shadows":2}}}]"#,
    );
    let t = Target::RenderSettings;
    assert_eq!(
        s.value(&t, "ambientMode", 0.1),
        Some(PropValue::V([3.0, 0.0, 0.0, 0.0]))
    );
    assert_eq!(
        s.value(&t, "ambientLight", 0.1),
        Some(PropValue::V([0.75, 0.5, 1.0, 1.0]))
    );
    assert_eq!(
        s.value(&t, "fog", 0.1),
        Some(PropValue::V([1.0, 0.0, 0.0, 0.0]))
    );
    assert_eq!(
        s.unsupported
            .get("SetRenderingSettings.qualitySettings.shadows"),
        None
    );
    assert_eq!(
        s.value(&Target::QualitySettings, "shadows", 0.1),
        Some(PropValue::V([2.0, 0.0, 0.0, 0.0]))
    );
}

#[test]
fn prefab_tracks_drive_the_root() {
    let events = r#"[{"b":0,"t":"AnimateTrack","d":{"track":"a","duration":2,"position":[[0,0,0,0],[10,0,0,1]]}},
                {"b":0,"t":"InstantiatePrefab","d":{"asset":"P.prefab","track":["a","b"],"position":[1,2,3],"scale":[2,2,2]}},
                {"b":4,"t":"AnimateTrack","d":{"track":"b","rotation":[0,90,0],"position":[0,1,0]}},
                {"b":6,"t":"AssignTrackParent","d":{"childrenTracks":["c"],"parentTrack":"p","position":[0,0,5]}},
                {"b":7,"t":"InstantiatePrefab","d":{"asset":"R.prefab","track":"c","position":[1,0,0]}},
                {"b":10,"t":"AnimateTrack","d":{"track":"p","position":[0,3,5]}},
                {"b":12,"t":"AnimateTrack","d":{"track":"c","position":[0,10,0]}}]"#;
    let text = format!(r#"{{"version":"3.2.0","customData":{{"customEvents":{events}}}}}"#);
    let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).expect("parse");
    let timeline = BpmTimeline::new(&map, 120.0);
    let heck = Heck::new(&map, &timeline);
    let pf = ProviderFrame::default();
    let ids = |names: &[&str]| {
        names
            .iter()
            .map(|n| heck.track_ids[*n])
            .collect::<Vec<u32>>()
    };
    let rest = (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY, Vec3::splat(2.0));
    let root = |tracks: &[u32], spawn: f32, rest, t: f32| {
        prefab_root(
            &AtTime {
                heck: &heck,
                t,
                providers: &pf,
            },
            tracks,
            spawn,
            rest,
        )
    };
    // 120 BPM: track a's position runs 0 -> 10 over 1 s
    let (parent, (p, r, scale)) = root(&ids(&["a", "b"]), 0.0, rest, 0.5);
    assert_eq!(parent, Mat4::IDENTITY);
    assert!((p - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-5, "{p}");
    assert_eq!((r, scale), (Quat::IDENTITY, Vec3::splat(2.0)));
    let (_, (p, r, _)) = root(&ids(&["a", "b"]), 0.0, rest, 2.5);
    assert!((p - Vec3::new(10.0, 1.0, 0.0)).length() < 1e-5, "{p}");
    assert!(r.dot(crate::unity_math::euler_deg(0.0, 90.0, 0.0)).abs() > 0.999_999);
    // adopted at its spawn (3.5 s) by the ParentObject made at 3 s
    let c = ids(&["c"]);
    let rest_c = (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY, Vec3::ONE);
    let (parent, (p, _, _)) = root(&c, 3.5, rest_c, 4.0);
    assert!((parent.w_axis.truncate() - Vec3::new(0.0, 0.0, 5.0)).length() < 1e-5);
    assert!((p - Vec3::X).length() < 1e-5, "{p}");
    let (parent, (p, _, _)) = root(&c, 3.5, rest_c, 5.5);
    assert!((parent.w_axis.truncate() - Vec3::new(0.0, 3.0, 5.0)).length() < 1e-5);
    assert!((p - Vec3::X).length() < 1e-5, "{p}");
    let (parent, (p, _, _)) = root(&c, 3.5, rest_c, 6.5);
    assert!(
        ((parent * p.extend(1.0)).truncate() - Vec3::new(0.0, 10.0, 0.0)).length() < 1e-4,
        "{p}"
    );
}

#[test]
fn prefab_keeps_its_pose_until_a_track_updates() {
    let events = r#"[{"b":0,"t":"AnimateTrack","d":{"track":"w","duration":2,"position":[[0,0,520,0],[0,0,-500,1]]}},
                {"b":4,"t":"InstantiatePrefab","d":{"asset":"S.prefab","track":"w","position":[50,0,0],"scale":[9000,9000,9000]}},
                {"b":8,"t":"AnimateTrack","d":{"track":"w","duration":2,"position":[[0,0,0,0],[0,0,20,1]]}}]"#;
    let text = format!(r#"{{"version":"3.2.0","customData":{{"customEvents":{events}}}}}"#);
    let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).expect("parse");
    let timeline = BpmTimeline::new(&map, 120.0);
    let heck = Heck::new(&map, &timeline);
    let pf = ProviderFrame::default();
    let w = [heck.track_ids["w"]];
    let rest = (
        Vec3::new(50.0, 0.0, 0.0),
        Quat::IDENTITY,
        Vec3::splat(9000.0),
    );
    let root = |t: f32| {
        prefab_root(
            &AtTime {
                heck: &heck,
                t,
                providers: &pf,
            },
            &w,
            2.0,
            rest,
        )
        .1
    };
    assert_eq!(root(2.0), rest);
    assert_eq!(root(3.5), rest);
    let (p, _, scale) = root(4.5);
    assert!((p - Vec3::new(0.0, 0.0, 10.0)).length() < 1e-4, "{p}");
    assert_eq!(scale, Vec3::splat(9000.0));
}

#[test]
fn prefab_ids() {
    let s = show(
        r#"[{"b":0,"t":"InstantiatePrefab","d":{"asset":"P.prefab","id":"x"}},{"b":1,"t":"InstantiatePrefab","d":{"asset":"q.prefab","id":"x"}},
                {"b":2,"t":"DestroyObject","d":{"id":"x"}},{"b":3,"t":"InstantiatePrefab","d":{"asset":"q.prefab","id":"x"}}]"#,
    );
    assert_eq!(s.prefabs.len(), 2);
    assert_eq!(s.dropped, 1);
    assert_eq!(s.active_prefabs(0.75).collect::<Vec<_>>(), vec![0]);
    assert_eq!(s.active_prefabs(1.25).count(), 0);
    assert_eq!(s.active_prefabs(1.5).collect::<Vec<_>>(), vec![1]);
    assert_eq!(s.prefabs[0].asset, "p.prefab");
}

#[test]
fn animator_property_writes() {
    let s = show(
        r#"[{"b":0,"t":"InstantiatePrefab","d":{"asset":"p.prefab","id":"a"}},
                {"b":2,"t":"SetAnimatorProperty","d":{"id":"a","properties":[{"id":"go","type":"Trigger"}]}},
                {"b":4,"t":"SetAnimatorProperty","d":{"id":"a","duration":2,"properties":[{"id":"f","type":"Float","value":[[0,0],[2,1]]}]}},
                {"b":5,"t":"SetAnimatorProperty","d":{"id":"a","properties":[{"id":"b","type":"Bool","value":true}]}},
                {"b":6,"t":"DestroyObject","d":{"id":"a"}},
                {"b":6,"t":"InstantiatePrefab","d":{"asset":"p.prefab","id":"a"}},
                {"b":7,"t":"SetAnimatorProperty","d":{"id":"a","properties":[{"id":"go","type":"Trigger","value":false}]}}]"#,
    );
    assert_eq!(s.animator_events.len(), 4);
    let w = s.animator_writes(0, 0.25);
    let go = w.iter().find(|x| x.name == "go").unwrap();
    assert_eq!(go.triggers, vec![(1.0, true)]);
    let f = w.iter().find(|x| x.name == "f").unwrap();
    assert_eq!(f.kind, Some(AnimatorKind::Float));
    assert_eq!(f.writes.first(), Some(&(2.0, 0.0)));
    assert_eq!(f.writes.last(), Some(&(3.0, 2.0)));
    assert_eq!(f.writes[2], (2.5, 1.0));
    assert_eq!(
        w.iter().find(|x| x.name == "b").unwrap().writes,
        vec![(2.5, 1.0)]
    );
    let w2 = s.animator_writes(1, 0.25);
    assert_eq!(w2.len(), 1);
    assert_eq!(w2[0].triggers, vec![(3.5, false)]);
}

#[test]
fn cameras_textures_and_settings() {
    let s = show(
        r#"[{"b":0,"t":"CreateScreenTexture","d":{"id":"_Half","xRatio":2,"yRatio":2,"colorFormat":"R8"}},
                {"b":1,"t":"CreateScreenTexture","d":{"id":"_Half"}},
                {"b":2,"t":"CreateCamera","d":{"id":"cam","texture":"_Notes","depthTexture":"_Notes_Depth","properties":{"culling":{"track":["a","b"],"whitelist":true},"depthTextureMode":["Depth"],"mainEffect":false}}},
                {"b":3,"t":"SetCameraProperty","d":{"properties":{"culling":{"track":"a"},"depthTextureMode":["Depth","DepthNormals"],"backgroundColor":[0,0,0]}}},
                {"b":5,"t":"SetCameraProperty","d":{"properties":{"culling":null}}},
                {"b":6,"t":"DestroyObject","d":{"id":["_Half","cam"]}},
                {"b":0,"t":"SetRenderingSettings","d":{"renderSettings":{"ambientIntensity":1,"sun":"main1"},"qualitySettings":{"pixelLightCount":4,"shadows":1}}}]"#,
    );
    assert_eq!(s.screen_textures.len(), 1);
    assert_eq!(
        (
            s.screen_textures[0].x_ratio,
            s.screen_textures[0].format.as_deref(),
            s.screen_textures[0].destroyed
        ),
        (2.0, Some("R8"), Some(3.0))
    );
    assert_eq!(s.screen_textures_at(2.0).count(), 1);
    assert_eq!(s.screen_textures_at(3.5).count(), 0);
    let c = &s.cameras[0];
    assert_eq!(
        (
            c.texture.as_deref(),
            c.depth_texture.as_deref(),
            c.destroyed
        ),
        (Some("_Notes"), Some("_Notes_Depth"), Some(3.0))
    );
    assert_eq!(
        c.props.culling,
        Some(Some(CullingT {
            tracks: vec!["a".into(), "b".into()],
            whitelist: true
        }))
    );
    assert_eq!(c.props.main_effect, Some(Some(false)));
    let at = |t: f32| s.camera_props_at("_Main", t, None);
    assert_eq!(
        at(2.0).culling,
        Some(Some(CullingT {
            tracks: vec!["a".into()],
            whitelist: false
        }))
    );
    assert_eq!(at(2.0).depth_texture_mode, Some(Some(3)));
    assert_eq!(at(2.0).background_color, Some(Some([0.0, 0.0, 0.0, 1.0])));
    assert_eq!(at(3.0).culling, Some(None));
    assert_eq!(at(1.0).culling, None);
    assert_eq!(
        s.value(&Target::QualitySettings, "pixelLightCount", 0.1),
        Some(PropValue::V([4.0, 0.0, 0.0, 0.0]))
    );
    assert_eq!(
        s.unsupported
            .get("SetRenderingSettings.qualitySettings.shadows"),
        None
    );
    assert!(!s
        .unsupported
        .contains_key("SetRenderingSettings.qualitySettings.pixelLightCount"));
    assert_eq!(
        s.value(&Target::RenderSettings, "sun", 0.1),
        Some(PropValue::Texture("main1".into()))
    );
    assert_eq!(s.dropped, 1);
}

#[test]
fn realtime_probes_and_skybox() {
    let s = show(
        r#"[{"b":0,"t":"SetRenderingSettings","d":{"renderSettings":{"fog":0,"skybox":"assets/materials/black.mat"},"qualitySettings":{"realtimeReflectionProbes":1}}}]"#,
    );
    assert_eq!(
        s.value(&Target::QualitySettings, "realtimeReflectionProbes", 0.1),
        Some(PropValue::V([1.0, 0.0, 0.0, 0.0]))
    );
    assert!(!s
        .unsupported
        .contains_key("SetRenderingSettings.qualitySettings.realtimeReflectionProbes"));
    assert_eq!(
        s.value(&Target::RenderSettings, "skybox", 0.1),
        Some(PropValue::Texture("assets/materials/black.mat".into()))
    );
    assert_eq!(s.dropped, 0);
}

#[test]
fn soft_particles_set_at_once() {
    let s = show(
        r#"[{"b":0,"t":"SetRenderingSettings","d":{"duration":14,"qualitySettings":{"softParticles":1}}}]"#,
    );
    assert_eq!(
        s.value(&Target::QualitySettings, "softParticles", 0.01),
        Some(PropValue::V([1.0, 0.0, 0.0, 0.0]))
    );
    assert!(!s
        .unsupported
        .contains_key("SetRenderingSettings.qualitySettings.softParticles"));
}

#[test]
fn rendering_settings_keys_one_by_one() {
    let s = show(
        r#"[{"b":0,"t":"SetRenderingSettings","d":{"qualitySettings":{"ambientLight":[0,0,0,0],"shadows":1,"shadowDistance":10,"renderSettings":{"fog":1}},"lightingSettings":{"x":1}}},
                {"b":2,"t":"SetRenderingSettings","d":{"renderSettings":{"fogDensity":0.5,"fog":true},"qualitySettings":{"shadowCascades":4}}},
                {"b":4,"t":"SetRenderingSettings","d":{"renderSettings":{"fogStartDistance":"pointName"}}},
                {"b":6,"t":"SetRenderingSettings","d":{"renderSettings":{"fogColor":1}}},
                {"b":8,"t":"SetRenderingSettings","d":{"renderSettings":{"skybox":["a"]}}}]"#,
    );
    let q = Target::QualitySettings;
    assert_eq!(
        s.value(&q, "shadowDistance", 0.1),
        Some(PropValue::V([10.0, 0.0, 0.0, 0.0]))
    );
    assert_eq!(
        s.value(&q, "shadows", 0.1),
        Some(PropValue::V([1.0, 0.0, 0.0, 0.0]))
    );
    assert_eq!(s.value(&q, "ambientLight", 0.1), None);
    assert_eq!(s.value(&q, "shadowCascades", 1.5), None);
    assert_eq!(s.value(&Target::RenderSettings, "fogDensity", 1.5), None);
    assert_eq!(s.value(&Target::RenderSettings, "fog", 0.1), None);
    assert_eq!(s.dropped, 4);
    assert!(s.unsupported.keys().all(|k| !k.contains("ambientLight")));
}

#[test]
fn base_providers_feed_property_events() {
    use bsr_format::bsor::{Frame, Pose as BPose, Quat as BQuat, Replay, Vec3 as BVec3};
    let s = show(
        r#"[{"b":0,"t":"SetGlobalProperty","d":{"duration":4,"properties":[{"id":"_Head","type":"Vector","value":["baseHeadLocalPosition",0]},{"id":"_Rot","type":"Vector","value":["baseHeadLocalRotation.s5",0]}]}},
                {"b":0,"t":"SetGlobalProperty","d":{"duration":4,"properties":[{"id":"_ColorL","type":"Color","value":["baseSaberAColor"]}]}},
                {"b":2,"t":"SetMaterialProperty","d":{"asset":"m.mat","properties":[{"id":"_Alt","type":"Color","value":["baseEnvironmentColor0"]},{"id":"_Plain","type":"Color","value":[0.5,0.25,1,1]}]}},
                {"b":4,"t":"SetMaterialProperty","d":{"asset":"m.mat","duration":2,"properties":[{"id":"_Late","type":"Vector","value":["baseHeadLocalPosition",0]}]}}]"#,
    );
    assert_eq!(s.dropped, 0);
    assert_eq!(s.providers.events(), &[0, 1, 2, 3]);
    let mut r = Replay::default();
    r.frames = (0..=100)
        .map(|i| {
            let t = i as f32 * 0.05;
            let q = glam::Quat::from_rotation_y((10.0 * t).to_radians());
            let mut f = Frame {
                time: t,
                fps: 20,
                ..Default::default()
            };
            f.head = BPose {
                position: BVec3 {
                    x: t,
                    y: 1.7,
                    z: 0.0,
                },
                rotation: BQuat {
                    x: q.x,
                    y: q.y,
                    z: q.z,
                    w: q.w,
                },
            };
            f.left.rotation.w = 1.0;
            f.right.rotation.w = 1.0;
            f
        })
        .collect();
    let track = ReplayTrack::new(&r);
    let mut inputs = ProviderInputs::default();
    inputs.colors[3] = [1.0, 0.0, 0.0, 1.0];
    inputs.colors[5] = [0.0, 0.5, 1.0, 1.0];
    let mut s = s;
    let g = Target::Global;
    let m = Target::Material("m.mat".into());
    let v = |s: &VivifyShow, t: &Target, id: &str, at: f32| match s.value(t, id, at) {
        Some(PropValue::V(v)) => v,
        other => panic!("{id} at {at}: {other:?}"),
    };
    assert_eq!(v(&s, &g, "_Head", 1.0), [0.0; 4]);
    s.set_providers(1.0, &track, &inputs, None);
    let h = v(&s, &g, "_Head", 1.0);
    assert!(
        (h[0] - 1.0).abs() < 1e-5 && (h[1] - 1.7).abs() < 1e-5 && h[3] == 0.0,
        "{h:?}"
    );
    assert_eq!(v(&s, &g, "_ColorL", 1.0), [1.0, 0.0, 0.0, 1.0]);
    let yaw = v(&s, &g, "_Rot", 1.0)[1];
    assert!(yaw > 7.0 && yaw < 9.5, "{yaw}");
    assert_eq!(v(&s, &m, "_Alt", 1.0), [0.0, 0.5, 1.0, 1.0]);
    assert_eq!(v(&s, &m, "_Plain", 1.0), [0.5, 0.25, 1.0, 1.0]);
    s.set_providers(4.0, &track, &inputs, None);
    let h = v(&s, &g, "_Head", 4.0);
    assert!((h[0] - 1.95).abs() < 1e-5, "{h:?}");
    let l = v(&s, &m, "_Late", 4.0);
    assert!((l[0] - 2.95).abs() < 1e-5, "{l:?}");
    inputs.colors[3] = [0.0, 1.0, 0.0, 1.0];
    s.set_providers(4.0, &track, &inputs, None);
    assert_eq!(v(&s, &g, "_ColorL", 4.0), [0.0, 1.0, 0.0, 1.0]);
    for (t, id) in [(&g, "_Head"), (&g, "_Rot"), (&m, "_Alt"), (&m, "_Late")] {
        let w = s.writers(t, id);
        assert_eq!(s.value_in(&w, t, id, 4.0), s.value(t, id, 4.0), "{id}");
    }
}

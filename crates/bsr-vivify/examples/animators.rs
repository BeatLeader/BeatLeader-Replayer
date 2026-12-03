//! Every Animator, AnimatorController and AnimationClip of a bundle: `--example animators -- <windows bundle> [--full]`.
use bsr_vivify::{class, AssetBundle};
use std::collections::BTreeMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    let full = args.iter().any(|a| a == "--full");
    for (fi, o) in ab.objects() {
        if o.class_id != class::ANIMATOR {
            continue;
        }
        let a = ab.read((fi, o.path_id)).unwrap();
        let go = a.get("m_GameObject").and_then(|p| ab.resolve(fi, p)).and_then(|g| ab.read(g).ok());
        let ctrl = a.get("m_Controller").and_then(|p| ab.resolve(fi, p));
        println!(
            "Animator {} on {:?}: enabled {} culling {} updateMode {} applyRoot {} controller {:?} {}",
            o.path_id,
            go.as_ref().map(|g| g.s("m_Name").to_string()),
            a.i("m_Enabled"),
            a.i("m_CullingMode"),
            a.i("m_UpdateMode"),
            a.i("m_ApplyRootMotion"),
            ctrl,
            ctrl.map(|c| class::name(ab.class_of(c))).unwrap_or("")
        );
        if full {
            println!("  {}", a.summary(3, 20));
        }
    }
    for (fi, o) in ab.objects() {
        if o.class_id != class::ANIMATOR_CONTROLLER {
            continue;
        }
        let c = ab.read((fi, o.path_id)).unwrap();
        let tos: BTreeMap<i64, String> = match c.get("m_TOS") {
            Some(bsr_vivify::Value::Map(m)) => m.iter().map(|(k, v)| (k.as_i64(), v.as_str().unwrap_or("").to_string())).collect(),
            _ => BTreeMap::new(),
        };
        let clips: Vec<String> = c.arr("m_AnimationClips").iter().filter_map(|p| ab.resolve(fi, p)).map(|r| ab.read(r).map(|v| v.s("m_Name").to_string()).unwrap_or_default()).collect();
        println!("AnimatorController {} {:?}: {} clips {:?}", o.path_id, c.s("m_Name"), clips.len(), clips);
        let k = c.get("m_Controller").unwrap();
        println!("  values {}", k.get("m_Values").map(|v| v.summary(4, 30)).unwrap_or_default());
        println!("  defaults {}", k.get("m_DefaultValues").map(|v| v.summary(3, 30)).unwrap_or_default());
        for (li, l) in k.arr("m_LayerArray").iter().enumerate() {
            let l = l.get("data").unwrap_or(l);
            println!("  layer {li}: {}", l.summary(3, 10));
        }
        for (si, sm) in k.arr("m_StateMachineArray").iter().enumerate() {
            let sm = sm.get("data").unwrap_or(sm);
            println!("  state machine {si}: default {} motionSet {}", sm.i("m_DefaultState"), sm.i("m_MotionSetCount"));
            for (sti, st) in sm.arr("m_StateConstantArray").iter().enumerate() {
                let st = st.get("data").unwrap_or(st);
                let name = tos.get(&st.i("m_NameID")).cloned().unwrap_or_default();
                println!(
                    "    state {sti} {:?}: speed {} cycleOffset {} loop {} mirror {} speedParam {} blendTrees {} leaf {:?}",
                    name,
                    st.f("m_Speed"),
                    st.f("m_CycleOffset"),
                    st.i("m_Loop"),
                    st.i("m_Mirror"),
                    st.i("m_SpeedParamID"),
                    st.arr("m_BlendTreeConstantIndexArray").len(),
                    st.arr("m_LeafInfoArray").iter().map(|l| l.summary(3, 8)).collect::<Vec<_>>()
                );
                for (bi, bt) in st.arr("m_BlendTreeConstantArray").iter().enumerate() {
                    let bt = bt.get("data").unwrap_or(bt);
                    println!("      blendtree {bi}: {}", bt.summary(5, 8));
                }
                for (ti, tr) in st.arr("m_TransitionConstantArray").iter().enumerate() {
                    let tr = tr.get("data").unwrap_or(tr);
                    let conds: Vec<String> = tr
                        .arr("m_ConditionConstantArray")
                        .iter()
                        .map(|cc| {
                            let cc = cc.get("data").unwrap_or(cc);
                            format!("mode {} event {} ({:?}) threshold {} exitTime {}", cc.i("m_ConditionMode"), cc.i("m_EventID"), tos.get(&cc.i("m_EventID")), cc.f("m_EventThreshold"), cc.f("m_ExitTime"))
                        })
                        .collect();
                    println!(
                        "      transition {ti} -> dest {} ({:?}): duration {} offset {} exitTime {} hasExitTime {} hasFixedDuration {} interruption {} canSelf {} conds {:?}",
                        tr.i("m_DestinationState"),
                        tos.get(&tr.i("m_FullPathID")),
                        tr.f("m_TransitionDuration"),
                        tr.f("m_TransitionOffset"),
                        tr.f("m_ExitTime"),
                        tr.i("m_HasExitTime"),
                        tr.i("m_HasFixedDuration"),
                        tr.i("m_InterruptionSource"),
                        tr.i("m_CanTransitionToSelf"),
                        conds
                    );
                }
            }
            for (ti, tr) in sm.arr("m_AnyStateTransitionConstantArray").iter().enumerate() {
                println!("    any-state transition {ti}: {}", tr.summary(4, 8));
            }
        }
        if full {
            println!("  FULL {}", c.summary(9, 12));
        }
    }
    // the binding attributes' candidate names: CRC-32s of every material property name with component suffixes
    let mut names: Vec<String> = Vec::new();
    for (fi, o) in ab.objects() {
        if o.class_id == class::MATERIAL {
            if let Ok(m) = bsr_vivify::assets::MaterialData::load(&ab, (fi, o.path_id)) {
                names.extend(m.floats.iter().map(|(n, _)| n.clone()));
                names.extend(m.colors.iter().map(|(n, _)| n.clone()));
                names.extend(m.textures.iter().map(|(n, _)| n.clone()));
            }
        }
    }
    names.sort();
    names.dedup();
    let mut candidates: BTreeMap<u32, String> = BTreeMap::new();
    for n in &names {
        for prefix in ["material.", ""] {
            for suffix in ["", ".x", ".y", ".z", ".w", ".r", ".g", ".b", ".a"] {
                let s = format!("{prefix}{n}{suffix}");
                candidates.insert(bsr_vivify::crc32(s.as_bytes()), s);
            }
        }
    }
    // vector / color components: the name's hash with a component in the top four bits
    for n in &names {
        let h = bsr_vivify::crc32(n.as_bytes());
        for c in 0..4u32 {
            for (label, top) in [("c", c), ("c+1", c + 1), ("c+4", c + 4), ("c+8", c + 8)] {
                candidates.entry((h & 0x0fff_ffff) | (top << 28)).or_insert(format!("{n} comp {c} (low 28 | ({label}) << 28)"));
            }
        }
    }
    for s in ["m_IsActive", "m_Enabled", "material", "m_Materials.Array.data[0]"] {
        candidates.insert(bsr_vivify::crc32(s.as_bytes()), s.to_string());
    }
    let mut attrs: BTreeMap<(i64, i64, i64), usize> = BTreeMap::new();
    for (fi, o) in ab.objects() {
        if o.class_id == class::ANIMATION_CLIP {
            let c = ab.read((fi, o.path_id)).unwrap();
            for b in c.path("m_ClipBindingConstant.genericBindings").map(|b| b.as_array().to_vec()).unwrap_or_default() {
                if b.i("typeID") != 4 {
                    *attrs.entry((b.i("typeID"), b.i("customType"), b.i("attribute"))).or_default() += 1;
                }
            }
            if full {
                println!("clip {:?} pptr mapping {}", c.s("m_Name"), c.path("m_ClipBindingConstant.pptrCurveMapping").map(|v| v.summary(2, 20)).unwrap_or_default());
            }
        }
    }
    for ((ty, ct, at), n) in &attrs {
        println!("binding attribute class {ty} customType {ct} attribute {at} x{n}: {:?}", candidates.get(&(*at as u32)));
    }
    for (fi, o) in ab.objects() {
        if o.class_id != class::ANIMATION_CLIP {
            continue;
        }
        let c = ab.read((fi, o.path_id)).unwrap();
        let mc = c.get("m_MuscleClip");
        let clip = mc.and_then(|m| m.path("m_Clip.data"));
        let streamed = clip.and_then(|d| d.get("m_StreamedClip"));
        let dense = clip.and_then(|d| d.get("m_DenseClip"));
        let constant = clip.and_then(|d| d.get("m_ConstantClip"));
        let bindings = c.path("m_ClipBindingConstant.genericBindings").map(|b| b.as_array().to_vec()).unwrap_or_default();
        let mut by: BTreeMap<(i64, i64), usize> = BTreeMap::new();
        for b in &bindings {
            *by.entry((b.i("typeID"), b.i("attribute"))).or_default() += 1;
        }
        println!(
            "AnimationClip {} {:?}: legacy {} compressed {} wrap {} sampleRate {} start {} stop {} loop {} | streamed data {} curves {} | dense frames {} curves {} rate {} begin {} | constant {} | bindings {} by (class, attr) {:?} | editor curves pos {} rot {} euler {} scale {} float {} pptr {} | events {}",
            o.path_id,
            c.s("m_Name"),
            c.i("m_Legacy"),
            c.i("m_Compressed"),
            c.i("m_WrapMode"),
            c.f("m_SampleRate"),
            mc.map(|m| m.f("m_StartTime")).unwrap_or(0.0),
            mc.map(|m| m.f("m_StopTime")).unwrap_or(0.0),
            mc.map(|m| m.i("m_LoopTime")).unwrap_or(0),
            streamed.map(|s| s.arr("data").len()).unwrap_or(0),
            streamed.map(|s| s.i("curveCount")).unwrap_or(0),
            dense.map(|s| s.i("m_FrameCount")).unwrap_or(0),
            dense.map(|s| s.i("m_CurveCount")).unwrap_or(0),
            dense.map(|s| s.f("m_SampleRate")).unwrap_or(0.0),
            dense.map(|s| s.f("m_BeginTime")).unwrap_or(0.0),
            constant.map(|s| s.arr("data").len()).unwrap_or(0),
            bindings.len(),
            by,
            c.arr("m_PositionCurves").len(),
            c.arr("m_RotationCurves").len(),
            c.arr("m_EulerCurves").len(),
            c.arr("m_ScaleCurves").len(),
            c.arr("m_FloatCurves").len(),
            c.arr("m_PPtrCurves").len(),
            c.arr("m_Events").len()
        );
        if full {
            for b in bindings.iter().take(60) {
                println!("    binding {}", b.summary(3, 6));
            }
            println!("    muscle {}", mc.map(|m| m.summary(4, 6)).unwrap_or_default());
        }
    }
}

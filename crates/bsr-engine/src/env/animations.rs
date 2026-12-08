use super::*;

#[derive(Default)]
pub struct LegacyRig {
    pub(super) clips: Vec<legacy_anim::Clip>,
    pub(super) anims: Vec<BoundAnim>,
    pub clock: legacy_anim::AnimClock,
}

/// Per bound transform: (instance position, the clip's curves on it, the base TRS, the matrix last
/// written).
pub(super) struct BoundAnim {
    pub(super) inst: u32,
    pub(super) clip: u32,
    pub(super) wrap: u32,
    pub(super) random_start: bool,
    pub(super) go_id: i64,
    pub(super) duplicate: bool,
    pub(super) targets: Vec<(u32, Vec<u32>, (Vec3, Quat, Vec3), Option<Mat4>)>,
}

impl EnvScene {
    /// playAutomatically legacy Animations, their curves bound like Transform.Find from the
    /// Animation's node.
    pub(super) fn bind_legacy_animations(&mut self, rig: &bsr_game::LightRig) {
        use legacy_anim::{wrap_of, Clip};
        let mut clips: Vec<Clip> = Vec::new();
        let mut clip_of: HashMap<String, Option<u32>> = HashMap::new();
        let mut anims = Vec::new();
        let off = material::engine_ab(material::AB_LEGACY_ANIM);
        for (k, inst) in self.instances.iter().enumerate().filter(|_| !off) {
            // a Chroma duplicate: a clone subtree without a ring manager
            let duplicate = k > 0
                && rig
                    .instances
                    .get(k - 1)
                    .is_some_and(|r| r.manager == u32::MAX);
            for &node in &inst.order {
                let tag = &self.extras[node as usize]["legacyAnimation"];
                if tag["playAutomatically"].as_bool() != Some(true) {
                    continue;
                }
                let Some(name) = tag["clip"].as_str() else {
                    continue;
                };
                let ci = *clip_of.entry(name.to_string()).or_insert_with(|| {
                    Clip::parse(&self.lighting["animationClips"][name]).map(|c| {
                        clips.push(c);
                        clips.len() as u32 - 1
                    })
                });
                let Some(ci) = ci else { continue };
                let clip = &clips[ci as usize];
                let mut targets: Vec<(u32, Vec<u32>, (Vec3, Quat, Vec3), Option<Mat4>)> =
                    Vec::new();
                for (cv, c) in clip.curves.iter().enumerate() {
                    let mut cur = Some(node);
                    for part in c.path.split('/').filter(|s| !s.is_empty()) {
                        cur = cur.and_then(|n| {
                            self.nodes[n as usize]
                                .children
                                .iter()
                                .copied()
                                .find(|&ch| self.nodes[ch as usize].name == part)
                        });
                    }
                    let Some(&tp) = cur.and_then(|n| inst.pos.get(&n)) else {
                        continue;
                    };
                    match targets.iter_mut().find(|t| t.0 == tp) {
                        Some(t) => t.1.push(cv as u32),
                        None => targets.push((
                            tp,
                            vec![cv as u32],
                            (Vec3::ONE, Quat::IDENTITY, Vec3::ZERO),
                            None,
                        )),
                    }
                }
                if targets.is_empty() {
                    continue;
                }
                anims.push(BoundAnim {
                    inst: k as u32,
                    clip: ci,
                    wrap: wrap_of(tag["wrapMode"].as_u64().unwrap_or(0) as u32, clip.wrap),
                    random_start: tag["randomStart"].as_bool() == Some(true),
                    go_id: self.extras[node as usize]["goId"]
                        .as_i64()
                        .unwrap_or(node as i64),
                    duplicate,
                    targets,
                });
            }
        }
        self.legacy.clips = clips;
        self.legacy.anims = anims;
    }

    pub(super) fn apply_legacy_animations(
        &mut self,
        song_time: f32,
        ranges: &mut Vec<(u32, u32, u32)>,
    ) {
        let rig = &mut self.legacy;
        for a in rig.anims.iter_mut() {
            let clip = &rig.clips[a.clip as usize];
            let t = legacy_anim::wrap_time(
                rig.clock
                    .state_time(song_time, clip.length, a.random_start, a.go_id, a.duplicate),
                clip.length,
                a.wrap,
            );
            let inst = &mut self.instances[a.inst as usize];
            for tg in a.targets.iter_mut() {
                let cur = inst.local[tg.0 as usize];
                if tg.3 != Some(cur) {
                    let (s, r, p) = cur.to_scale_rotation_translation();
                    tg.2 = (s, r, p);
                }
                let curves: Vec<&legacy_anim::Curve> =
                    tg.1.iter().map(|&i| &clip.curves[i as usize]).collect();
                let m = legacy_anim::pose(&curves, t, tg.2);
                tg.3 = Some(m);
                if m != cur {
                    inst.local[tg.0 as usize] = m;
                    ranges.push((a.inst, tg.0, inst.end[tg.0 as usize]));
                }
            }
        }
    }
}

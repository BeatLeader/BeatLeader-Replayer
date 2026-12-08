use super::*;

/// _showHitPoint: _hitPointGameObject, _hitPointTransform, _hitPointLightWithId.
pub(super) struct HitPoint {
    pub(super) go: Option<(u32, u32)>,
    pub(super) xform: Option<(u32, u32)>,
    pub(super) light: Option<(u32, bsr_game::lights::InstancedLight)>,
    pub(super) curve: Vec<[f32; 4]>,
    /// _hitPointState (false at load)
    pub(super) state: bool,
    /// None: its rest rotation.
    pub(super) rot: Option<Quat>,
    pub(super) intensity: f32,
}

/// TubeBloomPrePassLightCollisionEffect: the ray from its transform along +Y; _useScale's
/// localScale.y is read live (a FloatLocalScaleEffect may drive it).
pub(super) struct CollisionEffect {
    pub(super) origin: (u32, u32),
    pub(super) tubes: Vec<u32>,
    pub(super) mask: u32,
    pub(super) scale_node: Option<(u32, u32)>,
    pub(super) hit: Option<HitPoint>,
}

/// The main light, then _tubeBloomPrePassLightBounces in order.
pub(super) struct ReflectionSeg {
    /// A bounce: SetActive with the chain, SetPositionAndRotation onto the hit.
    pub(super) node: (u32, u32),
    pub(super) tubes: Vec<u32>,
    pub(super) hit: Option<HitPoint>,
    pub(super) active: bool,
    /// _length and _startAlpha (a bounce's SetData)
    pub(super) length: f32,
    pub(super) start_alpha: f32,
}

pub(super) struct ReflectionEffect {
    pub(super) origin: (u32, u32),
    pub(super) mask: u32,
    pub(super) segs: Vec<ReflectionSeg>,
}

#[derive(Default)]
pub(super) struct CollisionRig {
    pub(super) colliders: physics::Colliders,
    pub(super) effects: Vec<CollisionEffect>,
    pub(super) reflections: Vec<ReflectionEffect>,
    /// ColliderEventEffect.SetValue FloatFx targets: (rig.fx index, the colliders of its node)
    pub(super) gate_fx: Vec<(u32, Vec<u32>)>,
}

impl EnvScene {
    /// TubeBloomPrePassLightCollisionEffect / ReflectionEffect, references resolved by link id
    /// inside the same instance.
    pub(super) fn bind_collisions(&mut self, rig: &bsr_game::LightRig) {
        self.tube_coll = vec![[0.0; 4]; self.tubes.len()];
        self.tube_hit = vec![u32::MAX; self.tubes.len()];
        self.unit_override = vec![None; rig.units.len()];
        self.collision = None;
        if !self
            .extras
            .iter()
            .any(|e| e["tubeCollision"].is_array() || e["tubeReflection"].is_array())
        {
            return;
        }
        let mut links: HashMap<(&str, u32, i64), u32> = HashMap::new();
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                for key in [
                    "collisionTube",
                    "collisionHitPoint",
                    "collisionHitPointT",
                    "collisionHitLight",
                    "collisionScaleT",
                ] {
                    if let Some(id) = ex[key].as_i64() {
                        links.insert((key, k as u32, id), p as u32);
                    }
                }
            }
        }
        let mut tubes_at: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for (ti, t) in self.tubes.iter().enumerate() {
            tubes_at
                .entry((t.instance, t.pos))
                .or_default()
                .push(ti as u32);
        }
        let mut c = CollisionRig::default();
        let meshes = &self.lighting["colliderMeshes"];
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                // a prefab template's subtree in the scene is an asset; a spawned copy (k > 0) is
                // live
                if !ex["collider"].is_array() || (k == 0 && self.under_prefab_root(node)) {
                    continue;
                }
                c.colliders.add_node(
                    k as u32,
                    p as u32,
                    &ex["collider"],
                    ex["colliderFx"]["value"].as_f64().map(|v| v as f32),
                    meshes,
                );
            }
        }
        for (i, fx) in rig.fx.iter().enumerate() {
            if matches!(&fx.kind, bsr_game::lights::FxKind::Other(k) if k == "colliderFx") {
                let cols: Vec<u32> = c
                    .colliders
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(_, col)| {
                        col.instance == fx.target.instance
                            && self.instances[col.instance as usize].order[col.pos as usize]
                                == fx.target.node
                    })
                    .map(|(ci, _)| ci as u32)
                    .collect();
                c.gate_fx.push((i as u32, cols));
            }
        }
        let hit_point = |s: &EnvScene, k: u32, tag: &Value| -> Option<HitPoint> {
            if tag["showHitPoint"].as_bool() != Some(true) {
                return None;
            }
            let at = |key: &str, lk: &str| {
                tag[lk]
                    .as_i64()
                    .and_then(|id| links.get(&(key, k, id)).copied())
                    .map(|p| (k, p))
            };
            let light = at("collisionHitLight", "hitLight").and_then(|(k, p)| {
                let node = s.instances[k as usize].order[p as usize];
                let u = rig.units.iter().position(|u| {
                    u.target.instance == k
                        && u.target.node == node
                        && u.class == "InstancedMaterialLightWithId"
                })?;
                let reg = rig.units[u].reg;
                let ex = &s.extras[node as usize];
                let meta = if reg.is_none() || ex["reg"].as_i64() == reg {
                    ex
                } else {
                    ex["lights2"]
                        .as_array()?
                        .iter()
                        .find(|m| m["reg"].as_i64() == reg)?
                };
                Some((u as u32, bsr_game::lights::InstancedLight::parse(meta)))
            });
            Some(HitPoint {
                go: at("collisionHitPoint", "hitPoint"),
                xform: at("collisionHitPointT", "hitPointT"),
                intensity: light.as_ref().map_or(1.0, |l| l.1.intensity()),
                light,
                // AnimationCurve.EaseInOut(0, 1, 1, 0) unless serialized
                curve: tubes::curve(&tag["curve"])
                    .unwrap_or_else(|| vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]]),
                state: false,
                rot: None,
            })
        };
        let mask_of = |tag: &Value| tag["mask"].as_i64().map_or(u32::MAX, |m| m as u32);
        for (k, inst) in self.instances.iter().enumerate() {
            let k = k as u32;
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                for tag in ex["tubeCollision"].as_array().into_iter().flatten() {
                    let Some(tubes) = tag["tube"]
                        .as_i64()
                        .and_then(|id| links.get(&("collisionTube", k, id)))
                        .and_then(|&tp| tubes_at.get(&(k, tp)))
                    else {
                        continue;
                    };
                    let scale_node = tag["scaleT"]
                        .as_i64()
                        .and_then(|id| links.get(&("collisionScaleT", k, id)))
                        .map(|&sp| (k, sp));
                    c.effects.push(CollisionEffect {
                        origin: (k, p as u32),
                        tubes: tubes.clone(),
                        mask: mask_of(tag),
                        scale_node,
                        hit: hit_point(self, k, tag),
                    });
                }
                for tag in ex["tubeReflection"].as_array().into_iter().flatten() {
                    let mut segs = Vec::new();
                    for st in tag["segs"].as_array().into_iter().flatten() {
                        let Some(&tp) = st["tube"]
                            .as_i64()
                            .and_then(|id| links.get(&("collisionTube", k, id)))
                        else {
                            break;
                        };
                        let Some(tubes) = tubes_at.get(&(k, tp)) else {
                            break;
                        };
                        let def = &self.tube_defs[self.tubes[tubes[0] as usize].def as usize];
                        segs.push(ReflectionSeg {
                            node: (k, tp),
                            tubes: tubes.clone(),
                            hit: hit_point(self, k, st),
                            active: !self.nodes[inst.order[tp as usize] as usize].inactive,
                            length: def.length,
                            start_alpha: def.alphas().0,
                        });
                    }
                    if segs.len() >= 2 {
                        c.reflections.push(ReflectionEffect {
                            origin: (k, p as u32),
                            mask: mask_of(tag),
                            segs,
                        });
                    }
                }
            }
        }
        if !c.effects.is_empty() || !c.reflections.is_empty() {
            log::info!(
                "tube collisions: {} effects, {} reflection chains, {} colliders",
                c.effects.len(),
                c.reflections.len(),
                c.colliders.list.len()
            );
            self.collision = Some(c);
        }
    }

    pub(super) fn parent_world(&self, k: u32, p: u32) -> Mat4 {
        let inst = &self.instances[k as usize];
        match inst.parent_pos[p as usize] {
            u32::MAX if k > 0 => inst.parent_at.map_or(Mat4::IDENTITY, |(pk, at)| {
                self.instances[pk as usize].world[at as usize]
            }),
            u32::MAX => Mat4::IDENTITY,
            pp => inst.world[pp as usize],
        }
    }

    /// Transform.SetPositionAndRotation (local scale kept).
    pub(super) fn set_world_pose(&mut self, (k, p): (u32, u32), position: Vec3, rotation: Quat) {
        let parent = self.parent_world(k, p);
        let (_, pr, _) = parent.to_scale_rotation_translation();
        let inst = &mut self.instances[k as usize];
        let (scale, _, _) = inst.local[p as usize].to_scale_rotation_translation();
        inst.local[p as usize] = Mat4::from_scale_rotation_translation(
            scale,
            (pr.inverse() * rotation).normalize(),
            parent.inverse().transform_point3(position),
        );
        let end = inst.end[p as usize] as usize;
        self.refresh_range(k as usize, p as usize, end);
    }

    /// GameObject.SetActive
    pub(super) fn set_go_active(&mut self, (k, p): (u32, u32), on: bool) {
        let inst = &mut self.instances[k as usize];
        inst.go_toggled[p as usize] = true;
        inst.go_active[p as usize] = on;
        let end = inst.end[p as usize] as usize;
        self.refresh_range(k as usize, p as usize, end);
    }

    /// SetCollisionLength's hit point: SetActive on a hit-state change; on a hit the transform
    /// turned by FromToRotation(forward, normal), intensity =
    /// _hitPointDistanceToAlphaCurve(`fraction`).
    pub(super) fn place_hit_point(
        &mut self,
        hp: &mut HitPoint,
        hit: Option<(Vec3, Vec3)>,
        fraction: f32,
    ) {
        if hp.state != hit.is_some() {
            hp.state = hit.is_some();
            if let Some(go) = hp.go {
                self.set_go_active(go, hp.state);
            }
        }
        let Some((point, normal)) = hit else { return };
        if let Some((k, p)) = hp.xform {
            let parent = self.parent_world(k, p);
            let (_, pr, _) = parent.to_scale_rotation_translation();
            let local = hp.rot.unwrap_or_else(|| {
                self.instances[k as usize].local[p as usize]
                    .to_scale_rotation_translation()
                    .1
            });
            let current = pr * local;
            let forward = (current * Vec3::Z).normalize_or_zero();
            let turned = Quat::from_rotation_arc(forward, normal) * current;
            hp.rot = Some((pr.inverse() * turned).normalize());
            self.set_world_pose((k, p), point, turned);
        }
        if hp.light.is_some() {
            hp.intensity = tubes::eval_curve(&hp.curve, fraction);
        }
    }

    /// TubeBloomPrePassLightReflectionEffect.RaycastAndSetLightLength for one segment. Returns (the
    /// chain continues: the hit collider's ColliderEventEffect value > 0, the hit point,
    /// Vector3.Reflect(d, normal), distance, collisionEndAlpha).
    pub(super) fn cast_segment(
        &mut self,
        colliders: &physics::Colliders,
        seg: &mut ReflectionSeg,
        mask: u32,
        o: Vec3,
        d: Vec3,
        bounce: bool,
        f: &bsr_game::LightFrame,
    ) -> (bool, Vec3, Vec3, f32, f32) {
        use physics::{inverse_lerp, reflect};
        let hit = colliders.raycast(o, d, seg.length, mask);
        let coll = hit.map_or(f32::MAX, |h| h.distance);
        // a bounce's _length and _startAlpha are SetData's
        let flags = if hit.is_some() { tubes::COLL_USE } else { 0 }
            | if bounce {
                tubes::COLL_LENGTH | tubes::COLL_START_ALPHA
            } else {
                0
            };
        for &t in &seg.tubes {
            self.tube_coll[t as usize] = [seg.length, coll, flags as f32, seg.start_alpha];
            self.tube_hit[t as usize] = hit.map_or(u32::MAX, |h| h.collider);
        }
        if let Some(mut hp) = seg.hit.take() {
            self.place_hit_point(
                &mut hp,
                hit.map(|h| (o + d * h.distance, h.normal)),
                inverse_lerp(0.0, seg.length, coll),
            );
            seg.hit = Some(hp);
        }
        // collisionEndAlpha = (useCollision ? lerp(_startAlpha, _endAlpha, InverseLerp(0, _length,
        // calculatedCollisionLength)) : _endAlpha) · _multiplyLengthByAlphaMultiplier
        let t = &self.tubes[seg.tubes[0] as usize];
        let def = &self.tube_defs[t.def as usize];
        let alpha = f
            .units
            .get(t.unit as usize)
            .map_or(def.color[3], |u| u.color[3]);
        let (mul, _, _) = def.multipliers(alpha, 0.0);
        let end = def.alphas().1;
        let end_alpha = match hit {
            Some(_) => {
                seg.start_alpha
                    + (end - seg.start_alpha) * inverse_lerp(0.0, seg.length, coll.min(seg.length))
            }
            None => end,
        } * mul;
        match hit {
            Some(h) => (
                colliders.list[h.collider as usize]
                    .gate
                    .is_some_and(|g| g > 0.0),
                o + d * h.distance,
                reflect(d, h.normal),
                h.distance,
                end_alpha,
            ),
            None => (false, Vec3::ZERO, d, 0.0, end_alpha),
        }
    }

    /// The collision effects' Update and the reflection effects' LateUpdate on this frame's poses.
    pub(super) fn apply_collisions(&mut self, f: &bsr_game::LightFrame) {
        use physics::inverse_lerp;
        if !self.collisions_enabled {
            return;
        }
        let Some(mut c) = self.collision.take() else {
            return;
        };
        {
            let instances = &self.instances;
            // hidden parts' colliders stay: hiding is draw-only
            c.colliders.update(|k, p| {
                let i = &instances[k as usize];
                (i.world[p as usize], i.alive[p as usize])
            });
        }
        // ColliderEventEffect.SetValue
        for (fx, cols) in &c.gate_fx {
            if let Some(v) = f.fx.get(*fx as usize) {
                for &ci in cols {
                    c.colliders.list[ci as usize].gate = Some(v[0]);
                }
            }
        }
        let mut effects = std::mem::take(&mut c.effects);
        for e in &mut effects {
            let (k, p) = e.origin;
            // no Update on an inactive GameObject; the enabledRenderers early-out keeps the last
            // state
            if !self.instances[k as usize].visible[p as usize]
                || !self.tube_renderers_enabled(e.tubes[0], f)
            {
                continue;
            }
            let w = self.instances[k as usize].world[p as usize];
            let (o, up) = (w.w_axis.truncate(), w.y_axis.truncate().normalize_or_zero());
            let length = self.tube_defs[self.tubes[e.tubes[0] as usize].def as usize].length;
            // _useScale: maxDistance = length · localScale.y, collisionLength = distance · (1 /
            // localScale.y)
            let (num, max) = match e.scale_node {
                Some((sk, sp)) => {
                    let s = self.instances[sk as usize].local[sp as usize]
                        .to_scale_rotation_translation()
                        .0
                        .y;
                    (1.0 / s, length * s)
                }
                None => (1.0, length),
            };
            let hit = c.colliders.raycast(o, up, max, e.mask);
            let coll = hit.map_or(f32::MAX, |h| h.distance * num);
            for &t in &e.tubes {
                self.tube_coll[t as usize] = [length, coll, tubes::COLL_USE as f32, 0.0];
                self.tube_hit[t as usize] = hit.map_or(u32::MAX, |h| h.collider);
            }
            if let Some(mut hp) = e.hit.take() {
                self.place_hit_point(
                    &mut hp,
                    hit.map(|h| (o + up * h.distance, h.normal)),
                    inverse_lerp(0.0, length, coll),
                );
                e.hit = Some(hp);
            }
        }
        c.effects = effects;
        let mut reflections = std::mem::take(&mut c.reflections);
        for r in &mut reflections {
            let (k, p) = r.origin;
            if !self.instances[k as usize].visible[p as usize]
                || !self.tube_renderers_enabled(r.segs[0].tubes[0], f)
            {
                continue;
            }
            let w = self.instances[k as usize].world[p as usize];
            let (o, up) = (w.w_axis.truncate(), w.y_axis.truncate().normalize_or_zero());
            let mut remaining = r.segs[0].length;
            let (first, rest) = r.segs.split_first_mut().unwrap();
            let (mut flag, mut point, mut dir, mut dist, mut end_alpha) =
                self.cast_segment(&c.colliders, first, r.mask, o, up, false, f);
            for seg in rest {
                // SetActive(flag, main color): the bounces carry the main light's id
                if flag != seg.active {
                    seg.active = flag;
                    self.set_go_active(seg.node, flag);
                }
                if flag {
                    // SetData: _length = the remaining budget, _startAlpha = the previous segment's
                    // collisionEndAlpha, +Y along the reflection
                    remaining -= dist;
                    seg.length = remaining;
                    seg.start_alpha = end_alpha;
                    self.set_world_pose(
                        seg.node,
                        point,
                        Quat::from_rotation_arc(Vec3::Y, dir.normalize_or_zero()),
                    );
                    (flag, point, dir, dist, end_alpha) =
                        self.cast_segment(&c.colliders, seg, r.mask, point, dir, true, f);
                }
            }
        }
        c.reflections = reflections;
        let lights = c.effects.iter().filter_map(|e| e.hit.as_ref()).chain(
            c.reflections
                .iter()
                .flat_map(|r| r.segs.iter().filter_map(|s| s.hit.as_ref())),
        );
        for hp in lights {
            if let Some((u, light)) = &hp.light {
                let raw = f.unit_raw.get(*u as usize).copied().unwrap_or([0.0; 4]);
                if let Some(o) = self.unit_override.get_mut(*u as usize) {
                    *o = Some(light.color(raw, hp.intensity));
                }
            }
        }
        self.collision = Some(c);
    }

    pub fn reflection_debug(&self) -> Vec<String> {
        let Some(c) = &self.collision else {
            return Vec::new();
        };
        let name = |kp: (u32, u32)| -> String {
            let n = self.instances[kp.0 as usize].order[kp.1 as usize];
            let p = self.nodes[n as usize]
                .parent
                .map_or("", |p| self.nodes[p as usize].name.as_str());
            format!("{p}/{}#{n}", self.nodes[n as usize].name)
        };
        c.reflections
            .iter()
            .map(|r| {
                let segs: Vec<String> = r
                    .segs
                    .iter()
                    .map(|s| {
                        format!(
                            "[{} active {} len {:.2} go {:?} xform {:?}]",
                            name(s.node),
                            s.active,
                            s.length,
                            s.hit.as_ref().and_then(|h| h.go).map(name),
                            s.hit.as_ref().and_then(|h| h.xform).map(name)
                        )
                    })
                    .collect();
                format!("refl {}: {}", name(r.origin), segs.join(" "))
            })
            .collect()
    }

    /// (node name, world origin, world +Y, TubeDyn::coll, the collider the last raycast hit)
    pub fn collision_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], String)> {
        let Some(c) = &self.collision else {
            return Vec::new();
        };
        let tubes = c.effects.iter().flat_map(|e| e.tubes.iter()).chain(
            c.reflections
                .iter()
                .flat_map(|r| r.segs.iter().flat_map(|s| s.tubes.iter())),
        );
        tubes
            .map(|&ti| {
                let t = &self.tubes[ti as usize];
                let inst = &self.instances[t.instance as usize];
                let node = inst.order[t.pos as usize];
                let name = format!("{}#{node}", self.nodes[node as usize].name);
                let hit = c
                    .colliders
                    .list
                    .get(self.tube_hit[ti as usize] as usize)
                    .map_or(String::new(), |col| {
                        let node = self.instances[col.instance as usize].order[col.pos as usize];
                        let parent = self.nodes[node as usize]
                            .parent
                            .map_or("", |p| self.nodes[p as usize].name.as_str());
                        format!("{parent}/{}", self.nodes[node as usize].name)
                    });
                let w = inst.world[t.pos as usize];
                let td = &self.tube_dyn[ti as usize];
                let hit = format!(
                    "{hit} | a {:.3} parts {} visible {}",
                    td.color[3], td.dyn_[3], inst.visible[t.pos as usize]
                );
                (
                    name,
                    w.w_axis.truncate(),
                    w.y_axis.truncate().normalize_or_zero(),
                    self.tube_coll[ti as usize],
                    hit,
                )
            })
            .collect()
    }
}

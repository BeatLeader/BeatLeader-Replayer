use super::apply::{Applied, Params};
use super::rig::{DirSlot, LightFrame, Trs, UnitFrame};
use super::runtime::{BakeRt, FxCalc, Op, UnitHook};
use super::scheme::{with_alpha, Color, CLEAR};
use super::{apply, effects, eval_curve, v3, valid_id, LightShow, MAX_LIGHT_ID};
use glam::{Quat, Vec3};

impl LightShow {
    pub fn frame(&mut self, song_time: f64, out: &mut LightFrame) {
        self.frame_with(song_time, out, None);
    }

    pub fn frame_with(&mut self, song_time: f64, out: &mut LightFrame, mut hook: Option<UnitHook>) {
        let t = song_time as f32;
        let n_units = self.rig.units.len();
        out.song_time = t;
        out.boost = self.boost.active_at(t);
        out.id_colors.resize(MAX_LIGHT_ID + 1, CLEAR);
        out.id_set.resize(MAX_LIGHT_ID + 1, false);
        out.id_changed_at
            .resize(MAX_LIGHT_ID + 1, f32::NEG_INFINITY);
        out.id_colors.fill(CLEAR);
        out.id_set.fill(false);
        out.id_changed_at.fill(f32::NEG_INFINITY);
        self.id_ord.fill(u32::MAX);
        self.id_seq.fill(0);
        let mut seq = 1u32;

        // LightWithIdManager._colors
        for (id, c) in &self.startup {
            out.id_colors[*id] = *c;
            out.id_set[*id] = true;
            self.id_seq[*id] = seq;
            seq += 1;
        }
        // SetColorForId: the latest change wins (an equal time: the later call)
        let (id_ord, id_seq) = (&mut self.id_ord, &mut self.id_seq);
        let mut set = |i: usize, color: Color, changed_at: f32, ord: u32| {
            if !out.id_set[i] || changed_at >= out.id_changed_at[i] {
                out.id_colors[i] = color;
                out.id_changed_at[i] = changed_at;
                id_ord[i] = ord;
                out.id_set[i] = true;
                id_seq[i] = seq;
                seq += 1;
            }
        };
        for s in self.switches.iter().filter(|s| valid_id(s.lights_id)) {
            let smp = s.sample(t, &self.boost, &self.clock);
            set(
                s.lights_id as usize,
                smp.color,
                smp.changed_at,
                smp.changed_ord,
            );
        }
        for s in self.chroma.iter().filter(|s| valid_id(s.lights_id)) {
            let Some(g) = s.single.as_ref().or(s.aux.as_ref()) else {
                continue;
            };
            let smp = s.group_color(g, t, &self.boost, &self.clock);
            set(
                s.lights_id as usize,
                smp.color,
                smp.changed_at,
                smp.changed_ord,
            );
        }
        for (k, c) in self.colors.iter().enumerate() {
            let (color, changed_at) =
                c.sample(t, &self.scheme, &self.boost, &mut self.color_cursors[k]);
            set(c.light_id as usize, color, changed_at, u32::MAX);
        }
        // FireEffect.NotifyAlphaWasChanged: the fire's contribution color at its bloom alpha
        for f in self.fires.iter().filter(|f| valid_id(f.light_id)) {
            let (when, color) = f.last_write(t);
            set(f.light_id as usize, color, when, u32::MAX);
        }

        out.unit_raw.resize(n_units, CLEAR);
        for (u, rt) in self.units.iter().enumerate() {
            let id = match rt.ids.len() {
                0 => None,
                1 => Some(rt.ids[0]),
                _ => rt
                    .ids
                    .iter()
                    .copied()
                    .filter(|&i| valid_id(i))
                    .max_by(|&a, &b| {
                        let (a, b) = (a as usize, b as usize);
                        out.id_changed_at[a]
                            .total_cmp(&out.id_changed_at[b])
                            .then(self.id_ord[a].cmp(&self.id_ord[b]))
                            .then(self.id_seq[a].cmp(&self.id_seq[b]))
                    }),
            };
            out.unit_raw[u] = id
                .filter(|&i| valid_id(i))
                .map_or(CLEAR, |i| out.id_colors[i as usize]);
        }
        // LightWithIds entries get the id's color (Chroma's own colors below)
        out.entry_raw.clear();
        out.entry_raw.extend(self.rig.entries.iter().map(|e| {
            if valid_id(e.id) {
                out.id_colors[e.id as usize]
            } else {
                CLEAR
            }
        }));
        if !self.chroma.is_empty() {
            self.chroma_frame(t, out);
            for &(a, p) in &self.rig.shared {
                out.unit_raw[a as usize] = out.unit_raw[p as usize];
            }
        }
        // SpawnRotationChevron.UpdateLights: every tube
        if let Some(c) = &self.chevrons {
            let color = if valid_id(c.id) {
                out.id_colors[c.id as usize]
            } else {
                CLEAR
            };
            let active = c.data.at(t);
            for (k, tubes) in c.units.iter().enumerate() {
                let amount = active.iter().find(|a| a.0 == k as u32).map_or(0.0, |a| a.1);
                for &u in tubes {
                    out.unit_raw[u as usize] = with_alpha(color, amount);
                }
            }
        }
        if let Some(h) = hook.as_mut() {
            h(&self.rig, out);
        }
        out.units.resize(n_units, UnitFrame::default());
        let entry_color =
            |ids: &[[f32; 4]], entry_raw: &[[f32; 4]], id: i32, e: Option<u32>| match e {
                Some(e) => entry_raw[e as usize],
                None if valid_id(id) => ids[id as usize],
                None => CLEAR,
            };
        for (u, rt) in self.units.iter().enumerate() {
            let ids = &out.id_colors;
            let applied: Applied = match &rt.params {
                Params::Mixed(m) => {
                    let mut it = m.entries.iter().enumerate().map(|(j, &(id, w))| {
                        (
                            entry_color(
                                ids,
                                &out.entry_raw,
                                id,
                                rt.entries.get(j).copied().flatten(),
                            ),
                            w,
                        )
                    });
                    rt.params.apply(CLEAR, &mut it)
                }
                p => p.apply(out.unit_raw[u], &mut std::iter::empty()),
            };
            out.units[u] = UnitFrame {
                color: applied.color,
                visible: applied.visible,
            };
        }

        for (si, sys) in self.rings.iter_mut().enumerate() {
            sys.advance(t);
            sys.write(t, &mut self.ring_out[si], &mut self.ring_raw[si]);
        }
        out.spawn_rotation = match &mut self.lane {
            Some(l) => {
                l.advance(t);
                l.spawn_rotation(t)
            }
            None => 0.0,
        };
        out.fx.resize(self.fx_rt.len(), [0.0; 4]);
        self.vec4_states.copy_from_slice(&self.vec4_defaults);
        for (i, rt) in self.fx_rt.iter_mut().enumerate() {
            let v = rt.timeline.map_or(0.0, |tl| {
                v3::fx_at(&self.fx_timelines[tl], t, &mut rt.cursor)
            });
            out.fx[i] = match &rt.calc {
                FxCalc::Raw => [v, 0.0, 0.0, 0.0],
                FxCalc::Displace { ranges, curves } => [
                    eval_curve(&curves[0], v) * ranges[0],
                    eval_curve(&curves[1], v) * ranges[1],
                    eval_curve(&curves[2], v) * ranges[2],
                    0.0,
                ],
                FxCalc::Clamp { mul, min, max } => [(v * mul).clamp(*min, *max), 0.0, 0.0, 0.0],
                FxCalc::Step { factor, size } => [(v / factor).floor() * size, 0.0, 0.0, 0.0],
                FxCalc::Vec4 { component, state } => {
                    self.vec4_states[*state][*component] = v;
                    [0.0; 4]
                }
                FxCalc::Bounds { min, max } => [v.clamp(*min, *max), 0.0, 0.0, 0.0],
                FxCalc::Remap { min, max } => [min + (max - min) * 0.5 * (v + 1.0), 0.0, 0.0, 0.0],
            };
        }
        for (i, rt) in self.fx_rt.iter().enumerate() {
            if let FxCalc::Vec4 { state, .. } = rt.calc {
                out.fx[i] = self.vec4_states[state];
            }
        }
        // TextureProcessor3D.LateUpdate: the Motion Presets volume
        match &mut self.motion {
            Some(m) => m.frame(&self.fx_timelines, t, &mut out.motion_lookup),
            None => out.motion_lookup.clear(),
        }
        out.transforms.resize(self.driven.len(), Trs::IDENTITY);
        out.geometry.clear();
        out.geometry
            .extend(self.geometry.iter().map(|g| g.transform));
        out.cinema_screens.clear();
        out.cinema_screens.extend_from_slice(&self.cinema_screens);
        // Chroma's static component customizations (frame_tracks adds the animated ones)
        self.env_components.write_static(
            &mut out.material_colors,
            &mut out.fog,
            &mut out.tube_multipliers,
        );
        self.smooth_scratch.clear();
        for (s, &l) in self.smooth.iter().zip(&self.smooth_lists) {
            self.smooth_scratch.push(s.sample(&self.lists[l], t));
        }
        let smooth_pos = &self.smooth_scratch;
        // TimeHelper.Time: the run's dumped value at a pcref freeze, else song time / timeScale
        let th = self
            .time_helper
            .iter()
            .find(|x| (x.0 - t).abs() < 1e-3)
            .map_or(t as f64 / self.time_scale.max(1e-3) as f64, |x| x.1) as f32;
        for (i, d) in self.driven.iter_mut().enumerate() {
            let mut trs = self.rig.transform_rest[i];
            for op in d.ops.iter_mut() {
                match op {
                    Op::Ring { system, ring } => trs = self.ring_out[*system][*ring],
                    Op::Laser { spin, start } => {
                        trs.rotation =
                            self.spins[*spin].rotation(t, &self.clock, *start, trs.rotation)
                    }
                    Op::SmoothStep {
                        effect,
                        index,
                        rest,
                    } => {
                        trs.translation =
                            self.smooth[*effect].position(smooth_pos[*effect], *index, *rest)
                    }
                    Op::Movement { effect, rest } => {
                        trs.translation = *rest + self.moves[*effect].sample(t)
                    }
                    Op::SinMove { effect } => {
                        trs.translation = self.sins[*effect].position(t, &self.clock)
                    }
                    Op::Hud { k, parent_inv } => {
                        if let Some(l) = &self.lane {
                            trs.rotation = *parent_inv * l.hud_rotation(*k, t);
                        }
                    }
                    Op::V3Rot {
                        timeline,
                        axis,
                        mirror,
                        cursor,
                        first,
                    } => {
                        let r = timeline.map_or(0.0, |tl| {
                            v3::rotation_at(&self.rot_timelines[tl], t, cursor)
                        });
                        let r = if *mirror { -r } else { r };
                        let q = Quat::from_axis_angle(*axis, r.to_radians());
                        trs.rotation = if *first { q } else { trs.rotation * q };
                    }
                    Op::V3Trans { axes } => {
                        let mut p = Vec3::ZERO;
                        for (axis, tl, lt, ld, mirror, cursor) in axes.iter_mut() {
                            p[*axis] = tl.map_or(0.0, |tl| {
                                v3::translation_at(
                                    &self.trans_timelines[tl],
                                    t,
                                    *lt,
                                    *ld,
                                    *mirror,
                                    cursor,
                                )
                            });
                        }
                        trs.translation = p;
                    }
                    Op::FxMove {
                        fx,
                        dir,
                        scale,
                        rest,
                    } => trs.translation = *rest + *dir * (out.fx[*fx][0] * *scale),
                    Op::FxScale { fx, min, max, base } => {
                        trs.scale = *base * out.fx[*fx][0].clamp(*min, *max)
                    }
                    // Mathf.Lerp clamps t (ProcessedSamples run past 1: the (i + 1) weighting)
                    Op::Spectrum {
                        band,
                        dir,
                        base,
                        min,
                        max,
                    } => {
                        trs.translation = *base
                            + *dir * (*min + (*max - *min) * self.spectrum[*band].clamp(0.0, 1.0));
                    }
                    Op::Float {
                        phase,
                        amp,
                        freq,
                        mult,
                        rest,
                    } => {
                        let p = Vec3::from_array([0, 1, 2].map(|k| {
                            (((phase[k] as f64 + th as f64) * freq[k] as f64) as f32).sin() * amp[k]
                        }));
                        trs.translation = *rest + trs.rotation * (p * *mult);
                    }
                    Op::Twister { factor } => {
                        let twist = self.twister.as_ref().map_or(0.0, |tw| tw.twist(t));
                        trs.rotation *= Quat::from_rotation_z(*factor * twist);
                    }
                }
            }
            out.transforms[i] = trs;
        }
        // CopyPosition.LateUpdate: follower.position = source.position (world)
        for &(k, follower, source) in &self.copies {
            let local = |n: u32| -> Trs {
                match self.driven_of_node[n as usize] {
                    u32::MAX => self.scene_rest[n as usize],
                    d => out.transforms[d as usize],
                }
            };
            let world = |n: u32| -> Trs {
                let mut w = local(n);
                let mut c = self.parents[n as usize];
                while let Some(i) = c {
                    w = local(i).then(&w);
                    c = self.parents[i as usize];
                }
                w
            };
            let p = world(source).translation;
            let parent = self.parents[follower as usize].map_or(Trs::IDENTITY, world);
            let lp = parent.rotation.inverse() * (p - parent.translation) / parent.scale;
            out.transforms[k].translation = lp;
        }

        out.active.resize(self.toggle_ops.len(), true);
        for k in 0..self.toggle_ops.len() {
            out.active[k] = self.toggle_ops[k]
                .fx_active(|fx| out.fx[fx][0])
                .unwrap_or_else(|| self.toggle_value(k, t));
        }
        out.tex_index.resize(self.tex_ops.len(), -1);
        for (k, (list, default, values)) in self.tex_ops.iter().enumerate() {
            let cur = effects::int_value_at(&self.lists[*list], *default, false, t);
            // unknown values fall back to the _defaultIndex entry (SetTextureByIndex)
            out.tex_index[k] = values
                .iter()
                .position(|&v| v == cur)
                .or_else(|| values.iter().position(|&v| v == *default))
                .map_or(-1, |i| i as i32);
        }

        // LightManager's five slots
        let ids = &out.id_colors;
        let order = &self.dir_order[self
            .dir_order
            .partition_point(|o| o.0 <= t)
            .saturating_sub(1)]
        .1;
        for s in 0..5 {
            out.dir_lights[s] = match order.get(s) {
                None => DirSlot {
                    light: -1,
                    color: [0.0; 3],
                    radius: 100.0,
                },
                Some(&i) => {
                    let d = &self.dir_rt[i as usize];
                    // DirectionalLightWithIds: ProcessNewColorData of the entries' colors
                    let c = match &d.driven {
                        None => d.color,
                        Some((mix, entries, intensity_only, default)) => {
                            let m =
                                mix.process(entries.iter().map(|&(id, w, e)| {
                                    (entry_color(ids, &out.entry_raw, id, e), w)
                                }));
                            if *intensity_only {
                                apply::color_with_value(*default, m[3])
                            } else {
                                m
                            }
                        }
                    };
                    DirSlot {
                        light: i as i32,
                        color: apply::dir_light_color(c, d.intensity),
                        radius: self.rig.dir_lights[i as usize].radius,
                    }
                }
            };
        }

        // bake ids (Awake: SetDataToShaders(clear, clear))
        out.probe_bake_ids = [[0.0; 4]; 6];
        out.lightmap_bake_ids = [[0.0; 4]; 6];
        for bk in &self.bakes {
            match bk {
                BakeRt::Single {
                    bake_id,
                    mix_type,
                    intensity,
                    probe_intensity,
                    entries,
                    regs,
                } => {
                    let e = &mut self.bake_scratch;
                    e.clear();
                    e.extend(entries.iter().zip(regs).map(|(&(id, i, p), &r)| {
                        (entry_color(&out.id_colors, &out.entry_raw, id, r), i, p)
                    }));
                    let (lm, pr) =
                        apply::lightmap_light(e, *mix_type, *intensity, *probe_intensity);
                    out.lightmap_bake_ids[bake_id - 1] = lm;
                    out.probe_bake_ids[bake_id - 1] = pr;
                }
                BakeRt::Normalized {
                    max_total,
                    entries,
                    regs,
                } => {
                    let e = &mut self.bake_scratch;
                    e.clear();
                    e.extend(entries.iter().zip(regs).map(|(&(id, _, i, w), &r)| {
                        (entry_color(&out.id_colors, &out.entry_raw, id, r), i, w)
                    }));
                    let lmb = &mut out.lightmap_bake_ids;
                    let prb = &mut out.probe_bake_ids;
                    apply::lightmap_lights(e, *max_total, |k, lm, pr| {
                        let b = entries[k].1;
                        if (1..=6).contains(&b) {
                            lmb[b - 1] = lm;
                            prb[b - 1] = pr;
                        }
                    });
                }
            }
        }

        let active_tint = self
            .tint_active
            .get(
                self.tint_active
                    .partition_point(|a| a.0 <= t)
                    .saturating_sub(1),
            )
            .and_then(|a| a.1);
        out.background_tint = active_tint.and_then(|k| {
            let d = &self.tints[k];
            if !d
                .ids
                .iter()
                .any(|&(id, _)| valid_id(id) && out.id_set[id as usize])
            {
                return None;
            }
            if d.direct {
                // BloomPrePassBackgroundColorsGradientTintColorWithLightIds: the color verbatim
                let c = entry_color(&out.id_colors, &out.entry_raw, d.ids[0].0, d.entries[0]);
                return Some([c[0], c[1], c[2]]);
            }
            let mut c = d.mix.process(
                d.ids
                    .iter()
                    .zip(&d.entries)
                    .map(|(&(id, w), &e)| (entry_color(&out.id_colors, &out.entry_raw, id, e), w)),
            );
            if d.use_grayscale {
                let mc = c[0].max(c[1]).max(c[2]);
                let k = d.grayscale_factor.clamp(0.0, 1.0);
                for x in c.iter_mut().take(3) {
                    *x += (mc - *x) * k;
                }
            }
            Some([c[0], c[1], c[2]])
        });
    }
}

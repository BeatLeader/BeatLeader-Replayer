use super::*;

/// ContinuousFireEffect / BurstFireEffect.
pub(super) struct FireFx {
    pub(super) burst: bool,
    pub(super) fade_in: f32,
    pub(super) fade_out: f32,
    pub(super) sustain: f32,
    pub(super) flip_sustain: Option<Vec<[f32; 4]>>,
    pub(super) bloom_sustain: Option<Vec<[f32; 4]>>,
    pub(super) flip_fade_out: Option<Vec<[f32; 4]>>,
    pub(super) bloom_fade_out: Option<Vec<[f32; 4]>>,
    pub(super) bloom_mul: f32,
    pub(super) use_emission: bool,
    pub(super) point_light: [f32; 4],
    /// Continuous: end = the next event; burst: start + _fadeOutDuration.
    pub(super) segments: Vec<(f32, f32)>,
    pub(super) toggled: Vec<(u32, u32)>,
    pub(super) flip_slots: Vec<u32>,
    pub(super) bloom_slots: Vec<u32>,
    pub(super) fixture_slots: Vec<u32>,
    /// (segment, flipbook alpha, bloom alpha, active)
    pub(super) last: Option<(i32, f32, f32, bool)>,
}

impl FireFx {
    /// (segment, flipbook alpha, bloom alpha, running)
    pub(super) fn state(&self, now: f32) -> (i32, f32, f32, bool) {
        let idx = self
            .segments
            .iter()
            .rposition(|s| s.0 <= now)
            .map_or(-1, |i| i as i32);
        if idx < 0 {
            return (-1, 0.0, 0.0, false);
        }
        let (start, end) = self.segments[idx as usize];
        let curve = |c: &Option<Vec<[f32; 4]>>, t: f32, d: f32| {
            c.as_ref().map_or(d, |k| tubes::eval_curve(k, t))
        };
        if self.burst {
            let prog = (now - start) / self.fade_out.max(1e-6);
            if prog > 1.0 {
                return (idx, 0.0, 0.0, false);
            }
            return (
                idx,
                curve(&self.flip_fade_out, prog, 1.0),
                curve(&self.bloom_fade_out, prog, 0.0),
                true,
            );
        }
        if now > end {
            return (idx, 0.0, 0.0, false);
        }
        let inv = |a: f32, b: f32, v: f32| {
            if b <= a {
                if v >= b {
                    1.0
                } else {
                    0.0
                }
            } else {
                ((v - a) / (b - a)).clamp(0.0, 1.0)
            }
        };
        let t = inv(start, (start + self.fade_in).min(end), now);
        let t2 = 1.0 - inv((end - self.fade_out).max(start), end, now);
        let out_quad = 1.0 - (1.0 - t) * (1.0 - t);
        let in_out = if t2 < 0.5 {
            2.0 * t2 * t2
        } else {
            1.0 - 2.0 * (1.0 - t2) * (1.0 - t2)
        };
        let env = out_quad * in_out;
        let st = (now - start) / self.sustain.max(1e-6);
        (
            idx,
            env * curve(&self.flip_sustain, st, 1.0),
            env * curve(&self.bloom_sustain, st, 1.0),
            true,
        )
    }
}

/// (effect id, flipbook / bloom / pointLight / emissionColor)
pub(super) fn fire_roles(extras: &Value) -> impl Iterator<Item = (i64, &str)> {
    extras["fire"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r["id"].as_i64()?, r["role"].as_str()?)))
}

/// FireEffect.SetInitialValues: _pointLightColor · the start bloom alpha (ContinuousFireEffect: 0,
/// BurstFireEffect: _bloomFadeOutCurve.Evaluate(1)).
pub(super) fn fire_start_values(extras: &[Value]) -> HashMap<i64, [f32; 4]> {
    let mut out = HashMap::new();
    for ex in extras {
        let fe = &ex["fireEffect"];
        let Some(id) = fe["id"].as_i64() else {
            continue;
        };
        let bloom = if fe["type"].as_str() == Some("burst") {
            tubes::curve(&fe["bloomFadeOutCurve"]).map_or(0.0, |k| tubes::eval_curve(&k, 1.0))
        } else {
            0.0
        };
        // the serialized default: Color.yellow
        let yellow = [1.0, 0.921_568_6, 0.015_686_275, 1.0];
        let plc = [0, 1, 2, 3].map(|i| {
            fe["pointLightColor"]
                .get(i)
                .and_then(Value::as_f64)
                .map_or(yellow[i], |v| v as f32)
        });
        out.insert(id, plc.map(|c| c * bloom));
    }
    out
}

impl EnvScene {
    pub fn fire_debug(&self, now: f32) -> Vec<String> {
        self.fires
            .iter()
            .enumerate()
            .map(|(i, fx)| {
                let st = fx.state(now);
                let near: Vec<(f32, f32)> = fx.segments.iter().copied().filter(|s| s.0 <= now + 2.0 && s.1 >= now - 2.0).collect();
                format!("fire {i} burst {} state {st:?} segments near {near:?} flip slots {} bloom slots {}", fx.burst, fx.flip_slots.len(), fx.bloom_slots.len())
            })
            .collect()
    }

    /// HandleColorChangeBeatmapEvent: brightness > 0 starts a continuous effect that runs to the
    /// next event, 0 stops it; a burst is a one-shot of _fadeOutDuration that ignores events while
    /// it runs. Call after binding a show.
    pub fn set_fire_events(
        &mut self,
        events: &[(i32, Vec<bsr_game::lights::FireColorEvent>)],
        song_end: f32,
    ) {
        self.fires.clear();
        let groups = self.lighting["groups"].clone();
        let start_of = |g: i64| {
            groups
                .as_array()
                .into_iter()
                .flatten()
                .find(|x| x["groupId"].as_i64() == Some(g))
                .and_then(|x| x["startLightId"].as_i64())
        };
        let num = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        for ex in &self.extras {
            let fe = &ex["fireEffect"];
            let Some(id) = fe["id"].as_i64() else {
                continue;
            };
            let stream = match start_of(fe["groupId"].as_i64().unwrap_or(-1)) {
                Some(s) => (s + fe["elementId"].as_i64().unwrap_or(0)) as i32,
                None => fe["lightId"].as_i64().unwrap_or(-1) as i32,
            };
            let burst = fe["type"].as_str() == Some("burst");
            let fade_out = num(&fe["fadeOutDuration"], 1.0);
            let evs: &[bsr_game::lights::FireColorEvent] =
                events.iter().find(|e| e.0 == stream).map_or(&[], |e| &e.1);
            let mut segments = Vec::new();
            if burst {
                let mut last_end = f32::NEG_INFINITY;
                for e in evs {
                    if e.brightness > 0.0 && e.time >= last_end {
                        segments.push((e.time, e.time + fade_out));
                        last_end = e.time + fade_out;
                    }
                }
            } else {
                let mut enabled = false;
                for (i, e) in evs.iter().enumerate() {
                    if e.brightness <= 0.0 {
                        enabled = false;
                    } else if !enabled {
                        enabled = true;
                        segments.push((e.time, evs.get(i + 1).map_or(song_end, |n| n.time)));
                    }
                }
            }
            let yellow = [1.0, 0.921_568_6, 0.015_686_275, 1.0];
            let mut fx = FireFx {
                burst,
                fade_in: num(&fe["fadeInDuration"], 1.0),
                fade_out,
                sustain: num(&fe["sustainDuration"], 1.0),
                flip_sustain: tubes::curve(&fe["flipbookSustainCurve"]),
                bloom_sustain: tubes::curve(&fe["bloomSustainCurve"]),
                flip_fade_out: tubes::curve(&fe["flipbookFadeOutCurve"]),
                bloom_fade_out: tubes::curve(&fe["bloomFadeOutCurve"]),
                bloom_mul: num(&fe["bloomIntensityMultiplier"], 1.0),
                use_emission: fe["useEmissionColor"].as_bool() == Some(true),
                point_light: [0, 1, 2, 3].map(|i| {
                    fe["pointLightColor"]
                        .get(i)
                        .and_then(Value::as_f64)
                        .map_or(yellow[i], |v| v as f32)
                }),
                segments,
                toggled: Vec::new(),
                flip_slots: Vec::new(),
                bloom_slots: Vec::new(),
                fixture_slots: Vec::new(),
                last: None,
            };
            let inst = &self.instances[0];
            for (n2, ex2) in self.extras.iter().enumerate() {
                for (rid, role) in fire_roles(ex2) {
                    if rid != id {
                        continue;
                    }
                    let Some(&p) = inst.pos.get(&(n2 as u32)) else {
                        continue;
                    };
                    let slots: Vec<u32> = (p..inst.end[p as usize])
                        .filter_map(|q| inst.slot[q as usize])
                        .collect();
                    match role {
                        "flipbook" => {
                            fx.toggled.push((0, p));
                            fx.flip_slots.extend(slots);
                        }
                        "bloom" => {
                            fx.toggled.push((0, p));
                            fx.bloom_slots.extend(slots);
                        }
                        "pointLight" if !fx.use_emission => fx.fixture_slots.extend(slots),
                        "emissionColor" if fx.use_emission => fx.fixture_slots.extend(slots),
                        _ => {}
                    }
                }
            }
            self.fires.push(fx);
        }
    }
}

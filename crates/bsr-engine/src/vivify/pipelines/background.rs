use super::*;

/// A draw shown before its compile finished gets its pipeline synchronously that frame.
pub(in crate::vivify) struct Background {
    pub(in crate::vivify) a: crate::async_pipelines::AsyncPipelines,
    pub(in crate::vivify) queue: std::collections::VecDeque<PipeKey>,
    pub(in crate::vivify) inflight: HashMap<String, PipeKey>,
    pub(in crate::vivify) limit: usize,
    pub(in crate::vivify) since: f64,
    /// Firefox's compiles hold up frames: nothing starts in the background
    pub(in crate::vivify) passive: bool,
}

#[derive(Default)]
pub(in crate::vivify) struct PipelineEvents {
    started: usize,
    pub(in crate::vivify) resolved: usize,
    failed: usize,
    late: Vec<(f32, String, &'static str)>,
    done_ms: Option<f64>,
    holds: usize,
    held_ms: f64,
}

const HOLD_LIMIT_MS: f64 = 5000.0;

impl VivifyRenderer {
    /// Synchronous compiles stall the browser for seconds: a seek's frame waits up to
    /// [`HOLD_LIMIT_MS`].
    pub fn hold(&mut self, device: &wgpu::Device, t: f32) -> bool {
        let jumped = (t - self.hold_last).abs() > 0.5;
        self.hold_last = t;
        let Some(now) = self.background.as_ref().map(|bg| bg.a.now_ms()) else {
            self.hold_keys = None;
            return false;
        };
        if jumped {
            let need: Vec<PipeKey> = self
                .keys_shown_at(t)
                .into_iter()
                .filter(|k| !self.pipelines.contains_key(k) && !self.failed_pipelines.contains(k))
                .collect();
            if !need.is_empty() {
                let mut bg = self.background.take().unwrap();
                for k in &need {
                    if let Some(i) = bg.queue.iter().position(|q| q == k) {
                        bg.queue.remove(i);
                    } else if bg.inflight.values().any(|q| q == k) {
                        continue;
                    }
                    bg.a.prime_own(true);
                    let _stand_in = self.create_pipeline(device, k);
                    self.prime_geo(device, k.program);
                    bg.a.prime_own(false);
                    let label = self.pipeline_label(k);
                    bg.inflight.insert(label, k.clone());
                    self.pipe_events.started += 1;
                }
                self.background = Some(bg);
                self.pipe_events.holds += 1;
                self.hold_keys = Some((need, now));
            }
        }
        let Some((keys, since)) = self.hold_keys.take() else {
            return false;
        };
        self.pump_pipelines(device);
        let left: Vec<PipeKey> = keys
            .into_iter()
            .filter(|k| !self.pipelines.contains_key(k) && !self.failed_pipelines.contains(k))
            .collect();
        if left.is_empty() || now - since > HOLD_LIMIT_MS {
            self.pipe_events.held_ms += now - since;
            self.report_background();
            return false;
        }
        self.hold_keys = Some((left, since));
        true
    }

    pub(in crate::vivify) fn pump_pipelines(&mut self, device: &wgpu::Device) {
        let Some(mut bg) = self.background.take() else {
            return;
        };
        let counts = self.pipe_events.started + self.pipe_events.resolved + self.pipe_events.failed;
        for label in bg.a.take_resolved() {
            if let Some(key) = bg.inflight.remove(&label) {
                self.pipe_events.resolved += 1;
                self.pipeline_for(device, &key);
            }
        }
        let failures = bg.a.take_own_failures();
        if !failures.is_empty() {
            let failed: Vec<String> = bg
                .inflight
                .keys()
                .filter(|l| failures.lines().any(|f| f.starts_with(&format!("{l}: "))))
                .cloned()
                .collect();
            for label in failed {
                let key = bg.inflight.remove(&label).unwrap();
                let msg = failures
                    .lines()
                    .find(|f| f.starts_with(&format!("{label}: ")))
                    .map(|f| f[label.len() + 2..].to_string())
                    .unwrap_or_default();
                self.drop_pipeline(&key, &msg);
                self.pipe_events.failed += 1;
            }
        }
        while !bg.passive && (bg.limit == 0 || bg.inflight.len() < bg.limit) {
            let Some(key) = bg.queue.pop_front() else {
                break;
            };
            let stale = key.target == TargetKind::Main && key.samples != self.samples;
            if stale || self.pipelines.contains_key(&key) || self.failed_pipelines.contains(&key) {
                continue;
            }
            bg.a.prime_own(true);
            let _stand_in = self.create_pipeline(device, &key);
            self.prime_geo(device, key.program);
            bg.a.prime_own(false);
            let label = self.pipeline_label(&key);
            bg.inflight.insert(label, key);
            self.pipe_events.started += 1;
        }
        let changed =
            self.pipe_events.started + self.pipe_events.resolved + self.pipe_events.failed
                != counts;
        if bg.queue.is_empty() && bg.inflight.is_empty() {
            self.pipe_events.done_ms = Some(bg.a.now_ms() - bg.since);
            self.report_background();
        } else {
            self.background = Some(bg);
            if changed {
                self.report_background();
            }
        }
    }

    pub(in crate::vivify) fn note_late(&mut self, key: &PipeKey, t: f32) {
        if self.failed_pipelines.contains(key) {
            return;
        }
        let state = match self.background.as_mut() {
            Some(bg) => {
                if let Some(i) = bg.queue.iter().position(|k| k == key) {
                    bg.queue.remove(i);
                    "queued"
                } else if let Some(label) = bg
                    .inflight
                    .iter()
                    .find(|(_, k)| *k == key)
                    .map(|(l, _)| l.clone())
                {
                    bg.inflight.remove(&label);
                    "compiling"
                } else {
                    "first use"
                }
            }
            None => "first use",
        };
        let mut who: Vec<String> = Vec::new();
        for d in self.draws.iter().filter(|d| d.program == key.program) {
            let name = format!(
                "{}@{}",
                self.pack.tables.materials[d.material].name,
                self.show
                    .prefabs
                    .get(d.instance)
                    .map_or("?", |p| p.asset.as_str())
            );
            if !who.contains(&name) && who.len() < 4 {
                who.push(name);
            }
        }
        let shader = format!(
            "{} {:?} [{}]",
            self.pack.tables.programs[key.program].shader,
            key.target,
            who.join(", ")
        );
        self.pipe_events.late.push((t, shader, state));
        self.report_background();
    }

    fn report_background(&mut self) {
        let e = &self.pipe_events;
        let late: Vec<String> = e
            .late
            .iter()
            .take(40)
            .map(|(t, s, st)| format!("{t:.2} s {s} ({st})"))
            .collect();
        let v = serde_json::json!({
            "started": e.started,
            "resolved": e.resolved,
            "failed": e.failed,
            "left": self.background.as_ref().map_or(0, |b| b.queue.len() + b.inflight.len()),
            "doneMs": e.done_ms.map(|m| m.round()),
            "late": e.late.len(),
            "lateKeys": late,
            "holds": e.holds,
            "heldMs": e.held_ms.round(),
        });
        if let Some(o) = self.load_report.as_object_mut() {
            o.insert("background".into(), v);
        }
    }
}

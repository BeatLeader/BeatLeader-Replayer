use super::json::Obj;
use super::props::{v2_path_alias, v2_track_aliases, PathProp, Prop};
use super::{
    bpm_at, json, Easing, Heck, ParentAssign, PathEvent, PointType, PropEvent, StartTransform,
    PLAYER_HEAD, PLAYER_LEFT, PLAYER_RIGHT, PLAYER_ROOT,
};
use bsr_format::beatmap::CustomEvent;
use bsr_format::BpmTimeline;
use serde_json::value::RawValue;
use serde_json::Value;

impl Heck {
    /// `first`: the file index of `events[0]` (AssignTrackParent ties keep file order).
    pub fn add_events(&mut self, events: &[CustomEvent], first: usize, timeline: &BpmTimeline) {
        let v2 = self.v2;
        let key = |v2_key: &'static str, v3_key: &'static str| if v2 { v2_key } else { v3_key };
        for (ord, ev) in events.iter().enumerate().map(|(i, e)| (first + i, e)) {
            let Some(data) = ev.data.as_deref() else {
                continue;
            };
            let Some(obj) = json::object(data.get()) else {
                continue;
            };
            let t = timeline.beat_to_time(ev.beat);
            match ev.kind.as_str() {
                "AssignFogTrack" if v2 => {
                    if let Some(name) = obj.get("_track").and_then(|r| json::string(r)) {
                        let id = self.track(&name);
                        self.fog.push((t, id));
                        self.event_count += 1;
                    }
                }
                "AssignTrackParent" => {
                    let children = obj
                        .get(key("_childrenTracks", "childrenTracks"))
                        .map(|r| json::track_names(r))
                        .unwrap_or_default();
                    let Some(parent) = obj
                        .get(key("_parentTrack", "parentTrack"))
                        .and_then(|r| json::string(r))
                    else {
                        continue;
                    };
                    // ParentObject.Init throws "How could a track contain itself?"
                    if children.is_empty() || children.iter().any(|c| *c == parent) {
                        continue;
                    }
                    let parent_id = self.track(&parent);
                    let get = |k: &str| obj.get(k).copied();
                    let start = if v2 {
                        StartTransform {
                            position: get("_position").and_then(json::vec3),
                            rotation: get("_rotation").and_then(json::quat),
                            local_rotation: get("_localRotation").and_then(json::quat),
                            scale: get("_scale").and_then(json::vec3),
                            local_position: None,
                        }
                    } else {
                        StartTransform {
                            position: get("position").and_then(json::vec3),
                            local_position: get("localPosition").and_then(json::vec3),
                            rotation: get("rotation").and_then(json::quat),
                            local_rotation: get("localRotation").and_then(json::quat),
                            scale: get("scale").and_then(json::vec3),
                        }
                    };
                    let wps = get(key("_worldPositionStays", "worldPositionStays"))
                        .and_then(json::bool)
                        .unwrap_or(false);
                    let a = ParentAssign {
                        t,
                        parent: parent_id,
                        world_position_stays: wps,
                        start,
                        ord: ord as u32,
                    };
                    for c in &children {
                        let cid = self.track(c);
                        self.parents.entry(cid).or_default().push(a.clone());
                    }
                    self.event_count += 1;
                }
                "AssignPlayerToTrack" => {
                    let Some(name) = obj
                        .get(key("_track", "track"))
                        .and_then(|r| json::string(r))
                    else {
                        continue;
                    };
                    let target = match obj
                        .get(key("_target", "target"))
                        .and_then(|r| json::string(r))
                        .as_deref()
                    {
                        None => PLAYER_ROOT,
                        Some("Root") => PLAYER_ROOT,
                        Some("Head") => PLAYER_HEAD,
                        Some("LeftHand") => PLAYER_LEFT,
                        Some("RightHand") => PLAYER_RIGHT,
                        Some(_) => continue,
                    };
                    let id = self.track(&name);
                    self.player[target].push((t, id));
                    self.event_count += 1;
                }
                "AnimateTrack" | "AssignPathAnimation" => self.add_coroutine_event(
                    &obj,
                    data,
                    ev.kind == "AssignPathAnimation",
                    t,
                    ev.beat,
                    timeline,
                ),
                "AnimateComponent" if !v2 => {
                    self.add_component_event(&obj, data, t, ev.beat, timeline)
                }
                _ => {}
            }
        }
    }

    pub fn finish_events(&mut self) {
        for s in &mut self.slots {
            s.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        self.event_times = self
            .slots
            .iter()
            .enumerate()
            .flat_map(|(i, s)| s.events.iter().map(move |e| (e.t, i as u32)))
            .collect();
        self.event_times.sort_by(|a, b| a.0.total_cmp(&b.0));
        for s in &mut self.path_slots {
            s.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        for list in self.parents.values_mut() {
            list.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.ord.cmp(&b.ord)));
        }
        for list in self.player.iter_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        self.fog.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// HeckCoroutineEventData: every non-excluded key resolved against the property registry
    pub(super) fn add_coroutine_event(
        &mut self,
        obj: &Obj,
        raw: &RawValue,
        path: bool,
        t: f32,
        beat: f32,
        timeline: &BpmTimeline,
    ) {
        let v2 = self.v2;
        let k = |v2_key: &'static str, v3_key: &'static str| if v2 { v2_key } else { v3_key };
        let names = obj
            .get(k("_track", "track"))
            .map(|r| json::track_names(r))
            .unwrap_or_default();
        if names.is_empty() {
            return;
        }
        // CoroutineEvent.StartEventCoroutine: 60 · beats / currentBpm
        let beats = obj
            .get(k("_duration", "duration"))
            .and_then(|r| json::f32(r))
            .unwrap_or(0.0);
        let dur = (60.0 * beats as f64 / bpm_at(timeline, beat) as f64).max(0.0) as f32;
        let easing = match obj
            .get(k("_easing", "easing"))
            .and_then(|r| json::string(r))
        {
            None => Easing::Linear,
            Some(e) => match Easing::parse(&e) {
                Some(e) => e,
                // GetStringToEnum throws: the event is lost
                None => {
                    self.malformed(raw);
                    return;
                }
            },
        };
        let repeat = if v2 {
            0
        } else {
            obj.get("repeat")
                .and_then(|r| json::int(r))
                .unwrap_or(0)
                .max(0) as u32
        };
        const EXCLUDED: [&str; 7] = [
            "_track",
            "_duration",
            "_easing",
            "track",
            "duration",
            "easing",
            "repeat",
        ];
        let mut props: Vec<(Prop, Option<u32>)> = Vec::new();
        let mut paths: Vec<(PathProp, Option<u32>)> = Vec::new();
        for (key, &value) in obj {
            let key: &str = key;
            if EXCLUDED.contains(&key) {
                continue;
            }
            if path {
                let prop = if v2 {
                    v2_path_alias(key)
                } else {
                    PathProp::ALL.iter().copied().find(|p| p.v3_name() == key)
                };
                let Some(p) = prop else { continue };
                match self.def(value, p.ty()) {
                    Ok(d) => paths.push((p, d)),
                    Err(()) => {
                        self.malformed(raw);
                        return;
                    }
                }
            } else {
                let list: Vec<Prop> = if v2 {
                    v2_track_aliases(key).to_vec()
                } else {
                    Prop::ALL
                        .iter()
                        .copied()
                        .filter(|p| p.v3_name() == Some(key))
                        .collect()
                };
                let mut first: Option<(PointType, Option<u32>)> = None;
                for p in list {
                    let d = match first {
                        Some((ty, Some(i)))
                            if ty == p.ty() && value.get().trim_start().starts_with('[') =>
                        {
                            self.defs.push(self.defs[i as usize].clone());
                            Ok(Some(self.defs.len() as u32 - 1))
                        }
                        _ => self.def(value, p.ty()),
                    };
                    match d {
                        Ok(d) => {
                            first.get_or_insert((p.ty(), d));
                            props.push((p, d));
                        }
                        Err(()) => {
                            self.malformed(raw);
                            return;
                        }
                    }
                }
            }
        }
        for n in &names {
            let track = self.track(n);
            for &(p, def) in &props {
                let s = self.slot(track, p);
                self.slots[s as usize].events.push(PropEvent {
                    t,
                    dur,
                    easing,
                    repeat,
                    def,
                });
            }
            for &(p, def) in &paths {
                let s = self.path_slot(track, p);
                self.path_slots[s as usize].events.push(PathEvent {
                    t,
                    dur,
                    easing,
                    def,
                });
            }
        }
        self.event_count += 1;
    }

    /// ChromaAnimateComponentData: {track, duration, easing, BloomFogEnvironment: {field: points}
    pub(super) fn add_component_event(
        &mut self,
        obj: &Obj,
        raw: &RawValue,
        t: f32,
        beat: f32,
        timeline: &BpmTimeline,
    ) {
        let names = obj
            .get("track")
            .map(|r| json::track_names(r))
            .unwrap_or_default();
        if names.is_empty() {
            return;
        }
        let beats = obj
            .get("duration")
            .and_then(|r| json::f32(r))
            .unwrap_or(0.0);
        let dur = (60.0 * beats as f64 / bpm_at(timeline, beat) as f64).max(0.0) as f32;
        let easing = obj
            .get("easing")
            .and_then(|r| json::string(r))
            .and_then(|e| Easing::parse(&e))
            .unwrap_or(Easing::Linear);
        let fields: [(&str, &str, Prop); 6] = [
            (
                "BloomFogEnvironment",
                "attenuation",
                Prop::CompFogAttenuation,
            ),
            ("BloomFogEnvironment", "offset", Prop::CompFogOffset),
            ("BloomFogEnvironment", "startY", Prop::CompFogStartY),
            ("BloomFogEnvironment", "height", Prop::CompFogHeight),
            (
                "TubeBloomPrePassLight",
                "colorAlphaMultiplier",
                Prop::CompTubeColorAlphaMul,
            ),
            (
                "TubeBloomPrePassLight",
                "bloomFogIntensityMultiplier",
                Prop::CompTubeBloomFogMul,
            ),
        ];
        let components = ["BloomFogEnvironment", "TubeBloomPrePassLight"]
            .map(|c| obj.get(c).and_then(|r| json::object(r.get())));
        let mut props = Vec::new();
        for (comp, field, prop) in fields {
            let c = &components[usize::from(comp == "TubeBloomPrePassLight")];
            let Some(v) = c.as_ref().and_then(|c| c.get(field).copied()) else {
                continue;
            };
            match self.def(v, PointType::Float) {
                Ok(d) => props.push((prop, d)),
                Err(()) => {
                    self.malformed(raw);
                    return;
                }
            }
        }
        for n in &names {
            let track = self.track(n);
            for &(p, def) in &props {
                let s = self.slot(track, p);
                self.slots[s as usize].events.push(PropEvent {
                    t,
                    dur,
                    easing,
                    repeat: 0,
                    def,
                });
            }
        }
        self.event_count += 1;
    }

    pub(super) fn malformed(&mut self, raw: &RawValue) {
        self.malformed_events += 1;
        if self.malformed_example.is_none() {
            let text = serde_json::from_str::<Value>(raw.get())
                .map(|v| v.to_string())
                .unwrap_or_default();
            self.malformed_example = Some(text.chars().take(400).collect());
        }
    }
}

use crate::hooks::{warn, Clock};
use crate::{Error, Player};
use serde_json::json;

pub(crate) fn custom_kind(kind: &str) -> Result<bsr_engine::vivify::CustomKind, Error> {
    bsr_engine::vivify::CustomKind::parse(kind)
        .ok_or_else(|| Error::new(&format!("unknown custom model kind {kind:?}")))
}

impl Player {
    pub(crate) fn vivify_captures(&mut self, time: f64, width: u32, height: u32) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let mut target: Option<(wgpu::Texture, wgpu::TextureView)> = None;
        for _ in 0..16 {
            let Some(tc) = self
                .renderer
                .vivify
                .as_mut()
                .and_then(|v| v.pending_capture(time as f32, 1.0 / 60.0))
            else {
                return;
            };
            let tc = tc as f64;
            session.game.frame(tc, &mut session.frame);
            if let Some((show, lf)) = &mut session.lights {
                show.frame(tc, lf);
                if let Some(heck) = session.game.level().heck.as_deref() {
                    show.frame_tracks(heck, session.game.track_frame(), lf);
                }
                self.renderer
                    .apply_light_frame(&self.gpu.queue, show.rig(), lf);
            }
            self.renderer.objects.update(
                &self.gpu.device,
                &self.gpu.queue,
                session.game.level(),
                &session.frame,
            );
            if let Some(vivify) = self.renderer.vivify.as_mut() {
                vivify.set_tracks(session.game.level(), session.game.track_frame(), tc as f32);
            }
            let (w, h) = (width.max(1), height.max(1));
            let (_, view) = target.get_or_insert_with(|| {
                let t = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify capture"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.renderer.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let v = t.create_view(&Default::default());
                (t, v)
            });
            self.renderer
                .render(&self.gpu.device, &self.gpu.queue, view, w, h, tc as f32);
        }
    }

    pub fn set_local_player_name(&mut self, name: Option<&str>) {
        self.renderer.set_local_player_name(name);
    }

    pub fn vivify_reload(&mut self) {
        let Some(session) = &self.session else {
            self.keep_vivify = false;
            return;
        };
        if self.renderer.vivify.is_none() {
            return;
        }
        self.renderer.set_vivify(None);
        self.vivify_load = None;
        self.vivify = bsr_engine::vivify::request(&session.map);
    }

    pub fn custom_begin(&mut self, kind: &str, bytes: Vec<u8>) -> Result<(), Error> {
        use bsr_engine::vivify::CustomKind;
        use bsr_game::vivify::{AssignEvent, PrefabSlot, VivifyShow};
        let kind = custom_kind(kind)?;
        let pack = bsr_engine::vivify::Pack::from_vec(bytes).map_err(|e| Error::new(&e))?;
        let t = &pack.tables;
        let held = match kind {
            CustomKind::Saber => t.saber.is_some(),
            CustomKind::Note => t.note.is_some(),
            CustomKind::Wall => t.wall.is_some(),
        };
        if !held {
            return Err(Error::new(&format!("pack is not a custom {}", kind.noun())));
        }
        let mut show = VivifyShow::default();
        if let Some(info) = &t.saber {
            for asset in &info.auxiliary {
                show.prefabs.push(bsr_game::vivify::PrefabEvent {
                    time: 0.0,
                    asset: asset.clone(),
                    id: None,
                    tracks: Vec::new(),
                    transform: Default::default(),
                    destroyed: None,
                });
            }
            for (hand, slot) in [PrefabSlot::SaberA, PrefabSlot::SaberB]
                .into_iter()
                .enumerate()
            {
                if let Some(side) = &info.sides[hand] {
                    show.assigns.push(AssignEvent {
                        time: 0.0,
                        ord: hand as u32,
                        slot,
                        tracks: Vec::new(),
                        asset: Some(side.clone()),
                        single: true,
                        trail: None,
                    });
                }
            }
        }
        let mut load = bsr_engine::vivify::VivifyLoad::new(
            &self.gpu.device,
            &self.gpu.queue,
            show,
            pack,
            &self.renderer,
        );
        load.prime_first_frame(true);
        self.custom_load[kind as usize] = Some(Box::new(load));
        Ok(())
    }

    pub fn custom_step(&mut self, kind: &str, ms: f64) -> Result<u32, Error> {
        let kind = custom_kind(kind)?;
        let load = self.custom_load[kind as usize]
            .as_mut()
            .ok_or_else(|| Error::new(&format!("no custom {} loading", kind.noun())))?;
        load.set_time(self.vivify_time);
        let clock = Clock::new();
        if !load.step(
            &self.gpu.device,
            &self.gpu.queue,
            self.renderer.async_pipelines(),
            &|| clock.elapsed(),
            ms,
        ) {
            return Ok(if load.waiting() { 1 } else { 0 });
        }
        let mut renderer = self.custom_load[kind as usize].take().unwrap().finish();
        renderer.keep_game_parts_without_draws();
        if !renderer.has_model_draws() {
            return Err(Error::new(&format!(
                "the {} has no drawable model on this device: {}",
                kind.noun(),
                renderer.report
            )));
        }
        self.renderer.set_custom(kind, Some(renderer));
        Ok(2)
    }

    pub fn custom_cancel(&mut self, kind: &str) -> Result<(), Error> {
        self.custom_load[custom_kind(kind)? as usize] = None;
        Ok(())
    }

    pub fn custom_clear(&mut self, kind: &str) -> Result<(), Error> {
        let kind = custom_kind(kind)?;
        self.custom_load[kind as usize] = None;
        self.renderer.set_custom(kind, None);
        Ok(())
    }

    pub fn custom_report(&self, kind: &str) -> Result<String, Error> {
        let kind = custom_kind(kind)?;
        Ok(self.renderer.custom[kind as usize]
            .as_ref()
            .map_or_else(|| "null".into(), |v| v.model_report().to_string()))
    }

    pub fn vivify_request(&self) -> String {
        match &self.vivify {
            Some((_, req)) => {
                let has = |n: &str| self.incoming.map.resolve(n).is_some();
                serde_json::json!({
                    "request": req,
                    "bundles": {"windows": has("bundleWindows2021.vivify"), "android": has("bundleAndroid2021.vivify")},
                })
                .to_string()
            }
            None => "null".into(),
        }
    }

    pub fn vivify_begin(&mut self, pack: Vec<u8>) -> Result<(), Error> {
        let (show, _) = self
            .vivify
            .take()
            .ok_or_else(|| Error::new("no Vivify request for this session"))?;
        let pack = bsr_engine::vivify::Pack::from_vec(pack).map_err(|e| Error::new(&e))?;
        self.vivify_load = Some(Box::new(bsr_engine::vivify::VivifyLoad::new(
            &self.gpu.device,
            &self.gpu.queue,
            show,
            pack,
            &self.renderer,
        )));
        Ok(())
    }

    pub fn vivify_step(&mut self, ms: f64) -> Result<u32, Error> {
        let load = self
            .vivify_load
            .as_mut()
            .ok_or_else(|| Error::new("no Vivify load"))?;
        load.set_time(self.vivify_time);
        let clock = Clock::new();
        let now = || clock.elapsed();
        if !load.step(
            &self.gpu.device,
            &self.gpu.queue,
            self.renderer.async_pipelines(),
            &now,
            ms,
        ) {
            return Ok(if load.waiting() { 1 } else { 0 });
        }
        let vivify = self.vivify_load.take().unwrap().finish();
        for line in &vivify.limit_skipped {
            warn(&format!("Vivify: {line}"));
        }
        self.renderer.set_vivify(Some(vivify));
        Ok(2)
    }

    pub fn vivify_controlled(&self) -> String {
        match &self.renderer.objects.vivify {
            Some(v) => {
                let (trails, sabers, notes) = v.overrides();
                let mut keys: Vec<&str> = Vec::new();
                if trails {
                    keys.extend([
                        "trailType",
                        "trailLength",
                        "gameTrailLength",
                        "trailWidth",
                        "tipTrail",
                        "goodTdColor",
                        "badTdColor",
                    ]);
                }
                if sabers {
                    keys.push("saberWidth");
                }
                if notes {
                    keys.push("notes");
                }
                serde_json::json!({ "trails": trails, "sabers": sabers, "notes": notes, "settings": keys }).to_string()
            }
            None => "null".into(),
        }
    }

    pub fn vivify_report(&self) -> String {
        match &self.renderer.vivify {
            Some(v) => {
                serde_json::json!({ "report": v.report, "log": v.log, "load": v.load_report })
                    .to_string()
            }
            None => "null".into(),
        }
    }

    pub fn vivify_video_frames(&self) -> String {
        let Some(vivify) = &self.renderer.vivify else {
            return "[]".into();
        };
        serde_json::Value::Array(
            vivify
                .video_frames()
                .iter()
                .map(|f| json!([f.video, f.texture, f.time, f.playing]))
                .collect(),
        )
        .to_string()
    }

    pub fn vivify_video_clip(&self, video: usize) -> Option<Vec<u8>> {
        self.renderer
            .vivify
            .as_ref()?
            .video_clip(video)
            .map(|(_, d)| d.to_vec())
    }

    pub fn vivify_video_clip_type(&self, video: usize) -> Option<String> {
        self.renderer
            .vivify
            .as_ref()?
            .video_clip(video)
            .map(|(c, _)| c.container.clone())
    }
}

use crate::incoming::Incoming;
use crate::session::{apply_effects_filter, view_data, Session, Setup, SetupStage};
use crate::{Error, Player};
use bsr_format::package::LoadedMap;
use bsr_game::{JumpSetting, LightShowSetup, ViewOptions};

pub(crate) struct Staged {
    pub(crate) incoming: Incoming,
    pub(crate) session: Option<Box<Session>>,
    pub(crate) setup: Option<Box<Setup>>,
    pub(crate) light_setup: Option<LightShowSetup>,
    pub(crate) preview: Option<bool>,
    pub(crate) preview_zen: Option<u32>,
    pub(crate) head_euler_sum: (f64, f64, u32),
    pub(crate) jump: JumpSetting,
    pub(crate) load_steps: Vec<(&'static str, f64)>,
    pub(crate) kept_map: Option<LoadedMap>,
    pub(crate) staged_objects: Option<(bsr_engine::objects::LevelParts, ViewOptions)>,
    pub(crate) staged_parts: Option<bsr_engine::objects::LevelPartsSetup>,
    pub(crate) light_epoch: u64,
    pub(crate) env_epoch: u64,
    pub(crate) own_map: bool,
}

impl Staged {
    pub(crate) fn exchange(&mut self, p: &mut Player) {
        std::mem::swap(&mut self.incoming, &mut p.incoming);
        if !self.own_map {
            self.incoming.swap_map(&mut p.incoming);
        }
        std::mem::swap(&mut self.session, &mut p.session);
        std::mem::swap(&mut self.setup, &mut p.setup);
        std::mem::swap(&mut self.light_setup, &mut p.light_setup);
        std::mem::swap(&mut self.preview, &mut p.preview);
        std::mem::swap(&mut self.preview_zen, &mut p.preview_zen);
        std::mem::swap(&mut self.head_euler_sum, &mut p.head_euler_sum);
        std::mem::swap(&mut self.jump, &mut p.jump);
        std::mem::swap(&mut self.load_steps, &mut p.load_steps);
        std::mem::swap(&mut self.kept_map, &mut p.kept_map);
        std::mem::swap(&mut self.staged_objects, &mut p.staged_objects);
        std::mem::swap(&mut self.staged_parts, &mut p.staged_parts);
    }
}

impl Player {
    pub fn swap_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.drop_staged();
        let incoming = &self.incoming;
        let same = !incoming.mode.is_empty()
            && incoming.mode.eq_ignore_ascii_case(mode)
            && incoming.difficulty.eq_ignore_ascii_case(difficulty);
        if !same
            || !matches!(
                incoming.map.ready(&incoming.mode, &incoming.difficulty),
                Ok(true)
            )
        {
            return false;
        }
        let parsed = self
            .kept_map
            .take()
            .or_else(|| self.session.take().map(|s| s.map))
            .or_else(|| match self.setup.take().and_then(|s| s.stage) {
                Some(SetupStage::Level { map, .. }) => Some(map),
                Some(
                    SetupStage::Objects(session)
                    | SetupStage::Debris(session)
                    | SetupStage::Lights(session),
                ) => Some(session.map),
                _ => None,
            });
        self.session = None;
        self.setup = None;
        self.light_setup = None;
        self.load_steps.clear();
        self.kept_map = parsed;
        self.keep_vivify =
            self.renderer.vivify.is_some() && self.vivify_load.is_none() && self.vivify.is_none();
        if !self.keep_vivify {
            self.vivify = None;
            self.vivify_load = None;
            self.renderer.set_vivify(None);
        }
        self.audio_link.analysis = None;
        let old = std::mem::take(&mut self.incoming);
        self.incoming = Incoming {
            mode: old.mode,
            difficulty: old.difficulty,
            map: old.map,
            zip: old.zip,
            zip_entries: old.zip_entries,
            song_name: old.song_name,
            song_sent: old.song_sent,
            song_done: old.song_done,
            ..Incoming::default()
        };
        self.preview_zen = None;
        if self.preview.take().is_some() {
            self.apply_hidden();
        }
        true
    }

    pub fn stage_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.drop_staged();
        let incoming = &self.incoming;
        let same = !incoming.mode.is_empty()
            && incoming.mode.eq_ignore_ascii_case(mode)
            && incoming.difficulty.eq_ignore_ascii_case(difficulty);
        let Some(session) = &self.session else {
            return false;
        };
        if !same
            || !matches!(
                incoming.map.ready(&incoming.mode, &incoming.difficulty),
                Ok(true)
            )
        {
            return false;
        }
        let staged = self.staged_switch(
            incoming.mode.clone(),
            incoming.difficulty.clone(),
            Some(session.map.clone()),
        );
        self.staged = Some(Box::new(staged));
        true
    }

    pub(crate) fn staged_switch(
        &self,
        mode: String,
        difficulty: String,
        kept_map: Option<LoadedMap>,
    ) -> Staged {
        Staged {
            incoming: Incoming {
                mode,
                difficulty,
                ..Incoming::default()
            },
            session: None,
            setup: None,
            light_setup: None,
            preview: None,
            preview_zen: None,
            head_euler_sum: (0.0, 0.0, 0),
            jump: self.start_jump,
            load_steps: Vec::new(),
            own_map: kept_map.is_none(),
            kept_map,
            staged_objects: None,
            staged_parts: None,
            light_epoch: self.light_epoch,
            env_epoch: self.env_epoch,
        }
    }

    pub fn stage_load(&mut self, mode: &str, difficulty: &str) -> bool {
        self.drop_staged();
        if self.session.is_none() || !self.env_loaded {
            return false;
        }
        self.staged = Some(Box::new(self.staged_switch(
            mode.to_owned(),
            difficulty.to_owned(),
            None,
        )));
        true
    }

    pub fn stage_focus(&mut self, on: bool) -> bool {
        if on == self.staging {
            return false;
        }
        let Some(mut staged) = self.staged.take() else {
            return false;
        };
        staged.exchange(self);
        self.staged = Some(staged);
        self.staging = on;
        true
    }

    pub fn stage_ready(&self) -> bool {
        let Some(staged) = &self.staged else {
            return false;
        };
        let setup = if self.staging {
            &self.setup
        } else {
            &staged.setup
        };
        matches!(
            setup.as_ref().and_then(|s| s.stage.as_ref()),
            Some(SetupStage::Objects(_))
        )
    }

    pub fn stage_commit(&mut self) -> Result<Option<String>, Error> {
        if self.staging || !self.stage_ready() {
            return Ok(None);
        }
        let mut staged = self.staged.take().expect("staged switch");
        staged.exchange(self);
        let (light_epoch, env_epoch, own_map) =
            (staged.light_epoch, staged.env_epoch, staged.own_map);
        drop(staged);
        self.keep_vivify = !own_map
            && self.renderer.vivify.is_some()
            && self.vivify_load.is_none()
            && self.vivify.is_none();
        if own_map {
            self.song_right = None;
        }
        if !self.keep_vivify {
            self.vivify = None;
            self.vivify_load = None;
            self.renderer.set_vivify(None);
        }
        self.audio_link.analysis = None;
        self.relight = false;
        self.apply_hidden();
        self.fpv_state.snap = true;
        if env_epoch != self.env_epoch {
            self.light_setup = None;
        }
        let mut relight = light_epoch != self.light_epoch;
        if let Some(Setup {
            stage: Some(SetupStage::Objects(session)),
            ..
        }) = self.setup.as_deref_mut()
        {
            if session.replay.custom_data.len() != self.incoming.custom_data.len() {
                session
                    .replay
                    .custom_data
                    .clone_from(&self.incoming.custom_data);
                session.eye_tracking = None;
                view_data(session, &self.view, true);
                self.staged_objects = None;
            }
            view_data(session, &self.view, false);
            session.game.set_view(self.view);
            relight |= apply_effects_filter(session, self.effects_filter);
            if !session.audio_link {
                self.song_right = None;
            }
        }
        let out = loop {
            if let Some(out) = self.setup_step(f64::INFINITY)? {
                break out;
            }
        };
        if relight {
            self.relight_session();
        }
        Ok(Some(out))
    }

    pub fn stage_cancel(&mut self) {
        self.drop_staged();
    }

    pub(crate) fn drop_staged(&mut self) {
        if self.staging {
            self.stage_focus(false);
        }
        self.staged = None;
    }
}

use crate::session::{set_game, Setup, SetupStage};
use crate::to_err;
use crate::{Error, Player};
use bsr_game::Options;

impl Player {
    pub fn start_preview(&mut self, pass_through: bool) -> Result<bool, Error> {
        self.start_preview_with(pass_through, None)
    }

    pub fn start_preview_zen(&mut self, walls: u32) -> Result<bool, Error> {
        self.start_preview_with(
            false,
            Some(bsr_game::replay::preview::ZenMode {
                walls: bsr_game::replay::preview::ZenWalls::from_code(walls),
            }),
        )
    }

    pub(crate) fn start_preview_with(
        &mut self,
        pass_through: bool,
        zen: Option<bsr_game::replay::preview::ZenMode>,
    ) -> Result<bool, Error> {
        if self.session.is_some() || self.setup.is_some() {
            return Err(Error::new("already started"));
        }
        let incoming = &self.incoming;
        if incoming.mode.is_empty()
            || !incoming
                .map
                .ready(&incoming.mode, &incoming.difficulty)
                .map_err(to_err)?
        {
            return Ok(false);
        }
        self.preview = Some(pass_through);
        self.preview_zen = zen.map(|z| z.walls.code());
        if !self.staging {
            self.apply_hidden();
        }
        self.incoming.frames_complete = true;
        self.head_euler_sum = (0.0, 0.0, 0);
        let options = Options {
            jump: self.start_jump,
            chroma: self.chroma,
            preview: true,
            zen,
            ..Options::default()
        };
        self.jump = self.start_jump;
        self.setup = Some(Box::new(Setup {
            complete: true,
            replay_end: None,
            stage: Some(SetupStage::Preview { options }),
        }));
        Ok(true)
    }

    pub fn set_preview_pass_through(&mut self, pass_through: bool) {
        let Some(session) = &mut self.session else {
            return;
        };
        if self.preview.is_none_or(|p| p == pass_through) || self.preview_zen.is_some() {
            return;
        }
        self.preview = Some(pass_through);
        session.replay.notes =
            bsr_game::replay::preview::cut_events(session.game.level(), pass_through);
        let mut level = session.game.level().clone();
        level.rematch(&session.replay);
        session.scoring = bsr_game::scoring::Scoring::new(&level, &session.replay);
        session.hit_scores = None;
        set_game(session, level, &self.view);
        self.renderer
            .objects
            .set_level_for_jump(session.game.level());
        self.renderer
            .objects
            .set_cut_infos(session.game.level(), &session.replay.notes);
        if let Some((show, _)) = &mut session.lights {
            show.set_level(session.game.level());
        }
    }

    /// The stand-in replay at a player height: its info carries the height (the objects' jump
    /// offsets follow it through the replay track) and every frame's head sits 0.1 below it
    /// (PlayerHeightDetector's headPosToPlayerHeightOffset), which is the preview camera's Y.
    pub(crate) fn set_replay_height(replay: &mut bsr_format::bsor::Replay, height: f32) {
        replay.info.height = height;
        for frame in &mut replay.frames {
            frame.head.position.y = height - 0.1;
        }
    }

    /// Re-assemble the preview's level at the player's height: the objects move with it (the same
    /// jump-offset logic a replay's height track drives), the stand-in's cut points are recomputed
    /// against the new level, and its note events re-attached.
    pub(crate) fn apply_preview_height(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(pass_through) = self.preview else {
            return;
        };
        let height = self.preview_player.height;
        Self::set_replay_height(&mut session.replay, height);
        let mut level = session
            .game
            .level()
            .with_jump(&session.map, &session.replay, self.jump);
        session.replay.notes = bsr_game::replay::preview::cut_events(&level, pass_through);
        level.rematch(&session.replay);
        session.scoring = bsr_game::scoring::Scoring::new(&level, &session.replay);
        session.hit_scores = None;
        set_game(session, level, &self.view);
        self.renderer
            .objects
            .set_level_for_jump(session.game.level());
        self.renderer
            .objects
            .set_cut_infos(session.game.level(), &session.replay.notes);
        if let Some((show, _)) = &mut session.lights {
            show.set_level(session.game.level());
        }
    }

    pub fn preview_mode(&self) -> Option<bool> {
        self.preview
    }

    pub fn preview_zen(&self) -> Option<u32> {
        self.preview_zen
    }
}

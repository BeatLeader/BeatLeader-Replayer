use super::*;

pub(super) const FLASH_CHUNK: usize = 64;

pub(super) type FloorTilesPart = (FloorTiles, Option<FloorTileParams>);

#[derive(Default)]
pub struct LevelPartsSetup {
    pub(super) trails: Option<SaberTrails>,
    pub(super) flashes: Option<bsr_game::objects::beat_effects::BeatEffectsSetup>,
    pub(super) beat_effects: Option<BeatEffects>,
    pub(super) beat_lines: Option<BeatLines>,
    pub(super) floor_tiles: Option<FloorTilesPart>,
    pub(super) clock_frames: Option<usize>,
}

pub struct LevelParts {
    pub(super) trails: Option<SaberTrails>,
    pub(super) noodle_features: bool,
    pub(super) arc_paths: Vec<ArcPath>,
    pub(super) beat_effects: BeatEffects,
    pub(super) fx_chroma: Vec<bool>,
    pub(super) beat_lines: BeatLines,
    pub(super) floor_tiles: FloorTiles,
    pub(super) floor_tile_params: Option<FloorTileParams>,
    pub(super) effect_frames_complete: bool,
    /// None: the replay's own frames.
    pub(super) clock_frames: Option<usize>,
}

impl ObjectRenderer {
    pub fn set_level(&mut self, level: &bsr_game::Level) {
        let parts = self.level_parts(level, true);
        self.install_level(level, parts);
    }

    /// The saber trails stay (no jump input reaches them, tests/trails_jump.rs).
    pub fn set_level_for_jump(&mut self, level: &bsr_game::Level) {
        let parts = self.level_parts(level, self.trails.is_none());
        self.install_level(level, parts);
    }

    /// None once every part is in (then [`ObjectRenderer::finish_level_parts`] and
    /// [`ObjectRenderer::install_level`]).
    pub fn prepare_level_step(
        &self,
        level: &bsr_game::Level,
        setup: &mut LevelPartsSetup,
    ) -> Option<&'static str> {
        if setup.trails.is_none() {
            setup.clock_frames = self.effect_clock.as_ref().map(|c| c.times.len());
            setup.trails = Some(SaberTrails::new(level));
            return Some("objects.trails");
        }
        if setup.beat_effects.is_none() {
            let flashes = setup
                .flashes
                .get_or_insert_with(|| BeatEffects::setup(level, self.effect_clock.clone()));
            if flashes.step(level, FLASH_CHUNK) {
                let mut fx = setup.flashes.take().expect("flashes").finish(level);
                fx.prefab = self.beat_effect_prefab();
                setup.beat_effects = Some(fx);
            }
            return Some("objects.flashes");
        }
        if setup.beat_lines.is_none() {
            setup.beat_lines = Some(self.new_beat_lines(level));
            return Some("objects.lines");
        }
        if setup.floor_tiles.is_none() {
            setup.floor_tiles = Some(self.new_floor_tiles(level));
            return Some("objects.tiles");
        }
        None
    }

    pub fn finish_level_parts(
        &self,
        level: &bsr_game::Level,
        setup: LevelPartsSetup,
    ) -> LevelParts {
        let begun = setup.trails.is_some();
        let trails = setup.trails.unwrap_or_else(|| SaberTrails::new(level));
        let mut parts = self.level_parts_with(
            level,
            Some(trails),
            setup.beat_effects,
            setup.beat_lines,
            setup.floor_tiles,
        );
        if begun {
            parts.clock_frames = setup.clock_frames;
        }
        parts
    }

    /// EffectPoolsManualInstaller's prefab.
    pub(super) fn beat_effect_prefab(&self) -> BeatEffectPrefab {
        if self.short_beat_effect {
            SHORT_BEAT_EFFECT
        } else {
            BEAT_EFFECT
        }
    }

    pub(super) fn new_beat_effects(&self, level: &bsr_game::Level) -> BeatEffects {
        let mut fx = BeatEffects::new(level, self.effect_clock.clone());
        fx.prefab = self.beat_effect_prefab();
        fx
    }

    pub(super) fn new_beat_lines(&self, level: &bsr_game::Level) -> BeatLines {
        let mut lines = BeatLines::new(
            level,
            self.effect_clock.as_ref().map(|c| c.times.as_slice()),
        );
        lines.params = self.beat_line_params.clone();
        lines
    }

    pub(super) fn new_floor_tiles(&self, level: &bsr_game::Level) -> FloorTilesPart {
        let mut tiles = FloorTiles::new(
            level,
            self.effect_clock.as_ref().map(|c| c.times.as_slice()),
        );
        tiles.set_params(self.floor_tile_params);
        (tiles, self.floor_tile_params)
    }

    pub(super) fn level_parts(&self, level: &bsr_game::Level, trails: bool) -> LevelParts {
        self.level_parts_with(
            level,
            trails.then(|| SaberTrails::new(level)),
            None,
            None,
            None,
        )
    }

    pub(super) fn level_parts_with(
        &self,
        level: &bsr_game::Level,
        trails: Option<SaberTrails>,
        fx: Option<BeatEffects>,
        lines: Option<BeatLines>,
        tiles: Option<FloorTilesPart>,
    ) -> LevelParts {
        let fx = fx.unwrap_or_else(|| self.new_beat_effects(level));
        let lines = lines.unwrap_or_else(|| self.new_beat_lines(level));
        let (tiles, floor_tile_params) = tiles.unwrap_or_else(|| self.new_floor_tiles(level));
        LevelParts {
            trails,
            noodle_features: level.mods.noodle,
            arc_paths: level.arcs.iter().map(|a| a.path.clone()).collect(),
            beat_effects: fx,
            fx_chroma: if level.mods.chroma && level.heck.is_some() {
                level
                    .notes
                    .iter()
                    .map(|n| n.overrides.chroma.as_ref().is_none_or(|c| c.spawn_effect))
                    .collect()
            } else {
                Vec::new()
            },
            beat_lines: lines,
            floor_tiles: tiles,
            floor_tile_params,
            effect_frames_complete: level.replay.frames_complete(),
            clock_frames: self.effect_clock.as_ref().map(|c| c.times.len()),
        }
    }

    /// Parts built on another effect clock are built again.
    pub fn install_level(&mut self, level: &bsr_game::Level, mut parts: LevelParts) {
        if parts.clock_frames != self.effect_clock.as_ref().map(|c| c.times.len()) {
            parts = self.level_parts(level, parts.trails.is_some());
        }
        if let Some(t) = parts.trails {
            self.trails = Some(t);
        }
        self.noodle_features = parts.noodle_features;
        self.arc_paths = parts.arc_paths;
        self.arc_cache.clear();
        self.live_arcs.clear();
        let mut fx = parts.beat_effects;
        fx.prefab = self.beat_effect_prefab();
        self.beat_effects = Some(fx);
        self.fx_chroma = parts.fx_chroma;
        let mut lines = parts.beat_lines;
        lines.params = self.beat_line_params.clone();
        self.beat_lines = Some(lines);
        let mut tiles = parts.floor_tiles;
        if parts.floor_tile_params != self.floor_tile_params {
            tiles.set_params(self.floor_tile_params);
        }
        self.floor_tiles = Some(tiles);
        self.effect_frames_complete = parts.effect_frames_complete;
        // the previous level's cut effects are gone until `set_cut_infos`
        self.debris = None;
        self.shockwaves = None;
        self.cut_sparks = None;
        self.cut_infos.clear();
        self.ext_events.clear();
    }

    /// Each cut's NoteCutInfo, for the cut debris and shockwaves of the last `set_level`'s level.
    pub fn set_cut_infos(
        &mut self,
        level: &bsr_game::Level,
        notes: &[bsr_format::bsor::NoteEvent],
    ) {
        self.cut_infos = notes.to_vec();
        let clock = self
            .effect_clock
            .as_ref()
            .map(|c| bsr_game::objects::debris::RunClock {
                times: c.times.clone(),
                freezes: self.capture_freezes.clone(),
                dts: c.dts.clone(),
                fixed_steps: self.capture_fixed_steps.clone(),
            });
        self.debris = Some(
            NoteDebrisSpawner::lazy(level, &self.cut_infos, clock)
                .with_fixed_random(self.fixed_random)
                .with_environment(&self.debris_environment),
        );
        self.build_shockwaves(level);
        let timeline =
            Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
        let mut sparks = cut_sparks::CutSparks::new(
            level,
            &self.cut_infos,
            &timeline,
            self.effect_clock.as_ref().map_or(&[], |c| &c.repeats),
            self.colors,
        );
        if let Some(seed) = self.capture_debris_seed {
            sparks.set_bomb_debris_seed(seed);
        }
        self.cut_sparks = Some(sparks);
        self.set_ext_events(level, notes);
    }

    pub(super) fn effect_timeline<'a>(
        clock: Option<&'a FrameClock>,
        freezes: &'a [f32],
        level: &'a bsr_game::Level,
    ) -> timeline::Timeline<'a> {
        match clock {
            Some(c) => timeline::Timeline {
                times: &c.times,
                dts: Some(&c.dts),
                freezes,
                run_clock: true,
            },
            None => timeline::Timeline {
                times: &level.replay.times,
                dts: None,
                freezes: &[],
                run_clock: false,
            },
        }
    }

    pub(super) fn build_shockwaves(&mut self, level: &bsr_game::Level) {
        let timeline =
            Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
        self.shockwaves = Some(shockwave::Shockwaves::new(
            &self.cut_infos,
            &timeline,
            level.replay.time_scale,
        ));
    }

    pub fn frames_appended(&mut self, level: &bsr_game::Level) {
        if let Some(fx) = &mut self.beat_effects {
            fx.append_frames(level);
        }
        if let Some(d) = &mut self.debris {
            d.append_frames(level, &self.cut_infos);
        }
        if let Some(t) = &mut self.trails {
            t.append_frames(level);
        }
        if self.shockwaves.is_some() {
            self.build_shockwaves(level);
        }
        if let (Some(sparks), Some(debris)) = (&mut self.cut_sparks, &self.debris) {
            let timeline =
                Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
            sparks.frames_appended(level, &self.cut_infos, &timeline, debris);
        }
        if !self.ext_events.is_empty() {
            let timeline =
                Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
            crate::ext::redeliver(&mut self.ext_events, &timeline);
        }
        // the lane lines' pools and the floor streaks run on the whole frame timeline: rebuilt once
        // its last frame is in
        if level.replay.frames_complete() && !self.effect_frames_complete {
            self.effect_frames_complete = true;
            self.beat_lines = Some(self.new_beat_lines(level));
            self.floor_tiles = Some(self.new_floor_tiles(level).0);
        }
    }

    /// Takes effect at the next `set_level`.
    pub fn set_frame_clock(&mut self, clock: Option<FrameClock>) {
        self.effect_clock = clock;
    }

    /// noteSpawnIntensity, ceiling type (LowCeiling: ShortBeatEffect) and BeatLine data.
    pub fn set_beat_effect_environment(&mut self, lighting: &serde_json::Value) {
        self.note_spawn_intensity = lighting["fog"]["noteSpawnIntensity"]
            .as_f64()
            .unwrap_or(1.0) as f32;
        self.short_beat_effect = lighting["environmentSizeData"]["ceilingType"].as_i64() == Some(1);
        let prefab = self.beat_effect_prefab();
        if let Some(fx) = &mut self.beat_effects {
            fx.prefab = prefab;
        }
        self.beat_line_params = BeatLineParams::from_lighting(lighting);
        if let Some(lines) = &mut self.beat_lines {
            lines.params = self.beat_line_params.clone();
        }
    }

    /// The loaded environment's pack name: its PlayersPlace colliders catch the debris.
    pub(crate) fn set_debris_environment(&mut self, name: &str) {
        self.debris_environment = name.to_string();
        if let Some(d) = &mut self.debris {
            d.set_environment(name);
        }
    }

    pub fn set_floor_tiles(&mut self, params: Option<FloorTileParams>) {
        self.floor_tile_params = params;
        if let Some(t) = &mut self.floor_tiles {
            t.set_params(params);
        }
    }

    /// (line, row, C# gamma color with alpha)
    pub fn floor_tile_lights(&self) -> &[(u32, u32, [f32; 4])] {
        &self.floor_tile_lights
    }

    /// EnvironmentSpawnRotation's angle and BeatLine.ColorWasSet.
    pub fn light_frame(&mut self, frame: &bsr_game::LightFrame) {
        self.spawn_rotation = frame.spawn_rotation;
        if let Some(id) = self.beat_lines.as_ref().and_then(|l| l.light_id()) {
            self.beat_line_color = frame.id_colors.get(id).copied().unwrap_or([0.0; 4]);
        }
    }

    /// (Light child world matrix, the C# color with the highlight alpha)
    pub fn beat_line_lights(&self) -> &[(Mat4, [f32; 4])] {
        &self.beat_line_lights
    }

    /// (effect root world matrix, TubeBloomPrePassLight.color)
    pub fn beat_effect_lights(&self) -> &[(Mat4, [f32; 4])] {
        &self.effect_lights
    }
}

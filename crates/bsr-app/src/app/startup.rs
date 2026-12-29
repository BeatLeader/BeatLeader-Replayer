use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use bsr_engine::gpu::Gpu;
use bsr_player::Player;
use bsr_shell_core::settings::{self, Settings};
use bsr_shell_play::camera::Cameras;
use bsr_shell_play::settings_apply::{Applier, Call};
use serde_json::json;

use super::{App, Options, CAPTURE_FROZEN_FRAMES, PROCESS_START};
use crate::audio::hit_sounds::HitSounds;
use crate::audio::{Audio, OutputKind};
use crate::data::{Data, Location};
use crate::gpu::{Scene, SCENE_VIEW};
use crate::load::Source;
use crate::net::{Cache, Net};
use crate::store::Store;
use crate::ui::Icon;

fn player_hooks() -> bsr_player::Hooks {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    fn now_ms() -> f64 {
        EPOCH.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    fn warn(text: &str) {
        eprintln!("warn: {text}");
    }
    bsr_player::Hooks {
        now_ms,
        random: fastrand::f64,
        warn,
    }
}

fn default_settings_and_cache_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    let dirs = crate::platform::user_dirs();
    (dirs.config.map(|r| r.join("settings.json")), dirs.cache)
}

pub(super) fn fetch_data(net: &mut Net, location: Location) -> u64 {
    match location {
        Location::Url(u) => net.get(&u, Cache::Immutable, true),
        Location::File(p) => net.file(&p, true),
    }
}

fn tenth_ms(elapsed: Duration) -> f64 {
    (elapsed.as_secs_f64() * 10000.0).round() / 10.0
}

struct StartupMarks {
    start: Instant,
    marks: Vec<(String, f64)>,
}

impl StartupMarks {
    fn mark(&mut self, name: &str) {
        let at = tenth_ms(self.start.elapsed());
        self.marks.push((name.to_owned(), at));
    }
}

fn create_player(gpu: Gpu, opts: &Options, marks: &mut StartupMarks) -> Player {
    let player = Player::new(gpu, SCENE_VIEW, player_hooks());
    marks.mark("player");
    if opts.startup_profile {
        // wgpu's D3D12 backend caches compiled shaders by their HLSL: a second Renderer costs all but the compiler.
        let gpu = player.gpu();
        let started = Instant::now();
        drop(bsr_engine::renderer::Renderer::new(
            &gpu.device,
            &gpu.queue,
            SCENE_VIEW,
        ));
        let again = tenth_ms(started.elapsed());
        marks.marks.push(("rendererAgainMs".to_owned(), again));
        marks.mark("afterProfile");
    }
    player
}

fn read_settings(opts: &Options, file: Option<&PathBuf>) -> Settings {
    let stored = file.and_then(|f| std::fs::read_to_string(f).ok());
    let mut page = if opts.game_settings || opts.held.is_some() {
        settings::game_settings()
    } else {
        Vec::new()
    };
    for (key, value) in bsr_shell_core::query::view_page(&opts.view) {
        bsr_shell_core::json::obj_set(&mut page, &key, value);
    }
    if let Some(fov) = opts.camera.fov {
        bsr_shell_core::json::obj_set(
            &mut page,
            "freeCameraFov",
            bsr_shell_core::json::Json::Num(fov),
        );
    }
    for (key, value) in &opts.set {
        bsr_shell_core::json::obj_set(&mut page, key, value.clone());
    }
    let mut settings = Settings::new(stored.as_deref(), page, opts.device());
    settings.take_dirty();
    settings
}

impl App {
    pub fn new(gpu: Gpu, width: u32, height: u32, opts: Options) -> Result<App, String> {
        let start = *PROCESS_START.get_or_init(Instant::now);
        let mut marks = StartupMarks {
            start,
            marks: Vec::new(),
        };
        marks.mark("device");
        let mut player = create_player(gpu, &opts, &mut marks);
        let scene = Arc::new(Scene::new(player.gpu(), width, height));
        let (settings_default, cache_default) = default_settings_and_cache_dirs();
        let net = Net::new(
            opts.cache_dir.clone().or(cache_default),
            opts.offline.clone(),
        );
        net.set_proof_switches(
            opts.fail_once.clone(),
            opts.net_throttle_mbps,
            opts.hold_request.clone(),
        );
        let data = Data::new(
            opts.data_dir.clone(),
            bsr_engine::gpu::texel_features(&player.gpu().device).pack_textures(),
        );
        let audio = Audio::new(
            opts.audio.clone().unwrap_or(OutputKind::Null),
            opts.mix_out.clone(),
            opts.master,
        )?;
        marks.mark("audio");
        let settings_path = opts.settings_file.clone().or(settings_default);
        let mut settings = read_settings(&opts, settings_path.as_ref());
        let game_view = opts.game_settings || opts.held.is_some();
        if game_view {
            player.set_comparison(true);
        }
        // ?bench sweeps the time as playback does.
        if opts.held.is_some() && opts.bench.is_none() {
            player.set_capture_freeze(Some(CAPTURE_FROZEN_FRAMES));
        }
        let (cameras, camera_calls) = Cameras::new(&mut settings, &opts.camera);
        let mut applier = Applier::new(game_view);
        applier.query_jd = opts.jd;
        let mut app = App {
            player,
            scene,
            back_scene: None,
            net,
            data,
            audio,
            settings,
            applier,
            cameras,
            hit_sounds: HitSounds::new(),
            load: None,
            loads: 0,
            had_gesture: false,
            timeline_pressed: false,
            chroma_map: false,
            objects: None,
            objects_loaded: false,
            sfx: None,
            loaded_env: None,
            env_parts: (None, Vec::new()),
            env_loading: None,
            environment_label: None,
            opts,
            last_frame: None,
            saved_at: 0.0,
            frames: 0,
            frame_ms: Vec::new(),
            diag_beat: None,
            diag_gaps: 0,
            diag_text: None,
            log: Vec::new(),
            exit: false,
            shot: None,
            shots: Vec::new(),
            script_at: 0,
            first_frame_ms: None,
            ready_ms: None,
            started_at: start,
            playing_since: None,
            reloads: Vec::new(),
            song_length: 0.0,
            settings_path,
            music_time: 0.0,
            clock_log: None,
            bench_frame: 0,
            bench_done: false,
            bench: Vec::new(),
            bench_cpu: (None, None),
            bench_threads: (Vec::new(), Vec::new()),
            requests: Vec::new(),
            init_marks: marks.marks,
            pass_through: false,
            zen: false,
            pending: None,
            serial: 0,
            cover: None,
            ui_time: 0.0,
            pending_file: None,
            hit_sound_previous: None,
            overlay: match crate::overlay::Overlay::new() {
                Ok(o) => Some(o),
                Err(e) => {
                    eprintln!("hud: {e}");
                    None
                }
            },
            frame_times: std::collections::VecDeque::new(),
            fps_text: (0.0, 0.0, f64::NEG_INFINITY),
            timeline: None,
            start_lists: [None, None],
            start_requests: Vec::new(),
            bookmarks: None,
            spectrogram: None,
            store: Store::open(None, true),
            precision: [[1, 4], [1, 3]],
            precision_slot: 0,
            follow_360: true,
            wheel_steps: bsr_shell_play::mapview::WheelSteps::default(),
            leaderboard_page: 1,
            leaderboards: Default::default(),
            local_hash: None,
            notice: None,
            vivify_content: None,
            timing: None,
            my_maps: Default::default(),
            art: Default::default(),
            random: Default::default(),
            mute: Default::default(),
            hidden: false,
            present_text: String::new(),
            card: Default::default(),
            cards_wanted: None,
            speed: Default::default(),
            skip: Default::default(),
            map_settings: Default::default(),
            jump: Default::default(),
            hsv: Default::default(),
            playlist: Default::default(),
            picker: Default::default(),
            cinema: Default::default(),
            vivify_videos: Default::default(),
            own_playlists: None,
            env_shots: Default::default(),
            assoc: Default::default(),
            reesabers: Default::default(),
            custom: Default::default(),
            account: Default::default(),
            render_queue: Default::default(),
            clip: Default::default(),
            auto_load: false,
            profile_saves: Default::default(),
            live: None,
        };
        app.restore_state();
        app.apply_launch_options();
        app.apply_initial_settings(camera_calls);
        app.start_first_load();
        Ok(app)
    }

    fn restore_state(&mut self) {
        self.env_shots.first = self.opts.env_shot_first;
        self.zen = self.opts.view.zen;
        self.store = Store::open(self.settings_path.as_ref(), self.opts.no_save);
        self.account_start();
        self.assoc_start();
        self.precision = match self.store.text(bsr_shell_play::mapview::STORAGE_KEY) {
            Some(raw) => {
                let parsed = bsr_shell_play::mapview::parse_precision(Some(&raw));
                [[1, parsed[0][1].max(1)], [1, parsed[1][1].max(1)]]
            }
            None => [[1, 4], [1, 3]],
        };
        self.precision_slot = if self.store.text("bsr.seekPrecisionSlot").as_deref() == Some("1") {
            1
        } else {
            0
        };
        let cap_mb = self.cache_cap_mb();
        self.net.set_cache_cap(
            cap_mb << 20,
            self.opts.cache_dry,
            self.opts
                .cache_evict_at
                .map(std::time::Duration::from_secs_f64),
        );
    }

    fn apply_launch_options(&mut self) {
        if let Some(id) = self
            .opts
            .hsv_config
            .clone()
            .filter(|_| !self.applier.game_view)
        {
            self.hsv_request(&id, true);
            if let Some(o) = &mut self.overlay {
                o.url_config = Some((id, None));
            }
        }
        self.reesabers_init();
        self.clock_log = self
            .opts
            .clock_log
            .as_ref()
            .and_then(|p| std::fs::File::create(p).ok())
            .map(std::io::BufWriter::new);
        if let Some(percent) = self.opts.speed {
            self.speed.from_url = true;
            self.set_speed(percent / 100.0);
        }
    }

    fn apply_initial_settings(&mut self, camera_calls: Vec<Call>) {
        self.dispatch(camera_calls);
        if let Some(on) = self.opts.draw_bundles {
            self.player.set_draw_bundles(on);
            self.event("drawBundles", json!({"on": on}));
        }
        let init = self.applier.init(&self.settings);
        self.dispatch(init);
        let shell_calls: Vec<Call> = self
            .applier
            .changed(&self.settings, None)
            .into_iter()
            .filter(|c| !c.is_player())
            .collect();
        self.dispatch(shell_calls);
    }

    fn start_first_load(&mut self) {
        self.objects = Some(fetch_data(&mut self.net, self.data.objects()));
        if let Some(source) = self.opts.source.clone() {
            self.open(source);
        }
        if let Some(playlist) = self
            .opts
            .playlist
            .clone()
            .filter(|_| !matches!(self.opts.source, Some(Source::Playlist(_))))
        {
            if let Some(Source::Score(id)) = &self.opts.source {
                self.playlist.want_score = Some(id.clone());
            }
            self.playlist_open(&playlist);
        }
        if let Some(reason) = self.opts.link_refused.take() {
            self.notify(&format!("Link not opened: {reason}"), Some(Icon::Link));
        }
    }
}

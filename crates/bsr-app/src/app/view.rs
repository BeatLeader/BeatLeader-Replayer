use std::sync::Arc;
use std::time::{Duration, Instant};

use bsr_format::timing::{BpmRegion, BpmTimeline};
use bsr_shell_core::json::Json;
use serde_json::Value;

use super::player_state::{self, ChromaCapability, EnvPart, ReplayStatus};
use super::shell_json::shell_json;
use super::{App, Load, UI_ZOOM_KEY};
use crate::ui::{SongInfo, View};

const OWN_PLAYLISTS_EVERY_SECONDS: f64 = 2.0;
const ENV_PARTS_EVERY_SECONDS: f32 = 1.0;
const VIEW_REFRESH: Duration = Duration::from_millis(16);

fn text_of(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_owned()
}

fn chroma_status(capability: &ChromaCapability) -> &'static str {
    if capability.required {
        "This difficulty requires Chroma, so Disable Chroma events doesn’t change it."
    } else if capability.suggested {
        if capability.active {
            "This difficulty suggests Chroma."
        } else {
            "This difficulty suggests Chroma; Disable Chroma events turns it off."
        }
    } else if capability.active {
        "This difficulty uses Chroma’s legacy lighting events."
    } else {
        "This difficulty uses Chroma’s legacy lighting events; Disable Chroma events turns them off."
    }
}

fn loading_text(load: &Load) -> &'static str {
    if load.loader.session.is_some() || load.loader.failed.is_some() {
        return "";
    }
    match (
        load.loader.is_preview(),
        load.loader.map_ready,
        load.loader.replay_ready,
    ) {
        (true, true, _) => "Downloading song...",
        (true, false, _) => "Downloading map...",
        (false, _, false) => "Downloading replay...",
        (false, false, true) => "Downloading map...",
        (false, true, true) => "Loading map...",
    }
}

impl App {
    /// Reuses `cached` during high-FPS playback, rebuilding immediately when `force` is set (input, actions, scripts),
    /// while loading, when key playback state changes, or every 16 ms.
    pub fn view_cached<'a>(
        &mut self,
        fullscreen: bool,
        cached: &'a mut Option<(Instant, View)>,
        force: bool,
    ) -> &'a View {
        let now = Instant::now();
        let has_load = self.load.is_some();
        let loaded = self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some());
        let playing = self.load.as_ref().is_some_and(|l| {
            l.started && self.opts.held.is_none() && (self.audio.clock.playing || l.scrub_paused)
        });
        let stale = force
            || !loaded
            || self.cards_wanted.is_some()
            || self.live.is_some()
            || cached.as_ref().is_none_or(|(at, v)| {
                now.duration_since(*at) >= VIEW_REFRESH
                    || v.fullscreen != fullscreen
                    || v.has_load != has_load
                    || v.loaded != loaded
                    || v.playing != playing
                    || v.serial != self.serial
                    || v.skip != self.skip.kind
                    || v.cards.is_some()
            });
        if stale {
            let view = self.view(fullscreen);
            *cached = Some((now, view));
        } else if let Some((_, view)) = cached.as_mut() {
            view.time = self.ui_time;
        }
        &cached.as_ref().unwrap().1
    }

    /// The app as the UI reads it this frame.
    pub fn view(&mut self, fullscreen: bool) -> View {
        let pov = self.cameras.active();
        let start = [
            self.start_lists[0].as_ref().map(|l| l.1.clone()),
            self.start_lists[1].as_ref().map(|l| l.1.clone()),
        ];
        let notice = self.notice_view();
        let my_maps = self.my_maps_view();
        let (art_cover, avatar) = if self.load.is_some() {
            self.art()
        } else {
            (None, None)
        };
        // The card the UI's last pass asked for.
        let cards = self
            .cards_wanted
            .take()
            .map(|song| Arc::new(self.cards(song)));
        let ui_zoom = self
            .store
            .get(UI_ZOOM_KEY)
            .and_then(Json::as_f64)
            .unwrap_or(1.0) as f32;
        let hsv = self.hsv_view();
        self.local_hash_tick();
        self.playlist_tick();
        let playlist = self.playlist_view();
        if self
            .own_playlists
            .as_ref()
            .is_none_or(|o| o.0.elapsed().as_secs_f64() > OWN_PLAYLISTS_EVERY_SECONDS)
        {
            self.own_playlists = Some((Instant::now(), Arc::new(self.own_playlists())));
        }
        let own_playlists = self.own_playlists.as_ref().map(|o| o.1.clone());
        let playlist_picker = self.playlist_picker_view();
        let add_target = self.add_target_current();
        let cache_cap_mb = self.cache_cap_mb();
        let profile_colors = self.applier.profile.clone();
        let profile_applies = self.applier.profile_applies(&self.settings);
        let profile_note = bsr_shell_play::settings_apply::profile_note(
            &self.settings,
            self.applier.game_view,
            self.own_replay(),
        );
        let account = self.account_view();
        let render = self.render_view();
        let clip = self.clip_view();
        let diag = self.diag_line();
        let (vsync, present) = (self.vsync(), self.present_text.clone());
        self.assoc_tick();
        let assoc = self.assoc_view();
        let notes = self.notes_choice();
        let hidden = bsr_shell_core::query::hidden_names(&|k| self.settings.get(k).cloned());
        let stream = self.opts.view.stream;
        let switching = self.pending.is_some();
        let reesabers = self.reesabers_view();
        let custom_models = Some(self.custom_models_view());
        let env_bg = self.env_shots.view();
        let environment = self.environment_label();
        let rotation_mode = self.player.is_rotation_mode();
        let follow_360 = self.follow_360 && rotation_mode;
        let common = View {
            pov,
            free_camera: [
                self.cameras.position[0],
                self.cameras.position[1],
                self.cameras.position[2],
                self.cameras.pitch,
                self.cameras.yaw,
            ],
            rotation_mode,
            follow_360,
            fullscreen,
            speed: self.speed.rules.base,
            speed_presets: self.speed.rules.presets(),
            speed_texts: self.speed.rules.texts(),
            start,
            notice,
            my_maps,
            ui_zoom,
            hsv,
            playlist,
            own_playlists,
            playlist_picker,
            cache_cap_mb,
            profile_colors,
            profile_applies,
            profile_note,
            diag,
            env_bg,
            vsync,
            present,
            assoc,
            notes,
            hidden,
            stream,
            reesabers,
            custom_models,
            environment,
            account,
            render,
            clip,
            ..Default::default()
        };
        if self.load.is_none() {
            return View {
                live: self.live_ui(),
                ..common
            };
        }
        self.refresh_load_data();
        self.refresh_env_parts();
        let cinema = self.cinema_view();
        let spectrum = self.take_spectrum();
        let Some(load) = &self.load else {
            return common;
        };
        let has_session = load.loader.session.is_some();
        let mut loading_text = loading_text(load).to_owned();
        // a live load's own lines; the live clock holding the song is not PAUSED
        if load.live.is_some() {
            let failed = load.loader.failed.is_some();
            if !has_session && !failed && !load.swap {
                loading_text = self.live_loading_text().unwrap_or_default();
            }
            if let Some(hold) = self.live_hold_text().filter(|_| has_session) {
                loading_text = hold;
            }
        }
        let live = self.live_ui();
        let Some(load) = &self.load else {
            return common;
        };
        let status_visible = !crate::overlay::lightshow_only(&self.settings);
        if !status_visible {
            loading_text.clear();
        }
        let gesture_text = status_visible
            && has_session
            && load.ready
            && !load.started
            && !load.gesture
            && self.opts.held.is_none();
        let (eye_tracking, tricks) = if has_session {
            (self.player.has_eye_tracking(), self.player.has_tricks())
        } else {
            (false, false)
        };
        let chroma_status = if self.chroma_map {
            let capability: ChromaCapability =
                player_state::parse(&self.player.map_chroma_capability());
            chroma_status(&capability).to_owned()
        } else {
            String::new()
        };
        let duration = self.duration();
        View {
            buffered: self.buffered(load, duration),
            eye_tracking,
            tricks,
            chroma_status,
            side_fullscreen: self.applier.fullscreen,
            cinema_map: cinema.0,
            chroma_map: self.chroma_map,
            cinema: cinema.1,
            has_load: true,
            loaded: has_session,
            playing: load.started
                && self.opts.held.is_none()
                && (self.audio.clock.playing || load.scrub_paused),
            time: self.ui_time,
            duration,
            slowed: self.speed.slowed.clone(),
            skip: self.skip.kind,
            preview: load.loader.is_preview(),
            sets: load.loader.sets.clone(),
            pick: load.loader.pick.clone(),
            song: self.song_info(load),
            status: self.loading_status(load, duration),
            error: load.loader.failed.clone(),
            local: load.loader.local.is_some(),
            serial: self.serial,
            cover: art_cover.or_else(|| self.cover.as_ref().and_then(|c| c.1.clone())),
            player_avatar: avatar,
            random: self.random_view(),
            timeline: self
                .timeline
                .as_ref()
                .filter(|t| t.0 == self.serial)
                .and_then(|t| t.1.clone()),
            bookmarks: self
                .bookmarks
                .clone()
                .filter(|_| self.timeline.as_ref().is_some_and(|t| t.0 == self.serial)),
            spectrum,
            map_view: self.map_view_ui(),
            timing: self
                .timing
                .as_ref()
                .filter(|t| t.0 == self.serial && has_session)
                .map(|t| t.1.clone()),
            map_key: self.map_key(),
            cards,
            map_settings: self.map_settings_view(),
            jump_distance: self.jump_view(),
            add_target,
            vivify_map: load.vivify_map && !self.opts.no_vivify,
            loading_text: loading_text.clone(),
            gesture_text,
            live,
            camera: if loading_text.is_empty() && !gesture_text {
                Vec::new()
            } else {
                self.player.camera_state()
            },
            zen_pill: load.loader.is_preview() && self.zen,
            switching,
            env_pack: self.loaded_env.clone(),
            env_parts: self.env_parts.1.clone(),
            ..common
        }
    }

    /// Once per load: the BPM timeline, the map's cover, the timeline's accuracy graph, markers and bookmarks.
    fn refresh_load_data(&mut self) {
        let Some(load) = &self.load else { return };
        if load.loader.session.is_none() {
            return;
        }
        if self.timing.as_ref().map(|t| t.0) != Some(self.serial) {
            // [start beat, start time, bpm, ...]
            let regions: Vec<BpmRegion> = self
                .player
                .bpm_regions()
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| BpmRegion {
                    start_beat: c[0],
                    start_time: c[1],
                    bpm: c[2],
                })
                .collect();
            let start_bpm = regions.first().map_or(120.0, |r| r.bpm);
            self.timing = Some((self.serial, Arc::new(BpmTimeline { start_bpm, regions })));
        }
        if self.cover.as_ref().map(|c| c.0) != Some(self.serial) {
            self.cover = Some((self.serial, self.player.map_cover().map(Arc::new)));
        }
        if self.timeline.as_ref().map(|t| t.0) != Some(self.serial) {
            let data = (!load.loader.is_preview())
                .then(|| crate::ui::timeline::TimelineData::parse(&self.player.timeline()))
                .flatten()
                .map(Arc::new);
            self.timeline = Some((self.serial, data));
            let bookmarks = crate::ui::timeline::bookmarks_from_json(&self.player.map_bookmarks());
            self.bookmarks = (!bookmarks.is_empty()).then(|| Arc::new(bookmarks));
        }
    }

    /// Re-read each second: a Chroma show's geometry joins once bound.
    fn refresh_env_parts(&mut self) {
        if self
            .env_parts
            .0
            .is_some_and(|t| t.elapsed().as_secs_f32() <= ENV_PARTS_EVERY_SECONDS)
        {
            return;
        }
        let parts: Vec<EnvPart> =
            crate::net::json::parse_list(self.player.env_parts().as_bytes()).unwrap_or_default();
        self.env_parts = (
            Some(Instant::now()),
            parts
                .into_iter()
                .map(|p| (p.key, p.name, p.group))
                .collect(),
        );
    }

    fn take_spectrum(&mut self) -> Option<Arc<Vec<u8>>> {
        let spectrogram = self
            .spectrogram
            .as_mut()
            .filter(|s| s.serial == self.serial)?;
        if let Some(done) = spectrogram
            .pending
            .as_mut()
            .and_then(crate::background::Task::poll)
        {
            spectrogram.picture = done;
            spectrogram.pending = None;
        }
        spectrogram.picture.clone()
    }

    /// The score's accuracy and pp, else the profile's rank.
    fn player_sub_line(&self, load: &Load) -> String {
        let score = load.loader.score.as_ref().map(shell_json);
        let player = self.card.player.as_ref().map(shell_json);
        bsr_shell_library::cards::Facts {
            score: score.as_ref(),
            player: player.as_ref(),
            ..Default::default()
        }
        .player_sub()
    }

    /// The profile's name, else the replay's.
    fn song_info(&self, load: &Load) -> Option<SongInfo> {
        let session = load.loader.session.as_ref()?;
        let profile = self.card.player.as_ref();
        let sub = [
            text_of(session, "songSubName"),
            text_of(session, "songAuthor"),
        ]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        Some(SongInfo {
            title: text_of(session, "songName"),
            sub,
            difficulty: text_of(session, "difficulty"),
            player: profile
                .map(|p| text_of(p, "name"))
                .filter(|p| !p.is_empty())
                .or_else(|| {
                    load.loader
                        .replay_info
                        .as_ref()
                        .map(|r| text_of(r, "playerName"))
                        .filter(|p| !p.is_empty())
                }),
            player_sub: self.player_sub_line(load),
            player_country: profile
                .and_then(|p| p["country"].as_str())
                .filter(|c| !c.is_empty())
                .map(str::to_lowercase),
        })
    }

    /// The loading lines; a song without sound says why once the load's own steps are done.
    fn loading_status(&self, load: &Load, duration: f64) -> String {
        let mut lines: Vec<String> = Vec::new();
        if !load.started && !load.loader.status.is_empty() {
            lines.push(load.loader.status.clone());
        }
        if load.loader.session.is_some() {
            let status: ReplayStatus = player_state::parse(&self.player.replay_status());
            // a live recording's frames never complete while it plays
            if status.frames_complete == Some(false) && load.live.is_none() {
                let received = status.frames_received.unwrap_or(0);
                lines.push(match status.frame_count.filter(|c| *c > 0) {
                    Some(count) => format!("frames {received} / {count}"),
                    None => format!("frames {received}"),
                });
            }
            if self.audio.decoding() && self.audio.decoded_seconds() < duration - 1.0 {
                lines.push(format!(
                    "song {} s decoded",
                    bsr_shell_core::number::js_to_fixed(self.audio.decoded_seconds(), 0)
                ));
            }
        } else {
            if !load.loader.is_preview() {
                if !load
                    .loader
                    .marks
                    .iter()
                    .any(|m| m.0 == "replayHead" || m.0 == "replay")
                {
                    lines.push("replay…".into());
                } else if !load.loader.replay_ready {
                    lines.push("replay frames…".into());
                }
            }
            if !load.loader.map_ready {
                lines.push("map…".into());
            }
            if let (Some(env), false) = (&load.env, load.env_done) {
                lines.push(format!("environment {env}…"));
            }
        }
        if load.loader.failed.is_some() {
            lines.clear();
        }
        let status = lines.join("\n");
        match &load.song_note {
            Some((note, until))
                if status.is_empty() && load.loader.failed.is_none() && Instant::now() < *until =>
            {
                note.clone()
            }
            _ => status,
        }
    }

    /// How far the streamed frames and the decoded song reach (None: all of both is in).
    fn buffered(&self, load: &Load, duration: f64) -> Option<(f32, String)> {
        let frames = load.loader.frames_to;
        let song = self.audio.decoding().then(|| self.audio.decoded_seconds());
        load.loader.session.as_ref()?;
        bsr_shell_play::timeline::buffered(frames, song, duration)
            .map(|(fraction, title)| (fraction as f32, title))
    }
}

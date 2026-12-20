use crate::hooks::Clock;
use crate::session::Session;
use crate::Player;
use bsr_engine::vivify::VivifyRenderer;
use bsr_format::bsor;
use bsr_game::audio::audio_link::{AudioLink, Pcm};
use bsr_game::GameplayType;
use serde_json::json;

const AUDIO_LINK_BUDGET_MS: f64 = 2.0;

#[derive(Default)]
pub(crate) struct AudioLinkState {
    pub(crate) analysis: Option<AudioLink>,
    texels: Vec<f32>,
    shown: bool,
    pub(crate) diag: AudioLinkDiag,
}

impl AudioLinkState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn frame(
        &mut self,
        vivify: &mut VivifyRenderer,
        queue: &wgpu::Queue,
        pcm: Option<Pcm>,
        session: &Session,
        time: f64,
        crossing: Option<f32>,
        capture_freeze: Option<u32>,
        clock: &Clock,
    ) {
        let Some(pcm) = pcm else {
            if self.analysis.take().is_some() && self.shown {
                vivify.set_audio_link_texels(queue, None);
                self.shown = false;
            }
            return;
        };
        let diag = &mut self.diag;
        let audio_link = self.analysis.get_or_insert_with(|| {
            diag.made_at = Some(clock.start + clock.elapsed());
            AudioLink::new()
        });
        let times = &session.game.level().replay.times;
        if audio_link.frame_count() != times.len() {
            audio_link.set_frames(times);
        }
        let (t_al, paused) = match (crossing, capture_freeze) {
            (Some(c), Some(n)) => (c, Some(n)),
            _ => (time as f32, None),
        };
        let bg = Clock::new();
        let dfts = audio_link.dfts;
        let mut more = || bg.elapsed() < AUDIO_LINK_BUDGET_MS;
        let window = audio_link.prepare(pcm, t_al, &mut more);
        if window && paused.is_none() {
            audio_link.fill_ahead(pcm, &mut more);
        }
        let bg_ms = bg.lap();
        diag.bg_dfts += audio_link.dfts - dfts;
        let dfts = audio_link.dfts;
        if window {
            audio_link.texture(
                pcm,
                t_al,
                paused,
                session.song_length,
                &[[0.0; 4]; 4],
                &mut self.texels,
            );
            vivify.set_audio_link_analysis(queue, &self.texels);
            if diag.shown_at.is_none() {
                diag.shown_at = Some(bg.start + bg.elapsed());
            }
            if diag.exact_at.is_none() && audio_link.exact_at(time as f32) {
                diag.exact_at = Some(bg.start + bg.elapsed());
            }
            self.shown = true;
        } else if self.shown {
            vivify.set_audio_link_texels(queue, None);
            self.shown = false;
            diag.drops += 1;
        }
        let tex_ms = bg.lap();
        diag.tex_dfts += audio_link.dfts - dfts;
        diag.frames += 1;
        diag.bg_ms += bg_ms;
        diag.tex_ms += tex_ms;
        diag.last_bg = bg_ms;
        diag.last_tex = tex_ms;
        diag.max_bg = diag.max_bg.max(bg_ms);
        diag.max_tex = diag.max_tex.max(tex_ms);
    }
}

#[derive(Default)]
pub(crate) struct AudioLinkDiag {
    pub(crate) pcm: Vec<[f64; 5]>,
    pub(crate) made_at: Option<f64>,
    pub(crate) shown_at: Option<f64>,
    pub(crate) exact_at: Option<f64>,
    pub(crate) frames: u64,
    pub(crate) bg_ms: f64,
    pub(crate) tex_ms: f64,
    pub(crate) last_bg: f64,
    pub(crate) last_tex: f64,
    pub(crate) max_bg: f64,
    pub(crate) max_tex: f64,
    pub(crate) bg_dfts: u64,
    pub(crate) tex_dfts: u64,
    pub(crate) drops: u64,
}

impl Player {
    /// `complete`: the decode at FMOD's mixer rate (44.1 kHz), which the game's GetSpectrumData
    /// reads.
    pub fn set_song_pcm(
        &mut self,
        pcm: Vec<f32>,
        rate: f32,
        complete: bool,
        right: Option<Vec<f32>>,
    ) {
        self.audio_link.analysis = None;
        self.song_view.pcm_serial += 1;
        self.song_right = self.audio_link_wanted().then(|| right.unwrap_or_default());
        if let Some(r) = &self.song_right {
            self.audio_link.diag.pcm.push([
                Clock::new().start,
                pcm.len() as f64,
                rate as f64,
                complete as u8 as f64,
                r.len() as f64,
            ]);
        }
        self.spectrogram.set_pcm(pcm, rate, complete);
    }

    pub fn append_song_pcm(&mut self, pcm: &[f32], rate: f32, from: u32) {
        self.audio_link.analysis = None;
        self.spectrogram.append_pcm(pcm, rate, from as usize);
    }

    pub fn audio_link_wanted(&self) -> bool {
        if let Some(session) = &self.session {
            return session.audio_link;
        }
        let incoming = &self.incoming;
        let Some(Ok(info)) = incoming.map.info() else {
            return false;
        };
        info.find_difficulty(&incoming.mode, &incoming.difficulty)
            .is_some_and(|(_, d)| d.requirements(info.format).iter().any(|r| r == "AudioLink"))
    }

    pub fn audio_link_state(&self) -> String {
        let diag = &self.audio_link.diag;
        let analysis = self.audio_link.analysis.as_ref().map(|al| {
            json!({
                "frames": al.frame_count(), "prefix": al.prefix(), "computed": al.computed(), "dfts": al.dfts,
                "heapMB": (al.heap_bytes() as f64 / 1e4).round() / 100.0, "shown": self.audio_link.shown,
                "exact": al.exact_at(self.vivify_time),
            })
        });
        let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
        json!({
            "wanted": self.audio_link_wanted(),
            "session": self.session.as_ref().map(|s| s.audio_link),
            "reads": self.renderer.vivify.as_ref().is_some_and(|v| v.reads_audio_link()),
            "pcm": diag.pcm,
            "whole": self.spectrogram.whole_pcm().map(|(p, r)| json!([p.len(), r])),
            "right": self.song_right.as_ref().map(|r| r.len()),
            "analysis": analysis,
            "times": {"made": diag.made_at, "shown": diag.shown_at, "exact": diag.exact_at},
            "cost": {
                "frames": diag.frames, "bgMs": r3(diag.bg_ms), "texMs": r3(diag.tex_ms), "lastBg": r3(diag.last_bg), "lastTex": r3(diag.last_tex),
                "maxBg": r3(diag.max_bg), "maxTex": r3(diag.max_tex), "bgDfts": diag.bg_dfts, "texDfts": diag.tex_dfts, "drops": diag.drops,
            },
        })
        .to_string()
    }

    pub fn audio_link_read_start(&mut self) -> bool {
        self.renderer
            .vivify
            .as_mut()
            .is_some_and(|v| v.audio_link_read_start(&self.gpu.device, &self.gpu.queue))
    }

    pub fn audio_link_texels(&mut self) -> Vec<f32> {
        self.renderer
            .vivify
            .as_mut()
            .and_then(|v| v.audio_link_read())
            .unwrap_or_default()
    }

    pub fn spectrum(&self) -> Vec<f32> {
        self.spectrogram.bands().to_vec()
    }

    /// NoteCutSoundEffectManager's cut sounds.
    pub fn cut_sounds(&self) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let level = session.game.level();
        let mut sounds = bsr_game::scoring::cut_sounds::cut_sounds(level);
        sounds.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.note.cmp(&b.note)));
        let mut out = Vec::with_capacity(sounds.len() * 6);
        for c in sounds {
            let n = &level.notes[c.note as usize];
            let result = match n.result {
                bsr_game::level::NoteResult::Good => 1.0,
                bsr_game::level::NoteResult::Bad => 2.0,
                bsr_game::level::NoteResult::Miss => 3.0,
                _ => 0.0,
            };
            out.extend_from_slice(&[
                c.time,
                if c.color == bsr_format::beatmap::ColorType::A {
                    0.0
                } else {
                    1.0
                },
                c.short as u8 as f32,
                c.mult,
                result,
                n.cut_at,
            ]);
        }
        out
    }

    pub fn cut_sound_envelopes(&self) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let level = session.game.level();
        let mut sounds = bsr_game::scoring::cut_sounds::cut_sounds(level);
        sounds.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.note.cmp(&b.note)));
        let mut out = Vec::new();
        for env in bsr_game::scoring::cut_sounds::before_cut_envelopes(level, &sounds) {
            out.push(env.len() as f32);
            for (t, v) in env {
                out.push(t);
                out.push(v);
            }
        }
        out
    }

    pub fn hit_times(&self, real: bool) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let level = session.game.level();
        let sounds = |n: u32| {
            matches!(
                level.notes[n as usize].gameplay,
                GameplayType::Normal | GameplayType::BurstSliderHead
            )
        };
        let mut out: Vec<f32> = if real {
            let events = &level.replay.events;
            (0..events.len())
                .filter(|&e| {
                    matches!(
                        events[e].event_type,
                        bsor::NoteEventType::Good | bsor::NoteEventType::Bad
                    ) && !events[e].is_bomb
                })
                .filter(|&e| level.event_note(e).is_some_and(sounds))
                .map(|e| events[e].delivered_at)
                .filter(|t| t.is_finite())
                .collect()
        } else {
            (0..level.notes.len() as u32)
                .filter(|&n| !level.notes[n as usize].fake && sounds(n))
                .map(|n| level.notes[n as usize].time)
                .collect()
        };
        out.sort_by(f32::total_cmp);
        out
    }

    /// FireEffect's last continuous segment ends with the song.
    pub fn set_song_length(&mut self, seconds: f32) {
        let Some(session) = &mut self.session else {
            return;
        };
        if !(seconds > 0.0) || seconds == session.song_length {
            return;
        }
        session.song_length = seconds;
        if let Some((show, _)) = &session.lights {
            self.renderer
                .set_fire_events(show.fire_color_events(), seconds);
        }
    }
}

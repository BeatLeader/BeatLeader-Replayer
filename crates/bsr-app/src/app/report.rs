use serde_json::{json, Value};

use super::App;

impl App {
    /// Remade every 30 frames, with the mean frame CPU of the last 120 frames.
    pub(super) fn diag_line(&mut self) -> Option<String> {
        if !self.opts.diag {
            return None;
        }
        if self.diag_text.is_none() || self.frames.is_multiple_of(30) {
            let recent = self.frame_ms.len().min(120);
            let cpu = if recent == 0 {
                0.0
            } else {
                self.frame_ms[self.frame_ms.len() - recent..]
                    .iter()
                    .map(|c| *c as f64)
                    .sum::<f64>()
                    / recent as f64
            };
            let session = self.load.as_ref().and_then(|l| l.loader.session.as_ref());
            let song = session
                .and_then(|s| s["songName"].as_str())
                .unwrap_or("")
                .to_owned();
            let player = self
                .card
                .player
                .as_ref()
                .and_then(|p| p["name"].as_str())
                .map(str::to_owned)
                .or_else(|| {
                    self.load
                        .as_ref()
                        .and_then(|l| l.loader.replay_info.as_ref())
                        .and_then(|r| r["playerName"].as_str())
                        .map(str::to_owned)
                })
                .filter(|p| !p.is_empty());
            let title = if session.is_some() {
                format!(
                    "{song}{}",
                    player.map_or(String::new(), |p| format!(" · {p}"))
                )
            } else {
                String::new()
            };
            let env = self.loaded_env.clone().unwrap_or_default();
            self.diag_text = Some(format!(
                "{env}{} · frame cpu {} ms",
                if title.is_empty() {
                    String::new()
                } else {
                    format!(" · {title}")
                },
                bsr_shell_core::number::js_to_fixed(cpu, 3)
            ));
        }
        self.diag_text.clone()
    }

    pub fn report(&mut self) -> Value {
        let marks = self
            .load
            .as_ref()
            .map(|l| l.loader.marks.clone())
            .unwrap_or_default();
        let record = self.audio.record();
        let mut sorted = self.frame_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let percentile = |p: f64| {
            sorted
                .get(((sorted.len() as f64 - 1.0) * p).round() as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let bench_threads = self.bench_threads_ms_per_frame();
        json!({
            "marks": marks,
            "firstFrameMs": self.first_frame_ms,
            "readyMs": self.ready_ms,
            "frames": self.frames,
            "frameCpuMs": {"p50": percentile(0.5), "p90": percentile(0.9), "p99": percentile(0.99), "n": sorted.len()},
            "cinema": self.cinema_report(),
            "vivifyVideos": self.vivify_videos_report(),
            "audio": {"rate": self.audio.rate, "channels": self.audio.channels, "buffers": record.buffers, "lateFrames": record.late_frames, "decodeMs": [self.audio.decode_ms.0, self.audio.decode_ms.1], "duration": self.audio.clock.duration, "songRate": self.audio.song_rate()},
            "hits": self.hit_sounds.log.len(),
            "hitLog": self.hit_sounds.log.iter().take(20000).map(|r| r.to_vec()).collect::<Vec<_>>(),
            "hitTimes": self.hit_sounds.times(),
            "hitPitches": self.hit_sounds.pitches(),
            "net": self.net.counts.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<String, Value>>(),
            "failed": self.load.as_ref().and_then(|l| l.loader.failed.clone()),
            "reloads": self.reloads,
            "watchPolling": self.load.as_ref().and_then(|l| l.watch.as_ref().map(|w| w.polling())),
            "shots": self.shots.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "adapter": self.player.adapter_info(),
            "requests": self.requests,
            "initMarks": self.init_marks,
            "bench": self.bench,
            "processCpuMsPerFrame": match self.bench_cpu {
                (Some(a), Some(b)) if !self.bench.is_empty() => json!((b - a) * 1000.0 / self.bench.len() as f64),
                _ => Value::Null,
            },
            "benchThreadsMsPerFrame": bench_threads,
            "reesabersBuildMs": self.reesabers.first_frame_ms,
            "frameProfile": serde_json::from_str::<Value>(&self.player.frame_profile()).unwrap_or(Value::Null),
        })
    }

    /// [thread name, ms per frame] over the sweep, the costliest first.
    fn bench_threads_ms_per_frame(&self) -> Vec<Value> {
        let (before, after) = &self.bench_threads;
        let frames = self.bench.len().max(1) as f64;
        let mut per_frame: Vec<(String, f64)> = after
            .iter()
            .map(|group| {
                let start = before
                    .iter()
                    .find(|b| b.name == group.name)
                    .map_or(0.0, |b| b.cpu_ms);
                (group.name.clone(), (group.cpu_ms - start) / frames)
            })
            .filter(|(_, ms)| *ms > 0.0)
            .collect();
        per_frame.sort_by(|x, y| y.1.total_cmp(&x.1));
        per_frame
            .into_iter()
            .map(|(name, ms)| json!([name, (ms * 1000.0).round() / 1000.0]))
            .collect()
    }
}

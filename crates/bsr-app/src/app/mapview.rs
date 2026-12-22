//! The map view: beat steps, bookmarks and the map's hash. Its leaderboard, the switches between a score's replay and
//! the preview (map_switch) and the Notes choice have their own modules.

use std::path::Path;

use bsr_shell_core::json::Json;
use bsr_shell_play::mapview::{self, Wheel};
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use crate::background::Task;
use crate::load::PreviewMap;
use crate::ui::Icon;

/// What "Map preview" opens again.
#[derive(Clone, Debug)]
pub(super) struct MapView {
    pub(super) map: PreviewMap,
}

/// A local folder's or zip's SongCore hash, computed off the UI thread for the load of `serial`.
pub(super) struct LocalHash {
    serial: u32,
    hash: Option<String>,
    task: Option<Task<Option<String>>>,
}

pub(super) fn folder_hash(dir: &Path) -> Option<String> {
    let info = crate::load::find_file(dir, "Info.dat")?;
    let bytes = std::fs::read(info).ok()?;
    bsr_shell_library::songcore::level_hash(&bytes, &mut |name| {
        crate::load::find_file(dir, name).and_then(|p| std::fs::read(p).ok())
    })
}

/// Info.dat at the root or in one folder; names matched without case.
fn zip_hash(zip: &[u8]) -> Option<String> {
    let entries = bsr_format::zip::read_zip(zip).ok()?;
    let info = entries.iter().find(|e| {
        e.name
            .rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("info.dat"))
    })?;
    let base = info
        .name
        .rsplit_once('/')
        .map_or(String::new(), |(d, _)| format!("{d}/"));
    bsr_shell_library::songcore::level_hash(&info.data, &mut |name| {
        let want = format!("{base}{name}").to_lowercase();
        entries
            .iter()
            .find(|e| e.name.to_lowercase() == want)
            .map(|e| e.data.clone())
    })
}

impl App {
    pub(crate) fn in_map_view(&self) -> bool {
        self.load.as_ref().is_some_and(|l| l.map_view.is_some())
    }

    fn map_session_plays(&self) -> bool {
        self.in_map_view()
            && self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some())
    }

    /// The leaderboard's (hash, difficulty, mode); a local map's hash once computed.
    pub(super) fn map_view_target(&self) -> Option<(Option<String>, String, String)> {
        let l = self.load.as_ref().filter(|l| l.map_view.is_some())?;
        let mode = if l.loader.mode.is_empty() {
            "Standard".to_owned()
        } else {
            l.loader.mode.clone()
        };
        Some((
            l.loader.map_hash.clone().or_else(|| self.map_view_hash()),
            l.loader.difficulty.clone(),
            mode,
        ))
    }

    /// A local or zip map's SongCore hash, once computed.
    pub(super) fn map_view_hash(&self) -> Option<String> {
        self.local_hash
            .as_ref()
            .filter(|h| h.serial == self.serial)
            .and_then(|h| h.hash.clone())
    }

    /// A local or zip map's SongCore hash is computed on a thread once the map is in; then its leaderboard is asked for.
    pub(super) fn local_hash_tick(&mut self) {
        let serial = self.serial;
        let Some(l) = self.load.as_ref().filter(|l| {
            l.map_view.is_some() && l.loader.map_hash.is_none() && l.loader.map_complete
        }) else {
            return;
        };
        match &mut self.local_hash {
            Some(local) if local.serial == serial => {
                let Some(done) = local.task.as_mut().and_then(Task::poll) else {
                    return;
                };
                local.task = None;
                let Some(hash) = done else {
                    return;
                };
                local.hash = hash.clone();
                self.event("localHash", json!({"hash": hash}));
                if hash.is_some() {
                    self.leaderboard_want(1);
                }
            }
            _ => {
                let task = if let Some(local) = &l.loader.local {
                    let dir = local.dir.clone();
                    Task::spawn(move || folder_hash(&dir))
                } else if let Some(zip) = &l.loader.zip {
                    let zip = zip.clone();
                    Task::spawn(move || zip_hash(&zip))
                } else {
                    return;
                };
                self.local_hash = Some(LocalHash {
                    serial,
                    hash: None,
                    task: Some(task),
                });
            }
        }
    }

    pub(super) fn map_key(&self) -> String {
        self.map_view_target()
            .map_or_else(String::new, |(hash, difficulty, mode)| {
                format!("{}|{difficulty}|{mode}", hash.unwrap_or_default())
            })
    }

    /// A precision slot's 1/N beat step along the BPM regions.
    pub fn map_view_step(&mut self, precision_box: usize, direction: i32) {
        if !self.map_session_plays() {
            return;
        }
        let regions = self.player.bpm_regions();
        let mut origins: Vec<f64> = regions.chunks(3).map(|r| r[0] as f64).collect();
        if origins.is_empty() {
            origins.push(0.0);
        }
        let t = self.current_time();
        let beat = self.player.time_to_beat(t as f32) as f64;
        let denominator = self.precision[precision_box.min(1)][1].max(1);
        let target = mapview::step_beat(beat, 1.0 / denominator as f64, direction, &origins);
        let to = self.player.beat_to_time(target as f32) as f64;
        self.seek(to.max(0.0).min(self.duration()));
    }

    /// Seek directly to a beat (from the editable beat readout or arrow snap seek).
    pub fn seek_beat(&mut self, beat: f64) {
        if !beat.is_finite() {
            return;
        }
        let to = self.player.beat_to_time(beat.max(0.0) as f32) as f64;
        self.seek(to.clamp(0.0, self.duration()));
    }

    /// False: not the map view (the replay's wheel seek handles it).
    pub fn map_view_wheel(&mut self, wheel: Wheel, ctrl: bool) -> bool {
        if !self.map_session_plays() || !self.settings.truthy(keys::WHEEL_SEEK) {
            return false;
        }
        if ctrl {
            let delta = if wheel.delta_y != 0.0 {
                wheel.delta_y
            } else if wheel.shift {
                wheel.delta_x
            } else {
                0.0
            };
            if delta != 0.0 {
                self.step_precision_denom(self.precision_slot, delta < 0.0, wheel.shift);
            }
            return true;
        }
        let now = self.ms();
        let steps = self.wheel_steps.take(wheel, now);
        if steps != 0 {
            self.map_view_step(self.precision_slot, steps);
        }
        true
    }

    /// The previous / next bookmark (0.4 s back tolerance while playing).
    pub fn bookmark_step(&mut self, direction: i32) {
        if !self.map_session_plays() {
            return;
        }
        let Some(list) = self.bookmarks.clone().filter(|b| !b.is_empty()) else {
            return;
        };
        let times: Vec<f64> = list.iter().map(|b| b.time).collect();
        let t = self.current_time();
        let found = if direction > 0 {
            mapview::bookmark_after(&times, t)
        } else {
            let tolerance = if self.audio.clock.playing { 0.4 } else { 0.01 };
            mapview::bookmark_before(&times, t, tolerance)
        };
        match found {
            None => self.notify(
                if direction > 0 {
                    "No later bookmark"
                } else {
                    "No earlier bookmark"
                },
                Some(Icon::Bookmark),
            ),
            Some(i) => {
                self.seek(list[i].time);
                let name = if list[i].name.is_empty() {
                    "Bookmark".to_owned()
                } else {
                    list[i].name.clone()
                };
                self.notify(&name, Some(Icon::Bookmark));
            }
        }
    }

    pub fn set_precision(&mut self, precision: [[u32; 2]; 2]) {
        self.precision = [[1, precision[0][1].max(1)], [1, precision[1][1].max(1)]];
        self.store.set(
            mapview::STORAGE_KEY,
            Json::str(&mapview::precision_text(&self.precision)),
        );
    }

    pub fn set_precision_slot(&mut self, slot: usize) {
        self.precision_slot = slot.min(1);
        self.store.set(
            "bsr.seekPrecisionSlot",
            Json::str(if self.precision_slot == 1 { "1" } else { "0" }),
        );
    }

    pub fn toggle_precision_slot(&mut self) {
        self.set_precision_slot(if self.precision_slot == 0 { 1 } else { 0 });
    }

    pub fn step_precision_denom(&mut self, slot: usize, finer: bool, by_one: bool) {
        let slot = slot.min(1);
        let cur = self.precision[slot][1].max(1);
        let next = if by_one {
            if finer {
                (cur + 1).min(64)
            } else {
                cur.saturating_sub(1).max(1)
            }
        } else if finer {
            (cur * 2).min(64)
        } else {
            ((cur as f64 / 2.0).round() as u32).max(1)
        };
        let mut p = self.precision;
        p[slot] = [1, next];
        self.set_precision(p);
    }
}

//! The Hit scores tab's configs (web/hit-scores-ui.js; the pure parts in bsr_shell::hsvedit): the viewer's own configs
//! in the hitScoreConfigs setting ({id, name, config, updated, from}), selected as "local:<id>"; imports, exports,
//! deletes with Undo, and the replay's cuts for the editor's histograms.

use std::sync::Arc;

use bsr_shell::hsvedit;
use bsr_shell::json::{obj_set, Json};
use serde_json::json;

use super::App;
use crate::net::{Cache, Reply};

/// One good cut.
#[derive(Clone, Debug)]
pub struct Cut {
    pub gameplay: &'static str,
    pub total: f64,
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub td: f64,
}

#[derive(Clone, Debug, Default)]
pub struct HsvStats {
    pub cuts: Vec<Cut>,
    pub misses: usize,
    pub bad: usize,
    pub bombs: usize,
}

impl HsvStats {
    /// A histogram's values: `value` of the cuts whose gameplay is in `cuts`.
    pub fn values(&self, cuts: &[&str], value: &str) -> Vec<f64> {
        self.cuts
            .iter()
            .filter(|c| cuts.contains(&c.gameplay))
            .map(|c| match value {
                "before" => c.before,
                "center" => c.center,
                "after" => c.after,
                "td" => c.td,
                _ => c.total,
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub enum StatsView {
    /// No replay: a map preview, or nothing loaded.
    #[default]
    None,
    Pending,
    Ready(Arc<HsvStats>),
}

#[derive(Clone, Debug, Default)]
pub struct HsvView {
    /// (text, error, Undo follows); `serial` counts the messages.
    pub message: Option<(String, bool, bool)>,
    pub serial: u32,
    /// The last import succeeded: the import box closes.
    pub imported: bool,
    /// What plays, in words.
    pub active: String,
    /// The shared ?hsvConfig='s name, once loaded.
    pub shared: Option<String>,
    pub stats: StatsView,
}

#[derive(Default)]
enum Gather {
    #[default]
    Idle,
    Running {
        serial: u32,
        t: f64,
        end: f64,
        acc: HsvStats,
        seen: std::collections::HashSet<u64>,
    },
    Done {
        serial: u32,
        stats: Arc<HsvStats>,
    },
}

#[derive(Default)]
pub(super) struct HsvApp {
    message: Option<(String, bool, bool)>,
    serial: u32,
    imported: bool,
    /// (index, config, was selected) of the deleted config while its message shows.
    undo: Option<(usize, Json, bool)>,
    /// (request, BeatLeader id or None for a plain URL, the name from the URL)
    imports: Vec<(u64, Option<String>, String)>,
    /// The shared ?hsvConfig='s (id, name, JSON) once fetched.
    pub shared: Option<(String, String, Json)>,
    /// The replay player's config's name.
    pub player_name: Option<String>,
    gather: Gather,
    /// (name, JSON) waiting for the save dialog.
    export: Option<(String, Json)>,
}

/// Whether a local config list entry is `id` ("local:<id>").
fn is_local(x: &Json, id: &str) -> bool {
    x.get("id")
        .map(Json::to_js_string)
        .is_some_and(|i| format!("local:{i}") == id)
}

/// addLocal's id: Date.now() in base 36 and four random base-36 digits.
fn random_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let b36 = |mut n: u64, len: Option<usize>| {
        let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut s = Vec::new();
        loop {
            s.push(digits[(n % 36) as usize]);
            n /= 36;
            if n == 0 && len.is_none_or(|l| s.len() >= l) {
                break;
            }
        }
        s.reverse();
        String::from_utf8(s).unwrap_or_default()
    };
    let r = std::collections::hash_map::RandomState::new();
    use std::hash::{BuildHasher, Hasher};
    let mut h = r.build_hasher();
    h.write_u64(ms);
    format!(
        "{}{}",
        b36(ms, None),
        b36(h.finish() % (36u64.pow(4)), Some(4))
    )
}

impl App {
    fn hsv_local(&self) -> Vec<Json> {
        self.settings
            .get("hitScoreConfigs")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default()
    }

    fn hsv_selected(&self) -> String {
        self.settings
            .get("hitScoreConfig")
            .filter(|v| v.truthy())
            .map_or_else(|| "master".to_owned(), Json::to_js_string)
    }

    fn hsv_message(&mut self, text: &str, error: bool, undo: bool) {
        self.hsv_ui.message = Some((text.to_owned(), error, undo));
        self.hsv_ui.serial += 1;
        if !undo {
            self.hsv_ui.undo = None;
        }
        self.event("hsv", json!({"message": text, "error": error}));
    }

    pub(super) fn hsv_message_pub(&mut self, text: &str, error: bool) {
        self.hsv_message(text, error, false);
    }

    fn hsv_save_local(&mut self, list: Vec<Json>) {
        self.set("hitScoreConfigs", Json::Arr(list));
    }

    /// addLocal: a new config of the viewer's own, selected.
    pub(super) fn hsv_add(&mut self, name: &str, config: Json, from: Option<String>) -> String {
        let id = random_id();
        let name: String = name.chars().take(64).collect();
        let mut item = vec![
            ("id".into(), Json::str(&id)),
            (
                "name".into(),
                Json::Str(if name.is_empty() {
                    "Config".into()
                } else {
                    name
                }),
            ),
            ("config".into(), config),
            ("updated".into(), Json::Num(Self::wall_ms())),
        ];
        if let Some(f) = from {
            item.push(("from".into(), Json::Str(f)));
        }
        let mut list = self.hsv_local();
        list.push(Json::Obj(item));
        self.hsv_save_local(list);
        self.hsv_select(&format!("local:{id}"));
        id
    }

    fn wall_ms() -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_millis() as f64)
    }

    pub(super) fn hsv_select(&mut self, id: &str) {
        self.set("hitScoreConfig", Json::str(id));
        self.event("hsvSelect", json!({"id": id}));
    }

    /// The editor's change of a local config.
    pub(super) fn hsv_edit(&mut self, id: &str, config: Json) {
        let mut list = self.hsv_local();
        let Some(item) = list.iter_mut().find(|x| is_local(x, id)) else {
            return;
        };
        if let Json::Obj(o) = item {
            obj_set(o, "config", config);
            obj_set(o, "updated", Json::Num(Self::wall_ms()));
        }
        self.hsv_save_local(list);
    }

    pub(super) fn hsv_rename(&mut self, id: &str, name: &str) {
        let mut list = self.hsv_local();
        if let Some(Json::Obj(o)) = list.iter_mut().find(|x| is_local(x, id)) {
            obj_set(o, "name", Json::Str(name.chars().take(64).collect()));
        }
        self.hsv_save_local(list);
    }

    /// removeLocal: deleted with Undo; a selected one gives way to the Classic look.
    pub(super) fn hsv_delete(&mut self, id: &str) {
        let mut list = self.hsv_local();
        let Some(i) = list.iter().position(|x| is_local(x, id)) else {
            return;
        };
        let removed = list.remove(i);
        let was = self.hsv_selected() == id;
        self.hsv_save_local(list);
        if was {
            self.hsv_select("master");
        }
        let name = removed
            .get("name")
            .map(Json::to_js_string)
            .unwrap_or_default();
        self.hsv_message(&format!("Deleted \"{name}\"."), false, true);
        self.hsv_ui.undo = Some((i, removed, was));
    }

    pub(super) fn hsv_undo(&mut self) {
        let Some((i, removed, was)) = self.hsv_ui.undo.take() else {
            return;
        };
        let mut list = self.hsv_local();
        let id = removed
            .get("id")
            .map(Json::to_js_string)
            .unwrap_or_default();
        let name = removed
            .get("name")
            .map(Json::to_js_string)
            .unwrap_or_default();
        list.insert(i.min(list.len()), removed);
        self.hsv_save_local(list);
        if was {
            self.hsv_select(&format!("local:{id}"));
        }
        self.hsv_message(&format!("Restored \"{name}\"."), false, false);
    }

    /// importText: Broken / Incompatible / NewerVersion refused, an old one migrated, one failing validation kept to fix
    /// in the editor.
    pub(super) fn hsv_import_text(&mut self, text: &str, name: &str) -> bool {
        match hsvedit::import_text(text, name) {
            Ok((config, message, warn)) => {
                self.hsv_add(
                    if name.is_empty() {
                        "Imported config"
                    } else {
                        name
                    },
                    config,
                    None,
                );
                self.hsv_message(&message, warn, false);
                self.hsv_ui.imported = true;
                true
            }
            Err(message) => {
                self.hsv_message(&message, true, false);
                self.hsv_ui.imported = false;
                false
            }
        }
    }

    /// runImport's URL: a BeatLeader config id / link (GET /hsvconfig/{id}), else the URL's text.
    pub(super) fn hsv_import_url(&mut self, link: &str) {
        let link = link.trim();
        if link.is_empty() {
            return;
        }
        let (url, id, name) = match hsvedit::config_id_of(link) {
            Some(id) => (
                format!(
                    "{}/hsvconfig/{id}",
                    bsr_shell::sources::api_url("replayx.beatleader.com")
                ),
                Some(id),
                String::new(),
            ),
            None => {
                let lower = link.to_ascii_lowercase();
                let skip = if lower.starts_with("https://") {
                    Some(8)
                } else if lower.starts_with("http://") {
                    Some(7)
                } else {
                    None
                };
                let Some(rest) = skip.map(|k| &link[k..]) else {
                    self.hsv_message(
                        &format!("Not imported: {link} is not an http(s) URL"),
                        true,
                        false,
                    );
                    return;
                };
                // The name: the URL's last path segment, decoded, its extension off.
                let path = rest.split(['?', '#']).next().unwrap_or("");
                let file = path
                    .split_once('/')
                    .map_or("", |(_, p)| p.rsplit('/').next().unwrap_or(""));
                let n = hsvedit::import_name(&percent(file));
                (
                    link.to_owned(),
                    None,
                    if n.is_empty() {
                        "Imported config".into()
                    } else {
                        n
                    },
                )
            }
        };
        let r = self.net.get(&url, Cache::None, false);
        self.hsv_ui.imports.push((r, id, name));
    }

    pub(super) fn hsv_import_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self
            .hsv_ui
            .imports
            .iter()
            .position(|(r, _, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, id, name) = self.hsv_ui.imports.remove(k);
        let body = match &reply.result {
            Ok(b) => String::from_utf8_lossy(b).into_owned(),
            Err(e) => {
                let why = if id.is_some() && reply.status == Some(404) {
                    "no such config, or it is private".to_owned()
                } else {
                    e.to_string()
                };
                self.hsv_message(&format!("Not imported: {why}"), true, false);
                self.hsv_ui.imported = false;
                return true;
            }
        };
        match id {
            Some(id) => {
                let data = bsr_shell::json::parse(&body).unwrap_or(Json::Null);
                let config = data.get("config").cloned().unwrap_or(Json::Null);
                let r = bsr_shell::hsv::load_config(&config);
                if r.config.is_none() {
                    let why = r
                        .error
                        .clone()
                        .unwrap_or_else(|| bsr_shell::hsv::state_description(r.state, None));
                    self.hsv_message(&format!("Not imported: {why}"), true, false);
                    self.hsv_ui.imported = false;
                    return true;
                }
                let cname = data
                    .get("name")
                    .map(Json::to_js_string)
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("BeatLeader config {id}"));
                let json = if config.truthy() {
                    config
                } else {
                    r.config
                        .as_ref()
                        .map(bsr_shell::hsv::write_config)
                        .unwrap_or(Json::Null)
                };
                self.hsv_add(&cname, json, Some(id));
                self.hsv_message(
                    &format!(
                        "Imported BeatLeader config \"{}\".",
                        data.get("name").map(Json::to_js_string).unwrap_or_default()
                    ),
                    false,
                    false,
                );
                self.hsv_ui.imported = true;
            }
            None => {
                self.hsv_import_text(&body, &name);
            }
        }
        true
    }

    /// addLocal with the shared config's id as `from`.
    pub(super) fn hsv_import_shared(&mut self) {
        if let Some((id, name, json)) = self.hsv_ui.shared.clone() {
            self.hsv_add(&name, json, Some(id));
        }
    }

    /// exportSelected, through the save dialog.
    pub(super) fn hsv_export(&mut self) {
        let sel = self.hsv_selected();
        let entry = if let Some(l) = sel.strip_prefix("local:") {
            self.hsv_local()
                .into_iter()
                .find(|x| x.get("id").map(Json::to_js_string).as_deref() == Some(l))
                .map(|x| {
                    (
                        x.get("name").map(Json::to_js_string).unwrap_or_default(),
                        x.get("config").cloned().unwrap_or(Json::Null),
                    )
                })
        } else {
            hsvedit::BUILTINS
                .iter()
                .find(|b| b.0 == sel)
                .and_then(|b| hsvedit::builtin_json(b.0).map(|j| (b.1.to_owned(), j)))
        };
        let Some((name, json)) = entry.filter(|e| e.1.truthy()) else {
            self.hsv_message(
                "The game's look is not a HitScoreVisualizer config: nothing to export.",
                true,
                false,
            );
            return;
        };
        if self.pending_file.is_none() {
            let kind = crate::platform::FileDialog::ExportHsv;
            self.pending_file = Some((
                kind,
                crate::platform::file_dialog(kind, hsvedit::export_name(&name)),
            ));
            self.hsv_ui.export = Some((name, json));
        }
    }

    pub(super) fn hsv_files(
        &mut self,
        kind: crate::platform::FileDialog,
        paths: &[std::path::PathBuf],
    ) {
        use crate::platform::FileDialog as F;
        match kind {
            F::ImportHsv => {
                let Some(p) = paths.first() else { return };
                match std::fs::read_to_string(p) {
                    Ok(text) => {
                        let name = hsvedit::import_name(
                            &p.file_name()
                                .map(|f| f.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        );
                        self.hsv_import_text(&text, &name);
                    }
                    Err(e) => self.hsv_message(&format!("Not imported: {e}"), true, false),
                }
            }
            F::ExportHsv => {
                let Some((name, json)) = self.hsv_ui.export.take() else {
                    return;
                };
                let Some(p) = paths.first() else { return };
                match std::fs::write(p, json.stringify_pretty()) {
                    Ok(()) => self.hsv_message(&format!("Exported \"{name}\"."), false, false),
                    Err(e) => self.hsv_message(&format!("Not exported: {e}"), true, false),
                }
            }
            _ => {}
        }
    }

    /// The look that plays, in words.
    fn hsv_active(&self) -> String {
        if !self.settings.truthy("hitScores") {
            return "Hit scores are off.".into();
        }
        if let Some((_, name, _)) = &self.hsv_ui.shared {
            return format!("Shared config \"{name}\" (this page's link)");
        }
        let player = self
            .overlay
            .as_ref()
            .and_then(|o| o.player_config.as_ref())
            .is_some_and(|(_, c)| c.is_some());
        if !self.applier.game_view && self.settings.truthy("applyPlayerSettings") && player {
            return format!(
                "The replay player's config \"{}\" (Apply player's settings)",
                self.hsv_ui.player_name.clone().unwrap_or_default()
            );
        }
        let sel = self.hsv_selected();
        if let Some(b) = hsvedit::BUILTINS.iter().find(|b| b.0 == sel) {
            return format!("Playing: {}", b.1);
        }
        let local = sel.strip_prefix("local:").and_then(|l| {
            self.hsv_local()
                .into_iter()
                .find(|x| x.get("id").map(Json::to_js_string).as_deref() == Some(l))
        });
        match local {
            Some(x) => {
                let name = x.get("name").map(Json::to_js_string).unwrap_or_default();
                let usable = x
                    .get("config")
                    .map(bsr_shell::hsv::load_config)
                    .is_some_and(|r| r.usable);
                let has = x.get("config").is_some_and(Json::truthy);
                format!(
                    "Playing: {name}{}",
                    if usable {
                        ""
                    } else if has {
                        " (not usable: the Classic look plays)"
                    } else {
                        " (loading)"
                    }
                )
            }
            None => "Playing: Classic".into(),
        }
    }

    /// The editor's replay statistics: three 10 s windows of hit score records a frame, once per load.
    pub(super) fn hsv_stats_step(&mut self) {
        let replay = self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some() && !l.loader.is_preview());
        let tl = self
            .timeline
            .as_ref()
            .filter(|t| t.0 == self.serial)
            .and_then(|t| t.1.clone());
        let (Some(tl), true) = (tl, replay) else {
            return;
        };
        let (Some(first), Some(last)) = (
            tl.notes.first().map(|n| n[0]),
            tl.notes.last().map(|n| n[0]),
        ) else {
            return;
        };
        let serial = self.serial;
        let fresh = match &self.hsv_ui.gather {
            Gather::Idle => true,
            Gather::Running { serial: s, .. } | Gather::Done { serial: s, .. } => *s != serial,
        };
        if fresh {
            self.hsv_ui.gather = Gather::Running {
                serial,
                t: first - 2.0,
                end: last + 3.0,
                acc: HsvStats::default(),
                seen: Default::default(),
            };
        }
        for _ in 0..3 {
            let Gather::Running {
                t, end, acc, seen, ..
            } = &mut self.hsv_ui.gather
            else {
                return;
            };
            let recs: Vec<f64> = self
                .player
                .hit_scores((*t + 10.0) as f32, 10.0)
                .into_iter()
                .map(f64::from)
                .collect();
            for k in 0..recs.len() / bsr_shell::hit_scores::REC {
                let r = bsr_shell::hit_scores::decode(&recs, k);
                if !seen.insert(r.event.to_bits()) {
                    continue;
                }
                match r.kind {
                    "good" => acc.cuts.push(Cut {
                        gameplay: r.gameplay,
                        total: r.before + r.center + r.after_final + r.definition[5],
                        before: r.before,
                        center: r.center,
                        after: r.after_final,
                        td: r.cut_normal[2].abs(),
                    }),
                    "miss" => acc.misses += 1,
                    "bad" => acc.bad += 1,
                    "bomb" => acc.bombs += 1,
                    _ => {}
                }
            }
            *t += 10.0;
            if *t > *end {
                let stats = Arc::new(std::mem::take(acc));
                self.event("hsvStats", json!({"cuts": stats.cuts.len(), "misses": stats.misses, "bad": stats.bad, "bombs": stats.bombs}));
                self.hsv_ui.gather = Gather::Done { serial, stats };
                return;
            }
        }
    }

    pub(super) fn hsv_view(&mut self) -> HsvView {
        let stats = match &self.hsv_ui.gather {
            Gather::Done { serial, stats } if *serial == self.serial => {
                StatsView::Ready(stats.clone())
            }
            _ if self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some() && !l.loader.is_preview()) =>
            {
                StatsView::Pending
            }
            _ => StatsView::None,
        };
        HsvView {
            message: self.hsv_ui.message.clone(),
            serial: self.hsv_ui.serial,
            imported: self.hsv_ui.imported,
            active: self.hsv_active(),
            shared: self.hsv_ui.shared.as_ref().map(|s| s.1.clone()),
            stats,
        }
    }
}

/// decodeURIComponent of a path segment; invalid sequences kept as they are.
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| char::from(c).to_digit(16);
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn percent_takes_two_hex_digits_only() {
        assert_eq!(percent("my%20config.json"), "my config.json");
        assert_eq!(percent("%C3%A9"), "é");
        assert_eq!(percent("a%+5b"), "a%+5b");
        assert_eq!(percent("a%-5b"), "a%-5b");
        assert_eq!(percent("a%5"), "a%5");
        assert_eq!(percent("%zz"), "%zz");
    }
}

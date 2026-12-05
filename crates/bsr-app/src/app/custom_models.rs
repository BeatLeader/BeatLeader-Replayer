//! Models uploaded from the mods: sabers, notes and walls. The picked file is kept beside the settings
//! (custom-<kind>.bin, its name in state.json) and converted again on each start; the converted pack loads into the
//! player in slices and the previous model stays until the replacement draws.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bsr_shell_core::json::Json;
use serde_json::{json, Value};

use super::App;
use crate::net::{Cache, Reply};
use crate::platform::FileDialog;

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const STEP_MS: f64 = 6.0;
const STEP_DRAWS: u32 = 2;
const CONVERT_TIMEOUT: Duration = Duration::from_secs(90);
const SETUP_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Saber,
    Note,
    Wall,
}

impl ModelKind {
    pub const ALL: [ModelKind; 3] = [ModelKind::Saber, ModelKind::Note, ModelKind::Wall];

    /// The player's and the converter's name, and the UI's singular.
    pub fn id(self) -> &'static str {
        match self {
            ModelKind::Saber => "saber",
            ModelKind::Note => "note",
            ModelKind::Wall => "wall",
        }
    }

    pub fn many(self) -> &'static str {
        match self {
            ModelKind::Saber => "sabers",
            ModelKind::Note => "notes",
            ModelKind::Wall => "walls",
        }
    }

    fn capital(self) -> &'static str {
        match self {
            ModelKind::Saber => "Saber",
            ModelKind::Note => "Note",
            ModelKind::Wall => "Wall",
        }
    }

    fn files(self) -> &'static str {
        match self {
            ModelKind::Saber => ".saber, .whacker or .qsaber",
            ModelKind::Note => ".cyoob or .qbloq",
            ModelKind::Wall => ".box or .qwall",
        }
    }

    /// What the file picker takes.
    pub fn formats(self) -> &'static str {
        match self {
            ModelKind::Saber => {
                "SaberFactory .saber, CustomModels .whacker or legacy Quest .qsaber files."
            }
            ModelKind::Note => {
                "CustomModels .cyoob or legacy Quest .qbloq files. A note file with its own bomb replaces the bombs too."
            }
            ModelKind::Wall => "CustomModels .box or legacy Quest .qwall files.",
        }
    }

    pub fn enabled_key(self) -> &'static str {
        match self {
            ModelKind::Saber => "customSaberEnabled",
            ModelKind::Note => "customNoteEnabled",
            ModelKind::Wall => "customWallEnabled",
        }
    }

    pub fn url_key(self) -> &'static str {
        match self {
            ModelKind::Saber => "customSaberUrl",
            ModelKind::Note => "customNoteUrl",
            ModelKind::Wall => "customWallUrl",
        }
    }

    pub fn dialog(self) -> FileDialog {
        match self {
            ModelKind::Saber => FileDialog::CustomSaber,
            ModelKind::Note => FileDialog::CustomNote,
            ModelKind::Wall => FileDialog::CustomWall,
        }
    }

    fn converter(self) -> bsr_vivify::custom::Kind {
        match self {
            ModelKind::Saber => bsr_vivify::custom::Kind::Saber,
            ModelKind::Note => bsr_vivify::custom::Kind::Note,
            ModelKind::Wall => bsr_vivify::custom::Kind::Wall,
        }
    }

    /// state.json's key for the stored file's name.
    fn name_key(self) -> String {
        format!("bsr.custom{}File", self.capital())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelStatus {
    #[default]
    Default,
    Converting,
    Loading,
    Active,
    Error,
}

impl ModelStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelStatus::Default => "default",
            ModelStatus::Converting => "converting",
            ModelStatus::Loading => "loading",
            ModelStatus::Active => "active",
            ModelStatus::Error => "error",
        }
    }
}

/// What a kind's Custom model block shows.
#[derive(Clone, Debug)]
pub struct CustomModelView {
    pub kind: ModelKind,
    pub status: ModelStatus,
    pub text: String,
    pub error: bool,
}

struct Record {
    name: String,
    pack: Arc<Vec<u8>>,
}

enum Origin {
    /// A picked file: stored once it draws.
    Upload,
    Saved,
    Url(String),
}

struct Converted {
    record: Arc<Record>,
    /// The picked file's bytes (uploads only).
    original: Vec<u8>,
}

enum Job {
    Converting {
        rx: Receiver<Result<Converted, String>>,
        since: Instant,
        origin: Origin,
    },
    Fetching {
        request: u64,
        url: String,
    },
    Installing {
        record: Arc<Record>,
        since: Instant,
        original: Option<Vec<u8>>,
    },
}

#[derive(Default)]
struct Model {
    status: ModelStatus,
    error: String,
    /// The status line while a job runs.
    progress: Option<String>,
    /// The status line after an upload whose file could not be kept.
    note: Option<String>,
    active: Option<Arc<Record>>,
    /// custom_report's JSON for the active model.
    report: Option<Value>,
    /// The (enabled, url) settings this state was made for.
    intent: Option<(bool, String)>,
    job: Option<Job>,
    /// The stored file, converted once per run.
    saved: Option<Arc<Record>>,
}

impl Model {
    /// The report's `model` (name, author and the kind's fields) while a custom model draws.
    fn model(&self) -> Option<&Value> {
        self.active.as_ref()?;
        self.report
            .as_ref()
            .map(|r| &r["model"])
            .filter(|m| !m.is_null())
    }

    fn view(&self, kind: ModelKind) -> CustomModelView {
        let chosen = match &self.active {
            Some(record) => {
                let info = self.model();
                let name = info
                    .and_then(|m| m["name"].as_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or(record.name.as_str());
                let author = info
                    .and_then(|m| m["author"].as_str())
                    .filter(|a| !a.is_empty())
                    .map(|a| format!(" by {a}"))
                    .unwrap_or_default();
                let failed = self
                    .report
                    .as_ref()
                    .and_then(|r| r["stats"]["programs_failed"].as_f64())
                    .is_some_and(|n| n > 0.0);
                let failed = if failed {
                    " (some effects could not be translated)"
                } else {
                    ""
                };
                format!("Using {name}{author}{failed}.")
            }
            None => format!("Using the default {}.", kind.many()),
        };
        let error = !self.error.is_empty() && self.progress.is_none();
        let text = self
            .progress
            .clone()
            .or_else(|| error.then(|| self.error.clone()))
            .or_else(|| self.note.clone())
            .unwrap_or(chosen);
        CustomModelView {
            kind,
            status: self.status,
            text,
            error,
        }
    }
}

#[derive(Default)]
pub(super) struct CustomModels {
    models: [Model; 3],
    /// Converted URL files by (kind, URL), once per run.
    remote: Vec<(ModelKind, String, Arc<Record>)>,
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn url_name(url: &url::Url) -> Option<String> {
    let last = url.path_segments()?.next_back()?;
    let name = percent_encoding::percent_decode_str(last).decode_utf8_lossy();
    (!name.is_empty()).then(|| name.into_owned())
}

/// Reads (a path) and converts on a thread of its own.
fn convert_on_thread(
    kind: ModelKind,
    name: String,
    file: Result<PathBuf, Vec<u8>>,
    keep_original: bool,
) -> Receiver<Result<Converted, String>> {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new()
        .name("custom-model".into())
        .spawn(move || {
            let read = || -> Result<Vec<u8>, String> {
                match file {
                    Ok(path) => {
                        let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
                        if too_big {
                            return Err(format!("{} file exceeds 64 MiB.", kind.capital()));
                        }
                        std::fs::read(&path).map_err(|e| format!("{name}: {e}"))
                    }
                    Err(bytes) => Ok(bytes),
                }
            };
            let result = read().and_then(|bytes| {
                if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
                    return Err(format!(
                        "Choose a nonempty {} file up to 64 MiB.",
                        kind.id()
                    ));
                }
                let t = Instant::now();
                let now = move || t.elapsed().as_secs_f64() * 1000.0;
                let pack = bsr_vivify::custom::convert(kind.converter(), &bytes, &now)?;
                Ok(Converted {
                    record: Arc::new(Record {
                        name,
                        pack: Arc::new(pack),
                    }),
                    original: if keep_original { bytes } else { Vec::new() },
                })
            });
            let _ = tx.send(result);
        });
    if spawned.is_err() {
        let (tx, rx) = channel();
        let _ = tx.send(Err(format!("{} converter failed.", kind.capital())));
        return rx;
    }
    rx
}

impl App {
    /// Once per frame: a settings change starts over, then the running job's next step.
    pub(super) fn custom_models_tick(&mut self) {
        for kind in ModelKind::ALL {
            let intent = self.custom_intent(kind);
            if self.custom.models[kind as usize].intent.as_ref() != Some(&intent) {
                self.custom_restore(kind, intent);
            }
            self.custom_progress(kind);
        }
    }

    fn custom_intent(&self, kind: ModelKind) -> (bool, String) {
        let url = self
            .settings
            .get(kind.url_key())
            .map(Json::to_js_string)
            .unwrap_or_default();
        (self.settings.truthy(kind.enabled_key()), url)
    }

    /// The categories uploaded models draw instead of ReeSabers': sabers, notes and, with a note model's own bomb,
    /// bombs.
    pub(super) fn custom_uploads(&self) -> Vec<&'static str> {
        let model = |kind: ModelKind| &self.custom.models[kind as usize];
        let mut out = Vec::new();
        if model(ModelKind::Saber).active.is_some() {
            out.push("sabers");
        }
        if model(ModelKind::Note).active.is_some() {
            out.push("notes");
            let bomb = model(ModelKind::Note)
                .model()
                .is_some_and(|m| !m["bomb"].is_null());
            if bomb {
                out.push("bombs");
            }
        }
        out
    }

    /// Nothing converts or loads: held shots and the bench wait for that.
    pub(super) fn custom_models_settled(&self) -> bool {
        self.custom
            .models
            .iter()
            .all(|m| m.job.is_none() && m.intent.is_some())
    }

    pub(super) fn custom_models_view(&self) -> [CustomModelView; 3] {
        ModelKind::ALL.map(|kind| self.custom.models[kind as usize].view(kind))
    }

    fn custom_restore(&mut self, kind: ModelKind, intent: (bool, String)) {
        let _ = self.player.custom_cancel(kind.id());
        let m = &mut self.custom.models[kind as usize];
        m.intent = Some(intent.clone());
        m.job = None;
        m.note = None;
        m.error.clear();
        let (enabled, url) = intent;
        if !enabled {
            let _ = self.player.custom_clear(kind.id());
            m.status = ModelStatus::Default;
            m.progress = None;
            self.custom_activate(kind, None, None);
            return;
        }
        m.status = ModelStatus::Loading;
        m.progress = Some(format!("Loading custom {}…", kind.many()));
        if !url.is_empty() {
            return self.custom_from_url(kind, &url);
        }
        if let Some(record) = m.saved.clone() {
            return self.custom_install(kind, record, None);
        }
        match self.custom_stored(kind) {
            Some((name, path)) => {
                let rx = convert_on_thread(kind, name, Ok(path), false);
                self.custom.models[kind as usize].job = Some(Job::Converting {
                    rx,
                    since: Instant::now(),
                    origin: Origin::Saved,
                });
            }
            None => self.custom_failed(
                kind,
                format!(
                    "Upload a {} file to choose your custom {}.",
                    kind.files(),
                    kind.many()
                ),
            ),
        }
    }

    fn custom_from_url(&mut self, kind: ModelKind, source: &str) {
        let url = match url::Url::parse(source) {
            Ok(u) if matches!(u.scheme(), "http" | "https") => u,
            _ => {
                return self.custom_failed(
                    kind,
                    format!("{} URL must use HTTP or HTTPS.", kind.capital()),
                )
            }
        };
        let cached = self
            .custom
            .remote
            .iter()
            .find(|(k, u, _)| *k == kind && u == url.as_str())
            .map(|(.., r)| r.clone());
        if let Some(record) = cached {
            return self.custom_install(kind, record, None);
        }
        let request = self.net.get(url.as_str(), Cache::None, false);
        self.custom.models[kind as usize].job = Some(Job::Fetching {
            request,
            url: url.to_string(),
        });
    }

    /// A URL file's reply (`false`: not one).
    pub(super) fn custom_models_reply(&mut self, reply: &Reply) -> bool {
        let Some(kind) = ModelKind::ALL.into_iter().find(|k| {
            matches!(&self.custom.models[*k as usize].job, Some(Job::Fetching { request, .. }) if *request == reply.id)
        }) else {
            return false;
        };
        let Some(Job::Fetching { url, .. }) = self.custom.models[kind as usize].job.take() else {
            return true;
        };
        match &reply.result {
            Ok(bytes) if bytes.len() as u64 > MAX_BYTES => {
                self.custom_failed(kind, format!("{} file exceeds 64 MiB.", kind.capital()))
            }
            Ok(bytes) => {
                let name = url::Url::parse(&url)
                    .ok()
                    .and_then(|u| url_name(&u))
                    .unwrap_or_else(|| format!("Custom {}", kind.id()));
                let rx = convert_on_thread(kind, name, Err(bytes.clone()), false);
                self.custom.models[kind as usize].job = Some(Job::Converting {
                    rx,
                    since: Instant::now(),
                    origin: Origin::Url(url),
                });
            }
            Err(e) => {
                let error = match reply.status {
                    Some(status) if status >= 400 => {
                        format!("{} download: HTTP {status}", kind.capital())
                    }
                    _ => format!("{} download: {e}", kind.capital()),
                };
                self.custom_failed(kind, error);
            }
        }
        true
    }

    /// The file dialog's pick.
    pub(super) fn custom_upload(&mut self, kind: ModelKind, path: &Path) {
        let _ = self.player.custom_cancel(kind.id());
        let name = file_name(path);
        let m = &mut self.custom.models[kind as usize];
        m.status = ModelStatus::Converting;
        m.error.clear();
        m.note = None;
        m.progress = Some(format!("Converting {name}…"));
        m.job = Some(Job::Converting {
            rx: convert_on_thread(kind, name, Ok(path.to_owned()), true),
            since: Instant::now(),
            origin: Origin::Upload,
        });
    }

    fn custom_install(&mut self, kind: ModelKind, record: Arc<Record>, original: Option<Vec<u8>>) {
        let m = &mut self.custom.models[kind as usize];
        if original.is_none() && m.active.as_ref().is_some_and(|a| Arc::ptr_eq(a, &record)) {
            m.status = ModelStatus::Active;
            m.progress = None;
            return;
        }
        m.status = ModelStatus::Loading;
        m.progress = Some(format!("Preparing {}…", record.name));
        match self.player.custom_begin(kind.id(), record.pack.to_vec()) {
            Ok(()) => {
                self.custom.models[kind as usize].job = Some(Job::Installing {
                    record,
                    since: Instant::now(),
                    original,
                })
            }
            Err(e) => self.custom_failed(kind, e.0),
        }
    }

    fn custom_progress(&mut self, kind: ModelKind) {
        let Some(job) = self.custom.models[kind as usize].job.take() else {
            return;
        };
        match job {
            Job::Converting { rx, since, origin } => match rx.try_recv() {
                Ok(Ok(converted)) => {
                    let record = converted.record;
                    let mut original = None;
                    match origin {
                        Origin::Saved => {
                            self.custom.models[kind as usize].saved = Some(record.clone())
                        }
                        Origin::Url(url) => self.custom.remote.push((kind, url, record.clone())),
                        Origin::Upload => original = Some(converted.original),
                    }
                    self.custom_install(kind, record, original);
                }
                Ok(Err(e)) => self.custom_failed(kind, e),
                Err(TryRecvError::Empty) if since.elapsed() > CONVERT_TIMEOUT => self
                    .custom_failed(
                        kind,
                        format!(
                        "{} conversion took too long. The previous selection is still available.",
                        kind.capital()
                    ),
                    ),
                Err(TryRecvError::Empty) => {
                    self.custom.models[kind as usize].job =
                        Some(Job::Converting { rx, since, origin })
                }
                Err(TryRecvError::Disconnected) => {
                    self.custom_failed(kind, format!("{} converter failed.", kind.capital()))
                }
            },
            fetching @ Job::Fetching { .. } => {
                self.custom.models[kind as usize].job = Some(fetching);
            }
            Job::Installing {
                record,
                since,
                original,
            } => match self.player.custom_step(kind.id(), STEP_MS) {
                Ok(STEP_DRAWS) => self.custom_installed(kind, record, original),
                Ok(_) if since.elapsed() > SETUP_TIMEOUT => {
                    self.custom_failed(kind, format!("{} GPU setup took too long.", kind.capital()))
                }
                Ok(_) => {
                    self.custom.models[kind as usize].job = Some(Job::Installing {
                        record,
                        since,
                        original,
                    })
                }
                Err(e) => self.custom_failed(kind, e.0),
            },
        }
    }

    fn custom_installed(
        &mut self,
        kind: ModelKind,
        record: Arc<Record>,
        original: Option<Vec<u8>>,
    ) {
        let report = self
            .player
            .custom_report(kind.id())
            .ok()
            .and_then(|r| serde_json::from_str::<Value>(&r).ok());
        let m = &mut self.custom.models[kind as usize];
        m.status = ModelStatus::Active;
        m.error.clear();
        m.progress = None;
        self.custom_activate(kind, Some(record.clone()), report);
        if let Some(bytes) = original {
            self.custom.models[kind as usize].saved = Some(record.clone());
            self.custom.models[kind as usize].intent = Some((true, String::new()));
            self.set(kind.url_key(), Json::str(""));
            self.set(kind.enabled_key(), Json::Bool(true));
            if let Err(e) = self.custom_store(kind, &record.name, &bytes) {
                eprintln!("custom {}: {e}", kind.id());
                self.custom.models[kind as usize].note = Some(format!(
                    "Using {}. The file couldn't be kept; upload it again after restarting.",
                    record.name
                ));
            }
        }
    }

    fn custom_activate(
        &mut self,
        kind: ModelKind,
        record: Option<Arc<Record>>,
        report: Option<Value>,
    ) {
        let m = &mut self.custom.models[kind as usize];
        let same = match (&m.active, &record) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        m.report = report;
        m.active = record;
        let name = m
            .model()
            .and_then(|i| i["name"].as_str())
            .map(str::to_owned);
        let line = json!({"kind": kind.id(), "status": m.status.as_str(), "name": name.or_else(|| m.active.as_ref().map(|r| r.name.clone()))});
        if !same {
            self.event("customModel", line);
            if kind != ModelKind::Wall {
                self.reesabers_changed();
            }
        }
    }

    fn custom_failed(&mut self, kind: ModelKind, error: String) {
        let _ = self.player.custom_cancel(kind.id());
        let m = &mut self.custom.models[kind as usize];
        m.job = None;
        m.progress = None;
        m.status = if m.active.is_some() {
            ModelStatus::Active
        } else {
            ModelStatus::Error
        };
        m.error = error.clone();
        let status = m.status.as_str();
        self.event(
            "customModel",
            json!({"kind": kind.id(), "status": status, "error": error}),
        );
    }

    /// Where a kind's picked file is kept (None: nothing is kept, as with --no-save).
    fn custom_file(&self, kind: ModelKind) -> Option<PathBuf> {
        if self.opts.no_save {
            return None;
        }
        let dir = self.settings_path.as_ref()?.parent()?;
        Some(dir.join(format!("custom-{}.bin", kind.id())))
    }

    fn custom_stored(&self, kind: ModelKind) -> Option<(String, PathBuf)> {
        let path = self.custom_file(kind).filter(|p| p.is_file())?;
        let name = self
            .store
            .text(&kind.name_key())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Custom {}", kind.id()));
        Some((name, path))
    }

    fn custom_store(&mut self, kind: ModelKind, name: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self
            .custom_file(kind)
            .ok_or("this run keeps no files (--no-save or no settings folder)")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let part = path.with_extension("bin.part");
        std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
        self.store.set(&kind.name_key(), Json::str(name));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_match_the_settings_and_the_converter() {
        let defaults = bsr_shell_core::settings::defaults(true);
        for kind in ModelKind::ALL {
            let has = |k: &str| defaults.iter().any(|(d, _)| d == k);
            assert!(has(kind.enabled_key()) && has(kind.url_key()), "{kind:?}");
            assert_eq!(
                bsr_vivify::custom::Kind::parse(kind.id()),
                Some(kind.converter())
            );
        }
    }

    #[test]
    fn names_from_urls() {
        let u = url::Url::parse("https://example.com/models/My%20Saber.saber?x=1").unwrap();
        assert_eq!(url_name(&u).as_deref(), Some("My Saber.saber"));
        let root = url::Url::parse("https://example.com/").unwrap();
        assert_eq!(url_name(&root), None);
    }

    #[test]
    fn status_lines() {
        let mut m = Model::default();
        assert_eq!(m.view(ModelKind::Note).text, "Using the default notes.");
        m.active = Some(Arc::new(Record {
            name: "x.box".into(),
            pack: Arc::new(Vec::new()),
        }));
        m.report =
            Some(json!({"model": {"name": "Box", "author": "A"}, "stats": {"programs_failed": 2}}));
        assert_eq!(
            m.view(ModelKind::Wall).text,
            "Using Box by A (some effects could not be translated)."
        );
        m.error = "Wall download: HTTP 404".into();
        let v = m.view(ModelKind::Wall);
        assert!(v.error && v.text == "Wall download: HTTP 404");
        m.progress = Some("Preparing x.box…".into());
        assert!(!m.view(ModelKind::Wall).error);
    }
}

mod actions;
mod adds;
mod browse;
mod kept;
mod loads;
mod view;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_play::custom_models::beatmods::{self, Asset, Failure};
use bsr_shell_play::custom_models::{
    profiles, report_names, Adds, Command, Host, ModelError, Models, Selection,
    APPLY_PLAYER_SETTINGS, MAX_BYTES, PLAYER_SABER,
};

use super::App;
use crate::background::Task;
use crate::net::{self, Net, Reply};
use crate::platform::FileDialog;

pub use actions::CustomAction;
pub use bsr_shell_play::custom_models::ModelKind;
pub use view::{BrowseView, CardView, CustomModelsView, KindView};

const STEP_MS: f64 = 6.0;
const STEP_DRAWS: u32 = 2;
const SETUP_TIMEOUT: Duration = Duration::from_secs(120);

pub trait AppModelKind {
    fn dialog(self) -> FileDialog;
}

impl AppModelKind for ModelKind {
    fn dialog(self) -> FileDialog {
        match self {
            ModelKind::Saber => FileDialog::CustomSaber,
            ModelKind::Note => FileDialog::CustomNote,
            ModelKind::Wall => FileDialog::CustomWall,
        }
    }
}

fn converter(kind: ModelKind) -> bsr_vivify::custom::ModelKind {
    match kind {
        ModelKind::Saber => bsr_vivify::custom::ModelKind::Saber,
        ModelKind::Note => bsr_vivify::custom::ModelKind::Note,
        ModelKind::Wall => bsr_vivify::custom::ModelKind::Wall,
    }
}

fn error_text(kind: ModelKind, error: ModelError) -> String {
    error.text(kind, Host::Native)
}

fn defaults() -> &'static Object {
    static DEFAULTS: OnceLock<Object> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        bsr_shell_core::settings::defaults(bsr_shell_core::settings::Device::DESKTOP)
    })
}

fn default_of(key: &str) -> Option<Json> {
    json::obj_get(defaults(), key).cloned()
}

fn watched_keys() -> &'static [&'static str] {
    static KEYS: OnceLock<Vec<&'static str>> = OnceLock::new();
    KEYS.get_or_init(|| {
        profiles::profile_keys()
            .into_iter()
            .chain([
                profiles::PROFILES_KEY,
                profiles::PROFILE_KEY,
                APPLY_PLAYER_SETTINGS,
                PLAYER_SABER,
            ])
            .collect()
    })
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn failure_of<'a>(reply: &Reply, failure: &'a net::Failure) -> Failure<'a> {
    match reply.status.or(failure.status) {
        Some(status) => Failure::Status(status),
        None => Failure::Failed(&failure.message),
    }
}

fn download_error(
    kind: ModelKind,
    reply: &Reply,
    failure: &net::Failure,
    asset: Option<&Asset>,
) -> String {
    if failure.too_big {
        return error_text(kind, ModelError::TooBig);
    }
    match (asset, failure_of(reply, failure)) {
        (Some(asset), failed) => beatmods::download_error(&asset.name, failed),
        (None, Failure::Status(status)) if status >= 400 => {
            error_text(kind, ModelError::Download(status))
        }
        (None, _) => failure.to_string(),
    }
}

fn model_get(net: &mut Net, url: &str) -> u64 {
    net.get_limited(url, MAX_BYTES)
}

fn read_file(kind: ModelKind, path: PathBuf) -> Task<Result<Vec<u8>, String>> {
    Task::spawn(move || {
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
            return Err(error_text(kind, ModelError::TooBig));
        }
        std::fs::read(&path).map_err(|e| format!("{}: {e}", file_name(&path)))
    })
}

#[derive(Default)]
pub(super) struct CustomModels {
    models: Models,
    values: Option<Vec<Option<Json>>>,
    /// The URL of the saber the replay names for its player.
    recorded_saber: Option<String>,
    kept: kept::Kept,
    loads: HashMap<u32, (ModelKind, loads::Load)>,
    packs: HashMap<u32, Arc<Vec<u8>>>,
    since: HashMap<usize, Instant>,
    adds: Adds,
    pending: Vec<adds::Add>,
    browse: browse::Browse,
    serial: u64,
    view: Option<(u64, Arc<CustomModelsView>)>,
    events: [String; 3],
}

impl App {
    pub(super) fn custom_models_tick(&mut self) {
        if !self.custom.kept.loaded() {
            let dir = self.custom_dir();
            self.custom.kept.load(dir);
            self.custom.serial += 1;
        }
        let keys = watched_keys();
        let same = self.custom.values.as_ref().is_some_and(|values| {
            values
                .iter()
                .zip(keys)
                .all(|(value, key)| value.as_ref() == self.settings.get(key))
        });
        if !same {
            self.custom.values = Some(
                keys.iter()
                    .map(|key| self.settings.get(key).cloned())
                    .collect(),
            );
            let (selection, _) = Selection::read_recorded(
                &|key| self.settings.get(key).cloned(),
                self.custom.recorded_saber.as_deref(),
            );
            if *self.custom.models.selection() != selection {
                self.custom.models.select(selection);
            }
            self.custom.serial += 1;
        }
        self.custom_run();
        self.custom_poll_loads();
        self.custom_poll_adds();
        self.custom_step();
        self.custom_events();
    }

    pub(super) fn custom_recorded_saber(&mut self, url: Option<String>) {
        if self.custom.recorded_saber != url {
            self.custom.recorded_saber = url;
            self.custom.values = None;
        }
    }

    pub fn custom_models_off(&mut self) {
        for kind in ModelKind::ALL {
            self.settings.set(kind.enabled_key(), Json::Bool(false));
        }
        self.save_settings_now();
    }

    pub(super) fn custom_uploads(&self) -> Vec<&'static str> {
        self.custom.models.uploads()
    }

    pub(super) fn custom_models_settled(&self) -> bool {
        self.custom.values.is_some() && self.custom.models.settled()
    }

    fn custom_dir(&self) -> Option<PathBuf> {
        if self.opts.no_save {
            return None;
        }
        Some(self.settings_path.as_ref()?.parent()?.join("custom-models"))
    }

    fn custom_run(&mut self) {
        let mut drawn = false;
        loop {
            let commands = self.custom.models.take_commands();
            if commands.is_empty() {
                break;
            }
            self.custom.serial += 1;
            for command in commands {
                match command {
                    Command::Load { file, kind, source } => self.custom_load(file, kind, source),
                    Command::Forget { file } => {
                        self.custom.loads.remove(&file);
                        self.custom.packs.remove(&file);
                    }
                    Command::Begin { slot, file, kind } => {
                        let begun = match self.custom.packs.get(&file) {
                            Some(pack) => self
                                .player
                                .custom_begin(slot, kind.id(), pack.to_vec())
                                .map_err(|e| e.0),
                            None => Err(error_text(kind, ModelError::ConverterFailed)),
                        };
                        match begun {
                            Ok(()) => {
                                self.custom.since.insert(slot, Instant::now());
                            }
                            Err(e) => self.custom.models.install_failed(slot, &e),
                        }
                    }
                    Command::Parts { slot, mask } => {
                        let _ = self.player.custom_parts(slot, mask);
                        drawn = true;
                    }
                    Command::Clear { slot } => {
                        let _ = self.player.custom_clear(slot);
                        drawn = true;
                    }
                }
            }
        }
        if drawn {
            self.reesabers_changed();
        }
    }

    fn custom_step(&mut self) {
        for slot in self.custom.models.installing() {
            let since = self
                .custom
                .since
                .get(&slot)
                .copied()
                .unwrap_or_else(Instant::now);
            match self.player.custom_step(slot, STEP_MS) {
                Ok(STEP_DRAWS) => {
                    let report = self
                        .player
                        .custom_report(slot)
                        .ok()
                        .and_then(|r| json::parse(&r).ok())
                        .unwrap_or(Json::Null);
                    let named = self.custom.models.slot_file(slot).and_then(|(key, _)| {
                        let entry = self.custom.kept.library.find(key.kind, &key.source)?;
                        Some(entry.md5.clone())
                    });
                    let (name, author) = report_names(&report);
                    if let Some(md5) = named.filter(|_| !name.is_empty()) {
                        self.custom.kept.named(&md5, &name, &author);
                    }
                    self.custom.models.installed(slot, report);
                }
                Ok(_) if since.elapsed() > SETUP_TIMEOUT => {
                    let kind = self
                        .custom
                        .models
                        .slot_file(slot)
                        .map_or(ModelKind::Saber, |(key, _)| key.kind);
                    self.custom
                        .models
                        .install_failed(slot, &error_text(kind, ModelError::GpuTimeout));
                }
                Ok(_) => continue,
                Err(e) => self.custom.models.install_failed(slot, &e.0),
            }
            self.custom.serial += 1;
            self.custom_run();
        }
    }

    pub(super) fn custom_models_reply(&mut self, reply: &Reply) -> bool {
        self.custom_browse_reply(reply)
            || self.custom_add_reply(reply)
            || self.custom_load_reply(reply)
    }

    fn custom_events(&mut self) {
        for kind in ModelKind::ALL {
            let mut snapshot = self.custom.models.snapshot(kind);
            if let Json::Obj(fields) = &mut snapshot {
                fields.insert(0, ("kind".into(), Json::str(kind.id())));
            }
            let line = snapshot.stringify();
            if self.custom.events[kind as usize] != line {
                let first = self.custom.events[kind as usize].is_empty();
                self.custom.events[kind as usize] = line.clone();
                if !first || snapshot.get("status").and_then(Json::as_str) != Some("default") {
                    if let Ok(value) = serde_json::from_str(&line) {
                        self.event("customModel", value);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_shell_play::custom_models::Part;

    #[test]
    fn kinds_match_the_settings_and_the_converter() {
        for kind in ModelKind::ALL {
            assert!(default_of(kind.enabled_key()).is_some(), "{kind:?}");
            assert_eq!(
                bsr_vivify::custom::ModelKind::parse(kind.id()),
                Some(converter(kind))
            );
        }
        for part in Part::ALL {
            assert!(default_of(part.key()).is_some(), "{part:?}");
        }
    }

    #[test]
    fn parts_match_the_engine() {
        use bsr_engine::vivify::{CustomKind, CustomParts, MAX_CUSTOM_SOURCES};
        use bsr_shell_play::custom_models::MAX_SOURCES;
        for kind in ModelKind::ALL {
            let engine = CustomKind::parse(kind.id()).unwrap();
            assert_eq!(kind.parts(), engine.parts(), "{kind:?}");
        }
        assert_eq!(MAX_SOURCES, MAX_CUSTOM_SOURCES);
        for (shell, engine) in [
            (Part::SaberLeft.bit(), CustomParts::SABER_LEFT),
            (Part::SaberRight.bit(), CustomParts::SABER_RIGHT),
            (Part::TrailLeft.bit(), CustomParts::TRAIL_LEFT),
            (Part::TrailRight.bit(), CustomParts::TRAIL_RIGHT),
            (Part::Notes.bit(), CustomParts::NOTES),
            (Part::Bombs.bit(), CustomParts::BOMBS),
            (Part::Debris.bit(), CustomParts::DEBRIS),
            (Part::Wall.bit(), CustomParts::WALLS),
        ] {
            assert_eq!(shell, engine);
        }
        for part in Part::ALL {
            assert!(part.bit() & part.kind().parts() != 0, "{part:?}");
        }
    }

    fn alpha() -> Asset {
        Asset::read(&json::parse(r#"{"id":1,"type":"saber_saber","name":"Alpha"}"#).unwrap())
            .unwrap()
    }

    fn reply(status: Option<u16>, failure: &net::Failure) -> Reply {
        Reply {
            id: 1,
            target: net::Target::Url("https://beatmods.com/files/1/Alpha.saber".into()),
            result: Err(failure.clone()),
            from: "net",
            ms: 0.0,
            status,
        }
    }

    #[test]
    fn download_errors_fall_back_like_browse() {
        let kind = ModelKind::Saber;
        let missing = net::Failure {
            status: Some(404),
            message: "https://beatmods.com/files/1/Alpha.saber".into(),
            body: Vec::new(),
            too_big: false,
        };
        let reply = reply(None, &missing);
        assert_eq!(
            beatmods::list_error(failure_of(&reply, &missing)),
            "BeatMods answered HTTP 404."
        );
        assert_eq!(
            download_error(kind, &reply, &missing, Some(&alpha())),
            "Alpha download: HTTP 404"
        );
        assert_eq!(
            download_error(kind, &reply, &missing, None),
            error_text(kind, ModelError::Download(404))
        );
        let offline = net::Failure {
            status: None,
            message: "offline (test switch)".into(),
            body: Vec::new(),
            too_big: false,
        };
        let reply = self::reply(None, &offline);
        assert_eq!(
            download_error(kind, &reply, &offline, Some(&alpha())),
            "Alpha download: offline (test switch)"
        );
        assert_eq!(
            download_error(kind, &reply, &offline, None),
            "offline (test switch)"
        );
    }

    #[test]
    fn model_downloads_stop_at_the_model_limit() {
        use crate::net::tests::{serve, wait};
        let total = 100 << 20;
        for length in [None, Some(total)] {
            let server = serve(total, length);
            let mut net = Net::new(None, Vec::new());
            let id = model_get(&mut net, &server.url);
            let reply = wait(&mut net, id);
            let failure = reply.result.as_ref().unwrap_err();
            assert!(server.written() < 90 << 20, "{length:?}");
            let too_big = error_text(ModelKind::Saber, ModelError::TooBig);
            assert_eq!(
                download_error(ModelKind::Saber, &reply, failure, None),
                too_big
            );
            assert_eq!(
                download_error(ModelKind::Saber, &reply, failure, Some(&alpha())),
                too_big
            );
        }
    }
}

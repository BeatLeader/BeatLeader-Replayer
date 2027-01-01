use std::sync::Arc;
use std::time::{Duration, Instant};

use bsr_shell_play::custom_models::beatmods::{self, Asset};
use bsr_shell_play::custom_models::{
    md5_hex, url_name, FileInfo, Host, LibraryEntry, ModelError, ModelKind, ModelRef, Progress,
    MAX_BYTES,
};

use super::super::App;
use super::{converter, download_error, error_text, failure_of, model_get, now_ms, read_file};
use crate::background::Task;
use crate::net::{Cache, Reply};

const CONVERT_TIMEOUT: Duration = Duration::from_secs(90);

pub(super) enum Load {
    Asset {
        request: u64,
    },
    Fetching {
        request: u64,
        name: String,
        asset: Option<Box<Asset>>,
    },
    Reading(Task<Result<Vec<u8>, String>>),
    Converting {
        task: Task<Result<Vec<u8>, String>>,
        since: Instant,
    },
}

impl Load {
    fn converting(kind: ModelKind, bytes: Arc<Vec<u8>>) -> Load {
        Load::Converting {
            task: convert_on_thread(kind, bytes),
            since: Instant::now(),
        }
    }
}

fn convert_on_thread(kind: ModelKind, bytes: Arc<Vec<u8>>) -> Task<Result<Vec<u8>, String>> {
    Task::spawn(move || {
        if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
            return Err(error_text(kind, ModelError::Unconvertible));
        }
        let t = Instant::now();
        let now = move || t.elapsed().as_secs_f64() * 1000.0;
        bsr_vivify::custom::convert(converter(kind), &bytes, &now)
    })
}

impl App {
    fn custom_progress(&mut self, file: u32, progress: Progress, info: FileInfo) {
        self.custom.models.progress(file, progress, info);
        self.custom.serial += 1;
    }

    fn custom_failed(&mut self, file: u32, error: &str) {
        self.custom.loads.remove(&file);
        self.custom.models.failed(file, error);
        self.custom.serial += 1;
    }

    pub(super) fn custom_load(&mut self, file: u32, kind: ModelKind, source: ModelRef) {
        if let Some(entry) = self.custom.kept.library.find(kind, &source).cloned() {
            let info = FileInfo {
                name: entry.display_name(),
                author: entry.display_author(),
                icon: entry.icon().unwrap_or_default().to_owned(),
            };
            self.custom_want_icon(&info.icon);
            self.custom_progress(file, Progress::Reading, info);
            let load = match self.custom.kept.source(&entry.md5) {
                Ok(bytes) => Load::converting(kind, bytes),
                Err(path) => Load::Reading(read_file(kind, path)),
            };
            self.custom.loads.insert(file, (kind, load));
            return;
        }
        match source {
            ModelRef::BeatMods(id) => match self.custom.browse.asset(kind, id) {
                Some(asset) => self.custom_download(file, kind, asset),
                None => {
                    let request = self
                        .net
                        .get(&beatmods::asset_url(id), Cache::Mutable, false);
                    self.custom
                        .loads
                        .insert(file, (kind, Load::Asset { request }));
                }
            },
            ModelRef::Url(url) => {
                let parsed = url::Url::parse(&url).ok();
                if !parsed.is_some_and(|u| Host::Native.fetches(u.scheme())) {
                    return self.custom_failed(file, &error_text(kind, ModelError::Scheme));
                }
                let name = url_name(&url).unwrap_or_else(|| kind.unnamed());
                self.custom_progress(
                    file,
                    Progress::Downloading,
                    FileInfo {
                        name: name.clone(),
                        ..Default::default()
                    },
                );
                let request = model_get(&mut self.net, &url);
                self.custom.loads.insert(
                    file,
                    (
                        kind,
                        Load::Fetching {
                            request,
                            name,
                            asset: None,
                        },
                    ),
                );
            }
            ModelRef::Sealed(_) => self.custom_failed(file, &error_text(kind, ModelError::Sealed)),
            ModelRef::Library(_) | ModelRef::None => {
                self.custom_failed(file, &error_text(kind, ModelError::Missing))
            }
        }
    }

    fn custom_download(&mut self, file: u32, kind: ModelKind, asset: Asset) {
        if let Some(refusal) = asset.refusal_for(kind) {
            return self.custom_failed(file, &refusal);
        }
        self.custom_want_icon(&asset.icon);
        self.custom_progress(
            file,
            Progress::Downloading,
            FileInfo {
                name: asset.name.clone(),
                author: asset.uploader.clone(),
                icon: asset.icon.clone(),
            },
        );
        let request = model_get(&mut self.net, &asset.download);
        self.custom.loads.insert(
            file,
            (
                kind,
                Load::Fetching {
                    request,
                    name: asset.name.clone(),
                    asset: Some(Box::new(asset)),
                },
            ),
        );
    }

    pub(super) fn custom_poll_loads(&mut self) {
        let files: Vec<u32> = self.custom.loads.keys().copied().collect();
        for file in files {
            let Some((kind, load)) = self.custom.loads.remove(&file) else {
                continue;
            };
            let next = match load {
                Load::Reading(mut task) => match task.poll() {
                    None => Load::Reading(task),
                    Some(Some(Ok(bytes))) => {
                        self.custom.serial += 1;
                        Load::converting(kind, Arc::new(bytes))
                    }
                    Some(Some(Err(e))) => {
                        self.custom_failed(file, &e);
                        continue;
                    }
                    Some(None) => {
                        self.custom_failed(file, &error_text(kind, ModelError::Missing));
                        continue;
                    }
                },
                Load::Converting { mut task, since } => match task.poll() {
                    None if since.elapsed() > CONVERT_TIMEOUT => {
                        self.custom_failed(file, &error_text(kind, ModelError::ConversionTimeout));
                        continue;
                    }
                    None => Load::Converting { task, since },
                    Some(Some(Ok(pack))) => {
                        self.custom.packs.insert(file, Arc::new(pack));
                        self.custom.models.converted(file);
                        self.custom.serial += 1;
                        continue;
                    }
                    Some(Some(Err(e))) => {
                        self.custom_failed(file, &e);
                        continue;
                    }
                    Some(None) => {
                        self.custom_failed(file, &error_text(kind, ModelError::ConverterFailed));
                        continue;
                    }
                },
                waiting => waiting,
            };
            self.custom.loads.insert(file, (kind, next));
        }
        self.custom_run();
    }

    pub(super) fn custom_load_reply(&mut self, reply: &Reply) -> bool {
        let Some(file) = self
            .custom
            .loads
            .iter()
            .find_map(|(file, (_, load))| match load {
                Load::Asset { request } | Load::Fetching { request, .. }
                    if *request == reply.id =>
                {
                    Some(*file)
                }
                _ => None,
            })
        else {
            return false;
        };
        let (kind, load) = self.custom.loads.remove(&file).unwrap();
        match load {
            Load::Asset { .. } => self.custom_asset_reply(file, kind, reply),
            Load::Fetching { name, asset, .. } => {
                self.custom_fetched(file, kind, name, asset, reply)
            }
            other => {
                self.custom.loads.insert(file, (kind, other));
            }
        }
        true
    }

    fn custom_asset_reply(&mut self, file: u32, kind: ModelKind, reply: &Reply) {
        match &reply.result {
            Ok(bytes) => match beatmods::read_asset(&String::from_utf8_lossy(bytes)) {
                Ok(asset) => self.custom_download(file, kind, asset),
                Err(e) => self.custom_failed(file, &e),
            },
            Err(e) => self.custom_failed(file, &beatmods::list_error(failure_of(reply, e))),
        }
    }

    fn custom_fetched(
        &mut self,
        file: u32,
        kind: ModelKind,
        name: String,
        asset: Option<Box<Asset>>,
        reply: &Reply,
    ) {
        let bytes = match &reply.result {
            Ok(bytes) => Arc::new(bytes.clone()),
            Err(e) => {
                let error = download_error(kind, reply, e, asset.as_deref());
                return self.custom_failed(file, &error);
            }
        };
        if let Some(asset) = &asset {
            let md5 = md5_hex(&bytes);
            if !asset.md5.is_empty() && !asset.md5.eq_ignore_ascii_case(&md5) {
                return self.custom_failed(file, &beatmods::mismatch_error(&asset.name));
            }
            self.custom.kept.add(
                LibraryEntry {
                    md5,
                    kind,
                    file: asset.file_name(),
                    name: String::new(),
                    author: String::new(),
                    size: bytes.len() as u64,
                    added: now_ms(),
                    beatmods: Some(asset.info()),
                },
                bytes.clone(),
            );
        }
        self.custom_progress(
            file,
            Progress::Converting,
            FileInfo {
                name,
                author: asset
                    .as_ref()
                    .map(|a| a.uploader.clone())
                    .unwrap_or_default(),
                icon: asset.as_ref().map(|a| a.icon.clone()).unwrap_or_default(),
            },
        );
        self.custom
            .loads
            .insert(file, (kind, Load::converting(kind, bytes)));
    }
}

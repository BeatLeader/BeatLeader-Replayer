//! Local presets: a .reesaber or .json file picked on this device, or one a URL serves, in the viewer's own setup
//! only. Their records are kept in state.json, a file's bytes beside the settings (reesabers-local/<n>.bin); a URL's
//! preset is fetched again. Nothing is kept with --no-save.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, Setup, UrlFailure};

use crate::app::setting_keys as keys;
use crate::app::App;
use crate::net::{Cache, Reply};

/// state.json's key for the local presets' records.
const RECORDS_KEY: &str = "bsr.reesabersLocal";

/// A local preset on its way: a picked file (its name) or a URL.
pub(super) enum LocalLoad {
    File(String),
    Url(String),
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A record's file link (a URL preset's).
fn link_of(record: &Json) -> Option<&str> {
    record
        .get("files")?
        .as_array()?
        .first()?
        .get("link")?
        .as_str()
}

fn failure_of(failure: &crate::net::Failure) -> UrlFailure<'_> {
    failure
        .status
        .map_or(UrlFailure::Failed(&failure.message), UrlFailure::Status)
}

impl App {
    /// The records this device keeps.
    pub(super) fn reesabers_restore_local(&mut self) {
        let stored = self
            .store
            .get(RECORDS_KEY)
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        for record in stored.iter().filter_map(rs::local_record_of) {
            let id = record.get("id").and_then(Json::as_f64).unwrap_or(0.0);
            if !self.reesabers.records.iter().any(|(k, _)| *k == id) {
                self.reesabers.records.push((id, record));
            }
        }
    }

    /// Where a file preset's bytes are kept (None: nothing is kept, as with --no-save).
    pub(super) fn reesabers_local_path(&self, id: f64) -> Option<PathBuf> {
        if self.opts.no_save {
            return None;
        }
        let dir = self.settings_path.as_ref()?.parent()?;
        Some(
            dir.join("reesabers-local")
                .join(format!("{}.bin", js_number(-id))),
        )
    }

    fn reesabers_store_local(&mut self) {
        let records = self
            .reesabers
            .records
            .iter()
            .filter(|(id, _)| rs::is_local(*id))
            .map(|(_, record)| record.clone())
            .collect();
        self.store.set(RECORDS_KEY, Json::Arr(records));
    }

    /// The file dialog's pick.
    pub(in crate::app) fn reesabers_local_file(&mut self, path: &Path) {
        let name = file_name(path);
        if std::fs::metadata(path).is_ok_and(|m| m.len() > rs::MAX_LOCAL_BYTES as u64) {
            let error = rs::local_url_error(&name, UrlFailure::TooBig);
            return self.reesabers_local_say(error, true);
        }
        let request = self.net.file(path, false);
        self.reesabers.local_load = Some((request, LocalLoad::File(name)));
        self.reesabers.serial += 1;
    }

    /// The URL typed in the local presets' field.
    pub(super) fn reesabers_local_url(&mut self, text: &str) {
        let url = match rs::local_url(text) {
            Ok(url) => url,
            Err(error) => return self.reesabers_local_say(error.to_owned(), true),
        };
        let request = self.net.get(&url, Cache::None, false);
        self.reesabers.local_load = Some((request, LocalLoad::Url(url)));
        self.reesabers.serial += 1;
    }

    fn reesabers_local_say(&mut self, text: String, error: bool) {
        self.reesabers.local_message = Some((text, error));
        self.reesabers.serial += 1;
    }

    /// A local load's answer (`false`: not one).
    pub(super) fn reesabers_local_reply(&mut self, reply: &Reply) -> bool {
        if self
            .reesabers
            .local_load
            .as_ref()
            .is_none_or(|(request, _)| *request != reply.id)
        {
            return false;
        }
        let Some((_, load)) = self.reesabers.local_load.take() else {
            return true;
        };
        let read = match (&load, &reply.result) {
            (LocalLoad::File(name), Ok(bytes)) => rs::read_local(bytes, name, None),
            (LocalLoad::File(name), Err(f)) => Err(format!("{name}: {}", f.message)),
            (LocalLoad::Url(url), Ok(bytes)) if bytes.len() > rs::MAX_LOCAL_BYTES => {
                Err(rs::local_url_error(url, UrlFailure::TooBig))
            }
            (LocalLoad::Url(url), Ok(bytes)) => {
                rs::read_local(bytes, &rs::url_file_name(url), Some(url))
            }
            (LocalLoad::Url(url), Err(f)) => Err(rs::local_url_error(url, failure_of(f))),
        };
        match (read, &reply.result) {
            (Ok(record), Ok(bytes)) => self.reesabers_add_local(record, bytes),
            (Err(error), _) => self.reesabers_local_say(error, true),
            (Ok(_), Err(_)) => {}
        }
        true
    }

    /// A read local preset into its lists, kept on this device (a URL's as its URL).
    fn reesabers_add_local(&mut self, record: Json, bytes: &[u8]) {
        let source = rs::source_of(
            self.reesabers.link.as_ref(),
            self.settings.get(keys::REESABERS_SOURCE),
        );
        let added = match rs::add_local(
            &self.reesabers_mine(),
            &record,
            source,
            self.reesabers.link.as_ref(),
        ) {
            Ok(added) => added,
            Err(error) => return self.reesabers_local_say(error, true),
        };
        let id = record.get("id").and_then(Json::as_f64).unwrap_or(0.0);
        self.reesabers.records.retain(|(k, _)| *k != id);
        self.reesabers.records.push((id, record.clone()));
        self.reesabers.missing.retain(|(k, _)| *k != id);
        self.reesabers.failed.retain(|(k, _)| *k != id);
        self.reesabers.file_failed.retain(|(k, _)| *k != id);
        self.reesabers.files.retain(|(k, _)| *k != id);
        self.reesabers.files.push((id, Arc::new(bytes.to_vec())));
        self.reesabers_save_mine(&added.setup);
        if added.show_mine {
            self.set(keys::REESABERS_SOURCE, Json::str(rs::Source::Mine.as_str()));
        }
        self.reesabers_local_say(added.message, false);
        self.reesabers.local_added += 1;
        let kept = match link_of(&record) {
            Some(_) => Ok(()),
            None => self.reesabers_keep_local_bytes(id, bytes),
        };
        self.reesabers_store_local();
        if let Err(e) = kept {
            eprintln!("reesabers local {}: {e}", js_number(id));
            self.reesabers_local_say(rs::local_not_kept(&record), true);
        }
    }

    fn reesabers_keep_local_bytes(&self, id: f64, bytes: &[u8]) -> Result<(), String> {
        let path = self
            .reesabers_local_path(id)
            .ok_or("this run keeps no files (--no-save or no settings folder)")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let part = path.with_extension("bin.part");
        std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&part, &path).map_err(|e| e.to_string())
    }

    /// A local preset no list holds any more leaves this device.
    pub(super) fn reesabers_forget_local(&mut self, mine: &Setup) {
        let used = mine.local_ids();
        let unused: Vec<f64> = self
            .reesabers
            .records
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| rs::is_local(*id) && !used.contains(id))
            .collect();
        if unused.is_empty() {
            return;
        }
        for id in &unused {
            if let Some(path) = self.reesabers_local_path(*id).filter(|p| p.is_file()) {
                if let Err(e) = std::fs::remove_file(&path) {
                    eprintln!("reesabers local {}: {e}", path.display());
                }
            }
        }
        let r = &mut self.reesabers;
        r.records.retain(|(id, _)| !unused.contains(id));
        r.files.retain(|(id, _)| !unused.contains(id));
        r.failed.retain(|(id, _)| !unused.contains(id));
        r.file_failed.retain(|(id, _)| !unused.contains(id));
        self.reesabers_store_local();
    }

    /// A local preset's bytes: its URL fetched again, or the file kept on this device (false: not a local preset).
    pub(super) fn reesabers_want_local_file(&mut self, id: f64, link: &str) -> bool {
        if !rs::is_local(id) {
            return false;
        }
        let request = if link.is_empty() {
            match self.reesabers_local_path(id).filter(|p| p.is_file()) {
                Some(path) => self.net.file(&path, false),
                None => {
                    let r = &mut self.reesabers;
                    let record = r.records.iter().find(|(k, _)| *k == id).map(|(_, x)| x);
                    let error = rs::local_missing(record);
                    r.file_failed.push((id, error));
                    return true;
                }
            }
        } else {
            self.net.get(link, Cache::None, false)
        };
        self.reesabers.file_requests.push((request, id));
        true
    }

    /// A local preset's bytes as they came, or why not.
    pub(super) fn reesabers_local_file_reply(&mut self, id: f64, reply: &Reply) {
        let r = &mut self.reesabers;
        let record = r.records.iter().find(|(k, _)| *k == id).map(|(_, x)| x);
        let link = record.and_then(link_of).map(str::to_owned);
        let result = match (&reply.result, &link) {
            (Ok(bytes), Some(url)) if bytes.len() > rs::MAX_LOCAL_BYTES => {
                Err(rs::local_url_error(url, UrlFailure::TooBig))
            }
            (Ok(bytes), _) => Ok(bytes.clone()),
            (Err(f), Some(url)) => Err(rs::local_url_error(url, failure_of(f))),
            (Err(_), None) => Err(rs::local_missing(record)),
        };
        match result {
            Ok(bytes) => r.files.push((id, Arc::new(bytes))),
            Err(error) => r.file_failed.push((id, error)),
        }
    }
}

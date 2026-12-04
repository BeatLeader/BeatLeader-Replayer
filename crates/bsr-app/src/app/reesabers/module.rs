//! The extension module: its plan's calls on the player, its answers' errors, its restarts.

use std::sync::{Arc, Mutex};

use bsr_engine::ext::{ExtBridge, LibraryBridge};
use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, to_uint32};
use bsr_shell_reesabers::{self as rs, Applied, Link, Op, Outcome, Planned, Setup};
use serde_json::{json, Value};

use super::view::text_of;
use crate::app::App;

/// Preset files kept for a module restart (some are tens of megabytes).
const FILE_CACHE: usize = 4;

pub(super) struct Job {
    pub(super) setup: Option<Setup>,
    /// Once the records are in: the plan waiting for its files.
    pub(super) pending: Option<rs::Pending>,
    /// The presets the portal doesn't have (left out of the plan).
    pub(super) missing: Vec<String>,
}

/// What the module's answers said: the Error log lines of the last one, and why it stopped once a call failed.
#[derive(Default)]
pub(super) struct Calls {
    errors: Vec<String>,
    pub(super) dead: Option<String>,
}

/// The module's library as the player calls it, its answers' errors kept.
struct Bridge {
    library: LibraryBridge,
    calls: Arc<Mutex<Calls>>,
}

impl ExtBridge for Bridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        let answer = self.library.call(message);
        let mut calls = self.calls.lock().unwrap_or_else(|e| e.into_inner());
        match &answer {
            Ok(a) => calls.errors = error_lines(a),
            Err(e) => {
                calls.dead.get_or_insert_with(|| e.clone());
            }
        }
        answer
    }
}

/// The texts of an answer's Error log lines: its commands are a u16 tag, a u32 length and the payload; a Log (tag 1)
/// is a level byte (Error 0) and u32-counted UTF-8.
fn error_lines(answer: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 6 <= answer.len() {
        let tag = u16::from_le_bytes([answer[at], answer[at + 1]]);
        let len = u32::from_le_bytes([
            answer[at + 2],
            answer[at + 3],
            answer[at + 4],
            answer[at + 5],
        ]) as usize;
        let payload = &answer[at + 6..at.saturating_add(6).saturating_add(len).min(answer.len())];
        if tag == 1 && payload.len() >= 5 && payload[0] == 0 {
            let n = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]) as usize;
            out.push(
                String::from_utf8_lossy(&payload[5..5usize.saturating_add(n).min(payload.len())])
                    .into_owned(),
            );
        }
        at = at.saturating_add(6).saturating_add(len);
    }
    out
}

/// A module whose status is unreadable or failed starts over.
fn status_failed(status: &str) -> bool {
    match bsr_shell_core::json::parse(status) {
        Ok(s) => !s.truthy() || s.get("failed").is_some_and(Json::truthy),
        Err(_) => true,
    }
}

impl App {
    pub(super) fn reesabers_progress(&mut self) {
        let Some(mut job) = self.reesabers.job.take() else {
            return;
        };
        if job.pending.is_none() {
            let Some(planned) = self.reesabers_plan(job) else {
                return;
            };
            job = planned;
        }
        let files: Vec<(f64, Json)> = job
            .pending
            .as_ref()
            .map(|p| p.files.clone())
            .unwrap_or_default();
        if files
            .iter()
            .any(|(id, _)| self.reesabers.file_requests.iter().any(|(_, k)| k == id))
        {
            self.reesabers.job = Some(job);
            return;
        }
        // A failed download leaves its groups out; the next apply asks for it again.
        let downloads: Vec<Result<(), String>> = files
            .iter()
            .map(|(id, file)| {
                if self.reesabers.files.iter().any(|(k, _)| k == id) {
                    Ok(())
                } else {
                    Err(self
                        .reesabers
                        .file_failed
                        .iter()
                        .find(|(k, _)| k == id)
                        .map_or_else(
                            || format!("{}: not loaded", text_of(file.get("link"))),
                            |(_, e)| e.clone(),
                        ))
                }
            })
            .collect();
        let Job {
            pending, missing, ..
        } = job;
        let Some(pending) = pending else { return };
        // The module loads before anything is called: a load that fails changes nothing.
        let mut library = None;
        if pending.fresh {
            let Some(path) = self.reesabers.module.clone() else {
                return;
            };
            match LibraryBridge::open(&path) {
                Ok(bridge) => library = Some(bridge),
                Err(e) => {
                    self.reesabers.apply_error = format!("The ReeSabers module did not start: {e}");
                    self.event(
                        "reesabersNotStarted",
                        json!({"error": self.reesabers.apply_error}),
                    );
                    self.reesabers.serial += 1;
                    return;
                }
            }
        }
        let fresh = pending.fresh;
        let result = pending.finish(&downloads, |op| {
            self.reesabers_call(op, &mut library, fresh)
        });
        self.reesabers_applied(result, missing);
    }

    /// Once the records are in: the plan, carried out at once, or the job back waiting for its files.
    fn reesabers_plan(&mut self, mut job: Job) -> Option<Job> {
        let ids = job
            .setup
            .as_ref()
            .map(Setup::preset_ids)
            .unwrap_or_default();
        if ids
            .iter()
            .any(|id| self.reesabers.record_requests.iter().any(|(_, k)| k == id))
        {
            self.reesabers.job = Some(job);
            return None;
        }
        // The portal's 404s are left out with their errors, other failures go in the plan's.
        let gone: Vec<f64> = ids
            .iter()
            .copied()
            .filter(|id| self.reesabers.missing.iter().any(|(k, _)| k == id))
            .collect();
        job.missing = gone
            .iter()
            .filter_map(|id| {
                self.reesabers
                    .missing
                    .iter()
                    .find(|(k, _)| k == id)
                    .map(|(_, e)| e.clone())
            })
            .collect();
        let kept = job
            .setup
            .as_ref()
            .map(|s| s.without_presets(&gone))
            .unwrap_or_default();
        let records: Vec<(f64, Result<Json, String>)> = kept
            .preset_ids()
            .into_iter()
            .map(|id| {
                let record = match self.reesabers.records.iter().find(|(k, _)| *k == id) {
                    Some((_, record)) => Ok(record.clone()),
                    None => Err(self
                        .reesabers
                        .failed
                        .iter()
                        .find(|(k, _)| *k == id)
                        .map_or_else(
                            || format!("preset {}: not loaded", js_number(id)),
                            |(_, e)| e.clone(),
                        )),
                };
                (id, record)
            })
            .collect();
        let failed = self.reesabers.applied.module && status_failed(&self.player.ext_status());
        match rs::plan(&self.reesabers.applied, failed, &kept, &records) {
            Planned::Done(plan) => {
                let mut result = Ok(());
                for op in &plan.ops {
                    result =
                        result.and_then(|()| self.reesabers_call(op, &mut None, false).map(drop));
                }
                self.reesabers_applied(result.map(|()| plan), job.missing);
                None
            }
            Planned::Fetch(pending) => {
                for (id, file) in &pending.files {
                    self.reesabers_want_file(*id, file);
                }
                job.pending = Some(pending);
                Some(job)
            }
        }
    }

    /// One of the plan's calls on the player; an Asset's answer gives back the module's Error lines. `fresh`: the plan
    /// started this module.
    fn reesabers_call(
        &mut self,
        op: &Op,
        library: &mut Option<LibraryBridge>,
        fresh: bool,
    ) -> Result<Vec<String>, String> {
        match op {
            Op::Stop => {
                // The library stays loaded with the module's state (the next Hello starts it over): its presets go
                // first.
                if !fresh && !status_failed(&self.player.ext_status()) {
                    for (_, s) in &self.reesabers.applied.slots {
                        self.player.ext_unequip(s.category, s.hand, s.index);
                    }
                    for id in &self.reesabers.applied.assets {
                        self.player.ext_drop_asset(to_uint32(*id));
                    }
                }
                let _ = self.player.set_ext(None);
                self.reesabers.calls = None;
            }
            Op::Start => return self.reesabers_start_module(library).map(|()| Vec::new()),
            Op::Asset { file_id, file } => {
                let Some(k) = self.reesabers.files.iter().position(|(k, _)| k == file_id) else {
                    return Ok(Vec::new());
                };
                // The most recently used last.
                let entry = self.reesabers.files.remove(k);
                let calls = self.reesabers.calls.clone();
                let errors = |c: &Arc<Mutex<Calls>>| {
                    std::mem::take(&mut c.lock().unwrap_or_else(|e| e.into_inner()).errors)
                };
                if let Some(c) = &calls {
                    errors(c);
                }
                self.player
                    .ext_asset(to_uint32(*file_id), &text_of(file.get("name")), &entry.1);
                self.reesabers.files.push(entry);
                return Ok(calls.as_ref().map(errors).unwrap_or_default());
            }
            Op::Unequip {
                category,
                hand,
                index,
            } => self.player.ext_unequip(*category, *hand, *index),
            Op::Equip {
                category,
                hand,
                index,
                file_id,
                settings,
            } => {
                if let Err(e) =
                    self.player
                        .ext_equip(*category, *hand, *index, to_uint32(*file_id), settings)
                {
                    eprintln!("reesabers: equip: {e}");
                }
            }
            Op::Settings {
                category,
                hand,
                index,
                settings,
            } => {
                if let Err(e) = self.player.ext_settings(*category, *hand, *index, settings) {
                    eprintln!("reesabers: settings: {e}");
                }
            }
            Op::DropAsset { file_id } => self.player.ext_drop_asset(to_uint32(*file_id)),
        }
        Ok(Vec::new())
    }

    fn reesabers_start_module(
        &mut self,
        library: &mut Option<LibraryBridge>,
    ) -> Result<(), String> {
        let Some(library) = library.take() else {
            return Err("The ReeSabers module did not start: it isn't loaded".into());
        };
        let calls = Arc::new(Mutex::new(Calls::default()));
        match self.player.set_ext(Some(Box::new(Bridge {
            library,
            calls: calls.clone(),
        }))) {
            Ok(name) => {
                if self.reesabers.pin.is_none() {
                    self.reesabers.pin = self
                        .reesabers
                        .module
                        .as_ref()
                        .and_then(|p| LibraryBridge::open(p).ok());
                }
                self.reesabers.calls = Some(calls);
                self.event("reesabersStart", json!({"module": name}));
                Ok(())
            }
            Err(e) => {
                self.reesabers.calls = None;
                Err(format!("The ReeSabers module did not start: {e}"))
            }
        }
    }

    /// A plan carried out (Err: a call failed, and the player has no module any more).
    fn reesabers_applied(&mut self, result: Result<rs::Plan, String>, missing: Vec<String>) {
        let n = self.reesabers.files.len();
        if n > FILE_CACHE {
            self.reesabers.files.drain(..n - FILE_CACHE);
        }
        let plan = match result {
            Ok(plan) => plan,
            Err(e) => {
                self.event("reesabersNotStarted", json!({"error": e}));
                self.reesabers.applied = Applied::default();
                self.reesabers.calls = None;
                self.reesabers.drawn = None;
                self.reesabers.apply_error = e;
                self.reesabers.serial += 1;
                return;
            }
        };
        // The module builds what the calls changed in the next frame.
        self.reesabers.build_frame |= !plan.ops.is_empty() && plan.applied.module;
        self.reesabers.applied = plan.applied;
        self.reesabers.failure.clear();
        let drawn = match plan.outcome {
            Some(mut outcome) => {
                outcome.errors.splice(0..0, missing);
                Some(outcome)
            }
            None if !missing.is_empty() => Some(Outcome {
                slots: Vec::new(),
                errors: missing,
            }),
            None => None,
        };
        // A link whose presets drew nothing keeps its own error.
        if !matches!(&self.reesabers.link, Some(Link::Setup { setup, .. }) if setup.is_empty()) {
            self.reesabers.apply_error = drawn
                .as_ref()
                .map(|o| o.errors.join("; "))
                .unwrap_or_default();
        }
        let slots: Vec<Value> = drawn.as_ref().map_or_else(Vec::new, |o| o.slots.iter().map(|s| json!({"list": s.list, "index": s.index, "presetId": s.preset_id, "fileId": s.file_id, "drawn": s.drawn})).collect());
        self.event("reesabers", json!({"slots": slots, "errors": drawn.as_ref().map(|o| o.errors.clone()).unwrap_or_default(), "status": self.player.ext_status()}));
        self.reesabers.drawn = drawn;
        self.reesabers.serial += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_status() {
        assert!(
            status_failed("null")
                && status_failed("not json")
                && status_failed(r#"{"failed":"trap"}"#)
        );
        assert!(!status_failed(
            r#"{"name":"ReeSabers","failed":null,"errors":[]}"#
        ));
    }

    #[test]
    fn answer_errors() {
        let command = |tag: u16, payload: &[u8]| {
            [
                &tag.to_le_bytes()[..],
                &(payload.len() as u32).to_le_bytes(),
                payload,
            ]
            .concat()
        };
        let log = |level: u8, text: &str| {
            [
                &[level][..],
                &(text.len() as u32).to_le_bytes(),
                text.as_bytes(),
            ]
            .concat()
        };
        let answer = [
            command(2, b"shader"),
            command(1, &log(2, "a.reesaber: 3 sabers")),
            command(1, &log(0, "b.reesaber: Corrupted zip archive")),
            command(1, &log(0, "")),
            command(1, &[0, 9]),
        ]
        .concat();
        assert_eq!(
            error_lines(&answer),
            ["b.reesaber: Corrupted zip archive", ""]
        );
        // A cut answer reads no further.
        assert_eq!(
            error_lines(&answer[..answer.len() - 3]),
            ["b.reesaber: Corrupted zip archive", ""]
        );
        assert!(error_lines(&[1, 0, 255, 255, 255, 255, 0]).is_empty());
    }
}

//! The system's file types and link scheme for this app: the Files tab's "Files and links" and the start page's card.

use std::sync::mpsc::Receiver;
use std::sync::Arc;

use bsr_shell_core::json::Json;
use serde_json::json;

use super::App;
use crate::integration::file_associations::State;
use crate::ui::Icon;

/// state.json: "set" (Set up from the card), "never" (Don't ask again); absent: ask.
const ASSOC_KEY: &str = "bsr.assoc";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssocWork {
    State,
    SetUp,
    Remove,
}

impl AssocWork {
    fn id(self) -> &'static str {
        match self {
            AssocWork::State => "state",
            AssocWork::SetUp => "setup",
            AssocWork::Remove => "remove",
        }
    }
}

#[derive(Default)]
pub(super) struct AssocUi {
    /// The card shows: an interactive start, never answered, nothing set up.
    ask: bool,
    state: Option<Arc<State>>,
    work: Option<Receiver<(AssocWork, Option<Result<String, String>>, State)>>,
    busy: bool,
    message: String,
    /// Linux: .bplist's default too.
    bplist: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AssocAction {
    Refresh,
    SetUp,
    Remove,
    /// Windows: Settings' Default apps; Linux: xdg-mime default; macOS: NSWorkspace.
    MakeDefault,
    /// The card: 0 Yes (Set up), 1 Not now (this run), 2 Don't ask again.
    Consent(u8),
    /// Linux: .bplist's default too.
    Bplist(bool),
}

impl App {
    /// An interactive start moves a gone copy's registration to this one, and decides whether the card asks.
    pub(super) fn assoc_start(&mut self) {
        if self.opts.assoc_card {
            self.assoc.ask = true;
            self.event("assocAsk", json!({"forced": true}));
            return;
        }
        if !self.opts.interactive {
            return;
        }
        if let Some(note) =
            crate::integration::file_associations::startup_check(self.opts.instance_name.as_deref())
        {
            self.event("assoc", json!({"action": "repoint", "result": note}));
            self.notify(&note, Some(Icon::Link));
        }
        self.assoc.ask = crate::integration::file_associations::registration_needs_consent()
            && !self.opts.no_save
            && self.store.get(ASSOC_KEY).is_none()
            && !crate::integration::file_associations::registered_quick();
        if self.assoc.ask {
            self.event("assocAsk", json!({}));
        }
    }

    pub(super) fn assoc_action(&mut self, action: AssocAction) {
        match action {
            AssocAction::Consent(0) => {
                self.store.set(ASSOC_KEY, Json::str("set"));
                self.assoc.ask = false;
                self.assoc_work(AssocWork::SetUp);
            }
            AssocAction::Consent(answer) => {
                if answer == 2 {
                    self.store.set(ASSOC_KEY, Json::str("never"));
                }
                self.assoc.ask = false;
                self.event(
                    "assoc",
                    json!({"action": if answer == 2 { "never" } else { "notNow" }}),
                );
            }
            AssocAction::Refresh => self.assoc_work(AssocWork::State),
            AssocAction::SetUp => self.assoc_work(AssocWork::SetUp),
            AssocAction::Remove => self.assoc_work(AssocWork::Remove),
            AssocAction::Bplist(on) => self.assoc.bplist = on,
            AssocAction::MakeDefault => {
                // On this thread: Windows' shell opens Settings, macOS' LaunchServices asks.
                let result = crate::integration::file_associations::make_default(self.assoc.bplist);
                self.event("assoc", json!({"action": "default", "ok": result.is_ok(), "result": result.as_ref().map_or_else(|e| e.clone(), |o| o.clone())}));
                self.assoc.message = result.unwrap_or_else(|e| e);
                self.assoc_work(AssocWork::State);
            }
        }
    }

    /// On a thread: the registry, xdg-mime and the MIME database's update take a while.
    fn assoc_work(&mut self, work: AssocWork) {
        if self.assoc.busy {
            return;
        }
        self.assoc.busy = true;
        let (instance, bplist) = (self.opts.instance_name.clone(), self.assoc.bplist);
        let (sender, receiver) = std::sync::mpsc::channel();
        self.assoc.work = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("assoc".into())
            .spawn(move || {
                let result = match work {
                    AssocWork::SetUp => Some(crate::integration::file_associations::set_up(
                        instance.as_deref(),
                        bplist,
                    )),
                    AssocWork::Remove => Some(crate::integration::file_associations::remove()),
                    AssocWork::State => None,
                };
                let _ = sender.send((
                    work,
                    result,
                    crate::integration::file_associations::state(instance.as_deref()),
                ));
            });
    }

    pub(super) fn assoc_tick(&mut self) {
        let Some((work, result, state)) = self
            .assoc
            .work
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        else {
            return;
        };
        self.assoc.work = None;
        self.assoc.busy = false;
        if let Some(result) = result {
            let rows: Vec<serde_json::Value> = state
                .rows
                .iter()
                .map(|r| json!([r.what, r.state, r.here]))
                .collect();
            self.event("assoc", json!({"action": work.id(), "ok": result.is_ok(), "result": result.as_ref().map_or_else(|e| e.clone(), |o| o.clone()), "registered": state.registered, "rows": rows}));
            self.assoc.message = match &result {
                Ok(_) if work == AssocWork::SetUp => "Set up: .bsor, .bsorlist and BeatLeader app links open here (.bplist: in Open with).".into(),
                Ok(_) => "Removed: nothing of this app is left in the system's file types.".into(),
                Err(e) => e.clone(),
            };
        }
        self.assoc.state = Some(Arc::new(state));
    }

    pub(super) fn assoc_view(&self) -> crate::ui::links::AssocView {
        // Not over a stream's view.
        crate::ui::links::AssocView {
            ask: self.assoc.ask && !self.opts.no_save && !self.opts.view.stream,
            state: self.assoc.state.clone(),
            busy: self.assoc.busy,
            message: self.assoc.message.clone(),
            bplist: self.assoc.bplist,
        }
    }
}

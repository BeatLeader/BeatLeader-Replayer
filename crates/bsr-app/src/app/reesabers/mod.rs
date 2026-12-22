//! ReeSabers (the model in bsr_shell_reesabers): which setup shows (the link's, the replay player's, the viewer's own
//! in the settings, none), the presets portal's records and preset files, the extension module's calls (`plan`), the
//! portal browsers of the Sabers and Notes tabs. The module is the library bundled beside the program; a build without
//! it says so in those tabs. Uploaded custom models draw instead of their categories' lists.

mod actions;
mod local;
mod module;
mod portal;
mod profile;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bsr_engine::ext::LibraryBridge;
use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{
    self as rs, Applied, Link, Origin, Outcome, PlayerSetup, Setup, Shown, Source,
};
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use module::{Calls, Job};

pub use bsr_shell_reesabers::{page_count, BrowseQuery, Scope, Sort};
pub use profile::{ProfileUser, ProfileView};
pub use view::{CardView, FileView, LocalOrigin, ReeAction, ReeView};

const APPLY_DELAY: Duration = Duration::from_millis(120);

/// The module bundled with the program.
fn bundled_module() -> Option<PathBuf> {
    let p = std::env::current_exe()
        .ok()?
        .parent()?
        .join(crate::platform::REESABERS_MODULE_FILE);
    p.is_file().then_some(p)
}

/// What a frame's apply works towards.
#[derive(Clone, Debug)]
enum Effective {
    Wait,
    Nothing,
    Setup(Setup, Origin),
}

impl Effective {
    fn shown(&self) -> Shown<'_> {
        match self {
            Effective::Wait => Shown::Wait,
            Effective::Nothing => Shown::Nothing,
            Effective::Setup(setup, origin) => Shown::Setup(setup, *origin),
        }
    }

    fn key(&self) -> String {
        match self {
            Effective::Wait => "wait".into(),
            Effective::Nothing => "none".into(),
            Effective::Setup(s, o) => format!("{o:?}:{}", s.to_json().stringify()),
        }
    }
}

/// A tab's presets browser: its query and the portal's page.
#[derive(Default)]
struct Browser {
    browse: BrowseQuery,
    cards: Option<Vec<CardView>>,
    total: u32,
    error: String,
    request: Option<u64>,
}

struct PlayerState {
    id: String,
    name: String,
    setup: PlayerSetup,
    request: Option<u64>,
}

#[derive(Default)]
pub(super) struct ReeSabersState {
    module: Option<PathBuf>,
    /// The module's library held open: a restart reuses it (its Hello starts the session over).
    pin: Option<LibraryBridge>,
    /// The running module's answers.
    calls: Option<Arc<Mutex<Calls>>>,
    /// Why the module stopped (it failed in a call), until an apply starts it over.
    failure: String,
    /// The module got calls since the last frame: the next frame builds their groups (pipelines compile then).
    build_frame: bool,
    /// The CPU time of the last such frame (ms).
    pub(super) first_frame_ms: Option<f64>,
    api: String,
    /// --reesabers-api: preset files may come over http from that host (tests).
    test_host: Option<String>,
    link: Option<Link>,
    link_error: Option<&'static str>,
    player: Option<PlayerState>,
    /// normalize_record records by preset id.
    records: Vec<(f64, Json)>,
    covers: Vec<(f64, String)>,
    images: Vec<(String, Option<Arc<Vec<u8>>>)>,
    image_requests: Vec<(u64, String)>,
    /// The portal answered 404: not asked again.
    missing: Vec<(f64, String)>,
    /// Other failures, asked again by the next apply.
    failed: Vec<(f64, String)>,
    record_requests: Vec<(u64, f64)>,
    files: Vec<(f64, Arc<Vec<u8>>)>,
    file_requests: Vec<(u64, f64)>,
    file_failed: Vec<(f64, String)>,
    applied: Applied,
    apply_at: Option<Instant>,
    job: Option<Job>,
    input: String,
    view_key: String,
    drawn: Option<Outcome>,
    apply_error: String,
    browsers: [Browser; 2],
    message: Option<(String, bool)>,
    serial: u64,
    view: Option<(u64, Arc<ReeView>)>,
    profile: profile::Profile,
    local_load: Option<(u64, local::LocalLoad)>,
    /// What the last local load said.
    local_message: Option<(String, bool)>,
    /// Local presets added this run.
    local_added: u64,
}

impl App {
    /// The module beside the program (or --reesabers-module), the API, the link's setup.
    pub(super) fn reesabers_init(&mut self) {
        self.reesabers.module = match &self.opts.reesabers_module {
            Some(p) => Some(p.clone()).filter(|p| p.is_file()),
            None => bundled_module(),
        };
        self.reesabers.api = self.opts.reesabers_api.clone().unwrap_or_else(|| {
            bsr_shell_core::sources::api_url("replayer.beatleader.com").to_owned()
        });
        self.reesabers.test_host = self
            .opts
            .reesabers_api
            .as_ref()
            .and_then(|a| a.split("://").nth(1))
            .and_then(|r| r.split('/').next())
            .map(str::to_owned);
        for scope in Scope::ALL {
            self.reesabers.browsers[scope.index()].browse = BrowseQuery::new(scope);
        }
        self.reesabers_restore_local();
        let (setup, saber) = (self.opts.reesetup.clone(), self.opts.reesaber.clone());
        self.reesabers_link(setup.as_deref(), saber.as_deref());
        self.event(
            "reesabersModule",
            json!({"path": self.reesabers.module.as_ref().map(|p| p.display().to_string())}),
        );
    }

    /// A link's `?reesetup=` / `?reesaber=` (None for both: no link setup).
    pub(super) fn reesabers_link(&mut self, reesetup: Option<&str>, reesaber: Option<&str>) {
        let (link, error) = Link::read(reesetup, reesaber);
        if let Some(Link::Pending { entries, .. }) = &link {
            for id in entries.iter().map(|e| e.preset_id).collect::<Vec<_>>() {
                self.reesabers_want_record(id);
            }
        }
        self.reesabers.link = link;
        self.reesabers.link_error = error;
        self.reesabers.serial += 1;
    }

    fn reesabers_mine(&self) -> Setup {
        Setup::normalize(self.settings.get(keys::REESABERS_SETUP))
    }

    fn reesabers_effective(&self) -> (Source, Effective) {
        let r = &self.reesabers;
        let source = rs::source_of(r.link.as_ref(), self.settings.get(keys::REESABERS_SOURCE));
        let mine = self.reesabers_mine();
        let player = r.player.as_ref().map(|p| &p.setup);
        let effective = match rs::effective(
            r.link.as_ref(),
            self.applier.game_view,
            source,
            player,
            &mine,
        ) {
            Shown::Wait => Effective::Wait,
            Shown::Nothing => Effective::Nothing,
            Shown::Setup(s, o) => Effective::Setup(s.clone(), o),
        };
        (source, effective)
    }

    /// Once per frame: the link's presets, the apply 120 ms after the last change, the calls once their files are in.
    pub(super) fn reesabers_tick(&mut self) {
        if self.reesabers.module.is_none() {
            return;
        }
        self.reesabers_check_failure();
        self.reesabers_resolve_link();
        self.reesabers_want_shown_names();
        let (_, effective) = self.reesabers_effective();
        let key = format!("{}|{}", effective.key(), self.custom_uploads().join(","));
        if key != self.reesabers.input {
            self.reesabers.input = key;
            self.reesabers.apply_at = Some(Instant::now() + APPLY_DELAY);
            self.reesabers.serial += 1;
        }
        if self.reesabers.apply_at.is_some_and(|t| Instant::now() >= t) {
            self.reesabers.apply_at = None;
            self.reesabers_start(effective);
        }
        self.reesabers_progress();
    }

    /// The module failed in a call: the player dropped its draws and the base sabers show; the next apply starts it
    /// over.
    fn reesabers_check_failure(&mut self) {
        let Some(e) = self
            .reesabers
            .calls
            .as_ref()
            .and_then(|c| c.lock().unwrap_or_else(|e| e.into_inner()).dead.take())
        else {
            return;
        };
        self.event("reesabersFailed", json!({"error": e}));
        self.reesabers.failure = e;
        self.reesabers.drawn = None;
        self.reesabers.serial += 1;
    }

    fn reesabers_resolve_link(&mut self) {
        let Some(Link::Pending { entries, .. }) = &self.reesabers.link else {
            return;
        };
        let waiting = entries.iter().any(|e| {
            self.reesabers
                .record_requests
                .iter()
                .any(|(_, k)| *k == e.preset_id)
        });
        if waiting {
            return;
        }
        let records = self.reesabers.records.clone();
        if let Some(error) = self
            .reesabers
            .link
            .as_mut()
            .and_then(|l| l.resolve(&records))
        {
            self.reesabers.apply_error = error;
        }
        self.reesabers.serial += 1;
    }

    /// The names of the setups the tab shows.
    fn reesabers_want_shown_names(&mut self) {
        let mine = self.reesabers_mine();
        let view_key = format!(
            "{}|{}|{}",
            mine.to_json().stringify(),
            self.settings
                .get(keys::REESABERS_SOURCE)
                .map(Json::to_js_string)
                .unwrap_or_default(),
            self.applier.game_view
        );
        if view_key == self.reesabers.view_key {
            return;
        }
        self.reesabers.view_key = view_key;
        for id in mine.preset_ids() {
            self.reesabers_want_record(id);
        }
        self.reesabers.serial += 1;
    }

    fn reesabers_start(&mut self, effective: Effective) {
        let setup = match effective {
            Effective::Wait => {
                self.reesabers.job = None;
                return;
            }
            Effective::Nothing => None,
            Effective::Setup(s, _) => Some(self.without_uploads(s)),
        };
        // The setup already on its way isn't applied again.
        if self
            .reesabers
            .job
            .as_ref()
            .is_some_and(|j| j.setup == setup)
        {
            return;
        }
        for id in setup.as_ref().map(Setup::preset_ids).unwrap_or_default() {
            self.reesabers_want_record(id);
        }
        self.reesabers.job = Some(Job {
            setup,
            pending: None,
            missing: Vec::new(),
        });
    }

    /// The setup without the lists of the categories uploaded models draw instead.
    fn without_uploads(&self, mut setup: Setup) -> Setup {
        for id in self.custom_uploads() {
            let lists = rs::category_of(id).map_or(&[][..], |c| c.lists);
            for i in lists.iter().filter_map(|k| rs::list_index(k)) {
                setup.lists[i].clear();
            }
        }
        setup
    }

    /// What the tabs show changed outside this module (an uploaded model drew or went).
    pub(in crate::app) fn reesabers_changed(&mut self) {
        self.reesabers.serial += 1;
    }

    /// Nothing waits: held shots and the bench start once the setup is on, its groups are built and their pipelines are
    /// too (the module draws).
    pub(super) fn reesabers_settled(&self) -> bool {
        let r = &self.reesabers;
        r.module.is_none()
            || (r.job.is_none()
                && r.apply_at.is_none()
                && !r.build_frame
                && !matches!(r.link, Some(Link::Pending { .. }))
                && !matches!(self.reesabers_effective().1, Effective::Wait)
                && self.player.ext_ready())
    }

    /// A frame was drawn (its CPU time, ms): the first after the module's calls built their groups.
    pub(super) fn reesabers_frame_drawn(&mut self, cpu: f64) {
        if std::mem::take(&mut self.reesabers.build_frame) {
            self.reesabers.first_frame_ms = Some(cpu);
            self.event(
                "reesabersBuilt",
                json!({"frameMs": (cpu * 10.0).round() / 10.0}),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn module_file_is_named() {
        assert!(!crate::platform::REESABERS_MODULE_FILE.is_empty());
    }
}

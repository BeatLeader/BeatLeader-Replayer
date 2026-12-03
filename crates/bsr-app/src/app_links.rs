//! beatleader-replays: links in the running app, checked by bsr-shell deeplink.rs and opened as the page opens a new
//! URL; the file types' setup card; "Copy app link".

use bsr_shell::camera::{CameraParams, Cameras};
use bsr_shell::deeplink;
use serde_json::json;

use super::App;
use crate::load::Source;

/// The start page's card: "set" (Set up from it), "never" (Don't ask again); absent: ask.
pub const ASSOC_KEY: &str = "bsr.assoc";

/// The Files tab's "Files and links" and the start page's card.
#[derive(Default)]
pub struct AssocUi {
    /// The card shows: an interactive start, never answered, nothing set up.
    pub ask: bool,
    pub state: Option<std::sync::Arc<crate::assoc::State>>,
    rx: Option<
        std::sync::mpsc::Receiver<(
            &'static str,
            Option<Result<String, String>>,
            crate::assoc::State,
        )>,
    >,
    pub busy: bool,
    pub message: String,
    /// Linux: .bplist's default too.
    pub bplist: bool,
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
        if let Some(note) = crate::assoc::startup_check(self.opts.instance_name.as_deref()) {
            self.event("assoc", json!({"action": "repoint", "result": note}));
            self.notify(&note, "link");
        }
        self.assoc.ask = crate::assoc::consent_system()
            && !self.opts.no_save
            && self.store.get(ASSOC_KEY).is_none()
            && !crate::assoc::registered_quick();
        if self.assoc.ask {
            self.event("assocAsk", json!({}));
        }
    }

    pub fn assoc_action(&mut self, a: AssocAction) {
        match a {
            AssocAction::Consent(0) => {
                self.store.set(ASSOC_KEY, bsr_shell::json::Json::str("set"));
                self.assoc.ask = false;
                self.assoc_work("setup");
            }
            AssocAction::Consent(answer) => {
                if answer == 2 {
                    self.store
                        .set(ASSOC_KEY, bsr_shell::json::Json::str("never"));
                }
                self.assoc.ask = false;
                self.event(
                    "assoc",
                    json!({"action": if answer == 2 { "never" } else { "notNow" }}),
                );
            }
            AssocAction::Refresh => self.assoc_work("state"),
            AssocAction::SetUp => self.assoc_work("setup"),
            AssocAction::Remove => self.assoc_work("remove"),
            AssocAction::Bplist(on) => self.assoc.bplist = on,
            AssocAction::MakeDefault => {
                // On this thread: Windows' shell opens Settings, macOS' LaunchServices asks.
                let r = crate::assoc::make_default(self.assoc.bplist);
                self.event("assoc", json!({"action": "default", "ok": r.is_ok(), "result": r.as_ref().map_or_else(|e| e.clone(), |o| o.clone())}));
                self.assoc.message = r.unwrap_or_else(|e| e);
                self.assoc_work("state");
            }
        }
    }

    /// On a thread: the registry, xdg-mime and the MIME database's update take a while.
    fn assoc_work(&mut self, what: &'static str) {
        if self.assoc.busy {
            return;
        }
        self.assoc.busy = true;
        let (instance, bplist) = (self.opts.instance_name.clone(), self.assoc.bplist);
        let (tx, rx) = std::sync::mpsc::channel();
        self.assoc.rx = Some(rx);
        let _ = std::thread::Builder::new()
            .name("assoc".into())
            .spawn(move || {
                let r = match what {
                    "setup" => Some(crate::assoc::set_up(instance.as_deref(), bplist)),
                    "remove" => Some(crate::assoc::remove()),
                    _ => None,
                };
                let _ = tx.send((what, r, crate::assoc::state(instance.as_deref())));
            });
    }

    pub(super) fn assoc_tick(&mut self) {
        let Some(got) = self.assoc.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        let (what, r, state) = got;
        self.assoc.rx = None;
        self.assoc.busy = false;
        if let Some(r) = r {
            let rows: Vec<serde_json::Value> = state
                .rows
                .iter()
                .map(|r| json!([r.what, r.state, r.here]))
                .collect();
            self.event("assoc", json!({"action": what, "ok": r.is_ok(), "result": r.as_ref().map_or_else(|e| e.clone(), |o| o.clone()), "registered": state.registered, "rows": rows}));
            self.assoc.message = match &r {
                Ok(_) if what == "setup" => "Set up: .bsor, .bsorlist and BeatLeader app links open here (.bplist: in Open with).".into(),
                Ok(_) => "Removed: nothing of this app is left in the system's file types.".into(),
                Err(e) => e.clone(),
            };
        }
        self.assoc.state = Some(std::sync::Arc::new(state));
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

    /// `from`: the channel, for the log. False when refused.
    pub fn open_link(&mut self, text: &str, from: &str) -> bool {
        let parsed = {
            let data = &self.data;
            deeplink::parse(text, &|p| data.has_pack(p))
        };
        match parsed {
            Ok(link) => {
                self.event("deepLink", json!({"from": from, "params": link.params.to_query(), "dropped": link.dropped}));
                self.apply_link(&link);
                true
            }
            Err(reason) => {
                self.link_refused(&reason, text, from);
                false
            }
        }
    }

    pub fn link_refused(&mut self, reason: &str, text: &str, from: &str) {
        self.event(
            "deepLinkRefused",
            json!({"from": from, "reason": reason, "link": crate::instance::short(text)}),
        );
        self.notify(&format!("Link not opened: {reason}"), "link");
    }

    /// As the page takes a new URL: the per-link values first (parse_args' rules), then the load replacing what plays.
    /// A link that names no load only brings the window to the front.
    fn apply_link(&mut self, link: &deeplink::Link) {
        let p = &link.params;
        self.opts.env = p
            .get("env")
            .filter(|_| {
                ["scoreId", "link", "map", "playlist"]
                    .iter()
                    .any(|k| p.get(k).is_some())
            })
            .map(str::to_owned);
        self.opts.jd = bsr_shell::settings_apply::query_jd(p.get("jd"));
        self.applier.query_jd = self.opts.jd;
        self.opts.whole = p.get("whole") == Some("1");
        self.opts.no_mirror = p.get("mirror") == Some("0");
        let camera = CameraParams::from_query(p);
        if camera.force_fpv.is_some() || camera.pose.iter().any(Option::is_some) {
            let (cameras, calls) = Cameras::new(&mut self.settings, &camera);
            self.cameras = cameras;
            self.dispatch(calls);
        }
        let speed = p
            .get("speed")
            .map(bsr_shell::json::js_parse_float)
            .filter(|s| (0.0..=200.0).contains(s));
        self.speed.from_url = speed.is_some();
        if let Some(s) = speed {
            self.set_speed(s / 100.0);
        }
        if let Some(id) = p
            .get("hsvConfig")
            .map(str::to_owned)
            .filter(|_| !self.applier.game_view)
        {
            self.hsv_request(&id, true);
            if let Some(o) = &mut self.overlay {
                o.url_config = Some((id, None));
            }
        }
        // The link's view as page values, never saved.
        let view = bsr_shell::query::view_of(p);
        for (k, v) in bsr_shell::query::view_page(&view) {
            bsr_shell::json::obj_set(&mut self.settings.page, &k, v);
        }
        self.zen = view.zen;
        self.opts.view = view;
        // A new link sets the ReeSabers setup its page would.
        self.ree_link(p.get("reesetup"), p.get("reesaber"));
        let changed = self.settings.relayer();
        self.apply_changed(changed);
        let Some(source) = link.load().and_then(Source::from_query) else {
            return;
        };
        self.open_query(source.clone(), p);
        if let Some(pl) = p
            .get("playlist")
            .and_then(bsr_shell::query::parse_playlist_id)
            .filter(|_| !matches!(source, Source::Playlist(_)))
        {
            if let Source::Score(id) = &source {
                self.playlist.want_score = Some(id.clone());
            }
            self.playlist_open(&pl);
        }
    }

    /// copyUrl with the time and camera, the origin swapped for beatleader-replays://open.
    pub fn copy_app_link(&mut self) {
        match self
            .copy_url(true, true)
            .and_then(|u| deeplink::app_link_of_page(&u))
        {
            Some(l) => {
                crate::platform::set_clipboard_text(&l);
                self.event("copied", json!({"url": l, "app": true}));
                self.notify("App link copied", "link");
            }
            None => self.notify("A local file has no link", "link"),
        }
    }
}

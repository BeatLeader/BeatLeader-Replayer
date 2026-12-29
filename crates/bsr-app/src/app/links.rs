//! beatleader-replays:// links in the running app, checked by crate::integration::deeplink and opened as the same query would
//! open at start; "Copy app link".

use crate::integration::deeplink;
use bsr_shell_play::camera::{CameraParams, Cameras};
use serde_json::json;

use super::App;
use crate::load::Source;
use crate::ui::Icon;

impl App {
    /// `from`: the channel, for the log. False when refused.
    pub fn open_link(&mut self, text: &str, from: &str) -> bool {
        if self.account_link(text) {
            self.event("loginRedirect", json!({"from": from}));
            return false;
        }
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

    pub(super) fn link_refused(&mut self, reason: &str, text: &str, from: &str) {
        self.event(
            "deepLinkRefused",
            json!({"from": from, "reason": reason, "link": crate::integration::requests::link_for_log(text)}),
        );
        self.notify(&format!("Link not opened: {reason}"), Some(Icon::Link));
    }

    /// The per-link values first (parse_args' rules), then the load replacing what plays. A link that names no load
    /// only brings the window to the front.
    fn apply_link(&mut self, link: &deeplink::Link) {
        let params = &link.params;
        self.opts.env = params
            .get("env")
            .filter(|_| {
                ["scoreId", "link", "map", "playlist"]
                    .iter()
                    .any(|k| params.get(k).is_some())
            })
            .map(str::to_owned);
        self.opts.jd = bsr_shell_play::settings_apply::query_jd(params.get("jd"));
        self.applier.query_jd = self.opts.jd;
        self.opts.whole = params.get("whole") == Some("1");
        self.opts.no_mirror = params.get("mirror") == Some("0");
        self.opts.live_delay = params
            .get("liveDelay")
            .map(bsr_shell_core::number::js_parse_float);
        let camera = CameraParams::from_query(params);
        if camera.force_fpv.is_some() || camera.pose.iter().any(Option::is_some) {
            let (cameras, calls) = Cameras::new(&mut self.settings, &camera);
            self.cameras = cameras;
            self.dispatch(calls);
        }
        let speed = params
            .get("speed")
            .map(bsr_shell_core::number::js_parse_float)
            .filter(|s| (0.0..=200.0).contains(s));
        self.speed.from_url = speed.is_some();
        if let Some(speed) = speed {
            self.set_speed(speed / 100.0);
        }
        if let Some(id) = params
            .get("hsvConfig")
            .map(str::to_owned)
            .filter(|_| !self.applier.game_view)
        {
            self.hsv_request(&id, true);
            if let Some(overlay) = &mut self.overlay {
                overlay.url_config = Some((id, None));
            }
        }
        // The link's view as page values, never saved.
        let view = bsr_shell_core::query::view_of(params);
        for (key, value) in bsr_shell_core::query::view_page(&view) {
            bsr_shell_core::json::obj_set(&mut self.settings.page, &key, value);
        }
        // An earlier link's field of view goes.
        self.settings.page.retain(|(key, _)| key != "freeCameraFov");
        if let Some(fov) = camera.fov {
            bsr_shell_core::json::obj_set(
                &mut self.settings.page,
                "freeCameraFov",
                bsr_shell_core::json::Json::Num(fov),
            );
        }
        self.zen = view.zen;
        self.opts.view = view;
        // A new link sets the ReeSabers setup it names.
        self.reesabers_link(params.get("reesetup"), params.get("reesaber"));
        let changed = self.settings.relayer();
        self.apply_changed(changed);
        let Some(load) = link.load() else {
            return;
        };
        let source = match Source::from_query(load) {
            Ok(source) => source,
            Err(reason) => {
                self.notify(&format!("Link not opened: {reason}"), Some(Icon::Link));
                return;
            }
        };
        self.open_query(source.clone(), params);
        if let Some(playlist) = params
            .get("playlist")
            .and_then(bsr_shell_core::query::parse_playlist_id)
            .filter(|_| !matches!(source, Source::Playlist(_)))
        {
            if let Source::Score(id) = &source {
                self.playlist.want_score = Some(id.clone());
            }
            self.playlist_open(&playlist);
        }
    }

    /// The page link with the time and camera, the origin swapped for beatleader-replays://open.
    pub fn copy_app_link(&mut self) {
        match self
            .copy_url(true, true)
            .and_then(|u| deeplink::app_link_of_page(&u))
        {
            Some(link) => {
                crate::platform::set_clipboard_text(&link);
                self.event("copied", json!({"url": link, "app": true}));
                self.notify("App link copied", Some(Icon::Link));
            }
            None => self.notify("A local file has no link", Some(Icon::Link)),
        }
    }
}

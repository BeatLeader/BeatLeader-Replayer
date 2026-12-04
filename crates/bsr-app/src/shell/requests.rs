use super::{Shell, FILE_BATCH};
use crate::integration::requests::Request;
use crate::integration::single_instance;
use crate::platform;

impl Shell {
    pub(super) fn open_dropped(&mut self) {
        let (Some(app), false) = (&mut self.app, self.dropped.is_empty() || self.crashed) else {
            return;
        };
        let files = std::mem::take(&mut self.dropped);
        if app.open_files(&files) {
            if let Some(ui) = &mut self.ui {
                ui.open_box = false;
            }
        }
    }

    fn open_link(&mut self, link: &str, via: &str) {
        if self
            .app
            .as_mut()
            .is_some_and(|app| app.open_link(link, via) && app.has_load())
        {
            if let Some(ui) = &mut self.ui {
                ui.open_box = false;
            }
        }
    }

    /// Only forwarded requests bring the window to the front: the system brings the app forward itself when it hands
    /// it a file or a link.
    pub(super) fn take_requests(&mut self) {
        if self.app.is_none() || self.crashed {
            return;
        }
        let mut front = false;
        for incoming in single_instance::take_incoming() {
            println!(
                "{}",
                serde_json::json!({"event": "forwarded", "via": incoming.via, "fromPid": incoming.from_pid, "kind": incoming.request.kind(), "pid": std::process::id()})
            );
            front = true;
            match incoming.request {
                Request::Url(link) => self.open_link(&link, incoming.via),
                Request::Files(files) => {
                    self.pending_files.extend(files);
                    self.pending_at = std::time::Instant::now();
                }
                Request::Activate => {}
            }
        }
        for link in platform::take_opened_urls() {
            self.open_link(&link, platform::OPENED_LINKS_VIA);
        }
        if !self.pending_files.is_empty() && self.pending_at.elapsed() >= FILE_BATCH {
            let files = std::mem::take(&mut self.pending_files);
            println!(
                "{}",
                serde_json::json!({"event": "fileBatch", "files": files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
            );
            self.dropped.extend(files);
        }
        if front {
            self.to_front();
        }
    }

    fn to_front(&self) {
        let Some(window) = &self.window else { return };
        let minimized = window.is_minimized();
        if minimized == Some(true) {
            window.set_minimized(false);
        }
        platform::bring_to_front(window);
        println!(
            "{}",
            serde_json::json!({"event": "toFront", "minimizedBefore": minimized})
        );
    }
}

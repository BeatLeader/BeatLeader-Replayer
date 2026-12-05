//! An emote's upload (PROTOCOL 2.7): the image chosen in a file dialog, POSTed to the socket's host; the new emote's
//! image comes in the channelInfo event that follows.

use std::path::{Path, PathBuf};

use bsr_shell_core::json::{self, Json};
use bsr_shell_live::chat::tools::{
    emote_code_ok, emote_upload_url, upload_error_text, EMOTE_TYPES, MAX_EMOTE_BYTES,
};
use serde_json::json;

use super::wall_ms;
use crate::account::{Body, HttpRequest, Method};
use crate::app::App;
use crate::net::Reply;

const BAD_CODE: &str = "Codes are 2 to 25 of A-Z, a-z, 0-9 and _.";

/// The type a browser gives a file of this name.
fn image_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    EMOTE_TYPES
        .into_iter()
        .find(|t| t.strip_prefix("image/") == Some(extension.as_str()))
}

impl App {
    pub(in crate::app) fn live_emote_file_chosen(&mut self, path: Option<&PathBuf>) {
        if let (Some(live), Some(path)) = (self.live.as_mut(), path) {
            live.chat.emote_file = Some(path.clone());
        }
    }

    pub(super) fn live_upload_emote(&mut self, code: &str, global: bool) {
        let now = wall_ms();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let chat = &mut live.chat;
        if !emote_code_ok(code) {
            return chat.tools_say(BAD_CODE.into(), now);
        }
        let Some(path) = chat.emote_file.clone() else {
            return chat.tools_say("Pick an image first.".into(), now);
        };
        let Some(content_type) = image_type(&path) else {
            return chat.tools_say("Use a PNG, GIF or WebP image.".into(), now);
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => return chat.tools_say(format!("{}: {e}", path.display()), now),
        };
        if bytes.len() > MAX_EMOTE_BYTES {
            return chat.tools_say("Emotes are up to 256 KB.".into(), now);
        }
        let owner = if global {
            "global".to_owned()
        } else {
            live.player_id.clone()
        };
        let Some(url) = emote_upload_url(&live.socket_url, &owner, code) else {
            return;
        };
        let body = Body {
            content_type,
            bytes,
        };
        let request = self
            .net
            .call(HttpRequest::new(Method::Post, url, Some(body)));
        if let Some(live) = self.live.as_mut() {
            live.chat.emote_upload = Some(request);
            live.chat.upload_code = code.to_owned();
        }
        self.event("liveEmoteUpload", json!({"code": code, "global": global}));
    }

    pub(super) fn live_upload_reply(&mut self, reply: &Reply) -> bool {
        let now = wall_ms();
        let Some(chat) = self.live.as_mut().map(|l| &mut l.chat) else {
            return false;
        };
        if chat.emote_upload != Some(reply.id) {
            return false;
        }
        chat.emote_upload = None;
        let text = match &reply.result {
            Ok(bytes) => {
                let body = json::parse(&String::from_utf8_lossy(bytes)).unwrap_or(Json::Null);
                let code = body
                    .get("emote")
                    .and_then(|e| e.get("code"))
                    .filter(|c| c.truthy())
                    .map_or_else(|| chat.upload_code.clone(), Json::to_js_string);
                format!("{code} uploaded.")
            }
            Err(failure) => {
                let body =
                    json::parse(&String::from_utf8_lossy(&failure.body)).unwrap_or(Json::Null);
                upload_error_text(failure.status.unwrap_or(0), &body)
            }
        };
        chat.tools_say(text, now);
        true
    }
}

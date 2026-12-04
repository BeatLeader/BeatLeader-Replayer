//! The bar's cover and avatar.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use super::{image_host_allowed, App};
use crate::net::{json, Cache, Reply};

enum ArtRequest {
    /// BeatSaver's entry of a map hash.
    Entry(String),
    Image(String),
}

#[derive(Default)]
pub(super) struct Art {
    /// hash -> BeatSaver cover URL (None: asked, or none).
    cover_urls: HashMap<String, Option<String>>,
    /// image URL -> bytes (None: on its way, or failed).
    images: HashMap<String, Option<Arc<Vec<u8>>>>,
    requests: Vec<(u64, ArtRequest)>,
    pub(super) avatar_url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatSaverMap {
    #[serde(deserialize_with = "json::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "json::object")]
    metadata: BeatSaverMetadata,
    #[serde(deserialize_with = "json::list")]
    versions: Vec<BeatSaverVersion>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatSaverMetadata {
    #[serde(rename = "levelAuthorName", deserialize_with = "json::opt_string")]
    level_author_name: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatSaverVersion {
    #[serde(deserialize_with = "json::opt_string")]
    hash: Option<String>,
    #[serde(rename = "coverURL", deserialize_with = "json::opt_string")]
    cover_url: Option<String>,
}

impl App {
    /// A BeatLeader score's song cover, else the BeatSaver entry's by the map's hash; None: the map's own cover file.
    fn cover_url(&mut self) -> Option<String> {
        let l = self.load.as_ref()?;
        if let Some(cover) = l
            .loader
            .score
            .as_ref()
            .and_then(|s| s["song"]["cover"].as_str())
            .filter(|c| !c.is_empty())
        {
            return Some(cover.to_owned());
        }
        let hash = l.loader.map_hash.clone().filter(|h| h.len() == 40)?;
        match self.art.cover_urls.get(&hash) {
            Some(url) => url.clone(),
            None => {
                self.request_beatsaver(&hash);
                None
            }
        }
    }

    /// One request per hash serves the cover and the map card's key and mapper.
    fn request_beatsaver(&mut self, hash: &str) {
        self.art.cover_urls.insert(hash.to_owned(), None);
        let request = self.net.get(
            &format!("https://api.beatsaver.com/maps/hash/{hash}"),
            Cache::Mutable,
            false,
        );
        self.art
            .requests
            .push((request, ArtRequest::Entry(hash.to_owned())));
    }

    /// BeatSaver's (key, mapper) of a hash.
    pub(super) fn beatsaver_entry(
        &mut self,
        hash: &str,
    ) -> Option<(Option<String>, Option<String>)> {
        if let Some(entry) = self.card.beatsaver.get(hash) {
            return Some(entry.clone());
        }
        if !self.art.cover_urls.contains_key(hash) {
            self.request_beatsaver(hash);
        }
        None
    }

    fn image(&mut self, url: &str) -> Option<Arc<Vec<u8>>> {
        if !image_host_allowed(url) {
            return None;
        }
        match self.art.images.get(url) {
            Some(bytes) => bytes.clone(),
            None => {
                self.art.images.insert(url.to_owned(), None);
                let request = self.net.get(url, Cache::Immutable, false);
                self.art
                    .requests
                    .push((request, ArtRequest::Image(url.to_owned())));
                None
            }
        }
    }

    /// This frame's cover and avatar, requested as needed.
    pub(super) fn art(&mut self) -> (Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>) {
        let cover = self.cover_url().and_then(|u| self.image(&u));
        let avatar = self.art.avatar_url.clone().and_then(|u| self.image(&u));
        (cover, avatar)
    }

    pub(super) fn art_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.art.requests.iter().position(|(r, _)| *r == reply.id) else {
            return false;
        };
        let (_, what) = self.art.requests.remove(k);
        match what {
            ArtRequest::Entry(hash) => {
                let map: BeatSaverMap = reply
                    .result
                    .as_ref()
                    .ok()
                    .and_then(|b| json::parse(b))
                    .unwrap_or_default();
                // The version of this hash, else the current one.
                let version = map
                    .versions
                    .iter()
                    .find(|v| {
                        v.hash
                            .as_deref()
                            .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
                    })
                    .or(map.versions.first());
                let cover = version.and_then(|v| v.cover_url.clone());
                let mapper = map.metadata.level_author_name.filter(|m| !m.is_empty());
                self.card.beatsaver.insert(hash.clone(), (map.id, mapper));
                self.art.cover_urls.insert(hash, cover);
            }
            ArtRequest::Image(url) => {
                if let Ok(bytes) = &reply.result {
                    self.art.images.insert(url, Some(Arc::new(bytes.clone())));
                }
            }
        }
        true
    }
}

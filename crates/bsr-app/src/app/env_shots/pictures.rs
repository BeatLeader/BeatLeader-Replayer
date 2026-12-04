//! One picture at a time: its GET, its decode, then its waiters.

use std::sync::mpsc::TryRecvError;
use std::sync::Arc;

use serde_json::json;

use super::filters::make_picture;
use super::{Kind, Picture};
use crate::app::App;
use crate::net::Cache;

/// Decoded pictures kept: the start page's, the two layers', one more.
const KEEP: usize = 4;

impl App {
    /// Decoded pictures to their waiters, then the next GET or decode.
    pub(super) fn env_pictures_tick(&mut self) {
        self.env_deliver_pictures();
        if self.env_shots.decoding.is_some() {
            return self.env_poll_decode();
        }
        if self.env_shots.fetching.is_some() {
            return self.env_poll_fetch();
        }
        if let Some((src, kind)) = self.env_shots.queue.pop_front() {
            let receiver = self.net.get_aside(&src, Cache::Immutable);
            self.event("envShots", json!({"get": src}));
            self.env_shots.fetching = Some((src, kind, receiver));
        }
    }

    fn env_deliver_pictures(&mut self) {
        if self.env_shots.waiters.is_empty() {
            return;
        }
        let ready: Vec<((String, Kind), Arc<Picture>)> = self
            .env_shots
            .done
            .iter()
            .map(|(k, p)| (k.clone(), p.clone()))
            .collect();
        let mut keep = Vec::new();
        for waiter in std::mem::take(&mut self.env_shots.waiters) {
            let key = (waiter.src.clone(), Kind::of(waiter.layer));
            if let Some((_, picture)) = ready.iter().find(|(k, _)| *k == key) {
                // A layer that asked for another picture meanwhile doesn't show it.
                let slot = self.env_shots.layer_mut(waiter.layer);
                if slot.want.as_deref() == Some(waiter.src.as_str()) {
                    slot.picture = Some(picture.clone());
                    slot.shown = true;
                    if waiter.flip {
                        self.env_flip(waiter.layer.unwrap_or(0));
                    }
                    self.event("envShots", json!({"shown": waiter.src, "layer": waiter.layer.map_or_else(|| json!("start"), |k| json!(k)), "env": picture.env}));
                }
            } else if !self.env_shots.failed.contains_key(&key) {
                keep.push(waiter);
            }
        }
        self.env_shots.waiters = keep;
    }

    fn env_poll_decode(&mut self) {
        let Some((src, kind, receiver)) = &self.env_shots.decoding else {
            return;
        };
        let key = (src.clone(), *kind);
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.env_shots.decoding = None;
                return;
            }
        };
        self.env_shots.decoding = None;
        match result {
            Ok(picture) => {
                self.event("envShots", json!({"decoded": key.0, "size": picture.image.size, "card": picture.card.as_ref().map(|c| c.size)}));
                self.env_shots.done.push_back((key, Arc::new(picture)));
                while self.env_shots.done.len() > KEEP {
                    self.env_shots.done.pop_front();
                }
            }
            Err(e) => {
                eprintln!("environment picture {}: {e}", key.0);
                self.env_shots.failed.insert(key, e);
            }
        }
    }

    fn env_poll_fetch(&mut self) {
        let Some((src, kind, receiver)) = &self.env_shots.fetching else {
            return;
        };
        let Ok(reply) = receiver.try_recv() else {
            return;
        };
        let (src, kind) = (src.clone(), *kind);
        self.env_shots.fetching = None;
        self.log_request(&reply, Some("picture"));
        let bytes = match reply.result {
            Ok(bytes) => bytes,
            Err(e) => {
                self.env_shots.failed.insert((src, kind), e.to_string());
                return;
            }
        };
        self.env_shots.next_key += 1;
        let key = self.env_shots.next_key;
        let (width, height, _) = self.env_shots.metrics.unwrap_or((1066.0, 666.0, 1.5));
        let env = self
            .env_shots
            .manifest
            .as_ref()
            .and_then(|manifest| {
                manifest
                    .iter()
                    .find(|(_, shots)| {
                        shots.iter().any(|s| {
                            src.ends_with(&format!("/{}", s.large))
                                || src.ends_with(&format!("/{}", s.small))
                        })
                    })
                    .map(|(name, _)| name.clone())
            })
            .unwrap_or_default();
        let (sender, receiver) = std::sync::mpsc::channel();
        let thread_src = src.clone();
        let _ = std::thread::Builder::new()
            .name("env picture".into())
            .spawn(move || {
                let _ = sender.send(make_picture(
                    key,
                    &thread_src,
                    env,
                    &bytes,
                    kind,
                    width,
                    height,
                ));
            });
        self.env_shots.decoding = Some((src, kind, receiver));
    }
}

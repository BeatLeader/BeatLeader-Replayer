use bsr_shell_core::json::Json;
use bsr_shell_play::environment::{environment_label, EnvironmentLabel};
use serde_json::json;

use super::startup::fetch_data;
use super::{App, EnvStage};
use crate::app::setting_keys as keys;
use crate::net::Reply;

impl App {
    /// Follows the loaded map's scene (Cinema's override included); between maps it keeps the last one, None before
    /// the first.
    pub(super) fn environment_label(&mut self) -> Option<EnvironmentLabel> {
        let scene = self.load.as_ref().and_then(|l| {
            let own = l.loader.environment.as_deref()?;
            Some(self.cinema_moved_scene().unwrap_or(own).to_owned())
        });
        if let Some(scene) = scene {
            if self
                .environment_label
                .as_ref()
                .is_none_or(|(s, _)| *s != scene)
            {
                let label = environment_label(Some(&scene));
                self.environment_label = Some((scene, label));
            }
        }
        self.environment_label.as_ref().map(|(_, l)| l.clone())
    }

    /// None: the map's own.
    pub(super) fn env_override(&self) -> Option<String> {
        self.opts.env.clone().or_else(|| {
            (self.settings.get(keys::ENVIRONMENT).and_then(Json::as_str) == Some("classic"))
                .then(|| "classic".to_owned())
        })
    }

    /// The player's environment steps set the light show up again in the new pack.
    pub(super) fn environment_changed(&mut self) {
        let override_pack = self.env_override();
        let Some(load) = &mut self.load else { return };
        let Some(scene) = load.loader.environment.clone() else {
            return;
        };
        let env = override_pack.unwrap_or_else(|| self.data.pack_of(&scene));
        if self.loaded_env.as_deref() == Some(env.as_str())
            || self.env_loading.as_ref().is_some_and(|(p, _)| *p == env)
        {
            return;
        }
        load.env = Some(env.clone());
        self.event("environment", json!({"pack": env, "changed": true}));
        self.start_env(&env);
    }

    /// Its steps follow in `pump`.
    fn env_bytes(&mut self, pack: String, bytes: &[u8]) {
        self.player.env_stream_begin();
        let pushed = self
            .player
            .env_push(bytes)
            .and_then(|_| self.player.env_stream_end());
        match pushed {
            Ok(()) => {
                // the scene is the pack's from here: hidePlatform's part is bound with the light show
                let calls = self.applier.environment(&self.settings, &pack);
                self.dispatch(calls.into_iter().collect());
                self.env_loading = Some((pack, EnvStage::Stepping));
            }
            Err(e) => {
                eprintln!("environment {pack}: {}", e.0);
                self.env_loading = None;
            }
        }
    }

    pub(super) fn env_reply(&mut self, reply: &Reply) -> bool {
        let Some((pack, EnvStage::Fetching(id))) = &self.env_loading else {
            return false;
        };
        if *id != reply.id {
            return false;
        }
        let pack = pack.clone();
        match &reply.result {
            Ok(bytes) => self.env_bytes(pack, bytes),
            Err(e) => {
                eprintln!("environment {pack}: {e}");
                self.env_loading = None;
            }
        }
        true
    }

    pub(super) fn start_env(&mut self, pack: &str) {
        if self.loaded_env.as_deref() == Some(pack)
            || self.env_loading.as_ref().is_some_and(|(p, _)| p == pack)
        {
            return;
        }
        // The classic stage isn't on the data CDN.
        if pack == crate::data::CLASSIC {
            let mut bytes = Vec::with_capacity(crate::data::CLASSIC_PACK.len() * 4);
            match std::io::Read::read_to_end(
                &mut flate2::read::GzDecoder::new(crate::data::CLASSIC_PACK),
                &mut bytes,
            ) {
                Ok(_) => self.env_bytes(pack.to_owned(), &bytes),
                Err(e) => eprintln!("environment classic: gzip: {e}"),
            }
            return;
        }
        let Some(location) = self.data.pack(pack) else {
            eprintln!("no pack {pack}");
            return;
        };
        let id = fetch_data(&mut self.net, location);
        self.env_loading = Some((pack.to_owned(), EnvStage::Fetching(id)));
    }
}

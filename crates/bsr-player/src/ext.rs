use crate::Player;
use serde_json::json;

impl Player {
    pub fn set_ext(
        &mut self,
        bridge: Option<Box<dyn bsr_engine::ext::ExtBridge>>,
    ) -> Result<String, String> {
        let name = self
            .renderer
            .set_ext(&self.gpu.device, &self.gpu.queue, bridge)?;
        self.ext_replay();
        Ok(name)
    }

    pub fn ext_asset(&mut self, key: u32, name: &str, data: &[u8]) {
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::Asset { key, name, data },
        );
    }

    pub fn ext_drop_asset(&mut self, key: u32) {
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::DropAsset { key },
        );
    }

    pub fn ext_equip(
        &mut self,
        category: u8,
        hand: u8,
        index: u8,
        asset: u32,
        settings: &str,
    ) -> Result<(), String> {
        let settings = bsr_engine::ext::group_settings(
            &serde_json::from_str(settings).map_err(|e| format!("group settings: {e}"))?,
        );
        let slot = bsr_ext::Slot {
            category,
            hand,
            index,
        };
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::Equip {
                slot,
                asset,
                settings,
            },
        );
        Ok(())
    }

    pub fn ext_settings(
        &mut self,
        category: u8,
        hand: u8,
        index: u8,
        settings: &str,
    ) -> Result<(), String> {
        let settings = bsr_engine::ext::group_settings(
            &serde_json::from_str(settings).map_err(|e| format!("group settings: {e}"))?,
        );
        let slot = bsr_ext::Slot {
            category,
            hand,
            index,
        };
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::Settings { slot, settings },
        );
        Ok(())
    }

    /// `preferences`: BeatLeader's `setup.preferences` JSON (null: the defaults).
    pub fn ext_preferences(&mut self, preferences: &str) -> Result<(), String> {
        let preferences = bsr_engine::ext::bl_setup_preferences(
            &serde_json::from_str(preferences).map_err(|e| format!("preferences: {e}"))?,
        );
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::Preferences(preferences),
        );
        Ok(())
    }

    pub fn ext_unequip(&mut self, category: u8, hand: u8, index: u8) {
        let slot = bsr_ext::Slot {
            category,
            hand,
            index,
        };
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::Unequip { slot },
        );
    }

    pub fn ext_status(&self) -> String {
        match &self.renderer.ext {
            None => "null".into(),
            Some(x) => json!({ "name": x.name, "failed": x.failed, "errors": x.errors, "building": x.pipelines_pending(), "built": x.last_build.map(|(n, ms)| json!([n, (ms * 10.0).round() / 10.0])) }).to_string(),
        }
    }

    /// The session's map requires Vivify: the module sits it out.
    pub fn ext_paused(&self) -> bool {
        self.renderer.ext_paused()
    }

    /// Nothing of the module to wait for: its builds are done, it failed, or it sits the session out (paused, it
    /// collects no builds).
    pub fn ext_ready(&self) -> bool {
        self.renderer.ext_paused()
            || self
                .renderer
                .ext
                .as_ref()
                .is_none_or(|x| x.ready() || x.failed.is_some())
    }

    pub(crate) fn ext_replay(&mut self) {
        let (Some(session), true) = (&self.session, self.renderer.ext.is_some()) else {
            return;
        };
        let scheme = [session.object_colors.saber_a, session.object_colors.saber_b];
        let info = bsr_engine::ext::replay_info(
            session.game.level(),
            &session.replay.custom_data,
            if session.song_length.is_finite() {
                session.song_length
            } else {
                0.0
            },
            &session.replay.info.modifiers,
            scheme,
            false,
        );
        self.renderer.ext_send(
            &self.gpu.device,
            &self.gpu.queue,
            &bsr_ext::Message::Replay(info),
        );
    }
}

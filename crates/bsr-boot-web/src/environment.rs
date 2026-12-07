//! bsr_shell_core's environment: the pack a replay plays in (early.ts's first request, the loads, live, Cinema).

use bsr_shell_core::environment::Scenes;
use wasm_bindgen::prelude::*;

use crate::parse_json;

/// shared/data.json's scene index.
#[wasm_bindgen]
pub struct SceneIndex(Scenes);

#[wasm_bindgen]
impl SceneIndex {
    /// `scenes`: shared/data.json's `scenes` as JSON.
    #[wasm_bindgen(constructor)]
    pub fn new(scenes: &str) -> SceneIndex {
        SceneIndex(Scenes::from_json(&parse_json(scenes)))
    }

    /// No scene or an unknown one: weave.
    pub fn pack_of(&self, scene: Option<String>) -> String {
        self.0.pack_of(scene.as_deref()).to_owned()
    }

    /// The first scene of a pack.
    pub fn scene_of(&self, pack: &str) -> Option<String> {
        self.0.scene_of(pack).map(str::to_owned)
    }

    /// The pack replays play in instead of the map's (none: the map's). `setting`: the Environment setting's value as
    /// JSON; `configured`: an embedder's configuration set it; `query_env`: `?env=`.
    pub fn env_override(
        &self,
        setting: &str,
        configured: bool,
        query_env: Option<String>,
    ) -> Option<String> {
        let setting = parse_json(setting);
        self.0
            .env_override(Some(&setting), configured, query_env.as_deref())
    }
}

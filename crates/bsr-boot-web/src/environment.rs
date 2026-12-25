use bsr_shell_core::environment::Scenes;
use bsr_shell_core::json::parse_or_null;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct SceneIndex(Scenes);

#[wasm_bindgen]
impl SceneIndex {
    #[wasm_bindgen(constructor)]
    pub fn new(scenes: &str) -> SceneIndex {
        SceneIndex(Scenes::from_json(&parse_or_null(scenes)))
    }

    pub fn pack_of(&self, scene: Option<String>) -> String {
        self.0.pack_of(scene.as_deref()).to_owned()
    }

    pub fn scene_of(&self, pack: &str) -> Option<String> {
        self.0.scene_of(pack).map(str::to_owned)
    }

    pub fn recorded_scene(&self, recorded: &str) -> Option<String> {
        self.0.recorded_scene(recorded)
    }

    pub fn env_override(
        &self,
        setting: &str,
        configured: bool,
        query_env: Option<String>,
    ) -> Option<String> {
        let setting = parse_or_null(setting);
        self.0
            .env_override(Some(&setting), configured, query_env.as_deref())
    }
}

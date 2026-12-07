//! The environment pack a replay plays in: shared/data.json's scene index (environment scene -> pack), the
//! Environment setting and `?env=`.

use crate::json::Json;

/// The pack of no scene and of a scene the index does not name.
const DEFAULT_PACK: &str = "weave";
/// The Environment setting's value for the map's own.
const MAP_SETTING: &str = "map";

/// shared/data.json's `scenes`, in its order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scenes(Vec<(String, String)>);

impl Scenes {
    /// An object's string values; anything else is left out.
    pub fn from_json(scenes: &Json) -> Scenes {
        let entries = scenes.as_object().unwrap_or(&[]).iter();
        Scenes(
            entries
                .filter_map(|(scene, pack)| Some((scene.clone(), pack.as_str()?.to_owned())))
                .collect(),
        )
    }

    fn pack(&self, scene: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(s, _)| s == scene)
            .map(|(_, pack)| pack.as_str())
            .filter(|pack| !pack.is_empty())
    }

    pub fn pack_of(&self, scene: Option<&str>) -> &str {
        scene
            .filter(|scene| !scene.is_empty())
            .and_then(|scene| self.pack(scene))
            .unwrap_or(DEFAULT_PACK)
    }

    /// The first scene of a pack.
    pub fn scene_of(&self, pack: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, p)| p == pack)
            .map(|(scene, _)| scene.as_str())
    }

    /// A scene's pack, else the name itself (a pack's).
    fn named(&self, name: &str) -> String {
        self.pack(name).unwrap_or(name).to_owned()
    }

    /// The pack replays play in instead of the map's (None: the map's): the Environment setting (`setting`, "map" for
    /// the map's) when an embedder's configuration set it, else `?env=`, else the setting.
    pub fn env_override(
        &self,
        setting: Option<&Json>,
        configured: bool,
        query_env: Option<&str>,
    ) -> Option<String> {
        let chosen = setting
            .filter(|value| value.truthy() && value.as_str() != Some(MAP_SETTING))
            .map(|value| self.named(&value.to_js_string()));
        if configured {
            return chosen;
        }
        match query_env.filter(|env| !env.is_empty()) {
            Some(env) => Some(self.named(env)),
            None => chosen,
        }
    }
}

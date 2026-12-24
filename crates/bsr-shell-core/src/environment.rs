//! The environment pack a replay plays in: shared/data.json's scene index (environment scene -> pack), the
//! Environment setting and `?env=`.

use crate::json::Json;

/// The pack of no scene and of a scene the index does not name.
const DEFAULT_PACK: &str = "weave";
/// The Environment setting's value for the map's own.
const MAP_SETTING: &str = "map";
/// The Environment setting's value for the one the player played in, as the replay recorded it.
const PLAYER_SETTING: &str = "player";

/// The game's environment scenes and their EnvironmentInfoSO names, as replays record either.
pub const SCENE_NAMES: [(&str, &str); 51] = [
    ("BTSEnvironment", "BTS"),
    ("BigMirrorEnvironment", "Big Mirror"),
    ("BillieEnvironment", "Billie"),
    ("BritneyEnvironment", "Britney Spears"),
    ("ColdplayEnvironment", "Coldplay"),
    ("ColliderEnvironment", "Collider"),
    ("CrabRaveEnvironment", "Crab Rave"),
    ("DaftPunkEnvironment", "Daft Punk"),
    ("DefaultEnvironment", "The First"),
    ("Dragons2Environment", "Dragons 2.0"),
    ("DragonsEnvironment", "Dragons"),
    ("EDMEnvironment", "EDM"),
    ("FitBeatEnvironment", "Fit Beat"),
    ("GagaEnvironment", "Gaga"),
    ("GlassDesertEnvironment", "Glass Desert"),
    ("GreenDayEnvironment", "Green Day"),
    ("GreenDayGrenadeEnvironment", "Green Day Grenade"),
    ("GridEnvironment", "Cube"),
    ("Halloween2026Environment", "Ghastly"),
    ("Halloween2Environment", "Spoooky"),
    ("HalloweenEnvironment", "Spooky"),
    ("HipHopEnvironment", "Hip Hop Mixtape"),
    ("HipHopMixtape2Environment", "Hip Hop Mixtape 2"),
    ("InterscopeEnvironment", "Interscope"),
    ("KDAEnvironment", "KDA"),
    ("KaleidoscopeEnvironment", "Kaleidoscope"),
    ("LatticeEnvironment", "Lattice"),
    ("LinkinPark2Environment", "Linkin Park 2.0"),
    ("LinkinParkEnvironment", "Linkin Park"),
    ("LizzoEnvironment", "Lizzo"),
    ("MetallicaEnvironment", "Metallica"),
    ("Monstercat2Environment", "Monstercat 2.0"),
    ("MonstercatEnvironment", "Monstercat"),
    ("MultiplayerEnvironment", "Multiplayer"),
    ("NiceEnvironment", "Nice"),
    ("OriginsEnvironment", "Origins"),
    ("Panic2Environment", "Panic 2.0"),
    ("PanicEnvironment", "Panic"),
    ("ProdigyEnvironment", "Prodigy"),
    ("PyroEnvironment", "Fall Out Boy"),
    ("QueenEnvironment", "Queen"),
    ("RockMixtapeEnvironment", "Rock Mixtape"),
    ("RocketEnvironment", "Rocket"),
    ("SkrillexEnvironment", "Skrillex"),
    ("TheRollingStonesEnvironment", "The Rolling Stones"),
    ("TheSecondEnvironment", "The Second"),
    ("TheWeekndEnvironment", "The Weeknd"),
    ("TimbalandEnvironment", "Timbaland"),
    ("TriangleEnvironment", "Triangle"),
    ("TutorialEnvironment", "Tutorial"),
    ("WeaveEnvironment", "Weave"),
];

/// Letters and digits, lower case: "Big Mirror" and "BigMirror" alike.
fn folded(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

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

    /// The scene of an environment a replay recorded: BeatLeader's replays hold its scene ("PanicEnvironment") or its
    /// name ("Big Mirror"), TA's the scene. None for one the index has no pack of.
    pub fn recorded_scene(&self, recorded: &str) -> Option<String> {
        let recorded = recorded.trim();
        if recorded.is_empty() {
            return None;
        }
        if self.pack(recorded).is_some() {
            return Some(recorded.to_owned());
        }
        let wanted = folded(recorded);
        let stem = |scene: &str| folded(scene.strip_suffix("Environment").unwrap_or(scene));
        SCENE_NAMES
            .iter()
            .find(|(scene, name)| {
                folded(name) == wanted || stem(scene) == wanted || folded(scene) == wanted
            })
            .map(|(scene, _)| *scene)
            .or_else(|| {
                self.0
                    .iter()
                    .map(|(scene, _)| scene.as_str())
                    .find(|scene| stem(scene) == wanted || folded(scene) == wanted)
            })
            .filter(|scene| self.pack(scene).is_some())
            .map(str::to_owned)
    }

    /// A scene's pack, else the name itself (a pack's).
    fn named(&self, name: &str) -> String {
        self.pack(name).unwrap_or(name).to_owned()
    }

    /// The pack replays play in instead of the map's (None: the map's, or the player's: `recorded_scene`): the
    /// Environment setting (`setting`, "map" for the map's, "player" for the player's) when an embedder's configuration
    /// set it, else `?env=`, else the setting.
    pub fn env_override(
        &self,
        setting: Option<&Json>,
        configured: bool,
        query_env: Option<&str>,
    ) -> Option<String> {
        let chosen = setting
            .filter(|value| {
                value.truthy() && !matches!(value.as_str(), Some(MAP_SETTING | PLAYER_SETTING))
            })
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

use bsr_shell_core::environment::SCENE_NAMES;
use bsr_shell_core::number::js_trim;

const UNNAMED_OPTION: &str = "Map’s environment";
const UNNAMED_TITLE: &str = "The map’s environment, the player’s own, or Classic: a light stage that loads fast.";

/// The Environment setting's "map" option and its row's title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentLabel {
    pub option: String,
    pub title: String,
}

/// A space between a lower case letter and an upper case letter or digit, and before the last capital of a run
/// followed by a lower case letter ("XMLHttp" -> "XML Http"); ASCII only.
fn split_words(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    for (at, &c) in chars.iter().enumerate() {
        if at > 0 {
            let before = chars[at - 1];
            let after_lower = chars.get(at + 1).is_some_and(char::is_ascii_lowercase);
            if (before.is_ascii_lowercase() && (c.is_ascii_uppercase() || c.is_ascii_digit()))
                || (before.is_ascii_uppercase() && c.is_ascii_uppercase() && after_lower)
            {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

/// The game's EnvironmentInfoSO name, else the scene's name without "Environment", its words split.
pub fn environment_name(scene: &str) -> Option<String> {
    if scene.is_empty() {
        return None;
    }
    if let Some((_, name)) = SCENE_NAMES.iter().find(|(known, _)| *known == scene) {
        return Some((*name).to_owned());
    }
    let words = split_words(scene.strip_suffix("Environment").unwrap_or(scene));
    let name = js_trim(&words);
    (!name.is_empty()).then(|| name.to_owned())
}

/// `scene`: the scene loaded for the map (Cinema's override included), None before a map.
pub fn environment_label(scene: Option<&str>) -> EnvironmentLabel {
    match scene.and_then(environment_name) {
        Some(name) => EnvironmentLabel {
            title: format!(
                "The map’s environment ({name}), the player’s own, or Classic: a light stage that loads fast."
            ),
            option: format!("Map: {name}"),
        },
        None => EnvironmentLabel {
            option: UNNAMED_OPTION.to_owned(),
            title: UNNAMED_TITLE.to_owned(),
        },
    }
}

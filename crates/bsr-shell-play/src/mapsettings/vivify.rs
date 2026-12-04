use bsr_shell_core::json::Json;

const VIVIFY_NOTES: &str = "Set by this Vivify map: its own notes, bombs and chains are drawn instead of the game's; the note size and highlights do not apply to them.";
const VIVIFY_TRAILS: &str = "Set by this Vivify map: it draws its own saber trails, at the game's length and width, whatever the trail style, length, width or tip trail.";
const VIVIFY_TRAIL_TYPE: &str =
    "This Vivify map draws its own saber trails: every trail type shows them; None hides all trails.";
const VIVIFY_SABERS: &str = "Set by this Vivify map: its own sabers are drawn at their own size.";
const VIVIFY_OTHER: &str = "Set by this Vivify map.";
const TRAIL_KEYS: [&str; 7] = [
    "trailType",
    "trailLength",
    "gameTrailLength",
    "trailWidth",
    "tipTrail",
    "goodTdColor",
    "badTdColor",
];

/// "notes" stands for every Notes row.
fn vivify_mark(key: &str) -> (&'static str, bool) {
    match key {
        "notes" => (VIVIFY_NOTES, true),
        "trailType" => (VIVIFY_TRAIL_TYPE, false),
        "saberWidth" => (VIVIFY_SABERS, true),
        _ if TRAIL_KEYS.contains(&key) => (VIVIFY_TRAILS, true),
        _ => (VIVIFY_OTHER, true),
    }
}

pub fn vivify_marks(controlled: &Json) -> Vec<(String, &'static str, bool)> {
    let mut marks: Vec<(String, &'static str, bool)> = Vec::new();
    let Some(keys) = controlled.get("settings").and_then(Json::as_array) else {
        return marks;
    };
    for key in keys.iter().filter_map(Json::as_str) {
        let (text, locked) = vivify_mark(key);
        match marks.iter_mut().find(|(k, _, _)| k == key) {
            Some(mark) => (mark.1, mark.2) = (text, locked),
            None => marks.push((key.to_owned(), text, locked)),
        }
    }
    marks
}

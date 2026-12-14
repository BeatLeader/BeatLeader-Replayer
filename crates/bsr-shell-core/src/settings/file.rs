use super::{defaults, Device, Settings};
use crate::json::{self, obj_get, obj_remove, obj_set, Json, Object};

pub const REMOVED: [&str; 14] = [
    "colorScores",
    "environmentEffectsExpertPlus",
    "firefoxSafeCanvas",
    "firefoxFastCanvas",
    "playlistAllDifficulties",
    "showLasers",
    "showTwister",
    "showAudioColumns",
    "showPlatform",
    "showFloor",
    "showLight",
    "showDust",
    "timeInBeats",
    "hitSoundVolume",
];

const REQUIRED: [&str; 2] = ["headsetOpacity", "reducedDebris"];

pub const IMPORT_CORRUPTED: &str = "Error: settings file appears to be corrupted.";
const IMPORT_DONE: &str = "Settings imported successfully!";
/// What the page's import throws for a `null` file.
const IMPORT_NULL: &str = "TypeError: Cannot read properties of null (reading 'hasOwnProperty')";

/// As JS Object.keys: an array's or a string's (UTF-16) indices too.
fn keyed_entries(value: &Json) -> Object {
    match value {
        Json::Obj(object) => object.clone(),
        Json::Arr(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect(),
        Json::Str(text) => text
            .encode_utf16()
            .enumerate()
            .map(|(index, unit)| {
                (
                    index.to_string(),
                    Json::Str(String::from_utf16_lossy(&[unit])),
                )
            })
            .collect(),
        _ => Object::new(),
    }
}

pub(super) fn user_values(stored: Option<&str>, device: Device) -> Object {
    let mut user = defaults(device);
    let Some(Ok(stored)) = stored.map(json::parse) else {
        return user;
    };
    if !stored.truthy() {
        return user;
    }
    let raw = keyed_entries(&stored);
    for (key, value) in &raw {
        obj_set(&mut user, key, value.clone());
    }
    if !obj_get(&user, "randomScoreSource").is_some_and(Json::truthy) {
        if let Some(from_friends) = obj_get(&raw, "randomScoreFromFriends") {
            obj_set(
                &mut user,
                "randomScoreSource",
                Json::str(if from_friends.truthy() {
                    "friends"
                } else {
                    "all"
                }),
            );
        }
    }
    migrate(&mut user, &raw);
    user
}

fn migrate(settings: &mut Object, raw: &Object) {
    if obj_get(raw, "hitSoundChoice").is_none()
        && obj_get(raw, "hitSound").is_some_and(Json::truthy)
    {
        obj_set(settings, "hitSoundChoice", Json::str("custom"));
    }
    if obj_get(settings, "colorScores") == Some(&Json::Bool(false))
        && obj_get(settings, "hitScoreConfig") == Some(&Json::str("master"))
    {
        obj_set(settings, "hitScoreConfig", Json::str("game"));
    }
    for key in REMOVED {
        obj_remove(settings, key);
    }
    if obj_get(settings, "antiAliasing").is_some_and(|value| value.to_js_string() != "0") {
        obj_set(settings, "antiAliasing", Json::str("4"));
    }
    if obj_get(settings, "mirrorQuality") == Some(&Json::str("low")) {
        obj_set(settings, "mirrorQuality", Json::str("medium"));
    }
}

impl Settings {
    pub fn stored_text(&self) -> String {
        Json::Obj(self.user.clone()).stringify()
    }

    pub fn export_text(&self) -> String {
        Json::Obj(self.user.clone()).stringify_pretty()
    }

    pub fn import_text(&mut self, text: &str, device: Device) -> Result<&'static str, String> {
        let raw = match json::parse(text)? {
            Json::Obj(object) => object,
            Json::Null => return Err(IMPORT_NULL.into()),
            _ => Object::new(),
        };
        if REQUIRED.iter().any(|key| obj_get(&raw, key).is_none()) {
            return Err(IMPORT_CORRUPTED.into());
        }
        let mut user = defaults(device);
        for (key, value) in &raw {
            obj_set(&mut user, key, value.clone());
        }
        migrate(&mut user, &raw);
        self.user = user;
        self.compose();
        self.sync();
        Ok(IMPORT_DONE)
    }
}

use std::str::FromStr;

use bsr_shell_core::json::Json;

use crate::hsv::{self, Config};

const LOCAL_PREFIX: &str = "local:";

#[derive(Clone, Debug)]
pub enum Look {
    Game,
    Master(Config),
    Hsv(Config),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinLook {
    Game,
    Master,
    HsvDefault,
    HsvVanilla,
}

impl BuiltinLook {
    pub fn id(self) -> &'static str {
        match self {
            BuiltinLook::Game => "game",
            BuiltinLook::Master => "master",
            BuiltinLook::HsvDefault => "hsv-default",
            BuiltinLook::HsvVanilla => "hsv-vanilla",
        }
    }

    pub fn config(self) -> Option<Config> {
        match self {
            BuiltinLook::Game => None,
            BuiltinLook::Master => Some(hsv::master_config()),
            BuiltinLook::HsvDefault => Some(hsv::hsv_default_config()),
            BuiltinLook::HsvVanilla => Some(hsv::hsv_vanilla_config()),
        }
    }
}

impl FromStr for BuiltinLook {
    type Err = ();

    fn from_str(id: &str) -> Result<BuiltinLook, ()> {
        Ok(match id {
            "game" => BuiltinLook::Game,
            "master" => BuiltinLook::Master,
            "hsv-default" => BuiltinLook::HsvDefault,
            "hsv-vanilla" => BuiltinLook::HsvVanilla,
            _ => return Err(()),
        })
    }
}

pub fn resolve(selected: &str, local: &[Json], over: Option<&Config>) -> Look {
    if let Some(config) = over {
        return Look::Hsv(config.clone());
    }
    let master = || Look::Master(hsv::master_config());
    let from_json = |json: &Json| {
        let loaded = hsv::load_config(json);
        loaded
            .config
            .filter(|_| loaded.usable)
            .map_or_else(master, Look::Hsv)
    };
    if let Some(id) = selected.strip_prefix(LOCAL_PREFIX) {
        let entry = local.iter().find(|entry| {
            entry
                .get("id")
                .is_some_and(|value| value.to_js_string() == id)
        });
        return entry
            .and_then(|entry| entry.get("config"))
            .map_or_else(master, from_json);
    }
    match selected.parse() {
        Ok(BuiltinLook::Game) => Look::Game,
        Ok(BuiltinLook::HsvDefault) => from_json(&hsv::write_config(&hsv::hsv_default_config())),
        Ok(BuiltinLook::HsvVanilla) => from_json(&hsv::write_config(&hsv::hsv_vanilla_config())),
        Ok(BuiltinLook::Master) | Err(()) => master(),
    }
}

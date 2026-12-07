use std::str::FromStr;

use crate::hsv::{self, Config};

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

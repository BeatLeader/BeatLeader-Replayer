use std::path::PathBuf;

use super::registry::user_text;
use crate::platform::game_install::{newest_bsmanager_game, steam_game};

pub(crate) fn find_game_install() -> Option<PathBuf> {
    let from_steam = || {
        let steam = user_text(r"Software\Valve\Steam", "SteamPath").map(PathBuf::from)?;
        steam_game(&steam)
    };
    let from_bsmanager = || {
        let instances = PathBuf::from(std::env::var_os("USERPROFILE")?)
            .join("BSManager")
            .join("BSInstances");
        newest_bsmanager_game(&instances)
    };
    from_steam().or_else(from_bsmanager)
}

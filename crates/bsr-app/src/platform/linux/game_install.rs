use std::path::{Path, PathBuf};

use crate::platform::game_install::{newest_bsmanager_game, steam_game};

/// Native package, Flatpak and Snap, each once.
fn steam_roots(home: &Path) -> Vec<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in [
        home.join(".steam/steam"),
        data.join("Steam"),
        home.join(".local/share/Steam"),
        home.join(".steam/debian-installation"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        home.join("snap/steam/common/.local/share/Steam"),
    ] {
        let real = std::fs::canonicalize(&root).unwrap_or(root);
        if real.is_dir() && !roots.contains(&real) {
            roots.push(real);
        }
    }
    roots
}

/// Beat Saber under Proton in a Steam library, else the newest BSManager install.
pub(crate) fn find_game_install() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let roots = steam_roots(&home);
    for root in &roots {
        if let Some(game) = steam_game(root) {
            println!(
                "{}",
                serde_json::json!({"event": "gameInstall", "via": "steam", "root": root.display().to_string(), "game": game.display().to_string()})
            );
            return Some(game);
        }
    }
    let game = newest_bsmanager_game(&home.join("BSManager").join("BSInstances"));
    println!(
        "{}",
        serde_json::json!({"event": "gameInstall", "via": if game.is_some() { "bsmanager" } else { "none" }, "steamRoots": roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>(), "game": game.as_ref().map(|g| g.display().to_string())})
    );
    game
}

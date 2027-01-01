//! TARF recordings (TournamentAssistant's), read by bsr_format's ta module and played as the page plays them
//! (loader.ts loadTarf): the replay's BSOR, its own colors and HitScoreVisualizer config, then the map: a zip opened or
//! named with it, else its embedded files, else the map by its hash.

use bsr_format::ta::tarf::{self, MapFile};
use bsr_player::Player;
use bsr_shell_core::loading::MapFolder;

use super::map::MapInfo;
use super::{get_or_file, Loader, Song, Want};
use crate::net::{json, Cache, Net};

/// A recording's own colors (its color scheme as the page's JSON), the JSON text of its HitScoreVisualizer config and
/// the player's environment effects preset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recorded {
    pub colors: Option<String>,
    pub hsv: Option<String>,
    pub effects: Option<i32>,
    /// The URL of the saber the player shares.
    pub saber: Option<String>,
}

/// Where a recording came from.
pub(super) enum Origin {
    /// tarfPath or a .tarf link, with its map's zip when named.
    Link(Option<String>),
    /// A file opened or dropped whose bytes are a recording's.
    File,
}

impl Origin {
    /// The page's failures: a link's from its load ("TARF replay: …"), a file's as the load's thrown Error.
    fn failure(&self, message: &str) -> String {
        match self {
            Origin::Link(_) => format!("TARF replay: {message}"),
            Origin::File => format!("Error: {message}"),
        }
    }
}

pub(super) fn is_tarf(bytes: &[u8]) -> bool {
    bytes.starts_with(b"TARF")
}

/// The page's /(^|\/)info\.dat$/i.
fn is_info_dat(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() >= 8
        && b[b.len() - 8..].eq_ignore_ascii_case(b"info.dat")
        && (b.len() == 8 || b[b.len() - 9] == b'/')
}

impl Loader {
    pub(super) fn tarf_reply(
        &mut self,
        player: &mut Player,
        net: &mut Net,
        bytes: &[u8],
        origin: Origin,
    ) {
        self.mark("replay");
        let recording = match tarf::parse(bytes) {
            Ok(recording) if !recording.replay.frames.is_empty() => recording,
            Ok(_) => {
                self.fail(&origin.failure("TARF recording has no complete motion frames"));
                return;
            }
            Err(e) => {
                self.fail(&origin.failure(&e.to_string()));
                return;
            }
        };
        // a zip opened with it is in already
        if !self.map_requested {
            let info = &recording.replay.info;
            player.reset(&info.mode, &info.difficulty);
        }
        let map = match self.replay_whole(player, &recording.bsor()) {
            Ok(map) => map,
            Err(e) => {
                self.fail(&origin.failure(&e));
                return;
            }
        };
        self.recorded = Some(Recorded {
            colors: recording.colors_json(),
            hsv: recording.hsv_json(),
            effects: recording.effects_preset(),
            saber: recording.saber().map(|saber| saber.source()),
        });
        match (origin, &recording.map_files) {
            (Origin::Link(Some(zip)), _) => {
                self.map_requested = true;
                let r = get_or_file(net, &zip, Cache::Immutable);
                self.pending.insert(r, Want::Zip(Vec::new()));
            }
            _ if self.map_requested => self.environment_from_zip(player),
            (origin, Some(files)) => {
                if let Err(e) = self.embedded_map(player, files) {
                    self.fail(&origin.failure(&e));
                }
            }
            (_, None) => self.load_map(
                net,
                &map.hash,
                MapFolder::Unknown,
                &map.mode,
                &map.difficulty,
            ),
        }
    }

    fn embedded_map(&mut self, player: &mut Player, files: &[MapFile]) -> Result<(), String> {
        self.map_requested = true;
        let info = files
            .iter()
            .find(|f| is_info_dat(&f.name))
            .ok_or("embedded TARF map has no Info.dat")?;
        let text = player.map_info(&info.data).map_err(|e| e.0)?;
        let map: MapInfo = json::parse(text.as_bytes()).unwrap_or_default();
        self.set_environment(map.environment);
        for f in files {
            player.map_file(&f.name, &f.data);
        }
        player.map_files_done();
        self.mark("mapFiles");
        let song = map
            .song_filename
            .filter(|name| !name.is_empty())
            .and_then(|name| {
                let name = name.to_lowercase();
                files.iter().find(|f| f.name.to_lowercase() == name)
            });
        self.song = Some(song.map_or(Song::None, |f| Song::Bytes(f.data.clone())));
        self.map_complete = true;
        self.map_done(player);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{is_info_dat, is_tarf};

    #[test]
    fn names_and_bytes() {
        assert!(is_tarf(b"TARF\x01\0\0\0"));
        assert!(!is_tarf(b"i=-D\x01"));
        for (name, info) in [
            ("Info.dat", true),
            ("map/INFO.DAT", true),
            ("xinfo.dat", false),
            ("info.dat.bak", false),
            ("info.da", false),
        ] {
            assert_eq!(is_info_dat(name), info, "{name}");
        }
    }
}

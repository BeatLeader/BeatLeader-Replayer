use bsr_shell_core::query::{self, MapQuery, ReplayQuery};

use crate::load::{PreviewMap, Source};

const HINT_REPLAYS: &str = "A score id, a BeatLeader score link, a replay link (this player or replay.beatleader), a .bsor link or file, or a local map folder";
const HINT_MAPS: &str = "A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash, a zip link, or a local map folder";

pub(super) fn describe(text: &str, maps: bool) -> Result<String, String> {
    if let Some(s) = crate::load::local_source(text) {
        return Ok(match s {
            Source::Link(_) => "A replay file — Enter to open".into(),
            Source::Preview {
                map: PreviewMap::Folder(_),
                ..
            } => "A local map folder — Enter to preview".into(),
            _ => "A map zip — Enter to preview".into(),
        });
    }
    if maps {
        describe_map(text)
    } else {
        describe_replay(text)
    }
}

fn describe_replay(text: &str) -> Result<String, String> {
    match query::parse_replay_query(text) {
        Ok(ReplayQuery::Score { score_id }) => {
            Ok(format!("BeatLeader score {score_id} — Enter to open"))
        }
        Ok(ReplayQuery::Link { .. }) => Ok("A replay file link — Enter to open".into()),
        Ok(ReplayQuery::Playlist { id }) => Ok(format!("BeatLeader playlist {id} — Enter to open")),
        Ok(ReplayQuery::Page { load, .. }) => Ok(match Source::from_query(load) {
            Ok(Source::Preview { .. }) => "A map preview link — Enter to open".into(),
            Ok(Source::PlayerScore { player_id, .. }) => {
                format!("The replay of player {player_id} on this map — Enter to open")
            }
            Ok(Source::MapScore { score_id, .. }) => {
                format!("BeatLeader score {score_id} in the map view — Enter to open")
            }
            _ => "A replay player link (its time, speed and camera kept) — Enter to open".into(),
        }),
        Err(e) => Err(e.into()),
    }
}

fn describe_map(text: &str) -> Result<String, String> {
    match query::parse_map_query(text) {
        Ok(MapQuery::Key { key }) => Ok(format!("BeatSaver map {key} — Enter to preview")),
        Ok(MapQuery::Hash { .. }) => Ok("A map by its hash — Enter to preview".into()),
        Ok(MapQuery::Zip { .. }) => Ok("A map zip link — Enter to preview".into()),
        Ok(MapQuery::Leaderboard { id }) => {
            Ok(format!("BeatLeader leaderboard {id} — Enter to preview"))
        }
        Ok(MapQuery::Page { .. }) => Ok("A map preview link — Enter to open".into()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn open_hint(text: &str, maps: bool, open_error: bool) -> (String, bool) {
    let forms = || (if maps { HINT_MAPS } else { HINT_REPLAYS }).to_owned();
    if text.is_empty() {
        return (forms(), false);
    }
    match describe(text, maps) {
        Ok(d) => (d, false),
        Err(e) if open_error => (e, true),
        Err(_) => (forms(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_the_forms() {
        assert_eq!(
            describe("35116810", false).unwrap(),
            "BeatLeader score 35116810 — Enter to open"
        );
        assert!(describe("3f2a1", true)
            .unwrap()
            .starts_with("BeatSaver map 3f2a1"));
        assert!(describe("not a thing at all", true).is_err());
    }

    #[test]
    fn describes_live_streams_as_the_page() {
        assert_eq!(
            describe("https://replayer.beatleader.com/?live=abc", false).unwrap(),
            "A replay player link (its time, speed and camera kept) — Enter to open"
        );
    }
}

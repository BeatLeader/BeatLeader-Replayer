//! The loading rules' answers as the page's script holds them (crates/bsr-boot-web and bsr-web hand them over).

use std::fmt::Display;

use super::{BeatSaverMap, Leaderboard, MapFolder, MapSources, Score};
use crate::json::{Json, Object};
use crate::query::DifficultySet;
use crate::sources::ReplayLayout;

fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

fn number(n: u64) -> Json {
    Json::Num(n as f64)
}

/// Absent for None (the page reads undefined).
fn push_text(entries: &mut Object, key: &str, value: &Option<String>) {
    if let Some(value) = value {
        entries.push((key.to_owned(), Json::str(value)));
    }
}

/// The map folder as `mapFolderUrl`: absent when unknown, null for none.
fn push_folder(entries: &mut Object, folder: &MapFolder) {
    match folder {
        MapFolder::Unknown => {}
        MapFolder::None => entries.push(("mapFolderUrl".into(), Json::Null)),
        MapFolder::Url(url) => entries.push(("mapFolderUrl".into(), Json::str(url))),
    }
}

/// {failure}
pub fn failure_json(failure: &impl Display) -> Json {
    object(vec![("failure", Json::str(&failure.to_string()))])
}

/// [{characteristic, difficulties: [{difficulty, rank, label}]}]
pub fn sets_json(sets: &[DifficultySet]) -> Json {
    Json::Arr(
        sets.iter()
            .map(|set| {
                let difficulties = set.difficulties.iter().map(|d| {
                    object(vec![
                        ("difficulty", Json::str(&d.difficulty)),
                        ("rank", Json::Num(f64::from(d.rank))),
                        ("label", d.label.as_deref().map_or(Json::Null, Json::str)),
                    ])
                });
                object(vec![
                    ("characteristic", Json::str(&set.characteristic)),
                    ("difficulties", Json::Arr(difficulties.collect())),
                ])
            })
            .collect(),
    )
}

impl ReplayLayout {
    /// {framesAt, framesEnd, customDataAt, framesFrom, tailFrom, lead}
    pub fn page_json(&self) -> Json {
        object(vec![
            ("framesAt", number(self.frames_at)),
            ("framesEnd", number(self.frames_end)),
            (
                "customDataAt",
                self.custom_data_at.map_or(Json::Null, number),
            ),
            ("framesFrom", number(self.frames_from())),
            ("tailFrom", number(self.tail_from())),
            ("lead", number(self.tail_lead())),
        ])
    }
}

impl Score {
    /// {id, mode, difficulty, hash, mapHash, mapFolderUrl?, replay, layout, duration}
    pub fn page_json(&self) -> Json {
        let mut entries: Object = vec![
            (
                "id".into(),
                self.id.as_deref().map_or(Json::Null, Json::str),
            ),
            ("mode".into(), Json::str(&self.mode)),
            ("difficulty".into(), Json::str(&self.difficulty)),
            ("hash".into(), Json::str(&self.hash)),
            ("mapHash".into(), Json::str(&self.map_hash())),
        ];
        push_folder(&mut entries, &self.map_folder);
        entries.push(("replay".into(), Json::str(&self.replay)));
        entries.push((
            "layout".into(),
            self.layout
                .as_ref()
                .map_or(Json::Null, ReplayLayout::page_json),
        ));
        entries.push(("duration".into(), Json::Num(self.duration)));
        Json::Obj(entries)
    }
}

impl Leaderboard {
    /// {hash, mapFolderUrl?, song?, mapper?, difficulty: {difficulty?, mode?} | null, sets: [...] | null}
    pub fn page_json(&self) -> Json {
        let mut entries: Object = vec![("hash".into(), Json::str(&self.hash))];
        push_folder(&mut entries, &self.map_folder);
        push_text(&mut entries, "song", &self.song);
        push_text(&mut entries, "mapper", &self.mapper);
        let difficulty = self.difficulty.as_ref().map_or(Json::Null, |d| {
            let mut entries = Object::new();
            push_text(&mut entries, "difficulty", &d.difficulty);
            push_text(&mut entries, "mode", &d.mode);
            Json::Obj(entries)
        });
        entries.push(("difficulty".into(), difficulty));
        entries.push((
            "sets".into(),
            self.sets.as_deref().map_or(Json::Null, sets_json),
        ));
        Json::Obj(entries)
    }
}

impl BeatSaverMap {
    /// {hash, sets, song?, mapper?}
    pub fn page_json(&self) -> Json {
        let mut entries: Object = vec![
            ("hash".into(), Json::str(&self.hash)),
            ("sets".into(), sets_json(&self.sets)),
        ];
        push_text(&mut entries, "song", &self.song);
        push_text(&mut entries, "mapper", &self.mapper);
        Json::Obj(entries)
    }
}

impl MapSources {
    /// {key, coverZips} or {zip, coverZips}
    pub fn page_json(&self) -> Json {
        let covers = Json::Arr(self.cover_zips().iter().map(|z| Json::str(z)).collect());
        match self {
            MapSources::Mirror { key } => {
                object(vec![("key", Json::str(key)), ("coverZips", covers)])
            }
            MapSources::SongsCdn { zip } => {
                object(vec![("zip", Json::str(zip)), ("coverZips", covers)])
            }
        }
    }
}

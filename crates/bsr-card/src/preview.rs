use serde::Deserialize;

use crate::fonts::{Family, FontSet};
use crate::home::HomeCard;
use crate::live::LiveCard;
use crate::map::MapCard;
use crate::playlist::PlaylistCard;
use crate::replay::ReplayCard;

/// A link preview card: a score's replay, a map, a playlist, a live stream or the player itself.
pub enum Preview {
    Replay(ReplayCard),
    Map(MapCard),
    Playlist(PlaylistCard),
    Live(LiveCard),
    Home(HomeCard),
}

#[derive(Debug)]
pub enum PreviewError {
    UnknownKind(String),
    Json(serde_json::Error),
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PreviewError::UnknownKind(kind) => write!(f, "{kind} is not a kind of card"),
            PreviewError::Json(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for PreviewError {}

impl Preview {
    /// `replay`: `api.beatleader.com/score/<id>`'s answer; `map`, `playlist`, `live`, `home`: their card's fields.
    pub fn from_json(kind: &str, json: &str) -> Result<Preview, PreviewError> {
        let parsed = match kind {
            "replay" => ReplayCard::from_score_json(json).map(Preview::Replay),
            "map" => serde_json::from_str(json).map(Preview::Map),
            "playlist" => serde_json::from_str(json).map(Preview::Playlist),
            "live" => serde_json::from_str(json).map(Preview::Live),
            "home" => serde_json::from_str(json).map(Preview::Home),
            other => return Err(PreviewError::UnknownKind(other.to_owned())),
        };
        parsed.map_err(PreviewError::Json)
    }

    /// The pictures to fetch, each once, in the order `Images::new` takes their bytes.
    pub fn image_urls(&self) -> Vec<String> {
        let urls = match self {
            Preview::Replay(card) => card.image_urls(),
            Preview::Map(card) => card.image_urls(),
            Preview::Playlist(card) => card.image_urls(),
            Preview::Live(card) => card.image_urls(),
            Preview::Home(card) => card.image_urls(),
        };
        let mut unique: Vec<String> = Vec::new();
        for url in urls {
            if !url.is_empty() && !unique.iter().any(|known| known == url) {
                unique.push(url.to_owned());
            }
        }
        unique
    }

    /// Every text the card draws with its family.
    fn texts(&self) -> Vec<(String, Family)> {
        match self {
            Preview::Replay(card) => card.texts(),
            Preview::Map(card) => card.texts(),
            Preview::Playlist(card) => card.texts(),
            Preview::Live(card) => card.texts(),
            Preview::Home(card) => card.texts(),
        }
    }

    /// The font files to add before drawing (ask again after adding them, see `FontSet::missing`).
    pub fn missing_fonts(&self, fonts: &FontSet) -> Vec<&'static str> {
        let texts = self.texts();
        fonts.missing(texts.iter().map(|(text, family)| (text.as_str(), *family)))
    }
}

/// The pictures' bytes by URL; a missing one is drawn without.
pub struct Images<'a> {
    entries: Vec<(String, &'a [u8])>,
}

impl<'a> Images<'a> {
    /// `bytes` in the order of `Preview::image_urls`, `None` for those that couldn't be fetched.
    pub fn new(urls: Vec<String>, bytes: Vec<Option<&'a [u8]>>) -> Images<'a> {
        Images {
            entries: urls
                .into_iter()
                .zip(bytes)
                .filter_map(|(url, bytes)| Some((url, bytes?)))
                .collect(),
        }
    }

    pub(crate) fn get(&self, url: Option<&str>) -> Option<&'a [u8]> {
        let url = url?;
        self.entries
            .iter()
            .find(|(known, _)| known == url)
            .map(|(_, bytes)| *bytes)
    }
}

/// A JSON null as the field's default.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

//! The page's title and description and the media session's album and artist.

use super::tables::difficulty;

/// "Expert+", with a characteristic other than Standard after it.
pub fn difficulty_text(difficulty_name: Option<&str>, mode: Option<&str>) -> String {
    let name = difficulty_name
        .filter(|name| !name.is_empty())
        .map_or_else(String::new, |name| {
            difficulty(name).map_or_else(|| name.to_owned(), |known| known.0.to_owned())
        });
    match mode {
        Some(mode) if !name.is_empty() && !mode.is_empty() && mode != "Standard" => {
            format!("{name} {mode}")
        }
        _ => name,
    }
}

/// The song as the cards and the title name it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub name: String,
    pub sub_name: String,
    pub author: String,
    pub mapper: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageTitle {
    pub title: String,
    pub description: String,
    /// The media session's album and artist.
    pub album: String,
    pub artist: String,
}

/// For a song with a name.
pub fn page_title(
    song: &Song,
    player_name: &str,
    difficulty_name: Option<&str>,
    mode: Option<&str>,
    preview: bool,
) -> PageTitle {
    let difficulty = difficulty_text(difficulty_name, mode);
    let by = if song.author.is_empty() {
        String::new()
    } else {
        format!(" by {}", song.author)
    };
    let difficulty_part = if difficulty.is_empty() {
        String::new()
    } else {
        format!(", {difficulty}")
    };
    let mapped = if song.mapper.is_empty() {
        String::new()
    } else {
        format!(", mapped by {}", song.mapper)
    };
    let joined = |parts: &[&str], separator: &str| {
        parts
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(separator)
    };
    if preview {
        return PageTitle {
            title: joined(&["Map preview", &song.name, &difficulty, &song.mapper], " | "),
            description: format!(
                "Map preview of {}{by}{difficulty_part}{mapped}: every note cut on its beat in Beat Saber's environment, in the browser.",
                song.name
            ),
            album: joined(&["Map preview", &difficulty, &song.mapper], " · "),
            artist: if song.author.is_empty() {
                song.sub_name.clone()
            } else {
                song.author.clone()
            },
        };
    }
    PageTitle {
        title: format!("Replay | {player_name} | {}", song.name),
        description: format!(
            "{} Beat Saber replay of {}{by}{difficulty_part}{mapped}.",
            if player_name.is_empty() {
                "A".to_owned()
            } else {
                format!("{player_name}'s")
            },
            song.name
        ),
        album: player_name.to_owned(),
        artist: song.sub_name.clone(),
    }
}

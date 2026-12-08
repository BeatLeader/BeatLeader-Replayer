use serde::Deserialize;

pub const ASSETS_CDN: &str = "https://cdn.assets.beatleader.com";

const DEFAULT_LEFT_COLOR: Rgb = Rgb(250, 20, 255);
const DEFAULT_RIGHT_COLOR: Rgb = Rgb(128, 0, 255);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    fn parse_hex(text: &str) -> Option<Rgb> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 && hex.len() != 8 {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        Some(Rgb(channel(0)?, channel(2)?, channel(4)?))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub player_name: String,
    pub song_name: String,
    pub accuracy: f64,
    pub rank: u32,
    pub pp: f64,
    pub difficulty: Difficulty,
    pub stars: Option<f64>,
    pub characteristic: String,
    pub badges: Vec<String>,
    pub context: Option<&'static str>,
    pub cover_url: Option<String>,
    pub avatar_url: Option<String>,
    pub effect: Option<AvatarEffect>,
    pub left_color: Rgb,
    pub right_color: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Difficulty {
    pub label: String,
    pub color: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AvatarEffect {
    pub url: String,
    pub hue_degrees: f32,
    pub saturation: f32,
}

impl Card {
    /// From the answer of `api.beatleader.com/score/<id>`.
    pub fn from_score_json(json: &str) -> serde_json::Result<Card> {
        Ok(Card::from_score(serde_json::from_str(json)?))
    }

    fn from_score(score: ScoreAnswer) -> Card {
        let mut stats = Stats {
            accuracy: score.accuracy,
            rank: score.rank,
            pp: score.pp,
            modifiers: score.modifiers.unwrap_or_default(),
        };
        let context = best_context(&score.context_extensions, stats.rank).map(|extension| {
            stats = Stats {
                accuracy: extension.accuracy,
                rank: extension.rank,
                pp: extension.pp,
                modifiers: extension.modifiers.clone().unwrap_or_default(),
            };
            context_name(extension.context)
        });

        let mut badges = Vec::new();
        if score.full_combo {
            badges.push("FC".to_owned());
        }
        badges.extend(
            stats
                .modifiers
                .split(',')
                .map(str::trim)
                .filter(|modifier| !modifier.is_empty())
                .map(str::to_owned),
        );

        let settings = score.player.profile_settings.unwrap_or_default();
        let saber_color = |color: &Option<String>, default| {
            color.as_deref().and_then(Rgb::parse_hex).unwrap_or(default)
        };
        let effect = settings
            .effect_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(|name| AvatarEffect {
                url: format!("{ASSETS_CDN}/{name}_Effect.png"),
                hue_degrees: settings.hue.unwrap_or(0.0),
                saturation: settings.saturation.unwrap_or(1.0),
            });

        Card {
            player_name: score.player.name,
            song_name: score.song.name,
            accuracy: stats.accuracy,
            rank: stats.rank,
            pp: stats.pp,
            difficulty: difficulty(&score.difficulty.difficulty_name),
            stars: score
                .difficulty
                .status
                .shows_stars()
                .then_some(score.difficulty.stars)
                .flatten(),
            characteristic: score.difficulty.mode_name,
            badges,
            context: context.flatten(),
            cover_url: score.song.cover.filter(|url| !url.is_empty()),
            avatar_url: score.player.avatar.filter(|url| !url.is_empty()),
            effect,
            left_color: saber_color(&settings.left_saber_color, DEFAULT_LEFT_COLOR),
            right_color: saber_color(&settings.right_saber_color, DEFAULT_RIGHT_COLOR),
        }
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        [
            self.player_name.as_str(),
            self.song_name.as_str(),
            self.difficulty.label.as_str(),
        ]
        .into_iter()
        .chain(self.badges.iter().map(String::as_str))
        .chain(self.context)
    }
}

struct Stats {
    accuracy: f64,
    rank: u32,
    pp: f64,
    modifiers: String,
}

/// BeatLeader's preview: the context with the best rank, when it beats the general one.
fn best_context(extensions: &[ContextExtension], rank: u32) -> Option<&ContextExtension> {
    let best = extensions
        .iter()
        .filter(|extension| {
            extension.context != CONTEXT_SPEEDRUN && extension.context != CONTEXT_FUNNY
        })
        .min_by_key(|extension| extension.rank)?;
    (best.rank != 0 && (best.rank < rank || rank == 0)).then_some(best)
}

const CONTEXT_SPEEDRUN: u32 = 1 << 6;
const CONTEXT_FUNNY: u32 = 1 << 8;

fn context_name(context: u32) -> Option<&'static str> {
    Some(match context {
        0x4 => "No Mods",
        0x8 => "No Pause",
        0x10 => "Golf",
        0x20 => "SCPM",
        0x40 => "Speedrun",
        0x80 => "Speedrun Backup",
        0x100 => "Funny",
        0x200 => "Backup",
        0x400 => "Left Leader",
        0x800 => "DNC",
        0x1000 => "SS",
        0x2000 => "FS",
        0x4000 => "SF",
        _ => return None,
    })
}

fn difficulty(name: &str) -> Difficulty {
    let (label, color) = match name {
        "Easy" => ("Easy", Rgb(0, 159, 72)),
        "Normal" => ("Normal", Rgb(28, 156, 255)),
        "Hard" => ("Hard", Rgb(255, 99, 71)),
        "Expert" => ("Expert", Rgb(227, 54, 172)),
        "ExpertPlus" => ("Expert+", Rgb(143, 72, 219)),
        other => (other, Rgb(255, 255, 255)),
    };
    Difficulty {
        label: label.to_owned(),
        color,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScoreAnswer {
    #[serde(default)]
    accuracy: f64,
    #[serde(default)]
    rank: u32,
    #[serde(default)]
    pp: f64,
    #[serde(default)]
    modifiers: Option<String>,
    #[serde(default)]
    full_combo: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    context_extensions: Vec<ContextExtension>,
    difficulty: DifficultyAnswer,
    song: SongAnswer,
    player: PlayerAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContextExtension {
    context: u32,
    #[serde(default)]
    rank: u32,
    #[serde(default)]
    accuracy: f64,
    #[serde(default)]
    pp: f64,
    #[serde(default)]
    modifiers: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DifficultyAnswer {
    difficulty_name: String,
    mode_name: String,
    #[serde(default)]
    status: DifficultyStatus,
    #[serde(default)]
    stars: Option<f64>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(from = "u32")]
struct DifficultyStatus(u32);

impl From<u32> for DifficultyStatus {
    fn from(value: u32) -> Self {
        DifficultyStatus(value)
    }
}

impl DifficultyStatus {
    /// Nominated, qualified and ranked.
    fn shows_stars(self) -> bool {
        matches!(self.0, 1..=3)
    }
}

#[derive(Deserialize)]
struct SongAnswer {
    name: String,
    #[serde(default)]
    cover: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayerAnswer {
    name: String,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    profile_settings: Option<ProfileSettings>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ProfileSettings {
    #[serde(default)]
    effect_name: Option<String>,
    #[serde(default)]
    hue: Option<f32>,
    #[serde(default)]
    saturation: Option<f32>,
    #[serde(default)]
    left_saber_color: Option<String>,
    #[serde(default)]
    right_saber_color: Option<String>,
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(extensions: &str, rank: u32) -> String {
        format!(
            r##"{{"accuracy":0.9043,"rank":{rank},"pp":447.61,"modifiers":"SS","fullCombo":false,
            "contextExtensions":{extensions},
            "difficulty":{{"difficultyName":"ExpertPlus","modeName":"Standard","status":3,"stars":13.31}},
            "song":{{"name":"INTERDIXION","cover":"https://cdn.beatsaver.com/b2.jpg"}},
            "player":{{"name":"Douxon","avatar":"https://cdn.assets.beatleader.com/a.png",
            "profileSettings":{{"effectName":"TheMoon_Tier1","hue":30,"saturation":0.5,
            "leftSaberColor":"#0084ff","rightSaberColor":null}}}}}}"##
        )
    }

    #[test]
    fn better_context_replaces_the_general_stats() {
        let card = Card::from_score_json(&answer(
            r#"[{"context":4096,"rank":30,"accuracy":0.9,"pp":447.61,"modifiers":"SS"},
                {"context":64,"rank":1,"accuracy":0.5,"pp":1,"modifiers":""}]"#,
            126,
        ))
        .unwrap();
        assert_eq!(card.rank, 30);
        assert_eq!(card.context, Some("SS"));
        assert_eq!(card.badges, ["SS"]);
        assert_eq!(card.difficulty.label, "Expert+");
        assert_eq!(card.stars, Some(13.31));
        assert_eq!(card.left_color, Rgb(0, 0x84, 0xff));
        assert_eq!(card.right_color, DEFAULT_RIGHT_COLOR);
        let effect = card.effect.unwrap();
        assert_eq!(
            effect.url,
            "https://cdn.assets.beatleader.com/TheMoon_Tier1_Effect.png"
        );
        assert_eq!((effect.hue_degrees, effect.saturation), (30.0, 0.5));
    }

    #[test]
    fn equal_context_rank_keeps_general() {
        let card = Card::from_score_json(&answer(
            r#"[{"context":8,"rank":1,"accuracy":0.958,"pp":734.04,"modifiers":"SF"}]"#,
            1,
        ))
        .unwrap();
        assert_eq!(card.context, None);
        assert_eq!(card.rank, 1);
    }

    #[test]
    fn null_lists_and_unranked() {
        let json = answer("null", 8)
            .replace(r#""status":3"#, r#""status":0"#)
            .replace(r#""pp":447.61"#, r#""pp":0"#);
        let card = Card::from_score_json(&json).unwrap();
        assert_eq!(card.stars, None);
        assert_eq!(card.context, None);
    }
}

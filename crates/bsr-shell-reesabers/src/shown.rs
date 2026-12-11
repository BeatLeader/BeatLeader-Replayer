use bsr_shell_core::json::Json;

use crate::link::{Link, Source};
use crate::setup::Setup;
use crate::status::{no_player_setup, NO_PLAYER};

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerSetup {
    Loading,
    Setup(Setup),
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Link,
    Player,
    Mine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown<'a> {
    Wait,
    Nothing,
    Setup(&'a Setup, Origin),
}

pub fn source_of(link: Option<&Link>, setting: Option<&Json>) -> Source {
    if let Some(Link::Source { source, .. }) = link {
        return *source;
    }
    setting
        .and_then(Json::as_str)
        .and_then(|text| text.parse().ok())
        .unwrap_or(Source::Player)
}

/// The Show control: the source it shows chosen, and why Player's is off. The setting keeps Player's meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowControl {
    pub source: Source,
    pub player_off: Option<String>,
}

/// `source`: [`source_of`]'s; `player`: the replay player's name and setup (none: no BeatLeader replay).
pub fn show_control(
    source: Source,
    game_view: bool,
    player: Option<(&str, &PlayerSetup)>,
) -> ShowControl {
    let player_off = match player {
        _ if game_view => None,
        None => Some(NO_PLAYER.to_owned()),
        Some((name, PlayerSetup::Missing)) => Some(no_player_setup(name)),
        Some(_) => None,
    };
    let source = match source {
        Source::Player if player_off.is_some() => Source::Mine,
        source => source,
    };
    ShowControl { source, player_off }
}

pub fn effective<'a>(
    link: Option<&'a Link>,
    game_view: bool,
    source: Source,
    player: Option<&'a PlayerSetup>,
    mine: &'a Setup,
) -> Shown<'a> {
    match link {
        Some(Link::Setup { setup, .. }) => return Shown::Setup(setup, Origin::Link),
        Some(Link::Pending { .. }) => return Shown::Wait,
        _ => {}
    }
    if game_view || source == Source::None {
        return Shown::Nothing;
    }
    if source == Source::Player {
        match player {
            Some(PlayerSetup::Loading) => return Shown::Wait,
            Some(PlayerSetup::Setup(setup)) => return Shown::Setup(setup, Origin::Player),
            _ => {}
        }
    }
    if mine.draws_nothing() {
        Shown::Nothing
    } else {
        Shown::Setup(mine, Origin::Mine)
    }
}

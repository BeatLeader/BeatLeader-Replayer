//! The live view's timeline at one delay: every phase (a map, the menu between two) plays from its first frame once
//! the one before reached its last; the next one is staged beside it. The caller loads and moves the clock.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_max, js_min, js_parse_float};

use crate::view::{CardKind, END_LINGER_MS};

/// s behind the newest frame without ?liveDelay=.
pub const DEFAULT_DELAY: f64 = 2.0;
const MIN_DELAY: f64 = 0.5;
const MAX_DELAY: f64 = 30.0;
/// s of frames a menu needs before it can be set up.
pub const MENU_READY: f64 = 0.35;
/// s of frames a staged next map (or one after another phase) needs before it can be set up.
pub const STAGE_READY: f64 = 0.3;
/// The received events go into the session when the song time is this near the earliest of them (s).
pub const APPLY_LEAD: f64 = 0.35;
/// s: a seek within this of the delay behind the edge follows it.
pub const FOLLOW_SLACK: f64 = 0.75;
/// s: a phase within this of its last frame has ended (the live clock holds there).
pub const END_SLACK: f64 = 0.3;
/// s: a finished recording's end is reached this near its last frame.
pub const END_REACHED: f64 = 0.02;
/// ms a join between maps waits for the announced map's environment before the menu loads without it.
pub const JOIN_ENV_WAIT_MS: f64 = 1500.0;
/// ms after its turn a staged next phase not made loads unstaged instead.
pub const STAGE_GIVE_UP_MS: f64 = 6000.0;

/// ?liveDelay=: s behind the newest frame, 0.5 to 30.
pub fn live_delay(param: Option<&str>) -> f64 {
    let delay = param.map_or(f64::NAN, js_parse_float);
    let delay = if delay.is_nan() || delay == 0.0 {
        DEFAULT_DELAY
    } else {
        delay
    };
    js_min(MAX_DELAY, js_max(MIN_DELAY, delay))
}

/// A load plays recording `summary`: its id, and the mirror's generation (ids start over after a server restart).
pub fn is_current(
    recording_id: &Json,
    generation: u32,
    summary: Option<&Json>,
    mirror_generation: u32,
) -> bool {
    summary
        .filter(|summary| summary.truthy())
        .is_some_and(|summary| {
            summary.get("id").unwrap_or(&Json::Null) == recording_id
                && generation == mirror_generation
        })
}

/// The channel's recording is a newer one than the load's (`current`: the load plays it), not finished.
pub fn newer(recording: Option<&Json>, current: bool) -> bool {
    recording
        .filter(|recording| recording.truthy())
        .is_some_and(|recording| !recording.get("finished").is_some_and(Json::truthy) && !current)
}

/// The menu's scene: the announced next map's (its prefetch read it), else the last map's.
pub fn menu_scene(next_scene: Option<&str>, last_scene: Option<&str>) -> String {
    next_scene
        .filter(|scene| !scene.is_empty())
        .or(last_scene.filter(|scene| !scene.is_empty()))
        .unwrap_or("DefaultEnvironment")
        .to_owned()
}

/// The menu movement after map `recording_id` came (the map ended): the intermission is that recording's, has
/// movement, and no recording started since.
pub fn menu_after(
    inter_rec: Option<&Json>,
    recording_id: &Json,
    messages: usize,
    over: bool,
) -> bool {
    inter_rec == Some(recording_id) && messages > 0 && !over
}

/// The pack a recording's map plays in when known before its load: the announced map's (`announced`: its prefetch's
/// pack when made for this recording), a restart's (`same_map`: the map that plays): the one loaded.
pub fn pack_of_recording(
    announced: Option<&str>,
    same_map: bool,
    loaded: Option<&str>,
) -> Option<String> {
    announced
        .filter(|pack| !pack.is_empty())
        .or(loaded.filter(|_| same_map))
        .map(str::to_owned)
}

/// A phase's frames: the first and the newest (the first is there once the newest is).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frames {
    pub first: Option<f64>,
    pub last: Option<f64>,
}

/// s of frames a map load needs to start: from its first frame a few are enough (the rest is there or on its way);
/// joined live, `delay`.
pub fn map_ready(staged: bool, from_first: bool, delay: f64) -> f64 {
    if staged || from_first {
        STAGE_READY
    } else {
        delay
    }
}

/// A map load's feed can start: its info, and `ready` s of frames (or the recording ended).
pub fn feed_ready(info: bool, frames: Frames, ready: f64, ended: bool) -> bool {
    match (info, frames.first, frames.last) {
        (true, Some(first), Some(last)) => last - first >= ready || ended,
        _ => false,
    }
}

/// A menu load can start.
pub fn menu_ready(frames: Frames) -> bool {
    frames
        .last
        .is_some_and(|last| last - frames.first.unwrap_or(0.0) >= MENU_READY)
}

/// Where a phase starts: after another phase its first frame (the view stays `delay` behind the stream); joined
/// live, `delay` behind its newest (a recording that ended shorter than that: its first).
pub fn start_at(frames: Option<Frames>, from_first: bool, feed_ended: bool, delay: f64) -> f64 {
    let Some(last) = frames.and_then(|frames| frames.last) else {
        return 0.0;
    };
    let first = frames.and_then(|frames| frames.first).unwrap_or(0.0);
    if from_first || (feed_ended && last - first < delay) {
        return first;
    }
    js_max(first, last - delay)
}

/// A seek on a live load: not past `delay` behind its newest frame; once its recording ended, its end.
pub fn clamp_seek(song_time: f64, frames: Option<Frames>, feed_ended: bool, delay: f64) -> f64 {
    match frames.and_then(|frames| frames.last) {
        Some(last) => js_min(song_time, if feed_ended { last } else { last - delay }),
        None => song_time,
    }
}

/// After a seek to `t`: whether the view follows the stream, and whether a finished map plays again.
pub fn seeked(
    song_time: f64,
    frames: Option<Frames>,
    delay: f64,
    finished: bool,
) -> Option<(bool, bool)> {
    let last = frames?.last?;
    Some((
        song_time >= last - delay - FOLLOW_SLACK,
        finished && song_time < last,
    ))
}

/// The map that plays reached its finished recording's end at song time `t`.
pub fn end_reached(
    song_time: f64,
    frames: Option<Frames>,
    feed_ended: bool,
    finished: bool,
) -> bool {
    let edge = frames.and_then(|frames| frames.last);
    feed_ended && edge.is_some_and(|edge| song_time >= edge - END_REACHED) && !finished
}

/// A staged phase still not made this long after its turn is dropped and loads unstaged.
pub fn gave_up(now: f64, due_since: f64) -> bool {
    now - due_since > STAGE_GIVE_UP_MS
}

/// The load that plays (or the staged one), as the timeline reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Phase {
    pub menu: bool,
    pub started: bool,
    pub finished: bool,
    pub session: bool,
    /// A map's recording ended (its feed has all of it).
    pub feed_ended: bool,
    /// The newest frame (and the first).
    pub frames: Frames,
}

/// The phase that plays reached its end (following): a map finished; the menu at its last frame, no more to come (a
/// recording started since: `over`).
pub fn phase_ended(phase: Option<Phase>, following: bool, over: bool, song_time: f64) -> bool {
    let Some(phase) = phase.filter(|phase| following && phase.started) else {
        return false;
    };
    if !phase.menu {
        return phase.finished;
    }
    over && phase
        .frames
        .last
        .is_some_and(|last| song_time >= last - END_SLACK)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    /// The intermission's menu, from its first frame.
    Menu,
    /// The newer recording, from its first frame.
    Map,
    Card(CardKind),
}

/// The phase after the one that plays when nothing is staged: the intermission's menu, else a newer recording, else
/// wait (held at the end); an offline channel's card once the end's word lingered.
pub fn next_phase(
    playing_menu: bool,
    menu_after: bool,
    newer: bool,
    offline: bool,
    since_end: f64,
) -> Next {
    if playing_menu {
        return if newer { Next::Map } else { Next::Wait };
    }
    if menu_after && !newer {
        Next::Menu
    } else if newer {
        Next::Map
    } else if offline && since_end > END_LINGER_MS {
        Next::Card(CardKind::Offline)
    } else {
        Next::Wait
    }
}

/// What `plan` reads: the view, the phase that plays and the staged one, the newer recording, the packs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanInput {
    pub following: bool,
    pub channel: bool,
    /// ?swap=0: every next phase loads at its turn.
    pub no_swap: bool,
    /// The phase that plays, once its session is there.
    pub playing: Option<Phase>,
    /// The staged load: a menu with its scene's pack, a map with whether it is the newer recording.
    pub staged: Option<Staged>,
    /// The channel's recording when it is another than the one that plays, not finished.
    pub newer: bool,
    /// That recording was dropped from the stage (another environment): it loads at its turn.
    pub newer_unstaged: bool,
    /// The pack its map plays in, when known before its load.
    pub newer_pack: Option<String>,
    /// The menu movement after the playing map came.
    pub menu_after: bool,
    /// The pack the menu would play in (the announced next map's scene, else the last).
    pub menu_pack: Option<String>,
    pub loaded_pack: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Staged {
    Menu { pack: Option<String> },
    Map { newer: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Nothing,
    StageMap,
    StageMenu,
    DropStaged,
}

fn stage_map(input: &PlanInput) -> Plan {
    if matches!(input.staged, Some(Staged::Map { newer: true })) {
        return Plan::Nothing;
    }
    let fits = input.newer_pack.is_none() || input.newer_pack == input.loaded_pack;
    if fits && !input.newer_unstaged {
        Plan::StageMap
    } else {
        Plan::Nothing
    }
}

/// Stages the next phase beside the one that plays, while following: the intermission's menu once its movement comes,
/// a newer recording once it started, each only in the environment loaded (else it loads at its turn).
pub fn plan(input: &PlanInput) -> Plan {
    if !input.following || !input.channel || input.no_swap {
        return Plan::Nothing;
    }
    let Some(playing) = input.playing.filter(|phase| phase.session) else {
        return Plan::Nothing;
    };
    if playing.menu {
        return if input.newer {
            stage_map(input)
        } else {
            Plan::Nothing
        };
    }
    if input.newer {
        return stage_map(input);
    }
    match &input.staged {
        Some(Staged::Menu { pack }) if *pack != input.menu_pack => Plan::DropStaged,
        None if input.menu_after && input.menu_pack == input.loaded_pack => Plan::StageMenu,
        _ => Plan::Nothing,
    }
}

/// What `showActivity` reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityInput {
    pub activity: Option<String>,
    /// The channel's recording, not finished.
    pub recording_open: bool,
    /// The load that plays is that recording's.
    pub recording_plays: bool,
    /// The channel's recording finished and it is the one that plays.
    pub recording_ended: bool,
    /// Any load (a live one or not).
    pub loaded: bool,
    pub playing: Option<Phase>,
    pub joined: bool,
    pub following: bool,
    /// The announced next map's scene is still being read (and no join waits for it yet).
    pub scene_coming: bool,
    /// No such BeatLeader player (the profile said, the name is the id).
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityAction {
    Nothing,
    Plan,
    Render,
    /// The recording from `delay` behind its newest frame.
    LoadMap,
    /// The feed that plays finishes (its recording ended), then plan.
    FinishThenPlan,
    /// A join between maps waits for the next map's environment, then the menu loads.
    WaitForScene,
    /// The menu from `delay` behind its newest frame.
    LoadMenu,
    Card(CardKind),
}

/// The channel's activity in the view: the card hidden first, then the action. A map playing on is not interrupted:
/// its end takes the view on.
pub fn show_activity(input: &ActivityInput) -> (bool, ActivityAction) {
    use ActivityAction as A;
    let activity = input.activity.as_deref();
    let playing = input.playing.is_some_and(|phase| {
        !phase.finished && (phase.menu || !(phase.feed_ended && !phase.session))
    });
    let map = input.playing.filter(|phase| !phase.menu);
    if activity == Some("map") && input.recording_open {
        if input.recording_plays {
            return (true, A::Nothing);
        }
        if playing && !input.joined {
            return (false, A::Plan);
        }
        if playing && !input.following {
            return (false, A::Render);
        }
        return (true, A::LoadMap);
    }
    if map.is_some_and(|map| !map.finished) && (input.following || input.joined) {
        let finish = map.is_some_and(|map| !map.feed_ended) && input.recording_ended;
        return (false, if finish { A::FinishThenPlan } else { A::Plan });
    }
    match activity {
        Some("menu") => {
            let menu_plays = input.playing.is_some_and(|phase| phase.menu);
            (
                true,
                if menu_plays {
                    A::Nothing
                } else if !input.loaded && input.scene_coming {
                    A::WaitForScene
                } else if !input.loaded {
                    A::LoadMenu
                } else {
                    A::Plan
                },
            )
        }
        Some("offline") if map.is_some_and(|map| !map.finished) => (false, A::Nothing),
        Some("offline") => (
            false,
            A::Card(if input.missing {
                CardKind::Missing
            } else {
                CardKind::Offline
            }),
        ),
        _ => (false, A::Nothing),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoLive {
    /// The newer recording, `delay` behind its newest frame.
    LoadMap,
    /// The menu, `delay` behind its newest frame.
    LoadMenu,
    /// Back to `delay` behind the newest frame (clamp_seek of infinity): unfinished, resumed unless held, then plan.
    Seek,
    Nothing,
}

/// Back to the stream's edge (the pill, play on a finished map). `newer`: the channel plays a map whose recording is
/// not the load's.
pub fn go_live(activity: Option<&str>, newer: bool, playing: Option<Phase>) -> GoLive {
    if activity == Some("map") && newer {
        return GoLive::LoadMap;
    }
    let menu_plays = playing.is_some_and(|phase| phase.menu);
    let at_end = playing.is_none_or(|phase| phase.finished || phase.feed_ended);
    if activity == Some("menu") && !menu_plays && at_end {
        return GoLive::LoadMenu;
    }
    match playing {
        Some(phase) if phase.frames.last.is_some() => GoLive::Seek,
        _ => GoLive::Nothing,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TogglePlay {
    /// Not a live load that started: the page's own play / pause.
    NotLive,
    GoLive,
    /// The clock holds: only the viewer's intent flips (paused: no longer following).
    FlipIntent,
    /// Paused by the viewer: no longer following, the staged phase dropped.
    Pause,
    Resume,
}

pub fn toggle_play(playing: Option<Phase>, holding: bool, song_playing: bool) -> TogglePlay {
    match playing {
        Some(phase) if phase.started => {
            if phase.finished {
                TogglePlay::GoLive
            } else if holding {
                TogglePlay::FlipIntent
            } else if song_playing {
                TogglePlay::Pause
            } else {
                TogglePlay::Resume
            }
        }
        _ => TogglePlay::NotLive,
    }
}

//! The live view (web/live.js, web/live-upnext.js): the pill, the card, the HUD's lines, the timeline's decisions and
//! the clock's seeks, Up next.

use bsr_shell_core::json::Json;
use bsr_shell_live::timeline::{
    self as tl, ActivityAction, Frames, GoLive, Next, Phase, Plan, Staged,
};
use bsr_shell_live::upnext::{self as up, CardMoment, Prefetch, UpNextChange};
use bsr_shell_live::view::{self as v, CardKind, HoldInput, PillInput, PillLoad};
use wasm_bindgen::prelude::*;

use crate::{flag, number_of, object, optional_text, parse, present, string_of, text};

#[wasm_bindgen]
pub fn view_tables() -> String {
    object([
        ("DEFAULT_DELAY", Json::Num(tl::DEFAULT_DELAY)),
        ("MENU_READY", Json::Num(tl::MENU_READY)),
        ("STAGE_READY", Json::Num(tl::STAGE_READY)),
        ("APPLY_LEAD", Json::Num(tl::APPLY_LEAD)),
        ("END_LINGER_MS", Json::Num(v::END_LINGER_MS)),
        ("FOLLOW_SLACK", Json::Num(tl::FOLLOW_SLACK)),
        ("END_SLACK", Json::Num(tl::END_SLACK)),
        ("END_REACHED", Json::Num(tl::END_REACHED)),
        ("JOIN_ENV_WAIT_MS", Json::Num(tl::JOIN_ENV_WAIT_MS)),
        ("STAGE_GIVE_UP_MS", Json::Num(tl::STAGE_GIVE_UP_MS)),
    ])
    .stringify()
}

fn pill_load(l: &Json) -> Option<PillLoad> {
    l.truthy().then(|| PillLoad {
        menu: flag(l, "menu"),
        started: flag(l, "started"),
        keep_canvas: flag(l, "keepCanvas"),
        finished: flag(l, "finished"),
        edge: number_of(l, "edge"),
    })
}

/// `input`: {reconnecting, load: {menu, started, keepCanvas, finished, edge} | null, sinceEnd (ms, null: not ended),
/// endType, following, delay, t, newer, inMenu, status, viewers}: `{text, title, state, status, viewers}`.
#[wasm_bindgen]
pub fn pill(input: &str) -> String {
    let i = parse(input);
    let p = v::pill(&PillInput {
        reconnecting: flag(&i, "reconnecting"),
        load: pill_load(i.get("load").unwrap_or(&Json::Null)),
        since_end: number_of(&i, "sinceEnd"),
        end_type: string_of(&i, "endType"),
        following: flag(&i, "following"),
        delay: number_of(&i, "delay").unwrap_or(tl::DEFAULT_DELAY),
        t: number_of(&i, "t").unwrap_or(0.0),
        newer: flag(&i, "newer"),
        channel_in_menu: flag(&i, "inMenu"),
        status: string_of(&i, "status"),
        viewers: number_of(&i, "viewers"),
    });
    object([
        ("text", Json::Str(p.text)),
        ("title", Json::Str(p.title)),
        ("state", text(p.state.as_str())),
        ("status", optional_text(p.status.as_deref())),
        ("viewers", optional_text(p.viewers.as_deref())),
    ])
    .stringify()
}

fn card_kind(name: &str) -> CardKind {
    match name {
        "connecting" => CardKind::Connecting,
        "offline" => CardKind::Offline,
        "private" => CardKind::Private,
        "friends" => CardKind::Friends,
        "login" => CardKind::Login,
        "missing" => CardKind::Missing,
        _ => CardKind::Refused,
    }
}

/// The channel's card: `{title, text, avatar, login, profile}` (avatar and the links' URLs or null).
#[wasm_bindgen]
pub fn card(
    kind: &str,
    detail: &str,
    name: &str,
    player_id: &str,
    you: &str,
    channel: &str,
    profile: &str,
) -> String {
    let kind = card_kind(kind);
    let (title, line) = v::card_lines(
        kind,
        name,
        player_id,
        detail,
        v::logged_in(Some(&parse(you))),
    );
    let (login, profile_link) = v::card_buttons(kind);
    let (channel, profile) = (parse(channel), parse(profile));
    object([
        ("title", Json::Str(title)),
        ("text", Json::Str(line)),
        (
            "avatar",
            optional_text(v::card_avatar(Some(&channel), Some(&profile), kind).as_deref()),
        ),
        (
            "login",
            if login {
                text("https://beatleader.com/signin")
            } else {
                Json::Null
            },
        ),
        (
            "profile",
            if profile_link {
                Json::Str(v::profile_url(player_id))
            } else {
                Json::Null
            },
        ),
    ])
    .stringify()
}

/// A refused join's card, by the server's words.
#[wasm_bindgen]
pub fn refusal_card(error: &str) -> String {
    CardKind::of_refusal(error).as_str().to_owned()
}

#[wasm_bindgen]
pub fn status_text(status: Option<String>) -> Option<String> {
    v::status_text(status.as_deref()).map(str::to_owned)
}

/// `input`: {holding, userPaused, reconnecting, pausedByStreamer, nextMapComing, name}.
#[wasm_bindgen]
pub fn hold_text(input: &str) -> Option<String> {
    let i = parse(input);
    v::hold_text(&HoldInput {
        holding: flag(&i, "holding"),
        user_paused: flag(&i, "userPaused"),
        reconnecting: flag(&i, "reconnecting"),
        paused_by_streamer: flag(&i, "pausedByStreamer"),
        next_map_coming: flag(&i, "nextMapComing"),
        name: i.get("name").map_or_else(String::new, Json::to_js_string),
    })
}

#[wasm_bindgen]
pub fn loading_text(menu: bool, replay_ready: bool, map_ready: bool, reconnecting: bool) -> String {
    v::loading_text(menu, replay_ready, map_ready, reconnecting).to_owned()
}

#[wasm_bindgen]
pub fn clock_text(ms: f64) -> String {
    v::clock_text(ms)
}

#[wasm_bindgen]
pub fn live_delay(param: Option<String>) -> f64 {
    tl::live_delay(param.as_deref())
}

#[wasm_bindgen]
pub fn channel_name(channel: &str, profile: &str, player_id: &str) -> String {
    v::channel_name(Some(&parse(channel)), Some(&parse(profile)), player_id)
}

#[wasm_bindgen]
pub fn shows_channel(id: &str, player_id: &str, opened: &str) -> bool {
    v::shows_channel(id, player_id, opened)
}

#[wasm_bindgen]
pub fn resolved_search(search: &str, player_id: &str) -> String {
    v::resolved_search(search, player_id)
}

#[wasm_bindgen]
pub fn profile_url(player_id: &str) -> String {
    v::profile_url(player_id)
}

/// "menu", "loading", "starting" or undefined; `load`: the pill's load or null.
#[wasm_bindgen]
pub fn up_next_moment(card: bool, load: &str, session: bool, over: bool) -> Option<String> {
    v::up_next_moment(card, pill_load(&parse(load)), session, over).map(|m| m.as_str().to_owned())
}

/// A load (its recordingId and generation, JSON) plays recording `summary`.
#[wasm_bindgen]
pub fn is_current(
    recording_id: &str,
    generation: u32,
    summary: &str,
    mirror_generation: u32,
) -> bool {
    tl::is_current(
        &parse(recording_id),
        generation,
        Some(&parse(summary)),
        mirror_generation,
    )
}

#[wasm_bindgen]
pub fn newer(recording: &str, current: bool) -> bool {
    tl::newer(Some(&parse(recording)), current)
}

#[wasm_bindgen]
pub fn menu_scene(next_scene: Option<String>, last_scene: Option<String>) -> String {
    tl::menu_scene(next_scene.as_deref(), last_scene.as_deref())
}

/// `inter`: the intermission {rec, messages (a count), over} or null.
#[wasm_bindgen]
pub fn menu_after(inter: &str, recording_id: &str) -> bool {
    let inter = parse(inter);
    inter.truthy()
        && tl::menu_after(
            Some(inter.get("rec").unwrap_or(&Json::Null)),
            &parse(recording_id),
            number_of(&inter, "messages").unwrap_or(0.0) as usize,
            flag(&inter, "over"),
        )
}

#[wasm_bindgen]
pub fn pack_of_recording(
    announced: Option<String>,
    same_map: bool,
    loaded: Option<String>,
) -> Option<String> {
    tl::pack_of_recording(announced.as_deref(), same_map, loaded.as_deref())
}

fn frames(first: Option<f64>, last: Option<f64>) -> Option<Frames> {
    Some(Frames { first, last })
}

#[wasm_bindgen]
pub fn map_ready(staged: bool, from_first: bool, delay: f64) -> f64 {
    tl::map_ready(staged, from_first, delay)
}

#[wasm_bindgen]
pub fn feed_ready(
    info: bool,
    first: Option<f64>,
    last: Option<f64>,
    ready: f64,
    ended: bool,
) -> bool {
    tl::feed_ready(info, Frames { first, last }, ready, ended)
}

#[wasm_bindgen]
pub fn menu_ready(first: Option<f64>, last: Option<f64>) -> bool {
    tl::menu_ready(Frames { first, last })
}

#[wasm_bindgen]
pub fn start_at(
    first: Option<f64>,
    last: Option<f64>,
    from_first: bool,
    feed_ended: bool,
    delay: f64,
) -> f64 {
    tl::start_at(frames(first, last), from_first, feed_ended, delay)
}

#[wasm_bindgen]
pub fn clamp_seek(
    t: f64,
    first: Option<f64>,
    last: Option<f64>,
    feed_ended: bool,
    delay: f64,
) -> f64 {
    tl::clamp_seek(t, frames(first, last), feed_ended, delay)
}

/// `{following, unfinish}` after a seek, null without frames.
#[wasm_bindgen]
pub fn seeked(t: f64, first: Option<f64>, last: Option<f64>, delay: f64, finished: bool) -> String {
    tl::seeked(t, frames(first, last), delay, finished)
        .map_or(Json::Null, |(following, unfinish)| {
            object([
                ("following", Json::Bool(following)),
                ("unfinish", Json::Bool(unfinish)),
            ])
        })
        .stringify()
}

#[wasm_bindgen]
pub fn end_reached(t: f64, last: Option<f64>, feed_ended: bool, finished: bool) -> bool {
    tl::end_reached(t, frames(None, last), feed_ended, finished)
}

#[wasm_bindgen]
pub fn gave_up(now: f64, due_since: f64) -> bool {
    tl::gave_up(now, due_since)
}

/// {menu, started, finished, session, feedEnded, first, last}, null for none.
fn phase(v: &Json) -> Option<Phase> {
    v.truthy().then(|| Phase {
        menu: flag(v, "menu"),
        started: flag(v, "started"),
        finished: flag(v, "finished"),
        session: flag(v, "session"),
        feed_ended: flag(v, "feedEnded"),
        frames: Frames {
            first: number_of(v, "first"),
            last: number_of(v, "last"),
        },
    })
}

#[wasm_bindgen]
pub fn phase_ended(playing: &str, following: bool, over: bool, t: f64) -> bool {
    tl::phase_ended(phase(&parse(playing)), following, over, t)
}

/// "wait", "menu", "map" or "card:offline".
#[wasm_bindgen]
pub fn next_phase(
    playing_menu: bool,
    menu_after: bool,
    newer: bool,
    offline: bool,
    since_end: f64,
) -> String {
    match tl::next_phase(playing_menu, menu_after, newer, offline, since_end) {
        Next::Wait => "wait".into(),
        Next::Menu => "menu".into(),
        Next::Map => "map".into(),
        Next::Card(kind) => format!("card:{}", kind.as_str()),
    }
}

fn pack(v: &Json, key: &str) -> Option<String> {
    v.get(key)
        .filter(|p| **p != Json::Null)
        .map(Json::to_js_string)
}

/// `input`: {following, channel, noSwap, playing (a phase), staged: {kind: "menu", pack} | {kind: "map", newer} | null,
/// newer, newerUnstaged, newerPack, menuAfter, menuPack, loadedPack}: "nothing", "stageMap", "stageMenu" or
/// "dropStaged".
#[wasm_bindgen]
pub fn plan(input: &str) -> String {
    let i = parse(input);
    let staged = i.get("staged").filter(|s| s.truthy()).map(|s| {
        if s.get("kind").and_then(Json::as_str) == Some("menu") {
            Staged::Menu {
                pack: pack(s, "pack"),
            }
        } else {
            Staged::Map {
                newer: flag(s, "newer"),
            }
        }
    });
    let p = tl::plan(&tl::PlanInput {
        following: flag(&i, "following"),
        channel: flag(&i, "channel"),
        no_swap: flag(&i, "noSwap"),
        playing: phase(i.get("playing").unwrap_or(&Json::Null)),
        staged,
        newer: flag(&i, "newer"),
        newer_unstaged: flag(&i, "newerUnstaged"),
        newer_pack: pack(&i, "newerPack"),
        menu_after: flag(&i, "menuAfter"),
        menu_pack: pack(&i, "menuPack"),
        loaded_pack: pack(&i, "loadedPack"),
    });
    match p {
        Plan::Nothing => "nothing",
        Plan::StageMap => "stageMap",
        Plan::StageMenu => "stageMenu",
        Plan::DropStaged => "dropStaged",
    }
    .into()
}

/// `input`: {activity, recordingOpen, recordingPlays, recordingEnded, loaded, playing (a phase), joined, following,
/// sceneComing, missing}: `{hideCard, action}` (action "nothing", "plan", "render", "loadMap", "finishThenPlan",
/// "waitForScene", "loadMenu", "card:offline", "card:missing").
#[wasm_bindgen]
pub fn show_activity(input: &str) -> String {
    let i = parse(input);
    let (hide, action) = tl::show_activity(&tl::ActivityInput {
        activity: string_of(&i, "activity"),
        recording_open: flag(&i, "recordingOpen"),
        recording_plays: flag(&i, "recordingPlays"),
        recording_ended: flag(&i, "recordingEnded"),
        loaded: flag(&i, "loaded"),
        playing: phase(i.get("playing").unwrap_or(&Json::Null)),
        joined: flag(&i, "joined"),
        following: flag(&i, "following"),
        scene_coming: flag(&i, "sceneComing"),
        missing: flag(&i, "missing"),
    });
    let action = match action {
        ActivityAction::Nothing => "nothing".to_owned(),
        ActivityAction::Plan => "plan".into(),
        ActivityAction::Render => "render".into(),
        ActivityAction::LoadMap => "loadMap".into(),
        ActivityAction::FinishThenPlan => "finishThenPlan".into(),
        ActivityAction::WaitForScene => "waitForScene".into(),
        ActivityAction::LoadMenu => "loadMenu".into(),
        ActivityAction::Card(kind) => format!("card:{}", kind.as_str()),
    };
    object([
        ("hideCard", Json::Bool(hide)),
        ("action", Json::Str(action)),
    ])
    .stringify()
}

/// "loadMap", "loadMenu", "seek" or "nothing".
#[wasm_bindgen]
pub fn go_live(activity: Option<String>, newer: bool, playing: &str) -> String {
    match tl::go_live(activity.as_deref(), newer, phase(&parse(playing))) {
        GoLive::LoadMap => "loadMap",
        GoLive::LoadMenu => "loadMenu",
        GoLive::Seek => "seek",
        GoLive::Nothing => "nothing",
    }
    .into()
}

/// "notLive", "goLive", "flipIntent", "pause" or "resume".
#[wasm_bindgen]
pub fn toggle_play(playing: &str, holding: bool, song_playing: bool) -> String {
    match tl::toggle_play(phase(&parse(playing)), holding, song_playing) {
        tl::TogglePlay::NotLive => "notLive",
        tl::TogglePlay::GoLive => "goLive",
        tl::TogglePlay::FlipIntent => "flipIntent",
        tl::TogglePlay::Pause => "pause",
        tl::TogglePlay::Resume => "resume",
    }
    .into()
}

fn prefetch_of(v: &Json) -> Option<Prefetch> {
    let v = present(v.clone())?;
    Some(Prefetch {
        key: string_of(&v, "key").unwrap_or_default(),
        hash: v.get("hash").map_or_else(String::new, Json::to_js_string),
        mode: v.get("mode").map_or_else(String::new, Json::to_js_string),
        difficulty: v
            .get("difficulty")
            .filter(|d| **d != Json::Null)
            .map(Json::to_js_string),
    })
}

fn prefetch_json(p: &Prefetch) -> Json {
    object([
        ("key", Json::str(&p.key)),
        ("hash", Json::str(&p.hash)),
        ("mode", Json::str(&p.mode)),
        ("difficulty", optional_text(p.difficulty.as_deref())),
    ])
}

/// An `upNext` event (or the state's, null: cleared) against the prefetch made ({key, hash, mode, difficulty} or null)
/// and the channel's recording: `{kind: "prefetch", next}`, `{kind: "drop"}` or `{kind: "keep"}`.
#[wasm_bindgen]
pub fn up_next_change(u: &str, next: &str, recording: &str) -> String {
    let (u, next, recording) = (parse(u), prefetch_of(&parse(next)), parse(recording));
    match up::up_next_change(Some(&u), next.as_ref(), Some(&recording)) {
        UpNextChange::Prefetch(p) => {
            object([("kind", text("prefetch")), ("next", prefetch_json(&p))])
        }
        UpNextChange::Drop => object([("kind", text("drop"))]),
        UpNextChange::Keep => object([("kind", text("keep"))]),
    }
    .stringify()
}

/// The prefetch was made for the recording's map.
#[wasm_bindgen]
pub fn prefetch_matches(next: &str, summary: &str) -> bool {
    let summary = present(parse(summary));
    prefetch_of(&parse(next)).is_some_and(|p| p.matches(summary.as_ref()))
}

/// The card or null: `{label, when, title, chips, by, requestedBy: {text, avatar} | null, cover, key}`; `now` server ms.
#[wasm_bindgen]
pub fn up_next_card(value: &str, last_value: &str, moment: Option<String>, now: f64) -> String {
    let (value, last) = (parse(value), parse(last_value));
    let moment = moment.as_deref().and_then(CardMoment::of);
    up::up_next_card(Some(&value), Some(&last), moment, now)
        .map_or(Json::Null, |c| {
            object([
                ("label", text(c.label)),
                ("when", optional_text(c.when.as_deref())),
                ("title", Json::Str(c.title)),
                ("chips", crate::texts(&c.chips)),
                ("by", Json::Str(c.by)),
                (
                    "requestedBy",
                    c.requested_by.as_ref().map_or(Json::Null, |(t, a)| {
                        object([("text", Json::str(t)), ("avatar", Json::str(a))])
                    }),
                ),
                ("cover", Json::Str(c.cover)),
                ("key", Json::Str(c.key)),
            ])
        })
        .stringify()
}

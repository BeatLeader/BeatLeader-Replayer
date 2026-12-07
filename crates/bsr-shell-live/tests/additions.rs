//! What the page's port added: the socket for a driver with the browser's timers and the page's state handlers, the
//! feeds' buffers, the views' JavaScript readings the differential test against web/live*.js found (the vote a state's
//! poll lacks, texts with string numbers), the timeline's decisions.

use bsr_shell_core::json::{self, Json};
use bsr_shell_live::chat::panel::{poll_view, vote_command, PanelState};
use bsr_shell_live::chat::texts::{log_text, queue_rules};
use bsr_shell_live::chat::tools::emote_upload_url;
use bsr_shell_live::chat::ChatModel;
use bsr_shell_live::sections::{FeedBuffer, MenuBuffer, PlayerCall, FRAME_SIZE};
use bsr_shell_live::socket::{Event, LiveSocket, Output};
use bsr_shell_live::timeline::{
    plan, show_activity, ActivityAction, Frames, Phase, Plan, PlanInput, Staged,
};

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

fn sends(outputs: &[Output]) -> Vec<String> {
    outputs
        .iter()
        .filter_map(|o| match o {
            Output::Send { text, .. } => parse(text)
                .get("requestId")
                .and_then(Json::as_str)
                .map(str::to_owned),
            _ => None,
        })
        .collect()
}

fn joined_socket() -> LiveSocket {
    let mut s = LiveSocket::new("ws://x", "1001", true, 1000.0, Box::new(|| 0.5));
    s.defer_state_fetch();
    s.start();
    s.opened(0);
    s.take_outputs();
    s.text(
        0,
        r#"{"type":"state","requestId":"join-1","seq":1,"channel":{"activity":"map","recording":{"id":7}}}"#,
    );
    s
}

#[test]
fn the_joins_fetch_goes_after_the_state_handlers_commands() {
    let mut s = joined_socket();
    let outputs = s.take_outputs();
    assert!(outputs
        .iter()
        .any(|o| matches!(o, Output::Event(Event::State { .. }))));
    assert!(sends(&outputs).is_empty());
    s.command("chatHistory", Vec::new()).unwrap();
    s.state_handled();
    assert_eq!(
        sends(&s.take_outputs()),
        ["chatHistory-2".to_owned(), "replay-3".to_owned()]
    );
    s.state_handled();
    assert!(s.take_outputs().is_empty());
}

#[test]
fn a_command_named_by_its_fields_action() {
    let mut s = joined_socket();
    s.state_handled();
    s.take_outputs();
    let id = s
        .command("chat", vec![("action".into(), Json::str("vote"))])
        .unwrap();
    assert_eq!(id, "vote-3");
}

#[test]
fn timers_fire_one_per_task_reading_the_late_clock() {
    let mut s = joined_socket();
    s.state_handled();
    s.command("a", Vec::new()).unwrap();
    s.command("b", Vec::new()).unwrap();
    s.take_outputs();
    // the tick, overdue since 6000, then the three requests' timeouts (21000), each its own task at 21000
    let late = 21000.0;
    let mut fired = Vec::new();
    while s.fire_next_due(late) {
        fired.push(s.take_outputs());
    }
    assert_eq!(fired.len(), 4);
    assert_eq!(sends(&fired[0]), ["ping-5".to_owned()]);
    assert!(matches!(
        fired[1].as_slice(),
        [Output::Event(Event::Error(_))]
    ));
    for (k, id) in [(2, "a-3"), (3, "b-4")] {
        assert!(
            matches!(fired[k].as_slice(), [Output::Event(Event::Reply { request_id, result: Err(_) })] if request_id == id)
        );
    }
    assert_eq!(s.now(), late);
    assert_eq!(s.next_due(), Some(late + 5000.0));
}

fn frames(times: &[f32], kind: u8) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend_from_slice(&(times.len() as u32).to_le_bytes());
    for t in times {
        let mut record = vec![0; FRAME_SIZE];
        record[..4].copy_from_slice(&t.to_le_bytes());
        out.extend_from_slice(&record);
    }
    out
}

#[test]
fn the_feed_carries_a_cut_section_and_skips_what_it_holds() {
    let bytes = [frames(&[1.0, 2.0], 1), frames(&[3.0], 1)].concat();
    let mut feed = FeedBuffer::default();
    assert_eq!(feed.push(&bytes[..100], 0).unwrap(), Some(Vec::new()));
    let calls = feed.push(&bytes[50..], 50).unwrap().unwrap();
    assert!(
        matches!(calls.as_slice(), [PlayerCall::Frames { count: 3, last_time, .. }] if *last_time == 3.0)
    );
    assert_eq!(feed.push(&bytes[..10], 0).unwrap(), None);
    assert!(feed.push(&[42, 0, 0, 0, 0], bytes.len()).is_err());
}

#[test]
fn the_menu_restarts_when_the_streamers_clock_goes_back() {
    let mut menu = MenuBuffer::default();
    let first = menu.push(&frames(&[100.0, 100.5], 100)).unwrap();
    assert_eq!((first.frames.len(), first.restart), (1, false));
    assert_eq!(menu.first_time, Some(1.0));
    let rebased = f32::from_le_bytes(
        first.frames[0][FRAME_SIZE..FRAME_SIZE + 4]
            .try_into()
            .unwrap(),
    );
    assert_eq!(rebased, 1.5);
    assert!(menu.push(&frames(&[90.0], 100)).unwrap().restart);
}

#[test]
fn a_state_poll_without_a_vote_keeps_none() {
    let mut m = ChatModel::default();
    let poll = r#"{"id":"p1","status":"active","options":[{"id":0,"text":"A"}]}"#;
    m.state(
        &parse(&format!(
            r#"{{"chat":{{"poll":{poll}}},"you":{{"id":"1","canChat":true}}}}"#
        )),
        false,
    );
    m.set_poll(Some(&parse(poll)));
    let p = m.poll.as_ref().unwrap();
    assert_eq!(p.get("myVote"), None);
    assert_eq!(vote_command(&m, &Json::Num(0.0)), None);
    let view = poll_view(&m, &PanelState::default(), 0.0).unwrap();
    assert!(!view.options[0].enabled);
    m.set_poll(Some(&parse(
        r#"{"id":"p2","status":"active","options":[{"id":0,"text":"A"}]}"#,
    )));
    assert!(vote_command(&m, &Json::Num(0.0)).is_some());
}

#[test]
fn texts_read_numbers_written_as_strings() {
    assert_eq!(
        queue_rules(&parse(r#"{"maxDuration":"240","maxPerUser":"3"}"#)),
        "up to 4:00 · 3 per person"
    );
    assert_eq!(
        log_text(
            &parse(r#"{"action":"timeout","duration":"60","at":0}"#),
            0.0
        ),
        "Someone timed out  for 1:00 · 0 s ago"
    );
    assert_eq!(
        emote_upload_url("wss://h/p?as=", "1001", "x").as_deref(),
        Some("https://h/stream/emotes/1001?code=x")
    );
}

fn map_phase(finished: bool) -> Phase {
    Phase {
        menu: false,
        started: true,
        finished,
        session: true,
        feed_ended: false,
        frames: Frames {
            first: Some(0.0),
            last: Some(10.0),
        },
    }
}

#[test]
fn the_timeline_stages_and_takes_the_channels_activity() {
    let base = PlanInput {
        following: true,
        channel: true,
        playing: Some(map_phase(false)),
        loaded_pack: Some("base".into()),
        menu_pack: Some("base".into()),
        ..PlanInput::default()
    };
    let newer = PlanInput {
        newer: true,
        newer_pack: Some("weave".into()),
        ..base.clone()
    };
    assert_eq!(plan(&newer), Plan::Nothing);
    assert_eq!(
        plan(&PlanInput {
            newer_pack: None,
            ..newer
        }),
        Plan::StageMap
    );
    let menu = PlanInput {
        menu_after: true,
        ..base.clone()
    };
    assert_eq!(plan(&menu), Plan::StageMenu);
    assert_eq!(
        plan(&PlanInput {
            staged: Some(Staged::Menu {
                pack: Some("weave".into())
            }),
            ..menu
        }),
        Plan::DropStaged
    );
    let activity = |activity: &str, joined: bool| bsr_shell_live::timeline::ActivityInput {
        activity: Some(activity.into()),
        recording_open: true,
        loaded: true,
        playing: Some(map_phase(false)),
        joined,
        following: true,
        ..Default::default()
    };
    assert_eq!(
        show_activity(&activity("map", false)),
        (false, ActivityAction::Plan)
    );
    assert_eq!(
        show_activity(&activity("map", true)),
        (true, ActivityAction::LoadMap)
    );
}

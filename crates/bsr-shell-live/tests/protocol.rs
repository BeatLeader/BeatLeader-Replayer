//! The protocol's pure parts against web/live-protocol.js (tests/fixtures/js-live.json).

mod common;

use bsr_shell_core::json::Json;
use bsr_shell_live::channel::{
    countdown_text, live_player_id, live_socket_url, recording_map, same_recording_map,
    up_next_key, up_next_matches,
};
use bsr_shell_live::clock::{
    backoff_ms, live_step, ClockOffset, CommandBudget, LiveClock, StepAction,
};
use bsr_shell_live::menu::menu_map;
use bsr_shell_live::mirror::{RecordingMirror, ResumeRequest};
use bsr_shell_live::sections::{
    player_calls, read_info, rebase_frames, walk_sections, PlayerCall, ReplayInfo, Section,
    SectionData,
};
use common::*;

fn section_json(s: &Section) -> Json {
    let mut o = vec![
        ("type", Json::Num(f64::from(s.kind.byte()))),
        ("start", Json::Num(s.start as f64)),
        ("end", Json::Num(s.end as f64)),
        ("body", Json::Num(s.body() as f64)),
    ];
    let f = |x: f32| Json::Num(f64::from(x));
    match &s.data {
        SectionData::Info(info) => o.push(("info", info.to_json())),
        SectionData::End {
            info,
            info_end,
            end_type,
            fail_time,
            should_upload,
        } => o.extend([
            ("info", info.to_json()),
            ("infoEnd", Json::Num(*info_end as f64)),
            ("endType", Json::Num(f64::from(*end_type))),
            ("failTime", f(*fail_time)),
            ("shouldUpload", Json::Bool(*should_upload)),
        ]),
        SectionData::Frames {
            count,
            records,
            times,
        } => {
            o.extend([
                ("count", Json::Num(f64::from(*count))),
                ("records", Json::Num(*records as f64)),
            ]);
            if let Some((first, last)) = times {
                o.extend([("firstTime", f(*first)), ("lastTime", f(*last))]);
            }
        }
        SectionData::Events { count, records } => o.extend([
            ("count", Json::Num(f64::from(*count))),
            ("records", Json::Num(*records as f64)),
        ]),
    }
    obj(o)
}

fn call_json(c: &PlayerCall) -> Json {
    let f = |x: f32| Json::Num(f64::from(x));
    match c {
        PlayerCall::Info { bytes, info } => obj(vec![
            ("kind", Json::str("info")),
            ("hex", Json::Str(hex(bytes))),
            ("info", info.to_json()),
        ]),
        PlayerCall::Frames {
            bytes,
            count,
            last_time,
        } => obj(vec![
            ("kind", Json::str("frames")),
            ("hex", Json::Str(hex(bytes))),
            ("count", Json::Num(f64::from(*count))),
            ("lastTime", f(*last_time)),
        ]),
        PlayerCall::Events { kind, bytes, count } => obj(vec![
            ("kind", Json::str("events")),
            ("hex", Json::Str(hex(bytes))),
            ("count", Json::Num(f64::from(*count))),
            ("type", Json::Num(f64::from(kind.byte()))),
        ]),
        PlayerCall::End {
            bytes,
            info,
            end_type,
            fail_time,
            should_upload,
        } => obj(vec![
            ("kind", Json::str("end")),
            ("hex", Json::Str(hex(bytes))),
            ("info", info.to_json()),
            ("endType", Json::Num(f64::from(*end_type))),
            ("failTime", f(*fail_time)),
            ("shouldUpload", Json::Bool(*should_upload)),
        ]),
    }
}

#[test]
fn sections_walk_and_batch_as_the_page() {
    let fx = fixture();
    let cases = arr(get(&fx, "sections"));
    assert!(cases.len() >= 20);
    for c in cases {
        let name = text(get(c, "name"));
        let bytes = unhex(text(get(c, "hex")));
        let from = num(get(c, "from")) as usize;
        match walk_sections(&bytes, from) {
            Ok(walk) => {
                let want = get(c, "walk");
                let sections: Vec<Json> = walk.sections.iter().map(section_json).collect();
                for (k, (g, w)) in sections.iter().zip(arr(get(want, "sections"))).enumerate() {
                    same(g, w, &format!("{name}: section {k}"));
                }
                assert_eq!(sections.len(), arr(get(want, "sections")).len(), "{name}");
                assert_eq!(walk.used as f64, num(get(want, "used")), "{name}: used");
                let calls: Vec<Json> = player_calls(&bytes, &walk.sections)
                    .iter()
                    .map(call_json)
                    .collect();
                same(
                    &Json::Arr(calls),
                    get(c, "calls"),
                    &format!("{name}: calls"),
                );
            }
            Err(e) => assert_eq!(e.to_string(), text(get(c, "error")), "{name}"),
        }
    }
}

#[test]
fn infos_read_as_the_page() {
    let fx = fixture();
    for c in arr(get(&fx, "readInfo")) {
        let bytes = unhex(text(get(c, "hex")));
        let at = num(get(c, "at")) as usize;
        match read_info(&bytes, at) {
            Ok((info, end)) => {
                same(&info.to_json(), get(c, "info"), "readInfo");
                assert_eq!(end as f64, num(get(c, "end")));
            }
            Err(_) => assert_eq!(
                c.get("incomplete"),
                Some(&Json::Bool(true)),
                "{}",
                c.stringify()
            ),
        }
    }
}

fn mirror_snap(m: &RecordingMirror) -> Json {
    let rec = m.recording.as_ref().map_or(Json::Null, |r| {
        obj(vec![
            ("id", r.id.clone()),
            ("length", Json::Num(r.bytes.len() as f64)),
            ("taken", Json::Num(r.taken as f64)),
            ("finished", Json::Bool(r.finished)),
        ])
    });
    obj(vec![
        ("rec", rec),
        ("awaiting", Json::Num(f64::from(m.awaiting))),
        ("dump", Json::Bool(m.dump_next)),
        ("generation", Json::Num(f64::from(m.generation))),
    ])
}

fn summary(step: &Json) -> Option<&Json> {
    step.get("summary").filter(|s| s.truthy())
}

#[test]
fn the_recording_copy_as_the_page() {
    let fx = fixture();
    for c in arr(get(&fx, "mirror")) {
        let name = text(get(c, "name"));
        let mut m = RecordingMirror::default();
        for (k, (step, want)) in arr(get(c, "steps"))
            .iter()
            .zip(arr(get(c, "trace")))
            .enumerate()
        {
            let out = match text(get(step, "op")) {
                "started" => {
                    m.started(summary(step));
                    Json::Null
                }
                "ended" => {
                    m.ended(summary(step));
                    Json::Null
                }
                "joined" => {
                    m.joined(summary(step), step.get("fresh").is_some_and(Json::truthy));
                    Json::Null
                }
                "reset" => {
                    m.reset();
                    Json::Null
                }
                "resume" => match m.resume_request() {
                    ResumeRequest::Whole => Json::Obj(Vec::new()),
                    ResumeRequest::From {
                        recording_id,
                        from_offset,
                    } => obj(vec![
                        ("recordingId", recording_id),
                        ("fromOffset", Json::Num(from_offset as f64)),
                    ]),
                },
                "header" => {
                    m.header(get(step, "msg"));
                    Json::Null
                }
                "binary" => Json::str(m.binary(&unhex(text(get(step, "hex")))).as_str()),
                "take" => m.take().map_or(Json::Null, |t| {
                    obj(vec![
                        ("generation", Json::Num(f64::from(t.generation))),
                        ("id", t.id),
                        ("from", Json::Num(t.from as f64)),
                        ("hex", Json::Str(hex(&t.bytes))),
                    ])
                }),
                "all" => Json::Str(hex(m.all())),
                "rewind" => {
                    m.rewind();
                    Json::Null
                }
                op => panic!("no op {op}"),
            };
            let got = Json::Arr(vec![out, mirror_snap(&m)]);
            same(
                &got,
                want,
                &format!("{name}: step {k} {}", step.stringify()),
            );
        }
    }
}

#[test]
fn socket_urls_and_ids_as_the_page() {
    let fx = fixture();
    for c in arr(get(&fx, "url")) {
        let u = live_socket_url(
            c.get("liveSocket").and_then(Json::as_str),
            c.get("as").and_then(Json::as_str),
        );
        let got = obj(vec![
            ("url", Json::Str(u.url)),
            ("dev", Json::Bool(u.dev)),
            ("ignored", Json::Bool(u.ignored)),
        ]);
        same(&got, get(c, "result"), &c.stringify());
    }
    for c in arr(get(&fx, "playerIds")) {
        let c = arr(c);
        let got = live_player_id(text(&c[0])).map_or(Json::Null, Json::Str);
        same(&got, &c[1], text(&c[0]));
    }
}

#[test]
fn clocks_and_budgets_as_the_page() {
    let fx = fixture();
    for c in arr(get(&fx, "backoff")) {
        let c = arr(c);
        assert_eq!(
            backoff_ms(num(&c[0]) as u32, num(&c[1])),
            num(&c[2]),
            "{c:?}"
        );
    }
    let mut clock = ClockOffset::new(3);
    for c in arr(get(&fx, "clockOffset")) {
        let s: Vec<f64> = arr(get(c, "sample")).iter().map(num).collect();
        clock.add(s[0], s[1], s[2]);
        let best = clock.best().unwrap();
        let want = get(c, "best");
        assert_eq!(
            (best.rtt, best.offset, clock.offset()),
            (
                num(get(want, "rtt")),
                num(get(want, "offset")),
                num(get(c, "offset"))
            )
        );
    }
    let mut budget = CommandBudget::new(3, 1000.0);
    for c in arr(get(&fx, "budget")) {
        let c = arr(c);
        match text(&c[0]) {
            "use" => budget.spend(num(&c[1])),
            _ => assert_eq!(budget.wait(num(&c[1])), num(&c[2]), "{c:?}"),
        }
    }
    for c in arr(get(&fx, "liveStep")) {
        let i = get(c, "input");
        let flag = |k: &str| get(i, k) == &Json::Bool(true);
        let step = live_step(LiveClock {
            song_time: num(get(i, "t")),
            edge: get(i, "edge").as_f64(),
            finished: flag("finished"),
            following: flag("following"),
            holding: flag("holding"),
            delay: num(get(i, "delay")),
            low: num(get(i, "low")),
            catch_up: num(get(i, "catchUp")),
        });
        let got = match step {
            None => obj(vec![("action", Json::Null)]),
            Some(StepAction::Hold) => obj(vec![("action", Json::str("hold"))]),
            Some(StepAction::Resume) => obj(vec![("action", Json::str("resume"))]),
            Some(StepAction::Seek(to)) => {
                obj(vec![("action", Json::str("seek")), ("to", Json::Num(to))])
            }
        };
        same(&got, get(c, "output"), &i.stringify());
    }
}

fn info_of(j: &Json) -> ReplayInfo {
    let s = |k: &str| text(get(j, k)).to_owned();
    let f = |k: &str| num(get(j, k)) as f32;
    ReplayInfo {
        version: s("version"),
        game_version: s("gameVersion"),
        timestamp: s("timestamp"),
        player_id: s("playerID"),
        player_name: s("playerName"),
        platform: s("platform"),
        tracking_system: s("trackingSystem"),
        hmd: s("hmd"),
        controller: s("controller"),
        hash: s("hash"),
        song_name: s("songName"),
        mapper: s("mapper"),
        difficulty: s("difficulty"),
        score: num(get(j, "score")) as i32,
        mode: s("mode"),
        environment: s("environment"),
        modifiers: s("modifiers"),
        jump_distance: f("jumpDistance"),
        left_handed: get(j, "leftHanded") == &Json::Bool(true),
        height: f("height"),
        start_time: f("startTime"),
        fail_time: f("failTime"),
        speed: f("speed"),
    }
}

#[test]
fn the_menu_map_and_infos_as_the_page() {
    let fx = fixture();
    for c in arr(get(&fx, "encodeInfo")) {
        assert_eq!(hex(&info_of(get(c, "info")).encode()), text(get(c, "hex")));
    }
    for c in arr(get(&fx, "menuMap")) {
        let player = get(c, "player");
        let m = menu_map(
            text(get(c, "environment")),
            text(get(player, "id")),
            text(get(player, "name")),
        );
        assert_eq!(String::from_utf8(m.info).unwrap(), text(get(c, "info")));
        assert_eq!(
            String::from_utf8(m.difficulty).unwrap(),
            text(get(c, "difficulty"))
        );
        assert_eq!(hex(&m.info_bytes), text(get(c, "infoHex")));
    }
    for c in arr(get(&fx, "rebase")) {
        let out = rebase_frames(&unhex(text(get(c, "hex"))), num(get(c, "t0")));
        assert_eq!(hex(&out), text(get(c, "out")));
    }
}

#[test]
fn recording_maps_and_announcements_as_the_page() {
    let fx = fixture();
    let r = get(&fx, "recordingMap");
    let summaries = arr(get(r, "summaries"));
    let present = |s: &'_ Json| -> Option<Json> { s.truthy().then(|| s.clone()) };
    for (k, s) in summaries.iter().enumerate() {
        let got = recording_map(present(s).as_ref()).map_or(Json::Null, |m| {
            obj(vec![
                ("hash", Json::Str(m.hash)),
                ("mode", Json::Str(m.mode)),
                ("difficulty", Json::Str(m.difficulty)),
                ("jumpDistance", Json::Num(m.jump_distance)),
            ])
        });
        same(&got, &arr(get(r, "maps"))[k], &s.stringify());
        for (j, b) in summaries.iter().enumerate() {
            let want = &arr(&arr(get(r, "same"))[k])[j];
            let got = same_recording_map(present(s).as_ref(), present(b).as_ref());
            assert_eq!(
                &Json::Bool(got),
                want,
                "{} vs {}",
                s.stringify(),
                b.stringify()
            );
        }
    }
    let u = get(&fx, "upNext");
    for (k, up) in arr(get(u, "ups")).iter().enumerate() {
        let up = present(up);
        let key = up_next_key(up.as_ref()).map_or(Json::Null, Json::Str);
        same(&key, &arr(get(u, "keys"))[k], "upNextKey");
        for (j, s) in summaries.iter().enumerate() {
            let got = up_next_matches(up.as_ref(), present(s).as_ref());
            assert_eq!(
                Json::Bool(got),
                arr(&arr(get(u, "matches"))[k])[j],
                "{k} {j}"
            );
        }
    }
    for c in arr(get(&fx, "countdown")) {
        let c = arr(c);
        let starts_at = match &c[0] {
            Json::Num(n) => Some(*n),
            Json::Str(s) => s.parse::<f64>().ok(),
            _ => None,
        };
        assert_eq!(countdown_text(starts_at, num(&c[1])), text(&c[2]), "{c:?}");
    }
}

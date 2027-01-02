//! The ta module against what the page's TypeScript computed (tests/fixtures/js-tarf.json); errors the page took from
//! the browser only need to be errors.

use std::path::PathBuf;

use base64::Engine;
use bsr_format::ta::live::{decode_packet, StartInfo};
use bsr_format::ta::schema::live::ReplayStreamPacket;
use bsr_format::ta::{packed_json, tarf};
use bsr_shell_core::json::{self, Json};
use sha2::{Digest, Sha256};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture() -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-tarf.json");
    json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn b64(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap()
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn get<'a>(value: &'a Json, key: &str) -> &'a Json {
    value.get(key).unwrap_or_else(|| panic!("no {key}"))
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    get(value, key).as_str().unwrap()
}

fn number(value: &Json, key: &str) -> f64 {
    get(value, key).as_f64().unwrap()
}

fn list<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    get(value, key).as_array().unwrap()
}

fn browser_error(case: &Json) -> bool {
    case.get("errorType").and_then(Json::as_str) == Some("TypeError")
}

fn check_bsor(name: &str, bytes: &[u8], expected: &Json) {
    match expected {
        Json::Str(whole) => assert_eq!(bytes, &b64(whole)[..], "{name}: BSOR"),
        _ => {
            for section in list(expected, "sections") {
                let s = section.as_array().unwrap();
                let (start, end) = (
                    s[1].as_f64().unwrap() as usize,
                    s[2].as_f64().unwrap() as usize,
                );
                assert_eq!(
                    sha(&bytes[start..end]),
                    s[3].as_str().unwrap(),
                    "{name}: section {}",
                    s[0].to_js_string()
                );
            }
            assert_eq!(
                bytes.len(),
                number(expected, "length") as usize,
                "{name}: BSOR length"
            );
            assert_eq!(sha(bytes), text(expected, "sha256"), "{name}: BSOR");
        }
    }
}

fn check_tarf(name: &str, bytes: &[u8], case: &Json) {
    let parsed = tarf::parse(bytes);
    let Some(expected) = case.get("result") else {
        let error = parsed.map(|_| ()).expect_err(name).to_string();
        if !browser_error(case) {
            assert_eq!(error, text(case, "error"), "{name}");
        }
        return;
    };
    let parsed = parsed.unwrap_or_else(|e| panic!("{name}: {e}"));
    check_bsor(name, &parsed.bsor(), get(expected, "bsor"));
    let info = get(expected, "info");
    let r = &parsed.replay.info;
    for (key, value) in [
        ("version", &r.version),
        ("gameVersion", &r.game_version),
        ("timestamp", &r.timestamp),
        ("playerID", &r.player_id),
        ("playerName", &r.player_name),
        ("platform", &r.platform),
        ("hash", &r.hash),
        ("difficulty", &r.difficulty),
        ("mode", &r.mode),
        ("modifiers", &r.modifiers),
    ] {
        assert_eq!(
            info.get(key).and_then(Json::as_str).unwrap_or(""),
            value,
            "{name}: {key}"
        );
    }
    for (key, value) in [
        ("jumpDistance", r.jump_distance),
        ("height", r.height),
        ("startTime", r.start_time),
        ("failTime", r.fail_time),
        ("speed", r.speed),
    ] {
        assert_eq!(number(info, key) as f32, value, "{name}: {key}");
    }
    assert_eq!(
        parsed.replay.frames.len(),
        number(expected, "frames") as usize,
        "{name}: frames"
    );
    assert_eq!(
        parsed.events.len(),
        number(expected, "events") as usize,
        "{name}: events"
    );
    assert_eq!(
        Json::Bool(parsed.interrupted),
        *get(expected, "interrupted"),
        "{name}: interrupted"
    );
    assert_eq!(
        Json::Bool(parsed.footer.is_some()),
        *get(expected, "footer"),
        "{name}: footer"
    );
    let files = parsed.map_files.as_ref().map(|files| {
        files
            .iter()
            .map(|f| (f.name.clone(), f.data.clone()))
            .collect::<Vec<_>>()
    });
    let expected_files = get(expected, "mapFiles").as_array().map(|files| {
        files
            .iter()
            .map(|f| {
                let f = f.as_array().unwrap();
                (
                    f[0].as_str().unwrap().to_owned(),
                    b64(f[1].as_str().unwrap()),
                )
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(files, expected_files, "{name}: map files");
    assert_eq!(
        parsed.colors_json().as_deref(),
        recorded_color_names(get(expected, "colors").as_str()).as_deref(),
        "{name}: colors"
    );
    let hsv = get(expected, "hsv");
    assert_eq!(
        parsed.hsv_json().as_deref(),
        hsv.get("json").and_then(Json::as_str),
        "{name}: hsv"
    );
}

#[test]
fn the_captured_recording() {
    let f = fixture();
    let captured = get(&f, "captured");
    let bytes = std::fs::read(root().join(text(captured, "file"))).unwrap();
    check_tarf("captured", &bytes, captured);
    let parsed = tarf::parse(&bytes).unwrap();
    assert_eq!(parsed.replay.notes.len(), 1073);
    assert_eq!(
        parsed
            .replay
            .notes
            .iter()
            .filter(|n| n.event_type == bsr_format::bsor::NoteEventType::Good)
            .count(),
        1061
    );
    let bsor = parsed.bsor();
    let back = bsr_format::bsor::decode(&bsor).unwrap();
    assert_eq!(back.info, parsed.replay.info);
    assert_eq!(back.notes, parsed.replay.notes);
}

#[test]
fn edits_of_the_captured_recording() {
    let f = fixture();
    let bytes = std::fs::read(root().join(text(get(&f, "captured"), "file"))).unwrap();
    let u32_at =
        |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let header = u32_at(&bytes, 12);
    for case in list(&f, "edits") {
        let name = text(case, "name");
        let mut b = bytes.clone();
        let edited: Vec<u8> = match name {
            "header checksum byte 20 flipped" => {
                b[20] ^= 1;
                b
            }
            "last byte cut" => b[..b.len() - 1].to_vec(),
            "cut inside the third record" => {
                let second = 8 + 16 + header;
                b[..second + 16 + u32_at(&b, second + 4) + 20].to_vec()
            }
            "major version 2" => {
                b[4] = 2;
                b
            }
            "7 bytes" => b[..7].to_vec(),
            "8 bytes" => b[..8].to_vec(),
            "header record only" => b[..24 + header].to_vec(),
            "magic tarf" => {
                b[0] = 116;
                b
            }
            other => panic!("unknown edit {other}"),
        };
        check_tarf(name, &edited, case);
    }
}

#[test]
fn hand_built_recordings() {
    let f = fixture();
    for case in list(&f, "files") {
        check_tarf(text(case, "name"), &b64(text(case, "tarf")), case);
    }
}

// tools/tarf-tests.mjs's protobuf writing, for the limits built here (too large to keep)
fn varint(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        out.push((v & 127) as u8 | if v > 127 { 128 } else { 0 });
        v >>= 7;
        if v == 0 {
            return out;
        }
    }
}

fn int(n: u64, value: u64) -> Vec<u8> {
    [varint(n * 8), varint(value)].concat()
}

fn len(n: u64, body: &[u8]) -> Vec<u8> {
    [varint(n * 8 + 2), varint(body.len() as u64), body.to_vec()].concat()
}

fn record(kind: u8, payload: &[u8], deflate: bool) -> Vec<u8> {
    let body = if deflate {
        miniz_oxide::deflate::compress_to_vec(payload, 1)
    } else {
        payload.to_vec()
    };
    let mut head = vec![kind, u8::from(deflate), 0, 0];
    head.extend_from_slice(&(body.len() as u32).to_le_bytes());
    head.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    head.extend_from_slice(&bsr_format::zip::crc32_update(0, payload).to_le_bytes());
    [head, body].concat()
}

fn file(records: &[Vec<u8>]) -> Vec<u8> {
    [b"TARF\x01\0\0\0".to_vec(), records.concat()].concat()
}

fn encoding() -> Vec<u8> {
    len(10, &[int(1, 20000), int(2, 10000), int(3, 240)].concat())
}

#[test]
fn limits() {
    let f = fixture();
    let expected = |name: &str| {
        list(&f, "limits")
            .iter()
            .find(|l| text(l, "name") == name)
            .map(|l| text(l, "error").to_owned())
            .unwrap()
    };
    let error = |bytes: Vec<u8>| tarf::parse(&bytes).map(|_| ()).unwrap_err().to_string();
    let header = record(1, &encoding(), false);
    let mut empty = vec![0; 16 << 17];
    for at in (0..empty.len()).step_by(16) {
        empty[at] = 9;
    }
    assert_eq!(
        error(file(&[header.clone(), empty])),
        expected("131073 records of type 9")
    );
    let events = [0x0a, 0].repeat((1 << 17) + 1);
    assert_eq!(
        error(file(&[header.clone(), record(3, &events, false)])),
        expected("131073 empty events")
    );
    let mebibyte = record(9, &vec![0; 1 << 20], true);
    let mut records = vec![header];
    records.extend(std::iter::repeat_n(mebibyte, 130));
    assert_eq!(error(file(&records)), expected("130 records of 1 MiB"));
    let map = miniz_oxide::deflate::compress_to_vec(&vec![0; 130 << 20], 1);
    let file_entry = len(10, &[len(1, b"Info.dat"), int(2, 2), len(3, &map)].concat());
    let header = record(1, &[len(4, &file_entry), encoding()].concat(), false);
    assert_eq!(error(file(&[header])), expected("a 130 MiB map file"));
}

#[test]
fn packed_json() {
    let f = fixture();
    for case in list(&f, "packedJson") {
        let name = text(case, "name");
        let max_text = case
            .get("maxText")
            .and_then(Json::as_f64)
            .map_or(u64::MAX, |n| n as u64);
        let result = packed_json::unpack(&b64(text(case, "packed")), max_text);
        match case.get("json") {
            Some(Json::Str(expected)) => {
                assert_eq!(result.as_deref(), Ok(expected.as_str()), "{name}")
            }
            _ => assert_eq!(
                result.unwrap_err().to_string(),
                text(case, "error"),
                "{name}"
            ),
        }
    }
}

/// The start packet the end packets' infos were written with (tools/ta-live-tests.mjs's start).
fn tests_start(f: &Json) -> StartInfo {
    let start = list(get(f, "taLive"), "packets")
        .iter()
        .find(|p| text(p, "name") == "ta-live-tests start")
        .map(|p| b64(text(p, "packet")))
        .unwrap();
    let packet = decode_packet(&start).unwrap();
    packet.start.unwrap().info("p1").unwrap()
}

fn check_packet(name: &str, bytes: &[u8], case: &Json, player_id: &str, start: &StartInfo) {
    let packet: ReplayStreamPacket = match decode_packet(bytes) {
        Ok(p) => p,
        Err(e) => {
            assert_eq!(e.to_string(), text(case, "error"), "{name}");
            return;
        }
    };
    assert_eq!(packet.stream_id, text(case, "streamId"), "{name}");
    assert_eq!(packet.player_id, text(case, "playerId"), "{name}");
    assert_eq!(packet.match_id, text(case, "matchId"), "{name}");
    assert_eq!(packet.target(), text(case, "target"), "{name}");
    let kind = match (&packet.start, &packet.chunk, &packet.end) {
        (Some(_), ..) => Json::str("start"),
        (_, Some(_), _) => Json::str("chunk"),
        (.., Some(_)) => Json::str("end"),
        _ => Json::Null,
    };
    assert_eq!(&kind, get(case, "kind"), "{name}");
    assert_eq!(
        packet.sequence().map(|s| s.to_string()).as_deref(),
        case.get("sequence").and_then(Json::as_str),
        "{name}: sequence"
    );
    if let Some(s) = &packet.start {
        let expected = get(case, "start");
        match s.info(player_id) {
            Ok(info) => {
                assert_eq!(
                    info.to_json().stringify(),
                    get(expected, "info").stringify(),
                    "{name}: info"
                );
                let bytes = bsr_format::bsor::encode_info(&info.bsor(0.0, 0.0));
                assert_eq!(
                    bytes,
                    b64(text(expected, "infoBytes")),
                    "{name}: info bytes"
                );
                assert_colors_extend(
                    s.colors_json().as_deref(),
                    recorded_color_names(get(expected, "colors").as_str()).as_deref(),
                    name,
                );
            }
            Err(e) => assert_eq!(e.to_string(), text(expected, "error"), "{name}"),
        }
    }
    if let Some(c) = &packet.chunk {
        let expected = get(case, "chunk");
        let records = c.records();
        assert_eq!(
            records.frame_count,
            number(expected, "frames") as usize,
            "{name}: frames"
        );
        match get(expected, "frameBytes") {
            Json::Str(whole) => assert_eq!(records.frames, b64(whole), "{name}: frame bytes"),
            hashed => {
                assert_eq!(
                    records.frames.len(),
                    number(hashed, "length") as usize,
                    "{name}"
                );
                assert_eq!(
                    sha(&records.frames),
                    text(hashed, "sha256"),
                    "{name}: frame bytes"
                );
            }
        }
        assert_eq!(
            records.first_time.map(f64::from),
            get(expected, "firstTime").as_f64(),
            "{name}: first time"
        );
        let sections: Vec<Vec<u8>> = list(expected, "sections")
            .iter()
            .map(|s| b64(s.as_str().unwrap()))
            .collect();
        assert_eq!(records.sections, sections, "{name}: sections");
        let pauses: Vec<(f64, bool)> = list(expected, "pauses")
            .iter()
            .map(|p| {
                let p = p.as_array().unwrap();
                (p[0].as_f64().unwrap(), p[1].as_bool().unwrap())
            })
            .collect();
        let actual: Vec<(f64, bool)> = records
            .pauses
            .iter()
            .map(|p| (f64::from(p.time), p.paused))
            .collect();
        assert_eq!(actual, pauses, "{name}: pauses");
    }
    if let Some(e) = &packet.end {
        let expected = get(case, "end");
        let end = e.summary();
        assert_eq!(
            f64::from(end.score),
            number(expected, "score"),
            "{name}: score"
        );
        assert_eq!(
            f64::from(end.completion),
            number(expected, "completion"),
            "{name}: completion"
        );
        assert_eq!(
            end.fail_time,
            number(expected, "failTime"),
            "{name}: fail time"
        );
        if let Some(bytes) = expected.get("infoBytes").and_then(Json::as_str) {
            let info = start.bsor(f64::from(end.score), end.fail_time);
            assert_eq!(
                bsr_format::bsor::encode_info(&info),
                b64(bytes),
                "{name}: end info"
            );
        }
    }
}

#[test]
fn ta_live_packets() {
    let f = fixture();
    let live = get(&f, "taLive");
    let start = tests_start(&f);
    let captured_start = get(live, "start");
    let bytes = std::fs::read(root().join(text(captured_start, "file"))).unwrap();
    check_packet(
        "captured start",
        &bytes,
        captured_start,
        text(captured_start, "viewer"),
        &start,
    );
    let decoded = get(captured_start, "decoded");
    let packet = decode_packet(&bytes).unwrap();
    let s = packet.start.as_ref().unwrap();
    let ds = get(decoded, "start");
    assert_eq!(f64::from(s.protocol_version), number(ds, "protocolVersion"));
    assert_eq!(s.game_session_id, text(ds, "gameSessionId"));
    assert_eq!(
        s.client_start_time_unix_ms as f64,
        number(ds, "clientStartTimeUnixMs")
    );
    let metadata = s.replay_metadata.as_ref().unwrap();
    assert_eq!(metadata.platform, "PC");
    assert_eq!(
        f64::from(metadata.initial_height),
        number(get(ds, "replayMetadata"), "initialHeight")
    );
    assert_eq!(
        s.replay_extensions.len(),
        list(ds, "replayExtensions").len()
    );

    let captured = get(live, "captured");
    let all = std::fs::read(root().join(text(captured, "file"))).unwrap();
    let expected = list(captured, "packets");
    let mut at = 0;
    let mut index = 0;
    while at < all.len() {
        let n = u32::from_le_bytes(all[at..at + 4].try_into().unwrap()) as usize;
        let name = format!("captured packet {index}");
        check_packet(
            &name,
            &all[at + 4..at + 4 + n],
            &expected[index],
            text(captured, "viewer"),
            &start,
        );
        at += 4 + n;
        index += 1;
    }
    assert_eq!(index, expected.len());

    for case in list(live, "packets") {
        let name = text(case, "name");
        check_packet(
            name,
            &b64(text(case, "packet")),
            case,
            text(case, "viewer"),
            &start,
        );
    }
}

/// The old page kept the schema's field names (`environment_0`), which the color settings never read: a recording's
/// environment colors didn't apply. The fixture's colors under the names they are emitted with now.
/// The frozen adapter read only the saber colors; the play settings extension now adds the rest of the scheme.
fn assert_colors_extend(actual: Option<&str>, frozen: Option<&str>, name: &str) {
    let parse = |text: Option<&str>| text.map(|t| json::parse(t).unwrap());
    let (actual, frozen) = (parse(actual), parse(frozen));
    let Some(frozen) = frozen else {
        assert_eq!(actual, None, "{name}: colors");
        return;
    };
    let actual = actual.unwrap_or_else(|| panic!("{name}: colors missing"));
    for (key, value) in frozen.as_object().unwrap() {
        assert_eq!(actual.get(key), Some(value), "{name}: colors {key}");
    }
}

fn recorded_color_names(colors: Option<&str>) -> Option<String> {
    colors.map(|text| {
        text.replace("\"environment_0", "\"environment0")
            .replace("\"environment_1", "\"environment1")
    })
}

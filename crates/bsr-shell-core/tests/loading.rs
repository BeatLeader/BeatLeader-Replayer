//! The loads' rules against tests/fixtures/js-loader.json (frozen in tools/shell-fixtures.mjs): what loader.ts's Loader
//! requested and showed, rebuilt here from bsr_shell_core::loading in the page's order.

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::loading::{
    beatsaver_newest_hash, frames_until, is_other_replay, lookup_folder, player_score_error,
    player_score_id, preview_failure, preview_map_failure, ready_at, replay_map_failure,
    zip_fallbacks, BeatSaverMap, Leaderboard, LoadFailure, MapFolder, MapSources, Score,
    PREFETCH_FRAMES,
};
use bsr_shell_core::query::{pick_difficulty, DifficultySet};
use bsr_shell_core::sources::{self, ReplayLayout, FRAME_SIZE, REPLAY_HEAD_SIZE};
use bsr_shell_core::volume::delay_label;
use serde_json::{json, Value};

const HOST: &str = "replayer.beatleader.com";

fn fixture() -> Value {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-loader.json");
    serde_json::from_slice(&std::fs::read(path).expect("tests/fixtures/js-loader.json")).unwrap()
}

fn cases<'a>(fx: &'a Value, key: &str) -> &'a [Value] {
    fx[key].as_array().unwrap()
}

fn api() -> &'static str {
    sources::api_url(HOST)
}

/// A fixture's answer: 'throw' (the request failed), or {status, body}.
enum Answer {
    Thrown,
    Reply { status: u16, body: String },
}

impl Answer {
    fn of(v: &Value) -> Answer {
        if v == "throw" {
            return Answer::Thrown;
        }
        let body = match &v["body"] {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        Answer::Reply {
            status: v["status"].as_u64().unwrap() as u16,
            body,
        }
    }

    fn not_found() -> Answer {
        Answer::Reply {
            status: 404,
            body: String::new(),
        }
    }

    /// `r.ok ? await r.json().catch(() => null) : null`, and null when the request failed.
    fn ok_json(&self) -> Json {
        match self {
            Answer::Reply { status, body } if (200..300).contains(status) => {
                json::parse(body).unwrap_or(Json::Null)
            }
            _ => Json::Null,
        }
    }

    fn status(&self) -> u16 {
        match self {
            Answer::Reply { status, .. } => *status,
            Answer::Thrown => 0,
        }
    }
}

/// The fixture's answers in the order the load asks: the n-th, else a 404.
fn answer_at(case: &Value, n: usize) -> Answer {
    case["answers"]
        .as_array()
        .and_then(|a| a.get(n))
        .map_or_else(Answer::not_found, |pair| Answer::of(&pair[1]))
}

fn shell_json(v: &Value) -> Json {
    json::parse(&v.to_string()).unwrap()
}

fn get(url: &str) -> Value {
    json!([url])
}

/// fetchRange's header: [from, to), no `to` to the end.
fn range(url: &str, from: u64, to: Option<u64>) -> Value {
    let to = to
        .filter(|&to| to > 0)
        .map_or(String::new(), |to| (to - 1).to_string());
    json!([url, format!("bytes={from}-{to}")])
}

fn folder_value(folder: &MapFolder, written: &Value) -> Value {
    match folder {
        MapFolder::Unknown => json!({"undefined": true}),
        // the page passes an empty one on as it is: either reads as none
        MapFolder::None if written == "" => json!(""),
        MapFolder::None => Value::Null,
        MapFolder::Url(url) => json!(url),
    }
}

#[test]
fn score_answers() {
    let fx = fixture();
    for case in cases(&fx, "score") {
        let name = case["name"].as_str().unwrap();
        let answer = if case["status"] == 200 {
            json::parse(case["body"].as_str().unwrap()).unwrap()
        } else {
            Json::Null
        };
        let mut requests = vec![get(&sources::score_url(api(), "123"))];
        match Score::read(&answer, HOST) {
            Err(failure) => {
                assert_eq!(json!(failure.to_string()), case["failed"], "{name}");
                assert_eq!(case["reset"], Value::Null, "{name}");
            }
            Ok(score) => {
                assert_eq!(case["failed"], Value::Null, "{name}");
                assert_eq!(
                    case["reset"],
                    json!([score.mode, score.difficulty]),
                    "{name}"
                );
                assert_eq!(case["mapHash"], json!(score.map_hash()), "{name}");
                let map = &case["maps"][0];
                let want = json!({
                    "hash": score.hash,
                    "folder": folder_value(&score.map_folder, &map["folder"]),
                    "mode": score.mode,
                    "difficulty": score.difficulty,
                });
                assert_eq!(*map, want, "{name}");
                let replay = &case["replays"][0];
                assert_eq!(replay["url"], json!(score.replay), "{name}");
                assert_eq!(
                    score.layout,
                    ReplayLayout::from_offsets(&shell_json(&replay["offsets"])),
                    "{name}"
                );
                requests.push(json!([
                    sources::watched_url(api(), score.id.as_deref().unwrap()),
                    "credentials"
                ]));
            }
        }
        assert_eq!(case["requests"], json!(requests), "{name}");
    }
}

#[test]
fn prefetches() {
    let fx = fixture();
    for case in cases(&fx, "prefetch") {
        let name = case["name"].as_str().unwrap();
        let options = &case["options"];
        let flag = |key: &str| options[key].as_bool().unwrap_or(false);
        let id = case["id"].to_string();
        let mut requests = vec![get(&sources::score_url(api(), &id))];
        let answer = json::parse(case["body"].as_str().unwrap()).unwrap();
        if let Some(score) = Score::read(&answer, HOST)
            .ok()
            .filter(|s| !s.replay.is_empty())
        {
            let url = &score.replay;
            if let Some(layout) = score
                .layout
                .filter(|_| !flag("whole") && !is_other_replay(url))
            {
                requests.push(range(url, 0, Some(layout.frames_from())));
                requests.push(range(url, layout.tail_from(), layout.custom_data_at));
                if layout.has_frames() {
                    let end = if flag("first") {
                        layout.frames_end
                    } else {
                        let bytes = options["until"]
                            .as_f64()
                            .map_or(PREFETCH_FRAMES * FRAME_SIZE, |until| {
                                frames_until(Some(&layout), score.duration, until)
                            });
                        layout.prefetch_frames_end(bytes)
                    };
                    requests.push(range(url, layout.frames_from(), Some(end)));
                }
            }
            let mirror = options["mirror"].as_bool().unwrap_or(true);
            if let Some(folder) = score.map_folder.url().filter(|_| mirror) {
                if !score.difficulty.is_empty() {
                    let path = sources::map_folder_difficulty_path(&score.mode, &score.difficulty);
                    requests.push(get(&format!("{folder}{path}")));
                }
                requests.push(get(&format!("{folder}info.dat")));
            }
        }
        assert_eq!(case["requests"], json!(requests), "{name}");
    }
}

#[test]
fn frames_until_song_times() {
    let fx = fixture();
    for case in cases(&fx, "framesUntil") {
        let data = shell_json(&case["data"]);
        let layout = data.get("offsets").and_then(ReplayLayout::from_offsets);
        let duration = data
            .get("difficulty")
            .and_then(|d| d.get("duration"))
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        let until = case["until"].as_f64().unwrap();
        assert_eq!(
            json!(frames_until(layout.as_ref(), duration, until)),
            case["bytes"],
            "{case}"
        );
    }
}

#[test]
fn player_scores() {
    let fx = fixture();
    for case in cases(&fx, "playerScore") {
        let name = case["name"].as_str().unwrap();
        let args = &case["args"];
        let arg = |key: &str| args[key].as_str().unwrap_or("").to_owned();
        let mut requests = Vec::new();
        let mut failed = None;
        let mut loaded = None;
        let mut next = 0;
        let mut hash = args["hash"].as_str().map(str::to_owned);
        if hash.is_none() {
            requests.push(get(&sources::beatsaver_by_id(&arg("id"))));
            hash = beatsaver_newest_hash(&answer_at(case, 0).ok_json());
            next = 1;
            if hash.is_none() {
                failed = Some(LoadFailure::NoBeatSaverKey(arg("id")).to_string());
            }
        }
        if let Some(hash) = hash {
            requests.push(get(&sources::player_score_url(
                api(),
                &arg("context"),
                &arg("playerID"),
                &hash,
                &arg("difficulty"),
                &arg("mode"),
            )));
            let answer = answer_at(case, next);
            match (&answer, player_score_id(&answer.ok_json())) {
                (Answer::Thrown, _) => failed = Some(player_score_error("Failed to fetch")),
                (_, Some(id)) => loaded = Some(id),
                (_, None) => {
                    failed = Some(
                        LoadFailure::NoPlayerScore {
                            player: arg("playerID"),
                            difficulty: arg("difficulty"),
                            mode: arg("mode"),
                        }
                        .to_string(),
                    )
                }
            }
        }
        assert_eq!(case["failed"], json!(failed), "{name}");
        assert_eq!(case["loaded"], json!(loaded), "{name}");
        assert_eq!(case["requests"], json!(requests), "{name}");
    }
}

/// What loadPreview resolved: the played pick, the map's request, the failure.
#[derive(Default)]
struct Preview {
    mode: Option<String>,
    difficulty: Option<String>,
    played: (Option<String>, Option<String>),
    sets: Option<Vec<DifficultySet>>,
    hash: Option<String>,
    folder: Value,
    requests: Vec<Value>,
}

impl Preview {
    fn choose(&mut self, sets: Vec<DifficultySet>) -> Result<(), String> {
        let pick = pick_difficulty(&sets, self.mode.as_deref(), self.difficulty.as_deref())
            .ok_or(LoadFailure::NoPlayableDifficulty.to_string())?;
        self.played = (Some(pick.characteristic), Some(pick.difficulty));
        self.sets = Some(sets);
        Ok(())
    }

    /// The source resolved; Err: the failure's text.
    fn resolve(&mut self, case: &Value) -> Result<(), String> {
        let source = &case["source"];
        let mut hash = source["hash"].as_str().map(str::to_owned);
        let mut sets = None;
        self.folder = json!({"undefined": true});
        if let Some(id) = source["leaderboard"].as_str() {
            self.requests
                .push(get(&sources::leaderboard_url(api(), id, 1, 1)));
            let answer = answer_at(case, 0);
            if let Answer::Thrown = answer {
                return Err(preview_failure("Failed to fetch"));
            }
            let lb = Leaderboard::read(id, answer.status(), &answer.ok_json())
                .map_err(|f| f.to_string())?;
            hash = Some(lb.hash.clone());
            self.folder = folder_value(&lb.map_folder, &Value::Null);
            if let Some(d) = lb.difficulty.filter(|_| self.difficulty.is_none()) {
                self.difficulty = d.difficulty;
                self.mode = d.mode;
            }
            sets = lb.sets;
        }
        if let Some(key) = source["key"].as_str() {
            self.requests.push(get(&sources::beatsaver_by_id(key)));
            let answer = answer_at(case, 0);
            if let Answer::Thrown = answer {
                return Err(preview_failure("Failed to fetch"));
            }
            let map = BeatSaverMap::read_key(key, answer.status(), &answer.ok_json())
                .map_err(|f| f.to_string())?;
            hash = Some(map.hash);
            sets = Some(map.sets);
        } else if let Some(h) = hash.clone().filter(|_| sets.is_none()) {
            self.requests.push(get(&sources::beatsaver_by_hash(&h)));
            let answer = if source["leaderboard"].is_string() {
                Answer::not_found()
            } else {
                answer_at(case, 0)
            };
            sets = BeatSaverMap::read_hash(&h, &answer.ok_json()).map(|map| map.sets);
        }
        self.hash = Some(hash.unwrap_or_default().to_lowercase());
        if let Some(sets) = sets {
            self.choose(sets)?;
        }
        Ok(())
    }
}

#[test]
fn previews() {
    let fx = fixture();
    for case in cases(&fx, "preview") {
        let name = case["name"].as_str().unwrap();
        let options = &case["options"];
        let mut p = Preview {
            mode: options["mode"].as_str().map(str::to_owned),
            difficulty: options["difficulty"].as_str().map(str::to_owned),
            ..Preview::default()
        };
        let failed = if let Some(zip) = case["source"]["zip"].as_str() {
            let url = sources::normalize_link(zip, api());
            p.requests.push(get(&url));
            let failure = match answer_at(case, 0) {
                Answer::Thrown => LoadFailure::ZipLinkBlocked {
                    host: url::Url::parse(&url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or(url),
                },
                answer => LoadFailure::ZipLinkStatus(answer.status()),
            };
            Some(preview_failure(&failure.to_string()))
        } else {
            p.resolve(case).err()
        };
        assert_eq!(case["failed"], json!(failed), "{name}");
        assert_eq!(case["requests"], json!(p.requests), "{name}");
        let got = &case["preview"];
        assert_eq!(got["mode"], json!(p.mode), "{name}");
        assert_eq!(got["difficulty"], json!(p.difficulty), "{name}");
        assert_eq!(case["played"], json!([p.played.0, p.played.1]), "{name}");
        if failed.is_none() {
            assert_eq!(got["hash"], json!(p.hash), "{name}");
            let sets = p
                .sets
                .as_deref()
                .map(|s| shell_json_of(&bsr_shell_core::loading::sets_json(s)));
            assert_eq!(got["sets"], json!(sets), "{name}");
            let map = &case["maps"][0];
            assert_eq!(map["folder"], p.folder, "{name}");
            assert_eq!(map["mode"], json!(p.played.0.unwrap_or_default()), "{name}");
            assert_eq!(
                map["difficulty"],
                json!(p.played.1.unwrap_or_default()),
                "{name}"
            );
        }
    }
}

fn shell_json_of(v: &Json) -> Value {
    serde_json::from_str(&v.stringify()).unwrap()
}

/// The error a fixture's map step threw: (its message, JavaScript's String of it).
fn thrown(error: &Value) -> (String, String) {
    if let Some(text) = error["thrown"].as_str() {
        return (text.to_owned(), text.to_owned());
    }
    let message = error["message"].as_str().unwrap().to_owned();
    let shown = format!("{}: {message}", error["name"].as_str().unwrap());
    (message, shown)
}

#[test]
fn map_sources_in_order() {
    let fx = fixture();
    for case in cases(&fx, "map") {
        let name = case["name"].as_str().unwrap();
        let hash = case["hash"].as_str().unwrap();
        let mirror = case["mirror"].as_bool().unwrap();
        let ok_folder = !case["folders"].as_array().unwrap().is_empty()
            && case["zips"].as_array().unwrap().is_empty();
        let sources_of = MapSources::of(hash);
        let mut requests = Vec::new();
        let mut folders = Vec::new();
        let mut zips = Vec::new();
        let mut answers = (0..).map(|n| answer_at(case, n));
        let folder = match &case["folder"] {
            Value::String(url) if !url.is_empty() => Some(url.clone()),
            v if v.get("undefined").is_some() => match sources_of.key() {
                Some(key) => {
                    requests.push(get(&sources::map_by_hash_url(api(), key)));
                    lookup_folder(&answers.next().unwrap().ok_json())
                }
                None => None,
            },
            _ => None,
        };
        if let Some(folder) = folder.filter(|_| mirror) {
            folders.push(json!(folder));
        }
        if !ok_folder {
            match &sources_of {
                MapSources::Mirror { key } => {
                    requests.push(get(&sources::beatsaver_by_hash(key)));
                    let list = zip_fallbacks(key, &answers.next().unwrap().ok_json());
                    zips.push(json!([list[0], list[1..]]));
                }
                MapSources::SongsCdn { zip } => zips.push(json!([zip, []])),
            }
        }
        assert_eq!(case["requests"], json!(requests), "{name}");
        assert_eq!(case["folders"], json!(folders), "{name}");
        assert_eq!(case["zips"], json!(zips), "{name}");
        assert_eq!(case["coverZips"], json!(sources_of.cover_zips()), "{name}");
        let id = sources::normalize_hash(hash);
        let searches = case["customLevels"].is_object() && sources_of.key().is_some();
        let finds: Vec<Value> = if searches {
            vec![json!([id, false]), json!([id, true])]
        } else {
            Vec::new()
        };
        assert_eq!(case["finds"], json!(finds), "{name}");
        let failed = case["error"].is_object().then(|| {
            let (message, shown) = thrown(&case["error"]);
            if searches && case["customLevels"]["attempted"] == true {
                LoadFailure::NotInCustomLevels.to_string()
            } else if case["preview"] == true {
                preview_map_failure(&id, &message)
            } else {
                replay_map_failure(&shown)
            }
        });
        assert_eq!(case["failed"], json!(failed), "{name}");
    }
}

#[test]
fn replay_ranges() {
    let fx = fixture();
    for case in cases(&fx, "stream") {
        let name = case["name"].as_str().unwrap();
        let url = case["url"].as_str().unwrap();
        let file_end = case["framesEnd"].as_u64().unwrap() + 5000;
        let known = ReplayLayout::from_offsets(&shell_json(&case["offsets"]));
        let head = ReplayLayout {
            frames_at: 300,
            frames_end: case["framesEnd"].as_u64().unwrap(),
            custom_data_at: None,
        };
        let mut requests = Vec::new();
        let mut calls = Vec::new();
        if case["whole"] == true {
            requests.push(get(url));
        } else if is_other_replay(url) {
            requests.push(json!([url, "credentials"]));
        } else {
            requests.push(range(
                url,
                0,
                Some(known.map_or(REPLAY_HEAD_SIZE, |k| k.frames_from())),
            ));
            let layout = known.unwrap_or(head);
            if layout.has_frames() {
                requests.push(range(url, layout.frames_from(), Some(layout.frames_end)));
            }
            requests.push(range(url, layout.tail_from(), layout.custom_data_at));
            if known.is_some_and(|k| k.frames_end != head.frames_end) {
                requests.push(get(url));
            } else {
                let lead = layout.tail_lead();
                if lead > 0 {
                    calls.push(json!(["replay_last_frame", lead]));
                }
                let tail_end = layout.custom_data_at.unwrap_or(file_end);
                calls.push(json!(["replay_tail", tail_end - layout.tail_from() - lead]));
                if let Some(at) = layout.custom_data_at {
                    requests.push(range(url, at, None));
                    calls.push(json!(["replay_custom_data", file_end - at]));
                }
            }
        }
        assert_eq!(case["requests"], json!(requests), "{name}");
        assert_eq!(case["calls"], json!(calls), "{name}");
    }
}

#[test]
fn ready_times() {
    let fx = fixture();
    for case in cases(&fx, "readyAt") {
        let at = ready_at(case["start"].as_f64().unwrap(), case["now"].as_f64());
        assert_eq!(Some(at), case["at"].as_f64(), "{case}");
    }
}

#[test]
fn delay_labels() {
    let fx = fixture();
    for case in cases(&fx, "delayLabels") {
        assert_eq!(
            json!(delay_label(case[0].as_f64().unwrap())),
            case[1],
            "{case}"
        );
    }
}

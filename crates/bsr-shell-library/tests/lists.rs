//! leaderboard against tests/fixtures/js-lists.json (what leaderboard.ts, trending.ts and top-replay.ts computed).

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::leaderboard::{self, ScoreRow, TrendingList};

const API: &str = "https://api.beatleader.com";

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-lists.json");
    json::parse(&std::fs::read_to_string(path).expect("tests/fixtures/js-lists.json")).unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array().unwrap_or_default()
}

fn get<'a>(v: &'a Json, key: &str) -> &'a Json {
    v.get(key).unwrap_or(&Json::Null)
}

fn s(v: &Json) -> &str {
    v.as_str().unwrap_or("")
}

fn row_json(r: &ScoreRow) -> String {
    let mut fields = Vec::new();
    if r.id != Json::Null {
        fields.push(("id".to_owned(), r.id.clone()));
    }
    if r.rank != Json::Null {
        fields.push(("rank".into(), r.rank.clone()));
    }
    fields.extend([
        ("name".into(), Json::Str(r.name.clone())),
        ("avatar".into(), Json::Str(r.avatar.clone())),
        ("country".into(), Json::Str(r.country.clone())),
        ("accuracy".into(), Json::Num(r.accuracy)),
        ("pp".into(), Json::Num(r.pp)),
        ("modifiers".into(), Json::Str(r.modifiers.clone())),
        ("fc".into(), Json::Bool(r.fc)),
        ("misses".into(), Json::Num(r.misses)),
    ]);
    Json::Obj(fields).stringify()
}

/// The page's row with its texts as text (the page kept a number name as a number; both show it the same).
fn texts(row: &Json) -> String {
    let fields = row
        .as_object()
        .unwrap_or_default()
        .iter()
        .map(|(k, v)| match k.as_str() {
            "name" | "avatar" | "country" | "modifiers" => (k.clone(), Json::Str(v.to_js_string())),
            _ => (k.clone(), v.clone()),
        })
        .collect();
    Json::Obj(fields).stringify()
}

#[test]
fn leaderboards_as_leaderboard_ts() {
    let fx = fixture();
    for c in arr(get(&fx, "rows")) {
        let c = arr(c);
        assert_eq!(row_json(&ScoreRow::of(&c[0])), texts(&c[1]));
    }
    for (i, p) in arr(get(&fx, "pages")).iter().enumerate() {
        let (rows, pages) = leaderboard::board_page(get(p, "reply"));
        let page = get(p, "page");
        let want: Vec<String> = arr(get(page, "scores")).iter().map(texts).collect();
        assert_eq!(rows.iter().map(row_json).collect::<Vec<_>>(), want);
        assert_eq!(Json::Num(f64::from(pages)), *get(page, "pages"));
        let url = leaderboard::board_page_url(
            API,
            &format!("board {i}/x"),
            i as u32 + 1,
            leaderboard::PAGE_SIZE,
        );
        assert_eq!(url, s(&arr(get(p, "urls"))[0]));
    }
    for c in arr(get(&fx, "ids")) {
        let c = arr(c);
        assert_eq!(
            leaderboard::board_id_url(API, s(&c[0]), s(&c[1]), s(&c[2])),
            s(&arr(&c[3])[0])
        );
    }
    for l in arr(get(&fx, "lookups")) {
        let source = get(l, "source");
        let urls: Vec<&str> = arr(get(l, "urls")).iter().map(s).collect();
        let (difficulty, mode) = (get(l, "difficulty").as_str(), get(l, "mode").as_str());
        let mut want = Vec::new();
        let board = match (
            source.get("leaderboard"),
            source.get("hash"),
            source.get("key"),
        ) {
            (Some(id), _, _) => s(id).to_owned(),
            (None, Some(hash), _) => {
                want.push(leaderboard::top_board_id_url(
                    API,
                    s(hash),
                    difficulty,
                    mode,
                ));
                "found id".into()
            }
            (None, None, Some(key)) => {
                want.push(leaderboard::beatsaver_map_url(s(key)));
                want.push(leaderboard::top_board_id_url(
                    API, "fromkey", difficulty, mode,
                ));
                "found id".into()
            }
            _ => unreachable!(),
        };
        want.push(leaderboard::board_page_url(
            API,
            &board,
            1,
            leaderboard::TOP_CANDIDATES,
        ));
        want.push(leaderboard::score_info_url(API, "77"));
        assert_eq!(
            urls[..want.len()],
            want.iter().map(String::as_str).collect::<Vec<_>>()[..]
        );
    }
}

#[test]
fn trending_as_trending_ts() {
    let fx = fixture();
    let now = get(&fx, "now").as_f64().unwrap();
    for c in arr(get(&fx, "trendingUrls")) {
        let c = arr(c);
        let list = if s(&c[0]) == "replays" {
            TrendingList::Replays
        } else {
            TrendingList::Maps
        };
        assert_eq!(leaderboard::trending_url(list, API, now), s(&c[1]));
    }
    for c in arr(get(&fx, "scoreItems")) {
        let c = arr(c);
        assert_eq!(leaderboard::score_item(&c[0]).stringify(), c[1].stringify());
    }
    for c in arr(get(&fx, "mapItems")) {
        let c = arr(c);
        assert_eq!(leaderboard::map_item(&c[0]).stringify(), c[1].stringify());
    }
    for c in arr(get(&fx, "compacts")) {
        let c = arr(c);
        // Number(value)
        let n = match &c[0] {
            Json::Num(n) => *n,
            Json::Null => 0.0,
            Json::Str(t) if t == "undefined" => f64::NAN,
            Json::Str(t) => bsr_shell_core::number::js_string_to_number(t),
            _ => f64::NAN,
        };
        assert_eq!(leaderboard::compact(n), s(&c[1]), "{}", c[0].stringify());
    }
    assert_eq!(leaderboard::accuracy_text(0.91234), "91.23%");
    assert_eq!(leaderboard::accuracy_text(0.0), "");
    assert_eq!(leaderboard::difficulties_text(1.0), "1 difficulty");
    assert_eq!(leaderboard::difficulties_text(3.0), "3 difficulties");
}
